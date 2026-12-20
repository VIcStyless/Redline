import { api, type MatchReport } from "../api";
import { Gauge, Spark, phaseBars } from "../charts";
import { go } from "../main";
import { pub, setPhase, store, sub, targetFps } from "../store";
import { countTo, fmtDate, h, icon, mapName, motion, phaseName, toast } from "../ui";

let offs: (() => void)[] = [];

function lastMatch(): { m: MatchReport; withRedline: boolean } | null {
  const fromHist = store.history.flatMap((r) => r.matches.map((m) => ({ m, withRedline: true })));
  const fromPast = store.past.map((m) => ({ m, withRedline: false }));
  const all = [...fromHist, ...fromPast].filter((x) => x.m.battle_royale);
  all.sort((a, b) => b.m.start - a.m.start);
  // the same match can appear in both lists
  return all[0] ?? null;
}

function baselineMatch(after: number): MatchReport | null {
  const br = store.past.filter((m) => m.battle_royale && m.start < after);
  const redline = new Set(store.history.flatMap((r) => r.matches.map((m) => Math.round(m.start))));
  const plain = br.filter((m) => !redline.has(Math.round(m.start)));
  return plain[plain.length - 1] ?? null;
}

export const homeView = {
  mount(root: HTMLElement) {
    const snap = store.snap!;
    const maxMhz = snap.hw.cpu.max_mhz || 4000;
    const tj = snap.hw.thermal.tjmax_c || 100;
    const gCpu = new Gauge("Temperatura CPU", "°C", 30, tj + 5, tj - 15);
    const gMhz = new Gauge("Frecuencia CPU", "MHz", 0, Math.ceil(maxMhz / 500) * 500, maxMhz * 10);
    const gGpu = new Gauge("Carga GPU", "%", 0, 100, 95);
    const spark = new Spark(120, 35, tj, tj - 15);
    store.liveLog.slice(-120).forEach((x) => spark.push(x.cpu_temp, x.throttled));

    // ---- launch control
    const btnLabel = h("span", { class: "launch-label" });
    const btnSub = h("span", { class: "launch-sub" });
    const fill = h("span", { class: "launch-fill" });
    const launch = h("button", { class: "launch" }, fill, h("span", { class: "launch-stripes" }), h("span", { class: "launch-text" }, btnLabel, btnSub), h("span", { class: "launch-arrow" }, icon("flag", 22)));
    const secondary = h("button", { class: "ghost small" }, icon("undo", 15), "Desactivar sin cerrar el juego");
    const steps = h("ol", { class: "steps" });
    const kicker = h("div", { class: "kicker" }, h("span", { class: "num" }, "01"), " — Pista");
    const title = h("h1", { class: "headline" });
    const lede = h("p", { class: "lede" });

    const leftover = snap.leftover
      ? h(
          "div",
          { class: "banner warn rise" },
          h("b", null, "Redline se cerró con el modo activo."),
          h("span", null, " Los ajustes de root se deshicieron solos; falta restaurar el lanzador y el juego."),
          h("button", { class: "ghost small", onclick: () => stop(false) }, "Restaurar ahora"),
        )
      : null;

    const throttleCount = h("b", { class: "num" }, "0");
    const live = h(
      "div",
      { class: "panel live rise" },
      h("div", { class: "panel-head" }, h("span", null, "Telemetría"), h("span", { class: "dim live-note" }, "1 muestra/s")),
      h("div", { class: "gauges" }, gCpu.el, gMhz.el, gGpu.el),
      h("div", { class: "spark-head" }, h("span", null, "CPU °C · últimos 2 min"), h("span", { class: "dim" }, "frenazos térmicos: ", throttleCount)),
      spark.el,
    );

    const lastBox = h("div", { class: "panel last rise" });
    const planBox = h("div", { class: "panel plan-mini rise" });

    root.append(
      h(
        "div",
        { class: "home-grid" },
        h(
          "div",
          { class: "home-main" },
          kicker,
          title,
          lede,
          leftover,
          h("div", { class: "launch-row rise" }, launch),
          h("div", { class: "launch-aux rise" }, secondary),
          steps,
          live,
        ),
        h("div", { class: "home-side" }, lastBox, planBox),
      ),
    );

    // ---- state rendering
    const renderState = () => {
      const g = store.snap?.game;
      const inGame = !!(store.live?.game || g?.running);
      launch.className = "launch";
      launch.disabled = false;
      secondary.style.display = "none";
      if (store.phase === "starting") {
        launch.classList.add("busy");
        launch.disabled = true;
        btnLabel.textContent = "Preparando";
        btnSub.textContent = "Aplicando el plan al sistema";
        title.textContent = "Calentando motores.";
        lede.textContent = "Cada cambio se guarda antes de hacerse, para poder deshacerlo exactamente.";
      } else if (store.phase === "stopping") {
        launch.classList.add("busy", "back");
        launch.disabled = true;
        btnLabel.textContent = "Restaurando";
        btnSub.textContent = "Volviendo al estado de antes";
        title.textContent = "Entrando en boxes.";
        lede.textContent = "Se deshace todo en orden inverso y se compara con la foto del principio.";
      } else if (store.phase === "active") {
        launch.classList.add("stop");
        btnLabel.textContent = inGame ? "Cerrar Fortnite" : "Esperando a Fortnite";
        btnSub.textContent = inGame ? "Cierra el juego y restaura el sistema" : "El lanzador de Epic se está abriendo";
        secondary.style.display = "";
        title.textContent = inGame ? "En pista." : "Saliendo de boxes.";
        lede.textContent = inGame
          ? "El modo está activo. Al cerrar el juego, desde aquí o desde el propio Fortnite, Redline lo deja todo como estaba."
          : "En cuanto Fortnite arranque, Redline empieza a registrar la sesión.";
      } else {
        btnLabel.textContent = "Jugar";
        btnSub.textContent = g?.launcher === "none" ? "No se encuentra Fortnite" : "Activa el modo y abre Fortnite";
        launch.disabled = g?.launcher === "none" || !!g?.running || !!store.live?.game;
        title.textContent = g?.running ? "Fortnite ya está abierto." : "Listo para salir.";
        lede.textContent = g?.running
          ? "Ciérralo y ábrelo desde aquí: Redline necesita guardar el estado del sistema antes de tocar nada."
          : `${snap.hw.cpu.model.replace(/\(R\)|\(TM\)|CPU|@.*$/g, "").trim()} · ${snap.hw.gpus.find((x) => x.discrete)?.name ?? snap.hw.gpus[0]?.name ?? "GPU"} · objetivo ${targetFps()} FPS`;
      }
    };

    const renderSteps = () => {
      const show = store.phase === "starting" || store.phase === "stopping" || (store.phase === "active" && store.steps.length > 0);
      steps.classList.toggle("show", show);
      const total = Math.max(1, store.steps.length);
      const done = store.steps.filter((s) => s.status !== "run").length;
      fill.style.setProperty("--p", `${Math.round((done / total) * 100)}%`);
      steps.replaceChildren(
        ...store.steps.map((s) =>
          h(
            "li",
            { class: `step ${s.status}` },
            h("span", { class: "st-ic" }, s.status === "ok" ? icon("check", 14) : s.status === "err" ? icon("cross", 14) : h("i", { class: "spin" })),
            h("span", { class: "st-label" }, s.label),
            s.detail ? h("span", { class: "st-detail" }, s.detail) : null,
          ),
        ),
      );
    };

    const renderLive = () => {
      const s = store.live;
      if (!s) return;
      gCpu.set(s.cpu_temp);
      gMhz.set(s.cpu_mhz);
      gGpu.set(s.gpu_asleep ? null : s.gpu_util);
      spark.push(s.cpu_temp, s.throttled);
      const n = store.liveLog.filter((x) => x.throttled).length;
      throttleCount.textContent = String(n);
      live.classList.toggle("throttling", s.throttled);
    };

    const renderLast = () => {
      const lm = lastMatch();
      lastBox.replaceChildren(h("div", { class: "panel-head" }, h("span", null, "Última Battle Royale"), lm ? h("span", { class: "dim" }, fmtDate(lm.m.start)) : null));
      if (!lm) {
        lastBox.append(h("p", { class: "empty" }, "Aún no hay partidas en los logs. Juega una y aquí verás los FPS reales, medidos desde el log del juego."));
        return;
      }
      const t = targetFps();
      const big = h("span", { class: "big num" }, "0");
      const base = lm.withRedline ? baselineMatch(lm.m.start) : null;
      const delta = base ? lm.m.avg - base.avg : null;
      lastBox.append(
        h(
          "div",
          { class: "last-top" },
          h("div", null, big, h("span", { class: "big-unit" }, "FPS medios")),
          h(
            "div",
            { class: "last-meta" },
            h("span", { class: `tag ${lm.withRedline ? "on" : ""}` }, lm.withRedline ? "con Redline" : "sin Redline"),
            delta !== null ? h("span", { class: `delta num ${delta >= 0 ? "up" : "down"}` }, `${delta >= 0 ? "+" : ""}${Math.round(delta)} vs sin Redline`) : null,
          ),
        ),
        h(
          "div",
          { class: "kv3" },
          h("div", null, h("small", null, "1 % más bajo"), h("b", { class: "num" }, Math.round(lm.m.low1))),
          h("div", null, h("small", null, `bajo ${t}`), h("b", { class: "num" }, `${Math.round(lm.m.below_target)}%`)),
          h("div", null, h("small", null, "tirones/min"), h("b", { class: "num" }, lm.m.hitches_per_min.toFixed(1))),
        ),
        phaseBars(lm.m.phases, t, phaseName),
        h("button", { class: "link", onclick: () => go("laps") }, "Ver todas las partidas →"),
      );
      countTo(big, lm.m.avg, 0, motion.reduced ? 0 : 1100);
      void mapName;
    };

    const renderPlan = () => {
      const p = store.snap!.plan;
      const cat = store.snap!.catalog;
      const on = p.tweaks.filter((t) => t.enabled);
      planBox.replaceChildren(
        h("div", { class: "panel-head" }, h("span", null, "Plan"), h("span", { class: `tag ${p.source === "ai" ? "ai" : ""}` }, p.source === "ai" ? `IA · ${p.model ?? ""}` : "base")),
        h("p", { class: "plan-sum" }, p.summary || "Sin resumen."),
        h(
          "ul",
          { class: "mini-list" },
          on.slice(0, 7).map((c) => h("li", null, h("i", { class: "dot" }), cat.find((d) => d.id === c.id)?.name ?? c.id)),
          on.length > 7 ? h("li", { class: "dim" }, `y ${on.length - 7} más`) : null,
        ),
        h("button", { class: "link", onclick: () => go("plan") }, "Revisar el plan →"),
      );
    };

    launch.onclick = async () => {
      if (store.phase === "idle") {
        store.steps = [];
        pub("steps");
        setPhase("starting");
        try {
          await api.play();
        } catch (e) {
          toast(String(e), "err");
          setPhase("idle");
        }
      } else if (store.phase === "active") {
        stop(true);
      }
    };
    secondary.onclick = () => stop(false);

    offs = [
      sub("phase", () => (renderState(), renderSteps())),
      sub("steps", renderSteps),
      sub("live", () => (renderLive(), renderState())),
      sub("snap", () => (renderState(), renderPlan())),
      sub("history", renderLast),
      sub("past", renderLast),
    ];
    renderState();
    renderSteps();
    renderLive();
    renderLast();
    renderPlan();
  },
  unmount() {
    offs.forEach((f) => f());
    offs = [];
  },
};

async function stop(closeGame: boolean) {
  store.steps = [];
  pub("steps");
  setPhase("stopping");
  try {
    await api.stop(closeGame);
  } catch (e) {
    toast(String(e), "err");
    setPhase(store.snap?.session ? "active" : "idle");
  }
}
