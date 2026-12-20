import { h, s, motion } from "./ui";

/** Arc gauge in the style of a rev counter: ticks, a red zone and a needle. */
export class Gauge {
  el: HTMLElement;
  private needle: SVGLineElement;
  private value: HTMLElement;
  private arc: SVGPathElement;
  private current = 0;
  private target = 0;
  private raf = 0;
  private arcPath: (d0: number, d1: number, r: number) => string;

  constructor(private label: string, unit: string, private min: number, private max: number, private red: number) {
    const R = 54, cx = 70, cy = 70;
    const a0 = -225, a1 = 45; // degrees, clockwise sweep of 270°
    const pt = (deg: number, r: number) => {
      const t = (deg * Math.PI) / 180;
      return [cx + r * Math.cos(t), cy + r * Math.sin(t)];
    };
    const arcPath = (this.arcPath = (d0: number, d1: number, r: number) => {
      const [x0, y0] = pt(d0, r), [x1, y1] = pt(d1, r);
      return `M${x0} ${y0} A${r} ${r} 0 ${d1 - d0 > 180 ? 1 : 0} 1 ${x1} ${y1}`;
    });
    const redDeg = a0 + (Math.min(1, (red - min) / (max - min))) * (a1 - a0);
    const svg = s("svg", { viewBox: "0 0 140 118", class: "gauge-svg" });
    svg.append(s("path", { d: arcPath(a0, a1, R), class: "g-track" }));
    if (redDeg < a1) svg.append(s("path", { d: arcPath(redDeg, a1, R), class: "g-red" }));
    this.arc = s("path", { d: arcPath(a0, a0 + 0.01, R), class: "g-fill" });
    svg.append(this.arc);
    for (let i = 0; i <= 10; i++) {
      const d = a0 + (i / 10) * (a1 - a0);
      const [x0, y0] = pt(d, R - 11), [x1, y1] = pt(d, R - (i % 5 === 0 ? 19 : 15));
      svg.append(s("line", { x1: x0, y1: y0, x2: x1, y2: y1, class: i % 5 === 0 ? "g-tick major" : "g-tick" }));
    }
    this.needle = s("line", { x1: cx, y1: cy + 8, x2: cx, y2: cy - (R - 14), class: "g-needle" });
    svg.append(this.needle, s("circle", { cx, cy, r: 5, class: "g-hub" }));
    this.value = h("span", { class: "g-val num" }, "–");
    this.el = h("div", { class: "gauge" }, svg, h("div", { class: "g-read" }, this.value, h("small", null, unit)), h("div", { class: "g-label" }, label));
    this.render();
  }

  set(v: number | null) {
    if (v === null || !isFinite(v)) {
      this.value.textContent = "–";
      this.el.classList.add("idle");
      this.target = this.min;
    } else {
      this.el.classList.remove("idle");
      this.target = Math.max(this.min, Math.min(this.max, v));
      this.value.textContent = String(Math.round(v));
      this.el.classList.toggle("hot", v >= this.red);
    }
    if (motion.reduced) {
      this.current = this.target;
      this.render();
    } else if (!this.raf) this.raf = requestAnimationFrame(() => this.step());
  }

  private step() {
    this.raf = 0;
    const d = this.target - this.current;
    this.current += d * 0.16;
    if (Math.abs(d) < (this.max - this.min) * 0.001) this.current = this.target;
    this.render();
    if (this.current !== this.target) this.raf = requestAnimationFrame(() => this.step());
  }

  private render() {
    const f = (this.current - this.min) / (this.max - this.min);
    const deg = -225 + f * 270;
    this.needle.setAttribute("transform", `rotate(${deg + 90} 70 70)`);
    this.arc.setAttribute("d", this.arcPath(-225, Math.max(-224.99, deg), 54));
  }

  get name() {
    return this.label;
  }
}

/** Scrolling sparkline for the last N telemetry samples, with throttle marks underneath. */
export class Spark {
  el: HTMLElement;
  private svg: SVGSVGElement;
  private data: { v: number; mark: boolean }[] = [];
  constructor(private cap = 120, private lo = 30, private hi = 100, private warn = 85) {
    this.svg = s("svg", { viewBox: "0 0 240 60", preserveAspectRatio: "none", class: "spark" });
    this.el = h("div", { class: "spark-wrap" });
    this.el.append(this.svg);
  }
  push(v: number | null, mark: boolean) {
    if (v === null) return;
    this.data.push({ v, mark });
    if (this.data.length > this.cap) this.data.shift();
    this.draw();
  }
  private draw() {
    const n = this.cap, W = 240, H = 60;
    const x = (i: number) => (i + (n - this.data.length)) * (W / (n - 1));
    const y = (v: number) => H - 6 - ((Math.min(this.hi, Math.max(this.lo, v)) - this.lo) / (this.hi - this.lo)) * (H - 14);
    this.svg.replaceChildren();
    const wy = y(this.warn);
    this.svg.append(s("line", { x1: 0, x2: W, y1: wy, y2: wy, class: "spark-warn" }));
    if (this.data.length < 2) return;
    const d = this.data.map((p, i) => `${i ? "L" : "M"}${x(i).toFixed(1)} ${y(p.v).toFixed(1)}`).join(" ");
    this.svg.append(s("path", { d: `${d} L${x(this.data.length - 1)} ${H} L${x(0)} ${H}Z`, class: "spark-area" }));
    this.svg.append(s("path", { d, class: "spark-line" }));
    this.data.forEach((p, i) => p.mark && this.svg.append(s("rect", { x: x(i) - 0.8, y: H - 3, width: 1.6, height: 3, class: "spark-mark" })));
  }
}

/** FPS over a match with the target line. Draws itself in when inserted. */
export function fpsChart(series: [number, number][], target: number, opts: { height?: number } = {}) {
  const W = 600, H = opts.height ?? 150, P = 4;
  const maxV = Math.max(target * 1.25, ...series.map((p) => p[1])) * 1.05;
  const tMax = Math.max(1, ...series.map((p) => p[0]));
  const x = (t: number) => P + (t / tMax) * (W - 2 * P);
  const y = (v: number) => H - P - (v / maxV) * (H - 2 * P);
  const svg = s("svg", { viewBox: `0 0 ${W} ${H}`, preserveAspectRatio: "none", class: "fps-chart" });
  for (const g of [0.25, 0.5, 0.75]) svg.append(s("line", { x1: 0, x2: W, y1: H * g, y2: H * g, class: "grid" }));
  const ty = y(target);
  svg.append(s("rect", { x: 0, y: ty, width: W, height: H - ty, class: "below-zone" }));
  svg.append(s("line", { x1: 0, x2: W, y1: ty, y2: ty, class: "target" }));
  if (series.length > 1) {
    const d = series.map((p, i) => `${i ? "L" : "M"}${x(p[0]).toFixed(1)} ${y(p[1]).toFixed(1)}`).join(" ");
    svg.append(s("path", { d: `${d} L${x(series[series.length - 1][0])} ${H} L${x(series[0][0])} ${H}Z`, class: "fps-area" }));
    const line = s("path", { d, class: "fps-line", pathLength: 1 });
    svg.append(line);
  }
  const wrap = h("div", { class: "fps-chart-wrap" }, svg, h("span", { class: "target-tag num", style: `top:${(ty / H) * 100}%` }, `${Math.round(target)}`));
  return wrap;
}

/** Horizontal bars for match phases against the target. */
export function phaseBars(phases: { name: string; avg: number; low1: number }[], target: number, label: (n: string) => string) {
  const max = Math.max(target * 1.2, ...phases.map((p) => p.avg));
  return h(
    "div",
    { class: "phases" },
    phases.map((p) =>
      h(
        "div",
        { class: "phase" },
        h("span", { class: "ph-name" }, label(p.name)),
        h(
          "div",
          { class: "ph-track" },
          h("i", { class: "ph-target", style: `left:${(target / max) * 100}%` }),
          h("b", { class: p.avg >= target ? "ph-bar ok" : "ph-bar", style: `--w:${(p.avg / max) * 100}%` }),
        ),
        h("span", { class: "ph-val num" }, Math.round(p.avg)),
      ),
    ),
  );
}
