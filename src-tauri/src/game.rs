//! Finding Fortnite, starting it through the Epic Games Launcher (or Heroic) and closing it.
//! Redline never touches the game process itself: no injection, no memory access.

use crate::util::*;
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub const FN_APP: &str = "fn:4fe75bbc5a674f4f9b356b5c90567da5:Fortnite";
const SAVED_REL: &str = "drive_c/users/steamuser/AppData/Local/FortniteGame/Saved";
pub const GAME_MARK: &str = "FortniteClient-Win64-Shipping";

#[derive(Serialize, Clone, Debug, Default)]
pub struct GameInfo {
    pub launcher: String, // egl | heroic | none
    pub installed: bool,
    pub install_path: Option<String>,
    pub prefix: Option<PathBuf>,
    pub ini: Option<PathBuf>,
    pub log: Option<PathBuf>,
    pub running: bool,
    pub launcher_running: bool,
    pub settings: BTreeMap<String, String>,
    pub render_mode: String,
}

pub fn egl_dir() -> PathBuf {
    home().join(".local/share/com.epicgames.eglv2")
}

fn egl_bin() -> Option<PathBuf> {
    ["/usr/bin/epic-games-launcher", "/usr/bin/EpicGamesLauncher"].iter().map(PathBuf::from).find(|p| p.exists()).or_else(|| which("epic-games-launcher"))
}

fn heroic_prefix() -> Option<PathBuf> {
    let cfg = home().join(".config/heroic/GamesConfig/Fortnite.json");
    let j: serde_json::Value = serde_json::from_str(&read(cfg)?).ok()?;
    let p = j["Fortnite"]["winePrefix"].as_str()?;
    Some(PathBuf::from(p).join("pfx")).filter(|p| p.exists()).or_else(|| Some(PathBuf::from(p)))
}

fn egl_install_path() -> Option<String> {
    let s = read(egl_dir().join("installations.jsonl"))?;
    s.lines().rev().find_map(|l| {
        let j: serde_json::Value = serde_json::from_str(l).ok()?;
        let text = j.to_string();
        if !text.contains("Fortnite") {
            return None;
        }
        ["installLocation", "install_location", "installPath", "path"].iter().find_map(|k| j[*k].as_str().map(String::from))
    })
}

pub fn detect() -> GameInfo {
    let mut g = GameInfo { launcher: "none".into(), ..Default::default() };
    let egl_prefix = egl_dir().join("compat/compatdata/Fortnite/pfx");
    if egl_bin().is_some() && egl_dir().exists() {
        g.launcher = "egl".into();
        g.prefix = Some(egl_prefix.clone()).filter(|p| p.exists());
        g.install_path = egl_install_path();
        g.installed = g.prefix.is_some() || g.install_path.is_some();
    } else if let Some(p) = heroic_prefix() {
        g.launcher = "heroic".into();
        g.prefix = Some(p);
        g.installed = true;
    }
    if let Some(pfx) = &g.prefix {
        let saved = pfx.join(SAVED_REL);
        let ini = saved.join("Config/WindowsClient/GameUserSettings.ini");
        if ini.exists() {
            g.ini = Some(ini);
        }
        let log = saved.join("Logs/FortniteGame.log");
        if log.exists() {
            g.log = Some(log);
        }
    }
    g.running = game_running();
    g.launcher_running = egl_running();
    if let Some(ini) = &g.ini {
        g.settings = ini_get(ini, crate::tweaks::INI_KEYS);
        let fl = ini_get(ini, &["PreferredFeatureLevel", "PreferredRHI"]);
        g.render_mode = match fl.get("PreferredFeatureLevel").map(|s| s.as_str()) {
            Some("es31") => "Rendimiento".into(),
            Some("sm6") => "DirectX 12".into(),
            Some(x) => x.to_string(),
            None => "?".into(),
        };
    }
    g
}

pub fn game_running() -> bool {
    !pids_with_cmdline(GAME_MARK).is_empty()
}

pub fn egl_pids() -> Vec<i32> {
    let mut v = pids_with_comm("EpicGamesLaunch");
    v.retain(|p| proc_cmdline(*p).first().is_some_and(|c| c.contains("epic-games-launcher") || c.contains("EpicGamesLauncher")));
    v
}

pub fn egl_running() -> bool {
    !egl_pids().is_empty()
}

fn signal_and_wait(pids: &[i32], secs: u32) -> bool {
    for p in pids {
        unsafe { libc::kill(*p, libc::SIGTERM) };
    }
    for _ in 0..secs * 4 {
        if pids.iter().all(|p| !Path::new(&format!("/proc/{p}")).exists()) {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    for p in pids {
        unsafe { libc::kill(*p, libc::SIGKILL) };
    }
    std::thread::sleep(std::time::Duration::from_millis(500));
    true
}

pub fn stop_egl() {
    let p = egl_pids();
    if !p.is_empty() {
        signal_and_wait(&p, 10);
    }
}

/// Starts the Epic Games Launcher detached from Redline, optionally with extra environment
/// (inherited by Proton and the game) and a deep link to open.
pub fn start_egl(env: &[(String, String)], uri: Option<&str>) -> Result<(), String> {
    let bin = egl_bin().ok_or("No se encuentra el Epic Games Launcher")?;
    let mut args: Vec<String> = vec!["--user".into(), "--collect".into(), "--quiet".into()];
    args.push(format!("--unit=redline-egl-{}", std::process::id() as u64 * 1000 + (now() as u64 % 1000)));
    for (k, v) in env {
        args.push("-E".into());
        args.push(format!("{k}={v}"));
    }
    args.push(bin.to_string_lossy().into_owned());
    if let Some(u) = uri {
        args.push(u.into());
    }
    let ok = Command::new("systemd-run").args(&args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().map(|s| s.success()).unwrap_or(false);
    if ok {
        return Ok(());
    }
    // No systemd user session: plain detached spawn.
    let mut c = Command::new(bin);
    if let Some(u) = uri {
        c.arg(u);
    }
    for (k, v) in env {
        c.env(k, v);
    }
    unsafe {
        use std::os::unix::process::CommandExt;
        c.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map(|_| ()).map_err(|e| e.to_string())
}

pub fn launch_uri(launcher: &str) -> String {
    match launcher {
        "heroic" => "heroic://launch?appName=Fortnite&runner=legendary".into(),
        _ => format!("com.epicgames.launcher://apps/{FN_APP}?action=launch"),
    }
}

pub fn open_uri(uri: &str) -> Result<(), String> {
    Command::new("xdg-open").arg(uri).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map(|_| ()).map_err(|e| e.to_string())
}

/// Closes the game the way Proton would: `wineserver -k` on its prefix, then signals as a fallback.
pub fn close_game(prefix: Option<&Path>) {
    let mut wineserver: Option<PathBuf> = None;
    for pid in pids_with_cmdline("waitforexitandrun") {
        let cmd = proc_cmdline(pid);
        if let Some(proton) = cmd.iter().find(|a| a.ends_with("/proton")) {
            let ws = Path::new(proton).with_file_name("files/bin/wineserver");
            if ws.exists() {
                wineserver = Some(ws);
            }
        }
    }
    if let (Some(ws), Some(pfx)) = (&wineserver, prefix) {
        let _ = Command::new(ws).arg("-k").env("WINEPREFIX", pfx).status();
    }
    for _ in 0..40 {
        if !game_running() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    let mut pids = pids_with_cmdline(GAME_MARK);
    pids.extend(pids_with_cmdline("FortniteLauncher.exe"));
    pids.extend(pids_with_cmdline("FortniteBootstrapper.exe"));
    signal_and_wait(&pids, 8);
}

// ---------------------------------------------------------------- GameUserSettings.ini

pub fn ini_get(ini: &Path, keys: &[&str]) -> BTreeMap<String, String> {
    let mut m = BTreeMap::new();
    if let Some(s) = read(ini) {
        for l in s.lines() {
            if let Some((k, v)) = l.split_once('=') {
                if keys.contains(&k.trim()) && !m.contains_key(k.trim()) {
                    m.insert(k.trim().to_string(), v.trim().to_string());
                }
            }
        }
    }
    m
}

/// Changes only keys that already exist, keeping line endings and everything else byte-for-byte.
pub fn ini_set(ini: &Path, values: &BTreeMap<String, String>) -> Result<usize, String> {
    let raw = std::fs::read(ini).map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&raw).into_owned();
    let mut changed = 0;
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let body = line.trim_end_matches(['\n', '\r']);
        let ending = &line[body.len()..];
        if let Some((k, _)) = body.split_once('=') {
            if let Some(v) = values.get(k.trim()) {
                out.push_str(&format!("{k}={v}{ending}"));
                changed += 1;
                continue;
            }
        }
        out.push_str(line);
    }
    std::fs::write(ini, out).map_err(|e| e.to_string())?;
    Ok(changed)
}
