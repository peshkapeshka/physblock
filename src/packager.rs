//! Упаковщик Create (`PackagerBlock`, `PackagerBlockEntity`, `PackagerItemHandler`,
//! `PackagerRenderer`, `DefaultUnpackingHandler`): по сигналу красного камня забирает предметы
//! из инвентаря за спиной и выдаёт коробку; принятую коробку распаковывает в этот инвентарь.
//! Порт из Create (MIT, см. THIRD_PARTY_NOTICES.md). Модели — из jar-файла Create.
//!
//! Коробка на лотке (`heldBox`) — ячейка 0 блок-сущности, принятая для распаковки — ячейка 1:
//! игра откатывает их в прерванной транзакции, поэтому пробная вставка ничего не распаковывает.
//! Распаковка случается на тике после вставки (в Create — во время вставки).

use super::*;
use crate::package;
use mod_api::{ClientHost, Compound, Direction, HostTransaction, InteractionResult, ItemResource, ItemStack, ResourceHandler, Tag, Transaction, ITEMS};
use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;

pub(crate) const PACKAGER: &str = "create:packager";
/// `RepackagerBlock`: тот же упаковщик, но собирает фрагменты заказов.
pub(crate) const REPACKAGER: &str = "create:repackager";
const KEY: &str = "PbPackager";
/// `PackagerBlockEntity.CYCLE`.
const CYCLE: i32 = 20;
const HATCH_OPEN: &str = "create:block/packager/hatch_open";
const HATCH_CLOSED: &str = "create:block/packager/hatch_closed";
const TRAY: &str = "create:block/packager/tray";
/// `AllPartialModels.PACKAGER_TRAY_DEFRAG`.
const TRAY_DEFRAG: &str = "create:block/repackager/tray";
pub(crate) const MODELS: [&str; 4] = [HATCH_OPEN, HATCH_CLOSED, TRAY, TRAY_DEFRAG];

/// Упаковщик или переупаковщик (`instanceof PackagerBlockEntity` / `PackagerItemHandler`).
pub(crate) fn is_packager(block: &str) -> bool {
    block == PACKAGER || block == REPACKAGER
}
/// Ячейки блок-сущности.
const SLOT_HELD: usize = 0;
const SLOT_INCOMING: usize = 1;
const HELD: u32 = SLOT_HELD as u32;
const INCOMING: u32 = SLOT_INCOMING as u32;

#[derive(Default)]
struct Pk {
    redstone_powered: bool,
    button_cooldown: i32,
    sign_address: String,
    previously_unwrapped: Option<ItemStack>,
    queued: VecDeque<(ItemStack, u32)>,
    animation_ticks: i32,
    animation_inward: bool,
    /// Игровое время последней синхронизации анимации (для клиента).
    anim_time: i64,
    /// Прошло тиков с последнего «ленивого» тика (`lazyTickRate` = 10).
    lazy: i32,
    loaded: bool,
    advancement_owner: Option<u128>,
    /// Есть ли коробка на лотке (для компаратора).
    holding: bool,
    sync: bool,
    save: bool,
}

static STATE: Mutex<Option<HashMap<(String, IVec3), Pk>>> = Mutex::new(None);

fn with<R>(dim: &str, pos: IVec3, f: impl FnOnce(&mut Pk) -> R) -> R {
    let mut g = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let m = g.get_or_insert_with(HashMap::new);
    f(m.entry((dim.to_owned(), pos)).or_insert_with(|| Pk { animation_inward: true, ..Default::default() }))
}

fn peek<R>(dim: &str, pos: IVec3, f: impl FnOnce(&Pk) -> R) -> Option<R> {
    let g = STATE.lock().unwrap_or_else(|e| e.into_inner());
    g.as_ref()?.get(&(dim.to_owned(), pos)).map(f)
}

pub(crate) fn clear_server() {
    *STATE.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

// ───────────────────────── направления ─────────────────────────

pub(crate) const DIRS: [(IVec3, &str); 6] = [
    (IVec3::new(0, -1, 0), "down"),
    (IVec3::new(0, 1, 0), "up"),
    (IVec3::new(0, 0, -1), "north"),
    (IVec3::new(0, 0, 1), "south"),
    (IVec3::new(-1, 0, 0), "west"),
    (IVec3::new(1, 0, 0), "east"),
];

fn dir_named(name: &str) -> IVec3 {
    DIRS.iter().find(|d| d.1 == name).map_or(IVec3::Y, |d| d.0)
}

fn dir_name(v: IVec3) -> &'static str {
    DIRS.iter().find(|d| d.0 == v).map_or("up", |d| d.1)
}

pub(crate) fn direction(v: IVec3) -> Direction {
    match (v.x, v.y, v.z) {
        (0, -1, 0) => Direction::Down,
        (0, 1, 0) => Direction::Up,
        (0, 0, -1) => Direction::North,
        (0, 0, 1) => Direction::South,
        (-1, 0, 0) => Direction::West,
        _ => Direction::East,
    }
}

pub(crate) fn face_vec(f: mod_api::BlockFace) -> IVec3 {
    match f {
        mod_api::BlockFace::Down => IVec3::NEG_Y,
        mod_api::BlockFace::Up => IVec3::Y,
        mod_api::BlockFace::North => IVec3::NEG_Z,
        mod_api::BlockFace::South => IVec3::Z,
        mod_api::BlockFace::West => IVec3::NEG_X,
        _ => IVec3::X,
    }
}

/// `Direction.orderedByNearest(entity)`.
pub(crate) fn ordered_by_nearest(yaw: f32, pitch: f32) -> [IVec3; 6] {
    let f = pitch.to_radians();
    let f1 = (-yaw).to_radians();
    let (f2, f3, f4, f5) = (f.sin(), f.cos(), f1.sin(), f1.cos());
    let (flag, flag1, flag2) = (f4 > 0.0, f2 < 0.0, f5 > 0.0);
    let f6 = if flag { f4 } else { -f4 };
    let f7 = if flag1 { -f2 } else { f2 };
    let f8 = if flag2 { f5 } else { -f5 };
    let (f9, f10) = (f6 * f3, f8 * f3);
    let d = if flag { IVec3::X } else { IVec3::NEG_X };
    let d1 = if flag1 { IVec3::Y } else { IVec3::NEG_Y };
    let d2 = if flag2 { IVec3::Z } else { IVec3::NEG_Z };
    let arr = |a: IVec3, b: IVec3, c: IVec3| [a, b, c, -c, -b, -a];
    if f6 > f8 {
        if f7 > f9 {
            arr(d1, d, d2)
        } else if f10 > f7 {
            arr(d, d2, d1)
        } else {
            arr(d, d1, d2)
        }
    } else if f7 > f10 {
        arr(d1, d2, d)
    } else if f9 > f7 {
        arr(d2, d, d1)
    } else {
        arr(d2, d1, d)
    }
}

/// `BlockPlaceContext.getNearestLookingDirections`.
pub(crate) fn nearest_looking(yaw: f32, pitch: f32, clicked_face: IVec3, replace_clicked: bool) -> Vec<IVec3> {
    let mut a = ordered_by_nearest(yaw, pitch).to_vec();
    if replace_clicked {
        return a;
    }
    let opp = -clicked_face;
    if let Some(i) = a.iter().position(|d| *d == opp)
        && i > 0
    {
        let v = a.remove(i);
        a.insert(0, v);
    }
    a
}

// ───────────────────────── мир ─────────────────────────

fn state_at(host: &dyn Host, level: LevelRef, pos: IVec3) -> String {
    level.block_state(host, pos.to_array()).and_then(|s| host.block_state_string(s)).unwrap_or_default()
}

/// `FACING` упаковщика.
fn facing_of(s: &str) -> IVec3 {
    dir_named(kinetics::prop(s, "facing").unwrap_or("up"))
}

/// Инвентарь за спиной (`InvManipulationBehaviour`, `oppositeOfBlockFacing`): клетка и грань.
fn target(pos: IVec3, facing: IVec3) -> (IVec3, Option<Direction>) {
    (pos - facing, Some(direction(facing)))
}

fn is_portable_interface(s: &str) -> bool {
    kinetics::block_of(s) == "create:portable_storage_interface"
}

/// Переносной интерфейс стоит в `t` (там состояние `s`) или виден сквозь блок аддона (`api::storage::window`).
fn behind_portable(host: &dyn Host, level: LevelRef, t: IVec3, s: &str) -> bool {
    is_portable_interface(s) || crate::api::storage::seen_through(s).into_iter().any(|d| is_portable_interface(&state_at(host, level, t + d)))
}

/// Есть ли у цели инвентарь (не упаковщик и не переносной интерфейс — `supportsBlockEntity`).
fn has_target(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, facing: IVec3) -> bool {
    let (t, side) = target(pos, facing);
    let s = state_at(&*host, level, t);
    if behind_portable(&*host, level, t, &s) || is_packager(kinetics::block_of(&s)) {
        return false;
    }
    level.capability(host, &ITEMS, t.to_array(), side).is_some()
}

/// `DefaultUnpackingHandler.unpack`: всё ли содержимое войдёт (`simulate`), или положить его.
fn unpack(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, facing: IVec3, items: &[ItemStack], simulate: bool) -> bool {
    let (t, side) = target(pos, facing);
    let s = state_at(&*host, level, t);
    if behind_portable(&*host, level, t, &s) || is_packager(kinetics::block_of(&s)) {
        return false;
    }
    // `AllUnpackingHandlers`: творческий ящик всё поглощает.
    if kinetics::block_of(&s) == "create:creative_crate" {
        return true;
    }
    let Some(cap) = level.capability(host, &ITEMS, t.to_array(), side) else { return false };
    let mut all = true;
    let res = host.transaction(|h, tx| {
        for st in items {
            let r = ItemResource::of(st);
            let went = cap.insert_any(h, tx, &r, st.count());
            if went < st.count() {
                all = false;
            }
        }
        if simulate || !all { Err::<(), ()>(()) } else { Ok(()) }
    });
    if simulate {
        return all;
    }
    if !all {
        // Как в Create: без пробы, что не влезло, — пропадает. Сюда попадаем только после
        // удачной пробы; на всякий случай кладём по одному.
        for st in items {
            let _ = crate::transport::insert_at(host, level, t, side, st.clone());
        }
        return true;
    }
    res.is_ok()
}

/// `PackagerBlockEntity.unwrapBox`.
fn unwrap_box(host: &mut dyn ServerHost, dim: &str, level: LevelRef, pos: IVec3, facing: IVec3, b: &ItemStack, simulate: bool) -> bool {
    if peek(dim, pos, |p| p.animation_ticks > 0).unwrap_or(false) {
        return false;
    }
    if kinetics::block_of(&state_at(&*host, level, pos)) == REPACKAGER {
        return repack_unwrap(host, dim, level, pos, facing, b, simulate);
    }
    let items: Vec<ItemStack> = package::contents(&*host, b).into_iter().flatten().collect();
    if items.is_empty() {
        return true;
    }
    let ok = unpack(host, level, pos, facing, &items, simulate);
    if ok && !simulate {
        take_in(&*host, dim, level, pos, b);
    }
    ok
}

/// Коробка уходит внутрь: анимация втягивания лотка.
fn take_in(host: &dyn ServerHost, dim: &str, level: LevelRef, pos: IVec3, b: &ItemStack) {
    let now = level.game_time(host).unwrap_or(0);
    with(dim, pos, |p| {
        p.previously_unwrapped = Some(b.clone());
        p.animation_inward = true;
        p.animation_ticks = CYCLE;
        p.anim_time = now;
        p.sync = true;
        p.save = true;
    });
}

/// `RepackagerBlockEntity.unwrapBox`: коробка целиком — в инвентарь за спиной.
fn repack_unwrap(host: &mut dyn ServerHost, dim: &str, level: LevelRef, pos: IVec3, facing: IVec3, b: &ItemStack, simulate: bool) -> bool {
    let (t, side) = target(pos, facing);
    let s = state_at(&*host, level, t);
    if behind_portable(&*host, level, t, &s) || is_packager(kinetics::block_of(&s)) {
        return false;
    }
    let Some(cap) = level.capability(host, &ITEMS, t.to_array(), side) else { return false };
    // `BottomlessItemHandler`: творческий ящик принимает всегда.
    let creative = kinetics::block_of(&s) == "create:creative_crate";
    let mut one = b.clone();
    let _ = one.set_count(1);
    let r = ItemResource::of(&one);
    let mut any = false;
    let _ = host.transaction(|h, tx| {
        any = cap.insert_any(h, tx, &r, 1) >= 1;
        if simulate || !any { Err::<(), ()>(()) } else { Ok(()) }
    });
    if !creative && !any {
        return false;
    }
    if simulate {
        return true;
    }
    take_in(&*host, dim, level, pos, b);
    true
}

/// `RepackagerBlockEntity.attemptToSend`: целые коробки — на лоток как есть, фрагменты собранного
/// заказа — переупаковать и выпустить по очереди.
fn repack_send(host: &mut dyn ServerHost, dim: &str, level: LevelRef, pos: IVec3, facing: IVec3, items: &mut [Option<ItemStack>]) -> bool {
    let busy = peek(dim, pos, |p| p.animation_ticks != 0 || p.button_cooldown > 0 || !p.queued.is_empty()).unwrap_or(false);
    if items[SLOT_HELD].is_some() || busy {
        return false;
    }
    let (t, side) = target(pos, facing);
    let s = state_at(&*host, level, t);
    if behind_portable(&*host, level, t, &s) || is_packager(kinetics::block_of(&s)) {
        return false;
    }
    let Some(cap) = level.capability(host, &ITEMS, t.to_array(), side) else { return false };

    // `attemptToRepackage`.
    let one_of = |host: &mut dyn ServerHost, slot: usize| -> Option<(ItemResource, ItemStack)> {
        let res = cap.resource(host, slot)?;
        if cap.amount(host, slot) == 0 {
            return None;
        }
        let mut one = res.as_stack().clone();
        let _ = one.set_count(1);
        package::is_package(&*host, &one).then_some((res, one))
    };
    let mut helper = crate::repackager::Helper::default();
    helper.clear();
    let mut completed = -1;
    for slot in 0..cap.size(host) {
        let Some((res, one)) = one_of(host, slot) else { continue };
        if !crate::repackager::is_fragmented(&one) {
            let got = host.transaction(|h, tx| Ok::<u32, ()>(cap.extract(h, tx, slot, &res, 1))).unwrap_or(0);
            if got == 0 {
                continue;
            }
            let now = level.game_time(&*host).unwrap_or(0);
            items[SLOT_HELD] = Some(one);
            with(dim, pos, |p| {
                p.animation_inward = false;
                p.animation_ticks = CYCLE;
                p.anim_time = now;
                p.sync = true;
                p.save = true;
            });
            // Адрес с таблички — только коробке, ушедшей на лоток.
            update_sign_address(&*host, dim, level, pos);
            let sign = peek(dim, pos, |p| p.sign_address.clone()).unwrap_or_default();
            if !sign.trim().is_empty()
                && let Some(h) = items[SLOT_HELD].as_mut()
            {
                package::set_address(h, &sign);
            }
            return true;
        }
        completed = helper.add_fragment(&one);
        if completed != -1 {
            break;
        }
    }
    if completed == -1 {
        return false;
    }
    let boxes = helper.repack(&*host, completed);
    for slot in 0..cap.size(host) {
        let Some((res, one)) = one_of(host, slot) else { continue };
        if crate::repackager::order_id(&one) != completed {
            continue;
        }
        let _ = host.transaction(|h, tx| Ok::<u32, ()>(cap.extract(h, tx, slot, &res, 1)));
    }
    if boxes.is_empty() {
        return true;
    }
    with(dim, pos, |p| {
        p.queued.extend(boxes);
        p.save = true;
        p.sync = true;
    });
    true
}

/// `PackagerBlockEntity.getSign`.
fn sign_text(host: &dyn ServerHost, level: LevelRef, at: IVec3) -> Option<String> {
    let s = state_at(host, level, at);
    if !kinetics::block_of(&s).ends_with("_sign") {
        return None;
    }
    let data = host.block_entity(level, at.to_array()).and_then(|b| b.data(host))?;
    for side in ["front_text", "back_text"] {
        let Some(Tag::Compound(t)) = get(&data, side) else { continue };
        let Some(Tag::List(msgs)) = get(t, "messages") else { continue };
        let mut address = String::new();
        for m in msgs.iter() {
            let line = crate::filters::plain_text(m);
            if !line.trim().is_empty() {
                address += line.trim();
                address += " ";
            }
        }
        if !address.trim().is_empty() {
            return Some(address.trim().to_owned());
        }
    }
    None
}

/// `PackagerBlockEntity.updateSignAddress`.
fn update_sign_address(host: &dyn ServerHost, dim: &str, level: LevelRef, pos: IVec3) {
    let mut found = String::new();
    for (d, _) in DIRS {
        if let Some(a) = sign_text(host, level, pos + d)
            && !a.trim().is_empty()
        {
            found = a;
        }
    }
    with(dim, pos, |p| p.sign_address = found);
}

/// `PackagerBlockEntity.attemptToSend(null)` (без заказов — только по сигналу).
fn attempt_to_send(host: &mut dyn ServerHost, dim: &str, level: LevelRef, pos: IVec3, facing: IVec3, items: &mut [Option<ItemStack>]) -> bool {
    if kinetics::block_of(&state_at(&*host, level, pos)) == REPACKAGER {
        return repack_send(host, dim, level, pos, facing, items);
    }
    attempt_to_send_requests(host, dim, level, pos, facing, items, None)
}

/// Не помещается в коробку (`Item.canFitInsideContainerItems` false): коробки, шалкеры.
fn bulky(host: &dyn ServerHost, s: &ItemStack) -> bool {
    package::is_package(host, s) || crate::filters::id_of(host, s).ends_with("shulker_box")
}

/// `PackagerBlockEntity.attemptToSend(queuedRequests)`: без запросов — всё подряд по сигналу,
/// с запросами — нужное по порядку, с данными заказа для переупаковщика.
fn attempt_to_send_requests(
    host: &mut dyn ServerHost,
    dim: &str,
    level: LevelRef,
    pos: IVec3,
    facing: IVec3,
    items: &mut [Option<ItemStack>],
    mut queue: Option<&mut VecDeque<crate::stocklink::Request>>,
) -> bool {
    let busy = peek(dim, pos, |p| p.animation_ticks != 0 || p.button_cooldown > 0).unwrap_or(false);
    if queue.is_none() && (items[SLOT_HELD].is_some() || busy) {
        return false;
    }
    let (t, side) = target(pos, facing);
    let s = state_at(&*host, level, t);
    if behind_portable(&*host, level, t, &s) || is_packager(kinetics::block_of(&s)) {
        return false;
    }
    let Some(cap) = level.capability(host, &ITEMS, t.to_array(), side) else { return false };
    let request_queue = queue.is_some();
    let mut any = false;
    let mut extracted: Vec<Option<ItemStack>> = vec![None; package::SLOTS];
    let mut extracted_package: Option<ItemStack> = None;
    let mut has_next = false;
    let mut fixed_address: Option<String> = None;
    let mut fixed_order = 0;
    let mut link_index = 0;
    let mut final_link = false;
    let mut package_index = 0;
    let mut final_package = false;
    let mut context: Option<Tag> = None;
    if let Some(q) = queue.as_deref_mut()
        && let Some(n) = q.front_mut()
    {
        has_next = true;
        fixed_address = Some(n.address.clone());
        fixed_order = n.order_id;
        link_index = n.link_index;
        final_link = n.final_link.get();
        package_index = n.package_counter;
        n.package_counter += 1;
        context = n.context.clone();
    }

    'outer: for _ in 0..package::SLOTS {
        let mut continue_packing = true;
        while continue_packing {
            continue_packing = false;
            for slot in 0..cap.size(host) {
                let Some(res) = cap.resource(host, slot) else { continue };
                let have = cap.amount(host, slot);
                let initial = match queue.as_deref() {
                    Some(q) if request_queue => q.front().map_or(0, |n| n.count.clamp(0, 64) as u32),
                    _ => 64,
                };
                let mut probe = res.as_stack().clone();
                let n = have.min(initial).min(crate::filters::max_stack(&*host, &probe));
                if n == 0 || probe.set_count(n).is_err() {
                    continue;
                }
                if let Some(q) = queue.as_deref()
                    && !q.front().is_some_and(|r| crate::summary::same(&probe, &r.item))
                {
                    continue;
                }
                let big = bulky(&*host, &probe);
                if big && any {
                    continue;
                }
                any = true;
                let left = package::insert_stacked(&*host, &mut extracted, probe.clone()).map_or(0, |r| r.count());
                let transferred = probe.count() - left;
                if transferred > 0 {
                    host.transaction(|h, tx| Ok::<u32, ()>(cap.extract(h, tx, slot, &res, transferred))).unwrap_or(0);
                }
                if package::is_package(&*host, &probe) {
                    extracted_package = Some(probe.clone());
                }
                let Some(q) = queue.as_deref_mut() else {
                    if big {
                        break 'outer;
                    }
                    continue;
                };
                let Some(n) = q.front_mut() else { break 'outer };
                n.count -= transferred as i32;
                if n.count != 0 {
                    if big {
                        break 'outer;
                    }
                    continue;
                }
                final_package = true;
                let prev = q.pop_front().map_or(0, |r| r.package_counter);
                let Some(n) = q.front_mut() else { break 'outer };
                if fixed_address.as_deref() != Some(n.address.as_str()) || fixed_order != n.order_id {
                    break 'outer;
                }
                n.package_counter = prev;
                final_package = false;
                continue_packing = true;
                if n.context.is_some() {
                    context = n.context.clone();
                }
                if big {
                    break 'outer;
                }
                break;
            }
        }
    }

    if !any {
        if has_next && let Some(q) = queue.as_deref_mut() {
            q.pop_front();
        }
        return false;
    }
    let from_items = extracted_package.is_none();
    let mut created = match extracted_package {
        Some(b) => b,
        None => match package::containing_slots(&*host, &extracted) {
            Some(b) => b,
            None => return false,
        },
    };
    package::clear_address(&mut created);
    if let Some(a) = &fixed_address {
        package::set_address(&mut created, a);
    }
    if request_queue {
        crate::repackager::set_order(&mut created, fixed_order, link_index, final_link, package_index, final_package, context);
    }
    let sign = peek(dim, pos, |p| p.sign_address.clone()).unwrap_or_default();
    if !request_queue && !sign.trim().is_empty() {
        package::set_address(&mut created, &sign);
    }
    if from_items
        && let Some(lp) = link_pos(&*host, level, pos)
        && let Some(f) = crate::stocklink::freq_at(dim, lp)
    {
        crate::stocklink::deduct_from_accurate_summary(&*host, f, &extracted);
    }
    let now = level.game_time(&*host).unwrap_or(0);
    let owner = with(dim, pos, |p| {
        p.save = true;
        if items[SLOT_HELD].is_some() || p.animation_ticks != 0 {
            p.queued.push_back((created, 1));
            return None;
        }
        items[SLOT_HELD] = Some(created);
        p.animation_inward = false;
        p.animation_ticks = CYCLE;
        p.anim_time = now;
        p.sync = true;
        p.advancement_owner
    });
    if !crate::plot::in_area(pos.x, pos.z) {
        crate::advancements::event_for_owner(&*host, level, owner, crate::advancements::Builtin::Packager);
    }
    true
}

// ───────────────────────── связь с сетью ─────────────────────────

/// `getLinkPos`: связь, поставленная на грань упаковщика.
fn link_pos(host: &dyn Host, level: LevelRef, pos: IVec3) -> Option<IVec3> {
    for (d, _) in DIRS {
        let s = state_at(host, level, pos + d);
        if kinetics::block_of(&s) != crate::stocklink::LINK {
            continue;
        }
        if crate::stocklink::connected(&s) != d {
            continue;
        }
        return Some(pos + d);
    }
    None
}

/// `recheckIfLinksPresent`: `LINKED` — есть ли связь.
pub(crate) fn recheck_links(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3) {
    let s = state_at(&*host, level, pos);
    if kinetics::block_of(&s) != PACKAGER {
        return;
    }
    let should = link_pos(&*host, level, pos).is_some();
    let is = kinetics::prop(&s, "linked") == Some("true");
    if should == is {
        return;
    }
    if let Some(id) = host.block_state_id(&crate::plotsrv::with_prop(&s, "linked", if should { "true" } else { "false" })) {
        let _ = level.set_block(host, pos.to_array(), id, mod_api::BlockUpdateFlags::CLIENTS | mod_api::BlockUpdateFlags::NEIGHBORS);
    }
}

/// `redstoneModeActive`: упаковщик со связью по сигналу не работает.
fn redstone_mode_active(s: &str) -> bool {
    kinetics::block_of(s) == REPACKAGER || kinetics::prop(s, "linked") != Some("true")
}

/// `flashLink`: эффект на связи упаковщика.
pub(crate) fn flash_link(host: &dyn Host, dim: &str, level: LevelRef, pos: IVec3) {
    if let Some(lp) = link_pos(host, level, pos) {
        crate::stocklink::queue_effect(dim, lp);
    }
}

/// `isTooBusyFor`.
pub(crate) fn is_too_busy_for(dim: &str, pos: IVec3, ty: crate::stocklink::RequestType) -> bool {
    let queue = peek(dim, pos, |p| p.queued.len()).unwrap_or(0);
    queue
        >= match ty {
            crate::stocklink::RequestType::Player => 50,
            crate::stocklink::RequestType::Redstone => 20,
            crate::stocklink::RequestType::Restock => 10,
        }
}

/// Инвентарь (`InventoryIdentifier`): несколько упаковщиков на одном — одна часть сети.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum InvId {
    Single(String, IVec3),
    Pair(String, IVec3, IVec3),
    Bounds(String, IVec3, IVec3),
}

impl InvId {
    pub(crate) fn contains(&self, dim: &str, p: IVec3) -> bool {
        match self {
            InvId::Single(d, a) => d == dim && *a == p,
            InvId::Pair(d, a, b) => d == dim && (*a == p || *b == p),
            InvId::Bounds(d, lo, hi) => d == dim && p.cmpge(*lo).all() && p.cmple(*hi).all(),
        }
    }
}

/// `AllInventoryIdentifiers` для инвентаря за спиной упаковщика `pos`.
pub(crate) fn inventory_id(host: &mut dyn ServerHost, dim: &str, level: LevelRef, pos: IVec3) -> Option<InvId> {
    let s = state_at(&*host, level, pos);
    let (mut t, _) = target(pos, facing_of(&s));
    let mut ts = state_at(&*host, level, t);
    if let Some(&d) = crate::api::storage::seen_through(&ts).first() {
        t += d;
        ts = state_at(&*host, level, t);
    }
    let block = kinetics::block_of(&ts).to_owned();
    // Двойной сундук.
    if kinetics::prop(&ts, "type").is_some() && kinetics::prop(&ts, "facing").is_some() && block.ends_with("chest") {
        let ty = kinetics::prop(&ts, "type").unwrap_or("single");
        if ty != "single" {
            let f = dir_named(kinetics::prop(&ts, "facing").unwrap_or("north"));
            // `ChestBlock.getConnectedDirection`: левая половина — по часовой от взгляда.
            let cw = IVec3::new(-f.z, 0, f.x);
            let to_other = if ty == "left" { cw } else { -cw };
            let other = t + to_other;
            let os = state_at(&*host, level, other);
            if kinetics::block_of(&os) == block && kinetics::prop(&os, "type").is_some_and(|o| o != "single" && o != ty) {
                let (a, b) = if (t.x, t.y, t.z) < (other.x, other.y, other.z) { (t, other) } else { (other, t) };
                return Some(InvId::Pair(dim.to_owned(), a, b));
            }
        }
        return Some(InvId::Single(dim.to_owned(), t));
    }
    if crate::vault::is_vault(&block) {
        let g = crate::vault::group_of(&*host, level, t);
        let lo = g.iter().copied().reduce(|a, b| a.min(b))?;
        let hi = g.iter().copied().reduce(|a, b| a.max(b))?;
        return Some(InvId::Bounds(dim.to_owned(), lo, hi));
    }
    // `SINGLE_BLOCK_INVENTORIES`.
    let single = block.ends_with("shulker_box")
        || matches!(block.as_str(), "minecraft:hopper" | "minecraft:dispenser" | "minecraft:dropper" | "minecraft:chiseled_bookshelf" | "minecraft:jukebox" | "minecraft:barrel");
    single.then(|| InvId::Single(dim.to_owned(), t))
}

/// `isTargetingSameInventory`.
pub(crate) fn targets_inventory(host: &mut dyn ServerHost, dim: &str, level: LevelRef, pos: IVec3, ignored: Option<&InvId>) -> bool {
    let Some(ig) = ignored else { return false };
    let s = state_at(&*host, level, pos);
    let (t, _) = target(pos, facing_of(&s));
    ig.contains(dim, t)
}

/// `getAvailableItems`: что лежит в инвентаре за спиной (творческий ящик — бесконечно).
pub(crate) fn available_items(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3) -> crate::summary::Summary {
    let mut out = crate::summary::Summary::default();
    let s = state_at(&*host, level, pos);
    let (t, side) = target(pos, facing_of(&s));
    let ts = state_at(&*host, level, t);
    if behind_portable(&*host, level, t, &ts) || is_packager(kinetics::block_of(&ts)) {
        return out;
    }
    let Some(cap) = level.capability(host, &ITEMS, t.to_array(), side) else { return out };
    let creative = kinetics::block_of(&ts) == "create:creative_crate";
    for slot in 0..cap.size(host) {
        let Some(res) = cap.resource(host, slot) else { continue };
        let n = cap.amount(host, slot);
        if n == 0 {
            continue;
        }
        let mut st = res.as_stack().clone();
        let _ = st.set_count(n.min(crate::filters::max_stack(&*host, &st)));
        if creative {
            out.add(&*host, &st, crate::summary::INF);
            return out;
        }
        out.add(&*host, &st, n as i32);
    }
    if let Some(dim) = level.dimension().id(&*host) {
        let before = LAST_SUMMARY.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(Default::default).insert((dim.clone(), pos), out.clone());
        if let Some(before) = before {
            submit_new_arrivals(host, &dim, level, pos, before, &out);
        }
    }
    out
}

/// `availableItems` упаковщиков (прошлая сводка) для `submitNewArrivals`.
static LAST_SUMMARY: std::sync::Mutex<Option<std::collections::HashMap<(String, IVec3), crate::summary::Summary>>> = std::sync::Mutex::new(None);

/// `targetInventory.hasInventory()`.
pub(crate) fn has_inventory(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3) -> bool {
    let s = state_at(&*host, level, pos);
    let (t, side) = target(pos, facing_of(&s));
    level.capability(host, &ITEMS, t.to_array(), side).is_some()
}

/// `submitNewArrivals`: прибывшие предметы закрывают обещания пополнителей и сетей рядом.
fn submit_new_arrivals(host: &mut dyn ServerHost, dim: &str, level: LevelRef, pos: IVec3, mut before: crate::summary::Summary, after: &crate::summary::Summary) {
    if after.is_empty() {
        return;
    }
    let mut gauges = Vec::new();
    let mut nets = Vec::new();
    for (d, _) in DIRS {
        let at = pos + d;
        if !level.is_loaded(&*host, at.to_array()) {
            continue;
        }
        let st = state_at(&*host, level, at);
        let block = kinetics::block_of(&st);
        // Очереди пополнителя есть только у пополнителей (данные контроллера в его же тике
        // недоступны, поэтому без `fpbe.restocker`).
        if block == crate::factory::GAUGE && crate::factory::connected(&st) == d {
            gauges.push(at);
        }
        if block == crate::stocklink::LINK
            && crate::stocklink::connected(&st) == d
            && let Some(f) = crate::stocklink::freq_at(dim, at)
            && crate::stocklink::with_promises(f, |q| (!q.is_empty(), false)).unwrap_or(false)
        {
            nets.push(f);
        }
    }
    if gauges.is_empty() && nets.is_empty() {
        return;
    }
    for e in &after.items {
        if let Some(s) = &e.stack {
            before.add(&*host, s, -e.count);
        }
    }
    for e in &before.items {
        let Some(s) = &e.stack else { continue };
        if e.count >= 0 {
            continue;
        }
        for g in &gauges {
            crate::factory::restock_arrived(dim, *g, s, -e.count);
        }
        for f in &nets {
            crate::stocklink::with_promises(*f, |q| ((), q.item_entered(s, -e.count)));
        }
    }
}

/// `performPackageRequests` для одного упаковщика: до 100 попыток, пока есть запросы.
pub(crate) fn send_requests(host: &mut dyn ServerHost, dim: &str, level: LevelRef, pos: IVec3, queue: &mut VecDeque<crate::stocklink::Request>) {
    let s = state_at(&*host, level, pos);
    if kinetics::block_of(&s) != PACKAGER {
        return;
    }
    let facing = facing_of(&s);
    let Some(be) = host.block_entity(level, pos.to_array()) else { return };
    let mut items: Vec<Option<ItemStack>> = vec![be.item_slot(&*host, HELD).ok().flatten(), be.item_slot(&*host, INCOMING).ok().flatten()];
    let before = items[SLOT_HELD].clone();
    for _ in 0..100 {
        if queue.is_empty() {
            break;
        }
        attempt_to_send_requests(host, dim, level, pos, facing, &mut items, Some(queue));
    }
    if items[SLOT_HELD] != before {
        let held = items[SLOT_HELD].clone();
        let _ = host.transaction(|h, tx| be.set_item_slot(h, tx, HELD, held.clone()).map_err(|_| ()));
    }
    with(dim, pos, |p| {
        p.sync = true;
        p.save = true;
    });
}

/// `PackagerBlockEntity.activate`.
fn activate(host: &mut dyn ServerHost, dim: &str, level: LevelRef, pos: IVec3, facing: IVec3, items: &mut [Option<ItemStack>]) {
    with(dim, pos, |p| {
        p.redstone_powered = true;
        p.save = true;
    });
    recheck_links(host, level, pos);
    if !redstone_mode_active(&state_at(&*host, level, pos)) {
        return;
    }
    update_sign_address(&*host, dim, level, pos);
    attempt_to_send(host, dim, level, pos, facing, items);
    with(dim, pos, |p| {
        if p.button_cooldown <= 0 {
            p.button_cooldown = 40;
        }
    });
}

// ───────────────────────── сохранение ─────────────────────────

fn get<'a>(c: &'a Compound, k: &str) -> Option<&'a Tag> {
    c.iter().find(|(key, _)| key.to_string_lossy() == k).map(|(_, v)| v)
}

fn int(c: &Compound, k: &str) -> i32 {
    match get(c, k) {
        Some(Tag::Int(v)) => *v,
        Some(Tag::Byte(v)) => *v as i32,
        _ => 0,
    }
}

fn stack_tag(host: &dyn Host, s: &Option<ItemStack>) -> Tag {
    Tag::Compound(s.as_ref().and_then(|s| s.to_nbt(host)).unwrap_or_default())
}

fn stack_from(host: &dyn Host, t: Option<&Tag>) -> Option<ItemStack> {
    match t {
        Some(Tag::Compound(c)) if !c.is_empty() => ItemStack::from_nbt(host, c),
        _ => None,
    }
}

fn load(host: &dyn Host, dim: &str, pos: IVec3, nbt: &Compound) {
    with(dim, pos, |p| {
        if p.loaded {
            return;
        }
        p.loaded = true;
        p.advancement_owner = crate::advancements::owner_uuid(nbt);
        let Some(Tag::Compound(c)) = get(nbt, KEY) else { return };
        p.redstone_powered = int(c, "Active") != 0;
        p.animation_inward = int(c, "AnimationInward") != 0;
        p.animation_ticks = int(c, "AnimationTicks");
        p.button_cooldown = int(c, "ButtonCooldown");
        p.sign_address = match get(c, "SignAddress") {
            Some(Tag::String(s)) => s.to_string_lossy(),
            _ => String::new(),
        };
        p.previously_unwrapped = stack_from(host, get(c, "InsertedBox"));
        if let Some(Tag::List(l)) = get(c, "QueuedExitingPackages") {
            for t in l.iter() {
                let Tag::Compound(e) = t else { continue };
                if let Some(s) = stack_from(host, get(e, "stack")) {
                    p.queued.push_back((s, int(e, "count").max(1) as u32));
                }
            }
        }
    });
}

fn save(host: &dyn Host, p: &Pk, nbt: &mut Compound) {
    let mut c = Compound::new();
    c.insert("Active".into(), Tag::Byte(p.redstone_powered as i8));
    c.insert("AnimationInward".into(), Tag::Byte(p.animation_inward as i8));
    c.insert("AnimationTicks".into(), Tag::Int(p.animation_ticks));
    c.insert("ButtonCooldown".into(), Tag::Int(p.button_cooldown));
    c.insert("SignAddress".into(), Tag::String(p.sign_address.as_str().into()));
    c.insert("InsertedBox".into(), stack_tag(host, &p.previously_unwrapped));
    let mut l = Vec::new();
    for (s, n) in &p.queued {
        let mut e = Compound::new();
        e.insert("stack".into(), stack_tag(host, &Some(s.clone())));
        e.insert("count".into(), Tag::Int(*n as i32));
        l.push(Tag::Compound(e));
    }
    c.insert("QueuedExitingPackages".into(), Tag::List(l.into()));
    nbt.insert(KEY.into(), Tag::Compound(c));
}

// ───────────────────────── тик ─────────────────────────

/// Тик блок-сущности (`PackagerBlockEntity.tick` + `lazyTick` + `neighborChanged`): изменилась ли
/// она (надо сохранить / отправить клиентам).
fn be_tick(host: &mut dyn ServerHost, dim: &str, level: LevelRef, pos: IVec3, nbt: &mut Compound, items: &mut Vec<Option<ItemStack>>) -> bool {
    load(&*host, dim, pos, nbt);
    if items.len() < 2 {
        items.resize(2, None);
    }
    let s = state_at(&*host, level, pos);
    if !is_packager(kinetics::block_of(&s)) {
        return false;
    }
    let facing = facing_of(&s);
    let mut changed = false;

    // `neighborChanged`: перепад сигнала — сменить POWERED, на фронте — `activate`.
    let powered = kinetics::prop(&s, "powered") == Some("true");
    let signal = level.has_neighbor_signal(&*host, pos.to_array());
    if powered != signal {
        if let Some(id) = host.block_state_id(&crate::plotsrv::with_prop(&s, "powered", if signal { "true" } else { "false" })) {
            let _ = level.set_block(host, pos.to_array(), id, mod_api::BlockUpdateFlags::CLIENTS);
        }
        if !powered {
            activate(host, dim, level, pos, facing, items);
            changed = true;
        }
    }

    // Принятая коробка (`PackagerItemHandler.insertItem`): распаковать.
    if let Some(b) = items[SLOT_INCOMING].take() {
        changed = true;
        if !unwrap_box(host, dim, level, pos, facing, &b, false) {
            // Пока ждала, место кончилось: вернуть её на лоток, как будто не принималась.
            if items[SLOT_HELD].is_none() {
                items[SLOT_HELD] = Some(b);
            } else {
                with(dim, pos, |p| p.queued.push_back((b, 1)));
            }
        }
    }

    // `lazyTick` (раз в 10 тиков): пока горит сигнал — слать дальше.
    let lazy = with(dim, pos, |p| {
        p.lazy += 1;
        if p.lazy >= 10 {
            p.lazy = 0;
            true
        } else {
            false
        }
    });
    if lazy {
        recheck_links(host, level, pos);
    }
    if lazy && peek(dim, pos, |p| p.redstone_powered).unwrap_or(false) {
        let st = state_at(&*host, level, pos);
        let still = kinetics::prop(&st, "powered") == Some("true");
        with(dim, pos, |p| p.redstone_powered = still);
        if still && redstone_mode_active(&st) {
            update_sign_address(&*host, dim, level, pos);
            changed |= attempt_to_send(host, dim, level, pos, facing, items);
        }
    }

    // `tick`.
    let now = level.game_time(&*host).unwrap_or(0);
    let held_empty = items[SLOT_HELD].is_none();
    let mut start: Option<ItemStack> = None;
    let mut sounds: Vec<(&str, f32, f32)> = Vec::new();
    with(dim, pos, |p| {
        if p.button_cooldown > 0 {
            p.button_cooldown -= 1;
        }
        if p.animation_ticks == 0 {
            if p.previously_unwrapped.take().is_some() {
                p.save = true;
            }
            if !p.queued.is_empty() && held_empty {
                let (st, n) = p.queued.pop_front().unwrap_or_else(|| unreachable!());
                if n > 1 {
                    p.queued.push_front((st.clone(), n - 1));
                }
                start = Some(st);
                p.animation_inward = false;
                p.animation_ticks = CYCLE;
                p.anim_time = now;
                p.sync = true;
                p.save = true;
            }
            return;
        }
        // Звуки клиента (`AllSoundEvents.PACKAGER`, `IRON_TRAPDOOR_CLOSE`) — с сервера.
        if p.animation_ticks == CYCLE - if p.animation_inward { 5 } else { 1 } {
            sounds.push(("minecraft:entity.shulker.open", 0.5, 0.75));
        }
        if p.animation_ticks == if p.animation_inward { 1 } else { 5 } {
            sounds.push(("minecraft:block.iron_trapdoor.close", 0.25, 0.75));
        }
        p.animation_ticks -= 1;
        if p.animation_ticks == 0 {
            p.save = true;
            p.sync = true;
        }
    });
    if let Some(st) = start {
        items[SLOT_HELD] = Some(st);
        changed = true;
    }
    let at = (pos.as_dvec3() + DVec3::splat(0.5)).to_array();
    for (snd, v, pi) in sounds {
        crate::sounds::play(host, level, snd, at, mod_api::SoundSource::Blocks, v, pi);
    }

    let holding = items[SLOT_HELD].is_some();
    with(dim, pos, |p| p.holding = holding);
    let (save_now, sync_now) = with(dim, pos, |p| (std::mem::take(&mut p.save), std::mem::take(&mut p.sync)));
    if save_now || changed {
        if let Some(p) = peek(dim, pos, |p| {
            let mut n = Compound::new();
            save(&*host, p, &mut n);
            n
        }) {
            for (k, v) in p.iter() {
                nbt.insert(k.clone(), v.clone());
            }
        }
        changed = true;
    }
    if sync_now || changed {
        // Время синхронизации — для клиентской анимации.
        if let Some(Tag::Compound(c)) = nbt.iter_mut().find(|(k, _)| k.to_string_lossy() == KEY).map(|(_, v)| v) {
            c.insert("AnimTime".into(), Tag::Long(peek(dim, pos, |p| p.anim_time).unwrap_or(now)));
            c.insert("HeldBox".into(), stack_tag(&*host, &items[SLOT_HELD]));
        }
        host.block_entity_sync(pos.to_array());
    }
    changed
}

/// Что клиент получает (`write(clientPacket)`).
fn update_tag(nbt: &Compound) -> Option<Compound> {
    let t = get(nbt, KEY)?;
    let mut c = Compound::new();
    c.insert(KEY.into(), t.clone());
    Some(c)
}

/// Блок пропал: содержимое — на землю (`destroy`).
pub(crate) fn on_removed(host: &mut dyn ServerHost, dim: &str, level: LevelRef, pos: IVec3) {
    let p = STATE.lock().unwrap_or_else(|e| e.into_inner()).as_mut().and_then(|m| m.remove(&(dim.to_owned(), pos)));
    let Some(p) = p else { return };
    let at = pos.as_dvec3();
    for (s, n) in p.queued {
        for _ in 0..n {
            let _ = level.spawn_item(host, at.x + 0.5, at.y + 0.5, at.z + 0.5, s.clone(), 10);
        }
    }
}

// ───────────────────────── инвентарь упаковщика ─────────────────────────

/// `PackagerItemHandler`: одна ячейка — коробка на лотке; принимает коробки для распаковки.
struct Items {
    dim: String,
    level: LevelRef,
    pos: IVec3,
}

impl Items {
    fn be(&self, host: &dyn ServerHost) -> Option<mod_api::BlockEntityRef> {
        host.block_entity(self.level, self.pos.to_array())
    }

    fn slot(&self, host: &dyn ServerHost, i: usize) -> Option<ItemStack> {
        self.be(host)?.item_slot(host, i as u32).ok().flatten()
    }
}

impl ResourceHandler<ItemResource> for Items {
    fn size(&self, _host: &mut dyn ServerHost) -> usize {
        1
    }
    fn resource(&self, host: &mut dyn ServerHost, _index: usize) -> Option<ItemResource> {
        self.slot(&*host, SLOT_HELD).map(|s| ItemResource::of(&s))
    }
    fn amount(&self, host: &mut dyn ServerHost, _index: usize) -> u32 {
        self.slot(&*host, SLOT_HELD).map_or(0, |s| s.count())
    }
    fn capacity(&self, _host: &mut dyn ServerHost, _index: usize, _resource: &ItemResource) -> u32 {
        1
    }
    fn is_valid(&self, host: &mut dyn ServerHost, _index: usize, resource: &ItemResource) -> bool {
        package::is_package(&*host, resource.as_stack())
    }
    fn insert(&self, host: &mut dyn ServerHost, tx: &Transaction, index: usize, resource: &ItemResource, amount: u32) -> u32 {
        if index != 0 || amount == 0 {
            return 0;
        }
        let b = resource.as_stack();
        if !package::is_package(&*host, b) {
            return 0;
        }
        if self.slot(&*host, SLOT_HELD).is_some() || self.slot(&*host, SLOT_INCOMING).is_some() {
            return 0;
        }
        if peek(&self.dim, self.pos, |p| !p.queued.is_empty()).unwrap_or(false) {
            return 0;
        }
        let s = state_at(&*host, self.level, self.pos);
        let facing = facing_of(&s);
        if !unwrap_box(host, &self.dim, self.level, self.pos, facing, b, true) {
            return 0;
        }
        let mut one = b.clone();
        let _ = one.set_count(1);
        let Some(be) = self.be(&*host) else { return 0 };
        match be.set_item_slot(host, tx, INCOMING, Some(one)) {
            Ok(true) => 1,
            _ => 0,
        }
    }
    fn extract(&self, host: &mut dyn ServerHost, tx: &Transaction, _index: usize, resource: &ItemResource, amount: u32) -> u32 {
        if amount == 0 || peek(&self.dim, self.pos, |p| p.animation_ticks != 0).unwrap_or(false) {
            return 0;
        }
        let Some(h) = self.slot(&*host, SLOT_HELD) else { return 0 };
        if ItemResource::of(&h) != *resource {
            return 0;
        }
        let Some(be) = self.be(&*host) else { return 0 };
        match be.set_item_slot(host, tx, HELD, None) {
            Ok(true) => {
                with(&self.dim, self.pos, |p| p.sync = true);
                h.count()
            }
            _ => 0,
        }
    }
}

// ───────────────────────── клики ─────────────────────────

/// Клик берёт упаковщик на себя (`PackagerBlock.useItemOn`), кроме ключа и того, что Create
/// пропускает к своей логике блока.
pub(crate) fn takes_click(state: &str, held: &str) -> bool {
    is_packager(kinetics::block_of(state)) && !matches!(held, "create:wrench" | "create:factory_gauge" | "create:stock_link" | "create:package_frogport")
}

fn click(host: &mut dyn ServerHost, c: &mod_api::BlockClick) -> Option<InteractionResult> {
    let pos = IVec3::from_array(c.pos);
    let dim = host.dimension().to_owned();
    let level = level_of(&*host, &dim)?;
    let s = state_at(&*host, level, pos);
    let p = host.player(c.player)?;
    let hand_slot = match c.hand {
        mod_api::Hand::Main => p.selected_slot(&*host).unwrap_or(0) as u32,
        mod_api::Hand::Off => 40,
    };
    let held = p.inventory_slots(&*host).and_then(|v| v.into_iter().find(|(i, _)| *i == hand_slot).map(|(_, s)| s));
    let held_id = held.as_ref().map(|h| crate::filters::id_of(&*host, h)).unwrap_or_default();
    if !takes_click(&s, &held_id) {
        return None;
    }
    let be = host.block_entity(level, pos.to_array())?;
    let box_on_tray = be.item_slot(&*host, HELD).ok().flatten();
    let animating = peek(&dim, pos, |p| p.animation_ticks > 0).unwrap_or(false);
    match box_on_tray {
        None => {
            if animating {
                return Some(InteractionResult::Success);
            }
            if let Some(h) = held.filter(|h| package::is_package(&*host, h)) {
                let facing = facing_of(&s);
                if !unwrap_box(host, &dim, level, pos, facing, &h, true) {
                    return Some(InteractionResult::Success);
                }
                unwrap_box(host, &dim, level, pos, facing, &h, false);
                let rest = h.shrink(1);
                let _ = p.set_inventory_slot(host, hand_slot, rest);
                let at = (pos.as_dvec3() + DVec3::splat(0.5)).to_array();
                let _ = level.play_sound(host, "minecraft:entity.item_frame.add_item", at, mod_api::SoundSource::Blocks, 0.25, 1.25);
            }
            Some(InteractionResult::Success)
        }
        Some(b) => {
            if animating {
                return Some(InteractionResult::Success);
            }
            let _ = host.transaction(|h, tx| be.set_item_slot(h, tx, HELD, None).map_err(|_| ()));
            let _ = p.give_stack(host, b);
            // `AllSoundEvents.playItemPickup`.
            if let Some(pp) = p.entity().position(&*host) {
                let pitch = 1.0 + crate::fx::rand() as f32;
                let _ = level.play_sound(host, "minecraft:entity.item.pickup", pp, mod_api::SoundSource::Players, 0.2, pitch);
            }
            with(&dim, pos, |p| {
                p.sync = true;
                p.save = true;
            });
            Some(InteractionResult::Success)
        }
    }
}

// ───────────────────────── части ─────────────────────────

struct Packager;

#[mod_api::horizon_part]
impl mod_api::BlockPart for Packager {
    fn use_item_on(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseItemOnEvent<'_>) -> Option<InteractionResult> {
        click(host, e.click)
    }

    fn use_without_item(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        click(host, e.click)
    }

    /// `IBE.onRemove` → `destroy`: очередь на землю (коробка на лотке — ячейка блока).
    fn on_destroyed_by_player(&self, host: &mut dyn ServerHost, e: &mut mod_api::OnDestroyedByPlayerEvent<'_>) -> Option<bool> {
        let level = host.player(e.player)?.entity().level(&*host)?;
        let dim = level.dimension().id(&*host)?;
        on_removed(host, &dim, level, IVec3::from_array(e.pos));
        None
    }

    fn has_analog_output(&self, _level: &dyn mod_api::LevelHost, e: &mut mod_api::HasAnalogOutputEvent) {
        e.output = true;
    }

    /// `PackagerBlock.getAnalogOutputSignal`: 15, пока на лотке коробка или идёт анимация.
    fn analog_output(&self, _level: &dyn mod_api::LevelHost, e: &mut mod_api::AnalogOutputEvent) {
        let dim = e.dimension.key().id().to_owned();
        let p = IVec3::new(e.pos.x, e.pos.y, e.pos.z);
        e.output = if peek(&dim, p, |p| p.holding || p.animation_ticks != 0).unwrap_or(false) { 15 } else { 0 };
    }
}

#[mod_api::horizon_part]
impl mod_api::BlockEntityPart for Packager {
    fn block_entity_ticks(&self, _host: &dyn Host, e: &mut mod_api::BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut mod_api::BlockEntityTickEvent<'_>) {
        *e.reply = mod_api::BlockEntityTickReply::Unchanged;
        let dim = host.dimension().to_owned();
        let Some(level) = level_of(&*host, &dim) else { return };
        let pos = IVec3::from_array(e.pos);
        let ent = &mut *e.entity;
        if be_tick(host, &dim, level, pos, &mut ent.nbt, &mut ent.items) {
            *e.reply = mod_api::BlockEntityTickReply::Changed;
        }
    }

    fn block_entity_update_tag(&self, e: &mut mod_api::BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        update_tag(&e.entity.nbt)
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut mod_api::BlockEntitySubmitEvent<'_>) {
        let Some(s) = host.block_state_string(e.state) else { return };
        render(host, &mut *e.draw, &e.entity.nbt, &s);
    }
}

/// Упаковщик ставится смотрящим от инвентаря рядом (`PackagerBlock.getStateForPlacement`).
struct PackagerItem(&'static str);

#[mod_api::horizon_part]
impl mod_api::ItemPart for PackagerItem {
    /// Напрямую к переносному интерфейсу хранилища упаковщик не ставится.
    fn use_on(&self, host: mod_api::HostSide, e: &mut mod_api::UseOnEvent<'_>) -> Option<InteractionResult> {
        let (clicked, face) = (IVec3::from_array(e.pos), IVec3::from_array(e.face));
        let order = |h: &dyn Host, p: mod_api::PlayerRef| {
            let level = p.entity().level(h)?;
            let rot = p.entity().rotation(h)?;
            let inside = crate::machines::replaceable(&state_at(h, level, clicked));
            let pos = if inside { clicked } else { clicked + face };
            let look = ordered_by_nearest(rot[0], rot[1])[0];
            Some((level, pos, nearest_looking(rot[0], rot[1], face, inside), if p.entity().is_shift_key_down(h)? { -look } else { look }))
        };
        match host {
            mod_api::HostSide::Client(h) => {
                let p = h.local_player()?;
                let (level, pos, order, look) = order(&*h, p)?;
                let behind = order
                    .into_iter()
                    .find(|f| !is_packager(kinetics::block_of(&state_at(&*h, level, pos + *f))) && h.block_entity(level, (pos + *f).to_array()).is_some())
                    .unwrap_or(look);
                behind_portable(&*h, level, pos + behind, &state_at(&*h, level, pos + behind)).then_some(InteractionResult::Fail)
            }
            mod_api::HostSide::Server(h) => {
                let p = h.player(e.player)?;
                let (level, pos, order, look) = order(&*h, p)?;
                let behind = order
                    .into_iter()
                    .find(|f| {
                        !is_packager(kinetics::block_of(&state_at(&*h, level, pos + *f)))
                            && level.capability(h, &ITEMS, (pos + *f).to_array(), Some(direction(-*f))).is_some()
                    })
                    .unwrap_or(look);
                behind_portable(&*h, level, pos + behind, &state_at(&*h, level, pos + behind)).then(|| {
                    crate::create::status(h, e.player, "packager.no_portable_storage", vec![], None);
                    InteractionResult::Fail
                })
            }
        }
    }

    fn on_block_placed_by(&self, host: &mut dyn ServerHost, e: &mut mod_api::OnBlockPlacedByEvent<'_>) {
        let Some(p) = e.placer else { return };
        let dim = host.dimension().to_owned();
        let Some(level) = level_of(&*host, &dim) else { return };
        let pos = IVec3::from_array(e.pos);
        let Some(rot) = p.entity().rotation(&*host) else { return };
        let sneaking = p.entity().is_shift_key_down(&*host).unwrap_or(false);
        let clicked = face_vec(e.face);
        // Блок, по которому щёлкнули, не равен соседу, если щелчок заменил траву и т. п.
        let replace_clicked = IVec3::new(e.click[0].floor() as i32, e.click[1].floor() as i32, e.click[2].floor() as i32) == pos;
        let order = nearest_looking(rot[0], rot[1], clicked, replace_clicked);
        let mut preferred = None;
        for face in &order {
            let n = pos + *face;
            let ns = state_at(&*host, level, n);
            if is_packager(kinetics::block_of(&ns)) {
                continue;
            }
            if level.capability(host, &ITEMS, n.to_array(), Some(direction(-*face))).is_some() {
                preferred = Some(-*face);
                break;
            }
        }
        let facing = preferred.unwrap_or_else(|| {
            let look = ordered_by_nearest(rot[0], rot[1])[0];
            if sneaking { look } else { -look }
        });
        let powered = level.has_neighbor_signal(&*host, pos.to_array());
        let name = if self.0 == PACKAGER {
            format!("{PACKAGER}[facing={},linked=false,powered={powered}]", dir_name(facing))
        } else {
            format!("{}[facing={},powered={powered}]", self.0, dir_name(facing))
        };
        if let Some(id) = host.block_state_id(&name) {
            let _ = level.set_block(host, pos.to_array(), id, mod_api::BlockUpdateFlags::CLIENTS | mod_api::BlockUpdateFlags::NEIGHBORS);
        }
        if self.0 == PACKAGER && !crate::plot::in_area(pos.x, pos.z)
            && let Some(be) = host.block_entity(level, e.pos)
        {
            let mut data = Compound::new();
            crate::advancements::set_owner(&mut data, p);
            if be.merge_data(host, data).is_ok() {
                with(&dim, pos, |pk| pk.advancement_owner = Some(p.uuid()));
            }
        }
        let _ = has_target;
    }
}

pub(crate) fn register(r: &mut dyn Registrar) {
    for id in [PACKAGER, REPACKAGER] {
        register_one(r, id);
    }
}

fn register_one(r: &mut dyn Registrar, id: &'static str) {
    let ty = r.block_entity_type(id).blocks(&[id]).build();
    if let Err(e) = r.block_entity_part(&ty, Packager) {
        eprintln!("physblock: {id} не подключён: {e:?}");
    }
    let key = r.block_key(id);
    r.block_container(
        &key,
        mod_api::ModContainer { slots: 2, faces: std::array::from_fn(|_| Vec::new()), inputs: Vec::new(), outputs: Vec::new(), menu: None },
    );
    // Раньше провайдера игры: тот отдал бы ячейки блок-сущности как есть, мимо правил лотка.
    r.block_capability_before_game(&ITEMS, &key, |host, side, _state, _be| {
        let dim = side.level.dimension().id(&*host)?;
        Some(Box::new(Items { dim, level: side.level, pos: IVec3::from_array(side.pos) }) as Box<dyn ResourceHandler<ItemResource>>)
    });
    let item = r.item_key(id);
    r.item_part(item, PackagerItem(id));
}

// ───────────────────────── отрисовка ─────────────────────────

/// `PackagerBlockEntity.getTrayOffset`.
fn tray_offset(ticks: f32, inward: bool) -> f32 {
    let cycle = if inward { ticks } else { ticks - 5.0 };
    let progress = (cycle / (CYCLE - 5) as f32 * 2.0 - 1.0).clamp(-1.0, 1.0);
    let progress = 1.0 - progress * progress;
    progress * progress
}

/// `PackagerRenderer.isHatchOpen`.
fn hatch_open(ticks: i32, inward: bool) -> bool {
    ticks > if inward { 1 } else { 5 } && ticks < CYCLE - if inward { 5 } else { 1 }
}

/// `AngleHelper.horizontalAngle`.
pub(crate) fn horizontal_angle(d: IVec3) -> f32 {
    let a = to_y_rot(d);
    if d.x != 0 { -a } else { a }
}

/// `Direction.toYRot`.
fn to_y_rot(d: IVec3) -> f32 {
    match (d.x, d.z) {
        (0, 1) => 0.0,
        (-1, 0) => 90.0,
        (0, -1) => 180.0,
        (1, 0) => 270.0,
        _ => 0.0,
    }
}

/// `AngleHelper.verticalAngle`.
fn vertical_angle(d: IVec3) -> f32 {
    match d.y {
        1 => -90.0,
        -1 => 90.0,
        _ => 0.0,
    }
}

fn render(host: &dyn ClientHost, draw: &mut dyn mod_api::BlockEntityDrawContext, nbt: &Compound, s: &str) {
    let Some(Tag::Compound(c)) = get(nbt, KEY) else {
        draw_parts(draw, s, 0.0, false, None);
        return;
    };
    let inward = int(c, "AnimationInward") != 0;
    let synced_ticks = int(c, "AnimationTicks");
    let anim_time = match get(c, "AnimTime") {
        Some(Tag::Long(v)) => *v,
        _ => 0,
    };
    let elapsed = (crate::create::game_time(&*draw) - anim_time).max(0) as f32 + draw.partial();
    let ticks_now = (synced_ticks as f32 - elapsed).max(0.0);
    let ticks_int = ticks_now.ceil() as i32;
    let tray = if ticks_int == 0 { tray_offset(0.0, inward) } else { tray_offset(ticks_now + draw.partial() - draw.partial(), inward) };
    // `getRenderedBox`.
    let held = stack_from(host, get(c, "HeldBox"));
    let unwrapped = stack_from(host, get(c, "InsertedBox"));
    let rendered = if inward {
        if ticks_int <= CYCLE / 2 { None } else { unwrapped }
    } else if ticks_int >= CYCLE / 2 {
        None
    } else {
        held
    };
    draw_parts(draw, s, tray, hatch_open(ticks_int, inward), rendered.as_ref());
}

fn draw_parts(draw: &mut dyn mod_api::BlockEntityDrawContext, s: &str, tray: f32, open: bool, rendered: Option<&ItemStack>) {
    let facing = -facing_of(s);
    let n = facing.as_vec3();
    // Крышка.
    if let Some(m) = crate::create::model_ref(if open { HATCH_OPEN } else { HATCH_CLOSED }) {
        draw.push();
        draw.translate((n * 0.49999).to_array());
        draw.rotate_about([0.0, 1.0, 0.0], horizontal_angle(facing), [0.5; 3]);
        draw.rotate_about([1.0, 0.0, 0.0], vertical_angle(facing), [0.5; 3]);
        let _ = crate::create::terrain(draw, m, mod_api::TerrainModelOptions::default());
        draw.pop();
    }
    // Лоток.
    let tray_model = if kinetics::block_of(s) == PACKAGER { TRAY } else { TRAY_DEFRAG };
    if let Some(m) = crate::create::model_ref(tray_model) {
        draw.push();
        draw.translate((n * tray).to_array());
        draw.rotate_about([0.0, 1.0, 0.0], to_y_rot(facing), [0.5; 3]);
        let _ = crate::create::terrain(draw, m, mod_api::TerrainModelOptions::default().with_material(mod_api::TerrainMaterial::CutoutMipped));
        draw.pop();
    }
    if let Some(b) = rendered {
        draw.push();
        draw.translate((n * tray).to_array());
        draw.translate([0.5, 0.5, 0.5]);
        draw.rotate_about([0.0, 1.0, 0.0], to_y_rot(facing), [0.0; 3]);
        draw.translate([0.0, 2.0 / 16.0, 0.0]);
        draw.scale([1.49, 1.49, 1.49]);
        draw.item(b, mod_api::ItemDisplayContext::Fixed, None, 0);
        draw.pop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nearest_directions_follow_look() {
        // Взгляд строго на юг (+Z) и чуть вниз.
        let o = ordered_by_nearest(0.0, 10.0);
        assert_eq!(o[0], IVec3::Z);
        assert_eq!(o[5], -o[0]);
        // Взгляд вниз.
        assert_eq!(ordered_by_nearest(0.0, 80.0)[0], IVec3::NEG_Y);
        // Взгляд на восток (yaw −90).
        assert_eq!(ordered_by_nearest(-90.0, 0.0)[0], IVec3::X);
    }

    #[test]
    fn tray_moves_like_create() {
        assert_eq!(tray_offset(0.0, true), 0.0);
        assert!((tray_offset(7.5, true) - 1.0).abs() < 1e-6);
        assert!(hatch_open(10, true));
        assert!(!hatch_open(16, true));
        assert!(!hatch_open(1, true));
    }
}
