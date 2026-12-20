//! One sample per second of CPU/GPU state. Reads sysfs and, only while the NVIDIA GPU is
//! already awake, nvidia-smi (so idle laptops keep their dGPU asleep).

use crate::util::*;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Sample {
    pub t: f64,
    pub game: bool,
    pub cpu_temp: Option<f64>,
    pub cpu_mhz: Option<f64>,
    pub cpu_busy_max: f64,
    pub cpu_busy_avg: f64,
    pub throttled: bool,
    pub fan_rpm: Option<f64>,
    pub gpu_util: Option<f64>,
    pub gpu_mhz: Option<f64>,
    pub gpu_temp: Option<f64>,
    pub gpu_asleep: bool,
}

pub struct Sampler {
    temp: Option<PathBuf>,
    fan: Option<PathBuf>,
    gpu: Option<crate::hw::Gpu>,
    prev_stat: Vec<(u64, u64)>,
    prev_throttle: Option<i64>,
}

fn stat() -> Vec<(u64, u64)> {
    read("/proc/stat")
        .unwrap_or_default()
        .lines()
        .filter(|l| l.starts_with("cpu") && l.as_bytes().get(3).is_some_and(|c| c.is_ascii_digit()))
        .map(|l| {
            let f: Vec<u64> = l.split_whitespace().skip(1).filter_map(|x| x.parse().ok()).collect();
            (f.iter().sum(), f.get(3).unwrap_or(&0) + f.get(4).unwrap_or(&0))
        })
        .collect()
}

impl Sampler {
    pub fn new() -> Self {
        Sampler {
            temp: crate::hw::coretemp_input(),
            fan: crate::hw::fan_input(),
            gpu: crate::hw::gpus().into_iter().find(|g| g.discrete),
            prev_stat: stat(),
            prev_throttle: read_i64(crate::hw::THROTTLE),
        }
    }

    pub fn sample(&mut self, game: bool) -> Sample {
        let cur = stat();
        let busy: Vec<f64> = cur
            .iter()
            .zip(self.prev_stat.iter())
            .map(|(c, p)| {
                let dt = c.0.saturating_sub(p.0) as f64;
                let di = c.1.saturating_sub(p.1) as f64;
                if dt > 0.0 { 100.0 * (dt - di) / dt } else { 0.0 }
            })
            .collect();
        self.prev_stat = cur;
        let mhz: Vec<f64> = glob_dirs("/sys/devices/system/cpu", "cpu")
            .iter()
            .filter_map(|c| read_i64(c.join("cpufreq/scaling_cur_freq")))
            .map(|k| k as f64 / 1000.0)
            .collect();
        let thr = read_i64(crate::hw::THROTTLE);
        let throttled = matches!((thr, self.prev_throttle), (Some(a), Some(b)) if a > b);
        self.prev_throttle = thr;

        let mut s = Sample {
            t: now(),
            game,
            cpu_temp: self.temp.as_ref().and_then(read_i64).map(|v| v as f64 / 1000.0),
            cpu_mhz: (!mhz.is_empty()).then(|| mhz.iter().sum::<f64>() / mhz.len() as f64),
            cpu_busy_max: busy.iter().cloned().fold(0.0, f64::max),
            cpu_busy_avg: if busy.is_empty() { 0.0 } else { busy.iter().sum::<f64>() / busy.len() as f64 },
            throttled,
            fan_rpm: self.fan.as_ref().and_then(read_i64).map(|v| v as f64),
            ..Default::default()
        };
        if let Some(g) = &self.gpu {
            let dev = format!("/sys/bus/pci/devices/{}", g.pci);
            let awake = read(format!("{dev}/power/runtime_status")).map(|s| s == "active").unwrap_or(true);
            s.gpu_asleep = !awake;
            if awake {
                match g.vendor.as_str() {
                    "nvidia" => {
                        if let Some(o) = run("nvidia-smi", &["--query-gpu=utilization.gpu,clocks.gr,temperature.gpu", "--format=csv,noheader,nounits"]) {
                            let f: Vec<Option<f64>> = o.lines().next().unwrap_or("").split(',').map(|x| x.trim().parse().ok()).collect();
                            s.gpu_util = f.first().cloned().flatten();
                            s.gpu_mhz = f.get(1).cloned().flatten();
                            s.gpu_temp = f.get(2).cloned().flatten();
                        }
                    }
                    "amd" => {
                        s.gpu_util = read_i64(format!("{dev}/gpu_busy_percent")).map(|v| v as f64);
                        let hw = glob_dirs(&format!("{dev}/hwmon"), "hwmon");
                        if let Some(h) = hw.first() {
                            s.gpu_temp = read_i64(h.join("temp1_input")).map(|v| v as f64 / 1000.0);
                            s.gpu_mhz = read_i64(h.join("freq1_input")).map(|v| v as f64 / 1e6);
                        }
                    }
                    _ => {}
                }
            }
        }
        s
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Summary {
    pub seconds: usize,
    pub cpu_temp_avg: f64,
    pub cpu_temp_max: f64,
    pub cpu_mhz_avg: f64,
    pub throttled_pct: f64,
    pub cpu_busy_max_avg: f64,
    pub gpu_util_avg: f64,
    pub gpu_temp_max: f64,
    pub fan_avg: f64,
}

pub fn summarize(samples: &[Sample]) -> Summary {
    let g: Vec<&Sample> = samples.iter().filter(|s| s.game).collect();
    let n = g.len().max(1) as f64;
    let avg = |f: &dyn Fn(&Sample) -> Option<f64>| {
        let v: Vec<f64> = g.iter().filter_map(|s| f(s)).collect();
        if v.is_empty() { 0.0 } else { v.iter().sum::<f64>() / v.len() as f64 }
    };
    let max = |f: &dyn Fn(&Sample) -> Option<f64>| g.iter().filter_map(|s| f(s)).fold(0.0, f64::max);
    Summary {
        seconds: g.len(),
        cpu_temp_avg: avg(&|s| s.cpu_temp),
        cpu_temp_max: max(&|s| s.cpu_temp),
        cpu_mhz_avg: avg(&|s| s.cpu_mhz),
        throttled_pct: 100.0 * g.iter().filter(|s| s.throttled).count() as f64 / n,
        cpu_busy_max_avg: avg(&|s| Some(s.cpu_busy_max)),
        gpu_util_avg: avg(&|s| s.gpu_util),
        gpu_temp_max: max(&|s| s.gpu_temp),
        fan_avg: avg(&|s| s.fan_rpm),
    }
}
