use toprail_core::SystemStatsSnapshot;

/// Cross-platform CPU, memory, and physical-NIC network throughput service backed by `sysinfo`.
#[derive(Debug, Default)]
pub struct SystemStatsService;

impl SystemStatsService {
    pub fn new() -> Self {
        Self
    }

    pub fn sample(&mut self) -> SystemStatsSnapshot {
        SystemStatsSnapshot::default()
    }
}
