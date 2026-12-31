//! Pi-inspired core 4 tools (read, write, edit, bash) + ops & offline Context7 tools.

use crate::docs::OfflineDocs;
use crate::domain::{ToolResult, ToolSchema};
use crate::skills::SkillRegistry;
use regex::Regex;
use serde_json::{Value, json};
use std::fs;
use std::net::ToSocketAddrs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use tokio::process::Command;
use walkdir::WalkDir;

pub fn redact_secrets(text: &str) -> String {
    static RE_SK: OnceLock<Regex> = OnceLock::new();
    static RE_BEARER: OnceLock<Regex> = OnceLock::new();
    static RE_KV: OnceLock<Regex> = OnceLock::new();

    let r1 = RE_SK.get_or_init(|| Regex::new(r"\bsk-[A-Za-z0-9_\-]{12,}\b").unwrap());
    let r2 = RE_BEARER
        .get_or_init(|| Regex::new(r"(?i)(authorization\s*[:=]\s*['\x22]?bearer\s+)([^\s'\x22,;}{]+)").unwrap());
    let r3 = RE_KV
        .get_or_init(|| Regex::new(r"(?i)((?:api[_-]?key|password|sshpass)\s*[:=]\s*['\x22]?)([^\s'\x22,;}{]+)").unwrap());

    let s = r1.replace_all(text, "sk-***REDACTED***");
    let s = r2.replace_all(&s, "${1}***REDACTED***");
    r3.replace_all(&s, "${1}***REDACTED***").into_owned()
}

pub fn truncate_output(text: &str, max_chars: usize) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= max_chars {
        return text.to_string();
    }
    let head = (max_chars as f64 * 0.45) as usize;
    let tail = max_chars.saturating_sub(head + 40);
    let omitted = chars.len().saturating_sub(head + tail);
    let h: String = chars[..head].iter().collect();
    let t: String = chars[chars.len() - tail..].iter().collect();
    format!("{h}\n\n... [truncated {omitted} chars] ...\n\n{t}")
}

fn is_dangerous_command(cmd: &str) -> bool {
    static PATS: OnceLock<Vec<Regex>> = OnceLock::new();
    let list = PATS.get_or_init(|| {
        vec![
            Regex::new(r"(?i)\brm\s+-[a-z]*r[a-z]*f[a-z]*\s+/(?:\s|$)").unwrap(),
            Regex::new(r"(?i)\bmkfs\b").unwrap(),
            Regex::new(r"(?i)\bdd\s+if=").unwrap(),
            Regex::new(r"(?i)\b(shutdown|reboot|poweroff|halt|init\s+0)\b").unwrap(),
        ]
    });
    list.iter().any(|r| r.is_match(cmd))
}

#[derive(Clone)]
pub struct ToolBox {
    pub workdir: PathBuf,
    pub skills: SkillRegistry,
    pub docs: OfflineDocs,
    pub allow_bash: bool,
    pub allow_write: bool,
}

impl ToolBox {
    pub fn schemas(&self) -> Vec<ToolSchema> {
        let mut list = vec![
            ToolSchema {
                name: "read".into(),
                description: "Read a file (with optional 1-indexed start_line and end_line). Secrets are redacted.".into(),
                parameters: json!({
                    "type": "object",
                    "properties": {
                        "path": {"type": "string", "description": "File path (relative to workdir or absolute)"},
                        "start_line": {"type": "integer", "description": "1-indexed start line (default 1)"},
                        "end_line": {"type": "integer", "description": "1-indexed end line (default start_line + 199)"}
                    },
                    "required": ["path"]
                }),
                read_only: true,
            },
            ToolSchema {
                name: "grep".into(),
                description: "Search for a regex or substring across files in a directory.".into(),
                parameters: json!({
                    "type": "object",
                    "properties": {
                        "pattern": {"type": "string", "description": "Substring or regex to search"},
                        "path": {"type": "string", "description": "Directory or file path (default '.')"}
                    },
                    "required": ["pattern"]
                }),
                read_only: true,
            },
            ToolSchema {
                name: "find".into(),
                description: "List files in a directory (optional name substring filter, skips .git/node_modules/target).".into(),
                parameters: json!({
                    "type": "object",
                    "properties": {
                        "path": {"type": "string", "description": "Root directory (default '.')"},
                        "query": {"type": "string", "description": "Optional filename substring filter"}
                    }
                }),
                read_only: true,
            },
            ToolSchema {
                name: "net_probe".into(),
                description: "Diagnose TCP connectivity, DNS resolution, and proxy env vars for host:port targets.".into(),
                parameters: json!({
                    "type": "object",
                    "properties": {
                        "targets": {
                            "type": "array",
                            "items": {"type": "string"},
                            "description": "List of host:port or URLs (e.g. '127.0.0.1:8000', 'http://10.0.0.2:8000/v1')"
                        }
                    },
                    "required": ["targets"]
                }),
                read_only: true,
            },
            ToolSchema {
                name: "docs_search".into(),
                description: "Offline Context7: search built-in and local Markdown reference docs (vllm, docker, linux-network, linux-storage, ssh-ops, etc.).".into(),
                parameters: json!({
                    "type": "object",
                    "properties": {
                        "query": {"type": "string", "description": "Keywords to search"},
                        "limit": {"type": "integer", "description": "Max hits (default 5)"}
                    },
                    "required": ["query"]
                }),
                read_only: true,
            },
            ToolSchema {
                name: "docs_read".into(),
                description: "Offline Context7: read full content of a doc by its id (from docs_search).".into(),
                parameters: json!({
                    "type": "object",
                    "properties": {
                        "id": {"type": "string", "description": "Document id (e.g. 'vllm', 'linux-storage')"}
                    },
                    "required": ["id"]
                }),
                read_only: true,
            },
            ToolSchema {
                name: "load_skill".into(),
                description: "Load full instructions of a discovered SKILL.md by name.".into(),
                parameters: json!({
                    "type": "object",
                    "properties": {
                        "name": {"type": "string", "description": "Skill name (e.g. 'linux-net-debug', 'llm-ops-vllm')"}
                    },
                    "required": ["name"]
                }),
                read_only: true,
            },
        ];

        if self.allow_write {
            list.push(ToolSchema {
                name: "write".into(),
                description: "Create or overwrite a file inside the workspace.".into(),
                parameters: json!({
                    "type": "object",
                    "properties": {
                        "path": {"type": "string"},
                        "content": {"type": "string"}
                    },
                    "required": ["path", "content"]
                }),
                read_only: false,
            });
            list.push(ToolSchema {
                name: "edit".into(),
                description: "Replace an exact target substring with replacement inside a workspace file.".into(),
                parameters: json!({
                    "type": "object",
                    "properties": {
                        "path": {"type": "string"},
                        "target": {"type": "string"},
                        "replacement": {"type": "string"}
                    },
                    "required": ["path", "target", "replacement"]
                }),
                read_only: false,
            });
        }

        if self.allow_bash {
            list.push(ToolSchema {
                name: "bash".into(),
                description: "Execute a shell/bash command (timeout <= 30s; destructive commands blocked).".into(),
                parameters: json!({
                    "type": "object",
                    "properties": {
                        "command": {"type": "string"},
                        "timeout_s": {"type": "integer", "description": "Timeout seconds (default 15, max 30)"}
                    },
                    "required": ["command"]
                }),
                read_only: false,
            });
            list.push(ToolSchema {
                name: "ssh_exec".into(),
                description: "Run a remote command via ssh (or sshpass -e when SSHPASS env var is set).".into(),
                parameters: json!({
                    "type": "object",
                    "properties": {
                        "host": {"type": "string", "description": "user@host or host"},
                        "port": {"type": "integer", "description": "SSH port (default 22)"},
                        "command": {"type": "string", "description": "Remote shell command to execute"}
                    },
                    "required": ["host", "command"]
                }),
                read_only: false,
            });
        }
        list
    }

    fn resolve_workspace_path(&self, raw: &str, must_stay_inside: bool) -> Result<PathBuf, String> {
        let p = Path::new(raw);
        let joined = if p.is_absolute() {
            p.to_path_buf()
        } else {
            self.workdir.join(p)
        };
        if must_stay_inside {
            let root = self
                .workdir
                .canonicalize()
                .unwrap_or_else(|_| self.workdir.clone());
            // Normalize parent for non-existent write targets
            let check_target = if joined.exists() {
                joined.canonicalize().map_err(|e| e.to_string())?
            } else {
                let parent = joined.parent().unwrap_or(&self.workdir);
                let canon_parent = parent
                    .canonicalize()
                    .unwrap_or_else(|_| parent.to_path_buf());
                canon_parent.join(joined.file_name().unwrap_or_default())
            };
            if !check_target.starts_with(&root) {
                return Err(format!(
                    "path escapes workspace boundary: {} (root: {})",
                    joined.display(),
                    root.display()
                ));
            }
        }
        Ok(joined)
    }

    pub async fn execute(&self, name: &str, args: &Value) -> ToolResult {
        let mut res = match name {
            "read" => self.tool_read(args),
            "write" => self.tool_write(args),
            "edit" => self.tool_edit(args),
            "grep" => self.tool_grep(args),
            "find" => self.tool_find(args),
            "net_probe" => self.tool_net_probe(args),
            "docs_search" => self.tool_docs_search(args),
            "docs_read" => self.tool_docs_read(args),
            "load_skill" => self.tool_load_skill(args),
            "bash" => self.tool_bash(args).await,
            "ssh_exec" => self.tool_ssh_exec(args).await,
            _ => ToolResult {
                ok: false,
                output: format!("unknown tool: {name}"),
            },
        };
        res.output = truncate_output(&redact_secrets(&res.output), 6000);
        res
    }

    fn tool_read(&self, args: &Value) -> ToolResult {
        let raw = args["path"].as_str().unwrap_or("").trim();
        if raw.is_empty() {
            return ToolResult { ok: false, output: "path is required".into() };
        }
        let path = match self.resolve_workspace_path(raw, false) {
            Ok(p) => p,
            Err(e) => return ToolResult { ok: false, output: e },
        };
        let Ok(content) = fs::read_to_string(&path) else {
            return ToolResult { ok: false, output: format!("cannot read file: {}", path.display()) };
        };
        let lines: Vec<&str> = content.lines().collect();
        let start = args["start_line"].as_u64().unwrap_or(1).max(1) as usize;
        let end = args["end_line"].as_u64().unwrap_or((start + 199) as u64) as usize;
        let slice_start = (start - 1).min(lines.len());
        let slice_end = end.min(lines.len());
        let mut out = format!("File: {} (total {} lines, showing {}-{})\n", path.display(), lines.len(), start, slice_end);
        for (i, ln) in lines[slice_start..slice_end].iter().enumerate() {
            out.push_str(&format!("{}: {}\n", slice_start + i + 1, ln));
        }
        ToolResult { ok: true, output: out }
    }

    fn tool_write(&self, args: &Value) -> ToolResult {
        if !self.allow_write {
            return ToolResult { ok: false, output: "write tool is disabled (allow_write=false)".into() };
        }
        let raw = args["path"].as_str().unwrap_or("").trim();
        let content = args["content"].as_str().unwrap_or("");
        let path = match self.resolve_workspace_path(raw, true) {
            Ok(p) => p,
            Err(e) => return ToolResult { ok: false, output: e },
        };
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        match fs::write(&path, content) {
            Ok(_) => ToolResult { ok: true, output: format!("wrote {} bytes to {}", content.len(), path.display()) },
            Err(e) => ToolResult { ok: false, output: format!("write failed: {e}") },
        }
    }

    fn tool_edit(&self, args: &Value) -> ToolResult {
        if !self.allow_write {
            return ToolResult { ok: false, output: "edit tool is disabled (allow_write=false)".into() };
        }
        let raw = args["path"].as_str().unwrap_or("").trim();
        let target = args["target"].as_str().unwrap_or("");
        let replacement = args["replacement"].as_str().unwrap_or("");
        if target.is_empty() {
            return ToolResult { ok: false, output: "target must not be empty".into() };
        }
        let path = match self.resolve_workspace_path(raw, true) {
            Ok(p) => p,
            Err(e) => return ToolResult { ok: false, output: e },
        };
        let Ok(content) = fs::read_to_string(&path) else {
            return ToolResult { ok: false, output: format!("cannot read: {}", path.display()) };
        };
        if !content.contains(target) {
            return ToolResult { ok: false, output: "target substring not found in file".into() };
        }
        let updated = content.replacen(target, replacement, 1);
        match fs::write(&path, updated) {
            Ok(_) => ToolResult { ok: true, output: format!("edited {}", path.display()) },
            Err(e) => ToolResult { ok: false, output: format!("edit write failed: {e}") },
        }
    }

    fn tool_grep(&self, args: &Value) -> ToolResult {
        let pat_str = args["pattern"].as_str().unwrap_or("");
        if pat_str.is_empty() {
            return ToolResult { ok: false, output: "pattern is required".into() };
        }
        let root_raw = args["path"].as_str().unwrap_or(".");
        let root = match self.resolve_workspace_path(root_raw, false) {
            Ok(p) => p,
            Err(e) => return ToolResult { ok: false, output: e },
        };
        let re = Regex::new(pat_str).ok();
        let mut hits = Vec::new();
        for entry in WalkDir::new(&root).max_depth(6).into_iter().filter_entry(|e| {
            let n = e.file_name().to_str().unwrap_or("");
            !matches!(n, ".git" | "node_modules" | "target" | ".mini-harness")
        }) {
            let Ok(e) = entry else { continue };
            if !e.file_type().is_file() {
                continue;
            }
            if let Ok(text) = fs::read_to_string(e.path()) {
                for (idx, line) in text.lines().enumerate() {
                    let matched = match &re {
                        Some(r) => r.is_match(line),
                        None => line.contains(pat_str),
                    };
                    if matched {
                        hits.push(format!("{}:{}: {}", e.path().display(), idx + 1, line.trim()));
                        if hits.len() >= 60 {
                            break;
                        }
                    }
                }
            }
            if hits.len() >= 60 {
                break;
            }
        }
        if hits.is_empty() {
            ToolResult { ok: true, output: "no matches found".into() }
        } else {
            ToolResult { ok: true, output: hits.join("\n") }
        }
    }

    fn tool_find(&self, args: &Value) -> ToolResult {
        let root_raw = args["path"].as_str().unwrap_or(".");
        let query = args["query"].as_str().unwrap_or("").to_lowercase();
        let root = match self.resolve_workspace_path(root_raw, false) {
            Ok(p) => p,
            Err(e) => return ToolResult { ok: false, output: e },
        };
        let mut files = Vec::new();
        for entry in WalkDir::new(&root).max_depth(5).into_iter().filter_entry(|e| {
            let n = e.file_name().to_str().unwrap_or("");
            !matches!(n, ".git" | "node_modules" | "target" | ".mini-harness")
        }) {
            let Ok(e) = entry else { continue };
            if !e.file_type().is_file() {
                continue;
            }
            let rel = e.path().strip_prefix(&root).unwrap_or(e.path());
            let rel_s = rel.display().to_string();
            if query.is_empty() || rel_s.to_lowercase().contains(&query) {
                files.push(rel_s);
                if files.len() >= 150 {
                    break;
                }
            }
        }
        ToolResult {
            ok: true,
            output: if files.is_empty() {
                "no files found".into()
            } else {
                files.join("\n")
            },
        }
    }

    fn tool_net_probe(&self, args: &Value) -> ToolResult {
        let targets: Vec<String> = args["targets"]
            .as_array()
            .map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect())
            .unwrap_or_default();
        let proxy_env: Vec<String> = ["HTTP_PROXY", "HTTPS_PROXY", "NO_PROXY", "http_proxy", "https_proxy", "no_proxy"]
            .iter()
            .filter_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty()).map(|v| format!("{k}={v}")))
            .collect();
        let mut results = Vec::new();
        for raw in targets {
            let host_port = normalize_host_port(&raw);
            let started = Instant::now();
            match host_port.to_socket_addrs() {
                Ok(mut addrs) => {
                    if let Some(addr) = addrs.next() {
                        match std::net::TcpStream::connect_timeout(&addr, Duration::from_secs(3)) {
                            Ok(_) => {
                                let ms = (started.elapsed().as_secs_f64() * 1000.0 * 10.0).round() / 10.0;
                                results.push(json!({"target": raw, "addr": addr.to_string(), "ok": true, "latency_ms": ms}));
                            }
                            Err(e) => {
                                results.push(json!({"target": raw, "addr": addr.to_string(), "ok": false, "error": e.to_string()}));
                            }
                        }
                    } else {
                        results.push(json!({"target": raw, "ok": false, "error": "DNS returned no addresses"}));
                    }
                }
                Err(e) => {
                    results.push(json!({"target": raw, "ok": false, "error": format!("DNS error: {e}")}));
                }
            }
        }
        let out = json!({"proxy_env": proxy_env, "probes": results});
        ToolResult {
            ok: true,
            output: serde_json::to_string_pretty(&out).unwrap_or_default(),
        }
    }

    fn tool_docs_search(&self, args: &Value) -> ToolResult {
        let query = args["query"].as_str().unwrap_or("");
        let limit = args["limit"].as_u64().unwrap_or(5).clamp(1, 15) as usize;
        let hits = self.docs.search(query, limit);
        ToolResult {
            ok: true,
            output: serde_json::to_string_pretty(&hits).unwrap_or_default(),
        }
    }

    fn tool_docs_read(&self, args: &Value) -> ToolResult {
        let id = args["id"].as_str().unwrap_or("");
        match self.docs.get(id) {
            Some(doc) => ToolResult {
                ok: true,
                output: format!("# {} ({})\n\n{}", doc.title, doc.source, doc.content),
            },
            None => ToolResult {
                ok: false,
                output: format!("doc not found: {id}"),
            },
        }
    }

    fn tool_load_skill(&self, args: &Value) -> ToolResult {
        let name = args["name"].as_str().unwrap_or("");
        match self.skills.get(name) {
            Some(sk) => ToolResult {
                ok: true,
                output: format!("# Skill: {} ({})\n\n{}", sk.name, sk.source, sk.body),
            },
            None => ToolResult {
                ok: false,
                output: format!("skill not found: {name}"),
            },
        }
    }

    async fn tool_bash(&self, args: &Value) -> ToolResult {
        if !self.allow_bash {
            return ToolResult {
                ok: false,
                output: "bash is disabled by default; enable via --allow-bash or /bash on".into(),
            };
        }
        let cmd = args["command"].as_str().unwrap_or("").trim();
        if cmd.is_empty() {
            return ToolResult { ok: false, output: "command is required".into() };
        }
        if is_dangerous_command(cmd) {
            return ToolResult { ok: false, output: format!("blocked dangerous command: {cmd}") };
        }
        let timeout_s = args["timeout_s"].as_u64().unwrap_or(15).clamp(1, 30);
        let mut proc = if cfg!(windows) {
            let mut c = Command::new("powershell");
            c.args(["-NoProfile", "-Command", cmd]);
            c
        } else {
            let mut c = Command::new("sh");
            c.args(["-c", cmd]);
            c
        };
        proc.current_dir(&self.workdir);
        match tokio::time::timeout(Duration::from_secs(timeout_s), proc.output()).await {
            Ok(Ok(out)) => {
                let code = out.status.code().unwrap_or(-1);
                let stdout = String::from_utf8_lossy(&out.stdout);
                let stderr = String::from_utf8_lossy(&out.stderr);
                let mut text = format!("$ {cmd}\nexit_code: {code}\n");
                if !stdout.trim().is_empty() {
                    text.push_str(&format!("--- stdout ---\n{stdout}\n"));
                }
                if !stderr.trim().is_empty() {
                    text.push_str(&format!("--- stderr ---\n{stderr}\n"));
                }
                ToolResult { ok: code == 0, output: text }
            }
            Ok(Err(e)) => ToolResult { ok: false, output: format!("spawn failed: {e}") },
            Err(_) => ToolResult { ok: false, output: format!("command timed out (>{timeout_s}s)") },
        }
    }

    async fn tool_ssh_exec(&self, args: &Value) -> ToolResult {
        if !self.allow_bash {
            return ToolResult {
                ok: false,
                output: "ssh_exec requires --allow-bash (or /bash on)".into(),
            };
        }
        let host = args["host"].as_str().unwrap_or("").trim();
        let remote_cmd = args["command"].as_str().unwrap_or("").trim();
        let port = args["port"].as_u64().unwrap_or(22).to_string();
        if host.is_empty() || remote_cmd.is_empty() {
            return ToolResult { ok: false, output: "host and command are required".into() };
        }
        if is_dangerous_command(remote_cmd) {
            return ToolResult { ok: false, output: format!("blocked dangerous remote command: {remote_cmd}") };
        }
        let use_sshpass = std::env::var("SSHPASS").is_ok_and(|v| !v.is_empty());
        let mut c = if use_sshpass {
            let mut cmd = Command::new("sshpass");
            cmd.args([
                "-e", "ssh", "-p", &port,
                "-o", "StrictHostKeyChecking=no",
                "-o", "ConnectTimeout=5",
                host, remote_cmd,
            ]);
            cmd
        } else {
            let mut cmd = Command::new("ssh");
            cmd.args([
                "-p", &port,
                "-o", "BatchMode=yes",
                "-o", "StrictHostKeyChecking=no",
                "-o", "ConnectTimeout=5",
                host, remote_cmd,
            ]);
            cmd
        };
        match tokio::time::timeout(Duration::from_secs(20), c.output()).await {
            Ok(Ok(out)) => {
                let code = out.status.code().unwrap_or(-1);
                let stdout = String::from_utf8_lossy(&out.stdout);
                let stderr = String::from_utf8_lossy(&out.stderr);
                ToolResult {
                    ok: code == 0,
                    output: format!("ssh {host}:{port} exit={code}\n{stdout}{stderr}"),
                }
            }
            Ok(Err(e)) => ToolResult { ok: false, output: format!("ssh failed: {e}") },
            Err(_) => ToolResult { ok: false, output: "ssh command timed out (>20s)".into() },
        }
    }
}

fn normalize_host_port(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix("http://") {
        let host = rest.split('/').next().unwrap_or(rest);
        if host.contains(':') { host.to_string() } else { format!("{host}:80") }
    } else if let Some(rest) = trimmed.strip_prefix("https://") {
        let host = rest.split('/').next().unwrap_or(rest);
        if host.contains(':') { host.to_string() } else { format!("{host}:443") }
    } else {
        trimmed.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_secrets_and_blocks_dangerous_commands() {
        let cleaned = redact_secrets("api_key=sk-abcdef1234567890 Authorization: Bearer topsecret");
        assert!(!cleaned.contains("sk-abcdef1234567890"));
        assert!(!cleaned.contains("topsecret"));
        assert!(is_dangerous_command("rm -rf /"));
        assert!(!is_dangerous_command("ls -la /data"));
    }
}
