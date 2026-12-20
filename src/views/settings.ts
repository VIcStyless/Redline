import { openUrl } from "@tauri-apps/plugin-opener";
import { api } from "../api";
import { refresh } from "../main";
import { store } from "../store";
import { h, icon, setReducedMotion, toast } from "../ui";

export const REPO = "https://github.com/VIcStyless/Redline";

export const settingsView = {
  mount(root: HTMLElement) {
    const snap = store.snap!;
    const key = h("input", { type: "password", placeholder: snap.has_key ? "•••••••• (guardada)" : "gsk_…", autocomplete: "off", spellcheck: "false" }) as HTMLInputElement;
    const reveal = h("button", { class: "ghost icon-only", title: "Mostrar" }, icon("eye", 16));
    reveal.onclick = () => (key.type = key.type === "password" ? "text" : "password");
    const model = h("select", null, h("option", { value: snap.model }, snap.model)) as HTMLSelectElement;
    const loadModels = async () => {
      try {
        const list = await api.listModels();
        model.replaceChildren(...list.map((m) => h("option", { value: m, ...(m === snap.model ? { selected: true } : {}) }, m)));
        if (!list.includes(snap.model)) model.prepend(h("option", { value: snap.model, selected: true }, `${snap.model} (no disponible)`));
      } catch (e) {
        toast(String(e), "err");
      }
    };
    const saveKey = h("button", { class: "primary" }, "Guardar clave");
    saveKey.onclick = async () => {
      if (!key.value.trim()) return;
      await api.setConfig({ key: key.value.trim() });
      key.value = "";
      await refresh();
      key.placeholder = "•••••••• (guardada)";
      toast("Clave guardada", "ok");
      loadModels();
    };
    model.onchange = async () => {
      await api.setConfig({ model: model.value });
      await refresh();
    };
    const calm = h("input", { type: "checkbox", class: "switch", ...(snap.reduce_motion ? { checked: true } : {}) }) as HTMLInputElement;
    calm.onchange = async () => {
      await api.setConfig({ reduceMotion: calm.checked });
      setReducedMotion(calm.checked);
    };
    if (snap.has_key) loadModels();

    root.append(
      h("div", { class: "kicker rise" }, h("span", { class: "num" }, "05"), " — Ajustes"),
      h("h1", { class: "headline rise" }, "Ajustes."),
      h(
        "section",
        { class: "form rise" },
        h("h3", null, "IA de Groq"),
        h(
          "p",
          { class: "dim" },
          "Groq recibe una descripción de tu equipo (modelo de CPU y GPU, temperaturas, FPS medidos) y elige ajustes del catálogo de Redline. No recibe tu nombre, tus rutas ni tu cuenta. La clave se guarda solo en este PC (~/.config/redline, permisos 600).",
        ),
        h("label", { class: "field" }, h("span", null, "Clave de API"), h("div", { class: "inline" }, key, reveal, saveKey)),
        h("button", { class: "link", onclick: () => openUrl("https://console.groq.com/keys") }, "Conseguir una clave gratis en console.groq.com →"),
        h("label", { class: "field" }, h("span", null, "Modelo"), model),
      ),
      h(
        "section",
        { class: "form rise" },
        h("h3", null, "Interfaz"),
        h("label", { class: "field row" }, calm, h("span", null, "Reducir animaciones")),
      ),
      h(
        "section",
        { class: "form about rise" },
        h("h3", null, "Sobre Redline"),
        h("p", null, `Versión ${snap.version}. Software libre (GPL-3.0). Hecho por VicStyles.`),
        h(
          "p",
          { class: "dim" },
          "Redline no es un producto de Epic Games ni está afiliado a ella. No modifica ni inyecta nada en el juego: solo cambia ajustes del sistema y del archivo de configuración, y los restaura al terminar.",
        ),
        h("button", { class: "ghost small", onclick: () => openUrl(REPO) }, icon("ext", 15), "Código en GitHub"),
      ),
    );
  },
};
