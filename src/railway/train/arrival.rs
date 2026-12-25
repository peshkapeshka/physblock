//! Create 6.0.10 (MIT): ArrivalSoundQueue, Navigation.startNavigation,
//! CarriageContraption.capture and CarriageContraptionEntity.tickArrivalSound.
use super::*;
use mod_api::NoteInstrument;
use std::sync::Arc;

#[derive(Clone, Default)]
pub(super) struct Arrival {
    pub(super) armed: Option<u128>,
    playing: Option<Playing>,
}
#[derive(Clone)]
struct Playing {
    cues: Arc<[Cue]>,
    start: i32,
    age: i32,
    next: usize,
    reverse: bool,
}
struct Cue {
    time: i32,
    car: usize,
    event: String,
    semitones: i32,
}
impl Arrival {
    pub(super) fn armed(target: Option<u128>) -> Self {
        Self {
            armed: target,
            playing: None,
        }
    }
    fn route(&mut self, target: Option<(u128, f64)>) -> bool {
        let Some((id, distance)) = target else {
            self.armed = None;
            return false;
        };
        if distance > 100. {
            self.armed = Some(id);
        } else if self.armed.is_some_and(|old| old != id) {
            self.armed = None;
        }
        if distance < 60. && self.armed == Some(id) {
            self.armed = None;
            return true;
        }
        false
    }
}

fn note(sound: &str, pitch: i32) -> Option<(String, i32)> {
    let instrument = NoteInstrument::ALL
        .into_iter()
        .find(|&v| v.name() == sound)?;
    let name = match instrument {
        // Custom heads have no regular NoteBlockInstrument sound event.
        NoteInstrument::CustomHead => return None,
        NoteInstrument::Dragon => "minecraft:block.note_block.imitate.ender_dragon".into(),
        NoteInstrument::Zombie
        | NoteInstrument::Skeleton
        | NoteInstrument::Creeper
        | NoteInstrument::WitherSkeleton
        | NoteInstrument::Piglin => format!("minecraft:block.note_block.imitate.{sound}"),
        _ => format!("minecraft:block.note_block.{sound}"),
    };
    (0..=24).contains(&pitch).then_some((name, pitch - 12))
}
fn sounds(h: &dyn Host, l: LevelRef, p: IVec3, state: &str) -> Option<(String, i32)> {
    match block_of(state) {
        "minecraft:bell" => Some(("minecraft:block.bell.use".into(), 0)),
        "create:haunted_bell" => Some(("create:haunted_bell_use".into(), 0)),
        "minecraft:note_block" => note(
            prop(state, "instrument")?,
            prop(state, "note")?.parse().ok()?,
        ),
        crate::whistle::ID => {
            let data = h.block_entity(l, p.to_array())?.data(h)?;
            let size = prop(state, "size");
            let event = if size == Some("large") {
                "create:whistle_train_low"
            } else {
                "create:whistle_train"
            };
            Some((
                event.into(),
                if size == Some("small") { 12 } else { 0 } - crate::whistle::pitch(&data),
            ))
        }
        _ => None,
    }
}
fn scan(h: &dyn Host, l: LevelRef, w: &LevelWorld, t: &Train, reverse: bool) -> Option<Playing> {
    let mut out: Vec<Cue> = vec![];
    let mut loaded = vec![];
    let mut axle = 0;
    let mut from_head: f64 = 0.;
    for (car, c) in t.cars.iter().enumerate() {
        let sub = c
            .body
            .and_then(|body| w.subs.get(&body))
            .filter(|s| s.train == Some(t.id) && s.plot_ready);
        loaded.push(sub.is_some());
        if let Some(sub) = sub
            && let Some(&first) = c.bogeys.first()
        {
            for v in &sub.visuals {
                if !matches!(
                    block_id(h, v.state).as_str(),
                    "minecraft:bell"
                        | "minecraft:note_block"
                        | "create:haunted_bell"
                        | crate::whistle::ID
                ) {
                    continue;
                }
                let p = c.plot + v.local;
                let Some((event, semitones)) = sounds(h, l, p, &state_at(h, l, p)) else {
                    continue;
                };
                // The first bogey of the carriage contributes its physical
                // assembly offset. Curve/world heading must not change melody.
                let local = (v.local - first).dot(t.front);
                let time = from_head.round() as i32 + local;
                out.push(Cue {
                    time,
                    car,
                    event,
                    semitones,
                });
            }
        }
        let next_axle = axle + c.axles.len();
        for &gap in t.gaps.get(axle..next_axle.min(t.gaps.len())).unwrap_or(&[]) {
            from_head += gap;
        }
        axle = next_axle;
    }
    // The first available carriage with a cue starts the sequence. No sound
    // is reported by a missing carriage (or from stale screen data).
    let loaded_order: Box<dyn Iterator<Item = usize>> = if reverse {
        Box::new((0..t.cars.len()).rev())
    } else {
        Box::new(0..t.cars.len())
    };
    let start = loaded_order.take_while(|&i| loaded[i]).find_map(|i| {
        let it = out.iter().filter(|c| c.car == i).map(|c| c.time);
        if reverse { it.max() } else { it.min() }
    })?;
    sort_and_clip(&mut out, start, reverse);
    Some(Playing {
        cues: out.into(),
        start,
        age: 0,
        next: 0,
        reverse,
    })
}
fn sort_and_clip(cues: &mut Vec<Cue>, start: i32, reverse: bool) {
    cues.retain(|c| {
        if reverse {
            c.time <= start
        } else {
            c.time >= start
        }
    });
    cues.sort_by_key(|c| (if reverse { -c.time } else { c.time }, c.car));
}
pub(super) fn tick(
    h: &mut dyn ServerHost,
    l: LevelRef,
    w: &LevelWorld,
    t: &mut Train,
    target: Option<(u128, f64)>,
) {
    if t.derailed || t.crashed {
        t.arrival = Arrival::default();
        return;
    }
    if t.arrival.route(target) {
        t.arrival.playing = scan(h, l, w, t, t.speed < 0.);
    }
    let Some(playing) = &mut t.arrival.playing else {
        return;
    };
    if playing.age % 2 == 0 {
        let offset = playing.age / 2;
        let time = playing.start + if playing.reverse { -offset } else { offset };
        while let Some(cue) = playing.cues.get(playing.next).filter(|c| c.time == time) {
            if let Some(b) = t.cars.get(cue.car).and_then(|c| c.body)
                && w.subs
                    .get(&b)
                    .is_some_and(|s| s.train == Some(t.id) && s.plot_ready)
                && let Some(p) = w.scene.pose(b)
            {
                let _ = l.play_sound(
                    h,
                    &cue.event,
                    p.origin.to_array(),
                    SoundSource::Neutral,
                    5.,
                    2_f32.powf(cue.semitones as f32 / 12.),
                );
            }
            playing.next += 1;
        }
    }
    playing.age += 1;
    if playing.next == playing.cues.len() {
        t.arrival.playing = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_windows_and_changed_station() {
        let mut a = Arrival::default();
        assert!(!a.route(Some((11, 100.))));
        assert!(!a.route(Some((11, 55.))));
        assert!(!a.route(Some((11, 101.))));
        assert_eq!(a.armed, Some(11));
        assert!(!a.route(Some((11, 60.))));
        assert!(a.route(Some((11, 59.9))));
        assert!(!a.route(Some((11, 58.))));
        assert!(!a.route(Some((11, 101.))));
        assert!(!a.route(Some((12, 59.))));
        assert_eq!(a.armed, None);
    }
    #[test]
    fn actual_instruments_and_asymmetric_assembly_timing() {
        assert_eq!(
            note("dragon", 7),
            Some(("minecraft:block.note_block.imitate.ender_dragon".into(), -5))
        );
        assert_eq!(
            note("iron_xylophone", 24),
            Some(("minecraft:block.note_block.iron_xylophone".into(), 12))
        );
        assert_eq!(note("invalid", 12), None);
        let mut cues: Vec<_> = [(10, 2), (2, 0), (4, 0), (10, 1), (11, 2)]
            .into_iter()
            .map(|(time, car)| Cue {
                time,
                car,
                event: String::new(),
                semitones: 0,
            })
            .collect();
        sort_and_clip(&mut cues, 10, true);
        assert_eq!(
            cues.iter().map(|c| (c.time, c.car)).collect::<Vec<_>>(),
            [(10, 1), (10, 2), (4, 0), (2, 0)]
        );
    }
}
