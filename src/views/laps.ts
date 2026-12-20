import type { MatchReport, Report } from "../api";
import { fpsChart, phaseBars } from "../charts";
import { store, sub, targetFps } from "../store";
import { fmtDate, fmtDur, h, mapName, phaseName, rise } from "../ui";

let offs: (() => void)[] = [];

export function matchCard(m: MatchReport, report: Report | null) {
  const t = targetFps();
  return h(
    "article",
    { class: `match rise ${report ? "with" : ""}` },
    h(
      "header",
      null,
      h("div", null, h("h3", null, mapName(m.map, m.battle_royale)), h("span", { class: "dim" }, `${fmtDate(m.start)} · ${fmtDur(m.duration)}`)),
      h("span", { class: `tag ${report ? "on" : ""}` }, report ? (report.plan_source === "ai" ? "Redline · IA" : "Redline") : "sin Redline"),
    ),
    h(
      "div",
      { class: "match-stats" },
      h("div", null, h("small", null, "media"), h("b", { class: "num" }, Math.round(m.avg))),
      h("div", null, h("small", null, "1 % bajo"), h("b", { class: "num" }, Math.round(m.low1))),
      h("div", null, h("small", null, "mediana"), h("b", { class: "num" }, Math.round(m.median))),
      h("div", null, h("small", null, `bajo ${t}`), h("b", { class: "num" }, `${Math.round(m.below_target)}%`)),
      h("div", null, h("small", null, "tirones/min"), h("b", { class: "num" }, m.hitches_per_min.toFixed(1))),
    ),
    fpsChart(m.series, t),
    m.phases.length ? phaseBars(m.phases, t, phaseName) : null,
    report
      ? h(
          "footer",
          null,
          h("span", { class: `verify ${report.identical ? "ok" : "bad"}` }, report.identical ? `Restaurado: idéntico (${report.checked} valores)` : `Restaurado con ${report.diffs.length} diferencias`),
          report.telemetry.seconds
            ? h("span", { class: "dim num" }, `CPU ${Math.round(report.telemetry.cpu_temp_avg)} °C de media · ${Math.round(report.telemetry.cpu_mhz_avg)} MHz · frenada ${Math.round(report.telemetry.throttled_pct)} % del tiempo`)
            : null,
        )
      : null,
  );
}

export const lapsView = {
  mount(root: HTMLElement) {
    let filter: "br" | "all" = "br";
    const draw = () => {
      const byStart = new Map<number, Report>();
      store.history.forEach((r) => r.matches.forEach((m) => byStart.set(Math.round(m.start), r)));
      const seen = new Set<number>();
      const all: { m: MatchReport; r: Report | null }[] = [];
      for (const r of store.history) for (const m of r.matches) if (!seen.has(Math.round(m.start))) (seen.add(Math.round(m.start)), all.push({ m, r }));
      for (const m of store.past) if (!seen.has(Math.round(m.start))) (seen.add(Math.round(m.start)), all.push({ m, r: byStart.get(Math.round(m.start)) ?? null }));
      all.sort((a, b) => b.m.start - a.m.start);
      const list = all.filter((x) => filter === "all" || x.m.battle_royale);

      const br = all.filter((x) => x.m.battle_royale);
      const avg = (xs: typeof br) => (xs.length ? xs.reduce((a, x) => a + x.m.avg, 0) / xs.length : null);
      const withR = avg(br.filter((x) => x.r));
      const without = avg(br.filter((x) => !x.r));

      const tabs = h(
        "div",
        { class: "seg rise" },
        h("button", { class: filter === "br" ? "on" : "", onclick: () => ((filter = "br"), draw()) }, "Battle Royale"),
        h("button", { class: filter === "all" ? "on" : "", onclick: () => ((filter = "all"), draw()) }, "Todo"),
      );
      root.replaceChildren(
        h("div", { class: "kicker rise" }, h("span", { class: "num" }, "04"), " — Partidas"),
        h("h1", { class: "headline rise" }, "Números de partidas reales."),
        h("p", { class: "lede rise" }, "FPS sacados del propio log de Fortnite: cada línea lleva el número de fotograma, así que no hace falta inyectar nada en el juego."),
        h(
          "div",
          { class: "compare rise" },
          h("div", null, h("small", null, "Battle Royale sin Redline"), h("b", { class: "num" }, without !== null ? Math.round(without) : "–"), h("span", null, "FPS medios")),
          h("div", { class: "vs" }, "vs"),
          h("div", { class: "hot" }, h("small", null, "con Redline"), h("b", { class: "num" }, withR !== null ? Math.round(withR) : "–"), h("span", null, "FPS medios")),
        ),
        tabs,
        list.length ? h("div", { class: "matches" }, list.map((x) => matchCard(x.m, x.r))) : h("p", { class: "empty rise" }, "Todavía no hay partidas registradas."),
      );
      rise(root, 35);
    };
    draw();
    offs = [sub("history", draw), sub("past", draw)];
  },
  unmount() {
    offs.forEach((f) => f());
    offs = [];
  },
};
