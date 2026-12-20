import { api, type Plan } from "../api";
import { go, refresh } from "../main";
import { store, sub } from "../store";
import { h, icon, rise, toast } from "../ui";

let offs: (() => void)[] = [];

const INI_LABELS: Record<string, string> = {
  FrameRateLimit: "Límite de FPS",
  bShowGrass: "Hierba",
  bShowFPS: "Contador de FPS",
  bUseVSync: "VSync",
  bMotionBlur: "Desenfoque de movimiento",
  bDisableMouseAcceleration: "Sin aceleración del ratón",
  LatencyTweak2: "NVIDIA Reflex",
  "sg.ResolutionQuality": "Resolución 3D (%)",
  "sg.ViewDistanceQuality": "Distancia de visión",
  "sg.ShadowQuality": "Sombras",
  "sg.GlobalIlluminationQuality": "Iluminación global",
  "sg.ReflectionQuality": "Reflejos",
  "sg.PostProcessQuality": "Posprocesado",
  "sg.TextureQuality": "Texturas",
  "sg.EffectsQuality": "Efectos",
  "sg.FoliageQuality": "Vegetación",
  "sg.ShadingQuality": "Sombreado",
  "sg.LandscapeQuality": "Terreno",
  "sg.AntiAliasingQuality": "Antialiasing",
};
const QUALITY = ["Bajo", "Medio", "Alto", "Épico", "Máximo"];

function iniOptions(key: string): [string, string][] {
  if (key === "FrameRateLimit") return ["30", "60", "75", "90", "120", "144", "165", "240", "360", "0"].map((v) => [`${v}.000000`, v === "0" ? "Sin límite" : `${v} FPS`]);
  if (key === "LatencyTweak2") return [["0", "Desactivado"], ["1", "Activado"], ["2", "Activado + boost"]];
  if (key === "sg.ResolutionQuality") return ["25", "33", "50", "66", "75", "85", "100"].map((v) => [v, `${v} %`]);
  if (key.startsWith("sg.")) return QUALITY.map((q, i) => [String(i), q]);
  if (key === "bDisableMouseAcceleration") return [["True", "Sí"], ["False", "No"]];
  return [["True", "Activado"], ["False", "Desactivado"]];
}

function prettyIni(key: string, v: string | undefined) {
  if (v === undefined) return "–";
  const opt = iniOptions(key).find(([k]) => k === v || Number(k) === Number(v));
  return opt ? opt[1] : v;
}

export const planView = {
  mount(root: HTMLElement) {
    let plan: Plan = structuredClone(store.snap!.plan);
    let saving: number | undefined;

    const save = () => {
      clearTimeout(saving);
      saving = window.setTimeout(async () => {
        plan = await api.savePlan(plan).catch((e) => (toast(String(e), "err"), plan));
        if (store.snap) store.snap.plan = plan;
      }, 250);
    };

    const head = h("div", { class: "page-head" });
    const body = h("div", { class: "plan-body" });
    root.append(head, body);

    const scanBtn = h("button", { class: "primary" }, icon("scan", 16), h("span", null, "Analizar con IA"));
    const baseBtn = h("button", { class: "ghost" }, icon("undo", 15), "Volver al plan base");

    scanBtn.onclick = async () => {
      if (!store.snap?.has_key) {
        toast("Pega tu clave de Groq en Ajustes para usar la IA", "info");
        go("settings");
        return;
      }
      root.classList.add("scanning");
      scanBtn.setAttribute("disabled", "");
      try {
        plan = await api.aiPlan();
        if (store.snap) store.snap.plan = plan;
        toast("Plan nuevo listo", "ok");
        draw(true);
      } catch (e) {
        toast(String(e), "err");
      } finally {
        root.classList.remove("scanning");
        scanBtn.removeAttribute("disabled");
      }
    };
    baseBtn.onclick = async () => {
      plan = await api.resetPlan();
      if (store.snap) store.snap.plan = plan;
      draw(true);
    };

    const draw = (animate = false) => {
      const snap = store.snap!;
      const cat = snap.catalog;
      const locked = store.phase !== "idle";
      head.replaceChildren(
        h("div", { class: "kicker rise" }, h("span", { class: "num" }, "02"), " — Plan"),
        h("h1", { class: "headline rise" }, plan.source === "ai" ? "Ajustado para tu equipo." : "El plan de serie."),
        h(
          "div",
          { class: "plan-summary rise" },
          h("span", { class: `tag ${plan.source === "ai" ? "ai" : ""}` }, plan.source === "ai" ? `IA · ${plan.model}` : "Plan base"),
          h("p", null, plan.summary),
        ),
        h("div", { class: "head-actions rise" }, scanBtn, baseBtn, locked ? h("span", { class: "dim" }, "El modo está activo: los cambios valen para la próxima vez.") : null),
        h("div", { class: "scanline" }),
      );

      const groups = [...new Set(cat.map((d) => d.group))];
      const cols = groups.map((g) =>
        h(
          "section",
          { class: "tw-group rise" },
          h("h3", { class: "tw-group-title" }, g),
          cat
            .filter((d) => d.group === g)
            .map((d) => {
              const c = plan.tweaks.find((t) => t.id === d.id) ?? { id: d.id, enabled: false, value: null, reason: "" };
              const sw = h("input", { type: "checkbox", class: "switch", ...(c.enabled ? { checked: true } : {}), ...(d.available ? {} : { disabled: true }) }) as HTMLInputElement;
              sw.onchange = () => {
                c.enabled = sw.checked;
                row.classList.toggle("on", c.enabled);
                save();
              };
              let paramEl: HTMLElement | null = null;
              if (d.param && d.available) {
                const tj = snap.hw.thermal.tjmax_c;
                const out = h("span", { class: "num param-out" });
                const rng = h("input", { type: "range", min: d.param.min, max: d.param.max, step: 1, value: c.value ?? d.param.min }) as HTMLInputElement;
                const upd = () => (out.textContent = `se frena a ${tj - Number(rng.value)} °C`);
                rng.oninput = upd;
                rng.onchange = () => {
                  c.value = Number(rng.value);
                  save();
                };
                upd();
                paramEl = h("div", { class: "param" }, h("span", { class: "dim" }, `de fábrica: ${tj - d.param.max} °C`), rng, out);
              }
              const row = h(
                "div",
                { class: `tweak ${c.enabled ? "on" : ""} ${d.available ? "" : "na"}` },
                h("label", { class: "tw-main" }, sw, h("span", { class: "tw-name" }, d.name), d.root ? h("span", { class: "chip-root", title: "Necesita permiso de administrador" }, "root") : null),
                h("p", { class: "tw-desc" }, d.available ? d.desc : d.why_not),
                c.reason && d.available ? h("p", { class: "tw-reason" }, c.reason) : null,
                paramEl,
              );
              return row;
            }),
        ),
      );

      const settings = snap.game.settings;
      const iniKeys = Object.keys(INI_LABELS).filter((k) => k in settings);
      const iniTable = iniKeys.length
        ? h(
            "section",
            { class: "tw-group ini rise" },
            h("h3", { class: "tw-group-title" }, "Fortnite · GameUserSettings.ini", h("span", { class: "dim" }, `modo de render: ${snap.game.render_mode}`)),
            h(
              "div",
              { class: "ini-grid" },
              h("span", { class: "ini-h" }, "Ajuste"),
              h("span", { class: "ini-h" }, "Ahora"),
              h("span", { class: "ini-h" }, "Con Redline"),
              iniKeys.flatMap((k) => {
                const sel = h(
                  "select",
                  null,
                  h("option", { value: "" }, "sin cambiar"),
                  iniOptions(k).map(([v, l]) => h("option", { value: v, ...(plan.ini[k] !== undefined && Number(plan.ini[k]) === Number(v) || plan.ini[k] === v ? { selected: true } : {}) }, l)),
                ) as HTMLSelectElement;
                sel.onchange = () => {
                  if (sel.value === "") delete plan.ini[k];
                  else plan.ini[k] = sel.value;
                  sel.parentElement?.classList.toggle("changed", sel.value !== "");
                  save();
                };
                return [
                  h("span", { class: "ini-k" }, INI_LABELS[k]),
                  h("span", { class: "ini-now num" }, prettyIni(k, settings[k])),
                  h("span", { class: `ini-sel ${plan.ini[k] !== undefined ? "changed" : ""}` }, sel),
                ];
              }),
            ),
          )
        : null;

      const advice = plan.advice.length
        ? h("section", { class: "tw-group advice rise" }, h("h3", { class: "tw-group-title" }, "Lo que Redline no puede hacer por ti"), h("ol", null, plan.advice.map((a) => h("li", null, a))))
        : null;

      body.replaceChildren(...[h("div", { class: "tw-cols" }, cols), iniTable, advice].filter((x): x is HTMLElement => !!x));
      if (animate) rise(root, 30);
    };

    draw();
    offs = [sub("snap", () => { plan = structuredClone(store.snap!.plan); draw(); })];
    void refresh;
  },
  unmount() {
    offs.forEach((f) => f());
    offs = [];
  },
};
