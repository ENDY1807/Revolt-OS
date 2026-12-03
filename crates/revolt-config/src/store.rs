//! Atomic TOML persistence, backup creation, and safe recovery to defaults.

use crate::schema::RevoltConfig;
use crate::ConfigError;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

/// Outcome returned when loading configuration with automatic recovery enabled.
#[derive(Debug, Clone, PartialEq)]
pub struct LoadOutcome {
    /// Active validated configuration loaded or recovered.
    pub config: RevoltConfig,
    /// `true` if the configuration file existed before loading.
    pub existed_on_disk: bool,
    /// Path to a preserved `.corrupt` backup if existing config was invalid and replaced with defaults.
    pub corrupt_backup_path: Option<PathBuf>,
    /// Reason why recovery was triggered, if any.
    pub recovery_reason: Option<String>,
}

/// Manages validated reading and atomic backup-preserving writes of a [`RevoltConfig`] file.
#[derive(Debug, Clone)]
pub struct ConfigManager {
    path: PathBuf,
}

impl ConfigManager {
    /// Creates a manager bound to a specific TOML configuration file path.
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    /// Returns the managed configuration file path.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Reads and strictly validates the configuration file; returns an error if missing or invalid.
    pub fn load_strict(&self) -> Result<RevoltConfig, ConfigError> {
        let raw = fs::read_to_string(&self.path)?;
        let parsed: RevoltConfig = toml::from_str(&raw)?;
        parsed.validate()?;
        Ok(parsed)
    }

    /// Loads configuration from disk, returning [`RevoltConfig::default`] cleanly if absent.
    ///
    /// If an existing file fails parsing or validation, this backs up the broken file to
    /// `<filename>.corrupt` and returns a clean default configuration instead of crashing boot.
    pub fn load_with_recovery(&self) -> Result<LoadOutcome, ConfigError> {
        if !self.path.exists() {
            return Ok(LoadOutcome {
                config: RevoltConfig::default(),
                existed_on_disk: false,
                corrupt_backup_path: None,
                recovery_reason: None,
            });
        }

        match self.load_strict() {
            Ok(config) => Ok(LoadOutcome {
                config,
                existed_on_disk: true,
                corrupt_backup_path: None,
                recovery_reason: None,
            }),
            Err(err) => {
                let reason = err.to_string();
                let corrupt_path = self.corrupt_backup_path();
                tracing::warn!(
                    path = %self.path.display(),
                    backup = %corrupt_path.display(),
                    error = %reason,
                    "corrupt or invalid RevoltOS configuration backed up; restoring defaults"
                );
                fs::copy(&self.path, &corrupt_path)?;
                let defaults = RevoltConfig::default();
                self.save_atomic(&defaults)?;
                Ok(LoadOutcome {
                    config: defaults,
                    existed_on_disk: true,
                    corrupt_backup_path: Some(corrupt_path),
                    recovery_reason: Some(reason),
                })
            }
        }
    }

    /// Validates `config`, backs up any existing config to `.bak`, and atomically writes the new TOML.
    pub fn save_atomic(&self, config: &RevoltConfig) -> Result<(), ConfigError> {
        config.validate()?;
        let serialized = toml::to_string_pretty(config)?;

        if let Some(parent) = self.path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }

        if self.path.exists() {
            let backup_path = self.backup_path();
            fs::copy(&self.path, &backup_path)?;
        }

        let tmp_path = self.temp_path();
        let write_result = (|| -> Result<(), ConfigError> {
            let mut file = fs::File::create(&tmp_path)?;
            file.write_all(serialized.as_bytes())?;
            file.sync_all()?;
            drop(file);
            fs::rename(&tmp_path, &self.path)?;
            Ok(())
        })();

        if write_result.is_err() && tmp_path.exists() {
            let _ = fs::remove_file(&tmp_path);
        }

        write_result
    }

    fn backup_path(&self) -> PathBuf {
        let mut os = self.path.as_os_str().to_os_string();
        os.push(".bak");
        PathBuf::from(os)
    }

    fn corrupt_backup_path(&self) -> PathBuf {
        let mut os = self.path.as_os_str().to_os_string();
        os.push(".corrupt");
        PathBuf::from(os)
    }

    fn temp_path(&self) -> PathBuf {
        let mut os = self.path.as_os_str().to_os_string();
        os.push(format!(".tmp.{}", std::process::id()));
        PathBuf::from(os)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::{PerformanceProfile, ThemeMode};
    use tempfile::tempdir;

    #[test]
    fn save_and_reload_round_trips_and_creates_backup() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempdir()?;
        let cfg_path = dir.path().join("revoltos").join("config.toml");
        let manager = ConfigManager::new(&cfg_path);

        let initial = RevoltConfig::default();
        manager.save_atomic(&initial)?;
        assert!(cfg_path.exists());

        let mut updated = initial;
        updated.profile = PerformanceProfile::Balanced;
        updated.theme = ThemeMode::Light;
        manager.save_atomic(&updated)?;

        let backup = PathBuf::from(format!("{}.bak", cfg_path.display()));
        assert!(backup.exists());

        let loaded = manager.load_strict()?;
        assert_eq!(loaded, updated);
        Ok(())
    }

    #[test]
    fn rejects_invalid_config_without_modifying_disk(
    ) -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempdir()?;
        let cfg_path = dir.path().join("config.toml");
        let manager = ConfigManager::new(&cfg_path);

        let valid = RevoltConfig::default();
        manager.save_atomic(&valid)?;

        let mut invalid = valid.clone();
        invalid.island.telemetry_interval_ms = 10;
        let res = manager.save_atomic(&invalid);
        assert!(matches!(res, Err(ConfigError::Validation(_))));

        let on_disk = manager.load_strict()?;
        assert_eq!(on_disk, valid);
        Ok(())
    }

    #[test]
    fn recovers_corrupt_file_and_preserves_backup() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempdir()?;
        let cfg_path = dir.path().join("config.toml");
        fs::write(&cfg_path, "this is = [not valid toml")?;

        let manager = ConfigManager::new(&cfg_path);
        let outcome = manager.load_with_recovery()?;

        assert!(outcome.existed_on_disk);
        assert!(outcome.corrupt_backup_path.is_some());
        assert!(outcome.recovery_reason.is_some());
        assert_eq!(outcome.config, RevoltConfig::default());

        let reloaded = manager.load_strict()?;
        assert_eq!(reloaded, RevoltConfig::default());
        Ok(())
    }
}
