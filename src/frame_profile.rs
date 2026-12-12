//! Optional local CPU profiling; inactive during ordinary play.
//!
//! Frame measurements end up in the report in three ways:
//! - `span`: one sample each time the guarded code runs;
//! - `part`, `count` and `Phases::mark`: summed over a frame and recorded once
//!   per frame by `tick`, so code that runs several times a frame (or not at
//!   all) still yields one comparable number per frame;
//! - GPU traffic counters from the patched miniquad, also once per frame.
//!
//! Labels starting with `n_` are counts, everything else is milliseconds.
use std::{
    cell::RefCell,
    collections::BTreeMap,
    time::{Duration, Instant},
};
thread_local! {
    static SAMPLES: RefCell<BTreeMap<&'static str, Vec<f64>>> = RefCell::default();
    static FRAME: RefCell<BTreeMap<&'static str, f64>> = RefCell::default();
    static WINDOW: RefCell<Window> = RefCell::default();
    /// The phase most recently marked, so code can tell which part of the
    /// frame it runs in.
    static PHASE: std::cell::Cell<&'static str> = const { std::cell::Cell::new("") };
}
/// Running totals for the periodic "PERF" line printed during play.
#[derive(Default)]
struct Window {
    first: Option<Instant>,
    start: Option<Instant>,
    frames: u32,
    /// Sum, largest value and number of samples per label.
    values: BTreeMap<&'static str, (f64, f64, u32)>,
}
/// Seconds between "PERF" lines (LOOKING_GLASS_PERF_WINDOW); only while
/// profiling.
fn perf_window() -> Option<f64> {
    static W: std::sync::OnceLock<Option<f64>> = std::sync::OnceLock::new();
    *W.get_or_init(|| {
        enabled()
            .then(|| std::env::var("LOOKING_GLASS_PERF_WINDOW").ok())
            .flatten()
            .and_then(|v| v.trim().parse::<f64>().ok())
            .filter(|w| *w >= 0.5)
    })
}
pub fn enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("LOOKING_GLASS_FRAME_PROFILE").is_some())
}
/// Whether to wait for the GPU before presenting, so "gpu_wait" shows how long
/// the GPU needs for the frame. Only while profiling: it removes the overlap
/// between CPU and GPU work, so frames get somewhat slower.
pub fn gpu_sync() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        enabled() && std::env::var("LOOKING_GLASS_GPU_SYNC").is_ok_and(|v| v.trim() != "0")
    })
}
/// Benchmark-only experiments named in LOOKING_GLASS_DIAG (comma separated),
/// such as "quarter", "simple_shader" or "no_transparent". Ignored unless
/// profiling is on, so ordinary play never changes.
pub fn diag(name: &str) -> bool {
    static LIST: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    enabled()
        && LIST
            .get_or_init(|| {
                std::env::var("LOOKING_GLASS_DIAG")
                    .unwrap_or_default()
                    .split(',')
                    .map(|s| s.trim().to_owned())
                    .filter(|s| !s.is_empty())
                    .collect()
            })
            .iter()
            .any(|s| s == name)
}
/// Fixed frame time in seconds for benchmarks (LOOKING_GLASS_BENCH_DT), so
/// every run simulates the same moments of the level whatever its speed.
pub fn fixed_dt() -> Option<f32> {
    static DT: std::sync::OnceLock<Option<f32>> = std::sync::OnceLock::new();
    *DT.get_or_init(|| {
        enabled()
            .then(|| std::env::var("LOOKING_GLASS_BENCH_DT").ok())
            .flatten()
            .and_then(|v| v.trim().parse::<f32>().ok())
            .filter(|dt| *dt > 0. && *dt <= 0.1)
    })
}
fn push(label: &'static str, value: f64) {
    if perf_window().is_some() {
        WINDOW.with(|w| {
            let mut w = w.borrow_mut();
            let e = w.values.entry(label).or_default();
            e.0 += value;
            e.1 = e.1.max(value);
            e.2 += 1;
        });
    }
    SAMPLES.with(|s| {
        let mut s = s.borrow_mut();
        let v = s.entry(label).or_default();
        if v.len() < 10000 {
            v.push(value);
        }
    });
}
fn add(label: &'static str, value: f64) {
    FRAME.with(|f| *f.borrow_mut().entry(label).or_default() += value);
}
/// Closes the per-frame totals of the frame that just ended; call once at the
/// top of every frame.
pub fn tick() {
    if !enabled() {
        return;
    }
    let gpu = macroquad::miniquad::frame_stats::take();
    macroquad::miniquad::frame_stats::enable_timing(true);
    add("n_draw_calls", gpu.draw_calls as f64);
    add("n_triangles", (gpu.indices / 3) as f64);
    add("n_buffer_upload_kb", gpu.buffer_bytes as f64 / 1024.);
    add("n_texture_upload_kb", gpu.texture_bytes as f64 / 1024.);
    // Driver time on the CPU, wherever in the frame the batches were flushed.
    add("driver_upload", gpu.upload_nanos as f64 / 1e6);
    add("driver_draw", gpu.draw_nanos as f64 / 1e6);
    add("driver_uniforms", gpu.uniform_nanos as f64 / 1e6);
    add("driver_bind", gpu.bind_nanos as f64 / 1e6);
    // Whole batch submissions: macroquad's bookkeeping plus the driver calls.
    add("gl_flush", gpu.flush_nanos as f64 / 1e6);
    add("n_uniform_calls", gpu.uniform_calls as f64);
    add("n_uniform_skips", gpu.uniform_skips as f64);
    FRAME.with(|f| {
        for (label, value) in f.borrow_mut().iter_mut() {
            push(label, *value);
            *value = 0.;
        }
    });
    perf_tick();
}
fn perf_tick() {
    let Some(window) = perf_window() else {
        return;
    };
    WINDOW.with(|w| {
        let mut w = w.borrow_mut();
        let now = Instant::now();
        let first = *w.first.get_or_insert(now);
        let Some(start) = w.start else {
            w.start = Some(now);
            return;
        };
        let elapsed = now.duration_since(start).as_secs_f64();
        if elapsed < window {
            w.frames += 1;
            return;
        }
        let frames = w.frames + 1;
        let time = now.duration_since(first).as_secs_f64();
        println!("{}", perf_line(&w.values, frames, elapsed, time));
        *w = Window {
            first: Some(first),
            start: Some(now),
            ..Default::default()
        };
    });
}
/// One line for the window that just ended: frames per second, frame times,
/// the main counts, then the slowest phases and parts (mean per frame, ms).
fn perf_line(
    values: &BTreeMap<&'static str, (f64, f64, u32)>,
    frames: u32,
    elapsed: f64,
    time: f64,
) -> String {
    use std::fmt::Write;
    let mean = |label: &str| values.get(label).map(|&(sum, _, n)| sum / f64::from(n.max(1)));
    let mut line = format!("PERF t={time:.0}s fps={:.1}", f64::from(frames) / elapsed);
    if let Some(&(sum, max, n)) = values.get("frame_interval") {
        let _ = write!(line, " frame={:.1} worst={max:.0}", sum / f64::from(n.max(1)));
    }
    for (label, name) in [
        ("frame_cpu", "cpu"),
        ("present", "present"),
        ("gpu_wait_world", "gpu"),
        ("n_draw_calls", "draws"),
        ("n_transparent_draws", "tdraws"),
        ("n_transparent_triangles", "ttris"),
        ("n_triangles", "tris"),
        ("n_lights", "lights"),
        ("n_pickups_drawn", "pickups"),
        ("n_pickups_culled", "pickups_culled"),
        ("n_portal_views", "portals"),
        ("n_portal_kpixels", "portal_kpx"),
    ] {
        if let Some(m) = mean(label) {
            let _ = write!(line, " {name}={m:.1}");
        }
    }
    // Transparent triangles queued per frame, by the part of the frame that
    // queued them.
    let sources = [
        ("n_tq_world", "world"),
        ("n_tq_actors", "actors"),
        ("n_tq_level_art", "art"),
        ("n_tq_pickups", "pickups"),
        ("n_tq_effects", "fx"),
        ("n_tq_level_fx", "levelfx"),
        ("n_tq_alice_fx", "alicefx"),
        ("n_tq_aim_hud", "aimhud"),
        ("n_tq_other", "other"),
    ]
    .iter()
    .filter_map(|&(label, name)| mean(label).filter(|m| *m >= 0.5).map(|m| format!("{name}:{m:.0}")))
    .collect::<Vec<_>>();
    if !sources.is_empty() {
        let _ = write!(line, " tq={}", sources.join(","));
    }
    let shown = [
        "frame_interval",
        "frame_cpu",
        "present",
        "gpu_wait_world",
        "gpu_wait",
    ];
    let mut slow = values
        .iter()
        .filter(|(label, _)| !label.starts_with("n_") && !shown.contains(label))
        .map(|(label, &(sum, _, n))| (*label, sum / f64::from(n.max(1))))
        .filter(|(_, m)| *m >= 1.)
        .collect::<Vec<_>>();
    slow.sort_by(|a, b| b.1.total_cmp(&a.1));
    line.push_str(" |");
    for (label, m) in slow.into_iter().take(10) {
        let _ = write!(line, " {label}={m:.1}");
    }
    line
}
/// Like `span`, but adds to the frame's total for `label` instead of
/// recording a sample of its own.
pub struct Part {
    label: &'static str,
    start: Option<Instant>,
}
pub fn part(label: &'static str) -> Part {
    Part {
        label,
        start: enabled().then(Instant::now),
    }
}
impl Drop for Part {
    fn drop(&mut self) {
        if let Some(start) = self.start {
            add(self.label, start.elapsed().as_secs_f64() * 1000.);
        }
    }
}
/// Adds `amount` to the frame's count for `label` (use an `n_` label).
pub fn count(label: &'static str, amount: usize) {
    if enabled() {
        add(label, amount as f64);
    }
}
/// A stopwatch that splits a frame into consecutive phases: each `mark`
/// charges the time since the previous mark to the named phase.
pub struct Phases {
    last: Option<Instant>,
}
pub fn phases() -> Phases {
    Phases {
        last: enabled().then(Instant::now),
    }
}
impl Phases {
    pub fn mark(&mut self, label: &'static str) {
        if let Some(last) = self.last {
            let now = Instant::now();
            add(label, (now - last).as_secs_f64() * 1000.);
            self.last = Some(now);
            PHASE.with(|p| p.set(label));
        }
    }
}
/// The label of the phase marked last this frame ("" before the first mark
/// or while profiling is off).
pub fn last_phase() -> &'static str {
    PHASE.with(std::cell::Cell::get)
}
pub struct Span {
    label: &'static str,
    start: Option<Instant>,
}
pub fn span(label: &'static str) -> Span {
    Span {
        label,
        start: enabled().then(Instant::now),
    }
}
impl Span {
    pub fn cancel(&mut self) {
        self.start = None;
    }
}
pub fn interval_start() -> Option<Instant> {
    enabled().then(Instant::now)
}
pub fn record_interval(start: Option<Instant>) {
    drop(Span {
        label: "frame_interval",
        start,
    });
}
impl Drop for Span {
    fn drop(&mut self) {
        if let Some(start) = self.start {
            push(self.label, start.elapsed().as_secs_f64() * 1000.);
        }
    }
}
#[derive(Default)]
struct Totals {
    calls: u64,
    inclusive: Duration,
    exclusive: Duration,
}

#[derive(Default)]
struct Load {
    start: Option<Instant>,
    wall: Duration,
    accounted: Duration,
    stages: BTreeMap<&'static str, Totals>,
}

thread_local! { static LOAD: RefCell<Load> = RefCell::default(); }

pub fn begin_load() {
    if enabled() {
        LOAD.with(|s| {
            *s.borrow_mut() = Load {
                start: Some(Instant::now()),
                ..Load::default()
            }
        });
    }
}
pub fn finish_load() {
    if enabled() {
        LOAD.with(|s| {
            let mut s = s.borrow_mut();
            if let Some(start) = s.start.take() {
                s.wall = start.elapsed();
            }
        });
    }
}

// Synchronous scopes on the loading thread. A child's exclusive time has
// already been counted by the time its parent ends, even for recursive calls.
pub struct LoadSpan(&'static str, Option<(Instant, Duration)>);
pub fn load_stage(label: &'static str) -> LoadSpan {
    let start = if enabled() {
        LOAD.with(|s| {
            let s = s.borrow();
            s.start.map(|_| (Instant::now(), s.accounted))
        })
    } else {
        None
    };
    LoadSpan(label, start)
}
impl Load {
    fn record(&mut self, label: &'static str, elapsed: Duration, before: Duration) {
        let own = elapsed.saturating_sub(self.accounted - before);
        self.accounted += own;
        let t = self.stages.entry(label).or_default();
        t.calls += 1;
        t.inclusive += elapsed;
        t.exclusive += own;
    }
}
impl Drop for LoadSpan {
    fn drop(&mut self) {
        if let Some((start, before)) = self.1 {
            LOAD.with(|s| s.borrow_mut().record(self.0, start.elapsed(), before));
        }
    }
}

fn distribution(v: &[f64]) -> serde_json::Value {
    let mut samples = v.iter().skip(30).copied().collect::<Vec<_>>();
    samples.sort_by(f64::total_cmp);
    let n = samples.len();
    let tail = &samples[n - n.div_ceil(100)..];
    let worst_one_percent =
        (!tail.is_empty()).then(|| tail.iter().sum::<f64>() / tail.len() as f64);
    let mean = (n > 0).then(|| samples.iter().sum::<f64>() / n as f64);
    serde_json::json!({"samples":n,"median_ms":samples.get(n/2),"p95_ms":samples.get(n*95/100),
        "mean_ms":mean, "worst_ms":samples.last(), "slowest_1pct_mean_ms":worst_one_percent})
}
/// A report entry; counts (`n_` labels) drop the "_ms" from their field names.
fn entry(name: &str, v: &[f64]) -> serde_json::Value {
    let value = distribution(v);
    match value {
        serde_json::Value::Object(fields) if name.starts_with("n_") => serde_json::Value::Object(
            fields
                .into_iter()
                .map(|(k, v)| (k.replace("_ms", ""), v))
                .collect(),
        ),
        value => value,
    }
}

/// One "BENCH" line for a whole run, so a benchmark over many levels can be
/// read without the full reports: frame time (mean / median / 95th
/// percentile), CPU, GPU wait, counts, load time, then the slowest phases and
/// parts by mean.
fn summary_line(map: &str, report: &BTreeMap<&str, serde_json::Value>) -> String {
    use std::fmt::Write;
    let get = |label: &str, field: &str| {
        report
            .get(label)
            .and_then(|v| v.get(field))
            .and_then(serde_json::Value::as_f64)
    };
    let mut line = format!("BENCH {map}");
    if let (Some(mean), Some(median), Some(p95)) = (
        get("frame_interval", "mean_ms"),
        get("frame_interval", "median_ms"),
        get("frame_interval", "p95_ms"),
    ) {
        let _ = write!(
            line,
            " fps={:.1} frame={mean:.1}/{median:.1}/{p95:.1}",
            1000. / mean.max(1.)
        );
    }
    for (label, field, name) in [
        ("frame_cpu", "mean_ms", "cpu"),
        ("gpu_wait_world", "mean_ms", "gpu_wait"),
        ("present", "mean_ms", "present"),
        ("n_draw_calls", "mean", "draws"),
        ("n_transparent_draws", "mean", "tdraws"),
        ("n_triangles", "mean", "tris"),
        ("n_transparent_triangles", "mean", "ttris"),
        ("n_lights", "mean", "lights"),
    ] {
        if let Some(v) = get(label, field) {
            let _ = write!(line, " {name}={v:.1}");
        }
    }
    if let Some(wall) = report
        .get("initial_load")
        .and_then(|v| v.get("wall_ms"))
        .and_then(serde_json::Value::as_f64)
    {
        let _ = write!(line, " load={:.1}s", wall / 1000.);
    }
    let shown = ["frame_interval", "frame_cpu", "present", "gpu_wait_world", "gpu_wait"];
    let mut slow = report
        .keys()
        .filter(|label| !label.starts_with("n_") && !shown.contains(label))
        .filter_map(|label| get(label, "mean_ms").map(|m| (*label, m)))
        .filter(|(_, m)| *m >= 0.5)
        .collect::<Vec<_>>();
    slow.sort_by(|a, b| b.1.total_cmp(&a.1));
    line.push_str(" |");
    for (label, m) in slow.into_iter().take(14) {
        let _ = write!(line, " {label}={m:.1}");
    }
    line
}
pub fn report(map: &str) -> anyhow::Result<()> {
    if !enabled() {
        return Ok(());
    }
    let mut report = SAMPLES.with(|s| {
        s.borrow()
            .iter()
            .map(|(name, v)| (*name, entry(name, v)))
            .collect::<BTreeMap<_, _>>()
    });
    LOAD.with(|s| {
        let s = s.borrow();
        let ms = |d: Duration| d.as_secs_f64() * 1000.;
        let stages = s.stages.iter().map(|(name,t)| (*name, serde_json::json!({
            "calls":t.calls, "inclusive_ms":ms(t.inclusive), "self_ms":ms(t.exclusive)
        }))).collect::<BTreeMap<_,_>>();
        report.insert("initial_load", serde_json::json!({
            "wall_ms":ms(s.wall), "unattributed_ms":ms(s.wall.saturating_sub(s.accounted)), "stages":stages
        }));
    });
    println!("{}", summary_line(map, &report));
    let dir = std::path::PathBuf::from(std::env::var_os("LOOKING_GLASS_FRAME_PROFILE").unwrap());
    std::fs::create_dir_all(&dir)?;
    std::fs::write(
        dir.join(format!("{map}.json")),
        serde_json::to_vec_pretty(&report)?,
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nested_work_is_attributed_once_even_for_recursive_labels() {
        let mut load = Load::default();
        let ms = Duration::from_millis;
        load.record("read", ms(3), ms(0));
        load.record("parse", ms(5), ms(0));
        load.record("read", ms(2), ms(5));
        load.record("parse", ms(13), ms(0));
        assert_eq!(load.accounted, ms(13));
        assert_eq!(load.stages["parse"].inclusive, ms(18));
        assert_eq!(load.stages["parse"].exclusive, ms(8));
        assert_eq!(load.stages["read"].exclusive, ms(5));
    }

    #[test]
    fn perf_line_lists_rates_counts_and_slowest_parts() {
        let values = BTreeMap::from([
            ("frame_interval", (500., 80., 10)),
            ("frame_cpu", (300., 50., 10)),
            ("n_draw_calls", (900., 120., 10)),
            ("p09a_scene", (120., 30., 10)),
            ("p05_npcs", (5., 1., 10)),
            ("art_pool", (40., 9., 10)),
        ]);
        let line = perf_line(&values, 10, 0.5, 12.);
        assert_eq!(
            line,
            "PERF t=12s fps=20.0 frame=50.0 worst=80 cpu=30.0 draws=90.0 | p09a_scene=12.0 art_pool=4.0"
        );
    }
    #[test]
    fn perf_line_splits_transparent_triangles_by_source() {
        let values = BTreeMap::from([
            ("n_transparent_triangles", (500., 80., 10)),
            ("n_portal_views", (10., 1., 10)),
            ("n_tq_world", (2., 1., 10)),
            ("n_tq_effects", (480., 60., 10)),
            ("n_tq_other", (1., 1., 10)),
        ]);
        let line = perf_line(&values, 10, 0.5, 12.);
        assert_eq!(
            line,
            "PERF t=12s fps=20.0 ttris=50.0 portals=1.0 tq=fx:48 |"
        );
    }
    #[test]
    fn counts_are_reported_without_millisecond_names() {
        let v = vec![3.; 40];
        assert_eq!(entry("n_draw_calls", &v)["median"], 3.);
        assert!(entry("n_draw_calls", &v).get("median_ms").is_none());
        assert_eq!(entry("frame_cpu", &v)["median_ms"], 3.);
        assert_eq!(entry("frame_cpu", &v)["mean_ms"], 3.);
    }

    #[test]
    fn pacing_uses_complete_slowest_tail_after_warmup() {
        let mut times = vec![999.; 30];
        assert!(distribution(&times)["worst_ms"].is_null());
        times.extend([10.; 99]);
        times.extend([40., 100.]);
        let report = distribution(&times);
        assert_eq!(report["samples"], 101);
        assert_eq!(report["worst_ms"], 100.);
        assert_eq!(report["slowest_1pct_mean_ms"], 70.);
    }
}
