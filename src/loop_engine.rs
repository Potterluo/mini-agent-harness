//! Core Agent Loop + Guardrails (step budget, circuit breaker, Tool Calling fallback, JSONL persistence).

use crate::client::OpenAIClient;
use crate::config::HarnessConfig;
use crate::domain::{HarnessEvent, HarnessTurn, Message, ToolTrace};
use crate::session::SessionStore;
use crate::tools::{ToolBox, redact_secrets};
use serde_json::json;
use std::time::Instant;

fn is_tool_unsupported(err: &str) -> bool {
    let l = err.to_lowercase();
    l.contains("tool")
        || l.contains("auto-tool-choice")
        || l.contains("tool-call-parser")
        || l.contains("http 400")
        || l.contains("http 422")
}

pub struct AgentHarness {
    pub config: HarnessConfig,
    pub toolbox: ToolBox,
    pub sessions: SessionStore,
    pub tools_supported: Option<bool>,
}

impl AgentHarness {
    pub fn new(config: HarnessConfig, toolbox: ToolBox, sessions: SessionStore) -> Self {
        Self {
            config,
            toolbox,
            sessions,
            tools_supported: None,
        }
    }

    pub fn system_prompt(&self) -> String {
        let mut p = format!(
            "You are mini-harness, a compact, reliable offline coding & ops agent running in `{}`.\n\
             Principles:\n\
             1. Inspect before concluding: use tools (`read`, `grep`, `find`, `net_probe`, `docs_search`, `load_skill`) to gather real evidence.\n\
             2. For air-gapped Linux/LLM/Docker/SSH/Storage issues, check `docs_search` (Offline Context7) and relevant `load_skill`.\n\
             3. Be concise: state root cause first, cite observed facts, then give copyable commands or exact edits.\n\n",
            self.config.workdir.display()
        );
        p.push_str(&self.toolbox.skills.prompt_index());
        p
    }

    pub async fn run_turn<F>(
        &mut self,
        session_id: &str,
        user_text: &str,
        mut on_event: F,
    ) -> HarnessTurn
    where
        F: FnMut(HarnessEvent),
    {
        let sid = SessionStore::safe_id(session_id);
        let mut history = self.sessions.load(&sid);
        if history.is_empty() {
            let sys = Message::system(self.system_prompt());
            let _ = self.sessions.append(&sid, &sys);
            history.push(sys);
        }
        let user_msg = Message::user(user_text);
        let _ = self.sessions.append(&sid, &user_msg);
        history.push(user_msg);

        // Compact if history grows too long
        if history.len() > 28 {
            let sys = history[0].clone();
            let mut tail = history[history.len() - 24..].to_vec();
            while tail.first().is_some_and(|m| m.role == "tool") {
                tail.remove(0);
            }
            history = std::iter::once(sys).chain(tail).collect();
        }

        if self.config.mock_mode {
            return self.run_mock_turn(&sid, user_text, &mut on_event).await;
        }

        let client = OpenAIClient::new(
            self.config.base_url.clone(),
            self.config.model.clone(),
            self.config.api_key.clone(),
            self.config.no_proxy,
        );
        let schemas = self.toolbox.schemas();
        let mut traces: Vec<ToolTrace> = Vec::new();
        let mut consecutive_errors = 0usize;

        if self.tools_supported == Some(false) {
            return self.run_fallback(&client, &sid, user_text, &mut history, &mut on_event).await;
        }

        for step in 1..=self.config.max_steps {
            let reply = match client
                .chat_stream(&history, Some(&schemas), self.config.max_tokens, |delta| {
                    on_event(HarnessEvent::Delta {
                        content: redact_secrets(delta),
                    });
                })
                .await
            {
                Ok(r) => {
                    self.tools_supported = Some(true);
                    r
                }
                Err(e) => {
                    let msg = e.to_string();
                    if step == 1 && is_tool_unsupported(&msg) {
                        self.tools_supported = Some(false);
                        return self.run_fallback(&client, &sid, user_text, &mut history, &mut on_event).await;
                    }
                    let err_txt = format!("Model request failed: {msg}");
                    on_event(HarnessEvent::Error { message: err_txt.clone() });
                    return HarnessTurn {
                        reply: err_txt,
                        traces,
                        steps_used: step,
                        fallback_mode: String::new(),
                    };
                }
            };

            if reply.tool_calls.is_empty() {
                let final_text = redact_secrets(&reply.content);
                let assistant_msg = Message::assistant(&final_text, None);
                let _ = self.sessions.append(&sid, &assistant_msg);
                on_event(HarnessEvent::Done {
                    reply: final_text.clone(),
                    traces: traces.clone(),
                    steps_used: step,
                    fallback_mode: String::new(),
                    session_id: sid,
                });
                return HarnessTurn {
                    reply: final_text,
                    traces,
                    steps_used: step,
                    fallback_mode: String::new(),
                };
            }

            let asst_tc = Message::assistant(&reply.content, Some(reply.tool_calls.clone()));
            let _ = self.sessions.append(&sid, &asst_tc);
            history.push(asst_tc);

            for tc in reply.tool_calls {
                on_event(HarnessEvent::ToolStart {
                    step,
                    tool: tc.name.clone(),
                    arguments: tc.arguments.clone(),
                });
                let started = Instant::now();
                let res = self.toolbox.execute(&tc.name, &tc.arguments).await;
                let dur = (started.elapsed().as_secs_f64() * 1000.0 * 10.0).round() / 10.0;
                let trace = ToolTrace {
                    step,
                    tool: tc.name.clone(),
                    arguments: tc.arguments.clone(),
                    ok: res.ok,
                    summary: res.output.chars().take(240).collect(),
                    duration_ms: dur,
                };
                traces.push(trace.clone());
                on_event(HarnessEvent::ToolDone { trace });

                if res.ok {
                    consecutive_errors = 0;
                } else {
                    consecutive_errors += 1;
                }

                let tool_msg = Message::tool(tc.id, tc.name, res.output);
                let _ = self.sessions.append(&sid, &tool_msg);
                history.push(tool_msg);
            }

            if consecutive_errors >= 3 {
                history.push(Message::user(
                    "Circuit breaker triggered after 3 consecutive tool errors. Summarize findings and next steps now.",
                ));
                break;
            }
        }

        // Final synthesis without tools
        let final_text = match client
            .chat_stream(&history, None, self.config.max_tokens, |delta| {
                on_event(HarnessEvent::Delta {
                    content: redact_secrets(delta),
                });
            })
            .await
        {
            Ok(r) => redact_secrets(&r.content),
            Err(e) => format!("Reached max steps; final summary failed: {e}"),
        };
        let _ = self.sessions.append(&sid, &Message::assistant(&final_text, None));
        on_event(HarnessEvent::Done {
            reply: final_text.clone(),
            traces: traces.clone(),
            steps_used: self.config.max_steps,
            fallback_mode: String::new(),
            session_id: sid,
        });
        HarnessTurn {
            reply: final_text,
            traces,
            steps_used: self.config.max_steps,
            fallback_mode: String::new(),
        }
    }

    async fn run_fallback<F>(
        &mut self,
        client: &OpenAIClient,
        sid: &str,
        user_text: &str,
        history: &mut Vec<Message>,
        on_event: &mut F,
    ) -> HarnessTurn
    where
        F: FnMut(HarnessEvent),
    {
        on_event(HarnessEvent::Fallback {
            mode: "snapshot".into(),
        });
        let started = Instant::now();
        on_event(HarnessEvent::ToolStart {
            step: 1,
            tool: "docs_search".into(),
            arguments: json!({"query": user_text}),
        });
        let doc_res = self
            .toolbox
            .execute("docs_search", &json!({"query": user_text, "limit": 3}))
            .await;
        let trace = ToolTrace {
            step: 1,
            tool: "docs_search".into(),
            arguments: json!({"query": user_text}),
            ok: doc_res.ok,
            summary: doc_res.output.chars().take(240).collect(),
            duration_ms: (started.elapsed().as_secs_f64() * 1000.0 * 10.0).round() / 10.0,
        };
        on_event(HarnessEvent::ToolDone {
            trace: trace.clone(),
        });

        history.push(Message::user(format!(
            "Tool calling is disabled on this server. Offline Context7 matches:\n{}\n\nAnswer concisely based on the above.",
            doc_res.output
        )));
        let reply = match client
            .chat_stream(history, None, self.config.max_tokens, |delta| {
                on_event(HarnessEvent::Delta {
                    content: redact_secrets(delta),
                });
            })
            .await
        {
            Ok(r) => redact_secrets(&r.content),
            Err(e) => format!("Fallback request failed: {e}"),
        };
        let _ = self.sessions.append(sid, &Message::assistant(&reply, None));
        let traces = vec![trace];
        on_event(HarnessEvent::Done {
            reply: reply.clone(),
            traces: traces.clone(),
            steps_used: 1,
            fallback_mode: "snapshot".into(),
            session_id: sid.to_string(),
        });
        HarnessTurn {
            reply,
            traces,
            steps_used: 1,
            fallback_mode: "snapshot".into(),
        }
    }

    async fn run_mock_turn<F>(&mut self, sid: &str, user_text: &str, on_event: &mut F) -> HarnessTurn
    where
        F: FnMut(HarnessEvent),
    {
        on_event(HarnessEvent::ToolStart {
            step: 1,
            tool: "docs_search".into(),
            arguments: json!({"query": user_text}),
        });
        let res = self
            .toolbox
            .execute("docs_search", &json!({"query": user_text, "limit": 2}))
            .await;
        let trace = ToolTrace {
            step: 1,
            tool: "docs_search".into(),
            arguments: json!({"query": user_text}),
            ok: res.ok,
            summary: res.output.chars().take(240).collect(),
            duration_ms: 1.2,
        };
        on_event(HarnessEvent::ToolDone {
            trace: trace.clone(),
        });

        let reply = format!(
            "### mini-harness (Mock Mode)\n\n\
             Received query: **{user_text}**\n\n\
             - Workspace: `{}`\n\
             - Discovered Skills: `{}`\n\
             - Offline Context7 Docs: `{}`\n\n\
             ```bash\n# Verify endpoint connectivity without proxy\ncurl -sS --noproxy '*' {}/models | jq .\n```",
            self.config.workdir.display(),
            self.toolbox.skills.list().len(),
            self.toolbox.docs.list().len(),
            self.config.base_url
        );
        for chunk in reply.as_bytes().chunks(14) {
            let s = String::from_utf8_lossy(chunk).to_string();
            on_event(HarnessEvent::Delta { content: s });
            tokio::time::sleep(std::time::Duration::from_millis(8)).await;
        }
        let _ = self.sessions.append(sid, &Message::assistant(&reply, None));
        let traces = vec![trace];
        on_event(HarnessEvent::Done {
            reply: reply.clone(),
            traces: traces.clone(),
            steps_used: 1,
            fallback_mode: "mock".into(),
            session_id: sid.to_string(),
        });
        HarnessTurn {
            reply,
            traces,
            steps_used: 1,
            fallback_mode: "mock".into(),
        }
    }
}
