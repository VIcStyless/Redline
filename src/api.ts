import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export interface Gpu { vendor: string; name: string; pci: string; driver: string; discrete: boolean; runtime_pm: string | null }
export interface HwInfo {
  cpu: { model: string; vendor: string; cores: number; threads: number; max_mhz: number; driver: string; governor: string; governors: string[] };
  gpus: Gpu[];
  thermal: {
    cpu_temp_c: number | null; tjmax_c: number; critical_c: number | null; tcc_offset: number | null; tcc_max: number | null;
    throttle_events: number | null; fan_rpm: number | null; fan_control: string | null;
  };
  displays: { name: string; width: number; height: number; hz: number; max_hz: number }[];
  system: {
    distro: string; kernel: string; session: string; laptop: boolean; on_ac: boolean | null; ram_mb: number;
    sched_ext: boolean; scx_running: string | null; ananicy: boolean; power_profiles: string[]; power_profile: string | null;
    ntsync: boolean; pkexec: boolean; wifi: [string, string][]; mitigations: [string, string][];
  };
}
export interface GameInfo {
  launcher: "egl" | "heroic" | "none"; installed: boolean; install_path: string | null; running: boolean; launcher_running: boolean;
  settings: Record<string, string>; render_mode: string; ini: string | null; log: string | null;
}
export interface Param { min: number; max: number; unit: string; label: string }
export interface TweakDef { id: string; name: string; desc: string; group: string; root: boolean; available: boolean; why_not: string | null; param: Param | null }
export interface Choice { id: string; enabled: boolean; value: number | null; reason: string }
export interface Plan { source: "base" | "ai"; model: string | null; summary: string; tweaks: Choice[]; ini: Record<string, string>; advice: string[]; created: number }
export interface SessionInfo { started: number; plan_source: string; applied: Applied[]; game_seen: boolean; target_fps: number }
export interface Applied { id: string; ok: boolean; detail: string }
export interface Snapshot {
  hw: HwInfo; game: GameInfo; catalog: TweakDef[]; plan: Plan; session: SessionInfo | null; leftover: boolean;
  has_key: boolean; model: string; reduce_motion: boolean; version: string;
}
export interface Phase { name: string; avg: number; low1: number; below_target: number }
export interface MatchReport {
  map: string; battle_royale: boolean; start: number; duration: number; avg: number; low1: number; low5: number; median: number; max: number;
  below_target: number; below_60: number; hitches: number; hitches_per_min: number; worst_hitch_ms: number; phases: Phase[]; series: [number, number][];
}
export interface TelemetrySummary {
  seconds: number; cpu_temp_avg: number; cpu_temp_max: number; cpu_mhz_avg: number; throttled_pct: number;
  cpu_busy_max_avg: number; gpu_util_avg: number; gpu_temp_max: number; fan_avg: number;
}
export interface Report {
  id: string; started: number; ended: number; plan_source: string; model: string | null; applied: Applied[]; matches: MatchReport[];
  telemetry: TelemetrySummary; identical: boolean; checked: number; diffs: string[]; rebooted: boolean;
}
export interface Sample {
  t: number; game: boolean; cpu_temp: number | null; cpu_mhz: number | null; cpu_busy_max: number; cpu_busy_avg: number; throttled: boolean;
  fan_rpm: number | null; gpu_util: number | null; gpu_mhz: number | null; gpu_temp: number | null; gpu_asleep: boolean;
}
export interface StepEvent { id: string; label: string; status: "run" | "ok" | "err" | "skip"; detail: string }

export const api = {
  snapshot: () => invoke<Snapshot>("snapshot"),
  savePlan: (plan: Plan) => invoke<Plan>("save_plan", { plan }),
  resetPlan: () => invoke<Plan>("reset_plan"),
  setConfig: (c: { key?: string; model?: string; reduceMotion?: boolean }) =>
    invoke<void>("set_config", { key: c.key ?? null, model: c.model ?? null, reduceMotion: c.reduceMotion ?? null }),
  listModels: () => invoke<string[]>("list_models"),
  history: () => invoke<Report[]>("history"),
  pastMatches: () => invoke<MatchReport[]>("past_matches"),
  aiPlan: () => invoke<Plan>("ai_plan"),
  play: () => invoke<void>("play"),
  stop: (closeGame: boolean) => invoke<void>("stop", { closeGame }),
  quit: () => invoke<void>("quit"),
};

export function on<T>(event: string, cb: (payload: T) => void): Promise<UnlistenFn> {
  return listen<T>(event, (e) => cb(e.payload));
}
