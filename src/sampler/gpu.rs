use anyhow::{bail, Context, Result};
use nvml_wrapper::enum_wrappers::device::{Clock, TemperatureSensor};
use nvml_wrapper::Nvml;

use crate::model::GpuSnapshot;

pub struct GpuSampler {
    nvml: Nvml,
    index: u32,
}

impl GpuSampler {
    pub fn new(index: u32) -> Result<Self> {
        let nvml = Nvml::init().context("initialize NVML")?;
        let count = nvml.device_count().context("count NVIDIA devices")?;
        if index >= count {
            bail!("GPU index {index} is out of range (found {count} device(s))");
        }
        Ok(Self { nvml, index })
    }

    pub fn sample(&self) -> Result<GpuSnapshot> {
        let device = self
            .nvml
            .device_by_index(self.index)
            .context("open NVIDIA device")?;
        let utilization = device
            .utilization_rates()
            .context("query GPU utilization")?;
        let memory = device.memory_info().context("query GPU memory")?;
        Ok(GpuSnapshot {
            util_percent: utilization.gpu,
            mem_used_bytes: memory.used,
            mem_total_bytes: memory.total,
            temp_c: device.temperature(TemperatureSensor::Gpu).ok(),
            power_w: device.power_usage().ok().map(|mw| mw as f32 / 1000.0),
            clock_mhz: device.clock_info(Clock::Graphics).ok(),
            fan_percent: device.fan_speed(0).ok(),
        })
    }
}
