//! Hardware and system scan. Everything here is read-only and works without root.

use crate::util::*;
use serde::Serialize;
use std::path::PathBuf;

#[derive(Serialize, Clone, Debug, Default)]
pub struct Cpu {
    pub model: String,
    pub vendor: String,
    pub cores: u32,
    pub threads: u32,
    pub max_mhz: u32,
    pub driver: String,
    pub governor: String,
    pub governors: Vec<String>,
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct Gpu {
    pub vendor: String, // nvidia | amd | intel | other
    pub name: String,
    pub pci: String,
    pub driver: String,
    pub discrete: bool,
    pub runtime_pm: Option<String>,
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct Thermal {
    pub cpu_temp_c: Option<i64>,
    pub tjmax_c: i64,
    /// Lowest critical trip among the CPU/ACPI zones: the kernel powers off there.
    pub critical_c: Option<i64>,
    pub tcc_offset: Option<i64>,
    pub tcc_max: Option<i64>,
    pub throttle_events: Option<i64>,
    pub fan_rpm: Option<i64>,
    pub fan_control: Option<String>, // "asus" when the ASUS WMI full-speed switch exists
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct Display {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub hz: f64,
    pub max_hz: f64,
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct System {
    pub distro: String,
    pub kernel: String,
    pub session: String,
    pub laptop: bool,
    pub on_ac: Option<bool>,
    pub ram_mb: u64,
    pub sched_ext: bool,
    pub scx_running: Option<String>,
    pub ananicy: bool,
    pub power_profiles: Vec<String>,
    pub power_profile: Option<String>,
    pub ntsync: bool,
    pub pkexec: bool,
    pub wifi: Vec<(String, String)>,
    pub mitigations: Vec<(String, String)>,
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct HwInfo {
    pub cpu: Cpu,
    pub gpus: Vec<Gpu>,
    pub thermal: Thermal,
    pub displays: Vec<Display>,
    pub system: System,
}

fn cpu() -> Cpu {
    let info = read("/proc/cpuinfo").unwrap_or_default();
    let field = |k: &str| {
        info.lines()
            .find(|l| l.starts_with(k))
            .and_then(|l| l.split_once(':'))
            .map(|(_, v)| v.trim().to_string())
            .unwrap_or_default()
    };
    let threads = info.lines().filter(|l| l.starts_with("processor")).count() as u32;
    let mut cores: std::collections::BTreeSet<(String, String)> = Default::default();
    let (mut phys, mut core) = (String::new(), String::new());
    for l in info.lines() {
        if let Some((k, v)) = l.split_once(':') {
            match k.trim() {
                "physical id" => phys = v.trim().into(),
                "core id" => {
                    core = v.trim().into();
                    cores.insert((phys.clone(), core.clone()));
                }
                _ => {}
            }
        }
    }
    let _ = core;
    let cf = "/sys/devices/system/cpu/cpu0/cpufreq";
    Cpu {
        model: field("model name"),
        vendor: field("vendor_id"),
        cores: if cores.is_empty() { threads } else { cores.len() as u32 },
        threads,
        max_mhz: (read_i64(format!("{cf}/cpuinfo_max_freq")).unwrap_or(0) / 1000) as u32,
        driver: read(format!("{cf}/scaling_driver")).unwrap_or_default(),
        governor: read(format!("{cf}/scaling_governor")).unwrap_or_default(),
        governors: read(format!("{cf}/scaling_available_governors"))
            .unwrap_or_default()
            .split_whitespace()
            .map(String::from)
            .collect(),
    }
}

pub fn gpus() -> Vec<Gpu> {
    let mut v = vec![];
    for d in glob_dirs("/sys/bus/pci/devices", "") {
        let class = read(d.join("class")).unwrap_or_default();
        if !class.starts_with("0x03") {
            continue;
        }
        let vendor = match read(d.join("vendor")).unwrap_or_default().as_str() {
            "0x10de" => "nvidia",
            "0x1002" => "amd",
            "0x8086" => "intel",
            _ => "other",
        }
        .to_string();
        let pci = d.file_name().unwrap().to_string_lossy().into_owned();
        let driver = std::fs::read_link(d.join("driver"))
            .ok()
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
            .unwrap_or_default();
        let mut name = run("lspci", &["-mm", "-s", &pci])
            .and_then(|s| {
                let parts: Vec<&str> = s.split('"').collect();
                parts.get(5).map(|x| x.to_string())
            })
            .unwrap_or_default();
        if vendor == "nvidia" {
            if let Some(n) = run("nvidia-smi", &["--query-gpu=name", "--format=csv,noheader"]) {
                name = n.lines().next().unwrap_or("").to_string();
            }
        }
        if let Some(i) = name.find('[') {
            // "GP107M [GeForce GTX 1050 Mobile]" -> the bracketed marketing name
            if let Some(j) = name[i..].find(']') {
                name = name[i + 1..i + j].to_string();
            }
        }
        // An NVIDIA/AMD GPU next to an Intel one is the discrete card of a hybrid laptop.
        let discrete = vendor == "nvidia" || (vendor == "amd" && read(d.join("boot_vga")).as_deref() != Some("1"));
        v.push(Gpu { vendor, name, pci, driver, discrete, runtime_pm: read(d.join("power/control")) });
    }
    v
}

pub fn coretemp_input() -> Option<PathBuf> {
    for h in glob_dirs("/sys/class/hwmon", "hwmon") {
        let n = read(h.join("name")).unwrap_or_default();
        if matches!(n.as_str(), "coretemp" | "k10temp" | "zenpower") {
            let p = h.join("temp1_input");
            if p.exists() {
                return Some(p);
            }
        }
    }
    None
}

pub fn tcc_device() -> Option<PathBuf> {
    glob_dirs("/sys/class/thermal", "cooling_device")
        .into_iter()
        .find(|c| read(c.join("type")).as_deref() == Some("TCC Offset"))
}

pub fn asus_pwm() -> Option<PathBuf> {
    glob_dirs("/sys/devices/platform/asus-nb-wmi/hwmon", "hwmon")
        .into_iter()
        .map(|h| h.join("pwm1_enable"))
        .find(|p| p.exists())
}

pub fn fan_input() -> Option<PathBuf> {
    if let Some(p) = glob_dirs("/sys/devices/platform/asus-nb-wmi/hwmon", "hwmon").into_iter().map(|h| h.join("fan1_input")).find(|p| p.exists()) {
        return Some(p);
    }
    glob_dirs("/sys/class/hwmon", "hwmon").into_iter().map(|h| h.join("fan1_input")).find(|p| p.exists())
}

pub const THROTTLE: &str = "/sys/devices/system/cpu/cpu0/thermal_throttle/package_throttle_count";

fn thermal() -> Thermal {
    let temp = coretemp_input();
    let tjmax = temp
        .as_ref()
        .and_then(|p| read_i64(p.with_file_name("temp1_crit")))
        .map(|v| v / 1000)
        .unwrap_or(100);
    let mut critical: Option<i64> = None;
    for z in glob_dirs("/sys/class/thermal", "thermal_zone") {
        let ty = read(z.join("type")).unwrap_or_default();
        if !matches!(ty.as_str(), "acpitz" | "x86_pkg_temp" | "TCPU" | "cpu-thermal") {
            continue;
        }
        for t in 0..12 {
            if read(z.join(format!("trip_point_{t}_type"))).as_deref() == Some("critical") {
                if let Some(c) = read_i64(z.join(format!("trip_point_{t}_temp"))).filter(|c| *c > 0) {
                    let c = c / 1000;
                    critical = Some(critical.map_or(c, |x: i64| x.min(c)));
                }
            }
        }
    }
    let tcc = tcc_device();
    Thermal {
        cpu_temp_c: temp.as_ref().and_then(read_i64).map(|v| v / 1000),
        tjmax_c: tjmax,
        critical_c: critical,
        tcc_offset: tcc.as_ref().and_then(|c| read_i64(c.join("cur_state"))),
        tcc_max: tcc.as_ref().and_then(|c| read_i64(c.join("max_state"))),
        throttle_events: read_i64(THROTTLE),
        fan_rpm: fan_input().and_then(read_i64),
        fan_control: asus_pwm().map(|_| "asus".to_string()),
    }
}

fn displays() -> Vec<Display> {
    let mut out = vec![];
    if let Some(j) = run("kscreen-doctor", &["-j"]).and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok()) {
        for o in j["outputs"].as_array().into_iter().flatten() {
            if !o["enabled"].as_bool().unwrap_or(false) {
                continue;
            }
            let cur = o["currentModeId"].as_str().unwrap_or("");
            let modes = o["modes"].as_array().cloned().unwrap_or_default();
            let curm = modes.iter().find(|m| m["id"].as_str() == Some(cur));
            let (w, h) = curm.map(|m| (m["size"]["width"].as_u64().unwrap_or(0), m["size"]["height"].as_u64().unwrap_or(0))).unwrap_or((0, 0));
            let max_hz = modes
                .iter()
                .filter(|m| m["size"]["width"].as_u64() == Some(w) && m["size"]["height"].as_u64() == Some(h))
                .filter_map(|m| m["refreshRate"].as_f64())
                .fold(0.0, f64::max);
            out.push(Display {
                name: o["name"].as_str().unwrap_or("").into(),
                width: w as u32,
                height: h as u32,
                hz: curm.and_then(|m| m["refreshRate"].as_f64()).unwrap_or(0.0),
                max_hz,
            });
        }
    }
    if out.is_empty() {
        // Fallback: xrandr (X11 or XWayland). The current mode carries a '*'.
        if let Some(x) = run("xrandr", &["--current"]) {
            let mut name = String::new();
            for l in x.lines() {
                if !l.starts_with(' ') {
                    name = l.split_whitespace().next().unwrap_or("").into();
                    continue;
                }
                if l.contains('*') {
                    let mut it = l.split_whitespace();
                    let res = it.next().unwrap_or("");
                    let rates: Vec<f64> = it.filter_map(|r| r.trim_end_matches(['*', '+']).parse().ok()).collect();
                    let cur = l.split_whitespace().find(|r| r.contains('*')).and_then(|r| r.trim_end_matches(['*', '+']).parse().ok()).unwrap_or(0.0);
                    let (w, h) = res.split_once('x').map(|(a, b)| (a.parse().unwrap_or(0), b.parse().unwrap_or(0))).unwrap_or((0, 0));
                    out.push(Display { name: name.clone(), width: w, height: h, hz: cur, max_hz: rates.iter().cloned().fold(cur, f64::max) });
                }
            }
        }
    }
    out
}

pub fn wifi_ifaces() -> Vec<String> {
    run("iw", &["dev"])
        .map(|s| s.lines().filter_map(|l| l.trim().strip_prefix("Interface ").map(|x| x.trim().to_string())).collect())
        .unwrap_or_default()
}

pub fn wifi_power_save(iface: &str) -> Option<String> {
    run("iw", &["dev", iface, "get", "power_save"]).and_then(|s| s.split(':').nth(1).map(|x| x.trim().to_string()))
}

pub fn power_profile() -> Option<String> {
    run("powerprofilesctl", &["get"])
}

fn system() -> System {
    let os = read("/etc/os-release").unwrap_or_default();
    let distro = os
        .lines()
        .find_map(|l| l.strip_prefix("PRETTY_NAME="))
        .map(|s| s.trim_matches('"').to_string())
        .unwrap_or_else(|| "Linux".into());
    let bats = glob_dirs("/sys/class/power_supply", "");
    let laptop = bats.iter().any(|b| read(b.join("type")).as_deref() == Some("Battery") && read(b.join("scope")).as_deref() != Some("Device"));
    let on_ac = bats.iter().find(|b| read(b.join("type")).as_deref() == Some("Mains")).and_then(|b| read_i64(b.join("online"))).map(|v| v == 1);
    let ram_kb = read("/proc/meminfo")
        .and_then(|m| m.lines().find(|l| l.starts_with("MemTotal")).and_then(|l| l.split_whitespace().nth(1)?.parse::<u64>().ok()))
        .unwrap_or(0);
    let sched_ext = std::path::Path::new("/sys/kernel/sched_ext/state").exists() && which("scxctl").is_some();
    let scx_running = read("/sys/kernel/sched_ext/root/ops").filter(|s| !s.is_empty());
    let power_profiles: Vec<String> = run("powerprofilesctl", &["list"])
        .map(|s| s.lines().filter_map(|l| l.trim().trim_start_matches('*').trim().strip_suffix(':').map(String::from)).collect())
        .unwrap_or_default();
    let mut mitigations = vec![];
    for f in glob_dirs("/sys/devices/system/cpu/vulnerabilities", "") {
        let v = read(&f).unwrap_or_default();
        if !v.starts_with("Not affected") {
            mitigations.push((f.file_name().unwrap().to_string_lossy().into_owned(), v));
        }
    }
    System {
        distro,
        kernel: read("/proc/sys/kernel/osrelease").unwrap_or_default(),
        session: std::env::var("XDG_SESSION_TYPE").unwrap_or_default(),
        laptop,
        on_ac,
        ram_mb: ram_kb / 1024,
        sched_ext,
        scx_running,
        ananicy: run("systemctl", &["is-active", "ananicy-cpp"]).as_deref() == Some("active"),
        power_profile: if power_profiles.is_empty() { None } else { power_profile() },
        power_profiles,
        ntsync: std::path::Path::new("/dev/ntsync").exists(),
        pkexec: which("pkexec").is_some(),
        wifi: wifi_ifaces().into_iter().map(|i| {
            let ps = wifi_power_save(&i).unwrap_or_default();
            (i, ps)
        }).collect(),
        mitigations,
    }
}

pub fn scan() -> HwInfo {
    HwInfo { cpu: cpu(), gpus: gpus(), thermal: thermal(), displays: displays(), system: system() }
}

impl HwInfo {
    pub fn dgpu(&self) -> Option<&Gpu> {
        self.gpus.iter().find(|g| g.discrete).or_else(|| self.gpus.first())
    }
    pub fn max_hz(&self) -> f64 {
        self.displays.iter().map(|d| d.max_hz).fold(0.0, f64::max)
    }
    /// The lowest TCC offset that still keeps the throttle point 8 °C under the emergency shutdown.
    pub fn tcc_min_safe(&self) -> Option<i64> {
        let cur = self.thermal.tcc_offset?;
        let crit = self.thermal.critical_c.unwrap_or(self.thermal.tjmax_c);
        let min = (self.thermal.tjmax_c - (crit - 8)).max(0);
        Some(min.min(cur))
    }
}
