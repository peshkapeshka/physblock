//! Хранилище Create (`create:item_vault`). Порт `ItemVaultBlock`, `ItemVaultBlockEntity` и
//! `ItemVaultItem`, `SameSizeCombinedInvWrapper` и `ConnectivityHandler` из Create (MIT, см. THIRD_PARTY_NOTICES.md).
//!
//! В каждом блоке 20 слотов (`vaultCapacity`). Блоки с одной осью, стоящие вплотную, —
//! одно хранилище: воронки, жёлоба и всё остальное видят их общий инвентарь (порядок —
//! вдоль оси, потом по сечению, как `SameSizeCombinedInvWrapper` у Create). Сечение — до
//! 3×3, длина — до утроенной ширины (81 блок). Меню у хранилища нет, как и в Create.
//!
//! Конструкция: квадратное сечение 1×1, 2×2 или 3×3 и длина до утроенной ширины, как у
//! Create. Её положение — в свойствах блока (`width`, `col`, `row`, `part`); по ним выбираются
//! модели со связанными текстурами (assets/create/blockstates/item_vault.json, генератор
//! `gen_vault_ct.py`). Соседний блок поставили или сломали — конструкции рядом пересобираются
//! в тике блока.

use super::*;
use mod_api::{BlockPart, HostSide, HostTransaction, InteractionResult, ItemPart, UseOnEvent, ItemResource, ItemStack, ResourceHandler, Transaction, ITEMS};
use std::collections::VecDeque;

pub(crate) const VAULT: &str = "create:item_vault";
/// Мест, заведённых у блока при запуске: число слотов движок закрепляет при регистрации.
static SLOTS: std::sync::OnceLock<u32> = std::sync::OnceLock::new();

fn slots() -> u32 {
    SLOTS.get().copied().unwrap_or(20)
}

/// `vaultCapacity`: сколько из них доступно. Больше прежнего — после перезапуска игры.
fn capacity() -> usize {
    (cfg::VAULT_CAPACITY.get() as u32).min(slots()) as usize
}

/// Ось длины и ось «столбцов» сечения.
fn dirs(axis: char) -> (IVec3, IVec3) {
    if axis == 'z' { (IVec3::Z, IVec3::X) } else { (IVec3::X, IVec3::Z) }
}

fn num(s: &str, k: &str) -> i32 {
    kinetics::prop(s, k).and_then(|v| v.parse().ok()).unwrap_or(0)
}

fn state_at(host: &dyn Host, level: LevelRef, p: IVec3) -> Option<String> {
    let s = level.block_state(host, p.to_array()).and_then(|b| host.block_state_string(b))?;
    (kinetics::block_of(&s) == VAULT).then_some(s)
}

/// Блоки конструкции с `p` (по свойствам блоков), по порядку инвентаря: вдоль оси, потом по
/// сечению (`SameSizeCombinedInvWrapper`).
pub(crate) fn group_of(host: &dyn Host, level: LevelRef, p: IVec3) -> Vec<IVec3> {
    group(host, level, p)
}

fn group(host: &dyn Host, level: LevelRef, p: IVec3) -> Vec<IVec3> {
    let Some(s) = state_at(host, level, p) else { return Vec::new() };
    let axis = if kinetics::prop(&s, "axis") == Some("z") { 'z' } else { 'x' };
    let (l, c) = dirs(axis);
    let w = num(&s, "width").clamp(1, 3);
    let origin = p - c * num(&s, "col").clamp(0, w - 1) - IVec3::Y * num(&s, "row").clamp(0, w - 1);
    let axis_name = if axis == 'z' { "z" } else { "x" };
    let member = |q, row, col| {
        state_at(host, level, q).filter(|s| {
            kinetics::prop(s, "axis") == Some(axis_name) && num(s, "width") == w && num(s, "row") == row && num(s, "col") == col
        })
    };
    // Начало и конец по длине. Швы соседних конструкций не продолжают группу.
    let part = |q: IVec3| member(q, 0, 0).map(|s| kinetics::prop(&s, "part").unwrap_or("single").to_owned());
    let mut first = origin;
    for _ in 0..9 {
        if matches!(part(first).as_deref(), Some("middle" | "end"))
            && matches!(part(first - l).as_deref(), Some("start" | "middle")) {
            first -= l;
        } else {
            break;
        }
    }
    let mut len = 1;
    while len < 3 * w
        && matches!(part(first + l * (len - 1)).as_deref(), Some("start" | "middle"))
        && matches!(part(first + l * len).as_deref(), Some("middle" | "end"))
    {
        len += 1;
    }
    let mut cells = Vec::new();
    for i in 0..len {
        let part_at_slice = part(first + l * i);
        for row in 0..w {
            for col in 0..w {
                let q = first + l * i + IVec3::Y * row + c * col;
                if member(q, row, col).is_some_and(|state| {
                    kinetics::prop(&state, "part").unwrap_or("single") == part_at_slice.as_deref().unwrap_or("single")
                }) {
                    cells.push(q);
                }
            }
        }
    }
    if cells.contains(&p) { cells } else { vec![p] }
}

/// Every vault member exposes the same aggregate handler, with these exact
/// physical owners. A train cargo scan must count that handler only once.
pub(crate) fn cargo_members(host:&dyn Host,level:LevelRef,p:IVec3)->Vec<IVec3> {
    group(host,level,p)
}
pub(crate) fn max_cargo_slots()->usize {3*3*9*capacity()}

const MAX_SCAN: usize = 512;

/// Пересобрать конструкции из соседних блоков с той же осью (`ConnectivityHandler`):
/// от угла с наименьшими координатами — самое широкое сечение, потом длина до 3 ширин.
fn reform(level: &mut dyn mod_api::LevelWriteHost, p: IVec3) {
    let at = |level: &dyn mod_api::LevelWriteHost, q: IVec3| {
        level.block_state(q.to_array()).and_then(|b| level.state_string(b)).filter(|s| kinetics::block_of(s) == VAULT)
    };
    let Some(s) = at(&*level, p) else { return };
    let axis_name = kinetics::prop(&s, "axis").unwrap_or("x").to_owned();
    let axis = if axis_name == "z" { 'z' } else { 'x' };
    let (l, c) = dirs(axis);
    let mut cells = HashSet::from([p]);
    let mut queue = VecDeque::from([p]);
    while let Some(q) = queue.pop_front() {
        for d in [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z] {
            let n = q + d;
            if cells.len() >= MAX_SCAN || cells.contains(&n) {
                continue;
            }
            if at(&*level, n).is_some_and(|o| kinetics::prop(&o, "axis").unwrap_or("x") == axis_name) {
                cells.insert(n);
                queue.push_back(n);
            }
        }
    }
    let key = |q: &IVec3| (q.dot(l), q.y, q.dot(c));
    let mut order: Vec<IVec3> = cells.iter().copied().collect();
    order.sort_by_key(key);
    let mut taken: HashSet<IVec3> = HashSet::new();
    let mut want: Vec<(IVec3, String)> = Vec::new();
    for o in order {
        if taken.contains(&o) {
            continue;
        }
        let slice_ok = |taken: &HashSet<IVec3>, base: IVec3, w: i32| {
            (0..w).all(|r| (0..w).all(|k| {
                let q = base + IVec3::Y * r + c * k;
                cells.contains(&q) && !taken.contains(&q)
            }))
        };
        let w = (1..=3).rev().find(|&w| slice_ok(&taken, o, w)).unwrap_or(1);
        let mut len = 1;
        while len < 3 * w && slice_ok(&taken, o + l * len, w) {
            len += 1;
        }
        for i in 0..len {
            let part = if len == 1 { "single" } else if i == 0 { "start" } else if i == len - 1 { "end" } else { "middle" };
            for r in 0..w {
                for k in 0..w {
                    let q = o + l * i + IVec3::Y * r + c * k;
                    taken.insert(q);
                    want.push((q, format!("{VAULT}[axis={axis_name},col={k},large={},part={part},row={r},width={w}]", w > 2)));
                }
            }
        }
    }
    for (q, new) in want {
        let Some(old) = at(&*level, q) else { continue };
        let same = ["width", "col", "row", "part"].iter().all(|k| kinetics::prop(&old, k) == kinetics::prop(&new, k));
        if same {
            continue;
        }
        if let Some(id) = level.block_state_id(&new) {
            // Только клиентам: без обновлений соседей (иначе снова пересборка).
            level.set_block(q.to_array(), id, BlockUpdateFlags::CLIENTS);
        }
    }
}

static VAULT_KEY: std::sync::OnceLock<mod_api::BlockKey> = std::sync::OnceLock::new();

/// Общий инвентарь хранилища.
struct Combined {
    level: LevelRef,
    cells: Vec<IVec3>,
}

impl Combined {
    fn slot(&self, host: &dyn ServerHost, index: usize) -> Option<(mod_api::BlockEntityRef, u32)> {
        let cell = self.cells.get(index / capacity())?;
        let be = host.block_entity(self.level, cell.to_array())?;
        Some((be, (index % capacity()) as u32))
    }
    fn get(&self, host: &dyn ServerHost, index: usize) -> Option<ItemStack> {
        let (be, i) = self.slot(host, index)?;
        be.item_slot(host, i).ok().flatten()
    }
}

impl ResourceHandler<ItemResource> for Combined {
    fn size(&self, _host: &mut dyn ServerHost) -> usize {
        self.cells.len() * capacity()
    }
    fn resource(&self, host: &mut dyn ServerHost, index: usize) -> Option<ItemResource> {
        self.get(&*host, index).map(|s| ItemResource::of(&s))
    }
    fn amount(&self, host: &mut dyn ServerHost, index: usize) -> u32 {
        self.get(&*host, index).map_or(0, |s| s.count())
    }
    fn capacity(&self, host: &mut dyn ServerHost, _index: usize, resource: &ItemResource) -> u32 {
        crate::filters::max_stack(host, resource.as_stack())
    }
    fn insert(&self, host: &mut dyn ServerHost, tx: &Transaction, index: usize, resource: &ItemResource, amount: u32) -> u32 {
        let Some((be, i)) = self.slot(&*host, index) else { return 0 };
        let max = crate::filters::max_stack(host, resource.as_stack());
        let have = match be.item_slot(&*host, i) {
            Ok(None) => 0,
            Ok(Some(h)) if resource.matches(&h) => h.count(),
            _ => return 0,
        };
        let n = amount.min(max.saturating_sub(have));
        if n == 0 {
            return 0;
        }
        let mut s = resource.as_stack().clone();
        if s.set_count(have + n).is_err() {
            return 0;
        }
        match be.set_item_slot(host, tx, i, Some(s)) {
            Ok(true) => n,
            _ => 0,
        }
    }
    fn extract(&self, host: &mut dyn ServerHost, tx: &Transaction, index: usize, resource: &ItemResource, amount: u32) -> u32 {
        let Some((be, i)) = self.slot(&*host, index) else { return 0 };
        let Some(mut h) = be.item_slot(&*host, i).ok().flatten() else { return 0 };
        if ItemResource::of(&h) != *resource {
            return 0;
        }
        let n = amount.min(h.count());
        let left = h.count() - n;
        let new = if left == 0 {
            None
        } else {
            if h.set_count(left).is_err() {
                return 0;
            }
            Some(h)
        };
        match be.set_item_slot(host, tx, i, new) {
            Ok(true) => n,
            _ => 0,
        }
    }
}

struct Vault;

#[mod_api::horizon_part]
impl BlockPart for Vault {
    /// `ItemVaultBlock.getStateForPlacement`: ось хранилища, по которому кликнули (без Shift),
    /// иначе — по взгляду игрока.
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<mod_api::BlockState>> {
        let c = e.context;
        let clicked = [c.hit_pos.x, c.hit_pos.y, c.hit_pos.z];
        let from_clicked = (!c.sneaking)
            .then(|| level.block_state(clicked).and_then(|b| level.state_string(b)))
            .flatten()
            .filter(|s| kinetics::block_of(s) == VAULT)
            .map(|s| kinetics::prop(&s, "axis").unwrap_or("x").to_owned());
        let axis = from_clicked.unwrap_or_else(|| {
            let yaw = c.yaw.rem_euclid(360.0);
            // Горизонтальное направление взгляда: юг/север — ось z, запад/восток — x.
            if (45.0..135.0).contains(&yaw) || (225.0..315.0).contains(&yaw) { "x".to_owned() } else { "z".to_owned() }
        });
        level.block_state_id(&format!("{VAULT}[axis={axis},col=0,large=false,part=single,row=0,width=1]")).map(Some)
    }

    /// Рядом поставили или убрали хранилище — пересобрать в тике.
    fn update_shape(&self, level: &mut dyn mod_api::LevelTicksHost, e: &mut mod_api::UpdateShapeEvent) -> Option<mod_api::BlockState> {
        let s = level.state_string(e.state)?;
        if kinetics::block_of(&s) != VAULT {
            return None;
        }
        let other = level.state_string(e.neighbour).unwrap_or_default();
        let joined = num(&s, "width") > 1 || kinetics::prop(&s, "part").is_some_and(|p| p != "single");
        if (kinetics::block_of(&other) == VAULT || joined)
            && let Some(key) = VAULT_KEY.get()
        {
            level.schedule_block_tick([e.pos.x, e.pos.y, e.pos.z], key.clone(), 1);
        }
        None
    }

    fn tick_block(&self, level: &mut dyn mod_api::LevelWriteHost, e: &mut mod_api::TickBlockEvent) -> mod_api::Flow {
        let p = IVec3::new(e.pos.x, e.pos.y, e.pos.z);
        reform(level, p);
        mod_api::Flow::Cancel
    }

    /// Сломан игроком: содержимое этого блока выпадает (`ItemHelper.dropContents`).
    fn on_destroyed_by_player(&self, host: &mut dyn ServerHost, e: &mut mod_api::OnDestroyedByPlayerEvent<'_>) -> Option<bool> {
        let player = host.player(e.player)?;
        let level = player.entity().level(&*host)?;
        drop_contents(host, level, IVec3::from_array(e.pos));
        None
    }
}

/// Хранилищем по торцу конструкции шириной 2–3 — сразу целый слой (`ItemVaultItem.tryMultiPlace`).
struct VaultItem;

pub(crate) fn replaceable(s: &str) -> bool {
    matches!(
        kinetics::block_of(s),
        "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air" | "minecraft:water" | "minecraft:lava" | "minecraft:short_grass" | "minecraft:tall_grass" | "minecraft:fern" | "minecraft:large_fern" | "minecraft:snow" | "minecraft:dead_bush" | "minecraft:seagrass"
    )
}

/// Подбирает клетки слоя, если клик пришёлся именно на торец конструкции.
pub(crate) fn end_click(state: &str, held: &str, sneaking: bool, face: IVec3) -> bool {
    if sneaking || held != VAULT || kinetics::block_of(state) != VAULT || num(state, "width") <= 1 {
        return false;
    }
    let (axis, _) = dirs(if kinetics::prop(state, "axis") == Some("z") { 'z' } else { 'x' });
    match kinetics::prop(state, "part") {
        Some("single") => face == axis || face == -axis,
        Some("end") => face == axis,
        Some("start") => face == -axis,
        _ => false,
    }
}

pub(crate) fn placement_layer(
    host: &dyn Host, level: LevelRef, pos: IVec3, state: &str, face: IVec3, available: u32,
) -> Option<(IVec3, Vec<IVec3>)> {
    let (_, across) = dirs(if kinetics::prop(state, "axis") == Some("z") { 'z' } else { 'x' });
    let w = num(state, "width").clamp(1, 3);
    let plane = pos + face - across * num(state, "col") - IVec3::Y * num(state, "row");
    let clicked_target = pos + face;
    let mut todo = Vec::new();
    for row in 0..w {
        for col in 0..w {
            let q = plane + IVec3::Y * row + across * col;
            let st = level.block_state(host, q.to_array()).and_then(|b| host.block_state_string(b))?;
            if kinetics::block_of(&st) == VAULT && q != clicked_target {
                continue;
            }
            if !replaceable(&st) {
                return None;
            }
            todo.push(q);
        }
    }
    (todo.len() > 1 && todo.len() <= available as usize).then_some((plane, todo))
}

#[mod_api::horizon_part]
impl ItemPart for VaultItem {
    fn use_on(&self, host: HostSide, e: &mut UseOnEvent<'_>) -> Option<InteractionResult> {
        let HostSide::Server(host) = host else { return None };
        let player = host.player(e.player)?;
        let ent = player.entity();
        let level = ent.level(host)?;
        let pos = IVec3::from_array(e.pos);
        let state = state_at(host, level, pos)?;
        let face = IVec3::from_array(e.face);
        if !end_click(&state, VAULT, create::sneaking(host, e.player_entity_id), face) || player.may_build(host) == Some(false) {
            return None;
        }
        let creative = player.is_creative(host) == Some(true);
        let available = if creative { u32::MAX } else { e.stack.count() };
        let (plane, todo) = placement_layer(host, level, pos, &state, face, available)?;
        let axis = kinetics::prop(&state, "axis").unwrap_or("x");
        let id = host.block_state_id(&format!("{VAULT}[axis={axis},col=0,large=false,part=single,row=0,width=1]"))?;
        let clicked_target = pos + face;
        if !matches!(level.set_block(host, clicked_target.to_array(), id, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS), Ok(true)) {
            return None;
        }
        let mut placed = 1;
        for q in todo.into_iter().filter(|&q| q != clicked_target) {
            if matches!(level.set_block(host, q.to_array(), id, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS), Ok(true)) {
                placed += 1;
            }
        }
        if !creative {
            let _ = mod_api::LivingRef::new(ent).set_hand_item(host, e.hand, e.stack.clone().shrink(placed));
        }
        let at = (plane.as_dvec3() + 0.5).to_array();
        let _ = level.play_sound(host, "minecraft:block.netherite_block.place", at, mod_api::SoundSource::Blocks, 1.0, 0.8);
        Some(InteractionResult::SuccessServer)
    }
}

pub(crate) fn drop_contents(host: &mut dyn ServerHost, level: LevelRef, p: IVec3) {
    let Some(be) = host.block_entity(level, p.to_array()) else { return };
    let mut out = Vec::new();
    for i in 0..slots() {
        if let Some(s) = be.item_slot(&*host, i).ok().flatten() {
            let ok = host.transaction(|h, tx| be.set_item_slot(h, tx, i, None).map_err(|_| ())).unwrap_or(false);
            if ok {
                out.push(s);
            }
        }
    }
    let at = p.as_dvec3() + 0.5;
    for s in out {
        let v = [fx::rand() * 0.2 - 0.1, 0.2, fx::rand() * 0.2 - 0.1];
        let _ = level.spawn_item_with_motion(host, at.x, at.y, at.z, s, v, 10);
    }
}

pub(crate) fn register(r: &mut dyn Registrar) {
    let _ = SLOTS.set(20.max(cfg::largest("vaultCapacity") as u32).min(2048));
    let ty = r.block_entity_type("create:item_vault").blocks(&[VAULT]).build();
    let _ = ty;
    let key = r.block_key(VAULT);
    let _ = VAULT_KEY.set(key.clone());
    // Слоты блока; снаружи — только общий инвентарь (ниже), не слоты одного блока.
    r.block_container(
        &key,
        mod_api::ModContainer { slots: slots() as usize, faces: std::array::from_fn(|_| Vec::new()), inputs: Vec::new(), outputs: Vec::new(), menu: None },
    );
    // `block_container` добавляет игровое хранилище, которое спрашивается раньше
    // `block_capability`: общий инвентарь — до него.
    r.block_capability_before_game(&ITEMS, &key, |host, side, _state, _be| {
        let cells = group(&*host, side.level, IVec3::from_array(side.pos));
        if cells.is_empty() {
            return None;
        }
        Some(Box::new(Combined { level: side.level, cells }) as Box<dyn ResourceHandler<ItemResource>>)
    });
    let _ = r.block_part(key, Vault);
    let item = r.item_key(VAULT);
    r.item_part(item, VaultItem);
}
