//! Structured logging setup and XDG log directory helpers for RevoltOS.

use std::path::PathBuf;
use std::str::FromStr;
use std::sync::atomic::{AtomicBool, Ordering};
use thiserror::Error;
use tracing_subscriber::EnvFilter;

static INITIALIZED: AtomicBool = AtomicBool::new(false);

/// Output encoding format for tracing logs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LogFormat {
    /// Human-readable compact terminal logs.
    #[default]
    Pretty,
    /// Machine-readable line-delimited JSON logs.
    Json,
}

impl FromStr for LogFormat {
    type Err = LoggingError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "pretty" | "text" | "human" => Ok(Self::Pretty),
            "json" => Ok(Self::Json),
            other => Err(LoggingError::InvalidFormat(other.to_string())),
        }
    }
}

/// Errors produced when configuring or initializing logging.
#[derive(Debug, Error)]
pub enum LoggingError {
    /// Provided log format string is unrecognized.
    #[error("invalid log format '{0}' (expected 'pretty' or 'json')")]
    InvalidFormat(String),

    /// Provided log level directive could not be parsed by `EnvFilter`.
    #[error("invalid log filter directive '{directive}': {reason}")]
    InvalidDirective {
        /// Original directive string.
        directive: String,
        /// Underlying parser message.
        reason: String,
    },

    /// Installing the global tracing subscriber failed.
    #[error("failed to initialize global tracing subscriber: {0}")]
    SubscriberInit(String),
}

/// Configuration options for initializing RevoltOS structured logging.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogConfig {
    /// Logical service or binary identifier (for diagnostic metadata).
    pub service_name: String,
    /// Default tracing directive when `RUST_LOG` is unset (e.g. `"info"`, `"warn,revolt_core=debug"`).
    pub level: String,
    /// Output format (`Pretty` or `Json`).
    pub format: LogFormat,
}

impl Default for LogConfig {
    fn default() -> Self {
        Self {
            service_name: "revoltos".to_string(),
            level: "info".to_string(),
            format: LogFormat::Pretty,
        }
    }
}

/// Result status returned by [`init_logging`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InitStatus {
    /// This call registered the global tracing subscriber.
    Initialized,
    /// A global tracing subscriber had already been registered earlier in this process.
    AlreadyInitialized,
}

/// Resolves the default RevoltOS state log directory from XDG-compatible lookup variables.
///
/// Uses `$XDG_STATE_HOME/revoltos/logs`, falling back to `$HOME/.local/state/revoltos/logs`
/// (or `%LOCALAPPDATA%/RevoltOS/logs` on Windows when `$HOME` is unset).
pub fn resolve_log_dir_with<F>(mut env_lookup: F) -> Option<PathBuf>
where
    F: FnMut(&str) -> Option<String>,
{
    if let Some(state_home) = env_lookup("XDG_STATE_HOME").filter(|v| !v.trim().is_empty()) {
        return Some(PathBuf::from(state_home).join("revoltos").join("logs"));
    }
    if let Some(home) = env_lookup("HOME").filter(|v| !v.trim().is_empty()) {
        return Some(
            PathBuf::from(home)
                .join(".local")
                .join("state")
                .join("revoltos")
                .join("logs"),
        );
    }
    if let Some(local_app_data) = env_lookup("LOCALAPPDATA").filter(|v| !v.trim().is_empty()) {
        return Some(PathBuf::from(local_app_data).join("RevoltOS").join("logs"));
    }
    None
}

/// Resolves the default RevoltOS log directory using process environment variables.
pub fn default_log_dir() -> Option<PathBuf> {
    resolve_log_dir_with(|key| std::env::var(key).ok())
}

/// Builds a validated `EnvFilter` using `RUST_LOG` when present, or `default_level` otherwise.
pub fn build_env_filter(default_level: &str) -> Result<EnvFilter, LoggingError> {
    if let Ok(filter) = EnvFilter::try_from_default_env() {
        return Ok(filter);
    }
    EnvFilter::try_new(default_level).map_err(|err| LoggingError::InvalidDirective {
        directive: default_level.to_string(),
        reason: err.to_string(),
    })
}

/// Initializes global tracing output on `stderr` so `stdout` remains clean for `--json` output.
///
/// Calling this more than once in the same process is safe and returns [`InitStatus::AlreadyInitialized`].
pub fn init_logging(config: &LogConfig) -> Result<InitStatus, LoggingError> {
    if INITIALIZED.load(Ordering::Acquire) {
        return Ok(InitStatus::AlreadyInitialized);
    }

    let filter = build_env_filter(&config.level)?;

    let res = match config.format {
        LogFormat::Pretty => tracing_subscriber::fmt()
            .with_env_filter(filter)
            .with_target(true)
            .with_writer(std::io::stderr)
            .try_init(),
        LogFormat::Json => tracing_subscriber::fmt()
            .with_env_filter(filter)
            .json()
            .with_target(true)
            .with_writer(std::io::stderr)
            .try_init(),
    };

    match res {
        Ok(()) => {
            INITIALIZED.store(true, Ordering::Release);
            tracing::debug!(service = %config.service_name, "revolt logging initialized");
            Ok(InitStatus::Initialized)
        }
        Err(err) => {
            if INITIALIZED.load(Ordering::Acquire) {
                Ok(InitStatus::AlreadyInitialized)
            } else {
                Err(LoggingError::SubscriberInit(err.to_string()))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn log_format_parses_known_values() -> Result<(), Box<dyn std::error::Error>> {
        assert_eq!(LogFormat::from_str("pretty")?, LogFormat::Pretty);
        assert_eq!(LogFormat::from_str("TEXT")?, LogFormat::Pretty);
        assert_eq!(LogFormat::from_str("json")?, LogFormat::Json);
        assert!(LogFormat::from_str("xml").is_err());
        Ok(())
    }

    #[test]
    fn resolve_log_dir_prefers_xdg_state_home() -> Result<(), Box<dyn std::error::Error>> {
        let vars = HashMap::from([
            ("XDG_STATE_HOME", "/tmp/custom-state".to_string()),
            ("HOME", "/home/alice".to_string()),
        ]);
        let path = resolve_log_dir_with(|k| vars.get(k).cloned())
            .ok_or("expected resolved path")?;
        assert_eq!(
            path,
            PathBuf::from("/tmp/custom-state").join("revoltos").join("logs")
        );
        Ok(())
    }

    #[test]
    fn resolve_log_dir_falls_back_to_home() -> Result<(), Box<dyn std::error::Error>> {
        let vars = HashMap::from([("HOME", "/home/alice".to_string())]);
        let path = resolve_log_dir_with(|k| vars.get(k).cloned())
            .ok_or("expected fallback path")?;
        assert_eq!(
            path,
            PathBuf::from("/home/alice")
                .join(".local")
                .join("state")
                .join("revoltos")
                .join("logs")
        );
        Ok(())
    }

    #[test]
    fn build_env_filter_rejects_empty_syntax_error() {
        let invalid = EnvFilter::try_new("revolt_core=[invalid");
        assert!(invalid.is_err());
        let valid = build_env_filter("info");
        assert!(valid.is_ok());
    }
}
