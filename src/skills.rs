use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Skill {
    pub name: String,
    pub description: String,
    pub source: String,
    pub body: String,
}

const BUILTIN_SKILLS: &[(&str, &str)] = &[
    (
        "builtin:linux-net-debug",
        include_str!("../skills/linux-net-debug/SKILL.md"),
    ),
    (
        "builtin:llm-ops-vllm",
        include_str!("../skills/llm-ops-vllm/SKILL.md"),
    ),
    (
        "builtin:ssh-remote-ops",
        include_str!("../skills/ssh-remote-ops/SKILL.md"),
    ),
];

#[derive(Debug, Clone)]
pub struct SkillRegistry {
    skills: BTreeMap<String, Skill>,
}

impl SkillRegistry {
    /// Discover Pi-style `SKILL.md` files from built-ins + workspace + home + `/opt/mini-harness/skills`.
    pub fn discover(workdir: &Path, extra_dirs: &[PathBuf]) -> Self {
        let mut skills = BTreeMap::new();
        for (src, raw) in BUILTIN_SKILLS {
            if let Some(sk) = parse_skill_md(raw, src) {
                skills.insert(sk.name.clone(), sk);
            }
        }

        let mut roots: Vec<PathBuf> = vec![
            PathBuf::from("/opt/mini-harness/skills"),
            workdir.join("skills"),
            workdir.join(".mini-harness").join("skills"),
        ];
        if let Ok(home) = std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")) {
            let h = PathBuf::from(home);
            roots.push(h.join(".mini-harness").join("skills"));
            roots.push(h.join(".pi").join("agent").join("skills"));
        }
        roots.extend(extra_dirs.iter().cloned());

        for root in roots {
            if !root.is_dir() {
                continue;
            }
            for entry in WalkDir::new(&root).max_depth(3).into_iter().flatten() {
                if entry.file_type().is_file()
                    && entry.file_name() == "SKILL.md"
                    && let Ok(raw) = std::fs::read_to_string(entry.path())
                {
                    let src = entry.path().display().to_string();
                    if let Some(sk) = parse_skill_md(&raw, &src) {
                        skills.insert(sk.name.clone(), sk);
                    }
                }
            }
        }

        Self { skills }
    }

    pub fn list(&self) -> Vec<&Skill> {
        self.skills.values().collect()
    }

    pub fn get(&self, name: &str) -> Option<&Skill> {
        self.skills.get(name)
    }

    /// Compact summary injected into the system prompt (Pi progressive-disclosure pattern).
    pub fn prompt_index(&self) -> String {
        if self.skills.is_empty() {
            return String::new();
        }
        let mut out = String::from("## Available Skills (call `load_skill` when relevant)\n");
        for sk in self.skills.values() {
            out.push_str(&format!("- `{}`: {}\n", sk.name, sk.description));
        }
        out
    }
}

pub fn parse_skill_md(raw: &str, source: &str) -> Option<Skill> {
    let trimmed = raw.trim_start();
    if !trimmed.starts_with("---") {
        return None;
    }
    let rest = &trimmed[3..];
    let end_idx = rest.find("\n---")?;
    let front = &rest[..end_idx];
    let body = rest[end_idx + 4..].trim().to_string();

    let mut name = String::new();
    let mut description = String::new();
    for line in front.lines() {
        let l = line.trim();
        if let Some(v) = l.strip_prefix("name:") {
            name = v.trim().trim_matches('"').trim_matches('\'').to_string();
        } else if let Some(v) = l.strip_prefix("description:") {
            description = v.trim().trim_matches('"').trim_matches('\'').to_string();
        }
    }
    if name.is_empty() {
        return None;
    }
    Some(Skill {
        name,
        description,
        source: source.to_string(),
        body,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovers_builtin_skills() {
        let reg = SkillRegistry::discover(Path::new("."), &[]);
        assert!(reg.get("linux-net-debug").is_some());
        assert!(reg.get("llm-ops-vllm").is_some());
        assert!(reg.get("ssh-remote-ops").is_some());
    }
}
