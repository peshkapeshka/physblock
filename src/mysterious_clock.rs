//! Create 6.0.10 (MIT): CuckooClockBlock.mysterious, CuckooClockBlockEntity
//! SURPRISE and CuckooClockRenderer. The world-coordinate blast is deferred
//! out of the block entity's own tick, so base removal is always authoritative.
use super::*;
use mod_api::{
    Compound, ExplosionInteraction, ExplosionSettings, ParticleOptions, RandomSource, SoundSource,
    Tag,
};

pub(crate) const ID: &str = "create:mysterious_cuckoo_clock";
pub(crate) const REGULAR: &str = "create:cuckoo_clock";
pub(crate) fn is_clock(id: &str) -> bool {
    matches!(id, ID | REGULAR)
}
const DAMAGE: &str = "create:cuckoo_surprise";
const AGE: &str = "PbSurpriseAge";
const START: &str = "PbSurpriseTime";
const PAUSED: &str = "PbSurprisePaused";
const ANIMATION: &str = "PbClockAnimation";
static SMOKE: std::sync::OnceLock<mod_api::ParticleKey> = std::sync::OnceLock::new();
type Cell = (LevelRef, String, [i32; 3]);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Animation {
    Pig = 1,
    Creeper = 2,
    Surprise = 3,
}
impl Animation {
    fn step(self) -> i32 {
        if self == Self::Surprise { 3 } else { 15 }
    }
}
#[derive(Clone, Copy)]
struct Run {
    age: i32,
    paused: bool,
    animation: Animation,
}
static ACTIVE: std::sync::LazyLock<Mutex<HashMap<Cell, Run>>> =
    std::sync::LazyLock::new(|| Mutex::new(HashMap::new()));
static BLASTS: Mutex<Vec<Cell>> = Mutex::new(Vec::new());

pub(crate) fn register(r: &mut dyn Registrar) {
    let _ = SMOKE.set(r.particle_key("minecraft:large_smoke"));
}
fn trigger(t: i64) -> Option<Animation> {
    match t.rem_euclid(24000) {
        6000..=6083 => Some(Animation::Pig),
        12534..=12599 => Some(Animation::Creeper),
        _ => None,
    }
}
fn natural(h: &dyn Host, l: LevelRef) -> bool {
    // This revision exposes the dimension type id, but not 1.21's natural flag.
    l.dimension_type(h).is_some_and(|d| {
        matches!(
            d.id.as_str(),
            "minecraft:overworld" | "minecraft:overworld_caves"
        )
    })
}
// CuckooClockBlockEntity.moveHands: two angular LerpedFloat chasers. Keep the
// loaded BE's identity (not its position) so a replaced clock starts at zero.
#[derive(Clone, Copy, Default)]
struct Hands {
    last_seen: Option<i64>,
    previous: [f32; 2],
    current: [f32; 2],
}
fn shortest_angle(from: f32, to: f32) -> f32 {
    ((((f64::from(to) % 360. - f64::from(from) % 360.) % 360. + 540.) % 360.) - 180.) as f32
}
fn targets(day_time: i64, natural: bool) -> [f32; 2] {
    let day = day_time.wrapping_mul(if natural { 1 } else { 24 }) % 24_000;
    [
        ((day / 1000 + 6) % 24 % 12 * 30) as f32,
        (day % 1000 * 60 / 1000 * 6) as f32,
    ]
}
impl Hands {
    fn tick(&mut self, now: i64, speed: f32, desired: [f32; 2]) {
        if self.last_seen == Some(now) {
            return;
        }
        self.last_seen = Some(now);
        if speed == 0. {
            return;
        }
        self.previous = self.current;
        for (value, next) in self.current.iter_mut().zip(desired) {
            let target = *value + shortest_angle(*value, next);
            let delta = f64::from(target) - f64::from(*value);
            // Catnip uses Mth.equal(double) and rounds only the final result to f32.
            *value = if delta.abs() < 1e-5 {
                target
            } else {
                (f64::from(*value) + delta * f64::from(0.2_f32)) as f32
            };
        }
    }

    fn frame(self, partial: f32) -> [f32; 2] {
        std::array::from_fn(|i| {
            (f64::from(self.previous[i])
                + f64::from(partial) * f64::from(shortest_angle(self.previous[i], self.current[i])))
                as f32
        })
    }
}

#[derive(Default)]
struct ClientHands {
    loaded: std::collections::HashMap<mod_api::BlockEntityRef, Hands>,
    last_trim: Option<i64>,
}
static HANDS: std::sync::Mutex<Option<ClientHands>> = std::sync::Mutex::new(None);
pub(crate) fn clear_client_hands() {
    HANDS.lock().unwrap_or_else(|e| e.into_inner()).take();
}
pub(crate) fn client_tick_hands(h: &dyn ClientHost, be: mod_api::BlockEntityRef, pos: [i32; 3]) {
    let Some(level) = be.level(h) else { return };
    let Some((now, day)) = level.game_time(h).zip(level.day_time(h)) else {
        return;
    };
    let speed = kinetics::world_speed(IVec3::from_array(pos));
    let desired = targets(day, natural(h, level));
    let mut stored = HANDS.lock().unwrap_or_else(|e| e.into_inner());
    let stored = stored.get_or_insert_with(ClientHands::default);
    if now % 64 == 0 && stored.last_trim != Some(now) {
        // Once per 64 client ticks, drop stale generations rather than clearing
        // the map on a render or retaining it once per clock.
        stored.loaded.retain(|_, hand| {
            hand.last_seen
                .is_some_and(|last| last >= now.saturating_sub(80))
        });
        stored.last_trim = Some(now);
    }
    stored
        .loaded
        .entry(be)
        .or_default()
        .tick(now, speed, desired);
}

pub(crate) fn client_hand_angles(h: &dyn ClientHost, pos: [i32; 3], partial: f32) -> [f32; 2] {
    let be = h
        .local_player()
        .and_then(|p| p.entity().level(h))
        .and_then(|l| h.block_entity_identity(l, pos));
    let hands = HANDS.lock().unwrap_or_else(|e| e.into_inner());
    hands
        .as_ref()
        .and_then(|map| map.loaded.get(&be?).copied())
        .unwrap_or_default()
        .frame(partial)
}

fn fields(e: &mut mod_api::BlockEntityTickEvent<'_>, now: i64, run: Run) {
    let mut n = Compound::new();
    n.insert(AGE.into(), Tag::Int(run.age));
    n.insert(START.into(), Tag::Long(now));
    n.insert(PAUSED.into(), Tag::Byte(run.paused as i8));
    n.insert(ANIMATION.into(), Tag::Byte(run.animation as i8));
    // This is an animation event, not persistent gameplay state.
    e.entity.set_client_update_fields(n);
    *e.reply = mod_api::BlockEntityTickReply::Changed;
}
fn sound(h: &mut dyn ServerHost, l: LevelRef, p: DVec3, name: &str, volume: f32, pitch: f32) {
    crate::sounds::play(h, l, name, p.to_array(), SoundSource::Blocks, volume, pitch);
}
pub(crate) fn tick(
    h: &mut dyn ServerHost,
    l: LevelRef,
    dim: &str,
    e: &mut mod_api::BlockEntityTickEvent<'_>,
    mysterious: bool,
) {
    let pos = IVec3::from_array(e.pos);
    let key = (l, dim.to_owned(), e.pos);
    let time = l.game_time(&*h).unwrap_or_default();
    let rotate = mech::speed_at(dim, pos) != 0.0;
    let at = pos.as_dvec3() + 0.5;
    let natural = natural(&*h, l);
    let mut active = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
    if !rotate {
        if let Some(run) = active.get_mut(&key)
            && !run.paused
        {
            run.paused = true;
            fields(e, time, *run);
        }
        return;
    }
    let Some(run) = active.get_mut(&key) else {
        if natural && let Some(animation) = l.day_time(&*h).and_then(trigger) {
            let run = Run {
                age: 0,
                paused: false,
                animation: if mysterious {
                    Animation::Surprise
                } else {
                    animation
                },
            };
            active.insert(key, run);
            drop(active);
            fields(e, time, run);
            // The original grants its evening Creeper event even if the
            // mysterious clock substitutes its surprise. Noon never awards.
            if animation == Animation::Creeper {
                crate::advancements::owned_event_near(
                    &*h,
                    l,
                    &e.entity.nbt,
                    crate::advancements::Builtin::CuckooClock,
                    at,
                    32.,
                );
            }
        } else {
            drop(active);
            let period = if natural { 32 } else { 6 };
            if time % (period / 2) == 0 {
                sound(
                    h,
                    l,
                    at,
                    "minecraft:block.note_block.hat",
                    1. / 16.,
                    if time % period == 0 { 2. } else { 1.5 },
                );
            }
        }
        return;
    };
    if run.paused {
        run.paused = false;
        fields(e, time, *run);
    }
    let age = run.age;
    let animation = run.animation;
    let surprising = animation == Animation::Surprise;
    run.age += 1;
    if surprising && run.age == 50 {
        BLASTS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(key.clone());
    }
    if age > 100 {
        active.remove(&key);
    }
    drop(active);
    if age == 1 || age == 21 {
        sound(
            h,
            l,
            at,
            "minecraft:block.note_block.chime",
            2.,
            if age == 1 { 0.5 } else { 0.793701 },
        );
    }
    if surprising && age == 40 {
        sound(h, l, at, "minecraft:entity.tnt.primed", 1., 1.);
    }
    if surprising
        && age > 30
        && let Some(k) = SMOKE.get()
    {
        let mut at = at;
        if let Some(mut rng) = l.random(&*h) {
            at += DVec3::from_array(std::array::from_fn(|_| f64::from(rng.next_float()) - 0.5));
            l.set_random(h, rng);
        }
        let _ = l.send_particles(
            h,
            &ParticleOptions::simple(*k),
            None,
            at.to_array(),
            [0.; 3],
            0.,
            1,
        );
    }
    let step = animation.step();
    for phase in (30..=60).step_by(step as usize) {
        if age == phase - step / 3 {
            sound(h, l, at, "minecraft:block.chest.open", 1. / 16., 2.);
        }
        if age == phase {
            let voice = if animation == Animation::Pig {
                "minecraft:entity.pig.ambient"
            } else {
                "minecraft:entity.creeper.hurt"
            };
            sound(h, l, at, voice, 1. / 4., 3.);
        }
        if age == phase + step / 3 {
            sound(h, l, at, "minecraft:block.chest.close", 1. / 16., 2.);
        }
    }
}
pub(crate) fn flush(h: &mut dyn ServerHost, l: LevelRef) {
    let mut queue = BLASTS.lock().unwrap_or_else(|e| e.into_inner());
    let jobs: Vec<_> = queue
        .extract_if(.., |(level, _, _)| *level == l)
        .map(|(_, _, p)| p)
        .collect();
    drop(queue);
    for p in jobs {
        if !l
            .block_state(&*h, p)
            .and_then(|s| h.block_state_string(s))
            .is_some_and(|s| kinetics::block_of(&s) == ID)
        {
            continue;
        }
        ACTIVE
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|(level, _, q), _| *level != l || *q != p);
        if l.destroy_block(h, p, false, None, false).is_ok()
            && l.block_state(&*h, p)
                .and_then(|s| h.block_state_string(s))
                .is_some_and(|s| kinetics::block_of(&s) != ID)
        {
            let at = plot::seen_center(IVec3::from_array(p)).to_array();
            let _ = l.explode(
                h,
                None,
                at,
                3.,
                false,
                ExplosionInteraction::Block,
                ExplosionSettings {
                    damage_type: Some(DAMAGE.into()),
                    ..Default::default()
                },
            );
        }
    }
}
pub(crate) fn replaced(l: &dyn mod_api::LevelHost, e: &mod_api::BlockChangedEvent) {
    let Some(old) = l.state_string(e.old) else {
        return;
    };
    let id = kinetics::block_of(&old);
    if !is_clock(id)
        || l.state_string(e.new)
            .is_some_and(|s| kinetics::block_of(&s) == id)
    {
        return;
    }
    let p = [e.pos.x, e.pos.y, e.pos.z];
    ACTIVE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .retain(|(_, dim, q), _| dim != e.dimension.key().id() || *q != p);
    BLASTS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .retain(|(_, dim, q)| dim != e.dimension.key().id() || *q != p);
}
pub(crate) fn unload(dim: &str) {
    ACTIVE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .retain(|(_, d, _), _| d != dim);
    BLASTS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .retain(|(_, d, _)| d != dim);
}
fn swing(age: f32, animation: Animation) -> f32 {
    let mut angle = 0.;
    let step = animation.step();
    let limit = (step / 3) as f32;
    for phase in (30..=60).step_by(step as usize).map(|v| v as f32) {
        let local = age - phase;
        if (-limit..0.).contains(&local) {
            angle = 135. * ((age - (phase - 5.)) / 5.);
        } else if (0. ..limit).contains(&local) {
            angle = 135.;
        } else if (limit..(2. * limit)).contains(&local) {
            angle = 135. * (1. - (age - (phase + 5.)) / 5.);
        }
    }
    angle
}
pub(crate) fn view(v: &mut kinetics::CuckooView, data: &Compound, time: i64, frame: f32) {
    v.door = 0.;
    v.figure = None;
    let (Some(Tag::Int(age)), Some(Tag::Long(start))) =
        (data.get(&AGE.into()), data.get(&START.into()))
    else {
        return;
    };
    let elapsed = if data.get(&PAUSED.into()) == Some(&Tag::Byte(1)) {
        0.
    } else {
        (time - *start).max(0) as f32 + frame
    };
    let value = *age as f32 + elapsed;
    let animation = match data.get(&ANIMATION.into()) {
        Some(Tag::Byte(1)) => Animation::Pig,
        Some(Tag::Byte(2)) => Animation::Creeper,
        Some(Tag::Byte(3)) => Animation::Surprise,
        _ => return,
    };
    if (0. ..=101.).contains(&value) {
        v.door = swing(value, animation);
        v.figure = Some((animation == Animation::Pig, -v.door / 270. + 10. / 16.));
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn trigger_exact_time_windows_age_and_variant() {
        assert_eq!(trigger(5999), None);
        assert_eq!(trigger(6000), Some(Animation::Pig));
        assert_eq!(trigger(6083), Some(Animation::Pig));
        assert_eq!(trigger(6084), None);
        assert_eq!(trigger(12533), None);
        assert_eq!(trigger(12534), Some(Animation::Creeper));
        assert_eq!(trigger(12599), Some(Animation::Creeper));
        assert_eq!(trigger(12600), None);
        assert_eq!(swing(30., Animation::Surprise), 135.);
        assert_eq!(swing(33., Animation::Surprise), 135.);
        assert_eq!(swing(34.5, Animation::Surprise), 229.5);
        assert_eq!(swing(33., Animation::Pig), 135.);
        assert_eq!(swing(34.5, Animation::Creeper), 135.);
        assert_eq!(swing(49.5, Animation::Pig), 135.);
        assert_eq!(swing(52.5, Animation::Creeper), 67.5);
    }
}

#[cfg(test)]
mod hand_tests {
    use super::*;
    #[test]
    fn hands_chase_once_per_powered_tick_and_draw_between_endpoints() {
        let mut moving = Hands::default();
        moving.tick(1, 16., [150., 60.]);
        assert_eq!(moving.current, [30., 12.]);
        assert_eq!(moving.frame(0.5), [15., 6.]);
        moving.tick(1, 16., [150., 60.]); // duplicate tick callback cannot advance a frame
        assert_eq!(moving.frame(1.), [30., 12.]);
        moving.tick(2, -16., [150., 60.]); // direction of power does not change time
        assert_eq!(moving.current, [54., 21.6]);
        moving.tick(3, 0., [0., 0.]);
        assert_eq!(moving.current, [54., 21.6]);
    }

    #[test]
    fn hands_take_shortest_arc_at_midnight_and_use_source_day_multipliers() {
        let mut moving = Hands {
            current: [330., 354.],
            ..Hands::default()
        };
        moving.tick(1, 1., [0., 0.]);
        assert_eq!(moving.current, [336., 355.2]);
        assert_eq!(moving.frame(0.5), [333., 354.6]);
        assert_eq!(shortest_angle(0., 180.), -180.);
        assert_eq!(targets(6000, true), [0., 0.]);
        assert_eq!(targets(251, false), [0., 6.]);
        assert_eq!(targets(251, true), [180., 90.]);
        assert_eq!(targets(-100, true), [180., -36.]);
    }
}
