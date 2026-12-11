//! Typed, validated settings loaded from environment variables (and `.env` in dev).
//! C# analogy: `appsettings.json` + `IOptions<AppSettings>` + `ValidateOnStart()`.
//! Fail fast: a bad config stops the app at startup, not at the first request.

use std::{env, str::FromStr, time::Duration};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogFormat {
    Pretty,
    Json,
}

#[derive(Debug, Clone)]
pub struct Settings {
    pub host: String,
    pub port: u16,
    pub log_format: LogFormat,

    pub mongo_uri: String,
    pub mongo_db: String,
    pub mongo_max_pool_size: u32,
    pub mongo_connect_timeout: Duration,

    /// Accepted values for the `X-API-Key` header. Empty = auth disabled (dev only).
    pub api_keys: Vec<String>,

    pub request_timeout: Duration,
    pub max_body_bytes: usize,
    pub cors_allowed_origins: Vec<String>,
}

#[derive(Debug, thiserror::Error)]
#[error("invalid configuration: {0}")]
pub struct ConfigError(String);

impl Settings {
    pub fn from_env() -> Result<Self, ConfigError> {
        dotenvy::dotenv().ok();

        let s = Self {
            host: var_or("APP_HOST", "127.0.0.1"),
            port: parse_or("APP_PORT", 8080)?,
            log_format: match var_or("LOG_FORMAT", "pretty").to_lowercase().as_str() {
                "json" => LogFormat::Json,
                _ => LogFormat::Pretty,
            },
            mongo_uri: var_or("MONGO_URI", "mongodb://localhost:27017"),
            mongo_db: var_or("MONGO_DB", "user_api"),
            mongo_max_pool_size: parse_or("MONGO_MAX_POOL_SIZE", 50)?,
            mongo_connect_timeout: Duration::from_secs(parse_or("MONGO_CONNECT_TIMEOUT_SECS", 5)?),
            api_keys: list("API_KEYS"),
            request_timeout: Duration::from_secs(parse_or("REQUEST_TIMEOUT_SECS", 15)?),
            max_body_bytes: parse_or("MAX_BODY_BYTES", 64 * 1024)?,
            cors_allowed_origins: list("CORS_ALLOWED_ORIGINS"),
        };
        s.validate()?;
        Ok(s)
    }

    fn validate(&self) -> Result<(), ConfigError> {
        if !self.mongo_uri.starts_with("mongodb://")
            && !self.mongo_uri.starts_with("mongodb+srv://")
        {
            return Err(ConfigError(
                "MONGO_URI must start with mongodb:// or mongodb+srv://".into(),
            ));
        }
        if self.mongo_db.trim().is_empty() {
            return Err(ConfigError("MONGO_DB must not be empty".into()));
        }
        if self.api_keys.iter().any(|k| k.len() < 16) {
            return Err(ConfigError(
                "every API key must be at least 16 characters".into(),
            ));
        }
        Ok(())
    }
}

fn var_or(key: &str, default: &str) -> String {
    env::var(key).unwrap_or_else(|_| default.to_string())
}

fn parse_or<T: FromStr>(key: &str, default: T) -> Result<T, ConfigError> {
    match env::var(key) {
        Ok(v) => v
            .parse()
            .map_err(|_| ConfigError(format!("{key} has invalid value '{v}'"))),
        Err(_) => Ok(default),
    }
}

fn list(key: &str) -> Vec<String> {
    env::var(key)
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect()
}
