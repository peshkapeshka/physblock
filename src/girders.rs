//! Create 6.0.10 (MIT): GirderBlock, GirderEncasedShaftBlock, ShaftBlock.useItemOn,
//! GirderPlacementHelper, GirderWrenchBehavior, ConnectedGirderModel, AllShapes.
//! Visible brackets are blockstate geometry; the encased shaft is a real shaft node.
use super::*;
use crate::kinetics::{block_of, prop};
use mod_api::{
    BlockPart, BlockState, BlockUpdateFlags, InteractionResult, LevelHost, RandomSource,
};
use std::collections::{BTreeMap, HashMap};

pub(crate) const GIRDER: &str = "create:metal_girder";
pub(crate) const ENCASED: &str = "create:metal_girder_encased_shaft";
const SHAFT: &str = "create:shaft";
const WRENCH: &str = "create:wrench";
const AX: &[&str; 3] = &["x", "y", "z"];
const DIRS: [IVec3; 6] = [
    IVec3::NEG_Y,
    IVec3::Y,
    IVec3::NEG_Z,
    IVec3::Z,
    IVec3::NEG_X,
    IVec3::X,
];
const ATTACH: [&str; 4] = [
    "attached_north",
    "attached_south",
    "attached_west",
    "attached_east",
];
const ALL: u8 = 7;
type Updates = HashMap<String, BTreeMap<[i32; 3], u8>>;
static PENDING: std::sync::LazyLock<Mutex<Updates>> =
    std::sync::LazyLock::new(|| Mutex::new(HashMap::new()));
static WATER: std::sync::OnceLock<mod_api::FluidKey> = std::sync::OnceLock::new();
struct Girder;

pub(crate) fn register(r: &mut dyn Registrar) {
    let _ = WATER.set(r.fluid_key("minecraft:water"));
    let k = r.block_key(GIRDER);
    r.block_part(k, Girder);
}
pub(crate) fn is_girder(s: &str) -> bool {
    matches!(block_of(s), GIRDER | ENCASED)
}
fn axis(d: IVec3) -> usize {
    if d.x != 0 {
        0
    } else if d.y != 0 {
        1
    } else {
        2
    }
}
fn axis_of(s: &str) -> usize {
    match prop(s, "axis") {
        Some("x") => 0,
        Some("z") => 2,
        _ => 1,
    }
}
fn set(s: &str, k: &str, b: bool) -> String {
    plotsrv::with_prop(s, k, if b { "true" } else { "false" })
}
fn has(s: &str, k: &str) -> bool {
    prop(s, k) == Some("true")
}
fn wet(s: &str) -> &str {
    prop(s, "waterlogged").unwrap_or("false")
}
fn is_beam(s: &str, a: usize) -> bool {
    a != 1
        && if block_of(s) == ENCASED {
            axis_of(s) != a
        } else {
            has(s, AX[a])
        }
}
fn extend(s: &str, a: usize) -> bool {
    match block_of(s) {
        ENCASED => is_beam(s, a),
        GIRDER => match (has(s, "x"), has(s, "z")) {
            (true, true) => true,
            (true, false) => a == 0,
            (false, true) => a == 2,
            (false, false) => a == 1,
        },
        _ => false,
    }
}
fn bare(a: usize, wet: &str, top: bool, bottom: bool) -> String {
    format!(
        "{GIRDER}[axis={},x={},z={},top={top},bottom={bottom},waterlogged={wet}]",
        AX[a],
        a == 0,
        a == 2
    )
}
fn encased(a: usize, s: &str, keep_caps: bool) -> String {
    format!(
        "{ENCASED}[axis={},top={},bottom={},waterlogged={}]",
        AX[a],
        keep_caps && has(s, "top"),
        keep_caps && has(s, "bottom"),
        wet(s)
    )
}
fn encode(s: &str, field: &str, v: bool) -> String {
    set(s, field, v)
}
fn face(d: IVec3) -> mod_api::BlockFace {
    use mod_api::BlockFace::*;
    match d.to_array() {
        [1, 0, 0] => East,
        [-1, 0, 0] => West,
        [0, 0, -1] => North,
        [0, 0, 1] => South,
        [0, 1, 0] => Up,
        _ => Down,
    }
}
fn struct_neighbors(p: IVec3) -> impl Iterator<Item = (IVec3, usize)> {
    DIRS.into_iter().map(move |d| (p + d, axis(d)))
}
fn push(dim: &str, p: IVec3, mask: u8) {
    let mut lock = PENDING.lock().unwrap_or_else(|e| e.into_inner());
    *lock
        .entry(dim.to_owned())
        .or_default()
        .entry(p.to_array())
        .or_default() |= mask;
}
pub(crate) fn changed(l: &dyn LevelHost, e: &mod_api::BlockChangedEvent) {
    let Some(old) = l.state_string(e.old) else {
        return;
    };
    let Some(new) = l.state_string(e.new) else {
        return;
    };
    let p = IVec3::new(e.pos.x, e.pos.y, e.pos.z);
    let dim = e.dimension.key().id();
    if is_girder(&new) && block_of(&new) != block_of(&old) {
        push(dim, p, ALL);
    }
    if is_girder(&old)
        && is_girder(&new)
        && block_of(&old) == block_of(&new)
        && axis_of(&old) == axis_of(&new)
        && has(&old, "x") == has(&new, "x")
        && has(&old, "z") == has(&new, "z")
    {
        return;
    }
    for (q, a) in struct_neighbors(p) {
        if l.block_state(q.to_array())
            .and_then(|s| l.state_string(s))
            .is_some_and(|s| is_girder(&s))
        {
            push(dim, q, 1 << a);
        }
    }
    if block_of(&old) == crate::railway::ID || block_of(&new) == crate::railway::ID {
        for d in &DIRS[2..] {
            let q = p - IVec3::Y + *d;
            if l.block_state(q.to_array())
                .and_then(|s| l.state_string(s))
                .is_some_and(|s| block_of(&s) == GIRDER)
            {
                push(dim, q, 1 << (2 - axis(*d)));
            }
        }
    }
}
pub(crate) fn bracket_changed(h: &dyn Host, l: LevelRef, pos: [i32; 3]) {
    let Some(dim) = l.dimension().id(h) else {
        return;
    };
    for (q, a) in struct_neighbors(IVec3::from_array(pos)) {
        if is_girder(&transport::state_at(h, l, q)) {
            push(&dim, q, 1 << a);
        }
    }
}
fn special_attach(h: &dyn Host, l: LevelRef, p: IVec3, s: &str, d: IVec3) -> bool {
    let b = block_of(s);
    let n = plotsrv::direction_name(d);
    (crate::nixie::is_nixie(b)
        && if matches!(prop(s, "double_face"), Some("wall" | "wall_reversed")) {
            prop(s, "facing") == Some(n)
        } else {
            (d == IVec3::NEG_Y) == (prop(s, "double_face") == Some("ceiling")) && d.y != 0
        })
        || (b == crate::placard::PLACARD
            && match prop(s, "face") {
                Some("floor") => d == IVec3::Y,
                Some("ceiling") => d == IVec3::NEG_Y,
                _ => prop(s, "facing") == Some(n),
            })
        || h.block_entity(l, p.to_array())
            .and_then(|b| b.data(h))
            .and_then(|c| match c.get(&crate::brackets::KEY.into()) {
                Some(mod_api::Tag::String(v)) => Some(v.to_string_lossy()),
                _ => None,
            })
            .is_some_and(|v| prop(&v, "facing") == Some(n))
}
fn connected(h: &dyn Host, l: LevelRef, p: IVec3, s: &str, d: IVec3) -> bool {
    if !is_beam(s, axis(d)) {
        return false;
    }
    let q = p + d;
    let nb = transport::state_at(h, l, q);
    // An attachment, support face, or ordinary chute descending on this side.
    special_attach(h, l, q, &nb, d)
        || crate::api::contraptions::girder(block_of(&nb))
        // `GirderBlockMixin` of Simulated.
        || crate::auger::is_auger(block_of(&nb))
        || l.block_face_sturdy(h, q.to_array(), face(-d), mod_api::SupportType::Full) == Some(true)
        || matches!(block_of(&nb), "create:chute" | "create:smart_chute")
            && prop(&nb, "facing").is_none_or(|f| f == "down")
}
/// Крепления к соседям только по их состояниям (сцены Ponder).
pub(crate) fn attached(s: &str, p: IVec3, at: &dyn Fn(IVec3) -> String) -> String {
    let mut out = s.to_owned();
    for (i, d) in DIRS[2..].iter().copied().enumerate() {
        let nb = at(p + d);
        let on = is_beam(s, axis(d))
            && !is_girder(&nb)
            && !matches!(block_of(&nb), "minecraft:air" | "")
            && (crate::api::contraptions::girder(block_of(&nb)) || !block_of(&nb).starts_with("create:") || block_of(&nb).contains("casing") || matches!(block_of(&nb), "create:chute" | "create:smart_chute"));
        out = set(&out, ATTACH[i], on);
    }
    out
}
fn vertical(h: &dyn Host, l: LevelRef, p: IVec3, s: &str, d: IVec3) -> bool {
    let q = p + d;
    let nb = transport::state_at(h, l, q);
    (block_of(s) == GIRDER && axis_of(s) == 1)
        || is_girder(&nb)
        || has(&nb, "up")
        || block_of(&nb) == crate::flapdisplay::BOARD
        || matches!(
            block_of(&nb),
            "minecraft:lantern"
                | "minecraft:soul_lantern"
                | "minecraft:copper_lantern"
                | "minecraft:exposed_copper_lantern"
                | "minecraft:weathered_copper_lantern"
                | "minecraft:oxidized_copper_lantern"
                | "minecraft:waxed_copper_lantern"
                | "minecraft:waxed_exposed_copper_lantern"
                | "minecraft:waxed_weathered_copper_lantern"
                | "minecraft:waxed_oxidized_copper_lantern"
        ) && ((d.y < 0) == has(&nb, "hanging"))
        || matches!(block_of(&nb), "minecraft:chain" | "minecraft:iron_chain") && axis_of(&nb) == 1
        || (d.y < 0 && prop(&nb, "face") == Some("ceiling"))
        || (d.y > 0 && prop(&nb, "face") == Some("floor"))
        || special_attach(h, l, q, &nb, d)
}
fn refresh(h: &dyn Host, l: LevelRef, p: IVec3, s: &str, mask: u8) -> String {
    let enc = block_of(s) == ENCASED;
    let mut s = s.to_owned();
    for a in [0, 2] {
        if enc || (mask & (1 << a)) == 0 {
            continue;
        }
        let ed = kinetics::unit(a);
        let hold = axis_of(&s) == a || [ed, -ed].into_iter().any(|d| connected(h, l, p, &s, d));
        let inherited = [ed, -ed].into_iter().any(|d| {
            let q = p + d;
            let nb = transport::state_at(h, l, q);
            is_girder(&nb) && is_beam(&nb, a) || special_attach(h, l, q, &nb, d)
        });
        let ed = kinetics::unit(2 - a);
        let track = [ed, -ed].into_iter().any(|d| {
            let above = transport::state_at(h, l, p + IVec3::Y + d);
            block_of(&above) == crate::railway::ID
                && prop(&above, "shape") == Some(if a == 0 { "xo" } else { "zo" })
        });
        s = encode(&s, AX[a], hold || inherited || track);
    }
    if mask & 2 != 0 {
        for (d, key) in [(IVec3::Y, "top"), (IVec3::NEG_Y, "bottom")] {
            let q = (p + d).to_array();
            let has_support = l.block_state(h, q).is_some_and(|b| {
                h.block_state_string(b).is_some_and(|text| is_girder(&text))
                    || l.block_shape(h, b, q, mod_api::BlockShapeKind::Outline)
                        .is_some_and(|v| !v.is_empty())
            });
            s = set(
                &s,
                key,
                (has(&s, key) && has_support) || vertical(h, l, p, &s, d),
            );
        }
    }
    for (i, d) in DIRS[2..].iter().copied().enumerate() {
        s = set(&s, ATTACH[i], connected(h, l, p, &s, d));
    }
    s
}
pub(crate) fn settle(h: &mut dyn ServerHost, l: LevelRef) {
    let Some(dim) = l.dimension().id(&*h) else {
        return;
    };
    let work = PENDING
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(&dim)
        .unwrap_or_default();
    for (q, mask) in work {
        if !l.is_loaded(&*h, q) {
            continue;
        }
        let p = IVec3::from_array(q);
        let s = transport::state_at(&*h, l, p);
        if !is_girder(&s) {
            continue;
        }
        let next = refresh(&*h, l, p, &s, mask);
        if next != s
            && let Some(st) = h.block_state_id(&next)
        {
            let _ = l.set_block(
                h,
                q,
                st,
                BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS,
            );
        }
    }
}
pub(crate) fn placement(
    l: &dyn LevelHost,
    e: &mod_api::StateForPlacementEvent<'_>,
) -> Option<Option<BlockState>> {
    let s = l.state_string(e.state)?;
    if !is_girder(&s) {
        return None;
    }
    let c = e.context;
    let wet = e.fluid.is_source() && WATER.get() == Some(&e.fluid.fluid);
    let water = if wet { "true" } else { "false" };
    let p = IVec3::new(c.pos.x, c.pos.y, c.pos.z);
    if block_of(&s) == GIRDER {
        return Some(l.block_state_id(&bare(
            axis(IVec3::from_array(c.face.normal())),
            water,
            false,
            false,
        )));
    }
    let mut pref = Vec::new();
    for a in [0, 2] {
        if [-1, 1].into_iter().any(|n| {
            let d = kinetics::unit(a) * n;
            l.block_state((p + d).to_array())
                .and_then(|b| l.state_string(b))
                .and_then(|s| kinetics::parse(&s))
                .is_some_and(|s| kinetics::port(&s, -d))
        }) {
            pref.push(a);
        }
    }
    let yaw = (c.yaw / 90. + 0.5).floor() as i32;
    let a = if pref.len() == 1 {
        pref[0]
    } else if yaw.rem_euclid(2) == 0 {
        0
    } else {
        2
    };
    Some(l.block_state_id(&format!("{ENCASED}[axis={},waterlogged={water}]", AX[a])))
}
fn sorted_dirs(pos: [i32; 3], point: [f64; 3]) -> [IVec3; 6] {
    let cp = IVec3::from_array(pos).as_dvec3() + 0.5;
    let point = DVec3::from_array(point);
    let mut dirs = DIRS;
    dirs.sort_by(|a, b| {
        let delta = |d: IVec3| (cp + d.as_dvec3() * 0.5).distance_squared(point);
        delta(*a).total_cmp(&delta(*b))
    });
    dirs
}
fn extension(
    h: &dyn Host,
    l: LevelRef,
    p: PlayerRef,
    pos: [i32; 3],
    s: &str,
    point: [f64; 3],
) -> Option<([i32; 3], IVec3)> {
    let range = crate::extendo::placement_assist_range(h, p);
    for d in sorted_dirs(pos, point) {
        if !extend(s, axis(d)) {
            continue;
        }
        for i in 1..=range {
            let q = (IVec3::from_array(pos) + d * i).to_array();
            if !l.is_loaded(h, q) || l.in_world_bounds(h, q) != Some(true) {
                break;
            }
            let Some(st) = l.block_state(h, q) else {
                break;
            };
            if h.block_states().replaceable(st) == Some(true) {
                return Some((q, d));
            }
            if !h
                .block_state_string(st)
                .is_some_and(|nb| extend(&nb, axis(d)))
            {
                break;
            }
        }
    }
    None
}
fn placement_action(s: &str, held: &str, shift: bool, build: bool) -> bool {
    if !build || shift {
        return false;
    }
    match (block_of(s), held) {
        (GIRDER, SHAFT) => true,
        (SHAFT, GIRDER) => axis_of(s) != 1,
        (GIRDER | ENCASED, GIRDER) => true,
        _ => false,
    }
}
pub(crate) fn takes(
    h: &dyn Host,
    l: LevelRef,
    p: PlayerRef,
    s: &str,
    held: &str,
    shift: bool,
    e: &mod_api::BlockClick<'_>,
) -> bool {
    if !placement_action(s, held, shift, p.may_build(h) == Some(true)) {
        return false;
    }
    held != GIRDER || block_of(s) == SHAFT || extension(h, l, p, e.pos, s, e.hit.point).is_some()
}
fn sound(h: &mut dyn ServerHost, l: LevelRef, pos: [i32; 3], s: &str, v: f32, pitch: f32) {
    crate::sounds::play(h, l, s, (IVec3::from_array(pos).as_dvec3() + 0.5).to_array(), mod_api::SoundSource::Blocks, v, pitch);
}
pub(crate) fn click(
    h: &mut dyn ServerHost,
    e: &mod_api::BlockClick<'_>,
    s: &str,
) -> Option<InteractionResult> {
    let player = h.player(e.player)?;
    let l = player.entity().level(&*h)?;
    let stack = e.stack?;
    let held = stack.item().id(&*h);
    let click_dir = IVec3::from_array(e.hit.face);
    if !takes(
        &*h,
        l,
        player,
        s,
        &held,
        player.entity().is_shift_key_down(&*h)?,
        e,
    ) {
        return None;
    }
    if block_of(s) == SHAFT || held == SHAFT {
        let from_girder = block_of(s) == GIRDER;
        let a = if from_girder {
            if has(s, "x") || click_dir.z != 0 {
                2
            } else {
                0
            }
        } else {
            axis_of(s)
        };
        let raw = encased(a, s, from_girder);
        let next = refresh(&*h, l, IVec3::from_array(e.pos), &raw, ALL);
        let st = h.block_state_id(&next)?;
        if l.set_block(
            h,
            e.pos,
            st,
            BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS,
        )
        .ok()
            != Some(true)
        {
            return None;
        }
        if from_girder {
            sound(
                h,
                l,
                e.pos,
                "minecraft:block.netherite_block.hit",
                0.5,
                1.25,
            );
        }
    } else {
        let (q, d) = extension(&*h, l, player, e.pos, s, e.hit.point)?;
        if player.may_use_item_at(&*h, q, face(d), stack) != Some(true) {
            return None;
        }
        let water = l
            .fluid_state(&*h, q)
            .is_some_and(|f| f.is_source() && WATER.get() == Some(&f.fluid));
        let raw = bare(axis(d), if water { "true" } else { "false" }, false, false);
        let st = h.block_state_id(&refresh(&*h, l, IVec3::from_array(q), &raw, ALL))?;
        for bb in l.block_shape(&*h, st, q, mod_api::BlockShapeKind::Collision)? {
            let lo = std::array::from_fn(|i| bb[i] + f64::from(q[i]));
            let hi = std::array::from_fn(|i| bb[i + 3] + f64::from(q[i]));
            if l.entities_in(&*h, lo, hi).is_some_and(|ents| {
                ents.into_iter().any(|e| {
                    e.kind(&*h).is_some_and(|k| {
                        !matches!(
                            k.id(&*h).as_str(),
                            "minecraft:item" | "minecraft:experience_orb"
                        )
                    })
                })
            }) {
                return None;
            }
        }
        player.place_block(h, l, q, st, true).ok()?;
        sound(h, l, q, "minecraft:block.netherite_block.place", 1., 0.8);
        let _ = l.game_event(
            h,
            "minecraft:block_place",
            (IVec3::from_array(q).as_dvec3() + 0.5).to_array(),
            mod_api::GameEventContext {
                source_entity: Some(player.entity()),
                affected_state: Some(st),
            },
        );
    }
    if !player.is_creative(&*h)? {
        let _ = mod_api::LivingRef::new(player.entity()).set_hand_item(
            h,
            e.hand,
            stack.clone().shrink(1),
        );
    }
    Some(InteractionResult::SuccessServer)
}
fn one_beam(s: &str) -> bool {
    has(s, "x") ^ has(s, "z")
}
fn cap(s: &str, d: IVec3) -> String {
    let k = if d.y > 0 { "top" } else { "bottom" };
    let next = set(s, k, !has(s, k));
    if axis_of(s) == 1 && !(has(&next, "top") && has(&next, "bottom")) {
        plotsrv::with_prop(&next, "axis", if has(s, "x") { "x" } else { "z" })
    } else {
        next
    }
}
pub(crate) fn wrench(
    h: &mut dyn ServerHost,
    p: PlayerRef,
    l: LevelRef,
    pos: [i32; 3],
    s: &str,
    shift: bool,
    point: [f64; 3],
) -> Option<InteractionResult> {
    if !is_girder(s) || shift {
        return None;
    }
    if block_of(s) == ENCASED {
        let raw = bare(2 - axis_of(s), wet(s), has(s, "top"), has(s, "bottom"));
        let next = h.block_state_id(&refresh(&*h, l, IVec3::from_array(pos), &raw, ALL))?;
        if l.set_block(
            h,
            pos,
            next,
            BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS,
        )
        .ok()
            != Some(true)
        {
            return None;
        }
        if !p.is_creative(&*h)?
            && let Some(st) = crate::sawing::stack_of(&*h, SHAFT, 1)
        {
            let _ = p.give_stack(h, st);
        }
        let pitch = l
            .random(&*h)
            .map(|mut r| {
                let n = r.next_float();
                l.set_random(h, r);
                n + 0.5
            })
            .unwrap_or(1.);
        sound(h, l, pos, "create:wrench_rotate", 1., pitch);
    } else if one_beam(s) {
        let p = IVec3::from_array(pos);
        let mut found = false;
        for d in sorted_dirs(pos, point).into_iter().filter(|d| d.y != 0) {
            let q = p + d;
            let nb = transport::state_at(&*h, l, q);
            let pair = block_of(&nb) == GIRDER;
            if pair && !one_beam(&nb) {
                continue;
            }
            let flags = BlockUpdateFlags::CLIENTS | BlockUpdateFlags::KNOWN_SHAPE;
            let st = h.block_state_id(&cap(s, d))?;
            let _ = l.set_block(h, pos, st, flags);
            if pair && let Some(st) = h.block_state_id(&cap(&nb, -d)) {
                let _ = l.set_block(h, q.to_array(), st, flags);
            }
            found = true;
            break;
        }
        if !found {
            return Some(InteractionResult::Fail);
        }
    } else {
        return Some(InteractionResult::Fail);
    }
    Some(InteractionResult::SuccessServer)
}
#[mod_api::horizon_part]
impl BlockPart for Girder {
    fn state_for_placement(
        &self,
        l: &dyn LevelHost,
        e: &mut mod_api::StateForPlacementEvent<'_>,
    ) -> Option<Option<BlockState>> {
        placement(l, e)
    }
    fn use_item_on(
        &self,
        h: &mut dyn ServerHost,
        e: &mut mod_api::UseItemOnEvent<'_>,
    ) -> Option<InteractionResult> {
        let s = h.block_state_string(e.state)?;
        click(h, e.click, &s)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn real_shaft_ports_are_perpendicular_to_girder_running_direction() {
        for a in [0, 2] {
            let s = encased(
                a,
                "create:metal_girder[waterlogged=true,top=true,bottom=false]",
                true,
            );
            let n = kinetics::parse(&s).unwrap();
            assert!(kinetics::port(&n, kinetics::unit(a)));
            assert!(kinetics::port(&n, -kinetics::unit(a)));
            assert!(!kinetics::port(&n, kinetics::unit(2 - a)));
            assert!(extend(&s, 2 - a) && !extend(&s, a));
            assert!(!extend(&s, 1));
            assert_eq!(wet(&s), "true");
            assert!(has(&s, "top") && !has(&s, "bottom"));
        }
    }
    #[test]
    fn caps_convert_pillar_to_horizontal_manually() {
        let s = "create:metal_girder[axis=y,x=true,z=false,top=true,bottom=true]";
        let q = cap(s, IVec3::Y);
        assert_eq!(axis_of(&q), 0);
        assert!(!has(&q, "top") && has(&q, "bottom"));
        assert!(extend(&q, 0) && !extend(&q, 1) && !extend(&q, 2));
        assert!(!placement_action(SHAFT, GIRDER, false, true));
        assert!(placement_action(
            "create:shaft[axis=x]",
            GIRDER,
            false,
            true
        ));
    }
}
