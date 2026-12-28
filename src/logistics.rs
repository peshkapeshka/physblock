//! Create (MIT) — DepotBehaviour.applyToAllItems, FanProcessing.applyProcessing (depot washing).
//! Депо и сопло вентилятора. Порт `DepotBlock`, `DepotBehaviour`, `SharedDepotBlockMethods`,
//! `DepotRenderer`, `NozzleBlock` и `NozzleBlockEntity` из Create (MIT, см.
//! THIRD_PARTY_NOTICES.md).
//!
//! Депо хранит предметы в слотах своей блок-сущности: 0 — то, что лежит на нём, 1..=8 —
//! выход обработки (то, что выбил пресс). Воронки кладут в слот 0 и забирают сначала выход.

use super::*;
use mod_api::{
    BlockEntityPart, BlockEntityRenderBoundingBoxEvent, BlockEntitySubmitEvent, BlockEntityTickEvent, BlockEntityTickReply,
    BlockEntityTicksEvent, BlockEntityUpdateTagEvent, BlockPart, Compound, HostTransaction, Identifier, InteractionResult,
    ItemStack, Tag, UseItemOnEvent, UseWithoutItemEvent,
};

pub const DEPOT: &str = "create:depot";
pub const NOZZLE: &str = "create:nozzle";

/// Слоты депо: на нём и выход.
const HELD: usize = 0;
const OUTS: std::ops::Range<usize> = 1..9;
const SLOTS: usize = 9;
/// Что видят клиенты (id и число штук по слотам).
const SHOW_KEY: &str = "PbDepotShow";

pub(crate) fn register(r: &mut dyn Registrar) {
    let ty = r.block_entity_type("create:depot").blocks(&[DEPOT]).build();
    if let Err(e) = r.block_entity_part(&ty, Depot) {
        eprintln!("physblock: depot not registered: {e:?}");
    }
    let key = r.block_key(DEPOT);
    r.block_container(
        &key,
        mod_api::ModContainer {
            slots: SLOTS,
            faces: std::array::from_fn(|_| (0..SLOTS).collect()),
            inputs: vec![HELD],
            outputs: OUTS.chain(std::iter::once(HELD)).collect(),
            menu: None,
        },
    );
    let nozzle = r.block_key(NOZZLE);
    r.block_part(nozzle, Nozzle);
}

// ───────────────────────── депо: сервер ─────────────────────────

#[derive(Clone, Copy, Default)]
struct DepotState {
    /// Пресс держит предмет.
    locked: bool,
    /// Пресс в этом цикле уже ударил.
    done: bool,
    /// Номер появления того, что лежит (0 — пусто): клиент по смене номера играет въезд.
    ins: u32,
    /// Откуда въехало: направление хода ремня, вверх — упало сверху, ноль — положил игрок.
    from: IVec3,
    /// Поворот лежащего, градусы.
    angle: i32,
}

#[derive(Default)]
struct Server {
    depots: HashMap<(String, IVec3), DepotState>,
    /// Пришедшее с ремней (кладётся в тике депо).
    incoming: HashMap<(String, IVec3), Vec<(ItemStack, IVec3)>>,
    /// Депо, на которых ничего не лежит (ремень может отдать).
    free: HashSet<(String, IVec3)>,
    /// Счётчик появлений (`DepotState::ins`).
    next_ins: u32,
}

static SERVER: Mutex<Option<Server>> = Mutex::new(None);

fn with_server<R>(f: impl FnOnce(&mut Server) -> R) -> R {
    let mut g = SERVER.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Server::default))
}

pub(crate) fn clear_server() {
    *SERVER.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// Примет ли депо в `pos` предмет с ремня (`DepotBehaviour.canAcceptItems` + пусто).
pub(crate) fn depot_free(dim: &str, pos: IVec3) -> bool {
    with_server(|s| s.free.contains(&(dim.to_owned(), pos)) && !s.incoming.contains_key(&(dim.to_owned(), pos)))
}

/// Ремень отдаёт предмет депо (`DirectBeltInputBehaviour.handleInsertion`).
/// `from` — куда шёл ремень (предмет въезжает с противоположной стороны).
pub(crate) fn give(dim: &str, pos: IVec3, stack: ItemStack, from: IVec3) -> bool {
    with_server(|s| {
        let key = (dim.to_owned(), pos);
        if !s.free.contains(&key) || s.incoming.contains_key(&key) {
            return false;
        }
        s.free.remove(&key);
        s.incoming.entry(key).or_default().push((stack, from));
        true
    })
}

/// Сложить `add` в `slot` (`ItemHelper.canItemStackAmountsStack`); остаток — назад.
fn merge(host: &dyn Host, slot: &mut Option<ItemStack>, add: ItemStack) -> Option<ItemStack> {
    match slot {
        None => {
            *slot = Some(add);
            None
        }
        Some(have) => {
            let max = host.max_stack_size(have.item()).unwrap_or(64);
            if !have.is_stackable_with(&add) || have.count() + add.count() > max {
                return Some(add);
            }
            if have.grow(add.count()).is_err() {
                return Some(add);
            }
            None
        }
    }
}

/// Положить в выход (`ItemHandlerHelper.insertItemStacked`); не влезло — назад.
fn insert_outputs(host: &dyn Host, outs: &mut [Option<ItemStack>], mut add: ItemStack) -> Option<ItemStack> {
    for o in outs.iter_mut() {
        let Some(have) = o else { continue };
        if !have.is_stackable_with(&add) {
            continue;
        }
        let max = host.max_stack_size(have.item()).unwrap_or(64);
        let room = max.saturating_sub(have.count()).min(add.count());
        if room == 0 {
            continue;
        }
        let _ = have.grow(room);
        match add.clone().shrink(room) {
            Some(rest) => add = rest,
            None => return None,
        }
    }
    for o in outs.iter_mut() {
        if o.is_none() {
            *o = Some(add);
            return None;
        }
    }
    Some(add)
}

fn drop_at(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, stack: ItemStack) {
    let c = pos.as_dvec3() + DVec3::new(0.5, 1.0, 0.5);
    let _ = level.spawn_item_with_motion(host, c.x, c.y, c.z, stack, [0.0, 0.1, 0.0], 10);
}

/// Что видят клиенты: id и число штук по слотам; у лежащего — номер появления, откуда
/// въехало и поворот (для анимации `DepotRenderer`).
fn show(host: &dyn Host, items: &[Option<ItemStack>], st: &DepotState) -> Tag {
    let list: Vec<Tag> = items
        .iter()
        .enumerate()
        .filter_map(|(i, s)| {
            let s = s.as_ref()?;
            let mut c = vec![("Slot", Tag::Int(i as i32)), ("Id", Tag::String(s.item().id(host).as_str().into())), ("Count", Tag::Int(s.count() as i32))];
            if i == HELD {
                let f = st.from.signum() + 1;
                c.push(("Ins", Tag::Int(st.ins as i32)));
                c.push(("From", Tag::Int(f.x * 9 + f.y * 3 + f.z)));
                c.push(("Angle", Tag::Int(st.angle)));
            }
            Some(Tag::compound(c))
        })
        .collect();
    Tag::List(list)
}

struct Depot;

/// Сколько тиков предмет въезжает на депо.
const SLIDE_TICKS: f64 = 6.0;

/// Клиент: последний виденный номер появления на депо и тик начала въезда.
static DEPOT_SEEN: LazyLock<Mutex<HashMap<IVec3, (i32, f64)>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

#[mod_api::horizon_part]
impl BlockEntityPart for Depot {
    fn block_entity_ticks(&self, _host: &dyn Host, e: &mut BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut BlockEntityTickEvent<'_>) {
        *e.reply = BlockEntityTickReply::Unchanged;
        let dim = host.dimension().to_owned();
        let Some(level) = level_of(&*host, &dim) else { return };
        let pos = IVec3::from_array(e.pos);
        let key = (dim.clone(), pos);
        let mut items: Vec<Option<ItemStack>> = e.entity.items.clone();
        items.resize(SLOTS, None);
        let before = items.clone();
        let mut st = with_server(|s| s.depots.get(&key).copied().unwrap_or_default());

        // С ремней.
        let mut arrived = None;
        for (stack, from) in with_server(|s| s.incoming.remove(&key)).unwrap_or_default() {
            arrived = Some(from);
            if let Some(rest) = merge(&*host, &mut items[HELD], stack) {
                drop_at(host, level, pos, rest);
            }
        }
        // Упавшие сверху (`SharedDepotBlockMethods.onLanded`).
        {
            let lo = pos.as_dvec3() + DVec3::new(0.0, 0.7, 0.0);
            let grid = crate::plotent::Grid::at(&*host, level, pos);
            {
                for ent in grid.entities(&*host, level, lo, lo + DVec3::new(1.0, 0.6, 1.0)) {
                    if host.item_entity(ent).is_none() && !crate::pkgentity::is_package(&*host, ent) {
                        continue;
                    }
                    let (Some(p), Some(v)) = (grid.position(&*host, ent), grid.velocity(&*host, ent)) else { continue };
                    if v.y > 0.01 || p.floor().as_ivec3() != pos && p.floor().as_ivec3() != pos + IVec3::Y {
                        continue;
                    }
                    let Some(stack) = crate::pkgentity::landed(host, ent, grid.world(pos.as_dvec3() + DVec3::new(0.5, 13.0 / 16.0, 0.5))) else { continue };
                    match merge(&*host, &mut items[HELD], stack) {
                        None => {
                            arrived.get_or_insert(IVec3::Y);
                            let _ = ent.discard(host);
                        }
                        Some(_) => break,
                    }
                }
            }
        }
        // DepotBehaviour applies fan processing to the held stack, not its
        // output buffer. Save the timer alongside the inventory across reloads.
        let wash_before = e.entity.nbt.get(&"PbWash".into()).cloned();
        let mut wash_after = None;
        if let Some(held) = items[HELD].clone() {
            let mut timer = crate::materials::washing::Timer::load(wash_before.as_ref(), &*host, &held);
            if let Some((results, fan)) = timer.process(&*host, &dim, pos, &held) {
                let mut outputs = results.into_iter();
                items[HELD] = outputs.next();
                for out in outputs {
                    if let Some(rest) = insert_outputs(&*host, &mut items[OUTS], out) {
                        drop_at(host, level, pos, rest);
                    }
                }
                st.locked = false;
                st.done = false;
                crate::mech::fan_processed(&*host, level, fan);
            } else {
                wash_after = timer.save(&*host);
            }
        }
        // Пресс сверху.
        if let Some(held) = items[HELD].clone() {
            match machines::depot_press(&*host, &dim, level, pos, &held, st.locked, &mut st.done) {
                machines::DepotPress::Pass => st.locked = false,
                machines::DepotPress::Hold => st.locked = true,
                machines::DepotPress::Convert(results, rest) => {
                    // `DepotBehaviour.applyToAllItems`: остаток лежит, результат — в выход
                    // (или на место, если ничего не осталось).
                    st.locked = true;
                    items[HELD] = rest;
                    for result in results {
                        if items[HELD].is_none() {
                            items[HELD] = Some(result);
                        } else if let Some(left) = insert_outputs(&*host, &mut items[OUTS], result) {
                            drop_at(host, level, pos, left);
                        }
                    }
                }
            }
        } else {
            st = DepotState::default();
        }
        with_server(|s| {
            // Новое появление: номер, сторона и случайный поворот (`TransportedItemStack.angle`).
            if items[HELD].is_some() && st.ins == 0 {
                s.next_ins = s.next_ins.wrapping_add(1).max(1);
                st.ins = s.next_ins;
                st.from = arrived.unwrap_or(IVec3::ZERO);
                st.angle = items[HELD].as_ref().map_or(0, |s| beltinv::angle_for(&*host, s));
            }
            s.depots.insert(key.clone(), st);
            if items[HELD].is_none() {
                s.free.insert(key.clone());
            } else {
                s.free.remove(&key);
            }
        });

        let mut changed = wash_after != wash_before;
        if changed {
            if let Some(data) = wash_after { e.entity.nbt.insert("PbWash".into(), data); }
            else { e.entity.nbt.remove(&"PbWash".into()); }
        }
        if items != before {
            e.entity.items = items.clone();
            changed = true;
        }
        // Клиентам: что лежит.
        let shown = show(&*host, &items, &st);
        if e.entity.nbt.get(&SHOW_KEY.into()) != Some(&shown) {
            e.entity.nbt.insert(SHOW_KEY.into(), shown);
            changed = true;
            host.block_entity_sync(e.pos);
        }
        if changed {
            *e.reply = BlockEntityTickReply::Changed;
        }
    }

    fn block_entity_update_tag(&self, e: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let shown = e.entity.nbt.get(&SHOW_KEY.into())?.clone();
        let mut c = Compound::new();
        c.insert(SHOW_KEY.into(), shown);
        Some(c)
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut BlockEntitySubmitEvent<'_>) {
        // DepotRenderer: лежащее — посередине, выход — по кругу.
        let Some(Tag::List(list)) = e.entity.nbt.get(&SHOW_KEY.into()) else { return };
        let draw = &mut *e.draw;
        let now = kinetics::clock(draw.partial());
        draw.still();
        // Въезд лежащего: с какого тика клиента и откуда.
        let held = list.iter().find(|t| matches!(t.get("Slot"), Some(Tag::Int(0))));
        let ins = match held.and_then(|t| t.get("Ins")) {
            Some(Tag::Int(i)) => *i,
            _ => 0,
        };
        let start = if crate::ponder::show::frame().is_some() {
            f64::from(ins)
        } else {
            let mut g = DEPOT_SEEN.lock().unwrap_or_else(|e| e.into_inner());
            if g.len() > 4096 {
                g.clear();
            }
            let pos = IVec3::from_array(e.pos);
            match g.get(&pos) {
                Some(&(seen, start)) if seen == ins => start,
                // Впервые видим депо — без анимации (подгрузился чанк).
                None => {
                    g.insert(pos, (ins, f64::NEG_INFINITY));
                    f64::NEG_INFINITY
                }
                Some(_) => {
                    g.insert(pos, (ins, now));
                    now
                }
            }
        };
        let t = ((now - start) / SLIDE_TICKS).clamp(0.0, 1.0) as f32;
        let from = match held.and_then(|t| t.get("From")) {
            Some(Tag::Int(f)) => IVec3::new(f / 9, f / 3 % 3, f % 3) - 1,
            _ => IVec3::ZERO,
        };
        let slide: [f32; 3] = if from.y > 0 {
            // Упало сверху: досаживается с высоты, где пропал предмет-сущность.
            [0.0, 0.25 * (1.0 - t * t), 0.0]
        } else if from == IVec3::ZERO {
            // Положил игрок: сразу на месте, как в Create.
            [0.0; 3]
        } else {
            // С ремня: от края к середине, замедляясь.
            let k = 0.5 * (1.0 - t) * (1.0 - t);
            [-from.x as f32 * k, 0.0, -from.z as f32 * k]
        };
        for t in list {
            let (Some(Tag::Int(slot)), Some(Tag::String(id)), Some(Tag::Int(count))) = (t.get("Slot"), t.get("Id"), t.get("Count")) else { continue };
            let Some(key) = Identifier::parse(&id.to_string_lossy()).ok().and_then(|i| host.item_key(&i)) else { continue };
            let Some(stack) = ItemStack::new(key, (*count).max(1) as u32) else { continue };
            let block = beltinv::item_is_3d(host, &id.to_string_lossy(), key);
            draw.push();
            draw.translate([0.5, 15.0 / 16.0, 0.5]);
            let slot = *slot;
            let mut angle = 0;
            let mut random = beltinv::JavaRandom::new(0);
            if slot == 0 {
                draw.translate(slide);
                if let Some(Tag::Int(a)) = t.get("Angle") {
                    angle = *a;
                }
            } else {
                let i = (slot - 1) as f32;
                draw.rotate_about([0.0, 1.0, 0.0], 360.0 / 8.0 * i, [0.0; 3]);
                draw.translate([0.35, 0.0, 0.0]);
                if beltinv::is_upright(host, &stack) {
                    draw.rotate_about([0.0, 1.0, 0.0], -(360.0 / 8.0 * i), [0.0; 3]);
                }
                (angle, random) = beltinv::depot_angle(host, &stack, slot - 1);
            }
            beltinv::draw_stack(host, draw, &stack, block, *count as u32, angle, crate::client::drawn_center(IVec3::from_array(e.pos)), beltinv::Surface::Depot(random));
            draw.pop();
        }
    }

    fn block_entity_render_bounding_box(&self, _host: &dyn ClientHost, e: &mut BlockEntityRenderBoundingBoxEvent<'_>) {
        *e.bounds = [-0.5, 0.0, -0.5, 1.5, 2.0, 1.5];
    }
}

#[mod_api::horizon_part]
impl BlockPart for Depot {
    /// С предметом по верху: положить (а что лежало — в инвентарь).
    fn use_item_on(&self, host: &mut dyn ServerHost, e: &mut UseItemOnEvent<'_>) -> Option<InteractionResult> {
        depot_use(host, e.click, true)
    }

    /// Пустой рукой: забрать всё.
    fn use_without_item(&self, host: &mut dyn ServerHost, e: &mut UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        depot_use(host, e.click, false)
    }
}

/// `MountedDepotInteractionBehaviour`: на постройке клик по депо меняет стопку в руке на лежащую.
fn riding_use(host: &mut dyn ServerHost, click: &mod_api::BlockClick<'_>, dim: &str) -> Option<InteractionResult> {
    if click.hand != mod_api::Hand::Main {
        return None;
    }
    let level = level_of(&*host, dim)?;
    let be = host.block_entity(level, click.pos)?;
    let living = mod_api::LivingRef::new(host.entity(click.player_entity_id as u32).or_else(|| host.player(click.player).map(|p| p.entity()))?);
    let theirs = living.hand_item(&*host, click.hand);
    let lying = be.item_slot(&*host, HELD as u32).ok()?;
    if theirs.is_none() && lying.is_none() {
        return Some(InteractionResult::Success);
    }
    let put = theirs.clone();
    if !host.transaction(|h, tx| be.set_item_slot(h, tx, HELD as u32, put).map_err(|_| ())).unwrap_or(false) {
        return Some(InteractionResult::Fail);
    }
    let _ = living.set_hand_item(host, click.hand, lying);
    let pos = IVec3::from_array(click.pos);
    crate::sounds::play(host, level, "create:depot_plop", arr(pos.as_dvec3() + 0.5), mod_api::SoundSource::Blocks, 1.0, 1.0);
    with_server(|s| {
        s.depots.remove(&(dim.to_owned(), pos));
    });
    Some(InteractionResult::Success)
}

/// `SharedDepotBlockMethods.onUse`.
fn depot_use(host: &mut dyn ServerHost, click: &mod_api::BlockClick<'_>, with_item: bool) -> Option<InteractionResult> {
    let dim = click.dimension.key().id().to_owned();
    if crate::plot::rides(&dim, IVec3::from_array(click.pos)) {
        return riding_use(host, click, &dim);
    }
    if click.hit.face != [0, 1, 0] {
        return None;
    }
    let level = level_of(&*host, &dim)?;
    let player = host.player(click.player)?;
    let be = host.block_entity(level, click.pos)?;
    let pos = IVec3::from_array(click.pos);
    let mut changed = false;
    // Забрать лежащее и выход.
    for slot in std::iter::once(HELD).chain(OUTS) {
        let Ok(Some(stack)) = be.item_slot(&*host, slot as u32) else { continue };
        let _ = host.transaction(|h, tx| be.set_item_slot(h, tx, slot as u32, None).map_err(|_| ()));
        if player.give_stack(host, stack.clone()).is_err() {
            drop_at(host, level, pos, stack);
        }
        changed = true;
    }
    if changed {
        let c = pos.as_dvec3() + 0.5;
        let _ = level.play_sound(host, "minecraft:entity.item.pickup", arr(c), mod_api::SoundSource::Players, 0.2, 1.5);
    }
    // Положить из руки.
    if with_item && let Some(stack) = click.stack.cloned() {
        let ok = host.transaction(|h, tx| be.set_item_slot(h, tx, HELD as u32, Some(stack.clone())).map_err(|_| ())).unwrap_or(false);
        if ok {
            if let Some(p) = host.entity(click.player_entity_id as u32) {
                let _ = mod_api::LivingRef::new(p).set_hand_item(host, click.hand, None);
            }
            let c = pos.as_dvec3() + 0.5;
            crate::sounds::play(host, level, "create:depot_slide", arr(c), mod_api::SoundSource::Blocks, 1.0, 1.0);
        }
    }
    with_server(|s| {
        s.depots.remove(&(dim.clone(), pos));
    });
    Some(InteractionResult::Success)
}

// ───────────────────────── сопло ─────────────────────────

struct Nozzle;

#[mod_api::horizon_part]
impl BlockPart for Nozzle {
    /// `NozzleBlock`: смотрит от грани, на которую ставят; держится только на вентиляторе,
    /// дующем в его сторону.
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<mod_api::BlockState>> {
        let c = e.context;
        let pos = IVec3::new(c.pos.x, c.pos.y, c.pos.z);
        let face = mech::face_vec(c.face);
        let behind = level.block_state((pos - face).to_array()).and_then(|s| level.state_string(s)).unwrap_or_default();
        let fan_ok = kinetics::block_of(&behind) == "create:encased_fan"
            && kinetics::prop(&behind, "facing").and_then(kinetics::facing_axis).map(|(a, s)| kinetics::unit(a) * s) == Some(face);
        if !fan_ok {
            return Some(None);
        }
        let (a, s) = kinetics::axis_sign(face);
        level.block_state_id(&format!("{NOZZLE}[facing={}]", mech::facing_name(a, s))).map(Some)
    }
}

/// Поток сопла (`NozzleBlockEntity`): центр, дальность (как у потока вентилятора) и дует ли.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NozzleFlow {
    pub center: DVec3,
    pub range: f64,
    pub pushing: bool,
}

impl NozzleFlow {
    /// Новая скорость существа в точке `p` (`NozzleBlockEntity.tick`); None — не задевает.
    pub fn push(&self, p: DVec3, v: DVec3, item: bool, sneaking: bool) -> Option<DVec3> {
        let diff = p - self.center;
        let dist = diff.length();
        if dist > self.range || sneaking || dist < 1e-6 {
            return None;
        }
        if !self.pushing && dist < 1.5 {
            return None;
        }
        let factor = if item { 1.0 / 128.0 } else { 1.0 / 32.0 };
        let push = diff.normalize() * (self.range - dist) * if self.pushing { 1.0 } else { -1.0 };
        Some(v + push * factor)
    }

    /// Попадает ли точка `p` в зону захвата (`lazyTick`: куб со стороной `range`).
    pub fn catches(&self, p: DVec3) -> bool {
        let d = (p - self.center).abs();
        d.max_element() <= self.range / 2.0 && (p - self.center).length() <= self.range
    }
}

/// Видно ли сопло (клетка `nozzle`) из точки `from` (`NozzleBlockEntity.canSee`): луч не
/// проходит через другие блоки со столкновением.
pub fn can_see(host: &dyn Host, level: LevelRef, from: DVec3, nozzle: IVec3) -> bool {
    let to = nozzle.as_dvec3() + 0.5;
    let d = to - from;
    let steps = (d.length() * 4.0).ceil().max(1.0) as i32;
    let mut last = IVec3::new(i32::MIN, 0, 0);
    for i in 0..=steps {
        let c = (from + d * (i as f64 / steps as f64)).floor().as_ivec3();
        if c == nozzle {
            return true;
        }
        if c == last {
            continue;
        }
        last = c;
        if mech::cell_boxes(host, level, c).is_some_and(|b| !b.is_empty()) {
            return false;
        }
    }
    true
}

/// Лежащее на депо (для разливателя сверху).
pub(crate) fn depot_held(host: &dyn ServerHost, level: LevelRef, pos: IVec3) -> Option<ItemStack> {
    let be = host.block_entity(level, pos.to_array())?;
    be.item_slot(host, HELD as u32).ok().flatten()
}

/// Забрать лежащее на депо, если оно подходит (`DepotBehaviour.applyToAllItems`).
pub(crate) fn take_held(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, test: &dyn Fn(&dyn ServerHost, &ItemStack) -> bool) -> Option<ItemStack> {
    let stack = depot_held(&*host, level, pos).filter(|s| s.count() > 0 && test(&*host, s))?;
    let be = host.block_entity(level, pos.to_array())?;
    host.transaction(|h, tx| be.set_item_slot(h, tx, HELD as u32, None).map_err(|_| ())).unwrap_or(false).then_some(stack)
}

/// Заменить лежащее на депо одним готовым предметом `done` (`BeltProcessingBehaviour`): вся
/// стопка из одного — на место, иначе одна штука уходит в выход. False — выход занят.
pub(crate) fn depot_process_one(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, done: ItemStack) -> bool {
    let Some(be) = host.block_entity(level, pos.to_array()) else { return false };
    let Some(held) = be.item_slot(&*host, HELD as u32).ok().flatten() else { return false };
    if held.count() <= 1 {
        return host.transaction(|h, tx| be.set_item_slot(h, tx, HELD as u32, Some(done.clone())).map_err(|_| ())).unwrap_or(false);
    }
    let Some(out) = OUTS.clone().find(|i| be.item_slot(&*host, *i as u32).ok().flatten().is_none()) else { return false };
    let rest = held.clone().shrink(1);
    host.transaction(|h, tx| {
        be.set_item_slot(h, tx, out as u32, Some(done.clone())).map_err(|_| ())?;
        be.set_item_slot(h, tx, HELD as u32, rest.clone()).map_err(|_| ())
    })
    .unwrap_or(false)
}
