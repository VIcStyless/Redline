use crate::tweaks::Plan;
use crate::util::*;
use serde::{Deserialize, Serialize};

pub const DEFAULT_MODEL: &str = "openai/gpt-oss-120b";

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Config {
    #[serde(default)]
    pub groq_key: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub plan: Option<Plan>,
    #[serde(default)]
    pub reduce_motion: bool,
}

fn path() -> std::path::PathBuf {
    config_dir().join("config.json")
}

pub fn load() -> Config {
    let mut c: Config = read(path()).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    if c.model.is_empty() {
        c.model = DEFAULT_MODEL.into();
    }
    if c.groq_key.is_empty() {
        if let Ok(k) = std::env::var("GROQ_API_KEY") {
            c.groq_key = k;
        }
    }
    c
}

pub fn save(c: &Config) -> Result<(), String> {
    // 0600: the file holds the Groq API key.
    write_atomic(&path(), serde_json::to_string_pretty(c).map_err(|e| e.to_string())?.as_bytes(), 0o600).map_err(|e| e.to_string())
}
