use std::collections::HashMap;

pub struct Env {
    vars: HashMap<String, String>,
}

impl Env {
    pub fn from_file(path: &str) -> std::io::Result<Self> {
        let content = std::fs::read_to_string(path)?;
        let vars = content
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .filter_map(|l| l.split_once('='))
            .map(|(k, v)| {
                let k = k.trim();
                let k = k.strip_prefix("export ").unwrap_or(k).trim();
                let v = v.trim().trim_matches(|c| c == '"' || c == '\'');
                (k.to_string(), v.to_string())
            })
            .collect();
        Ok(Self { vars })
    }

    pub fn get(&self, key: &str) -> Option<&String> {
        self.vars.get(key)
    }
}

/// Looks up `key` in the process environment first, then in the `.env` file.
pub fn get(env: &Env, key: &str) -> anyhow::Result<String> {
    std::env::var(key)
        .ok()
        .or_else(|| env.get(key).cloned())
        .ok_or_else(|| anyhow::anyhow!("{key} not set"))
}
