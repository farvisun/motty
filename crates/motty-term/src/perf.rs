//! Frame and input timings for `cargo xtask perf`.
//!
//! Off unless `MOTTY_PERF` names a file; then the terminal element records
//! how long each frame's prepaint and paint take, sessions record how long
//! input takes to show (from the write to the pty until the first frame
//! painted after the program answered), and every second the totals since
//! launch (or since `<file>.reset` appeared) are written to that file as
//! JSON. Turned off, each hook is one load of a flag.

use std::path::PathBuf;
use std::sync::{LazyLock, Mutex, OnceLock};
use std::time::{Duration, Instant};

static OUT: LazyLock<Option<PathBuf>> =
    LazyLock::new(|| std::env::var_os("MOTTY_PERF").map(PathBuf::from));

/// Most samples kept per series; later ones replace earlier at random.
const KEEP: usize = 100_000;

pub fn enabled() -> bool {
    OUT.is_some()
}

#[derive(Default)]
struct Series {
    samples: Vec<u32>,
    count: u64,
}

impl Series {
    fn push(&mut self, us: u32) {
        self.count += 1;
        if self.samples.len() < KEEP {
            self.samples.push(us);
        } else {
            // Reservoir sampling keeps a fair spread over a long run.
            let i = (self.count.wrapping_mul(0x9E37_79B9_7F4A_7C15) % self.count) as usize;
            if i < KEEP {
                self.samples[i] = us;
            }
        }
    }

    fn json(&self) -> String {
        let mut s = self.samples.clone();
        s.sort_unstable();
        let at = |q: f64| {
            s.get(((s.len() as f64 - 1.) * q).round() as usize)
                .copied()
                .unwrap_or(0)
        };
        format!(
            "{{\"n\":{},\"p50\":{},\"p90\":{},\"p99\":{},\"max\":{}}}",
            self.count,
            at(0.5),
            at(0.9),
            at(0.99),
            s.last().copied().unwrap_or(0)
        )
    }
}

/// When `main` began, for the launch marks.
static LAUNCHED: OnceLock<Instant> = OnceLock::new();

/// Call first thing in `main`.
pub fn launched() {
    LAUNCHED.get_or_init(Instant::now);
}

/// Notes how far into launch `name` happened (the first time only).
pub fn mark(name: &'static str) {
    if !enabled() {
        return;
    }
    let Some(at) = LAUNCHED.get().map(Instant::elapsed) else {
        return;
    };
    let mut stats = STATS.lock().unwrap_or_else(|e| e.into_inner());
    if !stats.marks.iter().any(|(n, _)| *n == name) {
        stats.marks.push((name, at));
    }
}

#[derive(Default)]
struct Stats {
    marks: Vec<(&'static str, Duration)>,
    prepaint: Series,
    paint: Series,
    input: Series,
    since: Option<Instant>,
    written: Option<Instant>,
}

static STATS: LazyLock<Mutex<Stats>> = LazyLock::new(Default::default);

fn record(pick: fn(&mut Stats) -> &mut Series, took: Duration) {
    let Some(out) = OUT.as_ref() else {
        return;
    };
    let mut stats = STATS.lock().unwrap_or_else(|e| e.into_inner());
    let now = Instant::now();
    let reset = out.with_extension("reset");
    if stats
        .written
        .is_none_or(|w| now - w >= Duration::from_secs(1))
    {
        if reset.exists() {
            let _ = std::fs::remove_file(&reset);
            let marks = std::mem::take(&mut stats.marks);
            *stats = Stats {
                marks,
                ..Stats::default()
            };
        }
        stats.written = Some(now);
        let secs = stats.since.map_or(0., |s| (now - s).as_secs_f64());
        let marks: Vec<String> = stats
            .marks
            .iter()
            .map(|(n, d)| format!("\"{n}\":{:.1}", d.as_secs_f64() * 1e3))
            .collect();
        let json = format!(
            "{{\"secs\":{secs:.2},\"launch_ms\":{{{}}},\"prepaint_us\":{},\"paint_us\":{},\"input_us\":{}}}\n",
            marks.join(","),
            stats.prepaint.json(),
            stats.paint.json(),
            stats.input.json()
        );
        let tmp = out.with_extension("tmp");
        if std::fs::write(&tmp, json).is_ok() {
            let _ = std::fs::rename(&tmp, out);
        }
    }
    stats.since.get_or_insert(now);
    let us = took.as_micros().min(u32::MAX as u128) as u32;
    pick(&mut stats).push(us);
}

/// A terminal element's prepaint took this long.
pub fn prepaint(took: Duration) {
    record(|s| &mut s.prepaint, took);
}

/// A terminal element's paint took this long.
pub fn paint(took: Duration) {
    mark("first_paint");
    record(|s| &mut s.paint, took);
}

/// Input written at `at` showed in the frame being painted now.
pub fn input_shown(at: Instant) {
    record(|s| &mut s.input, at.elapsed());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn series_reports_percentiles() {
        let mut s = Series::default();
        for us in 1..=100 {
            s.push(us);
        }
        assert_eq!(
            s.json(),
            "{\"n\":100,\"p50\":51,\"p90\":90,\"p99\":99,\"max\":100}"
        );
        assert_eq!(
            Series::default().json(),
            "{\"n\":0,\"p50\":0,\"p90\":0,\"p99\":0,\"max\":0}"
        );
    }

    #[test]
    fn series_keeps_a_bounded_sample() {
        let mut s = Series::default();
        for us in 0..(KEEP as u32 + 5000) {
            s.push(us);
        }
        assert_eq!(s.samples.len(), KEEP);
        assert_eq!(s.count, KEEP as u64 + 5000);
    }
}
