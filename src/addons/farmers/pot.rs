//! `CookingPotBlock`, `CookingPotBlockEntity`, `CookingPotMenu`, `CookingPotScreen`, `CookingPotItem`, `SteamParticle`.
//!
//! The meal is not a slot of the container here: nobody can put it in or take it out by hand, it stays in
//! the pot when the pot is broken, and there may be more of it than a stack holds.

use super::{ADDON, all_matched, book, heated, placed, set_slot, stack_of, stack_tag};
use crate::fx;
use crate::kinetics::prop;
use crate::plotsrv::with_prop;
use glamx::{DVec3, IVec3};
use mod_api::{
    BlockEntityPart, BlockPart, BlockState, ClientHost, Compound, Host, InteractionResult, ItemPart, ItemStack, LevelRef, MenuPart, ParticleKey, ParticleOptions, Registrar,
    ServerHost, SoundSource, Tag, Text,
};
use rapier3d_f64::glamx;
use std::sync::{Arc, OnceLock};

const ID: &str = "farmersdelight:cooking_pot";
const INPUTS: usize = 6;
const CONTAINER: usize = 6;
const OUTPUT: usize = 7;
const SLOTS: usize = 8;
/// Component ids, and the same names in the block's data.
const MEAL: &str = "farmersdelight:meal";
const SERVED_ON: &str = "farmersdelight:container";
const HOT: &str = "Heated";
const TIME: &str = "CookTime";
const TOTAL: &str = "CookTimeTotal";
const USED: &str = "RecipesUsed";
const STEAM: &str = "farmersdelight:steam";

pub(super) struct Keys {
    pub smoke: ParticleKey,
    pub flame: ParticleKey,
    bubble: ParticleKey,
    steam: ParticleKey,
}
pub(super) static KEYS: OnceLock<Keys> = OnceLock::new();

struct Pot;

pub(super) fn register(r: &mut dyn Registrar) {
    let _ = KEYS.set(Keys {
        smoke: r.particle_key("minecraft:smoke"),
        flame: r.particle_key("minecraft:flame"),
        bubble: r.particle_key("minecraft:bubble_pop"),
        steam: r.particle_key(STEAM),
    });
    let ty = r.block_entity_type(ID).blocks(&[ID]).build();
    if let Err(e) = r.block_entity_part(&ty, Pot) {
        eprintln!("physblock: cooking pot not registered: {e:?}");
    }
    r.menu_part(ID, Pot);
    let key = r.block_key(ID);
    // `CookingPotItemHandler`: the ingredients from above, bowls in and meals out everywhere else.
    let faces = std::array::from_fn(|f| if f == 1 { (0..INPUTS).collect() } else { vec![CONTAINER, OUTPUT] });
    let inputs = (0..=CONTAINER).collect();
    let outputs = (0..INPUTS).chain([OUTPUT]).collect();
    r.block_container(&key, mod_api::ModContainer { slots: SLOTS, faces, inputs, outputs, menu: Some(ID.into()) });
    let item = r.item_key(ID);
    r.item_part(item, PotItem);
}

pub(crate) fn component_types(types: &mut Vec<String>) {
    types.extend([MEAL.to_owned(), SERVED_ON.to_owned()]);
}

fn int(c: &Compound, key: &str) -> i32 {
    match c.get(&key.into()) {
        Some(Tag::Int(n)) => *n,
        _ => 0,
    }
}

/// `ItemStack` data with a count beyond a byte is fine: counts are whole numbers in this version.
fn meal(host: &dyn Host, c: &Compound) -> Option<ItemStack> {
    stack_of(host, c, MEAL)
}

/// `getContainer`
fn served_on(host: &dyn Host, c: &Compound) -> Option<ItemStack> {
    stack_of(host, c, SERVED_ON).or_else(|| meal(host, c).and_then(|m| host.item_crafting_remainder(&m)).filter(|s| s.count() > 0))
}

/// `INGREDIENT_REMAINDER_OVERRIDES`
fn remainder(host: &dyn Host, s: &ItemStack) -> Option<ItemStack> {
    if let Some(r) = host.item_crafting_remainder(s).filter(|r| r.count() > 0) {
        return Some(r);
    }
    let id = s.item().id(host).to_string();
    let left = match id.strip_prefix("minecraft:")? {
        "powder_snow_bucket" | "axolotl_bucket" | "cod_bucket" | "pufferfish_bucket" | "salmon_bucket" | "tropical_fish_bucket" => "minecraft:bucket",
        "suspicious_stew" | "mushroom_stew" | "rabbit_stew" | "beetroot_soup" => "minecraft:bowl",
        "potion" | "splash_potion" | "lingering_potion" | "experience_bottle" => "minecraft:glass_bottle",
        _ => return None,
    };
    ItemStack::new(host.item_key(&mod_api::Identifier::parse(left).ok()?)?, 1)
}

/// How many of `n` meals reach the output slot, which holds `out` of at most `max`.
fn served(n: u32, bowls: Option<u32>, out: u32, max: u32) -> u32 {
    n.min(bowls.unwrap_or(n)).min(max.saturating_sub(out))
}

/// `cookingTick`. True when something in the pot changed.
fn cook(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, hot: bool, items: &mut [Option<ItemStack>], nbt: &mut Compound) -> bool {
    let mut changed = false;
    let mut time = int(nbt, TIME);
    let inside: Vec<_> = items[..INPUTS].iter().flatten().cloned().collect();
    let all = book(&*host);
    let mut busy = false;
    if hot && !inside.is_empty() {
        let recipe = all.cooking.iter().find(|r| all_matched(inside.len(), r.inputs.len(), |i, w| r.inputs[w].test(&*host, &inside[i])));
        let has = meal(&*host, nbt);
        let fits = |out: &ItemStack| match &has {
            None => true,
            Some(m) => m.same_item(out) && m.same_components(out) && m.count() + out.count() <= crate::filters::max_stack(&*host, m).max(64),
        };
        if let Some(r) = recipe.filter(|r| fits(&r.out[0].0)) {
            busy = true;
            time += 1;
            nbt.insert(TOTAL.into(), Tag::Int(r.time));
            if time >= r.time {
                time = 0;
                changed = true;
                let mut made = r.out[0].0.clone();
                let n = made.count() + has.as_ref().map_or(0, |m| m.count());
                nbt.insert(SERVED_ON.into(), stack_tag(&*host, r.container.as_ref()));
                let _ = made.set_count(1);
                nbt.insert(MEAL.into(), counted(&*host, &made, n));
                let mut used = match nbt.get(&USED.into()) {
                    Some(Tag::Compound(c)) => c.clone(),
                    _ => Compound::new(),
                };
                let n = int(&used, &r.id) + 1;
                used.insert(r.id.as_str().into(), Tag::Int(n));
                nbt.insert(USED.into(), Tag::Compound(used));
                let state = crate::transport::state_at(&*host, level, pos);
                for s in items[..INPUTS].iter_mut() {
                    let Some(item) = s.take() else { continue };
                    if let Some(left) = remainder(&*host, &item) {
                        // `ejectIngredientRemainder`
                        let side = super::left_of(&state).as_dvec3();
                        let at = pos.as_dvec3() + DVec3::new(0.5, 0.7, 0.5) + side * 0.25;
                        let _ = level.spawn_item_with_motion(host, at.x, at.y, at.z, left, [side.x * 0.08, 0.25, side.z * 0.08], 10);
                    }
                    *s = item.shrink(1);
                }
            }
        }
    }
    if !busy && time > 0 {
        time = (time - 2).clamp(0, int(nbt, TOTAL));
    }
    if time != int(nbt, TIME) {
        nbt.insert(TIME.into(), Tag::Int(time));
    }
    changed | serve(&*host, items, nbt)
}

fn counted(host: &dyn Host, one: &ItemStack, n: u32) -> Tag {
    let mut t = one.to_nbt(host).unwrap_or_default();
    t.insert("count".into(), Tag::Int(n as i32));
    Tag::Compound(t)
}

fn set_meal(host: &dyn Host, nbt: &mut Compound, m: &ItemStack, left: u32) {
    if left == 0 {
        nbt.insert(MEAL.into(), Tag::Compound(Compound::new()));
    } else {
        nbt.insert(MEAL.into(), counted(host, m, left));
    }
}

/// `moveMealToOutput` for a meal eaten without a bowl, else `useStoredContainersOnMeal`.
fn serve(host: &dyn Host, items: &mut [Option<ItemStack>], nbt: &mut Compound) -> bool {
    let Some(m) = meal(host, nbt) else { return false };
    let bowl = stack_of(host, nbt, SERVED_ON);
    let bowls = match (served_on(host, nbt).is_some(), &items[CONTAINER]) {
        (false, _) => None,
        (true, Some(s)) if bowl.as_ref().is_some_and(|b| b.same_item(s)) => Some(s.count()),
        _ => return false,
    };
    let out = items[OUTPUT].clone();
    if out.as_ref().is_some_and(|o| !(o.same_item(&m) && o.same_components(&m))) {
        return false;
    }
    let had = out.as_ref().map_or(0, |o| o.count());
    let n = served(m.count(), bowls, had, crate::filters::max_stack(host, &m));
    let mut give = m.clone();
    if n == 0 || give.set_count(had + n).is_err() {
        return false;
    }
    items[OUTPUT] = Some(give);
    if bowls.is_some() {
        items[CONTAINER] = items[CONTAINER].take().and_then(|s| s.shrink(n));
    }
    set_meal(host, nbt, &m, m.count() - n);
    true
}

/// `getUsedRecipesAndPopExperience`
fn pay(host: &mut dyn ServerHost, level: LevelRef, at: DVec3, used: &Compound) {
    let all = book(&*host);
    let Some(dim) = level.dimension().id(&*host).map(|d| d.to_string()) else { return };
    for (id, n) in used.iter() {
        let (Tag::Int(n), Some(r)) = (n, all.cooking.iter().find(|r| r.id == id.to_string_lossy())) else { continue };
        let xp = f64::from(*n) * f64::from(r.experience);
        let xp = xp.floor() as i32 + i32::from(fx::rand() < xp.fract());
        for v in crate::materials::orb_values(xp) {
            let mut nbt = Compound::new();
            nbt.insert("Value".into(), Tag::Short(v as i16));
            let _ = host.summon(&dim, "minecraft:experience_orb", at.to_array(), nbt);
        }
    }
}

/// `CookingPotResultSlot.onTake`: whoever takes a meal gets the experience of all that was cooked.
pub(crate) fn slot_taken(host: &mut dyn ServerHost, e: &mod_api::MenuSlotTakeEvent<'_>) {
    if e.menu != ID || e.slot != OUTPUT as i32 {
        return;
    }
    let (Some(pos), Some(player)) = (e.pos, host.player(e.player)) else { return };
    let Some(level) = player.entity().level(&*host) else { return };
    let Some(be) = host.block_entity(level, pos) else { return };
    let Some(Tag::Compound(used)) = be.data(&*host).and_then(|d| d.get(&USED.into()).cloned()) else { return };
    let mut data = Compound::new();
    // Merging keeps old keys: every recipe goes back to none.
    data.insert(USED.into(), Tag::Compound(used.iter().map(|(k, _)| (k.clone(), Tag::Int(0))).collect()));
    let _ = be.merge_data(host, data);
    if let Some(at) = player.entity().position(&*host) {
        pay(host, level, DVec3::from_array(at), &used);
    }
}

fn tray(below: Option<BlockState>, tagged: impl Fn(mod_api::BlockKey, &str) -> Option<bool>) -> &'static str {
    if below.is_some_and(|b| tagged(b.block(), "farmersdelight:tray_heat_sources") == Some(true)) { "tray" } else { "none" }
}

fn click(host: &mut dyn ServerHost, c: &mod_api::BlockClick<'_>) -> Option<InteractionResult> {
    if !ADDON.on() {
        return None;
    }
    let player = host.player(c.player)?;
    let level = player.entity().level(&*host)?;
    let at = (IVec3::from_array(c.pos).as_dvec3() + 0.5).to_array();
    let held = c.stack.filter(|s| s.count() > 0).cloned();
    if held.is_none() && player.entity().is_shift_key_down(&*host) == Some(true) {
        let state = level.block_state(&*host, c.pos).and_then(|b| host.block_state_string(b))?;
        let below = level.block_state(&*host, [c.pos[0], c.pos[1] - 1, c.pos[2]]);
        let next = if prop(&state, "support") == Some("handle") { tray(below, |b, t| host.block_in_tag(b, t)) } else { "handle" };
        let next = host.block_state_id(&with_prop(&state, "support", next))?;
        let _ = level.set_block(host, c.pos, next, mod_api::BlockUpdateFlags::CLIENTS | mod_api::BlockUpdateFlags::NEIGHBORS);
        let _ = level.play_sound(host, "minecraft:block.lantern.place", at, SoundSource::Blocks, 0.7, 1.0);
        return Some(InteractionResult::Success);
    }
    let be = host.block_entity(level, c.pos)?;
    let mut data = be.data(&*host).unwrap_or_default();
    // `useHeldItemOnMeal`
    if let (Some(held), Some(m), Some(on)) = (&held, meal(&*host, &data), stack_of(&*host, &data, SERVED_ON))
        && on.same_item(held)
    {
        let mut one = m.clone();
        one.set_count(1).ok()?;
        set_meal(&*host, &mut data, &m, m.count() - 1);
        let mut put = Compound::new();
        // An empty compound would merge into nothing, so the count alone says there is none left.
        put.insert(MEAL.into(), data.get(&MEAL.into()).cloned().filter(|t| !matches!(t, Tag::Compound(c) if c.is_empty())).unwrap_or(Tag::Int(0)));
        let _ = be.merge_data(host, put);
        host.block_entity_sync(c.pos);
        let _ = mod_api::LivingRef::new(player.entity()).set_hand_item(host, c.hand, held.clone().shrink(1));
        if player.give_stack(host, one.clone()).is_err() {
            let _ = player.drop_stack(host, one, false);
        }
        crate::sounds::play(host, level, "farmersdelight:block.food.take_portion", at, SoundSource::Blocks, 1.0, 1.0);
        return Some(InteractionResult::Success);
    }
    for i in 0..SLOTS as u32 {
        // The menu needs every slot to exist.
        if be.item_slot(&*host, i).is_err() {
            set_slot(host, be, i, None);
        }
    }
    let _ = player.open_menu(host, be);
    Some(InteractionResult::Success)
}

#[mod_api::horizon_part]
impl BlockPart for Pot {
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        let s = placed(level, e, true)?;
        let p = e.context.pos;
        let support = if crate::api::vec_of(e.context.face) == IVec3::NEG_Y {
            "handle"
        } else {
            tray(level.block_state([p.x, p.y - 1, p.z]), |b, t| level.block_in_tag(b, t))
        };
        level.block_state_id(&with_prop(&s, "support", support)).map(Some)
    }

    fn update_shape(&self, level: &mut dyn mod_api::LevelTicksHost, e: &mut mod_api::UpdateShapeEvent) -> Option<BlockState> {
        let s = level.state_string(e.state)?;
        if !matches!(e.direction, mod_api::Direction::Up | mod_api::Direction::Down) || prop(&s, "support") == Some("handle") {
            return None;
        }
        let below = level.block_state([e.pos.x, e.pos.y - 1, e.pos.z]);
        level.block_state_id(&with_prop(&s, "support", tray(below, |b, t| level.block_in_tag(b, t))))
    }

    fn use_item_on(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseItemOnEvent<'_>) -> Option<InteractionResult> {
        click(host, e.click)
    }

    fn use_without_item(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        click(host, e.click)
    }

    fn on_destroyed_by_player(&self, host: &mut dyn ServerHost, e: &mut mod_api::OnDestroyedByPlayerEvent<'_>) -> Option<bool> {
        let level = host.player(e.player)?.entity().level(&*host)?;
        let used = host.block_entity(level, e.pos)?.data(&*host)?.get(&USED.into()).cloned();
        if let Some(Tag::Compound(used)) = used {
            pay(host, level, IVec3::from_array(e.pos).as_dvec3() + 0.5, &used);
        }
        None
    }
}

/// Where the pot's own slots are on its screen; the meal is drawn at `MEAL_AT`.
const PLACES: [[f32; 2]; SLOTS] = [[30.0, 17.0], [48.0, 17.0], [66.0, 17.0], [30.0, 35.0], [48.0, 35.0], [66.0, 35.0], [92.0, 55.0], [124.0, 55.0]];
const MEAL_AT: [f32; 2] = [124.0, 26.0];
const GUI: &str = "farmersdelight:gui/cooking_pot";

fn inside(at: [f32; 2], x: f32, y: f32, w: f32, h: f32) -> bool {
    at[0] >= x && at[0] < x + w && at[1] >= y && at[1] < y + h
}

fn client_data(host: &dyn ClientHost) -> Option<Compound> {
    let level = host.local_player()?.entity().level(host)?;
    host.block_entity(level, host.screen_pos()?)?.data(host)
}

#[mod_api::horizon_part]
impl BlockEntityPart for Pot {
    fn block_entity_ticks(&self, _: &dyn Host, e: &mut mod_api::BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut mod_api::BlockEntityTickEvent<'_>) {
        *e.reply = mod_api::BlockEntityTickReply::Unchanged;
        let dim = host.dimension().to_owned();
        let Some(level) = crate::level_of(&*host, &dim) else { return };
        let pos = IVec3::from_array(e.pos);
        e.entity.items.resize(SLOTS, None);
        let hot = heated(&*host, level, pos);
        let before = (int(&e.entity.nbt, TIME), int(&e.entity.nbt, HOT));
        e.entity.nbt.insert(HOT.into(), Tag::Int(i32::from(hot)));
        let entity = &mut *e.entity;
        let changed = cook(host, level, pos, hot, &mut entity.items, &mut entity.nbt);
        let after = (int(&e.entity.nbt, TIME), i32::from(hot));
        e.entity.data = vec![after.0, int(&e.entity.nbt, TOTAL), after.1];
        if changed || before != after {
            *e.reply = mod_api::BlockEntityTickReply::Changed;
        }
        if changed || before.1 != after.1 {
            host.block_entity_sync(e.pos);
        }
    }

    fn block_entity_update_tag(&self, e: &mut mod_api::BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        Some([MEAL, SERVED_ON, HOT].iter().filter_map(|k| Some(((*k).into(), e.entity.nbt.get(&(*k).into())?.clone()))).collect())
    }

    fn block_entity_collect_components(&self, e: &mut mod_api::BlockEntityCollectComponentsEvent<'_>) -> Option<Compound> {
        let mut c = Compound::new();
        if matches!(e.entity.nbt.get(&MEAL.into()), Some(Tag::Compound(m)) if !m.is_empty()) {
            for k in [MEAL, SERVED_ON] {
                if let Some(t) = e.entity.nbt.get(&k.into()) {
                    c.insert(k.into(), t.clone());
                }
            }
        }
        Some(c)
    }

    fn block_entity_client_ticks(&self, _: &dyn ClientHost, e: &mut mod_api::BlockEntityClientTicksEvent<'_>) {
        e.ticks = true;
    }

    /// `animationTick` and `animateTick`
    fn block_entity_client_tick(&self, host: &mut dyn ClientHost, e: &mut mod_api::BlockEntityClientTickEvent<'_>) {
        if int(&e.entity.nbt, HOT) == 0 {
            return;
        }
        let Some(keys) = KEYS.get() else { return };
        let base = IVec3::from_array(e.pos).as_dvec3();
        let mut near = |wide: f64, y: f64| (base + DVec3::new(0.5 + (fx::rand() - 0.5) * wide, y, 0.5 + (fx::rand() - 0.5) * wide)).to_array();
        if fx::rand() < 0.2 {
            host.add_particle(&ParticleOptions::simple(keys.bubble), near(0.6, 0.7), [0.0; 3]);
        }
        if fx::rand() < 0.05 {
            let up = if fx::rand() < 0.5 { 0.015 } else { 0.005 };
            // `SteamParticle.Factory` starts it 0.3 higher.
            host.add_particle(&ParticleOptions::simple(keys.steam), near(0.4, 0.8), [0.0, up, 0.0]);
        }
        if picked(&*host, base) && fx::rand() < 0.1 {
            let sound = if meal(&*host, &e.entity.nbt).is_some() { "boil_soup" } else { "boil" };
            let pitch = fx::rand() as f32 * 0.2 + 0.9;
            crate::sounds::play_local(&*host, &format!("farmersdelight:block.cooking_pot.{sound}"), [base.x + 0.5, base.y, base.z + 0.5], SoundSource::Blocks, 0.5, pitch);
        }
    }

    fn screen(&self, _: &dyn Host, _: &mut mod_api::ScreenEvent<'_>) -> Option<mod_api::Screen> {
        Some(mod_api::Screen {
            width: 176.0,
            height: 166.0,
            inventory_x: 8.0,
            inventory_y: 84.0,
            own_labels: true,
            own_background: true,
            slots: PLACES.map(Some).to_vec(),
            recipe_book: None,
            recipe_book_toggle: None,
        })
    }

    fn screen_draw(&self, host: &dyn ClientHost, e: &mut mod_api::ScreenDrawEvent<'_>) {
        let draw = &mut *e.draw;
        let [x, y] = e.origin;
        draw.sprite(GUI, [0.0, 0.0, 176.0, 166.0], [x, y, 176.0, 166.0], None);
        let data = |i: usize| e.data.get(i).copied().unwrap_or(0);
        if data(2) != 0 {
            draw.sprite(GUI, [176.0, 0.0, 17.0, 15.0], [x + 47.0, y + 55.0, 17.0, 15.0], None);
        }
        let long = if data(0) != 0 && data(1) != 0 { data(0) * 24 / data(1) } else { 0 } as f32 + 1.0;
        draw.sprite(GUI, [176.0, 15.0, long, 17.0], [x + 89.0, y + 25.0, long, 17.0], None);
        if let Some(m) = client_data(host).and_then(|c| meal(host, &c)) {
            let n = m.count().to_string();
            draw.gui_draw_item_with(&m, [x + MEAL_AT[0], y + MEAL_AT[1]], (m.count() > 1).then_some(n.as_str()));
        }
        let tr = |k: &str| host.translate(k).unwrap_or_else(|| k.to_owned());
        draw.text(&tr("container.farmersdelight.cooking_pot"), [x + 28.0, y + 6.0], 0xff40_4040, false);
        draw.text(&tr("container.inventory"), [x + 8.0, y + 72.0], 0xff40_4040, false);
    }

    fn screen_tooltip(&self, host: &dyn ClientHost, e: &mut mod_api::ScreenTooltipEvent<'_>) {
        let tr = |k: &str| host.translate(k).unwrap_or_else(|| k.to_owned());
        let data = client_data(host).unwrap_or_default();
        if inside(e.at, 47.0, 55.0, 17.0, 15.0) {
            let k = if int(&data, HOT) != 0 { "heated" } else { "not_heated" };
            e.lines.push(tr(&format!("container.farmersdelight.cooking_pot.{k}")));
        } else if inside(e.at, MEAL_AT[0], MEAL_AT[1], 16.0, 16.0)
            && let Some(m) = meal(host, &data)
        {
            e.lines.push(host.hover_name(&m));
            if let Some(on) = served_on(host, &data) {
                e.lines.push(format!("\u{a7}7{}", tr("container.farmersdelight.cooking_pot.served_on").replace("%s", &host.hover_name(&on))));
            }
        }
    }
}

#[mod_api::horizon_part]
impl MenuPart for Pot {
    /// `quickMoveStack` sends bowls to their own slot and all else among the ingredients. The game here moves a
    /// stack to the first slot that takes it, so the slots say no instead; by hand Farmer's Delight lets a bowl lie
    /// among the ingredients too, where no recipe wants it.
    fn menu_slot_rules(&self, host: &dyn Host, e: &mut mod_api::MenuSlotRulesEvent<'_>) {
        if e.container != mod_api::MenuContainer::Main {
            return;
        }
        let bowl = super::tagged(host, e.stack, "farmersdelight:serving_containers");
        let asked = || {
            let level = host.player(e.context.player?)?.entity().level(host)?;
            let data = host.block_entity(level, e.context.pos?)?.data(host)?;
            served_on(host, &data).map(|on| on.same_item(e.stack))
        };
        let refuse = match e.slot {
            OUTPUT => true,
            CONTAINER => !bowl && asked() != Some(true),
            _ => bowl,
        };
        if refuse {
            e.may_place = false;
        }
    }
}

struct PotItem;

fn meal_in(host: &dyn Host, pot: &ItemStack) -> Option<ItemStack> {
    match crate::package::own(pot, MEAL) {
        Some(Tag::Compound(c)) if !c.is_empty() => ItemStack::from_nbt(host, &c),
        _ => None,
    }
}

#[mod_api::horizon_part]
impl ItemPart for PotItem {
    /// `applyImplicitComponents`
    fn on_block_placed_by(&self, host: &mut dyn ServerHost, e: &mut mod_api::OnBlockPlacedByEvent<'_>) {
        let mut data = Compound::new();
        for k in [MEAL, SERVED_ON] {
            if let Some(t) = crate::package::own(e.stack, k) {
                data.insert(k.into(), t);
            }
        }
        let dim = host.dimension().to_owned();
        if data.is_empty() {
            return;
        }
        if let Some(be) = crate::level_of(&*host, &dim).and_then(|l| host.block_entity(l, e.pos)) {
            let _ = be.merge_data(host, data);
            host.block_entity_sync(e.pos);
        }
    }

    fn item_bar(&self, host: &dyn ClientHost, e: &mut mod_api::ItemBarEvent<'_>) {
        if let Some(m) = meal_in(host, e.stack) {
            *e.bar = Some(((1 + 12 * m.count() / 64).min(13) as i32, 0xff66_66ff));
        }
    }

    /// `CookingPotTooltip`, without the picture of the meal.
    fn tooltip(&self, host: &dyn ClientHost, e: &mut mod_api::TooltipEvent<'_>) {
        let key = |k: &str, a| (Text::translate(format!("tooltip.farmersdelight.cooking_pot.{k}"), a), 0xffaa_aaaa);
        match meal_in(host, e.stack) {
            None => e.lines.push(key("empty", Vec::new())),
            Some(m) => {
                e.lines.push(if m.count() == 1 { key("single_serving", Vec::new()) } else { key("many_servings", vec![Text::literal(m.count().to_string())]) });
                e.lines.push((Text::literal(host.hover_name(&m)), 0xffff_ffff));
            }
        }
    }
}

/// Whether the game picked this block for `animateTick` this tick: 667 tries within 16 blocks, 667 within 32.
pub(super) fn picked(host: &dyn ClientHost, block: DVec3) -> bool {
    let Some(at) = host.local_player().and_then(|p| p.entity().position(host)) else { return false };
    fx::rand() < pick_chance((block - DVec3::from_array(at).floor()).to_array())
}

fn pick_chance(d: [f64; 3]) -> f64 {
    let one = |r: f64| d.iter().map(|d| (r - d.abs()).max(0.0) / (r * r)).product::<f64>();
    667.0 * (one(16.0) + one(32.0))
}

struct Steam;

impl mod_api::ParticleProvider for Steam {
    fn tick(&self, p: &mut mod_api::ModParticle) {
        let r = fx::rand;
        if p.age <= 1 {
            p.frame = (r() * 12.0) as u32;
            (p.lifetime, p.size) = (80 + (r() * 50.0) as i32, (0.1 * (r() * 0.5 + 0.5) * 2.0 * 2.0) as f32);
            p.rgba = [1.0, 1.0, 1.0, 0.6];
            p.velocity[1] += r() / 500.0;
        }
        if p.rgba[3] <= 0.0 {
            p.removed = true;
            return;
        }
        let mut drift = || r() / 5000.0 * if r() < 0.5 { 1.0 } else { -1.0 };
        p.velocity[0] += drift();
        p.velocity[2] += drift();
        p.velocity[1] -= 3.0e-6;
        p.position = (DVec3::from_array(p.position) + DVec3::from_array(p.velocity)).to_array();
        if p.age >= p.lifetime - 60 && p.rgba[3] > 0.01 {
            p.rgba[3] -= 0.02;
        }
    }
}

pub(crate) fn register_particles(e: &mut mod_api::RegisterParticleProvidersEvent<'_>) {
    e.providers.register(STEAM.into(), Arc::new(Steam));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn meals_wait_for_bowls_and_room() {
        assert_eq!(served(5, Some(2), 0, 16), 2);
        assert_eq!(served(5, Some(9), 14, 16), 2);
        assert_eq!(served(5, None, 0, 64), 5);
        assert_eq!(served(5, Some(9), 16, 16), 0);
    }

    #[test]
    fn far_pots_are_silent() {
        assert!(pick_chance([0.0; 3]) > 0.16 && pick_chance([0.0; 3]) < 0.2);
        assert_eq!(pick_chance([33.0, 0.0, 0.0]), 0.0);
    }
}
