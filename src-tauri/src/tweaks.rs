//! The catalogue of reversible tweaks, the plan the user (or the AI) picks from it, and the
//! validation that keeps any plan inside safe limits whatever it says.

use crate::game::GameInfo;
use crate::hw::HwInfo;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Game settings Redline may change. Anything else in GameUserSettings.ini is left alone.
pub const INI_KEYS: &[&str] = &[
    "FrameRateLimit",
    "bShowGrass",
    "bShowFPS",
    "bUseVSync",
    "bMotionBlur",
    "bDisableMouseAcceleration",
    "LatencyTweak2",
    "sg.ResolutionQuality",
    "sg.ViewDistanceQuality",
    "sg.ShadowQuality",
    "sg.GlobalIlluminationQuality",
    "sg.ReflectionQuality",
    "sg.PostProcessQuality",
    "sg.TextureQuality",
    "sg.EffectsQuality",
    "sg.FoliageQuality",
    "sg.ShadingQuality",
    "sg.LandscapeQuality",
    "sg.AntiAliasingQuality",
    // read-only context for the AI and the UI
    "ResolutionSizeX",
    "ResolutionSizeY",
    "FullscreenMode",
];
const READ_ONLY: &[&str] = &["ResolutionSizeX", "ResolutionSizeY", "FullscreenMode"];

#[derive(Serialize, Clone, Debug)]
pub struct Param {
    pub min: i64,
    pub max: i64,
    pub unit: String,
    pub label: String,
}

#[derive(Serialize, Clone, Debug)]
pub struct TweakDef {
    pub id: &'static str,
    pub name: &'static str,
    pub desc: String,
    pub group: &'static str,
    pub root: bool,
    pub available: bool,
    pub why_not: Option<String>,
    pub param: Option<Param>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Choice {
    pub id: String,
    pub enabled: bool,
    #[serde(default)]
    pub value: Option<i64>,
    #[serde(default)]
    pub reason: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Plan {
    pub source: String, // "base" | "ai"
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub summary: String,
    pub tweaks: Vec<Choice>,
    #[serde(default)]
    pub ini: BTreeMap<String, String>,
    #[serde(default)]
    pub advice: Vec<String>,
    #[serde(default)]
    pub created: f64,
}

pub fn catalog(hw: &HwInfo, g: &GameInfo) -> Vec<TweakDef> {
    let gpu = hw.dgpu();
    let nvidia = gpu.is_some_and(|g| g.vendor == "nvidia");
    let egl = g.launcher == "egl";
    let env_why = (!egl).then(|| "Solo con el Epic Games Launcher nativo (Heroic no pasa variables al juego desde aquí)".to_string());
    let mut v = vec![];
    let mut add = |id, name, group, root, available: bool, why: &str, desc: String, param: Option<Param>| {
        v.push(TweakDef { id, name, desc, group, root, available, why_not: (!available).then(|| why.to_string()), param });
    };

    add("fan_max", "Ventilador al máximo", "Temperatura", true, hw.thermal.fan_control.is_some(),
        "No hay control de ventilador compatible (de momento, portátiles ASUS)",
        "Pone el ventilador a toda velocidad mientras juegas. Si la CPU se calienta, se frena: este es el ajuste que más se nota en portátiles.".into(), None);

    let tcc_ok = hw.thermal.tcc_offset.is_some() && hw.tcc_min_safe().is_some_and(|m| m < hw.thermal.tcc_offset.unwrap_or(0));
    let tcc_param = hw.thermal.tcc_offset.map(|cur| Param {
        min: hw.tcc_min_safe().unwrap_or(cur),
        max: cur,
        unit: "°C".into(),
        label: "Desfase TCC (la CPU se frena a TjMax menos este valor)".into(),
    });
    add("tcc_offset", "Límite térmico de la CPU", "Temperatura", true, tcc_ok,
        "El fabricante no fija un desfase TCC o ya está en el mínimo seguro",
        format!(
            "Muchos portátiles frenan la CPU antes de tiempo con un desfase TCC. TjMax {} °C, apagado de emergencia a {} °C: Redline nunca deja el límite a menos de 8 °C de ese apagado.",
            hw.thermal.tjmax_c,
            hw.thermal.critical_c.map(|c| c.to_string()).unwrap_or("?".into())
        ),
        tcc_param);

    add("cpu_governor", "CPU en modo performance", "CPU", true, hw.cpu.governors.iter().any(|g| g == "performance"),
        "El driver de CPU no ofrece el gobernador performance",
        format!("Gobernador performance en los {} hilos: la CPU no pierde tiempo subiendo de frecuencia.", hw.cpu.threads), None);

    add("scx_lavd", "Planificador LAVD (modo gaming)", "CPU", true, hw.system.sched_ext && hw.system.scx_running.is_none(),
        "Hace falta un kernel con sched_ext y scxctl (CachyOS lo trae), y que no haya otro planificador activo",
        "Cambia el planificador de procesos del kernel por LAVD, pensado para juegos: prioriza las tareas sensibles a la latencia.".into(), None);

    add("game_priority", "Prioridad para el juego", "CPU", true, hw.system.ananicy,
        "Necesita ananicy-cpp en marcha",
        "Regla temporal de ananicy-cpp: el cliente del juego recibe prioridad de juego (nice -5).".into(), None);

    add("power_profile", "Perfil de energía: rendimiento", "CPU", false, hw.system.power_profiles.iter().any(|p| p == "performance"),
        "No hay power-profiles-daemon o no ofrece el perfil de rendimiento",
        format!("power-profiles-daemon en «performance» (ahora: {}).", hw.system.power_profile.clone().unwrap_or("?".into())), None);

    add("gpu_awake", "GPU dedicada siempre despierta", "GPU", true, gpu.is_some_and(|g| g.discrete && g.runtime_pm.is_some()),
        "No hay GPU dedicada con gestión de energía en tiempo de ejecución",
        format!("Desactiva la suspensión automática de la {} durante la partida.", gpu.map(|g| g.name.as_str()).unwrap_or("GPU")), None);

    let amd_dpm = hw.gpus.iter().any(|g| g.vendor == "amd" && std::path::Path::new(&format!("/sys/bus/pci/devices/{}/power_dpm_force_performance_level", g.pci)).exists());
    add("amd_gpu_high", "GPU AMD a frecuencia alta", "GPU", true, amd_dpm,
        "Solo para GPUs AMD con amdgpu",
        "Fija power_dpm_force_performance_level=high para que la GPU no baje de reloj en mitad del combate.".into(), None);

    add("shader_cache", "Caché de shaders de 10 GB", "GPU", false, egl,
        env_why.as_deref().unwrap_or(""),
        "Amplía la caché de shaders del driver y desactiva su limpieza: menos tirones por compilar shaders otra vez.".into(), None);

    add("nvapi_reflex", "NVIDIA Reflex", "GPU", false, egl && nvidia,
        if nvidia { env_why.as_deref().unwrap_or("") } else { "Solo con GPU NVIDIA" },
        "Activa NVAPI en Proton para que Fortnite pueda usar Reflex: menos retraso entre el ratón y la pantalla.".into(), None);

    add("ntsync", "ntsync", "Sistema", false, egl && hw.system.ntsync,
        if hw.system.ntsync { env_why.as_deref().unwrap_or("") } else { "El kernel no tiene /dev/ntsync" },
        "Sincronización de Wine en el kernel: menos trabajo de CPU en los hilos del juego.".into(), None);

    let wifi_on = hw.system.wifi.iter().any(|(_, ps)| ps == "on");
    add("wifi_ps_off", "WiFi sin ahorro de energía", "Red", true, wifi_on,
        "No hay WiFi o ya tiene el ahorro de energía desactivado",
        "El ahorro de energía del WiFi provoca picos de ping de 100 ms o más.".into(), None);

    add("game_settings", "Ajustes del juego", "Juego", false, g.ini.is_some(),
        "No se encuentra GameUserSettings.ini (abre Fortnite una vez)",
        "Cambia la configuración gráfica de Fortnite según el plan. Se guarda una copia exacta del archivo y se restaura al terminar.".into(), None);
    v
}

fn b(x: bool) -> String {
    if x { "True".into() } else { "False".into() }
}

/// Normalises an INI value for a key, or None when it is out of range / not allowed.
pub fn ini_value(key: &str, raw: &str) -> Option<String> {
    if READ_ONLY.contains(&key) || !INI_KEYS.contains(&key) {
        return None;
    }
    let raw = raw.trim();
    let num = raw.parse::<f64>().ok();
    let truthy = match raw.to_ascii_lowercase().as_str() {
        "true" | "1" | "on" | "yes" => Some(true),
        "false" | "0" | "off" | "no" => Some(false),
        _ => None,
    };
    match key {
        "FrameRateLimit" => {
            let n = num?;
            (n == 0.0 || (30.0..=360.0).contains(&n)).then(|| format!("{:.6}", n.round()))
        }
        "LatencyTweak2" => num.filter(|n| (0.0..=2.0).contains(n)).map(|n| (n as i64).to_string()),
        "sg.ResolutionQuality" => num.filter(|n| (25.0..=100.0).contains(n)).map(|n| (n as i64).to_string()),
        k if k.starts_with("sg.") => num.filter(|n| (0.0..=4.0).contains(n)).map(|n| (n as i64).to_string()),
        _ => truthy.map(b),
    }
}

/// Keeps only known, available tweaks with values inside their limits, and allowed INI keys
/// that exist in the user's file. Whatever the AI answers goes through here.
pub fn sanitize(mut p: Plan, hw: &HwInfo, g: &GameInfo) -> Plan {
    let cat = catalog(hw, g);
    let mut seen = std::collections::HashSet::new();
    p.tweaks.retain(|c| seen.insert(c.id.clone()));
    p.tweaks.retain_mut(|c| {
        let Some(def) = cat.iter().find(|d| d.id == c.id) else { return false };
        if !def.available {
            c.enabled = false;
        }
        if let Some(pr) = &def.param {
            c.value = Some(c.value.unwrap_or(pr.min).clamp(pr.min, pr.max));
        } else {
            c.value = None;
        }
        c.reason = c.reason.chars().take(400).collect();
        true
    });
    // tweaks the plan did not mention stay off
    for d in &cat {
        if !p.tweaks.iter().any(|c| c.id == d.id) {
            p.tweaks.push(Choice { id: d.id.into(), enabled: false, value: d.param.as_ref().map(|x| x.max), reason: String::new() });
        }
    }
    let order: Vec<&str> = cat.iter().map(|d| d.id).collect();
    p.tweaks.sort_by_key(|c| order.iter().position(|o| *o == c.id).unwrap_or(99));
    p.ini = p
        .ini
        .into_iter()
        .filter(|(k, _)| g.settings.contains_key(k))
        .filter_map(|(k, v)| ini_value(&k, &v).map(|v| (k, v)))
        .collect();
    p.summary = p.summary.chars().take(1200).collect();
    p.advice = p.advice.into_iter().take(6).map(|a| a.chars().take(300).collect()).collect();
    p
}

/// The plan Redline proposes without AI: what was measured to work on real matches.
pub fn base_plan(hw: &HwInfo, g: &GameInfo) -> Plan {
    let cat = catalog(hw, g);
    let throttles = hw.thermal.throttle_events.unwrap_or(0) > 0;
    let mut tweaks = vec![];
    for d in &cat {
        let (enabled, reason) = match d.id {
            "tcc_offset" => (hw.system.laptop && throttles, if throttles { "La CPU ya se ha frenado por temperatura en esta sesión." } else { "Sin frenazos térmicos registrados: no hace falta." }),
            "fan_max" => (true, "En portátiles el calor es lo primero que limita."),
            _ => (true, ""),
        };
        tweaks.push(Choice { id: d.id.into(), enabled: enabled && d.available, value: d.param.as_ref().map(|p| p.min), reason: reason.into() });
    }
    let hz = hw.max_hz();
    let mut ini = BTreeMap::new();
    if hz >= 59.0 {
        ini.insert("FrameRateLimit".into(), format!("{}", hz.round()));
    }
    for (k, v) in [
        ("bShowGrass", "False"),
        ("bShowFPS", "True"),
        ("bUseVSync", "False"),
        ("bMotionBlur", "False"),
        ("bDisableMouseAcceleration", "True"),
        ("sg.ShadowQuality", "0"),
        ("sg.FoliageQuality", "0"),
        ("sg.EffectsQuality", "0"),
        ("sg.ViewDistanceQuality", "0"),
        ("sg.LandscapeQuality", "0"),
        ("sg.ShadingQuality", "0"),
        ("sg.PostProcessQuality", "0"),
    ] {
        ini.insert(k.into(), v.into());
    }
    if hw.dgpu().is_some_and(|g| g.vendor == "nvidia") {
        ini.insert("LatencyTweak2".into(), "1".into());
    }
    sanitize(
        Plan {
            source: "base".into(),
            summary: "Plan base de Redline: refrigeración primero, CPU sin frenos y el juego con lo mínimo que gasta CPU. El límite de FPS se iguala a los Hz de tu monitor, así no se gasta calor en fotogramas que no ves.".into(),
            tweaks,
            ini,
            advice: vec![],
            created: crate::util::now(),
            model: None,
        },
        hw,
        g,
    )
}
