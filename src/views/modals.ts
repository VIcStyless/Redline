import { api, type Report } from "../api";
import { phaseBars } from "../charts";
import { go } from "../main";
import { pub, setPhase, store, targetFps } from "../store";
import { countTo, fmtDur, h, icon, mapName, phaseName } from "../ui";

function modal(content: HTMLElement, onClose?: () => void) {
  const close = () => {
    back.classList.add("out");
    setTimeout(() => back.remove(), 220);
    onClose?.();
  };
  const back = h("div", { class: "modal-back" }, h("div", { class: "modal" }, h("button", { class: "modal-x", onclick: close }, icon("close", 16)), content));
  back.addEventListener("click", (e) => e.target === back && close());
  document.body.append(back);
  return close;
}

export function reportModal(r: Report) {
  const t = targetFps();
  const m = [...r.matches].sort((a, b) => Number(b.battle_royale) - Number(a.battle_royale) || b.duration - a.duration)[0];
  const big = h("span", { class: "big num" }, "0");
  const content = h(
    "div",
    { class: "report" },
    h("div", { class: "kicker" }, "Fin de sesión"),
    h("h2", null, r.identical ? "Todo en su sitio." : "Restaurado, con avisos."),
    h(
      "p",
      { class: `verify ${r.identical ? "ok" : "bad"}` },
      icon(r.identical ? "check" : "cross", 15),
      r.identical ? `Los ${r.checked} valores que Redline puede tocar son idénticos a los de antes.` : `${r.diffs.length} valores no coinciden con los de antes:`,
    ),
    r.diffs.length ? h("ul", { class: "diffs num" }, r.diffs.map((d) => h("li", null, d))) : null,
    m
      ? h(
          "div",
          { class: "report-match" },
          h("div", { class: "report-top" }, h("div", null, big, h("span", { class: "big-unit" }, "FPS medios")), h("div", { class: "dim" }, `${mapName(m.map, m.battle_royale)} · ${fmtDur(m.duration)}`)),
          h(
            "div",
            { class: "kv3" },
            h("div", null, h("small", null, "1 % más bajo"), h("b", { class: "num" }, Math.round(m.low1))),
            h("div", null, h("small", null, `bajo ${t}`), h("b", { class: "num" }, `${Math.round(m.below_target)}%`)),
            h("div", null, h("small", null, "frenada térmica"), h("b", { class: "num" }, `${Math.round(r.telemetry.throttled_pct)}%`)),
          ),
          phaseBars(m.phases, t, phaseName),
        )
      : h("p", { class: "dim" }, "No se registró ninguna partida en esta sesión."),
    h("div", { class: "modal-actions" }, h("button", { class: "ghost", onclick: () => (close(), go("laps")) }, "Ver partidas"), h("button", { class: "primary", onclick: () => close() }, "Vale")),
  );
  const close = modal(content);
  if (m) countTo(big, m.avg, 0, 1200);
}

export function closeBlockedModal() {
  const content = h(
    "div",
    { class: "report" },
    h("div", { class: "kicker" }, "Antes de salir"),
    h("h2", null, "El modo sigue activo."),
    h("p", null, "Si cierras Redline ahora, los ajustes del sistema se deshacen solos, pero el lanzador y el juego se quedarían con la configuración del modo. Mejor restaurarlo todo antes."),
    h(
      "div",
      { class: "modal-actions" },
      h("button", { class: "ghost", onclick: () => close() }, "Seguir jugando"),
      h(
        "button",
        {
          class: "primary",
          onclick: async () => {
            close();
            store.steps = [];
            pub("steps");
            setPhase("stopping");
            go("home");
            await api.stop(true).catch(() => {});
            const off = setInterval(() => {
              if (store.phase === "idle") {
                clearInterval(off);
                api.quit();
              }
            }, 300);
          },
        },
        "Cerrar Fortnite, restaurar y salir",
      ),
    ),
  );
  const close = modal(content);
}
