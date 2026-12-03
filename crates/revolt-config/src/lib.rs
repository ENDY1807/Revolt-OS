//! Configuration schema, validation, XDG directory resolution, and atomic persistence for RevoltOS.

pub mod paths;
pub mod schema;
pub mod store;

pub use paths::XdgPaths;
pub use schema::{
    AiConfig, IslandConfig, PerformanceProfile, RevoltConfig, RevoltPalette, ThemeMode,
    CURRENT_SCHEMA_VERSION,
};
pub use store::{ConfigManager, LoadOutcome};

use thiserror::Error;

/// Errors raised while resolving, parsing, validating, or persisting RevoltOS configuration.
#[derive(Debug, Error)]
pub enum ConfigError {
    /// Failed to determine a valid home or XDG configuration directory.
    #[error("unable to resolve XDG directory: {0}")]
    MissingDirectory(String),

    /// Filesystem I/O failure.
    #[error("configuration I/O error: {0}")]
    Io(#[from] std::io::Error),

    /// TOML deserialization failure.
    #[error("failed to parse TOML configuration: {0}")]
    ParseToml(#[from] toml::de::Error),

    /// TOML serialization failure.
    #[error("failed to serialize TOML configuration: {0}")]
    SerializeToml(#[from] toml::ser::Error),

    /// JSON serialization failure.
    #[error("failed to serialize JSON configuration: {0}")]
    SerializeJson(#[from] serde_json::Error),

    /// One or more semantic validation rules failed.
    #[error("configuration validation failed: {}", .0.join("; "))]
    Validation(Vec<String>),
}
