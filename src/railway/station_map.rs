//! Train stations on maps: Create 6.0.10 `StationMarker`, `MapItemSavedDataMixin` and the
//! filled map branch of `StationBlock.useItemOn`. The markers live in the map's own data, so
//! every copy of a map shows them.

use super::station::read_stop;
use super::*;
use mod_api::{MapDecoration};

const KEY: &str = "create:stations";
const SPRITE: &str = "create:map/decorations/station";
/// `isTrackedCountOverLimit(256)`.
const LIMIT: usize = 256;

#[derive(Clone, Debug, PartialEq)]
struct Marker {
    source: IVec3,
    target: IVec3,
    name: String,
}

fn ints(p: IVec3) -> Tag {
    Tag::IntArray(p.to_array().to_vec())
}

fn pos(t: Option<&Tag>) -> Option<IVec3> {
    let Tag::IntArray(v) = t? else { return None };
    Some(IVec3::from_array(v.as_slice().try_into().ok()?))
}

fn read(c: &Compound) -> Vec<Marker> {
    let Some(Tag::List(list)) = c.get(&"markers".into()) else { return Vec::new() };
    list.iter()
        .filter_map(|t| {
            let Tag::Compound(c) = t else { return None };
            let name = match c.get(&"name".into()) {
                Some(Tag::String(s)) => s.to_string_lossy(),
                _ => String::new(),
            };
            Some(Marker { source: pos(c.get(&"source".into()))?, target: pos(c.get(&"target".into()))?, name })
        })
        .collect()
}

fn write(list: &[Marker]) -> Compound {
    let list: Vec<Tag> = list
        .iter()
        .map(|m| {
            let mut c = Compound::new();
            c.insert("source".into(), ints(m.source));
            c.insert("target".into(), ints(m.target));
            c.insert("name".into(), Tag::String(m.name.as_str().into()));
            Tag::Compound(c)
        })
        .collect();
    let mut c = Compound::new();
    c.insert("markers".into(), Tag::List(list));
    c
}

/// `TrackTargetingBehaviour.getPositionForMapMarker` and the station's name.
fn from_world(h: &dyn Host, l: LevelRef, p: IVec3) -> Option<Marker> {
    let stop = read_stop(h, l, p)?;
    let target = stop
        .curve
        .and_then(|point| {
            let c = curve_point::find(h, l, stop.target, point)?;
            let t = f64::from(point.segment + 1) / (c.length() * 2.0).floor();
            Some(c.sample(t).0.floor().as_ivec3())
        })
        .unwrap_or(stop.target);
    Some(Marker { source: p, target, name: stop.name })
}

/// Map pixels from the middle, or nothing outside the map.
fn on_map(at: f64, center: i32, scale: u8) -> Option<f64> {
    let v = (at - f64::from(center)) / f64::from(1 << scale);
    (-63.0..=63.0).contains(&v).then_some(v)
}

fn map_id(s: &ItemStack) -> Option<i32> {
    match crate::package::own(s, "minecraft:map_id")? {
        Tag::Int(v) => Some(v),
        _ => None,
    }
}

/// `toggleStation`: a click with a filled map adds the station or takes it off again.
pub(super) fn click(h: &mut dyn ServerHost, click: &mod_api::BlockClick<'_>) -> Option<InteractionResult> {
    let stack = click.stack.filter(|s| s.item().id(&*h) == "minecraft:filled_map")?;
    let fail = Some(InteractionResult::Fail);
    let l = h.player(click.player).and_then(|p| p.entity().level(&*h))?;
    let p = IVec3::from_array(click.pos);
    let Some(id) = map_id(stack) else { return fail };
    let Some(map) = l.map_data(&*h, id) else { return fail };
    let middle = p.as_dvec3() + 0.5;
    if on_map(middle.x, map.center[0], map.scale).is_none() || on_map(middle.z, map.center[1], map.scale).is_none() {
        return fail;
    }
    let Some(marker) = from_world(&*h, l, p) else { return fail };
    let mut list = l.map_custom_data(&*h, id, KEY).map(|c| read(&c)).unwrap_or_default();
    if let Some(i) = list.iter().position(|m| m.target == marker.target && m.name == marker.name) {
        list.remove(i);
    } else if list.len() < LIMIT {
        list.retain(|m| m.target != marker.target);
        list.push(marker);
    } else {
        return fail;
    }
    if l.set_map_custom_data(h, id, KEY, Some(write(&list))) { Some(InteractionResult::Success) } else { fail }
}

/// `checkStations`: a map in hand notices stations that were renamed or removed near its holder.
pub(crate) fn tick(h: &mut dyn ServerHost, l: LevelRef) {
    if l.game_time(&*h).unwrap_or(1) % 20 != 0 {
        return;
    }
    for p in l.online_players(&*h).unwrap_or_default() {
        let Some(at) = p.entity().position(&*h) else { continue };
        for hand in [Hand::Main, Hand::Off] {
            let held = LivingRef::new(p.entity()).hand_item(&*h, hand);
            let Some(id) = held.filter(|s| s.item().id(&*h) == "minecraft:filled_map").as_ref().and_then(map_id) else { continue };
            let Some(old) = l.map_custom_data(&*h, id, KEY).map(|c| read(&c)).filter(|v| !v.is_empty()) else { continue };
            let Some(map) = l.map_data(&*h, id) else { continue };
            if map.locked || map.dimension != h.dimension() {
                continue;
            }
            let near = |m: &Marker| {
                let (x, z) = (f64::from(m.target.x) - at[0], f64::from(m.target.z) - at[2]);
                x * x + z * z < 128.0 * 128.0
            };
            let new: Vec<Marker> = old
                .iter()
                .filter_map(|m| {
                    let loaded = l.block_state(&*h, m.source.to_array()).is_some();
                    if !loaded || !near(m) {
                        return Some(m.clone());
                    }
                    from_world(&*h, l, m.source).filter(|n| n.target == m.target)
                })
                .collect();
            if new != old {
                l.set_map_custom_data(h, id, KEY, Some(write(&new)));
            }
        }
    }
}

/// `addStationMarker`: where the marker is drawn.
pub(crate) fn draw(h: &dyn ClientHost, e: &mut mod_api::MapDecorationsEvent<'_>) {
    let Some(l) = h.local_player().and_then(|p| p.entity().level(h)) else { return };
    let Some(data) = l.map_custom_data(h, e.map.id, KEY) else { return };
    for m in read(&data) {
        let x = on_map(f64::from(m.target.x), e.map.center[0], e.map.scale);
        let z = on_map(f64::from(m.target.z), e.map.center[1], e.map.scale);
        if let (Some(x), Some(z)) = (x, z) {
            let half = |v: f64| (v * 2.0 + 0.5) as i32 as i8;
            e.decorations.push(MapDecoration {
                sprite: SPRITE.into(),
                x: half(x),
                y: half(z),
                rot: 0,
                shown_on_frame: true,
                name: Some(Text::literal(m.name)),
            });
        }
    }
}
