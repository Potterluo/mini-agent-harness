//! Pi-style append-only JSONL session persistence.

use crate::domain::Message;
use anyhow::Result;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionMeta {
    pub id: String,
    pub title: String,
    pub updated_at: String,
    pub message_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SessionLine {
    pub ts: String,
    pub message: Message,
}

#[derive(Debug, Clone)]
pub struct SessionStore {
    root: PathBuf,
}

impl SessionStore {
    pub fn new(root: PathBuf) -> Self {
        let _ = fs::create_dir_all(&root);
        Self { root }
    }

    pub fn safe_id(raw: &str) -> String {
        let cleaned: String = raw
            .trim()
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .take(48)
            .collect();
        if cleaned.is_empty() {
            "default".into()
        } else {
            cleaned
        }
    }

    fn path_for(&self, id: &str) -> PathBuf {
        self.root.join(format!("{}.jsonl", Self::safe_id(id)))
    }

    pub fn append(&self, id: &str, msg: &Message) -> Result<()> {
        fs::create_dir_all(&self.root)?;
        let path = self.path_for(id);
        let mut f = OpenOptions::new().create(true).append(true).open(path)?;
        let entry = SessionLine {
            ts: Utc::now().to_rfc3339(),
            message: msg.clone(),
        };
        writeln!(f, "{}", serde_json::to_string(&entry)?)?;
        Ok(())
    }

    pub fn load(&self, id: &str) -> Vec<Message> {
        let path = self.path_for(id);
        let Ok(raw) = fs::read_to_string(path) else {
            return Vec::new();
        };
        raw.lines()
            .filter_map(|ln| serde_json::from_str::<SessionLine>(ln).ok())
            .map(|entry| entry.message)
            .collect()
    }

    pub fn delete(&self, id: &str) -> Result<()> {
        let path = self.path_for(id);
        if path.exists() {
            fs::remove_file(path)?;
        }
        Ok(())
    }

    pub fn list(&self) -> Vec<SessionMeta> {
        let Ok(entries) = fs::read_dir(&self.root) else {
            return Vec::new();
        };
        let mut files: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("jsonl"))
            .collect();
        files.sort_by_key(|p| {
            std::cmp::Reverse(
                p.metadata()
                    .and_then(|m| m.modified())
                    .unwrap_or(std::time::SystemTime::UNIX_EPOCH),
            )
        });

        files
            .into_iter()
            .take(30)
            .filter_map(|p| self.read_meta(&p))
            .collect()
    }

    fn read_meta(&self, path: &Path) -> Option<SessionMeta> {
        let id = path.file_stem()?.to_str()?.to_string();
        let raw = fs::read_to_string(path).ok()?;
        let lines: Vec<SessionLine> = raw
            .lines()
            .filter_map(|ln| serde_json::from_str::<SessionLine>(ln).ok())
            .collect();
        let title = lines
            .iter()
            .find(|l| l.message.role == "user" && !l.message.content.trim().is_empty())
            .map(|l| l.message.content.chars().take(36).collect::<String>())
            .unwrap_or_else(|| "New Session".into());
        let updated_at = lines.last().map(|l| l.ts.clone()).unwrap_or_default();
        Some(SessionMeta {
            id,
            title,
            updated_at,
            message_count: lines.len(),
        })
    }
}
