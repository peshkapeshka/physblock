//! Create 6.0.10 (MIT): HonkPacket, Train.determineHonk,
//! ArrivalSoundQueue.getFirstWhistle and CarriageSounds.
//! Only a live lease and an actual whistle in a loaded carriage can start one.
use super::*;
use mod_api::{GameEventContext, PayloadCodec, SoundPlay, SoundRef, SoundState, ToClient};

const AUDIBLE: f64 = 48.;
const WHISTLE: &[&str; 2] = &[
    "create:whistle_train_manual",
    "create:whistle_train_manual_low",
];
const END: &[&str; 2] = &[
    "create:whistle_train_manual_end",
    "create:whistle_train_manual_low_end",
];

#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub(crate) struct Message {
    train_hi: i64,
    train_lo: i64,
    body: i64,
    x: i32,
    y: i32,
    z: i32,
    world_x: f64,
    world_y: f64,
    world_z: f64,
    semitones: i32,
    low: bool,
    playing: bool,
}
pub(crate) static PACKET: OnceLock<ToClient<Message>> = OnceLock::new();

#[derive(Clone, Copy)]
struct Mouth {
    body: u64,
    cell: IVec3,
    at: DVec3,
    low: bool,
    semitones: i32,
}

#[derive(Clone, Copy)]
pub(super) struct ServerVoice {
    tick: u64,
    lease: i64,
    mouth: Mouth,
}
fn register_pitch(size: Option<&str>, pitch: i32) -> (bool, i32) {
    (
        size == Some("large"),
        if size == Some("small") { 12 } else { 0 } - pitch,
    )
}
fn whistles(h: &dyn Host, l: LevelRef, w: &LevelWorld, t: &Train) -> Option<Mouth> {
    let mut selected = None;
    // ArrivalSoundQueue walks in signed assembly order, chooses the first
    // whistle per carriage; determineHonk retains the last carriage with one.
    for c in &t.cars {
        let Some((body, sub, pose)) = c.body.and_then(|body| {
            let sub = w
                .subs
                .get(&body)
                .filter(|s| s.train == Some(t.id) && s.plot_ready)?;
            Some((body, sub, w.scene.pose(body)?))
        }) else {
            break;
        };
        let candidate = sub
            .visuals
            .iter()
            .filter(|v| block_id(h, v.state) == crate::whistle::ID)
            .filter_map(|v| {
                let pos = c.plot + v.local;
                let s = state_at(h, l, pos);
                (block_of(&s) == crate::whistle::ID).then_some(())?;
                let data = h.block_entity(l, pos.to_array())?.data(h)?;
                let (low, semitones) =
                    register_pitch(prop(&s, "size"), crate::whistle::pitch(&data));
                Some(Mouth {
                    body,
                    cell: v.local,
                    at: pose.to_world(v.local.as_dvec3() + 0.5),
                    low,
                    semitones,
                })
            })
            .min_by_key(|v| (v.cell.dot(t.front), v.cell.to_array()));
        if let Some(v) = candidate {
            selected = Some(v);
        }
    }
    selected
}
fn send(h: &mut dyn ServerHost, l: LevelRef, train: u128, v: Mouth, playing: bool) -> bool {
    let Some(packet) = PACKET.get() else {
        return false;
    };
    let m = Message {
        train_hi: (train >> 64) as i64,
        train_lo: train as i64,
        body: v.body as i64,
        x: v.cell.x,
        y: v.cell.y,
        z: v.cell.z,
        world_x: v.at.x,
        world_y: v.at.y,
        world_z: v.at.z,
        semitones: v.semitones,
        low: v.low,
        playing,
    };
    let mut sent = false;
    for p in h.players().server_players() {
        if p.entity().level(h) == Some(l)
            && p.entity()
                .position(h)
                .is_some_and(|pos| v3(pos).distance_squared(v.at) < AUDIBLE * AUDIBLE)
        {
            sent |= packet.send(h, p, &m).is_ok();
        }
    }
    sent
}
pub(super) fn drive(
    h: &mut dyn ServerHost,
    l: LevelRef,
    w: &LevelWorld,
    t: &mut Train,
    d: Option<Driver>,
) {
    let d = d.filter(|d| d.received && d.input & controls::HONK != 0);
    if let Some(d) = d
        && t.horn
            .is_some_and(|v| v.lease == d.lease && w.tick.saturating_sub(v.tick) < 6)
    {
        return;
    }
    let old = t.horn.take();
    let next = d.and_then(|d| whistles(h, l, w, t).map(|v| (d, v)));
    if let Some(v) = old
        && next.is_none()
    {
        let mut mouth = v.mouth;
        if let Some(pose) = w.scene.pose(mouth.body) {
            mouth.at = pose.to_world(mouth.cell.as_dvec3() + 0.5);
        }
        let _ = send(h, l, t.id, mouth, false);
    }
    let driver = d.or_else(|| t.driver.filter(|d| old.is_some_and(|v| v.lease == d.lease)));
    if let Some((d, mouth)) = next {
        let first = old.is_none_or(|v| v.lease != d.lease);
        if send(h, l, t.id, mouth, true)
            && first
            && let Some(p) = h.player(d.player).filter(|p| controls::peer(d, *p))
        {
            crate::advancements::award(h, p, crate::advancements::Builtin::TrainWhistle);
        }
        t.horn = Some(ServerVoice {
            tick: w.tick,
            lease: d.lease,
            mouth,
        });
    }
    if (old.is_some() || t.horn.is_some())
        && let Some(d) = driver
        && let Some(p) = h.player(d.player).filter(|p| controls::peer(d, *p))
        && p.entity().level(h) == Some(l)
        && let Some(at) = p.entity().position(h)
    {
        let _ = l.game_event(
            h,
            "minecraft:resonate_15",
            at,
            GameEventContext {
                source_entity: Some(p.entity()),
                affected_state: None,
            },
        );
    }
}

// Audio API exposes fade/stop but no position/pitch setter. Re-anchor only if
// the real carriage moved more than a few metres; crossfade the old loop.
#[derive(Default)]
struct Voice {
    ticks: u8,
    sound: Option<SoundRef>,
    at: DVec3,
    tone: Option<(bool, i32)>,
    event: Option<Message>,
}
fn refresh(ticks: u8, playing: bool) -> u8 {
    if playing {
        if ticks == 0 { 20 } else { 13 }
    } else if ticks > 5 {
        6
    } else {
        0
    }
}
fn volume(ticks: u8) -> f32 {
    let n = f32::from(ticks);
    1. - ((3. - n) / 3.).clamp(0., 1.) - ((n - 17.) / 3.).clamp(0., 1.)
}
type Voices = HashMap<(i64, i64), Voice>;
static CLIENT: LazyLock<Mutex<Voices>> = LazyLock::new(Default::default);
pub(crate) fn receive(m: Message) {
    if !(-26..=12).contains(&m.semitones)
        || ![m.world_x, m.world_y, m.world_z]
            .into_iter()
            .all(f64::is_finite)
    {
        return;
    }
    let key = (m.train_hi, m.train_lo);
    let mut table = CLIENT.lock().unwrap();
    if !table.contains_key(&key) && (!m.playing || table.len() >= MAX_TRAINS) {
        return;
    }
    let voice = table.entry(key).or_default();
    voice.ticks = refresh(voice.ticks, m.playing);
    voice.event = Some(m);
}
pub(crate) fn tick(h: &dyn ClientHost) {
    let mut table = CLIENT.lock().unwrap();
    table.retain(|_, v| {
        if v.ticks == 0 {
            if let Some(sound) = v.sound.take() {
                sound.stop(h);
            }
            return false;
        }
        let Some(m) = v.event.as_ref() else {
            return false;
        };
        v.ticks -= 1;
        let cell = DVec3::new(m.x.into(), m.y.into(), m.z.into()) + 0.5;
        let at = crate::client::frame_pose(m.body as u64, 1.)
            .map_or(DVec3::new(m.world_x, m.world_y, m.world_z), |p| {
                p.to_world(cell)
            });
        let pitch = 2_f32.powf(m.semitones as f32 / 12.);
        let sample = |id, amp| {
            SoundPlay::at(id, SoundSource::Neutral, at.to_array())
                .with_volume(amp)
                .with_pitch(pitch)
        };
        if v.ticks == 5 || v.ticks == 19 {
            let _ = h.play_local_sound(
                &sample(END[usize::from(m.low)], if v.ticks == 5 { 1. } else { 0.5 }),
                0,
            );
        }
        let vol = volume(v.ticks).max(0.001);
        if v.tone != Some((m.low, m.semitones))
            || v.at.distance_squared(at) > 9.
            || (v.ticks % 4 == 0
                && v.sound
                    .is_none_or(|s| s.state(h) == Some(SoundState::Stopped)))
        {
            if let Some(sound) = v.sound.take() {
                sound.fade(h, 0., 2);
            }
            v.sound = h.play_local_sound(&sample(WHISTLE[usize::from(m.low)], vol).looping(0), 0);
            v.at = at;
            v.tone = Some((m.low, m.semitones));
        }
        if let Some(sound) = v.sound {
            sound.fade(h, vol, 1);
        }
        true
    });
}
pub(crate) fn clear(h: &dyn ClientHost) {
    for (_, v) in CLIENT.lock().unwrap().drain() {
        if let Some(sound) = v.sound {
            sound.stop(h);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn horn_uses_original_semitones_and_tail() {
        assert_eq!(register_pitch(Some("small"), 13), (false, -1));
        assert_eq!(register_pitch(Some("medium"), 0), (false, 0));
        assert_eq!(register_pitch(Some("large"), 26), (true, -26));
        assert_eq!(refresh(0, true), 20);
        assert_eq!(refresh(15, true), 13);
        assert_eq!(refresh(15, false), 6);
        assert_eq!(refresh(4, false), 0);
        assert_eq!(volume(0), 0.);
        assert_eq!(volume(17), 1.);
    }
}
