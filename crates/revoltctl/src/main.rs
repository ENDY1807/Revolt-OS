//! `revoltctl` — Unified system diagnostics, performance profile inspection, and config CLI for RevoltOS.

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use revolt_config::{ConfigManager, LoadOutcome, RevoltConfig, XdgPaths};
use revolt_core::{
    resolve_effective_profile, HardwareSnapshot, OsReleaseInfo, ProfileRecommendation,
};
use revolt_logging::{init_logging, LogConfig, LogFormat};
use serde::Serialize;
use std::path::PathBuf;
use std::process::ExitCode;

#[derive(Debug, Parser)]
#[command(
    name = "revoltctl",
    version,
    about = "RevoltOS core system diagnostics, performance profile evaluator, and config CLI"
)]
struct Cli {
    /// Minimum log level filter (`error`, `warn`, `info`, `debug`, `trace`).
    #[arg(long, global = true, default_value = "warn")]
    log_level: String,

    /// Structured logging output format on stderr (`pretty` or `json`).
    #[arg(long, global = true, default_value = "pretty")]
    log_format: String,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Display detected OS identity, hardware snapshot, and active performance profile.
    Info {
        /// Output machine-readable JSON on stdout.
        #[arg(long)]
        json: bool,
    },
    /// Inspect or evaluate the recommended hardware performance profile.
    Profile {
        /// Output machine-readable JSON on stdout.
        #[arg(long)]
        json: bool,
    },
    /// Manage and validate XDG configuration (`config.toml`).
    Config {
        #[command(subcommand)]
        action: ConfigAction,
    },
    /// Verify RevoltOS configuration integrity, XDG directories, and system baseline.
    Doctor {
        /// Output machine-readable JSON on stdout.
        #[arg(long)]
        json: bool,
    },
}

#[derive(Debug, Subcommand)]
enum ConfigAction {
    /// Print resolved XDG directories and default configuration file path.
    Path {
        /// Output machine-readable JSON on stdout.
        #[arg(long)]
        json: bool,
    },
    /// Print the active configuration (or recovered defaults if absent).
    Show {
        /// Override target configuration file path.
        #[arg(long)]
        file: Option<PathBuf>,
        /// Output machine-readable JSON instead of TOML.
        #[arg(long)]
        json: bool,
    },
    /// Write a clean default `config.toml` into the active XDG config directory.
    Init {
        /// Overwrite an existing configuration file (creates a `.bak` backup first).
        #[arg(long)]
        force: bool,
        /// Override destination file path.
        #[arg(long)]
        file: Option<PathBuf>,
    },
    /// Validate syntax and semantic constraints of `config.toml`.
    Validate {
        /// Path to a TOML configuration file (defaults to XDG `config.toml`).
        #[arg(long)]
        file: Option<PathBuf>,
    },
}

#[derive(Debug, Serialize)]
struct SystemReport {
    os: OsReleaseInfo,
    hardware: HardwareSnapshot,
    recommendation: ProfileRecommendation,
}

#[derive(Debug, Serialize)]
struct XdgPathReport {
    config_dir: PathBuf,
    config_file: PathBuf,
    data_dir: PathBuf,
    state_dir: PathBuf,
    log_dir: PathBuf,
    runtime_dir: Option<PathBuf>,
}

#[derive(Debug, Serialize)]
struct DoctorReport {
    healthy: bool,
    os_is_revoltos: bool,
    linux_sysfs_probed: bool,
    config_file: PathBuf,
    config_valid: bool,
    config_error: Option<String>,
    recommended_profile: ProfileRecommendation,
}

fn main() -> ExitCode {
    match run() {
        Ok(code) => code,
        Err(err) => {
            eprintln!("error: {err:#}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<ExitCode> {
    let cli = Cli::parse();
    let format: LogFormat = cli
        .log_format
        .parse()
        .context("invalid --log-format argument")?;

    let _ = init_logging(&LogConfig {
        service_name: "revoltctl".to_string(),
        level: cli.log_level,
        format,
    })?;

    match cli.command {
        Commands::Info { json } => {
            let paths = XdgPaths::resolve()?;
            let manager = ConfigManager::new(paths.config_file());
            let config = manager
                .load_with_recovery()
                .map(|o| o.config)
                .unwrap_or_default();
            let report = collect_system_report(&config);

            if json {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else {
                print_human_info(&report);
            }
            Ok(ExitCode::SUCCESS)
        }
        Commands::Profile { json } => {
            let paths = XdgPaths::resolve()?;
            let manager = ConfigManager::new(paths.config_file());
            let config = manager
                .load_with_recovery()
                .map(|o| o.config)
                .unwrap_or_default();
            let hw = HardwareSnapshot::detect();
            let rec = resolve_effective_profile(config.profile, &hw);

            if json {
                println!("{}", serde_json::to_string_pretty(&rec)?);
            } else {
                println!("Active Profile : {:?}", rec.profile);
                println!("User Override  : {}", rec.overridden_by_user);
                println!(
                    "Effects        : blur={} (passes={}), shadows={}, animations={}",
                    rec.effects.blur_enabled,
                    rec.effects.blur_passes,
                    rec.effects.shadows_enabled,
                    rec.effects.animations_enabled
                );
                println!(
                    "ZRAM           : {} ({}% RAM, swappiness={})",
                    rec.zram.algorithm, rec.zram.size_percent_of_ram, rec.zram.swappiness
                );
                println!("Local AI       : {:?}", rec.local_ai);
                for reason in &rec.reasons {
                    println!("  - {reason}");
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        Commands::Config { action } => handle_config_action(action),
        Commands::Doctor { json } => {
            let paths = XdgPaths::resolve()?;
            let report = run_doctor(&paths);
            if json {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else {
                println!("RevoltOS Health Check");
                println!("  Config Path    : {}", report.config_file.display());
                println!(
                    "  Config Valid   : {}",
                    if report.config_valid { "OK" } else { "FAILED" }
                );
                if let Some(err) = &report.config_error {
                    println!("  Config Error   : {err}");
                }
                println!("  Linux Sysfs    : {}", report.linux_sysfs_probed);
                println!("  RevoltOS Host  : {}", report.os_is_revoltos);
                println!("  Profile        : {:?}", report.recommended_profile.profile);
            }
            if report.healthy {
                Ok(ExitCode::SUCCESS)
            } else {
                Ok(ExitCode::from(2))
            }
        }
    }
}

fn handle_config_action(action: ConfigAction) -> Result<ExitCode> {
    let paths = XdgPaths::resolve()?;

    match action {
        ConfigAction::Path { json } => {
            let report = XdgPathReport {
                config_file: paths.config_file(),
                log_dir: paths.log_dir(),
                config_dir: paths.config_dir,
                data_dir: paths.data_dir,
                state_dir: paths.state_dir,
                runtime_dir: paths.runtime_dir,
            };
            if json {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else {
                println!("config_dir  : {}", report.config_dir.display());
                println!("config_file : {}", report.config_file.display());
                println!("data_dir    : {}", report.data_dir.display());
                println!("state_dir   : {}", report.state_dir.display());
                println!("log_dir     : {}", report.log_dir.display());
                println!(
                    "runtime_dir : {}",
                    report
                        .runtime_dir
                        .as_ref()
                        .map(|p| p.display().to_string())
                        .unwrap_or_else(|| "<unset>".to_string())
                );
            }
            Ok(ExitCode::SUCCESS)
        }
        ConfigAction::Show { file, json } => {
            let target = file.unwrap_or_else(|| paths.config_file());
            let manager = ConfigManager::new(target);
            let outcome: LoadOutcome = manager.load_with_recovery()?;
            if let Some(reason) = outcome.recovery_reason {
                tracing::warn!(reason = %reason, "recovered configuration to defaults");
            }
            if json {
                println!("{}", serde_json::to_string_pretty(&outcome.config)?);
            } else {
                println!("{}", toml::to_string_pretty(&outcome.config)?);
            }
            Ok(ExitCode::SUCCESS)
        }
        ConfigAction::Init { force, file } => {
            let target = file.unwrap_or_else(|| paths.config_file());
            init_config_file(&target, force)?;
            println!("Initialized configuration at {}", target.display());
            Ok(ExitCode::SUCCESS)
        }
        ConfigAction::Validate { file } => {
            let target = file.unwrap_or_else(|| paths.config_file());
            let manager = ConfigManager::new(&target);
            match manager.load_strict() {
                Ok(_) => {
                    println!("Valid configuration: {}", target.display());
                    Ok(ExitCode::SUCCESS)
                }
                Err(err) => {
                    eprintln!("Invalid configuration ({}): {err}", target.display());
                    Ok(ExitCode::from(2))
                }
            }
        }
    }
}

fn collect_system_report(config: &RevoltConfig) -> SystemReport {
    let os = OsReleaseInfo::detect();
    let hardware = HardwareSnapshot::detect();
    let recommendation = resolve_effective_profile(config.profile, &hardware);
    SystemReport {
        os,
        hardware,
        recommendation,
    }
}

fn init_config_file(target: &PathBuf, force: bool) -> Result<()> {
    if target.exists() && !force {
        anyhow::bail!(
            "configuration already exists at {} (pass --force to overwrite with .bak backup)",
            target.display()
        );
    }
    let manager = ConfigManager::new(target);
    manager
        .save_atomic(&RevoltConfig::default())
        .with_context(|| format!("failed to initialize config at {}", target.display()))?;
    Ok(())
}

fn run_doctor(paths: &XdgPaths) -> DoctorReport {
    let os = OsReleaseInfo::detect();
    let hw = HardwareSnapshot::detect();
    let cfg_path = paths.config_file();
    let manager = ConfigManager::new(&cfg_path);

    let (config, config_valid, config_error) = if cfg_path.exists() {
        match manager.load_strict() {
            Ok(cfg) => (cfg, true, None),
            Err(err) => (RevoltConfig::default(), false, Some(err.to_string())),
        }
    } else {
        (RevoltConfig::default(), true, None)
    };

    let recommended_profile = resolve_effective_profile(config.profile, &hw);

    DoctorReport {
        healthy: config_valid,
        os_is_revoltos: os.is_revoltos(),
        linux_sysfs_probed: hw.linux_sysfs_probed,
        config_file: cfg_path,
        config_valid,
        config_error,
        recommended_profile,
    }
}

fn print_human_info(report: &SystemReport) {
    println!("=== RevoltOS System Report ===");
    println!(
        "OS             : {} ({})",
        report
            .os
            .pretty_name
            .as_deref()
            .unwrap_or(&report.os.host_os),
        report.os.architecture
    );
    println!("From os-release: {}", report.os.detected_from_file);
    println!(
        "CPU            : {} ({} threads)",
        report
            .hardware
            .cpu_model
            .as_deref()
            .unwrap_or("<unavailable>"),
        report.hardware.cpu_logical_cores
    );
    match report.hardware.ram_gib() {
        Some(gib) => println!("Memory         : {gib:.2} GiB"),
        None => println!("Memory         : <linux /proc/meminfo not present>"),
    }
    println!("GPU Hint       : {:?}", report.hardware.gpu_vendor);
    println!("Profile        : {:?}", report.recommendation.profile);
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn clap_cli_configuration_is_valid() {
        Cli::command().debug_assert();
    }

    #[test]
    fn init_and_doctor_validate_isolated_config() -> Result<()> {
        let dir = tempdir()?;
        let paths = XdgPaths {
            config_dir: dir.path().join("cfg"),
            data_dir: dir.path().join("data"),
            state_dir: dir.path().join("state"),
            runtime_dir: None,
        };

        let cfg_file = paths.config_file();
        init_config_file(&cfg_file, false)?;
        assert!(cfg_file.exists());
        assert!(init_config_file(&cfg_file, false).is_err());

        let healthy = run_doctor(&paths);
        assert!(healthy.config_valid);
        assert!(healthy.healthy);

        fs::write(&cfg_file, "invalid = [")?;
        let broken = run_doctor(&paths);
        assert!(!broken.config_valid);
        assert!(!broken.healthy);
        assert!(broken.config_error.is_some());
        Ok(())
    }
}
