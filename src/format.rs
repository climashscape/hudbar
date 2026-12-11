use crate::config::{Metric, Slot};
use crate::model::{DiskSnapshot, Snapshot};

const GIB: f64 = 1024.0 * 1024.0 * 1024.0;

pub fn value(slot: &Slot, snapshot: &Snapshot) -> String {
    let missing = "—".to_string();
    match slot.metric {
        Metric::GpuUtil => snapshot
            .gpu
            .map(|gpu| percent(gpu.util_percent as f32))
            .unwrap_or(missing),
        Metric::CpuUtil => snapshot
            .cpu
            .map(|cpu| percent(cpu.util_percent))
            .unwrap_or(missing),
        Metric::RamUtil => snapshot
            .mem
            .map(|mem| {
                let used = mem.total_bytes.saturating_sub(mem.available_bytes);
                gib_pair(used, mem.available_bytes)
            })
            .unwrap_or(missing),
        Metric::VramUtil => snapshot
            .gpu
            .map(|gpu| {
                let unused = gpu.mem_total_bytes.saturating_sub(gpu.mem_used_bytes);
                gib_pair(gpu.mem_used_bytes, unused)
            })
            .unwrap_or(missing),
        Metric::GpuTemp => snapshot
            .gpu
            .and_then(|gpu| gpu.temp_c)
            .map(|value| format!("{value}°C"))
            .unwrap_or(missing),
        Metric::CpuTemp => snapshot
            .cpu
            .and_then(|cpu| cpu.temp_c)
            .map(|value| format!("{value:.0}°C"))
            .unwrap_or(missing),
        Metric::GpuPower => snapshot
            .gpu
            .and_then(|gpu| gpu.power_w)
            .map(|value| format!("{value:.0}W"))
            .unwrap_or(missing),
        Metric::CpuPower => snapshot
            .cpu
            .and_then(|cpu| cpu.power_w)
            .map(|value| format!("{value:.0}W"))
            .unwrap_or(missing),
        Metric::GpuClock => snapshot
            .gpu
            .and_then(|gpu| gpu.clock_mhz)
            .map(|value| format!("{value}MHz"))
            .unwrap_or(missing),
        Metric::CpuClock => snapshot
            .cpu
            .and_then(|cpu| cpu.clock_mhz)
            .map(|value| {
                if value >= 1000 {
                    format!("{:.1}GHz", value as f64 / 1000.0)
                } else {
                    format!("{value}MHz")
                }
            })
            .unwrap_or(missing),
        Metric::GpuFan => snapshot
            .gpu
            .and_then(|gpu| gpu.fan_percent)
            .map(|value| format!("{value}%"))
            .unwrap_or(missing),
        Metric::NetRx => snapshot
            .net
            .as_ref()
            .map(|net| rate(net.rx_bytes_per_sec))
            .unwrap_or(missing),
        Metric::NetTx => snapshot
            .net
            .as_ref()
            .map(|net| rate(net.tx_bytes_per_sec))
            .unwrap_or(missing),
        Metric::DiskTemp => disk(slot, snapshot)
            .map(|disk| format!("{:.0}°C", disk.temp_c))
            .unwrap_or(missing),
        Metric::Fps | Metric::Latency => "N/A".to_string(),
    }
}

pub fn typical_value(metric: Metric) -> &'static str {
    match metric {
        Metric::GpuUtil | Metric::CpuUtil | Metric::GpuFan => "99%",
        Metric::RamUtil | Metric::VramUtil => "9.99/9.99G",
        Metric::GpuTemp | Metric::CpuTemp | Metric::DiskTemp => "99°C",
        Metric::GpuPower | Metric::CpuPower => "99W",
        Metric::GpuClock => "9999MHz",
        Metric::CpuClock => "9.9GHz",
        Metric::NetRx | Metric::NetTx => "99.9MB/s",
        Metric::Fps => "999",
        Metric::Latency => "999ms",
    }
}

pub fn bar_line(slots: &[Slot], snapshot: &Snapshot) -> String {
    let mut line = String::new();
    for (index, slot) in slots.iter().enumerate() {
        if index > 0 {
            let separator = if slots[index - 1].same_section(slot) {
                "  |  "
            } else {
                "    "
            };
            line.push_str(separator);
        }
        line.push_str(&format!("{} {}", slot.label, value(slot, snapshot)));
    }
    line
}

/// Human-readable throughput with SI units, sized for a compact HUD.
pub fn rate(bytes_per_sec: f64) -> String {
    const KILO: f64 = 1000.0;
    let bytes = bytes_per_sec.max(0.0);
    if bytes < KILO {
        format!("{bytes:.0} B/s")
    } else if bytes < 9.95 * KILO {
        format!("{:.1} KB/s", bytes / KILO)
    } else if bytes < 999.5 * KILO {
        format!("{:.0} KB/s", bytes / KILO)
    } else if bytes < 9.95 * KILO * KILO {
        format!("{:.1} MB/s", bytes / KILO / KILO)
    } else if bytes < 999.5 * KILO * KILO {
        format!("{:.0} MB/s", bytes / KILO / KILO)
    } else {
        format!("{:.1} GB/s", bytes / KILO / KILO / KILO)
    }
}

fn disk<'a>(slot: &Slot, snapshot: &'a Snapshot) -> Option<&'a DiskSnapshot> {
    match slot.disk.as_deref() {
        Some(name) => snapshot
            .disks
            .iter()
            .find(|disk| disk.name.eq_ignore_ascii_case(name)),
        None => snapshot
            .disks
            .iter()
            .find(|disk| disk.is_system)
            .or_else(|| (snapshot.disks.len() == 1).then(|| &snapshot.disks[0])),
    }
}

fn percent(value: f32) -> String {
    format!("{:.0}%", value.clamp(0.0, 100.0))
}

fn gib_pair(used_bytes: u64, unused_bytes: u64) -> String {
    format!(
        "{:.2}/{:.2}G",
        used_bytes as f64 / GIB,
        unused_bytes as f64 / GIB
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{CpuSnapshot, GpuSnapshot, MemSnapshot, NetSnapshot};
    use std::time::UNIX_EPOCH;

    fn slot(metric: Metric) -> Slot {
        Slot {
            metric,
            label: String::new(),
            disk: None,
            group: None,
        }
    }

    fn snapshot() -> Snapshot {
        Snapshot {
            timestamp: UNIX_EPOCH,
            cpu: Some(CpuSnapshot {
                util_percent: 12.4,
                temp_c: Some(58.6),
                power_w: Some(20.5),
                clock_mhz: Some(2400),
            }),
            mem: Some(MemSnapshot {
                total_bytes: 32 * 1024 * 1024 * 1024,
                available_bytes: 18 * 1024 * 1024 * 1024,
            }),
            gpu: Some(GpuSnapshot {
                util_percent: 5,
                mem_used_bytes: 3 * 1024 * 1024 * 1024,
                mem_total_bytes: 12 * 1024 * 1024 * 1024,
                temp_c: Some(43),
                power_w: Some(30.3),
                clock_mhz: Some(825),
                fan_percent: Some(30),
            }),
            net: Some(NetSnapshot {
                interface: "wlo1".to_string(),
                rx_bytes_per_sec: 1_234_567.0,
                tx_bytes_per_sec: 12_345.0,
            }),
            disks: vec![
                DiskSnapshot {
                    name: "nvme0n1".to_string(),
                    model: "data".to_string(),
                    temp_c: 44.4,
                    is_system: false,
                },
                DiskSnapshot {
                    name: "nvme1n1".to_string(),
                    model: "system".to_string(),
                    temp_c: 57.6,
                    is_system: true,
                },
            ],
        }
    }

    #[test]
    fn formats_percentages() {
        let snap = snapshot();
        assert_eq!(value(&slot(Metric::GpuUtil), &snap), "5%");
        assert_eq!(value(&slot(Metric::CpuUtil), &snap), "12%");
    }

    #[test]
    fn formats_ram_as_used_and_available_gib() {
        let snap = snapshot();
        assert_eq!(value(&slot(Metric::RamUtil), &snap), "14.00/18.00G");
    }

    #[test]
    fn formats_vram_as_used_and_free_gib() {
        let snap = snapshot();
        assert_eq!(value(&slot(Metric::VramUtil), &snap), "3.00/9.00G");
    }

    #[test]
    fn formats_units() {
        let snap = snapshot();
        assert_eq!(value(&slot(Metric::GpuTemp), &snap), "43°C");
        assert_eq!(value(&slot(Metric::GpuPower), &snap), "30W");
        assert_eq!(value(&slot(Metric::GpuFan), &snap), "30%");
        assert_eq!(value(&slot(Metric::CpuClock), &snap), "2.4GHz");
        assert_eq!(value(&slot(Metric::Fps), &snap), "N/A");
    }

    #[test]
    fn formats_network_rates() {
        let snap = snapshot();
        assert_eq!(value(&slot(Metric::NetRx), &snap), "1.2 MB/s");
        assert_eq!(value(&slot(Metric::NetTx), &snap), "12 KB/s");
        assert_eq!(rate(0.0), "0 B/s");
        assert_eq!(rate(999.0), "999 B/s");
        assert_eq!(rate(1_500.0), "1.5 KB/s");
        assert_eq!(rate(9_960.0), "10 KB/s");
        assert_eq!(rate(999_600.0), "1.0 MB/s");
        assert_eq!(rate(1_234_567_890.0), "1.2 GB/s");
    }

    #[test]
    fn formats_disk_temperature() {
        let snap = snapshot();
        assert_eq!(value(&slot(Metric::DiskTemp), &snap), "58°C");
        let mut explicit = slot(Metric::DiskTemp);
        explicit.disk = Some("nvme0n1".to_string());
        assert_eq!(value(&explicit, &snap), "44°C");
    }

    #[test]
    fn missing_values_use_dash() {
        let snap = Snapshot::default();
        assert_eq!(value(&slot(Metric::GpuUtil), &snap), "—");
        assert_eq!(value(&slot(Metric::NetRx), &snap), "—");
        assert_eq!(value(&slot(Metric::DiskTemp), &snap), "—");
    }

    #[test]
    fn groups_cli_sections() {
        let snap = snapshot();
        let mut gpu = slot(Metric::GpuUtil);
        gpu.label = "GPU".to_string();
        gpu.group = Some("GPU".to_string());
        let mut temp = slot(Metric::GpuTemp);
        temp.label = "T".to_string();
        temp.group = Some("GPU".to_string());
        let mut cpu = slot(Metric::CpuUtil);
        cpu.label = "CPU".to_string();
        cpu.group = Some("CPU".to_string());
        assert_eq!(
            bar_line(&[gpu, temp, cpu], &snap),
            "GPU 5%  |  T 43°C    CPU 12%"
        );
    }
}
