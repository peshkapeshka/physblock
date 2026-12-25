//! Сжатый воздух баллона для инструментов. Перенос `BacktankUtil` из Create 6.0.10
//! (`content/equipment/armor/BacktankUtil.java`, MIT).
//!
//! Сами баллоны (`BacktankItem`, `BacktankBlock`) переносятся отдельно. Здесь только
//! расход воздуха: баллоном считается любой надетый предмет из тега
//! `create:pressurized_air_sources` с оригинальным `create:banktank_air` (старый ключ порта читается совместимо).

use crate::cfg;
use mod_api::{EquipmentSlot, HostTransaction, ItemPlace, ItemStack, LivingRef, PlayerRef, ServerHost, Tag};

use crate::package::own;
mod air;

/// Компонент запаса воздуха (`AllDataComponents.BACKTANK_AIR`).
pub(crate) const AIR: &str = air::ORIGINAL;
pub(crate) const LEGACY_AIR: &str = air::OLD;
const SOURCES: &str = "create:pressurized_air_sources";
const ARMOR: [EquipmentSlot; 4] = [EquipmentSlot::Feet, EquipmentSlot::Legs, EquipmentSlot::Chest, EquipmentSlot::Head];

fn int(tag: &Tag) -> Option<i32> {
    match tag {
        Tag::Int(v) => Some(*v),
        Tag::Short(v) => Some(*v as i32),
        Tag::Byte(v) => Some(*v as i32),
        Tag::Long(v) => Some(*v as i32),
        _ => None,
    }
}

pub(crate) fn in_sources(host: &dyn mod_api::Host, stack: &ItemStack) -> bool {
    let Ok(id) = mod_api::Identifier::parse(SOURCES) else { return false };
    host.tags().key(&id).and_then(|t| host.tags().is_in_tag(stack.item(), t)).unwrap_or(false)
}

/// Уровень чар `create:capacity`.
fn capacity_level(stack: &ItemStack) -> i32 {
    let Some(Tag::Compound(e)) = own(stack, "minecraft:enchantments") else { return 0 };
    let levels = e.iter().find(|(k, _)| k.to_string_lossy() == "levels").map(|(_, v)| v.clone());
    let src = match levels {
        Some(Tag::Compound(l)) => l,
        _ => e,
    };
    src.iter().find(|(k, _)| k.to_string_lossy() == "create:capacity").and_then(|(_, v)| int(v)).unwrap_or(0)
}

/// `BacktankUtil.maxAir(ItemStack)`.
pub(crate) fn max_air(stack: &ItemStack) -> i32 {
    cfg::AIR_IN_BACKTANK.get() + cfg::ENCHANTED_BACKTANK_CAPACITY.get() * capacity_level(stack)
}

/// `BacktankUtil.getAir`.
pub(crate) fn get_air(stack: &ItemStack) -> i32 {
    air::read_stack(stack).unwrap_or(0).min(max_air(stack))
}

/// `BacktankUtil.getAllWithAir`: надетые баллоны с воздухом, сначала самые пустые.
pub(crate) fn all_with_air(host: &dyn mod_api::Host, living: LivingRef) -> Vec<(EquipmentSlot, ItemStack)> {
    let mut all: Vec<_> = ARMOR
        .into_iter()
        .filter_map(|slot| living.equipment(host, slot).map(|s| (slot, s)))
        .filter(|(_, s)| in_sources(host, s) && get_air(s) > 0)
        .collect();
    all.sort_by_key(|(_, s)| get_air(s));
    all
}

/// A player (including a LAN guest) must use the player journal path. Native
/// `ItemPlace::Equipment` journals mobs/stands, not a player or the Ender Dragon.
fn armor_place(player: PlayerRef, slot: EquipmentSlot) -> Option<ItemPlace> {
    let slot = match slot {
        EquipmentSlot::Feet => 100,
        EquipmentSlot::Legs => 101,
        EquipmentSlot::Chest => 102,
        EquipmentSlot::Head => 103,
        _ => return None,
    };
    Some(ItemPlace::PlayerSlot {
        player: player.uuid(),
        slot,
    })
}

/// Compare the full saved snapshot, not just vanilla stack equality: the latter is
/// intentionally blind to Horizon's persisted stack/child identities.
fn edit_air(host: &mut dyn ServerHost, place: &ItemPlace, expected: &Stack, debit: i32) -> Option<(i32, i32, i32)> {
    if debit <= 0 || host.transaction_lifecycle() != mod_api::TransactionLifecycle::None {
        return None;
    }
    let before = expected.to_saved_nbt(host)?;
    let max = max_air(expected);
    let left = air::read_stack(expected)?.min(max);
    if left <= 0 {
        return None;
    }
    let new_air = left.saturating_sub(debit).max(0);
    let mut receipt = expected.clone();
    if !air::store(&mut receipt, new_air) {
        return None;
    }
    let after = receipt.to_saved_nbt(host)?;
    host.transaction(|h, tx| {
        let live = place.stack(h).ok_or(())?;
        if live.to_saved_nbt(h).as_ref() != Some(&before) {
            return Err(());
        }
        // Edit the live copy supplied by the host; do not swap equipment or recreate its stack.
        if !place.edit(h, tx, |live| {
            let _ = air::store(live, new_air);
        }) {
            return Err(());
        }
        let live = place.stack(h).ok_or(())?;
        if live.to_saved_nbt(h).as_ref() != Some(&after) {
            return Err(());
        }
        Ok((left, new_air, max))
    })
    .ok()
}

pub(crate) fn consume_air(
    host: &mut dyn ServerHost,
    player: Option<PlayerRef>,
    living: LivingRef,
    slot: EquipmentSlot,
    stack: ItemStack,
    debit: i32,
) -> bool {
    let place = if let Some(player) = player {
        if player.entity() != living.entity() || host.player(player.uuid()) != Some(player) {
            return false;
        }
        let Some(place) = armor_place(player, slot) else {
            return false;
        };
        place
    } else {
        if !ARMOR.contains(&slot) {
            return false;
        }
        let Some(kind) = living.entity().kind(host) else {
            return false;
        };
        // The dragon is handled separately in game's editor but is not in the native journal.
        let id = kind.id(host);
        if id.is_empty() || matches!(&*id, "minecraft:player" | "minecraft:ender_dragon") {
            return false;
        }
        ItemPlace::Equipment {
            entity: living.id(),
            slot,
        }
    };
    let Some((left, new_air, max)) = edit_air(host, &place, &stack, debit) else {
        return false;
    };
    if let Some(player) = player {
        send_warning(host, player, left as f32, new_air as f32, max as f32 / 10.0);
        send_warning(host, player, left as f32, new_air as f32, 1.0);
    }
    true
}

fn send_warning(host: &mut dyn ServerHost, player: PlayerRef, air: f32, new_air: f32, threshold: f32) {
    if new_air > threshold || air <= threshold {
        return;
    }
    let depleted = threshold == 1.0;
    let ent = player.entity();
    if let (Some(level), Some(pos)) = (ent.level(&*host), ent.position(&*host)) {
        let at = [pos[0].floor() + 0.5, pos[1].floor() + 0.5, pos[2].floor() + 0.5];
        // `AllSoundEvents.DENY` — нотный бас с высотой ×0.5.
        let _ = level.play_sound(host, "create:deny", at, mod_api::SoundSource::Players, 1.0, 1.25 * 0.5);
        let _ = level.play_sound(host, "create:steam", at, mod_api::SoundSource::Neutral, 0.5, 0.5);
    }
    let who = crate::create::uuid_text(player.uuid());
    let (color, key) = if depleted { ("red", "create.backtank.depleted") } else { ("gold", "create.backtank.low") };
    let cmds = [
        format!("title {who} times 10 40 10"),
        format!("title {who} subtitle [{{\"text\":\"\u{26A0} \",\"color\":\"{color}\"}},{{\"translate\":\"{key}\",\"color\":\"gray\"}}]"),
        format!("title {who} title \"\""),
    ];
    for c in cmds {
        let _ = host.commands().run_command(&c);
    }
}

/// `BacktankUtil.canAbsorbDamage`: творческий режим и `usesPerTank == 0` не тратят ничего;
/// иначе списывается воздух из самого пустого баллона.
pub(crate) fn can_absorb_damage(host: &mut dyn ServerHost, player: PlayerRef, uses_per_tank: i32) -> bool {
    if uses_per_tank == 0 {
        return true;
    }
    if player.is_creative(&*host) == Some(true) {
        return true;
    }
    let living = LivingRef::new(player.entity());
    let mut tanks = all_with_air(&*host, living);
    if tanks.is_empty() {
        return false;
    }
    let cost = (cfg::AIR_IN_BACKTANK.get() / uses_per_tank).max(1);
    let (slot, stack) = tanks.remove(0);
    consume_air(host, Some(player), living, slot, stack, cost)
}

/// Полоса воздуха баллона (`BacktankItem.getBarWidth` / `getBarColor`).
pub(crate) fn tank_bar(stack: &ItemStack) -> (i32, u32) {
    // `getRemainingAir` — значение компонента без ограничения.
    let raw = air::read_stack(stack).unwrap_or(0);
    let width = (13.0 * (raw as f32 / max_air(stack) as f32).clamp(0.0, 1.0)).round() as i32;
    (width, 0xEFEFEF)
}

/// `BacktankUtil.isBarVisible` / `getBarWidth` / `getBarColor` для инструмента на воздухе:
/// `None` — полоса скрыта.
pub(crate) fn tool_bar(host: &dyn mod_api::ClientHost, stack: &ItemStack, uses_per_tank: i32, vanilla: Option<(i32, u32)>) -> Option<(i32, u32)> {
    if uses_per_tank == 0 {
        return None;
    }
    let player = host.local_player()?;
    let tanks = all_with_air(host, LivingRef::new(player.entity()));
    if tanks.is_empty() {
        return vanilla;
    }
    let _ = stack;
    if tanks.len() == 1 {
        return Some(tank_bar(&tanks[0].1));
    }
    let sum: i32 = tanks.iter().map(|(_, s)| tank_bar(s).0).sum();
    Some(((sum as f32 / tanks.len() as f32).round() as i32, tank_bar(&tanks[0].1).1))
}

// ───────────────────────── блок баллона ─────────────────────────
// Перенос `BacktankBlock`, `BacktankBlockEntity`, `BacktankRenderer` и
// `BacktankItem.BacktankBlockItem` из Create 6.0.10 (MIT).

use crate::{kinetics, level_of, plot};
use mod_api::{ClientHost, Compound, Host, ItemStack as Stack, LevelRef};
use rapier3d_f64::glamx::{DVec3, IVec3};
use std::collections::HashMap;
use std::sync::Mutex;

pub(crate) const COPPER: &str = "create:copper_backtank";
pub(crate) const NETHERITE: &str = "create:netherite_backtank";
/// Данные блок-сущности (`BacktankBlockEntity.write`).
const KEY: &str = "PbBacktank";

pub(crate) fn is_tank(block: &str) -> bool {
    block == COPPER || block == NETHERITE
}

/// `BacktankUtil.maxAir(int capacityEnchantLevel)`.
fn max_air_level(capacity: i32) -> i32 {
    cfg::AIR_IN_BACKTANK.get() + cfg::ENCHANTED_BACKTANK_CAPACITY.get() * capacity
}

/// `ComparatorUtil.fractionToRedstoneLevel`.
fn redstone_level(frac: f64) -> i32 {
    (frac * 14.0 + if frac > 0.0 { 1.0 } else { 0.0 }).clamp(0.0, 15.0).floor() as i32
}

#[derive(Default, Clone)]
struct Tank {
    air: i32,
    timer: i32,
    capacity: i32,
    components: Compound,
}

impl Tank {
    fn comparator(&self) -> i32 {
        redstone_level(self.air as f64 / max_air_level(self.capacity) as f64)
    }
}

fn int_of(c: &Compound, k: &str) -> i32 {
    c.get(&k.into()).and_then(int).unwrap_or(0)
}

fn load(nbt: &Compound) -> Tank {
    let Some(Tag::Compound(c)) = nbt.get(&KEY.into()) else { return Tank::default() };
    let components = match c.get(&"Components".into()) {
        Some(Tag::Compound(p)) => p.clone(),
        _ => Compound::new(),
    };
    Tank { air: int_of(c, "Air"), timer: int_of(c, "Timer"), capacity: int_of(c, "CapacityEnchantment"), components }
}

/// A fresh unconfigured BE may have no port data. Do not turn a malformed saved
/// amount, missing Components, or an unconverted original BE into "empty".
fn saved_tank(nbt: &Compound) -> Option<Tank> {
    match nbt.get(&KEY.into()) {
        Some(Tag::Compound(t))
            if matches!(t.get(&"Air".into()), Some(Tag::Int(n)) if *n >= 0)
                && matches!(t.get(&"Components".into()), Some(Tag::Compound(_))) =>
        {
            Some(load(nbt))
        }
        None if !["Air", "Timer", "CapacityEnchantment", "Components"]
            .iter()
            .any(|k| nbt.contains_key(&(*k).into())) =>
        {
            Some(Tank::default())
        }
        _ => None,
    }
}

fn save(t: &Tank) -> Compound {
    let mut c = Compound::new();
    c.insert("Air".into(), Tag::Int(t.air));
    c.insert("Timer".into(), Tag::Int(t.timer));
    c.insert("CapacityEnchantment".into(), Tag::Int(t.capacity));
    c.insert("Components".into(), Tag::Compound(t.components.clone()));
    c
}

/// Сила сигнала компаратора по клетке (её читает `analog_output`, у которого нет блок-сущности).
static COMPARATOR: Mutex<Option<HashMap<(String, IVec3), i32>>> = Mutex::new(None);

fn comparators<R>(f: impl FnOnce(&mut HashMap<(String, IVec3), i32>) -> R) -> R {
    f(COMPARATOR.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new))
}

pub(crate) fn clear_server() {
    *COMPARATOR.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// `BacktankBlock.getAnalogOutputSignal`.
pub(crate) fn analog_output(dim: &str, pos: IVec3) -> i32 {
    comparators(|m| m.get(&(dim.to_owned(), pos)).copied()).unwrap_or(0)
}

/// `HorizontalKineticBlock.getStateForPlacement`: лицом к игроку; вода — `waterlogged`.
pub(crate) fn placement(level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<mod_api::BlockState>> {
    let name = level.state_string(e.state)?;
    if !is_tank(kinetics::block_of(&name)) {
        return None;
    }
    // `Direction.fromYRot`: 0 — юг, 1 — запад, 2 — север, 3 — восток; ставим противоположную.
    let i = ((e.context.yaw as f64 / 90.0 + 0.5).floor() as i64).rem_euclid(4);
    let facing = ["north", "east", "south", "west"][i as usize];
    // Образец `heavy_core` уже ставит `waterlogged` по воде в клетке.
    let block = kinetics::block_of(&name);
    let wet = kinetics::prop(&name, "waterlogged").unwrap_or("false");
    Some(level.block_state_id(&format!("{block}[facing={facing},waterlogged={wet}]")))
}

/// Уровень чар `create:capacity` у стопки (`stack.getEnchantmentLevel(CAPACITY)`).
pub(crate) fn capacity_of(stack: &ItemStack) -> i32 {
    capacity_level(stack)
}

/// `BacktankBlock.setPlacedBy`: уровень чар, воздух и компоненты стопки.
pub(crate) fn placed(host: &mut dyn ServerHost, e: &mut mod_api::OnBlockPlacedByEvent<'_>) {
    let Some(s) = host.block_state_string(e.state) else { return };
    if !is_tank(kinetics::block_of(&s)) {
        return;
    }
    let dim = host.dimension().to_owned();
    let Some(level) = level_of(&*host, &dim) else { return };
    let mut t = Tank { capacity: capacity_of(e.stack), ..Tank::default() };
    t.air = air::read_stack(e.stack).unwrap_or(0);
    if let Some(c) = e.stack.components() {
        t.components = c.as_nbt().clone();
    }
    if let Some(n) = e.stack.damage_component() {
        t.components.insert("minecraft:damage".into(), i32::try_from(n).map_or_else(|_| Tag::Long(i64::from(n)), Tag::Int));
    }
    let pos = IVec3::from_array(e.pos);
    comparators(|m| m.insert((dim.clone(), pos), t.comparator()));
    let mut data = Compound::new();
    data.insert(KEY.into(), Tag::Compound(save(&t)));
    if let Some(player) = e.placer {
        crate::advancements::set_owner(&mut data, player);
    }
    if let Some(be) = host.block_entity(level, e.pos) {
        let _ = be.merge_data(host, data);
    }
    // `setAirLevel` → `sendData`.
    host.block_entity_sync(e.pos);
}

/// `BacktankBlockEntity.tick` на сервере.
pub(crate) fn be_tick(host: &mut dyn ServerHost, dim: &str, level: LevelRef, pos: IVec3, state: &str, nbt: &mut Compound) -> bool {
    let Some(mut t) = saved_tank(nbt) else { return false; };
    if air::read(Some(&t.components)).is_none() { return false; }
    comparators(|m| m.insert((dim.to_owned(), pos), t.comparator()));
    let speed = crate::mech::speed_at(dim, pos);
    // BacktankBlockEntity.onSpeedChanged awards before the ordinary
    // fill/waterlog checks. It doesn't award merely because air was saved.
    const PREVIOUS_SPEED: &str = "PbAdvLastSpeed";
    let last_speed = match nbt.get(&PREVIOUS_SPEED.into()) {
        Some(Tag::Double(speed)) => f64::from_bits(*speed),
        _ => 0.,
    };
    let speed_changed = last_speed != speed;
    if speed_changed {
        nbt.insert(PREVIOUS_SPEED.into(), Tag::Double(speed.to_bits()));
        if speed != 0. && !plot::in_area(pos.x, pos.z) {
            crate::advancements::owned_event(host, level, nbt, crate::advancements::Builtin::Backtank);
        }
    }
    if speed == 0.0 || kinetics::prop(state, "waterlogged") == Some("true") {
        return speed_changed;
    }
    if t.timer > 0 {
        t.timer -= 1;
        nbt.insert(KEY.into(), Tag::Compound(save(&t)));
        return true;
    }
    let max = max_air_level(t.capacity);
    if t.air == max {
        return speed_changed;
    }
    let prev = t.comparator();
    let abs = speed.abs() as f32;
    let increment = ((abs as i32 - 100) / 20).clamp(1, 5);
    t.air = max.min(t.air + increment);
    let now = t.comparator();
    comparators(|m| m.insert((dim.to_owned(), pos), now));
    if now != prev
        && let Some(id) = level.block_state(&*host, pos.to_array())
    {
        let _ = level.update_neighbors(host, pos.to_array(), id, mod_api::NeighbourUpdate::OutputSignal);
    }
    t.timer = ((128.0 - abs / 5.0) as i32 - 108).clamp(0, 20);
    nbt.insert(KEY.into(), Tag::Compound(save(&t)));
    if t.air == max {
        host.block_entity_sync(pos.to_array());
    }
    true
}

/// Клиенту: воздух и уровень чар (для частиц и эффекта заполнения).
pub(crate) fn update_tag(nbt: &Compound) -> Option<Compound> {
    let Tag::Compound(full) = nbt.get(&KEY.into())? else { return None };
    let mut view = Compound::new();
    for k in ["Air", "CapacityEnchantment"] {
        if let Some(v) = full.get(&k.into()) {
            view.insert(k.into(), v.clone());
        }
    }
    let mut c = Compound::new();
    c.insert(KEY.into(), Tag::Compound(view));
    Some(c)
}

/// Воздух, который клиент видел в прошлый тик (`read`: `prev`).
static CLIENT_AIR: Mutex<Option<HashMap<IVec3, i32>>> = Mutex::new(None);
static AIR_SLOW: std::sync::OnceLock<mod_api::ParticleKey> = std::sync::OnceLock::new();
static SPIT: std::sync::OnceLock<mod_api::ParticleKey> = std::sync::OnceLock::new();

pub(crate) fn clear_client() {
    *CLIENT_AIR.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// `BacktankBlockEntity.tick` на клиенте (частицы `AirParticleData(1, .05)`) и `read`
/// (`playFilledEffect`, когда пришёл полный баллон).
pub(crate) fn client_tick(host: &mut dyn ClientHost, pos: IVec3, state: &str, nbt: &Compound) {
    let t = load(nbt);
    let max = max_air_level(t.capacity);
    let prev = CLIENT_AIR.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).insert(pos, t.air);
    if let Some(prev) = prev
        && prev != 0
        && prev != t.air
        && t.air == max
    {
        filled_effect(host, pos);
    }
    if kinetics::world_speed(pos) == 0.0 || kinetics::prop(state, "waterlogged") == Some("true") {
        return;
    }
    if t.air == max {
        return;
    }
    // Таймер клиенту не приходит; частицы — каждый тик, когда таймер пуст. Таймер Create
    // идёт и на клиенте (`airLevelTimer` из пакета), считаем его так же по скорости.
    let abs = kinetics::world_speed(pos).abs();
    let period = ((128.0 - abs / 5.0) as i32 - 108).clamp(0, 20) + 1;
    let tick = host.local_player().and_then(|p| p.entity().level(&*host)).and_then(|l| l.game_time(&*host)).unwrap_or(0);
    if tick.rem_euclid(period as i64) != 0 {
        return;
    }
    let center = pos.as_dvec3() + 0.5;
    let v = crate::potato::offset_randomly(center, 0.65);
    let m = center - v;
    if let Some(&k) = AIR_SLOW.get() {
        host.add_particle(&mod_api::ParticleOptions::simple(k), v.to_array(), m.to_array());
    }
}

/// `BacktankBlockEntity.playFilledEffect`.
fn filled_effect(host: &mut dyn ClientHost, pos: IVec3) {
    let base = pos.as_dvec3() + 0.5;
    // `AllSoundEvents.CONFIRM.playAt(level, pos, 0.4f, 1, true)`.
    let snd = mod_api::SoundPlay::at("create:confirm", mod_api::SoundSource::Blocks, base.to_array()).with_volume(0.4).with_pitch(1.0);
    let _ = host.play_local_sound(&snd, 0);
    let Some(&k) = SPIT.get() else { return };
    for i in (0..360).step_by(10) {
        let m = crate::factory::rotate(DVec3::new(0.25, 0.1, 0.0), i as f64, 1);
        let v = base + m.normalize() * 0.25;
        host.add_particle(&mod_api::ParticleOptions::simple(k), v.to_array(), m.to_array());
    }
}

/// `BacktankRenderer.renderSafe`: вход вала крутится вокруг Y, шестерни — вокруг своей оси.
pub(crate) fn render(draw: &mut dyn mod_api::BlockEntityDrawContext, state: &str, speed: f32, phase: f32) {
    let netherite = kinetics::block_of(state) == NETHERITE;
    let metal = if netherite { "netherite" } else { "copper" };
    // `KineticBlockEntityRenderer`: `getRotatedModel` — вход вала по оси вращения (Y).
    crate::create::spin(draw, [0.0, 1.0, 0.0], [0.5; 3], speed * 0.3, phase);
    crate::create::draw_model(draw, &format!("create:block/{metal}_backtank/block_shaft_input"), &[], None);
    draw.still();
    let facing = kinetics::prop(state, "facing").unwrap_or("north");
    let f = match facing {
        "south" => IVec3::Z,
        "west" => IVec3::NEG_X,
        "east" => IVec3::X,
        _ => IVec3::NEG_Z,
    };
    draw.push();
    draw.rotate_about([0.0, 1.0, 0.0], 180.0 + crate::transport::horizontal_angle(f), [0.5; 3]);
    // `rotate(speed / 4 * renderTime % 360, EAST)` около (0, 6.5, 11)/16.
    crate::create::spin(draw, [1.0, 0.0, 0.0], [0.5, 6.5 / 16.0, 11.0 / 16.0], speed / 4.0, 0.0);
    crate::create::draw_model(draw, &format!("create:block/{metal}_backtank/block_cogs"), &[], None);
    draw.still();
    draw.pop();
}

/// `BacktankBlock.useItemOn`: забирают ли баллон в слот груди. Общее условие сервера и
/// клиента (`clicks.rs`).
pub(crate) fn pickup_takes(state: &str, sneaking: bool, main_is_block_item: bool, chest_empty: bool) -> bool {
    is_tank(kinetics::block_of(state)) && !sneaking && !main_is_block_item && chest_empty
}

/// Предмет основной руки — блок (`instanceof BlockItem`); у баллонов это броня, не блок.
pub(crate) fn main_is_block_item(host: &dyn Host, stack: Option<&ItemStack>) -> bool {
    stack.is_some_and(|s| s.count() > 0 && host.item_block(s.item()).is_some() && !is_tank_item(&s.item().id(host)))
}

pub(crate) fn is_tank_item(id: &str) -> bool {
    id == COPPER || id == NETHERITE
}

/// Клиент: та же проверка для предсказания клика.
pub(crate) fn client_takes(host: &dyn ClientHost, state: &str, sneaking: bool) -> bool {
    let Some(player) = host.local_player() else { return false };
    let living = LivingRef::new(player.entity());
    let main = living.equipment(host, EquipmentSlot::MainHand);
    let chest = living.equipment(host, EquipmentSlot::Chest).filter(|s| s.count() > 0);
    pickup_takes(state, sneaking, main_is_block_item(host, main.as_ref()), chest.is_none())
}

/// `BacktankBlock.getCloneItemStack`: баллон с компонентами блок-сущности и её воздухом.
fn clone_stack(host: &dyn Host, block: &str, t: &Tank) -> Option<Stack> {
    let mut stack = crate::sawing::stack_of(host, block, 1)?;
    air::restore(&mut stack, &t.components, t.air).then_some(stack)
}

/// `BacktankBlock.useItemOn` на сервере.
pub(crate) fn click(host: &mut dyn ServerHost, click: &mod_api::BlockClick<'_>, state: &str) -> Option<mod_api::InteractionResult> {
    let player = host.player(click.player)?;
    let ent = player.entity();
    let living = LivingRef::new(ent);
    let sneaking = ent.is_shift_key_down(&*host).unwrap_or(false);
    let main = living.equipment(&*host, EquipmentSlot::MainHand);
    let chest_empty = living.equipment(&*host, EquipmentSlot::Chest).is_none_or(|s| s.count() == 0);
    if !pickup_takes(state, sneaking, main_is_block_item(&*host, main.as_ref()), chest_empty) {
        return None;
    }
    let level = ent.level(&*host)?;
    let pos = IVec3::from_array(click.pos);
    let Some(t) = host.block_entity(level, click.pos).and_then(|b| b.data(&*host)).and_then(|d| saved_tank(&d)) else {
        return Some(mod_api::InteractionResult::Fail);
    };
    let block = kinetics::block_of(state).to_owned();
    let stack = clone_stack(&*host, &block, &t)?;
    let at = (pos.as_dvec3() + 0.5).to_array();
    let _ = level.play_sound(host, "minecraft:entity.item.pickup", at, mod_api::SoundSource::Players, 0.75, 1.0);
    let _ = living.set_equipment(host, EquipmentSlot::Chest, Some(stack));
    let _ = level.destroy_block(host, click.pos, false, None, false);
    let dim = level.dimension().id(&*host).unwrap_or_default();
    comparators(|m| m.remove(&(dim, pos)));
    Some(mod_api::InteractionResult::Success)
}

/// Лут (`BuilderTransformers.backtank` + `BacktankBlock.getDrops`): воздух блок-сущности
/// (`CopyComponentsFunction` с `BACKTANK_AIR`) и её компоненты без воздуха.
pub(crate) fn loot(host: &mut dyn ServerHost, e: &mut mod_api::LootDropsEvent<'_>) {
    let Some((at, state)) = e.context.block else { return };
    let Some(s) = host.block_state_string(state) else { return };
    if !is_tank(kinetics::block_of(&s)) {
        return;
    }
    let Some(level) = level_of(&*host, e.context.dimension) else { return };
    let Some(data) = host.block_entity(level, at).and_then(|b| b.data(&*host)) else { return };
    let Some(t) = saved_tank(&data) else { return };
    for item in e.drops.iter_mut() {
        if !is_tank_item(&item.item().id(&*host)) {
            continue;
        }
        // Does not create drops or claim the post-drop event exposes the removed block entity.
        let _ = air::restore(item, &t.components, t.air);
    }
}

/// Предмет баллона (`BacktankItem`): установка блока с воздухом и полоса воздуха.
struct TankItem;

#[mod_api::horizon_part]
impl mod_api::ItemPart for TankItem {
    fn on_block_placed_by(&self, host: &mut dyn ServerHost, e: &mut mod_api::OnBlockPlacedByEvent<'_>) {
        placed(host, e);
    }

    /// `isBarVisible` — всегда; ширина и цвет — запас воздуха.
    fn item_bar(&self, _host: &dyn ClientHost, e: &mut mod_api::ItemBarEvent<'_>) {
        *e.bar = Some(tank_bar(e.stack));
    }
}

pub(crate) fn register(r: &mut dyn mod_api::Registrar) {
    for id in [COPPER, NETHERITE] {
        let key = r.item_key(id);
        r.item_part(key, TankItem);
    }
    let _ = AIR_SLOW.set(r.particle_key("physblock:air_slow"));
    let _ = SPIT.set(r.particle_key("minecraft:spit"));
}
