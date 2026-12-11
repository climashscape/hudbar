use std::fs;
use std::process::Command as ProcessCommand;
use std::thread;
use std::time::{Duration, Instant};

use anyhow::Result;
use serde::Serialize;

use crate::config::Config;
use crate::sampler::Sampler;

#[derive(Debug, Serialize)]
pub struct ValidationReport {
    pub duration_s: u64,
    pub samples: usize,
    pub cpu: Check,
    pub ram: Check,
    pub gpu: Check,
    pub vram: Check,
    pub cpu_temp: Check,
    pub overhead: Overhead,
}

#[derive(Debug, Serialize)]
pub struct Check {
    pub reference: String,
    pub unit: String,
    pub samples: usize,
    pub mae: f64,
    pub max: f64,
    pub ok: bool,
    pub skipped: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct Overhead {
    pub self_cpu_percent: f64,
    pub rss_kib: u64,
}

impl ValidationReport {
    pub fn ok(&self) -> bool {
        self.cpu.ok && self.ram.ok && self.gpu.ok && self.vram.ok && self.cpu_temp.ok
    }
}

pub fn run(config: &Config, duration_s: u64) -> Result<ValidationReport> {
    let duration_s = duration_s.max(2);
    let mut sampler = Sampler::new(config.general.gpu_index, config.general.cpu_iowait_as_busy);
    let _ = sampler.sample();
    thread::sleep(Duration::from_millis(1000));
    let cpu_ticks_start = self_cpu_ticks();
    let started = Instant::now();
    let cpu_reference_start = read_cpu_times();
    let mut last = sampler.sample();
    let mut own_cpu = Vec::new();
    let mut gpu_errors = Vec::new();
    let mut vram_errors = Vec::new();
    let mut samples = 0;

    for second in 1..=duration_s {
        if let Some(cpu) = last.cpu {
            own_cpu.push(cpu.util_percent as f64);
        }
        if let Some(reference) = nvidia_smi() {
            if let Some(gpu) = last.gpu {
                gpu_errors.push((gpu.util_percent as f64 - reference.util as f64).abs());
                let used_mib = gpu.mem_used_bytes as f64 / 1024.0 / 1024.0;
                vram_errors.push((used_mib - reference.used_mib as f64).abs());
            }
        }
        samples += 1;
        if second < duration_s {
            thread::sleep(Duration::from_secs(1));
            last = sampler.sample();
        }
    }
    let cpu_reference_end = read_cpu_times();

    let elapsed = started.elapsed().as_secs_f64();
    let cpu_ticks_end = self_cpu_ticks();
    let clock_ticks = unsafe { libc::sysconf(libc::_SC_CLK_TCK) } as f64;
    let self_cpu_percent = match (cpu_ticks_start, cpu_ticks_end) {
        (Some(start), Some(end)) if clock_ticks > 0.0 && elapsed > 0.0 => {
            (end.saturating_sub(start) as f64 / clock_ticks / elapsed * 100.0).max(0.0)
        }
        _ => 0.0,
    };

    let cpu_check = match (cpu_reference_start, cpu_reference_end) {
        (Some(start), Some(end)) if !own_cpu.is_empty() => {
            let total_delta = end.total().saturating_sub(start.total());
            let busy_delta = end
                .busy(config.general.cpu_iowait_as_busy)
                .saturating_sub(start.busy(config.general.cpu_iowait_as_busy));
            if total_delta == 0 {
                skipped("proc/stat", "pp", "no CPU time elapsed")
            } else {
                let reference = busy_delta as f64 / total_delta as f64 * 100.0;
                let own_average = own_cpu.iter().sum::<f64>() / own_cpu.len() as f64;
                check(
                    "proc/stat",
                    "pp",
                    vec![(own_average - reference).abs()],
                    2.0,
                )
            }
        }
        _ => skipped("proc/stat", "pp", "no CPU reference"),
    };

    let ram_check = match free_reference() {
        Some(reference) => match last.mem {
            Some(mem) => check(
                "free",
                "pp",
                vec![(mem.used_percent() as f64 - reference).abs()],
                0.5,
            ),
            None => skipped("free", "pp", "no memory sample"),
        },
        None => skipped("free", "pp", "free is unavailable"),
    };

    let gpu_check = check("nvidia-smi", "pp", gpu_errors, 2.0);
    let vram_check = check("nvidia-smi", "MiB", vram_errors, 16.0);

    let cpu_temp_check = match sensors_reference() {
        Some(reference) => match last.cpu.and_then(|cpu| cpu.temp_c) {
            Some(temp) => check("sensors", "°C", vec![(temp as f64 - reference).abs()], 2.0),
            None => skipped("sensors", "°C", "no CPU temperature available"),
        },
        None => skipped("sensors", "°C", "sensors is unavailable"),
    };

    Ok(ValidationReport {
        duration_s,
        samples,
        cpu: cpu_check,
        ram: ram_check,
        gpu: gpu_check,
        vram: vram_check,
        cpu_temp: cpu_temp_check,
        overhead: Overhead {
            self_cpu_percent,
            rss_kib: self_rss_kib().unwrap_or(0),
        },
    })
}

pub fn print_report(report: &ValidationReport) {
    println!(
        "hudbar validate: {}s, {} samples",
        report.duration_s, report.samples
    );
    for (name, check) in [
        ("CPU ", &report.cpu),
        ("RAM ", &report.ram),
        ("GPU ", &report.gpu),
        ("VRAM", &report.vram),
        ("TEMP", &report.cpu_temp),
    ] {
        match &check.skipped {
            Some(reason) => println!("{name}  skipped: {reason}"),
            None => println!(
                "{name}  MAE {:.2} {}  max {:.2}  ref {}  {}",
                check.mae,
                check.unit,
                check.max,
                check.reference,
                if check.ok { "OK" } else { "FAIL" }
            ),
        }
    }
    println!(
        "overhead  {:.2}% CPU (validator), {:.1} MiB RSS",
        report.overhead.self_cpu_percent,
        report.overhead.rss_kib as f64 / 1024.0
    );
}

fn check(reference: &str, unit: &str, errors: Vec<f64>, tolerance: f64) -> Check {
    if errors.is_empty() {
        return skipped(reference, unit, "no matching samples");
    }
    let mae = errors.iter().sum::<f64>() / errors.len() as f64;
    let max = errors.iter().cloned().fold(0.0, f64::max);
    Check {
        reference: reference.to_string(),
        unit: unit.to_string(),
        samples: errors.len(),
        mae,
        max,
        ok: mae <= tolerance,
        skipped: None,
    }
}

fn skipped(reference: &str, unit: &str, reason: &str) -> Check {
    Check {
        reference: reference.to_string(),
        unit: unit.to_string(),
        samples: 0,
        mae: 0.0,
        max: 0.0,
        ok: true,
        skipped: Some(reason.to_string()),
    }
}

struct GpuReference {
    util: u32,
    used_mib: u64,
}

fn nvidia_smi() -> Option<GpuReference> {
    let output = ProcessCommand::new("nvidia-smi")
        .args([
            "--query-gpu=utilization.gpu,memory.used,memory.total",
            "--format=csv,noheader,nounits",
        ])
        .env("LC_ALL", "C")
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let line = String::from_utf8_lossy(&output.stdout);
    let line = line.lines().next()?;
    let mut parts = line.split(',').map(str::trim);
    let util = parts.next()?.parse().ok()?;
    let used_mib = parts.next()?.parse().ok()?;
    Some(GpuReference { util, used_mib })
}

fn free_reference() -> Option<f64> {
    let output = ProcessCommand::new("free")
        .arg("-b")
        .env("LC_ALL", "C")
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let line = text
        .lines()
        .find(|line| line.trim_start().starts_with("Mem:"))?;
    let fields: Vec<&str> = line.split_whitespace().collect();
    let total = fields.get(1)?.parse::<u64>().ok()?;
    let available = fields.last()?.parse::<u64>().ok()?;
    if total == 0 {
        return None;
    }
    Some(total.saturating_sub(available) as f64 / total as f64 * 100.0)
}

struct CpuTimes {
    user: u64,
    nice: u64,
    system: u64,
    idle: u64,
    iowait: u64,
    irq: u64,
    softirq: u64,
    steal: u64,
}

impl CpuTimes {
    fn total(&self) -> u64 {
        self.user
            .saturating_add(self.nice)
            .saturating_add(self.system)
            .saturating_add(self.idle)
            .saturating_add(self.iowait)
            .saturating_add(self.irq)
            .saturating_add(self.softirq)
            .saturating_add(self.steal)
    }

    fn busy(&self, iowait_as_busy: bool) -> u64 {
        let mut idle = self.idle;
        if !iowait_as_busy {
            idle = idle.saturating_add(self.iowait);
        }
        self.total().saturating_sub(idle)
    }
}

fn read_cpu_times() -> Option<CpuTimes> {
    let text = fs::read_to_string("/proc/stat").ok()?;
    let line = text.lines().next()?;
    let mut fields = line.split_whitespace();
    if fields.next()? != "cpu" {
        return None;
    }
    let values: Vec<u64> = fields.filter_map(|value| value.parse().ok()).collect();
    if values.len() < 8 {
        return None;
    }
    Some(CpuTimes {
        user: values[0],
        nice: values[1],
        system: values[2],
        idle: values[3],
        iowait: values[4],
        irq: values[5],
        softirq: values[6],
        steal: values[7],
    })
}

fn sensors_reference() -> Option<f64> {
    let output = ProcessCommand::new("sensors")
        .env("LC_ALL", "C")
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    for line in text.lines() {
        if line.contains("Package id 0:") {
            return parse_sensor_temp_line(line);
        }
    }
    None
}

fn parse_sensor_temp_line(line: &str) -> Option<f64> {
    let value = line.split(':').nth(1)?.trim().trim_start_matches('+');
    let end = value
        .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
        .unwrap_or(value.len());
    value[..end].parse().ok()
}

fn self_cpu_ticks() -> Option<u64> {
    let stat = fs::read_to_string("/proc/self/stat").ok()?;
    let after = &stat[stat.rfind(')')? + 1..];
    let fields: Vec<&str> = after.split_whitespace().collect();
    let utime = fields.get(11)?.parse::<u64>().ok()?;
    let stime = fields.get(12)?.parse::<u64>().ok()?;
    Some(utime + stime)
}

fn self_rss_kib() -> Option<u64> {
    let status = fs::read_to_string("/proc/self/status").ok()?;
    for line in status.lines() {
        if let Some(value) = line.strip_prefix("VmRSS:") {
            return value.split_whitespace().next()?.parse().ok();
        }
    }
    None
}

#[cfg(test)]
mod tests {
    #[test]
    fn parses_free_output() {
        let line = "Mem:  1000 400 200 0 100 600";
        let fields: Vec<&str> = line.split_whitespace().collect();
        let total = fields[1].parse::<u64>().unwrap();
        let available = fields.last().unwrap().parse::<u64>().unwrap();
        assert_eq!(total, 1000);
        assert_eq!(available, 600);
    }

    #[test]
    fn parses_sensor_temperature_with_unicode_unit() {
        let line = "Package id 0:  +49.0°C  (high = +80.0°C, crit = +100.0°C)";
        assert_eq!(super::parse_sensor_temp_line(line), Some(49.0));
    }

    #[test]
    fn parses_sensor_temperature_with_ascii_unit() {
        let line = "Package id 0:  +50.0 C  (high = +80.0 C, crit = +100.0 C)";
        assert_eq!(super::parse_sensor_temp_line(line), Some(50.0));
    }
}
