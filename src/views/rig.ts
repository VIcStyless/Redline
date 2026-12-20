import { refresh } from "../main";
import { store } from "../store";
import { h, icon } from "../ui";

const yes = (b: boolean) => (b ? "sí" : "no");

export const rigView = {
  mount(root: HTMLElement) {
    const draw = () => {
      const { hw, game } = store.snap!;
      const t = hw.thermal;
      const throttleAt = t.tcc_offset !== null ? t.tjmax_c - t.tcc_offset : null;
      const block = (title: string, rows: [string, string | number | null | undefined, string?][]) =>
        h(
          "section",
          { class: "spec rise" },
          h("h3", null, title),
          h(
            "dl",
            null,
            rows.filter((r) => r[1] !== null && r[1] !== undefined && r[1] !== "").flatMap(([k, v, note]) => [
              h("dt", null, k),
              h("dd", null, h("span", { class: "num" }, String(v)), note ? h("small", null, note) : null),
            ]),
          ),
        );
      root.replaceChildren(
        h("div", { class: "kicker rise" }, h("span", { class: "num" }, "03"), " — Equipo"),
        h(
          "div",
          { class: "rig-head rise" },
          h("h1", { class: "headline" }, "Lo que hay bajo el capó."),
          h("button", { class: "ghost small", onclick: () => refresh().then(draw) }, icon("scan", 15), "Volver a escanear"),
        ),
        h(
          "div",
          { class: "spec-grid" },
          block("Procesador", [
            ["Modelo", hw.cpu.model],
            ["Núcleos / hilos", `${hw.cpu.cores} / ${hw.cpu.threads}`],
            ["Frecuencia máxima", `${hw.cpu.max_mhz} MHz`],
            ["Driver", hw.cpu.driver],
            ["Gobernador", hw.cpu.governor, hw.cpu.governors.join(" · ")],
          ]),
          block(
            "Gráficos",
            hw.gpus.map((g) => [g.discrete ? "Dedicada" : "Integrada", g.name || g.vendor, `${g.driver} · ${g.pci}${g.runtime_pm ? ` · PM ${g.runtime_pm}` : ""}`] as [string, string, string]),
          ),
          block("Temperatura", [
            ["CPU ahora", t.cpu_temp_c !== null ? `${t.cpu_temp_c} °C` : null],
            ["TjMax", `${t.tjmax_c} °C`, "límite de Intel/AMD"],
            ["Apagado de emergencia", t.critical_c !== null ? `${t.critical_c} °C` : null, "punto crítico ACPI"],
            ["Desfase TCC", t.tcc_offset, throttleAt !== null ? `la CPU se frena a ${throttleAt} °C` : undefined],
            ["Frenazos desde el arranque", t.throttle_events?.toLocaleString("es-ES"), "package_throttle_count"],
            ["Ventilador", t.fan_rpm !== null ? `${t.fan_rpm} RPM` : null, t.fan_control ? "control ASUS disponible" : "sin control"],
          ]),
          block("Pantalla y memoria", [
            ...hw.displays.map((d) => [d.name, `${d.width}×${d.height} @ ${Math.round(d.hz)} Hz`, `máximo ${Math.round(d.max_hz)} Hz`] as [string, string, string]),
            ["RAM", `${(hw.system.ram_mb / 1024).toFixed(1)} GB`],
            ["Portátil", yes(hw.system.laptop), hw.system.on_ac === null ? undefined : hw.system.on_ac ? "enchufado" : "con batería"],
          ]),
          block("Sistema", [
            ["Distribución", hw.system.distro],
            ["Kernel", hw.system.kernel],
            ["Sesión", hw.system.session],
            ["sched_ext", yes(hw.system.sched_ext), hw.system.scx_running ?? "ninguno activo"],
            ["ntsync", yes(hw.system.ntsync)],
            ["ananicy-cpp", yes(hw.system.ananicy)],
            ["Perfil de energía", hw.system.power_profile ?? "–", hw.system.power_profiles.join(" · ")],
            ...hw.system.wifi.map(([i, ps]) => [`WiFi ${i}`, `ahorro ${ps}`] as [string, string]),
          ]),
          block("Fortnite", [
            ["Lanzador", game.launcher === "egl" ? "Epic Games Launcher" : game.launcher === "heroic" ? "Heroic" : "no encontrado"],
            ["Instalación", game.install_path ?? (game.installed ? "sí" : "no")],
            ["Modo de render", game.render_mode],
            ["Resolución", game.settings.ResolutionSizeX ? `${game.settings.ResolutionSizeX}×${game.settings.ResolutionSizeY}` : null],
            ["Abierto ahora", yes(game.running)],
          ]),
          hw.system.mitigations.length
            ? h(
                "section",
                { class: "spec wide rise" },
                h("h3", null, "Mitigaciones de CPU activas"),
                h("p", { class: "dim" }, "Protecciones del kernel contra Spectre/Meltdown. Cuestan rendimiento en CPUs antiguas; Redline no las toca (requieren reiniciar y bajan la seguridad)."),
                h("ul", { class: "mitig" }, hw.system.mitigations.map(([k, v]) => h("li", null, h("b", null, k), h("span", null, v)))),
              )
            : null,
        ),
      );
    };
    draw();
  },
};
