//! Core Linux OS detection, hardware inspection, and performance profile policy for RevoltOS.

pub mod hardware;
pub mod os_release;
pub mod profile;

pub use hardware::{GpuVendor, HardwareSnapshot, MemoryInfo, ZramDevice};
pub use os_release::OsReleaseInfo;
pub use profile::{
    recommend_profile, resolve_effective_profile, CompositorEffects, LocalAiPolicy,
    ProfileRecommendation, ResolvedProfile, ZramPolicy,
};
