//! Native `func_fulcrum`: a brush that tilts towards the weight standing on it.
//! Keys from fgamex86 (`Fulcrum`): `speed` (default 48), `limit` (angular limit),
//! `resetspeed` (defaults to 0.002 * speed), `dampening` (0.95); spawnflag 2 stops
//! the pitch (y) lean, 4 the roll (x) lean. Shared by every map that places one.
use macroquad::prelude::*;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Params {
    pub speed: f32,
    pub limit: f32,
    pub reset: f32,
    pub dampening: f32,
    pub flags: u32,
    /// Half extents of the brush model, used to turn a rider's offset into a lean.
    pub span: Vec3,
}

impl Params {
    pub fn from_entity(e: &BTreeMap<String, String>, min: Vec3, max: Vec3) -> Self {
        let num = |key: &str, default: f32| {
            e.get(key)
                .and_then(|s| s.parse::<f32>().ok())
                .filter(|v| v.is_finite())
                .unwrap_or(default)
        };
        let speed = num("speed", 48.);
        Self {
            speed,
            limit: num("limit", 90.).clamp(0., 90.),
            reset: num("resetspeed", speed * 0.002),
            dampening: num("dampening", 0.95),
            flags: e.get("spawnflags").and_then(|s| s.parse().ok()).unwrap_or(0),
            span: min.abs().max(max.abs()).max(Vec3::ONE),
        }
    }

    /// Advance the tilt (x = roll, y = pitch, degrees). `loads` are rider feet in the
    /// brush's local frame (relative to its origin, current tilt removed).
    pub fn step(&self, old: Vec2, loads: &[Vec3], dt: f32) -> Vec2 {
        if !(dt.is_finite() && dt > 0.) || !old.is_finite() {
            return Vec2::ZERO;
        }
        let velocity = if loads.is_empty() {
            -old * self.reset * 20. * self.dampening
        } else {
            let local = loads.iter().copied().sum::<Vec3>() / loads.len() as f32;
            let mut v = vec2(-local.y / self.span.y, local.x / self.span.x)
                .clamp(Vec2::splat(-1.), Vec2::ONE)
                * self.speed;
            if self.flags & 2 != 0 {
                v.y = 0.;
            }
            if self.flags & 4 != 0 {
                v.x = 0.;
            }
            v
        };
        let mut tilt = (old + velocity * dt).clamp(Vec2::splat(-self.limit), Vec2::splat(self.limit));
        if loads.is_empty() && tilt.abs().max_element() < 0.01 {
            tilt = Vec2::ZERO;
        }
        tilt
    }
}

/// Local rotation of a tilt, applied after any scripted orientation.
pub fn rotation(tilt: Vec2) -> Quat {
    Quat::from_rotation_y(tilt.y.to_radians()) * Quat::from_rotation_x(tilt.x.to_radians())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn params() -> Params {
        let mut e = BTreeMap::new();
        e.insert("speed".into(), "8".into());
        e.insert("limit".into(), "14".into());
        e.insert("resetspeed".into(), ".05".into());
        Params::from_entity(&e, vec3(-353., -457., -16.), vec3(351., 455., 16.))
    }
    #[test]
    fn leans_towards_rider_and_stops_at_limit() {
        let p = params();
        let mut t = Vec2::ZERO;
        for _ in 0..200 {
            t = p.step(t, &[vec3(300., 0., 16.)], 0.05);
        }
        assert_eq!(t, vec2(0., 14.));
        // Alice at +x: pitch about y lowers the +x side.
        assert!((rotation(t) * vec3(300., 0., 0.)).z < 0.);
    }
    #[test]
    fn returns_slowly_without_weight() {
        let p = params();
        let t = p.step(vec2(0., 14.), &[], 0.05);
        assert!(t.y < 14. && t.y > 13.);
        let mut t = vec2(0., 14.);
        for _ in 0..2000 {
            t = p.step(t, &[], 0.05);
        }
        assert_eq!(t, Vec2::ZERO);
    }
    #[test]
    fn flag_two_locks_pitch() {
        let mut p = params();
        p.flags = 2;
        assert_eq!(p.step(Vec2::ZERO, &[vec3(300., 300., 0.)], 0.1).y, 0.);
    }
}
