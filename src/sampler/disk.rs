use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::model::DiskSnapshot;

pub struct DiskSampler {
    disks: Vec<DiskDevice>,
    system: Option<String>,
    last_scan: Instant,
}

struct DiskDevice {
    name: String,
    model: String,
    temp_input: Option<PathBuf>,
}

#[derive(Debug)]
pub struct DiskInfo {
    pub name: String,
    pub model: String,
    pub temp_c: Option<f32>,
    pub is_system: bool,
}

impl DiskSampler {
    pub fn new() -> Self {
        let system = system_disk_name();
        let disks = discover(&system);
        Self {
            disks,
            system,
            last_scan: Instant::now(),
        }
    }

    pub fn sample(&mut self) -> Vec<DiskSnapshot> {
        let missing_temp = self.disks.iter().any(|disk| disk.temp_input.is_none());
        if missing_temp && self.last_scan.elapsed() >= Duration::from_secs(60) {
            // A driver such as drivetemp may have been loaded after startup.
            self.disks = discover(&self.system);
            self.last_scan = Instant::now();
        }
        self.disks
            .iter()
            .filter_map(|disk| {
                let temp_c = read_temp(disk.temp_input.as_ref()?)?;
                Some(DiskSnapshot {
                    name: disk.name.clone(),
                    model: disk.model.clone(),
                    temp_c,
                    is_system: self.system.as_deref() == Some(disk.name.as_str()),
                })
            })
            .collect()
    }
}

pub fn list() -> Vec<DiskInfo> {
    let system = system_disk_name();
    discover(&system)
        .into_iter()
        .map(|disk| {
            let temp_c = disk.temp_input.as_ref().and_then(|input| read_temp(input));
            DiskInfo {
                is_system: system.as_deref() == Some(disk.name.as_str()),
                name: disk.name,
                model: disk.model,
                temp_c,
            }
        })
        .collect()
}

fn discover(system: &Option<String>) -> Vec<DiskDevice> {
    let temps = hwmon_temps();
    let mut disks: Vec<DiskDevice> = block_disks()
        .into_iter()
        .map(|name| {
            let model = read_trim(format!("/sys/block/{name}/device/model"))
                .filter(|model| !model.is_empty())
                .unwrap_or_else(|| name.clone());
            let device = fs::canonicalize(format!("/sys/block/{name}/device")).ok();
            let temp_input = device.and_then(|device| temps.get(&device).cloned());
            DiskDevice {
                name,
                model,
                temp_input,
            }
        })
        .collect();
    disks.sort_by(|a, b| {
        let a_system = system.as_deref() == Some(a.name.as_str());
        let b_system = system.as_deref() == Some(b.name.as_str());
        b_system.cmp(&a_system).then_with(|| a.name.cmp(&b.name))
    });
    disks
}

fn block_disks() -> Vec<String> {
    let Ok(entries) = fs::read_dir("/sys/block") else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().to_string())
        .filter(|name| {
            ![
                "loop", "ram", "zram", "dm-", "md", "sr", "fd", "nbd", "mtd", "ubi",
            ]
            .iter()
            .any(|prefix| name.starts_with(prefix))
        })
        .collect();
    names.sort();
    names
}

/// Map a hwmon device (NVMe controller or SATA SCSI device) to its temperature
/// input. NVMe exposes this as `nvme`; SATA needs the `drivetemp` module.
fn hwmon_temps() -> HashMap<PathBuf, PathBuf> {
    let mut temps = HashMap::new();
    let Ok(entries) = fs::read_dir("/sys/class/hwmon") else {
        return temps;
    };
    for entry in entries.flatten() {
        let dir = entry.path();
        let Some(name) = read_trim(dir.join("name")) else {
            continue;
        };
        if name != "nvme" && name != "drivetemp" {
            continue;
        }
        let Ok(device) = fs::canonicalize(dir.join("device")) else {
            continue;
        };
        if let Some(input) = find_temp_input(&dir) {
            temps.insert(device, input);
        }
    }
    temps
}

fn find_temp_input(dir: &Path) -> Option<PathBuf> {
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            let Some(file) = path.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            let Some(prefix) = file.strip_suffix("_label") else {
                continue;
            };
            if read_trim(&path).as_deref() == Some("Composite") {
                let input = path.with_file_name(format!("{prefix}_input"));
                if input.exists() {
                    return Some(input);
                }
            }
        }
    }
    let temp1 = dir.join("temp1_input");
    if temp1.exists() {
        return Some(temp1);
    }
    let entries = fs::read_dir(dir).ok()?;
    entries.flatten().find_map(|entry| {
        let path = entry.path();
        let file = path.file_name()?.to_str()?;
        (file.starts_with("temp") && file.ends_with("_input")).then_some(path)
    })
}

fn read_temp(input: &Path) -> Option<f32> {
    let raw = fs::read_to_string(input).ok()?;
    let milli = raw.trim().parse::<i64>().ok()?;
    Some(milli as f32 / 1000.0)
}

/// Resolve the block device backing `/` to a physical disk name.
fn system_disk_name() -> Option<String> {
    let text = fs::read_to_string("/proc/self/mountinfo").ok()?;
    for line in text.lines() {
        let fields: Vec<&str> = line.split_whitespace().collect();
        if fields.get(4) != Some(&"/") {
            continue;
        }
        let Some(separator) = fields.iter().position(|field| *field == "-") else {
            continue;
        };
        let Some(source) = fields.get(separator + 2) else {
            continue;
        };
        // Keep the path relative to /dev so mapper/... and disk/by-* symlinks
        // can be canonicalized by resolve_disk instead of losing their parent.
        let name = dev_relative(source);
        if let Some(disk) = resolve_disk(name) {
            return Some(disk);
        }
        if let Some(disk) = fields.get(2).and_then(|device| resolve_dev_number(device)) {
            return Some(disk);
        }
    }
    None
}

fn dev_relative(source: &str) -> &str {
    source.strip_prefix("/dev/").unwrap_or(source)
}

fn resolve_dev_number(major_minor: &str) -> Option<String> {
    let path = fs::canonicalize(format!("/sys/dev/block/{major_minor}")).ok()?;
    let name = path.file_name()?.to_str()?;
    resolve_disk(name)
}

fn resolve_disk(name: &str) -> Option<String> {
    if Path::new(&format!("/sys/block/{name}")).exists() {
        return follow_slaves(name, 0);
    }
    if let Some(base) = strip_partition(name) {
        if Path::new(&format!("/sys/block/{base}")).exists() {
            return follow_slaves(base, 0);
        }
    }
    // /dev/mapper/<name>, /dev/root and other symlinks.
    let target = fs::canonicalize(Path::new("/dev").join(name)).ok()?;
    let base = target.file_name()?.to_str()?;
    if base == name {
        return None;
    }
    resolve_disk(base)
}

fn strip_partition(name: &str) -> Option<&str> {
    if name.starts_with("nvme") || name.starts_with("mmcblk") || name.starts_with("nbd") {
        if let Some(index) = name.rfind('p') {
            let suffix = &name[index + 1..];
            if !suffix.is_empty() && suffix.chars().all(|c| c.is_ascii_digit()) {
                return Some(&name[..index]);
            }
        }
        return None;
    }
    let index = name.trim_end_matches(|c: char| c.is_ascii_digit()).len();
    (index > 0 && index < name.len()).then(|| &name[..index])
}

/// Follow dm/md slaves down to the physical disk that carries the temperature.
fn follow_slaves(name: &str, depth: u8) -> Option<String> {
    if depth < 2 {
        if let Ok(entries) = fs::read_dir(format!("/sys/block/{name}/slaves")) {
            if let Some(entry) = entries.flatten().next() {
                let slave = entry.file_name().to_string_lossy().to_string();
                return follow_slaves(&slave, depth + 1);
            }
        }
    }
    Some(name.to_string())
}

fn read_trim(path: impl AsRef<Path>) -> Option<String> {
    fs::read_to_string(path)
        .ok()
        .map(|text| text.trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_nvme_partitions() {
        assert_eq!(strip_partition("nvme1n1p3"), Some("nvme1n1"));
        assert_eq!(strip_partition("nvme0n1"), None);
        assert_eq!(strip_partition("sdb2"), Some("sdb"));
        assert_eq!(strip_partition("mmcblk0p1"), Some("mmcblk0"));
    }

    #[test]
    fn keeps_dev_relative_symlink_paths() {
        assert_eq!(dev_relative("/dev/nvme1n1p3"), "nvme1n1p3");
        assert_eq!(dev_relative("/dev/mapper/vg-root"), "mapper/vg-root");
        assert_eq!(dev_relative("/dev/disk/by-uuid/1234"), "disk/by-uuid/1234");
    }

    #[test]
    fn lists_physical_disks() {
        let disks = list();
        for disk in disks {
            assert!(!disk.name.starts_with("loop"));
        }
    }
}
