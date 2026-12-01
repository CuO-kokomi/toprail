use std::time::Instant;

use chrono::Utc;
use sysinfo::{CpuRefreshKind, MemoryRefreshKind, Networks, RefreshKind, System};
use toprail_core::SystemStatsSnapshot;

/// Interface prefixes representing loopback, VPN tunnels, container bridges,
/// peer-to-peer Wi-Fi, or virtual switches excluded to prevent double-counting.
const EXCLUDED_PREFIXES: &[&str] = &[
    "utun",
    "tun",
    "tap",
    "wg",
    "tailscale",
    "docker",
    "veth",
    "br-",
    "bridge",
    "awdl",
    "llw",
    "vmnet",
    "vboxnet",
    "virbr",
    "podman",
    "cni",
    "flannel",
    "zt",
    "gif",
    "stf",
    "anpi",
    "ipsec",
    "ppp",
    "feth",
    "vmenet",
];

/// Case-insensitive substrings found in virtual/tunnel Windows & Linux NIC names.
const EXCLUDED_SUBSTRINGS: &[&str] = &[
    "loopback",
    "hyper-v",
    "vethernet",
    "tailscale",
    "wireguard",
    "wintun",
    "tap-windows",
    "vmware",
    "virtualbox",
];

/// Returns `true` when `interface_name` is a loopback, VPN tunnel, container bridge,
/// or virtual adapter that must be excluded from physical-NIC bandwidth totals.
pub fn is_excluded_interface(interface_name: &str) -> bool {
    let lower = interface_name.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return true;
    }

    // Match `lo`, `lo0`, `lo1`, ... without accidentally matching Windows `Local Area Connection`.
    if lower == "lo"
        || (lower.starts_with("lo")
            && lower.len() > 2
            && lower[2..].bytes().all(|b| b.is_ascii_digit()))
    {
        return true;
    }

    if EXCLUDED_PREFIXES
        .iter()
        .any(|prefix| lower.starts_with(prefix))
    {
        return true;
    }

    if EXCLUDED_SUBSTRINGS
        .iter()
        .any(|needle| lower.contains(needle))
    {
        return true;
    }

    false
}

/// Computes `(rx_bytes_per_sec, tx_bytes_per_sec)` across physical interfaces only.
pub fn compute_filtered_network_rate(deltas: &[(&str, u64, u64)], elapsed_secs: f64) -> (u64, u64) {
    if !elapsed_secs.is_finite() || elapsed_secs <= 0.001 {
        return (0, 0);
    }

    let mut rx_bytes: u64 = 0;
    let mut tx_bytes: u64 = 0;

    for &(iface, rx, tx) in deltas {
        if !is_excluded_interface(iface) {
            rx_bytes = rx_bytes.saturating_add(rx);
            tx_bytes = tx_bytes.saturating_add(tx);
        }
    }

    let rx_rate = ((rx_bytes as f64) / elapsed_secs).round().max(0.0) as u64;
    let tx_rate = ((tx_bytes as f64) / elapsed_secs).round().max(0.0) as u64;
    (rx_rate, tx_rate)
}

/// Cross-platform CPU, memory, and physical-NIC network throughput service backed by `sysinfo`.
///
/// Always computes CPU usage from a proper two-sample tick delta (respecting
/// [`sysinfo::MINIMUM_CPU_UPDATE_INTERVAL`]) rather than returning a boot-time average.
pub struct SystemStatsService {
    system: System,
    networks: Networks,
    last_cpu_refresh: Instant,
    last_net_refresh: Instant,
    last_cpu_percent: f32,
    cpu_primed: bool,
}

impl std::fmt::Debug for SystemStatsService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SystemStatsService")
            .field("last_cpu_percent", &self.last_cpu_percent)
            .field("cpu_primed", &self.cpu_primed)
            .finish()
    }
}

impl Default for SystemStatsService {
    fn default() -> Self {
        Self::new()
    }
}

impl SystemStatsService {
    /// Initializes baseline CPU, RAM, and network counter snapshots.
    pub fn new() -> Self {
        let refresh = RefreshKind::nothing()
            .with_cpu(CpuRefreshKind::nothing().with_cpu_usage())
            .with_memory(MemoryRefreshKind::nothing().with_ram());
        let system = System::new_with_specifics(refresh);
        let networks = Networks::new_with_refreshed_list();
        let now = Instant::now();

        Self {
            system,
            networks,
            last_cpu_refresh: now,
            last_net_refresh: now,
            last_cpu_percent: 0.0,
            cpu_primed: false,
        }
    }

    /// Returns whether at least one valid two-sample CPU delta has been collected.
    pub fn is_cpu_primed(&self) -> bool {
        self.cpu_primed
    }

    /// Collects a non-blocking system stats snapshot.
    ///
    /// On the very first call before [`sysinfo::MINIMUM_CPU_UPDATE_INTERVAL`] has elapsed
    /// since construction, CPU usage remains `0.0` instead of reporting an inaccurate boot average.
    /// Subsequent periodic polls (`>= 200ms` apart) yield true two-sample CPU deltas.
    pub fn sample(&mut self) -> SystemStatsSnapshot {
        let now = Instant::now();

        // Always refresh RAM usage (instant, single syscall).
        self.system
            .refresh_memory_specifics(MemoryRefreshKind::nothing().with_ram());

        // Refresh CPU only when the minimum two-sample delta interval has elapsed.
        if now.duration_since(self.last_cpu_refresh) >= sysinfo::MINIMUM_CPU_UPDATE_INTERVAL {
            self.system.refresh_cpu_usage();
            let raw = self.system.global_cpu_usage();
            self.last_cpu_percent = if raw.is_finite() {
                raw.clamp(0.0, 100.0)
            } else {
                0.0
            };
            self.last_cpu_refresh = now;
            self.cpu_primed = true;
        }

        // Refresh network interfaces and compute bytes/sec excluding VPN & virtual adapters.
        let net_elapsed = now.duration_since(self.last_net_refresh).as_secs_f64();
        let (net_rx_bytes_per_sec, net_tx_bytes_per_sec) = if net_elapsed >= 0.05 {
            self.networks.refresh(true);
            let deltas: Vec<(&str, u64, u64)> = self
                .networks
                .iter()
                .map(|(name, data)| (name.as_str(), data.received(), data.transmitted()))
                .collect();
            self.last_net_refresh = now;
            compute_filtered_network_rate(&deltas, net_elapsed)
        } else {
            (0, 0)
        };

        SystemStatsSnapshot {
            cpu_percent: self.last_cpu_percent,
            memory_used_bytes: self.system.used_memory(),
            memory_total_bytes: self.system.total_memory(),
            net_rx_bytes_per_sec,
            net_tx_bytes_per_sec,
            updated_at: Some(Utc::now()),
        }
    }

    /// Async helper that waits out the remaining [`sysinfo::MINIMUM_CPU_UPDATE_INTERVAL`]
    /// on the first unprimed call so callers immediately receive a valid two-sample CPU delta.
    pub async fn sample_async(&mut self) -> SystemStatsSnapshot {
        if !self.cpu_primed {
            let elapsed = self.last_cpu_refresh.elapsed();
            if let Some(remaining) = sysinfo::MINIMUM_CPU_UPDATE_INTERVAL.checked_sub(elapsed) {
                tokio::time::sleep(remaining).await;
            }
        }
        self.sample()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn excludes_vpn_tunnel_loopback_and_virtual_interfaces() {
        let excluded = [
            "lo",
            "lo0",
            "lo12",
            "Loopback Pseudo-Interface 1",
            "utun0",
            "utun4",
            "tun0",
            "tap0",
            "wg0",
            "tailscale0",
            "Tailscale",
            "docker0",
            "veth9a1b2c",
            "br-1234abcd",
            "bridge0",
            "bridge100",
            "awdl0",
            "llw0",
            "Hyper-V Virtual Ethernet Adapter",
            "vEthernet (WSL)",
            "vEthernet (Default Switch)",
            "WireGuard Tunnel",
            "vmnet8",
            "vboxnet0",
            "virbr0",
            "",
        ];
        for iface in excluded {
            assert!(
                is_excluded_interface(iface),
                "expected interface '{iface}' to be excluded"
            );
        }
    }

    #[test]
    fn keeps_physical_network_interfaces() {
        let physical = [
            "en0",
            "en1",
            "eth0",
            "eth1",
            "enp0s3",
            "ens33",
            "wlan0",
            "wlp2s0",
            "Wi-Fi",
            "Ethernet",
            "Local Area Connection",
            "USB 10/100/1000 LAN",
        ];
        for iface in physical {
            assert!(
                !is_excluded_interface(iface),
                "expected physical interface '{iface}' NOT to be excluded"
            );
        }
    }

    #[test]
    fn anti_vpn_double_counting_sums_physical_only() {
        // Simulate 10 MiB downloaded over Wi-Fi (`en0`) simultaneously echoed on VPN (`utun3`)
        // and Docker (`docker0`) and loopback (`lo0`).
        let deltas = [
            ("en0", 2_000_000, 500_000),
            ("utun3", 2_000_000, 500_000),
            ("tailscale0", 1_000_000, 200_000),
            ("docker0", 500_000, 500_000),
            ("lo0", 10_000_000, 10_000_000),
            ("vEthernet (WSL)", 300_000, 100_000),
        ];

        let (rx_rate, tx_rate) = compute_filtered_network_rate(&deltas, 2.0);
        assert_eq!(rx_rate, 1_000_000);
        assert_eq!(tx_rate, 250_000);

        // Guard near-zero elapsed intervals.
        assert_eq!(compute_filtered_network_rate(&deltas, 0.0), (0, 0));
    }

    #[tokio::test]
    async fn samples_real_system_stats_with_two_sample_cpu_delta() {
        let mut svc = SystemStatsService::new();
        assert!(!svc.is_cpu_primed());

        let snap = svc.sample_async().await;
        assert!(svc.is_cpu_primed());
        assert!(snap.memory_total_bytes > 0);
        assert!(snap.memory_used_bytes <= snap.memory_total_bytes);
        assert!((0.0..=100.0).contains(&snap.cpu_percent));
        assert!(snap.updated_at.is_some());
    }
}
