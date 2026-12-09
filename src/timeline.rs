//! Opt-in cutscene timeline (LOOKING_GLASS_TIMELINE=<file>) for comparing scene
//! timing with the original engine's event log. One line per moment, in viewer
//! seconds: beats queued, dialogue lines started, camera cuts, fades and the
//! scripted-control state. Off by default; costs one branch per frame.
use macroquad::prelude::Vec3;
use std::{fs::File, io::Write, sync::Mutex, sync::OnceLock};

struct State {
    out: File,
    steps: std::collections::VecDeque<(f64, String)>,
    time: f64,
    eye: Option<Vec3>,
    step: f32,
    fade: f32,
    rising: i8,
    scripted: bool,
}

fn state() -> Option<&'static Mutex<State>> {
    static STATE: OnceLock<Option<Mutex<State>>> = OnceLock::new();
    STATE
        .get_or_init(|| {
            let path = std::env::var_os("LOOKING_GLASS_TIMELINE")?;
            let out = File::create(path).ok()?;
            // "<seconds> <console command>" per line, in order.
            let steps = std::env::var_os("LOOKING_GLASS_TIMELINE_STEPS")
                .and_then(|p| std::fs::read_to_string(p).ok())
                .unwrap_or_default()
                .lines()
                .filter_map(|l| {
                    let (t, c) = l.trim().split_once(' ')?;
                    Some((t.parse().ok()?, c.trim().to_string()))
                })
                .collect();
            Some(Mutex::new(State {
                out,
                steps,
                time: 0.,
                eye: None,
                step: 0.,
                fade: 0.,
                rising: 0,
                scripted: false,
            }))
        })
        .as_ref()
}

fn write(s: &mut State, kind: &str, detail: &str) {
    let _ = writeln!(s.out, "{:.2}\t{kind}\t{detail}", s.time);
}

/// A discrete moment (a beat queued, a voice line started).
pub fn event(kind: &str, detail: &str) {
    if let Some(m) = state() {
        if let Ok(mut s) = m.lock() {
            write(&mut s, kind, detail);
        }
    }
}

/// The next scheduled console command whose time has come, logged as a step.
pub fn due_command() -> Option<String> {
    let m = state()?;
    let mut s = m.lock().ok()?;
    if s.steps.front().is_some_and(|(t, _)| *t <= s.time) {
        let (_, c) = s.steps.pop_front()?;
        write(&mut s, "step", &c);
        return Some(c);
    }
    None
}

/// Once per viewer frame, with the final view and the scene fade, before the
/// clock advances: derives cuts, fade turns and control changes.
pub fn frame(dt: f32, eye: Vec3, target: Vec3, fade: f32, scripted: bool) {
    let Some(m) = state() else { return };
    let Ok(mut s) = m.lock() else { return };
    if let Some(last) = s.eye {
        let jump = eye.distance(last);
        // A cut: far more than any authored camera glide covers in one frame.
        if jump > 48. && jump > 6. * s.step.max(1.) {
            let d = format!(
                "eye {:.0} {:.0} {:.0} target {:.0} {:.0} {:.0}",
                eye.x, eye.y, eye.z, target.x, target.y, target.z
            );
            write(&mut s, "cut", &d);
        } else {
            s.step = jump;
        }
    }
    s.eye = Some(eye);
    let rising = if fade > s.fade + 1e-4 {
        1
    } else if fade < s.fade - 1e-4 {
        -1
    } else {
        0
    };
    if rising != s.rising {
        let d = format!(
            "{} from {:.2}",
            match rising {
                1 => "out",
                -1 => "in",
                _ => "hold",
            },
            s.fade
        );
        write(&mut s, "fade", &d);
        s.rising = rising;
    }
    s.fade = fade;
    if scripted != s.scripted {
        write(&mut s, "scripted", if scripted { "on" } else { "off" });
        s.scripted = scripted;
    }
    s.time += dt as f64;
}
