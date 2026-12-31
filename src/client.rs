//! OpenAI-compatible HTTP + SSE streaming client (pure Rust / rustls, proxy-bypass safe).

use crate::domain::{Message, ToolCall, ToolSchema};
use anyhow::{Result, anyhow};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct OpenAIClient {
    pub base_url: String,
    pub model: String,
    pub api_key: String,
    pub no_proxy: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProbeReport {
    pub connected: bool,
    pub message: String,
    pub latency_ms: Option<f64>,
    pub models: Vec<String>,
    pub tool_calling_ok: Option<bool>,
}

#[derive(Debug, Clone)]
pub struct ModelReply {
    pub content: String,
    pub tool_calls: Vec<ToolCall>,
}

impl OpenAIClient {
    pub fn new(base_url: String, model: String, api_key: String, no_proxy: bool) -> Self {
        Self {
            base_url: base_url.trim_end_matches('/').to_string(),
            model,
            api_key,
            no_proxy,
        }
    }

    fn http_client(&self, timeout_s: u64) -> Result<reqwest::Client> {
        let mut builder = reqwest::Client::builder()
            .timeout(Duration::from_secs(timeout_s))
            .danger_accept_invalid_certs(true);
        if self.no_proxy {
            builder = builder.no_proxy();
        }
        Ok(builder.build()?)
    }

    fn chat_url(&self) -> String {
        if self.base_url.ends_with("/chat/completions") {
            self.base_url.clone()
        } else {
            format!("{}/chat/completions", self.base_url)
        }
    }

    fn models_url(&self) -> String {
        let base = self
            .base_url
            .trim_end_matches("/chat/completions")
            .trim_end_matches("/completions");
        format!("{base}/models")
    }

    pub async fn probe(&self, check_tools: bool) -> ProbeReport {
        if self.base_url.is_empty() || self.model.is_empty() {
            return ProbeReport {
                connected: false,
                message: "base_url or model is empty".into(),
                latency_ms: None,
                models: vec![],
                tool_calling_ok: None,
            };
        }
        let Ok(client) = self.http_client(10) else {
            return ProbeReport {
                connected: false,
                message: "failed to build HTTP client".into(),
                latency_ms: None,
                models: vec![],
                tool_calling_ok: None,
            };
        };

        let started = Instant::now();
        let mut req = client.get(self.models_url());
        if !self.api_key.is_empty() {
            req = req.bearer_auth(&self.api_key);
        }
        let resp = match req.send().await {
            Ok(r) => r,
            Err(e) => {
                return ProbeReport {
                    connected: false,
                    message: format!("connect failed: {e}"),
                    latency_ms: None,
                    models: vec![],
                    tool_calling_ok: None,
                };
            }
        };
        let latency_ms = (started.elapsed().as_secs_f64() * 1000.0 * 10.0).round() / 10.0;
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            return ProbeReport {
                connected: false,
                message: format!("GET /models HTTP {}: {}", status.as_u16(), &body[..body.len().min(200)]),
                latency_ms: Some(latency_ms),
                models: vec![],
                tool_calling_ok: None,
            };
        }
        let mut models = Vec::new();
        if let Ok(v) = serde_json::from_str::<Value>(&body)
            && let Some(arr) = v.get("data").and_then(|d| d.as_array())
        {
            for item in arr {
                if let Some(id) = item.get("id").and_then(|s| s.as_str()) {
                    models.push(id.to_string());
                }
            }
        }
        let mut tool_calling_ok = None;
        if check_tools {
            let ping_tool = vec![ToolSchema {
                name: "ping".into(),
                description: "connectivity check".into(),
                parameters: json!({"type": "object", "properties": {}}),
                read_only: true,
            }];
            let probe_res = self
                .chat_stream(
                    &[Message::user("ping")],
                    Some(&ping_tool),
                    1,
                    |_| {},
                )
                .await;
            tool_calling_ok = Some(probe_res.is_ok());
        }
        ProbeReport {
            connected: true,
            message: format!("connected ({})", self.model),
            latency_ms: Some(latency_ms),
            models,
            tool_calling_ok,
        }
    }

    pub async fn chat_stream<F>(
        &self,
        messages: &[Message],
        tools: Option<&[ToolSchema]>,
        max_tokens: u32,
        mut on_delta: F,
    ) -> Result<ModelReply>
    where
        F: FnMut(&str),
    {
        let client = self.http_client(120)?;
        let api_messages: Vec<Value> = messages
            .iter()
            .map(|m| {
                let mut obj = json!({
                    "role": m.role,
                    "content": m.content,
                });
                if let Some(tcs) = &m.tool_calls {
                    let calls: Vec<Value> = tcs
                        .iter()
                        .map(|tc| {
                            json!({
                                "id": tc.id,
                                "type": "function",
                                "function": {
                                    "name": tc.name,
                                    "arguments": serde_json::to_string(&tc.arguments).unwrap_or_else(|_| "{}".into()),
                                }
                            })
                        })
                        .collect();
                    obj["tool_calls"] = Value::Array(calls);
                }
                if let Some(cid) = &m.tool_call_id {
                    obj["tool_call_id"] = Value::String(cid.clone());
                }
                if let Some(name) = &m.name {
                    obj["name"] = Value::String(name.clone());
                }
                obj
            })
            .collect();

        let mut payload = json!({
            "model": self.model,
            "messages": api_messages,
            "max_tokens": max_tokens,
            "temperature": 0.1,
            "stream": true,
        });
        if let Some(ts) = tools
            && !ts.is_empty()
        {
            let schemas: Vec<Value> = ts
                .iter()
                .map(|t| {
                    json!({
                        "type": "function",
                        "function": {
                            "name": t.name,
                            "description": t.description,
                            "parameters": t.parameters,
                        }
                    })
                })
                .collect();
            payload["tools"] = Value::Array(schemas);
            payload["tool_choice"] = Value::String("auto".into());
        }

        let mut req = client
            .post(self.chat_url())
            .header("Accept", "text/event-stream, application/json")
            .json(&payload);
        if !self.api_key.is_empty() {
            req = req.bearer_auth(&self.api_key);
        }

        let resp = req.send().await?;
        let status = resp.status();
        let ctype = resp
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_lowercase();

        if !status.is_success() {
            let err_body = resp.text().await.unwrap_or_default();
            return Err(anyhow!(
                "HTTP {}: {}",
                status.as_u16(),
                &err_body[..err_body.len().min(400)]
            ));
        }

        // Non-streaming JSON fallback if gateway ignored stream=true
        if ctype.contains("application/json") && !ctype.contains("event-stream") {
            let v: Value = resp.json().await?;
            let msg = &v["choices"][0]["message"];
            let content = msg["content"].as_str().unwrap_or("").to_string();
            if !content.is_empty() {
                on_delta(&content);
            }
            let mut calls = Vec::new();
            if let Some(arr) = msg["tool_calls"].as_array() {
                for tc in arr {
                    let id = tc["id"].as_str().unwrap_or("call_0").to_string();
                    let name = tc["function"]["name"].as_str().unwrap_or("").to_string();
                    let raw_args = tc["function"]["arguments"].as_str().unwrap_or("{}");
                    let args = serde_json::from_str(raw_args).unwrap_or_else(|_| json!({}));
                    calls.push(ToolCall {
                        id,
                        name,
                        arguments: args,
                    });
                }
            }
            return Ok(ModelReply {
                content,
                tool_calls: calls,
            });
        }

        // Real SSE stream parsing
        let mut content = String::new();
        let mut tool_acc: BTreeMap<usize, (String, String, String)> = BTreeMap::new();
        let mut buf = String::new();
        let mut stream = resp.bytes_stream();

        while let Some(chunk) = stream.next().await {
            let bytes = chunk?;
            buf.push_str(&String::from_utf8_lossy(&bytes));
            while let Some(nl) = buf.find('\n') {
                let line = buf[..nl].trim().to_string();
                buf.drain(..=nl);
                if line.is_empty() || line.starts_with(':') {
                    continue;
                }
                let Some(data) = line.strip_prefix("data:") else {
                    continue;
                };
                let data = data.trim();
                if data == "[DONE]" {
                    break;
                }
                let Ok(v) = serde_json::from_str::<Value>(data) else {
                    continue;
                };
                let delta = &v["choices"][0]["delta"];
                if let Some(text) = delta["content"].as_str()
                    && !text.is_empty()
                {
                    content.push_str(text);
                    on_delta(text);
                }
                if let Some(tcs) = delta["tool_calls"].as_array() {
                    for tc in tcs {
                        let idx = tc["index"].as_u64().unwrap_or(0) as usize;
                        let entry = tool_acc.entry(idx).or_insert_with(|| {
                            (format!("call_{idx}"), String::new(), String::new())
                        });
                        if let Some(id) = tc["id"].as_str()
                            && !id.is_empty()
                        {
                            entry.0 = id.to_string();
                        }
                        if let Some(name) = tc["function"]["name"].as_str() {
                            entry.1.push_str(name);
                        }
                        if let Some(args) = tc["function"]["arguments"].as_str() {
                            entry.2.push_str(args);
                        }
                    }
                }
            }
        }

        let tool_calls: Vec<ToolCall> = tool_acc
            .into_values()
            .filter(|(_, name, _)| !name.is_empty())
            .map(|(id, name, raw_args)| {
                let arguments = serde_json::from_str(&raw_args).unwrap_or_else(|_| json!({}));
                ToolCall {
                    id,
                    name,
                    arguments,
                }
            })
            .collect();

        Ok(ModelReply {
            content,
            tool_calls,
        })
    }
}
