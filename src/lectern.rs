//! Контроллер на кафедре Create (`create:lectern_controller`). Порт (Create, MIT):
//! `LecternControllerBlock` (клик — начать управление, Shift — снять контроллер, сигнал
//! компаратору 15, при разрушении — выпадает контроллер), `LecternControllerBlockEntity`
//! (данные контроллера, игрок у кафедры, `playerInRange`, `tryToggleActive`),
//! `LecternControllerRenderer` с `LinkedControllerItemRenderer.render` (тип LECTERN).

use super::*;
use mod_api::{
    BlockEntityPart, BlockEntitySubmitEvent, BlockEntityTickEvent, BlockEntityTickReply, BlockEntityTicksEvent, BlockPart, Compound, InteractionResult,
    ItemStack, PlayerRef, Tag,
};
use std::collections::{HashMap, HashSet};

pub(crate) const LECTERN_CONTROLLER: &str = "create:lectern_controller";
/// `ControllerData`: частоты (как `Items` фильтра) и `User` (пустой массив — никого).
const DATA: &str = "ControllerData";
const USER: &str = "User";

/// `IsUsingLecternController` из постоянных данных игрока: игрок → (измерение, кафедра).
static USING: Mutex<Option<HashMap<u128, (String, IVec3)>>> = Mutex::new(None);
/// `deactivatedThisTick`: кафедры, отпущенные в этом тике.
static DEACTIVATED: Mutex<Option<HashSet<(String, IVec3)>>> = Mutex::new(None);

fn using<R>(f: impl FnOnce(&mut HashMap<u128, (String, IVec3)>) -> R) -> R {
    let mut g = USING.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(HashMap::new))
}

fn deactivated<R>(f: impl FnOnce(&mut HashSet<(String, IVec3)>) -> R) -> R {
    let mut g = DEACTIVATED.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(HashSet::new))
}

pub(crate) fn clear_server() {
    *USING.lock().unwrap_or_else(|e| e.into_inner()) = None;
    *DEACTIVATED.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

fn uuid_tag(u: Option<u128>) -> Tag {
    Tag::IntArray(match u {
        Some(u) => vec![(u >> 96) as i32, (u >> 64) as i32, (u >> 32) as i32, u as i32],
        None => Vec::new(),
    })
}

fn user_of(nbt: &Compound) -> Option<u128> {
    match nbt.get(&USER.into()) {
        Some(Tag::IntArray(a)) if a.len() == 4 => Some(a.iter().fold(0u128, |acc, v| (acc << 32) | (*v as u32 as u128))),
        _ => None,
    }
}

fn data_of(host: &dyn Host, level: LevelRef, pos: IVec3) -> Option<Compound> {
    host.block_entity(level, pos.to_array())?.data(host)
}

fn write(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, c: Compound) {
    if let Some(be) = host.block_entity(level, pos.to_array()) {
        let _ = be.merge_data(host, c);
        host.block_entity_sync(pos.to_array());
    }
}

/// `createLinkedController`: контроллер с частотами кафедры.
fn controller_stack(host: &dyn Host, nbt: &Compound) -> Option<ItemStack> {
    let key = mod_api::Identifier::parse(crate::controller::CONTROLLER).ok().and_then(|k| host.item_key(&k))?;
    let mut stack = ItemStack::new(key, 1)?;
    if let Some(Tag::List(items)) = nbt.get(&DATA.into())
        && !items.is_empty()
    {
        let mut c = Compound::new();
        c.insert("Items".into(), Tag::List(items.clone()));
        let mut list = vec![None; 12];
        for t in items {
            let Tag::Compound(e) = t else { continue };
            let Some(Tag::Int(slot)) = e.get(&"Slot".into()) else { continue };
            let Some(Tag::Compound(item)) = e.get(&"Item".into()) else { continue };
            if (0..12).contains(slot) {
                list[*slot as usize] = ItemStack::from_nbt(host, item);
            }
        }
        crate::filters::save_items(host, &mut stack, &list);
    }
    Some(stack)
}

/// Частоты контроллера в виде `ControllerData`.
fn controller_data(host: &dyn Host, stack: &ItemStack) -> Tag {
    let l = crate::filters::list_data(host, stack);
    let mut items = Vec::new();
    for (i, s) in l.items.iter().enumerate().take(12) {
        let Some(nbt) = s.as_ref().and_then(|s| s.to_nbt(host)) else { continue };
        let mut c = Compound::new();
        c.insert("Slot".into(), Tag::Int(i as i32));
        c.insert("Item".into(), Tag::Compound(nbt));
        items.push(Tag::Compound(c));
    }
    Tag::List(items)
}

fn is_lectern_controller(host: &dyn Host, level: LevelRef, pos: IVec3) -> bool {
    kinetics::block_of(&transport::state_at(host, level, pos)) == LECTERN_CONTROLLER
}

/// `playerInRange`: глаза ближе 0.4 дальности взаимодействия до центра блока.
fn in_range(host: &dyn Host, p: PlayerRef, pos: IVec3) -> bool {
    let reach = 0.4 * mod_api::LivingRef::new(p.entity()).attribute_value(host, "minecraft:block_interaction_range").unwrap_or(4.5);
    let Some(eye) = p.entity().eye_position(host).map(DVec3::from_array) else { return false };
    eye.distance_squared(crate::plot::seen_center(pos)) < reach * reach
}

fn play(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, sound: &str) {
    crate::sounds::play(host, level, sound, (pos.as_dvec3() + 0.5).to_array(), mod_api::SoundSource::Blocks, 1.0, 1.0);
}

/// `LecternControllerBlock.replaceLectern` + `setController`.
fn replace_lectern(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, lectern: &str, controller: &ItemStack) {
    let facing = kinetics::prop(lectern, "facing").unwrap_or("north").to_owned();
    let powered = kinetics::prop(lectern, "powered").unwrap_or("false").to_owned();
    let s = format!("{LECTERN_CONTROLLER}[facing={facing},has_book=true,powered={powered}]");
    let Some(id) = host.block_state_id(&s) else { return };
    if level.set_block(host, pos.to_array(), id, mod_api::BlockUpdateFlags::CLIENTS | mod_api::BlockUpdateFlags::NEIGHBORS).is_err() {
        return;
    }
    set_controller(host, level, pos, controller);
}

/// `setController`: частоты и звук `CONTROLLER_PUT` (книга на кафедру).
fn set_controller(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, controller: &ItemStack) {
    let mut c = Compound::new();
    c.insert(DATA.into(), controller_data(&*host, controller));
    write(host, level, pos, c);
    play(host, level, pos, "minecraft:item.book.put");
}

/// `stopUsing`.
fn stop_using(host: &mut dyn ServerHost, dim: &str, level: LevelRef, pos: IVec3, player: Option<u128>) {
    if let Some(u) = player {
        using(|m| m.remove(&u));
    }
    deactivated(|s| s.insert((dim.to_owned(), pos)));
    let mut c = Compound::new();
    c.insert(USER.into(), uuid_tag(None));
    write(host, level, pos, c);
}

/// `dropController`: отпустить игрока, бросить контроллер над кафедрой, очистить данные.
fn drop_controller(host: &mut dyn ServerHost, dim: &str, level: LevelRef, pos: IVec3, state: &str) {
    let Some(nbt) = data_of(&*host, level, pos) else { return };
    if let Some(u) = user_of(&nbt) {
        stop_using(host, dim, level, pos, Some(u));
    }
    let dir = transport::facing_vec(state).unwrap_or(IVec3::NEG_Z).as_dvec3();
    if let Some(stack) = controller_stack(&*host, &nbt) {
        let _ = level.spawn_item(host, pos.x as f64 + 0.5 + 0.25 * dir.x, pos.y as f64 + 1.0, pos.z as f64 + 0.5 + 0.25 * dir.z, stack, 10);
    }
    let mut c = Compound::new();
    c.insert(DATA.into(), Tag::List(Vec::new()));
    write(host, level, pos, c);
}

/// `replaceWithLectern` (с `onRemove` → `dropController`).
fn replace_with_lectern(host: &mut dyn ServerHost, dim: &str, level: LevelRef, pos: IVec3, state: &str) {
    play(host, level, pos, "minecraft:entity.item_frame.remove_item");
    drop_controller(host, dim, level, pos, state);
    let facing = kinetics::prop(state, "facing").unwrap_or("north").to_owned();
    let powered = kinetics::prop(state, "powered").unwrap_or("false").to_owned();
    if let Some(id) = host.block_state_id(&format!("minecraft:lectern[facing={facing},has_book=false,powered={powered}]")) {
        let _ = level.set_block(host, pos.to_array(), id, mod_api::BlockUpdateFlags::CLIENTS | mod_api::BlockUpdateFlags::NEIGHBORS);
    }
}

/// `tryStartUsing`.
fn try_start(host: &mut dyn ServerHost, dim: &str, level: LevelRef, pos: IVec3, p: PlayerRef) {
    let Some(nbt) = data_of(&*host, level, pos) else { return };
    let busy = deactivated(|s| s.contains(&(dim.to_owned(), pos)));
    let uses = using(|m| m.contains_key(&p.uuid()));
    if busy || user_of(&nbt).is_some() || uses || !in_range(&*host, p, pos) {
        return;
    }
    using(|m| m.insert(p.uuid(), (dim.to_owned(), pos)));
    let mut c = Compound::new();
    c.insert(USER.into(), uuid_tag(Some(p.uuid())));
    write(host, level, pos, c);
}

/// `LinkedControllerStopLecternPacket` → `tryStopUsing`.
pub(crate) fn try_stop(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, p: PlayerRef) {
    let Some(dim) = level.dimension().id(&*host) else { return };
    if !is_lectern_controller(&*host, level, pos) {
        return;
    }
    let Some(nbt) = data_of(&*host, level, pos) else { return };
    if user_of(&nbt) == Some(p.uuid()) {
        stop_using(host, &dim, level, pos, Some(p.uuid()));
    }
}

/// `LinkedControllerInputPacket.handleLectern`: контроллер кафедры, если ею управляет `p`.
pub(crate) fn controller_of(host: &dyn ServerHost, level: LevelRef, pos: IVec3, p: PlayerRef) -> Option<ItemStack> {
    if !is_lectern_controller(host, level, pos) {
        return None;
    }
    let nbt = data_of(host, level, pos)?;
    (user_of(&nbt) == Some(p.uuid())).then(|| controller_stack(host, &nbt)).flatten()
}

/// Клиент: кафедрой управляет местный игрок (`isUsedBy(mc.player)`).
pub(crate) fn used_by_local(host: &dyn ClientHost, pos: IVec3) -> bool {
    let Some(p) = host.local_player() else { return false };
    let Some(level) = p.entity().level(host) else { return false };
    if !is_lectern_controller(host, level, pos) {
        return false;
    }
    data_of(host, level, pos).and_then(|d| user_of(&d)) == Some(p.uuid())
}

/// `LecternControllerBlock.useItemOn` с поправкой на `LinkedControllerItem.onItemUseFirst`
/// (Shift с контроллером — обмен контроллеров; он идёт раньше клика по блоку).
fn click(host: &mut dyn ServerHost, c: &mod_api::BlockClick<'_>) -> Option<InteractionResult> {
    let p = host.player(c.player)?;
    let level = p.entity().level(&*host)?;
    let dim = level.dimension().id(&*host)?;
    let pos = IVec3::from_array(c.pos);
    let state = transport::state_at(&*host, level, pos);
    if kinetics::block_of(&state) != LECTERN_CONTROLLER {
        return None;
    }
    let sneaking = crate::create::sneaking(&*host, c.player_entity_id);
    let held = c.stack.filter(|s| s.count() > 0 && s.item().id(&*host) == crate::controller::CONTROLLER);
    if sneaking && let Some(stack) = held {
        if p.may_build(&*host).unwrap_or(true) {
            swap_controllers(host, &dim, level, pos, &state, p, c.hand, stack);
        }
        return Some(InteractionResult::Success);
    }
    if !sneaking && in_range(&*host, p, pos) {
        try_start(host, &dim, level, pos, p);
        return Some(InteractionResult::Success);
    }
    if sneaking {
        replace_with_lectern(host, &dim, level, pos, &state);
        return Some(InteractionResult::Success);
    }
    None
}

/// `LinkedControllerItem.onItemUseFirst`, Shift по кафедре с контроллером.
pub(crate) fn swap_click(host: &mut dyn ServerHost, c: &mod_api::BlockClick<'_>) {
    let _ = click(host, c);
}

/// `swapControllers`.
#[allow(clippy::too_many_arguments)]
fn swap_controllers(host: &mut dyn ServerHost, dim: &str, level: LevelRef, pos: IVec3, state: &str, p: PlayerRef, hand: mod_api::Hand, stack: &ItemStack) {
    let new = stack.clone();
    let Some(nbt) = data_of(&*host, level, pos) else { return };
    // Рука опустела (стак контроллеров — всегда 1): старый контроллер — в руку.
    let slot = match hand {
        mod_api::Hand::Main => p.selected_slot(&*host).unwrap_or(0) as u32,
        mod_api::Hand::Off => 40,
    };
    if stack.count() <= 1 {
        let old = controller_stack(&*host, &nbt);
        let _ = p.set_inventory_slot(host, slot, old);
    } else {
        let mut rest = stack.clone();
        let _ = rest.set_count(stack.count() - 1);
        let _ = p.set_inventory_slot(host, slot, Some(rest));
        drop_controller(host, dim, level, pos, state);
    }
    set_controller(host, level, pos, &new);
}

/// `LinkedControllerItem.onItemUseFirst` по кафедре без книги: поставить контроллер.
pub(crate) fn use_on_lectern(host: &mut dyn ServerHost, p: PlayerRef, hand: mod_api::Hand, pos: IVec3) -> bool {
    let Some(level) = p.entity().level(&*host) else { return false };
    let state = transport::state_at(&*host, level, pos);
    if kinetics::block_of(&state) != "minecraft:lectern" || kinetics::prop(&state, "has_book") != Some("false") {
        return false;
    }
    let living = mod_api::LivingRef::new(p.entity());
    let Some(stack) = living.hand_item(&*host, hand) else { return false };
    if !p.is_creative(&*host).unwrap_or(false) {
        let slot = match hand {
            mod_api::Hand::Main => p.selected_slot(&*host).unwrap_or(0) as u32,
            mod_api::Hand::Off => 40,
        };
        let mut rest = stack.clone();
        let left = stack.count().saturating_sub(1);
        let rest = if left == 0 { None } else { rest.set_count(left).ok().map(|_| rest) };
        let _ = p.set_inventory_slot(host, slot, rest);
    }
    let mut one = stack.clone();
    let _ = one.set_count(1);
    replace_lectern(host, level, pos, &state, &one);
    true
}

/// Клиент: кафедра без книги (`hitState.is(LECTERN) && !HAS_BOOK`).
pub(crate) fn empty_lectern(state: &str) -> bool {
    kinetics::block_of(state) == "minecraft:lectern" && kinetics::prop(state, "has_book") == Some("false")
}

/// Клики по кафедре с контроллером забирает сервер (`clicks.rs`).
pub(crate) fn takes_click(state: &str) -> bool {
    kinetics::block_of(state) == LECTERN_CONTROLLER
}

// ───────────────────────── клиент ─────────────────────────

/// `prevUser` блок-сущностей на клиенте.
static PREV: Mutex<Option<HashMap<IVec3, Option<u128>>>> = Mutex::new(None);
pub(crate) fn clear_client() {
    *PREV.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

// ───────────────────────── части ─────────────────────────

struct Lectern;

#[mod_api::horizon_part]
impl BlockEntityPart for Lectern {
    fn block_entity_ticks(&self, _host: &dyn Host, e: &mut BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }

    /// `tick` на сервере: игрок ушёл, вышел или перестал управлять — отпустить.
    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut BlockEntityTickEvent<'_>) {
        *e.reply = BlockEntityTickReply::Unchanged;
        let dim = host.dimension().to_owned();
        let pos = IVec3::from_array(e.pos);
        deactivated(|s| s.remove(&(dim.clone(), pos)));
        let Some(user) = user_of(&e.entity.nbt) else { return };
        let keep = host.player(user).is_some_and(|p| {
            let here = p.entity().level(&*host).and_then(|l| l.dimension().id(&*host)).as_deref() == Some(dim.as_str());
            here && in_range(&*host, p, pos) && using(|m| m.get(&user) == Some(&(dim.clone(), pos)))
        });
        if keep {
            return;
        }
        using(|m| {
            if m.get(&user) == Some(&(dim.clone(), pos)) {
                m.remove(&user);
            }
        });
        deactivated(|s| s.insert((dim.clone(), pos)));
        e.entity.nbt.insert(USER.into(), uuid_tag(None));
        *e.reply = BlockEntityTickReply::Changed;
        host.block_entity_sync(e.pos);
    }

    fn block_entity_update_tag(&self, e: &mut mod_api::BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let mut c = Compound::new();
        c.insert(USER.into(), uuid_tag(user_of(&e.entity.nbt)));
        if let Some(d) = e.entity.nbt.get(&DATA.into()) {
            c.insert(DATA.into(), d.clone());
        }
        Some(c)
    }

    fn block_entity_client_ticks(&self, _host: &dyn ClientHost, e: &mut mod_api::BlockEntityClientTicksEvent<'_>) {
        e.ticks = true;
    }

    /// `tryToggleActive`.
    fn block_entity_client_tick(&self, host: &mut dyn ClientHost, e: &mut mod_api::BlockEntityClientTickEvent<'_>) {
        let Some(me) = host.local_player().map(|p| p.uuid()) else { return };
        let pos = IVec3::from_array(e.pos);
        let user = user_of(&e.entity.nbt);
        let prev = {
            let mut g = PREV.lock().unwrap_or_else(|e| e.into_inner());
            g.get_or_insert_with(HashMap::new).insert(pos, user).flatten()
        };
        if user.is_none() && prev == Some(me) {
            crate::controller::deactivate_in_lectern(&*host);
        } else if prev.is_none() && user == Some(me) {
            crate::controller::activate_in_lectern(pos);
        }
    }

    /// `LecternControllerRenderer.renderSafe`.
    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut BlockEntitySubmitEvent<'_>) {
        let Some(me) = host.local_player().map(|p| p.uuid()) else { return };
        let Some(level) = host.local_player().and_then(|p| p.entity().level(host)) else { return };
        let state = transport::state_at(host, level, IVec3::from_array(e.pos));
        let user = user_of(&e.entity.nbt);
        let active = user.is_some();
        let facing = transport::facing_vec(&state).unwrap_or(IVec3::NEG_Z);
        let buttons = if user == Some(me) { crate::controller::button_animation(e.draw.partial()) } else { [0.0; 6] };
        let draw = &mut *e.draw;
        draw.push();
        draw.translate([0.5, 1.45, 0.5]);
        draw.rotate_about([0.0, 1.0, 0.0], transport::horizontal_angle(facing) - 90.0, [0.0; 3]);
        draw.translate([0.28, 0.0, 0.0]);
        draw.rotate_about([0.0, 0.0, 1.0], -22.0, [0.0; 3]);
        crate::controller::draw_controller(draw, active, buttons, false, false);
        draw.pop();
    }
}

#[mod_api::horizon_part]
impl BlockPart for Lectern {
    fn use_item_on(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseItemOnEvent<'_>) -> Option<InteractionResult> {
        click(host, e.click)
    }

    fn use_without_item(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        click(host, e.click)
    }

    /// `onRemove` → `dropController`.
    fn on_destroyed_by_player(&self, host: &mut dyn ServerHost, e: &mut mod_api::OnDestroyedByPlayerEvent<'_>) -> Option<bool> {
        let level = host.player(e.player)?.entity().level(&*host)?;
        let dim = level.dimension().id(&*host)?;
        let pos = IVec3::from_array(e.pos);
        let state = transport::state_at(&*host, level, pos);
        drop_controller(host, &dim, level, pos, &state);
        None
    }

    fn has_analog_output(&self, _level: &dyn mod_api::LevelHost, e: &mut mod_api::HasAnalogOutputEvent) {
        e.output = true;
    }

    /// `getAnalogOutputSignal`: всегда 15.
    fn analog_output(&self, _level: &dyn mod_api::LevelHost, e: &mut mod_api::AnalogOutputEvent) {
        e.output = 15;
    }
}

pub(crate) fn register(r: &mut dyn Registrar) {
    let ty = r.block_entity_type(LECTERN_CONTROLLER).blocks(&[LECTERN_CONTROLLER]).build();
    if let Err(e) = r.block_entity_part(&ty, Lectern) {
        eprintln!("physblock: контроллер на кафедре не подключён: {e:?}");
    }
}
