// DOM helpers, number formatting and the few animation primitives the views share.

type Child = Node | string | number | null | undefined | false | Child[];
type Attrs = Record<string, unknown> & { class?: string; style?: string };

export function h<K extends keyof HTMLElementTagNameMap>(tag: K, attrs: Attrs | null = null, ...children: Child[]): HTMLElementTagNameMap[K] {
  const el = document.createElement(tag);
  if (attrs) {
    for (const [k, v] of Object.entries(attrs)) {
      if (v === undefined || v === null || v === false) continue;
      if (k.startsWith("on") && typeof v === "function") el.addEventListener(k.slice(2).toLowerCase(), v as EventListener);
      else if (k === "dataset" && typeof v === "object") Object.assign(el.dataset, v);
      else if (v === true) el.setAttribute(k, "");
      else el.setAttribute(k, String(v));
    }
  }
  append(el, children);
  return el;
}

export function append(el: Element, children: Child[]) {
  for (const c of children.flat(10 as 1)) {
    if (c === null || c === undefined || c === false) continue;
    el.append(c instanceof Node ? c : document.createTextNode(String(c)));
  }
}

const SVGNS = "http://www.w3.org/2000/svg";
export function s<K extends keyof SVGElementTagNameMap>(tag: K, attrs: Record<string, string | number> = {}, ...children: SVGElement[]): SVGElementTagNameMap[K] {
  const el = document.createElementNS(SVGNS, tag);
  for (const [k, v] of Object.entries(attrs)) el.setAttribute(k, String(v));
  for (const c of children) el.append(c);
  return el;
}

export const motion = { reduced: matchMedia("(prefers-reduced-motion: reduce)").matches };

export function setReducedMotion(v: boolean) {
  motion.reduced = v || matchMedia("(prefers-reduced-motion: reduce)").matches;
  document.documentElement.classList.toggle("calm", motion.reduced);
}

/** Animates a number inside `el` from its current value to `to`. */
export function countTo(el: HTMLElement, to: number, decimals = 0, ms = 900) {
  const from = Number(el.dataset.v ?? 0);
  el.dataset.v = String(to);
  if (motion.reduced || !isFinite(from)) {
    el.textContent = to.toFixed(decimals);
    return;
  }
  const t0 = performance.now();
  const tick = (now: number) => {
    const p = Math.min(1, (now - t0) / ms);
    const e = 1 - Math.pow(1 - p, 4);
    el.textContent = (from + (to - from) * e).toFixed(decimals);
    if (p < 1) requestAnimationFrame(tick);
  };
  requestAnimationFrame(tick);
}

/** Staggered entrance for the direct children marked .rise inside `root`. */
export function rise(root: ParentNode, gap = 40) {
  root.querySelectorAll<HTMLElement>(".rise").forEach((el, i) => {
    el.style.animationDelay = motion.reduced ? "0ms" : `${i * gap}ms`;
  });
}

export const MAP_NAMES: Record<string, string> = {};
export function mapName(map: string, br: boolean) {
  if (br || map.startsWith("Athena")) return "Battle Royale";
  if (map.startsWith("VKPlay")) return "Isla creativa";
  return map.replace(/_/g, " ");
}

const PHASES: Record<string, string> = {
  Setup: "Preparación",
  Warmup: "Espera",
  Aircraft: "Autobús",
  SafeZones: "Tormenta",
  EndGame: "Final",
};
export const phaseName = (p: string) => PHASES[p] ?? p;

export function fmtDate(t: number) {
  const d = new Date(t * 1000);
  return d.toLocaleDateString("es-ES", { day: "2-digit", month: "short" }) + " · " + d.toLocaleTimeString("es-ES", { hour: "2-digit", minute: "2-digit" });
}

export function fmtDur(sec: number) {
  const m = Math.floor(sec / 60);
  const s = Math.round(sec % 60);
  return m > 0 ? `${m} min ${s.toString().padStart(2, "0")} s` : `${s} s`;
}

export function toast(msg: string, kind: "err" | "ok" | "info" = "info") {
  let box = document.getElementById("toasts");
  if (!box) {
    box = h("div", { id: "toasts" });
    document.body.append(box);
  }
  const t = h("div", { class: `toast ${kind}` }, h("span", { class: "toast-bar" }), h("p", null, msg));
  box.append(t);
  setTimeout(() => t.classList.add("out"), kind === "err" ? 7000 : 4200);
  setTimeout(() => t.remove(), kind === "err" ? 7600 : 4800);
}

export function icon(name: keyof typeof ICONS, size = 18) {
  const el = s("svg", { viewBox: "0 0 24 24", width: size, height: size, fill: "none", stroke: "currentColor", "stroke-width": 1.8, "stroke-linecap": "round", "stroke-linejoin": "round", class: "ic" });
  el.innerHTML = ICONS[name];
  return el;
}

// Hand-drawn 24px strokes, kept deliberately plain.
const ICONS = {
  track: '<path d="M4 17c2-6 5-9 8-9s4 3 8 3"/><path d="M4 17h16"/>',
  plan: '<path d="M5 6h9M5 12h14M5 18h7"/><circle cx="17" cy="6" r="2"/><circle cx="15" cy="18" r="2"/>',
  chip: '<rect x="6" y="6" width="12" height="12" rx="1.5"/><path d="M9 2v4M15 2v4M9 18v4M15 18v4M2 9h4M2 15h4M18 9h4M18 15h4"/>',
  laps: '<path d="M4 19V9M10 19V5M16 19v-7M22 19H2"/>',
  gear: '<circle cx="12" cy="12" r="3"/><path d="M12 2v3M12 19v3M2 12h3M19 12h3M4.9 4.9 7 7M17 17l2.1 2.1M4.9 19.1 7 17M17 7l2.1-2.1"/>',
  min: '<path d="M6 12h12"/>',
  close: '<path d="M7 7l10 10M17 7 7 17"/>',
  check: '<path d="M5 12.5 10 17 19 7"/>',
  cross: '<path d="M7 7l10 10M17 7 7 17"/>',
  bolt: '<path d="M13 2 5 14h6l-1 8 8-12h-6z"/>',
  scan: '<path d="M4 8V5a1 1 0 0 1 1-1h3M16 4h3a1 1 0 0 1 1 1v3M20 16v3a1 1 0 0 1-1 1h-3M8 20H5a1 1 0 0 1-1-1v-3M4 12h16"/>',
  undo: '<path d="M9 14 4 9l5-5"/><path d="M4 9h11a5 5 0 0 1 0 10h-3"/>',
  eye: '<path d="M2 12s4-7 10-7 10 7 10 7-4 7-10 7S2 12 2 12z"/><circle cx="12" cy="12" r="3"/>',
  ext: '<path d="M14 4h6v6M20 4l-9 9M18 14v5a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V7a1 1 0 0 1 1-1h5"/>',
  flag: '<path d="M5 21V4M5 4h11l-2 4 2 4H5"/>',
};
