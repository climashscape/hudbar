use std::fs;
use std::path::PathBuf;
use std::time::Instant;

pub struct Rapl {
    energy: PathBuf,
    max_range: Option<u64>,
    previous: Option<(u64, Instant)>,
}

impl Rapl {
    pub fn discover() -> Option<Self> {
        let entries = fs::read_dir("/sys/class/powercap").ok()?;
        let mut candidates = Vec::new();
        for entry in entries.flatten() {
            let dir = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            if !name.starts_with("intel-rapl:") || name.matches(':').count() != 1 {
                continue;
            }
            let energy = dir.join("energy_uj");
            if !energy.exists() {
                continue;
            }
            let zone_name = fs::read_to_string(dir.join("name"))
                .unwrap_or_default()
                .trim()
                .to_string();
            candidates.push((zone_name, energy, dir));
        }
        candidates.sort_by_key(|(zone_name, _, _)| zone_name != "package-0");
        let (_, energy, dir) = candidates.into_iter().next()?;
        let max_range = fs::read_to_string(dir.join("max_energy_range_uj"))
            .ok()
            .and_then(|value| value.trim().parse::<u64>().ok());
        Some(Self {
            energy,
            max_range,
            previous: None,
        })
    }

    pub fn read(&mut self) -> Option<f32> {
        let energy = fs::read_to_string(&self.energy)
            .ok()?
            .trim()
            .parse::<u64>()
            .ok()?;
        let now = Instant::now();
        let previous = self.previous.replace((energy, now))?;
        let elapsed = now.duration_since(previous.1).as_secs_f64();
        if elapsed < 0.2 {
            return None;
        }
        let delta = energy_delta(previous.0, energy, self.max_range)?;
        Some((delta as f64 / 1_000_000.0 / elapsed) as f32)
    }
}

fn energy_delta(previous: u64, current: u64, max_range: Option<u64>) -> Option<u64> {
    if current >= previous {
        Some(current - previous)
    } else {
        max_range.map(|max| current.saturating_add(max).saturating_sub(previous))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handles_counter_wrap() {
        assert_eq!(energy_delta(900, 100, Some(1000)), Some(200));
        assert_eq!(energy_delta(900, 100, None), None);
    }

    #[test]
    fn handles_normal_delta() {
        assert_eq!(energy_delta(100, 900, Some(1000)), Some(800));
    }
}
