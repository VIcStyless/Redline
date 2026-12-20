import "./styles.css";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { api, on, type Report, type Sample, type SessionInfo, type StepEvent } from "./api";
import { pub, pushStep, setPhase, store } from "./store";
import { h, icon, rise, setReducedMotion, toast } from "./ui";
import { homeView } from "./views/home";
import { planView } from "./views/plan";
import { rigView } from "./views/rig";
import { lapsView } from "./views/laps";
import { settingsView } from "./views/settings";
import { reportModal, closeBlockedModal } from "./views/modals";

export interface View {
  mount(root: HTMLElement): void;
  unmount?(): void;
}

const ROUTES = [
  { id: "home", label: "Pista", icon: "track", view: homeView },
  { id: "plan", label: "Plan", icon: "plan", view: planView },
  { id: "rig", label: "Equipo", icon: "chip", view: rigView },
  { id: "laps", label: "Partidas", icon: "laps", view: lapsView },
  { id: "settings", label: "Ajustes", icon: "gear", view: settingsView },
] as const;
type RouteId = (typeof ROUTES)[number]["id"];

const win = getCurrentWindow();
let current: { id: RouteId; view: View } | null = null;
const stage = h("main", { class: "stage" });
const navButtons = new Map<RouteId, HTMLElement>();

export function go(id: RouteId) {
  if (current?.id === id) return;
  const route = ROUTES.find((r) => r.id === id)!;
  current?.view.unmount?.();
  const page = h("section", { class: `page page-${id}` });
  const old = stage.firstElementChild as HTMLElement | null;
  if (old) {
    old.classList.add("leaving");
    setTimeout(() => old.remove(), 260);
  }
  stage.append(page);
  route.view.mount(page);
  rise(page);
  current = { id, view: route.view };
  navButtons.forEach((b, k) => b.classList.toggle("on", k === id));
  const ind = document.querySelector<HTMLElement>(".nav-ind");
  const btn = navButtons.get(id);
  if (ind && btn) ind.style.transform = `translateY(${btn.offsetTop}px)`;
}

function titlebar() {
  return h(
    "header",
    { class: "titlebar", "data-tauri-drag-region": true },
    h(
      "div",
      { class: "brand", "data-tauri-drag-region": true },
      h("span", { class: "brand-mark" }),
      h("span", { class: "brand-word", "data-tauri-drag-region": true }, "REDLINE"),
      h("span", { class: "brand-ver num", "data-tauri-drag-region": true }, ""),
    ),
    h("div", { class: "tb-status", "data-tauri-drag-region": true }, h("i", { class: "led" }), h("span", { class: "tb-status-text" }, "")),
    h(
      "div",
      { class: "tb-buttons" },
      h("button", { class: "tb-btn", title: "Minimizar", onclick: () => win.minimize() }, icon("min", 16)),
      h("button", { class: "tb-btn close", title: "Cerrar", onclick: () => win.close() }, icon("close", 16)),
    ),
  );
}

function rail() {
  const nav = h("nav", { class: "rail" }, h("span", { class: "nav-ind" }));
  ROUTES.forEach((r, i) => {
    const b = h(
      "button",
      { class: "nav-btn", onclick: () => go(r.id) },
      h("span", { class: "nav-idx num" }, String(i + 1).padStart(2, "0")),
      icon(r.icon as never, 17),
      h("span", { class: "nav-label" }, r.label),
    );
    navButtons.set(r.id, b);
    nav.append(b);
  });
  nav.append(
    h(
      "div",
      { class: "rail-foot" },
      h("div", { class: "rf-row" }, h("span", null, "CPU"), h("b", { class: "num", id: "rf-cpu" }, "–"), h("small", null, "°C")),
      h("div", { class: "rf-row" }, h("span", null, "GPU"), h("b", { class: "num", id: "rf-gpu" }, "–"), h("small", { id: "rf-gpu-u" }, "°C")),
    ),
  );
  return nav;
}

function updateStatus() {
  const t = document.querySelector(".tb-status-text");
  const g = store.snap?.game;
  const text =
    store.phase === "starting" ? "Activando modo" :
    store.phase === "stopping" ? "Restaurando" :
    store.phase === "active" ? (g?.running || store.live?.game ? "Modo activo · en partida" : "Modo activo · esperando a Fortnite") :
    store.snap?.leftover ? "Sesión anterior sin cerrar" : "Sistema en estado normal";
  if (t) t.textContent = text;
}

function updateRail(s: Sample) {
  const c = document.getElementById("rf-cpu");
  const g = document.getElementById("rf-gpu");
  const gu = document.getElementById("rf-gpu-u");
  if (c) c.textContent = s.cpu_temp !== null ? String(Math.round(s.cpu_temp)) : "–";
  if (g && gu) {
    if (s.gpu_asleep) {
      g.textContent = "zz";
      gu.textContent = "reposo";
    } else {
      g.textContent = s.gpu_temp !== null ? String(Math.round(s.gpu_temp)) : "–";
      gu.textContent = "°C";
    }
  }
}

export async function refresh() {
  try {
    store.snap = await api.snapshot();
    setReducedMotion(store.snap.reduce_motion);
    const v = document.querySelector(".brand-ver");
    if (v) v.textContent = `v${store.snap.version}`;
    if (store.snap.session && store.phase === "idle") setPhase("active");
    pub("snap");
    updateStatus();
  } catch (e) {
    toast(String(e), "err");
  }
}

export async function loadHistory() {
  store.history = await api.history().catch(() => []);
  pub("history");
}

async function boot() {
  const app = document.getElementById("app")!;
  app.append(titlebar(), h("div", { class: "body" }, rail(), stage));
  setPhase("idle");
  await refresh();
  go("home");
  requestAnimationFrame(() => document.body.classList.add("ready"));
  loadHistory();
  api.pastMatches().then((m) => {
    store.past = m;
    pub("past");
  });

  on<Sample>("telemetry", (s) => {
    store.live = s;
    store.liveLog.push(s);
    if (store.liveLog.length > 300) store.liveLog.shift();
    updateRail(s);
    pub("live");
    updateStatus();
  });
  on<StepEvent>("step", (e) => pushStep(e));
  on<SessionInfo | null>("session", async (s) => {
    if (s) {
      if (store.phase !== "active") setPhase("active");
    } else if (store.phase !== "stopping") {
      setPhase("idle");
    }
    await refresh();
  });
  on<string>("failed", (e) => {
    toast(e, "err");
    setPhase(store.snap?.session ? "active" : "idle");
    refresh();
  });
  on<Report>("report", async (r) => {
    store.lastReport = r;
    setPhase("idle");
    await refresh();
    await loadHistory();
    reportModal(r);
  });
  on("auto-stop", () => {
    setPhase("stopping");
    store.steps = [];
    pub("steps");
    toast("Fortnite se ha cerrado: restaurando el sistema", "info");
  });
  on("close-blocked", () => closeBlockedModal());
}

boot();
