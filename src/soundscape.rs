//! Create 6.0.10 (MIT): SoundScapes, SoundScape, ContinuousSound, RepeatingSound,
//! KineticBlockEntity.tickAudio, MillstoneBlockEntity.tickAudio,
//! CrushingWheelControllerBlockEntity.tickAudio.
//!
//! Фоновый гул механизмов: крутящиеся блоки ближе 16 клеток собираются в группы по виду и
//! высоте звука, и каждая группа звучит одним источником посередине.
use crate::kinetics::{self, Kind};
use mod_api::{ClientHost, Compound, SoundPlay, SoundRef, SoundSource, SoundState, Tag};
use rapier3d_f64::glamx::{DVec3, IVec3};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

const DISTANCE: f64 = 16.0;
const UPDATE: u64 = 5;
const ARG_MAX: f32 = 15.0;
/// Жернова или дробильные колёса заняты: клиенту содержимое не посылается.
pub(crate) const BUSY: &str = "PbBusy";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Group {
    Kinetic,
    Cog,
    Crushing,
    Milling,
}

/// `getGroupFromPitch`.
fn pitch_group(pitch: f32) -> u8 {
    match pitch {
        p if p < 0.70 => 0,
        p if p < 0.90 => 1,
        p if p < 1.10 => 2,
        p if p < 1.30 => 3,
        _ => 4,
    }
}

/// `tickAudio`: высота звука от скорости.
fn pitch(speed: f32) -> f32 {
    (speed.abs() / 256.0 + 0.45).clamp(0.85, 1.0)
}

/// Непрерывный звук группы: событие, громкость.
fn continuous(g: Group) -> Option<(&'static str, f32)> {
    match g {
        Group::Kinetic => Some(("minecraft:entity.minecart.inside", 0.25)),
        Group::Cog => Some(("create:cogs", 1.5)),
        _ => None,
    }
}

/// Повторяющиеся звуки: событие, громкость, высота, раз в сколько тиков.
fn repeating(g: Group) -> &'static [(&'static str, f32, f32, u64)] {
    const ALL: [(&str, f32, f32, u64); 3] =
        [("create:crushing_1", 1.545, 0.75, 1), ("create:crushing_2", 0.425, 0.75, 2), ("create:crushing_3", 2.0, 1.75, 2)];
    match g {
        Group::Crushing => &ALL,
        Group::Milling => &ALL[..2],
        _ => &[],
    }
}

/// `isNoisy`: у простых валов, шестерён, коробки передач, вала крана и табло — нет.
fn noisy(block: &str) -> bool {
    !(matches!(block, "create:shaft" | "create:cogwheel" | "create:large_cogwheel" | "create:gearbox" | "create:gantry_shaft" | "create:display_board")
        || block.ends_with("encased_cogwheel")
        || block.ends_with("encased_large_cogwheel"))
}

fn mills(block: &str) -> bool {
    matches!(block, crate::processing::MILLSTONE | crate::addons::crafts::ROLLING_MILL)
}

/// Какие группы звучат у крутящегося блока.
fn groups(state: &str, busy: bool) -> Vec<Group> {
    let block = kinetics::block_of(state);
    let mut out = Vec::new();
    if noisy(block) {
        out.push(Group::Kinetic);
    }
    if kinetics::parse(state).is_some_and(|n| n.kind == Kind::Gearbox || kinetics::small_cog(n.kind) || kinetics::large_cog(n.kind)) {
        out.push(Group::Cog);
    }
    if busy && mills(block) {
        out.push(Group::Milling);
    }
    out
}

/// `SoundScape.getVolume`.
fn volume(count: usize, distance: f64, cap: f32) -> f32 {
    let near = (2.0 * (1.0 - distance / DISTANCE)).max(0.0) as f32;
    (count as f32 / (ARG_MAX * 10.0)).max(0.025).min(cap) * near
}

struct Scape {
    pitch: f32,
    mean: DVec3,
    count: usize,
    sound: Option<SoundRef>,
}

#[derive(Default)]
struct Client {
    ticks: u64,
    active: HashMap<(Group, u8), Scape>,
}

static CLIENT: LazyLock<Mutex<Client>> = LazyLock::new(Default::default);

fn client() -> std::sync::MutexGuard<'static, Client> {
    CLIENT.lock().unwrap_or_else(|e| e.into_inner())
}

/// Источники рядом с камерой по группам: первая высота, сумма точек, число.
fn collect(host: &dyn ClientHost, at: DVec3) -> HashMap<(Group, u8), (f32, DVec3, usize)> {
    let mut found: HashMap<(Group, u8), (f32, DVec3, usize)> = HashMap::new();
    let mut add = |g: Group, pitch: f32, p: DVec3| {
        let e = found.entry((g, pitch_group(pitch))).or_insert((pitch, DVec3::ZERO, 0));
        e.1 += p;
        e.2 += 1;
    };
    let Some(level) = host.local_player().and_then(|p| p.entity().level(host)) else { return found };
    let busy = |p: IVec3| {
        host.block_entity(level, p.to_array()).and_then(|b| b.data(host)).is_some_and(|c| c.get(&BUSY.into()) == Some(&Tag::Byte(1)))
    };
    for (p, speed) in kinetics::client_world_spinning() {
        let c = p.as_dvec3() + 0.5;
        if speed == 0.0 || c.distance(at) >= DISTANCE {
            continue;
        }
        let Some(s) = level.block_state(host, p.to_array()).and_then(|b| host.block_state_string(b)) else { continue };
        for g in groups(&s, mills(kinetics::block_of(&s)) && busy(p)) {
            add(g, pitch(speed), c);
        }
        // Контроллер дробильных колёс — своя блок-сущность сбоку от колеса.
        if kinetics::block_of(&s) == "create:crushing_wheel" {
            for d in [IVec3::X, IVec3::Y, IVec3::Z] {
                let q = p + d;
                let near = crate::transport::state_at(host, level, q);
                if kinetics::block_of(&near) == "create:crushing_wheel_controller" && busy(q) {
                    add(Group::Crushing, 0.85, q.as_dvec3() + 0.5);
                }
            }
        }
    }
    for (body, cell, s, speed) in kinetics::client_body_spinning() {
        let Some(c) = crate::client::body_pose(body).map(|p| p.to_world(cell.as_dvec3() + 0.5)) else { continue };
        if speed == 0.0 || c.distance(at) >= DISTANCE {
            continue;
        }
        for g in groups(&s, false) {
            add(g, pitch(speed), c);
        }
    }
    found
}

pub(crate) fn client_tick(host: &dyn ClientHost) {
    let (enabled, cap) = (crate::cfg::ENABLE_AMBIENT_SOUNDS.get(), crate::cfg::AMBIENT_VOLUME_CAP.get());
    let Some(at) = host.local_player().and_then(|p| p.entity().position(host)).map(DVec3::from_array) else {
        return clear(host);
    };
    let mut c = client();
    c.ticks += 1;
    let now = c.ticks;
    if now % UPDATE == 0 {
        let found = if enabled { collect(host, at) } else { HashMap::new() };
        c.active.retain(|k, s| {
            let keep = found.contains_key(k);
            if !keep && let Some(sound) = s.sound {
                sound.stop(host);
            }
            keep
        });
        for (k, (pitch, sum, count)) in found {
            let mean = sum / count as f64;
            let s = c.active.entry(k).or_insert(Scape { pitch, mean, count, sound: None });
            (s.mean, s.count) = (mean, count);
        }
    }
    for ((g, _), s) in &mut c.active {
        // Затухание до нуля остановило бы звук совсем.
        let v = volume(s.count, at.distance(s.mean), cap).max(1e-4);
        if let Some((event, rel)) = continuous(*g) {
            match s.sound.filter(|r| r.state(host) != Some(SoundState::Stopped)) {
                Some(r) => {
                    r.fade(host, v * rel, 1);
                    r.set_position(host, s.mean.to_array());
                }
                None if now % UPDATE == 0 => {
                    let play = SoundPlay::at(event, SoundSource::Ambient, s.mean.to_array()).with_volume(v * rel).with_pitch(s.pitch).looping(0);
                    s.sound = host.play_local_sound(&play, 0);
                }
                None => {}
            }
        }
        for (event, rel, p, every) in repeating(*g) {
            if now % every == 0 {
                let play = SoundPlay::at(event, SoundSource::Ambient, s.mean.to_array()).with_volume(v * rel).with_pitch(s.pitch * p);
                let _ = host.play_local_sound(&play, 0);
            }
        }
    }
}

/// `invalidateAll`.
pub(crate) fn clear(host: &dyn ClientHost) {
    for (_, s) in client().active.drain() {
        if let Some(r) = s.sound {
            r.stop(host);
        }
    }
}

/// Отметить в данных, занята ли машина; истина — поменялось, пора послать клиентам.
pub(crate) fn mark_busy(nbt: &mut Compound, busy: bool) -> bool {
    let new = Tag::Byte(busy as i8);
    if nbt.get(&BUSY.into()).unwrap_or(&Tag::Byte(0)) == &new {
        return false;
    }
    nbt.insert(BUSY.into(), new);
    true
}

pub(crate) fn update_tag(nbt: &Compound) -> Option<Compound> {
    let mut c = Compound::new();
    c.insert(BUSY.into(), nbt.get(&BUSY.into())?.clone());
    Some(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pitch_and_volume_follow_create() {
        assert_eq!((pitch(16.0), pitch(-256.0)), (0.85, 1.0));
        assert!((pitch(-128.0) - 0.95).abs() < 1e-6);
        assert_eq!((pitch_group(0.85), pitch_group(0.95), pitch_group(1.0)), (1, 2, 2));
        assert!((volume(1, 0.0, 0.1) - 0.05).abs() < 1e-6);
        assert!((volume(150, 8.0, 0.1) - 0.1).abs() < 1e-6);
        assert_eq!(volume(9, 20.0, 0.1), 0.0);
    }

    #[test]
    fn simple_relays_are_quiet_and_cogs_rumble() {
        assert!(groups("create:shaft[axis=y,waterlogged=false]", false).is_empty());
        assert_eq!(groups("create:cogwheel[axis=y,waterlogged=false]", false), [Group::Cog]);
        assert_eq!(groups("create:gearbox[axis=y]", false), [Group::Cog]);
        assert_eq!(groups("create:mechanical_press[facing=north]", false), [Group::Kinetic]);
        assert_eq!(groups("create:millstone", true), [Group::Kinetic, Group::Cog, Group::Milling]);
    }

    #[test]
    fn busy_flag() {
        let mut c = Compound::new();
        assert!(!mark_busy(&mut c, false) && mark_busy(&mut c, true) && !mark_busy(&mut c, true) && mark_busy(&mut c, false));
    }
}
