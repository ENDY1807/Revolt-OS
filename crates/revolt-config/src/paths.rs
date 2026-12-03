//! XDG Base Directory resolution for RevoltOS user configuration, state, data, and runtime sockets.

use crate::ConfigError;
use std::path::PathBuf;

/// Resolved RevoltOS directories conforming to the XDG Base Directory specification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XdgPaths {
    /// User configuration directory (e.g. `~/.config/revoltos`).
    pub config_dir: PathBuf,
    /// Persistent application data directory (e.g. `~/.local/share/revoltos`).
    pub data_dir: PathBuf,
    /// State and log directory (e.g. `~/.local/state/revoltos`).
    pub state_dir: PathBuf,
    /// Ephemeral runtime socket directory (e.g. `/run/user/$UID/revoltos` when available).
    pub runtime_dir: Option<PathBuf>,
}

impl XdgPaths {
    /// Resolves RevoltOS paths from process environment variables.
    pub fn resolve() -> Result<Self, ConfigError> {
        Self::from_env_lookup(|key| std::env::var(key).ok())
    }

    /// Resolves RevoltOS paths using a custom environment variable lookup closure.
    ///
    /// Keeping resolution pure allows deterministic unit tests without mutating process env vars.
    pub fn from_env_lookup<F>(mut env_lookup: F) -> Result<Self, ConfigError>
    where
        F: FnMut(&str) -> Option<String>,
    {
        let home = env_lookup("HOME")
            .filter(|v| !v.trim().is_empty())
            .map(PathBuf::from);
        let windows_appdata = env_lookup("APPDATA")
            .filter(|v| !v.trim().is_empty())
            .map(PathBuf::from);
        let windows_local = env_lookup("LOCALAPPDATA")
            .filter(|v| !v.trim().is_empty())
            .map(PathBuf::from);

        let config_base = env_lookup("XDG_CONFIG_HOME")
            .filter(|v| !v.trim().is_empty())
            .map(PathBuf::from)
            .or_else(|| home.as_ref().map(|h| h.join(".config")))
            .or(windows_appdata)
            .ok_or_else(|| {
                ConfigError::MissingDirectory(
                    "neither XDG_CONFIG_HOME, HOME, nor APPDATA is set".to_string(),
                )
            })?;

        let data_base = env_lookup("XDG_DATA_HOME")
            .filter(|v| !v.trim().is_empty())
            .map(PathBuf::from)
            .or_else(|| home.as_ref().map(|h| h.join(".local").join("share")))
            .or_else(|| windows_local.clone())
            .ok_or_else(|| {
                ConfigError::MissingDirectory(
                    "neither XDG_DATA_HOME, HOME, nor LOCALAPPDATA is set".to_string(),
                )
            })?;

        let state_base = env_lookup("XDG_STATE_HOME")
            .filter(|v| !v.trim().is_empty())
            .map(PathBuf::from)
            .or_else(|| home.as_ref().map(|h| h.join(".local").join("state")))
            .or(windows_local)
            .ok_or_else(|| {
                ConfigError::MissingDirectory(
                    "neither XDG_STATE_HOME, HOME, nor LOCALAPPDATA is set".to_string(),
                )
            })?;

        let runtime_dir = env_lookup("XDG_RUNTIME_DIR")
            .filter(|v| !v.trim().is_empty())
            .map(|r| PathBuf::from(r).join("revoltos"));

        Ok(Self {
            config_dir: config_base.join("revoltos"),
            data_dir: data_base.join("revoltos"),
            state_dir: state_base.join("revoltos"),
            runtime_dir,
        })
    }

    /// Returns the primary RevoltOS TOML configuration file path (`<config_dir>/config.toml`).
    pub fn config_file(&self) -> PathBuf {
        self.config_dir.join("config.toml")
    }

    /// Returns the RevoltOS log directory (`<state_dir>/logs`).
    pub fn log_dir(&self) -> PathBuf {
        self.state_dir.join("logs")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn resolves_standard_xdg_overrides() -> Result<(), ConfigError> {
        let env = HashMap::from([
            ("HOME", "/home/revolt".to_string()),
            ("XDG_CONFIG_HOME", "/etc/xdg-custom".to_string()),
            ("XDG_DATA_HOME", "/var/lib/revolt-data".to_string()),
            ("XDG_STATE_HOME", "/var/log/revolt-state".to_string()),
            ("XDG_RUNTIME_DIR", "/run/user/1000".to_string()),
        ]);

        let paths = XdgPaths::from_env_lookup(|k| env.get(k).cloned())?;
        assert_eq!(paths.config_dir, PathBuf::from("/etc/xdg-custom").join("revoltos"));
        assert_eq!(paths.data_dir, PathBuf::from("/var/lib/revolt-data").join("revoltos"));
        assert_eq!(paths.state_dir, PathBuf::from("/var/log/revolt-state").join("revoltos"));
        assert_eq!(
            paths.runtime_dir,
            Some(PathBuf::from("/run/user/1000").join("revoltos"))
        );
        assert_eq!(
            paths.config_file(),
            PathBuf::from("/etc/xdg-custom").join("revoltos").join("config.toml")
        );
        Ok(())
    }

    #[test]
    fn falls_back_to_home_dotdirs() -> Result<(), ConfigError> {
        let env = HashMap::from([("HOME", "/home/revolt".to_string())]);
        let paths = XdgPaths::from_env_lookup(|k| env.get(k).cloned())?;

        assert_eq!(paths.config_dir, PathBuf::from("/home/revolt/.config/revoltos"));
        assert_eq!(
            paths.data_dir,
            PathBuf::from("/home/revolt/.local/share/revoltos")
        );
        assert_eq!(
            paths.state_dir,
            PathBuf::from("/home/revolt/.local/state/revoltos")
        );
        assert_eq!(paths.runtime_dir, None);
        Ok(())
    }

    #[test]
    fn errors_when_no_base_dir_env_is_present() {
        let result = XdgPaths::from_env_lookup(|_| None);
        assert!(matches!(result, Err(ConfigError::MissingDirectory(_))));
    }
}
