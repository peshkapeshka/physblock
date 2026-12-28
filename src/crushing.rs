//! Дробильные колёса Create. Порт `CrushingWheelBlock.updateControllers`,
//! `CrushingWheelControllerBlock` и `CrushingWheelControllerBlockEntity` из Create (MIT, см.
//! THIRD_PARTY_NOTICES.md).
//!
//! Два колеса с одной осью через клетку друг от друга ставят между собой невидимый
//! контроллер. Если колёса крутятся навстречу, контроллер затягивает упавшее в щель:
//! предметы дробятся по рецептам `create:crushing` (иначе `create:milling`), существа
//! получают урон. Готовое уходит туда, куда крутятся колёса: на ремень/депо под выходом
//! или вылетает.

use super::*;
use mod_api::{
    BlockEntityPart, BlockEntityTickEvent, BlockEntityTickReply, BlockEntityTicksEvent, BlockPart, Compound, ItemResource, ItemStack, ResourceHandler, Tag, Transaction,
    ITEMS,
};

pub(crate) const WHEEL: &str = "create:crushing_wheel";
pub(crate) const CONTROLLER: &str = "create:crushing_wheel_controller";
const SAVE_KEY: &str = "PbCrush";
const SLOTS: usize = 32;

fn state_at(host: &dyn Host, level: LevelRef, p: IVec3) -> String {
    level.block_state(host, p.to_array()).and_then(|b| host.block_state_string(b)).unwrap_or_default()
}

fn axis_of(s: &str) -> Option<usize> {
    if kinetics::block_of(s) != WHEEL {
        return None;
    }
    ["x", "y", "z"].iter().position(|a| kinetics::prop(s, "axis") == Some(a))
}

const DIRS: [IVec3; 6] = [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z];

/// Колёса: последний знак скорости (смена — сразу поправить контроллеры).
static WHEELS: Mutex<Option<HashMap<(String, IVec3), i32>>> = Mutex::new(None);

/// `CrushingWheelBlock.updateControllers` по всем сторонам поперёк оси.
pub(crate) fn wheel_tick(host: &mut dyn ServerHost, dim: &str, level: LevelRef, p: IVec3, state: &str) {
    let Some(axis) = axis_of(state) else { return };
    let speed = mech::speed_at(dim, p);
    let sign = speed.signum() as i32;
    let now = level.game_time(&*host).unwrap_or(0);
    let changed = {
        let mut g = WHEELS.lock().unwrap_or_else(|e| e.into_inner());
        g.get_or_insert_with(HashMap::new).insert((dim.to_owned(), p), sign) != Some(sign)
    };
    if !changed && (now + (p.x ^ p.z) as i64).rem_euclid(20) != 0 {
        return;
    }
    for side in DIRS {
        let side_axis = (0..3).find(|&i| side[i] != 0).unwrap_or(0);
        if side_axis == axis {
            continue;
        }
        let cpos = p + side;
        let other = state_at(&*host, level, p + side * 2);
        let mut exists = false;
        let mut valid = false;
        let mut dir = IVec3::NEG_Y;
        if axis_of(&other) == Some(axis) {
            exists = true;
            let os = mech::speed_at(dim, p + side * 2);
            if speed != 0.0 && os != 0.0 && (speed > 0.0) != (os > 0.0) {
                // Куда уходят поверхности колёс: ось × сторона, со знаком скорости.
                let a = kinetics::unit(axis);
                let s = kinetics::unit(side_axis);
                let cross = IVec3::new(a.y * s.z - a.z * s.y, a.z * s.x - a.x * s.z, a.x * s.y - a.y * s.x);
                let step = side[side_axis];
                dir = cross * sign * step;
                valid = dir != IVec3::ZERO;
                if !valid {
                    dir = IVec3::NEG_Y;
                }
            }
        }
        let here = state_at(&*host, level, cpos);
        let is_controller = kinetics::block_of(&here) == CONTROLLER;
        if !exists {
            if is_controller
                && let Some(air) = host.block_state_id("minecraft:air")
            {
                let _ = level.set_block(host, cpos.to_array(), air, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS);
            }
            continue;
        }
        if !is_controller && !machines::replaceable(&here) {
            continue;
        }
        let want = format!("{CONTROLLER}[facing={},valid={valid}]", plotsrv::direction_name(dir));
        if here != want
            && let Some(id) = host.block_state_id(&want)
        {
            let _ = level.set_block(host, cpos.to_array(), id, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS);
        }
    }
}

// ───────────────────────── контроллер ─────────────────────────

#[derive(Clone, Default)]
struct Crusher {
    loaded: bool,
    slots: Vec<Option<ItemStack>>,
    remaining: f32,
    applied: bool,
    save: bool,
    /// Выброшенные предметы — не затягивать снова (`BypassCrushingWheel`).
    bypass: Vec<EntityRef>,
    /// `processingEntity`: кого тянет щель.
    entity: Option<EntityRef>,
    /// Тик последнего удара (`hurtTime` длится 10).
    hit: i64,
}

impl Crusher {
    fn has_items(&self) -> bool {
        self.slots.iter().any(|s| s.is_some())
    }

    /// `isOccupied`.
    fn occupied(&self) -> bool {
        self.entity.is_some() || self.has_items()
    }
}

static CRUSHERS: Mutex<Option<HashMap<(String, IVec3), Crusher>>> = Mutex::new(None);

fn with_crusher<R>(dim: &str, p: IVec3, f: impl FnOnce(&mut Crusher) -> R) -> Option<R> {
    crushers(|m| m.get_mut(&(dim.to_owned(), p)).map(f))
}

fn crushers<R>(f: impl FnOnce(&mut HashMap<(String, IVec3), Crusher>) -> R) -> R {
    let mut g = CRUSHERS.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(HashMap::new))
}

pub(crate) fn clear_server() {
    *CRUSHERS.lock().unwrap_or_else(|e| e.into_inner()) = None;
    *WHEELS.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// `itemInserted`: время по рецепту (без рецепта — 100).
fn inserted(host: &dyn ServerHost, c: &mut Crusher) {
    c.remaining = c.slots[0].as_ref().and_then(|s| crate::processing::crushing(host, s)).map_or(100.0, |r| r.time as f32);
    c.applied = false;
    c.save = true;
}

/// Скорость дробления (`crushingspeed`): |об/мин| соседнего колеса / 50.
fn crushing_speed(host: &dyn Host, dim: &str, level: LevelRef, p: IVec3) -> f32 {
    for d in DIRS {
        let s = state_at(host, level, p + d);
        if let Some(a) = axis_of(&s)
            && d[a] == 0
        {
            return (mech::speed_at(dim, p + d) / 50.0).abs() as f32;
        }
    }
    0.0
}

fn tick(host: &mut dyn ServerHost, dim: &str, level: LevelRef, p: IVec3, state: &str, nbt: &mut Compound) -> bool {
    tx_settle(host, dim, p);
    let key = (dim.to_owned(), p);
    let mut c = crushers(|m| m.remove(&key)).unwrap_or_default();
    if !c.loaded {
        c.slots = vec![None; SLOTS];
        if let Some(Tag::Compound(t)) = nbt.get(&SAVE_KEY.into()) {
            if let Some(Tag::List(l)) = t.get(&"Items".into()) {
                for (i, x) in l.iter().enumerate().take(SLOTS) {
                    if let Tag::Compound(x) = x {
                        c.slots[i] = ItemStack::from_nbt(&*host, x);
                    }
                }
            }
            if let Some(Tag::Float(b)) = t.get(&"Rem".into()) {
                c.remaining = f32::from_bits(*b);
            }
            c.applied = matches!(t.get(&"Applied".into()), Some(Tag::Int(1)));
        }
        c.loaded = true;
    }
    c.bypass.retain(|e| e.position(&*host).is_some());
    let before_remaining = c.remaining.to_bits();
    work(host, dim, level, p, state, &mut c);
    let mut changed = false;
    // ProcessingInventory serializes the live floating-point timer on save.
    // Preserve the rest of the original payload on a countdown-only update.
    if !c.save && before_remaining != c.remaining.to_bits() {
        if let Some(Tag::Compound(t)) = nbt.get_mut(&SAVE_KEY.into()) {
            t.insert("Rem".into(), Tag::Float(c.remaining.to_bits()));
            changed = true;
        } else {
            c.save = true;
        }
    }
    if c.save {
        c.save = false;
        let mut t = Compound::new();
        t.insert("Items".into(), Tag::List(c.slots.iter().map(|x| Tag::Compound(x.as_ref().and_then(|s| s.to_nbt(&*host)).unwrap_or_default())).collect()));
        t.insert("Rem".into(), Tag::Float(c.remaining.to_bits()));
        t.insert("Applied".into(), Tag::Int(c.applied as i32));
        nbt.insert(SAVE_KEY.into(), Tag::Compound(t));
        changed = true;
    }
    if crate::soundscape::mark_busy(nbt, c.slots.iter().any(Option::is_some)) {
        host.block_entity_sync(p.to_array());
        changed = true;
    }
    crushers(|m| m.insert(key, c));
    changed
}

/// `EnchantedCountIncreaseFunctionMixin`: what a crushing wheel kills drops as if looted with level 2.
pub(crate) fn enchanted_loot(e: &mut mod_api::EnchantedEntityLootEvent<'_>) {
    if e.source.damage_type == "create:crush" {
        e.level += 2;
    }
}

/// `handleCrushedMobDrops`: the drops fall straight down, out of the wheels.
pub(crate) fn mob_drops(e: &mut mod_api::LivingDropsEvent<'_>) {
    if e.source.damage_type == "create:crush" {
        for d in e.drops.iter_mut() {
            d.velocity = [0.0; 3];
        }
    }
}

fn crusher_maxed(rpm: f64) -> bool {
    rpm.abs() > kinetics::max_rpm() - 1.0
}

fn award_wheels(host: &dyn ServerHost, dim: &str, level: LevelRef, p: IVec3) {
    use crate::advancements::{Builtin, machine_event};

    // Original Iterate.directions uses Minecraft's DOWN, UP, NORTH, SOUTH,
    // WEST, EAST order. Recheck the real pair in case a stale VALID state
    // survived a block change; a dummy controller is not enough.
    for d in [IVec3::NEG_Y, IVec3::Y, IVec3::NEG_Z, IVec3::Z, IVec3::NEG_X, IVec3::X] {
        let wheel = p + d;
        let Some(a) = axis_of(&state_at(host, level, wheel)) else { continue };
        if d[a] != 0 || axis_of(&state_at(host, level, p - d)) != Some(a) {
            continue;
        }
        let rpm = mech::speed_at(dim, wheel);
        let opposite = mech::speed_at(dim, p - d);
        if rpm == 0.0 || opposite == 0.0 || rpm.signum() == opposite.signum() {
            continue;
        }
        machine_event(host, level, wheel.to_array(), Builtin::CrushingWheel);
        if crusher_maxed(rpm) {
            machine_event(host, level, wheel.to_array(), Builtin::CrusherMaxed);
        }
        break;
    }
}

/// `checkEntityForProcessing`: первый, кто попал в щель.
fn find_entity(host: &mut dyn ServerHost, level: LevelRef, p: IVec3, c: &Crusher) -> Option<EntityRef> {
    let lo = p.as_dvec3();
    let ents = crate::plotent::Grid::at(&*host, level, p).entities(&*host, level, lo, lo + 1.0);
    ents.into_iter().find(|&ent| {
        if c.bypass.contains(&ent) || (host.item_entity(ent).is_none() && host.living(ent).is_none()) {
            return false;
        }
        let Some(pl) = ent.uuid(host).and_then(|u| host.player(u)) else { return true };
        pl.is_creative(&*host) != Some(true) && pl.is_spectator(&*host) != Some(true) && level.difficulty(&*host) != Some("peaceful")
    })
}

/// Сдвиг за тик того, кого тянет щель: `setDeltaMovement` контроллера и `makeStuckInBlock`
/// (0,05 вдоль выхода, 0,25 поперёк). `gravity` — сколько игра вычтет из скорости до движения.
fn pull(from_center: DVec3, facing: IVec3, crushing_speed: f64, sneaking: bool, gravity: f64) -> DVec3 {
    let axis = (0..3).find(|&i| facing[i] != 0).unwrap_or(1);
    let mut v = DVec3::ZERO;
    if !sneaking {
        v.x = -from_center.x / 2.0;
        v.z = -from_center.z / 2.0;
    }
    v[axis] = crushing_speed.min(0.5) * facing[axis] as f64;
    v.y -= gravity;
    for i in 0..3 {
        v[i] *= if i == axis { 0.05 } else { 0.25 };
    }
    v.y += gravity;
    v
}

/// Ход захваченного существа или предмета. `true` — отпустить (`clear`).
fn process_entity(host: &mut dyn ServerHost, level: LevelRef, p: IVec3, facing: IVec3, speed: f32, ent: EntityRef, c: &mut Crusher) -> bool {
    let center = p.as_dvec3() + 0.5;
    let grid = crate::plotent::Grid::at(&*host, level, p);
    let (Some(at), Some([lo, hi])) = (grid.position(&*host, ent), ent.bounding_box(&*host)) else { return true };
    let (lo, hi) = (DVec3::from_array(lo), DVec3::from_array(hi));
    let (half, mid) = ((hi - lo) * 0.5, grid.point((lo + hi) * 0.5));
    if (0..3).any(|i| (mid + half)[i] <= center[i] - 1.0 || (mid - half)[i] >= center[i] + 1.0) {
        return true;
    }
    let item = host.item_entity(ent);
    let sneaking = ent.is_shift_key_down(&*host) == Some(true);
    let v = pull(at - center, facing, speed as f64, sneaking, if item.is_some() { 0.04 } else { 0.0 });
    let _ = fx::set_velocity(host, ent, grid.world_dir(v).to_array());
    let axis = (0..3).find(|&i| facing[i] != 0).unwrap_or(1);
    let step = facing[axis] as f64;
    if let Some(item) = item {
        item.set_pickup_delay(host, 20);
        // `intakeItem`: предмет дошёл до середины.
        if at[axis] * -step < (center[axis] - 0.25) * -step {
            let Some(s) = item.stack(&*host) else { return true };
            c.slots = vec![None; SLOTS];
            c.slots[0] = Some(s);
            inserted(&*host, c);
            let _ = ent.discard(host);
            return true;
        }
        return false;
    }
    let Some(living) = host.living(ent) else { return true };
    let out = grid.world(center + facing.as_dvec3() * 1.05).to_array();
    let now = level.game_time(&*host).unwrap_or(0);
    if living.health(&*host).is_some_and(|h| h - cfg::CRUSHING_DAMAGE.get() as f32 <= 0.0) && now - c.hit >= 10 {
        let _ = ent.teleport_to(host, out, None);
    }
    // `CreateDamageSources.crush`, `crushingDamage`.
    if crate::fx::hurt_typed(host, ent, "create:crush", "minecraft:generic", cfg::CRUSHING_DAMAGE.get() as f32, None, None) == Some(true) {
        c.hit = now;
    }
    if living.health(&*host).is_none_or(|h| h <= 0.0) {
        let _ = ent.teleport_to(host, out, None);
        return true;
    }
    false
}

fn work(host: &mut dyn ServerHost, dim: &str, level: LevelRef, p: IVec3, state: &str, c: &mut Crusher) {
    if kinetics::prop(state, "valid") != Some("true") {
        return;
    }
    let speed = crushing_speed(&*host, dim, level, p);
    if speed == 0.0 {
        return;
    }
    if !plot::in_area(p.x, p.z) {
        award_wheels(&*host, dim, level, p);
    }
    let facing = kinetics::prop(state, "facing").and_then(plotsrv::direction_named).unwrap_or(IVec3::NEG_Y);
    let center = p.as_dvec3() + 0.5;
    let now = level.game_time(&*host).unwrap_or(0);
    if c.entity.is_none() && !c.has_items() {
        c.entity = find_entity(host, level, p, c);
    }
    if let Some(ent) = c.entity {
        if process_entity(host, level, p, facing, speed, ent, c) {
            c.entity = None;
        }
        return;
    }
    if !c.has_items() {
        return;
    }
    let speed4 = speed * 4.0;
    let count = c.slots[0].as_ref().map_or(1, |s| s.count()).max(1) as f32;
    let div = if c.applied { 1.0 } else { count.log2() };
    let rate = if div <= 0.0 { 20.0 } else { (speed4 / div).clamp(0.25, 20.0) };
    c.remaining -= rate;
    if let Some(s) = c.slots.iter().flatten().next().cloned() {
        for _ in 0..4 {
            let at = center - 0.5 + DVec3::new(fx::rand(), fx::rand(), fx::rand());
            fx::crumb(host, level, at, &s, DVec3::ZERO);
        }
    }
    if c.remaining < 20.0 && !c.applied {
        // `applyRecipe`: вся стопка — в результаты (без рецепта предмет пропадает).
        let input = c.slots[0].clone();
        let mut out = Vec::new();
        if let Some(input) = input
            && let Some(rec) = crate::processing::crushing(&*host, &input)
        {
            for _ in 0..input.count() {
                for r in crate::processing::roll(&rec) {
                    sawing::add_to(&*host, &mut out, r);
                }
            }
        }
        c.slots = vec![None; SLOTS];
        for (i, s) in out.into_iter().take(SLOTS - 1).enumerate() {
            c.slots[i + 1] = Some(s);
        }
        c.applied = true;
        c.save = true;
        return;
    }
    if c.remaining > 0.0 {
        return;
    }
    c.remaining = 0.0;
    // На ремень/депо под выходом (`DirectBeltInputBehaviour`).
    if facing != IVec3::Y {
        let next = p - IVec3::Y + if facing.y == 0 { facing } else { IVec3::ZERO };
        let next_id = kinetics::block_of(&state_at(&*host, level, next)).to_owned();
        if sawing::direct_input(&next_id) {
            if !crate::chute::direct(&*host, level, next) {
                return;
            }
            let mut moved = false;
            for i in 0..SLOTS {
                let Some(st) = c.slots[i].take() else { continue };
                let before = st.count();
                let rest = crate::transport::insert_at(host, level, next, sawing::direction(-facing), st);
                moved |= rest.as_ref().is_none_or(|r| r.count() < before);
                c.slots[i] = rest;
            }
            if moved {
                c.save = true;
            }
            return;
        }
    }
    // Вылет (`outPos`, `outSpeed`).
    let f = facing.as_dvec3();
    let at = center + f * 0.55;
    let off = facing[(0..3).find(|&i| facing[i] != 0).unwrap_or(1)] as f64;
    let v = DVec3::new(if facing.x != 0 { 0.25 * off } else { 0.0 }, if facing.y > 0 { 0.5 } else { 0.0 }, if facing.z != 0 { 0.25 * off } else { 0.0 });
    for i in 0..SLOTS {
        if let Some(st) = c.slots[i].take()
            && let Ok(Some(ent)) = level.spawn_item_with_motion(host, at.x, at.y, at.z, st, v.to_array(), 10)
        {
            c.bypass.push(ent);
        }
    }
    c.save = true;
}

/// Журнал отката хранилища (`txundo`): сверить, затем снять содержимое до изменения.
fn tx_settle(host: &mut dyn ServerHost, dim: &str, pos: IVec3) {
    crate::txundo::settle(host, dim, pos.to_array());
}

fn tx_record(host: &mut dyn ServerHost, dim: &str, pos: IVec3) {
    tx_settle(host, dim, pos);
    let d = dim.to_owned();
    crate::txundo::record(host, dim, pos.to_array(), || {
        let old: Crusher = with_crusher(&d, pos, |x| x.clone())?;
        Some(move || {
            with_crusher(&d, pos, |x| {
                *x = old;
                x.save = true;
            });
        })
    });
}

/// Вход контроллера (`ProcessingInventory`, 32 слота): класть — в пустой, забирать нельзя.
struct Items {
    dim: String,
    pos: IVec3,
}

impl ResourceHandler<ItemResource> for Items {
    fn size(&self, _host: &mut dyn ServerHost) -> usize {
        SLOTS
    }
    fn resource(&self, host: &mut dyn ServerHost, index: usize) -> Option<ItemResource> {
        tx_settle(host, &self.dim, self.pos);
        crushers(|m| m.get(&(self.dim.clone(), self.pos)).and_then(|c| c.slots.get(index).cloned().flatten())).map(|s| ItemResource::of(&s))
    }
    fn amount(&self, host: &mut dyn ServerHost, index: usize) -> u32 {
        tx_settle(host, &self.dim, self.pos);
        crushers(|m| m.get(&(self.dim.clone(), self.pos)).and_then(|c| c.slots.get(index).cloned().flatten())).map_or(0, |s| s.count())
    }
    fn capacity(&self, host: &mut dyn ServerHost, _index: usize, resource: &ItemResource) -> u32 {
        host.max_stack_size(resource.item()).unwrap_or(64)
    }
    fn insert(&self, host: &mut dyn ServerHost, _tx: &Transaction, index: usize, resource: &ItemResource, amount: u32) -> u32 {
        if index != 0 || amount == 0 {
            return 0;
        }
        let max = host.max_stack_size(resource.item()).unwrap_or(64);
        let n = amount.min(max);
        let mut s = resource.as_stack().clone();
        if s.set_count(n).is_err() {
            return 0;
        }
        tx_record(host, &self.dim, self.pos);
        let h: &dyn ServerHost = host;
        crushers(|m| {
            let Some(c) = m.get_mut(&(self.dim.clone(), self.pos)) else { return 0 };
            if c.occupied() {
                return 0;
            }
            c.slots = vec![None; SLOTS];
            c.slots[0] = Some(s);
            inserted(h, c);
            n
        })
    }
    fn extract(&self, _host: &mut dyn ServerHost, _tx: &Transaction, _index: usize, _resource: &ItemResource, _amount: u32) -> u32 {
        0
    }
}

struct Controller;

#[mod_api::horizon_part]
impl BlockEntityPart for Controller {
    fn block_entity_ticks(&self, _host: &dyn Host, e: &mut BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut BlockEntityTickEvent<'_>) {
        *e.reply = BlockEntityTickReply::Unchanged;
        let dim = host.dimension().to_owned();
        let Some(level) = level_of(&*host, &dim) else { return };
        let s = state_at(&*host, level, IVec3::from_array(e.pos));
        if kinetics::block_of(&s) != CONTROLLER {
            return;
        }
        if tick(host, &dim, level, IVec3::from_array(e.pos), &s, &mut e.entity.nbt) {
            *e.reply = BlockEntityTickReply::Changed;
        }
    }

    fn block_entity_update_tag(&self, e: &mut mod_api::BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        crate::soundscape::update_tag(&e.entity.nbt)
    }
}

#[mod_api::horizon_part]
impl BlockPart for Controller {
    /// Колёс нет — контроллер исчезает (`CrushingWheelControllerBlock.updateShape`).
    fn update_shape(&self, level: &mut dyn mod_api::LevelTicksHost, e: &mut mod_api::UpdateShapeEvent) -> Option<mod_api::BlockState> {
        let s = level.state_string(e.state)?;
        if kinetics::block_of(&s) != CONTROLLER {
            return None;
        }
        // Ни одного колеса по бокам — убрать.
        let pos = IVec3::new(e.pos.x, e.pos.y, e.pos.z);
        let any = DIRS.iter().any(|d| {
            let ax = (0..3).find(|&i| d[i] != 0).unwrap_or(1);
            level.block_state((pos + *d).to_array()).and_then(|b| level.state_string(b)).and_then(|n| axis_of(&n)).is_some_and(|a| a != ax)
        });
        if !any {
            return level.block_state_id("minecraft:air");
        }
        None
    }
}

/// Сломан контроллер: что внутри — выпадает.
pub(crate) fn sweep(host: &mut dyn ServerHost, dim: &str, level: LevelRef) {
    let gone: Vec<(IVec3, Vec<ItemStack>)> = crushers(|m| {
        let keys: Vec<(String, IVec3)> = m.keys().filter(|(d, p)| d == dim && kinetics::block_of(&state_at(&*host, level, *p)) != CONTROLLER).cloned().collect();
        keys.into_iter().filter_map(|k| m.remove(&k).map(|c| (k.1, c.slots.into_iter().flatten().collect()))).collect()
    });
    for (p, items) in gone {
        let at = p.as_dvec3() + 0.5;
        for s in items {
            let _ = level.spawn_item_with_motion(host, at.x, at.y, at.z, s, [0.0, 0.1, 0.0], 10);
        }
    }
    let mut g = WHEELS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(m) = g.as_mut() {
        m.retain(|(d, p), _| d != dim || axis_of(&state_at(&*host, level, *p)).is_some());
    }
}

pub(crate) fn register(r: &mut dyn Registrar) {
    let ty = r.block_entity_type("create:crushing_wheel_controller").blocks(&[CONTROLLER]).build();
    if let Err(e) = r.block_entity_part(&ty, Controller) {
        eprintln!("physblock: crushing wheels not registered: {e:?}");
    }
    let key = r.block_key(CONTROLLER);
    r.block_capability(&ITEMS, &key, |host, side, _state, _be| {
        let dim = side.level.dimension().id(&*host)?;
        let pos = IVec3::from_array(side.pos);
        crushers(|m| m.contains_key(&(dim.clone(), pos))).then_some(())?;
        Some(Box::new(Items { dim, pos }) as Box<dyn ResourceHandler<ItemResource>>)
    });
}

// ───────────────────────── ремень между колёсами ─────────────────────────

/// Ремень проходит через щель между колёсами (в Create так нельзя: там щель занята
/// контроллером). Колёса по бокам сегмента, оси одинаковые и не поперёк щели, крутятся
/// навстречу — предмет на середине сегмента держится и дробится целой стопкой
/// (время и скорость — как у контроллера).
pub(crate) fn belt_wheels(host: &dyn ServerHost, dim: &str, level: LevelRef, cell: IVec3) -> Option<f64> {
    for side in [IVec3::X, IVec3::Z, IVec3::Y] {
        let (a, b) = (state_at(host, level, cell + side), state_at(host, level, cell - side));
        let (Some(ax), Some(bx)) = (axis_of(&a), axis_of(&b)) else { continue };
        let side_axis = (0..3).find(|&i| side[i] != 0).unwrap_or(0);
        if ax != bx || ax == side_axis {
            continue;
        }
        let (sa, sb) = (mech::speed_at(dim, cell + side), mech::speed_at(dim, cell - side));
        if sa != 0.0 && sb != 0.0 && (sa > 0.0) != (sb > 0.0) {
            return Some(sa.abs().min(sb.abs()));
        }
    }
    None
}

/// Предметы на ремне в щели: uid → сколько осталось; и уже раздробленные.
struct BeltCrush {
    remaining: HashMap<u32, f32>,
    done: HashSet<u32>,
}

static BELT_CRUSH: Mutex<Option<BeltCrush>> = Mutex::new(None);

fn belt_crush<R>(f: impl FnOnce(&mut BeltCrush) -> R) -> R {
    let mut g = BELT_CRUSH.lock().unwrap_or_else(|e| e.into_inner());
    let b = g.get_or_insert_with(|| BeltCrush { remaining: HashMap::new(), done: HashSet::new() });
    if b.done.len() > 4096 {
        b.done.clear();
    }
    if b.remaining.len() > 4096 {
        b.remaining.clear();
    }
    f(b)
}

/// Предмет подъехал к середине сегмента в щели: держать, если есть рецепт.
pub(crate) fn belt_received(host: &dyn ServerHost, uid: u32, stack: &ItemStack) -> bool {
    if belt_crush(|b| b.done.contains(&uid)) {
        return false;
    }
    let Some(rec) = crate::processing::crushing(host, stack) else { return false };
    let time = if rec.time == 0 { 100.0 } else { rec.time as f32 };
    belt_crush(|b| {
        b.remaining.entry(uid).or_insert(time);
    });
    true
}

/// Задержанный предмет: `None` — держать дальше, `Some(выходы)` — готово (пусто — отпустить).
pub(crate) fn belt_held(host: &dyn ServerHost, uid: u32, stack: &ItemStack, speed: f64) -> Option<Vec<ItemStack>> {
    let Some(rec) = crate::processing::crushing(host, stack) else {
        belt_crush(|b| b.remaining.remove(&uid));
        return Some(Vec::new());
    };
    // `CrushingWheelControllerBlockEntity.tick`: скорость / log2(стопки), 0.25..20 за тик.
    let log = (stack.count().max(1) as f32).log2().max(1.0);
    let step = ((speed as f32 / 50.0) / log).clamp(0.25, 20.0);
    let left = belt_crush(|b| {
        let r = b.remaining.entry(uid).or_insert(100.0);
        *r -= step;
        *r
    });
    if left > 0.0 {
        return None;
    }
    belt_crush(|b| b.remaining.remove(&uid));
    let mut out: Vec<ItemStack> = Vec::new();
    for _ in 0..stack.count() {
        for s in crate::processing::roll(&rec) {
            match out.iter_mut().find(|o| o.item() == s.item() && o.count() + s.count() <= host.max_stack_size(s.item()).unwrap_or(64)) {
                Some(o) => {
                    let n = o.count() + s.count();
                    let _ = o.set_count(n);
                }
                None => out.push(s),
            }
        }
    }
    Some(out)
}

pub(crate) fn belt_mark_done(uid: u32) {
    belt_crush(|b| {
        b.done.insert(uid);
    });
}

#[cfg(test)]
#[test]
fn crusher_maximum_is_strict_and_independent_of_direction() {
    assert!(!crusher_maxed(255.0));
    assert!(!crusher_maxed(-255.0));
    assert!(crusher_maxed(255.01));
    assert!(crusher_maxed(-256.0));
}

#[test]
fn pull_matches_create_motion() {
    // 25 об/мин и быстрее — одинаково: `max(-speed / 4, -0.5)`.
    let slow = pull(DVec3::ZERO, IVec3::NEG_Y, 0.2, false, 0.04);
    let fast = pull(DVec3::ZERO, IVec3::NEG_Y, 5.12, false, 0.04);
    assert!((slow.y - 0.04 + 0.24 * 0.05).abs() < 1e-9 && (fast.y - 0.04 + 0.54 * 0.05).abs() < 1e-9);
    let side = pull(DVec3::new(0.4, 0.0, -0.2), IVec3::Z, 1.0, false, 0.0);
    assert!((side - DVec3::new(-0.05, 0.0, 0.025)).length() < 1e-9);
    assert_eq!(pull(DVec3::new(0.4, 0.0, 0.2), IVec3::NEG_Y, 1.0, true, 0.0).x, 0.0);
}
