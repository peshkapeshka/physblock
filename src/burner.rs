//! Create (MIT) — BlazeBurnerHandler.onThrowableImpact.
//! Create (MIT) — AllArmInteractionPointTypes.BlazeBurnerPoint, BlazeBurnerBlock.tryInsert.
//! Горелка всполоха Create (`create:blaze_burner`, `create:lit_blaze_burner`). Порт (Create, MIT):
//! `BlazeBurnerBlock` (уровни нагрева, клики: очки, огниво, топливо, сигнал компаратору,
//! свет), `BlazeBurnerBlockEntity` (топливо `NORMAL`/`SPECIAL`, `MAX_HEAT_CAPACITY`,
//! `INSERTION_THRESHOLD`, творческий торт, голова следит за игроком, частицы),
//! `BlazeBurnerRenderer.renderShared` (всполох, очки, шляпа кладовщика, стержни, прокручиваемое
//! пламя), `BlazeBurnerBlockItem` (пустая горелка ловит всполоха), `LitBlazeBurnerBlock`
//! (лопата гасит, песок душ — синее пламя), `HeatCondition.testBlazeBurner` (в `processing.rs`).

use super::*;
use mod_api::{
    BlockEntityPart, BlockEntitySubmitEvent, BlockEntityTickEvent, BlockEntityTickReply, BlockEntityTicksEvent, BlockPart, Compound, HostSide, InteractionResult,
    ItemStack, ParticleKey, ParticleOptions, PlayerRef, Tag,
};
use std::collections::HashMap;
use std::sync::OnceLock;

pub(crate) const BURNER: &str = "create:blaze_burner";
pub(crate) const LIT: &str = "create:lit_blaze_burner";
pub(crate) const EMPTY: &str = "create:empty_blaze_burner";
const CREATIVE_CAKE: &str = "create:creative_blaze_cake";

/// `BlazeBurnerBlockEntity.MAX_HEAT_CAPACITY`, `INSERTION_THRESHOLD`.
const MAX_HEAT: i32 = 10000;
const INSERTION_THRESHOLD: i32 = 500;

/// `HeatLevel`.
const HEAT: [&str; 5] = ["none", "smouldering", "fading", "kindled", "seething"];
pub(crate) const NONE: u8 = 0;
pub(crate) const SMOULDERING: u8 = 1;
const FADING: u8 = 2;
const KINDLED: u8 = 3;
const SEETHING: u8 = 4;

/// `FuelType`.
const FUEL_NONE: i32 = 0;
const FUEL_NORMAL: i32 = 1;
const FUEL_SPECIAL: i32 = 2;

pub(crate) const MODELS: [&str; 11] = [
    "create:block/blaze_burner/blaze/inert",
    "create:block/blaze_burner/blaze/idle",
    "create:block/blaze_burner/blaze/active",
    "create:block/blaze_burner/blaze/super",
    "create:block/blaze_burner/blaze/super_active",
    "create:block/blaze_burner/goggles",
    "create:block/blaze_burner/goggles_small",
    "create:block/blaze_burner/flame",
    "create:block/blaze_burner/rods_small",
    "create:block/blaze_burner/rods_large",
    "create:block/blaze_burner/superheated_rods_small",
];
const SUPER_RODS_2: &str = "create:block/blaze_burner/superheated_rods_large";
use crate::addons::crafts::{LIQUID_BURNER, LIQUID_HAT, LIQUID_HAT_CANS, STRAW};
const LOGISTICS_HAT: &str = "create:entity/logistics_hat";
pub(crate) const TRAIN_HAT: &str = "create:entity/train_hat";
pub(crate) const BLAZE_LIGHT: u32 = 0xf0_f0;

mod liquid;
mod mounted;
pub(crate) use mounted::{client_tick as tick_mounted, extra as mounted_extra, parts as mounted_parts};


/// A blaze burner, or the liquid one of Crafts & Additions.
pub(crate) fn is_burner(block: &str) -> bool {
    block == BURNER || block == LIQUID_BURNER
}

/// `BasinBlockEntity.getHeatLevelOf` для состояния блока под чашей: 0 … 4.
pub(crate) fn heat_of(state: &str) -> u8 {
    if !is_burner(kinetics::block_of(state)) {
        return NONE;
    }
    kinetics::prop(state, "blaze").and_then(|h| HEAT.iter().position(|x| *x == h)).unwrap_or(0) as u8
}

fn with_heat(state: &str, h: u8) -> String {
    crate::plotsrv::with_prop(state, "blaze", HEAT[h as usize])
}

// ───────────────────────── данные ─────────────────────────

#[derive(Clone, Default)]
struct Fuel {
    fuel: i32,
    burn: i32,
    creative: bool,
    goggles: bool,
}

impl Fuel {
    fn read(c: &Compound) -> Self {
        let int = |k: &str| match c.get(&k.into()) {
            Some(Tag::Int(v)) => *v,
            Some(Tag::Byte(v)) => *v as i32,
            _ => 0,
        };
        Fuel { fuel: int("fuelLevel").clamp(0, 2), burn: int("burnTimeRemaining"), creative: int("isCreative") != 0, goggles: int("Goggles") != 0 }
    }

    /// `write`; `merge_data` не удаляет ключи, поэтому флаги пишутся всегда.
    fn write(&self, c: &mut Compound) {
        c.insert("fuelLevel".into(), Tag::Int(self.fuel));
        c.insert("burnTimeRemaining".into(), Tag::Int(self.burn));
        c.insert("isCreative".into(), Tag::Byte(self.creative as i8));
        c.insert("Goggles".into(), Tag::Byte(self.goggles as i8));
    }

    /// `getHeatLevel`.
    fn heat(&self) -> u8 {
        match self.fuel {
            FUEL_SPECIAL => SEETHING,
            FUEL_NORMAL if (self.burn as f64 / MAX_HEAT as f64) < 0.0125 => FADING,
            FUEL_NORMAL => KINDLED,
            _ => SMOULDERING,
        }
    }
}

fn fuel_at(host: &dyn Host, level: LevelRef, pos: IVec3) -> Fuel {
    host.block_entity(level, pos.to_array()).and_then(|b| b.data(host)).map(|d| Fuel::read(&d)).unwrap_or_default()
}

fn save(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, f: &Fuel) {
    let Some(be) = host.block_entity(level, pos.to_array()) else { return };
    let mut c = Compound::new();
    f.write(&mut c);
    let _ = be.merge_data(host, c);
    host.block_entity_sync(pos.to_array());
}

fn set_state(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, s: &str) {
    if let Some(id) = host.block_state_id(s) {
        let _ = level.set_block(host, pos.to_array(), id, mod_api::BlockUpdateFlags::CLIENTS | mod_api::BlockUpdateFlags::NEIGHBORS);
    }
}

fn sound(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, s: &str, volume: f32, pitch: f32) {
    crate::sounds::play(host, level, s, (pos.as_dvec3() + 0.5).to_array(), mod_api::SoundSource::Blocks, volume, pitch);
}

/// `playSound`: выстрел всполоха.
fn shoot_sound(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3) {
    let r = crate::fx::rand() as f32;
    let r2 = crate::fx::rand() as f32;
    sound(host, level, pos, "minecraft:entity.blaze.shoot", 0.125 + r * 0.125, 0.75 - r2 * 0.25);
}

// `CreateDataMaps` / `BlazeBurnerFuel.CODEC`, Create 6.0.10-280.
struct BlazeFuelMap(&'static str);
const SUPERHEATED_FUELS: BlazeFuelMap = BlazeFuelMap("create:superheated_blaze_burner_fuels");
const REGULAR_FUELS: BlazeFuelMap = BlazeFuelMap("create:regular_blaze_burner_fuels");
const SPECIAL_FUEL_TAG: &str = "create:blaze_burner_fuel/special";
const REGULAR_FUEL_TAG: &str = "create:blaze_burner_fuel/regular";

impl mod_api::DataMap for BlazeFuelMap {
    type Entry = mod_api::ItemKey;
    type Value = i32;

    fn id(&self) -> &str {
        self.0
    }

    fn decode(&self, data: &Tag) -> Option<i32> {
        let value = match data {
            Tag::Compound(value) => value.get(&"burn_time".into())?,
            value => value,
        };
        // Original codec takes Java Number.intValue before checking positivity.
        // Horizon's data-map JSON bridge supplies Int/Long/Double; a Byte here
        // is a JSON boolean, not a number.
        let ticks = match value {
            Tag::Int(ticks) => *ticks,
            Tag::Long(ticks) => *ticks as i32,
            Tag::Double(bits) => {
                let value = f64::from_bits(*bits);
                if !value.is_finite() {
                    return None;
                }
                (value.trunc() % 4294967296.0) as i64 as i32
            }
            _ => return None,
        };
        (ticks > 0).then_some(ticks)
    }
}

pub(crate) fn superheats(host: &dyn Host, stack: &ItemStack) -> bool {
    stack.item().data(host, &SUPERHEATED_FUELS).ok().flatten().is_some_and(|t| t > 0)
}

pub(crate) fn fuel_data_types(event: &mut mod_api::DataMapTypesEvent<'_>) {
    use mod_api::DataMap;
    event
        .types
        .extend([SUPERHEATED_FUELS.ty(), REGULAR_FUELS.ty()]);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FuelLookup {
    SuperheatedMap,
    RegularMap,
    SpecialTag,
    Vanilla,
    RegularTag,
}

fn resolve_fuel(mut get: impl FnMut(FuelLookup) -> Option<i32>) -> Option<(i32, i32)> {
    [
        (FuelLookup::SuperheatedMap, FUEL_SPECIAL),
        (FuelLookup::RegularMap, FUEL_NORMAL),
        (FuelLookup::SpecialTag, FUEL_SPECIAL),
        (FuelLookup::Vanilla, FUEL_NORMAL),
        (FuelLookup::RegularTag, FUEL_NORMAL),
    ]
    .into_iter()
    .find_map(|(source, fuel)| {
        get(source)
            .filter(|ticks| *ticks > 0)
            .map(|ticks| (fuel, ticks))
    })
}

/// `tryUpdateFuel`: подходит ли топливо и новое время горения (`forceOverflow` — от игрока).
fn try_update_fuel(
    host: &dyn Host,
    f: &Fuel,
    stack: &ItemStack,
    force_overflow: bool,
    liquid: bool,
) -> Option<(i32, i32)> {
    if f.creative {
        return None;
    }
    let item = stack.item();
    let fuel = resolve_fuel(|source| match source {
        FuelLookup::SuperheatedMap => item.data(host, &SUPERHEATED_FUELS).ok().flatten(),
        FuelLookup::RegularMap => item.data(host, &REGULAR_FUELS).ok().flatten(),
        FuelLookup::SpecialTag => {
            crate::filters::in_tag(host, stack, SPECIAL_FUEL_TAG).then_some(3200)
        }
        FuelLookup::Vanilla => host.item_burn_time(item),
        FuelLookup::RegularTag => {
            crate::filters::in_tag(host, stack, REGULAR_FUEL_TAG).then_some(1600)
        }
    })?;
    if liquid { liquid::merged(f, fuel, force_overflow) } else { merge_fuel(f, fuel, force_overflow) }
}

fn merge_fuel(
    f: &Fuel,
    (new_fuel, mut new_burn): (i32, i32),
    force_overflow: bool,
) -> Option<(i32, i32)> {
    if new_fuel < f.fuel {
        return None;
    }
    if new_fuel == f.fuel {
        if f.burn <= INSERTION_THRESHOLD {
            new_burn = new_burn.wrapping_add(f.burn);
        } else if force_overflow && new_fuel == FUEL_NORMAL {
            new_burn = if f.burn < MAX_HEAT {
                f.burn.wrapping_add(new_burn).min(MAX_HEAT)
            } else {
                f.burn
            };
        } else {
            return None;
        }
    }
    Some((new_fuel, new_burn))
}

/// В отличие от игрока, рука добавляет топливо только у порога затухания.
/// Проверка маршрута и фактическая передача повторяют одну и ту же проверку топлива.
pub(crate) fn arm_feed(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, state: &str, stack: &ItemStack, simulate: bool) -> bool {
    if heat_of(state) == NONE || stack.count() == 0 { return false; }
    let f = fuel_at(&*host, level, pos);
    let Some((fuel, burn)) = try_update_fuel(&*host, &f, stack, false, kinetics::block_of(state) == LIQUID_BURNER) else { return false };
    if !simulate {
        update_fuel(host, level, pos, state, Fuel { fuel, burn, ..f });
    }
    true
}

/// `BlazeBurnerBlock.useItemOn`.
fn use_item(host: &mut dyn ServerHost, click: &mod_api::BlockClick<'_>) -> Option<InteractionResult> {
    let p = host.player(click.player)?;
    let level = p.entity().level(&*host)?;
    let pos = IVec3::from_array(click.pos);
    let state = transport::state_at(&*host, level, pos);
    match kinetics::block_of(&state) {
        BURNER | LIQUID_BURNER => {}
        LIT => return use_lit(host, level, pos, &state, p, click),
        _ => return None,
    }
    let liquid = kinetics::block_of(&state) == LIQUID_BURNER;
    let heat = heat_of(&state);
    let stack = click.stack.filter(|s| s.count() > 0);
    let id = stack.map(|s| s.item().id(&*host)).unwrap_or_default();
    if id == STRAW && !liquid && crate::addons::crafts::ADDON.on() {
        set_state(host, level, pos, &liquid::straw(&state));
        if p.is_creative(&*host) != Some(true) {
            let left = stack.and_then(|s| s.clone().shrink(1));
            let _ = mod_api::LivingRef::new(p.entity()).set_hand_item(host, click.hand, left);
        }
        return Some(InteractionResult::Success);
    }
    if id == "create:goggles" && heat != NONE {
        let mut f = fuel_at(&*host, level, pos);
        if f.goggles {
            return None;
        }
        f.goggles = true;
        save(host, level, pos, &f);
        return Some(InteractionResult::Success);
    }
    // `stockKeeper`: горелка у складского тикера — открыть его окно.
    if heat != NONE && !liquid && let Some(ticker) = stock_ticker(&*host, level, pos) {
        crate::stockticker::open_at(p, level, ticker, &*host);
        return Some(InteractionResult::Success);
    }
    if stack.is_none() && heat != NONE {
        let mut f = fuel_at(&*host, level, pos);
        if !f.goggles {
            return None;
        }
        f.goggles = false;
        save(host, level, pos, &f);
        return Some(InteractionResult::Success);
    }
    let stack = stack?;
    if heat == NONE {
        if id == "minecraft:flint_and_steel" {
            let r = crate::fx::rand() as f32;
            sound(host, level, pos, "minecraft:item.flintandsteel.use", 1.0, r * 0.4 + 0.8);
            hurt(host, p, click.hand);
            set_state(host, level, pos, &format!("{LIT}[flame_type=regular,waterlogged=false]"));
            return Some(InteractionResult::Success);
        }
        return None;
    }
    let creative = p.is_creative(&*host).unwrap_or(false);
    // `tryInsert`.
    if id == CREATIVE_CAKE {
        apply_creative(host, level, pos, &state);
        return Some(InteractionResult::Success);
    }
    let f = fuel_at(&*host, level, pos);
    if !(liquid && liquid::pour(host, level, pos, &f, &id)) {
        let (fuel, burn) = try_update_fuel(&*host, &f, stack, true, liquid)?;
        update_fuel(host, level, pos, &state, Fuel { fuel, burn, ..f });
    }
    if !creative {
        let rest = stack.count() - 1;
        let remainder = host.item_crafting_remainder(stack);
        let living = mod_api::LivingRef::new(p.entity());
        let left = if rest == 0 {
            None
        } else {
            let mut s = stack.clone();
            let _ = s.set_count(rest);
            Some(s)
        };
        let _ = living.set_hand_item(host, click.hand, left.clone());
        if let Some(r) = remainder.filter(|r| r.count() > 0) {
            if left.is_none() {
                let _ = living.set_hand_item(host, click.hand, Some(r));
            } else {
                crate::stockticker::give_back(host, p, r);
            }
        }
    }
    Some(InteractionResult::Success)
}

fn hurt(host: &mut dyn ServerHost, p: PlayerRef, hand: mod_api::Hand) {
    let slot = match hand {
        mod_api::Hand::Main => mod_api::EquipmentSlot::MainHand,
        mod_api::Hand::Off => mod_api::EquipmentSlot::OffHand,
    };
    if !p.is_creative(&*host).unwrap_or(false) {
        let _ = mod_api::LivingRef::new(p.entity()).hurt_and_break(host, slot, 1);
    }
}

fn ambient_sound(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3) {
    let r = crate::fx::rand() as f32;
    let r2 = crate::fx::rand() as f32;
    sound(host, level, pos, "minecraft:entity.blaze.ambient", 0.125 + r * 0.125, 1.15 - r2 * 0.25);
}

/// Новое топливо: звук, состояние, «Огонь разгорелся» (`tryUpdateFuel` без симуляции).
fn update_fuel(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, state: &str, f: Fuel) {
    let prev = heat_of(state);
    save(host, level, pos, &f);
    shoot_sound(host, level, pos);
    let heat = if kinetics::block_of(state) == LIQUID_BURNER { liquid::heat_now(&f) } else { f.heat() };
    if heat != prev {
        set_state(host, level, pos, &with_heat(state, heat));
        ambient_sound(host, level, pos);
    }
    effects(host, level, pos, Effect::Burst(f.fuel == FUEL_SPECIAL));
}

/// `applyCreativeFuel`: каждый торт — следующий уровень (без «угасающего»).
fn apply_creative(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, state: &str) {
    let f = Fuel { fuel: FUEL_NONE, burn: 0, creative: true, goggles: fuel_at(&*host, level, pos).goggles };
    save(host, level, pos, &f);
    // `nextActiveLevel`: 1..4 по кругу.
    let next = |h: u8| h % 4 + 1;
    let mut n = next(heat_of(state));
    shoot_sound(host, level, pos);
    effects(host, level, pos, Effect::Burst(n >= SEETHING));
    if n == FADING {
        n = next(n);
    }
    set_state(host, level, pos, &with_heat(state, n));
}

/// `LitBlazeBurnerBlock.useItemOn`.
fn use_lit(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, state: &str, p: PlayerRef, click: &mod_api::BlockClick<'_>) -> Option<InteractionResult> {
    let stack = click.stack.filter(|s| s.count() > 0)?;
    let id = stack.item().id(&*host);
    if id.ends_with("_shovel") {
        sound(host, level, pos, "minecraft:block.fire.extinguish", 0.5, 2.0);
        hurt(host, p, mod_api::Hand::Main);
        set_state(host, level, pos, &format!("{BURNER}[blaze=none,facing=north,waterlogged=false]"));
        return Some(InteractionResult::Success);
    }
    // `ItemTags.SOUL_FIRE_BASE_BLOCKS`.
    if kinetics::prop(state, "flame_type") == Some("regular") && matches!(id.as_str(), "minecraft:soul_sand" | "minecraft:soul_soil") {
        let r = crate::fx::rand() as f32;
        sound(host, level, pos, "minecraft:block.soul_sand.place", 1.0, r * 0.4 + 0.8);
        set_state(host, level, pos, &crate::plotsrv::with_prop(state, "flame_type", "soul"));
        return Some(InteractionResult::Success);
    }
    None
}

/// `getStockTicker`: тикер на соседней по горизонтали клетке.
fn stock_ticker(host: &dyn Host, level: LevelRef, pos: IVec3) -> Option<IVec3> {
    [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z]
        .into_iter()
        .map(|d| pos + d)
        .find(|q| kinetics::block_of(&transport::state_at(host, level, *q)) == "create:stock_ticker")
}

/// Клики, которые забирает сервер (`clicks.rs`).
pub(crate) fn takes_click(host: &dyn Host, state: &str, held: &str) -> bool {
    let _ = host;
    match kinetics::block_of(state) {
        BURNER | LIQUID_BURNER => {
            let heat = heat_of(state);
            if heat == NONE {
                return held == "minecraft:flint_and_steel" || held == STRAW;
            }
            // Топливо проверить на клиенте нельзя без данных — любой предмет, кроме блоков,
            // уходит серверу; блок в руке клиент поставил бы рядом.
            true
        }
        LIT => held.ends_with("_shovel") || matches!(held, "minecraft:soul_sand" | "minecraft:soul_soil"),
        _ => false,
    }
}

// ───────────────────────── частицы и звуки ─────────────────────────

struct Keys {
    flame: ParticleKey,
    soul: ParticleKey,
    smoke: ParticleKey,
    large_smoke: ParticleKey,
    soul_particle: ParticleKey,
    lava: ParticleKey,
}

static KEYS: OnceLock<Keys> = OnceLock::new();

enum Effect {
    /// `spawnParticleBurst`.
    Burst(bool),
    /// `spawnCaptureEffects`.
    Capture,
}

/// Частицы с сервера (у Create часть их рождает клиент того же клика).
fn effects(host: &mut dyn ServerHost, level: LevelRef, at: IVec3, e: Effect) {
    let Some(k) = KEYS.get() else { return };
    let c = at.as_dvec3() + 0.5;
    match e {
        Effect::Burst(soul) => {
            let o = ParticleOptions::simple(if soul { k.soul } else { k.flame });
            let _ = level.send_particles(host, &o, None, [c.x, c.y + 0.125, c.z], [0.3, 0.06, 0.3], 0.02, 20);
        }
        Effect::Capture => {
            let _ = level.send_particles(host, &ParticleOptions::simple(k.flame), None, c.to_array(), [0.07, 0.07, 0.07], 0.07, 40);
            let _ = level.send_particles(host, &ParticleOptions::simple(k.smoke), None, c.to_array(), [0.3, 0.0, 0.3], 0.02, 40);
        }
    }
}

fn rand_off(r: f64) -> DVec3 {
    let f = || (crate::fx::rand() - 0.5) * 2.0 * r;
    DVec3::new(f(), f(), f())
}

/// `spawnParticles` (клиент, каждый тик).
fn client_particles(host: &mut dyn ClientHost, level: LevelRef, pos: IVec3, heat: u8) {
    let Some(k) = KEYS.get() else { return };
    if heat == NONE {
        return;
    }
    let c = pos.as_dvec3() + 0.5;
    let v = c + rand_off(0.125) * DVec3::new(1.0, 0.0, 1.0);
    if crate::fx::rand() * 4.0 >= 1.0 {
        return;
    }
    let empty = host.block_collision((pos + IVec3::Y).to_array()).is_empty();
    let _ = level;
    if empty || crate::fx::rand() < 1.0 / 8.0 {
        host.add_particle(&ParticleOptions::simple(k.large_smoke), v.to_array(), [0.0; 3]);
    }
    let y_motion = if empty { 0.0625 } else { crate::fx::rand() * 0.0125 };
    let dir = (rand_off(0.5) * DVec3::new(1.0, 0.25, 1.0)).normalize_or_zero();
    let v2 = c + dir * ((if empty { 0.25 } else { 0.5 }) + crate::fx::rand() * 0.125) + DVec3::new(0.0, 0.5, 0.0);
    if heat >= SEETHING {
        host.add_particle(&ParticleOptions::simple(k.soul), v2.to_array(), [0.0, y_motion, 0.0]);
    } else if heat >= FADING {
        host.add_particle(&ParticleOptions::simple(k.flame), v2.to_array(), [0.0, y_motion, 0.0]);
    }
}

/// `animateTick`: треск костра (обычная горелка — с 1/10 на тик отображения).
fn crackle(host: &mut dyn ClientHost, pos: IVec3, volume: f32) {
    let r = crate::fx::rand() as f32;
    let s = mod_api::SoundPlay::at("minecraft:block.campfire.crackle", mod_api::SoundSource::Blocks, (pos.as_dvec3() + 0.5).to_array())
        .with_volume(volume)
        .with_pitch(r * 0.7 + 0.6);
    let _ = host.play_local_sound(&s, 0);
}

/// `LitBlazeBurnerBlock.animateTick`.
fn lit_particles(host: &mut dyn ClientHost, pos: IVec3, soul: bool) {
    let Some(k) = KEYS.get() else { return };
    let side = || if crate::fx::rand() < 0.5 { 1.0 } else { -1.0 };
    let p = pos.as_dvec3();
    let at = [p.x + 0.5 + crate::fx::rand() / 3.0 * side(), p.y + crate::fx::rand() + crate::fx::rand(), p.z + 0.5 + crate::fx::rand() / 3.0 * side()];
    host.add_particle(&ParticleOptions::simple(k.large_smoke), at, [0.0, 0.07, 0.0]);
    if crate::fx::rand() < 0.1 {
        crackle(host, pos, 0.25 + crate::fx::rand() as f32 * 0.25);
    }
    if soul {
        if crate::fx::rand() < 1.0 / 8.0 {
            let at = [p.x + 0.5 + crate::fx::rand() / 4.0 * side(), p.y + 0.3 + crate::fx::rand() / 2.0, p.z + 0.5 + crate::fx::rand() / 4.0 * side()];
            host.add_particle(&ParticleOptions::simple(k.soul_particle), at, [0.0, crate::fx::rand() * 0.04 + 0.04, 0.0]);
        }
        return;
    }
    if crate::fx::rand() < 0.2 {
        host.add_particle(&ParticleOptions::simple(k.lava), (p + 0.5).to_array(), [crate::fx::rand() / 2.0, 5.0e-5, crate::fx::rand() / 2.0]);
    }
}

// ───────────────────────── клиент: голова ─────────────────────────

/// `headAngle`, `headAnimation` (и их значения тиком раньше), `stockKeeper`.
#[derive(Clone, Copy, Default)]
struct Head {
    angle: f32,
    prev_angle: f32,
    anim: f32,
    prev_anim: f32,
    keeper: bool,
    init: bool,
}

impl Head {
    /// `tickAnimation` в сцене Ponder (`isVirtual`): смотрит в точку (−4, −10).
    fn in_scene(p: [i32; 3], lit: bool) -> Self {
        let (dx, dz) = (-4.0 - (p[0] as f32 + 0.5), -10.0 - (p[2] as f32 + 0.5));
        let angle = -dz.atan2(dx).to_degrees() - 90.0;
        let anim = f32::from(lit as u8);
        Self { angle, prev_angle: angle, prev_anim: anim, anim, init: true, ..Self::default() }
    }
}

static HEADS: Mutex<Option<HashMap<IVec3, Head>>> = Mutex::new(None);

fn heads<R>(f: impl FnOnce(&mut HashMap<IVec3, Head>) -> R) -> R {
    let mut g = HEADS.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(HashMap::new))
}

pub(crate) fn clear_client() {
    *HEADS.lock().unwrap_or_else(|e| e.into_inner()) = None;
    mounted::clear();
}

/// `AngleHelper.getShortestAngleDiff`.
fn shortest(from: f32, to: f32) -> f32 {
    let d = (to - from).rem_euclid(360.0);
    if d > 180.0 { d - 360.0 } else { d }
}

/// `Chaser.exp(max)`: шаг `(target − value)·speed`, не больше `max`.
fn chase(v: f32, target: f32, speed: f32, max: f32) -> f32 {
    let step = (target - v) * speed;
    v + step.clamp(-max, max)
}

/// `isValidBlockAbove`: чаша или бак сверху.
fn valid_above(host: &dyn Host, level: LevelRef, pos: IVec3) -> bool {
    let s = transport::state_at(host, level, pos + IVec3::Y);
    matches!(kinetics::block_of(&s), "create:basin" | "create:fluid_tank" | "create:creative_fluid_tank")
}

/// `tickAnimation`.
fn tick_head(host: &dyn ClientHost, level: LevelRef, pos: IVec3, state: &str, h: &mut Head) {
    let facing = transport::facing_vec(state).unwrap_or(IVec3::NEG_Z);
    let rest = (transport::horizontal_angle(facing) + 180.0) % 360.0;
    if !h.init {
        h.angle = rest;
        h.prev_angle = rest;
        h.init = true;
    }
    h.prev_angle = h.angle;
    h.prev_anim = h.anim;
    let active = heat_of(state) >= FADING && valid_above(host, level, pos);
    if !active {
        let mut target = 0.0;
        if let Some(p) = host.local_player().and_then(|p| p.entity().position(host)) {
            let dx = p[0] - (pos.x as f64 + 0.5);
            let dz = p[2] - (pos.z as f64 + 0.5);
            target = (-dz.atan2(dx)).to_degrees() as f32 - 90.0;
        }
        let target = h.angle + shortest(h.angle, target);
        h.angle = chase(h.angle, target, 0.25, 5.0);
    } else {
        let target = h.angle + shortest(h.angle, rest);
        h.angle = chase(h.angle, target, 0.125, f32::MAX);
    }
    h.anim = chase(h.anim, if active { 1.0 } else { 0.0 }, 0.25, 0.25);
}

/// Shared immutable model selection and bobbing from BlazeBurnerRenderer.
/// Mounted callers supply the original different visual heat/animation;
/// neither renderer changes the physical block heat or fuel.
struct BlazeVisual {
    head: &'static str,
    head_y: f32,
    rods: Option<[(&'static str, f32); 2]>,
}
impl BlazeVisual {
    fn at(heat: u8, animation: f32, time: f32, seed: i32) -> Self {
        let block_above = animation > 0.125;
        let render_tick = time + seed as f32 * 16.0;
        let mult = if heat >= FADING { 64.0 } else { 16.0 };
        let wave = |phase: f32| {
            ((render_tick / 16.0 + phase) % std::f32::consts::TAU).sin() / mult
        };
        let head = if heat >= SEETHING {
            if block_above { MODELS[4] } else { MODELS[3] }
        } else if heat >= FADING {
            if block_above && heat >= KINDLED { MODELS[2] } else { MODELS[1] }
        } else {
            MODELS[0]
        };
        let rods = (heat >= FADING).then(|| {
            let (first, second) = if heat == SEETHING {
                (MODELS[10], SUPER_RODS_2)
            } else {
                (MODELS[8], MODELS[9])
            };
            [
                (first, wave(std::f32::consts::PI) + animation + 0.125),
                (second, wave(std::f32::consts::FRAC_PI_2) + animation - 3.0 / 16.0),
            ]
        });
        Self { head, head_y: wave(0.0) - animation * 0.75, rods }
    }
}

fn bob_seed(pos: IVec3) -> i32 {
    (pos.x.wrapping_mul(31).wrapping_add(pos.y).wrapping_mul(31).wrapping_add(pos.z)).rem_euclid(13)
}

// ───────────────────────── части ─────────────────────────

struct Heater;

#[mod_api::horizon_part]
impl BlockEntityPart for Heater {
    fn block_entity_ticks(&self, _host: &dyn Host, e: &mut BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }

    /// `tick` на сервере: горит топливо, уровень нагрева идёт за ним.
    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut BlockEntityTickEvent<'_>) {
        *e.reply = BlockEntityTickReply::Unchanged;
        let dim = host.dimension().to_owned();
        let Some(level) = crate::level_of(&*host, &dim) else { return };
        let pos = IVec3::from_array(e.pos);
        let state = transport::state_at(&*host, level, pos);
        if kinetics::block_of(&state) == LIQUID_BURNER {
            return liquid::tick(host, level, pos, &state, e);
        }
        if kinetics::block_of(&state) != BURNER || heat_of(&state) == NONE {
            return;
        }
        let mut f = Fuel::read(&e.entity.nbt);
        if f.creative {
            return;
        }
        let before = (f.fuel, f.burn);
        if f.burn > 0 {
            f.burn -= 1;
        }
        let mut new_heat = None;
        if f.fuel == FUEL_NORMAL {
            new_heat = Some(f.heat());
        }
        if f.burn <= 0 {
            if f.fuel == FUEL_SPECIAL {
                f.fuel = FUEL_NORMAL;
                f.burn = MAX_HEAT / 2;
            } else {
                f.fuel = FUEL_NONE;
            }
            new_heat = Some(f.heat());
        }
        if (f.fuel, f.burn) != before {
            f.write(&mut e.entity.nbt);
            *e.reply = BlockEntityTickReply::Changed;
        }
        if let Some(h) = new_heat
            && h != heat_of(&state)
        {
            set_state(host, level, pos, &with_heat(&state, h));
            host.block_entity_sync(e.pos);
        }
    }

    fn block_entity_update_tag(&self, e: &mut mod_api::BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let mut c = Compound::new();
        Fuel::read(&e.entity.nbt).write(&mut c);
        liquid::copy_tank(&e.entity.nbt, &mut c);
        Some(c)
    }

    fn block_entity_client_ticks(&self, _host: &dyn ClientHost, e: &mut mod_api::BlockEntityClientTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_client_tick(&self, host: &mut dyn ClientHost, e: &mut mod_api::BlockEntityClientTickEvent<'_>) {
        let Some(level) = host.local_player().and_then(|p| p.entity().level(&*host)) else { return };
        let pos = IVec3::from_array(e.pos);
        let state = transport::state_at(&*host, level, pos);
        match kinetics::block_of(&state) {
            BURNER | LIQUID_BURNER => {
                let heat = heat_of(&state);
                let mut h = heads(|m| m.get(&pos).copied()).unwrap_or_default();
                tick_head(&*host, level, pos, &state, &mut h);
                // `lazyTick` (раз в 10 тиков у Create — здесь каждый тик, дёшево).
                h.keeper = kinetics::block_of(&state) == BURNER && stock_ticker(&*host, level, pos).is_some();
                heads(|m| m.insert(pos, h));
                client_particles(host, level, pos, heat);
                if heat >= SMOULDERING && crate::fx::rand() < 0.1 {
                    crackle(host, pos, 0.5 + crate::fx::rand() as f32);
                }
            }
            LIT => lit_particles(host, pos, kinetics::prop(&state, "flame_type") == Some("soul")),
            _ => {}
        }
    }

    /// `BlazeBurnerRenderer.renderSafe` → `renderShared`.
    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut BlockEntitySubmitEvent<'_>) {
        let Some(level) = host.local_player().and_then(|p| p.entity().level(host)) else { return };
        let pos = IVec3::from_array(e.pos);
        let state = transport::state_at(host, level, pos);
        if !is_burner(kinetics::block_of(&state)) {
            return;
        }
        let liquid = kinetics::block_of(&state) == LIQUID_BURNER;
        let heat = heat_of(&state);
        if heat == NONE {
            return;
        }
        let f = Fuel::read(&e.entity.nbt);
        let h = match crate::ponder::show::at(e.pos) {
            Some((frame, p)) => {
                // `isValidBlockAbove`: пламя выше, если сверху чаша.
                let above = kinetics::block_of(frame.state([p[0], p[1] + 1, p[2]]));
                Head::in_scene(p, heat >= FADING && above == "create:basin")
            }
            None => heads(|m| m.get(&pos).copied()).unwrap_or_default(),
        };
        let draw = &mut *e.draw;
        let pt = draw.partial();
        let lerp = |a: f32, b: f32| a + (b - a) * pt;
        let animation = lerp(h.prev_anim, h.anim) * 0.175;
        let angle = lerp(h.prev_angle, h.prev_angle + shortest(h.prev_angle, h.angle));
        let can_flame = heat >= FADING;
        let block_above = animation > 0.125;
        let time = draw.animation_time() as f32;
        let BlazeVisual { head: blaze, head_y, rods } = BlazeVisual::at(heat, animation, time, bob_seed(pos));
        let model = |draw: &mut dyn mod_api::BlockEntityDrawContext, name: &str, opts: mod_api::TerrainModelOptions<'_>| {
            if let Some(m) = crate::create::model_ref(name) {
                let _ = crate::create::terrain(draw, m, opts);
            }
        };
        let plain = mod_api::TerrainModelOptions::default();
        let old_light = draw.light();
        draw.set_light(BLAZE_LIGHT);
        // Всполох.
        draw.push();
        draw.translate([0.0, head_y, 0.0]);
        draw.rotate_about([0.0, 1.0, 0.0], angle, [0.5, 0.0, 0.5]);
        model(draw, blaze, plain);
        draw.pop();
        if f.goggles {
            let g = if blaze == MODELS[0] { MODELS[6] } else { MODELS[5] };
            draw.push();
            draw.translate([0.0, head_y + 0.5, 0.0]);
            draw.rotate_about([0.0, 1.0, 0.0], angle, [0.5, 0.0, 0.5]);
            model(draw, g, plain);
            draw.pop();
        }
        let train = crate::ponder::show::frame().is_some() && e.entity.nbt.get(&"TrainHat".into()).is_some();
        if h.keeper || train || liquid {
            // Шляпа кладовщика или машиниста.
            draw.push();
            draw.translate([0.0, head_y, 0.0]);
            if blaze == MODELS[0] {
                draw.translate([0.0, 0.5, 0.0]);
                draw.translate([0.5, 0.5, 0.5]);
                draw.scale([0.75; 3]);
                draw.translate([-0.5, -0.5, -0.5]);
            } else {
                draw.translate([0.0, 0.75, 0.0]);
            }
            draw.rotate_about([0.0, 1.0, 0.0], angle + 180.0, [0.5, 0.0, 0.5]);
            draw.translate([0.5, 0.0, 0.5]);
            model(draw, if liquid { LIQUID_HAT } else if train { TRAIN_HAT } else { LOGISTICS_HAT }, plain.with_material(mod_api::TerrainMaterial::CutoutMipped));
            if liquid {
                model(draw, LIQUID_HAT_CANS, plain.with_material(mod_api::TerrainMaterial::CutoutMipped));
            }
            draw.pop();
        }
        if let Some(rods) = rods {
            for (part, y) in rods {
                draw.push();
                draw.translate([0.0, y, 0.0]);
                model(draw, part, plain);
                draw.pop();
            }
        }
        if can_flame && block_above {
            // Пламя: спрайт прокручивается по `blaze_burner_flame_scroll` (вдвое больше).
            let target = if heat == SEETHING { "create:block/blaze_burner_flame_superheated_scroll" } else { "create:block/blaze_burner_flame_scroll" };
            let speed = 1.0 / 32.0 + 1.0 / 64.0 * heat as f32;
            let v = (speed * time).fract() / 2.0;
            let u = (speed * time / 2.0).fract() / 2.0;
            let shift = mod_api::TerrainUvShift::new("create:block/blaze_burner_flame", target, [0.5, 0.5], [u, v]);
            draw.push();
            draw.rotate_about([0.0, 1.0, 0.0], angle, [0.5, 0.0, 0.5]);
            model(draw, MODELS[7], plain.with_material(mod_api::TerrainMaterial::CutoutMipped).with_uv_shift(shift));
            draw.pop();
        }
        draw.set_light(old_light);
    }
}

#[mod_api::horizon_part]
impl BlockPart for Heater {
    /// `getStateForPlacement`: всполох внутри — «тлеет», лицом к игроку.
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<mod_api::BlockState>> {
        let s = level.state_string(e.state)?;
        if kinetics::block_of(&s) != BURNER {
            return None;
        }
        let c = e.context;
        let facing = crate::nixie::name_of(-crate::nixie::horizontal_of(c.yaw));
        let mut new = with_heat(&s, SMOULDERING);
        new = crate::plotsrv::with_prop(&new, "facing", facing);
        new = crate::plotsrv::with_prop(&new, "waterlogged", if crate::fluids::placed_in_water(level, IVec3::new(c.pos.x, c.pos.y, c.pos.z)) { "true" } else { "false" });
        Some(level.block_state_id(&new))
    }

    fn use_item_on(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseItemOnEvent<'_>) -> Option<InteractionResult> {
        use_item(host, e.click)
    }

    fn use_without_item(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        if e.click.hand != mod_api::Hand::Main || e.click.stack.is_some_and(|s| s.count() > 0) {
            return None;
        }
        use_item(host, e.click)
    }

    fn has_analog_output(&self, _level: &dyn mod_api::LevelHost, e: &mut mod_api::HasAnalogOutputEvent) {
        e.output = true;
    }

    /// `getAnalogOutputSignal`: горелка — уровень − 1; с огнём — 1, синий огонь — 2.
    fn analog_output(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::AnalogOutputEvent) {
        let s = level.state_string(e.state).unwrap_or_default();
        e.output = match kinetics::block_of(&s) {
            LIT if kinetics::prop(&s, "flame_type") == Some("soul") => 2,
            LIT => 1,
            _ => (heat_of(&s) as i32 - 1).max(0),
        };
    }
}

// ───────────────────────── предметы ─────────────────────────

/// `BlazeBurnerBlockItem` (пустая горелка): ставит горелку без всполоха, ловит всполоха.
struct EmptyItem;

#[mod_api::horizon_part]
impl mod_api::ItemPart for EmptyItem {
    fn use_on(&self, host: HostSide, e: &mut mod_api::UseOnEvent<'_>) -> Option<InteractionResult> {
        let pos = IVec3::from_array(e.pos);
        match host {
            HostSide::Client(h) => {
                let p = h.local_player()?;
                let level = p.entity().level(&*h)?;
                if kinetics::block_of(&transport::state_at(&*h, level, pos)) == "minecraft:spawner" {
                    return Some(InteractionResult::Success);
                }
                Some(InteractionResult::Success)
            }
            HostSide::Server(h) => {
                let p = h.player(e.player)?;
                let level = p.entity().level(&*h)?;
                if kinetics::block_of(&transport::state_at(&*h, level, pos)) == "minecraft:spawner" && spawner_has_blaze(&*h, level, pos) {
                    effects(h, level, pos, Effect::Capture);
                    capture_sounds(h, level, pos.as_dvec3() + 0.5);
                    give_burner(h, p, e.hand);
                    return Some(InteractionResult::Success);
                }
                place_empty(h, p, e)
            }
        }
    }
}

/// `SpawnerBlockEntity`: в рассаднике всполохи (`BLAZE_BURNER_CAPTURABLE` — всполох).
fn spawner_has_blaze(host: &dyn ServerHost, level: LevelRef, pos: IVec3) -> bool {
    let Some(d) = host.block_entity(level, pos.to_array()).and_then(|b| b.data(host)) else { return false };
    format!("{d:?}").contains("minecraft:blaze")
}

fn capture_sounds(host: &mut dyn ServerHost, level: LevelRef, at: DVec3) {
    let _ = level.play_sound(host, "minecraft:entity.blaze.hurt", at.to_array(), mod_api::SoundSource::Hostile, 0.25, 0.75);
    let _ = level.play_sound(host, "minecraft:block.fire.extinguish", at.to_array(), mod_api::SoundSource::Hostile, 0.5, 0.75);
}

/// `giveBurnerItemTo`.
fn give_burner(host: &mut dyn ServerHost, p: PlayerRef, hand: mod_api::Hand) {
    let Some(key) = mod_api::Identifier::parse(BURNER).ok().and_then(|k| host.item_key(&k)) else { return };
    let Some(filled) = ItemStack::new(key, 1) else { return };
    let living = mod_api::LivingRef::new(p.entity());
    let Some(held) = living.hand_item(&*host, hand) else { return };
    let mut left = held.count();
    if !p.is_creative(&*host).unwrap_or(false) {
        left -= 1;
    }
    if left == 0 {
        let _ = living.set_hand_item(host, hand, Some(filled));
        return;
    }
    if left != held.count() {
        let mut s = held.clone();
        let _ = s.set_count(left);
        let _ = living.set_hand_item(host, hand, Some(s));
    }
    crate::stockticker::give_back(host, p, filled);
}

/// Пустая горелка ставится как блок: `blaze=none`, лицом к игроку.
fn place_empty(host: &mut dyn ServerHost, p: PlayerRef, e: &mod_api::UseOnEvent<'_>) -> Option<InteractionResult> {
    let level = p.entity().level(&*host)?;
    let clicked = IVec3::from_array(e.pos);
    let here = transport::state_at(&*host, level, clicked);
    let replaceable = matches!(kinetics::block_of(&here), "minecraft:short_grass" | "minecraft:tall_grass" | "minecraft:snow" | "minecraft:fern" | "minecraft:dead_bush");
    let pos = if replaceable { clicked } else { clicked + IVec3::from_array(e.face) };
    let target = transport::state_at(&*host, level, pos);
    if !matches!(kinetics::block_of(&target), "minecraft:air" | "minecraft:cave_air" | "minecraft:water" | "minecraft:short_grass" | "minecraft:tall_grass") {
        return Some(InteractionResult::Fail);
    }
    // Нельзя ставить в игрока.
    if let Some(at) = p.entity().position(&*host) {
        let a = DVec3::from_array(at);
        let b = pos.as_dvec3();
        if a.x > b.x - 0.3 && a.x < b.x + 1.3 && a.z > b.z - 0.3 && a.z < b.z + 1.3 && a.y > b.y - 1.8 && a.y < b.y + 1.0 {
            return Some(InteractionResult::Fail);
        }
    }
    let yaw = p.entity().rotation(&*host).map(|r| r[0]).unwrap_or(0.0);
    // `getHorizontalDirection().getOpposite()`.
    let facing = match (((yaw as f64 / 90.0) + 0.5).floor() as i32).rem_euclid(4) {
        0 => "north",
        1 => "east",
        2 => "south",
        _ => "west",
    };
    let water = kinetics::block_of(&target) == "minecraft:water";
    set_state(host, level, pos, &format!("{BURNER}[blaze=none,facing={facing},waterlogged={water}]"));
    let _ = level.play_sound(host, "minecraft:block.metal.place", (pos.as_dvec3() + 0.5).to_array(), mod_api::SoundSource::Blocks, 1.0, 0.8);
    if !p.is_creative(&*host).unwrap_or(false) {
        let living = mod_api::LivingRef::new(p.entity());
        if let Some(held) = living.hand_item(&*host, e.hand) {
            let n = held.count().saturating_sub(1);
            let rest = if n == 0 {
                None
            } else {
                let mut s = held.clone();
                let _ = s.set_count(n);
                Some(s)
            };
            let _ = living.set_hand_item(host, e.hand, rest);
        }
    }
    Some(InteractionResult::Success)
}

/// `interactLivingEntity`: пустая горелка по всполоху — поймать его.
pub(crate) fn capture(host: HostSide, e: &mod_api::EntityInteractEvent<'_>) -> Option<InteractionResult> {
    if e.kind != "minecraft:blaze" {
        return None;
    }
    match host {
        HostSide::Client(h) => {
            let held = e.stack.map(|s| s.item().id(&*h)).unwrap_or_default();
            (held == EMPTY).then_some(InteractionResult::Fail)
        }
        HostSide::Server(h) => {
            let held = e.stack.map(|s| s.item().id(&*h)).unwrap_or_default();
            if held != EMPTY {
                return None;
            }
            let p = h.players().acting_player()?;
            let ent = h.entity(e.entity as u32)?;
            let level = ent.level(&*h)?;
            let at = DVec3::from_array(ent.position(&*h)?);
            let cell = IVec3::new(at.x.floor() as i32, at.y.floor() as i32, at.z.floor() as i32);
            effects(h, level, cell, Effect::Capture);
            capture_sounds(h, level, at);
            give_burner(h, p, e.hand);
            let _ = ent.discard(h);
            Some(InteractionResult::Fail)
        }
    }
}

pub(crate) fn register(r: &mut dyn Registrar) {
    let _ = KEYS.set(Keys {
        flame: r.particle_key("minecraft:flame"),
        soul: r.particle_key("minecraft:soul_fire_flame"),
        smoke: r.particle_key("minecraft:smoke"),
        large_smoke: r.particle_key("minecraft:large_smoke"),
        soul_particle: r.particle_key("minecraft:soul"),
        lava: r.particle_key("minecraft:lava"),
    });
    let ty = r.block_entity_type("create:heater").blocks(&[BURNER, LIT]).build();
    if let Err(e) = r.block_entity_part(&ty, Heater) {
        eprintln!("physblock: blaze burner not registered: {e:?}");
    }
    liquid::register(r);
    let k = r.item_key(EMPTY);
    r.item_part(k, EmptyItem);
}
// Во время projectile_impact Horizon уже вынул разбившиеся предметы из мира.
// Читаем компоненты до удара. Отменённый удар возвращает яйцо в мир до конца тика.
static WATER: std::sync::LazyLock<Mutex<HashSet<u32>>> = std::sync::LazyLock::new(Default::default);
static PENDING: Mutex<Vec<(u32, bool)>> = Mutex::new(Vec::new());

fn water_potion(host: &mut dyn ServerHost, id: u32) -> bool {
    let Some(data) = host.entity(id).and_then(|entity| entity.nbt(host)) else { return false };
    let Some(potion) = data.get(&"Item".into()).or_else(|| data.get(&"item".into()))
        .and_then(|item| item.get("components"))
        .and_then(|items| items.get("minecraft:potion_contents")) else { return false };
    if !matches!(potion.get("potion"), Some(Tag::String(id)) if id.to_string_lossy() == "minecraft:water")
        || matches!(potion.get("custom_effects"), Some(Tag::List(list)) if !list.is_empty()) {
        return false;
    }
    true
}

pub(crate) fn track(host: &mut dyn ServerHost, id: u32, kind: &str) {
    if matches!(kind, "minecraft:splash_potion" | "minecraft:lingering_potion" | "minecraft:potion") {
        if water_potion(host, id) {
            WATER.lock().unwrap_or_else(|e| e.into_inner()).insert(id);
        } else if host.entity(id).is_none() {
            PENDING.lock().unwrap_or_else(|e| e.into_inner()).push((id, false));
        }
    }
}

pub(crate) fn forget_potion(id: u32) {
    WATER.lock().unwrap_or_else(|e| e.into_inner()).remove(&id);
}

pub(crate) fn clear_server() {
    WATER.lock().unwrap_or_else(|e| e.into_inner()).clear();
    PENDING.lock().unwrap_or_else(|e| e.into_inner()).clear();
}

pub(crate) fn settle(host: &mut dyn ServerHost) {
    let pending = std::mem::take(&mut *PENDING.lock().unwrap_or_else(|e| e.into_inner()));
    for (id, egg) in pending {
        if egg {
            if let Some(ent) = host.entity(id) && ent.kind(&*host).is_some_and(|k| k.id(&*host) == "minecraft:egg") {
                let _ = ent.discard(host);
            }
        } else if water_potion(host, id) {
            WATER.lock().unwrap_or_else(|e| e.into_inner()).insert(id);
        }
    }
}

/// `BlazeBurnerHandler.onThrowableImpact`. Попадание в сущность не задевает горелки.
pub(crate) fn impact(host: &mut dyn ServerHost, e: &mod_api::ProjectileImpactEvent<'_>) -> Flow {
    if e.entity.is_some() || !matches!(e.kind, "minecraft:egg" | "minecraft:splash_potion" | "minecraft:lingering_potion" | "minecraft:potion") {
        return Flow::Continue;
    }
    let Some(level) = level_of(&*host, e.dimension) else { return Flow::Continue };
    if e.kind == "minecraft:egg" {
        let pos = DVec3::from_array(e.at).floor().as_ivec3();
        let state = transport::state_at(&*host, level, pos);
        if heat_of(&state) == NONE { return Flow::Continue; }
        if !host.entity(e.projectile).is_some_and(|egg| egg.discard(host)) {
            PENDING.lock().unwrap_or_else(|e| e.into_inner()).push((e.projectile, true));
        }
        let mut f = fuel_at(&*host, level, pos);
        if !f.creative && f.fuel != FUEL_SPECIAL {
            f.fuel = FUEL_NORMAL;
            f.burn = f.burn.saturating_add(80).clamp(0, MAX_HEAT);
            save(host, level, pos, &f);
            set_state(host, level, pos, &with_heat(&state, f.heat()));
        }
        sound(host, level, pos, "minecraft:entity.generic.eat", 0.5, 1.0);
        return Flow::Cancel;
    }
    if !WATER.lock().unwrap_or_else(|err| err.into_inner()).remove(&e.projectile) && !water_potion(host, e.projectile) {
        return Flow::Continue;
    }
    let hit = IVec3::from_array(e.block);
    let p = hit + IVec3::from_array(e.face);
    for q in [p, hit, p + IVec3::X, p - IVec3::X, p + IVec3::Z, p - IVec3::Z] {
        if kinetics::block_of(&transport::state_at(&*host, level, q)) == LIT {
            let pitch = 2.6 + (crate::fx::rand() - crate::fx::rand()) as f32 * 0.8;
            sound(host, level, q, "minecraft:block.fire.extinguish", 0.5, pitch);
            set_state(host, level, q, BURNER);
        }
    }
    Flow::Continue
}

#[cfg(test)]
mod fuel_map_tests {
    use super::*;
    use mod_api::DataMap;

    #[test]
    fn positive_java_int_value_matches_both_original_fuel_codec_forms() {
        assert_eq!(
            (
                SUPERHEATED_FUELS.ty().registry.as_str(),
                SUPERHEATED_FUELS.id()
            ),
            ("minecraft:item", "create:superheated_blaze_burner_fuels")
        );
        assert_eq!(REGULAR_FUELS.id(), "create:regular_blaze_burner_fuels");
        assert_eq!(SUPERHEATED_FUELS.decode(&Tag::Int(3200)), Some(3200));
        for n in [1, 3200, i32::MAX, 0, -2] {
            let body = Tag::Compound([("burn_time".into(), Tag::Int(n))].into_iter().collect());
            assert_eq!(REGULAR_FUELS.decode(&body), (n > 0).then_some(n));
        }
        assert_eq!(
            REGULAR_FUELS.decode(&Tag::Long(i64::from(i32::MAX) + 1)),
            None
        );
        assert_eq!(REGULAR_FUELS.decode(&Tag::Long(4294967299)), Some(3));
        assert_eq!(
            REGULAR_FUELS.decode(&Tag::Double(3.9_f64.to_bits())),
            Some(3)
        );
        assert_eq!(REGULAR_FUELS.decode(&Tag::Byte(1)), None);
        assert_eq!(REGULAR_FUELS.decode(&Tag::Compound(Compound::new())), None);
        assert_eq!(REGULAR_FUELS.decode(&Tag::String("3200".into())), None);
    }

    #[test]
    fn precedence_uses_reloadable_maps_then_original_fallbacks() {
        let all = [
            FuelLookup::SuperheatedMap,
            FuelLookup::RegularMap,
            FuelLookup::SpecialTag,
            FuelLookup::Vanilla,
            FuelLookup::RegularTag,
        ];
        let results = [
            (FUEL_SPECIAL, 91),
            (FUEL_NORMAL, 92),
            (FUEL_SPECIAL, 3200),
            (FUEL_NORMAL, 160),
            (FUEL_NORMAL, 1600),
        ];
        for (index, (&which, &expected)) in all.iter().zip(results.iter()).enumerate() {
            let mut looked = Vec::new();
            assert_eq!(
                resolve_fuel(|query| {
                    looked.push(query);
                    // Earlier sources are absent (or non-fuel); if reached, both
                    // the chosen source and all later candidates exist.
                    let queried = all.iter().position(|&q| q == query).unwrap();
                    (queried >= index).then_some(results[queried].1)
                }),
                Some(expected)
            );
            assert_eq!(looked, all[..=index]);
            assert_eq!(looked.last(), Some(&which));
        }
        assert_eq!(resolve_fuel(|_| Some(0)), None);
    }

    #[test]
    fn server_hook_registers_original_ids_and_default_pack_matches_original() {
        use mod_api::Hooks;
        let mut host = mod_api::testing::FakeHost::new();
        let mut types = Vec::new();
        crate::Mod.data_map_types(
            &mut host,
            &mut mod_api::DataMapTypesEvent { types: &mut types },
        );
        assert_eq!(types, [SUPERHEATED_FUELS.ty(), REGULAR_FUELS.ty()]);
        let original: mod_api::serde_json::Value = mod_api::serde_json::from_str(include_str!(
            "../data/create/data_maps/item/superheated_blaze_burner_fuels.json"
        ))
        .unwrap();
        assert_eq!(
            original,
            mod_api::serde_json::json!({"values": {"create:blaze_cake": {"burn_time": 3200}}})
        );
    }

    struct FuelMapHost {
        fake: mod_api::testing::FakeHost,
        superheated: Option<Tag>,
        regular: Option<Tag>,
    }

    impl mod_api::Host for FuelMapHost {
        fn backend(&self) -> Option<mod_api::BackendRef<'_>> {
            Some(mod_api::__private::parts_installation::backend_ref(self))
        }
    }
    impl mod_api::Backend for FuelMapHost {}
    mod_api::impl_host_areas!(FuelMapHost, except(items, tags));
    mod_api::impl_backend_areas!(FuelMapHost, except(data_maps, keys));
    impl mod_api::prelude::ItemsHost for FuelMapHost {
        fn item_key(&self, item: &mod_api::Identifier) -> Option<mod_api::ItemKey> {
            self.fake.item_key(item)
        }
        fn item_burn_time(&self, _item: mod_api::ItemKey) -> Option<i32> {
            Some(1600)
        }
    }
    impl mod_api::prelude::TagsHost for FuelMapHost {
        fn tags(&self) -> &dyn mod_api::Tags {
            self.fake.tags()
        }
    }
    impl mod_api::prelude::KeysBackend for FuelMapHost {
        fn item_key_id(&self, key: mod_api::ItemKey) -> String {
            key.id(&self.fake)
        }
    }
    impl mod_api::prelude::DataMapsBackend for FuelMapHost {
        fn data_map_value(
            &self,
            registry: &str,
            item: &str,
            map: &str,
        ) -> Result<Option<Tag>, mod_api::DataMapError> {
            assert_eq!((registry, item), ("minecraft:item", "minecraft:coal"));
            match map {
                "create:superheated_blaze_burner_fuels" => Ok(self.superheated.clone()),
                "create:regular_blaze_burner_fuels" => Ok(self.regular.clone()),
                _ => Err(mod_api::DataMapError::UnknownType),
            }
        }
    }

    #[test]
    fn native_typed_reads_observe_loaded_value_changes_and_removals() {
        use mod_api::prelude::ItemsHost;
        let _world = mod_api::__private::PhaseOwner::scope(mod_api::__private::ModPhase::World);
        let mut host = FuelMapHost {
            fake: mod_api::testing::FakeHost::new(),
            superheated: None,
            regular: None,
        };
        let id = mod_api::Identifier::parse("minecraft:coal").unwrap();
        host.fake.registries.resolve_items([id.clone()]).unwrap();
        let coal = ItemStack::new(host.item_key(&id).unwrap(), 1).unwrap();
        let empty = Fuel::default();
        assert_eq!(
            try_update_fuel(&host, &empty, &coal, false, false),
            Some((FUEL_NORMAL, 1600))
        );
        host.regular = Some(Tag::Int(720));
        assert_eq!(
            try_update_fuel(&host, &empty, &coal, false, false),
            Some((FUEL_NORMAL, 720))
        );
        host.superheated = Some(Tag::Compound(
            [("burn_time".into(), Tag::Int(930))].into_iter().collect(),
        ));
        assert_eq!(
            try_update_fuel(&host, &empty, &coal, false, false),
            Some((FUEL_SPECIAL, 930))
        );
        host.superheated = None;
        assert_eq!(
            try_update_fuel(&host, &empty, &coal, false, false),
            Some((FUEL_NORMAL, 720))
        );
        host.regular = None;
        assert_eq!(
            try_update_fuel(&host, &empty, &coal, false, false),
            Some((FUEL_NORMAL, 1600))
        );
        assert_eq!(
            try_update_fuel(
                &host,
                &Fuel {
                    creative: true,
                    ..empty
                },
                &coal,
                false,
                false,
            ),
            None
        );
    }

    #[test]
    fn original_limits_for_hand_and_arm_apply_to_mapped_fuels() {
        let state = |fuel, burn| Fuel {
            fuel,
            burn,
            ..Default::default()
        };
        assert_eq!(
            merge_fuel(&state(FUEL_NONE, 0), (FUEL_SPECIAL, 720), false),
            Some((FUEL_SPECIAL, 720))
        );
        assert_eq!(
            merge_fuel(&state(FUEL_SPECIAL, 501), (FUEL_SPECIAL, 720), true),
            None
        );
        assert_eq!(
            merge_fuel(&state(FUEL_SPECIAL, 500), (FUEL_SPECIAL, 720), false),
            Some((FUEL_SPECIAL, 1220))
        );
        assert_eq!(
            merge_fuel(&state(FUEL_SPECIAL, 1), (FUEL_NORMAL, 1600), true),
            None
        );
        assert_eq!(
            merge_fuel(&state(FUEL_NORMAL, 9500), (FUEL_NORMAL, 1600), true),
            Some((FUEL_NORMAL, MAX_HEAT))
        );
        assert_eq!(
            merge_fuel(&state(FUEL_NORMAL, 9500), (FUEL_NORMAL, 1600), false),
            None
        );
        assert_eq!(
            merge_fuel(&state(FUEL_NORMAL, 9500), (FUEL_SPECIAL, 720), false),
            Some((FUEL_SPECIAL, 720))
        );
    }
}
