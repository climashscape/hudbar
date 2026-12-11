use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};

use crate::paths;
use crate::util;

pub const DEFAULT_CONFIG: &str = include_str!("../config/default.toml");

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub general: General,
    pub slots: Vec<Slot>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct General {
    pub interval_ms: u64,
    pub gpu_index: u32,
    pub cpu_iowait_as_busy: bool,
    #[serde(default = "default_network_interface")]
    pub network_interface: String,

    pub monitor: String,
    pub position: String,
    pub margin_x: i32,
    pub margin_y: i32,
    pub offset_x: i32,
    pub offset_y: i32,

    pub bar_height: i32,
    pub padding_x: i32,
    pub padding_y: i32,
    pub slot_padding: i32,
    #[serde(default = "default_section_gap")]
    pub section_gap: i32,
    pub label_value_gap: i32,
    pub font_family: String,
    pub font_size_pt: f64,

    pub background_color: String,
    pub background_opacity: f64,
    pub border_color: String,
    pub border_opacity: f64,
    pub corner_radius: f64,
    pub label_color: String,
    pub value_color: String,
    pub separator_color: String,
    pub separator_opacity: f64,

    pub always_on_top: bool,
    pub click_through: bool,
    pub start_hidden: bool,
    pub hotkey: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Slot {
    pub metric: Metric,
    pub label: String,
    /// Disk kernel name for `disk_temp` slots; `None` means the system disk.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disk: Option<String>,
    /// Optional section name; adjacent slots with the same group share a section.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
}

impl Slot {
    /// Named groups join only when both slots name the same group; consecutive
    /// ungrouped slots form one default section.
    pub fn same_section(&self, other: &Self) -> bool {
        match (&self.group, &other.group) {
            (Some(a), Some(b)) => a == b,
            (None, None) => true,
            _ => false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Metric {
    GpuUtil,
    CpuUtil,
    RamUtil,
    VramUtil,
    GpuTemp,
    CpuTemp,
    GpuPower,
    CpuPower,
    GpuClock,
    CpuClock,
    GpuFan,
    NetRx,
    NetTx,
    DiskTemp,
    Fps,
    Latency,
}

impl Metric {
    pub fn default_label(self) -> &'static str {
        match self {
            Self::GpuUtil => "GPU",
            Self::CpuUtil => "CPU",
            Self::RamUtil => "RAM",
            Self::VramUtil => "VRAM",
            Self::GpuTemp => "GPU T",
            Self::CpuTemp => "CPU T",
            Self::GpuPower => "GPU W",
            Self::CpuPower => "CPU W",
            Self::GpuClock => "GPU CLK",
            Self::CpuClock => "CPU CLK",
            Self::GpuFan => "GPU FAN",
            Self::NetRx => "↓",
            Self::NetTx => "↑",
            Self::DiskTemp => "DISK",
            Self::Fps => "FPS",
            Self::Latency => "LAT",
        }
    }
}

fn default_network_interface() -> String {
    "auto".to_string()
}

fn default_section_gap() -> i32 {
    12
}

impl Config {
    pub fn default_config() -> Self {
        toml::from_str(DEFAULT_CONFIG).expect("embedded default config must parse")
    }

    pub fn load(path: Option<PathBuf>) -> Result<(Self, PathBuf)> {
        let path = match path {
            Some(path) => path,
            None => paths::config_path()?,
        };
        if !path.exists() {
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)
                    .with_context(|| format!("create config directory {}", parent.display()))?;
            }
            fs::write(&path, DEFAULT_CONFIG)
                .with_context(|| format!("write default config {}", path.display()))?;
            log::info!("wrote default config to {}", path.display());
        }
        let text =
            fs::read_to_string(&path).with_context(|| format!("read config {}", path.display()))?;
        let mut config: Self =
            toml::from_str(&text).with_context(|| format!("parse config {}", path.display()))?;
        config.normalize()?;
        Ok((config, path))
    }

    pub fn normalize(&mut self) -> Result<()> {
        if self.general.interval_ms < 200 || self.general.interval_ms > 10_000 {
            bail!("interval_ms must be between 200 and 10000");
        }
        if !(6.0..=48.0).contains(&self.general.font_size_pt) {
            bail!("font_size_pt must be between 6 and 48");
        }
        if !(24..=200).contains(&self.general.bar_height) {
            bail!("bar_height must be between 24 and 200");
        }
        for (name, value) in [
            ("padding_x", self.general.padding_x),
            ("padding_y", self.general.padding_y),
            ("slot_padding", self.general.slot_padding),
            ("section_gap", self.general.section_gap),
            ("label_value_gap", self.general.label_value_gap),
            ("margin_x", self.general.margin_x),
            ("margin_y", self.general.margin_y),
        ] {
            if value < 0 {
                bail!("{name} must not be negative");
            }
        }
        if self.general.corner_radius < 0.0 {
            bail!("corner_radius must not be negative");
        }
        for (name, value) in [
            ("background_opacity", self.general.background_opacity),
            ("border_opacity", self.general.border_opacity),
            ("separator_opacity", self.general.separator_opacity),
        ] {
            if !(0.0..=1.0).contains(&value) {
                bail!("{name} must be between 0 and 1");
            }
        }
        for (name, value) in [
            ("background_color", &self.general.background_color),
            ("border_color", &self.general.border_color),
            ("label_color", &self.general.label_color),
            ("value_color", &self.general.value_color),
            ("separator_color", &self.general.separator_color),
        ] {
            util::parse_color(value).with_context(|| format!("{name} is invalid"))?;
        }
        if self.general.monitor != "primary" {
            self.general
                .monitor
                .parse::<usize>()
                .context("monitor must be \"primary\" or a monitor index")?;
        }
        if !matches!(
            self.general.position.as_str(),
            "top-left"
                | "top-center"
                | "top-right"
                | "middle-left"
                | "middle-center"
                | "middle-right"
                | "bottom-left"
                | "bottom-center"
                | "bottom-right"
        ) {
            bail!("position must be one of top-left, top-center, top-right, middle-*, bottom-*");
        }
        if self.slots.is_empty() {
            bail!("at least one [[slots]] entry is required");
        }
        let interface = self.general.network_interface.trim();
        if interface.is_empty() {
            bail!("network_interface must not be empty");
        }
        if interface != "auto"
            && (interface.len() > 15
                || interface.contains('/')
                || interface.chars().any(char::is_whitespace))
        {
            bail!("network_interface must be \"auto\" or a Linux interface name");
        }
        self.general.network_interface = interface.to_string();

        let mut seen = HashSet::new();
        for slot in &mut self.slots {
            if slot.label.trim().is_empty() {
                slot.label = slot.metric.default_label().to_string();
            }
            let group = slot
                .group
                .as_deref()
                .map(str::trim)
                .filter(|group| !group.is_empty())
                .map(str::to_string);
            slot.group = group;
            if slot.metric == Metric::DiskTemp {
                let normalized = {
                    let disk = slot
                        .disk
                        .as_deref()
                        .map(str::trim)
                        .filter(|d| !d.is_empty());
                    match disk {
                        None | Some("auto") => None,
                        Some(disk)
                            if disk
                                .chars()
                                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') =>
                        {
                            Some(disk.to_string())
                        }
                        Some(_) => bail!("disk must be \"auto\" or a kernel disk name"),
                    }
                };
                slot.disk = normalized;
            } else if slot.disk.is_some() {
                bail!("disk is only valid for disk_temp slots");
            }
            if !seen.insert((slot.metric, slot.disk.clone())) {
                match &slot.disk {
                    Some(disk) => bail!("duplicate metric {:?} for disk {disk}", slot.metric),
                    None => bail!("duplicate metric {:?} in [[slots]]", slot.metric),
                }
            }
        }
        Ok(())
    }
}

impl Default for Config {
    fn default() -> Self {
        Self::default_config()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_parses() {
        let config = Config::default_config();
        assert_eq!(config.slots.len(), 4);
        assert_eq!(config.general.interval_ms, 1000);
        assert_eq!(config.general.section_gap, 12);
    }

    #[test]
    fn rejects_duplicate_metric() {
        let mut config = Config::default_config();
        config.slots[1].metric = config.slots[0].metric;
        assert!(config.normalize().is_err());
    }

    #[test]
    fn fills_empty_label() {
        let mut config = Config::default_config();
        config.slots[0].label.clear();
        config.normalize().unwrap();
        assert_eq!(config.slots[0].label, "GPU");
    }

    #[test]
    fn missing_network_interface_defaults_to_auto() {
        let text = DEFAULT_CONFIG.replace("network_interface = \"auto\"\n", "");
        let config: Config = toml::from_str(&text).unwrap();
        assert_eq!(config.general.network_interface, "auto");
    }

    #[test]
    fn allows_one_disk_slot_per_disk() {
        let mut config = Config::default_config();
        config.slots = vec![
            Slot {
                metric: Metric::DiskTemp,
                label: "SYS".to_string(),
                disk: None,
                group: None,
            },
            Slot {
                metric: Metric::DiskTemp,
                label: "DATA".to_string(),
                disk: Some("nvme0n1".to_string()),
                group: None,
            },
        ];
        config.normalize().unwrap();
        assert_eq!(config.slots[1].disk.as_deref(), Some("nvme0n1"));
    }

    #[test]
    fn rejects_duplicate_disk_and_misplaced_disk() {
        let mut config = Config::default_config();
        config.slots = vec![
            Slot {
                metric: Metric::DiskTemp,
                label: "A".to_string(),
                disk: Some("nvme0n1".to_string()),
                group: None,
            },
            Slot {
                metric: Metric::DiskTemp,
                label: "B".to_string(),
                disk: Some("nvme0n1".to_string()),
                group: None,
            },
        ];
        assert!(config.normalize().is_err());

        let mut config = Config::default_config();
        config.slots[0].disk = Some("nvme0n1".to_string());
        assert!(config.normalize().is_err());
    }

    #[test]
    fn joins_same_sections() {
        let mut config = Config::default_config();
        config.slots = vec![
            Slot {
                metric: Metric::GpuUtil,
                label: "GPU".to_string(),
                disk: None,
                group: Some("GPU".to_string()),
            },
            Slot {
                metric: Metric::GpuTemp,
                label: "GPU T".to_string(),
                disk: None,
                group: Some("GPU".to_string()),
            },
            Slot {
                metric: Metric::CpuUtil,
                label: "CPU".to_string(),
                disk: None,
                group: Some("CPU".to_string()),
            },
        ];
        config.normalize().unwrap();
        assert!(config.slots[0].same_section(&config.slots[1]));
        assert!(!config.slots[1].same_section(&config.slots[2]));

        let mut ungrouped_a = config.slots[0].clone();
        ungrouped_a.group = None;
        let mut ungrouped_b = config.slots[1].clone();
        ungrouped_b.group = None;
        assert!(ungrouped_a.same_section(&ungrouped_b));
        assert!(!ungrouped_a.same_section(&config.slots[0]));
    }
}
