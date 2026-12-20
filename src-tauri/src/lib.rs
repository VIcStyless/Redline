mod ai;
mod config;
mod engine;
mod fpslog;
mod game;
mod hw;
mod telemetry;
mod tweaks;
mod util;

use engine::{Helper, Report, Session};
use parking_lot::Mutex;
use serde::Serialize;
use serde_json::json;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{AppHandle, Emitter, Manager, State};

#[derive(Default)]
pub struct Inner {
    session: Option<Session>,
    helper: Option<Helper>,
}

pub struct App {
    inner: Mutex<Inner>,
    cfg: Mutex<config::Config>,
    samples: Mutex<Vec<telemetry::Sample>>,
    busy: AtomicBool,
    quitting: AtomicBool,
}

type St<'a> = State<'a, Arc<App>>;

#[derive(Serialize)]
struct Snapshot {
    hw: hw::HwInfo,
    game: game::GameInfo,
    catalog: Vec<tweaks::TweakDef>,
    plan: tweaks::Plan,
    session: Option<serde_json::Value>,
    leftover: bool,
    has_key: bool,
    model: String,
    reduce_motion: bool,
    version: String,
}

fn session_json(s: &Session) -> serde_json::Value {
    json!({
        "started": s.started,
        "plan_source": s.plan.source,
        "applied": s.applied,
        "game_seen": s.game_seen,
        "target_fps": s.target_fps,
    })
}

#[tauri::command]
fn snapshot(app: AppHandle, st: St) -> Snapshot {
    let hw = hw::scan();
    let g = game::detect();
    let cfg = st.cfg.lock().clone();
    let plan = cfg.plan.clone().map(|p| tweaks::sanitize(p, &hw, &g)).unwrap_or_else(|| tweaks::base_plan(&hw, &g));
    let inner = st.inner.lock();
    Snapshot {
        catalog: tweaks::catalog(&hw, &g),
        session: inner.session.as_ref().map(session_json),
        leftover: inner.session.is_none() && engine::leftover().is_some(),
        hw,
        game: g,
        plan,
        has_key: !cfg.groq_key.is_empty(),
        model: cfg.model.clone(),
        reduce_motion: cfg.reduce_motion,
        version: app.package_info().version.to_string(),
    }
}

#[tauri::command]
fn save_plan(st: St, plan: tweaks::Plan) -> tweaks::Plan {
    let plan = tweaks::sanitize(plan, &hw::scan(), &game::detect());
    let mut c = st.cfg.lock();
    c.plan = Some(plan.clone());
    let _ = config::save(&c);
    plan
}

#[tauri::command]
fn reset_plan(st: St) -> tweaks::Plan {
    let plan = tweaks::base_plan(&hw::scan(), &game::detect());
    let mut c = st.cfg.lock();
    c.plan = Some(plan.clone());
    let _ = config::save(&c);
    plan
}

#[tauri::command]
fn set_config(st: St, key: Option<String>, model: Option<String>, reduce_motion: Option<bool>) -> Result<(), String> {
    let mut c = st.cfg.lock();
    if let Some(k) = key {
        c.groq_key = k.trim().to_string();
    }
    if let Some(m) = model {
        c.model = m;
    }
    if let Some(r) = reduce_motion {
        c.reduce_motion = r;
    }
    config::save(&c)
}

#[tauri::command]
async fn list_models(st: St<'_>) -> Result<Vec<String>, String> {
    let key = st.cfg.lock().groq_key.clone();
    if key.is_empty() {
        return Err("Primero pega tu clave de Groq".into());
    }
    ai::models(&key).await
}

fn history_list() -> Vec<Report> {
    let mut v: Vec<Report> = util::glob_dirs(&util::state_dir().join("history").to_string_lossy(), "")
        .into_iter()
        .filter_map(|p| serde_json::from_str(&util::read(p)?).ok())
        .collect();
    v.sort_by(|a, b| b.started.partial_cmp(&a.started).unwrap());
    v
}

#[tauri::command]
fn history() -> Vec<Report> {
    history_list()
}

/// Matches found in every Fortnite log on disk, Redline or not (the "before" baseline).
#[tauri::command]
async fn past_matches() -> Vec<fpslog::MatchReport> {
    tauri::async_runtime::spawn_blocking(|| {
        let g = game::detect();
        let target = { let h = hw::scan().max_hz(); if h >= 59.0 { h.round() } else { 60.0 } };
        g.log.as_ref().and_then(|l| l.parent()).map(|d| fpslog::analyze_all(d, target)).unwrap_or_default()
    })
    .await
    .unwrap_or_default()
}

#[tauri::command]
async fn ai_plan(st: St<'_>) -> Result<tweaks::Plan, String> {
    let (key, model, current) = {
        let c = st.cfg.lock();
        (c.groq_key.clone(), c.model.clone(), c.plan.clone())
    };
    if key.is_empty() {
        return Err("Pega tu clave de Groq en Ajustes para usar la IA".into());
    }
    let (hw, g, ctx) = tauri::async_runtime::spawn_blocking(move || {
        let hw = hw::scan();
        let g = game::detect();
        let target = if hw.max_hz() >= 59.0 { hw.max_hz().round() } else { 60.0 };
        let past = g.log.as_ref().and_then(|l| l.parent()).map(|d| fpslog::analyze_all(d, target)).unwrap_or_default();
        let past: Vec<_> = past.into_iter().filter(|m| m.battle_royale).collect();
        let last = history_list().into_iter().next();
        let ctx = ai::context(&hw, &g, last.as_ref(), &past, current.as_ref());
        (hw, g, ctx)
    })
    .await
    .map_err(|e| e.to_string())?;
    let plan = ai::analyze(&key, &model, ctx, &hw, &g).await?;
    let mut c = st.cfg.lock();
    c.plan = Some(plan.clone());
    let _ = config::save(&c);
    Ok(plan)
}

fn step_emitter(app: &AppHandle) -> impl Fn(&str, &str, &str, &str) + use<> {
    let app = app.clone();
    move |id: &str, label: &str, status: &str, detail: &str| {
        let _ = app.emit("step", json!({"id": id, "label": label, "status": status, "detail": detail}));
    }
}

#[tauri::command]
fn play(app: AppHandle, st: St) -> Result<(), String> {
    if st.busy.swap(true, Ordering::SeqCst) {
        return Err("Ya hay una operación en marcha".into());
    }
    if st.inner.lock().session.is_some() {
        st.busy.store(false, Ordering::SeqCst);
        return Err("El modo ya está activo".into());
    }
    let state = st.inner().clone();
    let plan = {
        let c = st.cfg.lock();
        c.plan.clone().unwrap_or_else(|| tweaks::base_plan(&hw::scan(), &game::detect()))
    };
    std::thread::spawn(move || {
        let step = step_emitter(&app);
        match engine::activate(plan, &step) {
            Ok((s, h)) => {
                let _ = app.emit("session", Some(session_json(&s)));
                let mut i = state.inner.lock();
                i.session = Some(s);
                i.helper = h;
            }
            Err(e) => {
                let _ = app.emit("failed", e);
                let _ = app.emit("session", None::<serde_json::Value>);
            }
        }
        state.busy.store(false, Ordering::SeqCst);
    });
    Ok(())
}

fn do_stop(app: &AppHandle, state: &Arc<App>, close: bool) -> Result<Report, String> {
    let (s, h) = {
        let mut i = state.inner.lock();
        match i.session.take() {
            Some(s) => (s, i.helper.take()),
            None => match engine::leftover() {
                Some(s) => (s, None),
                None => return Err("El modo no está activo".into()),
            },
        }
    };
    let step = step_emitter(app);
    let samples = state.samples.lock().clone();
    match engine::deactivate(s, h, close, &samples, &step) {
        Ok(r) => {
            state.samples.lock().clear();
            let _ = app.emit("session", None::<serde_json::Value>);
            let _ = app.emit("report", &r);
            Ok(r)
        }
        Err((s, h, e)) => {
            let mut i = state.inner.lock();
            i.session = Some(s);
            i.helper = h;
            Err(e)
        }
    }
}

/// Closes Fortnite (if open) and turns the mode off.
#[tauri::command]
fn stop(app: AppHandle, st: St, close_game: bool) -> Result<(), String> {
    if st.busy.swap(true, Ordering::SeqCst) {
        return Err("Ya hay una operación en marcha".into());
    }
    let state = st.inner().clone();
    std::thread::spawn(move || {
        if let Err(e) = do_stop(&app, &state, close_game) {
            let _ = app.emit("failed", e);
        }
        state.busy.store(false, Ordering::SeqCst);
    });
    Ok(())
}

#[tauri::command]
fn quit(app: AppHandle, st: St) {
    st.quitting.store(true, Ordering::SeqCst);
    app.exit(0);
}

fn telemetry_loop(app: AppHandle, state: Arc<App>) {
    std::thread::spawn(move || {
        let mut sampler = telemetry::Sampler::new();
        let mut gone = 0u32;
        loop {
            std::thread::sleep(std::time::Duration::from_secs(1));
            let running = game::game_running();
            let s = sampler.sample(running);
            let _ = app.emit("telemetry", &s);
            let active = {
                let mut i = state.inner.lock();
                if let Some(sess) = i.session.as_mut() {
                    if running && !sess.game_seen {
                        sess.game_seen = true;
                        sess.save();
                        let _ = app.emit("session", Some(session_json(sess)));
                    }
                    Some(sess.game_seen)
                } else {
                    None
                }
            };
            if let Some(seen) = active {
                let mut v = state.samples.lock();
                v.push(s);
                if v.len() > 6 * 3600 {
                    v.drain(..3600);
                }
                drop(v);
                // The game was closed from inside: turn the mode off by itself.
                if seen && !running {
                    gone += 1;
                    if gone >= 4 && !state.busy.swap(true, Ordering::SeqCst) {
                        gone = 0;
                        let (a, st2) = (app.clone(), state.clone());
                        std::thread::spawn(move || {
                            let _ = a.emit("auto-stop", ());
                            if let Err(e) = do_stop(&a, &st2, false) {
                                let _ = a.emit("failed", e);
                            }
                            st2.busy.store(false, Ordering::SeqCst);
                        });
                    }
                } else {
                    gone = 0;
                }
            }
        }
    });
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let state = Arc::new(App {
        inner: Mutex::new(Inner::default()),
        cfg: Mutex::new(config::load()),
        samples: Mutex::new(vec![]),
        busy: AtomicBool::new(false),
        quitting: AtomicBool::new(false),
    });
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.unminimize();
                let _ = w.set_focus();
            }
        }))
        .plugin(tauri_plugin_opener::init())
        .manage(state.clone())
        .setup(move |app| {
            telemetry_loop(app.handle().clone(), state.clone());
            Ok(())
        })
        .on_window_event(|w, ev| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = ev {
                let st = w.state::<Arc<App>>();
                if !st.quitting.load(Ordering::SeqCst) && (st.inner.lock().session.is_some() || st.busy.load(Ordering::SeqCst)) {
                    api.prevent_close();
                    let _ = w.emit("close-blocked", ());
                }
            }
        })
        .invoke_handler(tauri::generate_handler![snapshot, save_plan, reset_plan, set_config, list_models, history, past_matches, ai_plan, play, stop, quit])
        .run(tauri::generate_context!())
        .expect("error while running Redline");
}
