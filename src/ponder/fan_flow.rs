//! Scene-local reproduction of AirCurrent + AirFlowParticle for the
//! north-facing, unprocessed current in the original FanScenes.direction.
//! Never queries a live world or piston, and not a public chapter on its own.
#[derive(Copy, Clone, Debug, PartialEq)]
pub(super) struct Flow {
    pub max: f64,
    pub pushing: bool,
}
impl Flow {
    /// The real template's open north segment, after its actual loaded/shape
    /// limit. Callers pass the real available reach; no assumption about level
    /// bounds is encoded by this helper.
    pub(super) fn from_north_rpm(rpm: f64, clear_reach: f64) -> Option<Self> {
        if !rpm.is_finite() || !clear_reach.is_finite() || rpm == 0. {
            return None;
        }
        let original = 3. + 17. * (rpm.abs() / 256.).min(1.);
        let max = original.min(clear_reach);
        (max >= 0.25).then_some(Self {
            max,
            pushing: rpm < 0.,
        })
    }
    // Local coordinate d from the north face: z = 4.0 - d.
    pub(super) fn emit(
        self,
        lateral: [f64; 3],
        density_sample: f32,
        density: f32,
    ) -> Option<Speck> {
        if !(0.0..=1.).contains(&density)
            || !(0.0..1.).contains(&density_sample)
            || density_sample >= density
            || !lateral.iter().all(|v| (-0.25..=0.25).contains(v))
        {
            return None;
        }
        Some(Speck {
            pos: [
                1.5 + lateral[0],
                1.5 + lateral[1],
                4. - if self.pushing { 0. } else { self.max } + lateral[2],
            ],
            frame: 7,
            age: 0,
        })
    }
}
#[derive(Copy, Clone, Debug, PartialEq)]
pub(super) struct Speck {
    pub pos: [f64; 3],
    pub frame: u8,
    pub age: u8,
}
impl Speck {
    /// The Java provider calls sprites.get(selector,8), not sprites[selector].
    /// Its original array is [generic_7,…,generic_0].
    pub(super) fn generic_sprite(&self) -> u8 {
        7 - self.frame * 7 / 8
    }

    pub(super) fn step(&mut self, f: Flow, jitter: u8) -> bool {
        if self.age >= 40 || jitter >= 4 {
            return false;
        }
        self.age += 1;
        let [x, y, z] = self.pos;
        let d = (z - 4.5).abs() - 0.5;
        if !(0.75..2.25).contains(&x)
            || !(0.75..2.25).contains(&y)
            || !(4. - f.max - 0.25..4.25).contains(&z)
            || d > f.max + 1.
            || d < -0.25
        {
            return false;
        }
        self.frame = ((d / f.max * 8. + f64::from(jitter)).clamp(0., 7.)) as u8;
        let advance = (f.max - (d - 1.)) * 0.5 / 8.;
        self.pos[2] += if f.pushing { -advance } else { advance };
        true
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn same_real_north_face_changes_between_source_and_end_without_flipping_face() {
        let push = Flow::from_north_rpm(-32., 100.).unwrap();
        let pull = Flow::from_north_rpm(32., 100.).unwrap();
        let fast = Flow::from_north_rpm(-128., 100.).unwrap();
        assert_eq!(push.max, 5.125);
        assert_eq!(pull.max, 5.125);
        assert_eq!(fast.max, 11.5);
        let mut a = push.emit([0.; 3], 0.1, 0.5).unwrap();
        assert_eq!(a.pos, [1.5, 1.5, 4.]);
        assert_eq!(a.frame, 7);
        assert_eq!(a.generic_sprite(), 1);
        let mut b = pull.emit([0.; 3], 0.1, 0.5).unwrap();
        assert_eq!(b.pos, [1.5, 1.5, -1.125]);
        a.step(push, 2);
        b.step(pull, 2);
        assert_eq!(a.frame, 2);
        assert_eq!(a.generic_sprite(), 6);
        assert_eq!(b.frame, 7);
        assert_eq!(a.pos[2], 3.6171875);
        assert_eq!(b.pos[2], -1.0625);
        let mut quick = fast.emit([0.; 3], 0.1, 0.5).unwrap();
        quick.step(fast, 0);
        assert!(quick.pos[2] < a.pos[2]);
        assert!(push.emit([0.; 3], 0.5, 0.5).is_none());
        assert!(push.emit([0.26, 0., 0.], 0., 1.).is_none());
        assert_eq!(Flow::from_north_rpm(-256., 3.5).unwrap().max, 3.5);
        assert!(Flow::from_north_rpm(0., 3.).is_none());
    }
}

// New particle stays scene-local. The option's three values are *not* world
// velocity: provider has no world and reconstructs the actual scene speed at
// each tick, including the signed edges for already-flying cohorts.
const ID: &str = "physblock:ponder_fan_current";
static KEY: std::sync::OnceLock<mod_api::ParticleKey> = std::sync::OnceLock::new();
pub(super) fn register(r: &mut dyn mod_api::Registrar) {
    let _ = KEY.set(r.particle_key(ID));
}
pub(super) fn register_provider(e: &mut mod_api::RegisterParticleProvidersEvent<'_>) {
    e.providers
        .register(ID.into(), std::sync::Arc::new(Provider));
}
fn hash(t: u32, i: u32) -> u32 {
    let mut n = t.wrapping_mul(0x9e3779b9) ^ i.wrapping_mul(0x85ebca6b);
    n ^= n >> 16;
    n = n.wrapping_mul(0x7feb352d);
    n ^= n >> 15;
    n.wrapping_mul(0x846ca68b) ^ (n >> 16)
}
fn sample(t: u32, i: u32) -> f64 {
    f64::from(hash(t, i) >> 8) / 16777216.
}
fn at(t: u16) -> Option<Flow> {
    Flow::from_north_rpm(f64::from(super::fan::north_rpm(t)), 20.)
}
fn born(t: u32) -> Option<Speck> {
    if t <= 15 {
        return None;
    }
    let f = at(t.min(298) as u16)?;
    let s = t;
    f.emit(
        std::array::from_fn(|i| sample(s, i as u32 + 1) * 0.5 - 0.25),
        sample(s, 0) as f32,
        0.5,
    )
}
pub(super) fn add(out: &mut Vec<mod_api::SceneParticle>, t: u32) {
    if let (Some(k), Some(s)) = (KEY.get(), born(t)) {
        out.push(mod_api::SceneParticle::new(
            mod_api::ParticleOptions::simple(*k),
            s.pos,
            [f64::from(t), 0., 0.],
        ));
    }
}
struct Provider;
impl mod_api::ParticleProvider for Provider {
    fn tick(&self, p: &mut mod_api::ModParticle) {
        let [tick, zero, zero2] = p.velocity;
        if !(16. ..=f64::from(u32::MAX)).contains(&tick)
            || tick.fract() != 0.
            || zero != 0.
            || zero2 != 0.
            || !(1..=40).contains(&p.age)
        {
            p.removed = true;
            return;
        }
        let birth = tick as u32;
        let sim = birth.saturating_add((p.age - 1) as u32).min(298) as u16;
        let Some(flow) = at(sim) else {
            p.removed = true;
            return;
        };
        let mut s = Speck {
            pos: p.position,
            frame: 7,
            age: (p.age - 1) as u8,
        };
        if !s.step(flow, (hash(birth, 50 + p.age as u32) & 3) as u8) {
            p.removed = true;
            return;
        }
        p.position = s.pos;
        p.frame = u32::from(7 - s.generic_sprite());
        p.lifetime = 40;
        p.size = (0.1 * (0.5 + sample(birth, 6) * 0.5) * 2. * 0.75) as f32;
        p.rgba = [238. / 255., 238. / 255., 238. / 255., 0.25];
    }
}

#[cfg(test)]
mod provider_tests {
    use super::*;
    use mod_api::{ModParticle, ParticleProvider};
    fn blank(t: u16, pos: [f64; 3], age: i32) -> ModParticle {
        ModParticle {
            position: pos,
            previous: pos,
            velocity: [f64::from(t), 0., 0.],
            age,
            lifetime: 40,
            size: 0.,
            rgba: [0.; 4],
            frame: 0,
            removed: false,
            state: [0.; 4],
        }
    }
    #[test]
    fn crossing_source_toggle_already_born_particle_reverses_and_after_final_switch_accelerates() {
        let mut q = blank(166, [1.5, 1.5, 3.], 1);
        Provider.tick(&mut q);
        let a = q.position[2];
        assert!(a < 3. && !q.removed);
        q.age += 1;
        q.previous = q.position;
        Provider.tick(&mut q);
        assert!(q.position[2] > a && !q.removed);
        let mut b = blank(267, [1.5, 1.5, 3.], 1);
        Provider.tick(&mut b);
        let a = b.position[2];
        assert!(a > 3.);
        b.age += 1;
        Provider.tick(&mut b);
        assert!(b.position[2] < a - 0.6);
        assert_eq!(b.rgba, [238. / 255., 238. / 255., 238. / 255., 0.25]);
        assert!(b.size >= 0.075 && b.size < 0.15 && b.frame < 8);
        b.age = 41;
        Provider.tick(&mut b);
        assert!(b.removed);
        assert!((0..=15).all(|i| born(i).is_none()));
        let mut after = blank(1024, [1.5, 1.5, 3.], 1);
        Provider.tick(&mut after);
        assert!(!after.removed && after.position[2] < 2.4);
        assert!((1050..1100).any(|i| born(i).is_some()));
        let live = (16..=298)
            .filter(|&i| born(i).is_some())
            .collect::<Vec<_>>();
        assert!(live.len() > 100 && live.len() < 185);
        assert_eq!(
            live,
            (16..=298)
                .filter(|&i| born(i).is_some())
                .collect::<Vec<_>>()
        );
    }
}
