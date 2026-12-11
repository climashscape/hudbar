use std::fs;
use std::path::PathBuf;

use anyhow::{Context, Result};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CpuTimes {
    pub user: u64,
    pub nice: u64,
    pub system: u64,
    pub idle: u64,
    pub iowait: u64,
    pub irq: u64,
    pub softirq: u64,
    pub steal: u64,
    pub guest: u64,
    pub guest_nice: u64,
}

impl CpuTimes {
    pub fn from_line(line: &str) -> Option<Self> {
        let mut fields = line.split_whitespace();
        if fields.next()? != "cpu" {
            return None;
        }
        let values: Vec<u64> = fields.filter_map(|value| value.parse().ok()).collect();
        if values.len() < 8 {
            return None;
        }
        Some(Self {
            user: values[0],
            nice: values[1],
            system: values[2],
            idle: values[3],
            iowait: values[4],
            irq: values[5],
            softirq: values[6],
            steal: values[7],
            guest: values.get(8).copied().unwrap_or(0),
            guest_nice: values.get(9).copied().unwrap_or(0),
        })
    }

    /// Total time excluding guest/guest_nice, which are already part of user/nice.
    pub fn total(self) -> u64 {
        self.user
            .saturating_add(self.nice)
            .saturating_add(self.system)
            .saturating_add(self.idle)
            .saturating_add(self.iowait)
            .saturating_add(self.irq)
            .saturating_add(self.softirq)
            .saturating_add(self.steal)
    }

    fn busy(self, iowait_as_busy: bool) -> u64 {
        let mut idle = self.idle;
        if !iowait_as_busy {
            idle = idle.saturating_add(self.iowait);
        }
        self.total().saturating_sub(idle)
    }
}

pub struct CpuSampler {
    previous: Option<CpuTimes>,
    iowait_as_busy: bool,
}

impl CpuSampler {
    pub fn new(iowait_as_busy: bool) -> Self {
        Self {
            previous: None,
            iowait_as_busy,
        }
    }

    pub fn sample(&mut self) -> Option<f32> {
        let current = read_proc_stat().ok()?;
        let previous = self.previous.replace(current)?;
        let total_delta = current.total().saturating_sub(previous.total());
        if total_delta == 0 {
            return None;
        }
        let busy_delta = current
            .busy(self.iowait_as_busy)
            .saturating_sub(previous.busy(self.iowait_as_busy));
        let percent = busy_delta as f64 / total_delta as f64 * 100.0;
        Some(percent.clamp(0.0, 100.0) as f32)
    }
}

pub fn read_proc_stat() -> Result<CpuTimes> {
    let text = fs::read_to_string("/proc/stat").context("read /proc/stat")?;
    let line = text.lines().next().context("/proc/stat is empty")?;
    CpuTimes::from_line(line).context("parse /proc/stat cpu line")
}

pub struct CpuClock {
    paths: Vec<PathBuf>,
}

impl CpuClock {
    pub fn discover() -> Self {
        let mut paths = Vec::new();
        if let Ok(entries) = fs::read_dir("/sys/devices/system/cpu") {
            for entry in entries.flatten() {
                let name = entry.file_name();
                let name = name.to_string_lossy();
                if !name.starts_with("cpu") || name == "cpufreq" || name == "cpuidle" {
                    continue;
                }
                if name[3..].parse::<u32>().is_err() {
                    continue;
                }
                let path = entry.path().join("cpufreq/scaling_cur_freq");
                if path.exists() {
                    paths.push(path);
                }
            }
        }
        paths.sort();
        Self { paths }
    }

    pub fn read(&self) -> Option<u32> {
        if self.paths.is_empty() {
            return None;
        }
        let mut sum = 0u64;
        let mut count = 0u64;
        for path in &self.paths {
            if let Ok(text) = fs::read_to_string(path) {
                if let Ok(khz) = text.trim().parse::<u64>() {
                    sum += khz;
                    count += 1;
                }
            }
        }
        if count == 0 {
            return None;
        }
        Some((sum / count / 1000) as u32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_cpu_line() {
        let times = CpuTimes::from_line("cpu  100 20 30 400 5 6 7 8 9 10").unwrap();
        assert_eq!(times.user, 100);
        assert_eq!(times.idle, 400);
        assert_eq!(times.guest, 9);
        assert_eq!(times.total(), 576);
    }

    #[test]
    fn guest_is_not_added_twice() {
        let times = CpuTimes::from_line("cpu  100 0 0 100 0 0 0 0 50 50").unwrap();
        assert_eq!(times.total(), 200);
    }

    #[test]
    fn computes_usage_from_delta() {
        let previous = CpuTimes {
            user: 100,
            idle: 100,
            ..Default::default()
        };
        let current = CpuTimes {
            user: 150,
            idle: 150,
            ..Default::default()
        };
        let total_delta = current.total() - previous.total();
        let busy_delta = current.busy(false) - previous.busy(false);
        assert_eq!(total_delta, 100);
        assert_eq!(busy_delta, 50);
    }
}
