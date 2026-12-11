use std::fs;

use anyhow::{Context, Result};

use crate::model::MemSnapshot;

pub fn read_meminfo() -> Result<MemSnapshot> {
    let text = fs::read_to_string("/proc/meminfo").context("read /proc/meminfo")?;
    parse_meminfo(&text).context("parse /proc/meminfo")
}

fn parse_meminfo(text: &str) -> Option<MemSnapshot> {
    let mut total_kb = None;
    let mut available_kb = None;
    let mut free_kb = None;
    let mut buffers_kb = None;
    let mut cached_kb = None;

    for line in text.lines() {
        let mut parts = line.split_whitespace();
        let key = parts.next()?;
        let value = parts.next()?.parse::<u64>().ok()?;
        match key {
            "MemTotal:" => total_kb = Some(value),
            "MemAvailable:" => available_kb = Some(value),
            "MemFree:" => free_kb = Some(value),
            "Buffers:" => buffers_kb = Some(value),
            "Cached:" => cached_kb = Some(value),
            _ => {}
        }
    }

    let total_kb = total_kb?;
    let available_kb = available_kb
        .unwrap_or_else(|| free_kb.unwrap_or(0) + buffers_kb.unwrap_or(0) + cached_kb.unwrap_or(0));

    Some(MemSnapshot {
        total_bytes: total_kb.saturating_mul(1024),
        available_bytes: available_kb.saturating_mul(1024),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_mem_available() {
        let text = "\
MemTotal:       32768000 kB
MemFree:         1000000 kB
Buffers:          200000 kB
Cached:          8000000 kB
MemAvailable:   18000000 kB
";
        let mem = parse_meminfo(text).unwrap();
        assert_eq!(mem.total_bytes, 32768000 * 1024);
        assert_eq!(mem.available_bytes, 18000000 * 1024);
    }

    #[test]
    fn falls_back_to_free_plus_cache() {
        let text = "\
MemTotal:       1000 kB
MemFree:         100 kB
Buffers:          50 kB
Cached:          200 kB
";
        let mem = parse_meminfo(text).unwrap();
        assert_eq!(mem.available_bytes, 350 * 1024);
    }
}
