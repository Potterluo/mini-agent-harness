//! Rich terminal CLI (ANSI boxed header, colored tool traces, streaming tokens, slash commands).

use crate::client::OpenAIClient;
use crate::domain::HarnessEvent;
use crate::loop_engine::AgentHarness;
use std::io::{self, BufRead, Write};
use uuid::Uuid;

const BOLD: &str = "\x1b[1m";
const DIM: &str = "\x1b[2m";
const CYAN: &str = "\x1b[36m";
const GREEN: &str = "\x1b[32m";
const YELLOW: &str = "\x1b[33m";
const RED: &str = "\x1b[31m";
const RESET: &str = "\x1b[0m";

pub fn print_banner(harness: &AgentHarness, sid: &str) {
    let bash = if harness.toolbox.allow_bash {
        format!("{YELLOW}ON (guarded){RESET}")
    } else {
        format!("{GREEN}OFF (read-only safe){RESET}")
    };
    let mode = if harness.config.mock_mode { " [MOCK]" } else { "" };
    println!("{CYAN}┌────────────────────────────────────────────────────────────────────┐{RESET}");
    println!("{CYAN}│{RESET} {BOLD}mini-harness v2.0.0{RESET} (Rust · Pi-inspired Offline Agent){mode}");
    println!("{CYAN}│{RESET} Endpoint : {}   Model: {GREEN}{}{RESET}", harness.config.base_url, harness.config.model);
    println!(
        "{CYAN}│{RESET} Tools    : {}   Skills: {}   Offline Docs: {}   Bash: {}",
        harness.toolbox.schemas().len(),
        harness.toolbox.skills.list().len(),
        harness.toolbox.docs.list().len(),
        bash
    );
    println!("{CYAN}│{RESET} Session  : {DIM}{sid}{RESET}");
    println!("{CYAN}│{RESET} {DIM}Commands : /help  /new  /tools  /skills  /docs <q>  /bash on|off  /probe  /exit{RESET}");
    println!("{CYAN}└────────────────────────────────────────────────────────────────────┘{RESET}");
}

pub fn make_cli_event_printer() -> impl FnMut(HarnessEvent) {
    let mut streamed = false;
    move |ev: HarnessEvent| match ev {
        HarnessEvent::ToolStart { step, tool, .. } => {
            if streamed {
                println!();
                streamed = false;
            }
            println!("  {DIM}⏳ [step {step}] running {CYAN}{tool}{RESET}{DIM} ...{RESET}");
            let _ = io::stdout().flush();
        }
        HarnessEvent::ToolDone { trace } => {
            let mark = if trace.ok {
                format!("{GREEN}✓{RESET}")
            } else {
                format!("{RED}✗{RESET}")
            };
            println!(
                "  {mark} {BOLD}{}{RESET} {DIM}({}ms){RESET}",
                trace.tool, trace.duration_ms
            );
            let _ = io::stdout().flush();
        }
        HarnessEvent::Delta { content } => {
            if !streamed {
                println!();
                streamed = true;
            }
            print!("{content}");
            let _ = io::stdout().flush();
        }
        HarnessEvent::Fallback { mode } => {
            println!("  {YELLOW}⚡ Tool Calling unavailable; switched to {mode} fallback{RESET}");
        }
        HarnessEvent::Error { message } => {
            println!("\n{RED}✗ {message}{RESET}");
        }
        HarnessEvent::Done { .. } => {
            if streamed {
                println!("\n");
                streamed = false;
            }
        }
    }
}

pub async fn run_repl(harness: &mut AgentHarness, initial_session: Option<String>) -> anyhow::Result<()> {
    let mut sid = initial_session.unwrap_or_else(|| format!("s_{}", &Uuid::new_v4().to_string()[..8]));
    print_banner(harness, &sid);

    let stdin = io::stdin();
    let mut lines = stdin.lock().lines();
    loop {
        print!("{CYAN}harness>{RESET} ");
        let _ = io::stdout().flush();
        let Some(Ok(line)) = lines.next() else {
            println!();
            break;
        };
        let input = line.trim();
        if input.is_empty() {
            continue;
        }
        let low = input.to_lowercase();
        if matches!(low.as_str(), "/exit" | "/quit" | "exit" | "quit") {
            break;
        }
        if matches!(low.as_str(), "/help" | "/?") {
            println!("{BOLD}Slash Commands:{RESET}");
            println!("  /new              Start a fresh JSONL session");
            println!("  /sessions         List recent persisted sessions");
            println!("  /tools            List active tools & permissions");
            println!("  /skills           List discovered SKILL.md skills");
            println!("  /docs <query>     Search built-in Offline Context7 docs");
            println!("  /bash [on|off]    Toggle bash & ssh_exec permission");
            println!("  /probe            Check LLM connectivity & tool calling");
            println!("  /exit             Quit");
            continue;
        }
        if low == "/new" || low == "/reset" {
            sid = format!("s_{}", &Uuid::new_v4().to_string()[..8]);
            println!("{GREEN}✓ Started new session: {sid}{RESET}");
            continue;
        }
        if low == "/sessions" {
            for s in harness.sessions.list() {
                println!("  {CYAN}{:<14}{RESET} ({} msgs)  {}", s.id, s.message_count, s.title);
            }
            continue;
        }
        if low == "/tools" {
            for t in harness.toolbox.schemas() {
                let kind = if t.read_only { "read-only" } else { "write/exec" };
                println!("  {GREEN}✓{RESET} {BOLD}{:<16}{RESET} [{kind}]  {DIM}{}{RESET}", t.name, t.description);
            }
            continue;
        }
        if low == "/skills" {
            for sk in harness.toolbox.skills.list() {
                println!("  {CYAN}{:<20}{RESET} {} {DIM}({}){RESET}", sk.name, sk.description, sk.source);
            }
            continue;
        }
        if let Some(q) = input.strip_prefix("/docs") {
            let hits = harness.toolbox.docs.search(q.trim(), 5);
            if hits.is_empty() {
                println!("{YELLOW}No offline docs matched.{RESET}");
            } else {
                for h in hits {
                    println!("  {GREEN}[{}]{RESET} {BOLD}{}{RESET} (score={})\n{DIM}{}{RESET}\n", h.id, h.title, h.score, h.snippet);
                }
            }
            continue;
        }
        if low == "/bash" || low.starts_with("/bash ") {
            let arg = low[5..].trim();
            harness.toolbox.allow_bash = match arg {
                "on" | "1" | "true" => true,
                "off" | "0" | "false" => false,
                _ => !harness.toolbox.allow_bash,
            };
            if harness.toolbox.allow_bash {
                println!("{YELLOW}⚠ Bash & ssh_exec ENABLED (destructive commands blocked, timeout <= 30s).{RESET}");
            } else {
                println!("{GREEN}✓ Bash & ssh_exec DISABLED.{RESET}");
            }
            continue;
        }
        if low == "/probe" {
            let client = OpenAIClient::new(
                harness.config.base_url.clone(),
                harness.config.model.clone(),
                harness.config.api_key.clone(),
                harness.config.no_proxy,
            );
            let rep = client.probe(true).await;
            if rep.connected {
                let lat = rep.latency_ms.map(|m| format!(" ({m}ms)")).unwrap_or_default();
                let tc = match rep.tool_calling_ok {
                    Some(true) => " · tools OK",
                    Some(false) => " · tools unsupported (auto-fallback)",
                    None => "",
                };
                println!("{GREEN}✓ {}{lat}{tc}{RESET}", rep.message);
            } else {
                println!("{RED}✗ {}{RESET}", rep.message);
            }
            continue;
        }

        let mut printer = make_cli_event_printer();
        harness.run_turn(&sid, input, &mut printer).await;
    }
    Ok(())
}
