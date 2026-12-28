//! `CuttingBoardBlock`, `CuttingBoardBlockEntity`, `CuttingBoardRenderer`.

use super::{ADDON, book, left_of, opposite_yaw, placed, set_slot, stack_of, stack_tag};
use crate::fx;
use glamx::{DVec3, IVec3};
use mod_api::{
    BlockEntityPart, BlockPart, BlockState, ClientHost, Compound, Host, HostBlockStates, InteractionResult, ItemStack, LevelRef, Registrar, ServerHost, SoundSource, Tag, Text,
};
use rapier3d_f64::glamx;

const ID: &str = "farmersdelight:cutting_board";
const ITEM: &str = "Item";
const CARVED: &str = "IsItemCarved";

struct Board;

pub(super) fn register(r: &mut dyn Registrar) {
    let ty = r.block_entity_type(ID).blocks(&[ID]).build();
    if let Err(e) = r.block_entity_part(&ty, Board) {
        eprintln!("physblock: cutting board not registered: {e:?}");
    }
    let key = r.block_key(ID);
    r.block_container(&key, mod_api::ModContainer { slots: 1, faces: std::array::from_fn(|_| vec![0]), inputs: vec![0], outputs: vec![0], menu: None });
}

fn carved(c: &Compound) -> bool {
    matches!(c.get(&CARVED.into()), Some(Tag::Byte(1)))
}

/// What the board shows is sent apart from what it holds.
fn store(host: &mut dyn ServerHost, be: mod_api::BlockEntityRef, pos: [i32; 3], item: Option<ItemStack>, carved: bool) -> bool {
    let mut data = Compound::new();
    data.insert(ITEM.into(), stack_tag(&*host, item.as_ref()));
    data.insert(CARVED.into(), Tag::Byte(carved as i8));
    if !set_slot(host, be, 0, item) {
        return false;
    }
    let _ = be.merge_data(host, data);
    host.block_entity_sync(pos);
    true
}

fn is_tool(id: &str) -> bool {
    let n = id.rsplit(':').next().unwrap_or(id);
    matches!(n, "trident" | "shears")
        || ["_sword", "_pickaxe", "_axe", "_shovel", "_hoe", "_knife"].iter().any(|k| n.ends_with(k))
}

/// `playProcessingSound`
fn sound(host: &dyn ServerHost, asked: Option<&str>, tool: &ItemStack, item: &ItemStack) -> (String, f32, f32) {
    let tagged = |t| super::tagged(host, tool, t);
    if let Some(s) = asked {
        (s.to_owned(), 1.0, 1.0)
    } else if tagged("c:tools/shear") {
        ("minecraft:entity.sheep.shear".into(), 1.0, 1.0)
    } else if tagged("c:tools/knife") {
        ("farmersdelight:block.cutting_board.knife_cut".into(), 0.8, 1.0)
    } else {
        let block = fx::is_block(&*host, item).then(|| host.block_state_id(&item.item().id(host))).flatten();
        let own = block.and_then(|b| host.block_states().sound(b)).map(|t| t.break_sound.to_string());
        (own.unwrap_or_else(|| "minecraft:block.wood.break".into()), 1.0, 0.8)
    }
}

fn say(host: &mut dyn ServerHost, p: mod_api::PlayerRef, key: &str, args: Vec<Text>) {
    let _ = p.action_bar(host, Text::translate(format!("block.farmersdelight.cutting_board.{key}"), args));
}

/// `processStoredItemUsingTool`
fn cut(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, be: mod_api::BlockEntityRef, item: ItemStack, tool: ItemStack, player: mod_api::PlayerRef) -> bool {
    let all = book(&*host);
    let of_item: Vec<_> = all.cutting.iter().filter(|r| r.inputs.first().is_some_and(|i| i.test(&*host, &item))).collect();
    let Some(recipe) = of_item.iter().find(|r| r.tool.as_ref().is_some_and(|t| t.test(&*host, &tool))) else {
        say(host, player, if of_item.is_empty() { "invalid_item" } else { "invalid_tool" }, Vec::new());
        return false;
    };
    let Some(state) = level.block_state(&*host, pos.to_array()).and_then(|b| host.block_state_string(b)) else { return false };
    let side = left_of(&state).as_dvec3();
    let at = pos.as_dvec3() + DVec3::new(0.5, 0.2, 0.5) + side * 0.2;
    let motion = side * 0.2;
    let fortune = tool.enchantments().iter().find(|(id, _)| id == "minecraft:fortune").map_or(0.0, |(_, n)| f64::from(*n));
    for (out, chance) in &recipe.out {
        // `ChanceResult.rollOutput`; `cuttingBoardFortuneBonus` for each level.
        let n = (0..out.count()).filter(|_| fx::rand() <= f64::from(*chance) + f64::from(crate::cfg::FARMERS_FORTUNE_BONUS.get()) * fortune).count() as u32;
        let mut out = out.clone();
        if n > 0 && out.set_count(n).is_ok() {
            let _ = level.spawn_item_with_motion(host, at.x, at.y, at.z, out, motion.to_array(), 10);
        }
    }
    let slot = mod_api::EquipmentSlot::MainHand;
    if !player.is_creative(&*host).unwrap_or(false) {
        let _ = mod_api::LivingRef::new(player.entity()).hurt_and_break(host, slot, 1);
    }
    let id = tool.item().id(&*host).to_string();
    let _ = player.award_stat(host, mod_api::StatType::Used, &id, 1);
    if let Some(o) = fx::item_options(&item) {
        let mid = pos.as_dvec3() + DVec3::new(0.5, 0.2, 0.5);
        let _ = level.send_particles(host, &o, None, mid.to_array(), [0.1; 3], 0.05, 5);
    }
    let (name, volume, pitch) = sound(&*host, recipe.sound.as_deref(), &tool, &item);
    crate::sounds::play(host, level, &name, (pos.as_dvec3() + 0.5).to_array(), SoundSource::Blocks, volume, pitch);
    let left = item.shrink(1);
    let count = left.as_ref().map_or(0, |s| s.count());
    store(host, be, pos.to_array(), left, false);
    if count > 0 {
        say(host, player, "remaining_items", vec![Text::literal(count.to_string())]);
    } else {
        let _ = player.action_bar(host, Text::literal(""));
    }
    true
}

fn click(host: &mut dyn ServerHost, c: &mod_api::BlockClick<'_>) -> Option<InteractionResult> {
    if !ADDON.on() {
        return None;
    }
    let player = host.player(c.player)?;
    let living = mod_api::LivingRef::new(player.entity());
    let level = player.entity().level(&*host)?;
    let be = host.block_entity(level, c.pos)?;
    let pos = IVec3::from_array(c.pos);
    let held = living.hand_item(&*host, mod_api::Hand::Main).filter(|s| s.count() > 0);
    let on = be.item_slot(&*host, 0).ok()?;
    let creative = player.is_creative(&*host).unwrap_or(false);
    let was_carved = be.data(&*host).is_some_and(|d| carved(&d));
    let center = (pos.as_dvec3() + 0.5).to_array();
    let mut noise = |host: &mut dyn ServerHost, what: &str, volume, pitch| {
        crate::sounds::play(host, level, &format!("farmersdelight:block.cutting_board.{what}"), center, SoundSource::Blocks, volume, pitch);
    };
    let Some(held) = held else {
        let Some(on) = on else { return Some(InteractionResult::Consume) };
        if !store(host, be, c.pos, None, false) {
            return Some(InteractionResult::Fail);
        }
        if !creative && player.give_stack(host, on.clone()).is_err() {
            let _ = player.drop_stack(host, on, false);
        }
        noise(host, "remove_item", 0.25, 0.5);
        return Some(InteractionResult::Success);
    };
    let sneaks = player.entity().is_shift_key_down(&*host) == Some(true);
    let room = crate::filters::max_stack(&*host, &held);
    let (next, left) = match &on {
        None => (Some(held.clone()), None),
        Some(o) if !was_carved && o.same_item(&held) && o.same_components(&held) && o.count() < room => {
            let n = held.count().min(room - o.count());
            let mut o = o.clone();
            o.set_count(o.count() + n).ok()?;
            (Some(o), held.clone().shrink(n))
        }
        Some(_) => (None, None),
    };
    if next.is_some() {
        let carve = sneaks && on.is_none() && is_tool(&held.item().id(&*host).to_string());
        if !store(host, be, c.pos, next, carve) {
            return Some(InteractionResult::Fail);
        }
        if !creative {
            let _ = living.set_hand_item(host, mod_api::Hand::Main, left);
        }
        noise(host, if carve { "carve_tool" } else { "place_item" }, 1.0, 0.8);
        return Some(InteractionResult::Success);
    }
    let on = on?;
    let done = !was_carved && cut(host, level, pos, be, on, held, player);
    Some(if done { InteractionResult::Success } else { InteractionResult::Consume })
}

#[mod_api::horizon_part]
impl BlockPart for Board {
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        level.block_state_id(&placed(level, e, true)?).map(Some)
    }

    fn use_item_on(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseItemOnEvent<'_>) -> Option<InteractionResult> {
        click(host, e.click)
    }

    fn use_without_item(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        click(host, e.click)
    }

    fn can_survive(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::CanSurviveEvent) -> Option<bool> {
        let below = [e.pos.x, e.pos.y - 1, e.pos.z];
        Some([mod_api::SupportType::Rigid, mod_api::SupportType::Center].into_iter().any(|t| level.face_sturdy(below, mod_api::BlockFace::Up, t) == Some(true)))
    }
}

/// `getModelCount`
fn models(count: u32, max: u32) -> u32 {
    if count > 1 { 1 + (count as f32 / max as f32 * 4.0).ceil() as u32 } else { 1 }
}

#[mod_api::horizon_part]
impl BlockEntityPart for Board {
    fn block_entity_ticks(&self, _: &dyn Host, e: &mut mod_api::BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }

    /// Hoppers and arms change the slot without a click: show what is there.
    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut mod_api::BlockEntityTickEvent<'_>) {
        *e.reply = mod_api::BlockEntityTickReply::Unchanged;
        let now = stack_tag(&*host, e.entity.items.first().and_then(|s| s.as_ref()));
        if e.entity.nbt.get(&ITEM.into()).unwrap_or(&Tag::Compound(Compound::new())) != &now {
            e.entity.nbt.insert(ITEM.into(), now);
            *e.reply = mod_api::BlockEntityTickReply::Changed;
            host.block_entity_sync(e.pos);
        }
    }

    fn block_entity_update_tag(&self, e: &mut mod_api::BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        Some([ITEM, CARVED].iter().filter_map(|k| Some(((*k).into(), e.entity.nbt.get(&(*k).into())?.clone()))).collect())
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut mod_api::BlockEntitySubmitEvent<'_>) {
        let Some(state) = host.block_state_string(e.state) else { return };
        let Some(item) = stack_of(host, &e.entity.nbt, ITEM) else { return };
        let id = item.item().id(host).to_string();
        let block = crate::beltinv::item_is_3d(host, &id, item.item()) && !super::tagged(host, &item, "farmersdelight:flat_on_cutting_board");
        let n = models(item.count(), crate::filters::max_stack(host, &item));
        let carved = carved(&e.entity.nbt);
        let yaw = -opposite_yaw(&state);
        let draw = &mut *e.draw;
        draw.still();
        for i in 0..n {
            // Each piece of a pile lies a little aside, always the same way.
            let aside = |k: u32| if n == 1 { 0.0 } else { (((id.len() as u32 * 31 + i * 7 + k * 13) * 2_654_435_761 >> 16 & 255) as f32 / 127.5 - 1.0) * 0.075 };
            let up = 0.03 * (i + 1) as f32;
            draw.push();
            if carved {
                draw.translate([0.5, 0.23, 0.5]);
                draw.rotate_about([0.0, 1.0, 0.0], yaw + 180.0, [0.0; 3]);
                let lean = if id.ends_with("_pickaxe") || id.ends_with("_hoe") { 225.0 } else if id.ends_with("trident") { 135.0 } else { 180.0 };
                draw.rotate_about([0.0, 0.0, 1.0], lean, [0.0; 3]);
                draw.scale([0.6; 3]);
            } else if block {
                draw.translate([0.5 + aside(0), 0.27 + up, 0.5 + aside(1)]);
                draw.rotate_about([0.0, 1.0, 0.0], yaw, [0.0; 3]);
                draw.scale([0.8; 3]);
            } else {
                draw.translate([0.5 + aside(0), 0.08 + up, 0.5 + aside(1)]);
                draw.rotate_about([0.0, 1.0, 0.0], yaw, [0.0; 3]);
                draw.rotate_about([1.0, 0.0, 0.0], 90.0, [0.0; 3]);
                draw.scale([0.6; 3]);
            }
            draw.item(&item, mod_api::ItemDisplayContext::Fixed, None, 0);
            draw.pop();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn piles_grow_with_the_stack() {
        assert_eq!([1, 2, 16, 17, 64].map(|n| models(n, 64)), [1, 2, 2, 3, 5]);
    }

    #[test]
    fn tools_can_be_carved() {
        assert!(is_tool("farmersdelight:iron_knife") && is_tool("minecraft:trident") && !is_tool("minecraft:stick"));
    }
}
