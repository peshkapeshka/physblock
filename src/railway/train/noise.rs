//! Create (MIT): `CarriageSounds`. A train rumbles as one: every carriage says how loud it is where
//! it is nearest to the camera, and the first one that is shown plays the loops.
use super::*;
use crate::aerosound::keep_as;
use mod_api::{ClientHost, SoundSource};

const RUMBLE: &str = "create:train";
const WHEELS: &str = "create:train2";
/// The same wheels, heard from inside.
const WHEELS_SEATED: &str = "create:train3";

/// Catnip's `Chaser.exp`: a share of the way each tick, but no more than `most`.
fn chase(value: &mut f64, target: f64, share: f64, most: f64) {
    *value += ((target - *value) * share).clamp(-most, most);
}

fn clamped_lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t.clamp(0., 1.)
}

struct Carriage {
    train: i64,
    car: i32,
    stalled: bool,
    bogeys: Vec<IVec3>,
    /// Ticks since the server last told of it.
    age: u32,
    was: Option<DVec3>,
    distance: f64,
    speed: f64,
    approach: f64,
    seated: f64,
    arrived: bool,
    tick: u32,
}

/// What a carriage hands in: `submitSharedSoundVolume`.
struct Said {
    at: DVec3,
    volume: f64,
}

/// One-shot sounds: name, place, volume, pitch.
type Shot = (&'static str, DVec3, f64, f64);

#[derive(Default)]
struct All {
    cars: BTreeMap<u64, Carriage>,
    /// `Train.accumulatedSteamRelease`.
    steam: HashMap<i64, f64>,
}

static ALL: LazyLock<Mutex<All>> = LazyLock::new(Default::default);

fn all() -> std::sync::MutexGuard<'static, All> {
    ALL.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn clear() {
    *all() = All::default();
}

pub(super) fn seen(body: u64, train: i64, car: i32, stalled: bool, bogeys: Vec<IVec3>) {
    let mut a = all();
    let c = a.cars.entry(body).or_insert_with(|| Carriage {
        train,
        car,
        stalled,
        bogeys: vec![],
        age: 0,
        was: None,
        distance: 0.,
        speed: 0.,
        approach: 0.,
        seated: 0.,
        arrived: true,
        tick: 0,
    });
    (c.train, c.car, c.stalled, c.bogeys, c.age) = (train, car, stalled, bogeys, 0);
}

impl Carriage {
    /// `tick` up to the shared loops. `bogeys` in the world, `ear` the camera and `drift` its motion.
    fn step(&mut self, bogeys: &[DVec3], ear: DVec3, drift: DVec3, seated: bool, steam: &mut f64, shots: &mut Vec<Shot>) -> Option<Said> {
        let (&first, &last) = (bogeys.first()?, bogeys.last()?);
        self.tick = self.tick.wrapping_add(1);
        let motion = self.was.replace(first).map_or(DVec3::ZERO, |was| first - was);
        let lead = self.car == 0;
        if self.arrived && motion.length() > 0.01 {
            self.arrived = false;
        }
        if self.arrived && lead {
            *steam /= 2.;
        }
        self.arrived |= self.stalled;
        if lead {
            *steam = (*steam + (motion.length() / 10.).min(0.5)).min(10.);
        }
        let near = if first.distance(ear) > last.distance(ear) { last } else { first };
        let to = near - ear;
        let dot = to.normalize_or_zero().dot((motion - drift).normalize_or_zero());
        chase(&mut self.speed, motion.length(), 0.25, 0.05);
        chase(&mut self.distance, clamped_lerp(100., 0., (to.length() - 3.) / 64.), 0.25, 50.);
        chase(&mut self.approach, clamped_lerp(50., 200., 0.5 * (dot + 1.)), 0.25, 10.);
        chase(&mut self.seated, f64::from(seated), 0.1, f64::MAX);

        let volume = self.speed.min(self.distance / 100.).min(self.approach / 300. + 0.0125);
        if lead {
            let v = volume * (1. - self.seated * 0.35) * 0.75;
            if (3 + self.tick) % 4 == 0 {
                shots.push(("create:steam", near, v * if (self.tick + 7) % 8 == 0 { 0.75 } else { 0.45 }, 1.17));
            }
            if self.tick % 16 == 0 {
                shots.push(("create:steam", near, v * 1.5, 0.8));
            }
        }
        if !self.arrived && self.speed < 0.002 && *steam > 1. {
            self.arrived = true;
            let release = *steam / 10.;
            shots.push(("minecraft:block.lava.extinguish", near, 0.25 * release, 0.78));
            shots.push(("minecraft:block.wooden_trapdoor.close", near, 0.2 * release, 1.5));
            shots.push(("create:steam", near, 0.75 * release, 0.5));
        }
        Some(Said { at: near, volume: volume.min(self.distance / 1000.) })
    }

    /// `finalizeSharedVolume`: rumble, wheels and wheels from inside.
    fn loops(&self, volume: f64) -> [f64; 3] {
        let wheels = volume.min(((self.speed - 0.25) / 4. + 0.01).max(0.));
        [(1. - self.seated * 0.65) * volume / 2., wheels * (1. - self.seated) * 1.5, wheels * self.seated]
    }

    fn pitch(&self, body: u64) -> f64 {
        (self.speed * 2. + 0.25).clamp(0.75, 1.95) - ((body.wrapping_mul(10)) % 13) as f64 / 36.
    }
}

/// `submitSharedSoundVolume` of one carriage after the other: the loudest one counts, and the
/// sound goes an eighth of the way to each one after the first.
fn shared(said: &[Said]) -> Option<(DVec3, f64)> {
    let mut said = said.iter();
    let first = said.next()?;
    Some(said.fold((first.at, first.volume), |(at, volume), s| {
        if volume > s.volume { (at, volume) } else { (at + (s.at - at) * 0.125, s.volume) }
    }))
}

pub(crate) fn tick(h: &dyn ClientHost) {
    let mut guard = all();
    let a = &mut *guard;
    a.cars.retain(|_, c| {
        c.age += 1;
        c.age <= 32
    });
    if a.cars.is_empty() {
        a.steam.clear();
        return;
    }
    let ear = DVec3::from_array(crate::look::camera().0);
    let drift = h.local_player().and_then(|p| p.entity().velocity(h)).map_or(DVec3::ZERO, DVec3::from_array);
    let seated = crate::client::seated_on().is_some_and(|b| a.cars.contains_key(&b));
    let mut shots = vec![];
    // By train, the carriages from the first on.
    let mut order: Vec<(i64, i32, u64)> = a.cars.iter().map(|(&b, c)| (c.train, c.car, b)).collect();
    order.sort_unstable();
    for train in order.chunk_by(|x, y| x.0 == y.0) {
        let id = train[0].0;
        let mut main = None;
        let mut said = vec![];
        for &(_, _, body) in train {
            let (Some(pose), Some(c)) = (crate::client::frame_pose(body, 1.), a.cars.get_mut(&body)) else { continue };
            let bogeys: Vec<DVec3> = c.bogeys.iter().map(|b| pose.to_world(b.as_dvec3() + 0.5)).collect();
            if let Some(s) = c.step(&bogeys, ear, drift, seated, a.steam.entry(id).or_default(), &mut shots) {
                main.get_or_insert(body);
                said.push(s);
            }
        }
        let (Some(body), Some((at, volume))) = (main, shared(&said)) else { continue };
        let c = &a.cars[&body];
        let key = [id as i32, (id >> 32) as i32, 0];
        let [rumble, wheels, inside] = c.loops(volume);
        keep_as(h, SoundSource::Neutral, (RUMBLE, key), at, rumble, c.pitch(body) * 1.5);
        keep_as(h, SoundSource::Neutral, (WHEELS, key), at, wheels, 1.);
        keep_as(h, SoundSource::Neutral, (WHEELS_SEATED, key), at, inside, 1.);
    }
    drop(guard);
    for (id, at, volume, pitch) in shots {
        crate::sounds::play_local(h, id, at.to_array(), SoundSource::Neutral, volume as f32, pitch as f32);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn carriage(car: i32) -> Carriage {
        Carriage { train: 1, car, stalled: false, bogeys: vec![], age: 0, was: None, distance: 0., speed: 0., approach: 0., seated: 0., arrived: true, tick: 0 }
    }

    #[test]
    fn a_train_puffs_while_it_drives_and_hisses_once_when_it_stops() {
        let mut c = carriage(0);
        let (mut steam, mut shots) = (0., vec![]);
        for i in 0..200 {
            let p = DVec3::X * (f64::from(i) - 100.) * 0.8;
            c.step(&[p, p - DVec3::X * 5.], DVec3::Z * 4., DVec3::ZERO, false, &mut steam, &mut shots);
        }
        assert!(shots.iter().all(|s| s.0 == "create:steam"));
        assert!((c.speed - 0.8).abs() < 1e-6 && steam > 9.);
        shots.clear();
        for _ in 0..200 {
            let p = DVec3::X * 79.2;
            c.step(&[p], p, DVec3::ZERO, false, &mut steam, &mut shots);
        }
        assert_eq!(shots.iter().filter(|s| s.0 == "minecraft:block.lava.extinguish").count(), 1);
        assert!(c.arrived && steam < 1e-6);
    }

    #[test]
    fn passengers_hear_the_wheels_from_inside() {
        let mut c = carriage(0);
        c.speed = 1.;
        let [rumble, wheels, inside] = c.loops(0.1);
        assert!((rumble - 0.05).abs() < 1e-9 && (wheels - 0.15).abs() < 1e-9 && inside == 0.);
        c.seated = 1.;
        let [rumble, wheels, inside] = c.loops(0.1);
        assert!((rumble - 0.0175).abs() < 1e-9 && wheels == 0. && (inside - 0.1).abs() < 1e-9);
    }

    #[test]
    fn the_loudest_carriage_counts() {
        let s = |x: f64, volume| Said { at: DVec3::X * x, volume };
        assert_eq!(shared(&[s(0., 0.05), s(8., 0.1), s(80., 0.01)]), Some((DVec3::X, 0.1)));
        assert_eq!(shared(&[]), None);
    }
}
