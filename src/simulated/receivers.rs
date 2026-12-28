//! `DirectionalLinkedReceiverBlock` and `ModulatingLinkedReceiverBlock`: links that also mind where the
//! transmitter is. Frequencies, placing and the signal itself belong to `redlink`.

use super::*;
use crate::api::links::{self, Heard};

const MIN: &str = "MinRange";
const MAX: &str = "MaxRange";
const CLOSEST: &str = "DistanceToClosest";
/// `RANGE_LIMIT`.
pub(super) const LIMIT: i32 = 256;
const PLATE: &str = "simulated:block/modulating_linked_receiver/gold_plate";

/// Ranges of the modulating receivers and the nearest transmitter heard.
static RANGES: LazyLock<Mutex<HashMap<Cell, (i32, i32, f64)>>> = LazyLock::new(Default::default);

fn ranges<R>(f: impl FnOnce(&mut HashMap<Cell, (i32, i32, f64)>) -> R) -> R {
    f(&mut RANGES.lock().unwrap_or_else(|e| e.into_inner()))
}

pub(super) fn clear_server() {
    ranges(HashMap::clear);
}

/// `DirectionalLinkedReceiverBlockEntity.getSignalFromLink`: full ahead, nothing at the side.
fn by_angle(offset: DVec3, facing: DVec3, power: i32, range: f64) -> i32 {
    let length = offset.length();
    let dot = offset.dot(facing) / length;
    if length > range || !(dot >= 0.0) {
        return 0;
    }
    ((dot.min(1.0).asin() / std::f64::consts::PI * 2.0).clamp(0.0, 1.0) * f64::from(power)).ceil() as i32
}

/// `ModulatingLinkedReceiverBlockEntity.getSignalFromLink`: full up to `min`, nothing past `max`.
fn by_distance(distance: f64, min: i32, max: i32, power: i32) -> i32 {
    if distance > f64::from(max) {
        0
    } else if min == max {
        power
    } else {
        (((distance - f64::from(max)) / f64::from(min - max)).clamp(0.0, 1.0) * f64::from(power)).ceil() as i32
    }
}

fn directional(h: &Heard<'_>) -> i32 {
    let facing = vec(h.state.facing().unwrap_or(Direction::Up)).as_dvec3();
    h.sources.iter().map(|s| by_angle(DVec3::from_array(s.offset), facing, s.power, links::range())).max().unwrap_or(0)
}

fn modulating(h: &Heard<'_>) -> i32 {
    let near = h.sources.iter().map(|s| DVec3::from_array(s.offset).length()).fold(f64::from(LIMIT), f64::min);
    let (min, max) = ranges(|m| {
        let r = m.entry((h.dimension.to_owned(), IVec3::from_array(h.pos))).or_insert((8, 64, near));
        r.2 = near;
        (r.0, r.1)
    });
    h.sources.iter().map(|s| by_distance(DVec3::from_array(s.offset).length(), min, max, s.power)).max().unwrap_or(0)
}

/// `ConfigureModulatingLinkedRecieverPacket`.
pub(super) fn configure(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, min: i32, max: i32) {
    if !(1..=LIMIT).contains(&min) || !(min..=LIMIT).contains(&max) {
        return;
    }
    let Some(be) = host.block_entity(level, pos.to_array()) else { return };
    let mut data = Compound::new();
    data.insert(MIN.into(), Tag::Int(min));
    data.insert(MAX.into(), Tag::Int(max));
    let _ = be.merge_data(host, data);
    host.block_entity_sync(pos.to_array());
}

/// The ranges and the nearest transmitter as the client knows them.
pub(super) fn shown(data: &Compound) -> (i32, i32, f64) {
    (int(data, MIN, 8), int(data, MAX, 64), f64::from(float(data, CLOSEST, LIMIT as f32)))
}

/// How far a plate stands out for a range, in pixels.
pub(super) fn plate(range: i32) -> f32 {
    let v = range as f32 - 1.0;
    5.5 * (v * 275.0) / (255.0 * (20.0 + v))
}

struct Plates;

#[mod_api::horizon_part]
impl mod_api::BlockPart for Plates {}

#[mod_api::horizon_part]
impl BlockEntityPart for Plates {
    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut BlockEntityTickEvent<'_>) {
        let key = (host.dimension().to_owned(), IVec3::from_array(e.pos));
        let (min, max, was) = shown(&e.entity.nbt);
        let near = ranges(|m| {
            let r = m.entry(key).or_insert((min, max, was));
            (r.0, r.1) = (min, max);
            r.2
        });
        // `lazyTick`, every 20 ticks.
        let now = level_of(&*host, host.dimension()).and_then(|l| l.game_time(&*host)).unwrap_or(0);
        if (now + i64::from(e.pos[0] ^ e.pos[2])) % 20 == 0 && (near - was).abs() > 0.01 {
            e.entity.nbt.insert(CLOSEST.into(), Tag::Double(near.to_bits()));
            *e.reply = BlockEntityTickReply::Changed;
            host.block_entity_sync(e.pos);
        }
    }

    /// `ModulatingLinkedReceiverRenderer`.
    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut BlockEntitySubmitEvent<'_>) {
        let Some(s) = host.block_state_string(e.state).filter(|s| kinetics::block_of(s) == MODULATING) else { return };
        let facing = State::new(&s).facing().unwrap_or(Direction::Up);
        let (min, max, _) = shown(&e.entity.nbt);
        for out in [plate(min), 0.5 + plate(max)] {
            let d = vec(facing).as_vec3() * (out / 16.0);
            let draw = &mut *e.draw;
            draw.push();
            draw.translate(d.to_array());
            if axis_of(facing) != 1 {
                turn(draw, DVec3::Y, horizontal_angle(crate::api::opposite(facing)));
            }
            // `AngleHelper.verticalAngle`: up -90, down 90.
            turn(draw, DVec3::X, match facing {
                Direction::Up => 0.0,
                Direction::Down => -180.0,
                _ => -90.0,
            });
            create::draw_model(draw, PLATE, &[], None);
            draw.pop();
        }
    }
}

pub(super) fn register(r: &mut dyn Registrar) {
    crate::api::draw::load_model(PLATE);
    let kind = r.block_entity_type(DIRECTIONAL).blocks(&[DIRECTIONAL]).build();
    links::receiver(r, DIRECTIONAL, &kind, directional);
    let kind = r.block_entity_type(MODULATING).blocks(&[MODULATING]).build();
    links::receiver(r, MODULATING, &kind, modulating);
    if let Err(e) = r.block_entity_part(&kind, Plates) {
        eprintln!("physblock: {MODULATING} not registered: {e:?}");
    }
    links::sync(&[MIN, MAX, CLOSEST]);
    crate::api::clipboard::settings(MODULATING, "LinkRange", &[MIN, MAX]);
    for b in [DIRECTIONAL, MODULATING] {
        crate::api::wrench::allow(b);
        crate::api::contraptions::BlockRules::new().brittle().attached_to(|s, d| s.facing() == Some(crate::api::opposite(d))).takes_support().register(b);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn direction_and_distance_weaken_the_signal() {
        let up = DVec3::Y;
        assert_eq!(by_angle(DVec3::Y * 9.0, up, 15, 256.0), 15);
        assert_eq!(by_angle(DVec3::new(9.0, 9.0, 0.0), up, 15, 256.0), 8);
        assert_eq!([by_angle(DVec3::NEG_Y, up, 15, 256.0), by_angle(DVec3::Y * 300.0, up, 15, 256.0)], [0, 0]);
        assert_eq!([4.0, 8.0, 36.0, 64.0, 65.0].map(|d| by_distance(d, 8, 64, 15)), [15, 15, 8, 0, 0]);
        assert_eq!([by_distance(8.0, 8, 8, 7), by_distance(9.0, 8, 8, 7)], [7, 0]);
    }
}
