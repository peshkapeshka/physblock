//! Туннели Create над ремнём: андезитовый (отделяет по одному предмету на боковые выходы) и
//! латунный (фильтры на сторонах, распределение по выходам, группы на соседних ремнях).
//!
//! Перенесено с исходного кода Create (github.com/Creators-of-Create/Create, лицензия MIT,
//! Copyright (c) The Create Team / The Creators of Create; текст — в THIRD_PARTY_NOTICES.md):
//!  * `BeltTunnelBlock` (форма и ось, окно, выживание, ключ), `BeltTunnelShapes`;
//!  * `BeltTunnelBlockEntity` (стороны и заслонки, `flap`), `TunnelFlapPacket`,
//!    `BeltTunnelRenderer` + `FlapStuffs` (заслонки);
//!  * `BeltTunnelItem` (ставится на ровный ремень, надевает на него корпус);
//!  * `BeltTunnelInteractionHandler` (предметы ремня под туннелем), заслонки на конце ремня
//!    из `BeltInventory.tick`;
//!  * `BrassTunnelBlock`, `BrassTunnelBlockEntity` (распределение, режимы, группы,
//!    синхронизация), `BrassTunnelItemHandler`, `BrassTunnelFilterSlot`, `BrassTunnelModeSlot`.
//!
//! Модели и текстуры Create не копируются: они берутся из jar Create.

use crate::cfg;
use super::*;
use mod_api::{
    HostTransaction, BlockEntityPart, BlockEntitySubmitEvent, BlockEntityTickEvent, BlockEntityTickReply, BlockEntityTicksEvent, BlockPart, Compound, Direction, InteractionResult,
    ItemResource, ItemStack, ResourceHandler, Tag, Transaction, UseWithoutItemEvent, ITEMS,
};

pub const ANDESITE: &str = "create:andesite_tunnel";
pub const BRASS: &str = "create:brass_tunnel";
pub const FLAP_MODEL: &str = "create:block/belt_tunnel/flap";
const KEY: &str = "PbTunnel";
/// `Item.ABSOLUTE_MAX_STACK_SIZE`.
const ABSOLUTE_MAX_STACK: u32 = 99;

pub(crate) fn is_tunnel(block: &str) -> bool {
    matches!(block, ANDESITE | BRASS)
}

// ───────────────────────── направления ─────────────────────────

const NORTH: IVec3 = IVec3::new(0, 0, -1);
const SOUTH: IVec3 = IVec3::new(0, 0, 1);
const WEST: IVec3 = IVec3::new(-1, 0, 0);
const EAST: IVec3 = IVec3::new(1, 0, 0);
/// `Iterate.horizontalDirections` (`Direction.from2DDataValue(0..4)`).
const HORIZONTALS: [IVec3; 4] = [SOUTH, WEST, NORTH, EAST];

/// `Direction.get3DDataValue`.
fn d3(d: IVec3) -> i32 {
    match (d.x, d.y, d.z) {
        (0, -1, 0) => 0,
        (0, 1, 0) => 1,
        (0, 0, -1) => 2,
        (0, 0, 1) => 3,
        (-1, 0, 0) => 4,
        _ => 5,
    }
}

fn from_d3(i: i32) -> IVec3 {
    match i {
        0 => IVec3::NEG_Y,
        1 => IVec3::Y,
        2 => NORTH,
        3 => SOUTH,
        4 => WEST,
        _ => EAST,
    }
}

/// Место стороны (0 — низ, 1 — верх, 2 — север, 3 — юг, 4 — запад, 5 — восток) в `FlapN` и `Filter…`.
pub(crate) fn side_index(dir: i32) -> usize {
    hidx(match dir {
        2 => NORTH,
        3 => SOUTH,
        4 => WEST,
        _ => EAST,
    })
}
fn hidx(d: IVec3) -> usize {
    HORIZONTALS.iter().position(|&h| h == d).unwrap_or(0)
}

/// `Direction.getClockWise`.
fn cw(d: IVec3) -> IVec3 {
    IVec3::new(-d.z, 0, d.x)
}

/// `Direction.getCounterClockWise`.
fn ccw(d: IVec3) -> IVec3 {
    IVec3::new(d.z, 0, -d.x)
}

/// Ось направления: 0 — X, 2 — Z.
fn axis_of_dir(d: IVec3) -> usize {
    if d.x != 0 { 0 } else { 2 }
}

/// `Direction.get(POSITIVE, axis)`.
fn positive(axis: usize) -> IVec3 {
    if axis == 0 { EAST } else { SOUTH }
}

fn is_positive(d: IVec3) -> bool {
    d.x + d.y + d.z > 0
}

fn dir(d: IVec3) -> Option<Direction> {
    transport::dir_of(d)
}

// ───────────────────────── состояние блока ─────────────────────────

fn axis_of(state: &str) -> usize {
    if kinetics::prop(state, "axis") == Some("z") { 2 } else { 0 }
}

fn shape_of(state: &str) -> &str {
    kinetics::prop(state, "shape").unwrap_or("straight")
}

/// `BeltTunnelBlock.hasWindow`.
fn has_window(state: &str) -> bool {
    matches!(shape_of(state), "window" | "closed")
}

/// `BeltTunnelBlock.isStraight`.
fn is_straight(state: &str) -> bool {
    has_window(state) || shape_of(state) == "straight"
}

/// `BeltTunnelBlock.isJunction`.
fn is_junction(state: &str) -> bool {
    matches!(shape_of(state), "cross" | "t_left" | "t_right")
}

fn with_axis_shape(state: &str, axis: usize, shape: &str) -> String {
    let s = plotsrv::with_prop(state, "axis", if axis == 0 { "x" } else { "z" });
    plotsrv::with_prop(&s, "shape", shape)
}

/// Ремень, на котором туннель может стоять (`isValidPositionForPlacement`).
fn valid_belt(below: &str) -> bool {
    kinetics::parse_belt(below).is_some_and(|b| b.slope == kinetics::Slope::Horizontal)
}

/// `BeltTunnelBlock.canSurvive`: ещё и корпус на ремне.
fn can_survive(below: &str) -> bool {
    valid_belt(below) && kinetics::parse_belt(below).is_some_and(|b| b.casing)
}

/// Есть ли у блока `DirectBeltInputBehaviour` (ремень — отдельно).
pub(crate) fn direct_input(block: &str) -> bool {
    crate::sawing::direct_input(block) || matches!(block,crate::fluids::DRAIN|crate::railway::station::ID)
}

/// `DirectBeltInputBehaviour.canInsertFromSide` по одному состоянию (не ремень).
fn static_from_side(state: &str, _side: IVec3) -> bool {
    let block = kinetics::block_of(state);
    if !direct_input(block) || block == "create:belt" {
        return false;
    }
    if transport::is_funnel(block) {
        // `FunnelBlockEntity.supportsDirectBeltInput`: обычный шлюз смотрит вверх и кладёт.
        return !transport::is_belt_funnel(block) && transport::facing_vec(state) == Some(IVec3::Y) && kinetics::prop(state, "extracting") != Some("true");
    }
    true
}

/// `BeltTunnelBlock.hasValidOutput`.
fn has_valid_output(at: &dyn Fn(IVec3) -> String, belt_pos: IVec3, side: IVec3) -> bool {
    let s = at(belt_pos + side);
    if let Some(b) = kinetics::parse_belt(&s) {
        return axis_of_dir(b.facing_vec()) == axis_of_dir(side);
    }
    static_from_side(&s, side)
}

fn extended_belt_funnel_facing(state: &str) -> Option<IVec3> {
    let (f, shape) = transport::belt_funnel_at(state)?;
    (shape == "extended").then_some(f)
}

/// `BeltTunnelBlock.canHaveWindow`.
fn can_have_window(at: &dyn Fn(IVec3) -> String, pos: IVec3, axis: usize) -> bool {
    let fw = positive(axis);
    let (s1, s2) = (at(pos + fw), at(pos - fw));
    let funnel1 = extended_belt_funnel_facing(&s1) == Some(-fw);
    let funnel2 = extended_belt_funnel_facing(&s2) == Some(fw);
    let valid1 = is_tunnel(kinetics::block_of(&s1)) || funnel1;
    let valid2 = is_tunnel(kinetics::block_of(&s2)) || funnel2;
    valid1 && valid2 && !(funnel1 && funnel2)
}

/// `BeltTunnelBlock.getTunnelState` (прочие свойства, режим латунного, — от `state`).
fn tunnel_state(at: &dyn Fn(IVec3) -> String, pos: IVec3, state: &str) -> String {
    let below = at(pos - IVec3::Y);
    let axis = kinetics::parse_belt(&below).map_or(0, |b| axis_of_dir(b.facing_vec()));
    let left = cw(positive(axis));
    let on_left = has_valid_output(at, pos - IVec3::Y, left);
    let on_right = has_valid_output(at, pos - IVec3::Y, -left);
    let mut shape = match (on_left, on_right) {
        (true, true) => "cross",
        (true, false) => "t_left",
        (false, true) => "t_right",
        _ => "straight",
    };
    if shape == "straight" && can_have_window(at, pos, axis) {
        shape = "window";
    }
    with_axis_shape(state, axis, shape)
}

/// `BeltTunnelBlockEntity.updateTunnelConnections`: (стороны, заслонки).
fn connections(at: &dyn Fn(IVec3) -> String, pos: IVec3, state: &str) -> (Vec<IVec3>, Vec<IVec3>) {
    let axis = axis_of(state);
    let shape = shape_of(state);
    let (mut sides, mut flaps) = (Vec::new(), Vec::new());
    for d in HORIZONTALS {
        if axis_of_dir(d) != axis {
            let pos_side = is_positive(d) ^ (axis_of_dir(d) == 2);
            if is_straight(state) {
                continue;
            }
            if pos_side && shape == "t_left" {
                continue;
            }
            if !pos_side && shape == "t_right" {
                continue;
            }
        }
        sides.push(d);
        let next = at(pos + d);
        if is_tunnel(kinetics::block_of(&next)) {
            continue;
        }
        if extended_belt_funnel_facing(&next) == Some(-d) {
            continue;
        }
        flaps.push(d);
    }
    (sides, flaps)
}

// ───────────────────────── состояние на сервере ─────────────────────────

#[derive(Clone, Default)]
struct Tun {
    loaded: bool,
    sides: Vec<IVec3>,
    flaps: Vec<IVec3>,
    /// Хлопки заслонок для клиентов (`TunnelFlapPacket`): счётчик и «внутрь».
    flap_n: [(i32, bool); 4],
    /// Соседние с ремнём клетки (`BeltBlock.updateShape` → `updateTunnel`).
    belt_sig: Option<String>,
    // Латунный.
    filters: [Option<ItemStack>; 4],
    connected_left: bool,
    connected_right: bool,
    entered_from: Option<IVec3>,
    /// Пришедшее с ремня: откуда (для `setStackToDistribute`).
    pending_from: Option<IVec3>,
    progress: f32,
    dist_left: i32,
    dist_right: i32,
    prev_index: i32,
    /// `distributionTargets`: [с фильтром, без].
    targets: [Vec<(IVec3, IVec3)>; 2],
    new_item: bool,
    synced: bool,
    /// Был ли предмет в слоте на прошлом тике (новый — `setStackToDistribute`).
    had_stack: bool,
    dirty: bool,
}

type Key = (String, IVec3);
static TUNNELS: LazyLock<Mutex<HashMap<Key, Tun>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

fn with_t<R>(f: impl FnOnce(&mut HashMap<Key, Tun>) -> R) -> R {
    f(&mut TUNNELS.lock().unwrap_or_else(|e| e.into_inner()))
}

fn get_t(dim: &str, pos: IVec3) -> Option<Tun> {
    with_t(|m| m.get(&(dim.to_owned(), pos)).cloned())
}

fn edit_t(dim: &str, pos: IVec3, f: impl FnOnce(&mut Tun)) {
    with_t(|m| {
        if let Some(t) = m.get_mut(&(dim.to_owned(), pos)) {
            f(t);
        }
    })
}

/// `BeltTunnelBlockEntity.flap` на сервере: клиентам — хлопок.
fn flap(dim: &str, pos: IVec3, side: IVec3, inward: bool) {
    edit_t(dim, pos, |t| {
        let e = &mut t.flap_n[hidx(side)];
        *e = (e.0.wrapping_add(1), inward);
        t.dirty = true;
    });
}

fn list_tag(v: &[IVec3]) -> Tag {
    Tag::List(v.iter().map(|&d| Tag::Int(d3(d))).collect())
}

fn list_of(c: &Compound, k: &str) -> Vec<IVec3> {
    match c.get(&k.into()) {
        Some(Tag::List(l)) => l.iter().filter_map(|t| if let Tag::Int(i) = t { Some(from_d3(*i)) } else { None }).collect(),
        _ => Vec::new(),
    }
}

fn int(c: &Compound, k: &str) -> i32 {
    match c.get(&k.into()) {
        Some(Tag::Int(i)) => *i,
        Some(Tag::Byte(b)) => *b as i32,
        _ => 0,
    }
}

fn flag(c: &Compound, k: &str) -> bool {
    int(c, k) != 0
}

fn save(host: &dyn Host, t: &Tun, axis: usize, stack: Option<&ItemStack>) -> Tag {
    let mut c = Compound::new();
    c.insert("Sides".into(), list_tag(&t.sides));
    c.insert("Flaps".into(), list_tag(&t.flaps));
    c.insert("FlapN".into(), Tag::List(t.flap_n.iter().map(|&(n, i)| Tag::Int(n.wrapping_mul(2) | i as i32)).collect()));
    for (i, f) in t.filters.iter().enumerate() {
        crate::filters::slot_save(host, &mut c, &format!("Filter{i}"), f.as_ref());
    }
    c.insert("ConnectedLeft".into(), Tag::Byte(t.connected_left as i8));
    c.insert("ConnectedRight".into(), Tag::Byte(t.connected_right as i8));
    c.insert("SyncedOutput".into(), Tag::Byte(t.synced as i8));
    if let Some(d) = t.entered_from {
        c.insert("StackEnteredFrom".into(), Tag::Int(d3(d)));
    }
    c.insert("DistributionProgress".into(), Tag::Float(t.progress.to_bits()));
    c.insert("PreviousIndex".into(), Tag::Int(t.prev_index));
    c.insert("DistanceLeft".into(), Tag::Int(t.dist_left));
    c.insert("DistanceRight".into(), Tag::Int(t.dist_right));
    for (k, list) in [("FilteredTargets", &t.targets[0]), ("Targets", &t.targets[1])] {
        c.insert(
            k.into(),
            Tag::List(
                list.iter()
                    .map(|&(p, f)| {
                        let mut e = Compound::new();
                        e.insert("Pos".into(), Tag::IntArray(vec![p.x, p.y, p.z]));
                        e.insert("Face".into(), Tag::Int(d3(f)));
                        Tag::Compound(e)
                    })
                    .collect(),
            ),
        );
    }
    // Для клиента: что распределяется и есть ли распределение.
    crate::filters::slot_save(host, &mut c, "Show", stack);
    if let Some(s) = stack {
        c.insert("ShowCount".into(), Tag::Int(s.count() as i32));
    }
    c.insert("Dist".into(), Tag::Byte(dist_of(t, axis) as i8));
    c.insert("Busy".into(), Tag::Byte((stack.is_some() || t.synced) as i8));
    Tag::Compound(c)
}

fn load(host: &dyn Host, nbt: &Compound) -> Tun {
    let mut t = Tun { loaded: true, progress: 0.0, ..Default::default() };
    let Some(Tag::Compound(c)) = nbt.get(&KEY.into()) else { return t };
    t.sides = list_of(c, "Sides");
    t.flaps = list_of(c, "Flaps");
    if let Some(Tag::List(l)) = c.get(&"FlapN".into()) {
        for (i, x) in l.iter().take(4).enumerate() {
            if let Tag::Int(v) = x {
                t.flap_n[i] = (v >> 1, v & 1 != 0);
            }
        }
    }
    for i in 0..4 {
        t.filters[i] = crate::filters::slot_load(host, c, &format!("Filter{i}"));
    }
    t.connected_left = flag(c, "ConnectedLeft");
    t.connected_right = flag(c, "ConnectedRight");
    t.synced = flag(c, "SyncedOutput");
    t.entered_from = c.get(&"StackEnteredFrom".into()).and_then(|x| if let Tag::Int(i) = x { Some(from_d3(*i)) } else { None });
    t.progress = match c.get(&"DistributionProgress".into()) {
        Some(Tag::Float(f)) => f32::from_bits(*f),
        _ => 0.0,
    };
    t.prev_index = int(c, "PreviousIndex");
    t.dist_left = int(c, "DistanceLeft");
    t.dist_right = int(c, "DistanceRight");
    for (i, k) in ["FilteredTargets", "Targets"].iter().enumerate() {
        if let Some(Tag::List(l)) = c.get(&(*k).into()) {
            for e in l {
                let Tag::Compound(e) = e else { continue };
                let Some(Tag::IntArray(p)) = e.get(&"Pos".into()) else { continue };
                if p.len() == 3 {
                    t.targets[i].push((IVec3::new(p[0], p[1], p[2]), from_d3(int(e, "Face"))));
                }
            }
        }
    }
    t
}

/// `BrassTunnelBlockEntity.hasDistributionBehaviour`.
fn dist_of(t: &Tun, axis: usize) -> bool {
    if t.flaps.is_empty() {
        return false;
    }
    if t.connected_left || t.connected_right {
        return true;
    }
    t.flaps.iter().any(|&d| axis_of_dir(d) != axis)
}

// ───────────────────────── ремень под туннелем ─────────────────────────

/// Ремень под туннелем: (куда едут предметы, скорость вращения, ход вдоль цепочки, цепочка,
/// номер сегмента).
fn belt_below(host: &dyn ServerHost, dim: &str, level: LevelRef, tpos: IVec3) -> Option<(IVec3, f64, f32, beltinv::Chain, i32)> {
    let seg = tpos - IVec3::Y;
    let (chain, idx) = beltinv::chain_of(&|p| beltinv::server_belt(host, level, p), seg)?;
    let speed = mech::speed_at(dim, chain.start);
    let b = beltinv::server_belt(host, level, seg)?;
    let mf = beltinv::movement_facing(&b, speed as f32);
    Some((mf, speed, beltinv::dir_speed(&chain.belt, speed as f32), chain, idx))
}

/// `DirectBeltInputBehaviour` у `pos` и `canInsertFromSide(side)` (`side` — куда едет предмет).
pub(crate) fn can_from_side(host: &dyn ServerHost, dim: &str, level: LevelRef, pos: IVec3, side: IVec3) -> Option<bool> {
    let s = transport::state_at(host, level, pos);
    let block = kinetics::block_of(&s);
    if block == "create:belt" {
        // `BeltBlockEntity.canInsertFrom`.
        let b = kinetics::parse_belt(&s)?;
        if matches!(b.slope, kinetics::Slope::Sideways | kinetics::Slope::Vertical) {
            return Some(false);
        }
        let (chain, _) = beltinv::chain_of(&|p| beltinv::server_belt(host, level, p), pos)?;
        let speed = mech::speed_at(dim, chain.start);
        if speed == 0.0 {
            return Some(false);
        }
        return Some(beltinv::movement_facing(&b, speed as f32) != -side);
    }
    if !direct_input(block) {
        return None;
    }
    Some(static_from_side(&s, side) && crate::chute::direct(host, level, pos))
}

/// `DirectBeltInputBehaviour.handleInsertion`: что не принял (None — всё).
pub(crate) fn handle_insertion(host: &mut dyn ServerHost, dim: &str, level: LevelRef, pos: IVec3, side: IVec3, stack: &ItemStack, simulate: bool) -> Option<ItemStack> {
    let s = transport::state_at(&*host, level, pos);
    let block = kinetics::block_of(&s).to_owned();
    if block == "create:belt" {
        let ok = if simulate { beltinv::can_offer(&*host, dim, level, pos, side, stack) } else { beltinv::offer(&*host, dim, level, pos, side, stack) };
        return if ok { None } else { Some(stack.clone()) };
    }
    if block == crate::logistics::DEPOT {
        if simulate {
            return if crate::logistics::depot_free(dim, pos) { None } else { Some(stack.clone()) };
        }
        return if crate::logistics::give(dim, pos, stack.clone(), side) { None } else { Some(stack.clone()) };
    }
    if block == crate::fluids::DRAIN {
        if simulate {
            return if crate::fluids::drain_free(dim, pos) { None } else { Some(stack.clone()) };
        }
        return crate::fluids::drain_insert(&*host, dim, pos, stack.clone(), side);
    }
    if simulate {
        let n = transport::accepts(host, level, pos, dir(-side), stack);
        return if n >= stack.count() { None } else { stack.clone().shrink(n) };
    }
    transport::insert_at(host, level, pos, dir(-side), stack.clone())
}

/// `BlockHelper.hasBlockSolidSide(state, level, pos, face)`.
fn solid_side(host: &dyn Host, level: LevelRef, pos: IVec3, face: IVec3) -> bool {
    mech::cell_boxes(host, level, pos).is_some_and(|b| beltinv::face_solid(&b, face))
}

// ───────────────────────── предметы ремня (`BeltTunnelInteractionHandler`) ─────────────────────────

/// Выход андезитового туннеля вбок: что за блок и сколько он примет из каждого предмета.
struct SideOut {
    d: IVec3,
    pos: IVec3,
    /// None — нет `DirectBeltInputBehaviour`.
    from_side: Option<bool>,
    kind: OutKind,
    accepts: HashMap<u32, u32>,
    used: u32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum OutKind {
    Belt,
    Depot,
    Drain,
    Other,
}

struct OnBelt {
    seg: i32,
    pos: IVec3,
    brass: bool,
    state: String,
    flaps: Vec<IVec3>,
    outs: Vec<SideOut>,
    /// Латунный: фильтры сторон, есть ли распределение, свободен ли (`canTakeItems`).
    filters: [Option<ItemStack>; 4],
    dist: bool,
    has_stack: bool,
    synced: bool,
}

/// Туннели над цепочкой ремня на один её тик: что нужно изменяемому миру — заранее.
pub(crate) struct BeltTunnels {
    list: Vec<OnBelt>,
    movement: IVec3,
    horizontal: bool,
    dim: String,
    /// Что положить в хранилища по бокам (после хода): (куда, откуда едет, предмет).
    inserts: Vec<(IVec3, IVec3, ItemStack)>,
    /// Забранное латунными туннелями: (туннель, предмет, откуда пришёл).
    takes: Vec<(IVec3, ItemStack, IVec3)>,
    /// Заслонки: (номер сегмента, сторона, внутрь).
    flaps: Vec<(i32, IVec3, bool)>,
    /// Туннели, через которые прошли предметы (`AccumulatedItemCountDisplaySource.itemReceived`).
    received: Vec<(IVec3, i32)>,
    chain: beltinv::Chain,
}

pub(crate) fn belt_tunnels(host: &mut dyn ServerHost, dim: &str, level: LevelRef, chain: &beltinv::Chain, movement: IVec3, items: &[beltinv::Item<ItemStack>]) -> BeltTunnels {
    let mut list = Vec::new();
    let horizontal = chain.belt.slope == kinetics::Slope::Horizontal;
    for seg in -1..=chain.len {
        let pos = beltinv::position_for_offset(chain, seg) + IVec3::Y;
        let state = transport::state_at(&*host, level, pos);
        let block = kinetics::block_of(&state);
        if !is_tunnel(block) {
            continue;
        }
        let brass = block == BRASS;
        let t = get_t(dim, pos).unwrap_or_default();
        let axis = axis_of(&state);
        let mut outs = Vec::new();
        // Андезитовая развилка вдоль хода (`isJunction`, ось хода — ось туннеля).
        if !brass && horizontal && is_junction(&state) && axis_of_dir(movement) == axis {
            for d in HORIZONTALS {
                if axis_of_dir(d) == axis || !t.flaps.contains(&d) {
                    continue;
                }
                let out = pos - IVec3::Y + d;
                let from_side = can_from_side(&*host, dim, level, out, d);
                let ob = kinetics::block_of(&transport::state_at(&*host, level, out)).to_owned();
                let kind = match ob.as_str() {
                    "create:belt" => OutKind::Belt,
                    crate::logistics::DEPOT => OutKind::Depot,
                    crate::fluids::DRAIN => OutKind::Drain,
                    _ => OutKind::Other,
                };
                let mut accepts = HashMap::new();
                if kind == OutKind::Other && from_side == Some(true) {
                    for it in items.iter().filter(|it| it.data.count() > 1) {
                        accepts.insert(it.uid, transport::accepts(host, level, out, dir(-d), &it.data));
                    }
                }
                outs.push(SideOut { d, pos: out, from_side, kind, accepts, used: 0 });
            }
        }
        let has_stack = brass && host.block_entity(level, pos.to_array()).and_then(|b| b.item_slot(&*host, 0).ok().flatten()).is_some();
        list.push(OnBelt {
            seg,
            pos,
            brass,
            dist: brass && t.loaded && dist_of(&t, axis),
            filters: t.filters.clone(),
            flaps: t.flaps.clone(),
            has_stack,
            synced: t.synced,
            state,
            outs,
        });
    }
    BeltTunnels { list, movement, horizontal, dim: dim.to_owned(), inserts: Vec::new(), takes: Vec::new(), flaps: Vec::new(), received: Vec::new(), chain: *chain }
}

impl BeltTunnels {
    /// `BrassTunnelBlockEntity.canInsert(side, stack)`.
    fn can_insert(host: &dyn ServerHost, level: LevelRef, t: &OnBelt, side: IVec3, stack: &ItemStack) -> bool {
        if !crate::filters::test(host, level, t.filters[hidx(side)].as_ref(), stack) {
            return false;
        }
        if !t.dist {
            return true;
        }
        !t.has_stack
    }

    /// `flapTunnelsAndCheckIfStuck` (сервер). `belt_in` кладёт на ремень сбоку.
    pub(crate) fn check(
        &mut self,
        host: &dyn ServerHost,
        level: LevelRef,
        it: &mut beltinv::Item<ItemStack>,
        next: f32,
        positive: bool,
        belt_in: &dyn Fn(IVec3, IVec3, &ItemStack) -> bool,
    ) -> beltinv::FunnelHit {
        use beltinv::FunnelHit;
        if self.list.is_empty() {
            return FunnelHit::Pass;
        }
        let current = it.pos as i32;
        let mut upcoming = next as i32;
        if !positive && next == 0.0 {
            upcoming = -1;
        }
        if current == upcoming {
            return FunnelHit::Pass;
        }
        let mf = self.movement;
        // `stuckAtTunnel`: латунный туннель впереди не пускает.
        if let Some(t) = self.list.iter().find(|t| t.seg == upcoming && t.brass)
            && !Self::can_insert(host, level, t, -mf, &it.data)
        {
            it.pos = current as f32 + if positive { 0.99 } else { 0.01 };
            return FunnelHit::Stop;
        }
        let mut removed = false;
        let horizontal = self.horizontal;
        let transferred = it.data.count() as i32;
        let next_tunnel = self.list.iter().find(|t| t.seg == upcoming).filter(|_| horizontal).map(|t| t.pos);
        if let Some(t) = self.list.iter_mut().find(|t| t.seg == upcoming).filter(|_| horizontal) {
            if t.brass {
                if t.dist {
                    if t.has_stack || t.synced {
                        return FunnelHit::Stop;
                    }
                    self.takes.push((t.pos, it.data.clone(), -mf));
                    t.has_stack = true;
                    removed = true;
                }
            } else if it.data.count() > 1 && is_junction(&t.state) && axis_of_dir(mf) == axis_of(&t.state) {
                let pos = t.pos;
                for o in t.outs.iter_mut() {
                    let Some(from_side) = o.from_side else { continue };
                    if !from_side {
                        continue;
                    }
                    let mut one = it.data.clone();
                    if one.set_count(1).is_err() {
                        return FunnelHit::Stop;
                    }
                    let ok = match o.kind {
                        OutKind::Belt => belt_in(o.pos, o.d, &one),
                        OutKind::Depot => crate::logistics::give(&self.dim, o.pos, one.clone(), o.d),
                        OutKind::Drain => crate::fluids::drain_insert(host, &self.dim, o.pos, one.clone(), o.d).is_none(),
                        OutKind::Other => {
                            let room = o.accepts.get(&it.uid).copied().unwrap_or(0);
                            if o.used < room {
                                o.used += 1;
                                self.inserts.push((o.pos, o.d, one.clone()));
                                true
                            } else {
                                false
                            }
                        }
                    };
                    if !ok {
                        return FunnelHit::Stop;
                    }
                    self.flaps.push((upcoming, o.d, false));
                    let Some(rest) = it.data.clone().shrink(1) else { break };
                    it.data = rest;
                    if it.data.count() <= 1 {
                        break;
                    }
                }
                let _ = pos;
            }
        }
        self.flaps.push((current, mf, false));
        self.flaps.push((upcoming, -mf, true));
        if let Some(p) = next_tunnel {
            self.received.push((p, transferred));
        }
        if removed { FunnelHit::Gone } else { FunnelHit::Pass }
    }

    /// Предмет ушёл с конца ремня (`BeltInventory.tick`: `flapTunnel(lastOffset, ...)`).
    pub(crate) fn ended(&mut self, positive: bool) {
        let last = if positive { self.chain.len - 1 } else { 0 };
        self.flaps.push((last, self.movement, false));
    }

    /// После хода: положить отделённое в хранилища, отдать латунным туннелям, хлопнуть.
    pub(crate) fn finish(self, host: &mut dyn ServerHost, level: LevelRef) {
        for (p, n) in &self.received {
            crate::displaylink::item_received(&*host, &self.dim, level, *p, *n);
        }
        for (pos, d, stack) in self.inserts {
            if let Some(rest) = transport::insert_at(host, level, pos, dir(-d), stack) {
                let at = pos.as_dvec3() + 0.5;
                let _ = level.spawn_item(host, at.x, at.y, at.z, rest, 10);
            }
        }
        for (pos, stack, from) in self.takes {
            let Some(be) = host.block_entity(level, pos.to_array()) else { continue };
            let ok = host.transaction(|h, tx| be.set_item_slot(h, tx, 0, Some(stack.clone())).map_err(|_| ())).is_ok();
            if ok {
                edit_t(&self.dim, pos, |t| t.pending_from = Some(from));
            } else {
                let at = pos.as_dvec3() + 0.5;
                let _ = level.spawn_item(host, at.x, at.y, at.z, stack, 10);
            }
        }
        // `getTunnelOnSegment`: только над ровным ремнём.
        if self.horizontal {
            for (seg, side, inward) in self.flaps {
                let pos = beltinv::position_for_offset(&self.chain, seg) + IVec3::Y;
                if self.list.iter().any(|t| t.pos == pos) {
                    flap(&self.dim, pos, side, inward);
                }
            }
        }
    }
}

// ───────────────────────── блок-сущность ─────────────────────────

struct Tunnel;

fn at_fn<'a>(host: &'a dyn Host, level: LevelRef) -> impl Fn(IVec3) -> String + 'a {
    move |p| transport::state_at(host, level, p)
}

/// Подпись соседей ремня под туннелем: сменилась — `updateTunnel`.
fn belt_sig(at: &dyn Fn(IVec3) -> String, pos: IVec3) -> String {
    let b = pos - IVec3::Y;
    let mut s = at(b);
    for d in HORIZONTALS {
        s.push('|');
        s.push_str(&at(b + d));
    }
    s
}

/// `BrassTunnelBlockEntity.getAdjacent`.
fn adjacent(at: &dyn Fn(IVec3) -> String, pos: IVec3, state: &str, left: bool) -> Option<(IVec3, String)> {
    if kinetics::block_of(state) != BRASS {
        return None;
    }
    let axis = axis_of(state);
    let base = positive(axis);
    let d = if left { ccw(base) } else { cw(base) };
    let q = pos + d;
    let s = at(q);
    (kinetics::block_of(&s) == BRASS && axis_of(&s) == axis).then_some((q, s))
}

/// Заслонки туннеля в `pos` (из мира).
fn flaps_at(at: &dyn Fn(IVec3) -> String, pos: IVec3, state: &str) -> Vec<IVec3> {
    connections(at, pos, state).1
}

/// `determineIfConnected`.
fn connected(at: &dyn Fn(IVec3) -> String, pos: IVec3, state: &str, flaps: &[IVec3], left: bool) -> bool {
    if flaps.is_empty() {
        return false;
    }
    adjacent(at, pos, state, left).is_some_and(|(q, s)| !flaps_at(at, q, &s).is_empty())
}

/// Слот латунного туннеля (`stackToDistribute`) у другой блок-сущности.
fn stack_of(host: &dyn Host, level: LevelRef, pos: IVec3) -> Option<ItemStack> {
    host.block_entity(level, pos.to_array()).and_then(|b| b.item_slot(host, 0).ok().flatten())
}

fn set_stack_of(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, stack: Option<ItemStack>) {
    let Some(be) = host.block_entity(level, pos.to_array()) else { return };
    let _ = host.transaction(|h, tx| be.set_item_slot(h, tx, 0, stack.clone()).map_err(|_| ()));
}

/// Режим распределения (`SelectionMode`) из состояния.
fn mode(state: &str) -> &str {
    kinetics::prop(state, "mode").unwrap_or("split")
}

/// Цель распределения: туннель группы и его выход.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Target {
    tunnel: IVec3,
    side: IVec3,
}

struct Brass<'a> {
    dim: &'a str,
    level: LevelRef,
    /// Свой туннель: в тике его блок-сущность не читается, слот и данные — здесь.
    me: IVec3,
    own_stack: &'a mut Option<ItemStack>,
    own: &'a mut Tun,
}

impl Brass<'_> {
    fn stack(&self, host: &dyn Host, pos: IVec3) -> Option<ItemStack> {
        if pos == self.me { self.own_stack.clone() } else { stack_of(host, self.level, pos) }
    }

    fn tun(&self, pos: IVec3) -> Tun {
        if pos == self.me { self.own.clone() } else { get_t(self.dim, pos).unwrap_or_default() }
    }

    fn flap(&mut self, pos: IVec3, side: IVec3, inward: bool) {
        if pos == self.me {
            let e = &mut self.own.flap_n[hidx(side)];
            *e = (e.0.wrapping_add(1), inward);
            self.own.dirty = true;
        } else {
            flap(self.dim, pos, side, inward);
        }
    }

    /// `testFlapFilter`: свой фильтр стороны, а без него — фильтр соседнего блока.
    fn test_flap_filter(&self, host: &dyn ServerHost, tunnel: IVec3, side: IVec3, stack: &ItemStack) -> bool {
        let t = self.tun(tunnel);
        match &t.filters[hidx(side)] {
            Some(f) => crate::filters::test(host, self.level, Some(f), stack),
            None => match adjacent_filter(host, self.level, tunnel + side) {
                None => true,
                Some(f) => crate::filters::test(host, self.level, f.as_ref(), stack),
            },
        }
    }

    /// `flapFilterEmpty`.
    fn flap_filter_empty(&self, host: &dyn ServerHost, tunnel: IVec3, side: IVec3) -> bool {
        let t = self.tun(tunnel);
        match &t.filters[hidx(side)] {
            Some(_) => false,
            None => adjacent_filter(host, self.level, tunnel + side).is_none_or(|f| f.is_none()),
        }
    }

    /// `insertIntoTunnel`: None — нельзя; Some(остаток).
    fn insert_into(&mut self, host: &mut dyn ServerHost, tunnel: IVec3, side: IVec3, stack: &ItemStack, simulate: bool) -> Option<Option<ItemStack>> {
        if !self.test_flap_filter(&*host, tunnel, side, stack) {
            return None;
        }
        let (mf, _, ds, chain, idx) = belt_below(&*host, self.dim, self.level, tunnel)?;
        let offset = tunnel - IVec3::Y + side;
        if let Some(from_side) = can_from_side(&*host, self.dim, self.level, offset, side) {
            if !from_side {
                return None;
            }
            let rest = handle_insertion(host, self.dim, self.level, offset, side, stack, simulate);
            if rest.is_none() && !simulate {
                self.flap(tunnel, side, false);
            }
            return Some(rest);
        }
        if side == mf && !solid_side(&*host, self.level, offset, -side) {
            if !simulate {
                self.flap(tunnel, side, true);
                let speed = ds.abs().max(1.0 / 8.0) as f64;
                let add = if ds > 0.0 { 1.0 } else { 0.0 };
                let out = beltinv::vector_for_offset(&chain, idx as f32 + add);
                let motion = side.as_dvec3() * speed + DVec3::new(0.0, 1.0 / 8.0, 0.0);
                let _ = self.level.spawn_item_with_motion(host, out.x, out.y + 6.0 / 16.0, out.z, stack.clone(), motion.to_array(), 10);
            }
            return Some(None);
        }
        None
    }

    /// `addValidOutputsOf`.
    fn add_valid_outputs_of(&self, host: &dyn ServerHost, at: &dyn Fn(IVec3) -> String, tunnel: IVec3, out: &mut Vec<Target>, sync_set: &mut Vec<IVec3>) {
        if !sync_set.contains(&tunnel) {
            sync_set.push(tunnel);
        }
        let Some((mf, speed, ..)) = belt_below(host, self.dim, self.level, tunnel) else { return };
        let t = self.tun(tunnel);
        let prioritize_sides = tunnel == self.me;
        for side_pass in [true, false] {
            if !prioritize_sides && side_pass {
                continue;
            }
            for d in HORIZONTALS {
                if d == mf && speed == 0.0 {
                    continue;
                }
                if prioritize_sides && side_pass == (axis_of_dir(d) == axis_of_dir(mf)) {
                    continue;
                }
                if d == -mf || !t.sides.contains(&d) {
                    continue;
                }
                let offset = tunnel - IVec3::Y + d;
                // Шлюз на соседнем ремне, тянущий оттуда, — не выход.
                if let Some((f, shape)) = transport::belt_funnel_at(&at(offset + IVec3::Y))
                    && shape == "pulling"
                    && f == d
                {
                    continue;
                }
                match can_from_side(host, self.dim, self.level, offset, d) {
                    None => {
                        if d == mf && !solid_side(host, self.level, offset, -d) {
                            out.push(Target { tunnel, side: d });
                        }
                    }
                    Some(true) => out.push(Target { tunnel, side: d }),
                    Some(false) => {}
                }
            }
        }
    }

    /// `gatherValidOutputs`.
    fn gather(&self, host: &dyn ServerHost, at: &dyn Fn(IVec3) -> String, state: &str, sync_set: &mut Vec<IVec3>) -> Option<Vec<Target>> {
        let mut out = Vec::new();
        self.add_valid_outputs_of(host, at, self.me, &mut out, sync_set);
        for left in [true, false] {
            let (mut p, mut s) = (self.me, state.to_owned());
            for _ in 0..64 {
                let Some((q, qs)) = adjacent(at, p, &s, left) else { break };
                if host.block_entity(self.level, q.to_array()).is_none() {
                    return None;
                }
                self.add_valid_outputs_of(host, at, q, &mut out, sync_set);
                (p, s) = (q, qs);
            }
        }
        if !self.own.synced && mode(state) == "synchronize" {
            return None;
        }
        Some(out)
    }

    /// `distribute`.
    fn distribute(&mut self, host: &mut dyn ServerHost, state: &str, valid: &[Target]) {
        let n = valid.len();
        if n == 0 {
            return;
        }
        let Some(stack) = self.own_stack.clone() else { return };
        let mut distributed: HashMap<usize, ItemStack> = HashMap::new();
        let mut order: Vec<usize> = Vec::new();
        let mut full: HashSet<usize> = HashSet::new();
        let m = mode(state);
        let mut index_start = (self.own.prev_index.rem_euclid(n as i32)) as usize;
        let force = matches!(m, "forced_round_robin" | "forced_split");
        let split = matches!(m, "forced_split" | "split");
        let robin = matches!(m, "forced_round_robin" | "round_robin");
        if m == "randomize" {
            index_start = ((crate::fx::rand() * n as f64) as usize).min(n - 1);
        }
        if matches!(m, "prefer_nearest" | "synchronize") {
            index_start = 0;
        }
        let mut to_distribute = stack.count() as i32;
        'again: for distribute_again in [true, false] {
            let mut this_cycle = to_distribute;
            let mut remaining = n as i32;
            let mut leftovers = 0;
            for simulate in [true, false] {
                if remaining == 0 {
                    break;
                }
                leftovers = 0;
                let mut index = index_start;
                let stack_size = to_distribute;
                let split_size = stack_size / remaining;
                let mut split_rem = stack_size % remaining;
                let mut visited = 0;
                this_cycle = to_distribute;
                if !(force || split) && simulate {
                    continue;
                }
                while visited < n {
                    let target = valid[index];
                    let key = index;
                    index = (index + 1) % n;
                    visited += 1;
                    if full.contains(&key) {
                        if split && simulate {
                            remaining -= 1;
                        }
                        continue;
                    }
                    let count = if split { split_size + if split_rem > 0 { 1 } else { 0 } } else { stack_size };
                    let increased = distributed.get(&key).map(|s| s.count() as i32);
                    let total = count + increased.unwrap_or(0);
                    let Some(to_output) = with_count(&stack, total) else {
                        // Пустой выход: как `remainder.getCount() == count` при нуле.
                        if force {
                            return;
                        }
                        if split && simulate {
                            remaining -= 1;
                        }
                        if !simulate {
                            full.insert(key);
                        }
                        if robin {
                            break;
                        }
                        continue;
                    };
                    let rest = self.insert_into(host, target.tunnel, target.side, &to_output, true);
                    let rest_n = rest.as_ref().map(|r| r.as_ref().map_or(0, |s| s.count() as i32));
                    let failed_n = if increased.is_some() { count + 1 } else { count };
                    if rest_n.is_none() || rest_n == Some(failed_n) {
                        if force {
                            return;
                        }
                        if split && simulate {
                            remaining -= 1;
                        }
                        if !simulate {
                            full.insert(key);
                        }
                        if robin {
                            break;
                        }
                        continue;
                    } else if rest_n.unwrap_or(0) > 0 && !simulate {
                        full.insert(key);
                    }
                    let rest_n = rest_n.unwrap_or(0);
                    if !simulate {
                        if let Some(s) = with_count(&stack, total - rest_n) {
                            if !distributed.contains_key(&key) {
                                order.push(key);
                            }
                            distributed.insert(key, s);
                        } else {
                            distributed.remove(&key);
                        }
                    }
                    leftovers += rest_n;
                    this_cycle -= count;
                    if this_cycle <= 0 {
                        break;
                    }
                    split_rem -= 1;
                    if !split {
                        break;
                    }
                }
            }
            to_distribute = this_cycle.max(0) + leftovers;
            if leftovers == 0 && distribute_again {
                break 'again;
            }
            if !split {
                break;
            }
        }
        let mut failed = 0;
        for key in order {
            let Some(s) = distributed.get(&key).cloned() else { continue };
            let t = valid[key];
            failed += match self.insert_into(host, t.tunnel, t.side, &s, false) {
                Some(Some(r)) => r.count() as i32,
                Some(None) => 0,
                None => s.count() as i32,
            };
        }
        to_distribute += failed;
        *self.own_stack = with_count(&stack, to_distribute);
        if self.own_stack.is_none() {
            self.own.entered_from = None;
        }
        self.own.prev_index = (self.own.prev_index + 1) % n as i32;
        self.own.dirty = true;
    }
}

fn with_count(stack: &ItemStack, n: i32) -> Option<ItemStack> {
    if n <= 0 {
        return None;
    }
    let mut s = stack.clone();
    s.set_count(n as u32).ok()?;
    Some(s)
}

/// Фильтр соседнего блока (`FilteringBehaviour`): None — у блока его нет; Some(None) — пустой.
fn adjacent_filter(host: &dyn Host, level: LevelRef, pos: IVec3) -> Option<Option<ItemStack>> {
    let s = transport::state_at(host, level, pos);
    let block = kinetics::block_of(&s);
    let data = || host.block_entity(level, pos.to_array()).and_then(|b| b.data(host)).unwrap_or_default();
    if transport::is_funnel(block) && transport::is_brass(block) {
        return Some(transport::funnel_filter_stack(host, &data()));
    }
    if block == transport::SMART_CHUTE {
        return Some(transport::smart_filter(host, &data()).filter);
    }
    None
}

/// Тик блок-сущности туннеля. Истина — данные изменились.
fn be_tick(host: &mut dyn ServerHost, dim: &str, level: LevelRef, pos: IVec3, state: &str, e: &mut BlockEntityTickEvent<'_>) -> bool {
    let mut t = with_t(|m| m.remove(&(dim.to_owned(), pos))).unwrap_or_default();
    if !t.loaded {
        t = load(&*host, &e.entity.nbt);
        t.had_stack = e.entity.items.first().is_some_and(|s| s.is_some());
        t.dirty = true;
    }
    let brass = kinetics::block_of(state) == BRASS;
    let hs: &dyn ServerHost = &*host;
    let at = at_fn(hs, level);
    // `neighborChanged` снизу: без ремня с корпусом туннель ломается.
    if !can_survive(&at(pos - IVec3::Y)) {
        drop(at);
        if brass && let Some(s) = e.entity.items.first().cloned().flatten() {
            let c = pos.as_dvec3() + 0.5;
            let _ = level.spawn_item(host, c.x, c.y, c.z, s, 10);
            e.entity.items[0] = None;
        }
        let _ = level.destroy_block(host, pos.to_array(), true, None, true);
        return true;
    }
    // `BeltBlock.updateShape` (бок ремня) → `updateTunnel`.
    let sig = belt_sig(&at, pos);
    if t.belt_sig.as_ref().is_some_and(|s| *s != sig) {
        let new = tunnel_state(&at, pos, state);
        t.belt_sig = Some(sig);
        if new != state {
            drop(at);
            with_t(|m| m.insert((dim.to_owned(), pos), t));
            create::set_state_pub(host, dim, pos.to_array(), &new);
            return false;
        }
    } else {
        t.belt_sig = Some(sig);
    }
    // `updateTunnelConnections` (при каждой смене соседей) — то же, что пересчитать сейчас.
    let (sides, flaps) = connections(&at, pos, state);
    if sides != t.sides || flaps != t.flaps {
        t.sides = sides;
        t.flaps = flaps;
        t.dirty = true;
    }
    let mut push_mode: Vec<IVec3> = Vec::new();
    if brass {
        for left in [true, false] {
            let now = connected(&at, pos, state, &t.flaps, left);
            let was = if left { t.connected_left } else { t.connected_right };
            if now != was {
                if left {
                    t.connected_left = now;
                } else {
                    t.connected_right = now;
                }
                t.dirty = true;
                // Соседу — свой режим (`adjacent.selectionMode.setValue`).
                if let Some((q, _)) = adjacent(&at, pos, state, left) {
                    push_mode.push(q);
                }
            }
        }
        // Фильтры только на сторонах (`isValidFaceForFilter`).
        for (i, d) in HORIZONTALS.iter().enumerate() {
            if !t.sides.contains(d) && t.filters[i].is_some() {
                // Фильтр стороны, которой больше нет, остаётся в Create; здесь тоже.
            }
        }
    }
    drop(at);
    for q in push_mode {
        let qs = transport::state_at(&*host, level, q);
        let m = mode(state).to_owned();
        if mode(&qs) != m {
            create::set_state_pub(host, dim, q.to_array(), &plotsrv::with_prop(&qs, "mode", &m));
        }
    }
    let mut stack = if brass { e.entity.items.first().cloned().flatten() } else { None };
    if brass {
        brass_tick(host, dim, level, pos, state, &mut t, &mut stack);
        let before = e.entity.items.first().cloned().flatten();
        if before.as_ref().map(|s| (s.count(), s.item())) != stack.as_ref().map(|s| (s.count(), s.item())) {
            if e.entity.items.is_empty() {
                e.entity.items.push(None);
            }
            e.entity.items[0] = stack.clone();
            t.dirty = true;
        }
    }
    let changed = t.dirty;
    if t.dirty {
        t.dirty = false;
        e.entity.nbt.insert(KEY.into(), save(&*host, &t, axis_of(state), stack.as_ref()));
        host.block_entity_sync(pos.to_array());
    }
    with_t(|m| m.insert((dim.to_owned(), pos), t));
    changed
}

/// `BrassTunnelBlockEntity.tick` (сервер).
fn brass_tick(host: &mut dyn ServerHost, dim: &str, level: LevelRef, pos: IVec3, state: &str, t: &mut Tun, stack: &mut Option<ItemStack>) {
    // Новый предмет в слоте — `setStackToDistribute` (с ремня — откуда пришёл).
    let has = stack.is_some();
    if has != t.had_stack {
        t.had_stack = has;
        t.entered_from = if has { t.pending_from.take() } else { None };
        t.progress = -1.0;
        if has {
            t.new_item = true;
        }
        t.dirty = true;
    }
    if t.progress > 0.0 {
        t.progress -= 1.0;
    }
    let Some((_, speed, ..)) = belt_below(&*host, dim, level, pos) else { return };
    if speed == 0.0 {
        return;
    }
    if stack.is_none() && !t.synced {
        return;
    }
    let mut b = Brass { dim, level, me: pos, own_stack: stack, own: t };
    if b.own.progress == -1.0 {
        b.own.targets = [Vec::new(), Vec::new()];
        b.own.dist_left = 0;
        b.own.dist_right = 0;
        let mut sync_set: Vec<IVec3> = Vec::new();
        let valid = {
            let hs: &dyn ServerHost = &*host;
            let at = at_fn(hs, level);
            b.gather(hs, &at, state, &mut sync_set)
        };
        if mode(state) == "synchronize" {
            let (mut all_empty, mut all_full) = (true, true);
            for &q in &sync_set {
                let has = b.stack(&*host, q).is_some();
                all_empty &= !has;
                all_full &= has;
            }
            let notify = !all_empty;
            if all_full || all_empty {
                for &q in &sync_set {
                    if q == pos {
                        if b.own.synced != notify {
                            b.own.synced = notify;
                            b.own.dirty = true;
                        }
                    } else {
                        edit_t(dim, q, |o| {
                            if o.synced != notify {
                                o.synced = notify;
                                o.dirty = true;
                            }
                        });
                    }
                }
            }
        }
        let Some(valid) = valid else { return };
        let Some(st) = b.own_stack.clone() else { return };
        for target in valid {
            if b.insert_into(host, target.tunnel, target.side, &st, true).is_none() {
                continue;
            }
            let filtered = !b.flap_filter_empty(&*host, target.tunnel, target.side);
            b.own.targets[if filtered { 0 } else { 1 }].push((target.tunnel, target.side));
            let distance = target.tunnel.x + target.tunnel.z - pos.x - pos.z;
            if distance < 0 {
                b.own.dist_left = b.own.dist_left.max(-distance);
            } else {
                b.own.dist_right = b.own.dist_right.max(distance);
            }
        }
        if b.own.targets[0].is_empty() && b.own.targets[1].is_empty() {
            return;
        }
        if b.own.new_item {
            b.own.new_item = false;
            b.own.progress = 2.0;
        } else {
            if mode(state) != "synchronize" || b.own.synced {
                b.own.progress = cfg::BRASS_TUNNEL_TIMER.get() as f32;
                b.own.dirty = true;
            }
            return;
        }
    }
    if b.own.progress != 0.0 {
        return;
    }
    for list in 0..2 {
        if b.own_stack.is_none() {
            continue;
        }
        let mut valid = Vec::new();
        for &(tp, out) in &b.own.targets[list].clone() {
            if tp == pos && Some(out) == b.own.entered_from {
                continue;
            }
            if kinetics::block_of(&transport::state_at(&*host, level, tp)) != BRASS {
                continue;
            }
            valid.push(Target { tunnel: tp, side: out });
        }
        b.distribute(host, state, &valid);
        b.own.progress = -1.0;
    }
}

/// `BrassTunnelBlockEntity.grabAllStacksOfGroup`.
fn grab_group(host: &mut dyn ServerHost, dim: &str, level: LevelRef, pos: IVec3, state: &str, simulate: bool) -> Option<Vec<ItemStack>> {
    let mut list = Vec::new();
    if let Some(own) = stack_of(&*host, level, pos) {
        list.push(own);
        if !simulate {
            set_stack_of(host, level, pos, None);
        }
    }
    for left in [true, false] {
        let (mut p, mut s) = (pos, state.to_owned());
        for _ in 0..64 {
            let next = {
                let hs: &dyn ServerHost = &*host;
                adjacent(&at_fn(hs, level), p, &s, left)
            };
            let Some((q, qs)) = next else { break };
            if host.block_entity(level, q.to_array()).is_none() {
                return None;
            }
            if let Some(other) = stack_of(&*host, level, q) {
                list.push(other);
                if !simulate {
                    set_stack_of(host, level, q, None);
                }
            }
            (p, s) = (q, qs);
        }
    }
    let _ = dim;
    Some(list)
}

#[mod_api::horizon_part]
impl BlockEntityPart for Tunnel {
    fn block_entity_ticks(&self, _host: &dyn Host, e: &mut BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut BlockEntityTickEvent<'_>) {
        *e.reply = BlockEntityTickReply::Unchanged;
        let dim = host.dimension().to_owned();
        let Some(level) = level_of(&*host, &dim) else { return };
        let pos = IVec3::from_array(e.pos);
        let state = transport::state_at(&*host, level, pos);
        if !is_tunnel(kinetics::block_of(&state)) {
            return;
        }
        if be_tick(host, &dim, level, pos, &state, e) {
            *e.reply = BlockEntityTickReply::Changed;
        }
    }

    fn block_entity_update_tag(&self, e: &mut mod_api::BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let t = e.entity.nbt.get(&KEY.into())?.clone();
        let mut c = Compound::new();
        c.insert(KEY.into(), t);
        Some(c)
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut BlockEntitySubmitEvent<'_>) {
        render(host, e);
    }
}

#[mod_api::horizon_part]
impl BlockPart for Tunnel {
    /// `getStateForPlacement` + `BeltTunnelItem.canPlace` (ровный ремень под ним).
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<mod_api::BlockState>> {
        let s = level.state_string(e.state)?;
        if !is_tunnel(kinetics::block_of(&s)) {
            return None;
        }
        let p = e.context.pos;
        let pos = IVec3::new(p.x, p.y, p.z);
        let at = |q: IVec3| level.block_state(q.to_array()).and_then(|b| level.state_string(b)).unwrap_or_default();
        if !valid_belt(&at(pos - IVec3::Y)) {
            return Some(None);
        }
        Some(level.block_state_id(&tunnel_state(&at, pos, &s)))
    }

    /// `BeltTunnelBlock.updateShape` (соединения пересчитывает тик блок-сущности).
    fn update_shape(&self, level: &mut dyn mod_api::LevelTicksHost, e: &mut mod_api::UpdateShapeEvent) -> Option<mod_api::BlockState> {
        if matches!(e.direction, Direction::Up | Direction::Down) {
            return None;
        }
        let s = level.state_string(e.state)?;
        if !is_tunnel(kinetics::block_of(&s)) {
            return None;
        }
        let pos = IVec3::new(e.pos.x, e.pos.y, e.pos.z);
        let at = |q: IVec3| level.block_state(q.to_array()).and_then(|b| level.state_string(b)).unwrap_or_default();
        let new = tunnel_state(&at, pos, &s);
        if axis_of(&new) == axis_of(&s) && has_window(&new) == has_window(&s) {
            return None;
        }
        level.block_state_id(&new)
    }

    /// `BrassTunnelBlock.useWithoutItem`: забрать всё, что распределяет группа.
    fn use_without_item(&self, host: &mut dyn ServerHost, e: &mut UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        let s = host.block_state_string(e.state)?;
        if kinetics::block_of(&s) != BRASS {
            return None;
        }
        let player = host.player(e.click.player)?;
        let dim = e.click.dimension.key().id().to_owned();
        let level = level_of(&*host, &dim)?;
        let pos = IVec3::from_array(e.click.pos);
        let stacks = grab_group(host, &dim, level, pos, &s, false)?;
        if stacks.is_empty() {
            return None;
        }
        for st in stacks {
            if let Err(_) = player.give_stack(host, st.clone()) {
                let _ = player.drop_stack(host, st, false);
            }
        }
        let pitch = 1.0 + crate::fx::rand() as f32;
        let _ = level.play_sound(host, "minecraft:entity.item.pickup", arr(pos.as_dvec3() + 0.5), mod_api::SoundSource::Players, 0.2, pitch);
        Some(InteractionResult::Success)
    }

    /// `destroy`: латунный роняет распределяемое.
    fn on_destroyed_by_player(&self, host: &mut dyn ServerHost, e: &mut mod_api::OnDestroyedByPlayerEvent<'_>) -> Option<bool> {
        let level = host.player(e.player)?.entity().level(&*host)?;
        let dim = level.dimension().id(&*host)?;
        let pos = IVec3::from_array(e.pos);
        if let Some(s) = stack_of(&*host, level, pos) {
            let c = pos.as_dvec3() + 0.5;
            let _ = level.spawn_item(host, c.x, c.y, c.z, s, 10);
            set_stack_of(host, level, pos, None);
        }
        with_t(|m| m.remove(&(dim, pos)));
        None
    }
}

/// `BeltTunnelItem.updateCustomBlockEntityTag`: ремню без корпуса — корпус туннеля.
struct TunnelItemPart;

#[mod_api::horizon_part]
impl mod_api::ItemPart for TunnelItemPart {
    fn on_block_placed_by(&self, host: &mut dyn ServerHost, e: &mut mod_api::OnBlockPlacedByEvent<'_>) {
        let dim = host.dimension().to_owned();
        let Some(level) = level_of(&*host, &dim) else { return };
        let pos = IVec3::from_array(e.pos);
        let s = transport::state_at(&*host, level, pos);
        let block = kinetics::block_of(&s);
        if !is_tunnel(block) {
            return;
        }
        let below = pos - IVec3::Y;
        if kinetics::parse_belt(&transport::state_at(&*host, level, below)).is_none() {
            return;
        }
        if crate::beltcase::casing_at(&*host, level, below) == crate::beltcase::Casing::None {
            let c = if block == ANDESITE { crate::beltcase::Casing::Andesite } else { crate::beltcase::Casing::Brass };
            crate::beltcase::set_casing(host, &dim, level, below, c);
        }
    }
}

/// Хранилище туннеля: андезитовый — хранилище ремня под ним; латунный
/// (`BrassTunnelItemHandler`) — без распределения тоже ремень, с ним — слот распределения.
struct TunnelItems {
    pos: IVec3,
    brass: bool,
    be: Option<mod_api::BlockEntityRef>,
}

impl TunnelItems {
    fn belt(&self, host: &mut dyn ServerHost) -> Option<mod_api::Capability<dyn ResourceHandler<ItemResource>>> {
        let level = level_of(&*host, host.dimension())?;
        let below = self.pos - IVec3::Y;
        if kinetics::parse_belt(&transport::state_at(&*host, level, below)).is_none() {
            return None;
        }
        let side = if self.brass { None } else { Some(Direction::Up) };
        level.capability(host, &ITEMS, below.to_array(), side)
    }

    fn dist(&self, host: &dyn ServerHost) -> Option<bool> {
        if !self.brass {
            return Some(false);
        }
        let level = level_of(host, host.dimension())?;
        let state = transport::state_at(host, level, self.pos);
        let t = get_t(host.dimension(), self.pos)?;
        Some(dist_of(&t, axis_of(&state)))
    }
}

impl ResourceHandler<ItemResource> for TunnelItems {
    fn size(&self, host: &mut dyn ServerHost) -> usize {
        if self.dist(&*host) == Some(true) {
            return 1;
        }
        self.belt(host).map_or(0, |c| c.size(host))
    }
    fn resource(&self, host: &mut dyn ServerHost, index: usize) -> Option<ItemResource> {
        self.belt(host).and_then(|c| c.resource(host, index))
    }
    fn amount(&self, host: &mut dyn ServerHost, index: usize) -> u32 {
        self.belt(host).map_or(0, |c| c.amount(host, index))
    }
    fn capacity(&self, host: &mut dyn ServerHost, index: usize, resource: &ItemResource) -> u32 {
        if self.dist(&*host) == Some(true) {
            return ABSOLUTE_MAX_STACK;
        }
        self.belt(host).map_or(0, |c| c.capacity(host, index, resource))
    }
    fn insert(&self, host: &mut dyn ServerHost, tx: &Transaction, index: usize, resource: &ItemResource, amount: u32) -> u32 {
        match self.dist(&*host) {
            Some(true) => {
                let Some(be) = self.be else { return 0 };
                let t = get_t(host.dimension(), self.pos).unwrap_or_default();
                // `canTakeItems`.
                if be.item_slot(&*host, 0).ok().flatten().is_some() || t.synced {
                    return 0;
                }
                let n = amount.min(host.max_stack_size(resource.item()).unwrap_or(64));
                let mut s = resource.as_stack().clone();
                if n == 0 || s.set_count(n).is_err() {
                    return 0;
                }
                if be.set_item_slot(host, tx, 0, Some(s)).is_err() {
                    return 0;
                }
                n
            }
            Some(false) => self.belt(host).map_or(0, |c| c.insert(host, tx, index, resource, amount)),
            None => 0,
        }
    }
    fn extract(&self, host: &mut dyn ServerHost, tx: &Transaction, index: usize, resource: &ItemResource, amount: u32) -> u32 {
        self.belt(host).map_or(0, |c| c.extract(host, tx, index, resource, amount))
    }
}

// ───────────────────────── настройка (фильтры сторон) ─────────────────────────

/// Сторона латунного туннеля под точкой `point` (`BrassTunnelFilterSlot`: voxel(8, 13, 15.5)).
pub(crate) fn filter_side(state: &str, pos: IVec3, point: [f64; 3], sides: &[IVec3]) -> Option<(IVec3, [f64; 3])> {
    if kinetics::block_of(state) != BRASS {
        return None;
    }
    let hit = DVec3::from_array(point) - pos.as_dvec3();
    sides.iter().copied().find_map(|side| {
        let at = transport::rotate_centered_y(transport::voxel(8.0, 13.0, 15.5), transport::horizontal_angle(side));
        let at = DVec3::new(at[0] as f64, at[1] as f64, at[2] as f64);
        ((hit - at).length() < 0.25).then(|| (side, (pos.as_dvec3() + at).to_array()))
    })
}

pub(crate) fn filter_stack(dim: &str, pos: IVec3, side: IVec3) -> Option<ItemStack> {
    get_t(dim, pos).filter(|t| t.sides.contains(&side) && HORIZONTALS.contains(&side))?.filters[hidx(side)].clone()
}

/// `SidedFilteringBehaviour.setFilter`: у закрытой стороны окошка нет.
pub(crate) fn put_filter(dim: &str, pos: IVec3, side: IVec3, f: Option<ItemStack>) {
    edit_t(dim, pos, |t| {
        if HORIZONTALS.contains(&side) && t.sides.contains(&side) {
            t.filters[hidx(side)] = f;
            t.dirty = true;
        }
    });
}

/// `FilteringBehaviour.onShortInteract` для стороны `side` латунного туннеля.
pub(crate) fn short_interact(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, player: mod_api::PlayerRef, side: IVec3) {
    let dim = host.dimension().to_owned();
    if kinetics::block_of(&transport::state_at(&*host, level, pos)) != BRASS
        || player.entity().is_shift_key_down(&*host).unwrap_or(false)
        || !player.may_build(&*host).unwrap_or(true)
    {
        return;
    }
    let Some(t) = get_t(&dim, pos) else { return };
    if !HORIZONTALS.contains(&side) || !t.sides.contains(&side) {
        return;
    }
    let living = mod_api::LivingRef::new(player.entity());
    let in_hand = living.hand_item(&*host, mod_api::Hand::Main).filter(|s| s.count() > 0 && s.item().id(&*host) != "minecraft:air");
    let held_id = in_hand.as_ref().map(|s| s.item().id(&*host).to_string()).unwrap_or_default();
    if held_id == "create:wrench" || held_id == "create:mechanical_arm" {
        return;
    }
    let creative = player.is_creative(&*host).unwrap_or(false);
    if let Some(old) = t.filters[hidx(side)].clone().filter(|o| crate::filters::is_filter_item(&*host, o)) {
        let has = creative && player.inventory_slots(&*host).unwrap_or_default().iter().any(|(_, s)| s.same_item(&old) && s.same_components(&old));
        if !has && player.give_stack(host, old.clone()).is_err() {
            let _ = player.drop_stack(host, old, false);
        }
    }
    let apply_filter_item = in_hand.as_ref().is_some_and(|s| crate::filters::is_filter_item(&*host, s));
    let filter = in_hand.clone().and_then(|s| with_count(&s, 1));
    edit_t(&dim, pos, |t| {
        t.filters[hidx(side)] = filter;
        t.dirty = true;
    });
    if !creative && apply_filter_item && let Some(h) = in_hand {
        let rest = if h.count() <= 1 { None } else { h.shrink(1) };
        let _ = living.set_hand_item(host, mod_api::Hand::Main, rest);
    }
    let _ = level.play_sound(host, "minecraft:entity.item_frame.add_item", arr(pos.as_dvec3() + 0.5), mod_api::SoundSource::Blocks, 0.25, 0.1);
}

/// Режим распределения выставлен — и соседям группы (`selectionMode.withCallback`).
pub(crate) fn mode_set(host: &mut dyn ServerHost, dim: &str, level: LevelRef, pos: IVec3, value: &str) {
    for left in [true, false] {
        let mut p = pos;
        let mut s = transport::state_at(&*host, level, pos);
        for _ in 0..64 {
            let next = {
                let hs: &dyn ServerHost = &*host;
                let at = at_fn(hs, level);
                let flaps = flaps_at(&at, p, &s);
                if !connected(&at, p, &s, &flaps, left) {
                    None
                } else {
                    adjacent(&at, p, &s, left)
                }
            };
            let Some((q, qs)) = next else { break };
            if mode(&qs) != value {
                create::set_state_pub(host, dim, q.to_array(), &plotsrv::with_prop(&qs, "mode", value));
            }
            p = q;
            s = transport::state_at(&*host, level, q);
        }
    }
}

/// Ключом по туннелю (`onWrenched`): окно ↔ без окна. None — не туннель с окном.
pub(crate) fn wrenched(state: &str) -> Option<String> {
    if !is_tunnel(kinetics::block_of(state)) || !has_window(state) {
        return None;
    }
    let shape = if shape_of(state) == "closed" { "window" } else { "closed" };
    Some(plotsrv::with_prop(state, "shape", shape))
}

// ───────────────────────── клиент ─────────────────────────

/// Данные туннеля на клиенте.
pub(crate) struct View {
    pub sides: Vec<IVec3>,
    pub flaps: Vec<IVec3>,
    pub flap_n: [(i32, bool); 4],
    pub filters: [Option<ItemStack>; 4],
    pub dist: bool,
    pub busy: bool,
    pub show: Option<ItemStack>,
}

fn view_of(host: &dyn Host, nbt: &Compound) -> Option<View> {
    let Some(Tag::Compound(c)) = nbt.get(&KEY.into()) else { return None };
    let mut flap_n = [(0, false); 4];
    if let Some(Tag::List(l)) = c.get(&"FlapN".into()) {
        for (i, x) in l.iter().take(4).enumerate() {
            if let Tag::Int(v) = x {
                flap_n[i] = (v >> 1, v & 1 != 0);
            }
        }
    }
    let mut filters: [Option<ItemStack>; 4] = Default::default();
    for (i, f) in filters.iter_mut().enumerate() {
        *f = crate::filters::slot_load(host, c, &format!("Filter{i}"));
    }
    let show = crate::filters::slot_load(host, c, "Show").and_then(|s| with_count(&s, int(c, "ShowCount").max(1)));
    Some(View { sides: list_of(c, "Sides"), flaps: list_of(c, "Flaps"), flap_n, filters, dist: flag(c, "Dist"), busy: flag(c, "Busy"), show })
}

/// Клиент: данные туннеля в `pos` мира.
pub(crate) fn client_view(host: &dyn ClientHost, pos: IVec3) -> Option<View> {
    let level = host.local_player()?.entity().level(host)?;
    let data = host.block_entity(level, pos.to_array())?.data(host)?;
    view_of(host, &data)
}

/// Клиент: латунный туннель впереди не пускает предмет (`stuckAtTunnel`) или забирает его
/// (`canTakeItems`) — предмет стоит.
pub(crate) fn client_blocks(host: &dyn ClientHost, tunnel: IVec3, side: IVec3, stack: Option<&ItemStack>) -> bool {
    let Some(level) = host.local_player().and_then(|p| p.entity().level(host)) else { return false };
    let s = level.block_state(host, tunnel.to_array()).and_then(|b| host.block_state_string(b)).unwrap_or_default();
    if kinetics::block_of(&s) != BRASS {
        return false;
    }
    let Some(v) = client_view(host, tunnel) else { return false };
    if let (Some(f), Some(st)) = (&v.filters[hidx(side)], stack)
        && !(f.same_item(st))
        && !crate::filters::is_filter_item(host, f)
    {
        return true;
    }
    // С распределением предмет забирается сервером или ждёт — на клиенте он стоит.
    v.dist
}

static FLAPS: LazyLock<Mutex<HashMap<(IVec3, usize), (i32, f64, f32)>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// Значение заслонки (`LerpedFloat` с 0.25, при хлопке ±1, гонится к 0 по 0.05).
fn flap_value(pos: IVec3, side: usize, counter: (i32, bool), now: f64) -> f32 {
    if crate::ponder::show::frame().is_some() {
        return crate::ponder::show::flap((counter.0 > 0).then_some(counter), now);
    }
    let mut m = FLAPS.lock().unwrap_or_else(|e| e.into_inner());
    if m.len() > 16384 {
        m.clear();
    }
    let entry = m.entry((pos, side)).or_insert((counter.0, now, 0.25));
    if entry.0 != counter.0 {
        *entry = (counter.0, now, if counter.1 { -1.0 } else { 1.0 });
    }
    let t = (now - entry.1).max(0.0);
    entry.2 * 0.95f32.powf(t as f32)
}

fn render(host: &dyn ClientHost, e: &mut BlockEntitySubmitEvent<'_>) {
    let Some(v) = view_of(host, &e.entity.nbt) else { return };
    let pos = IVec3::from_array(e.pos);
    let now = crate::create::game_time(&*e.draw) as f64 + e.draw.partial() as f64;
    let draw = &mut *e.draw;
    draw.still();
    crate::createui::submit_box(draw, pos);
    // `BeltTunnelRenderer` + `FlapStuffs.renderFlaps(TUNNEL_PIVOT, zOffset 0)`.
    if let Some(model) = create::model_ref(FLAP_MODEL) {
        const PIVOT: [f32; 3] = [0.0, 10.0 / 16.0, 1.0 / 16.0];
        const X_OFFSET: f32 = 0.075 / 16.0;
        const STEP: f32 = -3.05 / 16.0;
        for &d in &v.flaps {
            let f = flap_value(pos, hidx(d), v.flap_n[hidx(d)], now);
            draw.push();
            draw.rotate_about([0.0, 1.0, 0.0], transport::horizontal_angle(-d), [0.5, 0.5, 0.5]);
            draw.translate([X_OFFSET, 0.0, 0.0]);
            for segment in 0..4 {
                draw.push();
                draw.rotate_about([1.0, 0.0, 0.0], transport::flap_angle(f, segment), PIVOT);
                let _ = crate::create::terrain(draw, model, mod_api::TerrainModelOptions::default());
                draw.pop();
                draw.translate([STEP, 0.0, 0.0]);
            }
            draw.pop();
        }
    }
    // Фильтры сторон (`FilteringRenderer` с `BrassTunnelFilterSlot`).
    if e.block != BRASS || !crate::createui::filter_near(host, e.pos) {
        return;
    }
    for &side in &v.sides {
        let Some(stack) = &v.filters[hidx(side)] else { continue };
        let id = stack.item().id(host).to_string();
        let block3d = beltinv::item_is_3d(host, &id, stack.item());
        let angle = transport::horizontal_angle(side);
        draw.push();
        draw.translate(transport::rotate_centered_y(transport::voxel(8.0, 13.0, 15.5), angle));
        draw.rotate_about([0.0, 1.0, 0.0], angle + 180.0, [0.0; 3]);
        let k = 0.5 * (if block3d { 1.0 } else { 0.5 } + 1.0 / 64.0);
        draw.scale([k; 3]);
        let z = (if block3d { 0.0 } else { -0.15 }) + transport::custom_z_offset(&id);
        draw.translate([0.0, 0.0, z]);
        draw.item(stack, mod_api::ItemDisplayContext::Fixed, None, 0);
        draw.pop();
    }
}

/// Очки (`addToGoggleTooltip`): что распределяет группа.
pub(crate) fn client_group(host: &dyn ClientHost, pos: IVec3, state: &str) -> Option<Vec<ItemStack>> {
    if kinetics::block_of(state) != BRASS {
        return None;
    }
    let level = host.local_player()?.entity().level(host)?;
    let at = |q: IVec3| level.block_state(host, q.to_array()).and_then(|b| host.block_state_string(b)).unwrap_or_default();
    let mut stacks = Vec::new();
    if let Some(s) = client_view(host, pos).and_then(|v| v.show) {
        stacks.push(s);
    }
    for left in [true, false] {
        let (mut p, mut s) = (pos, state.to_owned());
        for _ in 0..64 {
            let Some((q, qs)) = adjacent(&at, p, &s, left) else { break };
            if let Some(o) = client_view(host, q).and_then(|v| v.show) {
                stacks.push(o);
            }
            (p, s) = (q, qs);
        }
    }
    (!stacks.is_empty()).then_some(stacks)
}

pub(crate) fn client_clear() {
    FLAPS.lock().unwrap_or_else(|e| e.into_inner()).clear();
}

// ───────────────────────── регистрация ─────────────────────────

pub(crate) fn register(r: &mut dyn Registrar) {
    for (ty, block) in [("create:andesite_tunnel", ANDESITE), ("create:brass_tunnel", BRASS)] {
        let t = r.block_entity_type(ty).blocks(&[block]).build();
        if let Err(e) = r.block_entity_part(&t, Tunnel) {
            eprintln!("physblock: tunnel {block} not registered: {e:?}");
        }
        let key = r.block_key(block);
        let item = r.item_key(block);
        r.item_part(item, TunnelItemPart);
        let brass = block == BRASS;
        if brass {
            // Слот распределения (`stackToDistribute`); снаружи — только через хранилище ниже.
            r.block_container(&key, mod_api::ModContainer { slots: 1, faces: std::array::from_fn(|_| Vec::new()), inputs: Vec::new(), outputs: Vec::new(), menu: None });
        }
        r.block_capability_before_game(&ITEMS, &key, move |_host, side, _state, be| {
            Some(Box::new(TunnelItems { pos: IVec3::from_array(side.pos), brass, be }) as Box<dyn ResourceHandler<ItemResource>>)
        });
    }
}
