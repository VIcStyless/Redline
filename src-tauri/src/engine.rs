//! Turning the mode on and off. Every change is recorded before it is made; turning the mode
//! off undoes them in reverse order and then compares a fingerprint of everything Redline can
//! touch with the one taken before, so "exactly as before" is checked, not assumed.

use crate::fpslog::MatchReport;
use crate::game::{self, GameInfo};
use crate::hw::{self, HwInfo};
use crate::telemetry::{self, Sample, Summary};
use crate::tweaks::{self, Plan};
use crate::util::*;
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

const HELPER: &str = include_str!("helper.sh");
pub const SESSION_MARK: &str = "REDLINE_SESSION";

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Applied {
    pub id: String,
    pub ok: bool,
    pub detail: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Session {
    pub started: f64,
    pub boot_id: String,
    pub plan: Plan,
    pub launcher: String,
    pub applied: Vec<Applied>,
    pub root_snaps: Vec<String>,
    pub power_profile_before: Option<String>,
    pub ini_path: Option<PathBuf>,
    pub ini_backup: Option<PathBuf>,
    pub env: Vec<(String, String)>,
    pub egl_was_running: bool,
    pub egl_restarted: bool,
    pub prefix: Option<PathBuf>,
    pub log: Option<PathBuf>,
    pub target_fps: f64,
    pub fingerprint_before: Vec<(String, String)>,
    pub game_seen: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Report {
    pub id: String,
    pub started: f64,
    pub ended: f64,
    pub plan_source: String,
    pub model: Option<String>,
    pub applied: Vec<Applied>,
    pub matches: Vec<MatchReport>,
    pub telemetry: Summary,
    pub identical: bool,
    pub checked: usize,
    pub diffs: Vec<String>,
    pub rebooted: bool,
}

fn session_path() -> PathBuf {
    state_dir().join("session.json")
}

impl Session {
    pub fn save(&self) {
        let _ = write_atomic(&session_path(), serde_json::to_string_pretty(self).unwrap_or_default().as_bytes(), 0o600);
    }
    pub fn load() -> Option<Session> {
        serde_json::from_str(&read(session_path())?).ok()
    }
    fn delete() {
        let _ = std::fs::remove_file(session_path());
    }
}

// ---------------------------------------------------------------- root helper

pub struct Helper {
    child: Child,
    stdin: ChildStdin,
    rx: mpsc::Receiver<String>,
    script: PathBuf,
}

impl Helper {
    pub fn spawn() -> Result<Helper, String> {
        if which("pkexec").is_none() {
            return Err("Falta pkexec (polkit) para aplicar los ajustes del sistema".into());
        }
        let dir = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(state_dir);
        let script = dir.join(format!("redline-helper-{}.sh", std::process::id()));
        write_atomic(&script, HELPER.as_bytes(), 0o700).map_err(|e| e.to_string())?;
        let mut child = Command::new("pkexec")
            .arg("/bin/sh")
            .arg(&script)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("No se pudo iniciar pkexec: {e}"))?;
        let stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            for l in BufReader::new(stdout).lines().map_while(Result::ok) {
                if tx.send(l).is_err() {
                    break;
                }
            }
        });
        let mut h = Helper { child, stdin, rx, script };
        // The password dialog is open while we wait.
        match h.rx.recv_timeout(Duration::from_secs(180)) {
            Ok(l) if l == "READY" => Ok(h),
            _ => {
                let _ = h.child.kill();
                let _ = std::fs::remove_file(&h.script);
                Err("Permiso de administrador cancelado: no se ha cambiado nada".into())
            }
        }
    }

    /// Sends one command; returns the SNAP records it produced.
    pub fn cmd(&mut self, line: &str) -> Result<Vec<String>, String> {
        writeln!(self.stdin, "{line}").map_err(|e| e.to_string())?;
        self.stdin.flush().map_err(|e| e.to_string())?;
        let mut snaps = vec![];
        loop {
            match self.rx.recv_timeout(Duration::from_secs(60)) {
                Ok(l) if l.starts_with("SNAP ") => snaps.push(l[5..].to_string()),
                Ok(l) if l == "OK" || l == "DONE" || l == "PONG" => return Ok(snaps),
                Ok(l) if l.starts_with("ERR") => return Err(l[3..].trim().to_string()),
                Ok(_) => {}
                Err(_) => return Err("El ayudante de root no responde".into()),
            }
        }
    }

    pub fn finish(mut self) -> Result<(), String> {
        let r = self.cmd("RESTORE").map(|_| ());
        let _ = writeln!(self.stdin, "QUIT");
        drop(self.stdin);
        let _ = self.child.wait();
        let _ = std::fs::remove_file(&self.script);
        r
    }

    pub fn alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }
}

// ---------------------------------------------------------------- fingerprint

pub fn fingerprint(g: &GameInfo) -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = vec![];
    let mut put = |k: String, val: Option<String>| v.push((k, val.unwrap_or_else(|| "-".into())));
    for c in glob_dirs("/sys/devices/system/cpu", "cpu") {
        let f = c.join("cpufreq");
        if !f.exists() {
            continue;
        }
        let n = c.file_name().unwrap().to_string_lossy().into_owned();
        put(format!("{n}/scaling_governor"), read(f.join("scaling_governor")));
        put(format!("{n}/energy_performance_preference"), read(f.join("energy_performance_preference")));
    }
    put("asus/pwm1_enable".into(), hw::asus_pwm().and_then(read));
    put("tcc_offset".into(), hw::tcc_device().and_then(|d| read(d.join("cur_state"))));
    for gpu in hw::gpus() {
        let d = format!("/sys/bus/pci/devices/{}", gpu.pci);
        put(format!("{}/power/control", gpu.pci), read(format!("{d}/power/control")));
        if gpu.vendor == "amd" {
            put(format!("{}/power_dpm_force_performance_level", gpu.pci), read(format!("{d}/power_dpm_force_performance_level")));
        }
    }
    for i in hw::wifi_ifaces() {
        put(format!("wifi/{i}/power_save"), hw::wifi_power_save(&i));
    }
    put("sched_ext".into(), Some(format!("{} {}", read("/sys/kernel/sched_ext/state").unwrap_or_default(), read("/sys/kernel/sched_ext/root/ops").unwrap_or_default())));
    put("ananicy_rule".into(), Some(if std::path::Path::new("/etc/ananicy.d/99-redline.rules").exists() { "presente" } else { "ausente" }.into()));
    put("power_profile".into(), hw::power_profile());
    put("GameUserSettings.ini (sha256)".into(), g.ini.as_ref().and_then(|p| sha256_file(p)));
    put("epic_launcher".into(), Some(if game::egl_running() { "abierto" } else { "cerrado" }.into()));
    v
}

pub fn diff(before: &[(String, String)], after: &[(String, String)]) -> Vec<String> {
    let mut d = vec![];
    for (k, v) in before {
        match after.iter().find(|(k2, _)| k2 == k) {
            Some((_, v2)) if v2 != v => d.push(format!("{k}: {v} → {v2}")),
            None => d.push(format!("{k}: {v} → (desaparecido)")),
            _ => {}
        }
    }
    d
}

// ---------------------------------------------------------------- activation

pub type Step<'a> = &'a dyn Fn(&str, &str, &str, &str);

fn env_for(id: &str, hw: &HwInfo) -> Vec<(String, String)> {
    let nvidia = hw.dgpu().is_some_and(|g| g.vendor == "nvidia");
    let kv = |a: &str, b: &str| (a.to_string(), b.to_string());
    match id {
        "shader_cache" if nvidia => vec![kv("__GL_SHADER_DISK_CACHE_SIZE", "10737418240"), kv("__GL_SHADER_DISK_CACHE_SKIP_CLEANUP", "1")],
        "shader_cache" => vec![kv("MESA_SHADER_CACHE_MAX_SIZE", "10G")],
        "nvapi_reflex" => vec![kv("PROTON_ENABLE_NVAPI", "1"), kv("DXVK_ENABLE_NVAPI", "1")],
        "ntsync" => vec![kv("PROTON_USE_NTSYNC", "1")],
        _ => vec![],
    }
}

fn root_cmds(id: &str, value: Option<i64>, hw: &HwInfo) -> Vec<String> {
    match id {
        "fan_max" => hw::asus_pwm().map(|p| vec![format!("SET {} 0", p.display())]).unwrap_or_default(),
        "tcc_offset" => match (hw::tcc_device(), value) {
            (Some(d), Some(v)) => vec![format!("SET {} {v}", d.join("cur_state").display())],
            _ => vec![],
        },
        "cpu_governor" => vec!["GOV performance".into()],
        "scx_lavd" => vec!["SCX".into()],
        "game_priority" => vec!["RULE".into()],
        "gpu_awake" => hw.dgpu().map(|g| vec![format!("SET /sys/bus/pci/devices/{}/power/control on", g.pci)]).unwrap_or_default(),
        "amd_gpu_high" => hw.gpus.iter().filter(|g| g.vendor == "amd").map(|g| format!("SET /sys/bus/pci/devices/{}/power_dpm_force_performance_level high", g.pci)).collect(),
        "wifi_ps_off" => hw.system.wifi.iter().filter(|(_, ps)| ps == "on").map(|(i, _)| format!("WIFI {i}")).collect(),
        _ => vec![],
    }
}

/// Applies the plan and launches the game. On error everything already applied is undone.
pub fn activate(plan: Plan, step: Step) -> Result<(Session, Option<Helper>), String> {
    let hw = hw::scan();
    let g = game::detect();
    if g.running {
        return Err("Fortnite ya está abierto. Ciérralo y lánzalo desde Redline para que el modo pueda guardar el estado del sistema antes.".into());
    }
    if g.launcher == "none" {
        return Err("No encuentro Fortnite: hace falta el Epic Games Launcher para Linux (o Heroic).".into());
    }
    let plan = tweaks::sanitize(plan, &hw, &g);
    let cat = tweaks::catalog(&hw, &g);
    let enabled: Vec<_> = plan.tweaks.iter().filter(|c| c.enabled).cloned().collect();

    let mut s = Session {
        started: now(),
        boot_id: boot_id(),
        launcher: g.launcher.clone(),
        prefix: g.prefix.clone(),
        log: g.log.clone(),
        target_fps: if hw.max_hz() >= 59.0 { hw.max_hz().round() } else { 60.0 },
        fingerprint_before: fingerprint(&g),
        plan: plan.clone(),
        ..Default::default()
    };

    let needs_root = enabled.iter().any(|c| cat.iter().any(|d| d.id == c.id && d.root));
    let mut helper = None;
    if needs_root {
        step("auth", "Permiso de administrador", "run", "Escribe tu contraseña en la ventana del sistema");
        match Helper::spawn() {
            Ok(h) => {
                helper = Some(h);
                step("auth", "Permiso de administrador", "ok", "");
            }
            Err(e) => {
                step("auth", "Permiso de administrador", "err", &e);
                return Err(e);
            }
        }
    }
    s.save();

    let fail = |s: &mut Session, helper: Option<Helper>, e: String| -> Result<(Session, Option<Helper>), String> {
        let _ = rollback(s, helper);
        Err(e)
    };

    for c in &enabled {
        let Some(def) = cat.iter().find(|d| d.id == c.id) else { continue };
        step(&c.id, def.name, "run", "");
        let mut result: Result<String, String> = Ok(String::new());
        if def.root {
            let Some(h) = helper.as_mut() else { continue };
            for cmd in root_cmds(&c.id, c.value, &hw) {
                match h.cmd(&cmd) {
                    Ok(snaps) => {
                        s.root_snaps.extend(snaps);
                        s.save();
                    }
                    Err(e) => {
                        result = Err(e);
                        break;
                    }
                }
            }
            if c.id == "tcc_offset" {
                if let Some(v) = c.value {
                    result = result.map(|_| format!("la CPU se frena a {} °C", hw.thermal.tjmax_c - v));
                }
            }
        } else {
            result = match c.id.as_str() {
                "power_profile" => {
                    s.power_profile_before = hw::power_profile();
                    s.save();
                    run("powerprofilesctl", &["set", "performance"]).map(|_| String::new()).ok_or_else(|| "powerprofilesctl falló".to_string())
                }
                "game_settings" => (|| {
                    let ini = g.ini.clone().ok_or("sin GameUserSettings.ini")?;
                    let backup = state_dir().join("GameUserSettings.ini.orig");
                    std::fs::create_dir_all(state_dir()).map_err(|e| e.to_string())?;
                    std::fs::copy(&ini, &backup).map_err(|e| e.to_string())?;
                    s.ini_path = Some(ini.clone());
                    s.ini_backup = Some(backup);
                    s.save();
                    let n = game::ini_set(&ini, &plan.ini)?;
                    Ok(format!("{n} valores"))
                })(),
                id => {
                    let e = env_for(id, &hw);
                    s.env.extend(e);
                    Ok(String::new())
                }
            };
        }
        match result {
            Ok(d) => {
                step(&c.id, def.name, "ok", &d);
                s.applied.push(Applied { id: c.id.clone(), ok: true, detail: d });
            }
            Err(e) => {
                // A single failed tweak is skipped, not fatal.
                step(&c.id, def.name, "err", &e);
                s.applied.push(Applied { id: c.id.clone(), ok: false, detail: e });
            }
        }
        s.save();
    }

    step("launch", "Abriendo Fortnite", "run", "");
    let uri = game::launch_uri(&g.launcher);
    let launched = if g.launcher == "egl" {
        s.egl_was_running = game::egl_running();
        s.save();
        if s.egl_was_running {
            game::stop_egl();
        }
        let mut env = s.env.clone();
        env.push((SESSION_MARK.into(), "1".into()));
        s.egl_restarted = true;
        s.save();
        game::start_egl(&env, Some(&uri))
    } else {
        game::open_uri(&uri)
    };
    if let Err(e) = launched {
        step("launch", "Abriendo Fortnite", "err", &e);
        return fail(&mut s, helper, e);
    }
    step("launch", "Abriendo Fortnite", "ok", "");
    s.save();
    Ok((s, helper))
}

/// Undo without a report (used when activation fails half-way).
fn rollback(s: &mut Session, helper: Option<Helper>) -> Result<(), String> {
    restore_user(s);
    if let Some(h) = helper {
        h.finish()?;
    }
    Session::delete();
    Ok(())
}

fn restore_user(s: &Session) {
    if s.egl_restarted && !game::game_running() {
        game::stop_egl();
        if s.egl_was_running {
            let _ = game::start_egl(&[], None);
            for _ in 0..40 {
                if game::egl_running() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(250));
            }
        }
    }
    if let (Some(b), Some(ini)) = (&s.ini_backup, &s.ini_path) {
        if b.exists() {
            let _ = std::fs::copy(b, ini);
        }
    }
    if let Some(p) = &s.power_profile_before {
        if hw::power_profile().as_deref() != Some(p.as_str()) {
            let _ = run("powerprofilesctl", &["set", p]);
        }
    }
}

/// Turns the mode off: closes the game if asked, restores everything and verifies it.
pub fn deactivate(mut s: Session, helper: Option<Helper>, close: bool, samples: &[Sample], step: Step) -> Result<Report, (Session, Option<Helper>, String)> {
    if game::game_running() {
        if !close {
            return Err((s, helper, "Fortnite sigue abierto".into()));
        }
        step("close", "Cerrando Fortnite", "run", "");
        game::close_game(s.prefix.as_deref());
        step("close", "Cerrando Fortnite", if game::game_running() { "err" } else { "ok" }, "");
    }
    // The game writes its settings when it exits; give it a moment before putting ours back.
    std::thread::sleep(Duration::from_millis(800));
    step("restore_user", "Restaurando lanzador, juego y energía", "run", "");
    restore_user(&s);
    step("restore_user", "Restaurando lanzador, juego y energía", "ok", "");

    let same_boot = s.boot_id == boot_id();
    step("restore_root", "Restaurando ajustes del sistema", "run", "");
    let root_res = match helper {
        Some(mut h) => {
            if h.alive() { h.finish() } else { recover_root(&s, same_boot) }
        }
        None => recover_root(&s, same_boot),
    };
    step("restore_root", "Restaurando ajustes del sistema", if root_res.is_ok() { "ok" } else { "err" }, root_res.as_ref().err().map(|e| e.as_str()).unwrap_or(""));

    step("verify", "Comprobando que todo está igual que antes", "run", "");
    let g = game::detect();
    let after = fingerprint(&g);
    let mut diffs = diff(&s.fingerprint_before, &after);
    if !same_boot {
        // After a reboot the kernel values went back to their boot defaults by themselves.
        diffs.retain(|d| d.starts_with("GameUserSettings") || d.starts_with("power_profile") || d.starts_with("ananicy_rule"));
    }
    if let Err(e) = &root_res {
        diffs.push(format!("ayudante de root: {e}"));
    }
    let identical = diffs.is_empty();
    step("verify", "Comprobando que todo está igual que antes", if identical { "ok" } else { "err" }, &if identical { format!("{} valores idénticos", after.len()) } else { format!("{} diferencias", diffs.len()) });

    let matches = s.log.as_ref().map(|l| crate::fpslog::analyze(l, s.started, s.target_fps)).unwrap_or_default();
    let session_samples: Vec<Sample> = samples.iter().filter(|x| x.t >= s.started).cloned().collect();
    let report = Report {
        id: format!("{}", s.started as i64),
        started: s.started,
        ended: now(),
        plan_source: s.plan.source.clone(),
        model: s.plan.model.clone(),
        applied: s.applied.clone(),
        matches,
        telemetry: telemetry::summarize(&session_samples),
        identical,
        checked: after.len(),
        diffs,
        rebooted: !same_boot,
    };
    let dir = state_dir().join("history");
    let _ = write_atomic(&dir.join(format!("{}.json", report.id)), serde_json::to_string_pretty(&report).unwrap_or_default().as_bytes(), 0o600);
    if let Some(b) = &s.ini_backup {
        let _ = std::fs::remove_file(b);
    }
    Session::delete();
    s.applied.clear();
    Ok(report)
}

/// Root values still differing from their snapshot (the helper normally undoes them itself
/// when Redline exits; this covers a helper that was killed).
fn pending_root(s: &Session, same_boot: bool) -> Vec<String> {
    let mut v = vec![];
    for snap in s.root_snaps.iter().rev() {
        let parts: Vec<&str> = snap.splitn(3, ' ').collect();
        let (k, a, b) = (parts.first().copied().unwrap_or(""), parts.get(1).copied().unwrap_or(""), parts.get(2).copied().unwrap_or(""));
        let needs = match k {
            "W" => same_boot && read(a).as_deref() != Some(b),
            "WIFI" => same_boot && hw::wifi_power_save(a).as_deref() != Some(b),
            "SCX" => same_boot && read("/sys/kernel/sched_ext/state").as_deref() != Some("disabled"),
            "RULE" => std::path::Path::new("/etc/ananicy.d/99-redline.rules").exists(),
            "ANANICY" => std::path::Path::new("/etc/ananicy.d/99-redline.rules").exists(),
            _ => false,
        };
        if needs {
            v.push(snap.clone());
        }
    }
    v
}

fn recover_root(s: &Session, same_boot: bool) -> Result<(), String> {
    let pending = pending_root(s, same_boot);
    if pending.is_empty() {
        return Ok(());
    }
    let mut h = Helper::spawn()?;
    for p in &pending {
        h.cmd(&format!("UNDO {p}"))?;
    }
    h.finish()
}

/// What a leftover session (Redline closed or crashed with the mode on) still needs.
pub fn leftover() -> Option<Session> {
    Session::load()
}
