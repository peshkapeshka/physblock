//! Create 6.0.10 (MIT): ConnectedPillarBlock, LayeredBlock, MetalLadderBlock and
//! its PlacementHelper, TrainTrapdoorBlock. AllPaletteStoneTypes and registration
//! in tools/gen_decor.py. Rendering uses the pinned jar; Create-specific CT is not available.
use super::*;
use crate::kinetics::{block_of, prop};
use mod_api::{
    BlockPart, BlockState, BlockUpdateFlags, InteractionResult, LevelHost, LevelTicksHost,
    LevelWriteHost, RandomSource,
};
use std::sync::Mutex;

const STONES: &[&str] = &[
    "granite",
    "diorite",
    "andesite",
    "calcite",
    "dripstone",
    "deepslate",
    "tuff",
    "asurine",
    "crimsite",
    "limestone",
    "ochrum",
    "scoria",
    "scorchia",
    "veridium",
];
const METALS: &[&str] = &["andesite", "brass", "copper"];
const TRAP: &str = "create:framed_glass_trapdoor";
const DIRS: [IVec3; 6] = [
    IVec3::NEG_Y,
    IVec3::Y,
    IVec3::NEG_Z,
    IVec3::Z,
    IVec3::NEG_X,
    IVec3::X,
];
struct Pillar;
struct Trap;
struct Cardboard;
struct Ladder;

pub(crate) fn register(r: &mut dyn mod_api::Registrar) {
    for stone in STONES {
        let id = r.block_key(&format!("create:{stone}_pillar"));
        r.block_part(id, Pillar);
    }
    let deco = ["createdeco:zinc", "createdeco:iron", "createdeco:industrial_iron"].map(String::from);
    // Create Deco's sheet metal is a `ConnectedPillarBlock` too.
    for metal in ["andesite", "zinc", "copper", "brass", "iron", "industrial_iron"] {
        let id = r.block_key(&format!("createdeco:{metal}_sheet_metal"));
        r.block_part(id, Pillar);
    }
    for metal in METALS.iter().map(|m| format!("create:{m}")).chain(deco) {
        let id = r.block_key(&format!("{metal}_ladder"));
        r.block_part(id, Ladder);
    }
    for n in [TRAP, "create:train_trapdoor"] {
        let id = r.block_key(n);
        r.block_part(id, Trap);
    }
    for n in ["create:cardboard_block", "create:bound_cardboard_block"] {
        let id = r.block_key(n);
        r.block_part(id, Cardboard);
    }
}
/// A `ConnectedPillarBlock` of another mod.
pub(crate) fn register_pillar(r: &mut dyn mod_api::Registrar, name: &str) {
    let id = r.block_key(name);
    r.block_part(id, Pillar);
}
#[mod_api::horizon_part]
impl BlockPart for Cardboard {
    fn state_for_placement(
        &self,
        l: &dyn LevelHost,
        e: &mut mod_api::StateForPlacementEvent<'_>,
    ) -> Option<Option<BlockState>> {
        let yaw = e.context.yaw.rem_euclid(180.);
        Some(l.block_state_id(&plotsrv::with_prop(
            &l.state_string(e.state)?,
            "axis",
            if (45.0..135.0).contains(&yaw) {
                "x"
            } else {
                "z"
            },
        )))
    }
}
fn at(level: &dyn LevelHost, pos: IVec3) -> Option<String> {
    level.state_string(level.block_state(pos.to_array())?)
}
fn axis_vec(a: &str) -> IVec3 {
    match a {
        "x" => IVec3::X,
        "z" => IVec3::Z,
        _ => IVec3::Y,
    }
}
fn joins(s: &str, o: &str) -> bool {
    block_of(s) == block_of(o) && prop(s, "axis") == prop(o, "axis")
}
pub(crate) fn conn(axis: &str, side: IVec3) -> Option<&'static str> {
    if axis_vec(axis).dot(side) != 0 {
        return None;
    }
    Some(match axis {
        "y" => plotsrv::direction_name(side),
        "x" if side.y != 0 => {
            if side.y > 0 {
                "east"
            } else {
                "west"
            }
        }
        "x" => plotsrv::direction_name(side),
        _ if side.y != 0 => {
            if side.y > 0 {
                "west"
            } else {
                "east"
            }
        }
        _ => {
            if side.x > 0 {
                "north"
            } else {
                "south"
            }
        }
    })
}
fn column(level: &dyn LevelHost, p: IVec3, s: &str) -> String {
    let axis = prop(s, "axis").unwrap_or("y");
    let mut out = s.to_owned();
    for side in DIRS {
        let Some(key) = conn(axis, side) else {
            continue;
        };
        let paired = [-1, 1].into_iter().all(|sign| {
            for n in 0..1000 {
                let q = p + axis_vec(axis) * (n * sign);
                if !level.is_loaded(q.to_array()) {
                    break;
                }
                let own = n == 0 || at(level, q).is_some_and(|other| joins(s, &other));
                let adj = at(level, q + side).is_some_and(|other| joins(s, &other));
                if own != adj {
                    return false;
                }
                if !own {
                    break;
                }
            }
            true
        });
        out = plotsrv::with_prop(&out, key, if paired { "true" } else { "false" });
    }
    out
}
#[mod_api::horizon_part]
impl BlockPart for Pillar {
    fn state_for_placement(
        &self,
        l: &dyn LevelHost,
        e: &mut mod_api::StateForPlacementEvent<'_>,
    ) -> Option<Option<BlockState>> {
        let s = l.state_string(e.state)?;
        let c = e.context;
        let p = IVec3::new(c.pos.x, c.pos.y, c.pos.z);
        let side = create::direction_vec(c.face);
        let behind = at(l, p - side).unwrap_or_default();
        let axis = if !c.sneaking && block_of(&behind) == block_of(&s) {
            prop(&behind, "axis")?
        } else if side.x != 0 {
            "x"
        } else if side.y != 0 {
            "y"
        } else {
            "z"
        };
        Some(l.block_state_id(&column(l, p, &plotsrv::with_prop(&s, "axis", axis))))
    }
    fn update_shape(
        &self,
        l: &mut dyn LevelTicksHost,
        e: &mut mod_api::UpdateShapeEvent,
    ) -> Option<BlockState> {
        let s = l.state_string(e.state)?;
        let o = l.state_string(e.neighbour)?;
        let side = create::direction_vec(e.direction);
        let axis = prop(&s, "axis")?;
        let key = conn(axis, side);
        // The native level's lifecycle hooks are read-only. When the column ending changes,
        // recompute from this end on the following tick (Create calls updateColumn on remove).
        if key.is_none() || !joins(&s, &o) {
            l.schedule_block_tick([e.pos.x, e.pos.y, e.pos.z], e.state.block(), 1);
        }
        if !joins(&s, &o) {
            return key.and_then(|k| l.block_state_id(&plotsrv::with_prop(&s, k, "false")));
        }
        if let Some(k) = key {
            let v = prop(&o, conn(axis, -side)?)?;
            l.block_state_id(&plotsrv::with_prop(&s, k, v))
        } else {
            Some(e.neighbour)
        }
    }
    fn tick_block(
        &self,
        l: &mut dyn LevelWriteHost,
        e: &mut mod_api::TickBlockEvent,
    ) -> mod_api::Flow {
        if let Some(s) = l.state_string(e.state) {
            let p = IVec3::new(e.pos.x, e.pos.y, e.pos.z);
            let result = column(l, p, &s);
            if s != result
                && let Some(st) = l.block_state_id(&result)
            {
                l.set_block(
                    p.to_array(),
                    st,
                    BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS,
                );
            }
        }
        mod_api::Flow::Cancel
    }
}
pub(crate) fn trapdoor_click(s: &str, held: &str, sneaking: bool) -> bool {
    matches!(block_of(s), TRAP | "create:train_trapdoor")
        && held != "create:wrench"
        && (!sneaking || held.is_empty())
}
impl Trap {
    fn toggle(
        h: &mut dyn ServerHost,
        click: &mod_api::BlockClick<'_>,
        state: BlockState,
    ) -> Option<InteractionResult> {
        let p = h.player(click.player)?;
        let l = p.entity().level(&*h)?;
        let s = h.block_state_string(state)?;
        let held = click
            .stack
            .map(|st| st.item().id(&*h).to_string())
            .unwrap_or_default();
        if !trapdoor_click(
            &s,
            &held,
            p.entity().is_shift_key_down(&*h).unwrap_or(false),
        ) {
            return None;
        }
        let open = prop(&s, "open") != Some("true");
        let st = h.block_state_id(&plotsrv::with_prop(
            &s,
            "open",
            if open { "true" } else { "false" },
        ))?;
        if l.set_block(h, click.pos, st, BlockUpdateFlags::CLIENTS)
            .ok()
            != Some(true)
        {
            return None;
        }
        let at = (IVec3::from_array(click.pos).as_dvec3() + 0.5).to_array();
        let sound = if open {
            "minecraft:block.iron_trapdoor.open"
        } else {
            "minecraft:block.iron_trapdoor.close"
        };
        let pitch = 0.9
            + l.random(&*h)
                .map(|mut r| {
                    let v = r.next_float();
                    l.set_random(h, r);
                    v
                })
                .unwrap_or(0.5)
                * 0.1;
        crate::sounds::play(h, l, sound, at, mod_api::SoundSource::Blocks, 1., pitch);
        let ev = if open {
            "minecraft:block_open"
        } else {
            "minecraft:block_close"
        };
        let _ = l.game_event(
            h,
            ev,
            at,
            mod_api::GameEventContext {
                source_entity: Some(p.entity()),
                affected_state: None,
            },
        );
        Some(InteractionResult::SuccessServer)
    }
}
#[mod_api::horizon_part]
impl BlockPart for Trap {
    fn use_without_item(
        &self,
        h: &mut dyn ServerHost,
        e: &mut mod_api::UseWithoutItemEvent<'_>,
    ) -> Option<InteractionResult> {
        Self::toggle(h, e.click, e.state)
    }
}
pub(crate) fn ladder(s: &str) -> bool {
    matches!(
        block_of(s),
        "create:andesite_ladder" | "create:brass_ladder" | "create:copper_ladder"
            | "createdeco:zinc_ladder" | "createdeco:iron_ladder" | "createdeco:industrial_iron_ladder"
    )
}
pub(crate) fn block_face(v: IVec3) -> mod_api::BlockFace {
    use mod_api::BlockFace::*;
    match (v.x, v.y, v.z) {
        (1, 0, 0) => East,
        (-1, 0, 0) => West,
        (0, 0, 1) => South,
        (0, 0, -1) => North,
        (0, 1, 0) => Up,
        _ => Down,
    }
}
fn support(h: &dyn Host, l: LevelRef, pos: IVec3, s: &str) -> bool {
    let Some(dir) = prop(s, "facing").and_then(plotsrv::direction_named) else {
        return false;
    };
    if l.block_face_sturdy(
        h,
        (pos - dir).to_array(),
        block_face(dir),
        mod_api::SupportType::Full,
    ) == Some(true)
    {
        return true;
    }
    l.block_state(h, (pos + IVec3::Y).to_array())
        .and_then(|st| h.block_state_string(st))
        .is_some_and(|a| block_of(s) == block_of(&a) && prop(s, "facing") == prop(&a, "facing"))
}
fn extension(
    h: &dyn Host,
    p: PlayerRef,
    l: LevelRef,
    pos: IVec3,
    s: &str,
    held: &str,
    shift: bool,
) -> Option<(IVec3, String)> {
    if shift || !ladder(s) || !ladder(held) || !p.may_build(h)? {
        return None;
    }
    let dir = if p.entity().rotation(h)?[1] < 0. {
        IVec3::Y
    } else {
        IVec3::NEG_Y
    };
    let range = crate::extendo::placement_assist_range(h, p);
    let (q, st) = ladder_end(pos, dir, range, |q| {
        let at = q.to_array();
        if !l.is_loaded(h, at) || l.in_world_bounds(h, at) != Some(true) {
            return None;
        }
        let st = l.block_state(h, at)?;
        let other = h.block_state_string(st)?;
        let skip = ladder(&other) || block_of(&other) == "minecraft:ladder";
        Some((skip, st))
    })?;
    // The original asks the candidate BlockState, not an item or block tag.
    if !support(h, l, q, s) || h.block_states().replaceable(st) != Some(true) {
        return None;
    }
    let fluid = l.fluid_state(h, q.to_array())?;
    let wet = fluid.fluid.id(h).as_str() == "minecraft:water";
    Some((
        q,
        format!("{held}[facing={},waterlogged={wet}]", prop(s, "facing")?),
    ))
}

// The first non-ladder cell is the only candidate; a refused read or full-length
// column never skips ahead or reaches across an unloaded chunk.
fn ladder_end<T>(
    p: IVec3,
    d: IVec3,
    range: i32,
    mut read: impl FnMut(IVec3) -> Option<(bool, T)>,
) -> Option<(IVec3, T)> {
    for offset in 1..=range {
        let q = p + d * offset;
        let (attached, state) = read(q)?;
        if !attached {
            return Some((q, state));
        }
    }
    None
}
pub(crate) fn takes(
    h: &dyn Host,
    p: PlayerRef,
    l: LevelRef,
    pos: IVec3,
    s: &str,
    held: &str,
    shift: bool,
) -> bool {
    trapdoor_click(s, held, shift) || extension(h, p, l, pos, s, held, shift).is_some()
}
static SUPPORT: Mutex<Vec<(String, IVec3)>> = Mutex::new(Vec::new());
pub(crate) fn check_support(h: &mut dyn ServerHost, l: LevelRef) {
    let mut lock = SUPPORT.lock().unwrap_or_else(|e| e.into_inner());
    if lock.is_empty() {
        return;
    }
    let Some(dim) = l.dimension().id(&*h) else {
        return;
    };
    let mut here = Vec::new();
    lock.retain(|(d, p)| {
        if d == &dim {
            here.push(*p);
            false
        } else {
            true
        }
    });
    drop(lock);
    for p in here {
        if let Some(s) = l
            .block_state(&*h, p.to_array())
            .and_then(|st| h.block_state_string(st))
            && ladder(&s)
            && !support(&*h, l, p, &s)
        {
            let _ = l.destroy_block(h, p.to_array(), true, None, false);
        }
    }
}
#[mod_api::horizon_part]
impl BlockPart for Ladder {
    fn can_survive(&self, l: &dyn LevelHost, e: &mut mod_api::CanSurviveEvent) -> Option<bool> {
        let s = l.state_string(e.state)?;
        let above = at(l, IVec3::new(e.pos.x, e.pos.y + 1, e.pos.z))?;
        (block_of(&s) == block_of(&above) && prop(&s, "facing") == prop(&above, "facing"))
            .then_some(true)
    }
    fn update_shape(
        &self,
        _l: &mut dyn LevelTicksHost,
        e: &mut mod_api::UpdateShapeEvent,
    ) -> Option<BlockState> {
        if create::direction_vec(e.direction) == IVec3::Y {
            let entry = (
                e.dimension.key().id().to_owned(),
                IVec3::new(e.pos.x, e.pos.y, e.pos.z),
            );
            let mut lock = SUPPORT.lock().unwrap_or_else(|e| e.into_inner());
            if !lock.contains(&entry) {
                lock.push(entry)
            }
        }
        None
    }
    fn use_item_on(
        &self,
        h: &mut dyn ServerHost,
        e: &mut mod_api::UseItemOnEvent<'_>,
    ) -> Option<InteractionResult> {
        let click = e.click;
        let p = h.player(click.player)?;
        let l = p.entity().level(&*h)?;
        let s = h.block_state_string(e.state)?;
        let stack = click.stack?;
        let held = stack.item().id(&*h).to_string();
        let (q, name) = extension(
            &*h,
            p,
            l,
            IVec3::from_array(click.pos),
            &s,
            &held,
            p.entity().is_shift_key_down(&*h)?,
        )?;
        if p.may_use_item_at(
            &*h,
            q.to_array(),
            block_face((q - IVec3::from_array(click.pos)).signum()),
            stack,
        ) != Some(true)
        {
            return None;
        }
        let st = h.block_state_id(&name)?;
        if l.set_block(
            h,
            q.to_array(),
            st,
            BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS,
        )
        .ok()
            != Some(true)
        {
            return None;
        }
        if !p.is_creative(&*h)? {
            let _ = mod_api::LivingRef::new(p.entity()).set_hand_item(
                h,
                click.hand,
                stack.clone().shrink(1),
            );
        }
        let at = (q.as_dvec3() + 0.5).to_array();
        let _ = l.play_sound(
            h,
            "minecraft:block.copper.place",
            at,
            mod_api::SoundSource::Blocks,
            1.,
            0.8,
        );
        let _ = l.game_event(
            h,
            "minecraft:block_place",
            at,
            mod_api::GameEventContext {
                source_entity: Some(p.entity()),
                affected_state: Some(st),
            },
        );
        Some(InteractionResult::SuccessServer)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ladder_extension_honors_pitch_range_and_the_first_non_ladder() {
        let origin = IVec3::new(-2, 40, 7);
        for dir in [IVec3::Y, IVec3::NEG_Y] {
            for range in [12, 16] {
                let last = origin + dir * range;
                assert_eq!(
                    ladder_end(origin, dir, range, |q| Some((q != last, 7))),
                    Some((last, 7))
                );
                assert_eq!(ladder_end(origin, dir, range, |_| Some((true, 7))), None);
                let mut calls = 0;
                assert_eq!(
                    ladder_end(origin, dir, range, |_| {
                        calls += 1;
                        if calls == 2 { None } else { Some((true, 7)) }
                    }),
                    None
                );
                assert_eq!(calls, 2);
                assert_eq!(
                    ladder_end(origin, dir, range, |_| Some((false, 3))),
                    Some((origin + dir, 3))
                );
            }
        }
    }
    #[test]
    fn pillar_sides_are_local_to_axis() {
        for axis in ["x", "y", "z"] {
            let mut sides: Vec<_> = DIRS.iter().filter_map(|&s| conn(axis, s)).collect();
            sides.sort_unstable();
            assert_eq!(sides, ["east", "north", "south", "west"]);
        }
        assert_eq!(conn("z", IVec3::Y), Some("west"));
        assert_eq!(conn("x", IVec3::Y), Some("east"));
    }
}
