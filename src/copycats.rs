//! Create 6.0.10 (MIT): CopycatBlock, CopycatBlockEntity, WaterloggedCopycatBlock,
//! CopycatPanelBlock, CopycatStepBlock, CopycatPanelModel and CopycatStepModel,
//! BakedModelHelper.cropAndMove, PoleHelper, CopycatSpecialCases and CopycatBarsModel.
//! This implementation accepts the
//! supported material profile in #create:pb_copycat_supported.
use super::*;
use crate::api::State;
use crate::api::copycats::{Assist, Piece, bit, of};
use crate::kinetics::{block_of, prop};
use mod_api::{
    BlockEntityDrawContext, BlockEntityPart, BlockPart, BlockState, Compound, Direction,
    FaceSprite, HostSide, HostTransaction, InteractionResult, ItemPart, ItemPlace, ItemResource,
    ItemStack, LevelHost, Tag, Transaction,
};
use std::{cell::Cell, sync::OnceLock};

pub(crate) const PANEL: &str = "create:copycat_panel";
pub(crate) const STEP: &str = "create:copycat_step";
const BASE: &str = "create:copycat_base";
const KEY: &str = "PbCopycatMaterial";
const PROFILE: &str = "create:pb_copycat_supported";
const BARS: &str = "create:pb_copycat_panel_bars";
const TRAPDOORS: &str = "create:pb_copycat_panel_trapdoors";
const BAR_MODEL: &str = "create:copycat_bars";
fn special(h: &dyn Host, k: mod_api::BlockKey, tag: &str) -> bool {
    h.block_in_tag(k, tag) == Some(true)
}

static WATER: OnceLock<mod_api::FluidKey> = OnceLock::new();
struct Copycat;

pub(crate) fn register(r: &mut dyn mod_api::Registrar) {
    let _ = WATER.set(r.fluid_key("minecraft:water"));
    attach(r, "create:copycat", &[PANEL, STEP]);
}

/// Блок-сущность, хранилище материала и предметы копикетов `blocks`.
pub(crate) fn attach(r: &mut dyn mod_api::Registrar, kind: &str, blocks: &[&str]) {
    let kind = r.block_entity_type(kind).blocks(blocks).build();
    if let Err(err) = r.block_entity_part(&kind, Copycat) {
        eprintln!("physblock: copycat part not attached: {err:?}");
    }
    for &id in blocks {
        let block = r.block_key(id);
        r.block_container(
            &block,
            mod_api::ModContainer {
                slots: 1,
                faces: std::array::from_fn(|_| Vec::new()),
                inputs: Vec::new(),
                outputs: Vec::new(),
                menu: None,
            },
        );
        attach_item(r, id);
    }
}

pub(crate) fn attach_item(r: &mut dyn mod_api::Registrar, item: &str) {
    let item = r.item_key(item);
    r.item_part(item, Copycat);
}

pub(crate) fn is_copycat(s: &str) -> bool {
    matches!(block_of(s), PANEL | STEP) || of(s).is_some()
}

/// Как такой блок помогает ставить следующий.
fn assist(s: &str) -> Option<Assist> {
    if let Some(copycat) = of(s) {
        return copycat.assist.as_ref().map(|rule| rule(&State::new(s)));
    }
    let facing = crate::api::Axis::of(direction(plotsrv::direction_named(prop(s, "facing")?)?));
    use crate::api::Axis::{X, Z};
    Some(if block_of(s) == PANEL { Assist::Around(facing) } else { Assist::Along(if facing == X { Z } else { X }) })
}

pub(crate) fn material(c: &Compound) -> Option<String> {
    match c.get(&KEY.into())? {
        Tag::String(s) => {
            let s = s.to_string_lossy();
            (!s.is_empty()).then_some(s)
        }
        _ => None,
    }
}
fn at(h: &dyn Host, l: LevelRef, pos: [i32; 3]) -> Option<String> {
    material(&h.block_entity(l, pos)?.data(h)?)
}
fn axis_of(d: IVec3) -> usize {
    d.to_array().iter().position(|&n| n != 0).unwrap_or(1)
}
fn axis_name(d: IVec3) -> &'static str {
    ["x", "y", "z"][axis_of(d)]
}

fn allowed(h: &dyn Host, id: mod_api::BlockKey, panel: bool) -> bool {
    if panel && (special(h, id, BARS) || special(h, id, TRAPDOORS)) {
        return true;
    }
    h.block_in_tag(id, PROFILE) == Some(true)
        && (h.block_in_tag(id, "create:copycat_allow") == Some(true)
            || h.block_in_tag(id, "create:copycat_deny") != Some(true))
}
fn accepted(
    h: &dyn Host,
    l: LevelRef,
    pos: [i32; 3],
    item: &ItemStack,
    face: IVec3,
    panel: bool,
) -> Option<String> {
    let b = h.item_block(item.item())?;
    if !allowed(h, b, panel) {
        return None;
    }
    let st = h.block_state_default(b)?;
    let bs = h.block_states();
    // No positional friction delegate exists in this SDK; only accept default friction.
    if bs.friction(st)? != 0.6 {
        return None;
    }
    if h.block_in_tag(b, "create:copycat_allow") != Some(true)
        && !(panel && (special(h, b, BARS) || special(h, b, TRAPDOORS)))
    {
        if bs.has_block_entity(st)? {
            return None;
        }
        // The static profile is shared; the authoritative level can also
        // verify hypothetical vanilla shapes; a client cannot ask them at all.
        if let Some(collision) = l.block_shape(h, st, pos, mod_api::BlockShapeKind::Collision)
            && collision.is_empty()
        {
            return None;
        }
        if let Some(outline) = l.block_shape(h, st, pos, mod_api::BlockShapeKind::Outline) {
            if outline.is_empty() {
                return None;
            }
            let mut bounds = [f64::INFINITY, f64::INFINITY, f64::INFINITY, 0., 0., 0.];
            for bb in outline {
                for i in 0..3 {
                    bounds[i] = bounds[i].min(bb[i]);
                    bounds[i + 3] = bounds[i + 3].max(bb[i + 3]);
                }
            }
            if bounds != [0., 0., 0., 1., 1., 1.] {
                return None;
            }
        }
    }
    let mut s = h.block_state_string(st)?;
    if prop(&s, "facing").is_some() {
        let next = plotsrv::with_prop(&s, "facing", plotsrv::direction_name(face));
        if h.block_state_id(&next).is_some() {
            s = next;
        }
    }
    if prop(&s, "axis").is_some() {
        let next = plotsrv::with_prop(&s, "axis", axis_name(face));
        if h.block_state_id(&next).is_some() {
            s = next;
        }
    }
    Some(s)
}

fn cycle(h: &dyn Host, s: &str) -> Option<String> {
    let b = h.block_state_id(s)?.block();
    if special(h, b, TRAPDOORS) && prop(s, "open") == Some("true") {
        let next = plotsrv::with_prop(
            s,
            "half",
            if prop(s, "half") == Some("top") {
                "bottom"
            } else {
                "top"
            },
        );
        return h.block_state_id(&next).map(|_| next);
    }
    let definitions = h.block_states().definition(b)?;
    for prop_name in ["facing", "axis", "lit", "powering"] {
        let Some(v) = prop(s, prop_name) else {
            continue;
        };
        let p = definitions.iter().find(|p| p.name == prop_name)?;
        // Minecraft Direction enum / horizontal clockwise, then Axis enum order.
        let facing: &[&str] = if p.values.len() == 4 {
            &["north", "east", "south", "west"]
        } else {
            &["down", "up", "north", "south", "west", "east"]
        };
        let order: &[&str] = match prop_name {
            "facing" => facing,
            "axis" if p.values.len() == 2 => &["x", "z"],
            "axis" => &["x", "y", "z"],
            _ => &["false", "true"],
        };
        let current = order.iter().position(|&a| a == v)?;
        let next = plotsrv::with_prop(s, prop_name, order[(current + 1) % order.len()]);
        if h.block_state_id(&next).is_some() {
            return Some(next);
        }
    }
    None
}

fn edit_material(h: &mut dyn ServerHost, l: LevelRef, pos: [i32; 3], s: &str) -> Option<()> {
    let be = h.block_entity(l, pos)?;
    let mut patch = Compound::new();
    patch.insert(KEY.into(), Tag::String(s.into()));
    if !be.merge_data(h, patch).ok()? {
        return None;
    }
    h.block_entity_sync(pos);
    let _ = l.check_light(h, pos);
    Some(())
}

fn prepare_trapdoor(s: &str, panel: IVec3, view: IVec3, top: bool) -> String {
    let vertical = panel.y != 0;
    let s = plotsrv::with_prop(s, "open", if vertical { "false" } else { "true" });
    let s = plotsrv::with_prop(
        &s,
        "half",
        if panel.y < 0 || (!vertical && top) {
            "top"
        } else {
            "bottom"
        },
    );
    plotsrv::with_prop(
        &s,
        "facing",
        plotsrv::direction_name(if vertical { view } else { panel }),
    )
}
fn offhand_material(h: &mut dyn ServerHost, p: PlayerRef, l: LevelRef, pos: [i32; 3]) {
    let living = mod_api::LivingRef::new(p.entity());
    let Some((stack, look)) = living
        .hand_item(&*h, Hand::Off)
        .zip(p.entity().rotation(&*h))
    else {
        return;
    };
    if let Some(s) = accepted(
        &*h,
        l,
        pos,
        &stack,
        crate::packager::ordered_by_nearest(look[0], look[1])[0],
        l.block_state(&*h, pos)
            .and_then(|s| h.block_state_string(s))
            .is_some_and(|s| block_of(&s) == PANEL),
    ) {
        let _ = apply(h, p, l, pos, Hand::Off, &stack, s);
    }
}
// The clicked stack is a snapshot. Pay from the live selected/offhand place and preserve
// the exact components, or refuse the whole material change. No stale hand overwrite.
fn pay_skin(
    h: &mut dyn ServerHost,
    tx: &Transaction,
    hand: &ItemPlace,
    input: &ItemStack,
    creative: bool,
) -> Result<(), ()> {
    if hand.stack(h).as_ref() != Some(input) {
        return Err(());
    }
    (creative || hand.extract(h, tx, &ItemResource::of(input), 1) == 1)
        .then_some(())
        .ok_or(())
}
fn apply(
    h: &mut dyn ServerHost,
    p: PlayerRef,
    l: LevelRef,
    pos: [i32; 3],
    hand: Hand,
    input: &ItemStack,
    mut s: String,
) -> Option<()> {
    let be = h.block_entity(l, pos)?;
    if at(&*h, l, pos).is_some() || be.item_slot(&*h, 0).ok()?.is_some() {
        return None;
    }
    let wrapper = l.block_state(&*h, pos)?;
    // Same wrapper and material block in a neighbour: copy its exact variant, as in setMaterial.
    for d in Direction::ALL {
        let q = (IVec3::from_array(pos) + IVec3::from_array(d.normal())).to_array();
        if l.block_state(&*h, q) == Some(wrapper)
            && let Some(other) = at(&*h, l, q)
            && block_of(&other) == block_of(&s)
        {
            s = other;
            break;
        }
    }
    let mut one = input.clone();
    one.set_count(1).ok()?;
    let creative = p.is_creative(&*h)?;
    let place = ItemPlace::PlayerHand {
        player: p.uuid(),
        hand,
    };
    h.transaction(|h, tx| {
        if h.player(p.uuid()) != Some(p)
            || l.block_state(h, pos) != Some(wrapper)
            || h.block_entity(l, pos) != Some(be)
            || material(&be.data(h).ok_or(())?).is_some()
            || be.item_slot(h, 0).map_err(|_| ())?.is_some()
        {
            return Err(());
        }
        pay_skin(h, tx, &place, input, creative)?;
        if be.set_item_slot(h, tx, 0, Some(one)).map_err(|_| ())? != true {
            return Err(());
        }
        let mut patch = Compound::new();
        patch.insert(KEY.into(), Tag::String(s.as_str().into()));
        if be.merge_data(h, patch).map_err(|_| ())? != true {
            return Err(());
        }
        Ok(())
    })
    .ok()?;
    h.block_entity_sync(pos);
    let _ = l.check_light(h, pos);
    Some(())
}

fn sound(h: &mut dyn ServerHost, l: LevelRef, pos: [i32; 3], sound: &str, vol: f32, pitch: f32) {
    crate::sounds::play(h, l, sound, (IVec3::from_array(pos).as_dvec3() + 0.5).to_array(), mod_api::SoundSource::Blocks, vol, pitch);
}
fn material_sound(h: &dyn Host, s: &str) -> Option<String> {
    Some(
        h.block_states()
            .sound(h.block_state_id(s)?)?
            .place
            .to_string(),
    )
}

fn assisted(
    h: &dyn Host,
    l: LevelRef,
    p: PlayerRef,
    pos: [i32; 3],
    s: &str,
    point: [f64; 3],
) -> Option<([i32; 3], BlockState, IVec3)> {
    let rule = assist(s)?;
    let center = IVec3::from_array(pos).as_dvec3() + 0.5;
    let point = DVec3::from_array(point);
    let mut dirs: Vec<IVec3> = Direction::ALL
        .into_iter()
        .map(|d| IVec3::from_array(d.normal()))
        .filter(|&d| match rule {
            Assist::Around(axis) => axis_of(d) != axis.index(),
            Assist::Along(axis) => axis_of(d) == axis.index(),
        })
        .collect();
    dirs.sort_by(|a, b| {
        let dist = |d: IVec3| (center + d.as_dvec3() * 0.5).distance_squared(point);
        dist(*a).total_cmp(&dist(*b))
    });
    let range = match rule {
        Assist::Around(_) => 1,
        Assist::Along(_) => crate::extendo::placement_assist_range(h, p),
    };
    for d in dirs {
        for n in 1..=range {
            let q = (IVec3::from_array(pos) + d * n).to_array();
            if !l.is_loaded(h, q) || l.in_world_bounds(h, q) != Some(true) {
                break;
            }
            let Some(st) = l.block_state(h, q) else {
                break;
            };
            if h.block_states().replaceable(st) == Some(true) {
                let wet = l
                    .fluid_state(h, q)
                    .is_some_and(|f| f.is_source() && f.fluid.id(h).as_str() == "minecraft:water");
                let state = h.block_state_id(&plotsrv::with_prop(
                    s,
                    "waterlogged",
                    if wet { "true" } else { "false" },
                ))?;
                return Some((q, state, d));
            }
            let Some(other) = h.block_state_string(st) else {
                break;
            };
            if block_of(&other) != block_of(s) || assist(&other) != Some(rule)
            {
                break;
            }
        }
    }
    None
}

/// Клик тем же блоком забирается, даже когда ставить некуда.
fn greedy(s: &str) -> bool {
    matches!(assist(s), Some(Assist::Around(_)))
}

enum Click {
    Apply(String),
    Cycle(String),
    Extend,
    Place([i32; 3], BlockState, IVec3),
}
fn click(
    h: &dyn Host,
    p: PlayerRef,
    l: LevelRef,
    s: &str,
    e: &mod_api::BlockClick<'_>,
) -> Option<Click> {
    if !is_copycat(s) || p.entity().is_shift_key_down(h)? {
        return None;
    }
    let stack = e.stack?;
    if stack.item().id(h).as_str() == block_of(s) && p.may_build(h) == Some(true) {
        if let Some((q, b, d)) = assisted(h, l, p, e.pos, s, e.hit.point) {
            return Some(Click::Place(q, b, d));
        }
        return greedy(s).then_some(Click::Extend);
    }
    let panel = block_of(s) == PANEL;
    let mut mat = accepted(h, l, e.pos, stack, IVec3::from_array(e.hit.face), panel)?;
    if panel
        && h.block_state_id(&mat)
            .is_some_and(|id| special(h, id.block(), TRAPDOORS))
    {
        let d = prop(s, "facing").and_then(plotsrv::direction_named)?;
        let yaw = p.entity().rotation(h)?[0];
        let horizontal = [IVec3::Z, IVec3::NEG_X, IVec3::NEG_Z, IVec3::X]
            [((yaw / 90. + 0.5).floor() as i32).rem_euclid(4) as usize];
        mat = prepare_trapdoor(
            &mat,
            d,
            horizontal,
            e.hit.point[1] - f64::from(e.pos[1]) > 0.5,
        );
    }

    match at(h, l, e.pos) {
        None => Some(Click::Apply(mat)),
        Some(current) if block_of(&current) == block_of(&mat) => {
            cycle(h, &current).map(Click::Cycle)
        }
        _ => None,
    }
}
pub(crate) fn takes(
    h: &dyn Host,
    p: PlayerRef,
    l: LevelRef,
    s: &str,
    e: &mod_api::BlockClick<'_>,
) -> bool {
    click(h, p, l, s, e).is_some()
}
// BlockItem's obstruction guard: test the real collision shape, not the whole cell.
fn obstructed(h: &dyn Host, l: LevelRef, q: [i32; 3], st: BlockState) -> Option<bool> {
    Some(l.block_shape(h, st, q, mod_api::BlockShapeKind::Collision)?.into_iter().any(|bb| {
        let at: [f64; 6] = std::array::from_fn(|i| bb[i] + f64::from(q[i % 3]));
        l.entities_in(h, [at[0], at[1], at[2]], [at[3], at[4], at[5]]).is_some_and(|list| {
            list.into_iter().any(|ent| {
                ent.kind(h).is_some_and(|k| !matches!(k.id(h).as_str(), "minecraft:item" | "minecraft:experience_orb"))
            })
        })
    }))
}

/// Поставить блок рукой игрока: звук, событие, счётчик, материал из второй руки и трата предмета.
fn put(h: &mut dyn ServerHost, p: PlayerRef, l: LevelRef, q: [i32; 3], st: BlockState, hand: Hand, stack: &ItemStack) -> Option<()> {
    p.place_block(h, l, q, st, true).ok()?;
    let placed = l.block_state(&*h, q).filter(|s| s.block() == st.block())?;
    // Catnip PlacementOffset announces the unskinned block, then calls setPlacedBy
    // (our offhand skin). place_block itself omits the native use statistic.
    let place_sound = material_state(&*h, l, q).and_then(|m| h.block_states().sound(m));
    if let Some(x) = place_sound {
        sound(h, l, q, &x.place, (x.volume + 1.) / 2., x.pitch * 0.8);
    }
    let _ = l.game_event(
        h,
        "minecraft:block_place",
        (IVec3::from_array(q).as_dvec3() + 0.5).to_array(),
        mod_api::GameEventContext { source_entity: Some(p.entity()), affected_state: Some(placed) },
    );
    let item = stack.item().id(&*h);
    let _ = p.award_stat(h, mod_api::StatType::Used, &item, 1);
    offhand_material(h, p, l, q);
    if !p.is_creative(&*h).unwrap_or(false) {
        let hand = ItemPlace::PlayerHand { player: p.uuid(), hand };
        // After setPlacedBy, debit the current matching item, not the old stack.
        let _ = h.transaction::<_, ()>(|h, tx| (hand.extract(h, tx, &ItemResource::of(stack), 1) == 1).then_some(()).ok_or(()));
    }
    Some(())
}

/// `canBeReplaced` своим же предметом: клетка, куда он добавится, и её новое состояние.
fn grown(h: &dyn Host, l: LevelRef, e: &mod_api::UseOnEvent<'_>) -> Option<([i32; 3], BlockState)> {
    let own = h.item_block(e.stack.item())?;
    let face = Direction::ALL.into_iter().find(|d| d.normal() == e.face)?;
    let state = |q| {
        let st = l.block_state(h, q)?;
        Some((st, h.block_state_string(st)?))
    };
    let add = |q: [i32; 3], s: &str| {
        let rule = of(s)?.grow.as_ref()?;
        rule(&State::new(s), face, std::array::from_fn(|i| e.hit.point[i] - f64::from(q[i])))
    };
    let (clicked, s) = state(e.pos)?;
    if clicked.block() == own
        && let Some(next) = add(e.pos, &s)
    {
        return Some((e.pos, h.block_state_id(&next)?));
    }
    if h.block_states().replaceable(clicked) == Some(true) {
        return None;
    }
    let q = std::array::from_fn(|i| e.pos[i] + e.face[i]);
    let (there, s) = state(q)?;
    let next = (there.block() == own).then(|| add(q, &s))??;
    Some((q, h.block_state_id(&next)?))
}

fn block_face(dir: IVec3) -> mod_api::BlockFace {
    use mod_api::BlockFace::*;
    match dir.to_array() {
        [0, 1, 0] => Up,
        [0, -1, 0] => Down,
        [0, 0, -1] => North,
        [0, 0, 1] => South,
        [-1, 0, 0] => West,
        _ => East,
    }
}
// One journal entry for the stored stack, visual state and (survival) refund. give_stack
// uses the native inventory path; overflow drops are published only on root commit.
fn clear(
    h: &mut dyn ServerHost,
    l: LevelRef,
    pos: [i32; 3],
    expected: &str,
    refund: Option<PlayerRef>,
) -> Option<()> {
    let be = h.block_entity(l, pos)?;
    h.transaction(|h, tx| {
        if h.block_entity(l, pos) != Some(be)
            || material(&be.data(h).ok_or(())?).as_deref() != Some(expected)
        {
            return Err(());
        }
        let old = be.item_slot(h, 0).map_err(|_| ())?;
        if old.is_some() && !be.set_item_slot(h, tx, 0, None).map_err(|_| ())? {
            return Err(());
        }
        let mut patch = Compound::new();
        patch.insert(KEY.into(), Tag::String("".into()));
        if !be.merge_data(h, patch).map_err(|_| ())? {
            return Err(());
        }
        if let (Some(p), Some(stack)) = (refund, old) {
            p.give_stack(h, stack).map_err(|_| ())?;
        }
        Ok(())
    })
    .ok()?;
    h.block_entity_sync(pos);
    let _ = l.check_light(h, pos);
    Some(())
}

pub(crate) fn wrench(
    h: &mut dyn ServerHost,
    p: PlayerRef,
    l: LevelRef,
    pos: [i32; 3],
    s: &str,
    shift: bool,
    face: IVec3,
    hit: [f64; 3],
) -> Option<InteractionResult> {
    if !is_copycat(s) || p.may_build(&*h) != Some(true) {
        return None;
    }
    if shift
        && let Some(rule) = of(s).and_then(|c| c.shed.as_ref())
        && let Some(rest) = rule(&State::new(s), direction(face), std::array::from_fn(|i| hit[i] - f64::from(pos[i])))
    {
        let rest = h.block_state_id(&rest)?;
        if !p.is_creative(&*h)?
            && let Some(one) = h.block_item(rest.block()).and_then(|item| ItemStack::new(item, 1))
        {
            let _ = p.give_stack(h, one);
        }
        l.set_block(h, pos, rest, mod_api::BlockUpdateFlags::CLIENTS | mod_api::BlockUpdateFlags::NEIGHBORS).ok()?;
        removed(h, l, pos);
        return Some(InteractionResult::SuccessServer);
    }
    let mut done = false;
    if let Some(skin) = at(&*h, l, pos) {
        let refund = (!p.is_creative(&*h)?).then_some(p);
        if clear(h, l, pos, &skin, refund).is_none() {
            return Some(InteractionResult::Fail);
        }
        done = true;
    }
    if shift {
        // The engine still checks spawn protection, adventure restrictions and break vetoes.
        // Scoped harvest bypass lets the wrench collect the unskinned copycat.
        WRENCH_BREAK.with(|flag| {
            let old = flag.replace(true);
            let broken = p.destroy_block(h, pos, true);
            flag.set(old);
            if broken {
                removed(h, l, pos);
            }
            done |= broken;
        });
    }
    done.then_some(InteractionResult::SuccessServer)
}

/// `IWrenchable.playRemoveSound`.
fn removed(h: &mut dyn ServerHost, l: LevelRef, pos: [i32; 3]) {
    use mod_api::RandomSource;
    let pitch = l
        .random(&*h)
        .map(|mut r| {
            let v = r.next_float();
            l.set_random(h, r);
            v * 0.5 + 0.5
        })
        .unwrap_or(0.75);
    sound(h, l, pos, "create:wrench_remove", 1., pitch);
}

thread_local! {static WRENCH_BREAK: Cell<bool>=const{Cell::new(false)};}
thread_local! {static HARVEST: Cell<Option<(LevelRef,[i32;3],mod_api::BlockKey,BlockState)>>=const{Cell::new(None)};}
/// Чьими крошками сыплется копикет с данными `data`: материала, а пустой — обшивки
/// (`CopycatModel.getParticleIcon`): у его собственной модели нет ни граней, ни `particle`.
/// `None` — блок не копикет.
pub(crate) fn crumbs(state: &str, data: Option<&Compound>) -> Option<String> {
    is_copycat(state).then(|| data.and_then(material).unwrap_or_else(|| BASE.to_owned()))
}
pub(crate) fn material_state(h: &dyn Host, l: LevelRef, pos: [i32; 3]) -> Option<BlockState> {
    h.block_state_id(&at(h, l, pos).unwrap_or_else(|| BASE.to_owned()))
}
fn level_of_event(h: &dyn Host, dim: mod_api::LevelDimension) -> Option<LevelRef> {
    h.level(dim.key().id())
}

#[mod_api::horizon_part]
impl BlockPart for Copycat {
    fn state_for_placement(
        &self,
        l: &dyn LevelHost,
        e: &mut mod_api::StateForPlacementEvent<'_>,
    ) -> Option<Option<BlockState>> {
        let s = l.state_string(e.state)?;
        // Свои блоки аддон ставит сам.
        if of(&s).is_some() {
            return None;
        }
        let c = e.context;
        let d = if block_of(&s) == PANEL {
            -crate::packager::ordered_by_nearest(c.yaw, c.pitch)[0]
        } else {
            [IVec3::Z, IVec3::NEG_X, IVec3::NEG_Z, IVec3::X]
                [((c.yaw / 90. + 0.5).floor() as i32).rem_euclid(4) as usize]
        };
        let mut st = l.state_with_property(e.state, "facing", plotsrv::direction_name(d))?;
        if block_of(&s) == STEP {
            let top = c.face == Direction::Down
                || (c.face != Direction::Up && c.hit[1] - f64::from(c.pos.y) > 0.5);
            st = l.state_with_property(st, "half", if top { "top" } else { "bottom" })?;
        }
        let pos = [c.pos.x, c.pos.y, c.pos.z];
        let wet = l
            .fluid_state(pos)
            .is_some_and(|f| f.is_source() && WATER.get() == Some(&f.fluid));
        Some(l.state_with_property(st, "waterlogged", if wet { "true" } else { "false" }))
    }
    fn use_item_on(
        &self,
        h: &mut dyn ServerHost,
        e: &mut mod_api::UseItemOnEvent<'_>,
    ) -> Option<InteractionResult> {
        let p = h.player(e.click.player)?;
        let l = p.entity().level(&*h)?;
        let pos = e.click.pos;
        let s = h.block_state_string(e.state)?;
        let stack = e.click.stack?;
        match click(&*h, p, l, &s, e.click)? {
            Click::Apply(s) => {
                apply(h, p, l, pos, e.click.hand, stack, s.clone())?;
                if let Some(place) = material_sound(&*h, &s) {
                    sound(h, l, pos, &place, 1., 0.75);
                }
            }
            Click::Cycle(s) => {
                edit_material(h, l, pos, &s)?;
                sound(
                    h,
                    l,
                    pos,
                    "minecraft:entity.item_frame.add_item",
                    0.75,
                    0.95,
                );
            }
            Click::Extend => {}
            Click::Place(q, st, d) => {
                if p.may_use_item_at(&*h, q, block_face(d), stack) != Some(true) {
                    return greedy(&s).then_some(InteractionResult::SuccessServer);
                }
                if obstructed(&*h, l, q, st)? {
                    return greedy(&s).then_some(InteractionResult::SuccessServer);
                }
                put(h, p, l, q, st, e.click.hand, stack)?;
            }
        }
        Some(InteractionResult::SuccessServer)
    }
    fn on_destroyed_by_player(
        &self,
        h: &mut dyn ServerHost,
        e: &mut mod_api::OnDestroyedByPlayerEvent<'_>,
    ) -> Option<bool> {
        HARVEST.with(|slot| slot.set(None));
        let p = h.player(e.player)?;
        let l = p.entity().level(&*h)?;
        if p.is_creative(&*h)? {
            if let Some(skin) = at(&*h, l, e.pos)
                && clear(h, l, e.pos, &skin, None).is_none()
            {
                return Some(false);
            }
        } else if let Some(m) = material_state(&*h, l, e.pos) {
            HARVEST.with(|slot| slot.set(Some((l, e.pos, e.state.block(), m))));
        }
        None
    }
    fn can_harvest_block(&self, host: HostSide, e: &mut mod_api::CanHarvestBlockEvent) {
        let h: &dyn Host = match &host {
            HostSide::Server(h) => &**h,
            HostSide::Client(h) => &**h,
        };
        let Some(ent) = h.entity(e.player) else {
            return;
        };
        let Some(l) = ent.level(h) else { return };
        let live = l
            .block_state(h, e.pos)
            .is_some_and(|st| st.block() == e.state.block());
        let m = if live {
            material_state(h, l, e.pos)
        } else {
            HARVEST.with(|slot| {
                slot.take()
                    .filter(|(level, pos, key, _)| {
                        (*level, *pos, *key) == (l, e.pos, e.state.block())
                    })
                    .map(|(_, _, _, m)| m)
            })
        };
        if WRENCH_BREAK.with(Cell::get) {
            e.can_harvest = true;
            return;
        }
        let Some(m) = m else { return };
        let bs = h.block_states();
        let tool = mod_api::LivingRef::new(ent).hand_item(h, Hand::Main);
        e.can_harvest = bs.requires_correct_tool(m) == Some(false)
            || tool
                .as_ref()
                .is_some_and(|st| bs.is_correct_tool_for_drops(m, st) == Some(true));
    }
    fn light_emission(&self, h: &dyn Host, e: &mut mod_api::LightEmissionEvent) -> Option<u8> {
        let pos = [e.pos.x, e.pos.y, e.pos.z];
        h.block_states()
            .light_emission(material_state(h, level_of_event(h, e.dimension)?, pos)?)
    }
    fn clone_item_stack(
        &self,
        h: &dyn Host,
        e: &mut mod_api::CloneItemStackEvent<'_>,
    ) -> Option<ItemStack> {
        // Horizon's clone hook does not expose the player's Shift state.
        let s = at(
            h,
            level_of_event(h, e.dimension)?,
            [e.pos.x, e.pos.y, e.pos.z],
        )?;
        ItemStack::new(h.block_item(h.block_state_id(&s)?.block())?, 1)
    }
}
#[mod_api::horizon_part]
impl ItemPart for Copycat {
    /// Второй предмет в ту же клетку: у Horizon нет своего `canBeReplaced` для блоков модов.
    fn use_on(&self, host: HostSide, e: &mut mod_api::UseOnEvent<'_>) -> Option<InteractionResult> {
        let h = match host {
            HostSide::Client(h) => {
                let l = h.local_player()?.entity().level(&*h)?;
                return grown(&*h, l, e).map(|_| InteractionResult::Success);
            }
            HostSide::Server(h) => h,
        };
        let p = h.player(e.player)?;
        let l = p.entity().level(&*h)?;
        let (q, st) = grown(&*h, l, e)?;
        let face = block_face(IVec3::from_array(e.face));
        if p.may_use_item_at(&*h, q, face, e.stack) != Some(true) || obstructed(&*h, l, q, st)? {
            return Some(InteractionResult::Fail);
        }
        put(h, p, l, q, st, e.hand, e.stack)?;
        Some(InteractionResult::SuccessServer)
    }
    fn on_block_placed_by(
        &self,
        h: &mut dyn ServerHost,
        e: &mut mod_api::OnBlockPlacedByEvent<'_>,
    ) {
        if let Some(p) = e.placer
            && let Some(l) = p.entity().level(&*h)
        {
            offhand_material(h, p, l, e.pos);
        }
    }
}

// PlayerBreakSpeed runs with the real vanilla status/environment modifiers already
// multiplied in. Exchange just the tool contribution, then substitute hardness;
// the ordinary harvest divisor is chosen by can_harvest_block above.
pub(crate) fn break_speed(host: HostSide, e: &mut mod_api::PlayerBreakSpeedEvent) {
    let h: &dyn Host = match &host {
        HostSide::Server(h) => &**h,
        HostSide::Client(h) => &**h,
    };
    let Some(ent) = h.entity(e.player) else {
        return;
    };
    let Some(l) = ent.level(h) else { return };
    let Some(w) = l.block_state(h, e.pos) else {
        return;
    };
    let Some(ws) = h.block_state_string(w) else {
        return;
    };
    if !is_copycat(&ws) {
        return;
    }
    let Some(m) = material_state(h, l, e.pos) else {
        return;
    };
    let bs = h.block_states();
    let (Some(mh), Some(wh)) = (bs.destroy_speed(m), bs.destroy_speed(w)) else {
        return;
    };
    if mh <= 0. {
        if mh == 0. {
            e.new_speed = 1.0e9;
        } else {
            e.new_speed = 0.;
        }
        return;
    }
    let living = mod_api::LivingRef::new(ent);
    let base = |st| {
        let speed = living
            .hand_item(h, Hand::Main)
            .map_or(1., |s| tool_speed(h, &s, st));
        if speed > 1. {
            speed
                + living
                    .attribute_value(h, "minecraft:mining_efficiency")
                    .unwrap_or(0.) as f32
        } else {
            speed
        }
    };
    let wrapper = base(w);
    if wrapper > 0. {
        e.new_speed *= base(m) * wh / (wrapper * mh);
    }
}
fn tool_speed(h: &dyn Host, tool: &ItemStack, state: BlockState) -> f32 {
    let get = |c: &Compound, key: &str| c.get(&key.into()).cloned();
    // An explicit component removal suppresses the default on the item.
    let patch = tool.components().map(|x| x.as_nbt());
    if patch.is_some_and(|p| p.contains_key(&"!minecraft:tool".into())) {
        return 1.;
    }
    let value = patch
        .and_then(|p| get(p, "minecraft:tool"))
        .or_else(|| h.item_default_component(tool.item(), "minecraft:tool"));
    let Some(Tag::Compound(data)) = value else {
        return 1.;
    };
    let number = |t: Tag| match t {
        Tag::Float(v) => Some(f32::from_bits(v)),
        Tag::Double(v) => Some(f64::from_bits(v) as f32),
        Tag::Int(v) => Some(v as f32),
        _ => None,
    };
    let name = h.block_state_string(state).unwrap_or_default();
    let matches = |t: &Tag| match t {
        Tag::String(s) => {
            let id = s.to_string_lossy();
            if let Some(tag) = id.strip_prefix('#') {
                h.block_in_tag(state.block(), tag) == Some(true)
            } else {
                id == block_of(&name)
            }
        }
        _ => false,
    };
    if let Some(Tag::List(rules)) = get(&data, "rules") {
        for rule in rules {
            let Tag::Compound(rule) = rule else { continue };
            let Some(speed) = get(&rule, "speed").and_then(number) else {
                continue;
            };
            let applies = match get(&rule, "blocks") {
                Some(Tag::List(v)) => v.iter().any(matches),
                Some(x) => matches(&x),
                None => false,
            };
            if applies {
                return speed;
            }
        }
    }
    get(&data, "default_mining_speed")
        .and_then(number)
        .unwrap_or(1.)
}

fn direction(v: IVec3) -> Direction {
    Direction::ALL
        .into_iter()
        .find(|d| d.normal() == v.to_array())
        .unwrap_or(Direction::Up)
}
fn pieces(panel: bool, facing: Direction, upper: bool, mut visit: impl FnMut(Piece)) {
    let n = IVec3::from_array(facing.normal());
    let a = axis_of(n);
    let pos = n[a] > 0;
    let opp = direction(-n);
    if panel {
        for front in [true, false] {
            let (lo, hi) = match (front, pos) {
                (true, true) => (0., 1. / 16.),
                (true, false) => (15. / 16., 1.),
                (false, true) => (14. / 16., 1.),
                (false, false) => (0., 2. / 16.),
            };
            let mut p = Piece {
                lo: [0.; 3],
                hi: [1.; 3],
                offset: [0.; 3],
                omit: bit(if front { facing } else { opp }),
            };
            p.lo[a] = lo;
            p.hi[a] = hi;
            if !front {
                p.offset[a] = if pos { -13. / 16. } else { 13. / 16. };
            }
            visit(p);
        }
    } else {
        for top in [true, false] {
            for front in [true, false] {
                let (lo, hi) = if pos == front { (0., 0.25) } else { (0.75, 1.) };
                let mut p = Piece {
                    lo: [0.; 3],
                    hi: [1.; 3],
                    offset: [0.; 3],
                    omit: bit(if front { facing } else { opp }) | bit(if top { Direction::Down } else { Direction::Up }),
                };
                p.lo[a] = lo;
                p.hi[a] = hi;
                if front {
                    p.offset[a] = if pos { 0.5 } else { -0.5 };
                }
                p.lo[1] = if top { 0.75 } else { 0. };
                p.hi[1] = if top { 1. } else { 0.25 };
                if top != upper {
                    p.offset[1] = if upper { 0.5 } else { -0.5 };
                }
                visit(p);
            }
        }
    }
}
fn cropped(piece: Piece, d: Direction, face: &FaceSprite) -> Option<([[f32; 3]; 4], [f32; 4])> {
    if piece.omit & bit(d) != 0 || face.translucent {
        return None;
    }
    let normal = IVec3::from_array(d.normal());
    let axis = axis_of(normal);
    let (a, b) = match axis {
        0 => (2, 1),
        1 => (0, 2),
        _ => (0, 1),
    };
    let mut lo = piece.lo;
    let mut hi = piece.hi;
    lo[a] = lo[a].max(face.rect[0]);
    lo[b] = lo[b].max(face.rect[1]);
    hi[a] = hi[a].min(face.rect[2]);
    hi[b] = hi[b].min(face.rect[3]);
    if hi[a] - lo[a] < 1e-5 || hi[b] - lo[b] < 1e-5 {
        return None;
    }
    let face_at = if normal[axis] > 0 {
        1. - face.inset
    } else {
        face.inset
    };
    let clip = face_at.clamp(lo[axis], hi[axis]);
    lo[axis] = clip;
    hi[axis] = clip;
    let (corners, uv) = face.quad_on(d, lo, hi)?;
    Some((
        corners.map(|c| std::array::from_fn(|i| c[i] + piece.offset[i])),
        uv,
    ))
}
// CopycatBarsModel has an uncullable thin front/back sheet and edge strips.
// The SDK exposes geometric normals but not each baked face's cull bucket.
// The authored edge at each cell boundary has two opposite-facing quads
// (their planes are 0 or 0.05 texels inward) in the *same* bucket.
fn bars_cull_bucket(
    panel: Direction,
    face: Direction,
    corners: &[[f32; 3]; 4],
) -> Option<Direction> {
    let axis = axis_of(IVec3::from_array(face.normal()));
    if panel.normal()[axis] != 0 {
        return None;
    }
    let plane = corners[0][axis]; // face is axis-aligned, verified by block_sprites
    let sign = if plane < 0.004 {
        -1
    } else if plane > 1.0 - 0.004 {
        1
    } else {
        return None;
    };
    Some(direction(IVec3::from_array(std::array::from_fn(|j| {
        if j == axis { sign } else { 0 }
    }))))
}

// Source gets the material's first UP quad only for a non-null cull side
// when the panel is horizontal OR the culling side is vertical.
fn bars_use_cap(panel: Direction, bucket: Option<Direction>) -> bool {
    bucket.is_some_and(|d| panel.normal()[1] != 0 || d.normal()[1] != 0)
}

fn draw_bars(
    h: &dyn ClientHost,
    draw: &mut dyn BlockEntityDrawContext,
    l: LevelRef,
    pos: [i32; 3],
    wrapper: &str,
    facing: Direction,
    material: &mod_api::BlockSprites,
) {
    let Some(state) = h.block_state_id(&format!(
        "{BAR_MODEL}[facing={}]",
        prop(wrapper, "facing").unwrap_or("up")
    )) else {
        return;
    };
    let Some(Some(mesh)) = h.block_sprites(&[state]).into_iter().next() else {
        return;
    };
    // CopycatBarsModel's original UVs, replacing only the sprite. Side and end sprites may differ.
    let particle = material
        .sides
        .iter()
        .flatten()
        .find(|q| Some(q.sprite) == material.particle);
    let up = material.sides[1].first().or(particle);
    let adjoining = Direction::ALL.map(|d| {
        let p = (IVec3::from_array(pos) + IVec3::from_array(d.normal())).to_array();
        l.block_state(h, p)
            .and_then(|b| h.block_state_string(b))
            .is_some_and(|s| {
                block_of(&s) == PANEL
                    && prop(&s, "facing") == prop(wrapper, "facing")
                    && at(h, l, p)
                        .and_then(|s| h.block_state_id(&s))
                        .is_some_and(|m| special(h, m.block(), BARS))
            })
    });
    for (i, d) in Direction::ALL.into_iter().enumerate() {
        for q in &mesh.sides[i] {
            let full = Piece {
                lo: [0.; 3],
                hi: [1.; 3],
                offset: [0.; 3],
                omit: 0,
            };
            if let Some((corners, uv)) = cropped(full, d, q) {
                let bucket = bars_cull_bucket(facing, d, &corners);
                if let Some(j) = bucket.and_then(|b| Direction::ALL.iter().position(|&d| d == b))
                    && adjoining[j]
                {
                    continue;
                }
                let target = if bars_use_cap(facing, bucket) {
                    up
                } else {
                    particle
                };
                let texture = target.map_or(q.texture.as_str(), |v| v.texture.as_str());
                let _ = draw.quad(texture, corners, uv, 0xffffff);
            }
        }
    }
}
fn draw_material(
    h: &dyn ClientHost,
    draw: &mut dyn BlockEntityDrawContext,
    l: LevelRef,
    pos: [i32; 3],
    wrapper: &str,
    mat: BlockState,
) {
    let panel = block_of(wrapper) == PANEL;
    if panel && special(h, mat.block(), TRAPDOORS) {
        // Create returns the selected trapdoor state directly, not the cropped cube.
        if let Some(s) = h.block_state_string(mat)
            && let Some(body) = s.split_once('[').and_then(|(_, b)| b.strip_suffix(']'))
        {
            let props: Vec<_> = body.split(',').filter_map(|p| p.split_once('=')).collect();
            draw.still();
            crate::client::draw_block(draw, mat.block(), &props);
        }
        return;
    }
    let Some(Some(sprites)) = h.block_sprites(&[mat]).into_iter().next() else {
        return;
    };
    // У блоков аддона `facing` может не быть, а куски они называют сами.
    let facing = prop(wrapper, "facing").and_then(plotsrv::direction_named).map(direction).unwrap_or(Direction::Up);
    let upper = prop(wrapper, "half") == Some("top");
    draw.still();
    if panel && special(h, mat.block(), BARS) {
        draw_bars(h, draw, l, pos, wrapper, facing, &sprites);
        return;
    }
    let solid_neighbours = Direction::ALL.map(|d| {
        let q = (IVec3::from_array(pos) + IVec3::from_array(d.normal())).to_array();
        let st = match crate::ponder::show::seen(q) {
            Some(s) => h.block_state_id(&s),
            None => l.block_state(h, q),
        };
        st.is_some_and(|st| h.block_states().is_solid_render(st) == Some(true))
    });
    let copycat = of(wrapper);
    let state = State::new(wrapper);
    let allows_cull = Direction::ALL.map(|d| match copycat {
        Some(copycat) => (copycat.covered)(&state, d),
        None if panel => d == direction(-IVec3::from_array(facing.normal())),
        None => d == facing || (d.normal()[1] != 0 && (d == Direction::Up) == upper),
    });
    let mut emit = |piece: Piece| {
        for (i, d) in Direction::ALL.into_iter().enumerate() {
            let normal = IVec3::from_array(d.normal());
            let axis = axis_of(normal);
            for face in &sprites.sides[i] {
                if let Some((c, uv)) = cropped(piece, d, face) {
                    if allows_cull[i]
                        && solid_neighbours[i]
                        && c[0][axis] == if normal[axis] > 0 { 1. } else { 0. }
                    {
                        continue;
                    }
                    let tint = h
                        .block_tint_color(mat, face.tint_index, pos)
                        .unwrap_or(0xffffff);
                    let _ = draw.quad(&face.texture, c, uv, tint);
                }
            }
        }
    };
    match copycat {
        Some(copycat) => (copycat.pieces)(&state, &mut emit),
        None => pieces(panel, facing, upper, emit),
    }
}
#[mod_api::horizon_part]
impl BlockEntityPart for Copycat {
    fn block_entity_update_tag(
        &self,
        e: &mut mod_api::BlockEntityUpdateTagEvent<'_>,
    ) -> Option<Compound> {
        let mut out = Compound::new();
        out.insert(
            KEY.into(),
            Tag::String(material(&e.entity.nbt).unwrap_or_default().as_str().into()),
        );
        Some(out)
    }
    fn block_entity_submit(&self, h: &dyn ClientHost, e: &mut mod_api::BlockEntitySubmitEvent<'_>) {
        let (Some(l), Some(wrapper)) = (
            h.local_player().and_then(|p| p.entity().level(h)),
            h.block_state_string(e.state),
        ) else {
            return;
        };
        let mat = material(&e.entity.nbt)
            .and_then(|s| h.block_state_id(&s))
            .filter(|st| allowed(h, st.block(), block_of(&wrapper) == PANEL))
            .or_else(|| h.block_state_id(BASE));
        if let Some(mat) = mat {
            draw_material(h, e.draw, l, e.pos, &wrapper, mat);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn skin_debits_the_actual_main_or_offhand_and_rolls_back_with_its_parent() {
        use mod_api::testing::FakeHost;
        let mut h = FakeHost::new();
        let uuid = 57;
        h.join(uuid, 8);
        h.registries
            .resolve_items([mod_api::Identifier::parse("minecraft:stone").unwrap()])
            .unwrap();
        let stack = crate::sawing::stack_of(&h, "minecraft:stone", 3).unwrap();
        let mut stale = stack.clone();
        stale.set_count(2).unwrap();
        for (hand, slot) in [(Hand::Main, 0), (Hand::Off, -106)] {
            let place = ItemPlace::PlayerHand { player: uuid, hand };
            h.players
                .get_mut(uuid)
                .unwrap()
                .slots
                .insert(slot, stack.clone());
            assert!(
                h.transaction(|h, tx| pay_skin(h, tx, &place, &stale, false))
                    .is_err()
            );
            assert_eq!(place.stack(&mut h).as_ref(), Some(&stack));
            h.transaction(|h, tx| pay_skin(h, tx, &place, &stack, true))
                .unwrap();
            assert_eq!(place.stack(&mut h).as_ref(), Some(&stack));
            let refused: Result<(), ()> = h.transaction(|h, _| {
                h.transaction(|h, tx| pay_skin(h, tx, &place, &stack, false))?;
                assert_eq!(place.stack(h).as_ref(), Some(&stale));
                Err(()) // e.g. a sibling attached store refuses its write
            });
            assert!(refused.is_err());
            assert_eq!(place.stack(&mut h).as_ref(), Some(&stack));
            h.transaction(|h, tx| pay_skin(h, tx, &place, &stack, false))
                .unwrap();
            assert_eq!(place.stack(&mut h).as_ref(), Some(&stale));
        }
    }

    /// Пустой копикет ломался без частиц: своего спрайта у его пустой модели нет.
    #[test]
    fn a_copycat_sheds_the_crumbs_of_what_it_wears() {
        crate::api::copycats::declare("t:crumbly");
        let mut worn = Compound::new();
        worn.insert(KEY.into(), Tag::String("minecraft:oak_log[axis=x]".into()));
        let mut bare = Compound::new();
        bare.insert(KEY.into(), Tag::String("".into()));
        for copycat in ["create:copycat_panel[facing=up]", "create:copycat_step", "t:crumbly[full=true]"] {
            assert_eq!(crumbs(copycat, Some(&worn)).as_deref(), Some("minecraft:oak_log[axis=x]"));
            assert_eq!(crumbs(copycat, Some(&bare)).as_deref(), Some(BASE));
            assert_eq!(crumbs(copycat, None).as_deref(), Some(BASE));
        }
        assert_eq!(crumbs("minecraft:stone", Some(&worn)), None);
    }

    #[test]
    fn bars_share_outer_and_inward_edge_bucket_but_keep_uncullable_sheet() {
        // Original authored edge strip thickness is 0.05/16, and opposing faces
        // across the strip cull against the same neighbour, not opposite ones.
        let margin = 0.05 / 16.;
        for panel in Direction::ALL {
            for outer in Direction::ALL {
                let n = IVec3::from_array(outer.normal());
                let axis = axis_of(n);
                let inner = direction(-n);
                let flat = panel.normal()[axis] != 0;
                let outside = if n[axis] < 0 { 0. } else { 1. };
                let inside = outside - (n[axis] as f32) * margin;
                let at = |pos| [std::array::from_fn(|i| if i == axis { pos } else { 0.5 }); 4];
                let expected = (!flat).then_some(outer);
                assert_eq!(bars_cull_bucket(panel, outer, &at(outside)), expected);
                assert_eq!(bars_cull_bucket(panel, inner, &at(inside)), expected);
                assert_eq!(
                    bars_use_cap(panel, expected),
                    !flat && (panel.normal()[1] != 0 || n.y != 0)
                );
                assert!(!bars_use_cap(panel, None));
            }
        }
    }

    fn sprite() -> FaceSprite {
        FaceSprite {
            sprite: mod_api::SpriteRef {
                array: 0,
                layer: 0,
                animated: false,
                cutout: false,
            },
            texture: "block/stone".into(),
            rect: [0., 0., 1., 1.],
            inset: 0.,
            uv: [0., 0., 1., 0., 0., 1.],
            tint: None,
            tint_index: -1,
            translucent: false,
        }
    }
    #[test]
    fn trapdoor_preserves_every_panel_facing_and_hit_half() {
        let s = "minecraft:oak_trapdoor[open=false,half=bottom,facing=north]";
        for d in [
            IVec3::X,
            IVec3::NEG_X,
            IVec3::Z,
            IVec3::NEG_Z,
            IVec3::Y,
            IVec3::NEG_Y,
        ] {
            for top in [true, false] {
                let v = prepare_trapdoor(s, d, IVec3::Z, top);
                assert_eq!(
                    prop(&v, "open"),
                    Some(if d.y == 0 { "true" } else { "false" })
                );
                assert_eq!(
                    prop(&v, "facing"),
                    Some(if d.y == 0 {
                        plotsrv::direction_name(d)
                    } else {
                        "south"
                    })
                );
                assert_eq!(
                    prop(&v, "half"),
                    Some(if d.y < 0 || (d.y == 0 && top) {
                        "top"
                    } else {
                        "bottom"
                    })
                );
            }
        }
    }
    #[test]
    fn all_piece_poses_have_exact_upstream_bounds_and_surface() {
        for (panel, dirs) in [(true, &Direction::ALL[..]), (false, &Direction::ALL[2..])] {
            for &dir in dirs {
                for upper in [false, true] {
                    let mut bounds = ([1f32; 3], [0f32; 3]);
                    let mut counts = 0;
                    let mut area = 0.;
                    pieces(panel, dir, upper, |p| {
                        for d in Direction::ALL {
                            if let Some((quad, _)) = cropped(p, d, &sprite()) {
                                counts += 1;
                                let origin = DVec3::from_array(quad[0].map(f64::from));
                                let a = DVec3::from_array(quad[1].map(f64::from)) - origin;
                                let b = DVec3::from_array(quad[3].map(f64::from)) - origin;
                                assert!(
                                    a.cross(b).dot(DVec3::from_array(d.normal().map(f64::from)))
                                        > 0.
                                );
                                area += a.cross(b).length();
                                for point in quad {
                                    for (i, &v) in point.iter().enumerate() {
                                        bounds.0[i] = bounds.0[i].min(v);
                                        bounds.1[i] = bounds.1[i].max(v);
                                    }
                                }
                            }
                        }
                    });
                    assert_eq!(counts, if panel { 10 } else { 16 });
                    assert_eq!(area, if panel { 2.75 } else { 2.5 });
                    let n = IVec3::from_array(dir.normal());
                    let a = axis_of(n);
                    let mut expected = ([0f32; 3], [1f32; 3]);
                    if panel {
                        if n[a] > 0 {
                            expected.1[a] = 3. / 16.;
                        } else {
                            expected.0[a] = 13. / 16.;
                        }
                    } else {
                        if n[a] > 0 {
                            expected.0[a] = 0.5;
                        } else {
                            expected.1[a] = 0.5;
                        }
                        if upper {
                            expected.0[1] = 0.5;
                        } else {
                            expected.1[1] = 0.5;
                        }
                    }
                    assert_eq!(bounds, expected);
                }
            }
        }
    }
    #[test]
    fn panel_end_uses_source_far_edge_not_near_edge() {
        let mut seen = Vec::new();
        pieces(true, Direction::East, false, |p| {
            if let Some((q, uv)) = cropped(p, Direction::Up, &sprite()) {
                let x = q.into_iter().map(|p| p[0]).fold(0., f32::max);
                seen.push((x, (uv[2] - uv[0]).abs(), uv[0].min(uv[2])));
            }
        });
        assert_eq!(seen, [(1. / 16., 1., 0.), (3. / 16., 2., 14.)]);
    }
}
