//! Real frame rate from Fortnite's own log, without touching the game.
//!
//! Every log line starts with `[YYYY.MM.DD-HH.MM.SS:mmm][frame % 1000]`. Between two lines
//! less than 2 s apart, frames elapsed / time elapsed is the average FPS of that stretch.
//! Stretches are binned per second and split per match (each `LoadMap` to a server).

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader};
use std::path::Path;

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Phase {
    pub name: String,
    pub avg: f64,
    pub low1: f64,
    pub below_target: f64,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct MatchReport {
    pub map: String,
    pub battle_royale: bool,
    pub start: f64,
    pub duration: f64,
    pub avg: f64,
    pub low1: f64,
    pub low5: f64,
    pub median: f64,
    pub max: f64,
    pub below_target: f64,
    pub below_60: f64,
    pub hitches: usize,
    pub hitches_per_min: f64,
    pub worst_hitch_ms: f64,
    pub phases: Vec<Phase>,
    /// FPS over time, at most ~240 points, for charts: (seconds since start, fps)
    pub series: Vec<(f64, f64)>,
}

struct Seg {
    map: String,
    start: f64,
    end: f64,
    bins: BTreeMap<i64, (f64, f64)>,
    phases: Vec<(f64, String)>,
    hitch: Vec<f64>,
}

fn parse_ts(line: &str) -> Option<(f64, i64, &str)> {
    let b = line.as_bytes();
    if b.len() < 30 || b[0] != b'[' || b[24] != b']' || b[25] != b'[' {
        return None;
    }
    let n = |a: usize, l: usize| line.get(a..a + l)?.parse::<i64>().ok();
    let (y, mo, d, h, mi, s, ms) = (n(1, 4)?, n(6, 2)?, n(9, 2)?, n(12, 2)?, n(15, 2)?, n(18, 2)?, n(21, 3)?);
    let close = line[26..].find(']')? + 26;
    let frame = line[26..close].trim().parse::<i64>().ok()?;
    // days from civil (UTC)
    let (yy, mm) = if mo <= 2 { (y - 1, mo + 9) } else { (y, mo - 3) };
    let era = yy.div_euclid(400);
    let yoe = yy - era * 400;
    let doy = (153 * mm + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    let t = (days * 86400 + h * 3600 + mi * 60 + s) as f64 + ms as f64 / 1000.0;
    Some((t, frame, &line[close + 1..]))
}

fn pct(v: &[f64], p: f64) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    let mut s = v.to_vec();
    s.sort_by(|a, b| a.partial_cmp(b).unwrap());
    s[((s.len() as f64 * p) as usize).min(s.len() - 1)]
}

pub fn analyze(log: &Path, since: f64, target: f64) -> Vec<MatchReport> {
    let Ok(f) = std::fs::File::open(log) else { return vec![] };
    let mut segs: Vec<Seg> = vec![];
    let mut prev: Option<(f64, i64)> = None;
    for line in BufReader::new(f).split(b'\n').map_while(Result::ok) {
        let line = String::from_utf8_lossy(&line);
        let Some((t, fc, msg)) = parse_ts(&line) else { continue };
        if t < since {
            prev = None;
            continue;
        }
        if let Some(rest) = msg.split("LogLoad: LoadMap: ").nth(1) {
            let path = rest.split('?').next().unwrap_or("");
            let map = path.rsplit('/').next().unwrap_or("?").to_string();
            segs.push(Seg { map, start: t, end: t, bins: BTreeMap::new(), phases: vec![], hitch: vec![] });
            prev = None;
            continue;
        }
        let Some(cur) = segs.last_mut() else { continue };
        if let Some(p) = msg.split("NewPhase = EAthenaGamePhase::").nth(1) {
            cur.phases.push((t, p.split(|c: char| !c.is_alphanumeric()).next().unwrap_or("").to_string()));
        }
        if let Some(h) = msg.split("Hitch in ").nth(1) {
            if let Some(ms) = h.split(" of ").nth(1).and_then(|x| x.split(' ').next()).and_then(|x| x.parse::<f64>().ok()) {
                cur.hitch.push(ms);
            }
        }
        if let Some((pt, pf)) = prev {
            let dt = t - pt;
            if dt > 0.0 && dt <= 2.0 {
                let df = (fc - pf).rem_euclid(1000) as f64;
                if df > 0.0 && df / dt < 1000.0 {
                    let e = cur.bins.entry(t as i64).or_insert((0.0, 0.0));
                    e.0 += df;
                    e.1 += dt;
                }
            }
        }
        prev = Some((t, fc));
        cur.end = t;
    }

    let mut out = vec![];
    for s in segs {
        let fps: Vec<(i64, f64)> = s.bins.iter().filter(|(_, (_, d))| *d >= 0.5).map(|(t, (f, d))| (*t, f / d)).collect();
        if fps.len() < 20 || s.map == "Frontend" {
            continue;
        }
        let vals: Vec<f64> = fps.iter().map(|x| x.1).collect();
        let n = vals.len() as f64;
        let dur = s.end - s.start;
        // Creative islands (VKPlay_*) also run storm phases; only Athena_* maps are Battle Royale.
        let br = s.map.starts_with("Athena") && s.phases.iter().any(|p| p.1 == "Aircraft" || p.1 == "SafeZones");
        let mut phases = vec![];
        let mut edges = s.phases.clone();
        edges.push((s.end + 1.0, String::new()));
        for w in edges.windows(2) {
            let v: Vec<f64> = fps.iter().filter(|(t, _)| (*t as f64) >= w[0].0 && (*t as f64) < w[1].0).map(|x| x.1).collect();
            if v.len() >= 10 {
                phases.push(Phase {
                    name: w[0].1.clone(),
                    avg: v.iter().sum::<f64>() / v.len() as f64,
                    low1: pct(&v, 0.01),
                    below_target: 100.0 * v.iter().filter(|x| **x < target).count() as f64 / v.len() as f64,
                });
            }
        }
        // series: average into at most 240 buckets
        let step = ((fps.len() as f64) / 240.0).ceil().max(1.0) as usize;
        let series = fps
            .chunks(step)
            .map(|c| ((c[0].0 as f64 - s.start).max(0.0), c.iter().map(|x| x.1).sum::<f64>() / c.len() as f64))
            .collect();
        out.push(MatchReport {
            map: s.map,
            battle_royale: br,
            start: s.start,
            duration: dur,
            avg: vals.iter().sum::<f64>() / n,
            low1: pct(&vals, 0.01),
            low5: pct(&vals, 0.05),
            median: pct(&vals, 0.5),
            max: vals.iter().cloned().fold(0.0, f64::max),
            below_target: 100.0 * vals.iter().filter(|x| **x < target).count() as f64 / n,
            below_60: 100.0 * vals.iter().filter(|x| **x < 60.0).count() as f64 / n,
            hitches: s.hitch.len(),
            hitches_per_min: s.hitch.len() as f64 / (dur / 60.0).max(1.0 / 60.0),
            worst_hitch_ms: s.hitch.iter().cloned().fold(0.0, f64::max),
            phases,
            series,
        });
    }
    out
}

/// Every saved log (backups included), oldest first.
pub fn analyze_all(logdir: &Path, target: f64) -> Vec<MatchReport> {
    let mut files: Vec<_> = std::fs::read_dir(logdir)
        .map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("FortniteGame") && n.ends_with(".log"))).collect())
        .unwrap_or_default();
    files.sort_by_key(|p| std::fs::metadata(p).and_then(|m| m.modified()).ok());
    let mut v: Vec<MatchReport> = files.iter().flat_map(|f| analyze(f, 0.0, target)).collect();
    v.sort_by(|a, b| a.start.partial_cmp(&b.start).unwrap());
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn timestamp() {
        let (t, f, rest) = parse_ts("[2026.12.20-09.48.40:120][ 66]LogFortHitches: x").unwrap();
        assert_eq!(f, 66);
        assert!(rest.starts_with("LogFortHitches"));
        // 2026-12-20T09:48:40.120Z = date -ud ... +%s
        assert!((t - 1797760120.12).abs() < 1e-3, "{t}");
    }
}

#[cfg(test)]
mod real_logs {
    /// `REDLINE_LOGDIR=<Saved/Logs> cargo test real_logs -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn print_real_logs() {
        let d = std::env::var("REDLINE_LOGDIR").expect("REDLINE_LOGDIR");
        for m in super::analyze_all(std::path::Path::new(&d), 120.0) {
            println!("{} br={} dur={:.1}min avg={:.0} low1={:.0} <120={:.0}% phases={:?}", m.map, m.battle_royale, m.duration / 60.0, m.avg, m.low1, m.below_target,
                m.phases.iter().map(|p| format!("{}:{:.0}", p.name, p.avg)).collect::<Vec<_>>());
        }
    }
}
