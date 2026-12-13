//! Native `func_earthquake` (fgamex86 `Earthquake`, think at 0x10064810, view at 0x100b9942).
//! Activation sets the level quake until `start + duration` with the entity's `magnitude`.
//! Each think ramps it: up over the first 33 % (`spawnflags & 1` skips), full, down over the
//! last 34 % (`spawnflags & 2` skips). While the level quake lasts the player view gets
//! `crandom() * m * (2, 2, 3)` added to pitch, yaw and roll every server frame (20 Hz).
//! The `snd_earthquake` alias it starts is not defined in the game data, so it is silent.
//!
//! Looking Glass does not run scripts, so a quake starts when a trigger thread fires whose
//! script body calls `trigger("$quake")` at its top level after only plain `wait(n)` calls,
//! or when the game plays a sound that the map script plays only in the same step (no wait
//! between) as a quake: the hand-written cinematics already reproduce those sounds.
use crate::{assets::Assets, bsp::Bsp};
use anyhow::Result;
use macroquad::prelude::*;
use std::{cell::RefCell, collections::BTreeMap};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quake {
    pub magnitude: f32,
    pub duration: f32,
    pub flags: u32,
}

#[derive(Default)]
struct State {
    time: f32,
    /// thread name -> (delay, quake)
    schedule: BTreeMap<String, Vec<(f32, Quake)>>,
    /// sound path -> quake, for sounds the script only plays together with a quake
    sounds: BTreeMap<String, Quake>,
    pending: Vec<(f32, Quake)>,
    active: Vec<(f32, Quake)>,
    jitter: Vec3,
    next_sample: f32,
    seed: u32,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

impl Quake {
    /// Level magnitude `t` seconds after activation, as the native think computes it.
    pub fn magnitude_at(&self, t: f32) -> Option<f32> {
        if !(0. ..self.duration).contains(&t) {
            return None;
        }
        let d = self.duration;
        let f = if t < d * 0.5 {
            if self.flags & 1 == 0 && t < d * 0.33 { t / (d * 0.33) } else { 1. }
        } else if self.flags & 2 == 0 && t > d * 0.66 {
            1. - (t - d * 0.66) / (d * 0.33)
        } else {
            1.
        };
        Some(self.magnitude * f.clamp(0., 1.))
    }
}

fn strip_comments(t: &str) -> String {
    let mut out = String::with_capacity(t.len());
    let b = t.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'/' && b.get(i + 1) == Some(&b'/') {
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
        } else if b[i] == b'/' && b.get(i + 1) == Some(&b'*') {
            i += 2;
            while i + 1 < b.len() && !(b[i] == b'*' && b[i + 1] == b'/') {
                i += 1;
            }
            i += 2;
        } else {
            out.push(b[i] as char);
            i += 1;
        }
    }
    out
}

/// `void Name(...) { body }` -> (name, body)
fn functions(src: &str) -> Vec<(String, String)> {
    let mut out = vec![];
    let mut rest = src;
    while let Some(at) = rest.find("void ") {
        let after = &rest[at + 5..];
        let name: String = after.trim_start().chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
        let Some(open) = after.find('{') else { break };
        let header = &after[..open];
        if name.is_empty() || header.contains(';') {
            rest = &after[..];
            continue;
        }
        let body_start = open + 1;
        let mut depth = 1;
        let mut end = body_start;
        for (i, c) in after[body_start..].char_indices() {
            match c {
                '{' => depth += 1,
                '}' => depth -= 1,
                _ => {}
            }
            if depth == 0 {
                end = body_start + i;
                break;
            }
        }
        if depth != 0 {
            break;
        }
        out.push((name, after[body_start..end].to_owned()));
        rest = &after[end..];
    }
    out
}

/// Top-level statements of a body, with the time of plain waits before each `trigger`.
fn triggers(body: &str) -> Vec<(f32, String)> {
    let mut out = vec![];
    let mut time = 0.;
    let mut depth = 0;
    let mut statement = String::new();
    for c in body.chars() {
        match c {
            '{' => depth += 1,
            '}' => depth -= 1,
            _ => {}
        }
        if depth > 0 {
            // Anything inside a block (loop, branch) makes the timeline unknown.
            if !statement.trim().is_empty() || c == '{' {
                return out;
            }
            continue;
        }
        if c != ';' {
            statement.push(c);
            continue;
        }
        let s: String = statement.split_whitespace().collect::<Vec<_>>().join("");
        statement.clear();
        if let Some(v) = s.strip_prefix("wait(").and_then(|v| v.strip_suffix(')')) {
            match v.parse::<f32>() {
                Ok(v) if v.is_finite() && v >= 0. => time += v,
                _ => return out,
            }
        } else if let Some(n) = s.strip_prefix("trigger(\"$").and_then(|v| v.strip_suffix("\")")) {
            out.push((time, n.to_owned()));
        } else if s.starts_with("waitfor") || s.starts_with("waitthread") || s.contains("waitFor")
            || s.starts_with("pause") || s.starts_with("waittill")
        {
            return out;
        }
    }
    out
}

fn read_scripts(assets: &mut Assets, name: &str) -> String {
    let mut pending = vec![format!("maps/{name}.scr")];
    let prefix = format!("maps/cinematics/{name}");
    pending.extend(assets.names().filter(|n| n.starts_with(&prefix) && n.ends_with(".scr")).map(str::to_owned));
    let mut seen = std::collections::BTreeSet::new();
    let mut text = String::new();
    while let Some(path) = pending.pop() {
        let path = path.replace('\\', "/").to_ascii_lowercase();
        if seen.len() > 64 || !seen.insert(path.clone()) || !assets.contains(&path) {
            continue;
        }
        let Ok(bytes) = assets.read(&path) else { continue };
        let clean = strip_comments(&String::from_utf8_lossy(&bytes));
        for line in clean.lines() {
            if let Some(inc) = line.trim().strip_prefix("#include") {
                let inc = inc.trim().trim_matches('"').to_ascii_lowercase();
                if !inc.starts_with("scripts/") {
                    pending.push(inc);
                }
            }
        }
        text.push_str(&clean);
        text.push('\n');
    }
    text
}

/// Build the thread -> quake table of a map; clears any running quake.
pub fn load(assets: &mut Assets, map: &Bsp, name: &str) -> Result<()> {
    let mut quakes = BTreeMap::new();
    for e in &map.entities {
        if e.get("classname").map(String::as_str) != Some("func_earthquake") {
            continue;
        }
        let Some(target) = e.get("targetname") else { continue };
        let num = |k: &str, d: f32| e.get(k).and_then(|s| s.parse::<f32>().ok()).filter(|v| v.is_finite()).unwrap_or(d);
        quakes.insert(target.clone(), Quake {
            magnitude: num("magnitude", 1.).clamp(0., 20.),
            duration: num("duration", 0.8).clamp(0., 60.),
            flags: e.get("spawnflags").and_then(|s| s.parse().ok()).unwrap_or(0),
        });
    }
    let mut schedule: BTreeMap<String, Vec<(f32, Quake)>> = BTreeMap::new();
    let mut sounds = BTreeMap::new();
    if !quakes.is_empty() {
        let text = read_scripts(assets, name);
        sounds = quake_sounds(&text, &quakes);
        for (thread, body) in functions(&text) {
            for (delay, target) in triggers(&body) {
                if let Some(q) = quakes.get(&target) {
                    schedule.entry(thread.clone()).or_default().push((delay, *q));
                }
            }
        }
    }
    STATE.with(|s| *s.borrow_mut() = State { schedule, sounds, ..Default::default() });
    Ok(())
}

fn sound_paths(statement: &str) -> Vec<String> {
    statement.split('"').skip(1).step_by(2)
        .filter(|p| p.starts_with("sound/") && p.ends_with(".wav"))
        .map(|p| p.to_ascii_lowercase())
        .collect()
}

/// Sounds played in the same wait-free step as a quake, and nowhere else in the script.
fn quake_sounds(text: &str, quakes: &BTreeMap<String, Quake>) -> BTreeMap<String, Quake> {
    let mut total: BTreeMap<String, usize> = BTreeMap::new();
    let mut paired: BTreeMap<String, (usize, Quake)> = BTreeMap::new();
    for statement in text.split(';') {
        for p in sound_paths(statement) {
            *total.entry(p).or_default() += 1;
        }
    }
    let mut step: Vec<String> = vec![];
    let mut flush = |step: &mut Vec<String>| {
        let quake = step.iter().find_map(|st| {
            let s: String = st.split_whitespace().collect();
            let n = s.split("trigger(\"$").nth(1)?.split('"').next()?;
            quakes.get(n).copied()
        });
        if let Some(q) = quake {
            for st in step.iter() {
                for p in sound_paths(st) {
                    paired.entry(p).or_insert((0, q)).0 += 1;
                }
            }
        }
        step.clear();
    };
    for statement in text.split(';') {
        let s: String = statement.split_whitespace().collect();
        let s = s.trim_start_matches(['{', '}']);
        if s.starts_with("wait") || s.contains("void") || s.contains("}") {
            flush(&mut step);
        }
        step.push(statement.to_owned());
    }
    flush(&mut step);
    paired.into_iter()
        .filter(|(p, (n, _))| total.get(p) == Some(n))
        .map(|(p, (_, q))| (p, q))
        .collect()
}

impl State {
    /// Start a quake now unless the same one already started this instant from another hook.
    fn begin(&mut self, q: Quake) {
        let now = self.time;
        if !self.active.iter().any(|(t, a)| *a == q && now - t < 0.1) {
            self.active.push((now, q));
        }
    }
}

/// The game played a sound: start the quake the script pairs with it, if any.
pub fn sound(path: &str) {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        if let Some(q) = s.sounds.get(&path.to_ascii_lowercase()).copied() {
            s.begin(q);
        }
    });
}

/// A script thread fired: queue the quakes its script triggers.
pub fn thread(name: &str) {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        let now = s.time;
        let list = s.schedule.get(name).cloned().unwrap_or_default();
        for (delay, q) in list {
            s.pending.push((now + delay, q));
        }
    });
}

/// Start a quake directly (for level code that plays the scripted moment itself).
pub fn start(q: Quake) {
    STATE.with(|s| s.borrow_mut().begin(q));
}

pub fn advance(dt: f32) {
    if !(dt.is_finite() && dt > 0.) {
        return;
    }
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.time += dt.min(0.25);
        let now = s.time;
        let due: Vec<_> = s.pending.iter().filter(|(t, _)| *t <= now).copied().collect();
        s.pending.retain(|(t, _)| *t > now);
        for (_, q) in due {
            s.begin(q);
        }
        s.active.retain(|(t0, q)| now - t0 < q.duration);
        let m = s.active.iter().filter_map(|(t0, q)| q.magnitude_at(now - t0)).fold(0., f32::max);
        if m <= 0. {
            s.jitter = Vec3::ZERO;
            return;
        }
        if now >= s.next_sample {
            s.next_sample = now + 0.05;
            let mut r = || {
                s.seed = s.seed.wrapping_mul(1664525).wrapping_add(1013904223);
                (s.seed >> 8) as f32 / (1u32 << 24) as f32 * 2. - 1.
            };
            let (a, b, c) = (r(), r(), r());
            s.jitter = vec3(a * m * 2., b * m * 2., c * m * 3.);
        }
    });
}

/// Current (pitch, yaw, roll) offset in degrees.
pub fn jitter() -> Vec3 {
    STATE.with(|s| s.borrow().jitter)
}

/// Shake a view: returns the new target and up vector.
pub fn apply(eye: Vec3, target: Vec3, up: Vec3) -> (Vec3, Vec3) {
    let j = jitter();
    if j == Vec3::ZERO {
        return (target, up);
    }
    let forward = (target - eye).normalize_or_zero();
    if forward == Vec3::ZERO {
        return (target, up);
    }
    let right = forward.cross(up).normalize_or_zero();
    let real_up = right.cross(forward);
    // Positive pitch looks down, as in Quake angles; yaw turns left; roll about forward.
    let r = Quat::from_axis_angle(up.normalize_or_zero(), j.y.to_radians())
        * Quat::from_axis_angle(right, -j.x.to_radians());
    let f = r * forward;
    let u = Quat::from_axis_angle(f, j.z.to_radians()) * (r * real_up);
    (eye + f * (target - eye).length(), u)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ramps_like_native_think() {
        let q = Quake { magnitude: 1.2, duration: 1., flags: 0 };
        assert!((q.magnitude_at(0.165).unwrap() - 0.6).abs() < 1e-3);
        assert_eq!(q.magnitude_at(0.5), Some(1.2));
        assert!((q.magnitude_at(0.825).unwrap() - 0.6).abs() < 1e-2);
        assert_eq!(q.magnitude_at(1.0), None);
        let flat = Quake { flags: 3, ..q };
        assert_eq!(flat.magnitude_at(0.01), Some(1.2));
        assert_eq!(flat.magnitude_at(0.99), Some(1.2));
    }
    #[test]
    fn reads_top_level_waits_only() {
        let body = "wait(1.5); trigger(\"$q1\"); wait( .5 ); trigger( \"$q2\" ); while(1) { trigger(\"$q3\"); }";
        assert_eq!(triggers(body), vec![(1.5, "q1".into()), (2., "q2".into())]);
        assert!(triggers("waitfor($x); trigger(\"$q\");").is_empty());
        let f = functions("void A() { wait(1); trigger(\"$q\"); }\nvoid B();\nvoid C() { if (x) { y(); } }");
        assert_eq!(f.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(), ["A", "C"]);
    }
    #[test]
    fn pairs_sounds_only_used_with_a_quake() {
        let mut quakes = BTreeMap::new();
        let q = Quake { magnitude: 0.3, duration: 0.8, flags: 0 };
        quakes.insert("bridge_quake1".to_owned(), q);
        let text = "void A() { wait(1); trigger( \"$bridge_quake1\" ); $d.playsound( \"sound/slam.wav\", 8 ); \
            $d.playsound(\"sound/other.wav\"); wait(2); $e.playsound(\"sound/later.wav\"); }\n\
            void B() { $x.playsound(\"sound/other.wav\"); }";
        let m = quake_sounds(text, &quakes);
        assert_eq!(m.keys().collect::<Vec<_>>(), ["sound/slam.wav"]);
    }
    #[test]
    fn shake_is_bounded() {
        let q = Quake { magnitude: 1.2, duration: 2., flags: 3 };
        start(q);
        advance(0.1);
        let j = jitter();
        assert!(j != Vec3::ZERO && j.x.abs() <= 2.4 && j.z.abs() <= 3.6);
        let (t, u) = apply(Vec3::ZERO, vec3(100., 0., 0.), Vec3::Z);
        assert!((t.length() - 100.).abs() < 1e-3 && (u.length() - 1.).abs() < 1e-3);
        for _ in 0..12 {
            advance(0.25);
        }
        assert_eq!(jitter(), Vec3::ZERO);
    }
}
