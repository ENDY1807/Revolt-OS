//! Parser and detector for freedesktop `/etc/os-release` identity metadata.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::Path;

/// Parsed operating system metadata from `/etc/os-release`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OsReleaseInfo {
    /// `true` when populated from a real `/etc/os-release` or `/usr/lib/os-release` file.
    pub detected_from_file: bool,
    /// Host OS family reported by `std::env::consts::OS` (`linux`, `windows`, etc.).
    pub host_os: String,
    /// Host CPU architecture (`x86_64`, `aarch64`, etc.).
    pub architecture: String,
    /// Distribution short name (`NAME`).
    pub name: Option<String>,
    /// Distribution full display string (`PRETTY_NAME`).
    pub pretty_name: Option<String>,
    /// Machine-readable distribution identifier (`ID`, e.g. `revoltos` or `debian`).
    pub id: Option<String>,
    /// Upstream compatible family identifiers (`ID_LIKE`, e.g. `debian`).
    pub id_like: Vec<String>,
    /// Release version string (`VERSION_ID`).
    pub version_id: Option<String>,
    /// Release codename (`VERSION_CODENAME`, e.g. `revolution` or `trixie`).
    pub version_codename: Option<String>,
}

impl OsReleaseInfo {
    /// Attempts to read `/etc/os-release`, falling back to `/usr/lib/os-release`.
    ///
    /// On non-Linux development hosts where neither file exists, returns `detected_from_file = false`
    /// with honest host platform metadata rather than fabricated RevoltOS release values.
    pub fn detect() -> Self {
        for candidate in ["/etc/os-release", "/usr/lib/os-release"] {
            let path = Path::new(candidate);
            if let Ok(content) = fs::read_to_string(path) {
                return parse_os_release(&content);
            }
        }

        Self {
            detected_from_file: false,
            host_os: std::env::consts::OS.to_string(),
            architecture: std::env::consts::ARCH.to_string(),
            name: None,
            pretty_name: None,
            id: None,
            id_like: Vec::new(),
            version_id: None,
            version_codename: None,
        }
    }

    /// Returns `true` if the running system identifies itself as RevoltOS (`ID=revoltos`).
    pub fn is_revoltos(&self) -> bool {
        self.id.as_deref() == Some("revoltos")
    }
}

/// Parses standard freedesktop `os-release` `KEY=VALUE` text cleanly.
pub fn parse_os_release(raw: &str) -> OsReleaseInfo {
    let mut fields = HashMap::new();

    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let Some((key, raw_val)) = trimmed.split_once('=') else {
            continue;
        };
        let key = key.trim();
        let value = unquote_os_release_value(raw_val.trim());
        fields.insert(key, value);
    }

    let id_like = fields
        .get("ID_LIKE")
        .map(|s| s.split_whitespace().map(str::to_string).collect())
        .unwrap_or_default();

    OsReleaseInfo {
        detected_from_file: true,
        host_os: std::env::consts::OS.to_string(),
        architecture: std::env::consts::ARCH.to_string(),
        name: fields.get("NAME").cloned(),
        pretty_name: fields.get("PRETTY_NAME").cloned(),
        id: fields.get("ID").cloned(),
        id_like,
        version_id: fields.get("VERSION_ID").cloned(),
        version_codename: fields.get("VERSION_CODENAME").cloned(),
    }
}

fn unquote_os_release_value(val: &str) -> String {
    let stripped = if (val.starts_with('"') && val.ends_with('"') && val.len() >= 2)
        || (val.starts_with('\'') && val.ends_with('\'') && val.len() >= 2)
    {
        &val[1..val.len() - 1]
    } else {
        val
    };

    stripped.replace("\\\"", "\"").replace("\\\\", "\\")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_revoltos_os_release_file() {
        let sample = r#"
# Comment line
NAME="RevoltOS"
PRETTY_NAME="RevoltOS 1.0 (Revolution)"
ID=revoltos
ID_LIKE=debian
VERSION_ID="1.0"
VERSION_CODENAME=revolution
"#;
        let info = parse_os_release(sample);
        assert!(info.detected_from_file);
        assert!(info.is_revoltos());
        assert_eq!(info.name.as_deref(), Some("RevoltOS"));
        assert_eq!(
            info.pretty_name.as_deref(),
            Some("RevoltOS 1.0 (Revolution)")
        );
        assert_eq!(info.id_like, vec!["debian".to_string()]);
        assert_eq!(info.version_id.as_deref(), Some("1.0"));
        assert_eq!(info.version_codename.as_deref(), Some("revolution"));
    }

    #[test]
    fn detects_debian_parent_without_claiming_revoltos() {
        let sample = "NAME=\"Debian GNU/Linux\"\nID=debian\nVERSION_CODENAME=trixie\n";
        let info = parse_os_release(sample);
        assert!(!info.is_revoltos());
        assert_eq!(info.id.as_deref(), Some("debian"));
        assert_eq!(info.version_codename.as_deref(), Some("trixie"));
    }
}
