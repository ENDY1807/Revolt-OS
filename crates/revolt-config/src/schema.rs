//! Strongly typed RevoltOS configuration schema and validation rules.

use crate::ConfigError;
use serde::{Deserialize, Serialize};

/// Current configuration schema version supported by this release.
pub const CURRENT_SCHEMA_VERSION: u32 = 1;

/// Performance profile mode controlling visual effects, ZRAM policy, and local AI loading.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PerformanceProfile {
    /// Automatically evaluate CPU, RAM, GPU, and battery state via `revolt-core`.
    #[default]
    Auto,
    /// Optimized for 4 GB RAM or software-rendered VMs: no blur, minimal services, LZ4 ZRAM.
    LowResource,
    /// Balanced desktop experience targeting 8 GB systems with moderate visual effects.
    Balanced,
    /// Full visual effects and local GPU AI acceleration targeting >= 16 GB multi-core systems.
    Performance,
}

/// System-wide desktop color scheme.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
    /// Deep Space Navy / Midnight Black default RevoltOS appearance.
    #[default]
    Dark,
    /// High-legibility light surface variation with purple accents.
    Light,
}

/// Official RevoltOS design system color palette tokens.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RevoltPalette {
    /// Deep Space Navy primary backdrop (`#080B16`).
    pub deep_space_navy: String,
    /// Midnight Black sidebar/chrome backdrop (`#0B0D14`).
    pub midnight_black: String,
    /// Dark Surface card background (`#111625`).
    pub dark_surface: String,
    /// Secondary Surface elevated container (`#191F31`).
    pub secondary_surface: String,
    /// Primary brand accent (`#8B5CF6`).
    pub revolt_purple: String,
    /// Highlight violet (`#A78BFA`).
    pub electric_violet: String,
    /// Soft lavender label tint (`#C4B5FD`).
    pub soft_lavender: String,
    /// Primary foreground text (`#F8FAFC`).
    pub white: String,
    /// Muted gray secondary text (`#9299AA`).
    pub muted_gray: String,
}

impl Default for RevoltPalette {
    fn default() -> Self {
        Self {
            deep_space_navy: "#080B16".to_string(),
            midnight_black: "#0B0D14".to_string(),
            dark_surface: "#111625".to_string(),
            secondary_surface: "#191F31".to_string(),
            revolt_purple: "#8B5CF6".to_string(),
            electric_violet: "#A78BFA".to_string(),
            soft_lavender: "#C4B5FD".to_string(),
            white: "#F8FAFC".to_string(),
            muted_gray: "#9299AA".to_string(),
        }
    }
}

impl RevoltPalette {
    fn validate(&self, errors: &mut Vec<String>) {
        let fields = [
            ("palette.deep_space_navy", &self.deep_space_navy),
            ("palette.midnight_black", &self.midnight_black),
            ("palette.dark_surface", &self.dark_surface),
            ("palette.secondary_surface", &self.secondary_surface),
            ("palette.revolt_purple", &self.revolt_purple),
            ("palette.electric_violet", &self.electric_violet),
            ("palette.soft_lavender", &self.soft_lavender),
            ("palette.white", &self.white),
            ("palette.muted_gray", &self.muted_gray),
        ];

        for (name, value) in fields {
            if !is_valid_hex_color(value) {
                errors.push(format!("{name} must be a #RRGGBB hex color, got '{value}'"));
            }
        }
    }
}

/// Configuration for the top-center Revolt Island shell.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct IslandConfig {
    /// Whether Revolt Island starts automatically with the desktop session.
    pub enabled: bool,
    /// Background surface opacity (`0.2..=1.0`).
    pub opacity: f32,
    /// Enable compositor backdrop blur behind the island capsule.
    pub blur_enabled: bool,
    /// Enable spring/cubic expand-collapse transitions.
    pub animations_enabled: bool,
    /// Hardware telemetry sampling period in milliseconds (minimum `250`).
    pub telemetry_interval_ms: u32,
}

impl Default for IslandConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            opacity: 0.90,
            blur_enabled: true,
            animations_enabled: true,
            telemetry_interval_ms: 1500,
        }
    }
}

/// Configuration for Revolt AI (`revoltd`) orchestration and safety policy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AiConfig {
    /// Whether the Revolt AI background daemon should be enabled.
    pub enabled: bool,
    /// Default inference provider (`ollama`, `openai`, `anthropic`, `gemini`, or `openai_compatible`).
    pub default_provider: String,
    /// Local Ollama HTTP API base URL.
    pub ollama_endpoint: String,
    /// Preferred lightweight local model tag.
    pub local_model: String,
    /// Allow web search citations when triggered by the user.
    pub web_search_enabled: bool,
    /// Require explicit user confirmation for Tier 3/4 (sensitive or destructive) tool calls.
    pub require_confirmation_for_sensitive: bool,
}

impl Default for AiConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            default_provider: "ollama".to_string(),
            ollama_endpoint: "http://127.0.0.1:11434".to_string(),
            local_model: "qwen2.5-coder:1.5b".to_string(),
            web_search_enabled: true,
            require_confirmation_for_sensitive: true,
        }
    }
}

/// Root RevoltOS user/system configuration file model.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RevoltConfig {
    /// Monotonic configuration schema version.
    pub schema_version: u32,
    /// Hardware performance profile (`auto`, `low_resource`, `balanced`, `performance`).
    pub profile: PerformanceProfile,
    /// Theme polarity (`dark` or `light`).
    pub theme: ThemeMode,
    /// UI font family name.
    pub font_family: String,
    /// Monospace terminal/developer font family name.
    pub monospace_font: String,
    /// Design token color palette.
    pub palette: RevoltPalette,
    /// Revolt Island behavior & visual settings.
    pub island: IslandConfig,
    /// Revolt AI provider & safety configuration.
    pub ai: AiConfig,
}

impl Default for RevoltConfig {
    fn default() -> Self {
        Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            profile: PerformanceProfile::Auto,
            theme: ThemeMode::Dark,
            font_family: "Inter".to_string(),
            monospace_font: "JetBrains Mono".to_string(),
            palette: RevoltPalette::default(),
            island: IslandConfig::default(),
            ai: AiConfig::default(),
        }
    }
}

impl RevoltConfig {
    /// Validates every field against RevoltOS constraints without mutating system state.
    pub fn validate(&self) -> Result<(), ConfigError> {
        let mut errors = Vec::new();

        if self.schema_version != CURRENT_SCHEMA_VERSION {
            errors.push(format!(
                "unsupported schema_version {} (expected {})",
                self.schema_version, CURRENT_SCHEMA_VERSION
            ));
        }

        if self.font_family.trim().is_empty() {
            errors.push("font_family cannot be empty".to_string());
        }

        if self.monospace_font.trim().is_empty() {
            errors.push("monospace_font cannot be empty".to_string());
        }

        self.palette.validate(&mut errors);

        if !(0.2..=1.0).contains(&self.island.opacity) || self.island.opacity.is_nan() {
            errors.push(format!(
                "island.opacity must be between 0.2 and 1.0, got {}",
                self.island.opacity
            ));
        }

        if self.island.telemetry_interval_ms < 250 {
            errors.push(format!(
                "island.telemetry_interval_ms must be >= 250 ms to avoid excessive CPU polling, got {}",
                self.island.telemetry_interval_ms
            ));
        }

        let allowed_providers = ["ollama", "openai", "anthropic", "gemini", "openai_compatible"];
        if !allowed_providers.contains(&self.ai.default_provider.as_str()) {
            errors.push(format!(
                "ai.default_provider '{}' is invalid (expected one of: {})",
                self.ai.default_provider,
                allowed_providers.join(", ")
            ));
        }

        let endpoint = self.ai.ollama_endpoint.trim();
        if !endpoint.starts_with("http://") && !endpoint.starts_with("https://") {
            errors.push(format!(
                "ai.ollama_endpoint must start with http:// or https://, got '{endpoint}'"
            ));
        }

        if self.ai.local_model.trim().is_empty() {
            errors.push("ai.local_model cannot be empty".to_string());
        }

        if errors.is_empty() {
            Ok(())
        } else {
            Err(ConfigError::Validation(errors))
        }
    }
}

fn is_valid_hex_color(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() == 7
        && bytes[0] == b'#'
        && bytes[1..].iter().all(|b| b.is_ascii_hexdigit())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_is_valid_and_matches_brand_tokens() -> Result<(), ConfigError> {
        let cfg = RevoltConfig::default();
        cfg.validate()?;
        assert_eq!(cfg.palette.deep_space_navy, "#080B16");
        assert_eq!(cfg.palette.revolt_purple, "#8B5CF6");
        assert_eq!(cfg.font_family, "Inter");
        assert_eq!(cfg.monospace_font, "JetBrains Mono");
        assert!(cfg.ai.require_confirmation_for_sensitive);
        Ok(())
    }

    #[test]
    fn partial_toml_fills_defaults_and_validates() -> Result<(), Box<dyn std::error::Error>> {
        let partial = r#"
profile = "low_resource"
[island]
blur_enabled = false
"#;
        let cfg: RevoltConfig = toml::from_str(partial)?;
        cfg.validate()?;
        assert_eq!(cfg.profile, PerformanceProfile::LowResource);
        assert!(!cfg.island.blur_enabled);
        assert_eq!(cfg.island.telemetry_interval_ms, 1500);
        Ok(())
    }

    #[test]
    fn rejects_invalid_hex_polling_and_provider() {
        let mut cfg = RevoltConfig::default();
        cfg.palette.revolt_purple = "purple".to_string();
        cfg.island.telemetry_interval_ms = 50;
        cfg.island.opacity = 1.5;
        cfg.ai.default_provider = "unknown".to_string();
        cfg.ai.ollama_endpoint = "ftp://localhost".to_string();

        let err = cfg.validate();
        assert!(matches!(err, Err(ConfigError::Validation(ref list)) if list.len() == 5));
    }
}
