//! Original Create 6.0.10-280 (MIT) RotationIndicatorParticle,
//! CreateSceneBuilder.WorldInstructions::rotationIndicator, IRotate.SpeedLevel
//! and CogWheelBlock particle radii. The references in the Horizon descriptor
//! use the same vanilla glitter sprite set; no texture/artwork is bundled.
use mod_api::{ModParticle, ParticleKey, ParticleOptions, ParticleProvider, SceneParticle};
use rapier3d_f64::glamx::DVec3;
use std::sync::{Arc, OnceLock};

const ID: &str = "physblock:ponder_rotation_indicator";
static KEY: OnceLock<ParticleKey> = OnceLock::new();

pub(super) fn register(r: &mut dyn mod_api::Registrar) {
    let _ = KEY.set(r.particle_key(ID));
}

pub(crate) fn register_provider(e: &mut mod_api::RegisterParticleProvidersEvent<'_>) {
    e.providers.register(ID.into(), Arc::new(Orbit));
}

pub(super) fn emit(out: &mut Vec<SceneParticle>, pos: [i32; 3], axis: usize, rpm: f32, direction: bool, small: bool) {
    let Some(key) = KEY.get() else { return };
    let center = pos.map(|n| f64::from(n) + 0.5);
    let start = if direction { 20 } else if small { 40 } else { 0 };
    for i in start..start + 20 {
        // This typed local provider takes axis, speed and deterministic cohort
        // ordinal as opaque inputs; velocity is not applied to world movement.
        out.push(SceneParticle::new(
            ParticleOptions::simple(*key),
            center,
            [axis as f64, f64::from(rpm), f64::from(i)],
        ));
    }
}

struct Orbit;

fn spec(rpm: f64, direction: bool) -> (f64, [f32; 3]) {
    let (rate, color): (f64, u32) = match rpm.abs() {
        v if v >= 100. => (30., 0xff55ff),
        v if v >= 30. => (20., 0x0084ff),
        v if v >= 1. => (10., 0x22ff22),
        _ => (0., 0),
    };
    let color = if direction { if rpm > 0. { 0xeb5e0b } else { 0x1687a7 } } else { color };
    (rate * rpm.signum(), [16, 8, 0].map(|i| (color >> i & 255) as f32 / 255.))
}

fn orbit_offset(axis: usize, speed: f64, age: i32, lifetime: i32, small: bool) -> [f64; 3] {
    // Offset follows the original quarter-circle orientation, and radius
    // interpolates by .1 toward 1.125 AFTER each position update.
    let (initial, target) = if small { (0.75, 0.65) } else { (1.0, 1.125) };
    let radius = target + (initial - target) * 0.9_f64.powi(age.saturating_sub(1));
    let time = f64::from(age);
    let mut angle = (time * speed) % 360. - speed / 2. * time * time / f64::from(lifetime);
    if axis == 1 && speed < 0. {
        angle += 180.;
    }
    let base = if axis == 1 { DVec3::X } else { DVec3::Y };
    crate::factory::rotate(base * radius, angle, axis).to_array()
}

impl ParticleProvider for Orbit {
    fn tick(&self, p: &mut ModParticle) {
        let [axis, rpm, i] = p.velocity;
        if !(0. ..=2.).contains(&axis) || axis.fract() != 0.
            || !(-256. ..=256.).contains(&rpm) || !(0. ..60.).contains(&i) || i.fract() != 0.
        {
            p.removed = true;
            return;
        }
        let (rate, color) = spec(rpm, (20. ..40.).contains(&i));
        if p.age == 1 {
            p.state = [p.position[0], p.position[1], p.position[2], 1.];
            // Original RNG chose lifespan + rand.nextInt(32) and the inherited
            // random size per particle. Replay is deterministic on the port.
            let id = i as u32 ^ (p.position[0].to_bits() >> 31) as u32;
            let r = id.wrapping_mul(0x9e3779b9).rotate_left(7) ^ 0x85ebca6b;
            p.lifetime = 20 + (r & 31) as i32;
            p.size = 0.15 * (0.5 + (r >> 8) as f32 * (0.5 / 16777215.));
        }
        if p.state[3] != 1. || p.lifetime < 20 {
            p.removed = true;
            return;
        }
        let offset = orbit_offset(axis as usize, rate, p.age, p.lifetime, i >= 20.);
        p.position = std::array::from_fn(|j| p.state[j] + offset[j]);
        if p.age == 1 {
            // Start on the orbit, not a false interpolation from the rotor's centre.
            p.previous = p.position;
        }
        let tail = (p.age - p.lifetime / 2).max(0);
        let whiten = 0.5 * 0.8_f32.powi(tail);
        p.rgba = [
            color[0] + (1. - color[0]) * whiten,
            color[1] + (1. - color[1]) * whiten,
            color[2] + (1. - color[2]) * whiten,
            1. - tail as f32 / p.lifetime as f32,
        ];
        p.frame = ((p.age * 7 / p.lifetime).clamp(0, 7)) as u32;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn original_large_radial_axes_and_speed_bands() {
        assert_eq!(spec(16., false), (10., [34. / 255., 1., 34. / 255.]));
        assert_eq!((spec(29., false).0, spec(30., false).0, spec(100., false).0), (10., 20., 30.));
        assert_eq!(spec(32., true), (20., [235. / 255., 94. / 255., 11. / 255.]));
        assert_eq!(spec(-32., true), (-20., [22. / 255., 135. / 255., 167. / 255.]));
        let x = orbit_offset(0, 10., 1, 36, false);
        let y = orbit_offset(1, 10., 1, 36, false);
        assert_eq!(x[0], 0.);
        assert_eq!(y[1], 0.);
        assert!((DVec3::from_array(x).length() - 1.).abs() < 1e-9);
        let next = DVec3::from_array(orbit_offset(1, -10., 2, 36, false));
        assert!((next.length() - 1.0125).abs() < 1e-9);
        assert!(next.x < 0.);
        let small = DVec3::from_array(orbit_offset(0, 20., 2, 36, true));
        assert!((small.length() - 0.74).abs() < 1e-9);
    }
}
