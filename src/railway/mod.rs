//! Физические пути Create 6.0.10 (MIT): TrackBlock, TrackBlockItem, TrackPlacement,
//! TrackBlockEntity, ITrackBlock, TrackShape, BezierConnection, TrackRenderer.
//! Не ванильные рельсы: два конца хранят одну и ту же кривую, рисует только первичный.
//! Тележки и диспетчер поездов здесь не эмулируются вагонетками.
use super::*;
use crate::{
    kinetics::{block_of, prop},
    plotsrv::with_prop,
    transport::state_at,
};
use mod_api::{
    BlockEntityPart, BlockPart, Compound, Hand, InteractionResult, ItemPart, ItemStack, LivingRef,
    PlayerRef, SoundSource, Tag,
};
pub(crate) mod curve_point;
pub(crate) mod held_selection;
pub(crate) mod device_hint;
pub(crate) use curve_point::free_track_lines;
pub(crate) mod curve_break;
mod geometry;
mod graph;
pub(crate) mod ground_hints;
pub(crate) mod network;
pub(crate) mod operations;
mod paving;
pub(crate) mod portal;
pub(crate) mod outline;
pub(crate) mod roller_profile;
pub(crate) mod requirements;
pub(crate) mod status;
pub(crate) mod preview;
pub(crate) mod station;
pub(crate) mod train;
mod track_overlay;
mod travel;
use geometry::*;

pub(crate) const ID: &str = "create:track";
static WATER: std::sync::OnceLock<mod_api::FluidKey> = std::sync::OnceLock::new();
pub(crate) const FROM: &str = "create:track_connecting_from";
pub(crate) const EXTENDED: &str = "create:track_extended_curve";
const DATA: &str = "PbTrackConnections";
fn shape(s: &str) -> &str {
    prop(s, "shape").unwrap_or("none")
}
fn source_junction(shape: &str) -> bool {
    // In Create's (model, rotation, axis, normal) constructor only the
    // first vector is an axis. Inclines and portal rails are not crossings.
    axes(shape).len() > 1
}

fn tvec(v: DVec3) -> Tag {
    Tag::List(
        v.to_array()
            .into_iter()
            .map(|x| Tag::Double(x.to_bits()))
            .collect(),
    )
}
fn vec3(t: Option<&Tag>) -> Option<DVec3> {
    let Tag::List(v) = t? else {
        return None;
    };
    let [Tag::Double(x), Tag::Double(y), Tag::Double(z)] = v.as_slice() else {
        return None;
    };
    let p = DVec3::new(f64::from_bits(*x), f64::from_bits(*y), f64::from_bits(*z));
    p.is_finite().then_some(p)
}
fn encode(e: End) -> Tag {
    let mut c = Compound::new();
    for (k, v) in [
        ("pos", Tag::IntArray(e.pos.to_array().to_vec())),
        ("axis", tvec(e.axis.as_dvec3())),
        ("normal", tvec(e.normal)),
        ("end", tvec(e.point)),
    ] {
        c.insert(k.into(), v);
    }
    Tag::Compound(c)
}
/// Конец кривой в данных рельса.
pub(crate) fn end_nbt(pos: IVec3, axis: [f64; 3], normal: [f64; 3], point: [f64; 3]) -> Tag {
    encode(End { pos, axis: DVec3::from_array(axis).as_ivec3(), normal: DVec3::from_array(normal), point: DVec3::from_array(point) })
}
fn decode(t: &Tag) -> Option<End> {
    let Tag::Compound(c) = t else {
        return None;
    };
    let Tag::IntArray(v) = c.get(&"pos".into())? else {
        return None;
    };
    let pos = IVec3::from_array(v.as_slice().try_into().ok()?);
    let raw = vec3(c.get(&"axis".into()))?;
    if raw.abs().max_element() > 1. {
        return None;
    }
    let axis = raw.as_ivec3();
    if axis.as_dvec3() != raw || axis.abs().max_element() > 1 || axis.x == 0 && axis.z == 0 {
        return None;
    }
    let normal = vec3(c.get(&"normal".into()))?;
    let point = vec3(c.get(&"end".into()))?;
    if (normal.length_squared() - 1.).abs() > 1e-5 || point.distance_squared(pos.as_dvec3()) > 4. {
        return None;
    }
    Some(End {
        pos,
        axis,
        normal,
        point,
    })
}
fn sel(st: &ItemStack) -> Option<End> {
    decode(&package::own(st, FROM)?)
}
fn put_sel(h:&mut dyn ServerHost,p:PlayerRef,v:Option<End>)->bool {
    held_selection::edit(h,p,Hand::Main,ID, |_| true, |st|{
        package::set_component(st,FROM,v.map(encode));
        package::set_component(st,"minecraft:enchantment_glint_override",v.map(|_|Tag::Byte(1)));
        package::set_component(st,EXTENDED,None);
    })
}
/// Source styles for track selection only. Other messages retain their original inherited style.
fn track_feedback(key: &str) -> mod_api::Text {
    let mut line = mod_api::Text::translate(format!("create.{key}"), vec![]);
    line.style.color = match key {
        "track.turn_start" | "track.junction_start" | "track_target.invalid" |
        "track_target.no_junctions" | "track_target.occupied" |
        "track_target.missing" | "track_target.too_far" => Some("red".into()),
        "track_target.success" | "schedule.applied_to_train" => Some("green".into()),
        _ => None,
    };
    line
}
fn bar(h: &mut dyn ServerHost, p: PlayerRef, key: &str) {
    let _ = p.action_bar(h, track_feedback(&format!("track.{key}")));
}
fn noise(h: &mut dyn ServerHost, l: LevelRef, q: IVec3, id: &str, v: f32, p: f32) {
    let _ = l.play_sound(
        h,
        id,
        (q.as_dvec3() + 0.5).to_array(),
        SoundSource::Blocks,
        v,
        p,
    );
}
fn read(c: &Compound) -> Vec<(Curve, bool)> {
    let Some(Tag::List(v)) = c.get(&DATA.into()) else {
        return vec![];
    };
    v.iter()
        .filter_map(|t| {
            let Tag::Compound(row) = t else {
                return None;
            };
            let a = decode(row.get(&"A".into())?)?;
            let b = decode(row.get(&"B".into())?)?;
            if a.pos == b.pos || a.point.distance(b.point) > 36. {
                return None;
            }
            Some((
                Curve { girder: matches!(row.get(&"Girder".into()),Some(Tag::Byte(1))), ..Curve::new(a,b) },
                matches!(row.get(&"Primary".into()), Some(Tag::Byte(1))),
            ))
        })
        .collect()
}
fn saved(h: &dyn Host, l: LevelRef, p: IVec3) -> Vec<(Curve, bool)> {
    h.block_entity(l, p.to_array())
        .and_then(|e| e.data(h))
        .map_or_else(Vec::new, |c| read(&c))
}
fn pack(xs: &[(Curve, bool)]) -> Tag {
    Tag::List(
        xs.iter()
            .map(|&(c, primary)| {
                let mut m = Compound::new();
                m.insert("A".into(), encode(c.a));
                m.insert("B".into(), encode(c.b));
                if c.girder { m.insert("Girder".into(),Tag::Byte(1)); }
                m.insert("Primary".into(), Tag::Byte(primary as i8));
                Tag::Compound(m)
            })
            .collect(),
    )
}
fn save(h: &mut dyn ServerHost, l: LevelRef, p: IVec3, xs: &[(Curve, bool)]) -> bool {
    let Some(be) = h.block_entity(l, p.to_array()) else {
        return false;
    };
    let mut c = Compound::new();
    c.insert(DATA.into(), pack(xs));
    if be.merge_data(h, c).is_err() {
        return false;
    }
    network::dirty(h.dimension(), p.to_array());
    h.block_entity_sync(p.to_array());
    true
}
fn prop_write(h: &mut dyn ServerHost, l: LevelRef, q: IVec3, state: &str) -> bool {
    h.block_state_id(state).is_some_and(|b| {
        l.set_block(
            h,
            q.to_array(),
            b,
            BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS,
        )
        .unwrap_or(false)
            || l.block_state(h, q.to_array()) == Some(b)
    })
}
fn placed_shape(h: &dyn Host, l: LevelRef, q: IVec3, look: DVec3) -> &'static str {
    shape_for(look, |d| {
        let n = q + d;
        l.block_face_sturdy(
            h,
            n.to_array(),
            mod_api::BlockFace::Up,
            mod_api::SupportType::Full,
        ) == Some(true)
            && l.block_face_sturdy(
                h,
                (n + IVec3::Y).to_array(),
                mod_api::BlockFace::Down,
                mod_api::SupportType::Full,
            ) != Some(true)
    })
}
fn fullstate(h: &dyn Host, l: LevelRef, p: IVec3, shape: &str, turn: bool) -> String {
    let water = l
        .fluid_state(h, p.to_array())
        .is_some_and(|v| v.fluid.id(h) == "minecraft:water");
    format!("{ID}[shape={shape},turn={turn},waterlogged={water}]")
}
pub(crate) fn takes(h: &dyn Host, s: &str, st: Option<&ItemStack>, hand: Hand) -> bool {
    hand == Hand::Main
        && st.is_some_and(|v| v.item().id(h) == ID && (block_of(s) == ID || sel(v).is_some()))
}
fn consume_order(
    h: &dyn Host,
    p: PlayerRef,
    id: &str,
    need: u32,
) -> Option<Vec<(u32, ItemStack, u32)>> {
    let selected = p.selected_slot(h)? as u32;
    let items = p.inventory_slots(h)?;
    let mut left = need;
    let mut ops = vec![];
    for i in (0..36).filter(|i| *i != selected).chain([selected, 40]) {
        if left == 0 {
            break;
        }
        let Some((_, stack)) = items.iter().find(|(n, _)| *n == i) else {
            continue;
        };
        if stack.item().id(h) != id {
            continue;
        }
        let take = left.min(stack.count());
        ops.push((i, stack.clone(), take));
        left -= take;
    }
    (left == 0).then_some(ops)
}
fn prepare(
    h: &dyn Host,
    l: LevelRef,
    plan: &Plan,
    first: &str,
    second: &str,
) -> Result<(Vec<(IVec3, String)>, u32, Option<Curve>, bool), &'static str> {
    let mut blocks = Vec::new();
    let mut need = 0;
    for (i, s) in [first, second].into_iter().enumerate() {
        let e = plan.ends[i];
        let shape = match s {
            "tw" | "te" => "xo",
            "tn" | "ts" => "zo",
            _ => s,
        };
        for n in 0..(plan.extent[i] + i32::from(plan.curved)) {
            let q = e.pos + e.axis * n;
            if !l.is_loaded(h, q.to_array()) {
                return Err("too_far");
            }
            let Some(id) = l.block_state(h, q.to_array()) else {
                return Err("original_missing");
            };
            let old = h.block_state_string(id).unwrap_or_default();
            if block_of(&old) == ID {
                let combined = overlay(self::shape(&old), shape);
                if combined != self::shape(&old) {
                    blocks.push((q, with_prop(&old, "shape", combined)));
                }
            } else if h.block_states().replaceable(id) == Some(true)
                || h.block_in_tag(id.block(), "minecraft:flowers") == Some(true)
            {
                blocks.push((q, fullstate(h, l, q, shape, false)));
                need += 1;
            }
        }
    }
    let curved = plan.curve();
    let mut existing = false;
    if let Some(c) = curved {
        for (e, s) in [(c.a, first), (c.b, second)] {
            let st = state_at(h, l, e.pos);
            if block_of(&st) != ID && !blocks.iter().any(|(p, _)| *p == e.pos) {
                return Err("original_missing");
            }
            let set = blocks
                .iter()
                .rev()
                .find(|(p, _)| *p == e.pos)
                .map(|(_, s)| s.as_str())
                .unwrap_or(&st);
            let shape = if self::shape(set) == "none" {
                s
            } else {
                self::shape(set)
            };
            blocks.push((e.pos, fullstate(h, l, e.pos, shape, true)));
        }
        existing = graph::curve_exists(h, l, c);
        if !existing {
            need += (c.count() as u32 + 1) / 2;
        }
    }
    Ok((blocks, need, curved, existing))
}
fn commit(
    h: &mut dyn ServerHost,
    l: LevelRef,
    p: PlayerRef,
    plan: &Plan,
    first: &str,
    second: &str,
) -> Result<(), &'static str> {
    let (mut blocks, need, curved, existing) = prepare(h, l, plan, first, second)?;
    let pv = paving::plan(h, l, p, plan);
    let curved = curved.map(|mut c| {
        c.girder = !existing && pv.as_ref().is_some_and(|v|v.item=="create:metal_girder");
        c
    });
    let mut ops = vec![];
    if p.is_creative(h) != Some(true) {
        ops = consume_order(h, p, ID, need).ok_or("not_enough_tracks")?;
        if let Some(v) = &pv
            && v.cost != 0
        {
            ops.extend(consume_order(h, p, &v.item, v.cost).ok_or("not_enough_pavement")?);
        }
    }
    if let Some(mut v) = pv {
        v.blocks.append(&mut blocks);
        blocks = v.blocks;
    }
    // Simulate first, then execute with reversible snapshots. A refused host write must not
    // create free track, charge for a half-connected curve, or replace an endpoint's old links.
    let mut old_cells = vec![];
    let mut old_links = vec![];
    let mut old_slots = vec![];
    let result = (|| -> Result<(), &'static str> {
        for (q, s) in &blocks {
            if !l.is_loaded(h, q.to_array()) {
                return Err("original_missing");
            }
            let old = state_at(h, l, *q);
            if old == *s {
                continue;
            }
            old_cells.push((*q, old));
            if !prop_write(h, l, *q, s) {
                return Err("original_missing");
            }
        }
        if let Some(c) = curved
            && !existing
        {
            for (q, primary) in [(c.a.pos, true), (c.b.pos, false)] {
                let mut rows = saved(h, l, q);
                old_links.push((q, rows.clone()));
                rows.push((c, primary));
                if !save(h, l, q, &rows) {
                    return Err("original_missing");
                }
            }
        }
        for (i, st, n) in ops {
            old_slots.push((i, st.clone()));
            p.set_inventory_slot(h, i, if st.count() == n { None } else { st.shrink(n) })
                .map_err(|_| "not_enough_tracks")?;
        }
        Ok(())
    })();
    if let Err(why) = result {
        for (i, st) in old_slots.into_iter().rev() {
            let _ = p.set_inventory_slot(h, i, Some(st));
        }
        for (q, x) in old_links.into_iter().rev() {
            save(h, l, q, &x);
        }
        for (q, s) in old_cells.into_iter().rev() {
            prop_write(h, l, q, &s);
        }
        return Err(why);
    }
    put_sel(h, p, None);
    Ok(())
}

struct Rail;
#[mod_api::horizon_part]
impl BlockPart for Rail {
    fn use_item_on(
        &self,
        h: &mut dyn ServerHost,
        e: &mut mod_api::UseItemOnEvent<'_>,
    ) -> Option<InteractionResult> {
        station::track_click(h, e.click)
    }
    fn use_without_item(
        &self,
        h: &mut dyn ServerHost,
        e: &mut mod_api::UseWithoutItemEvent<'_>,
    ) -> Option<InteractionResult> {
        station::track_click(h, e.click)
    }

    fn state_for_placement(
        &self,
        l: &dyn mod_api::LevelHost,
        e: &mut mod_api::StateForPlacementEvent<'_>,
    ) -> Option<Option<BlockState>> {
        let s = shape_for(mech::look_vec(e.context.yaw, 0.), |_| false);
        let st = l.state_with_property(e.state, "shape", s)?;
        Some(l.state_with_property(
            st,
            "waterlogged",
            if WATER.get() == Some(&e.fluid.fluid) {
                "true"
            } else {
                "false"
            },
        ))
    }
    fn update_shape(
        &self,
        l: &mut dyn mod_api::LevelTicksHost,
        e: &mut mod_api::UpdateShapeEvent,
    ) -> Option<BlockState> {
        let (axis, sign) = crate::create::direction_axis(e.direction);
        let s = l.state_string(e.state)?;
        let n = l.state_string(e.neighbour)?;
        portal::orphan(&s, crate::kinetics::unit(axis) * sign, &n)
            .then(|| l.block_state_id("minecraft:air"))
            .flatten()
    }
    fn can_survive(
        &self,
        l: &dyn mod_api::LevelHost,
        e: &mut mod_api::CanSurviveEvent,
    ) -> Option<bool> {
        Some(
            l.block_state([e.pos.x, e.pos.y - 1, e.pos.z])
                .is_none_or(|s| s.block() != e.state.block()),
        )
    }
}

struct RailItem;
#[mod_api::horizon_part]
impl ItemPart for RailItem {
    fn on_block_placed_by(
        &self,
        h: &mut dyn ServerHost,
        e: &mut mod_api::OnBlockPlacedByEvent<'_>,
    ) {
        let Some(p) = e.placer else {
            return;
        };
        let Some(l) = p.entity().level(h) else {
            return;
        };
        let q = IVec3::from_array(e.pos);
        let Some([yaw, _]) = p.entity().rotation(h) else {
            return;
        };
        let s = placed_shape(h, l, q, mech::look_vec(yaw, 0.));
        let st = state_at(h, l, q);
        if block_of(&st) == ID && shape(&st) != s {
            prop_write(h, l, q, &with_prop(&st, "shape", s));
        }
    }
    fn use_item(
        &self,
        mut host: mod_api::HostSide,
        e: &mut mod_api::UseItemEvent<'_>,
    ) -> Option<InteractionResult> {
        if let Some(done)=operations::use_on_visible_curve(host.reborrow(),e.player,e.hand,e.stack){return Some(done);}
        if e.hand != Hand::Main || sel(e.stack).is_none() {
            return None;
        }
        match host {
            mod_api::HostSide::Server(h) => {
                let p = h.player(e.player)?;
                if p.entity().is_shift_key_down(h) != Some(true) {
                    return None;
                }
                if !put_sel(h, p, None) { return Some(InteractionResult::Fail); }
                bar(h, p, "selection_cleared");
            }
            mod_api::HostSide::Client(h) => {
                if h.local_player()?.entity().is_shift_key_down(h) != Some(true) {
                    return None;
                }
            }
        }
        Some(InteractionResult::Success)
    }
    fn use_on(
        &self,
        host: mod_api::HostSide,
        e: &mut mod_api::UseOnEvent<'_>,
    ) -> Option<InteractionResult> {
        if e.hand != Hand::Main {
            return None;
        }
        let clicked = IVec3::from_array(e.pos);
        let h = match host {
            mod_api::HostSide::Server(h) => h,
            mod_api::HostSide::Client(h) => {
                let l = h.local_player()?.entity().level(h)?;
                return takes(h, &state_at(h, l, clicked), Some(e.stack), e.hand)
                    .then_some(InteractionResult::Success);
            }
        };
        let p = h.player(e.player)?;
        let l = p.entity().level(h)?;
        let st = state_at(h, l, clicked);
        if !takes(h, &st, Some(e.stack), e.hand) {
            return None;
        }
        let look = DVec3::from_array(p.entity().view_vector(h)?);
        let Some(a) = sel(e.stack) else {
            let sh = shape(&st);
            // Original TrackBlockItem only vetoes a new first anchor. Use
            // the current live block shape read above, never the held data.
            if source_junction(sh) {
                bar(h, p, "junction_start");
                return Some(InteractionResult::Success);
            }
            if !put_sel(h,p,Some(End::from(clicked,sh,look)?)){return Some(InteractionResult::Fail);}
            noise(
                h,
                l,
                clicked,
                "minecraft:entity.item_frame.add_item",
                0.75,
                1.,
            );
            return Some(InteractionResult::Success);
        };
        if p.entity().is_shift_key_down(h) == Some(true) {
            if !put_sel(h,p,None){return Some(InteractionResult::Fail);}
            bar(h, p, "selection_cleared");
            noise(
                h,
                l,
                clicked,
                "minecraft:entity.item_frame.remove_item",
                0.75,
                1.,
            );
            return Some(InteractionResult::Success);
        }
        let (q, sh) = if block_of(&st) == ID {
            (clicked, shape(&st))
        } else {
            let r = l.block_state(h, e.pos)?;
            let q = if h.block_states().replaceable(r) == Some(true) {
                clicked
            } else {
                clicked + IVec3::from_array(e.face)
            };
            let [yaw, _] = p.entity().rotation(h)?;
            (q, placed_shape(h, l, q, mech::look_vec(yaw, 0.)))
        };
        let original = state_at(h, l, a.pos);
        let b = End::from(q, sh, look)?;
        let answer = if block_of(&original) != ID {
            Err("original_missing")
        } else {
            Plan::solve(
                a,
                b,
                matches!(package::own(e.stack, EXTENDED), Some(Tag::Byte(1))),
            )
            .and_then(|plan| commit(h, l, p, &plan, shape(&original), sh))
        };
        Some(match answer {
            Ok(()) => {
                noise(h, l, q, "minecraft:block.metal.place", 1., 0.8);
                InteractionResult::Success
            }
            Err(k) => {
                bar(h, p, k);
                noise(h, l, q, "create:deny", 1., 1.);
                InteractionResult::Fail
            }
        })
    }
}
fn angles(side: DVec3, d: DVec3) -> [f32; 3] {
    let yaw = d.x.atan2(d.z);
    let pitch = d.x.hypot(d.z).atan2(d.y) - std::f64::consts::FRAC_PI_2;
    let rotated = DVec3::new(
        yaw.sin() * pitch.sin(),
        pitch.cos(),
        yaw.cos() * pitch.sin(),
    );
    let dot = rotated.dot(side);
    let sign = if dot.abs() < 1e-5 {
        if rotated.distance_squared(side) < 0.5 {
            -1.
        } else {
            1.
        }
    } else {
        dot.signum()
    };
    let roll = d
        .cross(side)
        .normalize_or_zero()
        .dot(rotated)
        .clamp(-1., 1.)
        .acos()
        * sign;
    [
        yaw.to_degrees() as f32,
        pitch.to_degrees() as f32,
        roll.to_degrees() as f32,
    ]
}
fn segment(
    draw: &mut dyn mod_api::BlockEntityDrawContext,
    model: &str,
    pos: DVec3,
    dir: DVec3,
    side: DVec3,
    shift: [f32; 3],
    scale: f32,
) {
    draw.push();
    draw.translate(pos.as_vec3().to_array());
    for (axis, deg) in [[0., 1., 0.], [1., 0., 0.], [0., 0., 1.]]
        .into_iter()
        .zip(angles(side, dir))
    {
        draw.rotate_about(axis, deg, [0.; 3]);
    }
    draw.translate(shift);
    draw.scale([1., 1., scale]);
    create::draw_model(draw, model, &[], None);
    draw.pop();
}
fn up(c: Curve, t: f64) -> DVec3 {
    let angle = c.a.normal.dot(c.b.normal).clamp(-1., 1.).acos();
    if angle.abs() < 1e-5 {
        c.a.normal
    } else {
        (c.a.normal * ((1. - t) * angle).sin() + c.b.normal * (t * angle).sin()) / angle.sin()
    }
}
fn render(draw: &mut dyn mod_api::BlockEntityDrawContext, c: Curve) {
    let ts = c.segment_ts();
    let count = ts.len() - 1;
    let mut prev: Option<(DVec3, [DVec3; 2])> = None;
    let mut beams: Option<[[DVec3;3];2]> = None;
    for (i, t) in ts.into_iter().enumerate() {
        let (pos, dir) = c.sample(t);
        let pos = pos - c.a.pos.as_dvec3() + DVec3::Y * (3. / 16.);
        let up = up(c, t);
        let side = up.cross(dir).normalize_or_zero();
        let next = [pos + side * 0.965, pos - side * 0.965];
        if c.girder {
            // BezierConnection.GirderAngles: caps lie 8 and 18 pixels below each rail.
            let normal = dir.normalize_or_zero().cross(side);
            let current = [1.,-1.].map(|sign| [8.,13.,18.].map(|depth| pos+side*sign-normal*(depth/16.)));
            if let Some(last) = beams {
                let stretch = if i==count {2.3} else {2.2};
                let y = 2./16. + (if i%2==0 {1.} else {-1.})/2048. - 1./1024.;
                for j in 0..2 {
                    for (k,model) in ["create:block/metal_girder/segment_top","create:block/metal_girder/segment_middle","create:block/metal_girder/segment_bottom"].into_iter().enumerate() {
                        let delta=current[j][k]-last[j][k];
                        segment(draw,model,last[j][k],delta,side,[0.,y,-1./32.],delta.length() as f32 * stretch);
                    }
                }
            }
            beams=Some(current);
        }
        if let Some((p, old)) = prev {
            segment(
                draw,
                "create:block/track/tie",
                p,
                pos - p,
                side,
                [-0.5, -2. / 16. - 1. / 256., 0.],
                1.,
            );
            for j in 0..2 {
                let delta: DVec3 = next[j] - old[j];
                segment(
                    draw,
                    if j == 0 {
                        "create:block/track/segment_left"
                    } else {
                        "create:block/track/segment_right"
                    },
                    old[j],
                    delta,
                    side,
                    [0., -2. / 16. - 1. / 256., -1. / 32.],
                    delta.length() as f32 * if i == count { 2.2 } else { 2.1 },
                );
            }
        }
        prev = Some((pos, next));
    }
}
#[mod_api::horizon_part]
impl BlockEntityPart for Rail {
    fn block_entity_on_load(&self, h: HostSide, e: &mut mod_api::BlockEntityOnLoadEvent) {
        if let HostSide::Server(h) = h
            && let Some(p) = e.entity.position(h)
        {
            network::dirty(h.dimension(), p);
        }
    }
    fn block_entity_ticks(&self, _: &dyn Host, e: &mut mod_api::BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }
    fn block_entity_tick(&self, h: &mut dyn ServerHost, e: &mut mod_api::BlockEntityTickEvent<'_>) {
        *e.reply = mod_api::BlockEntityTickReply::Unchanged;
        if !e.entity.nbt.contains_key(&DATA.into()) {
            return;
        }
        let p = IVec3::from_array(e.pos);
        let Some(l) = level_of(h, h.dimension()) else {
            return;
        };
        let mut curves = read(&e.entity.nbt);
        if curves.is_empty() {
            return;
        }
        let len = curves.len();
        curves.retain(|(c, primary)| {
            let q = if *primary { c.b.pos } else { c.a.pos };
            if !l.is_loaded(h, q.to_array()) {
                return true;
            }
            let st = state_at(h, l, q);
            block_of(&st) == ID
                && prop(&st, "turn") == Some("true")
                && saved(h, l, q)
                    .iter()
                    .any(|(b, _)| b.a.pos == c.a.pos && b.b.pos == c.b.pos)
        });
        if curves.len() != len {
            network::dirty(h.dimension(), e.pos);
            e.entity.nbt.insert(DATA.into(), pack(&curves));
            *e.reply = mod_api::BlockEntityTickReply::Changed;
            if curves.is_empty() {
                let s = state_at(h, l, p);
                prop_write(h, l, p, &with_prop(&s, "turn", "false"));
            }
            h.block_entity_sync(e.pos);
        }
    }
    fn block_entity_update_tag(
        &self,
        e: &mut mod_api::BlockEntityUpdateTagEvent<'_>,
    ) -> Option<Compound> {
        let mut c = Compound::new();
        c.insert(DATA.into(), e.entity.nbt.get(&DATA.into())?.clone());
        Some(c)
    }
    fn block_entity_view_distance(
        &self,
        _: &dyn ClientHost,
        e: &mut mod_api::BlockEntityViewDistanceEvent<'_>,
    ) {
        e.distance = 192.;
    }
    fn block_entity_render_bounding_box(
        &self,
        _: &dyn ClientHost,
        e: &mut mod_api::BlockEntityRenderBoundingBoxEvent<'_>,
    ) {
        for (c, primary) in read(&e.entity.nbt) {
            if !primary {
                continue;
            }
            // The entire cubic is inside the convex hull of its control points.
            for pt in [
                c.a.point,
                c.b.point,
                c.a.point + c.a.axis.as_dvec3().normalize() * c.h,
                c.b.point + c.b.axis.as_dvec3().normalize() * c.h,
            ] {
                let v = (pt - c.a.pos.as_dvec3()).as_vec3().to_array();
                for i in 0..3 {
                    e.bounds[i] = e.bounds[i].min(v[i] - 1.375);
                    e.bounds[i + 3] = e.bounds[i + 3].max(v[i] + 1.375);
                }
            }
        }
    }
    fn block_entity_submit(&self, h: &dyn ClientHost, e: &mut mod_api::BlockEntitySubmitEvent<'_>) {
        let curves=read(&e.entity.nbt);
        let scene=crate::ponder::show::frame().is_some();
        if !scene {curve_point::seen(h,IVec3::from_array(e.pos),&curves);}
        if !scene && let Some(l)=h.local_player().and_then(|p|p.entity().level(h)) {
            let p=IVec3::from_array(e.pos);
            portal::seen(p,&state_at(h,l,p));
        }
        for (c, primary) in curves {
            if primary {
                render(e.draw, c);
            }
        }
    }
}
static GIRDER_ITEM: std::sync::OnceLock<mod_api::ItemKey> = std::sync::OnceLock::new();
static TRACK_ITEM: std::sync::OnceLock<mod_api::ItemKey> = std::sync::OnceLock::new();
pub(crate) fn register(r: &mut dyn Registrar) {
    station::register(r);
    curve_break::register(r);
    train::register(r);
    portal::register(r);
    let _ = WATER.set(r.fluid_key("minecraft:water"));
    let ty = r.block_entity_type(ID).blocks(&[ID]).build();
    let _ = r.block_entity_part(&ty, Rail);
    let k = r.item_key(ID);
    let _ = TRACK_ITEM.set(k);
    let _ = GIRDER_ITEM.set(r.item_key("create:metal_girder"));
    r.item_part(k, RailItem);
}

/// The event follows the engine's own drop rules (so creative break doesn't pay for a curve).
pub(crate) fn drops(l: &dyn mod_api::LevelHost, e: &mut mod_api::BlockDropsEvent<'_>) {
    if l.state_block(e.state) != Some(ID) {
        return;
    }
    let Some(data) = e.block_entity.and_then(|be| l.block_entity_data(be)) else {
        return;
    };
    for (c, primary) in read(&data) {
        let peer = if primary { c.b.pos } else { c.a.pos };
        if l.is_loaded(peer.to_array())
            && l.block_state(peer.to_array())
                .and_then(|v| l.state_string(v))
                .is_some_and(|s| block_of(&s) != ID || prop(&s, "turn") != Some("true"))
        {
            continue;
        }
        for (st, p) in curve_items(c) {
            e.drops.push(mod_api::ItemDrop::new(st, p.to_array(), [0., 0.2, 0.], 10));
        }
    }
}

/// `BezierConnection.spawnItems`: рельс (и две балки) на каждый второй отрезок кривой.
fn curve_items(c: Curve) -> Vec<(ItemStack, DVec3)> {
    let ts = c.segment_ts();
    let mut out = Vec::new();
    for i in (0..c.count()).step_by(2) {
        let p = c.sample(ts[i]).0 + DVec3::Y * (3. / 16.);
        let mut add = |key: Option<&mod_api::ItemKey>, n: usize| {
            for _ in 0..n {
                out.extend(key.and_then(|&k| ItemStack::new(k, 1)).map(|st| (st, p)));
            }
        };
        add(GIRDER_ITEM.get(), if c.girder { 2 } else { 0 });
        add(TRACK_ITEM.get(), 1);
    }
    out
}

pub(crate) fn set_extended(h:&mut dyn ServerHost,p:PlayerRef,extend:bool) {
    let _=held_selection::edit(h,p,Hand::Main,ID, |st|sel(st).is_some(), |st|{
        package::set_component(st,EXTENDED,extend.then_some(Tag::Byte(1)));
    });
}

#[cfg(test)]
mod first_anchor_tests {
    use super::*;

    #[test]
    fn first_anchor_gate_matches_independently_decoded_create_6010_280_axes() {
        // Captured independently for all nineteen enum values in upstream
        // bytecode. This table intentionally does NOT reuse geometry::axes.
        let expected=r#"ae 1
an 1
as 1
aw 1
cr_d 2
cr_ndx 2
cr_ndz 2
cr_o 2
cr_pdx 2
cr_pdz 2
nd 1
none 1
pd 1
te 1
tn 1
ts 1
tw 1
xo 1
zo 1
"#;
        let mut n=0;
        for row in expected.lines() {
            let (shape,arity)=row.split_once(' ').unwrap();
            assert_eq!(source_junction(shape),arity=="2", "shape {shape}");
            n+=1;
        }
        assert_eq!(n,19);
    }

    #[test]
    fn ordinary_ascending_and_portal_shapes_allow_real_first_and_bound_end_geometry() {
        for shape in ["an", "as", "ae", "aw", "tn", "ts", "te", "tw"] {
            let compact_axes = axes(shape);
            assert!(!source_junction(shape), "{shape}");
            assert_eq!(compact_axes.len(), 1, "{shape}");
            let point = IVec3::new(12, 60, -4);
            let end = End::from(point, shape, compact_axes[0].as_dvec3()).unwrap();
            assert_eq!(end.pos, point, "{shape}");
            assert_eq!(end.axis, compact_axes[0], "{shape}");
            assert_eq!(decode(&encode(end)),Some(end), "bound component on {shape}");
        }
    }
}

#[cfg(test)]
mod original_selection_status_tests {
    use super::*;
    use mod_api::{prelude::PlayersHost, testing::FakeHost};

    #[test]
    fn actual_rail_actionbar_uses_original_junction_red_without_staining_selection_cleared() {
        let mut h=FakeHost::new();let l=h.level.level();h.players.join(65,29,l);
        let p=h.player(65).unwrap();
        bar(&mut h,p,"junction_start");bar(&mut h,p,"selection_cleared");
        let history=&h.players.get(65).unwrap().action_bar;
        assert_eq!(history.len(),2);
        assert_eq!(history[0].style.color.as_deref(),Some("red"));
        assert_eq!(history[1].style.color.as_deref(),None);
    }
}
