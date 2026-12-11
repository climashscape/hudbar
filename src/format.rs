use crate::config::{Metric, Slot};
use crate::model::Snapshot;

pub fn value(metric: Metric, snapshot: &Snapshot) -> String {
    let missing = "—".to_string();
    match metric {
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
            .map(|mem| percent(mem.used_percent()))
            .unwrap_or(missing),
        Metric::VramUtil => snapshot
            .gpu
            .and_then(|gpu| gpu.vram_percent())
            .map(percent)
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
        Metric::Fps | Metric::Latency => "N/A".to_string(),
    }
}

pub fn typical_value(metric: Metric) -> &'static str {
    match metric {
        Metric::GpuUtil | Metric::CpuUtil | Metric::RamUtil | Metric::VramUtil | Metric::GpuFan => {
            "99%"
        }
        Metric::GpuTemp | Metric::CpuTemp => "99°C",
        Metric::GpuPower | Metric::CpuPower => "99W",
        Metric::GpuClock => "9999MHz",
        Metric::CpuClock => "9.9GHz",
        Metric::Fps => "999",
        Metric::Latency => "999ms",
    }
}

pub fn bar_line(slots: &[Slot], snapshot: &Snapshot) -> String {
    slots
        .iter()
        .map(|slot| format!("{} {}", slot.label, value(slot.metric, snapshot)))
        .collect::<Vec<_>>()
        .join("  |  ")
}

fn percent(value: f32) -> String {
    format!("{:.0}%", value.clamp(0.0, 100.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{CpuSnapshot, GpuSnapshot, MemSnapshot};
    use std::time::UNIX_EPOCH;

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
        }
    }

    #[test]
    fn formats_percentages() {
        let snap = snapshot();
        assert_eq!(value(Metric::GpuUtil, &snap), "5%");
        assert_eq!(value(Metric::CpuUtil, &snap), "12%");
        assert_eq!(value(Metric::RamUtil, &snap), "44%");
        assert_eq!(value(Metric::VramUtil, &snap), "25%");
    }

    #[test]
    fn formats_units() {
        let snap = snapshot();
        assert_eq!(value(Metric::GpuTemp, &snap), "43°C");
        assert_eq!(value(Metric::GpuPower, &snap), "30W");
        assert_eq!(value(Metric::GpuFan, &snap), "30%");
        assert_eq!(value(Metric::CpuClock, &snap), "2.4GHz");
        assert_eq!(value(Metric::Fps, &snap), "N/A");
    }

    #[test]
    fn missing_values_use_dash() {
        let snap = Snapshot::default();
        assert_eq!(value(Metric::GpuUtil, &snap), "—");
    }
}
