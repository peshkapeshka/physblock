//! Create (MIT) — MountedStorageManager.attachExternal and MovementBehaviour.collectOrDropItem.
//! Create (MIT) — OrientedContraptionEntity.tickContraption (ROTATE_PAUSED).
//! Create (MIT) — SmartObserverBlock.onFunnelTransfer.
//! Перенос предметов Create: хранилище постройки, жёлоб, андезитовый и латунный шлюзы (и
//! шлюзы на ремне), переносной интерфейс хранилища. Порт поведения `MountedStorageManager`,
//! `BlockBreakingMovementBehaviour.dropItem`, `ChuteBlock(Entity)`, `FunnelBlock`,
//! `BeltFunnelBlock`, `FunnelBlockEntity`, `PortableStorageInterfaceBlock(Entity)`,
//! `PortableItemInterfaceBlockEntity` и `PortableStorageInterfaceMovement` из Create (MIT, см.
//! THIRD_PARTY_NOTICES.md). Модели берутся из jar-файла Create.
//!
//! Блоки тел стоят на участке настоящими блоками (src/plot.rs), поэтому сундуки постройки —
//! настоящие инвентари, а жёлоб и шлюз на теле работают с соседями по участку.

use crate::cfg;
use super::*;
use mod_api::{
    BlockEntityPart, BlockEntityRenderBoundingBoxEvent, BlockEntitySubmitEvent, BlockEntityTickEvent, BlockEntityTickReply,
    BlockEntityTicksEvent, BlockEntityUpdateTagEvent, BlockPart, ClientHost, Compound, Direction, HostTransaction, Identifier,
    InteractionResult, ItemResource, ItemStack, ResourceHandler, Tag, Transaction, UseItemOnEvent, ITEMS,
};

pub const CHUTE: &str = "create:chute";
pub const SMART_CHUTE: &str = "create:smart_chute";
pub const ANDESITE_FUNNEL: &str = "create:andesite_funnel";
pub const BRASS_FUNNEL: &str = "create:brass_funnel";
pub const ANDESITE_BELT_FUNNEL: &str = "create:andesite_belt_funnel";
pub const BRASS_BELT_FUNNEL: &str = "create:brass_belt_funnel";
pub const PSI: &str = "create:portable_storage_interface";

pub const PSI_MIDDLE: &str = "create:block/portable_storage_interface/block_middle";
pub const PSI_MIDDLE_POWERED: &str = "create:block/portable_storage_interface/block_middle_powered";
pub const PSI_TOP: &str = "create:block/portable_storage_interface/block_top";

pub fn is_funnel(block: &str) -> bool {
    matches!(block, ANDESITE_FUNNEL | BRASS_FUNNEL | ANDESITE_BELT_FUNNEL | BRASS_BELT_FUNNEL)
}

pub(crate) fn is_belt_funnel(block: &str) -> bool {
    matches!(block, ANDESITE_BELT_FUNNEL | BRASS_BELT_FUNNEL)
}

pub(crate) fn is_brass(block: &str) -> bool {
    matches!(block, BRASS_FUNNEL | BRASS_BELT_FUNNEL)
}

pub(crate) fn dir_of(v: IVec3) -> Option<Direction> {
    Some(match (v.x, v.y, v.z) {
        (0, 1, 0) => Direction::Up,
        (0, -1, 0) => Direction::Down,
        (0, 0, -1) => Direction::North,
        (0, 0, 1) => Direction::South,
        (-1, 0, 0) => Direction::West,
        (1, 0, 0) => Direction::East,
        _ => return None,
    })
}

pub(crate) fn facing_vec(state: &str) -> Option<IVec3> {
    kinetics::prop(state, "facing").and_then(kinetics::facing_axis).map(|(a, s)| kinetics::unit(a) * s)
}

pub(crate) fn state_at(host: &dyn Host, level: LevelRef, p: IVec3) -> String {
    if let Some(s) = crate::ponder::show::seen(p.to_array()) {
        return s;
    }
    level.block_state(host, p.to_array()).and_then(|b| host.block_state_string(b)).unwrap_or_default()
}

fn id_of(host: &dyn Host, s: &ItemStack) -> String {
    s.item().id(host)
}

// ───────────────────────── перенос между хранилищами ─────────────────────────

/// SmartObserverBlock.onFunnelTransfer: проверять только фактически перемещённую часть стопки.
fn transferred(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, stack: &ItemStack, rest: Option<&ItemStack>) -> bool {
    let n = stack.count().saturating_sub(rest.map_or(0, |r| r.count()));
    if n == 0 { return false; }
    let mut moved = stack.clone();
    let _ = moved.set_count(n);
    crate::detector::funnel_transfer(host, level, pos, &moved);
    true
}

/// Положить `stack` в хранилище `pos` через грань `side`: что не влезло.
pub(crate) fn insert_at(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, side: Option<Direction>, stack: ItemStack) -> Option<ItemStack> {
    let Some(cap) = level.capability(host, &ITEMS, pos.to_array(), side) else { return Some(stack) };
    let res = ItemResource::of(&stack);
    let want = stack.count();
    let went = host.transaction(|h, tx| Ok::<u32, ()>(cap.insert_any(h, tx, &res, want))).unwrap_or(0);
    if went > 0 && is_funnel(kinetics::block_of(&state_at(host, level, pos))) {
        let mut moved = stack.clone();
        let _ = moved.set_count(went);
        crate::detector::funnel_transfer(host, level, pos, &moved);
    }
    if went >= want {
        None
    } else {
        stack.shrink(went)
    }
}

/// Сколько из `stack` примет хранилище (без изменений).
pub(crate) fn accepts(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, side: Option<Direction>, stack: &ItemStack) -> u32 {
    let Some(cap) = level.capability(host, &ITEMS, pos.to_array(), side) else { return 0 };
    let res = ItemResource::of(stack);
    let want = stack.count();
    // Пробная вставка в отменяемой транзакции.
    let mut went = 0;
    let _ = host.transaction(|h, tx| {
        went = cap.insert_any(h, tx, &res, want);
        Err::<(), ()>(())
    });
    went
}

/// Достать из хранилища `pos` (грань `side`) до `max` штук первого подходящего предмета.
pub(crate) fn extract_at(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, side: Option<Direction>, max: u32, filter: &dyn Fn(&dyn ServerHost, &ItemStack) -> bool) -> Option<ItemStack> {
    let cap = level.capability(host, &ITEMS, pos.to_array(), side)?;
    for index in 0..cap.size(host) {
        let Some(res) = cap.resource(host, index) else { continue };
        if cap.amount(host, index) == 0 || !filter(&*host, res.as_stack()) {
            continue;
        }
        let limit = host.max_stack_size(res.item()).unwrap_or(64).max(1).min(max);
        let got = host.transaction(|h, tx| Ok::<u32, ()>(cap.extract_any(h, tx, &res, limit))).unwrap_or(0);
        if got == 0 {
            continue;
        }
        let mut out = res.as_stack().clone();
        if out.set_count(got).is_err() {
            continue;
        }
        return Some(out);
    }
    None
}

// ───────────────────────── хранилище постройки ─────────────────────────

/// Блоки, чьё содержимое Create везёт с постройкой (`MountedItemStorageType`): сундуки,
/// бочки, ящики шалкера, хранилища.
pub(crate) fn mountable(block: &str) -> bool {
    matches!(block, "minecraft:chest" | "minecraft:trapped_chest" | "minecraft:barrel" | "create:item_vault" | "create:depot" | "create:creative_crate")
        || block.ends_with("shulker_box")
        || block.starts_with("create:") && block.ends_with("_toolbox")
}

/// Тело — постройка механизма Create (подшипник, поршень, шкив, кран, лифт, вагонетка), а не
/// физическое тело Аэронавтики.
pub(crate) fn is_contraption(sub: &SubLevel) -> bool {
    sub.bearing.is_some() || sub.cart.is_some() || sub.train.is_some()
}

/// Хранилища постройки `id`: клетки участка. Кэш по ревизии тела.
pub(crate) fn storage_cells(host: &dyn ServerHost, world: &LevelWorld, id: u64) -> Vec<IVec3> {
    static CACHE: LazyLock<Mutex<HashMap<u64, (u64, Vec<IVec3>)>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
    let Some(sub) = world.subs.get(&id) else { return Vec::new() };
    let (Some(base), true) = (sub.plot, sub.plot_ready) else { return Vec::new() };
    if !is_contraption(sub) {
        return Vec::new();
    }
    let mut g = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((rev, cells)) = g.get(&id)
        && *rev == sub.rev
    {
        return cells.clone();
    }
    let mut cells: Vec<IVec3> = sub.visuals.iter().filter(|v| mountable(&block_id(host, v.state))).map(|v| base + v.local).collect();
    cells.sort_by_key(|c| (c.y, c.x, c.z));
    if g.len() > 4096 {
        g.clear();
    }
    g.insert(id, (sub.rev, cells.clone()));
    cells
}

/// External slots are the actual container on an attached chest cart.
/// Create wraps the cart itself, not arbitrary inventories exposed by other mods.
pub(crate) fn cart_items(host: &mut dyn ServerHost, level: LevelRef, id: u128)
    -> Option<mod_api::Capability<dyn ResourceHandler<ItemResource>>>
{
    let cart = crate::cart::cargo_cart(host, level, id)?;
    let cap = cart.capability(host, &mod_api::ENTITY_ITEMS, ())?;
    (cap.owner() == "the game").then_some(cap)
}

/// Simulate by aborting the same transfer a real actor performs. A preview can
/// return a stack, but does not consume it; a committed take removes exactly one.
fn take_one_stock(
    host: &mut dyn ServerHost, handler: &dyn ResourceHandler<ItemResource>,
    simulate: bool, filter: &dyn Fn(&dyn ServerHost, &ItemStack) -> bool,
) -> Option<ItemStack> {
    for index in 0..handler.size(host) {
        let Some(resource) = handler.resource(host, index) else { continue };
        if handler.amount(host, index) == 0 || !filter(host, resource.as_stack()) {
            continue;
        }
        let mut one = resource.as_stack().clone();
        one.set_count(1).ok()?;
        // Err(true) means a successful, deliberately rolled-back preview.
        match host.transaction(|h, tx| {
            if handler.extract(h, tx, index, &resource, 1) != 1 { return Err(false) }
            if simulate { Err(true) } else { Ok(()) }
        }) {
            Ok(()) | Err(true) => return Some(one),
            Err(false) => continue,
        }
    }
    None
}

pub(crate) fn extract_cart_item(
    host: &mut dyn ServerHost, level: LevelRef, carts: &[u128], simulate: bool,
    filter: &dyn Fn(&dyn ServerHost, &ItemStack) -> bool,
) -> Option<ItemStack> {
    carts.iter().find_map(|&id| {
        let items = cart_items(host, level, id)?;
        take_one_stock(host, &*items, simulate, filter)
    })
}

/// ItemHandlerHelper.insertItem iterates slots in order, even if a later slot
/// already has a matching stack. Return only what couldn't fit in this owner.
fn insert_stock(
    host: &mut dyn ServerHost, handler: &dyn ResourceHandler<ItemResource>, stack: ItemStack,
) -> Option<ItemStack> {
    let resource = ItemResource::of(&stack);
    let n = stack.count();
    let stored = host.transaction(|h, tx| {
        let mut stored = 0;
        for index in 0..handler.size(h) {
            let left = n - stored;
            if left == 0 { break; }
            let transferred = handler.insert(h, tx, index, &resource, left);
            if transferred > left { return Err(()) }
            stored += transferred;
        }
        Ok(stored)
    }).unwrap_or(0);
    stack.shrink(stored)
}

pub(crate) fn store_or_drop(host: &mut dyn ServerHost, level: LevelRef, cells: &[IVec3], at: DVec3, stacks: Vec<ItemStack>) {
    store_with_carts(host, level, cells, &[], at, stacks);
}

/// MountedStorageManager.getAllItems: block storage first, then the real
/// inventories of the attached native supports. Only the remainder drops.
pub(crate) fn store_with_carts(
    host: &mut dyn ServerHost, level: LevelRef, cells: &[IVec3], carts: &[u128],
    at: DVec3, stacks: Vec<ItemStack>,
) {
    // Шнеки за инструментом забирают добычу первыми.
    let stacks = crate::auger::deposit(host, level, stacks);
    // `moveItemsToStorage`.
    let (cells, carts) = if cfg::MOVE_ITEMS_TO_STORAGE.get() { (cells, carts) } else { (&[][..], &[][..]) };
    for stack in stacks {
        let mut rest = Some(stack);
        for &c in cells {
            let Some(s) = rest.take() else { break };
            rest = insert_at(host, level, c, None, s);
        }
        for &id in carts {
            let Some(s) = rest.take() else { break };
            rest = match cart_items(host, level, id) {
                Some(items) => insert_stock(host, &*items, s),
                None => Some(s),
            };
        }
        if let Some(s) = rest {
            let _ = level.spawn_item_with_motion(host, at.x, at.y, at.z, s, [0.0, 0.1, 0.0], 10);
        }
    }
}

pub(crate) fn break_into(
    host: &mut dyn ServerHost, level: LevelRef, cells: &[IVec3], carts: &[u128],
    p: IVec3, tool: Option<&ItemStack>,
) {
    if cells.is_empty() && carts.is_empty() && !crate::auger::collecting() {
        let _ = level.destroy_block(host, p.to_array(), true, tool, false);
        return;
    }
    if let Ok(Some(drops)) = level.destroy_block(host, p.to_array(), true, tool, true) {
        store_with_carts(host, level, cells, carts, p.as_dvec3() + 0.5, drops);
    }
}

/// Предметы-сущности в коробке `lo..hi` уровня; для клетки участка — у тела в мире.
fn items_in(host: &mut dyn ServerHost, level: LevelRef, lo: DVec3, hi: DVec3) -> Vec<mod_api::EntityRef> {
    let cell = ((lo + hi) * 0.5).floor().as_ivec3();
    let grid = crate::plotent::Grid::at(&*host, level, cell);
    grid.entities(&*host, level, lo, hi).into_iter().filter(|e| host.item_entity(*e).is_some()).collect()
}

// ───────────────────────── жёлоб ─────────────────────────

/// `AbstractChuteBlock.isChute`: жёлоб или умный жёлоб.
pub(crate) fn is_chute_block(block: &str) -> bool {
    matches!(block, CHUTE | SMART_CHUTE)
}

/// `ItemHelper.extract(inv, test, mode, amount, false)`: одинаковые предметы из нескольких
/// слотов вместе, не больше `amount`; `exact` (`ExtractionCountMode.EXACTLY`) — ровно `amount`
/// или ничего (сначала проверка, хватит ли, потом изъятие).
pub(crate) fn extract_counted(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, side: Option<Direction>, test: &dyn Fn(&dyn ServerHost, &ItemStack) -> bool, exact: bool, amount: u32) -> Option<ItemStack> {
    extract_mode(host, level, pos, side, test, exact, amount, false)
}

/// `simulate` — только посмотреть.
#[allow(clippy::too_many_arguments)]
fn extract_mode(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, side: Option<Direction>, test: &dyn Fn(&dyn ServerHost, &ItemStack) -> bool, exact: bool, amount: u32, simulate: bool) -> Option<ItemStack> {
    let cap = level.capability(host, &ITEMS, pos.to_array(), side)?;
    let mut rejected: Vec<ItemStack> = Vec::new();
    loop {
        let mut plan = Vec::new();
        let mut extracting: Option<ItemStack> = None;
        let mut got = 0u32;
        let mut other = false;
        for slot in 0..cap.size(host) {
            if cap.amount(host, slot) == 0 {
                continue;
            }
            let Some(res) = cap.resource(host, slot) else { continue };
            let max = host.max_stack_size(res.item()).unwrap_or(64).max(1);
            if exact && max < amount {
                continue;
            }
            let want = amount.min(max).saturating_sub(got);
            let mut sim = 0;
            let _ = host.transaction(|h, tx| {
                sim = cap.extract(h, tx, slot, &res, want);
                Err::<(), ()>(())
            });
            if sim == 0 || sim > want {
                continue;
            }
            let mut stack = res.as_stack().clone();
            if stack.set_count(sim).is_err()
                || !test(&*host, &stack)
                || rejected.iter().any(|b| b.same_item(&stack) && b.same_components(&stack))
            {
                continue;
            }
            if let Some(x) = &extracting {
                if !x.same_item(&stack) || !x.same_components(&stack) {
                    other = true;
                    continue;
                }
            } else {
                extracting = Some(stack);
            }
            got += sim;
            plan.push((slot, res, sim));
            if got >= amount.min(max) {
                break;
            }
        }
        let mut stack = extracting?;
        if exact && got < amount {
            if !other {
                return None;
            }
            rejected.push(stack);
            continue;
        }
        stack.set_count(got).ok()?;
        if simulate {
            return Some(stack);
        }
        // A match found by simulated calls is not a transfer. Recheck every
        // exact planned take in one journal, so a failure cannot award or
        // convert simulated counts into actual carried items.
        host.transaction(|h, tx| {
            for (slot, res, count) in plan {
                if cap.extract(h, tx, slot, &res, count) != count {
                    return Err(());
                }
            }
            Ok(())
        }).ok()?;
        return Some(stack);
    }
}

/// Фильтр умного жёлоба на четырёх боках (`FilteringRenderer` с
/// `SmartChuteFilterSlotPositioning`); заодно — что знает клиент для окошка фильтра.
pub(crate) fn draw_smart_filter(host: &dyn ClientHost, e: &mut BlockEntitySubmitEvent<'_>) {
    let f = smart_filter(host, &e.entity.nbt);
    let extracting = crate::chute::extracting(&e.entity.nbt);
    if crate::ponder::show::frame().is_none() {
        let mut g = SMART_VIEW.lock().unwrap_or_else(|e| e.into_inner());
        if g.len() > 4096 {
            g.clear();
        }
        g.insert(IVec3::from_array(e.pos), (f.filter.clone(), f.count, f.up_to, f.max, extracting));
    }
    let Some(stack) = f.filter.filter(|_| crate::createui::filter_near(host, e.pos)) else { return };
    let id = stack.item().id(host);
    let block3d = beltinv::item_is_3d(host, &id, stack.item());
    let draw = &mut *e.draw;
    draw.still();
    for side in [IVec3::NEG_Z, IVec3::Z, IVec3::NEG_X, IVec3::X] {
        let angle = horizontal_angle(side);
        draw.push();
        draw.translate(rotate_centered_y(voxel(8.0, 11.0, 15.5), angle));
        draw.rotate_about([0.0, 1.0, 0.0], angle + 180.0, [0.0; 3]);
        crate::createui::submit_count(draw, IVec3::from_array(e.pos), side, &id, block3d);
        // `ValueBoxTransform.scale` и `ValueBoxRenderer.renderItemIntoValueBox`.
        let k = 0.5 * (if block3d { 1.0 } else { 0.5 } + 1.0 / 64.0);
        draw.scale([k; 3]);
        let z = (if block3d { 0.0 } else { -0.15 }) + custom_z_offset(&id);
        draw.translate([0.0, 0.0, z]);
        draw.item(&stack, mod_api::ItemDisplayContext::Fixed, None, 0);
        draw.pop();
    }
}

// ───────────────────────── умный жёлоб ─────────────────────────

/// Фильтр умного жёлоба (`FilteringBehaviour`) в его блок-сущности.
pub(crate) const SMART_KEY: &str = "PbSmartChute";
/// `Item.ABSOLUTE_MAX_STACK_SIZE`.
const ABSOLUTE_MAX_STACK: i32 = 99;

/// `FilteringBehaviour` умного жёлоба: фильтр, количество (`count`, 0 — любое), «до» (`upTo`)
/// и наибольшее количество (`getMaxStackSize`: 99 без фильтра, иначе — стопка фильтра).
#[derive(Clone, Debug)]
pub(crate) struct SmartFilter {
    pub(crate) filter: Option<ItemStack>,
    pub(crate) count: i32,
    pub(crate) up_to: bool,
    pub(crate) max: i32,
}

/// `FilteringBehaviour.read`: нет количества — «до» наибольшего.
pub(crate) fn smart_filter(host: &dyn Host, nbt: &Compound) -> SmartFilter {
    let Some(Tag::Compound(c)) = nbt.get(&SMART_KEY.into()) else {
        return SmartFilter { filter: None, count: ABSOLUTE_MAX_STACK, up_to: true, max: ABSOLUTE_MAX_STACK };
    };
    counted_filter(c, crate::filters::slot_load(host, c, "Filter"))
}

fn counted_filter(c: &Compound, filter: Option<ItemStack>) -> SmartFilter {
    let max = match c.get(&"Max".into()) {
        Some(Tag::Int(m)) if *m > 0 => *m,
        _ => ABSOLUTE_MAX_STACK,
    };
    let mut count = crate::chute::int(c, "FilterAmount");
    let mut up_to = crate::chute::int(c, "UpTo") != 0;
    if count == 0 {
        up_to = true;
        count = max;
    }
    SmartFilter { filter, count, up_to, max }
}

/// То же у латунного шлюза. Прежние данные не знали наибольшего: оно — стопка фильтра.
pub(crate) fn funnel_smart(host: &dyn Host, nbt: &Compound) -> SmartFilter {
    let filter = funnel_filter_stack(host, nbt);
    let own = filter.as_ref().map_or(ABSOLUTE_MAX_STACK, |f| host.max_stack_size(f.item()).unwrap_or(64) as i32);
    let mut c = match nbt.get(&FUNNEL_KEY.into()) {
        Some(Tag::Compound(c)) => c.clone(),
        _ => Compound::new(),
    };
    c.insert("Max".into(), Tag::Int(own));
    counted_filter(&c, filter)
}

/// Блоки с окошком фильтра и количеством.
fn has_smart_filter(block: &str) -> bool {
    block == SMART_CHUTE || is_brass(block)
}

fn load_smart(host: &dyn Host, block: &str, nbt: &Compound) -> SmartFilter {
    if block == SMART_CHUTE { smart_filter(host, nbt) } else { funnel_smart(host, nbt) }
}

/// `FunnelBlockEntity.supportsAmountOnFilter`.
fn funnel_counts(state: &str, over_belt: bool) -> bool {
    if is_belt_funnel(kinetics::block_of(state)) {
        kinetics::prop(state, "shape") == Some("pushing") || over_belt
    } else {
        kinetics::prop(state, "extracting") == Some("true")
    }
}

/// Клиент: окошко фильтра латунного шлюза под прицелом — (грань, середина, полуоси, вид).
#[allow(clippy::type_complexity)]
pub(crate) fn funnel_box(host: &dyn ClientHost, level: LevelRef, state: &str, pos: IVec3, point: [f64; 3]) -> Option<(IVec3, [f64; 3], [[f64; 3]; 2], (i32, bool, i32, bool, bool))> {
    if !is_brass(kinetics::block_of(state)) {
        return None;
    }
    let f = facing_vec(state)?;
    let hit = DVec3::from_array(point) - pos.as_dvec3();
    let (side, at, rot) = filter_sides(state, f).into_iter().find_map(|side| {
        let (at, rot) = filter_slot(state, f, side)?;
        let at = DVec3::new(at[0] as f64, at[1] as f64, at[2] as f64);
        crate::createui::near((hit - at).length(), 0.25).then_some((side, at, rot))
    })?;
    let turn = |v: DVec3| {
        rot.iter().rev().fold(v, |v, (axis, deg)| {
            DQuat::from_axis_angle(DVec3::new(axis[0] as f64, axis[1] as f64, axis[2] as f64), (*deg as f64).to_radians()) * v
        })
    };
    // Половина окошка: `ValueBoxTransform.scale` 0.5.
    let axes = [turn(DVec3::X * 0.25).to_array(), turn(DVec3::Y * 0.25).to_array()];
    let nbt = host.block_entity(level, pos.to_array()).and_then(|b| b.data(host)).unwrap_or_default();
    let v = funnel_smart(host, &nbt);
    let below = state_at(host, level, pos - IVec3::Y);
    let counts = funnel_counts(state, kinetics::block_of(&below) == "create:belt") && v.max > 1;
    Some((side, (pos.as_dvec3() + at).to_array(), axes, (v.count, v.up_to, v.max, counts, v.filter.is_some())))
}

fn save_smart(host: &mut dyn ServerHost, be: mod_api::BlockEntityRef, block: &str, pos: [i32; 3], f: &SmartFilter) {
    let mut c = Compound::new();
    let funnel = block != SMART_CHUTE;
    if funnel {
        let id = f.filter.as_ref().map(|s| id_of(&*host, s)).unwrap_or_default();
        c.insert("Filter".into(), Tag::String(id.as_str().into()));
        crate::filters::slot_save(&*host, &mut c, "FilterItem", f.filter.as_ref());
    } else {
        crate::filters::slot_save(&*host, &mut c, "Filter", f.filter.as_ref());
    }
    c.insert("FilterAmount".into(), Tag::Int(f.count));
    c.insert("UpTo".into(), Tag::Int(f.up_to as i32));
    c.insert("Max".into(), Tag::Int(f.max));
    let mut data = Compound::new();
    data.insert(if funnel { FUNNEL_KEY } else { SMART_KEY }.into(), Tag::Compound(c));
    let _ = be.merge_data(host, data);
    host.block_entity_sync(pos);
}

/// `SmartChuteBlockEntity.isExtracting`: откуда жёлоб берёт (сверху, если предметы падают) —
/// не жёлоб и не заменяемый блок.
pub(crate) fn smart_extracting(host: &dyn Host, level: LevelRef, pos: IVec3, motion: f32) -> bool {
    let from = state_at(host, level, pos + if motion < 0.0 { IVec3::Y } else { IVec3::NEG_Y });
    !is_chute_block(kinetics::block_of(&from)) && !crate::machines::replaceable(&from)
}

/// `FilteringBehaviour.onShortInteract`: фильтр — предмет из руки (предмет-фильтр
/// забирается, прежний возвращается в инвентарь).
pub(crate) fn smart_short_interact(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, player: mod_api::PlayerRef) {
    // `ValueSettingsInputHandler.canInteract`: не с Shift и не в приключении.
    let state = state_at(&*host, level, pos);
    let block = kinetics::block_of(&state);
    if !has_smart_filter(block)
        || player.entity().is_shift_key_down(&*host).unwrap_or(false)
        || !player.may_build(&*host).unwrap_or(true)
    {
        return;
    }
    let Some(be) = host.block_entity(level, pos.to_array()) else { return };
    let Some(nbt) = be.data(&*host) else { return };
    let mut f = load_smart(&*host, block, &nbt);
    let living = mod_api::LivingRef::new(player.entity());
    let in_hand = living.hand_item(&*host, mod_api::Hand::Main).filter(|s| s.count() > 0 && id_of(&*host, s) != "minecraft:air");
    let held_id = in_hand.as_ref().map(|s| id_of(&*host, s)).unwrap_or_default();
    // `canShortInteract`.
    if held_id == "create:wrench" || held_id == "create:mechanical_arm" {
        return;
    }
    let creative = player.is_creative(&*host).unwrap_or(false);
    if let Some(old) = f.filter.clone().filter(|o| crate::filters::is_filter_item(&*host, o)) {
        let has = creative
            && player.inventory_slots(&*host).unwrap_or_default().iter().any(|(_, s)| s.same_item(&old) && s.same_components(&old));
        if !has {
            if player.give_stack(host, old.clone()).is_err() {
                let _ = player.drop_stack(host, old, false);
            }
        }
    }
    let apply_filter_item = in_hand.as_ref().is_some_and(|s| crate::filters::is_filter_item(&*host, s));
    // `setFilter`: «ровно» не больше стопки нового фильтра.
    f.max = in_hand.as_ref().map_or(ABSOLUTE_MAX_STACK, |s| host.max_stack_size(s.item()).unwrap_or(64) as i32);
    if !f.up_to && in_hand.is_some() {
        f.count = f.count.min(f.max);
    }
    f.filter = in_hand.clone();
    save_smart(host, be, block, pos.to_array(), &f);
    if !creative && apply_filter_item {
        if let Some(h) = in_hand {
            let rest = if h.count() <= 1 { None } else { h.shrink(1) };
            let _ = living.set_hand_item(host, mod_api::Hand::Main, rest);
        }
    }
    let _ = level.play_sound(host, "minecraft:entity.item_frame.add_item", arr(pos.as_dvec3() + 0.5), mod_api::SoundSource::Blocks, 0.25, 0.1);
}

/// `FilteringBehaviour.destroy`: предмет-фильтр выпадает.
pub(crate) fn drop_filter_item(host: &mut dyn ServerHost, e: &mod_api::OnDestroyedByPlayerEvent<'_>) {
    let Some(level) = host.player(e.player).and_then(|p| p.entity().level(&*host)) else { return };
    let pos = IVec3::from_array(e.pos);
    let state = state_at(&*host, level, pos);
    let block = kinetics::block_of(&state);
    if !has_smart_filter(block) {
        return;
    }
    let Some(nbt) = host.block_entity(level, e.pos).and_then(|b| b.data(&*host)) else { return };
    if let Some(f) = load_smart(&*host, block, &nbt).filter.filter(|f| crate::filters::is_filter_item(&*host, f)) {
        let c = pos.as_dvec3() + 0.5;
        let _ = level.spawn_item(host, c.x, c.y, c.z, f, 10);
    }
}

pub(crate) fn smart_stack(host: &dyn Host, block: &str, nbt: &Compound) -> Option<ItemStack> {
    has_smart_filter(block).then(|| load_smart(host, block, nbt).filter).flatten()
}

/// `getValueSettings` там, где видно количество (`acceptsValueSettings`): ряд и число.
pub(crate) fn smart_amount(host: &dyn Host, level: LevelRef, pos: IVec3, state: &str) -> Option<(i32, i32)> {
    let block = kinetics::block_of(state);
    if !has_smart_filter(block) {
        return None;
    }
    let nbt = host.block_entity(level, pos.to_array())?.data(host)?;
    let counts = if block == SMART_CHUTE {
        crate::chute::extracting(&nbt)
    } else {
        funnel_counts(state, kinetics::block_of(&state_at(host, level, pos - IVec3::Y)) == "create:belt")
    };
    let f = load_smart(host, block, &nbt);
    (counts && f.max > 1).then_some((if f.up_to { 0 } else { 1 }, f.count))
}

/// `FilteringBehaviour.setFilter`.
pub(crate) fn put_smart(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, block: &str, filter: Option<ItemStack>) {
    if !has_smart_filter(block) {
        return;
    }
    let Some(be) = host.block_entity(level, pos.to_array()) else { return };
    let Some(nbt) = be.data(&*host) else { return };
    let mut f = load_smart(&*host, block, &nbt);
    f.max = filter.as_ref().map_or(ABSOLUTE_MAX_STACK, |s| host.max_stack_size(s.item()).unwrap_or(64) as i32);
    if !f.up_to && filter.is_some() {
        f.count = f.count.min(f.max);
    }
    f.filter = filter;
    save_smart(host, be, block, pos.to_array(), &f);
}

/// `FilteringBehaviour.setValueSettings`: ряд 0 — «до», 1 — «ровно»; число — от 1 до наибольшего.
pub(crate) fn smart_set_amount(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, player: mod_api::PlayerRef, row: i32, value: i32) {
    if !player.may_build(&*host).unwrap_or(true) {
        return;
    }
    let state = state_at(&*host, level, pos);
    let block = kinetics::block_of(&state);
    let over_belt = beltinv::is_belt_at(&*host, level, pos - IVec3::Y);
    if !has_smart_filter(block) || block != SMART_CHUTE && !funnel_counts(&state, over_belt) {
        return;
    }
    let Some(be) = host.block_entity(level, pos.to_array()) else { return };
    let Some(nbt) = be.data(&*host) else { return };
    let mut f = load_smart(&*host, block, &nbt);
    let up_to = row == 0;
    if (if f.up_to { 0 } else { 1 }, f.count) == (row, value) {
        return;
    }
    f.count = value.clamp(1, f.max);
    f.up_to = up_to;
    save_smart(host, be, block, pos.to_array(), &f);
    // `playFeedbackSound`.
    let c = arr(pos.as_dvec3() + 0.5);
    let _ = level.play_sound(host, "minecraft:entity.item_frame.add_item", c, mod_api::SoundSource::Blocks, 0.25, 2.0);
    let _ = level.play_sound(host, "minecraft:block.note_block.iron_xylophone", c, mod_api::SoundSource::Blocks, 0.03, 1.125);
}

/// Клиент: что видно у умного жёлоба (для окошка фильтра): фильтр, количество, «до»,
/// наибольшее, берёт ли из хранилища.
static SMART_VIEW: LazyLock<Mutex<HashMap<IVec3, (Option<ItemStack>, i32, bool, i32, bool)>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// Клиент: окошко фильтра умного жёлоба в `pos` — (количество, «до», наибольшее, видно ли
/// количество (`isCountVisible`), есть ли фильтр).
pub(crate) fn smart_view(pos: IVec3) -> Option<(i32, bool, i32, bool, bool)> {
    let g = SMART_VIEW.lock().unwrap_or_else(|e| e.into_inner());
    g.get(&pos).map(|(f, count, up_to, max, ext)| (*count, *up_to, *max, *ext && *max > 1, f.is_some()))
}

/// Окошко фильтра умного жёлоба под точкой `point` (клетка `pos`): грань окошка
/// (`SmartChuteFilterSlotPositioning`: на боках, (8, 11, 15.5) / 16, ловится ближе 0.25).
pub(crate) fn smart_filter_side(state: &str, pos: IVec3, point: [f64; 3]) -> Option<(IVec3, [f64; 3])> {
    if kinetics::block_of(state) != SMART_CHUTE {
        return None;
    }
    let hit = DVec3::from_array(point) - pos.as_dvec3();
    [IVec3::NEG_Z, IVec3::Z, IVec3::NEG_X, IVec3::X].into_iter().find_map(|side| {
        let at = rotate_centered_y(voxel(8.0, 11.0, 15.5), horizontal_angle(side));
        let at = DVec3::new(at[0] as f64, at[1] as f64, at[2] as f64);
        crate::createui::near((hit - at).length(), 0.25).then(|| (side, (pos.as_dvec3() + at).to_array()))
    })
}

// ───────────────────────── шлюзы ─────────────────────────

const FUNNEL_KEY: &str = "PbFunnel";

/// Откуда шлюз берёт и куда кладёт: блок позади него и грань этого блока.
fn funnel_target(state: &str, pos: IVec3) -> Option<(IVec3, IVec3)> {
    let f = facing_vec(state)?;
    Some((pos - f, f))
}

/// Фильтр латунного шлюза целиком (`FilteringBehaviour.filter`); старые данные — только id.
pub(crate) fn funnel_filter_stack(host: &dyn Host, nbt: &Compound) -> Option<ItemStack> {
    let Some(Tag::Compound(c)) = nbt.get(&FUNNEL_KEY.into()) else { return None };
    if c.get(&"FilterItem".into()).is_some() {
        return crate::filters::slot_load(host, c, "FilterItem");
    }
    let id = funnel_filter(nbt)?;
    ItemStack::new(host.item_key(&Identifier::parse(&id).ok()?)?, 1)
}

/// Id предмета в фильтре латунного шлюза (для показа на клиенте).
fn funnel_filter(nbt: &Compound) -> Option<String> {
    let Some(Tag::Compound(c)) = nbt.get(&FUNNEL_KEY.into()) else { return None };
    match c.get(&"Filter".into()) {
        Some(Tag::String(s)) if !s.to_string_lossy().is_empty() => Some(s.to_string_lossy().to_string()),
        _ => None,
    }
}

struct Funnel;

#[mod_api::horizon_part]
impl BlockEntityPart for Funnel {
    fn block_entity_ticks(&self, _host: &dyn Host, e: &mut BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut BlockEntityTickEvent<'_>) {
        *e.reply = BlockEntityTickReply::Unchanged;
        let dim = host.dimension().to_owned();
        let Some(level) = level_of(&*host, &dim) else { return };
        let pos = IVec3::from_array(e.pos);
        let s = state_at(&*host, level, pos);
        let block = kinetics::block_of(&s).to_owned();
        if !is_funnel(&block) || crate::mounted::funnel_rides(&dim, pos) {
            return;
        }
        // Сигнал редстоуна отключает шлюз (`FunnelBlock.POWERED`): обновить состояние — в тике уровня.
        let powered = level.has_neighbor_signal(&*host, pos.to_array());
        if (kinetics::prop(&s, "powered") == Some("true")) != powered {
            with_queue(|q| q.push((dim.clone(), pos, plotsrv::with_prop(&s, "powered", if powered { "true" } else { "false" }))));
            return;
        }
        // Ремень под шлюзом появился или пропал (`updateShape`).
        let below = state_at(&*host, level, pos - IVec3::Y);
        if let Some(next) = updated_funnel_state(&s, &below) {
            let data = e.entity.nbt.get(&FUNNEL_KEY.into()).cloned();
            with_queue(|q| q.push((dim.clone(), pos, next)));
            if let Some(d) = data {
                with_psi(|p| p.restore.push((dim.clone(), pos, d)));
            }
            return;
        }
        let Some((target, f)) = funnel_target(&s, pos) else { return };
        let side = dir_of(f);
        let smart = is_brass(&block).then(|| funnel_smart(&*host, &e.entity.nbt));
        let filter = smart.as_ref().and_then(|f| f.filter.clone());
        let pass = |h: &dyn ServerHost, st: &ItemStack| crate::filters::test(h, level, filter.as_ref(), st);
        let mut c = match e.entity.nbt.get(&FUNNEL_KEY.into()) {
            Some(Tag::Compound(c)) => c.clone(),
            _ => Compound::new(),
        };
        let before = c.clone();
        // `extractionCooldown`: пока идёт — только убывает.
        let mut cooldown = crate::chute::int(&c, "Cool");
        let ready = cooldown == 0;
        if cooldown > 0 {
            cooldown -= 1;
        }
        let belt = is_belt_funnel(&block);
        let movement = if belt { beltinv::movement_at(&*host, &dim, level, pos - IVec3::Y) } else { None };
        let mode = mode_of(&s, movement);
        let (amount, exact) = amount_to_extract(smart.as_ref());
        let mut moved = false;
        let mut inward = false;
        match mode {
            Mode::PushingToBelt if ready => {
                // `activateExtractingBeltFunnel`: на ремень (депо, метатель) под шлюзом, со
                // стороны, куда смотрит шлюз.
                let out = pos - IVec3::Y;
                if beltinv::is_belt_at(&*host, level, out) {
                    let fits = |h: &dyn ServerHost, x: &ItemStack| pass(h, x) && beltinv::can_offer(h, &dim, level, out, f, x);
                    if let Some(st) = extract_mode(host, level, target, side, &fits, exact, amount, true) {
                        if beltinv::can_offer(&*host, &dim, level, out, f, &st)
                            && let Some(got) = extract_counted(host, level, target, side, &fits, exact, amount)
                        {
                            if !beltinv::offer(&*host, &dim, level, out, f, &got) {
                                let _ = insert_at(host, level, target, side, got);
                            } else {
                                crate::detector::funnel_transfer(host, level, pos, &got);
                                moved = true;
                            }
                        }
                    }
                } else if let Some(st) = extract_mode(host, level, target, side, &pass, exact, amount, true) {
                    let n = accepts(host, level, out, Some(Direction::Up), &st);
                    if n >= st.count()
                        && let Some(got) = extract_counted(host, level, target, side, &pass, exact, amount)
                    {
                        let rest = insert_at(host, level, out, Some(Direction::Up), got.clone());
                        moved = transferred(host, level, pos, &got, rest.as_ref());
                        if let Some(rest) = rest {
                            let _ = insert_at(host, level, target, side, rest);
                        }
                    }
                }
                if moved {
                    cooldown = cfg::DEFAULT_EXTRACTION_TIMER.get();
                }
            }
            Mode::Extract if ready => {
                // Выдать: из хранилища позади — на ремень/депо/жёлоб впереди или в мир.
                let out = pos + f;
                let out_side = dir_of(-f);
                let into_block = {
                    let ob = kinetics::block_of(&state_at(&*host, level, out)).to_owned();
                    ob == "create:belt" || ob == crate::logistics::DEPOT || is_chute_block(&ob)
                };
                if into_block {
                    // Жёлоб берёт сбоку и сверху не всегда (`canDirectlyInsert`).
                    if crate::chute::direct(&*host, level, out)
                        && let Some(st) = extract_mode(host, level, target, side, &pass, exact, amount, true) {
                        let n = accepts(host, level, out, out_side, &st);
                        if n > 0
                            && (!exact || n >= st.count())
                            && let Some(got) = extract_counted(host, level, target, side, &pass, exact, amount.min(n))
                        {
                            let rest = insert_at(host, level, out, out_side, got.clone());
                            moved = transferred(host, level, pos, &got, rest.as_ref());
                            if let Some(rest) = rest {
                                let _ = insert_at(host, level, target, side, rest);
                            }
                        }
                    }
                } else {
                    // В мир, если перед шлюзом нет других предметов (`FunnelBlockEntity.tickAsExtractor`).
                    // Предмет выпадает из горловины в клетке шлюза: пока прошлый не ушёл — ждать.
                    let lo = pos.as_dvec3();
                    let busy = !items_in(host, level, lo + 0.02, lo + 0.98).is_empty();
                    let solid = mech::cell_boxes(&*host, level, pos + f).is_some_and(|b| b.iter().any(|bx| bx[3] - bx[0] > 0.9 && bx[4] - bx[1] > 0.9));
                    if !busy
                        && !solid
                        && let Some(got) = extract_counted(host, level, target, side, &pass, exact, amount)
                    {
                        // Из горловины строго вниз, вне коробки шлюза (иначе предмет
                        // выталкивает из блока вбок): у бокового — в свободной передней части
                        // клетки, у смотрящего вниз — под его коробкой.
                        let at = match f.y {
                            -1 => pos.as_dvec3() + DVec3::new(0.5, 0.05, 0.5),
                            1 => pos.as_dvec3() + DVec3::new(0.5, 0.7, 0.5),
                            _ => pos.as_dvec3() + DVec3::new(0.5, 0.25, 0.5) + f.as_dvec3() * 0.35,
                        };
                        let v = if f.y == 1 { DVec3::new(0.0, 4.0 / 16.0, 0.0) } else { DVec3::ZERO };
                        if matches!(level.spawn_item_with_motion(host, at.x, at.y, at.z, got.clone(), v.to_array(), 10), Ok(Some(_))) {
                            crate::detector::funnel_transfer(host, level, pos, &got);
                            moved = true;
                        } else {
                            let _ = insert_at(host, level, target, side, got);
                        }
                    }
                }
                if moved {
                    cooldown = cfg::DEFAULT_EXTRACTION_TIMER.get();
                }
            }
            Mode::Collect => {
                // Принять брошенные в шлюз предметы (`FunnelBlock.onEntityInside`).
                let lo = pos.as_dvec3();
                for ent in items_in(host, level, lo - 0.05, lo + 1.05) {
                    let Some(item) = host.item_entity(ent) else { continue };
                    let Some(st) = item.stack(&*host) else { continue };
                    if !pass(&*host, &st) {
                        continue;
                    }
                    let result = insert_at(host, level, target, side, st.clone());
                    transferred(host, level, pos, &st, result.as_ref());
                    match result {
                        None => {
                            let _ = ent.discard(host);
                            moved = true;
                        }
                        Some(rest) if rest.count() < st.count() => {
                            let _ = item.set_stack(host, rest);
                            moved = true;
                        }
                        _ => {}
                    }
                }
                let grid = crate::plotent::Grid::at(&*host, level, pos);
                for ent in grid.entities(&*host, level, lo, lo + 1.0) {
                    if !crate::pkgentity::is_package(&*host, ent) {
                        continue;
                    }
                    let Some(at) = grid.position(&*host, ent) else { continue };
                    let out = facing_vec(&s).unwrap_or(IVec3::Y);
                    let open = lo + 0.5 - out.as_dvec3() * 0.125;
                    if (at - open).dot(out.as_dvec3()) < 0.0 {
                        continue;
                    }
                    let Some(st) = crate::pkgentity::box_of(host, ent.id()).filter(|s| pass(&*host, s)) else { continue };
                    let y = if out == IVec3::Y { 0.25 } else { -0.5 };
                    if crate::pkgentity::landed(host, ent, grid.world(open + DVec3::Y * y)).is_none() {
                        continue;
                    }
                    let result = insert_at(host, level, target, side, st.clone());
                    transferred(host, level, pos, &st, result.as_ref());
                    if result.is_none() {
                        let _ = ent.discard(host);
                        moved = true;
                    }
                }
                inward = true;
            }
            // Редстоун сбрасывает паузу выдачи.
            Mode::Paused => cooldown = 0,
            _ => {}
        }
        c.insert("Cool".into(), Tag::Int(cooldown));
        if moved {
            if !plot::in_area(pos.x, pos.z) {
                crate::advancements::owned_event(&*host, level, &e.entity.nbt, crate::advancements::Builtin::Funnel);
            }
            c.insert("Flap".into(), Tag::Int(crate::chute::int(&c, "Flap").wrapping_add(1)));
            c.insert("FlapIn".into(), Tag::Byte(inward as i8));
        }
        if c != before {
            e.entity.nbt.insert(FUNNEL_KEY.into(), Tag::Compound(c));
            *e.reply = BlockEntityTickReply::Changed;
            if moved {
                host.block_entity_sync(e.pos);
            }
        }
    }

    fn block_entity_update_tag(&self, e: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let t = e.entity.nbt.get(&FUNNEL_KEY.into())?.clone();
        let mut c = Compound::new();
        c.insert(FUNNEL_KEY.into(), t);
        Some(c)
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut BlockEntitySubmitEvent<'_>) {
        let Some(s) = host.block_state_string(e.state) else { return };
        let Some(f) = facing_vec(&s) else { return };
        let pos = IVec3::from_array(e.pos);
        // Заслонки (`FunnelRenderer`).
        if f.y == 0 {
            let counter = match e.entity.nbt.get(&FUNNEL_KEY.into()) {
                Some(Tag::Compound(c)) => Some((crate::chute::int(c, "Flap"), matches!(c.get(&"FlapIn".into()), Some(Tag::Byte(1))))),
                _ => None,
            };
            let now = crate::create::game_time(&*e.draw) as f64 + e.draw.partial() as f64;
            let value = flap_value(host, pos, counter, now);
            draw_flaps(&mut *e.draw, &s, f, value);
        }
        // Фильтр латунного шлюза (`FilteringRenderer` с `FunnelFilterSlotPositioning`).
        let Some(id) = funnel_filter(&e.entity.nbt).filter(|_| crate::createui::filter_near(host, e.pos)) else { return };
        let Some(key) = Identifier::parse(&id).ok().and_then(|i| host.item_key(&i)) else { return };
        let Some(stack) = ItemStack::new(key, 1) else { return };
        let block3d = beltinv::item_is_3d(&*host, &id, key);
        let draw = &mut *e.draw;
        draw.still();
        for side in filter_sides(&s, f) {
            let Some((at, rot)) = filter_slot(&s, f, side) else { continue };
            draw.push();
            draw.translate(at);
            for (axis, deg) in rot {
                draw.rotate_about(axis, deg, [0.0; 3]);
            }
            crate::createui::submit_count(draw, IVec3::from_array(e.pos), side, &id, block3d);
            // `ValueBoxTransform.scale` и `ValueBoxRenderer.renderItemIntoValueBox`.
            let k = 0.5 * (if block3d { 1.0 } else { 0.5 } + 1.0 / 64.0);
            draw.scale([k; 3]);
            let z = (if block3d { 0.0 } else { -0.15 }) + custom_z_offset(&id);
            draw.translate([0.0, 0.0, z]);
            draw.item(&stack, mod_api::ItemDisplayContext::Fixed, None, 0);
            draw.pop();
        }
    }

    fn block_entity_render_bounding_box(&self, _host: &dyn ClientHost, e: &mut BlockEntityRenderBoundingBoxEvent<'_>) {
        *e.bounds = [-0.5, -0.5, -0.5, 1.5, 1.5, 1.5];
    }
}

/// Первый подходящий предмет хранилища (без изъятия).
pub(crate) fn extract_peek(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, side: Option<Direction>, filter: &dyn Fn(&dyn ServerHost, &ItemStack) -> bool) -> Option<ItemStack> {
    let cap = level.capability(host, &ITEMS, pos.to_array(), side)?;
    for index in 0..cap.size(host) {
        let Some(res) = cap.resource(host, index) else { continue };
        let n = cap.amount(host, index);
        if n == 0 || !filter(&*host, res.as_stack()) {
            continue;
        }
        let mut out = res.as_stack().clone();
        out.set_count(n.min(host.max_stack_size(res.item()).unwrap_or(64).max(1))).ok()?;
        return Some(out);
    }
    None
}

/// Клик по окошку фильтра латунного шлюза — фильтр, клик забирает сервер. Общее правило
/// сервера и клиента (`clicks::client_takes_click`).
pub(crate) fn filter_hit(state: &str, pos: IVec3, point: [f64; 3]) -> bool {
    let block = kinetics::block_of(state);
    let Some(f) = facing_vec(state).filter(|_| is_brass(block)) else { return false };
    let hit = DVec3::from_array(point) - pos.as_dvec3();
    // `ValueBoxTransform.testHit`: ближе половины размера окошка (0.5 / 2).
    filter_sides(state, f).into_iter().filter_map(|side| filter_slot(state, f, side)).any(|(at, _)| (hit - DVec3::new(at[0] as f64, at[1] as f64, at[2] as f64)).length() < 0.25)
}

/// Шлюз в руке (`FunnelItem.funnelItemAlwaysPlacesWhenUsed`): клик по блоку только ставит его.
pub(crate) fn funnel_always_places(host: &HostSide, click: &mod_api::BlockClick<'_>) -> bool {
    let h: &dyn Host = match host {
        HostSide::Server(h) => &**h,
        HostSide::Client(h) => &**h,
    };
    click.stack.is_some_and(|st| matches!(id_of(h, st).as_str(), ANDESITE_FUNNEL | BRASS_FUNNEL))
}

#[mod_api::horizon_part]
impl BlockPart for Funnel {
    fn on_destroyed_by_player(&self, host: &mut dyn ServerHost, e: &mut mod_api::OnDestroyedByPlayerEvent<'_>) -> Option<bool> {
        drop_filter_item(host, e);
        None
    }

    /// `FunnelItem.getPlacementState`: `FunnelBlock.getStateForPlacement` (смотрит от грани, на
    /// которую ставят, если позади не шлюз; обычно тянет из хранилища, с Shift — кладёт в
    /// него), а боковой над ремнём (депо, метателем) — шлюз на ремне.
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<mod_api::BlockState>> {
        let c = e.context;
        let pos = IVec3::new(c.pos.x, c.pos.y, c.pos.z);
        let face = mech::face_vec(c.face);
        let own = level.state_string(e.state).unwrap_or_default();
        let metal = if kinetics::block_of(&own).contains("brass") { "brass" } else { "andesite" };
        let extracting = !c.sneaking;
        // `POWERED` выставит тик шлюза (`hasNeighborSignal`).
        let powered = false;
        let state_of = |p: IVec3| level.block_state(p.to_array()).and_then(|b| level.state_string(b)).unwrap_or_default();
        // `canSurvive`: позади не шлюз.
        let dirs = crate::packager::nearest_looking(c.yaw, c.pitch, face, c.replace_clicked);
        let dir = dirs.iter().copied().find(|d| !is_funnel(kinetics::block_of(&state_of(pos + *d)))).unwrap_or(-face);
        let facing_v = -dir;
        let (a, s) = kinetics::axis_sign(facing_v);
        let facing = mech::facing_name(a, s);
        let water = if kinetics::block_of(&state_of(pos)) == "minecraft:water" { "true" } else { "false" };
        // Шлюз на ремне — другой блок: Horizon берёт отсюда только состояние этого блока,
        // поэтому его ставит `FunnelItemPart::on_block_placed_by`.
        level.block_state_id(&format!("create:{metal}_funnel[extracting={extracting},facing={facing},powered={powered},waterlogged={water}]")).map(Some)
    }

    /// Латунный шлюз: клик предметом по окошку — фильтр, пустой рукой — снять фильтр.
    fn use_item_on(&self, host: &mut dyn ServerHost, e: &mut UseItemOnEvent<'_>) -> Option<InteractionResult> {
        filter_click(host, e.click)
    }

    fn use_without_item(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        filter_click(host, e.click)
    }
}

/// `FunnelItem.getPlacementState`: боковой шлюз над ремнём (депо, метателем) — сразу шлюз на
/// ремне.
struct FunnelItemPart;

#[mod_api::horizon_part]
impl mod_api::ItemPart for FunnelItemPart {
    fn on_block_placed_by(&self, host: &mut dyn ServerHost, e: &mut mod_api::OnBlockPlacedByEvent<'_>) {
        let dim = host.dimension().to_owned();
        let Some(level) = level_of(&*host, &dim) else { return };
        let pos = IVec3::from_array(e.pos);
        let s = state_at(&*host, level, pos);
        let below = state_at(&*host, level, pos - IVec3::Y);
        if let Some(next) = updated_funnel_state(&s, &below) {
            create::set_state_pub(host, &dim, e.pos, &next);
        }
        if !plot::in_area(pos.x, pos.z)
            && let Some(p) = e.placer
            && let Some(be) = host.block_entity(level, e.pos)
        {
            let mut data = Compound::new();
            crate::advancements::set_owner(&mut data, p);
            let _ = be.merge_data(host, data);
        }
    }
}

fn filter_click(host: &mut dyn ServerHost, click: &mod_api::BlockClick<'_>) -> Option<InteractionResult> {
    let dim = click.dimension.key().id().to_owned();
    let level = level_of(&*host, &dim)?;
    let pos = IVec3::from_array(click.pos);
    let s = state_at(&*host, level, pos);
    if !filter_hit(&s, pos, click.hit.point) {
        return None;
    }
    let player = host.player(click.player)?;
    smart_short_interact(host, level, pos, player);
    Some(InteractionResult::Success)
}

/// Шлюз, кладущий в хранилище: через него можно класть (`FunnelBlock` как вход хранилища позади).
struct FunnelInto {
    target: IVec3,
    side: Option<Direction>,
    filter: Option<ItemStack>,
}

impl ResourceHandler<ItemResource> for FunnelInto {
    fn size(&self, _host: &mut dyn ServerHost) -> usize {
        1
    }
    fn resource(&self, _host: &mut dyn ServerHost, _index: usize) -> Option<ItemResource> {
        None
    }
    fn amount(&self, _host: &mut dyn ServerHost, _index: usize) -> u32 {
        0
    }
    fn capacity(&self, host: &mut dyn ServerHost, _index: usize, resource: &ItemResource) -> u32 {
        host.max_stack_size(resource.item()).unwrap_or(64)
    }
    fn insert(&self, host: &mut dyn ServerHost, tx: &Transaction, _index: usize, resource: &ItemResource, amount: u32) -> u32 {
        let Some(level) = level_of(&*host, host.dimension()) else { return 0 };
        if !crate::filters::test(&*host, level, self.filter.as_ref(), resource.as_stack()) {
            return 0;
        }
        let Some(cap) = level.capability(host, &ITEMS, self.target.to_array(), self.side) else { return 0 };
        cap.insert_any(host, tx, resource, amount)
    }
    fn extract(&self, _host: &mut dyn ServerHost, _tx: &Transaction, _index: usize, _resource: &ItemResource, _amount: u32) -> u32 {
        0
    }
}

// ───────────────────────── переносной интерфейс хранилища ─────────────────────────

/// Связь неподвижного интерфейса с постройкой.
#[derive(Clone, Debug)]
struct Link {
    body: u64,
    incarnation: u64,
    train: bool,
    born:u64,
    last_seen:u64,
    /// Тик последнего переноса (или соединения).
    last: u64,
    /// Насколько выдвинуться (блоков).
    reach: f32,
}

#[derive(Default)]
struct PsiServer {
    /// (измерение, клетка неподвижного интерфейса) → связь.
    links: HashMap<(String, IVec3), Link>,
    /// Постройки, которые стоят ради переноса (`MovementContext.stall`).
    stalled: HashSet<(String, u64)>,
    /// Пары (интерфейс, тело), уже отработавшие: не соединяться, пока тело не уйдёт.
    done: HashSet<(String, IVec3, u64)>,
    /// Тик уровня (для таймера простоя в обработчике хранилища).
    tick: HashMap<String, u64>,
    /// Изменения состояний шлюзов (сигнал редстоуна), отложенные до тика уровня.
    queue: Vec<(String, IVec3, String)>,
    /// Данные шлюза (фильтр), которые вернуть после смены блока шлюз ↔ шлюз на ремне.
    restore: Vec<(String, IVec3, Tag)>,
}

static PSI_SERVER: Mutex<Option<PsiServer>> = Mutex::new(None);

fn with_psi<R>(f: impl FnOnce(&mut PsiServer) -> R) -> R {
    let mut g = PSI_SERVER.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(PsiServer::default))
}

fn with_queue(f: impl FnOnce(&mut Vec<(String, IVec3, String)>)) {
    with_psi(|s| f(&mut s.queue));
}

pub(crate) fn clear_server() {
    crate::pfi::clear_server();
    *PSI_SERVER.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// Стоит ли постройка `body` ради переноса предметов.
pub(crate) fn stalled(dim: &str, body: u64) -> bool {
    crate::stabil::parts_of(dim, body).into_iter().chain([body]).any(|b| stalled_itself(dim, b))
}

fn stalled_itself(dim: &str, body: u64) -> bool {
    crate::actors::stalled(dim, body) || crate::deployer::stalled(dim, body) || crate::pfi::stalled(dim, body) || with_psi(|s| s.stalled.contains(&(dim.to_owned(), body)))
}

/// Тики без переноса, после которых интерфейсы расходятся (`psiTimeout`).
fn psi_timeout() -> u64 {
    cfg::PSI_TIMEOUT.get() as u64
}
/// Тики на выдвижение интерфейса перед переносом.
const PSI_EXTEND: u64 = 10;

/// Хранилище постройки через неподвижный интерфейс: все её хранилища подряд.
struct PsiStorage {
    dim: String,
    at: IVec3,
    body: u64,
    incarnation: u64,
}

type ItemsCap = mod_api::Capability<dyn ResourceHandler<ItemResource>>;
#[derive(Clone,Default)]
struct DockCargo {
    cells: Vec<IVec3>,
    carts: Vec<u128>,
}
impl PsiStorage {
    fn alive(&self) -> bool {
        with_psi(|s| {
            let tick=s.tick.get(&self.dim).copied().unwrap_or(0);
            s.links.get(&(self.dim.clone(), self.at)).is_some_and(|l|
                l.body==self.body && l.incarnation==self.incarnation
                    && (!l.train || tick >= l.born + 4))
        })
    }

    fn caps(&self,host:&mut dyn ServerHost) -> Vec<ItemsCap> {
        if !self.alive() {return vec![];}
        let Some(level)=level_of(&*host,&self.dim) else{return vec![];};
        if with_psi(|s|s.links.get(&(self.dim.clone(),self.at)).is_some_and(|l|l.train))
            && level.has_neighbor_signal(&*host,self.at.to_array()) {return vec![];}
        let Some(topology)=CELLS.lock().unwrap_or_else(|e|e.into_inner())
            .get(&(self.dim.clone(),self.body)).cloned() else{return vec![];};
        let mut caps:Vec<_>=topology.cells.into_iter()
            .filter_map(|p|level.capability(host,&ITEMS,p.to_array(),None)).collect();
        for id in topology.carts {
            if let Some(e)=crate::cart::cargo_cart(host,level,id)
                && let Some(items)=e.capability(host,&mod_api::ENTITY_ITEMS,())
            {
                caps.push(items);
            }
        }
        caps
    }

    fn locate(&self, host: &mut dyn ServerHost, index: usize) -> Option<(ItemsCap, usize)> {
        let mut i = index;
        for cap in self.caps(host) {
            let n = cap.size(host);
            if i < n {
                return Some((cap, i));
            }
            i -= n;
        }
        None
    }

    fn touch(&self, host: &mut dyn ServerHost) {
        with_psi(|s| {
            let now = s.tick.get(&self.dim).copied().unwrap_or(0);
            if let Some(l) = s.links.get_mut(&(self.dim.clone(), self.at))
                && l.body==self.body && l.incarnation==self.incarnation {
                l.last = now;
            }
        });
        // Capability probes also call insert/extract and can roll back, even
        // in a nested transaction. The game's native BE data journal rolls
        // off this marker for both sorts of abort; no process-local flag can
        // distinguish them. The stationary interface's own tick consumes it.
        if let Some(level) = level_of(&*host, &self.dim)
            && let Some(be) = host.block_entity(level, self.at.to_array())
            && be.data(&*host).is_some_and(|nbt| crate::advancements::has_owner(&nbt))
        {
            let mut data = Compound::new();
            data.insert(PSI_TRANSFER.into(), Tag::Byte(1));
            let _ = be.merge_data(host, data);
        }
    }
}

impl ResourceHandler<ItemResource> for PsiStorage {
    fn size(&self, host: &mut dyn ServerHost) -> usize {
        self.caps(host).iter().map(|cap|cap.size(host)).sum()
    }
    fn resource(&self, host: &mut dyn ServerHost, index: usize) -> Option<ItemResource> {
        let (cap, i) = self.locate(host, index)?;
        cap.resource(host, i)
    }
    fn amount(&self, host: &mut dyn ServerHost, index: usize) -> u32 {
        self.locate(host, index).map_or(0, |(cap, i)| cap.amount(host, i))
    }
    fn capacity(&self, host: &mut dyn ServerHost, index: usize, resource: &ItemResource) -> u32 {
        self.locate(host, index).map_or(0, |(cap, i)| cap.capacity(host, i, resource))
    }
    fn insert(&self, host: &mut dyn ServerHost, tx: &Transaction, index: usize, resource: &ItemResource, amount: u32) -> u32 {
        if crate::borehead::owns(&self.dim, self.body) {
            return 0;
        }
        let Some((cap, i)) = self.locate(host, index) else { return 0 };
        let n = cap.insert(host, tx, i, resource, amount);
        if n > 0 {
            self.touch(host);
        }
        n
    }
    fn extract(&self, host: &mut dyn ServerHost, tx: &Transaction, index: usize, resource: &ItemResource, amount: u32) -> u32 {
        let Some((cap, i)) = self.locate(host, index) else { return 0 };
        let n = cap.extract(host, tx, i, resource, amount);
        if n > 0 {
            self.touch(host);
        }
        n
    }
}

/// Хранилище за неподвижным интерфейсом `pos`, пока к нему пристыкована постройка и он
/// выдвинулся.
fn psi_storage(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3) -> Option<Box<dyn ResourceHandler<ItemResource>>> {
    let dim = level.dimension().id(&*host)?;
    let (body,incarnation) = with_psi(|s| {
        s.links.get(&(dim.clone(), pos)).map(|l| (l.body,l.incarnation))
    })?;
    Some(Box::new(PsiStorage { dim, at: pos, body, incarnation }))
}

/// Хранилища пристыкованных построек (из тика уровня: в обработчике нет доступа к телам).
static CELLS: LazyLock<Mutex<HashMap<(String, u64), DockCargo>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
static PSI_INCAR: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// Do not keep the last native cargo capability after packing or detaching
/// its cart, even if a duct still holds its old PSI handle for this tick.
pub(crate) fn revoke_cart_cargo(dim:&str,id:u64) {
    if let Some(c)=CELLS.lock().unwrap_or_else(|e|e.into_inner()).get_mut(&(dim.to_owned(),id)) {
        c.carts.clear();
    }
}

/// Данные интерфейса для клиента: выдвинут ли и насколько.
const PSI_KEY: &str = "PbPsi";
const PSI_TRANSFER: &str = "PbPsiAdvancementTransfer";

fn take_committed_psi_transfer(nbt: &mut Compound) -> bool {
    nbt.remove(&PSI_TRANSFER.into()) == Some(Tag::Byte(1))
}


struct Psi;

#[mod_api::horizon_part]
impl BlockEntityPart for Psi {
    fn block_entity_ticks(&self, _host: &dyn Host, e: &mut BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut BlockEntityTickEvent<'_>) {
        *e.reply = BlockEntityTickReply::Unchanged;
        let dim = host.dimension().to_owned();
        let pos = IVec3::from_array(e.pos);
        if take_committed_psi_transfer(&mut e.entity.nbt) {
            if let Some(level) = level_of(&*host, &dim) {
                crate::advancements::owned_event(&*host, level, &e.entity.nbt, crate::advancements::Builtin::PortableStorage);
            }
            *e.reply = BlockEntityTickReply::Changed;
        }
        let reach = with_psi(|s| s.links.get(&(dim.clone(), pos)).map_or(0.0, |l| l.reach));
        let mut c = Compound::new();
        c.insert("Reach".into(), Tag::Float(reach.to_bits()));
        let t = Tag::Compound(c);
        if e.entity.nbt.get(&PSI_KEY.into()) != Some(&t) {
            e.entity.nbt.insert(PSI_KEY.into(), t);
            *e.reply = BlockEntityTickReply::Changed;
            host.block_entity_sync(e.pos);
        }
    }

    fn block_entity_update_tag(&self, e: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let t = e.entity.nbt.get(&PSI_KEY.into())?.clone();
        let mut c = Compound::new();
        c.insert(PSI_KEY.into(), t);
        Some(c)
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut BlockEntitySubmitEvent<'_>) {
        // `PortableStorageInterfaceRenderer`: средняя часть и голова выдвигаются к постройке.
        let target = match e.entity.nbt.get(&PSI_KEY.into()) {
            Some(Tag::Compound(c)) => crate::chute::float(c, "Reach"),
            _ => 0.0,
        };
        let draw = &mut *e.draw;
        let now = kinetics::clock(draw.partial());
        let ext = psi_extension(IVec3::from_array(e.pos), target, now);
        let Some(s) = host.block_state_string(e.state) else { return };
        let Some(f) = facing_vec(&s) else { return };
        let (a, sg) = kinetics::axis_sign(f);
        let steps = kinetics::turn_steps(kinetics::facing_turns_up(a, sg));
        let fv = f.as_vec3();
        if crate::ponder::show::frame().is_none() {
            note_world_psi(IVec3::from_array(e.pos), f, ext, now);
        }
        draw.still();
        draw.push();
        draw.translate((fv * ext * 0.5).to_array());
        create::draw_model(draw, if target > 0.0 { PSI_MIDDLE_POWERED } else { PSI_MIDDLE }, &steps, None);
        draw.pop();
        draw.push();
        draw.translate((fv * ext).to_array());
        create::draw_model(draw, PSI_TOP, &steps, None);
        draw.pop();
    }

    fn block_entity_render_bounding_box(&self, _host: &dyn ClientHost, e: &mut BlockEntityRenderBoundingBoxEvent<'_>) {
        *e.bounds = [-1.0, -1.0, -1.0, 2.0, 2.0, 2.0];
    }
}

/// Клиент: неподвижные интерфейсы, нарисованные недавно: клетка → (куда смотрит, выдвижение, тик).
static WORLD_PSI: LazyLock<Mutex<HashMap<IVec3, (IVec3, f32, f64)>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

fn note_world_psi(pos: IVec3, f: IVec3, ext: f32, now: f64) {
    let mut g = WORLD_PSI.lock().unwrap_or_else(|e| e.into_inner());
    g.retain(|_, v| now - v.2 < 40.0);
    g.insert(pos, (f, ext, now));
}

/// Клиент: насколько выдвинуть интерфейс постройки, центр которого сейчас в точке мира `p`:
/// навстречу неподвижному, что смотрит на него (`PortableStorageInterfaceRenderer` у обоих).
pub(crate) fn body_psi_extension(p: DVec3) -> f32 {
    let g = WORLD_PSI.lock().unwrap_or_else(|e| e.into_inner());
    let mut best = 0.0f32;
    for (pos, (f, ext, _)) in g.iter() {
        if *ext <= 0.0 {
            continue;
        }
        let c = pos.as_dvec3() + 0.5;
        let d = p - c;
        let along = d.dot(f.as_dvec3());
        if (0.5..2.6).contains(&along) && (d - f.as_dvec3() * along).length() < 0.6 {
            best = best.max(*ext);
        }
    }
    best
}

/// Клиент: выдвижение интерфейса `pos` к цели `target` (плавно, за полсекунды).
fn psi_extension(pos: IVec3, target: f32, now: f64) -> f32 {
    if crate::ponder::show::frame().is_some() {
        return target;
    }
    static EXT: LazyLock<Mutex<HashMap<IVec3, (f32, f64)>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
    let mut g = EXT.lock().unwrap_or_else(|e| e.into_inner());
    if g.len() > 4096 {
        g.clear();
    }
    let (v, t) = g.get(&pos).copied().unwrap_or((target, now));
    let dt = (now - t).clamp(0.0, 5.0) as f32;
    let step = dt / PSI_EXTEND as f32;
    let nv = if v < target { (v + step).min(target) } else { (v - step).max(target) };
    g.insert(pos, (nv, now));
    nv
}

#[mod_api::horizon_part]
impl BlockPart for Psi {
    /// `PortableStorageInterfaceBlock`: смотрит от грани, на которую ставят.
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<mod_api::BlockState>> {
        // `PortableStorageInterfaceBlock.getStateForPlacement`: контактной стороной к игроку,
        // с Shift — от игрока.
        let c = &e.context;
        let look = mech::nearest_dir(mech::look_vec(c.yaw, c.pitch));
        let face = if c.sneaking { look } else { -look };
        let (a, s) = kinetics::axis_sign(face);
        level.block_state_id(&format!("{PSI}[facing={}]", mech::facing_name(a, s))).map(Some)
    }
}

// ───────────────────────── тик уровня ─────────────────────────

fn train_psi_probe(base:DVec3,facing:DVec3) -> Option<(DVec3,IVec3)> {
    let ax=(0..3).max_by(|&a,&b| facing[a].abs().total_cmp(&facing[b].abs()))?;
    let mut d=IVec3::ZERO;
    d[ax]=facing[ax].signum() as i32;
    if d==IVec3::ZERO || d.as_dvec3().distance_squared(facing) > 0.25 {return None;}
    Some((base+facing*1.85,d))
}
/// Интерфейсы на постройках: стыковка с неподвижными, остановка постройки на время переноса,
/// расстыковка по простою (`PortableStorageInterfaceMovement`). И отложенные состояния шлюзов.
pub(crate) fn server_tick(host: &mut dyn ServerHost, st: &mut State, dim: &str, level: LevelRef) {
    let tick = st.world(dim).tick;
    let queue: Vec<(String, IVec3, String)> = with_psi(|s| {
        s.tick.insert(dim.to_owned(), tick);
        let (mine, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut s.queue).into_iter().partition(|q| q.0 == dim);
        s.queue = rest;
        mine
    });
    let restore: Vec<(String, IVec3, Tag)> = with_psi(|s| {
        let (mine, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut s.restore).into_iter().partition(|q| q.0 == dim);
        s.restore = rest;
        mine
    });
    for (_, p, state) in queue {
        create::set_state_pub(host, dim, p.to_array(), &state);
    }
    for (_, p, data) in restore {
        if let Some(be) = host.block_entity(level, p.to_array()) {
            let mut c = Compound::new();
            c.insert(FUNNEL_KEY.into(), data);
            let _ = be.merge_data(host, c);
            host.block_entity_sync(p.to_array());
        }
    }

    let world = st.world(dim);
    crate::pfi::server_tick(host, world, dim, level);
    // Интерфейсы построек: тело, мировая клетка, куда смотрит.
    let mut moving: Vec<(u64, IVec3, IVec3)> = Vec::new();
    let mut found: HashMap<IVec3, (u64, f32, bool)> = HashMap::new();
    for (id, sub) in &world.subs {
        if !is_contraption(sub) || crate::cart::actors_paused(sub) {
            continue;
        }
        let Some(pose) = world.scene.pose(*id) else { continue };
        for v in &sub.visuals {
            let s = host.block_state_string(v.state).unwrap_or_default();
            if kinetics::block_of(&s) != PSI {
                continue;
            }
            // Выключен контроллером штуковины — не стыкуется.
            if sub.plot.is_some_and(|base| !crate::controls::actor_enabled(dim, base + v.local, PSI)) {
                continue;
            }
            let Some(f) = facing_vec(&s) else { continue };
            let wf = pose.rotation * f.as_dvec3();
            if let Some(train)=sub.train {
                if !crate::railway::train::portable_at_speed(dim,train) {continue;}
                let Some((point,d))=train_psi_probe(pose.to_world(v.local.as_dvec3()+0.5),wf) else{continue};
                let grid=point.floor().as_ivec3();
                for k in 0..=1 {
                    let q=grid+d*k;
                    if plot::in_area(q.x,q.z) || !level.is_loaded(&*host,q.to_array()) {continue;}
                    let s=state_at(&*host,level,q);
                    if kinetics::block_of(&s)==PSI && facing_vec(&s)==Some(-d)
                        && !level.has_neighbor_signal(&*host,q.to_array())
                        && host.block_entity(level,q.to_array()).is_some()
                    {
                        let gap=(q.as_dvec3()+0.5-point).dot(d.as_dvec3()).abs();
                        found.entry(q).or_insert((*id,((gap+0.85).min(2.)*0.5) as f32,true));
                        break;
                    }
                }
                continue;
            }
            // Только когда смотрит почти вдоль оси мира.
            let (ax, big) = (0..3).map(|i| (i, wf[i].abs())).fold((0, 0.0), |a, b| if b.1 > a.1 { b } else { a });
            if big < 0.9 {
                continue;
            }
            let mut d = IVec3::ZERO;
            d[ax] = wf[ax].signum() as i32;
            let cell = pose.to_world(v.local.as_dvec3() + 0.5).floor().as_ivec3();
            moving.push((*id, cell, d));
        }
    }
    for (id, cell, d) in &moving {
        for k in 1..=2 {
            let q = *cell + *d * k;
            if plot::in_area(q.x, q.z) {
                break;
            }
            let s = state_at(&*host, level, q);
            if kinetics::block_of(&s) == PSI && facing_vec(&s) == Some(-*d) {
                found.entry(q).or_insert((*id, if k == 2 { 0.5 } else { 0.15 }, false));
                break;
            }
            if !s.is_empty() && !is_air(kinetics::block_of(&s)) {
                break;
            }
        }
    }
    // Хранилища пристыкованных построек.
    let mut cells_now: HashMap<(String, u64), DockCargo> = HashMap::new();
    for (id, _,_) in found.values() {
        let key=(dim.to_owned(),*id);
        if !cells_now.contains_key(&key) {
            let cells=storage_cells(&*host,world,*id);
            let carts=crate::cart::cargo_bearers(host,level,dim,world,*id);
            cells_now.insert(key,DockCargo{cells,carts});
        }
    }
    let powered_ports: HashSet<_> = with_psi(|s| s.links.iter()
        .filter(|((d,_),l)| d==dim && l.train)
        .map(|((_,p),_)|*p).collect::<Vec<_>>())
        .into_iter().filter(|p|level.has_neighbor_signal(&*host,p.to_array())).collect();
    let mut sounds: Vec<(IVec3, bool)> = Vec::new();
    with_psi(|s| {
        // Ушедшие тела больше не помнятся как отработавшие.
        s.done.retain(|(d, p, b)| d != dim || found.get(p).is_some_and(|f| f.0 == *b));
        // Новые стыковки.
        for (p, (id, reach,train)) in &found {
            let key = (dim.to_owned(), *p);
            if let Some(old)=s.links.get_mut(&key) {
                if old.body==*id && old.train {
                    old.last_seen=tick;
                    old.reach=*reach;
                }
                continue;
            }
            if !train && s.done.contains(&(dim.to_owned(), *p, *id)) {
                continue;
            }
            let incarnation=PSI_INCAR.fetch_add(1,std::sync::atomic::Ordering::Relaxed);
            s.links.insert(key, Link { body: *id, incarnation, train:*train, born:tick,
                last_seen:tick,last:tick,reach:*reach });
            if !train {s.stalled.insert((dim.to_owned(),*id));}
            sounds.push((*p, true));
        }
        // Простой — расстыковка; тело ушло — тоже.
        let ended: Vec<(String, IVec3)> = s
            .links
            .iter()
            .filter(|((d, p), l)| d == dim && if l.train {
                tick >= l.last_seen.saturating_add(2) || powered_ports.contains(p)
            } else {
                tick > l.last + psi_timeout() + PSI_EXTEND || found.get(p).is_none_or(|f| f.0 != l.body)
            })
            .map(|(k, _)| k.clone())
            .collect();
        for k in ended {
            if let Some(l) = s.links.remove(&k) {
                if !l.train {s.done.insert((dim.to_owned(), k.1, l.body));}
                if !s.links.values().any(|o| o.body == l.body) {
                    s.stalled.remove(&(dim.to_owned(), l.body));
                }
                sounds.push((k.1, false));
            }
        }
    });
    {
        let mut g = CELLS.lock().unwrap_or_else(|e| e.into_inner());
        g.retain(|k, _| k.0 != dim);
        g.extend(cells_now);
    }
    for (p, on) in sounds {
        let at = p.as_dvec3() + 0.5;
        crate::sounds::play(host, level, if on { "minecraft:block.piston.extend" } else { "minecraft:block.piston.contract" }, arr(at), mod_api::SoundSource::Blocks, 0.3, 1.5);
    }
}

pub(crate) fn register(r: &mut dyn Registrar) {
    crate::chute::register(r);

    // Шлюзы.
    let ty = r.block_entity_type("create:funnel").blocks(&[ANDESITE_FUNNEL, BRASS_FUNNEL, ANDESITE_BELT_FUNNEL, BRASS_BELT_FUNNEL]).build();
    if let Err(e) = r.block_entity_part(&ty, Funnel) {
        eprintln!("physblock: funnels not registered: {e:?}");
    }
    for b in [ANDESITE_FUNNEL, BRASS_FUNNEL] {
        let item = r.item_key(b);
        r.item_part(item, FunnelItemPart);
    }
    for b in [ANDESITE_FUNNEL, BRASS_FUNNEL, ANDESITE_BELT_FUNNEL, BRASS_BELT_FUNNEL] {
        let key = r.block_key(b);
        // Кладущий шлюз — вход хранилища позади него.
        r.block_capability(&ITEMS, &key, |host, side, state, be| {
            let s = host.block_state_string(state)?;
            let block = kinetics::block_of(&s);
            let extracting = if is_belt_funnel(block) { kinetics::prop(&s, "shape") == Some("pushing") } else { kinetics::prop(&s, "extracting") == Some("true") };
            if extracting || kinetics::prop(&s, "powered") == Some("true") {
                return None;
            }
            let pos = IVec3::from_array(side.pos);
            let (target, f) = funnel_target(&s, pos)?;
            let filter = if is_brass(block) { be.and_then(|b| b.data(&*host)).and_then(|d| funnel_filter_stack(&*host, &d)) } else { None };
            Some(Box::new(FunnelInto { target, side: dir_of(f), filter }) as Box<dyn ResourceHandler<ItemResource>>)
        });
    }

    // Переносной интерфейс хранилища.
    let ty = r.block_entity_type("create:portable_storage_interface").blocks(&[PSI]).build();
    if let Err(e) = r.block_entity_part(&ty, Psi) {
        eprintln!("physblock: portable storage interface not registered: {e:?}");
    }
    let psi = r.block_key(PSI);
    r.block_capability(&ITEMS, &psi, |host, side, _state, _be| psi_storage(host, side.level, IVec3::from_array(side.pos)));
}

// ───────────────────────── шлюз на ремне ─────────────────────────

/// `BeltFunnelBlock.isOnValidBelt`: под шлюзом ремень, который везёт предметы, или блок,
/// принимающий шлюзы ремня (`DirectBeltInputBehaviour.allowingBeltFunnels`: депо, метатель).
fn on_valid_belt(below: &str) -> bool {
    match kinetics::block_of(below) {
        "create:belt" => kinetics::parse_belt(below).is_some_and(|b| b.can_transport()),
        b => b == crate::logistics::DEPOT || b == crate::ejector::EJECTOR,
    }
}

/// `BeltFunnelBlock.getShapeForPosition`.
fn shape_for_position(below: &str, facing: IVec3, extracting: bool) -> &'static str {
    let perpendicular = if extracting { "pushing" } else { "pulling" };
    if kinetics::block_of(below) != "create:belt" {
        return perpendicular;
    }
    let Some(b) = kinetics::parse_belt(below) else { return perpendicular };
    let along = b.facing_vec();
    if (along.x != 0) != (facing.x != 0) { perpendicular } else { "retracted" }
}

/// Состояние шлюза на ремне вместо обычного (`FunnelBlock.getEquivalentBeltFunnel`).
fn belt_funnel_state(funnel: &str, below: &str) -> Option<String> {
    let block = kinetics::block_of(funnel);
    let metal = if is_brass(block) { "brass" } else { "andesite" };
    let f = facing_vec(funnel)?;
    let extracting = kinetics::prop(funnel, "extracting") == Some("true");
    let facing = kinetics::prop(funnel, "facing")?;
    let powered = kinetics::prop(funnel, "powered").unwrap_or("false");
    let water = kinetics::prop(funnel, "waterlogged").unwrap_or("false");
    let shape = shape_for_position(below, f, extracting);
    Some(format!("create:{metal}_belt_funnel[facing={facing},powered={powered},shape={shape},waterlogged={water}]"))
}

/// `BeltFunnelBlock.updateShape` / `FunnelBlock.updateShape`: новое состояние шлюза, когда
/// под ним появился или пропал ремень. None — не меняется.
fn updated_funnel_state(state: &str, below: &str) -> Option<String> {
    let block = kinetics::block_of(state);
    let f = facing_vec(state)?;
    if !is_belt_funnel(block) {
        if f.y != 0 || !on_valid_belt(below) {
            return None;
        }
        return belt_funnel_state(state, below);
    }
    let shape = kinetics::prop(state, "shape").unwrap_or("retracted");
    if !on_valid_belt(below) {
        let metal = if is_brass(block) { "brass" } else { "andesite" };
        let facing = kinetics::prop(state, "facing")?;
        let powered = kinetics::prop(state, "powered").unwrap_or("false");
        let water = kinetics::prop(state, "waterlogged").unwrap_or("false");
        let extracting = shape == "pushing";
        return Some(format!("create:{metal}_funnel[extracting={extracting},facing={facing},powered={powered},waterlogged={water}]"));
    }
    let updated = shape_for_position(below, f, shape == "pushing");
    if updated == shape || (updated == "pushing" && shape == "pulling") || (updated == "retracted" && shape == "extended") {
        return None;
    }
    Some(plotsrv::with_prop(state, "shape", updated))
}

/// Шлюз на ремне в состоянии `state`: куда смотрит и форма.
pub(crate) fn belt_funnel_at(state: &str) -> Option<(IVec3, String)> {
    if !is_belt_funnel(kinetics::block_of(state)) {
        return None;
    }
    Some((facing_vec(state)?, kinetics::prop(state, "shape").unwrap_or("retracted").to_owned()))
}

/// `DirectBeltInputBehaviour.tryExportingToBeltFunnel` для плиты под шлюзом `pos`: сколько из
/// `stack` ушло (ушло бы при `simulate`) в хранилище за ним. None — там не вытягивающий шлюз,
/// смотрящий в `facing`.
pub(crate) fn export_to_belt_funnel(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, facing: IVec3, stack: &ItemStack, simulate: bool) -> Option<u32> {
    let s = state_at(&*host, level, pos);
    let (f, shape) = belt_funnel_at(&s)?;
    if shape != "pulling" || f != facing {
        return None;
    }
    if kinetics::prop(&s, "powered") == Some("true") {
        return Some(0);
    }
    let filter = if is_brass(kinetics::block_of(&s)) { host.block_entity(level, pos.to_array()).and_then(|b| b.data(&*host)).and_then(|d| funnel_filter_stack(&*host, &d)) } else { None };
    if !crate::filters::test(&*host, level, filter.as_ref(), stack) {
        return Some(0);
    }
    let (target, f) = funnel_target(&s, pos)?;
    let side = dir_of(f);
    if simulate {
        return Some(accepts(host, level, target, side, stack));
    }
    let rest = insert_at(host, level, target, side, stack.clone());
    if transferred(host, level, pos, stack, rest.as_ref()) {
        flap(host, level, pos, true);
    }
    Some(stack.count() - rest.map_or(0, |r| r.count()))
}

/// Режим шлюза (`FunnelBlockEntity.Mode`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Invalid,
    Paused,
    Collect,
    PushingToBelt,
    TakingFromBelt,
    Extract,
}

/// `FunnelBlockEntity.determineCurrentMode`. `movement` — куда едет ремень под шлюзом.
fn mode_of(state: &str, movement: Option<IVec3>) -> Mode {
    let block = kinetics::block_of(state);
    if !is_funnel(block) {
        return Mode::Invalid;
    }
    if kinetics::prop(state, "powered") == Some("true") {
        return Mode::Paused;
    }
    if is_belt_funnel(block) {
        return match kinetics::prop(state, "shape") {
            Some("pulling") => Mode::TakingFromBelt,
            Some("pushing") => Mode::PushingToBelt,
            _ => match movement {
                Some(m) if Some(m) == facing_vec(state) => Mode::PushingToBelt,
                Some(_) => Mode::TakingFromBelt,
                None => Mode::Invalid,
            },
        };
    }
    if kinetics::prop(state, "extracting") == Some("true") { Mode::Extract } else { Mode::Collect }
}

/// `FunnelBlockEntity.getAmountToExtract` и `getModeToExtract`: сколько и ровно ли столько.
/// У андезитового (без фильтра) — по одному, «до».
fn amount_to_extract(filter: Option<&SmartFilter>) -> (u32, bool) {
    filter.map_or((1, false), |f| (f.count.max(1) as u32, !f.up_to))
}

/// Шлюз над сегментом ремня.
struct OverBelt {
    seg: i32,
    pos: IVec3,
    facing: IVec3,
    shape: String,
    powered: bool,
    /// «Ровно N»: сколько брать за раз.
    exact: Option<u32>,
    /// Пропускает ли фильтр предмет (по uid; `FilterItemStack.test` до хода ремня).
    pass: HashMap<u32, bool>,
    target: IVec3,
    side: Option<Direction>,
    /// Сколько примет хранилище позади (по uid предмета; пробная вставка до хода ремня).
    accepts: HashMap<u32, u32>,
}

/// Шлюзы над ремнём на этот тик: проверка подъезжающих предметов и отложенная передача.
pub(crate) struct BeltFunnels {
    list: Vec<OverBelt>,
    movement: IVec3,
    len: i32,
    /// Забранное шлюзами: (шлюз, хранилище, грань, предмет, сегмент).
    taken: Vec<(IVec3, IVec3, Option<Direction>, ItemStack, i32)>,
}

/// Шлюзы над цепочкой `chain`, куда едет её груз (`movement`).
pub(crate) fn belt_funnels(host: &mut dyn ServerHost, level: LevelRef, chain: &beltinv::Chain, movement: IVec3, items: &[beltinv::Item<ItemStack>]) -> BeltFunnels {
    let mut list = Vec::new();
    for seg in 0..chain.len {
        let pos = beltinv::position_for_offset(chain, seg) + IVec3::Y;
        let s = state_at(&*host, level, pos);
        let block = kinetics::block_of(&s).to_owned();
        if !is_belt_funnel(&block) {
            continue;
        }
        let Some(facing) = facing_vec(&s) else { continue };
        let shape = kinetics::prop(&s, "shape").unwrap_or("retracted").to_owned();
        // `funnelFacing == movementFacing` и `PUSHING` — мимо.
        if facing == movement || shape == "pushing" {
            continue;
        }
        let smart = if is_brass(&block) { host.block_entity(level, pos.to_array()).and_then(|b| b.data(&*host)).map(|d| funnel_smart(&*host, &d)) } else { None };
        let (amount, exact) = amount_to_extract(smart.as_ref());
        let exact = exact.then_some(amount);
        let filter = smart.and_then(|f| f.filter);
        let Some((target, f)) = funnel_target(&s, pos) else { continue };
        let side = dir_of(f);
        let mut accepts = HashMap::new();
        let mut pass = HashMap::new();
        for it in items {
            accepts.insert(it.uid, accepts_stack(host, level, target, side, &it.data));
            pass.insert(it.uid, crate::filters::test(&*host, level, filter.as_ref(), &it.data));
        }
        list.push(OverBelt { seg, pos, facing, shape, powered: kinetics::prop(&s, "powered") == Some("true"), exact, pass, target, side, accepts });
    }
    BeltFunnels { list, movement, len: chain.len, taken: Vec::new() }
}

/// Сколько шлюз снимет с предмета на ремне: «ровно N» — N или ничего.
fn belt_take(count: u32, room: u32, exact: Option<u32>) -> u32 {
    match exact {
        Some(n) if n > count || n > room => 0,
        Some(n) => n,
        None => count.min(room),
    }
}

fn accepts_stack(host: &mut dyn ServerHost, level: LevelRef, target: IVec3, side: Option<Direction>, stack: &ItemStack) -> u32 {
    accepts(host, level, target, side, stack)
}

impl BeltFunnels {
    /// `BeltFunnelInteractionHandler.checkForFunnels` (сервер).
    pub(crate) fn check(&mut self, _host: &dyn Host, it: &mut beltinv::Item<ItemStack>, next: f32, positive: bool) -> beltinv::FunnelHit {
        use beltinv::FunnelHit;
        if self.list.is_empty() {
            return FunnelHit::Pass;
        }
        let step = if positive { 1 } else { -1 };
        let mut segment = (it.pos.floor() as i32).clamp(0, self.len - 1);
        while if positive { segment as f32 <= next } else { segment as f32 + 1.0 >= next } {
            let seg = segment;
            segment += step;
            let Some(f) = self.list.iter().find(|f| f.seg == seg) else { continue };
            let blocking = f.facing == -self.movement;
            let mut entry = seg as f32 + 0.5;
            if f.shape == "extended" {
                entry += 0.499 * if positive { -1.0 } else { 1.0 };
            }
            let crossed = (positive && next > entry) || (!positive && next < entry);
            if !crossed {
                return FunnelHit::Pass;
            }
            if blocking {
                it.pos = entry;
            }
            if f.powered || !f.pass.get(&it.uid).copied().unwrap_or(true) {
                if blocking {
                    return FunnelHit::Stop;
                }
                continue;
            }
            // Сколько примет хранилище (вставка «до»: весь предмет или часть).
            let already: u32 = self.taken.iter().filter(|t| t.0 == f.pos).map(|t| t.3.count()).sum();
            let room = f.accepts.get(&it.uid).copied().unwrap_or(0).saturating_sub(already);
            let n = belt_take(it.data.count(), room, f.exact);
            if n == 0 {
                if blocking {
                    return FunnelHit::Stop;
                }
                continue;
            }
            let mut part = it.data.clone();
            let _ = part.set_count(n);
            self.taken.push((f.pos, f.target, f.side, part, seg));
            match it.data.clone().shrink(n) {
                Some(rest) => it.data = rest,
                None => return FunnelHit::Gone,
            }
            if blocking {
                return FunnelHit::Stop;
            }
        }
        FunnelHit::Pass
    }

    /// Положить забранное в хранилища и хлопнуть заслонками (`funnelBE.flap(true)`).
    /// Что не влезло (хранилище изменилось за тик) — назад на ремень или на землю.
    pub(crate) fn finish(self, host: &mut dyn ServerHost, dim: &str, level: LevelRef, chain: &beltinv::Chain) {
        let mut flapped = Vec::new();
        for (pos, target, side, stack, seg) in self.taken {
            let result = insert_at(host, level, target, side, stack.clone());
            let moved = transferred(host, level, pos, &stack, result.as_ref());
            if let Some(rest) = result {
                let cell = beltinv::position_for_offset(chain, seg);
                if !beltinv::offer(&*host, dim, level, cell, IVec3::Y, &rest) {
                    let at = pos.as_dvec3() + 0.5;
                    let _ = level.spawn_item(host, at.x, at.y, at.z, rest, 10);
                }
            }
            if moved && !flapped.contains(&pos) {
                flapped.push(pos);
                flap(host, level, pos, true);
            }
        }
    }
}

/// `FunnelBlockEntity.flap`: заслонки качнулись (внутрь — `inward`), клиентам.
fn flap(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, inward: bool) {
    let Some(be) = host.block_entity(level, pos.to_array()) else { return };
    let mut c = match be.data(&*host).and_then(|d| d.get(&FUNNEL_KEY.into()).cloned()) {
        Some(Tag::Compound(c)) => c,
        _ => Compound::new(),
    };
    c.insert("Flap".into(), Tag::Int(crate::chute::int(&c, "Flap").wrapping_add(1)));
    c.insert("FlapIn".into(), Tag::Byte(inward as i8));
    let mut data = Compound::new();
    data.insert(FUNNEL_KEY.into(), Tag::Compound(c));
    let _ = be.merge_data(host, data);
    host.block_entity_sync(pos.to_array());
}

// ───────────────────────── отрисовка шлюза ─────────────────────────

/// `AngleHelper.horizontalAngle`: юг 0, восток 90, север 180, запад 270.
pub(crate) fn horizontal_angle(d: IVec3) -> f32 {
    match (d.x, d.z) {
        (1, 0) => 90.0,
        (0, -1) => 180.0,
        (-1, 0) => 270.0,
        _ => 0.0,
    }
}

/// `VecHelper.rotateCentered(v, deg, Y)`.
pub(crate) fn rotate_centered_y(v: [f32; 3], deg: f32) -> [f32; 3] {
    let (sin, cos) = deg.to_radians().sin_cos();
    let (x, z) = (v[0] - 0.5, v[2] - 0.5);
    [x * cos + z * sin + 0.5, v[1], z * cos - x * sin + 0.5]
}

pub(crate) fn voxel(x: f32, y: f32, z: f32) -> [f32; 3] {
    [x / 16.0, y / 16.0, z / 16.0]
}

/// Стороны, на которых виден фильтр (`FunnelFilterSlotPositioning.isSideActive`).
fn filter_sides(state: &str, f: IVec3) -> Vec<IVec3> {
    if f.y != 0 {
        return vec![IVec3::NEG_Z, IVec3::Z, IVec3::NEG_X, IVec3::X];
    }
    if is_belt_funnel(kinetics::block_of(state)) && kinetics::prop(state, "shape") == Some("extended") {
        return vec![IVec3::Y];
    }
    vec![f]
}

/// Точка окошка фильтра со стороны `side` и повороты (`getLocalOffset` и `rotate`).
fn filter_slot(state: &str, f: IVec3, side: IVec3) -> Option<([f32; 3], Vec<([f32; 3], f32)>)> {
    const Y: [f32; 3] = [0.0, 1.0, 0.0];
    const X: [f32; 3] = [1.0, 0.0, 0.0];
    let side_angle = horizontal_angle(side);
    let state_angle = horizontal_angle(f);
    // `Sided.rotate`.
    let sided = |extra: Option<f32>| {
        let mut r = vec![(Y, side_angle + 180.0)];
        let x = if side.y == 1 { 90.0 } else if side.y == -1 { 270.0 } else { 0.0 };
        if x != 0.0 {
            r.push((X, x));
        }
        if let Some(e) = extra {
            r.push((X, e));
        }
        r
    };
    if is_belt_funnel(kinetics::block_of(state)) {
        return Some(match kinetics::prop(state, "shape").unwrap_or("retracted") {
            "extended" => (rotate_centered_y(voxel(8.0, 15.5, 13.0), state_angle), vec![(Y, state_angle), (X, 90.0)]),
            "pulling" | "pushing" => (rotate_centered_y(voxel(8.0, 12.0, 8.675), side_angle), sided(Some(-22.5))),
            _ => (rotate_centered_y(voxel(8.0, 13.0, 7.5), side_angle), sided(None)),
        });
    }
    if f.y != 0 {
        let south = voxel(8.0, if f.y < 0 { 14.0 } else { 2.0 }, 15.5);
        return Some((rotate_centered_y(south, side_angle), sided(None)));
    }
    Some((rotate_centered_y(voxel(8.0, 12.2, 8.55), side_angle), sided(Some(-22.5))))
}

/// `ValueBoxRenderer.customZOffset`: валы, заборы, кнопки и стержень края — чуть глубже.
pub(crate) fn custom_z_offset(id: &str) -> f32 {
    let nudge = matches!(id, "create:shaft" | "create:cogwheel" | "create:large_cogwheel" | "minecraft:end_rod") || id.ends_with("_fence") || id.ends_with("_button");
    if nudge { -0.1 } else { 0.0 }
}

pub const FUNNEL_FLAP: &str = "create:block/funnel/flap";
pub const BELT_FUNNEL_FLAP: &str = "create:block/belt_funnel/flap";

/// Заслонки шлюзов на клиенте: (измерение не нужно — клетка) → (счётчик, начало, значение).
static FLAPS: Mutex<Option<HashMap<IVec3, (i32, f64, f32)>>> = Mutex::new(None);

pub(crate) fn client_clear() {
    *FLAPS.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// `FunnelBlockEntity.flap`: `LerpedFloat` с 0.25, при хлопке ±1, гонится к 0 (EXP, 0.05).
fn flap_value(host: &dyn ClientHost, pos: IVec3, counter: Option<(i32, bool)>, now: f64) -> f32 {
    if crate::ponder::show::frame().is_some() {
        return crate::ponder::show::flap(counter, now);
    }
    let mut g = FLAPS.lock().unwrap_or_else(|e| e.into_inner());
    let m = g.get_or_insert_with(HashMap::new);
    let (n, inward) = counter.unwrap_or((0, false));
    let entry = m.entry(pos).or_insert((n, now, 0.25));
    if entry.0 != n {
        *entry = (n, now, if inward { -1.0 } else { 1.0 });
        // `AllSoundEvents.FUNNEL_FLAP.playAt(level, pos, 1, 1, true)`.
        let at = pos.as_dvec3() + 0.5;
        crate::sounds::play_local(host, "create:funnel_flap", at.to_array(), mod_api::SoundSource::Blocks, 1.0, 1.0);
    }
    let t = (now - entry.1).max(0.0);
    let v = entry.2 * 0.95f32.powf(t as f32);
    if m.len() > 8192 {
        m.clear();
    }
    v
}

/// `FlapStuffs.renderFlaps`.
fn draw_flaps(draw: &mut dyn mod_api::BlockEntityDrawContext, state: &str, f: IVec3, flapness: f32) {
    let belt = is_belt_funnel(kinetics::block_of(state));
    let Some(model) = crate::create::model_ref(if belt { BELT_FUNNEL_FLAP } else { FUNNEL_FLAP }) else { return };
    // `getFlapOffset`.
    let offset = if !belt {
        -1.0 / 16.0
    } else {
        match kinetics::prop(state, "shape") {
            Some("extended") => 8.0 / 16.0,
            Some("pulling") | Some("pushing") => -2.0 / 16.0,
            _ => 0.0,
        }
    };
    let z_offset = -offset;
    const PIVOT: [f32; 3] = [0.0, 10.0 / 16.0, 9.5 / 16.0];
    const X_OFFSET: f32 = 0.075 / 16.0;
    const STEP: f32 = -3.05 / 16.0;
    draw.push();
    draw.rotate_about([0.0, 1.0, 0.0], horizontal_angle(-f), [0.5, 0.5, 0.5]);
    draw.translate([X_OFFSET, 0.0, z_offset]);
    for segment in 0..4 {
        draw.push();
        draw.rotate_about([1.0, 0.0, 0.0], flap_angle(flapness, segment), PIVOT);
        let _ = crate::create::terrain(draw, model, mod_api::TerrainModelOptions::default());
        draw.pop();
        draw.translate([STEP, 0.0, 0.0]);
    }
    draw.pop();
}

/// `FlapStuffs.flapAngle`.
pub(crate) fn flap_angle(flapness: f32, segment: i32) -> f32 {
    let intensity = if segment == 3 { 1.5 } else { (segment + 1) as f32 };
    let abs = flapness.abs();
    let mut a = ((1.0 - abs) * std::f32::consts::PI * intensity).sin() * 30.0 * flapness;
    if flapness < 0.0 {
        a *= 0.5;
    }
    a
}

#[cfg(test)]
mod funnel_tests {
    use super::*;

    #[test]
    fn belt_funnel_shapes() {
        let belt_x = "create:belt[casing=false,facing=east,part=middle,slope=horizontal,waterlogged=false]";
        assert_eq!(shape_for_position(belt_x, IVec3::X, true), "retracted");
        assert_eq!(shape_for_position(belt_x, IVec3::Z, true), "pushing");
        assert_eq!(shape_for_position(belt_x, IVec3::NEG_Z, false), "pulling");
        assert_eq!(shape_for_position("create:depot", IVec3::X, false), "pulling");
        let f = "create:brass_funnel[extracting=false,facing=north,powered=false,waterlogged=false]";
        assert_eq!(updated_funnel_state(f, belt_x).as_deref(), Some("create:brass_belt_funnel[facing=north,powered=false,shape=pulling,waterlogged=false]"));
        let bf = "create:andesite_belt_funnel[facing=north,powered=false,shape=pushing,waterlogged=false]";
        assert_eq!(updated_funnel_state(bf, "minecraft:air").as_deref(), Some("create:andesite_funnel[extracting=true,facing=north,powered=false,waterlogged=false]"));
        assert_eq!(updated_funnel_state(bf, belt_x), None);
    }

    #[test]
    fn exact_amount_waits_for_the_whole_count() {
        assert_eq!(belt_take(10, 64, Some(16)), 0);
        assert_eq!(belt_take(20, 64, Some(16)), 16);
        assert_eq!(belt_take(20, 8, Some(16)), 0);
        assert_eq!(belt_take(20, 8, None), 8);
        let f = |count, up_to| SmartFilter { filter: None, count, up_to, max: 99 };
        assert_eq!(amount_to_extract(None), (1, false));
        assert_eq!(amount_to_extract(Some(&f(99, true))), (99, false));
        assert_eq!(amount_to_extract(Some(&f(5, false))), (5, true));
        assert!(funnel_counts("create:brass_funnel[extracting=true,facing=up]", false));
        assert!(!funnel_counts("create:brass_belt_funnel[facing=up,shape=pulling]", false));
        assert!(funnel_counts("create:brass_belt_funnel[facing=up,shape=pulling]", true));
    }

    #[test]
    fn filter_slot_on_facing() {
        let s = "create:brass_funnel[extracting=false,facing=east,powered=false,waterlogged=false]";
        let (at, _) = filter_slot(s, IVec3::X, IVec3::X).unwrap();
        assert!((at[0] - 8.55 / 16.0).abs() < 1e-4 && (at[2] - 0.5).abs() < 1e-4);
    }
}

#[cfg(test)]
#[test]
fn consume_the_committed_interface_transfer_only_once() {
    let mut nbt = Compound::new();
    assert!(!take_committed_psi_transfer(&mut nbt));
    nbt.insert(PSI_TRANSFER.into(), Tag::Byte(1));
    assert!(take_committed_psi_transfer(&mut nbt));
    assert!(!take_committed_psi_transfer(&mut nbt));
}

#[cfg(test)]
mod cart_dock_tests {
    use super::*;
    #[test]
    fn train_storage_probe_projects_the_original_active_area() {
        let base=DVec3::splat(0.5);
        let (point,d)=train_psi_probe(base,DVec3::Z).unwrap();
        assert_eq!(point.floor().as_ivec3(),IVec3::Z*2);
        assert_eq!(d,IVec3::Z);
        assert!(train_psi_probe(base,(DVec3::X+DVec3::Z).normalize()).is_none());
    }
    #[test]
    fn train_item_port_opens_after_four_ticks() {
        let dim="physblock:test_train_psi_open".to_owned();
        let at=IVec3::ZERO;
        let key=(dim.clone(),at);
        let handle=PsiStorage { dim:dim.clone(), at, body:2, incarnation:546 };
        with_psi(|s| {
            s.tick.insert(dim.clone(),13);
            s.links.insert(key.clone(), Link{body:2,incarnation:546,train:true,born:10,last_seen:13,last:10,reach:0.5});
        });
        assert!(!handle.alive());
        with_psi(|s| {s.tick.insert(dim.clone(),14);});
        assert!(handle.alive());
        with_psi(|s| {s.links.remove(&key);s.tick.remove(&dim);});
    }
    #[test]
    fn a_capability_from_an_old_docking_cannot_reach_reconnected_cargo() {
        let dim="physblock:test_cart_cargo_session".to_owned();
        let at=IVec3::ZERO;
        let key=(dim.clone(),at);
        let handle=PsiStorage { dim, at, body:2, incarnation:45 };
        with_psi(|s| {s.links.insert(key.clone(), Link{body:2,incarnation:45,train:false,born:55,last_seen:55,last:55,reach:0.5});});
        assert!(handle.alive());
        with_psi(|s| {s.links.remove(&key);});
        assert!(!handle.alive());
        with_psi(|s| {s.links.insert(key.clone(), Link{body:2,incarnation:46,train:false,born:55,last_seen:55,last:55,reach:0.5});});
        assert!(!handle.alive());
        with_psi(|s| {s.links.remove(&key);});
    }
}

#[cfg(test)]
mod mounted_actor_stock_tests {
    use super::*;
    use mod_api::testing::FakeHost;

    // Pinned FakeHost does not supply native minecarts. Its vanilla block
    // container exposes the same journaled ResourceHandler contract consumed by
    // these production helpers. The native cart/attachment lookup is a separate
    // in-game fixture, not what is claimed by these tests.
    #[test]
    fn cart_stock_preview_real_take_named_filter_and_outer_rollback() {
        mod_api::__private::part_tests::game_thread();
        let _phase = mod_api::__private::PhaseOwner::scope(mod_api::__private::ModPhase::World);
        let mut h = FakeHost::new();
        let pos = [11, 62, 17];
        let level = h.level.level();
        h.registries.resolve_items([Identifier::parse("minecraft:paper").unwrap()]).unwrap();
        let plain = sawing::stack_of(&h, "minecraft:paper", 3).unwrap();
        let mut marked = plain.clone();
        package::set_component(&mut marked, "minecraft:custom_data", Some(Tag::String("rail cargo".into())));
        let stock = &mut h.level.block_entity(pos).with_items(3).items.as_mut().unwrap().slots;
        stock[0] = Some(plain.clone());
        stock[2] = Some(marked.clone());
        let items = level.capability(&mut h, &ITEMS, pos, None).unwrap();
        let accept = |_: &dyn ServerHost, s: &ItemStack| ItemResource::of(&marked).matches(s);
        let mut expected = marked.clone();
        expected.set_count(1).unwrap();
        assert_eq!(take_one_stock(&mut h, &*items, true, &accept), Some(expected.clone()));
        assert_eq!((items.amount(&mut h, 0), items.amount(&mut h, 2)), (3, 3));
        let r = (&mut h as &mut dyn ServerHost).transaction(|h, _| {
            assert_eq!(take_one_stock(h, &*items, false, &accept), Some(expected.clone()));
            assert_eq!(items.amount(h, 2), 2);
            Err::<(), ()>(())
        });
        assert!(r.is_err());
        assert_eq!(items.amount(&mut h, 2), 3);
        assert_eq!(take_one_stock(&mut h, &*items, false, &accept), Some(expected));
        assert_eq!(items.amount(&mut h, 2), 2);
        assert_eq!(items.amount(&mut h, 0), 3);
        assert_eq!(take_one_stock(&mut h, &*items, false, &|_, _| false), None);
    }

    #[test]
    fn cart_actor_drops_keep_components_and_only_spill_exact_remainder() {
        mod_api::__private::part_tests::game_thread();
        let _phase = mod_api::__private::PhaseOwner::scope(mod_api::__private::ModPhase::World);
        let mut h = FakeHost::new();
        let pos = [18, 62, 17];
        let level = h.level.level();
        h.registries.resolve_items([Identifier::parse("minecraft:stone").unwrap()]).unwrap();
        let mut mark = sawing::stack_of(&h, "minecraft:stone", 63).unwrap();
        package::set_component(&mut mark, "minecraft:custom_data", Some(Tag::String("original".into())));
        let mut other = mark.clone();
        package::set_component(&mut other, "minecraft:custom_data", Some(Tag::String("different".into())));
        let s = &mut h.level.block_entity(pos).with_items(2).items.as_mut().unwrap().slots;
        s[0] = Some(other.clone());
        s[1] = Some(mark.clone());
        let items = level.capability(&mut h, &ITEMS, pos, None).unwrap();
        let mut arrival = mark.clone();
        arrival.set_count(9).unwrap();
        let mut rem = arrival.clone();
        rem.set_count(8).unwrap();
        assert_eq!(insert_stock(&mut h, &*items, arrival), Some(rem.clone()));
        assert_eq!(insert_stock(&mut h, &*items, rem.clone()), Some(rem));
        assert_eq!((items.amount(&mut h, 0), items.amount(&mut h, 1)), (63, 64));
        assert_eq!(items.resource(&mut h, 0), Some(ItemResource::of(&other)));
        assert_eq!(items.resource(&mut h, 1), Some(ItemResource::of(&mark)));
    }
}
