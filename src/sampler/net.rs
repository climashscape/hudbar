use std::fs;
use std::thread;
use std::time::{Duration, Instant};

use crate::model::NetSnapshot;

pub struct NetSampler {
    configured: String,
    interface: Option<String>,
    last: Option<CounterSample>,
    last_resolve: Instant,
}

struct CounterSample {
    interface: String,
    rx_bytes: u64,
    tx_bytes: u64,
    at: Instant,
}

#[derive(Debug)]
pub struct InterfaceRate {
    pub name: String,
    pub state: String,
    pub rx_bytes_per_sec: f64,
    pub tx_bytes_per_sec: f64,
}

impl NetSampler {
    pub fn new(configured: &str) -> Self {
        Self {
            configured: configured.to_string(),
            interface: None,
            last: None,
            last_resolve: Instant::now(),
        }
    }

    pub fn sample(&mut self) -> Option<NetSnapshot> {
        let follow_route =
            self.configured == "auto" && self.last_resolve.elapsed() >= Duration::from_secs(30);
        if self.interface.is_none() || follow_route {
            let resolved = resolve_interface(&self.configured);
            if resolved != self.interface {
                self.interface = resolved;
                self.last = None;
            }
            self.last_resolve = Instant::now();
        }
        let interface = self.interface.clone()?;
        let Some((rx_bytes, tx_bytes)) = read_counters(&interface) else {
            // The interface disappeared (Wi-Fi roam, VPN down); rediscover.
            self.interface = None;
            self.last = None;
            return None;
        };
        let now = Instant::now();
        let previous = self.last.replace(CounterSample {
            interface: interface.clone(),
            rx_bytes,
            tx_bytes,
            at: now,
        })?;
        if previous.interface != interface {
            return None;
        }
        let elapsed = now.duration_since(previous.at).as_secs_f64();
        if elapsed < 0.05 || rx_bytes < previous.rx_bytes || tx_bytes < previous.tx_bytes {
            return None;
        }
        Some(NetSnapshot {
            interface,
            rx_bytes_per_sec: (rx_bytes - previous.rx_bytes) as f64 / elapsed,
            tx_bytes_per_sec: (tx_bytes - previous.tx_bytes) as f64 / elapsed,
        })
    }
}

/// Resolve `"auto"` to the interface that carries the default route, so the
/// reading matches the physical link rather than a TUN or VPN device.
pub fn resolve_interface(configured: &str) -> Option<String> {
    if configured != "auto" {
        return interface_exists(configured).then(|| configured.to_string());
    }
    default_route_interface().or_else(active_interface)
}

fn default_route_interface() -> Option<String> {
    let text = fs::read_to_string("/proc/net/route").ok()?;
    let mut best: Option<(u32, String)> = None;
    for line in text.lines().skip(1) {
        let fields: Vec<&str> = line.split_whitespace().collect();
        if fields.len() < 8 || fields[1] != "00000000" {
            continue;
        }
        let Ok(metric) = fields[6].parse::<u32>() else {
            continue;
        };
        if best.as_ref().is_none_or(|(current, _)| metric < *current) {
            best = Some((metric, fields[0].to_string()));
        }
    }
    best.map(|(_, interface)| interface)
        .filter(|interface| interface_exists(interface))
}

fn active_interface() -> Option<String> {
    let mut names: Vec<String> = fs::read_dir("/sys/class/net")
        .ok()?
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().to_string())
        .filter(|name| name != "lo")
        .collect();
    names.sort();
    names.into_iter().find(|name| {
        interface_exists(name)
            && fs::read_to_string(format!("/sys/class/net/{name}/operstate"))
                .is_ok_and(|state| state.trim() == "up")
            && fs::read_to_string(format!("/sys/class/net/{name}/type"))
                .is_ok_and(|kind| kind.trim() == "1")
    })
}

fn interface_exists(interface: &str) -> bool {
    !interface.is_empty() && interface != "auto" && counters(interface).is_some()
}

fn read_counters(interface: &str) -> Option<(u64, u64)> {
    counters(interface)
}

fn counters(interface: &str) -> Option<(u64, u64)> {
    let read = |name: &str| -> Option<u64> {
        fs::read_to_string(format!("/sys/class/net/{interface}/statistics/{name}"))
            .ok()?
            .trim()
            .parse()
            .ok()
    };
    Some((read("rx_bytes")?, read("tx_bytes")?))
}

pub fn interface_names() -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir("/sys/class/net")
        .map(|entries| {
            entries
                .flatten()
                .map(|entry| entry.file_name().to_string_lossy().to_string())
                .filter(|name| name != "lo")
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

pub fn interface_rates(duration: Duration) -> Vec<InterfaceRate> {
    let names = interface_names();
    let first: Vec<Option<(u64, u64)>> = names.iter().map(|name| counters(name)).collect();
    let started = Instant::now();
    thread::sleep(duration);
    let elapsed = started.elapsed().as_secs_f64();
    names
        .into_iter()
        .zip(first)
        .map(|(name, before)| {
            let after = counters(&name);
            let (rx_bytes_per_sec, tx_bytes_per_sec) = match (before, after) {
                (Some((rx0, tx0)), Some((rx1, tx1)))
                    if elapsed > 0.0 && rx1 >= rx0 && tx1 >= tx0 =>
                {
                    ((rx1 - rx0) as f64 / elapsed, (tx1 - tx0) as f64 / elapsed)
                }
                _ => (0.0, 0.0),
            };
            let state = interface_state(&name);
            InterfaceRate {
                name,
                state,
                rx_bytes_per_sec,
                tx_bytes_per_sec,
            }
        })
        .collect()
}

/// TUN devices report `unknown` while up; fall back to the IFF_UP flag.
fn interface_state(name: &str) -> String {
    let state = read_trim(format!("/sys/class/net/{name}/operstate"))
        .unwrap_or_else(|| "unknown".to_string());
    if state != "unknown" {
        return state;
    }
    let flags = read_trim(format!("/sys/class/net/{name}/flags"))
        .and_then(|flags| u32::from_str_radix(flags.trim_start_matches("0x"), 16).ok())
        .unwrap_or(0);
    if flags & 0x1 != 0 {
        "up".to_string()
    } else {
        state
    }
}

fn read_trim(path: impl AsRef<std::path::Path>) -> Option<String> {
    fs::read_to_string(path)
        .ok()
        .map(|text| text.trim().to_string())
}
