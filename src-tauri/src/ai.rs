//! Groq: the model reads a description of the machine (no names, no paths) and the measured
//! results of past matches, and picks tweaks from Redline's catalogue. It cannot invent
//! commands: its answer is only a selection, and `tweaks::sanitize` clamps every value.

use crate::engine::Report;
use crate::fpslog::MatchReport;
use crate::game::GameInfo;
use crate::hw::HwInfo;
use crate::tweaks::{self, Choice, Plan};
use serde::Deserialize;
use serde_json::json;
use std::collections::BTreeMap;
use std::time::Duration;

fn base() -> String {
    // REDLINE_GROQ_BASE lets tests point at a local mock server.
    std::env::var("REDLINE_GROQ_BASE").unwrap_or_else(|_| "https://api.groq.com/openai/v1".into())
}

#[allow(deprecated)]
fn client() -> Result<reqwest::Client, String> {
    let _ = rustls::crypto::ring::default_provider().install_default();
    reqwest::Client::builder()
        .timeout(Duration::from_secs(90))
        .user_agent("Redline/0.1")
        .build()
        .map_err(|e| e.to_string())
}

fn http_err(status: reqwest::StatusCode, body: &str) -> String {
    let msg = serde_json::from_str::<serde_json::Value>(body).ok().and_then(|j| j["error"]["message"].as_str().map(String::from)).unwrap_or_default();
    match status.as_u16() {
        401 => "La clave de Groq no es válida".into(),
        404 => format!("Ese modelo no existe en Groq ({msg})"),
        429 => "Groq dice que has llegado al límite de uso: espera un minuto".into(),
        _ => format!("Groq respondió {status}: {msg}"),
    }
}

pub async fn models(key: &str) -> Result<Vec<String>, String> {
    let r = client()?.get(format!("{}/models", base())).bearer_auth(key).send().await.map_err(|e| format!("Sin conexión con Groq: {e}"))?;
    let st = r.status();
    let body = r.text().await.unwrap_or_default();
    if !st.is_success() {
        return Err(http_err(st, &body));
    }
    let j: serde_json::Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    let mut v: Vec<String> = j["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|m| m["active"].as_bool().unwrap_or(true))
        .filter_map(|m| m["id"].as_str().map(String::from))
        .filter(|id| !id.contains("whisper") && !id.contains("tts") && !id.contains("guard") && !id.contains("orpheus"))
        .collect();
    v.sort();
    Ok(v)
}

const SYSTEM: &str = r#"Eres el motor de ajuste de Redline, una app de Linux que prepara el PC para jugar a Fortnite y deja todo como estaba al terminar.

Recibes en JSON: el hardware, la telemetría y los FPS medidos en partidas reales (sacados del log del juego), y el catálogo de ajustes que Redline sabe aplicar y deshacer. Elige del catálogo lo que de verdad ayude a ESTE equipo.

Reglas:
- Solo puedes usar los "id" del catálogo con "available": true. Los valores numéricos deben estar dentro de [min, max] del ajuste.
- Para ajustes del juego ("ini") usa solo claves que aparezcan en "game.settings". Valores: booleanos True/False, sg.* de 0 a 3 (0 = bajo), sg.ResolutionQuality de 25 a 100, FrameRateLimit 0 o de 30 a 360, LatencyTweak2 0/1/2.
- Razona con los datos: si la GPU está por debajo del 90 % y un núcleo de CPU al 100 %, el límite es la CPU y bajar gráficos de GPU no sube los FPS. Si hay throttling térmico, la refrigeración va primero. Igualar FrameRateLimit a los Hz del monitor ahorra calor en portátiles.
- Para el desfase TCC, un valor más bajo deja calentar más la CPU. Solo bájalo si hubo throttling, y nunca por debajo del min del catálogo.
- Sé honesto: si el objetivo de FPS no es alcanzable con este hardware, dilo en el resumen con números y explica qué lo limita.
- "advice" son consejos que Redline no puede aplicar (limpieza, pasta térmica, ajustes dentro del juego…). Máximo 4, concretos.
- Escribe en español, frases cortas y directas, como un técnico que habla con un amigo. Sin emojis, sin exclamaciones, sin frases de marketing.

Responde SOLO con un objeto JSON con esta forma:
{"summary": "3-5 frases", "tweaks": [{"id": "...", "enabled": true, "value": null, "reason": "una frase"}], "ini": {"clave": "valor"}, "advice": ["..."]}"#;

fn match_brief(m: &MatchReport) -> serde_json::Value {
    json!({
        "map": m.map, "battle_royale": m.battle_royale, "minutes": (m.duration / 60.0 * 10.0).round() / 10.0,
        "fps_avg": m.avg.round(), "fps_low1": m.low1.round(), "fps_median": m.median.round(), "fps_max": m.max.round(),
        "pct_below_target": m.below_target.round(), "hitches_per_min": (m.hitches_per_min * 10.0).round() / 10.0,
        "worst_hitch_ms": m.worst_hitch_ms.round(),
        "phases": m.phases.iter().map(|p| json!({"phase": p.name, "avg": p.avg.round(), "low1": p.low1.round()})).collect::<Vec<_>>()
    })
}

pub fn context(hw: &HwInfo, g: &GameInfo, last: Option<&Report>, past: &[MatchReport], current: Option<&Plan>) -> serde_json::Value {
    let cat = tweaks::catalog(hw, g);
    json!({
        "hardware": {
            "cpu": { "model": hw.cpu.model, "cores": hw.cpu.cores, "threads": hw.cpu.threads, "max_mhz": hw.cpu.max_mhz, "driver": hw.cpu.driver },
            "gpus": hw.gpus.iter().map(|g| json!({"vendor": g.vendor, "name": g.name, "discrete": g.discrete, "driver": g.driver})).collect::<Vec<_>>(),
            "ram_mb": hw.system.ram_mb,
            "laptop": hw.system.laptop,
            "on_ac": hw.system.on_ac,
            "displays": hw.displays.iter().map(|d| json!({"res": format!("{}x{}", d.width, d.height), "hz": d.hz, "max_hz": d.max_hz})).collect::<Vec<_>>(),
            "thermal": hw.thermal,
            "kernel": hw.system.kernel, "distro": hw.system.distro,
            "cpu_mitigations": hw.system.mitigations.iter().map(|(k, v)| format!("{k}: {v}")).collect::<Vec<_>>(),
        },
        "game": { "launcher": g.launcher, "render_mode": g.render_mode, "settings": g.settings },
        "catalog": cat.iter().map(|d| json!({
            "id": d.id, "name": d.name, "available": d.available, "desc": d.desc,
            "min": d.param.as_ref().map(|p| p.min), "max": d.param.as_ref().map(|p| p.max)
        })).collect::<Vec<_>>(),
        "last_session_with_redline": last.map(|r| json!({
            "plan": r.plan_source,
            "applied": r.applied.iter().filter(|a| a.ok).map(|a| a.id.clone()).collect::<Vec<_>>(),
            "telemetry": r.telemetry,
            "matches": r.matches.iter().map(match_brief).collect::<Vec<_>>(),
        })),
        "recent_matches_any": past.iter().rev().take(4).map(match_brief).collect::<Vec<_>>(),
        "current_plan": current.map(|p| json!({
            "tweaks": p.tweaks.iter().filter(|c| c.enabled).map(|c| json!({"id": c.id, "value": c.value})).collect::<Vec<_>>(),
            "ini": p.ini
        })),
        "target_fps": if hw.max_hz() >= 59.0 { hw.max_hz().round() } else { 60.0 },
    })
}

#[derive(Deserialize, Default)]
struct AiOut {
    #[serde(default)]
    summary: String,
    #[serde(default)]
    tweaks: Vec<AiTweak>,
    #[serde(default)]
    ini: BTreeMap<String, serde_json::Value>,
    #[serde(default)]
    advice: Vec<String>,
}

#[derive(Deserialize, Default)]
struct AiTweak {
    id: String,
    #[serde(default = "yes")]
    enabled: bool,
    #[serde(default)]
    value: Option<serde_json::Value>,
    #[serde(default)]
    reason: String,
}
fn yes() -> bool {
    true
}

pub fn parse_plan(content: &str, model: &str, hw: &HwInfo, g: &GameInfo) -> Result<Plan, String> {
    // Some models wrap JSON in a code fence; take the outermost object.
    let start = content.find('{').ok_or("La IA no devolvió un plan")?;
    let end = content.rfind('}').ok_or("La IA no devolvió un plan")?;
    let out: AiOut = serde_json::from_str(&content[start..=end]).map_err(|e| format!("Respuesta de la IA ilegible: {e}"))?;
    let plan = Plan {
        source: "ai".into(),
        model: Some(model.into()),
        summary: out.summary,
        tweaks: out
            .tweaks
            .into_iter()
            .map(|t| Choice {
                id: t.id,
                enabled: t.enabled,
                value: t.value.and_then(|v| v.as_i64().or_else(|| v.as_f64().map(|f| f.round() as i64)).or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))),
                reason: t.reason,
            })
            .collect(),
        ini: out
            .ini
            .into_iter()
            .map(|(k, v)| {
                let s = match v {
                    serde_json::Value::String(s) => s,
                    serde_json::Value::Bool(b) => if b { "True".into() } else { "False".into() },
                    other => other.to_string(),
                };
                (k, s)
            })
            .collect(),
        advice: out.advice,
        created: crate::util::now(),
    };
    Ok(tweaks::sanitize(plan, hw, g))
}

pub async fn analyze(key: &str, model: &str, ctx: serde_json::Value, hw: &HwInfo, g: &GameInfo) -> Result<Plan, String> {
    let body = json!({
        "model": model,
        "temperature": 0.2,
        "response_format": {"type": "json_object"},
        "messages": [
            {"role": "system", "content": SYSTEM},
            {"role": "user", "content": format!("Datos del equipo en JSON:\n{}", serde_json::to_string(&ctx).unwrap_or_default())}
        ]
    });
    let r = client()?
        .post(format!("{}/chat/completions", base()))
        .bearer_auth(key)
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("Sin conexión con Groq: {e}"))?;
    let st = r.status();
    let text = r.text().await.unwrap_or_default();
    if !st.is_success() {
        return Err(http_err(st, &text));
    }
    let j: serde_json::Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    let content = j["choices"][0]["message"]["content"].as_str().ok_or("Groq no devolvió contenido")?;
    parse_plan(content, model, hw, g)
}
