import type { MatchReport, Report, Sample, Snapshot, StepEvent } from "./api";

type Topic = "snap" | "live" | "steps" | "history" | "past" | "phase";
type Fn = () => void;

/** "idle" → "starting" → "active" (mode on) → "stopping" → "idle" */
export type Phase = "idle" | "starting" | "active" | "stopping";

export const store = {
  snap: null as Snapshot | null,
  live: null as Sample | null,
  liveLog: [] as Sample[],
  steps: [] as StepEvent[],
  history: [] as Report[],
  past: [] as MatchReport[],
  phase: "idle" as Phase,
  lastReport: null as Report | null,
};

const subs = new Map<Topic, Set<Fn>>();

export function sub(topic: Topic, fn: Fn): Fn {
  if (!subs.has(topic)) subs.set(topic, new Set());
  subs.get(topic)!.add(fn);
  return () => subs.get(topic)!.delete(fn);
}

export function pub(topic: Topic) {
  subs.get(topic)?.forEach((f) => f());
}

export function pushStep(e: StepEvent) {
  const i = store.steps.findIndex((s) => s.id === e.id);
  if (i >= 0) store.steps[i] = e;
  else store.steps.push(e);
  pub("steps");
}

export function setPhase(p: Phase) {
  store.phase = p;
  document.documentElement.dataset.phase = p;
  pub("phase");
}

/** Target FPS: the monitor's refresh rate. */
export function targetFps() {
  const hz = Math.max(0, ...(store.snap?.hw.displays.map((d) => d.max_hz) ?? [0]));
  return hz >= 59 ? Math.round(hz) : 60;
}
