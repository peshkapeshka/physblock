//! Create (MIT): PlacardBlock, PlacardBlockEntity, PlacardRenderer, DeskBellBlock,
//! DeskBellBlockEntity, DeskBellRenderer, AllShapes, AllPartialModels и AllSoundEvents.
use super::*;
use crate::{
    kinetics::{block_of, prop},
    transport::{facing_vec, horizontal_angle, state_at},
};
use mod_api::{
    BlockEntityPart, BlockEntityTickReply, BlockPart, Compound, HostTransaction, InteractionResult, ItemStack, SoundSource, Tag,
};
pub(crate) const PLACARD: &str = "create:placard";
pub(crate) const BELL: &str = "create:desk_bell";
pub(crate) const PLUNGER: &str = "create:block/desk_bell/plunger";
pub(crate) const DOME: &str = "create:block/desk_bell/bell";
const TIMER: &str = "PbPoweredTicks";
const START: &str = "PbDing";
const PHASE: &str = "PbPhase";
const ITEM: &str = "PbPlacard";
const BELL_TICKS: i32 = 20;
const PLACARD_TICKS: i32 = 19;
fn normal(s: &str) -> IVec3 {
    match prop(s, "face") {
        Some("floor") => IVec3::Y,
        Some("ceiling") => IVec3::NEG_Y,
        _ => facing_vec(s).unwrap_or(IVec3::Y),
    }
}
fn powered(s: &str) -> bool {
    prop(s, "powered") == Some("true")
}
pub(crate) fn takes(s: &str, held: &str, shift: bool) -> bool {
    held != "create:wrench"
        && match block_of(s) {
            BELL => !shift || held.is_empty(),
            PLACARD => !shift && !held.is_empty(),
            _ => false,
        }
}

fn signal(host: &mut dyn ServerHost, l: LevelRef, p: IVec3, s: &str, on: bool) {
    let next = plotsrv::with_prop(s, "powered", if on { "true" } else { "false" });
    if let Some(id) = host.block_state_id(&next) {
        if on != powered(s) {
            let _ = l.set_block(host, p.to_array(), id, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS);
        }
        for q in [p, p - normal(s)] {
            let _ = l.update_neighbors(host, q.to_array(), id, mod_api::NeighbourUpdate::Neighbours);
        }
    }
}

fn set_item(host: &mut dyn ServerHost, be: mod_api::BlockEntityRef, p: IVec3, item: Option<ItemStack>) -> bool {
    let mut data = Compound::new();
    filters::slot_save(host, &mut data, ITEM, item.as_ref());
    if !host.transaction(|h, tx| be.set_item_slot(h, tx, 0, item).map_err(|_| ())).unwrap_or(false) {
        return false;
    }
    let _ = be.merge_data(host, data);
    host.block_entity_sync(p.to_array());
    true
}
pub(crate) fn attack(host: &mut dyn ServerHost, e: &mod_api::LeftClickBlockEvent) -> Option<()> {
    if block_of(&host.block_state_string(e.state)?) != PLACARD {
        return None;
    }
    let player = host.players().acting_player()?;
    let level = player.entity().level(host)?;
    let be = host.block_entity(level, e.pos)?;
    let held = be.item_slot(host, 0).ok()??;
    let p = IVec3::from_array(e.pos);
    if !set_item(host, be, p, None) {
        return None;
    }
    if player.give_stack(host, held.clone()).is_err() {
        let _ = player.drop_stack(host, held, false);
    }
    let _ = level.play_sound(host, "minecraft:entity.item_frame.remove_item", arr(p.as_dvec3() + 0.5), SoundSource::Blocks, 1., 1.);
    Some(())
}
fn particles(host: &mut dyn ServerHost, l: LevelRef, p: IVec3, n: IVec3) {
    let Some(&key) = redstone::DUST.get() else { return };
    let opts = mod_api::ParticleOptions::dust(key, [1., 0.2, 0.], 1.);
    let n = n.as_dvec3();
    for _ in 0..10 {
        let point = DVec3::from_array([0; 3].map(|_| mech::jitter() as f64 - 0.5));
        let offset = (point * (DVec3::ONE - n.abs())).normalize_or_zero() * 0.45;
        let _ = l.send_particles(host, &opts, None, arr(p.as_dvec3() + 0.5 - n * 0.45 + offset), [0.; 3], 0., 1);
    }
}

fn click(host: &mut dyn ServerHost, c: &mod_api::BlockClick<'_>) -> Option<InteractionResult> {
    let l = level_of(host, host.dimension())?;
    let p = IVec3::from_array(c.pos);
    let s = state_at(host, l, p);
    let id = c.stack.map(|x| x.item().id(host)).filter(|id| id != "minecraft:air").unwrap_or_default();
    if !takes(&s, &id, create::sneaking(host, c.player_entity_id)) {
        return None;
    }
    let be = host.block_entity(l, c.pos)?;
    let mut data = Compound::new();
    let at = arr(p.as_dvec3() + 0.5);
    if block_of(&s) == BELL {
        crate::sounds::play(host, l, "create:desk_bell", at, SoundSource::Blocks, 1., 1.);
        data.insert(TIMER.into(), Tag::Int(BELL_TICKS));
        data.insert(START.into(), Tag::Long(l.game_time(host).unwrap_or(0)));
        data.insert(PHASE.into(), Tag::Float((mech::jitter() * std::f32::consts::TAU).to_bits()));
    } else {
        let player = host.player(c.player)?;
        let living = mod_api::LivingRef::new(player.entity());
        let hand = living.hand_item(host, c.hand)?;
        let Some(item) = be.item_slot(host, 0).ok()? else {
            if !player.may_build(host).unwrap_or(false) {
                return Some(InteractionResult::Fail);
            }
            let mut one = hand.clone();
            one.set_count(1).ok()?;
            if !set_item(host, be, p, Some(one)) {
                return Some(InteractionResult::Fail);
            }
            if !player.is_creative(host).unwrap_or(false) {
                let _ = living.set_hand_item(host, c.hand, hand.shrink(1));
            }
            let _ = l.play_sound(host, "minecraft:entity.item_frame.add_item", at, SoundSource::Blocks, 1., 1.);
            return Some(InteractionResult::Success);
        };
        if powered(&s) {
            return Some(InteractionResult::Fail);
        }
        let accept = if filters::is_filter_item(host, &item) {
            filters::test(host, l, Some(&item), &hand)
        } else {
            item.same_item(&hand) && item.same_components(&hand)
        };
        crate::sounds::play(host, l, if accept { "create:confirm" } else { "create:deny" }, at, SoundSource::Players, 1., 1.);
        if !accept {
            return Some(InteractionResult::Success);
        }
        data.insert(TIMER.into(), Tag::Int(PLACARD_TICKS));
        particles(host, l, p, normal(&s));
    }
    let _ = be.merge_data(host, data);
    signal(host, l, p, &s, true);
    host.block_entity_sync(c.pos);
    Some(InteractionResult::Success)
}

struct Part;
#[mod_api::horizon_part]
impl BlockPart for Part {
    fn state_for_placement(&self, l: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        let c = e.context;
        let mut s = l.state_string(e.state)?;
        let pos = IVec3::new(c.pos.x, c.pos.y, c.pos.z);
        let mut d = create::direction_vec(c.face);
        if block_of(&s) == PLACARD {
            let Some(attach) = packager::nearest_looking(c.yaw, c.pitch, d, c.replace_clicked).into_iter().find(|v| {
                l.block_state((pos + *v).to_array())
                    .and_then(|b| l.state_string(b))
                    .is_some_and(|s| !matches!(block_of(&s), "minecraft:air" | "minecraft:water" | "minecraft:lava" | "minecraft:cave_air"))
            }) else {
                return Some(None);
            };
            d = -attach;
            s = plotsrv::with_prop(
                &s,
                "face",
                match d.y {
                    1 => "floor",
                    -1 => "ceiling",
                    _ => "wall",
                },
            );
            if d.y != 0 {
                d = packager::ordered_by_nearest(c.yaw, 0.)[0] * -d.y;
            }
        }
        s = plotsrv::with_prop(&s, "facing", plotsrv::direction_name(d));
        s = plotsrv::with_prop(&s, "waterlogged", if fluids::placed_in_water(l, pos) { "true" } else { "false" });
        Some(l.block_state_id(&s))
    }
    fn use_item_on(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseItemOnEvent<'_>) -> Option<InteractionResult> {
        click(host, e.click)
    }
    fn use_without_item(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        click(host, e.click)
    }
    fn is_signal_source(&self, _: &dyn mod_api::LevelHost, e: &mut mod_api::IsSignalSourceEvent) {
        e.source = true;
    }
    fn block_signal(&self, l: &dyn mod_api::LevelHost, e: &mut mod_api::BlockSignalEvent) {
        let Some(s) = l.state_string(e.state) else { return };
        e.signal = if powered(&s) && (!e.direct || create::direction_vec(e.face) == normal(&s)) { 15 } else { 0 };
    }
}

fn motion(t: f32, phase: f32) -> (f32, f32, f32) {
    let p = (1. - t * 0.05).clamp(0., 1.);
    let f = 1. - 4. * ((p - 0.5).max(0.) - 0.5).powi(2);
    let swing = p.powf(1.25) * 8.;
    let (sin, cos) = (p * std::f32::consts::PI * 4. + phase).sin_cos();
    (-0.75 * f / 16., swing * sin, swing * cos)
}
#[mod_api::horizon_part]
impl BlockEntityPart for Part {
    fn block_entity_ticks(&self, _: &dyn Host, e: &mut mod_api::BlockEntityTicksEvent<'_>) {
        e.ticks = true
    }
    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut mod_api::BlockEntityTickEvent<'_>) {
        *e.reply = BlockEntityTickReply::Unchanged;
        let Some(l) = level_of(host, host.dimension()) else { return };
        let p = IVec3::from_array(e.pos);
        let s = state_at(host, l, p);
        if block_of(&s) == PLACARD && mech::cell_boxes(host, l, p - normal(&s)).is_some_and(|b| b.is_empty()) {
            let _ = l.destroy_block(host, e.pos, true, None, false);
            return;
        }
        if !powered(&s) {
            return;
        }
        let n = match e.entity.nbt.get(&TIMER.into()) {
            Some(Tag::Int(n)) => *n,
            _ => 1,
        };
        e.entity.nbt.insert(TIMER.into(), Tag::Int(n.saturating_sub(1)));
        *e.reply = BlockEntityTickReply::Changed;
        if n <= 1 {
            signal(host, l, p, &s, false);
        }
    }
    fn block_entity_update_tag(&self, e: &mut mod_api::BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let mut c = Compound::new();
        for k in [ITEM, START, PHASE] {
            if let Some(t) = e.entity.nbt.get(&k.into()) {
                c.insert(k.into(), t.clone());
            }
        }
        Some(c)
    }
    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut mod_api::BlockEntitySubmitEvent<'_>) {
        let Some(s) = host.block_state_string(e.state) else { return };
        let f = facing_vec(&s).unwrap_or(IVec3::Y);
        let draw = &mut *e.draw;
        if block_of(&s) == PLACARD {
            let Some(item) = filters::slot_load(host, &e.entity.nbt, ITEM) else { return };
            let block = beltinv::item_is_3d(host, &item.item().id(host), item.item());
            let y = normal(&s).y;
            draw.still();
            draw.push();
            draw.translate([0.5; 3]);
            draw.rotate_about([0., 1., 0.], horizontal_angle(f) + if y < 0 { 360. } else { 180. }, [0.; 3]);
            draw.rotate_about([1., 0., 0.], y as f32 * 90., [0.; 3]);
            draw.translate([0., 0., 4.5 / 16.]);
            draw.scale([if block { 0.5 } else { 0.375 }; 3]);
            draw.item(&item, mod_api::ItemDisplayContext::Fixed, None, 0);
            draw.pop();
        } else if powered(&s) {
            let start = match e.entity.nbt.get(&START.into()) {
                Some(Tag::Long(t)) => *t,
                _ => crate::create::game_time(&*draw),
            };
            let phase = match e.entity.nbt.get(&PHASE.into()) {
                Some(Tag::Float(f)) => f32::from_bits(*f),
                _ => 0.,
            };
            let (plunger, x, z) = motion((crate::create::game_time(&*draw) - start) as f32 + draw.partial(), phase);
            draw.push();
            draw.rotate_about([0., 1., 0.], horizontal_angle(f), [0.5; 3]);
            draw.rotate_about([1., 0., 0.], 90. - 90. * f.y as f32, [0.5; 3]);
            draw.push();
            draw.translate([0., plunger, 0.]);
            create::draw_model(draw, PLUNGER, &[], None);
            draw.pop();
            draw.translate([0.5; 3]);
            draw.rotate_about([1., 0., 0.], x, [0.; 3]);
            draw.rotate_about([0., 0., 1.], z, [0.; 3]);
            draw.scale([0.995; 3]);
            draw.translate([-0.5; 3]);
            create::draw_model(draw, DOME, &[], None);
            draw.pop();
        }
    }
}

pub(crate) fn register(r: &mut dyn Registrar) {
    for id in [BELL, PLACARD] {
        let ty = r.block_entity_type(id).blocks(&[id]).build();
        if let Err(err) = r.block_entity_part(&ty, Part) {
            eprintln!("physblock: {id}: {err:?}");
        }
    }
    // Слот без доступа извне. Horizon сам возвращает его содержимое при снятии блока.
    let key = r.block_key(PLACARD);
    r.block_container(
        &key,
        mod_api::ModContainer { slots: 1, faces: std::array::from_fn(|_| vec![]), inputs: vec![], outputs: vec![], menu: None },
    );
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bell_motion() {
        assert_eq!(motion(0., 0.).0, -0.75 / 16.);
        assert_eq!(motion(10., 0.).0, 0.);
        assert_eq!(motion(20., 0.), (0., 0., 0.));
    }
    #[test]
    fn connected_direction() {
        assert_eq!(normal("create:placard[face=floor,facing=east]"), IVec3::Y);
        assert_eq!(normal("create:placard[face=ceiling,facing=east]"), IVec3::NEG_Y);
        assert_eq!(normal("create:desk_bell[facing=east]"), IVec3::X);
    }
}
