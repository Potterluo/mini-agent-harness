//! Embedded Axum Web GUI server (single-file zero-CDN shadcn/Zinc UI + SSE streaming).

use crate::client::OpenAIClient;
use crate::config::HarnessConfig;
use crate::docs::OfflineDocs;
use crate::domain::HarnessEvent;
use crate::loop_engine::AgentHarness;
use crate::session::SessionStore;
use crate::skills::SkillRegistry;
use crate::tools::ToolBox;
use axum::extract::{Path, Query, State};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{Html, IntoResponse};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{Value, json};
use std::convert::Infallible;
use std::sync::Arc;
use tokio::sync::mpsc;
use tokio_stream::StreamExt;
use tokio_stream::wrappers::ReceiverStream;

const INDEX_HTML: &str = include_str!("web/index.html");

#[derive(Clone)]
struct AppState {
    config: HarnessConfig,
    skills: SkillRegistry,
    docs: OfflineDocs,
    sessions: SessionStore,
}

#[derive(Deserialize)]
struct ProbeReq {
    #[serde(default)]
    base_url: String,
    #[serde(default)]
    model: String,
    #[serde(default)]
    api_key: String,
}

#[derive(Deserialize)]
struct ChatReq {
    message: String,
    #[serde(default = "default_sid")]
    session_id: String,
    #[serde(default)]
    base_url: String,
    #[serde(default)]
    model: String,
    #[serde(default)]
    api_key: String,
    #[serde(default)]
    allow_bash: bool,
    #[serde(default = "default_true")]
    allow_write: bool,
}

fn default_sid() -> String {
    "default".into()
}
fn default_true() -> bool {
    true
}

#[derive(Deserialize)]
struct DocsQuery {
    #[serde(default)]
    q: String,
}

pub async fn serve(config: HarnessConfig, host: &str, port: u16) -> anyhow::Result<()> {
    let skills = SkillRegistry::discover(&config.workdir, &config.extra_skills_dirs);
    let docs = OfflineDocs::load(&config.workdir, &config.extra_docs_dirs);
    let sessions = SessionStore::new(config.sessions_dir.clone());
    let state = Arc::new(AppState {
        config,
        skills,
        docs,
        sessions,
    });

    let app = Router::new()
        .route("/", get(|| async { Html(INDEX_HTML) }))
        .route("/api/status", get(api_status))
        .route("/api/probe", post(api_probe))
        .route("/api/sessions", get(api_list_sessions))
        .route("/api/sessions/{id}", get(api_get_session))
        .route("/api/sessions/{id}", delete(api_delete_session))
        .route("/api/docs/search", get(api_docs_search))
        .route("/api/chat/stream", post(api_chat_stream))
        .with_state(state);

    let addr = format!("{host}:{port}");
    println!("mini-harness Web GUI listening on http://{addr}");
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    axum::serve(listener, app).await?;
    Ok(())
}

async fn api_status(State(st): State<Arc<AppState>>) -> Json<Value> {
    let tb = ToolBox {
        workdir: st.config.workdir.clone(),
        skills: st.skills.clone(),
        docs: st.docs.clone(),
        allow_bash: st.config.allow_bash,
        allow_write: st.config.allow_write,
    };
    Json(json!({
        "version": env!("CARGO_PKG_VERSION"),
        "workdir": st.config.workdir.display().to_string(),
        "base_url": st.config.base_url,
        "model": st.config.model,
        "mock_mode": st.config.mock_mode,
        "allow_bash": st.config.allow_bash,
        "allow_write": st.config.allow_write,
        "tools": tb.schemas(),
        "skills": st.skills.list(),
        "docs": st.docs.list().into_iter().map(|d| json!({"id": d.id, "title": d.title, "source": d.source})).collect::<Vec<_>>(),
    }))
}

async fn api_probe(State(st): State<Arc<AppState>>, Json(req): Json<ProbeReq>) -> Json<Value> {
    let base_url = if req.base_url.trim().is_empty() {
        st.config.base_url.clone()
    } else {
        req.base_url.trim().to_string()
    };
    let model = if req.model.trim().is_empty() {
        st.config.model.clone()
    } else {
        req.model.trim().to_string()
    };
    let api_key = if req.api_key.is_empty() {
        st.config.api_key.clone()
    } else {
        req.api_key
    };
    if st.config.mock_mode && req.base_url.trim().is_empty() {
        return Json(json!({
            "connected": true,
            "message": format!("mock mode connected ({model})"),
            "latency_ms": 1.0,
            "tool_calling_ok": true
        }));
    }
    let client = OpenAIClient::new(base_url, model, api_key, st.config.no_proxy);
    let rep = client.probe(true).await;
    Json(serde_json::to_value(rep).unwrap_or_else(|_| json!({"connected": false})))
}

async fn api_list_sessions(State(st): State<Arc<AppState>>) -> Json<Value> {
    Json(json!({"sessions": st.sessions.list()}))
}

async fn api_get_session(State(st): State<Arc<AppState>>, Path(id): Path<String>) -> Json<Value> {
    let msgs: Vec<Value> = st
        .sessions
        .load(&id)
        .into_iter()
        .filter(|m| m.role == "user" || (m.role == "assistant" && !m.content.trim().is_empty()))
        .map(|m| json!({"role": m.role, "content": m.content}))
        .collect();
    Json(json!({"id": SessionStore::safe_id(&id), "messages": msgs}))
}

async fn api_delete_session(State(st): State<Arc<AppState>>, Path(id): Path<String>) -> Json<Value> {
    let _ = st.sessions.delete(&id);
    Json(json!({"ok": true}))
}

async fn api_docs_search(State(st): State<Arc<AppState>>, Query(q): Query<DocsQuery>) -> Json<Value> {
    let hits = st.docs.search(&q.q, 8);
    Json(json!({"hits": hits}))
}

async fn api_chat_stream(
    State(st): State<Arc<AppState>>,
    Json(req): Json<ChatReq>,
) -> impl IntoResponse {
    let mut cfg = st.config.clone();
    if !req.base_url.trim().is_empty() {
        cfg.base_url = req.base_url.trim().to_string();
        cfg.mock_mode = false;
    }
    if !req.model.trim().is_empty() {
        cfg.model = req.model.trim().to_string();
    }
    if !req.api_key.is_empty() {
        cfg.api_key = req.api_key;
    }
    cfg.allow_bash = req.allow_bash;
    cfg.allow_write = req.allow_write;

    let tb = ToolBox {
        workdir: cfg.workdir.clone(),
        skills: st.skills.clone(),
        docs: st.docs.clone(),
        allow_bash: cfg.allow_bash,
        allow_write: cfg.allow_write,
    };
    let sessions = st.sessions.clone();
    let sid = req.session_id;
    let user_msg = req.message;

    let (tx, rx) = mpsc::channel::<HarnessEvent>(64);
    tokio::spawn(async move {
        let mut harness = AgentHarness::new(cfg, tb, sessions);
        harness
            .run_turn(&sid, &user_msg, |ev| {
                let _ = tx.try_send(ev);
            })
            .await;
    });

    let stream = ReceiverStream::new(rx).map(|ev| {
        let data = serde_json::to_string(&ev).unwrap_or_else(|_| "{}".into());
        Ok::<Event, Infallible>(Event::default().data(data))
    });
    Sse::new(stream).keep_alive(KeepAlive::default())
}
