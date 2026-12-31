mod cli_ui;
mod client;
mod config;
mod docs;
mod domain;
mod loop_engine;
mod session;
mod skills;
mod tools;
mod web;

use clap::{Parser, Subcommand};
use config::HarnessConfig;
use docs::OfflineDocs;
use loop_engine::AgentHarness;
use session::SessionStore;
use skills::SkillRegistry;
use std::path::PathBuf;
use tools::ToolBox;

#[derive(Parser)]
#[command(
    name = "mini-harness",
    version,
    about = "Minimal, portable, Pi-inspired offline Agent Harness in Rust (CLI + Embedded Web GUI + Skills + Offline Context7)"
)]
struct Cli {
    /// OpenAI-compatible base URL (e.g. http://127.0.0.1:8000/v1)
    #[arg(long, env = "OPENAI_BASE_URL")]
    base_url: Option<String>,

    /// Model ID
    #[arg(long, env = "OPENAI_MODEL")]
    model: Option<String>,

    /// API key (optional)
    #[arg(long, env = "OPENAI_API_KEY")]
    api_key: Option<String>,

    /// Workspace directory (defaults to current directory)
    #[arg(long)]
    workdir: Option<PathBuf>,

    /// One-shot question mode
    #[arg(long)]
    ask: Option<String>,

    /// Resume a persisted JSONL session ID
    #[arg(long)]
    resume: Option<String>,

    /// Enable bash & ssh_exec tools (disabled by default for safety)
    #[arg(long)]
    allow_bash: bool,

    /// Disable file write/edit tools (strict read-only mode)
    #[arg(long)]
    read_only: bool,

    /// Run with built-in mock responder (no network/LLM required)
    #[arg(long)]
    mock: bool,

    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Subcommand)]
enum Commands {
    /// Start embedded Web GUI server (zero-CDN single binary)
    Serve {
        #[arg(long, default_value = "127.0.0.1")]
        host: String,
        #[arg(long, default_value_t = 8080)]
        port: u16,
    },
    /// Probe LLM endpoint connectivity & tool calling support
    Probe,
    /// Search built-in Offline Context7 docs
    Docs { query: String },
    /// List discovered SKILL.md skills
    Skills,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    let workdir = cli
        .workdir
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    let mut cfg = HarnessConfig::from_env(workdir);
    if let Some(u) = cli.base_url {
        cfg.base_url = u;
    }
    if let Some(m) = cli.model {
        cfg.model = m;
    }
    if let Some(k) = cli.api_key {
        cfg.api_key = k;
    }
    if cli.allow_bash {
        cfg.allow_bash = true;
    }
    if cli.read_only {
        cfg.allow_write = false;
    }
    cfg.mock_mode = cli.mock;

    match cli.command {
        Some(Commands::Serve { host, port }) => {
            web::serve(cfg, &host, port).await?;
        }
        Some(Commands::Probe) => {
            let client = client::OpenAIClient::new(cfg.base_url, cfg.model, cfg.api_key, cfg.no_proxy);
            let rep = client.probe(true).await;
            println!("{}", serde_json::to_string_pretty(&rep)?);
            if !rep.connected {
                std::process::exit(1);
            }
        }
        Some(Commands::Docs { query }) => {
            let docs = OfflineDocs::load(&cfg.workdir, &cfg.extra_docs_dirs);
            let hits = docs.search(&query, 5);
            println!("{}", serde_json::to_string_pretty(&hits)?);
        }
        Some(Commands::Skills) => {
            let skills = SkillRegistry::discover(&cfg.workdir, &cfg.extra_skills_dirs);
            for sk in skills.list() {
                println!("{:<22} {} ({})", sk.name, sk.description, sk.source);
            }
        }
        None => {
            let skills = SkillRegistry::discover(&cfg.workdir, &cfg.extra_skills_dirs);
            let docs = OfflineDocs::load(&cfg.workdir, &cfg.extra_docs_dirs);
            let sessions = SessionStore::new(cfg.sessions_dir.clone());
            let tb = ToolBox {
                workdir: cfg.workdir.clone(),
                skills,
                docs,
                allow_bash: cfg.allow_bash,
                allow_write: cfg.allow_write,
            };
            let mut harness = AgentHarness::new(cfg, tb, sessions);
            if let Some(q) = cli.ask {
                let sid = cli.resume.unwrap_or_else(|| "oneshot".into());
                let mut printer = cli_ui::make_cli_event_printer();
                harness.run_turn(&sid, &q, &mut printer).await;
            } else {
                cli_ui::run_repl(&mut harness, cli.resume).await?;
            }
        }
    }
    Ok(())
}
