//! Read-only Linux `/proc` and `/sys` hardware detection with deterministic parsers.

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

/// Detected memory statistics in bytes parsed from `/proc/meminfo`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryInfo {
    /// Total usable physical RAM in bytes.
    pub total_bytes: u64,
    /// Estimated available RAM in bytes without swapping.
    pub available_bytes: u64,
    /// Total swap space in bytes.
    pub swap_total_bytes: u64,
    /// Free swap space in bytes.
    pub swap_free_bytes: u64,
}

/// Detected active ZRAM block device entry under `/sys/block/zram*`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZramDevice {
    /// Block device name (e.g. `zram0`).
    pub name: String,
    /// Configured virtual disk size in bytes (`disksize`).
    pub disksize_bytes: u64,
    /// Active compression algorithm (e.g. `zstd` or `lz4`), if readable.
    pub compression_algorithm: Option<String>,
}

/// Primary DRM GPU vendor or virtualization adapter classification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GpuVendor {
    /// Intel integrated or Arc graphics (`0x8086`).
    Intel,
    /// AMD Radeon graphics (`0x1002` / `0x1022`).
    Amd,
    /// NVIDIA GeForce / Quadro / RTX (`0x10de`).
    Nvidia,
    /// Virtualized display adapter (`VirtualBox`, `QEMU`, `VMware`, `VirtIO`).
    Virtual(String),
    /// Unrecognized PCI vendor ID.
    Other(String),
    /// No DRM vendor file readable (non-Linux host or headless environment).
    Unknown,
}

/// Consolidated hardware telemetry snapshot used by `revoltctl` and profile policies.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HardwareSnapshot {
    /// `true` when Linux procfs/sysfs metrics were queried directly.
    pub linux_sysfs_probed: bool,
    /// Target CPU architecture (`x86_64`, `aarch64`, etc.).
    pub architecture: String,
    /// Logical hardware thread count.
    pub cpu_logical_cores: usize,
    /// CPU marketing/model string when exposed in `/proc/cpuinfo`.
    pub cpu_model: Option<String>,
    /// Physical memory metrics when readable via `/proc/meminfo`.
    pub memory: Option<MemoryInfo>,
    /// Active ZRAM devices on the host.
    pub zram_devices: Vec<ZramDevice>,
    /// Detected GPU vendor / virtualization hint.
    pub gpu_vendor: GpuVendor,
    /// DMI system product name (e.g. `VirtualBox`, `ThinkPad...`) when available.
    pub system_product: Option<String>,
    /// `true` if a battery power supply is present under `/sys/class/power_supply`.
    pub has_battery: bool,
}

impl HardwareSnapshot {
    /// Performs a read-only hardware probe using non-blocking kernel sysfs/procfs reads.
    pub fn detect() -> Self {
        let cpu_logical_cores = std::thread::available_parallelism()
            .map(std::num::NonZeroUsize::get)
            .unwrap_or(1);

        let linux_sysfs_probed = Path::new("/proc/meminfo").exists();

        let memory = fs::read_to_string("/proc/meminfo")
            .ok()
            .and_then(|raw| parse_proc_meminfo(&raw));

        let cpu_model = fs::read_to_string("/proc/cpuinfo")
            .ok()
            .and_then(|raw| parse_proc_cpuinfo_model(&raw));

        let system_product = fs::read_to_string("/sys/class/dmi/id/product_name")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

        let gpu_vendor = detect_drm_gpu_vendor(system_product.as_deref());
        let zram_devices = detect_zram_devices();
        let has_battery = detect_battery_present();

        Self {
            linux_sysfs_probed,
            architecture: std::env::consts::ARCH.to_string(),
            cpu_logical_cores,
            cpu_model,
            memory,
            zram_devices,
            gpu_vendor,
            system_product,
            has_battery,
        }
    }

    /// Returns total physical RAM in GiB when available.
    pub fn ram_gib(&self) -> Option<f64> {
        self.memory
            .map(|m| m.total_bytes as f64 / (1024.0 * 1024.0 * 1024.0))
    }

    /// Returns `true` if running inside a recognized virtual machine display or DMI environment.
    pub fn is_virtualized(&self) -> bool {
        if matches!(self.gpu_vendor, GpuVendor::Virtual(_)) {
            return true;
        }
        if let Some(product) = &self.system_product {
            let lower = product.to_ascii_lowercase();
            return lower.contains("virtualbox")
                || lower.contains("qemu")
                || lower.contains("kvm")
                || lower.contains("vmware")
                || lower.contains("bochs");
        }
        false
    }
}

/// Parses Linux `/proc/meminfo` KiB counters into exact byte counts.
pub fn parse_proc_meminfo(raw: &str) -> Option<MemoryInfo> {
    let mut total_kib = None;
    let mut avail_kib = None;
    let mut free_kib = None;
    let mut swap_total_kib = 0u64;
    let mut swap_free_kib = 0u64;

    for line in raw.lines() {
        let Some((key, rest)) = line.split_once(':') else {
            continue;
        };
        let value = rest
            .split_whitespace()
            .next()
            .and_then(|num| num.parse::<u64>().ok());
        let Some(kib) = value else {
            continue;
        };

        match key.trim() {
            "MemTotal" => total_kib = Some(kib),
            "MemAvailable" => avail_kib = Some(kib),
            "MemFree" => free_kib = Some(kib),
            "SwapTotal" => swap_total_kib = kib,
            "SwapFree" => swap_free_kib = kib,
            _ => {}
        }
    }

    let total_bytes = total_kib?.saturating_mul(1024);
    let available_bytes = avail_kib.or(free_kib).unwrap_or(0).saturating_mul(1024);

    Some(MemoryInfo {
        total_bytes,
        available_bytes,
        swap_total_bytes: swap_total_kib.saturating_mul(1024),
        swap_free_bytes: swap_free_kib.saturating_mul(1024),
    })
}

/// Extracts the first `model name` line from `/proc/cpuinfo`.
pub fn parse_proc_cpuinfo_model(raw: &str) -> Option<String> {
    for line in raw.lines() {
        let Some((key, val)) = line.split_once(':') else {
            continue;
        };
        if key.trim().eq_ignore_ascii_case("model name") {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    None
}

/// Decodes a Linux PCI vendor ID string (e.g. `0x8086`) into a [`GpuVendor`].
pub fn decode_pci_vendor(vendor_hex: &str) -> GpuVendor {
    match vendor_hex.trim().to_ascii_lowercase().as_str() {
        "0x8086" => GpuVendor::Intel,
        "0x1002" | "0x1022" => GpuVendor::Amd,
        "0x10de" => GpuVendor::Nvidia,
        "0x80ee" => GpuVendor::Virtual("VirtualBox".to_string()),
        "0x15ad" => GpuVendor::Virtual("VMware SVGA".to_string()),
        "0x1234" => GpuVendor::Virtual("QEMU VGA".to_string()),
        "0x1af4" => GpuVendor::Virtual("VirtIO GPU".to_string()),
        "" => GpuVendor::Unknown,
        other => GpuVendor::Other(other.to_string()),
    }
}

/// Extracts the currently active bracketed algorithm from `/sys/block/zram*/comp_algorithm`.
///
/// Linux formats active selection as `lzo lz4 [zstd]`.
pub fn parse_active_zram_algorithm(raw: &str) -> Option<String> {
    if let (Some(start), Some(end)) = (raw.find('['), raw.find(']')) {
        if end > start + 1 {
            return Some(raw[start + 1..end].to_string());
        }
    }
    raw.split_whitespace().next().map(str::to_string)
}

fn detect_drm_gpu_vendor(system_product: Option<&str>) -> GpuVendor {
    let drm_dir = Path::new("/sys/class/drm");
    if let Ok(entries) = fs::read_dir(drm_dir) {
        let mut fallback_other = None;
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name_str = name.to_string_lossy();
            if !name_str.starts_with("card") || name_str.contains('-') {
                continue;
            }
            let vendor_path = entry.path().join("device").join("vendor");
            if let Ok(raw_vendor) = fs::read_to_string(vendor_path) {
                let decoded = decode_pci_vendor(&raw_vendor);
                match decoded {
                    GpuVendor::Intel
                    | GpuVendor::Amd
                    | GpuVendor::Nvidia
                    | GpuVendor::Virtual(_) => {
                        return decoded;
                    }
                    GpuVendor::Other(_) => fallback_other = Some(decoded),
                    GpuVendor::Unknown => {}
                }
            }
        }
        if let Some(other) = fallback_other {
            return other;
        }
    }

    if let Some(product) = system_product {
        let lower = product.to_ascii_lowercase();
        if lower.contains("virtualbox") {
            return GpuVendor::Virtual("VirtualBox".to_string());
        }
        if lower.contains("qemu") || lower.contains("kvm") {
            return GpuVendor::Virtual("QEMU/KVM".to_string());
        }
    }

    GpuVendor::Unknown
}

fn detect_zram_devices() -> Vec<ZramDevice> {
    let mut devices = Vec::new();
    let block_dir = Path::new("/sys/block");
    let Ok(entries) = fs::read_dir(block_dir) else {
        return devices;
    };

    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if !name.starts_with("zram") {
            continue;
        }
        let disksize_bytes = fs::read_to_string(entry.path().join("disksize"))
            .ok()
            .and_then(|s| s.trim().parse::<u64>().ok())
            .unwrap_or(0);
        if disksize_bytes == 0 {
            continue;
        }
        let compression_algorithm = fs::read_to_string(entry.path().join("comp_algorithm"))
            .ok()
            .and_then(|raw| parse_active_zram_algorithm(&raw));

        devices.push(ZramDevice {
            name,
            disksize_bytes,
            compression_algorithm,
        });
    }

    devices
}

fn detect_battery_present() -> bool {
    let ps_dir = Path::new("/sys/class/power_supply");
    let Ok(entries) = fs::read_dir(ps_dir) else {
        return false;
    };

    for entry in entries.flatten() {
        if let Ok(kind) = fs::read_to_string(entry.path().join("type")) {
            if kind.trim().eq_ignore_ascii_case("Battery") {
                return true;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_proc_meminfo_accurately() -> Result<(), Box<dyn std::error::Error>> {
        let sample = "\
MemTotal:        8097240 kB
MemFree:         1234560 kB
MemAvailable:    5432100 kB
SwapTotal:       4048620 kB
SwapFree:        4048620 kB
";
        let mem = parse_proc_meminfo(sample).ok_or("failed to parse sample meminfo")?;
        assert_eq!(mem.total_bytes, 8097240 * 1024);
        assert_eq!(mem.available_bytes, 5432100 * 1024);
        assert_eq!(mem.swap_total_bytes, 4048620 * 1024);
        Ok(())
    }

    #[test]
    fn parses_cpu_model_and_gpu_vendors() {
        let cpu_raw = concat!(
            "processor\t: 0\n",
            "vendor_id\t: GenuineIntel\n",
            "model name\t: Intel(R) Core(TM) i7-13700H\n",
        );
        assert_eq!(
            parse_proc_cpuinfo_model(cpu_raw).as_deref(),
            Some("Intel(R) Core(TM) i7-13700H")
        );
        assert_eq!(decode_pci_vendor("0x8086\n"), GpuVendor::Intel);
        assert_eq!(decode_pci_vendor("0x1002"), GpuVendor::Amd);
        assert_eq!(decode_pci_vendor("0x10de"), GpuVendor::Nvidia);
        assert_eq!(
            decode_pci_vendor("0x80ee"),
            GpuVendor::Virtual("VirtualBox".to_string())
        );
        assert_eq!(
            parse_active_zram_algorithm("lzo lz4 [zstd] deflate"),
            Some("zstd".to_string())
        );
    }
}
