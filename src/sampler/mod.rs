mod cpu;
mod gpu;
mod hwmon;
mod mem;
mod rapl;

use std::time::SystemTime;

use crate::model::{CpuSnapshot, Snapshot};

pub struct Sampler {
    cpu: cpu::CpuSampler,
    cpu_clock: cpu::CpuClock,
    cpu_temp: Option<hwmon::HwmonTemp>,
    cpu_power: Option<rapl::Rapl>,
    gpu: Option<gpu::GpuSampler>,
    gpu_error_logged: bool,
}

impl Sampler {
    pub fn new(gpu_index: u32, iowait_as_busy: bool) -> Self {
        let gpu = match gpu::GpuSampler::new(gpu_index) {
            Ok(gpu) => Some(gpu),
            Err(error) => {
                log::warn!("GPU metrics unavailable: {error:#}");
                None
            }
        };
        Self {
            cpu: cpu::CpuSampler::new(iowait_as_busy),
            cpu_clock: cpu::CpuClock::discover(),
            cpu_temp: hwmon::HwmonTemp::discover(),
            cpu_power: rapl::Rapl::discover(),
            gpu,
            gpu_error_logged: false,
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
        }
    }
}
