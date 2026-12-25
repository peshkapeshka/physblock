//! Коробка-сущность Create (`PackageEntity`, `PackageRenderer`, `PackageDestroyPacket`,
//! `PackageItem.useOn/releaseUsing/createEntity`). Порт из Create (MIT, см. THIRD_PARTY_NOTICES.md).
//!
//! В Create это `LivingEntity` своего класса. В Horizon живой тип мода копирует ванильного моба,
//! поэтому `create:package` — тип на шаблоне кошки с выключенным ИИ (гравитация, толчки и
//! вода остаются как у живой сущности). Какая коробка внутри — во вложении `physblock:package_box`,
//! оно сохраняется с сущностью и приходит клиентам.

use super::*;
use crate::package;
use mod_api::{AttachmentCodec, AttachmentType, ClientHost, Compound, Holder, ItemStack, Tag};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

pub(crate) const KIND: &str = "create:package";

/// Коробка внутри сущности (`PackageEntity.box`), как NBT предмета.
static BOX: AttachmentType<Compound> = AttachmentType {
    namespace: "physblock",
    name: "package_box",
    default: Compound::new,
    codec: Some(AttachmentCodec { encode: |c| Ok(c.clone()), decode: |c: &Compound| Ok(c.clone()) }),
    copy_on_death: false,
    sync: true,
};

/// Что сделать с сущностью в её тик (урон приходит в хук без доступа к миру).
#[derive(Clone, Copy, Debug, PartialEq)]
enum Fate {
    /// Сломать: содержимое на землю, звук и частицы (`destroy` + `remove(KILLED)`).
    Destroy,
    /// Убрать без выпадения (`BYPASSES_INVULNERABILITY`).
    Remove,
    /// Огонь: `takeDamage(0.15)` или поджечь на 5 секунд.
    Burn,
}

#[derive(Default)]
struct Server {
    /// Размеры коробок по id сущности (`getDefaultDimensions`): ширина, высота.
    sizes: HashMap<u32, (f32, f32)>,
    fates: HashMap<u32, Fate>,
    /// Игрок, ударивший коробку (проверка `mayBuild`).
    attackers: HashMap<u32, i32>,
    paused: HashSet<u32>,
    /// `insertionDelay`: сколько ещё коробка лежит, прежде чем её примут.
    delay: HashMap<u32, i32>,
    /// `tossedBy`: кто бросил; пропадает, если коробку толкнуло существо.
    tossed: HashMap<u32, u128>,
}

static SERVER: Mutex<Option<Server>> = Mutex::new(None);

fn server<R>(f: impl FnOnce(&mut Server) -> R) -> R {
    let mut g = SERVER.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Server::default))
}

pub(crate) fn clear_server() {
    *SERVER.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

fn item_id_of(nbt: &Compound) -> String {
    nbt.iter().find(|(k, _)| k.to_string_lossy() == "id").and_then(|(_, v)| if let Tag::String(s) = v { Some(s.to_string_lossy()) } else { None }).unwrap_or_default()
}

fn size_of_id(id: &str) -> (f32, f32) {
    package::style_of(id).map_or((1.0, 1.0), |s| (s.width as f32 / 16.0, s.height as f32 / 16.0))
}

/// Новая коробка-сущность (`new PackageEntity` + `setBox` + `addFreshEntity`).
pub(crate) fn spawn(host: &mut dyn ServerHost, level: LevelRef, at: DVec3, stack: ItemStack, motion: DVec3, yaw: Option<f32>) -> Option<u32> {
    let dim = level.dimension().id(&*host)?;
    let nbt_box = stack.to_nbt(&*host)?;
    let yaw = yaw.unwrap_or_else(|| crate::fx::rand() as f32 * 360.0);
    let mut nbt = Compound::new();
    nbt.insert("Motion".into(), Tag::List(vec![Tag::Double(motion.x.to_bits()), Tag::Double(motion.y.to_bits()), Tag::Double(motion.z.to_bits())].into()));
    nbt.insert("Rotation".into(), Tag::List(vec![Tag::Float(yaw.to_bits()), Tag::Float(0.0f32.to_bits())].into()));
    nbt.insert("PersistenceRequired".into(), Tag::Byte(1));
    nbt.insert("Silent".into(), Tag::Byte(1));
    let id = host.summon(&dim, KIND, at.to_array(), nbt)?;
    let _ = BOX.set(host, Holder::Entity(id), nbt_box.clone());
    let size = size_of_id(&item_id_of(&nbt_box));
    server(|s| s.sizes.insert(id, size));
    if let Some(e) = host.entity(id) {
        let _ = e.set_velocity(host, motion.to_array());
        let _ = e.set_rotation(host, yaw, 0.0);
        if mod_api::MobRef::new(e).set_ai_paused(host, true).is_ok() {
            server(|s| s.paused.insert(id));
        }
    }
    Some(id)
}

pub(crate) fn box_of(host: &mut dyn ServerHost, id: u32) -> Option<ItemStack> {
    let nbt = BOX.get_existing(host, Holder::Entity(id)).ok().flatten()?;
    if nbt.is_empty() {
        return None;
    }
    ItemStack::from_nbt(&*host, &nbt)
}

// ───────────────────────── хуки сервера ─────────────────────────

/// `entity_size`: размер коробки (`EntityDimensions.fixed(width, height)`).
pub(crate) fn entity_size(e: &mut mod_api::EntitySizeEvent<'_>) {
    let Some((w, h)) = server(|s| s.sizes.get(&e.entity.id()).copied()) else { return };
    // `LivingEntity`: глаза на 0.85 высоты.
    *e.size = [w, h, h * 0.85];
}

/// `living_incoming_damage` (`PackageEntity.hurt`): решение — в тик сущности; игра урон не наносит.
pub(crate) fn incoming_damage(e: &mut mod_api::LivingIncomingDamageEvent<'_>) -> Flow {
    if e.kind != KIND {
        return Flow::Continue;
    }
    let id = e.entity as u32;
    let t = e.source.damage_type;
    let fate = match t {
        "minecraft:out_of_world" | "minecraft:generic_kill" => Some(Fate::Remove),
        // `IS_FALL`.
        "minecraft:fall" | "minecraft:stalagmite" | "minecraft:ender_pearl" => None,
        // В стене: Create не ломает, пока коробку вставляют (`insertionDelay < 20`) или она едет.
        "minecraft:in_wall" => Some(Fate::Destroy),
        "minecraft:explosion" | "minecraft:player_explosion" | "minecraft:fireworks" | "minecraft:bad_respawn_point" => Some(Fate::Destroy),
        "minecraft:in_fire" | "minecraft:campfire" | "minecraft:on_fire" | "minecraft:lava" | "minecraft:hot_floor" | "minecraft:fireball" | "minecraft:unattributed_fireball" => Some(Fate::Burn),
        _ => Some(Fate::Destroy),
    };
    if let Some(f) = fate {
        server(|s| {
            let cur = s.fates.get(&id).copied();
            if cur != Some(Fate::Remove) && cur != Some(Fate::Destroy) {
                s.fates.insert(id, f);
            }
            if e.source.causing >= 0 {
                s.attackers.insert(id, e.source.causing);
            }
        });
    }
    Flow::Cancel
}

/// Тик коробки (сервер): ИИ выключен, вода ломает (`onInsideBlock`), удары и огонь.
pub(crate) fn tick(host: &mut dyn ServerHost, dim: &str, id: u32) {
    let Some(e) = host.entity(id) else { return };
    if !server(|s| s.sizes.contains_key(&id)) {
        match box_of(host, id) {
            Some(b) => {
                let size = size_of_id(&crate::filters::id_of(&*host, &b));
                server(|s| s.sizes.insert(id, size));
            }
            None => {
                // `if (!PackageItem.isPackage(box)) discard()`.
                let _ = e.discard(host);
                return;
            }
        }
    }
    if !server(|s| s.paused.contains(&id)) && mod_api::MobRef::new(e).set_ai_paused(host, true).is_ok() {
        server(|s| s.paused.insert(id));
    }
    let wet = e.is_in_water(&*host).unwrap_or(false) || {
        let p = e.position(&*host).map(DVec3::from_array).unwrap_or_default();
        level_of(&*host, dim).and_then(|l| l.block_state(&*host, p.floor().as_ivec3().to_array())).and_then(|s| host.block_state_string(s)).is_some_and(|s| s.contains("waterlogged=true"))
    };
    let fate = if wet { Some(Fate::Destroy) } else { server(|s| s.fates.remove(&id)) };
    let attacker = server(|s| s.attackers.remove(&id));
    let Some(fate) = fate else {
        rest(host, dim, id, e);
        return;
    };
    // `source.getEntity() instanceof Player && !mayBuild` — удар не ломает.
    if fate == Fate::Destroy
        && !wet
        && let Some(a) = attacker
        && let Some(p) = host.players().server_players().into_iter().find(|p| p.entity().id() as i32 == a)
        && !p.may_build(&*host).unwrap_or(true)
    {
        return;
    }
    match fate {
        Fate::Remove => {
            let _ = e.discard(host);
            forget(id);
        }
        Fate::Destroy => destroy(host, dim, id),
        Fate::Burn => {
            if e.fire_immune(&*host).unwrap_or(false) || box_of(host, id).is_some_and(|b| has_component(&*host, &b, "minecraft:fire_resistant")) {
                return;
            }
            if e.fire_ticks(&*host).unwrap_or(0) > 0 {
                let l = mod_api::LivingRef::new(e);
                let hp = l.health(&*host).unwrap_or(5.0) - 0.15;
                if hp <= 0.5 {
                    destroy(host, dim, id);
                } else {
                    let _ = l.set_health(host, hp);
                }
            } else {
                let _ = e.set_remaining_fire_ticks(host, 100);
            }
        }
    }
}

/// `insertionDelay`, `push` и посадка на жёлоб (`AbstractChuteBlock.updateEntityAfterFallOn`).
/// Ремень, депо и шлюз берут коробки сами через `landed`.
fn rest(host: &mut dyn ServerHost, dim: &str, id: u32, e: EntityRef) {
    server(|s| {
        let d = s.delay.entry(id).or_default();
        *d = (*d + 1).min(30);
    });
    let Some(level) = level_of(&*host, dim) else { return };
    let Some(at) = e.position(&*host).map(DVec3::from_array) else { return };
    if server(|s| s.tossed.contains_key(&id))
        && let Some([lo, hi]) = e.bounding_box(&*host)
        && level.entities_in(&*host, lo, hi).unwrap_or_default().into_iter().any(|o| {
            o != e && host.living(o).is_some() && o.kind(&*host).is_some_and(|k| k.id(&*host) != KIND)
        })
    {
        server(|s| s.tossed.remove(&id));
    }
    if e.on_ground(&*host) != Some(true) {
        return;
    }
    let pos = (at + DVec3::Y * 0.5).floor().as_ivec3() - IVec3::Y;
    if !crate::transport::is_chute_block(crate::kinetics::block_of(&crate::transport::state_at(&*host, level, pos)))
        || !crate::chute::direct(&*host, level, pos)
    {
        return;
    }
    let Some(stack) = landed(host, e, pos.as_dvec3() + DVec3::new(0.5, 1.0, 0.5)) else { return };
    if crate::transport::insert_at(host, level, pos, Some(mod_api::Direction::Up), stack).is_none() {
        let by = server(|s| s.tossed.get(&id).copied());
        let _ = e.discard(host);
        forget(id);
        if let Some(p) = by.and_then(|u| host.player(u)) {
            crate::advancements::award(host, p, crate::advancements::Builtin::PackageChuteThrow);
        }
    }
}

/// `ItemHelper.fromItemEntity` с `PackageEntity.centerPackage`: предмет сразу, коробка — когда
/// доползёт до `target`.
pub(crate) fn landed(host: &mut dyn ServerHost, e: EntityRef, target: DVec3) -> Option<ItemStack> {
    if let Some(item) = host.item_entity(e) {
        return item.stack(&*host);
    }
    if !is_package(&*host, e) {
        return None;
    }
    let v = DVec3::from_array(e.velocity(&*host)?);
    let _ = e.set_velocity(host, (v * 0.75 * DVec3::new(1.0, 0.25, 1.0)).to_array());
    let at = DVec3::from_array(e.position(&*host)?);
    let [yaw, pitch] = e.rotation(&*host)?;
    let turn = ((yaw as i32) / 90 * 90) as f32 - yaw;
    let _ = e.teleport_to(host, at.lerp(target, 0.2).to_array(), Some([yaw + ((turn % 360.0 + 540.0) % 360.0 - 180.0) * 0.5, pitch]));
    let ready = server(|s| {
        let d = s.delay.entry(e.id()).or_default();
        *d = (*d - 3).max(0);
        *d == 0
    });
    if ready { box_of(host, e.id()) } else { None }
}
pub(crate) fn is_package(host: &dyn Host, e: EntityRef) -> bool {
    e.kind(host).is_some_and(|k| k.id(host) == KIND)
}

fn has_component(host: &dyn Host, stack: &ItemStack, id: &str) -> bool {
    let _ = host;
    stack.components().is_some_and(|c| c.as_nbt().iter().any(|(k, _)| k.to_string_lossy() == id))
}

fn forget(id: u32) {
    server(|s| {
        s.sizes.remove(&id);
        s.fates.remove(&id);
        s.attackers.remove(&id);
        s.paused.remove(&id);
        s.delay.remove(&id);
        s.tossed.remove(&id);
    });
}

/// `PackageEntity.destroy` + `dropAllDeathLoot` + `remove(KILLED)`.
fn destroy(host: &mut dyn ServerHost, dim: &str, id: u32) {
    let Some(e) = host.entity(id) else { return };
    let Some(level) = level_of(&*host, dim) else { return };
    let at = e.position(&*host).map(DVec3::from_array).unwrap_or_default();
    let center = e.bounding_box(&*host).map_or(at, |b| (DVec3::from_array(b[0]) + DVec3::from_array(b[1])) * 0.5);
    let b = box_of(host, id);
    let _ = e.discard(host);
    forget(id);
    let Some(b) = b else { return };
    let item = crate::filters::id_of(&*host, &b);
    send_pop(host, dim, center, &item);
    package::play_pop(host, level, at.floor().as_ivec3());
    for mut s in package::contents(&*host, &b).into_iter().flatten() {
        if spawn_egg(host, dim, &s, at) {
            match s.clone().shrink(1) {
                Some(r) => s = r,
                None => continue,
            }
        }
        let _ = level.spawn_item(host, at.x, at.y, at.z, s, 10);
    }
}

/// Яйцо призыва в коробке: `EntityType.spawn(..., SPAWN_EGG)` — существо вместо одного яйца.
pub(crate) fn spawn_egg(host: &mut dyn ServerHost, dim: &str, s: &ItemStack, at: DVec3) -> bool {
    let id = crate::filters::id_of(&*host, s);
    let Some(kind) = id.strip_suffix("_spawn_egg") else { return false };
    let at = at.floor() + DVec3::new(0.5, 0.0, 0.5);
    host.summon(dim, kind, at.to_array(), Compound::new()).is_some()
}

/// `interact`: пустой рукой — коробку в руку, звук подбора, сущность пропадает.
pub(crate) fn interact(host: HostSide, e: &mut mod_api::EntityInteractEvent<'_>) -> Option<mod_api::InteractionResult> {
    if e.kind != KIND || e.stack.is_some() {
        return None;
    }
    let HostSide::Server(host) = host else { return Some(mod_api::InteractionResult::Success) };
    let id = e.entity as u32;
    let ent = host.entity(id)?;
    let at = ent.position(&*host).map(DVec3::from_array)?;
    let hand = e.hand;
    let player = host.players().acting_player().or_else(|| {
        host.players().server_players().into_iter().filter(|p| mod_api::LivingRef::new(p.entity()).hand_item(&*host, hand).is_none()).min_by(|a, b| {
            let d = |p: &PlayerRef| p.entity().position(&*host).map_or(f64::MAX, |q| DVec3::from_array(q).distance_squared(at));
            d(a).total_cmp(&d(b))
        })
    })?;
    let b = box_of(host, id)?;
    let slot = match hand {
        mod_api::Hand::Main => player.selected_slot(&*host).unwrap_or(0) as u32,
        mod_api::Hand::Off => 40,
    };
    let _ = player.set_inventory_slot(host, slot, Some(b));
    if let Some(level) = level_of(&*host, e.dimension) {
        let c = at.floor() + DVec3::splat(0.5);
        let _ = level.play_sound(host, "minecraft:entity.item.pickup", c.to_array(), mod_api::SoundSource::Players, 0.2, 0.75 + crate::fx::rand() as f32);
    }
    let _ = ent.discard(host);
    forget(id);
    Some(mod_api::InteractionResult::Success)
}

/// `entity_join_level`: выпавший предмет-коробка становится сущностью (`hasCustomEntity` /
/// `createEntity`); «ненастоящий» предмет `/give` (`PickupDelay` 32767) пропадает.
pub(crate) fn join_level(host: &mut dyn ServerHost, e: &mut mod_api::EntityJoinLevelEvent<'_>) -> Flow {
    if e.loaded_from_disk || e.kind != "minecraft:item" {
        return Flow::Continue;
    }
    let Some(ent) = host.entity(e.entity) else { return Flow::Continue };
    let Some(item) = host.item_entity(ent) else { return Flow::Continue };
    let Some(stack) = item.stack(&*host) else { return Flow::Continue };
    if !package::is_package(&*host, &stack) {
        return Flow::Continue;
    }
    if item.pickup_delay(&*host) == Some(32767) {
        return Flow::Cancel;
    }
    let motion = ent.velocity(&*host).map(DVec3::from_array).unwrap_or_default();
    let Some(level) = level_of(&*host, e.dimension) else { return Flow::Continue };
    let at = DVec3::from_array(e.pos);
    // Коробка из жёлоба смотрит по сторонам света.
    let yaw = {
        let above = (at + DVec3::new(0.0, 0.5, 0.0)).floor().as_ivec3();
        let s = level.block_state(&*host, above.to_array()).and_then(|s| host.block_state_string(s)).unwrap_or_default();
        kinetics::block_of(&s).ends_with("chute").then(|| (crate::fx::rand() as f32 * 4.0).floor() * 90.0)
    };
    let mut one = stack.clone();
    let count = stack.count();
    let _ = one.set_count(1);
    for _ in 0..count.max(1) {
        spawn(host, level, at, one.clone(), motion * 1.5, yaw);
    }
    Flow::Cancel
}

pub(crate) fn mob_despawn(e: &mut mod_api::MobDespawnEvent<'_>) {
    if e.kind == KIND {
        *e.result = mod_api::Despawn::Deny;
    }
}

pub(crate) fn living_drops(e: &mut mod_api::LivingDropsEvent<'_>) -> Flow {
    if e.kind == KIND { Flow::Cancel } else { Flow::Continue }
}

// ───────────────────────── предмет ─────────────────────────

/// `PackageItem.useOn` без Shift: поставить коробку-сущность на место щелчка.
pub(crate) fn place(host: HostSide, e: &mut mod_api::UseOnEvent<'_>) -> Option<mod_api::InteractionResult> {
    let host_ref: &dyn Host = match &host {
        HostSide::Server(h) => &**h,
        HostSide::Client(h) => &**h,
    };
    let style = package::style_of(&crate::filters::id_of(host_ref, e.stack))?;
    let (h, r) = (style.height as f64 / 16.0, style.width as f64 / 2.0 / 16.0);
    let mut point = DVec3::from_array(e.hit.point);
    let face = IVec3::from_array(e.face);
    if face == IVec3::NEG_Y {
        point -= DVec3::new(0.0, h + 0.25, 0.0);
    } else if face.y == 0 {
        point += face.as_dvec3() * r;
    }
    let level = match &host {
        HostSide::Server(h) => h.player(e.player).and_then(|p| p.entity().level(&**h)),
        HostSide::Client(h) => h.local_player().and_then(|p| p.entity().level(&**h)),
    }?;
    // Уже стоит коробка — как обычное использование (бросок).
    let lo = point - DVec3::new(r, 0.0, r);
    let hi = point + DVec3::new(r, h, r);
    let occupied = level.entities_in(host_ref, lo.to_array(), hi.to_array()).unwrap_or_default().into_iter().any(|x| x.kind(host_ref).is_some_and(|k| k.id(host_ref) == KIND));
    if occupied {
        return None;
    }
    let HostSide::Server(h) = host else { return Some(mod_api::InteractionResult::Success) };
    let p = h.player(e.player)?;
    let slot = match e.hand {
        mod_api::Hand::Main => p.selected_slot(&*h).unwrap_or(0) as u32,
        mod_api::Hand::Off => 40,
    };
    let mut one = e.stack.clone();
    let _ = one.set_count(1);
    spawn(h, level, point, one, DVec3::ZERO, None);
    let rest = e.stack.clone().shrink(1);
    let _ = p.set_inventory_slot(h, slot, rest);
    Some(mod_api::InteractionResult::Success)
}

/// `PackageItem.releaseUsing`: бросок с силой натяжения.
pub(crate) fn release(host: HostSide, e: &mut mod_api::ReleaseUsingEvent<'_>) {
    let HostSide::Server(host) = host else { return };
    // Игрок: по id сущности, иначе (хозяин одиночной игры приходит без id) — тот, кто держит
    // эту коробку.
    let players = host.players().server_players();
    let holds = |p: &PlayerRef| {
        let l = mod_api::LivingRef::new(p.entity());
        [mod_api::Hand::Main, mod_api::Hand::Off].into_iter().any(|h| l.hand_item(&*host, h).is_some_and(|s| s == *e.stack))
    };
    let found = match e.entity {
        Some(eid) => players.iter().copied().find(|p| p.entity().id() as i32 == eid),
        None => host.players().acting_player().or_else(|| players.iter().copied().find(|p| holds(p))),
    };
    let Some(p) = found else { return };
    let i = 72000 - e.time_left;
    if i < 0 {
        return;
    }
    let f = package::package_velocity(i);
    if f < 0.1 {
        return;
    }
    let ent = p.entity();
    let Some(level) = ent.level(&*host) else { return };
    let Some(at) = ent.position(&*host).map(DVec3::from_array) else { return };
    let _ = level.play_sound(host, "minecraft:entity.snowball.throw", at.to_array(), mod_api::SoundSource::Neutral, 0.5, 0.5);
    // Какая рука держит эту коробку.
    let sel = p.selected_slot(&*host).unwrap_or(0) as u32;
    let slots = p.inventory_slots(&*host).unwrap_or_default();
    let same = |slot: u32| slots.iter().find(|(i, _)| *i == slot).is_some_and(|(_, s)| s == e.stack);
    let slot = if same(sel) { sel } else { 40 };
    let mut copy = e.stack.clone();
    let _ = copy.set_count(1);
    if !p.is_creative(&*host).unwrap_or(false) {
        let _ = p.set_inventory_slot(host, slot, e.stack.clone().shrink(1));
    }
    let height = ent.bounding_box(&*host).map_or(1.8, |b| b[1][1] - b[0][1]);
    let rot = ent.rotation(&*host).unwrap_or([0.0, 0.0]);
    let motion = package::look_angle(rot[0], rot[1]) * (f as f64 * 2.0);
    let vec = at + DVec3::new(0.0, height / 2.0, 0.0) + motion;
    if let Some(id) = spawn(host, level, vec, copy, motion, None) {
        server(|s| s.tossed.insert(id, p.uuid()));
    }
    e.used = true;
}

// ───────────────────────── клиент ─────────────────────────

/// `PackageDestroyPacket`: частица коробки клиентам рядом.
#[derive(Clone, Debug, PartialEq, mod_api::PayloadCodec)]
pub struct PopMsg {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub item: String,
}

pub(crate) static TO_CLIENT: std::sync::OnceLock<mod_api::ToClient<PopMsg>> = std::sync::OnceLock::new();

fn send_pop(host: &mut dyn ServerHost, dim: &str, at: DVec3, item: &str) {
    let Some(tok) = TO_CLIENT.get() else { return };
    let msg = PopMsg { x: at.x, y: at.y, z: at.z, item: item.to_owned() };
    for p in host.players().server_players() {
        let e = p.entity();
        let same = e.level(&*host).and_then(|l| l.dimension().id(&*host)).is_some_and(|d| d == dim);
        let near = e.position(&*host).is_some_and(|q| DVec3::from_array(q).distance_squared(at) < 64.0 * 64.0);
        if same && near {
            let _ = tok.send(host, p, &msg);
        }
    }
}

#[derive(Default)]
struct Client {
    /// id сущности → id предмета коробки.
    boxes: HashMap<u32, String>,
    want: HashSet<u32>,
    pops: Vec<PopMsg>,
}

static CLIENT: Mutex<Option<Client>> = Mutex::new(None);

fn client<R>(f: impl FnOnce(&mut Client) -> R) -> R {
    let mut g = CLIENT.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Client::default))
}

pub(crate) fn client_clear() {
    *CLIENT.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

pub(crate) fn on_pop(msg: PopMsg) {
    client(|c| {
        if c.pops.len() < 64 {
            c.pops.push(msg)
        }
    });
}

/// Тик клиента: какие коробки у новых сущностей (вложение), частицы сломанных.
pub(crate) fn client_tick(host: &mut dyn ClientHost) {
    let want: Vec<u32> = client(|c| c.want.drain().collect());
    for id in want {
        if let Ok(Some(nbt)) = BOX.get_existing(host, Holder::Entity(id)) {
            let item = item_id_of(&nbt);
            if !item.is_empty() {
                client(|c| c.boxes.insert(id, item));
            }
        }
    }
    let pops = client(|c| std::mem::take(&mut c.pops));
    for p in pops {
        let Some(stack) = crate::sawing::stack_of(&*host, &p.item, 1) else { continue };
        let Some(opts) = host.item_particle_options(&stack) else { continue };
        let r = |_: ()| (crate::fx::rand() * 2.0 - 1.0) * 0.125;
        let m = DVec3::new(r(()), r(()), r(()));
        let at = DVec3::new(p.x, p.y, p.z) + m * 4.0;
        host.add_particle(&opts, at.to_array(), m.to_array());
    }
    client(|c| {
        if c.boxes.len() > 4096 {
            c.boxes.clear();
        }
    });
}

/// `PackageRenderer`: модель коробки, повёрнутая по сущности.
struct Renderer;

impl mod_api::EntityRenderer for Renderer {
    fn submit(&self, entity: &mod_api::EntityRenderState, draw: &mut dyn mod_api::BlockEntityDrawContext) -> Result<(), String> {
        let item = client(|c| match c.boxes.get(&entity.id) {
            Some(i) => Some(i.clone()),
            None => {
                c.want.insert(entity.id);
                None
            }
        });
        // Пока коробка неизвестна — как у Create без коробки (картонная).
        let item = item.unwrap_or_else(|| "create:cardboard_package_12x12".into());
        let model = format!("create:item/{}", item.trim_start_matches("create:"));
        let Some(m) = crate::create::model_ref(&model) else { return Ok(()) };
        let yaw = entity.living.as_ref().map_or(entity.yaw, |l| l.body_rot);
        draw.push();
        draw.translate([-0.5, 0.0, -0.5]);
        draw.rotate_about([0.0, 1.0, 0.0], -(yaw + 90.0), [0.5, 0.0, 0.5]);
        let _ = crate::create::terrain(draw, m, mod_api::TerrainModelOptions::default());
        draw.pop();
        Ok(())
    }
}

pub(crate) fn register_renderers(e: &mut mod_api::RegisterEntityRenderersEvent<'_>) {
    e.renderers.register(KIND.into(), Arc::new(Renderer));
}

/// Модели коробок и подвесов (`AllPartialModels.PACKAGES`, `PACKAGE_RIGGING`).
pub const MODELS: [&str; 18] = [
    "create:item/cardboard_package_12x12",
    "create:item/cardboard_package_10x12",
    "create:item/cardboard_package_10x8",
    "create:item/cardboard_package_12x10",
    "create:item/rare_creeper_package",
    "create:item/rare_darcy_package",
    "create:item/rare_evan_package",
    "create:item/rare_jinx_package",
    "create:item/rare_kryppers_package",
    "create:item/rare_simi_package",
    "create:item/rare_starlotte_package",
    "create:item/rare_thunder_package",
    "create:item/rare_up_package",
    "create:item/rare_vector_package",
    "create:item/package/rigging_12x12",
    "create:item/package/rigging_10x12",
    "create:item/package/rigging_10x8",
    "create:item/package/rigging_12x10",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn models_cover_styles() {
        for s in package::STYLES {
            assert!(MODELS.contains(&format!("create:item/{}", s.item_id().trim_start_matches("create:")).as_str()));
            assert!(MODELS.contains(&s.rigging_model().as_str()));
        }
    }
}
