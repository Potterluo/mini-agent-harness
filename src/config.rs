use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct HarnessConfig {
    pub base_url: String,
    pub model: String,
    pub api_key: String,
    pub workdir: PathBuf,
    pub sessions_dir: PathBuf,
    pub extra_skills_dirs: Vec<PathBuf>,
    pub extra_docs_dirs: Vec<PathBuf>,
    pub allow_bash: bool,
    pub allow_write: bool,
    pub no_proxy: bool,
    pub max_steps: usize,
    pub max_tokens: u32,
    pub mock_mode: bool,
}

impl HarnessConfig {
    pub fn from_env(workdir: PathBuf) -> Self {
        let base_url = std::env::var("OPENAI_BASE_URL")
            .or_else(|_| std::env::var("MINI_HARNESS_BASE_URL"))
            .unwrap_or_else(|_| "http://127.0.0.1:8000/v1".into());
        let model = std::env::var("OPENAI_MODEL")
            .or_else(|_| std::env::var("MINI_HARNESS_MODEL"))
            .unwrap_or_else(|_| "default-model".into());
        let api_key = std::env::var("OPENAI_API_KEY")
            .or_else(|_| std::env::var("MINI_HARNESS_API_KEY"))
            .unwrap_or_default();
        let sessions_dir = std::env::var("MINI_HARNESS_SESSIONS_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|_| workdir.join(".mini-harness").join("sessions"));
        let allow_bash = matches!(
            std::env::var("MINI_HARNESS_ALLOW_BASH")
                .unwrap_or_default()
                .to_lowercase()
                .as_str(),
            "1" | "true" | "yes"
        );
        let allow_write = matches!(
            std::env::var("MINI_HARNESS_ALLOW_WRITE")
                .unwrap_or_else(|_| "1".into())
                .to_lowercase()
                .as_str(),
            "1" | "true" | "yes"
        );
        let no_proxy = !matches!(
            std::env::var("MINI_HARNESS_USE_PROXY")
                .unwrap_or_default()
                .to_lowercase()
                .as_str(),
            "1" | "true" | "yes"
        );
        Self {
            base_url,
            model,
            api_key,
            workdir,
            sessions_dir,
            extra_skills_dirs: Vec::new(),
            extra_docs_dirs: Vec::new(),
            allow_bash,
            allow_write,
            no_proxy,
            max_steps: 10,
            max_tokens: 2048,
            mock_mode: false,
        }
    }
}
