//! Картофельная пушка Create 6.0.10 (MIT): PotatoCannonItem, PotatoCannonItemRenderer,
//! PotatoCannonRenderHandler, PotatoCannonPacket, ShootableGadgetItemMethods,
//! ShootableGadgetRenderHandler, ShootGadgetPacket, PotatoProjectileEntity,
//! PotatoProjectileRenderer, PotatoCannonProjectileType, AllPotatoProjectileTypes,
//! AllPotatoProjectileRenderModes, AllPotatoProjectileEntityHitActions,
//! AllPotatoProjectileBlockHitActions, AirParticle (частица выстрела), конфиг
//! `CEquipment.maxPotatoCannonShots`.
//!
//! Отличия Horizon:
//! * снаряд — бросаемый тип на шаблоне снежка (`create:potato_projectile`); его бросает
//!   служебный предмет `physblock:potato_projectile`, которого нет в творческой вкладке. Движение
//!   (`AbstractHurtingProjectile.tick` с ускорением 0.1, тяжестью 0.05 и сопротивлением типа)
//!   считает мод: после тика уровня снаряду задаётся скорость следующего тика;
//! * попадание — событие `projectile_impact`, которое мод забирает;
//! * снаряды не сталкиваются друг с другом и не сбиваются ударом (снежок их не ловит);
//! * в GUI и от третьего лица шестерня стоит (модель `minecraft:special` статична);
//! * сторону рук на сервере игра не знает: ствол считается для правой основной руки;
//! * достижения не выдаются, чары после атаки (`doPostAttackEffects`) не срабатывают.
use crate::cfg;
use super::*;
use mod_api::{
    ActiveEffect, AttachmentCodec, AttachmentType, BlockEntityDrawContext, ClientHost, Compound, EquipmentSlot, Holder, InteractionResult, ItemDisplayContext,
    ItemStack, LivingRef, Tag,
};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

pub(crate) const CANNON: &str = "create:potato_cannon";
pub(crate) const KIND: &str = "create:potato_projectile";
/// `AllDataComponents.SHAPER_SWAP`.
pub(crate) const SHAPER_SWAP: &str = "create:shaper_swap";
const DAMAGE_TYPE: &str = "create:potato_cannon";

// ───────────────────────── типы снарядов ─────────────────────────

#[derive(Clone, Copy, PartialEq, Debug)]
enum Render {
    Billboard,
    Tumble,
    TowardMotion { offset: i32, spin: f32 },
}

#[derive(Clone, Copy)]
enum EntityHit {
    SetOnFire(i32),
    Potion { effect: &'static str, level: i32, ticks: i32, recoverable: bool },
    /// `(эффект, длительность, усиление)`, вероятность у всех 1.
    Food(&'static [(&'static str, i32, i32)]),
    Chorus(f64),
    CureZombieVillager,
    SuspiciousStew,
}

#[derive(Clone, Copy)]
enum BlockHit {
    PlantCrop,
    PlaceOnGround(&'static str),
}

#[derive(Clone, Copy)]
struct PType {
    items: &'static [&'static str],
    reload: i32,
    damage: i32,
    split: i32,
    knockback: f32,
    drag: f32,
    velocity: f32,
    gravity: f32,
    pitch: f32,
    sticky: bool,
    drop: Option<&'static str>,
    render: Render,
    pre: Option<EntityHit>,
    on_entity: Option<EntityHit>,
    on_block: Option<BlockHit>,
}

/// `PotatoCannonProjectileType.Builder` по умолчанию.
const BASE: PType = PType {
    items: &[],
    reload: 10,
    damage: 1,
    split: 1,
    knockback: 1.0,
    drag: 0.99,
    velocity: 1.0,
    gravity: 1.0,
    pitch: 1.0,
    sticky: false,
    drop: None,
    render: Render::Billboard,
    pre: None,
    on_entity: None,
    on_block: None,
};

const TOWARD1: Render = Render::TowardMotion { offset: 140, spin: 1.0 };
const TOWARD2: Render = Render::TowardMotion { offset: 140, spin: 2.0 };
const GOLDEN_APPLE: &[(&str, i32, i32)] = &[("minecraft:regeneration", 100, 1), ("minecraft:absorption", 2400, 0)];

/// `AllPotatoProjectileTypes` (порядок реестра по имени).
const TYPES: &[PType] = &[
    PType { items: &["minecraft:apple"], damage: 5, knockback: 0.5, render: Render::Tumble, pitch: 1.1, velocity: 1.45, ..BASE },
    PType { items: &["minecraft:baked_potato"], damage: 5, knockback: 0.5, pre: Some(EntityHit::SetOnFire(60)), reload: 15, render: Render::Tumble, velocity: 1.25, ..BASE },
    PType { items: &["minecraft:beetroot"], damage: 2, knockback: 0.1, reload: 5, render: TOWARD2, pitch: 1.6, velocity: 1.6, ..BASE },
    PType { items: &["create:blaze_cake"], damage: 15, knockback: 0.3, pre: Some(EntityHit::SetOnFire(240)), reload: 20, render: Render::Tumble, sticky: true, velocity: 1.1, ..BASE },
    PType { items: &["createaddition:chocolate_cake"], damage: 8, knockback: 0.1, reload: 15, render: Render::Tumble, sticky: true, pitch: 0.8, velocity: 1.1, ..BASE },
    PType { items: &["createaddition:honey_cake"], damage: 8, knockback: 0.1, reload: 15, render: Render::Tumble, sticky: true, pitch: 0.8, ..BASE },
    PType { items: &["minecraft:cake"], damage: 8, knockback: 0.1, reload: 15, render: Render::Tumble, sticky: true, velocity: 1.1, ..BASE },
    PType { items: &["minecraft:carrot"], damage: 4, knockback: 0.3, on_block: Some(BlockHit::PlantCrop), reload: 12, render: TOWARD1, pitch: 1.5, velocity: 1.45, ..BASE },
    PType { items: &["create:chocolate_glazed_berries"], damage: 4, knockback: 0.2, render: Render::Tumble, pitch: 1.25, split: 3, velocity: 1.05, ..BASE },
    PType { items: &["minecraft:chorus_fruit"], damage: 3, knockback: 0.05, on_entity: Some(EntityHit::Chorus(20.0)), reload: 15, render: Render::Tumble, velocity: 1.2, ..BASE },
    PType {
        items: &["minecraft:enchanted_golden_apple"],
        knockback: 0.05,
        on_entity: Some(EntityHit::Food(&[("minecraft:regeneration", 400, 1), ("minecraft:resistance", 6000, 0), ("minecraft:fire_resistance", 6000, 0), ("minecraft:absorption", 2400, 3)])),
        reload: 100,
        render: Render::Tumble,
        pitch: 1.1,
        velocity: 1.45,
        ..BASE
    },
    PType { items: &[], damage: 0, ..BASE },
    PType {
        items: &["minecraft:cod", "minecraft:cooked_cod", "minecraft:salmon", "minecraft:cooked_salmon", "minecraft:tropical_fish"],
        damage: 4,
        knockback: 0.6,
        render: TOWARD1,
        pitch: 1.3,
        sticky: true,
        velocity: 1.3,
        ..BASE
    },
    PType {
        items: &["minecraft:glistering_melon_slice"],
        damage: 5,
        knockback: 0.1,
        on_entity: Some(EntityHit::Potion { effect: "minecraft:glowing", level: 1, ticks: 100, recoverable: true }),
        reload: 8,
        render: Render::Tumble,
        pitch: 1.5,
        velocity: 1.45,
        ..BASE
    },
    PType {
        items: &["minecraft:glow_berries"],
        damage: 2,
        knockback: 0.05,
        on_entity: Some(EntityHit::Potion { effect: "minecraft:glowing", level: 1, ticks: 200, recoverable: false }),
        render: Render::Tumble,
        pitch: 1.2,
        split: 2,
        velocity: 1.05,
        ..BASE
    },
    PType { items: &["minecraft:golden_apple"], knockback: 0.05, on_entity: Some(EntityHit::CureZombieVillager), reload: 100, render: Render::Tumble, pitch: 1.1, velocity: 1.45, ..BASE },
    PType { items: &["minecraft:golden_carrot"], damage: 12, knockback: 0.5, reload: 15, render: TOWARD2, pitch: 1.5, velocity: 1.45, ..BASE },
    PType {
        items: &["create:honeyed_apple"],
        damage: 6,
        knockback: 0.1,
        on_entity: Some(EntityHit::Potion { effect: "minecraft:slowness", level: 2, ticks: 160, recoverable: true }),
        reload: 15,
        render: Render::Tumble,
        pitch: 1.1,
        velocity: 1.35,
        ..BASE
    },
    PType { items: &["minecraft:melon"], damage: 8, knockback: 2.0, on_block: Some(BlockHit::PlaceOnGround("minecraft:melon")), reload: 20, render: Render::Tumble, pitch: 0.9, velocity: 0.95, ..BASE },
    PType { items: &["minecraft:melon_slice"], damage: 3, knockback: 0.1, reload: 8, render: Render::Tumble, pitch: 1.5, velocity: 1.45, ..BASE },
    PType {
        items: &["minecraft:poisonous_potato"],
        damage: 5,
        knockback: 0.05,
        on_entity: Some(EntityHit::Potion { effect: "minecraft:poison", level: 1, ticks: 160, recoverable: true }),
        reload: 15,
        render: Render::Tumble,
        velocity: 1.25,
        ..BASE
    },
    PType { items: &["minecraft:potato"], damage: 5, knockback: 1.5, on_block: Some(BlockHit::PlantCrop), reload: 15, render: Render::Tumble, velocity: 1.25, ..BASE },
    PType {
        items: &["minecraft:pufferfish"],
        damage: 4,
        knockback: 0.4,
        on_entity: Some(EntityHit::Food(&[("minecraft:poison", 1200, 1), ("minecraft:hunger", 300, 2), ("minecraft:nausea", 300, 0)])),
        render: TOWARD1,
        pitch: 1.1,
        sticky: true,
        velocity: 1.1,
        ..BASE
    },
    PType { items: &["minecraft:pumpkin"], damage: 6, knockback: 2.0, on_block: Some(BlockHit::PlaceOnGround("minecraft:pumpkin")), reload: 15, render: Render::Tumble, pitch: 0.9, velocity: 0.95, ..BASE },
    PType { items: &["minecraft:pumpkin_pie"], damage: 7, knockback: 0.05, reload: 15, render: Render::Tumble, pitch: 1.1, sticky: true, velocity: 1.1, ..BASE },
    PType {
        items: &["minecraft:suspicious_stew"],
        damage: 3,
        drop: Some("minecraft:bowl"),
        knockback: 0.2,
        on_entity: Some(EntityHit::SuspiciousStew),
        reload: 40,
        render: TOWARD1,
        velocity: 0.8,
        ..BASE
    },
    PType { items: &["minecraft:sweet_berries"], damage: 3, knockback: 0.1, render: Render::Tumble, pitch: 1.25, split: 3, velocity: 1.05, ..BASE },
];

/// Пустой тип (`AllPotatoProjectileTypes.FALLBACK`).
const FALLBACK: usize = 11;

/// `PotatoCannonProjectileType.getTypeForItem`.
fn type_for(id: &str) -> Option<usize> {
    TYPES.iter().position(|t| t.items.contains(&id))
}

fn is_cannon(host: &dyn Host, stack: Option<&ItemStack>) -> bool {
    stack.is_some_and(|s| s.item().id(host).as_str() == CANNON)
}

pub(crate) fn other(hand: Hand) -> Hand {
    if hand == Hand::Main { Hand::Off } else { Hand::Main }
}

pub(crate) fn slot_of(hand: Hand) -> EquipmentSlot {
    if hand == Hand::Main { EquipmentSlot::MainHand } else { EquipmentSlot::OffHand }
}

/// Откуда взят снаряд: рука или ячейка инвентаря.
#[derive(Clone, Copy)]
enum From {
    Hand(Hand),
    Slot(u32),
}

/// `PotatoCannonItem.getAmmo` (`Player.getProjectile`): сначала вторая рука, потом основная,
/// потом инвентарь по порядку ячеек.
fn ammo(host: &dyn Host, player: PlayerRef) -> Option<(ItemStack, usize, From)> {
    let living = LivingRef::new(player.entity());
    for hand in [Hand::Off, Hand::Main] {
        if let Some(s) = living.hand_item(host, hand) {
            if let Some(t) = type_for(s.item().id(host).as_str()) {
                return Some((s, t, From::Hand(hand)));
            }
        }
    }
    let mut slots = player.inventory_slots(host).unwrap_or_default();
    slots.sort_by_key(|(i, _)| *i);
    for (i, s) in slots {
        if let Some(t) = type_for(s.item().id(host).as_str()) {
            return Some((s, t, From::Slot(i)));
        }
    }
    None
}

/// Уровень чар `id` предмета.
pub(crate) fn enchant_level(stack: &ItemStack, id: &str) -> i32 {
    let Some(Tag::Compound(e)) = crate::package::own(stack, "minecraft:enchantments") else { return 0 };
    let levels = e.iter().find(|(k, _)| k.to_string_lossy() == "levels").map(|(_, v)| v.clone());
    let src = match levels {
        Some(Tag::Compound(l)) => l,
        _ => e,
    };
    src.iter()
        .find(|(k, _)| k.to_string_lossy() == id)
        .and_then(|(_, v)| match v {
            Tag::Int(v) => Some(*v),
            Tag::Short(v) => Some(*v as i32),
            Tag::Byte(v) => Some(*v as i32),
            _ => None,
        })
        .unwrap_or(0)
}

// ───────────────────────── геометрия ─────────────────────────

/// `ShootableGadgetItemMethods.getGunBarrelVec`.
pub(crate) fn barrel_vec(eye: DVec3, yaw: f32, pitch: f32, flip: f64, v: DVec3) -> DVec3 {
    let yaw = yaw as f64 / -180.0 * std::f64::consts::PI;
    let pitch = pitch as f64 / -180.0 * std::f64::consts::PI;
    let p = DVec3::new(flip * v.x, v.y, v.z);
    // `Vec3.xRot` затем `yRot`.
    let (s, c) = pitch.sin_cos();
    let p = DVec3::new(p.x, p.y * c + p.z * s, p.z * c - p.y * s);
    let (s, c) = yaw.sin_cos();
    let p = DVec3::new(p.x * c + p.z * s, p.y, p.z * c - p.x * s);
    eye + p
}

/// `VecHelper.lookAt`.
fn look_at(v: DVec3, fwd: DVec3) -> DVec3 {
    let fwd = fwd.normalize_or_zero();
    let mut up = DVec3::Y;
    let dot = fwd.dot(up);
    if dot.abs() > 1.0 - 1.0e-3 {
        up = DVec3::new(0.0, 0.0, if dot > 0.0 { 1.0 } else { -1.0 });
    }
    let right = fwd.cross(up).normalize_or_zero();
    let up = right.cross(fwd).normalize_or_zero();
    right * v.x + up * v.y + fwd * v.z
}

/// `VecHelper.offsetRandomly`.
pub(crate) fn offset_randomly(v: DVec3, radius: f64) -> DVec3 {
    let r = || (fx::rand() - 0.5) * 2.0 * radius;
    DVec3::new(v.x + r(), v.y + r(), v.z + r())
}

/// Скорость следующего тика снаряда. Create: перед `super.tick()` —
/// `(v + (0, -0.05 g, 0)) * drag`, после перемещения — `(v + n * 0.1) * inertia`
/// (`accelerationPower = 0.1`, `getInertia = 1`, в воде `getLiquidInertia = 0.8`).
fn next_motion(moved: DVec3, ty: &PType, in_water: bool) -> DVec3 {
    let inertia = if in_water { 0.8 } else { 1.0 };
    let v = (moved + moved.normalize_or_zero() * 0.1) * inertia;
    (v + DVec3::new(0.0, -0.05 * ty.gravity as f64, 0.0)) * ty.drag as f64
}

// ───────────────────────── сервер ─────────────────────────

/// Данные снаряда (`PotatoProjectileEntity`): предмет, шанс возврата, прилипание.
static DATA: AttachmentType<Compound> = AttachmentType {
    namespace: "physblock",
    name: "potato",
    default: Compound::new,
    codec: Some(AttachmentCodec { encode: |c| Ok(c.clone()), decode: |c: &Compound| Ok(c.clone()) }),
    copy_on_death: false,
    sync: true,
};

#[derive(Clone)]
struct Proj {
    dim: String,
    ty: usize,
    stack: ItemStack,
    /// Перемещение, заданное на этот тик.
    moved: DVec3,
    recovery: f32,
    /// Множитель урона (`additionalDamageMult`).
    damage: f32,
    stuck: Option<Stuck>,
}

#[derive(Clone, Copy)]
struct Stuck {
    entity: u32,
    offset: DVec3,
    fall: f64,
}

static SERVER: Mutex<Option<HashMap<u32, Proj>>> = Mutex::new(None);
/// Снаряд без стрелка, которого сейчас создаёт [`launch`], и номер созданного.
static LAUNCH: Mutex<(Option<Proj>, Option<u32>)> = Mutex::new((None, None));
/// Снаряды, которые не удалось убрать внутри события попадания.
static DISCARD: Mutex<Vec<u32>> = Mutex::new(Vec::new());

fn server<R>(f: impl FnOnce(&mut HashMap<u32, Proj>) -> R) -> R {
    let mut g = SERVER.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(HashMap::new))
}

pub(crate) fn clear_server() {
    *SERVER.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

fn f32_tag(v: f32) -> Tag {
    Tag::Float(v.to_bits())
}

fn tag_f32(t: Option<&Tag>) -> f32 {
    match t {
        Some(Tag::Float(b)) => f32::from_bits(*b),
        Some(Tag::Double(d)) => f64::from_bits(*d) as f32,
        _ => 0.0,
    }
}

fn get<'a>(c: &'a Compound, k: &str) -> Option<&'a Tag> {
    c.iter().find(|(key, _)| key.to_string_lossy() == k).map(|(_, v)| v)
}

fn vec_tag(v: DVec3) -> Tag {
    Tag::List(vec![Tag::Double(v.x.to_bits()), Tag::Double(v.y.to_bits()), Tag::Double(v.z.to_bits())])
}

fn tag_vec(t: Option<&Tag>) -> Option<DVec3> {
    match t {
        Some(Tag::List(l)) if l.len() == 3 => {
            let d = |t: &Tag| if let Tag::Double(d) = t { f64::from_bits(*d) } else { 0.0 };
            Some(DVec3::new(d(&l[0]), d(&l[1]), d(&l[2])))
        }
        _ => None,
    }
}

/// `addAdditionalSaveData` и то, что нужно клиенту (`writeSpawnData`).
fn save(host: &mut dyn ServerHost, id: u32, p: &Proj) {
    let mut c = Compound::new();
    c.insert("Item".into(), Tag::Compound(p.stack.to_nbt(&*host).unwrap_or_default()));
    c.insert("Recovery".into(), f32_tag(p.recovery));
    c.insert("Motion".into(), vec_tag(p.moved));
    if p.damage != 1.0 {
        c.insert("Damage".into(), f32_tag(p.damage));
    }
    if let Some(s) = p.stuck {
        c.insert("StuckOffset".into(), vec_tag(s.offset));
    }
    let _ = DATA.set(host, Holder::Entity(id), c);
}

/// Снаряд, загруженный с диска: данные из вложения.
pub(crate) fn join_level(host: &mut dyn ServerHost, e: &mod_api::EntityJoinLevelEvent<'_>) {
    if e.kind != KIND || server(|s| s.contains_key(&e.entity)) {
        return;
    }
    {
        let mut launch = LAUNCH.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(p) = launch.0.take() {
            launch.1 = Some(e.entity);
            server(|s| s.insert(e.entity, p));
            return;
        }
    }
    let Ok(Some(c)) = DATA.get_existing(host, Holder::Entity(e.entity)) else { return };
    let stack = match get(&c, "Item") {
        Some(Tag::Compound(s)) if !s.is_empty() => ItemStack::from_nbt(&*host, s),
        _ => None,
    };
    let Some(stack) = stack else { return };
    let ty = type_for(stack.item().id(&*host).as_str()).unwrap_or(FALLBACK);
    let p = Proj {
        dim: e.dimension.to_string(),
        ty,
        stack,
        moved: tag_vec(get(&c, "Motion")).unwrap_or(DVec3::ZERO),
        recovery: tag_f32(get(&c, "Recovery")),
        damage: get(&c, "Damage").map_or(1.0, |t| tag_f32(Some(t))),
        stuck: None,
    };
    server(|s| s.insert(e.entity, p));
}

pub(crate) fn ammo_of(item: &str) -> Option<crate::api::potato::Ammo> {
    let t = &TYPES[type_for(item)?];
    Some(crate::api::potato::Ammo { reload_ticks: t.reload, damage: t.damage, split: t.split, knockback: t.knockback, velocity: t.velocity, sound_pitch: t.pitch })
}

/// Выстрел без стрелка. Бросаемую сущность движок создаёт только от живого существа, поэтому
/// её создаёт `summon`, а данные снаряд получает при входе в мир ([`join_level`]).
pub(crate) fn launch(host: &mut dyn ServerHost, dim: &str, at: DVec3, motion: DVec3, stack: &ItemStack, damage: f32) {
    let Some(ti) = type_for(stack.item().id(&*host).as_str()) else { return };
    let ty = TYPES[ti];
    let mut one = stack.clone();
    if one.set_count(1).is_err() {
        return;
    }
    let base = crate::factory::rotate(DVec3::new(0.0, 0.1, 0.0), 360.0 * fx::rand(), 2);
    for i in 0..ty.split {
        let mut m = motion;
        if ty.split > 1 {
            let turn = i as f64 * 360.0 / ty.split as f64 + 40.0 * (fx::rand() - 0.5);
            m += look_at(crate::factory::rotate(base, turn, 2), motion);
        }
        let moved = (m + DVec3::new(0.0, -0.05 * ty.gravity as f64, 0.0)) * ty.drag as f64;
        let p = Proj { dim: dim.to_owned(), ty: ti, stack: one.clone(), moved, recovery: 0.0, damage, stuck: None };
        let lock = || LAUNCH.lock().unwrap_or_else(|e| e.into_inner());
        *lock() = (Some(p.clone()), None);
        host.commands().run_command(&format!(
            "execute in {dim} run summon {KIND} {:.4} {:.4} {:.4} {{NoGravity:1b,Motion:[{:.6},{:.6},{:.6}]}}",
            at.x, at.y, at.z, moved.x, moved.y, moved.z
        ));
        if let Some(id) = std::mem::take(&mut *lock()).1 {
            save(host, id, &p);
        }
    }
}

/// `ShootableGadgetItemMethods.shouldSwap`: is it the other hand's turn, where there are two of `gun`.
pub(crate) fn should_swap(host: &mut dyn ServerHost, player: PlayerRef, hand: Hand, held: &ItemStack, gun: &str) -> bool {
    let living = LivingRef::new(player.entity());
    let mut held = held.clone();
    let main = hand == Hand::Main;
    let is_swap = crate::package::own(&held, SHAPER_SWAP).is_some();
    let gun_in_other = living.hand_item(&*host, other(hand)).is_some_and(|s| s.item().id(&*host).as_str() == gun);
    if main && is_swap && gun_in_other {
        return true;
    }
    if main && !is_swap && gun_in_other {
        crate::package::set_component(&mut held, SHAPER_SWAP, Some(Tag::Compound(Compound::new())));
    }
    if !main && is_swap {
        crate::package::set_component(&mut held, SHAPER_SWAP, None);
    }
    if !main && gun_in_other {
        if let Some(mut m) = living.hand_item(&*host, Hand::Main) {
            crate::package::set_component(&mut m, SHAPER_SWAP, None);
            let _ = living.set_hand_item(host, Hand::Main, Some(m));
        }
    }
    let _ = living.set_hand_item(host, hand, Some(held));
    false
}

/// `PotatoCannonItem.use` на сервере.
fn fire(host: &mut dyn ServerHost, player: PlayerRef, hand: Hand, held: &ItemStack) -> Option<InteractionResult> {
    let ent = player.entity();
    let living = LivingRef::new(ent);
    let gun_in_other = is_cannon(&*host, living.hand_item(&*host, other(hand)).as_ref());
    if should_swap(host, player, hand, held, CANNON) {
        return Some(InteractionResult::Fail);
    }
    let main = hand == Hand::Main;
    let held = living.hand_item(&*host, hand)?;
    let Some((ammo_stack, ti, from)) = ammo(&*host, player) else { return None };
    let ty = TYPES[ti];
    let level = ent.level(&*host)?;
    let dim = level.dimension().id(&*host)?.to_string();
    let eye = DVec3::from_array(ent.eye_position(&*host)?);
    let [yaw, pitch] = ent.rotation(&*host)?;
    // Основная рука сервера — правая (сторону рук клиента игра серверу не сообщает).
    let flip = if main { -1.0 } else { 1.0 };
    let barrel = barrel_vec(eye, yaw, pitch, flip, DVec3::new(0.75, -0.15, 1.5));
    let correction = barrel_vec(eye, yaw, pitch, flip, DVec3::new(-0.05, 0.0, 0.0)) - eye;
    let look = crate::package::look_angle(yaw, pitch);
    let motion = (look + correction).normalize_or_zero() * 2.0 * ty.velocity as f64;
    let sound_pitch = ty.pitch + (fx::rand() as f32 - 0.5) / 4.0;
    let spray = ty.split > 1;
    let spray_base = crate::factory::rotate(DVec3::new(0.0, 0.1, 0.0), 360.0 * fx::rand(), 2);
    let spray_change = 360.0 / ty.split as f64;
    let mut one = ammo_stack.clone();
    let _ = one.set_count(1);
    let recovery_level = enchant_level(&held, "create:potato_recovery");
    let recovery = if recovery_level > 0 { 0.125 + recovery_level as f32 * 0.125 } else { 0.0 };
    let kind = mod_api::Identifier::parse(KIND).ok()?;
    for i in 0..ty.split {
        let mut m = motion;
        if spray {
            let imperfection = 40.0 * (fx::rand() - 0.5);
            let off = crate::factory::rotate(spray_base, i as f64 * spray_change + imperfection, 2);
            m += look_at(off, motion);
        }
        let Some(proj) = host.spawn_projectile_from_rotation(living, &kind, &one, 0.0, 0.0, 0.0) else { continue };
        let pe = proj.entity();
        let id = pe.id();
        let _ = pe.set_no_gravity(host, true);
        let _ = pe.teleport_to(host, barrel.to_array(), None);
        // Первый тик Create: `(motion + g) * drag`.
        let moved = (m + DVec3::new(0.0, -0.05 * ty.gravity as f64, 0.0)) * ty.drag as f64;
        let _ = pe.set_velocity(host, moved.to_array());
        let p = Proj { dim: dim.clone(), ty: ti, stack: one.clone(), moved, recovery: if i != 0 { 0.0 } else { recovery }, damage: 1.0, stuck: None };
        save(host, id, &p);
        server(|s| s.insert(id, p));
    }

    if player.is_creative(&*host) != Some(true) {
        let rest = ammo_stack.shrink(1);
        match from {
            From::Hand(h) => {
                let _ = living.set_hand_item(host, h, rest);
            }
            From::Slot(i) => {
                let _ = player.set_inventory_slot(host, i, rest);
            }
        }
    }
    if !crate::backtank::can_absorb_damage(host, player, cfg::MAX_POTATO_CANNON_SHOTS.get()) {
        let _ = living.hurt_and_break(host, slot_of(hand), 1);
    }
    // `applyCooldown`.
    if ty.reload > 0 {
        let cd = if gun_in_other { ty.reload * 2 / 3 } else { ty.reload };
        let group = host.item_cooldown_group(&held);
        let _ = player.set_item_cooldown(host, &group, cd);
    }
    send_shot(host, &dim, player, barrel, look.normalize_or_zero(), &one, hand, sound_pitch);
    Some(InteractionResult::Success)
}

/// Тик снарядов уровня (после тика сущностей): скорость следующего тика, прилипание.
pub(crate) fn server_tick(host: &mut dyn ServerHost, level: LevelRef) {
    for id in std::mem::take(&mut *DISCARD.lock().unwrap_or_else(|e| e.into_inner())) {
        if let Some(e) = host.entity(id) {
            let _ = e.discard(host);
        }
    }
    let Some(dim) = level.dimension().id(&*host).map(|d| d.to_string()) else { return };
    let ids: Vec<(u32, Proj)> = server(|s| s.iter().filter(|(_, p)| p.dim == dim).map(|(k, v)| (*k, v.clone())).collect());
    for (id, mut p) in ids {
        let Some(e) = host.entity(id) else {
            server(|s| s.remove(&id));
            continue;
        };
        let ty = TYPES[p.ty];
        if let Some(mut st) = p.stuck {
            let target = host.entity(st.entity).filter(|t| host.living(*t).is_none_or(|l| l.alive(&*host) != Some(false)));
            match target.and_then(|t| t.position(&*host)) {
                Some(tp) => {
                    let tp = DVec3::from_array(tp);
                    let y = e.position(&*host).map_or(tp.y, |q| q[1]);
                    if y < tp.y - 0.1 {
                        let at = DVec3::from_array(e.position(&*host).unwrap_or(tp.to_array()));
                        pop(host, &dim, at, &p.stack, at);
                        let _ = e.discard(host);
                        server(|s| s.remove(&id));
                        continue;
                    }
                    st.fall += 0.007 * ty.gravity as f64;
                    st.offset.y -= st.fall;
                    let _ = e.teleport_to(host, (tp + st.offset).to_array(), None);
                    let _ = e.set_velocity(host, [0.0; 3]);
                    p.stuck = Some(st);
                    p.moved = DVec3::ZERO;
                }
                None => {
                    // Цель пропала: снаряд снова летит (`getStuckEntity() == null`).
                    p.stuck = None;
                    p.moved = DVec3::new(0.0, -0.05 * ty.gravity as f64, 0.0) * ty.drag as f64;
                    let _ = e.set_velocity(host, p.moved.to_array());
                }
            }
        } else {
            let water = e.is_in_water(&*host).unwrap_or(false);
            p.moved = next_motion(p.moved, &ty, water);
            let now = e.velocity(&*host).map_or(DVec3::ZERO, DVec3::from_array);
            // `push` помечает импульс: клиенты получают скорость в этот же тик.
            let _ = e.push(host, (p.moved - now).to_array());
        }
        server(|s| s.insert(id, p));
    }
    collisions(host, level, &dim);
}

/// `pop`: частицы предмета клиентам и звук попадания.
fn pop(host: &mut dyn ServerHost, dim: &str, hit: DVec3, stack: &ItemStack, pos: DVec3) {
    let item = stack.item().id(&*host).to_string();
    send_hit(host, dim, hit, &item);
    hit_sound(host, dim, pos);
}

/// `PotatoProjectileEntity.playHitSound`: `AllSoundEvents.POTATO_HIT` в центре блока.
fn hit_sound(host: &mut dyn ServerHost, dim: &str, at: DVec3) {
    let Some(level) = level_of(&*host, dim) else { return };
    let c = at.floor() + 0.5;
    crate::sounds::play(host, level, "create:potato_hit", c.to_array(), mod_api::SoundSource::Players, 1.0, 1.0);
}

fn discard(host: &mut dyn ServerHost, id: u32) {
    server(|s| s.remove(&id));
    if !host.entity(id).is_some_and(|e| e.discard(host)) {
        DISCARD.lock().unwrap_or_else(|e| e.into_inner()).push(id);
    }
}

/// Выронить предмет снаряда (`spawnAtLocation`).
fn drop_at(host: &mut dyn ServerHost, id: u32, stack: ItemStack) {
    if stack.count() == 0 {
        return;
    }
    if let Some(e) = host.entity(id) {
        let _ = e.spawn_at_location(host, stack, 0.0);
    }
}

fn drop_stack(host: &mut dyn ServerHost, ty: &PType) -> Option<ItemStack> {
    crate::sawing::stack_of(&*host, ty.drop?, 1)
}

/// Возврат или `dropStack` после попадания.
fn leftovers(host: &mut dyn ServerHost, id: u32, p: &Proj) {
    if (fx::rand() as f32) <= p.recovery {
        let mut one = p.stack.clone();
        let _ = one.set_count(1);
        drop_at(host, id, one);
    } else if let Some(s) = drop_stack(host, &TYPES[p.ty]) {
        drop_at(host, id, s);
    }
}

/// `projectile_impact` для снаряда пушки: `onHitEntity` / `onHitBlock`.
pub(crate) fn impact(host: &mut dyn ServerHost, e: &mod_api::ProjectileImpactEvent<'_>) -> Flow {
    if e.kind != KIND {
        return Flow::Continue;
    }
    let id = e.projectile;
    let Some(p) = server(|s| s.get(&id).cloned()) else {
        discard(host, id);
        return Flow::Cancel;
    };
    let at = DVec3::from_array(e.at);
    match e.entity {
        Some(target) => hit_entity(host, id, &p, target, e.entity_kind, at, e.owner),
        None => hit_block(host, id, &p, IVec3::from_array(e.block), IVec3::from_array(e.face), at),
    }
    Flow::Cancel
}

fn effect(host: &mut dyn ServerHost, living: LivingRef, id: &str, ticks: i32, amp: i32) {
    if let Some(k) = host.effect_key(id) {
        let _ = living.add_effect(host, &ActiveEffect::new(k, ticks, amp, false, true, true));
    }
}

/// `onHitEntity`, когда цель — другой снаряд: он лопается от удара (`hurt`), как и этот.
fn collide(host: &mut dyn ServerHost, id: u32, other: u32, hit: DVec3) {
    let (Some(a), Some(b)) = (server(|s| s.get(&id).cloned()), server(|s| s.get(&other).cloned())) else { return };
    let (Some(ea), Some(eb)) = (host.entity(id), host.entity(other)) else { return };
    if a.stuck.is_some() || (ea.tick_count(&*host).unwrap_or(0) < 10 && eb.tick_count(&*host).unwrap_or(0) < 10) {
        return;
    }
    if a.ty != b.ty {
        for e in [ea, eb] {
            let owner = host.projectile(e).and_then(|p| p.owner(&*host)).map(|o| o.id());
            if let Some(p) = host.players().server_players().into_iter().find(|p| Some(p.entity().id()) == owner) {
                crate::advancements::award(host, p, crate::advancements::Builtin::PotatoCannonCollide);
            }
        }
    }
    let at = |host: &dyn Host, e: EntityRef| e.position(host).map_or(hit, DVec3::from_array);
    let (pa, pb) = (at(&*host, ea), at(&*host, eb));
    pop(host, &a.dim, hit, &a.stack, pa);
    pop(host, &b.dim, pb, &b.stack, pb);
    leftovers(host, id, &a);
    hit_sound(host, &a.dim, pa);
    discard(host, other);
    discard(host, id);
}

/// Пролёт точки `from` на `by` через коробку: доля пути до входа.
fn swept(from: DVec3, by: DVec3, lo: DVec3, hi: DVec3) -> Option<f64> {
    let (mut t0, mut t1) = (0.0f64, 1.0f64);
    for i in 0..3 {
        if by[i].abs() < 1e-12 {
            if from[i] < lo[i] || from[i] > hi[i] {
                return None;
            }
            continue;
        }
        let (a, b) = ((lo[i] - from[i]) / by[i], (hi[i] - from[i]) / by[i]);
        t0 = t0.max(a.min(b));
        t1 = t1.min(a.max(b));
    }
    (t0 <= t1).then_some(t0)
}

/// Встречи снарядов на следующем шаге. Движок их не ищет: у снежка, на шаблоне которого
/// сделан снаряд, нет `isPickable`.
fn collisions(host: &mut dyn ServerHost, level: LevelRef, dim: &str) {
    let all: Vec<(u32, bool, DVec3, DVec3, [DVec3; 2])> = server(|s| {
        s.iter().filter(|(_, p)| p.dim == dim).map(|(k, p)| (*k, p.stuck.is_some(), p.moved)).collect::<Vec<_>>()
    })
    .into_iter()
    .filter_map(|(id, stuck, moved)| {
        let e = host.entity(id)?;
        let b = e.bounding_box(&*host)?.map(DVec3::from_array);
        Some((id, stuck, DVec3::from_array(e.position(&*host)?), moved, b))
    })
    .collect();
    let mut gone = std::collections::HashSet::new();
    for (id, stuck, at, moved, _) in &all {
        if *stuck || gone.contains(id) {
            continue;
        }
        let near = all
            .iter()
            .filter(|o| o.0 != *id && !gone.contains(&o.0))
            .filter_map(|o| Some((swept(*at, *moved, o.4[0] - 0.3, o.4[1] + 0.3)?, o.0)))
            .min_by(|a, b| a.0.total_cmp(&b.0));
        let Some((t, other)) = near else { continue };
        let hit = *at + *moved * t;
        if level.clip(&*host, at.to_array(), hit.to_array(), mod_api::ClipBlock::Collider, mod_api::ClipFluid::None).is_some_and(|c| !c.miss) {
            continue;
        }
        collide(host, *id, other, hit);
        if server(|s| !s.contains_key(id)) {
            gone.extend([*id, other]);
        }
    }
}

/// `PotatoProjectileEntityHitAction.execute`.
fn run_entity_hit(host: &mut dyn ServerHost, action: EntityHit, stack: &ItemStack, target: EntityRef, kind: &str) -> bool {
    let living = host.living(target);
    match action {
        EntityHit::SetOnFire(t) => {
            let _ = target.set_remaining_fire_ticks(host, t);
            false
        }
        EntityHit::Potion { effect: id, level, ticks, recoverable } => {
            if let Some(l) = living {
                effect(host, l, id, ticks, level - 1);
            }
            !recoverable
        }
        EntityHit::Food(list) => {
            if let Some(l) = living {
                for (id, t, a) in list {
                    effect(host, l, id, *t, *a);
                }
            }
            true
        }
        EntityHit::Chorus(d) => {
            let Some(l) = living else { return false };
            let Some(pos) = target.position(&*host).map(DVec3::from_array) else { return false };
            let Some(level) = target.level(&*host) else { return false };
            let (min_y, height) = level.height(&*host).unwrap_or((-64, 384));
            let (min_y, height) = (min_y as f64, height as f64);
            for _ in 0..16 {
                let x = pos.x + (fx::rand() - 0.5) * d;
                let dy = (fx::rand() * d as i32 as f64).floor() - (d / 2.0).floor();
                let y = (pos.y + dy).clamp(min_y, min_y + height - 1.0);
                let z = pos.z + (fx::rand() - 0.5) * d;
                if l.random_teleport(host, [x, y, z], None) {
                    let _ = target.stop_riding(host);
                    let sound = if kind == "minecraft:fox" { "minecraft:entity.fox.teleport" } else { "minecraft:item.chorus_fruit.teleport" };
                    crate::sounds::play(host, level, sound, pos.to_array(), mod_api::SoundSource::Players, 1.0, 1.0);
                    let _ = target.play_sound(host, sound, 1.0, 1.0);
                    let _ = target.set_velocity(host, [0.0; 3]);
                    return true;
                }
            }
            false
        }
        EntityHit::CureZombieVillager => {
            let weak = living.is_some_and(|l| host.effect_key("minecraft:weakness").is_some_and(|w| l.effect(&*host, w).is_some()));
            if kind != "minecraft:zombie_villager" || !weak {
                return run_entity_hit(host, EntityHit::Food(GOLDEN_APPLE), stack, target, kind);
            }
            cure_zombie(host, target);
            true
        }
        EntityHit::SuspiciousStew => {
            if let Some(l) = living {
                for (id, t) in stew_effects(&*host, stack) {
                    effect(host, l, &id, t, 0);
                }
            }
            false
        }
    }
}

/// `SuspiciousStewEffects` стопки: `(эффект, длительность)`.
fn stew_effects(host: &dyn Host, stack: &ItemStack) -> Vec<(String, i32)> {
    let _ = host;
    let Some(Tag::List(list)) = crate::package::own(stack, "minecraft:suspicious_stew_effects") else { return Vec::new() };
    list.iter()
        .filter_map(|t| {
            let Tag::Compound(c) = t else { return None };
            let id = match get(c, "id") {
                Some(Tag::String(s)) => s.to_string_lossy(),
                _ => return None,
            };
            let d = match get(c, "duration") {
                Some(Tag::Int(d)) => *d,
                _ => 160,
            };
            Some((id, d))
        })
        .collect()
}

/// `CureZombieVillager`: фейковый игрок «Converter» кормит зомби-жителя золотым яблоком.
fn cure_zombie(host: &mut dyn ServerHost, target: EntityRef) {
    const CONVERTER: u128 = 0xbe12d3dc_27d3_4992_8c97_66be53fd49c5;
    let Some(level) = target.level(&*host) else { return };
    let Some(pos) = target.position(&*host) else { return };
    let Some(apple) = crate::sawing::stack_of(&*host, "minecraft:golden_apple", 1) else { return };
    let Some(fake) = host.fake_player(level, CONVERTER, "Converter") else { return };
    let eye = [pos[0], pos[1] + 1.0, pos[2] - 1.0];
    let setup = mod_api::PlayerActionSetup::new(Some(apple), eye, 0.0, 0.0, false);
    let _ = fake.perform_action_scoped(host, mod_api::PlayerAction::InteractOn { hand: Hand::Main, target, location: pos }, setup);
}

/// `LivingEntity.knockback(strength, x, z)`.
pub(crate) fn knockback(host: &mut dyn ServerHost, target: EntityRef, strength: f64, x: f64, z: f64) {
    let Some(l) = host.living(target) else { return };
    let strength = strength * (1.0 - l.attribute_value(&*host, "minecraft:knockback_resistance").unwrap_or(0.0));
    if strength <= 0.0 {
        return;
    }
    let v = target.velocity(&*host).map_or(DVec3::ZERO, DVec3::from_array);
    let d = DVec3::new(x, 0.0, z).normalize_or_zero() * strength;
    let ground = target.on_ground(&*host).unwrap_or(false);
    let new = DVec3::new(v.x / 2.0 - d.x, if ground { (v.y / 2.0 + strength).min(0.4) } else { v.y }, v.z / 2.0 - d.z);
    let uuid = target.uuid(host);
    let player = uuid.and_then(|u| host.player(u));
    match player {
        Some(p) => {
            let _ = p.set_velocity(host, new.to_array());
        }
        None => {
            let _ = target.push(host, (new - v).to_array());
        }
    }
}

fn hit_entity(host: &mut dyn ServerHost, id: u32, p: &Proj, target_id: u32, kind: &str, hit: DVec3, owner: u32) {
    if p.stuck.is_some() {
        return;
    }
    let Some(target) = host.entity(target_id) else { return };
    if kind == KIND {
        collide(host, id, target_id, hit);
        return;
    }
    let living = host.living(target);
    let monster = target.classification(&*host) == Some(mod_api::MobCategory::Monster);
    if living.is_some_and(|l| l.alive(&*host) == Some(false)) {
        return;
    }
    let ty = TYPES[p.ty];
    let pos = host.entity(id).and_then(|e| e.position(&*host)).map_or(hit, DVec3::from_array);
    pop(host, &p.dim, hit, &p.stack, pos);
    // `WitherBoss.isPowered`: здоровье не больше половины.
    if kind == "minecraft:wither" {
        if let Some(l) = living {
            let (h, m) = (l.health(&*host).unwrap_or(0.0), l.max_health(&*host).unwrap_or(1.0));
            if h <= m / 2.0 {
                return;
            }
        }
    }
    if let Some(a) = ty.pre {
        if run_entity_hit(host, a, &p.stack, target, kind) {
            return;
        }
    }
    let enderman = kind == "minecraft:enderman";
    let fire = target.fire_ticks(&*host).unwrap_or(0);
    let projectile = host.entity(id);
    let owner_ent = if owner != 0 { host.entity(owner) } else { None };
    let damage = ty.damage as f32 * p.damage;
    let hurt = crate::fx::hurt_typed(host, target, DAMAGE_TYPE, "minecraft:thrown", damage, projectile, owner_ent);
    // `PotatoProjectileEntityMixin`: only the mounted cannon shoots without a player. Right after the hit,
    // whatever it answered.
    if owner == 0 && kind == "minecraft:phantom" && living.is_some_and(|l| l.alive(&*host) == Some(false) || l.health(&*host).is_some_and(|h| h <= 0.0)) {
        if let Some(level) = crate::level_of(&*host, &p.dim) {
            crate::simulated::awards::nearby(host, level, hit.floor().as_ivec3(), "aeronautics:ghostbuster", 30.0);
        }
    }
    if hurt != Some(true) {
        let _ = target.set_remaining_fire_ticks(host, fire);
        discard(host, id);
        return;
    }
    if enderman {
        return;
    }
    let recovered = match ty.on_entity {
        Some(a) => run_entity_hit(host, a, &p.stack, target, kind),
        None => false,
    };
    if !recovered {
        leftovers(host, id, p);
    }
    let Some(living) = living else {
        hit_sound(host, &p.dim, pos);
        discard(host, id);
        return;
    };
    if ty.reload < 10 {
        let _ = target.set_invulnerable_time(host, ty.reload + 10);
    }
    let kb = ty.knockback as f64;
    if kb > 0.0 {
        let m = DVec3::new(p.moved.x, 0.0, p.moved.z).normalize_or_zero();
        if m.length_squared() > 0.0 {
            knockback(host, target, kb * 0.6, -m.x, -m.z);
        }
    }
    // `ClientboundGameEventPacket.ARROW_HIT_PLAYER`: стрелку — звук попадания по игроку.
    let tu = target.uuid(host);
    let target_player = tu.and_then(|u| host.player(u));
    if let (Some(_), Some(o)) = (target_player, owner_ent) {
        if o.id() != target.id() {
            let ou = o.uuid(host);
            if let Some(op) = ou.and_then(|u| host.player(u)) {
                let who = crate::create::uuid_text(op.uuid());
                let _ = host
                    .commands()
                    .run_command(&format!("execute as {who} at @s run playsound minecraft:entity.arrow.hit_player player @s ~ ~ ~ 0.18 0.45"));
            }
        }
    }
    // Potatoes in inventory or missed shots don't count. Match the actual
    // upstream living target result: a dead monster, or another player hit.
    if let Some(shooter) = owner_ent.and_then(|e| e.uuid(host)).and_then(|uuid| host.player(uuid))
        && (monster && living.alive(&*host) == Some(false)
            || target_player.is_some_and(|p| p != shooter))
    {
        crate::advancements::award(host, shooter, crate::advancements::Builtin::PotatoCannon);
    }
    if ty.sticky && living.alive(&*host) != Some(false) {
        let tp = target.position(&*host).map_or(pos, DVec3::from_array);
        let mut np = p.clone();
        np.stuck = Some(Stuck { entity: target_id, offset: pos - tp, fall: 0.0 });
        np.moved = DVec3::ZERO;
        if let Some(e) = host.entity(id) {
            let _ = e.set_velocity(host, [0.0; 3]);
        }
        save(host, id, &np);
        server(|s| s.insert(id, np));
    } else {
        discard(host, id);
    }
}

fn empty_at(host: &dyn Host, level: LevelRef, p: IVec3) -> bool {
    level.block_state(host, p.to_array()).and_then(|b| host.block_state_string(b)).is_none_or(|s| kinetics::block_of(&s).ends_with("air"))
}

/// `PotatoProjectileBlockHitAction.execute`.
fn run_block_hit(host: &mut dyn ServerHost, action: BlockHit, dim: &str, hit: IVec3, face: IVec3, at: DVec3) -> bool {
    let Some(level) = level_of(&*host, dim) else { return true };
    let place = hit + face;
    let replaceable = level.block_state(&*host, place.to_array()).and_then(|b| host.block_states().replaceable(b)).unwrap_or(false);
    match action {
        // `PlantCrop`: блок посадки должен быть `SpecialPlantable`, а ванильные посадки
        // (`CropBlock`) в NeoForge 1.21.1 его не реализуют — Create ничего не сажает.
        BlockHit::PlantCrop => false,
        BlockHit::PlaceOnGround(block) => {
            if !replaceable {
                return false;
            }
            if face == IVec3::Y {
                if let Some(s) = host.block_state_id(block) {
                    let _ = level.set_block(host, place.to_array(), s, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS);
                }
            } else {
                let mut y = at.y - 0.5;
                if !empty_at(&*host, level, place + IVec3::Y) {
                    y = y.min(place.y as f64);
                }
                if !empty_at(&*host, level, place - IVec3::Y) {
                    y = y.max(place.y as f64);
                }
                let cmd = format!(
                    "execute in {dim} run summon minecraft:falling_block {} {} {} {{BlockState:\"{block}\",Time:1}}",
                    place.x as f64 + 0.5,
                    y,
                    place.z as f64 + 0.5
                );
                let _ = host.commands().run_command(&cmd);
            }
            true
        }
    }
}

fn hit_block(host: &mut dyn ServerHost, id: u32, p: &Proj, block: IVec3, face: IVec3, at: DVec3) {
    let pos = host.entity(id).and_then(|e| e.position(&*host)).map_or(at, DVec3::from_array);
    pop(host, &p.dim, at, &p.stack, pos);
    let done = match TYPES[p.ty].on_block {
        Some(a) => run_block_hit(host, a, &p.dim, block, face, at),
        None => false,
    };
    if !done {
        leftovers(host, id, p);
    }
    discard(host, id);
}

// ───────────────────────── сообщения ─────────────────────────

/// `PotatoCannonPacket`.
#[derive(Clone, Debug, PartialEq, mod_api::PayloadCodec)]
pub struct ShotMsg {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub mx: f64,
    pub my: f64,
    pub mz: f64,
    pub item: String,
    pub main: bool,
    pub pitch: f32,
    pub own: bool,
}

/// Частицы `pop` (на клиенте Create их рисует сам снаряд).
#[derive(Clone, Debug, PartialEq, mod_api::PayloadCodec)]
pub struct HitMsg {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub item: String,
}

pub(crate) static SHOT_TO_CLIENT: OnceLock<mod_api::ToClient<ShotMsg>> = OnceLock::new();
pub(crate) static HIT_TO_CLIENT: OnceLock<mod_api::ToClient<HitMsg>> = OnceLock::new();

pub(crate) fn near_players(host: &mut dyn ServerHost, dim: &str, at: DVec3, range: f64) -> Vec<PlayerRef> {
    host.players()
        .server_players()
        .into_iter()
        .filter(|p| {
            let e = p.entity();
            let same = e.level(&*host).and_then(|l| l.dimension().id(&*host)).is_some_and(|d| d == dim);
            same && e.position(&*host).is_some_and(|q| DVec3::from_array(q).distance(at) < range)
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn send_shot(host: &mut dyn ServerHost, dim: &str, shooter: PlayerRef, at: DVec3, motion: DVec3, ammo: &ItemStack, hand: Hand, pitch: f32) {
    let Some(tok) = SHOT_TO_CLIENT.get() else { return };
    let item = ammo.item().id(&*host).to_string();
    for p in near_players(host, dim, at, 128.0) {
        let own = p.uuid() == shooter.uuid();
        let msg = ShotMsg { x: at.x, y: at.y, z: at.z, mx: motion.x, my: motion.y, mz: motion.z, item: item.clone(), main: hand == Hand::Main, pitch, own };
        let _ = tok.send(host, p, &msg);
    }
}

fn send_hit(host: &mut dyn ServerHost, dim: &str, at: DVec3, item: &str) {
    let Some(tok) = HIT_TO_CLIENT.get() else { return };
    let msg = HitMsg { x: at.x, y: at.y, z: at.z, item: item.to_owned() };
    for p in near_players(host, dim, at, 64.0) {
        let _ = tok.send(host, p, &msg);
    }
}

// ───────────────────────── клиент ─────────────────────────

#[derive(Default)]
struct Vis {
    stack: Option<ItemStack>,
    render: Option<Render>,
    stuck: Option<DVec3>,
    prev: Option<DVec3>,
    cur: Option<DVec3>,
    vel: DVec3,
    seen: bool,
}

#[derive(Default)]
struct Client {
    /// `ShootableGadgetRenderHandler`: отдача рук.
    left: f32,
    right: f32,
    last_left: f32,
    last_right: f32,
    dont_left: bool,
    dont_right: bool,
    shots: Vec<ShotMsg>,
    hits: Vec<HitMsg>,
    projs: HashMap<u32, Vis>,
    camera: DVec3,
}

static CLIENT: Mutex<Option<Client>> = Mutex::new(None);

fn client<R>(f: impl FnOnce(&mut Client) -> R) -> R {
    let mut g = CLIENT.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Client::default))
}

pub(crate) fn client_clear() {
    *CLIENT.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

pub(crate) fn on_shot(msg: ShotMsg) {
    client(|c| {
        if c.shots.len() < 64 {
            c.shots.push(msg)
        }
    });
}

pub(crate) fn on_hit(msg: HitMsg) {
    client(|c| {
        if c.hits.len() < 64 {
            c.hits.push(msg)
        }
    });
}

static AIR: OnceLock<mod_api::ParticleKey> = OnceLock::new();

pub(crate) fn air() -> Option<mod_api::ParticleKey> {
    AIR.get().copied()
}

pub(crate) fn right_hand(host: &dyn ClientHost, main: bool) -> bool {
    main != host.gui_options().main_hand_left
}

/// Ход камеры для поворота снарядов к ней (кадр рисования снарядов хоста не имеет).
pub(crate) fn frame(host: &dyn ClientHost) {
    if let Some(cam) = host.camera() {
        client(|c| c.camera = DVec3::from_array(cam.position));
    }
}

/// Тик клиента: отдача, выстрелы и попадания, данные снарядов для рисования.
pub(crate) fn client_tick(host: &mut dyn ClientHost) {
    client(|c| {
        c.last_left = c.left;
        c.last_right = c.right;
        c.left *= 0.8;
        c.right *= 0.8;
    });
    let (shots, hits) = client(|c| (std::mem::take(&mut c.shots), std::mem::take(&mut c.hits)));
    let camera = host.camera().map(|c| DVec3::from_array(c.position));
    for s in shots {
        let at = DVec3::new(s.x, s.y, s.z);
        if camera.is_some_and(|c| c.distance(at) > 100.0) {
            continue;
        }
        let motion = DVec3::new(s.mx, s.my, s.mz);
        // `PotatoCannonRenderHandler.beforeShoot`.
        if let Some(stack) = crate::sawing::stack_of(&*host, &s.item, 1) {
            if let Some(opts) = host.item_particle_options(&stack) {
                for _ in 0..2 {
                    let m = offset_randomly(motion * 0.1, 0.025);
                    host.add_particle(&opts, at.to_array(), m.to_array());
                    let m2 = offset_randomly(motion * 2.0, 0.5);
                    if let Some(&k) = AIR.get() {
                        host.add_particle(&mod_api::ParticleOptions::simple(k), at.to_array(), m2.to_array());
                    }
                }
            }
        }
        if s.own {
            let right = right_hand(&*host, s.main);
            client(|c| {
                if right {
                    c.right = 0.2;
                    c.dont_right = false;
                } else {
                    c.left = 0.2;
                    c.dont_left = false;
                }
            });
        }
        // `PotatoProjectileEntity.playLaunchSound`: `FWOOMP` у ствола.
        let snd = mod_api::SoundPlay::at("create:fwoomp", mod_api::SoundSource::Players, at.to_array()).with_volume(1.0).with_pitch(s.pitch);
        let _ = host.play_local_sound(&snd, 0);
    }
    for h in hits {
        let Some(stack) = crate::sawing::stack_of(&*host, &h.item, 1) else { continue };
        let Some(opts) = host.item_particle_options(&stack) else { continue };
        for _ in 0..7 {
            let m = offset_randomly(DVec3::ZERO, 0.25);
            host.add_particle(&opts, [h.x, h.y, h.z], m.to_array());
        }
    }
    // Снаряды, которые просил рисовальщик.
    let ids: Vec<u32> = client(|c| c.projs.keys().copied().collect());
    for id in ids {
        let Some(e) = host.entity(id) else {
            client(|c| c.projs.remove(&id));
            continue;
        };
        let pos = e.position(&*host).map(DVec3::from_array);
        let vel = e.velocity(&*host).map_or(DVec3::ZERO, DVec3::from_array);
        let data = DATA.get_existing(host, Holder::Entity(id)).ok().flatten();
        let (stack, stuck) = match &data {
            Some(c) => {
                let s = match get(c, "Item") {
                    Some(Tag::Compound(s)) if !s.is_empty() => ItemStack::from_nbt(&*host, s),
                    _ => None,
                };
                (s, tag_vec(get(c, "StuckOffset")))
            }
            None => (None, None),
        };
        let render = stack.as_ref().map(|s| TYPES[type_for(s.item().id(&*host).as_str()).unwrap_or(FALLBACK)].render);
        client(|c| {
            let v = c.projs.entry(id).or_default();
            v.prev = v.cur.or(pos);
            v.cur = pos;
            v.vel = vel;
            v.stack = stack;
            v.render = render;
            v.stuck = stuck;
            v.seen = false;
        });
    }
}

/// `entityRandom`: `(hash * 31) % max` с остатком знака Java.
fn entity_random(id: u32, max: i32) -> f32 {
    let h = (id as i32).wrapping_mul(0x2F6B_4A35) & 0x7FFF_FFFF;
    (h.wrapping_mul(31) % max) as f32
}

fn deg(r: f64) -> f32 {
    r.to_degrees() as f32
}

const X: [f32; 3] = [1.0, 0.0, 0.0];
const Y: [f32; 3] = [0.0, 1.0, 0.0];
const Z: [f32; 3] = [0.0, 0.0, 1.0];

/// `PotatoProjectileRenderer`.
struct Renderer;

impl mod_api::EntityRenderer for Renderer {
    fn submit(&self, entity: &mod_api::EntityRenderState, draw: &mut dyn BlockEntityDrawContext) -> Result<(), String> {
        let id = entity.id;
        let got = client(|c| {
            let cam = c.camera;
            let v = c.projs.entry(id).or_default();
            v.seen = true;
            v.stack.clone().map(|s| (s, v.render, v.stuck, v.prev, v.cur, v.vel, cam))
        });
        let Some((stack, render, stuck, prev, cur, vel, cam)) = got else { return Ok(()) };
        draw.push();
        // `translate(0, bbHeight / 2 - 1/8, 0)`: у снаряда 0.25 в высоту — ноль.
        let billboard = |draw: &mut dyn BlockEntityDrawContext| {
            let pos = match (prev, cur) {
                (Some(a), Some(b)) => a.lerp(b, entity.partial as f64),
                (_, Some(b)) => b,
                _ => cam,
            };
            let diff = pos + DVec3::new(0.0, 0.125, 0.0) - cam;
            draw.rotate_about(Y, deg(diff.x.atan2(diff.z)) + 180.0, [0.0; 3]);
            draw.rotate_about(X, deg(diff.y.atan2((diff.x * diff.x + diff.z * diff.z).sqrt())), [0.0; 3]);
        };
        match (stuck, render.unwrap_or(Render::Billboard)) {
            (Some(off), _) => draw.rotate_about(Y, deg(off.x.atan2(off.z)), [0.0; 3]),
            (None, Render::Billboard) => billboard(draw),
            (None, Render::Tumble) => {
                billboard(draw);
                draw.rotate_about(Z, entity.age * 2.0 * entity_random(id, 16), [0.0; 3]);
                draw.rotate_about(X, entity.age * entity_random(id, 32), [0.0; 3]);
            }
            (None, Render::TowardMotion { offset, spin }) => {
                let d = vel;
                draw.rotate_about(Y, deg(d.x.atan2(d.z)), [0.0; 3]);
                draw.rotate_about(X, 270.0 + deg(d.y.atan2(-(d.x * d.x + d.z * d.z).sqrt())), [0.0; 3]);
                draw.rotate_about(Y, entity.age * 20.0 * spin + entity_random(id, 360), [0.0; 3]);
                draw.rotate_about(Z, -(offset as f32), [0.0; 3]);
            }
        }
        draw.item(&stack, ItemDisplayContext::Ground, None, 0);
        draw.pop();
        Ok(())
    }
}

pub(crate) fn register_renderers(e: &mut mod_api::RegisterEntityRenderersEvent<'_>) {
    e.renderers.register(KIND.into(), Arc::new(Renderer));
}

/// `AirParticle` с `AirParticleData(drag 1, speed 1/4)`: летит от точки к точке + скорость,
/// закручиваясь; кадры `generic_7..0` по возрасту, прозрачность 0.25.
/// `AirParticle` с `AirParticleData(1, speed)`: время жизни — путь / `speed`, не больше 60.
struct Air {
    speed: f64,
    drag: f64,
}

fn hash01(seed: u64) -> f64 {
    let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0xD1B5_4A32_D192_ED03;
    x ^= x >> 31;
    x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 27;
    (x >> 11) as f64 / (1u64 << 53) as f64
}

impl mod_api::ParticleProvider for Air {
    fn tick(&self, p: &mut mod_api::ModParticle) {
        if p.age <= 1 && p.state == [0.0; 4] {
            let o = p.previous;
            p.state = [o[0], o[1], o[2], 1.0];
            let len = DVec3::from_array(p.velocity).length();
            if len == 0.0 {
                p.removed = true;
                return;
            }
            p.lifetime = ((len / self.speed) as i32).min(60);
        }
        air_step(p, DVec3::from_array(p.velocity), self.drag);
    }
}

/// `AirParticle.tick`: по пути `way` за время жизни, `progress` в степени `drag`.
fn air_step(p: &mut mod_api::ModParticle, way: DVec3, drag: f64) {
    let origin = DVec3::new(p.state[0], p.state[1], p.state[2]);
    let seed: u64 = origin.x.to_bits() ^ origin.y.to_bits().rotate_left(21) ^ origin.z.to_bits().rotate_left(42);
    let twirl_radius = hash01(seed) / 6.0;
    let twirl_offset = hash01(seed ^ 1) * 360.0;
    let axis = if hash01(seed ^ 2) < 0.5 { 0 } else { 2 };
    // `quadSize = 0.1 * (rand * 0.5 + 0.5) * 2 * 0.75`.
    p.size = (0.1 * (hash01(seed ^ 3) * 0.5 + 0.5) * 2.0 * 0.75) as f32;
    p.rgba = [1.0, 1.0, 1.0, 0.25];
    let lifetime = p.lifetime.max(1);
    let progress = (p.age as f64 / lifetime as f64).clamp(0.0, 1.0).powf(drag);
    let angle = (progress * 2.0 * 360.0 + twirl_offset) % 360.0;
    let twirl = crate::factory::rotate(DVec3::new(0.0, twirl_radius, 0.0), angle, axis);
    let target = origin + way;
    p.position = (origin.lerp(target, progress) + twirl).to_array();
    // `setSpriteFromAge`: `age * (8 - 1) / lifetime`.
    p.frame = ((p.age.max(0) as u32) * 7 / lifetime as u32).min(7);
}

/// `AirParticle` вертикального потока в жёлобе: `AirParticleData(drag, speed)` едут в x и z
/// скорости частицы, путь — в y (`chute::air_flow`).
struct ChuteAir;

impl mod_api::ParticleProvider for ChuteAir {
    fn tick(&self, p: &mut mod_api::ModParticle) {
        if p.age <= 1 && p.state == [0.0; 4] {
            let o = p.previous;
            let [speed, dy, drag] = p.velocity;
            p.state = [o[0], o[1], o[2], drag.max(0.01)];
            if dy == 0.0 || speed <= 0.0 {
                p.removed = true;
                return;
            }
            p.lifetime = ((dy.abs() / speed) as i32).min(60);
        }
        air_step(p, DVec3::new(0.0, p.velocity[1], 0.0), p.state[3]);
    }
}

/// `AirFlowParticle`: летит вдоль потока вентилятора, замедляясь к дальнему концу. В скорости —
/// ход (единичный) × (дальность + `PULL`, если поток тянет к вентилятору).
struct FanAir;

pub(crate) const PULL: f64 = 1000.0;

impl mod_api::ParticleProvider for FanAir {
    fn tick(&self, p: &mut mod_api::ModParticle) {
        let way = DVec3::from_array(p.velocity);
        let len = way.length();
        let pull = len > PULL;
        let max = if pull { len - PULL } else { len };
        if p.age <= 1 && p.state == [0.0; 4] {
            let o = p.previous;
            p.state = [o[0], o[1], o[2], if pull { max + 0.5 } else { 0.5 }];
            p.lifetime = 40;
        }
        let seed: u64 = p.state[0].to_bits() ^ p.state[1].to_bits().rotate_left(21) ^ p.state[2].to_bits().rotate_left(42);
        p.size = (0.1 * (hash01(seed) * 0.5 + 0.5) * 2.0 * 0.75) as f32;
        p.rgba = [1.0, 1.0, 1.0, 0.25];
        p.frame = ((p.age.max(0) as u32) * 7 / p.lifetime.max(1) as u32).min(7);
        let at = p.state[3];
        if len == 0.0 || at > max + 1.0 || at < -0.25 {
            p.removed = true;
            return;
        }
        let step = (max - (at - 1.0)) / 16.0;
        p.state[3] += if pull { -step } else { step };
        p.position = (DVec3::from_array(p.position) + way / len * step).to_array();
    }
}

pub(crate) fn register_particles(e: &mut mod_api::RegisterParticleProvidersEvent<'_>) {
    // Пушка: `AirParticleData(1, 1/4f)`; баллон: `AirParticleData(1, .05f)`.
    e.providers.register("create:air".into(), Arc::new(Air { speed: 0.25, drag: 1.0 }));
    e.providers.register("physblock:air_slow".into(), Arc::new(Air { speed: 0.05, drag: 1.0 }));
    e.providers.register("physblock:air_shot".into(), Arc::new(Air { speed: 0.1, drag: 0.5 }));
    e.providers.register("physblock:air_fan".into(), Arc::new(FanAir));
    e.providers.register("physblock:air_chute".into(), Arc::new(ChuteAir));
}

/// Модель вне первого лица: корпус и неподвижная шестерня.
struct CannonModel;

impl mod_api::SpecialModelRenderer for CannonModel {
    fn extract(&self, _host: &dyn ClientHost, _stack: &ItemStack, _config: &Tag) -> Result<Vec<mod_api::SpecialModelPart>, String> {
        const I: [f32; 12] = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0];
        Ok(vec![mod_api::SpecialModelPart::new(ITEM).with_transform(I), mod_api::SpecialModelPart::new(COG).with_transform(I)])
    }
}

const ITEM: &str = "create:item/potato_cannon/item";
const COG: &str = "create:item/potato_cannon/cog";

pub(crate) fn register_renderer(e: &mut mod_api::RegisterSpecialModelRendererEvent<'_>) {
    e.renderers.register(CANNON.to_string(), Arc::new(CannonModel));
}

/// `getAnimation(rightHand, pt)`.
fn animation(right: bool, pt: f32) -> f32 {
    client(|c| if right { c.last_right + (c.right - c.last_right) * pt } else { c.last_left + (c.left - c.last_left) * pt })
}

/// Предмет в руке от первого лица: `display.firstperson_*` модели и
/// `PotatoCannonItemRenderer.render` (шестерня крутится и раскручивается выстрелом).
fn draw_cannon(draw: &mut dyn BlockEntityDrawContext, right: bool, cog_angle: f32) {
    let i: f32 = if right { 1.0 } else { -1.0 };
    // `ItemTransform.apply`: перенос (0.25, 5, 0.75)/16, поворот XYZ (5, ±5, ±5).
    draw.translate([i * 0.25 / 16.0, 5.0 / 16.0, 0.75 / 16.0]);
    draw.rotate_about(X, 5.0, [0.0; 3]);
    draw.rotate_about(Y, i * 5.0, [0.0; 3]);
    draw.rotate_about(Z, i * 5.0, [0.0; 3]);
    draw.push();
    draw.translate([-0.5; 3]);
    if let Some(m) = crate::create::model_ref(ITEM) {
        let _ = draw.model(m, 0xFFFF_FFFF);
    }
    draw.pop();
    let offset = 0.5 / 16.0;
    draw.push();
    draw.translate([0.0, offset, 0.0]);
    draw.rotate_about(Z, cog_angle, [0.0; 3]);
    draw.translate([0.0, -offset, 0.0]);
    draw.translate([-0.5; 3]);
    if let Some(m) = crate::create::model_ref(COG) {
        let _ = draw.model(m, 0xFFFF_FFFF);
    }
    draw.pop();
}

/// `ShootableGadgetRenderHandler.onRenderPlayerHand` для пушки.
pub(crate) fn render_hand(host: &dyn ClientHost, e: &mut mod_api::RenderHandEvent<'_, '_>) -> Flow {
    let render = &*e.render;
    if !is_cannon(host, render.stack) {
        return Flow::Continue;
    }
    let right = right_hand(host, render.hand == Hand::Main);
    let pt = render.partial;
    let recoil = animation(right, pt);
    let (anim_now, dont) = client(|c| if right { (c.right, c.dont_right) } else { (c.left, c.dont_left) });
    let equip = if anim_now > 0.01 || dont { 0.0 } else { render.equip };
    let flip: f32 = if right { 1.0 } else { -1.0 };
    // `PotatoCannonRenderHandler.transformHand`.
    let arm = |draw: &mut dyn BlockEntityDrawContext| {
        draw.translate([flip * -0.09, -0.275, -0.25]);
        draw.rotate_about(Z, flip * -10.0, [0.0; 3]);
    };
    gadget_hand(e, right, recoil, equip, &arm, &|draw| {
        // `transformTool`.
        draw.translate([flip * -0.1, 0.0, 0.14]);
        draw.scale([0.75; 3]);
        draw.rotate_about(X, recoil * 80.0, [0.0; 3]);
        let speed = animation(right, pt);
        let angle = ((draw.animation_time() as f32) * -2.5 + 360.0 * (speed * 5.0).clamp(0.0, 1.0)) % 360.0;
        draw_cannon(draw, right, angle);
    });
    Flow::Cancel
}

type Pen<'a> = &'a dyn Fn(&mut dyn BlockEntityDrawContext);

/// `onRenderPlayerHand`: the arm and the gadget; `arm` and `tool` are what each handler changes.
pub(crate) fn gadget_hand(e: &mut mod_api::RenderHandEvent<'_, '_>, right: bool, recoil: f32, equip: f32, arm: Pen<'_>, tool: Pen<'_>) {
    let render = &*e.render;
    let flip: f32 = if right { 1.0 } else { -1.0 };
    let swing = render.swing;
    let pi = std::f32::consts::PI;
    let f1 = swing.sqrt();
    let f2 = -0.3 * (f1 * pi).sin();
    let f3 = 0.4 * (f1 * pi * 2.0).sin();
    let f4 = -0.4 * (swing * pi).sin();
    let f5 = (swing * swing * pi).sin();
    let f6 = (f1 * pi).sin();
    let draw = &mut *e.draw;

    // Рука.
    draw.push();
    draw.translate([flip * (f2 + 0.64 - 0.1), f3 - 0.4 + equip * -0.6, f4 - 0.72 + 0.3 + recoil]);
    draw.rotate_about(Y, flip * 75.0, [0.0; 3]);
    draw.rotate_about(Y, flip * f6 * 70.0, [0.0; 3]);
    draw.rotate_about(Z, flip * f5 * -20.0, [0.0; 3]);
    draw.translate([flip * -1.0, 3.6, 3.5]);
    draw.rotate_about(Z, flip * 120.0, [0.0; 3]);
    draw.rotate_about(X, 200.0, [0.0; 3]);
    draw.rotate_about(Y, flip * -135.0, [0.0; 3]);
    draw.translate([flip * 5.6, 0.0, 0.0]);
    draw.rotate_about(Y, flip * 40.0, [0.0; 3]);
    arm(&mut *draw);
    crate::extendo::draw_arm(draw, render.player, right);
    draw.pop();

    // Пушка.
    draw.push();
    draw.translate([flip * (f2 + 0.64 - 0.1), f3 - 0.4 + equip * -0.6, f4 - 0.72 - 0.1 + recoil]);
    draw.rotate_about(Y, flip * f6 * 70.0, [0.0; 3]);
    draw.rotate_about(Z, flip * f5 * -20.0, [0.0; 3]);
    tool(&mut *draw);
    draw.pop();
}

/// `getArmPose`: держит как заряженный арбалет.
pub(crate) fn arm_pose(host: &dyn ClientHost, e: &mod_api::GetArmPoseEvent<'_>) -> Option<mod_api::ArmPose> {
    is_cannon(host, Some(e.stack)).then_some(mod_api::ArmPose::CrossbowHold)
}

/// Снаряд в слоте поверх пушки (`PotatoCannonItemRenderer.DECORATOR`).
fn decorate(host: &dyn ClientHost, e: &mut mod_api::ItemDecorationsEvent<'_>) {
    let Some(p) = host.local_player() else { return };
    let Some((ammo, _, _)) = ammo(host, p) else { return };
    let _ = e.draw.item_stack(&ammo, [e.x, e.y + 8.0], 8.0);
}

pub(crate) struct CannonPart;

#[mod_api::horizon_part]
impl mod_api::ItemPart for CannonPart {
    fn use_item(&self, host: HostSide, e: &mut mod_api::UseItemEvent<'_>) -> Option<InteractionResult> {
        match host {
            HostSide::Client(h) => {
                let p = h.local_player()?;
                let living = LivingRef::new(p.entity());
                let main = e.hand == Hand::Main;
                let is_swap = crate::package::own(e.stack, SHAPER_SWAP).is_some();
                if main && is_swap && is_cannon(&*h, living.hand_item(&*h, other(e.hand)).as_ref()) {
                    return Some(InteractionResult::Fail);
                }
                ammo(&*h, p)?;
                // `dontAnimateItem`.
                let right = right_hand(&*h, main);
                client(|c| {
                    if right {
                        c.dont_right = true;
                    } else {
                        c.dont_left = true;
                    }
                });
                Some(InteractionResult::Success)
            }
            HostSide::Server(h) => {
                let p = h.player(e.player)?;
                fire(h, p, e.hand, e.stack)
            }
        }
    }

    /// `onEntitySwing` → true: рука не машет.
    fn on_entity_swing(&self, _host: HostSide, _e: &mut mod_api::OnEntitySwingEvent<'_>) -> Flow {
        Flow::Cancel
    }

    /// `shouldCauseReequipAnimation`: только при смене ячейки или предмета.
    fn should_cause_reequip_animation(&self, host: &dyn ClientHost, e: &mut mod_api::ShouldCauseReequipAnimationEvent<'_>) {
        let same = e.old.is_some_and(|o| o.item().id(host) == e.stack.item().id(host));
        e.reequip = e.slot_changed || !same;
    }

    fn item_bar(&self, host: &dyn ClientHost, e: &mut mod_api::ItemBarEvent<'_>) {
        let vanilla = *e.bar;
        *e.bar = crate::backtank::tool_bar(host, e.stack, cfg::MAX_POTATO_CANNON_SHOTS.get(), vanilla);
    }

    fn item_decorations(&self, host: &dyn ClientHost, e: &mut mod_api::ItemDecorationsEvent<'_>) {
        decorate(host, e);
    }

    /// `appendHoverText`: урон, перезарядка и отбрасывание текущего снаряда.
    fn tooltip(&self, host: &dyn ClientHost, e: &mut mod_api::TooltipEvent<'_>) {
        use mod_api::text::Text;
        let Some(p) = host.local_player() else { return };
        let Some((ammo, ti, _)) = ammo(host, p) else { return };
        let ty = TYPES[ti];
        let power = enchant_level(e.stack, "minecraft:power");
        let punch = enchant_level(e.stack, "minecraft:punch");
        let mult = 1.0 + power as f32 * 0.2;
        let extra_kb = punch as f32 * 0.5;
        let style = |c: &str| crate::package::color(c);
        e.lines.push((Text::literal(""), 0));
        e.lines.push((Text::literal(format!("{}:", host.hover_name(&ammo))).with_style(style("gray")), 0));
        let dmg = ty.damage as f32 * mult;
        let dmg = if dmg == dmg.floor() { format!("{}", dmg as i32) } else { format!("{dmg}") };
        let line = |key: &str, val: String, bright: bool| {
            let v = Text::literal(val).with_style(style(if bright { "green" } else { "dark_green" }));
            Text::literal(" ").append(Text::translate(format!("create.potato_cannon.ammo.{key}"), vec![v]).with_style(style("dark_green")))
        };
        e.lines.push((line("attack_damage", dmg, mult > 1.0), 0));
        e.lines.push((line("reload_ticks", ty.reload.to_string(), false), 0));
        e.lines.push((line("knockback", format!("{}", ty.knockback + extra_kb), extra_kb > 0.0), 0));
    }
}

pub(crate) fn register(r: &mut dyn mod_api::Registrar) {
    let key = r.item_key(CANNON);
    r.item_part(key, CannonPart);
    let _ = AIR.set(r.particle_key("create:air"));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_moving_projectile_meets_a_box_only_within_its_step() {
        let (lo, hi) = (DVec3::new(2.0, -0.3, -0.3), DVec3::new(3.0, 0.3, 0.3));
        assert_eq!(swept(DVec3::ZERO, DVec3::X * 4.0, lo, hi), Some(0.5));
        assert_eq!(swept(DVec3::ZERO, DVec3::X, lo, hi), None);
        assert_eq!(swept(DVec3::ZERO, DVec3::NEG_X * 4.0, lo, hi), None);
        assert_eq!(swept(DVec3::new(0.0, 1.0, 0.0), DVec3::X * 4.0, lo, hi), None);
        assert_eq!(swept(DVec3::new(2.5, 0.0, 0.0), DVec3::ZERO, lo, hi), Some(0.0));
    }

    #[test]
    fn types_like_create() {
        assert_eq!(type_for("minecraft:potato"), Some(21));
        assert_eq!(TYPES[type_for("minecraft:cod").unwrap()].render, TOWARD1);
        assert!(TYPES[FALLBACK].items.is_empty());
        assert_eq!(type_for("minecraft:stone"), None);
    }

    #[test]
    fn motion_accelerates() {
        let ty = TYPES[type_for("minecraft:potato").unwrap()];
        let m = DVec3::new(0.0, 0.0, 2.5);
        let next = next_motion(m, &ty, false);
        // (2.5 + 0.1) * 0.99 по z, (-0.05) * 0.99 по y.
        assert!((next.z - 2.6 * 0.99).abs() < 1e-6);
        assert!((next.y + 0.05 * 0.99).abs() < 1e-6);
    }

    #[test]
    fn barrel_right_of_eye() {
        // Взгляд на юг (+Z): ствол правой руки — на запад (−X), вперёд по +Z.
        let b = barrel_vec(DVec3::ZERO, 0.0, 0.0, -1.0, DVec3::new(0.75, -0.15, 1.5));
        assert!((b.x + 0.75).abs() < 1e-9 && (b.z - 1.5).abs() < 1e-9);
    }
}
