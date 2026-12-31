# mini-agent-harness v2.0 (Rust)

A compact, Pi-inspired, single-binary offline Agent Harness built in **Rust** for air-gapped customer servers (`linux/amd64`, `linux/arm64`, Windows).

No Python venv, no Node.js runtime, no MCP bloat, no external CDN. One binary gives you:
- **Pi-inspired Core + Ops Tools**: `read`, `write`, `edit`, `bash`, `grep`, `find`, `net_probe`, `ssh_exec` (`sshpass -e`), `docs_search`, `docs_read`, `load_skill`
- **Built-in Offline Context7**: embedded + local Markdown docs index (`vllm`, `docker`, `linux-network`, `linux-storage`, `ssh-ops`, plus any `.md` dropped into `./docs-pack` or `~/.mini-harness/docs`)
- **Native `SKILL.md` Support**: progressive-disclosure skill discovery from built-in, `./skills`, `~/.mini-harness/skills`, `~/.pi/agent/skills`, and `/opt/mini-harness/skills`
- **Rich Streaming CLI & Embedded Web GUI**: ANSI boxed terminal REPL (`/help`, `/new`, `/tools`, `/skills`, `/docs`, `/bash on|off`, `/probe`, `/sessions`) + zero-CDN shadcn/Zinc Web GUI (`mini-harness serve --port 8080`) with SSE 60fps typewriter and syntax highlighting
- **Safe by Default**: `bash` & `ssh_exec` disabled by default (`--allow-bash` or `/bash on` to enable), destructive commands blocked, secrets redacted, automatic fallback when LLM server disables Tool Calling
- **Multi-Arch Ops Docker Image**: `linux/amd64` + `linux/arm64` with `sshpass`, `openssh-client`, `curl`, `dig`, `nc`, `socat`, `nmap`, `tcpdump`, `redis-tools`, `postgresql-client`, `sqlite3`, `htop`, `strace`, `tmux`, `jq`

## Quick Start

### 1. Build & Run Locally

```bash
cargo build --release

# Interactive Rich CLI
./target/release/mini-harness \
  --base-url http://127.0.0.1:8000/v1 \
  --model Qwen2.5-72B-Instruct

# One-shot question (or --mock for offline demo)
./target/release/mini-harness --mock --ask "vLLM tool calling flags"

# Embedded Web GUI (zero-CDN single binary)
./target/release/mini-harness serve --host 0.0.0.0 --port 8080

# Search Offline Context7 docs directly
./target/release/mini-harness docs "nfs nconnect"
```

### 2. Docker Ops Toolbox (amd64 / arm64)

```bash
docker build -t mini-harness:2.0 .

# Interactive CLI with host network & workspace mount
docker run --rm -it --network host \
  -v $(pwd):/workspace \
  -e OPENAI_BASE_URL=http://127.0.0.1:8000/v1 \
  -e OPENAI_MODEL=Qwen2.5-72B-Instruct \
  mini-harness:2.0 --allow-bash

# Web GUI
docker run --rm -it -p 8080:8080 \
  -v $(pwd):/workspace \
  -e OPENAI_BASE_URL=http://host.docker.internal:8000/v1 \
  -e OPENAI_MODEL=Qwen2.5-72B-Instruct \
  mini-harness:2.0 serve --host 0.0.0.0 --port 8080
```

## Architecture (10 Files, ~1,500 Lines of Rust)

| File | Responsibility |
| :--- | :--- |
| `src/domain.rs` | Core types: `Message`, `ToolCall`, `ToolSchema`, `ToolTrace`, `HarnessEvent` |
| `src/config.rs` | Config & env vars (`OPENAI_BASE_URL`, `OPENAI_MODEL`, `OPENAI_API_KEY`) |
| `src/client.rs` | OpenAI-compatible SSE streaming client (`reqwest` + `rustls`, proxy-bypass) |
| `src/skills.rs` | Pi-style `SKILL.md` multi-root discovery & YAML frontmatter parser |
| `src/docs.rs` | Offline Context7 embedded + local Markdown index & keyword scorer |
| `src/session.rs` | Append-only JSONL session store (`list`, `load`, `append`, `delete`) |
| `src/tools.rs` | Core 4 Pi tools + ops tools (`net_probe`, `ssh_exec`, `docs_*`, `load_skill`) + guardrails |
| `src/loop_engine.rs` | ReAct/tool-calling loop, step budget, circuit breaker, Tool Calling fallback |
| `src/cli_ui.rs` | Rich ANSI streaming CLI & slash commands |
| `src/web.rs` + `src/web/index.html` | Embedded Axum Web GUI with SSE streaming & Offline Docs/Skills browser |
