use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::json;

#[derive(Debug, Clone)]
pub struct Snapshot {
    pub timestamp: SystemTime,
    pub cpu: Option<CpuSnapshot>,
    pub mem: Option<MemSnapshot>,
    pub gpu: Option<GpuSnapshot>,
    pub net: Option<NetSnapshot>,
    pub disks: Vec<DiskSnapshot>,
}

impl Default for Snapshot {
    fn default() -> Self {
        Self {
            timestamp: UNIX_EPOCH,
            cpu: None,
            mem: None,
            gpu: None,
            net: None,
            disks: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct CpuSnapshot {
    pub util_percent: f32,
    pub temp_c: Option<f32>,
    pub power_w: Option<f32>,
    pub clock_mhz: Option<u32>,
}

#[derive(Debug, Clone, Copy)]
pub struct MemSnapshot {
    pub total_bytes: u64,
    pub available_bytes: u64,
}

impl MemSnapshot {
    pub fn used_percent(&self) -> f32 {
        if self.total_bytes == 0 {
            return 0.0;
        }
        let used = self.total_bytes.saturating_sub(self.available_bytes);
        (used as f64 / self.total_bytes as f64 * 100.0) as f32
    }
}

#[derive(Debug, Clone, Copy)]
pub struct GpuSnapshot {
    pub util_percent: u32,
    pub mem_used_bytes: u64,
    pub mem_total_bytes: u64,
    pub temp_c: Option<u32>,
    pub power_w: Option<f32>,
    pub clock_mhz: Option<u32>,
    pub fan_percent: Option<u32>,
}

impl GpuSnapshot {
    pub fn vram_percent(&self) -> Option<f32> {
        if self.mem_total_bytes == 0 {
            return None;
        }
        Some((self.mem_used_bytes as f64 / self.mem_total_bytes as f64 * 100.0) as f32)
    }
}

#[derive(Debug, Clone)]
pub struct NetSnapshot {
    pub interface: String,
    pub rx_bytes_per_sec: f64,
    pub tx_bytes_per_sec: f64,
}

#[derive(Debug, Clone)]
pub struct DiskSnapshot {
    pub name: String,
    pub model: String,
    pub temp_c: f32,
    pub is_system: bool,
}

impl Snapshot {
    pub fn timestamp_ms(&self) -> u64 {
        self.timestamp
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64
    }

    pub fn to_json(&self) -> serde_json::Value {
        let cpu = self.cpu.map(|c| {
            json!({
                "util_percent": round1(c.util_percent as f64),
                "temp_c": c.temp_c.map(|v| round1(v as f64)),
                "power_w": c.power_w.map(|v| round1(v as f64)),
                "clock_mhz": c.clock_mhz,
            })
        });
        let memory = self.mem.map(|m| {
            json!({
                "total_bytes": m.total_bytes,
                "available_bytes": m.available_bytes,
                "used_percent": round1(m.used_percent() as f64),
            })
        });
        let gpu = self.gpu.map(|g| {
            json!({
                "util_percent": g.util_percent,
                "vram_used_bytes": g.mem_used_bytes,
                "vram_total_bytes": g.mem_total_bytes,
                "vram_percent": g.vram_percent().map(|v| round1(v as f64)),
                "temp_c": g.temp_c,
                "power_w": g.power_w.map(|v| round1(v as f64)),
                "clock_mhz": g.clock_mhz,
                "fan_percent": g.fan_percent,
            })
        });
        let network = self.net.as_ref().map(|n| {
            json!({
                "interface": n.interface,
                "rx_bytes_per_sec": round1(n.rx_bytes_per_sec),
                "tx_bytes_per_sec": round1(n.tx_bytes_per_sec),
            })
        });
        let disks: Vec<_> = self
            .disks
            .iter()
            .map(|d| {
                json!({
                    "name": d.name,
                    "model": d.model,
                    "temp_c": round1(d.temp_c as f64),
                    "system": d.is_system,
                })
            })
            .collect();
        json!({
            "timestamp_ms": self.timestamp_ms(),
            "cpu": cpu,
            "memory": memory,
            "gpu": gpu,
            "network": network,
            "disks": disks,
        })
    }
}

fn round1(value: f64) -> f64 {
    (value * 10.0).round() / 10.0
}
