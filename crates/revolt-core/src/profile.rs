//! Multi-signal hardware performance profile recommendation engine.

use crate::hardware::{GpuVendor, HardwareSnapshot};
use revolt_config::PerformanceProfile;
use serde::{Deserialize, Serialize};

/// Concrete active performance tier derived from hardware inspection or user override.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResolvedProfile {
    /// Optimized for 4 GB RAM laptops, legacy GPUs, or software-rendered VMs.
    LowResource,
    /// Default balanced desktop targeting 8 GB quad-core machines.
    Balanced,
    /// High-throughput tier targeting >= 16 GB RAM, 8+ cores, and hardware GPU acceleration.
    Performance,
}

/// Local AI model loading policy tied to the active performance tier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LocalAiPolicy {
    /// Cloud providers only by default; avoids starving constrained RAM for local weights.
    CloudOnly,
    /// Cloud + small quantized CPU/iGPU local models (`1B-3B`).
    CloudAndSmallModels,
    /// Cloud + local Ollama GPU offload enabled when supported.
    CloudAndLocalGpu,
}

/// Derived Hyprland / shell visual effect budgets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompositorEffects {
    /// Enable backdrop blur in Hyprland / Revolt Island.
    pub blur_enabled: bool,
    /// Number of blur passes (`0`, `2`, or `4`).
    pub blur_passes: u8,
    /// Enable drop shadows on floating windows.
    pub shadows_enabled: bool,
    /// Enable window/capsule transition animations.
    pub animations_enabled: bool,
}

/// Recommended ZRAM swap configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZramPolicy {
    /// Kernel compression algorithm (`lz4` or `zstd`).
    pub algorithm: String,
    /// Target ZRAM size percentage relative to physical RAM.
    pub size_percent_of_ram: u8,
    /// Recommended `vm.swappiness` sysctl value.
    pub swappiness: u8,
}

/// Complete profile recommendation with human-readable reasons.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfileRecommendation {
    /// Selected concrete profile tier.
    pub profile: ResolvedProfile,
    /// `true` when forced by an explicit user configuration override rather than auto-detection.
    pub overridden_by_user: bool,
    /// Recommended compositor visual budget.
    pub effects: CompositorEffects,
    /// Recommended ZRAM configuration.
    pub zram: ZramPolicy,
    /// Recommended local AI loading strategy.
    pub local_ai: LocalAiPolicy,
    /// Transparent explanations detailing each factor evaluated.
    pub reasons: Vec<String>,
}

/// Recommends a performance profile using multiple hardware signals (never RAM alone).
pub fn recommend_profile(hw: &HardwareSnapshot) -> ProfileRecommendation {
    let mut reasons = Vec::new();
    let virtualized = hw.is_virtualized();

    if virtualized {
        reasons.push(format!(
            "virtualized environment detected ({:?}); limiting visual blur/shadows for VM responsiveness",
            hw.gpu_vendor
        ));
    }

    let Some(ram_gib) = hw.ram_gib() else {
        reasons.push(format!(
            "physical RAM probe unavailable on non-Linux host ({}); evaluating core count ({} threads)",
            std::env::consts::OS,
            hw.cpu_logical_cores
        ));
        let tier = if hw.cpu_logical_cores <= 2 || virtualized {
            ResolvedProfile::LowResource
        } else {
            ResolvedProfile::Balanced
        };
        return build_preset(tier, false, virtualized, reasons);
    };

    reasons.push(format!(
        "detected {:.1} GiB RAM, {} logical CPU threads, GPU={:?}, battery={}",
        ram_gib, hw.cpu_logical_cores, hw.gpu_vendor, hw.has_battery
    ));

    let tier = if ram_gib < 6.0 || hw.cpu_logical_cores <= 2 {
        if ram_gib < 6.0 {
            reasons.push(
                "physical RAM is below 6.0 GiB threshold for full compositor effects".to_string(),
            );
        }
        if hw.cpu_logical_cores <= 2 {
            reasons.push("CPU has <= 2 logical threads; minimizing background daemons".to_string());
        }
        ResolvedProfile::LowResource
    } else if virtualized {
        reasons.push(
            "capping auto-profile at Balanced inside VM unless explicitly overridden".to_string(),
        );
        ResolvedProfile::Balanced
    } else if ram_gib >= 14.0
        && hw.cpu_logical_cores >= 8
        && !hw.has_battery
        && !matches!(hw.gpu_vendor, GpuVendor::Unknown)
    {
        reasons.push(
            "high-memory multi-core desktop with hardware GPU qualifies for Performance"
                .to_string(),
        );
        ResolvedProfile::Performance
    } else {
        if hw.has_battery && ram_gib >= 14.0 && hw.cpu_logical_cores >= 8 {
            reasons.push(
                "battery power supply present; preferring Balanced default to preserve battery life"
                    .to_string(),
            );
        }
        ResolvedProfile::Balanced
    };

    build_preset(tier, false, virtualized, reasons)
}

/// Applies the user's configured [`PerformanceProfile`] (evaluating auto-detection when `Auto`).
pub fn resolve_effective_profile(
    configured: PerformanceProfile,
    hw: &HardwareSnapshot,
) -> ProfileRecommendation {
    let auto = recommend_profile(hw);
    let virtualized = hw.is_virtualized();

    match configured {
        PerformanceProfile::Auto => auto,
        PerformanceProfile::LowResource => {
            let mut reasons = auto.reasons;
            reasons.push("explicitly set to low_resource in configuration".to_string());
            build_preset(ResolvedProfile::LowResource, true, virtualized, reasons)
        }
        PerformanceProfile::Balanced => {
            let mut reasons = auto.reasons;
            reasons.push("explicitly set to balanced in configuration".to_string());
            build_preset(ResolvedProfile::Balanced, true, virtualized, reasons)
        }
        PerformanceProfile::Performance => {
            let mut reasons = auto.reasons;
            reasons.push("explicitly set to performance in configuration".to_string());
            build_preset(ResolvedProfile::Performance, true, false, reasons)
        }
    }
}

fn build_preset(
    profile: ResolvedProfile,
    overridden_by_user: bool,
    disable_heavy_vm_effects: bool,
    reasons: Vec<String>,
) -> ProfileRecommendation {
    match profile {
        ResolvedProfile::LowResource => ProfileRecommendation {
            profile,
            overridden_by_user,
            effects: CompositorEffects {
                blur_enabled: false,
                blur_passes: 0,
                shadows_enabled: false,
                animations_enabled: false,
            },
            zram: ZramPolicy {
                algorithm: "lz4".to_string(),
                size_percent_of_ram: 75,
                swappiness: 10,
            },
            local_ai: LocalAiPolicy::CloudOnly,
            reasons,
        },
        ResolvedProfile::Balanced => ProfileRecommendation {
            profile,
            overridden_by_user,
            effects: CompositorEffects {
                blur_enabled: !disable_heavy_vm_effects,
                blur_passes: if disable_heavy_vm_effects { 0 } else { 2 },
                shadows_enabled: !disable_heavy_vm_effects,
                animations_enabled: true,
            },
            zram: ZramPolicy {
                algorithm: "zstd".to_string(),
                size_percent_of_ram: 50,
                swappiness: 10,
            },
            local_ai: LocalAiPolicy::CloudAndSmallModels,
            reasons,
        },
        ResolvedProfile::Performance => ProfileRecommendation {
            profile,
            overridden_by_user,
            effects: CompositorEffects {
                blur_enabled: true,
                blur_passes: 4,
                shadows_enabled: true,
                animations_enabled: true,
            },
            zram: ZramPolicy {
                algorithm: "zstd".to_string(),
                size_percent_of_ram: 25,
                swappiness: 10,
            },
            local_ai: LocalAiPolicy::CloudAndLocalGpu,
            reasons,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hardware::MemoryInfo;

    fn make_hw(ram_gib: u64, cores: usize, gpu: GpuVendor, battery: bool) -> HardwareSnapshot {
        HardwareSnapshot {
            linux_sysfs_probed: true,
            architecture: "x86_64".to_string(),
            cpu_logical_cores: cores,
            cpu_model: Some("Test CPU".to_string()),
            memory: Some(MemoryInfo {
                total_bytes: ram_gib * 1024 * 1024 * 1024,
                available_bytes: (ram_gib.saturating_sub(1)) * 1024 * 1024 * 1024,
                swap_total_bytes: 0,
                swap_free_bytes: 0,
            }),
            zram_devices: Vec::new(),
            gpu_vendor: gpu,
            system_product: None,
            has_battery: battery,
        }
    }

    #[test]
    fn four_gb_system_selects_low_resource_and_disables_blur() {
        let hw = make_hw(4, 4, GpuVendor::Intel, true);
        let rec = recommend_profile(&hw);
        assert_eq!(rec.profile, ResolvedProfile::LowResource);
        assert!(!rec.effects.blur_enabled);
        assert_eq!(rec.zram.algorithm, "lz4");
        assert_eq!(rec.local_ai, LocalAiPolicy::CloudOnly);
    }

    #[test]
    fn high_ram_with_only_two_cores_does_not_pick_performance() {
        let hw = make_hw(16, 2, GpuVendor::Amd, false);
        let rec = recommend_profile(&hw);
        assert_eq!(rec.profile, ResolvedProfile::LowResource);
    }

    #[test]
    fn workstation_without_battery_qualifies_for_performance() {
        let hw = make_hw(32, 16, GpuVendor::Amd, false);
        let rec = recommend_profile(&hw);
        assert_eq!(rec.profile, ResolvedProfile::Performance);
        assert_eq!(rec.effects.blur_passes, 4);
        assert_eq!(rec.local_ai, LocalAiPolicy::CloudAndLocalGpu);
    }

    #[test]
    fn virtualbox_disables_blur_even_with_balanced_ram() {
        let hw = make_hw(8, 4, GpuVendor::Virtual("VirtualBox".to_string()), false);
        let rec = recommend_profile(&hw);
        assert_eq!(rec.profile, ResolvedProfile::Balanced);
        assert!(!rec.effects.blur_enabled);
        assert!(!rec.effects.shadows_enabled);
    }
}
