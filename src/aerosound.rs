//! Create Aeronautics (MIT, The Creators of Aeronautics): sounds that go on while something runs,
//! and its small particles. `BalloonBurnerSoundInstance`, `PropellerBearingSoundInstance`,
//! `AeroSoundDistUtil`, `HotAirEmberParticle`, `LevititeSparkleParticle`.

use super::*;
use mod_api::{SoundPlay, SoundRef, SoundSource, SoundState};
use std::collections::BTreeMap;

/// One loop: which sound, and whose it is (all burners share one).
pub(crate) type Key = (&'static str, [i32; 3]);

struct Loop {
    sound: SoundRef,
    kept: bool,
}

#[derive(Default)]
struct All {
    loops: BTreeMap<Key, Loop>,
    /// Burners and vents blowing in this tick: sound, place and how strong.
    burning: Vec<(&'static str, DVec3, f64)>,
}

static ALL: Mutex<Option<All>> = Mutex::new(None);

fn all<T>(f: impl FnOnce(&mut All) -> T) -> T {
    f(ALL.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(All::default))
}

pub(crate) fn clear_client(host: &dyn ClientHost) {
    all(|a| {
        for l in std::mem::take(a).loops.values() {
            l.sound.stop(host);
        }
    });
}

/// Call every tick: the sound goes on, moved and turned up or down.
pub(crate) fn keep(host: &dyn ClientHost, key: Key, at: DVec3, volume: f64, pitch: f64) {
    keep_as(host, SoundSource::Ambient, key, at, volume, pitch);
}

/// `keep` on another volume slider.
pub(crate) fn keep_as(host: &dyn ClientHost, source: SoundSource, key: Key, at: DVec3, volume: f64, pitch: f64) {
    // The game takes silence for the end of a sound.
    let (volume, pitch) = (volume.max(0.001) as f32, pitch.clamp(0.5, 2.0) as f32);
    all(|a| {
        if let Some(l) = a.loops.get_mut(&key).filter(|l| l.sound.state(host).is_some_and(|s| s != SoundState::Stopped)) {
            l.kept = true;
            l.sound.fade(host, volume, 1);
            l.sound.set_pitch(host, pitch);
            l.sound.set_position(host, at.to_array());
            return;
        }
        let mut play = SoundPlay::at(key.0, source, at.to_array()).with_volume(volume).with_pitch(pitch);
        play.looping = true;
        if let Some(sound) = host.play_local_sound(&play, 0) {
            a.loops.insert(key, Loop { sound, kept: true });
        }
    });
}

/// `addPosHotAirBurnerSound`, `addPosSteamVentSound`.
pub(crate) fn burns(sound: &'static str, at: DVec3, intensity: f64) {
    all(|a| a.burning.push((sound, at, intensity)));
}

/// `updateInformation`: the middle of what blows within ten blocks, and how loud that is.
fn together(of: &[(DVec3, f64)], ear: DVec3) -> Option<(DVec3, f64)> {
    let near: Vec<_> = of.iter().filter(|(p, _)| p.distance_squared(ear) <= 100.0).collect();
    if near.is_empty() {
        return None;
    }
    let n = near.len() as f64;
    let middle = near.iter().map(|(p, _)| *p).sum::<DVec3>() / n;
    let loud = (0.001 + near.iter().map(|(_, i)| (i.clamp(0.0, 1.0) * 4.0).clamp(0.0, 2.0)).sum::<f64>()) / n;
    Some((middle, loud * (1.0 - middle.distance(ear) / 10.0) * 0.325))
}

/// At the end of a client tick.
pub(crate) fn tick(host: &dyn ClientHost) {
    let burning = all(|a| std::mem::take(&mut a.burning));
    if !burning.is_empty() {
        let ear = DVec3::from_array(crate::look::camera().0);
        for sound in ["aeronautics:block.hot_air_burner.head", "aeronautics:block.steam_vent.head"] {
            let of: Vec<_> = burning.iter().filter(|b| b.0 == sound).map(|b| (b.1, b.2)).collect();
            if let Some((at, volume)) = together(&of, ear) {
                keep(host, (sound, [0; 3]), at, volume, 1.0);
            }
        }
    }
    all(|a| {
        a.loops.retain(|_, l| {
            if !std::mem::take(&mut l.kept) {
                l.sound.stop(host);
                return false;
            }
            true
        });
    });
}

/// `getLayerVolume`, `tick`: volume and pitch of a bearing whose sails reach `radius` out and turn
/// `rate` degrees a tick.
pub(crate) fn propeller(radius: f64, rate: f64) -> (f64, f64) {
    let fast = (rate / 64.0).abs().clamp(0.0, 1.0);
    let layer = match radius {
        r if r < 11.0 => 1.0,
        r if r > 17.0 => 0.0,
        r => (r - 14.0 + 3.0) / 6.0,
    };
    (layer * fast * fast * radius, 1.6 * fast / (radius / 5.0).clamp(1.0, 5.0))
}

// ───────────────────────── particles ─────────────────────────

/// The picture is a row of seven colours, one square after the other as it cools.
struct Ember;

impl mod_api::ParticleProvider for Ember {
    fn tick(&self, p: &mut mod_api::ModParticle) {
        if p.age <= 1 {
            let r = |_| crate::fx::rand() * 2.0 - 1.0;
            let way = DVec3::from_array([0, 1, 2].map(r)).normalize_or_zero();
            let speed = (crate::fx::rand() + crate::fx::rand() + 1.0) * 0.15 * 0.1;
            p.velocity = ((way * speed + DVec3::Y * 0.1) * DVec3::from_array(p.velocity)).to_array();
            (p.lifetime, p.size) = (18, 0.031_25);
        }
        p.position = (DVec3::from_array(p.position) + DVec3::from_array(p.velocity)).to_array();
        // `Particle.tick`: friction.
        p.velocity = p.velocity.map(|v| v * 0.98);
        p.rgba = [1.0, 1.0, 1.0, 1.0 - (p.age - (p.lifetime - 2)).clamp(0, 1) as f32 / 2.0];
        p.frame = ((1.0 - p.age as f32 / p.lifetime as f32) * 7.0).clamp(0.0, 6.0) as u32;
    }
}

/// `AirPoofParticle`: a picture picked at random, see-through, slowing down.
struct Poof;

impl mod_api::ParticleProvider for Poof {
    fn tick(&self, p: &mut mod_api::ModParticle) {
        let r = crate::fx::rand;
        if p.age <= 1 {
            p.rgba = [1.0, 1.0, 1.0, (0.3 + r() * 0.2) as f32];
            p.frame = (r() * 8.0) as u32;
            (p.lifetime, p.size) = ((4.0 / (r() * 0.9 + 0.1)) as i32, (0.1 * (r() * 0.5 + 0.5) * 2.0) as f32);
        }
        p.position = (DVec3::from_array(p.position) + DVec3::from_array(p.velocity)).to_array();
        p.velocity = p.velocity.map(|v| v * 0.98);
    }
}

struct Sparkle(u32);

impl mod_api::ParticleProvider for Sparkle {
    fn tick(&self, p: &mut mod_api::ModParticle) {
        let r = crate::fx::rand;
        if p.age <= 1 {
            (p.lifetime, p.size) = (16, (0.1 * (r() * 0.5 + 0.5) * 2.0 * 0.75) as f32);
        }
        let c = |shift: u32| (self.0 >> shift & 255) as f32 / 255.0;
        p.rgba = [c(16), c(8), c(0), 1.0];
        let step = |age: i32| age * 4 / (p.lifetime + 1);
        if p.age <= 1 || step(p.age) != step(p.age - 1) {
            let i = (step(p.age) * 2 + (r() * 2.0) as i32).clamp(0, 7);
            p.frame = ((7 - i) * 7 / 8) as u32;
        }
        p.position = (DVec3::from_array(p.position) + DVec3::from_array(p.velocity)).to_array();
    }
}

pub(crate) fn register_particles(e: &mut mod_api::RegisterParticleProvidersEvent<'_>) {
    use std::sync::Arc;
    e.providers.register("physblock:ember".into(), Arc::new(Ember));
    e.providers.register("physblock:air_poof".into(), Arc::new(Poof));
    e.providers.register("physblock:soul_ember".into(), Arc::new(Ember));
    e.providers.register("aeronautics:levitite_sparkle".into(), Arc::new(Sparkle(9_424_022)));
    e.providers.register("physblock:pearl_sparkle".into(), Arc::new(Sparkle(15_521_489)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn burners_hum_together() {
        let ear = DVec3::ZERO;
        assert_eq!(together(&[(DVec3::X * 11.0, 1.0)], ear), None);
        let (at, loud) = together(&[(DVec3::X * 4.0, 1.0), (DVec3::X * 6.0, 1.0), (DVec3::X * 60.0, 1.0)], ear).unwrap();
        assert_eq!(at, DVec3::X * 5.0);
        assert!((loud - 0.325).abs() < 1e-3, "{loud}");
        assert_eq!(propeller(5.0, 64.0), (5.0, 1.6));
        assert_eq!(propeller(20.0, 64.0).0, 0.0);
    }
}
