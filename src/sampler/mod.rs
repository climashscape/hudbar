mod cpu;
pub mod disk;
mod gpu;
mod hwmon;
mod mem;
pub mod net;
mod rapl;

use std::time::SystemTime;

use crate::config::General;
use crate::model::{CpuSnapshot, Snapshot};

pub struct Sampler {
    cpu: cpu::CpuSampler,
    cpu_clock: cpu::CpuClock,
    cpu_temp: Option<hwmon::HwmonTemp>,
    cpu_power: Option<rapl::Rapl>,
    gpu: Option<gpu::GpuSampler>,
    gpu_error_logged: bool,
    net: net::NetSampler,
    disks: disk::DiskSampler,
}

impl Sampler {
    pub fn new(general: &General) -> Self {
        let gpu = match gpu::GpuSampler::new(general.gpu_index) {
            Ok(gpu) => Some(gpu),
            Err(error) => {
                log::warn!("GPU metrics unavailable: {error:#}");
                None
            }
        };
        Self {
            cpu: cpu::CpuSampler::new(general.cpu_iowait_as_busy),
            cpu_clock: cpu::CpuClock::discover(),
            cpu_temp: hwmon::HwmonTemp::discover(),
            cpu_power: rapl::Rapl::discover(),
            gpu,
            gpu_error_logged: false,
            net: net::NetSampler::new(&general.network_interface),
            disks: disk::DiskSampler::new(),
        }
    }

    pub fn sample(&mut self) -> Snapshot {
        let cpu_util = self.cpu.sample();
        if self.cpu_temp.is_none() {
            self.cpu_temp = hwmon::HwmonTemp::discover();
        }
        if self.cpu_power.is_none() {
            self.cpu_power = rapl::Rapl::discover();
        }
        let cpu_temp = self.cpu_temp.as_ref().and_then(hwmon::HwmonTemp::read);
        let cpu_power = self.cpu_power.as_mut().and_then(rapl::Rapl::read);
        let cpu_clock = self.cpu_clock.read();
        let cpu = cpu_util.map(|util_percent| CpuSnapshot {
            util_percent,
            temp_c: cpu_temp,
            power_w: cpu_power,
            clock_mhz: cpu_clock,
        });

        let mem = mem::read_meminfo().ok();

        let gpu = match self.gpu.as_ref() {
            Some(gpu) => match gpu.sample() {
                Ok(sample) => Some(sample),
                Err(error) => {
                    if !self.gpu_error_logged {
                        log::warn!("GPU sample failed: {error:#}");
                        self.gpu_error_logged = true;
                    }
                    None
                }
            },
            None => None,
        };

        Snapshot {
            timestamp: SystemTime::now(),
            cpu,
            mem,
            gpu,
            net: self.net.sample(),
            disks: self.disks.sample(),
        }
    }
}
