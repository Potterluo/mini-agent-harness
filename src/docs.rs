//! Built-in Offline Context7: embedded + local Markdown documentation index with fast keyword search.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DocEntry {
    pub id: String,
    pub title: String,
    pub source: String,
    pub content: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DocHit {
    pub id: String,
    pub title: String,
    pub score: usize,
    pub snippet: String,
}

const BUILTIN_DOCS: &[(&str, &str)] = &[
    ("vllm", include_str!("../docs-pack/vllm.md")),
    ("docker", include_str!("../docs-pack/docker.md")),
    ("linux-network", include_str!("../docs-pack/linux-network.md")),
    ("linux-storage", include_str!("../docs-pack/linux-storage.md")),
    ("ssh-ops", include_str!("../docs-pack/ssh-ops.md")),
];

#[derive(Debug, Clone)]
pub struct OfflineDocs {
    docs: BTreeMap<String, DocEntry>,
}

impl OfflineDocs {
    pub fn load(workdir: &Path, extra_dirs: &[PathBuf]) -> Self {
        let mut docs = BTreeMap::new();
        for (id, raw) in BUILTIN_DOCS {
            let title = extract_title(raw, id);
            docs.insert(
                (*id).to_string(),
                DocEntry {
                    id: (*id).to_string(),
                    title,
                    source: format!("builtin:{id}.md"),
                    content: (*raw).to_string(),
                },
            );
        }

        let mut dirs: Vec<PathBuf> = vec![
            PathBuf::from("/opt/mini-harness/docs"),
            workdir.join("docs-pack"),
            workdir.join(".mini-harness").join("docs"),
        ];
        if let Ok(home) = std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")) {
            dirs.push(PathBuf::from(home).join(".mini-harness").join("docs"));
        }
        dirs.extend(extra_dirs.iter().cloned());

        for dir in dirs {
            if !dir.is_dir() {
                continue;
            }
            for entry in WalkDir::new(&dir).max_depth(3).into_iter().flatten() {
                if !entry.file_type().is_file() {
                    continue;
                }
                let is_md = entry
                    .path()
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| matches!(e.to_lowercase().as_str(), "md" | "txt"));
                if !is_md {
                    continue;
                }
                if let Ok(raw) = std::fs::read_to_string(entry.path()) {
                    let id = entry
                        .path()
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("doc")
                        .to_lowercase();
                    let title = extract_title(&raw, &id);
                    docs.insert(
                        id.clone(),
                        DocEntry {
                            id,
                            title,
                            source: entry.path().display().to_string(),
                            content: raw,
                        },
                    );
                }
            }
        }

        Self { docs }
    }

    pub fn list(&self) -> Vec<&DocEntry> {
        self.docs.values().collect()
    }

    pub fn get(&self, id: &str) -> Option<&DocEntry> {
        self.docs.get(&id.to_lowercase())
    }

    pub fn search(&self, query: &str, limit: usize) -> Vec<DocHit> {
        let terms: Vec<String> = query
            .to_lowercase()
            .split(|c: char| !c.is_alphanumeric() && c != '-' && c != '_')
            .filter(|t| t.len() >= 2)
            .map(String::from)
            .collect();
        if terms.is_empty() {
            return self
                .docs
                .values()
                .take(limit)
                .map(|d| DocHit {
                    id: d.id.clone(),
                    title: d.title.clone(),
                    score: 1,
                    snippet: d.content.lines().take(4).collect::<Vec<_>>().join("\n"),
                })
                .collect();
        }

        let mut hits: Vec<DocHit> = Vec::new();
        for doc in self.docs.values() {
            let lower_id = doc.id.to_lowercase();
            let lower_title = doc.title.to_lowercase();
            let lower_body = doc.content.to_lowercase();

            let mut score = 0usize;
            for t in &terms {
                if lower_id.contains(t) {
                    score += 8;
                }
                if lower_title.contains(t) {
                    score += 5;
                }
                score += lower_body.matches(t.as_str()).count().min(10);
            }
            if score == 0 {
                continue;
            }
            // Extract best matching lines as snippet
            let matched_lines: Vec<&str> = doc
                .content
                .lines()
                .filter(|ln| {
                    let ll = ln.to_lowercase();
                    terms.iter().any(|t| ll.contains(t.as_str()))
                })
                .take(6)
                .collect();
            let snippet = if matched_lines.is_empty() {
                doc.content.lines().take(4).collect::<Vec<_>>().join("\n")
            } else {
                matched_lines.join("\n")
            };
            hits.push(DocHit {
                id: doc.id.clone(),
                title: doc.title.clone(),
                score,
                snippet,
            });
        }
        hits.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.id.cmp(&b.id)));
        hits.truncate(limit);
        hits
    }
}

fn extract_title(raw: &str, fallback: &str) -> String {
    for line in raw.lines() {
        let t = line.trim();
        if let Some(h) = t.strip_prefix("# ") {
            return h.trim().to_string();
        }
    }
    fallback.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offline_context7_search_finds_vllm_and_nfs() {
        let docs = OfflineDocs::load(Path::new("."), &[]);
        let hits = docs.search("auto-tool-choice vllm", 3);
        assert!(!hits.is_empty());
        assert_eq!(hits[0].id, "vllm");

        let nfs_hits = docs.search("nconnect rsize nfs", 3);
        assert!(!nfs_hits.is_empty());
        assert_eq!(nfs_hits[0].id, "linux-storage");
    }
}
