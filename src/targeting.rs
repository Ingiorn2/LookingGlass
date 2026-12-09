//! Cosmetic world-space aim marker using the supplied target emitter.
use crate::{assets::Assets, combat, environment::Atmosphere, particles::Attached};
use anyhow::{ensure, Context, Result};
use macroquad::prelude::*;

#[derive(Clone, Copy)]
struct Rule {
    kind: u8,
    range: f32,
}
impl Rule {
    fn read(text: &str) -> Result<Self> {
        let mut rule = Self {
            kind: 1,
            range: 1000.,
        };
        for line in crate::materials::lines(text) {
            match line[0].as_str() {
                "reticle" => rule.kind = line.get(1).context("Missing reticle kind")?.parse()?,
                "maxrange" => rule.range = line.get(1).context("Missing aim range")?.parse()?,
                _ => {}
            }
        }
        ensure!(
            rule.kind <= 4 && rule.range.is_finite() && (1. ..=30000.).contains(&rule.range),
            "Invalid aim marker rule"
        );
        Ok(rule)
    }
}

fn endpoint(ctx: &combat::Context<'_>, eye: Vec3, direction: Vec3, rule: Rule) -> Option<Vec3> {
    if rule.kind == 0 || !eye.is_finite() {
        return None;
    }
    let direction = direction.try_normalize()?;
    let end = eye + direction * rule.range;
    // Start at the player's sight origin so a nearby wall cannot be skipped by
    // an authored minimum range. The view camera may be behind or beside Alice.
    let wall = ctx.world.sweep(eye, end, Vec3::ZERO);
    if wall.start_solid || wall.all_solid {
        return None;
    }
    let fraction = combat::contact(ctx, eye, end, 0.).map_or(wall.fraction, |(_, f)| f);
    // Native endpoint markers float in front of the contact rather than z-fight
    // with its surface. A ray without contact still has a bounded marker.
    Some(eye.lerp(end, fraction * 0.9))
}

pub struct Sight {
    pub eye: Vec3,
    pub direction: Vec3,
    /// None suppresses the marker for menus, performances and unavailable weapons.
    pub weapon: Option<usize>,
    /// Handheld: Alice's shot counter. A change restarts the idle fade; None
    /// (the co-op preview) keeps the marker at full strength.
    pub shots: Option<u64>,
}
/// Handheld, from the original Player reticle update (fgame): with reticle 2
/// (Cards, Jacks), and with reticle 3 (Mallet) when the enemy lies within
/// this view alignment, the locked enemy gets two markers circling it in
/// opposite phase, at the angle level.time * 8 radians.
const ORBIT_SPEED: f32 = 8.;
const MALLET_ALIGNMENT: f32 = 0.95;
/// Seconds after the last shot before the marker starts fading, how much it
/// fades per second, and its faintest strength.
const FADE_AFTER: f32 = 10.;
const FADE_RATE: f32 = 0.1;
const FADE_FLOOR: f32 = 0.15;

/// The enemy circled by an orbiting marker, its centre and orbit radius.
/// The radius is the original's half entity radius (|size| / 4), the value
/// it uses when a model sets no "reticlesize".
fn orbit(ctx: &combat::Context<'_>, sight: &Sight, rule: Rule) -> Option<(Vec3, f32)> {
    if !matches!(rule.kind, 2 | 3) || !sight.eye.is_finite() {
        return None;
    }
    let id = crate::weapons::acquire_target(ctx, sight.eye, sight.direction)?;
    let target = ctx.targets.iter().find(|t| t.id == id)?;
    let from = sight.eye - Vec3::Z * 20.;
    let aligned = (target.center - from)
        .normalize_or_zero()
        .dot(sight.direction.normalize_or_zero());
    (rule.kind == 2 || aligned > MALLET_ALIGNMENT)
        .then_some((target.center, target.half.length() * 0.5))
}
fn fade(idle: f32) -> f32 {
    if idle < FADE_AFTER {
        1.
    } else {
        (1. - (idle - FADE_AFTER) * FADE_RATE).max(FADE_FLOOR)
    }
}

pub struct Pointer {
    effect: Attached,
    /// The second marker of an orbit, opposite the first.
    second: Attached,
    rules: Vec<Rule>,
    age: f32,
    /// Weapon, marker position (the enemy's centre while orbiting), orbiting.
    previous: Option<(usize, Vec3, bool)>,
    idle: f32,
    shots: Option<u64>,
    /// Opacity factor currently applied to both effects.
    strength: f32,
}
impl Pointer {
    pub(crate) fn visible(&self) -> bool { self.previous.is_some() }
    pub fn load(assets: &mut Assets) -> Result<Self> {
        let mut rules = Vec::new();
        for (name, _) in crate::inventory::WEAPONS {
            rules.push(Rule::read(&String::from_utf8_lossy(
                &assets.read(&format!("models/w_{name}.tik"))?,
            ))?);
        }
        let materials = crate::texture::read_materials(assets)?;
        let mut effect = Attached::load(assets, "fx_emitter_target", &materials)?
            .context("Missing aim marker emitters")?;
        // Overlapping additive births otherwise turn this sight into a large,
        // saturated flare. Keep the local artwork as a subdued aiming point.
        effect.attenuate(0.1);
        Ok(Self {
            second: effect.fork(),
            effect,
            rules,
            age: 0.,
            previous: None,
            idle: 0.,
            shots: None,
            strength: 1.,
        })
    }
    pub fn draw(
        &mut self,
        ctx: &combat::Context<'_>,
        sight: Sight,
        dt: f32,
        camera: Vec3,
        atmosphere: &Atmosphere,
    ) {
        let dt = dt.clamp(0., 0.1);
        match sight.shots {
            Some(s) if self.shots == Some(s) => self.idle += dt,
            Some(s) => {
                self.shots = Some(s);
                self.idle = 0.;
            }
            None => self.idle = 0.,
        }
        let point = sight.weapon.and_then(|weapon| {
            let rule = *self.rules.get(weapon)?;
            if rule.kind == 0 {
                return None;
            }
            match orbit(ctx, &sight, rule) {
                Some((center, radius)) => Some((weapon, rule, center, Some(radius))),
                None => Some((
                    weapon,
                    rule,
                    endpoint(ctx, sight.eye, sight.direction, rule)?,
                    None,
                )),
            }
        });
        let Some((weapon, rule, position, radius)) = point else {
            self.previous = None;
            self.age = 0.;
            return;
        };
        // Locking on keeps the original marker at full strength.
        if radius.is_some() {
            self.idle = 0.;
        }
        let strength = fade(self.idle);
        if (strength - self.strength).abs() > 0.001 {
            let factor = strength / self.strength;
            self.effect.scale_opacity(factor);
            self.second.scale_opacity(factor);
            self.strength = strength;
        }
        // Do not leave a trail at the previous map, after a teleport, or when
        // swapping to another marker type. Ordinary small aim motion keeps it.
        if self.previous.is_none_or(|(w, p, o)| {
            w != weapon || o != radius.is_some() || p.distance(position) > 256.
        }) {
            self.effect = self.effect.fork();
            self.second = self.second.fork();
            self.age = 0.;
        }
        self.previous = Some((weapon, position, radius.is_some()));
        self.age += dt;
        let color = if rule.kind == 4 { "red" } else { "blue" };
        let at = |translation| crate::skeletal::Transform {
            translation,
            rotation: Quat::IDENTITY,
        };
        match radius {
            Some(r) => {
                let offset =
                    |t: f32| vec3((t * ORBIT_SPEED).sin() * r, (t * ORBIT_SPEED).cos() * r, 0.);
                self.effect.draw(
                    self.age,
                    0.2,
                    |t, _| at(position + offset(t)),
                    |name, _, _| name == color,
                    camera,
                    atmosphere,
                );
                self.second.draw(
                    self.age,
                    0.2,
                    |t, _| at(position - offset(t)),
                    |name, _, _| name == color,
                    camera,
                    atmosphere,
                );
            }
            None => self.effect.draw(
                self.age,
                0.2,
                |_, _| at(position),
                |name, _, _| name == color,
                camera,
                atmosphere,
            ),
        }
    }
}

pub async fn render_check(assets: &mut Assets) -> Result<()> {
    use crate::{collision::World, environment::Atmosphere};
    std::fs::create_dir_all("private/aim-pointer-captures")?;
    let world = World::fixture(&[(vec3(300., -300., -100.), vec3(310., 300., 300.))]);
    let ctx = combat::Context {
        world: &world,
        targets: &[],
    };
    let camera = Camera3D {
        position: vec3(-120., -100., 80.),
        target: vec3(270., 0., 48.),
        up: Vec3::Z,
        fovy: 60_f32.to_radians(),
        z_near: 1.,
        z_far: 10000.,
        ..Default::default()
    };
    let atmosphere = Atmosphere::default();
    let mut pointer = Pointer::load(assets)?;
    for (name, weapon, blocked, visible) in [
        ("blue", Some(0), false, true),
        ("red", Some(8), false, true),
        ("disabled-weapon", Some(6), false, false),
        ("hidden-context", None, false, false),
        ("occluded", Some(0), true, false),
    ] {
        let mut images = Vec::new();
        for draw_pointer in [false, true] {
            gl_use_default_material();
            clear_background(BLACK);
            crate::render::clear_view_depth();
            set_camera(&camera);
            crate::render_fx::begin_view(&camera, 1., &atmosphere, false);
            draw_cube(vec3(305., 0., 100.), vec3(10., 600., 400.), None, GRAY);
            if blocked {
                draw_cube(vec3(210., 0., 80.), vec3(10., 500., 400.), None, GRAY);
            }
            if draw_pointer {
                pointer.draw(
                    &ctx,
                    Sight {
                        eye: vec3(0., 0., 48.),
                        direction: Vec3::X,
                        weapon,
                        shots: None,
                    },
                    0.1,
                    camera.position,
                    &atmosphere,
                );
            }
            crate::render_fx::finish();
            images.push(crate::character::visibility_image());
            if draw_pointer {
                crate::viewer::save_capture(std::path::Path::new(&format!(
                    "private/aim-pointer-captures/{name}.png"
                )))?;
            }
            set_default_camera();
            next_frame().await;
        }
        let pixels = crate::character::visible_pixels(&images[0], &images[1]);
        ensure!(
            if visible { pixels > 20 } else { pixels == 0 },
            "Aim marker {name}: unexpected {pixels} pixels"
        );
        println!("PASS aim marker {name}: {pixels} pixels");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collision::World;
    #[test]
    fn marker_stops_at_the_first_world_or_actor_contact() {
        let world = World::fixture(&[(vec3(100., -100., -100.), vec3(110., 100., 100.))]);
        let mut ctx = combat::Context {
            world: &world,
            targets: &[],
        };
        let rule = Rule {
            kind: 1,
            range: 1000.,
        };
        let wall = endpoint(&ctx, Vec3::ZERO, Vec3::X, rule).unwrap();
        assert!((wall.x - 90.).abs() < 0.1);
        let actors = [combat::Target {
            id: 1,
            center: vec3(60., 0., 0.),
            half: Vec3::splat(10.),
        }];
        ctx.targets = &actors;
        assert!((endpoint(&ctx, Vec3::ZERO, Vec3::X, rule).unwrap().x - 45.).abs() < 0.1);
        let hidden = [combat::Target {
            center: vec3(200., 0., 0.),
            ..actors[0]
        }];
        ctx.targets = &hidden;
        assert_eq!(endpoint(&ctx, Vec3::ZERO, Vec3::X, rule), Some(wall));
        assert!(endpoint(&ctx, vec3(105., 0., 0.), Vec3::X, rule).is_none());
        assert!(endpoint(&ctx, Vec3::ZERO, Vec3::ZERO, rule).is_none());
        assert!(endpoint(&ctx, Vec3::ZERO, Vec3::X, Rule { kind: 0, ..rule }).is_none());
        assert_eq!(
            endpoint(&ctx, Vec3::ZERO, Vec3::Y, rule),
            Some(Vec3::Y * 900.)
        );
    }
    #[test]
    fn idle_marker_fades_like_the_original_after_ten_seconds() {
        assert_eq!(fade(0.), 1.);
        assert_eq!(fade(9.9), 1.);
        assert!((fade(15.) - 0.5).abs() < 1e-6);
        assert_eq!(fade(60.), FADE_FLOOR);
    }
    #[test]
    fn cards_circle_the_locked_enemy_and_the_mallet_only_when_aligned() {
        let world = World::fixture(&[]);
        let targets = [combat::Target {
            id: 3,
            center: vec3(300., 120., 28.),
            half: vec3(16., 16., 36.),
        }];
        let ctx = combat::Context {
            world: &world,
            targets: &targets,
        };
        let sight = Sight {
            eye: vec3(0., 0., 48.),
            direction: Vec3::X,
            weapon: Some(1),
            shots: None,
        };
        let cards = Rule {
            kind: 2,
            range: 3000.,
        };
        let (center, radius) = orbit(&ctx, &sight, cards).unwrap();
        assert_eq!(center, targets[0].center);
        assert!((radius - targets[0].half.length() * 0.5).abs() < 1e-4);
        // About 22 degrees off: inside the 90-degree cone, outside the mallet's.
        let mallet = Rule { kind: 3, ..cards };
        assert!(orbit(&ctx, &sight, mallet).is_none());
        let ahead = Sight {
            direction: (targets[0].center - vec3(0., 0., 28.)).normalize(),
            ..sight
        };
        assert!(orbit(&ctx, &ahead, mallet).is_some());
        assert!(orbit(&ctx, &sight, Rule { kind: 1, ..cards }).is_none());
    }
    #[test]
    fn reads_primary_weapon_rules_without_using_alternate_or_comments() {
        let rule = Rule::read(
            "// reticle 0\nreticle 2\nalternate reticle 3\nmaxrange 3000\nalternate maxrange 6000",
        )
        .unwrap();
        assert_eq!(rule.kind, 2);
        assert_eq!(rule.range, 3000.);
        assert_eq!(Rule::read("").unwrap().kind, 1);
        assert!(Rule::read("maxrange NaN").is_err());
    }
}
