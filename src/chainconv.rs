//! Цепной конвейер Create (`create:chain_conveyor`). Порт `ChainConveyorBlock`,
//! `ChainConveyorBlockEntity`, `ChainConveyorConnectionHandler`, `ChainConveyorConnectionPacket`,
//! `ChainConveyorInteractionHandler`, `ChainConveyorShape`, `ChainConveyorRidingHandler`,
//! `ServerChainConveyorHandler`, `ChainConveyorRenderer`/`ChainConveyorVisual`,
//! `PlayerSkyhookRenderer` и подсказки цепей `BlueprintOverlayRenderer.displayChainRequirements`.
//!
//! Посылок нет (сети посылок в моде ещё нет): конвейер передаёт вращение по цепям и возит
//! игрока с ключом.

use crate::cfg;
use super::*;
use mod_api::text::{TextContent, TextStyle};
use mod_api::{ClientHost, Compound, DrawContext, ItemStack, PayloadCodec, Tag, Text};
use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};

pub(crate) const CONVEYOR: &str = "create:chain_conveyor";
/// `Items.CHAIN` (в 26.x — железная цепь).
const CHAIN: &str = "minecraft:iron_chain";
/// `AllItemTags.CHAIN_RIDEABLE` / `Tags.Items.TOOLS_WRENCH`: гаечный ключ.
const WRENCH: &str = "create:wrench";
pub(crate) const SHAFT_MODEL: &str = "create:block/chain_conveyor/shaft";
pub(crate) const WHEEL_MODEL: &str = "create:block/chain_conveyor/wheel";
pub(crate) const GUARD_MODEL: &str = "create:block/chain_conveyor/guard";
/// Спрайт `textures/block/chain.png` (`ChainConveyorRenderer.CHAIN_LOCATION`).
const CHAIN_SPRITE: &str = "block/iron_chain";
/// `ChainConveyorRenderer.MIP_DISTANCE`.
const MIP_DISTANCE: f64 = 48.0;
pub(crate) const KEY: &str = "PbChainConveyor";

// ───────────────────────── математика Create ─────────────────────────

const RAD_TO_DEG: f32 = 57.295_78;

/// `ChainConveyorBlockEntity.getChainCost`.
pub(crate) fn chain_cost(c: IVec3) -> i32 {
    let len = c.as_dvec3().length() / 2.5;
    ((len + 0.5).floor() as i32).max(1)
}

/// `ChainConveyorBlockEntity.wrapAngle`.
fn wrap_angle(a: f32) -> f32 {
    let a = a % 360.0;
    if a < 0.0 { a + 360.0 } else { a }
}

/// `VecHelper.rotate(v, deg, Axis.Y)`.
fn rot_y(v: DVec3, deg: f64) -> DVec3 {
    let (s, c) = deg.to_radians().sin_cos();
    DVec3::new(v.x * c + v.z * s, v.y, v.z * c - v.x * s)
}

/// `VecHelper.rotate(v, deg, Axis.X)`.
fn rot_x(v: DVec3, deg: f64) -> DVec3 {
    let (s, c) = deg.to_radians().sin_cos();
    DVec3::new(v.x, v.y * c - v.z * s, v.z * c + v.y * s)
}

/// `AngleHelper.getShortestAngleDiff`.
fn shortest_diff(current: f64, target: f64) -> f32 {
    let current = current % 360.0;
    let target = target % 360.0;
    ((((target - current) % 360.0) + 540.0) % 360.0 - 180.0) as f32
}

fn sign(v: f32) -> i32 {
    if v > 0.0 {
        1
    } else if v < 0.0 {
        -1
    } else {
        0
    }
}

/// `ChainConveyorBlockEntity.loopThresholdCrossed`.
fn threshold_crossed(pos: f32, prev: f32, off: f32, reversed: bool) -> bool {
    let s1 = sign(shortest_diff(off as f64, prev as f64));
    let s2 = sign(shortest_diff(off as f64, pos as f64));
    let not_crossed = (s1 >= s2 && !reversed) || (s1 <= s2 && reversed);
    !not_crossed
}

/// `ConnectionStats`: угол схода с колеса, длина цепи и её концы (в мире).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Stats {
    pub tangent: f32,
    pub length: f32,
    pub start: DVec3,
    pub end: DVec3,
}

/// `ChainConveyorBlockEntity.calculateConnectionStats`.
pub(crate) fn stats(pos: IVec3, c: IVec3, reversed: bool) -> Stats {
    let off = 35.0f32;
    let sg = if reversed { -1.0 } else { 1.0 };
    let direction = RAD_TO_DEG * (c.x as f64).atan2(c.z as f64) as f32;
    let angle = wrap_angle(direction - off * sg);
    let opposite = wrap_angle(angle + 180.0 + 2.0 * off * sg);
    let bottom = |p: IVec3| p.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
    let start = bottom(pos) + rot_y(DVec3::new(0.0, 0.0, 1.25), angle as f64) + DVec3::new(0.0, 6.0 / 16.0, 0.0);
    let end = bottom(pos + c) + rot_y(DVec3::new(0.0, 0.0, 1.25), opposite as f64) + DVec3::new(0.0, 6.0 / 16.0, 0.0);
    Stats { tangent: angle, length: start.distance(end) as f32, start, end }
}

/// `forPointsAlongChains`: точки вдоль обеих ветвей цепи.
fn points_along(pos: IVec3, s: &Stats, positions: i32) -> Vec<DVec3> {
    let dir = s.end - s.start;
    let origin = pos.as_dvec3() + 0.5;
    let normal = dir.cross(DVec3::Y).normalize_or_zero();
    let offset = s.start - origin;
    let start2 = origin + (offset + normal * (-2.0 * normal.dot(offset)));
    let mut out = Vec::new();
    for first in [true, false] {
        let mut steps = positions / 2;
        if first {
            steps += positions % 2;
        }
        for i in 0..steps {
            out.push((if first { s.start } else { start2 }) + dir * ((0.5 + i as f64) / steps as f64));
        }
    }
    out
}

/// `BlockPos.closerThan`: квадрат расстояния между клетками меньше `d²`.
fn closer_than(a: IVec3, b: IVec3, d: f64) -> bool {
    (a - b).as_dvec3().length_squared() < d * d
}

/// `ChainConveyorConnectionHandler.validateAndConnect` (без проверки цепей): ключ ошибки.
pub(crate) fn validate(first: IVec3, pos: IVec3, target_conns: &[IVec3]) -> Result<(), Option<&'static str>> {
    if pos == first {
        return Err(None);
    }
    if !closer_than(pos, first, cfg::MAX_CHAIN_CONVEYOR_LENGTH.get() as f64) {
        return Err(Some("chain_conveyor.too_far"));
    }
    if closer_than(pos, first, 2.5) {
        return Err(Some("chain_conveyor.too_close"));
    }
    let diff = (pos - first).as_dvec3();
    let horizontal = DVec3::new(diff.x, 0.0, diff.z).length() - 1.5;
    if horizontal <= 0.0 {
        return Err(Some("chain_conveyor.cannot_connect_vertically"));
    }
    if diff.y.abs() / horizontal > 1.0 {
        return Err(Some("chain_conveyor.too_steep"));
    }
    if target_conns.len() >= (cfg::MAX_CHAIN_CONVEYOR_CONNECTIONS.get() as usize) {
        return Err(Some("chain_conveyor.cannot_add_more_connections"));
    }
    if target_conns.contains(&(first - pos)) {
        return Err(Some("chain_conveyor.already_connected"));
    }
    Ok(())
}

fn conns_tag(c: &[IVec3]) -> Tag {
    Tag::List(c.iter().map(|v| Tag::IntArray(vec![v.x, v.y, v.z])).collect())
}

/// Соединения из данных блок-сущности.
pub(crate) fn conns_of(nbt: &Compound) -> Vec<IVec3> {
    let Some(Tag::Compound(c)) = nbt.get(&KEY.into()) else { return Vec::new() };
    let Some(Tag::List(l)) = c.get(&"Connections".into()) else { return Vec::new() };
    l.iter()
        .filter_map(|t| match t {
            Tag::IntArray(a) if a.len() == 3 => Some(IVec3::new(a[0], a[1], a[2])),
            _ => None,
        })
        .collect()
}

fn fx_of(nbt: &Compound) -> Option<(i32, IVec3)> {
    let Some(Tag::Compound(c)) = nbt.get(&KEY.into()) else { return None };
    let n = match c.get(&"Fx".into()) {
        Some(Tag::Int(n)) => *n,
        _ => return None,
    };
    match c.get(&"FxTo".into()) {
        Some(Tag::IntArray(a)) if a.len() == 3 => Some((n, IVec3::new(a[0], a[1], a[2]))),
        _ => None,
    }
}

// ───────────────────────── сервер ─────────────────────────

#[derive(Default, Clone)]
struct Conv {
    conns: Vec<IVec3>,
    check_invalid: bool,
    cancel_drops: bool,
    /// `chainDestroyedEffectToSend`: номер и цепь, частицы которой показать клиентам.
    fx: Option<(i32, IVec3)>,
    save: bool,
}

#[derive(Default)]
struct Server {
    convs: HashMap<(String, IVec3), Conv>,
    /// Связи для расчёта сети: измерение → (конвейер, другой конвейер).
    links: HashMap<String, Vec<(IVec3, IVec3)>>,
    /// Игроки на сервере (кому рассылать висящих).
    players: HashMap<u128, PlayerRef>,
    /// `ServerChainConveyorHandler.hangingPlayers`: игрок → (id сущности, TTL).
    hanging: HashMap<u128, (i32, i32)>,
    ticks: u64,
}

static SERVER: Mutex<Option<Server>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut Server) -> R) -> R {
    let mut g = SERVER.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Server::default))
}

pub(crate) fn clear_server() {
    *SERVER.lock().unwrap_or_else(|e| e.into_inner()) = None;
    ACTS.lock().unwrap_or_else(|e| e.into_inner()).clear();
}

fn load(host: &dyn ServerHost, level: LevelRef, dim: &str, pos: IVec3) -> Option<Conv> {
    if let Some(c) = with(|s| s.convs.get(&(dim.to_owned(), pos)).cloned()) {
        return Some(c);
    }
    let state = level.block_state(host, pos.to_array()).and_then(|b| host.block_state_string(b))?;
    if kinetics::block_of(&state) != CONVEYOR {
        return None;
    }
    let data = host.block_entity(level, pos.to_array()).and_then(|b| b.data(host)).unwrap_or_default();
    let c = Conv { conns: conns_of(&data), check_invalid: true, fx: fx_of(&data), ..Conv::default() };
    with(|s| s.convs.insert((dim.to_owned(), pos), c.clone()));
    Some(c)
}

fn edit<R>(host: &dyn ServerHost, level: LevelRef, dim: &str, pos: IVec3, f: impl FnOnce(&mut Conv) -> R) -> Option<R> {
    load(host, level, dim, pos)?;
    with(|s| s.convs.get_mut(&(dim.to_owned(), pos)).map(f))
}

/// Тик блок-сущности: при загрузке — убрать связи без пары (`removeInvalidConnections`),
/// связи — расчёту сети, изменения — в данные и клиентам.
pub(crate) fn be_tick(host: &mut dyn ServerHost, dim: &str, level: LevelRef, pos: IVec3, nbt: &mut Compound) -> bool {
    let key = (dim.to_owned(), pos);
    if with(|s| !s.convs.contains_key(&key)) {
        let c = Conv { conns: conns_of(nbt), check_invalid: true, fx: fx_of(nbt), ..Conv::default() };
        with(|s| s.convs.insert(key.clone(), c));
    }
    if with(|s| s.convs.get(&key).is_some_and(|c| c.check_invalid)) {
        let conns = with(|s| {
            let c = s.convs.get_mut(&key).expect("загружен");
            c.check_invalid = false;
            c.conns.clone()
        });
        let mut keep = Vec::new();
        for c in &conns {
            let target = pos + *c;
            if !level.is_loaded(&*host, target.to_array()) {
                keep.push(*c);
                continue;
            }
            if load(&*host, level, dim, target).is_some_and(|t| t.conns.contains(&-*c)) {
                keep.push(*c);
            }
        }
        if keep.len() != conns.len() {
            with(|s| {
                let c = s.convs.get_mut(&key).expect("загружен");
                c.conns = keep;
                c.save = true;
            });
        }
    }
    let (conns, save, fx) = with(|s| {
        let c = s.convs.get_mut(&key).expect("загружен");
        let save = std::mem::take(&mut c.save);
        (c.conns.clone(), save, c.fx)
    });
    with(|s| {
        let l = s.links.entry(dim.to_owned()).or_default();
        for c in &conns {
            if l.len() < 65_536 {
                l.push((pos, pos + *c));
            }
        }
    });
    let packages = crate::chainpkg::tick(host, dim, level, pos, &conns, &nbt);
    if !save && packages.is_none() {
        return false;
    }
    let old_packages = match nbt.get(&KEY.into()) {
        Some(Tag::Compound(k)) => k.get(&"Packages".into()).cloned(),
        _ => None,
    };
    let mut c = Compound::new();
    c.insert("Connections".into(), conns_tag(&conns));
    if let Some(p) = packages.or(old_packages) {
        c.insert("Packages".into(), p);
    }
    if let Some((n, to)) = fx {
        c.insert("Fx".into(), Tag::Int(n));
        c.insert("FxTo".into(), Tag::IntArray(vec![to.x, to.y, to.z]));
    }
    nbt.insert(KEY.into(), Tag::Compound(c));
    host.block_entity_sync(pos.to_array());
    true
}

pub(crate) fn update_tag(nbt: &Compound) -> Option<(String, Tag)> {
    nbt.get(&KEY.into()).map(|t| (KEY.to_owned(), t.clone()))
}

/// Связи конвейеров измерения за прошлый тик (`addPropagationLocations`/`propagateRotationTo`:
/// конвейер с конвейером на другом конце цепи — с той же скоростью).
pub(crate) fn take_links(dim: &str) -> HashMap<IVec3, Vec<IVec3>> {
    let l = with(|s| s.links.remove(dim)).unwrap_or_default();
    let mut out: HashMap<IVec3, Vec<IVec3>> = HashMap::new();
    for (a, b) in l {
        out.entry(a).or_default().push(b);
    }
    out
}

fn reversed_at(dim: &str, pos: IVec3) -> bool {
    crate::mech::speed_at(dim, pos) < 0.0
}

/// `chainDestroyed`: цепи — в мир вдоль цепи (или кучей у блока), частицы — клиентам.
fn chain_destroyed(host: &mut dyn ServerHost, level: LevelRef, dim: &str, pos: IVec3, c: IVec3, drops: bool, effect: bool) {
    let count = chain_cost(c);
    if effect {
        let _ = edit(&*host, level, dim, pos, |v| {
            let n = v.fx.map_or(1, |f| f.0.wrapping_add(1));
            v.fx = Some((n, c));
            v.save = true;
        });
    }
    if !drops {
        return;
    }
    let Some(key) = mod_api::Identifier::parse(CHAIN).ok().and_then(|i| host.item_key(&i)) else { return };
    let s = stats(pos, c, reversed_at(dim, pos));
    for p in points_along(pos, &s, count) {
        if let Some(st) = ItemStack::new(key, 1) {
            let _ = level.spawn_item(host, p.x, p.y, p.z, st, 0);
        }
    }
}

/// `removeConnectionTo`.
fn remove_connection(host: &dyn ServerHost, level: LevelRef, dim: &str, pos: IVec3, target: IVec3) -> bool {
    edit(host, level, dim, pos, |v| {
        let local = target - pos;
        let before = v.conns.len();
        v.conns.retain(|c| *c != local);
        v.save |= v.conns.len() != before;
        v.conns.len() != before
    })
    .unwrap_or(false)
}

/// `addConnectionTo`.
fn add_connection(host: &dyn ServerHost, level: LevelRef, dim: &str, pos: IVec3, target: IVec3) -> bool {
    edit(host, level, dim, pos, |v| {
        let local = target - pos;
        if v.conns.contains(&local) {
            return false;
        }
        v.conns.push(local);
        v.save = true;
        true
    })
    .unwrap_or(false)
}

/// `destroy`: блок сломан — цепи выпадают (если не `cancelDrops`), связи у соседей снимаются.
fn destroyed(host: &mut dyn ServerHost, level: LevelRef, dim: &str, pos: IVec3) {
    crate::chainpkg::destroyed(host, level, dim, pos);
    let Some(v) = with(|s| s.convs.remove(&(dim.to_owned(), pos))) else { return };
    for c in &v.conns {
        chain_destroyed(host, level, dim, pos, *c, !v.cancel_drops, false);
        remove_connection(&*host, level, dim, pos + *c, pos);
    }
}

/// Сломан игроком (`playerWillDestroy`: в творческом — без цепей).
pub(crate) fn on_destroyed(host: &mut dyn ServerHost, dim: &str, level: LevelRef, pos: IVec3, creative: bool) {
    if creative {
        let _ = edit(&*host, level, dim, pos, |v| v.cancel_drops = true);
    }
    destroyed(host, level, dim, pos);
}

/// `onSneakWrenched`: цепи — в инвентарь (не в творческом), без выпадения.
pub(crate) fn sneak_wrenched(host: &mut dyn ServerHost, player: PlayerRef, level: LevelRef, dim: &str, pos: IVec3) {
    let Some(conns) = edit(&*host, level, dim, pos, |v| {
        v.cancel_drops = true;
        v.conns.clone()
    }) else {
        return;
    };
    if player.is_creative(&*host).unwrap_or(false) {
        return;
    }
    for c in conns {
        give_chains(host, player, chain_cost(c));
    }
}

fn give_chains(host: &mut dyn ServerHost, player: PlayerRef, mut cost: i32) {
    let Some(key) = mod_api::Identifier::parse(CHAIN).ok().and_then(|i| host.item_key(&i)) else { return };
    while cost > 0 {
        if let Some(st) = ItemStack::new(key, cost.min(64) as u32) {
            let _ = player.give_stack(host, st);
        }
        cost -= 64;
    }
}

/// Конвейеры, пропавшие не от руки игрока (взрыв, поршень): как `destroy`.
pub(crate) fn sweep(host: &mut dyn ServerHost, dim: &str, level: LevelRef) {
    let keys: Vec<IVec3> = with(|s| s.convs.keys().filter(|k| k.0 == dim).map(|k| k.1).collect());
    for p in keys {
        if !level.is_loaded(&*host, p.to_array()) {
            with(|s| s.convs.remove(&(dim.to_owned(), p)));
            continue;
        }
        let state = level.block_state(&*host, p.to_array()).and_then(|b| host.block_state_string(b)).unwrap_or_default();
        if kinetics::block_of(&state) != CONVEYOR {
            destroyed(host, level, dim, p);
        }
    }
}

/// Связи конвейера на сервере (пусто — не конвейер).
pub(crate) fn conns_at(host: &dyn ServerHost, level: LevelRef, pos: IVec3) -> Vec<IVec3> {
    let dim = level.dimension().id(host).unwrap_or_default();
    load(host, level, &dim, pos).map(|c| c.conns).unwrap_or_default()
}

/// `ChainConveyorBlock.useItemOn` и `onItemUsedOnBlock`: цепь по конвейеру — не ставить цепь.
/// Общее правило сервера и клиента (`clicks::client_takes_click`).
pub(crate) fn takes_click(state: &str, held: &str) -> bool {
    kinetics::block_of(state) == CONVEYOR && held == CHAIN
}

/// `ChainConveyorBlock.getStateForPlacement`: рядом (3×3 на том же уровне) другой конвейер —
/// не ставится.
pub(crate) fn placement_blocked(level: &dyn mod_api::LevelHost, pos: IVec3) -> bool {
    for x in -1..=1 {
        for z in -1..=1 {
            let p = pos + IVec3::new(x, 0, z);
            if level.block_state(p.to_array()).and_then(|s| level.state_string(s)).is_some_and(|s| kinetics::block_of(&s) == CONVEYOR) {
                return true;
            }
        }
    }
    false
}

/// `getChainsFromInventory`: цепи из инвентаря — сначала прочие слоты, потом выбранный,
/// потом вторая рука.
fn take_chains(host: &mut dyn ServerHost, player: PlayerRef, cost: i32, simulate: bool) -> bool {
    let slots = player.inventory_slots(&*host).unwrap_or_default();
    let selected = player.selected_slot(&*host).unwrap_or(0) as u32;
    let mut order: Vec<u32> = (0..36).filter(|i| *i != selected).collect();
    order.push(selected);
    order.push(40);
    let mut found = 0;
    for i in order {
        let Some(st) = slots.iter().find(|(n, s)| *n == i && s.count() > 0).map(|(_, s)| s.clone()) else { continue };
        if st.item().id(&*host) != CHAIN {
            continue;
        }
        if found >= cost {
            continue;
        }
        let count = st.count() as i32;
        if !simulate {
            let left = count - (cost - found).min(count);
            let new = if left > 0 {
                let mut s = st.clone();
                let _ = s.set_count(left as u32);
                Some(s)
            } else {
                None
            };
            let _ = player.set_inventory_slot(host, i, new);
        }
        found += count;
    }
    found >= cost
}

// ───────────────────────── пакеты ─────────────────────────

const ACT_CONNECT: u8 = 0;
const ACT_DISCONNECT: u8 = 1;
const ACT_RIDE: u8 = 2;
const ACT_STOP: u8 = 3;
const ACT_STATUS: u8 = 4;
/// `ChainPackageInteractionPacket`: повесить посылку (tx..tz — связь или 0) / снять.
const ACT_PACKAGE_ADD: u8 = 5;
const ACT_PACKAGE_REMOVE: u8 = 6;

/// Клиент → сервер: `ChainConveyorConnectionPacket`, `ServerboundChainConveyorRidingPacket` и
/// строка состояния (`sendStatus` у Create локальный; здесь её показывает сервер).
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct ChainAct {
    pub kind: u8,
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub tx: i32,
    pub ty: i32,
    pub tz: i32,
    pub key: String,
    pub color: String,
    /// Место на цепи (`ChainPackageInteractionPacket.chainPosition`).
    pub position: f32,
}

/// Сервер → клиенты: висящие на цепи игроки (`ClientboundChainConveyorRidingPacket`), id сущностей.
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct ChainSync {
    pub ids: Vec<i32>,
}

pub(crate) static TO_SERVER: OnceLock<mod_api::ToServer<ChainAct>> = OnceLock::new();
pub(crate) static TO_CLIENT: OnceLock<mod_api::ToClient<ChainSync>> = OnceLock::new();
static ACTS: Mutex<Vec<(PlayerRef, ChainAct)>> = Mutex::new(Vec::new());

pub(crate) fn queue(player: PlayerRef, act: ChainAct) {
    let mut q = ACTS.lock().unwrap_or_else(|e| e.into_inner());
    if q.len() < 256 {
        q.push((player, act));
    }
}

/// Тик игрока: его пакеты.
pub(crate) fn player_tick(host: &mut dyn ServerHost, p: PlayerRef) {
    with(|s| s.players.insert(p.uuid(), p));
    let mine: Vec<ChainAct> = {
        let mut q = ACTS.lock().unwrap_or_else(|e| e.into_inner());
        let (mine, rest): (Vec<_>, Vec<_>) = q.drain(..).partition(|(pl, _)| *pl == p);
        *q = rest;
        mine.into_iter().map(|(_, a)| a).collect()
    };
    for a in mine {
        run_act(host, p, a);
    }
}

fn run_act(host: &mut dyn ServerHost, p: PlayerRef, a: ChainAct) {
    if a.kind == ACT_STATUS {
        if !(a.key.is_empty()
            || a.key.starts_with("create.chain_conveyor.")
            || a.key.starts_with("create.package_port.")
            || a.key.starts_with("create.gui.package_port.")
            || a.key.starts_with("simulated.zipline.")
            || a.key == "mount.onboard")
        {
            return;
        }
        let mut style = TextStyle::default();
        if !a.color.is_empty() {
            style.color = Some(a.color.clone());
        }
        let text = if a.key.is_empty() {
            Text::literal("")
        } else if a.key == "mount.onboard" {
            Text::translate(a.key.clone(), vec![Text::new(TextContent::Keybind("key.sneak".into()))])
        } else {
            Text::translate(a.key.clone(), Vec::new()).with_style(style)
        };
        let _ = p.action_bar(host, text);
        return;
    }
    let Some(level) = p.entity().level(&*host) else { return };
    let Some(dim) = level.dimension().id(&*host) else { return };
    let pos = IVec3::new(a.x, a.y, a.z);
    let Some(at) = p.entity().position(&*host) else { return };
    // `BlockEntityConfigurationPacket`: игрок не дальше `maxRange` от блока.
    let range = if matches!(a.kind, ACT_RIDE | ACT_STOP) { cfg::MAX_CHAIN_CONVEYOR_LENGTH.get() * 2 } else { cfg::MAX_CHAIN_CONVEYOR_LENGTH.get() + 16 } as f64;
    if DVec3::from_array(at).distance_squared(pos.as_dvec3() + 0.5) > range * range {
        return;
    }
    if load(&*host, level, &dim, pos).is_none() {
        return;
    }
    match a.kind {
        ACT_RIDE | ACT_STOP => {
            let _ = p.entity().reset_fall_distance(host);
            hang(host, p, a.kind == ACT_STOP);
        }
        ACT_CONNECT | ACT_DISCONNECT => {
            let connect = a.kind == ACT_CONNECT;
            let target = IVec3::new(a.tx, a.ty, a.tz);
            if !closer_than(pos, target, (cfg::MAX_CHAIN_CONVEYOR_LENGTH.get() + 1) as f64) {
                return;
            }
            if load(&*host, level, &dim, target).is_none() {
                return;
            }
            let creative = p.is_creative(&*host).unwrap_or(false);
            if connect && !creative {
                let cost = chain_cost(target - pos);
                if !take_chains(host, p, cost, true) {
                    return;
                }
                take_chains(host, p, cost, false);
            }
            if !connect {
                if !creative {
                    give_chains(host, p, chain_cost(target - pos));
                }
                chain_destroyed(host, level, &dim, pos, target - pos, false, true);
                let bp = DVec3::from_array(at).floor() + 0.5;
                let _ = level.play_sound(host, "minecraft:block.chain.break", bp.to_array(), mod_api::SoundSource::Blocks, 1.0, 1.0);
            }
            if connect {
                if !add_connection(&*host, level, &dim, target, pos) {
                    return;
                }
            } else {
                remove_connection(&*host, level, &dim, target, pos);
            }
            if connect {
                if !add_connection(&*host, level, &dim, pos, target) {
                    remove_connection(&*host, level, &dim, target, pos);
                }
            } else {
                remove_connection(&*host, level, &dim, pos, target);
            }
        }
        ACT_PACKAGE_ADD | ACT_PACKAGE_REMOVE => {
            let c = IVec3::new(a.tx, a.ty, a.tz);
            let conn = (c != IVec3::ZERO).then_some(c);
            crate::chainpkg::interact(host, p, level, &dim, pos, conn, a.position, a.kind == ACT_PACKAGE_REMOVE);
        }
        _ => {}
    }
}

/// `ServerChainConveyorHandler.handleTTLPacket` / `handleStopRidingPacket`: поза висящего.
pub(crate) fn hang(host: &mut dyn ServerHost, p: PlayerRef, stop: bool) {
    let (id, uuid) = (p.entity().id() as i32, p.uuid());
    let changed = with(|s| if stop { s.hanging.remove(&uuid).is_some() } else { s.hanging.insert(uuid, (id, 20)).is_none() });
    if changed {
        sync_hanging(host);
    }
}

/// `ServerChainConveyorHandler.tick`: TTL висящих игроков, рассылка раз в 10 тиков или при
/// изменении.
pub(crate) fn server_tick(host: &mut dyn ServerHost) {
    let changed = with(|s| {
        s.ticks += 1;
        let before = s.hanging.len();
        for v in s.hanging.values_mut() {
            v.1 -= 1;
        }
        s.hanging.retain(|_, v| v.1 > 0);
        s.ticks % 10 == 0 || before != s.hanging.len()
    });
    if changed {
        sync_hanging(host);
    }
}

fn sync_hanging(host: &mut dyn ServerHost) {
    let ids: Vec<i32> = with(|s| s.hanging.values().map(|v| v.0).collect());
    if let Some(tok) = TO_CLIENT.get() {
        let msg = ChainSync { ids };
        let players: Vec<PlayerRef> = with(|s| s.players.values().copied().collect());
        for p in players {
            let _ = tok.send(host, p, &msg);
        }
    }
}

pub(crate) fn player_logged_out(uuid: u128) {
    with(|s| {
        s.hanging.remove(&uuid);
        s.players.remove(&uuid);
    });
}

// ───────────────────────── клиент ─────────────────────────

#[derive(Clone, Copy, Debug, PartialEq)]
enum Shape {
    /// `ChainConveyorOBB`: цепь к соседу `conn`.
    Obb { conn: IVec3, yaw: f64, pitch: f64, lo: DVec3, hi: DVec3, pivot: DVec3 },
    /// `ChainConveyorBB`: колесо.
    Bb { lo: DVec3, hi: DVec3 },
}

const OBB_RADIUS: f64 = 0.175;

impl Shape {
    fn obb(conn: IVec3, start: DVec3, end: DVec3) -> Shape {
        let diff = end - start;
        let d = diff.length();
        let dxz = DVec3::new(diff.x, 0.0, diff.z).length();
        let yaw = RAD_TO_DEG as f64 * diff.x.atan2(diff.z);
        let pitch = RAD_TO_DEG as f64 * (-diff.y).atan2(dxz);
        let lo = start - DVec3::new(OBB_RADIUS, OBB_RADIUS, 0.0);
        let hi = start + DVec3::new(OBB_RADIUS, OBB_RADIUS, d);
        Shape::Obb { conn, yaw, pitch, lo, hi, pivot: start }
    }

    fn bb() -> Shape {
        let c = DVec3::new(0.5, 0.0, 0.5);
        Shape::Bb { lo: c - DVec3::new(1.0, 0.0, 1.0), hi: c + DVec3::new(1.0, 0.5, 1.0) }
    }

    fn counter(&self, v: DVec3) -> DVec3 {
        match *self {
            Shape::Obb { yaw, pitch, pivot, .. } => rot_x(rot_y(v - pivot, -yaw), -pitch) + pivot,
            Shape::Bb { .. } => v,
        }
    }

    fn transform(&self, v: DVec3) -> DVec3 {
        match *self {
            Shape::Obb { yaw, pitch, pivot, .. } => rot_y(rot_x(v - pivot, pitch), yaw) + pivot,
            Shape::Bb { .. } => v,
        }
    }

    fn bounds(&self) -> (DVec3, DVec3) {
        match *self {
            Shape::Obb { lo, hi, .. } | Shape::Bb { lo, hi } => (lo, hi),
        }
    }

    /// `intersect`: точка входа отрезка в коробку (в координатах конвейера).
    fn intersect(&self, from: DVec3, to: DVec3) -> Option<DVec3> {
        let (lo, hi) = self.bounds();
        let hit = aabb_clip(lo, hi, self.counter(from), self.counter(to))?;
        Some(self.transform(hit))
    }

    /// `getChainPosition`.
    fn chain_position(&self, hit: DVec3) -> f32 {
        match *self {
            Shape::Obb { conn, lo, hi, pivot, .. } => {
                let dots = (conn.as_dvec3().length() - 3.0 + 0.5).floor();
                let length = hi.z - lo.z;
                let mut sel = length.min(hit.distance(pivot));
                let margin = length - dots;
                sel = (sel - margin).clamp(0.0, length - margin * 2.0);
                sel = (sel + 0.5).floor();
                (sel + margin + 0.025) as f32
            }
            Shape::Bb { lo, hi } => {
                let diff = (lo + hi) * 0.5 - hit;
                let angle = ((RAD_TO_DEG as f64 * diff.x.atan2(diff.z) + 360.0 + 180.0) % 360.0) as f32;
                ((angle / 45.0 + 0.5).floor()) * 45.0
            }
        }
    }
}

/// `AABB.clip`: первая грань, через которую отрезок входит в коробку.
fn aabb_clip(lo: DVec3, hi: DVec3, from: DVec3, to: DVec3) -> Option<DVec3> {
    let d = to - from;
    let mut best = 1.0f64;
    let mut found = None;
    for a in 0..3 {
        let (b, c) = ((a + 1) % 3, (a + 2) % 3);
        let plane = if d[a] > 1e-7 {
            lo[a]
        } else if d[a] < -1e-7 {
            hi[a]
        } else {
            continue;
        };
        let t = (plane - from[a]) / d[a];
        if !(t > 0.0 && t < best) {
            continue;
        }
        let p = from + d * t;
        if p[b] > lo[b] - 1e-7 && p[b] < hi[b] + 1e-7 && p[c] > lo[c] - 1e-7 && p[c] < hi[c] + 1e-7 {
            best = t;
            found = Some(p);
        }
    }
    found
}

/// Формы конвейера (`updateChainShapes`), в его координатах.
fn shapes_of(pos: IVec3, conns: &[IVec3], reversed: bool) -> Vec<Shape> {
    let mut out = vec![Shape::bb()];
    for c in conns {
        let s = stats(pos, *c, reversed);
        out.push(Shape::obb(*c, s.start - pos.as_dvec3(), s.end - pos.as_dvec3()));
    }
    out
}

struct Seen {
    conns: Vec<IVec3>,
    fx: Option<i32>,
    tick: u64,
}

#[derive(Clone, Copy)]
struct Selection {
    lift: IVec3,
    position: f32,
    conn: Option<IVec3>,
    shape: Shape,
}

#[derive(Clone, Copy)]
struct Ride {
    lift: IVec3,
    position: f32,
    conn: Option<IVec3>,
    flipped: bool,
    catching_up: i32,
}

#[derive(Default)]
struct Client {
    tick: u64,
    /// `loadedChains`: конвейеры, нарисованные за последние 60 тиков.
    seen: HashMap<IVec3, Seen>,
    /// `ChainConveyorConnectionHandler.firstPos/firstDim`.
    first: Option<(IVec3, String)>,
    selected: Option<Selection>,
    ride: Option<Ride>,
    /// `BlueprintOverlayRenderer`: цепи (сколько, хватает ли), пока подсказка жива.
    overlay: Option<(i32, bool)>,
    /// Контуры `Outliner`: (точки, цвет).
    lines: Vec<(DVec3, DVec3, u32)>,
    /// Строка состояния: что показано и когда отправлено.
    status: Option<(String, String, u64)>,
    hanging: HashSet<i32>,
    pending: Vec<ChainAct>,
    particles: Vec<(IVec3, Stats, i32)>,
}

static CLIENT: Mutex<Option<Client>> = Mutex::new(None);

fn with_client<R>(f: impl FnOnce(&mut Client) -> R) -> R {
    let mut g = CLIENT.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Client::default))
}

pub(crate) fn client_clear() {
    *CLIENT.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

pub(crate) fn on_sync(msg: ChainSync) {
    with_client(|c| c.hanging = msg.ids.into_iter().collect());
}

fn send(act: ChainAct) {
    with_client(|c| {
        if c.pending.len() < 64 {
            c.pending.push(act)
        }
    });
}

fn act(kind: u8, pos: IVec3, target: IVec3) -> ChainAct {
    ChainAct { kind, x: pos.x, y: pos.y, z: pos.z, tx: target.x, ty: target.y, tz: target.z, key: String::new(), color: String::new(), position: 0.0 }
}

const RED: &str = "#FF5555";
const GREEN: &str = "#55FF55";

/// `CreateLang.translate(..).sendStatus(player)`: строка над хотбаром. Одна и та же строка
/// подряд уходит серверу не чаще раза в секунду.
pub(crate) fn status(key: &str, color: &str) {
    let key = if key.is_empty() { String::new() } else if key.contains('.') && !key.starts_with("create.") && !key.starts_with("simulated.") && key != "mount.onboard" { format!("create.{key}") } else { key.to_owned() };
    let go = with_client(|c| {
        let same = c.status.as_ref().is_some_and(|(k, col, t)| *k == key && col == color && c.tick < t + 20);
        if !same {
            c.status = Some((key.clone(), color.to_owned(), c.tick));
        }
        !same
    });
    if go {
        let mut a = act(ACT_STATUS, IVec3::ZERO, IVec3::ZERO);
        a.key = key;
        a.color = color.to_owned();
        send(a);
    }
}

fn local_level(host: &dyn ClientHost) -> Option<LevelRef> {
    host.local_player().and_then(|p| p.entity().level(host))
}

fn state_string(host: &dyn ClientHost, pos: IVec3) -> Option<String> {
    let level = local_level(host)?;
    level.block_state(host, pos.to_array()).and_then(|b| host.block_state_string(b))
}

fn is_conveyor(host: &dyn ClientHost, pos: IVec3) -> bool {
    state_string(host, pos).is_some_and(|s| kinetics::block_of(&s) == CONVEYOR)
}

/// Соединения конвейера на клиенте (`null`, если там не конвейер).
fn client_conns(host: &dyn ClientHost, pos: IVec3) -> Option<Vec<IVec3>> {
    if !is_conveyor(host, pos) {
        return None;
    }
    let level = local_level(host)?;
    if let Some(d) = host.block_entity(level, pos.to_array()).and_then(|b| b.data(host)) {
        return Some(conns_of(&d));
    }
    Some(with_client(|c| c.seen.get(&pos).map(|s| s.conns.clone()).unwrap_or_default()))
}

pub(crate) fn held(host: &dyn ClientHost, hand: mod_api::Hand) -> Option<ItemStack> {
    let p = host.local_player()?;
    mod_api::LivingRef::new(p.entity()).hand_item(host, hand)
}

pub(crate) fn held_id(host: &dyn ClientHost, hand: mod_api::Hand) -> String {
    held(host, hand).map(|s| s.item().id(host)).unwrap_or_default()
}

fn holding(host: &dyn ClientHost, id: &str) -> bool {
    held_id(host, mod_api::Hand::Main) == id || held_id(host, mod_api::Hand::Off) == id
}

fn sneaking(host: &dyn ClientHost) -> bool {
    host.local_player().and_then(|p| p.entity().is_shift_key_down(host)).unwrap_or(false)
}

fn creative(host: &dyn ClientHost) -> bool {
    host.local_player().and_then(|p| p.is_creative(host)).unwrap_or(false)
}

fn dimension(host: &dyn ClientHost) -> String {
    local_level(host).and_then(|l| l.dimension().id(host)).unwrap_or_default()
}

fn look(host: &dyn ClientHost) -> DVec3 {
    let r = host.local_player().and_then(|p| p.entity().rotation(host)).unwrap_or([0.0, 0.0]);
    let (y, p) = ((r[0] as f64).to_radians(), (r[1] as f64).to_radians());
    DVec3::new(-y.sin() * p.cos(), -p.sin(), y.cos() * p.cos())
}

/// Цепей в инвентаре и во второй руке (клиент видит свой инвентарь).
fn chains_held(host: &dyn ClientHost) -> i32 {
    let Some(p) = host.local_player() else { return 0 };
    let mut n: i32 = p.inventory(host).unwrap_or_default().iter().filter(|s| s.item().id(host) == CHAIN).map(|s| s.count() as i32).sum();
    if held_id(host, mod_api::Hand::Off) == CHAIN {
        n += held(host, mod_api::Hand::Off).map_or(0, |s| s.count() as i32);
    }
    n
}

pub(crate) fn play_ui(host: &dyn ClientHost, id: &str, volume: f32, pitch: f32) {
    let s = mod_api::SoundPlay::ui(id).with_volume(volume).with_pitch(pitch);
    let _ = host.play_local_sound(&s, 0);
}

fn play_at(host: &dyn ClientHost, id: &str, at: DVec3, source: mod_api::SoundSource, volume: f32, pitch: f32) {
    let mut s = mod_api::SoundPlay::at(id, source, at.to_array());
    s.volume = volume;
    s.pitch = pitch;
    let _ = host.play_local_sound(&s, 0);
}

/// Отрисовка увидела конвейер: запомнить для выбора цепей; новая вспышка — частицы.
fn saw(pos: IVec3, nbt: &Compound) {
    let conns = conns_of(nbt);
    let fx = fx_of(nbt);
    with_client(|c| {
        let tick = c.tick;
        match c.seen.get_mut(&pos) {
            Some(s) => {
                if let Some((n, to)) = fx
                    && s.fx != Some(n)
                {
                    // `read`: DestroyEffect — частицы по цепи, которую порвали.
                    c.particles.push((pos, stats(pos, to, false), (to.as_dvec3().length() * 8.0).round() as i32));
                    s.fx = Some(n);
                }
                s.conns = conns;
                s.tick = tick;
            }
            None => {
                c.seen.insert(pos, Seen { conns, fx: fx.map(|f| f.0), tick });
            }
        }
    });
}

/// Тик клиента: выбор цепи, езда, соединение (порядок `ClientEvents`), пакеты.
pub(crate) fn client_tick(host: &mut dyn ClientHost) {
    with_client(|c| {
        c.tick += 1;
        c.overlay = None;
        c.lines.clear();
    });
    if host.local_player().is_none() {
        return;
    }
    // Пропавшие конвейеры (`remove` на клиенте): частицы по их цепям.
    let gone: Vec<(IVec3, Vec<IVec3>)> = with_client(|c| c.seen.iter().map(|(p, s)| (*p, s.conns.clone())).collect());
    for (p, conns) in gone {
        let alive = local_level(&*host).is_some_and(|l| !l.is_loaded(&*host, p.to_array())) || is_conveyor(&*host, p);
        if !alive {
            with_client(|c| {
                c.seen.remove(&p);
                for k in conns {
                    c.particles.push((p, stats(p, k, false), (k.as_dvec3().length() * 8.0).round() as i32));
                }
            });
        }
    }
    with_client(|c| {
        let t = c.tick;
        c.seen.retain(|_, s| t < s.tick + 60);
    });
    crate::chainpkg::client_tick();
    interaction_tick(&*host);
    riding_tick(host);
    connection_tick(&*host);
    particles(host);
    let out = with_client(|c| std::mem::take(&mut c.pending));
    if let Some(tok) = TO_SERVER.get() {
        for a in out {
            let _ = tok.send(host, &a);
        }
    }
}

fn particles(host: &mut dyn ClientHost) {
    let list = with_client(|c| std::mem::take(&mut c.particles));
    let Some(key) = PARTICLE.get().copied() else { return };
    for (pos, s, n) in list {
        // `spawnDestroyParticles`: частицы блока цепи, неподвижные.
        for p in points_along(pos, &s, n) {
            host.add_particle(&mod_api::ParticleOptions::block(key, CHAIN_SPRITE.into(), 0xFFFFFF), p.to_array(), [0.0; 3]);
        }
    }
}

static PARTICLE: OnceLock<mod_api::ParticleKey> = OnceLock::new();
static WRENCH_HELD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static HANG_POSE: OnceLock<mod_api::CustomArmPose> = OnceLock::new();

/// `ChainConveyorInteractionHandler.clientTick`.
fn interaction_tick(host: &dyn ClientHost) {
    let main = held_id(host, mod_api::Hand::Main);
    let wrench = holding(host, WRENCH);
    WRENCH_HELD.store(wrench, std::sync::atomic::Ordering::Relaxed);
    let active = wrench || main == crate::frogport::FROGPORT || crate::package::style_of(&main).is_some();
    if !active {
        with_client(|c| c.selected = None);
        return;
    }
    let dismantling = wrench && sneaking(host);
    let range = if creative(host) { 5.0 } else { 4.5 } + 1.0;
    let Some(from) = host.local_player().and_then(|p| p.entity().eye_position(host)).map(DVec3::from_array) else { return };
    let to = from + look(host) * range;
    let mut best = match host.crosshair_target() {
        Some(mod_api::CrosshairTarget::Block { hit, .. }) => DVec3::from_array(hit.point).distance_squared(from),
        Some(mod_api::CrosshairTarget::Entity { point, .. }) => DVec3::from_array(point).distance_squared(from),
        _ => (range - 1.0) * (range - 1.0),
    };
    let speeds: Vec<(IVec3, Vec<IVec3>)> = with_client(|c| c.seen.iter().map(|(p, s)| (*p, s.conns.clone())).collect());
    let mut sel: Option<Selection> = None;
    for (lift, conns) in speeds {
        let reversed = kinetics::world_speed(lift) < 0.0;
        for shape in shapes_of(lift, &conns, reversed) {
            if matches!(shape, Shape::Bb { .. }) && dismantling {
                continue;
            }
            let lv = lift.as_dvec3();
            let Some(hit) = shape.intersect(from - lv, to - lv) else { continue };
            let d = (hit + lv).distance_squared(from);
            if d > best {
                continue;
            }
            best = d;
            let position = shape.chain_position(hit);
            let conn = match shape {
                Shape::Obb { conn, .. } => Some(conn),
                Shape::Bb { .. } => None,
            };
            sel = Some(Selection { lift, position, conn, shape });
        }
    }
    with_client(|c| c.selected = sel);
}

/// Клик ПКМ/ЛКМ на клиенте: `ChainConveyorConnectionHandler.onRightClick`,
/// `onItemUsedOnBlock` и `ChainConveyorInteractionHandler.onUse`. Some — клик взят.
pub(crate) fn client_interaction(host: &mut dyn ClientHost, e: &mut mod_api::InteractionKeyMappingTriggeredEvent) -> Option<Flow> {
    if e.key != mod_api::InteractionKey::Use {
        return None;
    }
    // onRightClick: цепь в руке, выбран первый конвейер, Shift или промах — сброс выбора.
    if held_id(&*host, mod_api::Hand::Main) == CHAIN && with_client(|c| c.first.is_some()) {
        let missed = match host.crosshair_target() {
            Some(mod_api::CrosshairTarget::Block { pos, .. }) => !is_conveyor(&*host, IVec3::new(pos.x, pos.y, pos.z)),
            _ => false,
        };
        if sneaking(&*host) || missed {
            with_client(|c| c.first = None);
            status("chain_conveyor.selection_cleared", "");
            e.swing_hand = true;
            return Some(Flow::Cancel);
        }
    }
    // onUse: выбранная ключом цепь — ехать или (с Shift) снять; посылка — повесить;
    // лягушачий порт — запомнить место на цепи для установки.
    if let Some(s) = with_client(|c| c.selected) {
        let main = held_id(&*host, mod_api::Hand::Main);
        if holding(&*host, WRENCH) {
            if !sneaking(&*host) {
                embark(&*host, s.lift, s.position, s.conn);
            } else if let Some(conn) = s.conn {
                send(act(ACT_DISCONNECT, s.lift, s.lift + conn));
            }
        } else if main == crate::frogport::FROGPORT {
            let reversed = kinetics::world_speed(s.lift) < 0.0;
            crate::frogport::select_chain_target(s.lift, s.position, s.conn, crate::chainpkg::package_position(s.lift, s.position, s.conn, reversed));
        } else if crate::package::style_of(&main).is_some() {
            let mut a = act(ACT_PACKAGE_ADD, s.lift, s.conn.unwrap_or(IVec3::ZERO));
            a.position = s.position;
            send(a);
        }
        e.swing_hand = true;
        return Some(Flow::Cancel);
    }
    // `ChainPackageInteractionHandler.onUse`: посылку на цепи — в руку (не с ключом, цепью и портом).
    {
        let main = held_id(&*host, e.hand);
        if main != WRENCH && main != CHAIN && main != crate::frogport::FROGPORT && e.hand == mod_api::Hand::Main {
            let range = if creative(&*host) { 5.0 } else { 4.5 } + 1.0;
            if let Some(from) = host.local_player().and_then(|p| p.entity().eye_position(&*host)).map(DVec3::from_array) {
                let to = from + look(&*host) * range;
                let pk = crate::chainpkg::pick(&*host, from, to);
                if let Some((lift, conn, position)) = pk {
                    let mut a = act(ACT_PACKAGE_REMOVE, lift, conn.unwrap_or(IVec3::ZERO));
                    a.position = position;
                    send(a);
                    e.swing_hand = true;
                    return Some(Flow::Cancel);
                }
            }
        }
    }
    // onItemUsedOnBlock: цепь по конвейеру.
    let Some(mod_api::CrosshairTarget::Block { pos, .. }) = host.crosshair_target() else { return None };
    let pos = IVec3::new(pos.x, pos.y, pos.z);
    if !is_conveyor(&*host, pos) || held_id(&*host, e.hand) != CHAIN {
        return None;
    }
    let may_build = host.local_player().and_then(|p| p.may_build(&*host)).unwrap_or(true);
    if !may_build {
        return None;
    }
    e.swing_hand = false;
    if client_conns(&*host, pos).is_some_and(|c| c.len() >= (cfg::MAX_CHAIN_CONVEYOR_CONNECTIONS.get() as usize)) {
        status("chain_conveyor.cannot_add_more_connections", RED);
        return Some(Flow::Cancel);
    }
    let dim = dimension(&*host);
    let first = with_client(|c| c.first.clone());
    let Some((first, fdim)) = first.filter(|(_, d)| *d == dim) else {
        with_client(|c| c.first = Some((pos, dim)));
        e.swing_hand = true;
        return Some(Flow::Cancel);
    };
    let _ = fdim;
    let ok = validate_and_connect(&*host, first, pos, false);
    with_client(|c| c.first = None);
    if !ok {
        play_at(&*host, "create:deny", pos.as_dvec3() + 0.5, mod_api::SoundSource::Players, 1.0, 0.5);
        return Some(Flow::Cancel);
    }
    play_at(&*host, "minecraft:block.chain.place", pos.as_dvec3() + 0.5, mod_api::SoundSource::Blocks, 1.0, 0.8);
    Some(Flow::Cancel)
}

/// `validateAndConnect`.
fn validate_and_connect(host: &dyn ClientHost, first: IVec3, pos: IVec3, simulate: bool) -> bool {
    if !simulate && sneaking(host) {
        status("chain_conveyor.selection_cleared", "");
        return false;
    }
    let target = client_conns(host, pos);
    if let Err(e) = validate(first, pos, target.as_deref().unwrap_or(&[])) {
        if let Some(k) = e {
            status(k, RED);
        }
        return false;
    }
    if target.is_none() || client_conns(host, first).is_none() {
        status("chain_conveyor.blocks_invalid", RED);
        return false;
    }
    if !creative(host) {
        let cost = chain_cost(pos - first);
        let enough = chains_held(host) >= cost;
        if simulate {
            with_client(|c| c.overlay = Some((cost, enough)));
        }
        if !enough {
            status("chain_conveyor.not_enough_chains", RED);
            return false;
        }
    }
    if simulate {
        return true;
    }
    send(act(ACT_CONNECT, first, pos));
    status("", "");
    true
}

/// Восьмиугольник вокруг конвейера (`highlightConveyor`).
fn highlight(pos: IVec3, color: u32, out: &mut Vec<(DVec3, DVec3, u32)>) {
    let base = pos.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
    for y in [0.0, 1.0] {
        let v = |deg: f64| rot_y(DVec3::new(0.0, 0.125 + y * 0.75, 1.25), deg) + base;
        let mut prev = v(-22.5);
        for i in 0..8 {
            let p = v(22.5 + i as f64 * 45.0);
            out.push((prev, p, color));
            prev = p;
        }
    }
}

/// `ChainConveyorConnectionHandler.clientTick`.
fn connection_tick(host: &dyn ClientHost) {
    let Some((first, fdim)) = with_client(|c| c.first.clone()) else { return };
    if fdim != dimension(host) || !is_conveyor(host, first) {
        with_client(|c| c.first = None);
        status("chain_conveyor.selection_cleared", "");
        return;
    }
    if held_id(host, mod_api::Hand::Main) != CHAIN && held_id(host, mod_api::Hand::Off) != CHAIN {
        return;
    }
    let mut lines = Vec::new();
    let target = match host.crosshair_target() {
        Some(mod_api::CrosshairTarget::Block { pos, .. }) => Some(IVec3::new(pos.x, pos.y, pos.z)),
        _ => None,
    };
    let Some(pos) = target else {
        highlight(first, 0xFFFFFF, &mut lines);
        with_client(|c| c.lines.extend(lines));
        return;
    };
    if pos == first {
        highlight(first, 0xFFFFFF, &mut lines);
        with_client(|c| c.lines.extend(lines));
        status("chain_conveyor.select_second", "");
        return;
    }
    if !is_conveyor(host, pos) {
        highlight(first, 0xFFFFFF, &mut lines);
        with_client(|c| c.lines.extend(lines));
        return;
    }
    let ok = validate_and_connect(host, first, pos, true);
    if ok {
        status("chain_conveyor.valid_connection", GREEN);
    }
    let color = if ok { 0x95CD41 } else { 0xEA5C2B };
    highlight(first, color, &mut lines);
    highlight(pos, color, &mut lines);
    let from = pos.as_dvec3() + 0.5;
    let to = first.as_dvec3() + 0.5;
    let diff = from - to;
    if diff.length() >= 1.0 {
        let n = diff.normalize();
        let (from, to) = (from - n * 0.5, to + n * 0.5);
        let normal = diff.cross(DVec3::Y).normalize() * 0.875;
        lines.push((from + normal, to + normal, color));
        lines.push((from - normal, to - normal, color));
    }
    with_client(|c| c.lines.extend(lines));
}

/// `ChainConveyorRidingHandler.embark`.
fn embark(host: &dyn ClientHost, lift: IVec3, position: f32, conn: Option<IVec3>) {
    let flipped = kinetics::world_speed(lift) < 0.0;
    with_client(|c| c.ride = Some(Ride { lift, position, conn, flipped, catching_up: 20 }));
    status("mount.onboard", "");
    play_ui(host, "minecraft:block.chain.hit", 1.0, 0.5);
}

fn stop_riding(host: &dyn ClientHost) {
    if let Some(r) = with_client(|c| c.ride.take()) {
        send(act(ACT_STOP, r.lift, IVec3::ZERO));
    }
    play_ui(host, "minecraft:block.chain.hit", 0.75, 0.35);
}

/// `ChainConveyorRidingHandler.clientTick`.
fn riding_tick(host: &mut dyn ClientHost) {
    let Some(mut r) = with_client(|c| c.ride) else { return };
    if host.is_paused() {
        return;
    }
    if !holding(&*host, WRENCH) {
        stop_riding(&*host);
        return;
    }
    let Some(conns) = client_conns(&*host, r.lift).filter(|_| !sneaking(&*host)) else {
        stop_riding(&*host);
        return;
    };
    if r.conn.is_some_and(|k| !conns.contains(&k)) {
        stop_riding(&*host);
        return;
    }
    let Some(player) = host.local_player() else { return };
    let ent = player.entity();
    let (Some(at), Some(bb)) = (ent.position(&*host), ent.bounding_box(&*host)) else { return };
    let height = bb[1][1] - bb[0][1];
    let player_pos = DVec3::from_array(at) + DVec3::new(0.0, height + 0.5, 0.0);
    update_target(&*host, &mut r, &conns);
    let Some(conns) = client_conns(&*host, r.lift) else {
        with_client(|c| c.ride = Some(r));
        return;
    };
    let reversed = kinetics::world_speed(r.lift) < 0.0;
    let target = match r.conn {
        Some(k) if conns.contains(&k) => {
            let s = stats(r.lift, k, reversed);
            s.start + (s.end - s.start).normalize() * (s.length.min(r.position) as f64)
        }
        _ => r.lift.as_dvec3() + DVec3::new(0.5, 0.0, 0.5) + rot_y(DVec3::new(0.0, 0.25, 1.0), r.position as f64),
    };
    if r.catching_up > 0 {
        r.catching_up -= 1;
    }
    let diff = target - player_pos;
    if r.catching_up == 0 && (diff.length() > 3.0 || diff.y < -1.0) {
        with_client(|c| c.ride = Some(r));
        stop_riding(&*host);
        return;
    }
    // setDeltaMovement(v * 0.75 + diff * 0.25): клиент Horizon умеет только толкать игрока.
    let v = DVec3::from_array(ent.velocity(&*host).unwrap_or([0.0; 3]));
    let kick = v * 0.75 + diff * 0.25 - v;
    host.push_player([kick.x as f32, kick.y as f32, kick.z as f32]);
    let tick = with_client(|c| {
        c.ride = Some(r);
        c.tick
    });
    if tick % 10 == 0 {
        send(act(ACT_RIDE, r.lift, IVec3::ZERO));
    }
}

/// `updateTargetPosition`.
fn update_target(host: &dyn ClientHost, r: &mut Ride, conns: &[IVec3]) {
    let speed = kinetics::world_speed(r.lift);
    let reversed = speed < 0.0;
    let per_tick = speed / 360.0;
    let distance = per_tick.abs();
    let degrees = (per_tick / (std::f32::consts::PI * 1.5)) * 360.0;
    if let Some(k) = r.conn {
        let s = stats(r.lift, k, reversed);
        if r.flipped != (speed < 0.0) {
            r.flipped = speed < 0.0;
            r.lift += k;
            r.position = s.length - r.position;
            r.conn = Some(-k);
            return;
        }
        r.position += distance;
        r.position = s.length.min(r.position);
        if r.position < s.length {
            return;
        }
        if is_conveyor(host, r.lift + k) {
            r.position = wrap_angle(s.tangent + 180.0 + 2.0 * 35.0 * if reversed { -1.0 } else { 1.0 });
            r.lift += k;
            r.conn = None;
        }
        return;
    }
    let prev = r.position;
    r.position = wrap_angle(r.position + degrees);
    let lookv = look(host).normalize();
    let mut nearest = IVec3::ZERO;
    let mut best = f64::MAX;
    for k in conns {
        let d = k.as_dvec3().normalize().distance_squared(lookv);
        if d > best {
            continue;
        }
        nearest = *k;
        best = d;
    }
    if nearest == IVec3::ZERO {
        return;
    }
    let off = stats(r.lift, nearest, reversed).tangent;
    if !threshold_crossed(r.position, prev, off, reversed) {
        return;
    }
    r.position = 0.0;
    r.conn = Some(nearest);
}

// ───────────────────────── отрисовка ─────────────────────────

/// `ChainConveyorRenderer`/`ChainConveyorVisual`: вал крутится, колесо и кожухи стоят, цепи
/// бегут.
pub(crate) fn submit(host: &dyn ClientHost, draw: &mut dyn mod_api::BlockEntityDrawContext, nbt: &Compound, pos: IVec3, speed: f32) {
    let scene = crate::ponder::show::frame().is_some();
    if !scene {
        saw(pos, nbt);
    }
    let conns = conns_of(nbt);
    crate::chainpkg::submit(host, draw, nbt, pos, &conns);
    crate::create::spin(draw, [0.0, 1.0, 0.0], [0.5; 3], speed * 0.3, kinetics::phase(kinetics::Kind::Shaft, 1, pos));
    crate::create::draw_model(draw, SHAFT_MODEL, &[], None);
    draw.still();
    crate::create::draw_model(draw, WHEEL_MODEL, &[], None);
    let reversed = speed < 0.0;
    // Бег цепи: время / (360 / |скорость|), по модулю 1.
    let mut time = if speed == 0.0 { 0.0 } else { (draw.animation_time() / (360.0 / speed.abs() as f64)) as f32 };
    time %= 1.0;
    if time < 0.0 {
        time += 1.0;
    }
    let animation = time - 0.5;
    let camera = DVec3::from_array(crate::look::camera().0);
    for c in &conns {
        let s = stats(pos, *c, reversed);
        let diff = s.end - s.start;
        let yaw = RAD_TO_DEG * diff.x.atan2(diff.z) as f32;
        let pitch = RAD_TO_DEG * diff.y.atan2(DVec3::new(diff.x, 0.0, diff.z).length()) as f32;
        draw.push();
        draw.rotate_about([0.0, 1.0, 0.0], yaw, [0.5; 3]);
        crate::create::draw_model(draw, GUARD_MODEL, &[], None);
        draw.pop();
        let start = s.start - (pos.as_dvec3() + 0.5);
        let mid = pos.as_dvec3() + 0.5 + c.as_dvec3() * 0.5;
        let far = !scene && !camera.distance_squared(mid).lt(&(MIP_DISTANCE * MIP_DISTANCE));
        // center, translate(start), rotY(yaw), rotX(90 - pitch), rotY(45), translate(0, 8/16, 0),
        // uncenter, translate(0.5, 0, 0.5) — углы считаются здесь, без поворотов позы.
        let place = chain_place(start + DVec3::splat(0.5), yaw, pitch);
        render_chain(draw, animation, s.length, far, &place);
    }
}

/// Переход из координат цепи (ось Y) в координаты блока: начало `origin`, повороты
/// `rotY(yaw) · rotX(90 − pitch) · rotY(45)`.
fn chain_place(origin: DVec3, yaw: f32, pitch: f32) -> impl Fn(DVec3) -> DVec3 {
    let (yaw, tilt) = (yaw as f64, (90.0 - pitch) as f64);
    move |p: DVec3| origin + rot_y(rot_x(rot_y(p, 45.0), tilt), yaw)
}

/// `ChainConveyorRenderer.renderChain`: две скрещенные полосы цепи длиной `length` вдоль её
/// оси. Атлас не повторяет текстуру — полоса режется на куски по одному повтору. `place` —
/// из координат цепи (ось Y, центр в 0) в координаты блока.
fn render_chain(draw: &mut dyn mod_api::BlockEntityDrawContext, animation: f32, length: f32, far: bool, place: &dyn Fn(DVec3) -> DVec3) {
    let r = if far { 1.0 / 16.0 } else { 1.5 / 16.0 };
    let (min_u, max_u) = if far { (3.0, 4.0) } else { (0.0, 3.0) };
    let uo = if far { 0.0 } else { 3.0 };
    let pt = |x: f32, y: f32, z: f32| {
        let v = place(DVec3::new(x as f64, y as f64, z as f64));
        [v.x as f32, v.y as f32, v.z as f32]
    };
    let piece = |draw: &mut dyn mod_api::BlockEntityDrawContext, a: (f32, f32), b: (f32, f32), top: f32, bot: f32, uv: [f32; 4]| {
        // Как `renderQuad`: верх A (maxU, minV), низ A (maxU, maxV), низ B (minU, maxV), верх B
        // (minU, minV) — то же, начиная с B, с UV по возрастанию.
        let c = [pt(b.0, top, b.1), pt(b.0, bot, b.1), pt(a.0, bot, a.1), pt(a.0, top, a.1)];
        draw.quad(CHAIN_SPRITE, c, uv, 0xFFFFFF);
    };
    let strip = |draw: &mut dyn mod_api::BlockEntityDrawContext, a: (f32, f32), b: (f32, f32), u0: f32, u1: f32| {
        if far {
            piece(draw, a, b, length, 0.0, [u0, 0.0, u1, 1.0]);
            return;
        }
        // v(y) = animation + (length - y); куски между целыми v. Перебор целых границ —
        // число кусков ограничено, даже если округление сводит границы вместе.
        let (start, end) = (animation, animation + length);
        let mut v0 = start;
        let mut k = start.floor() as i32 + 1;
        while v0 < end && k <= end.ceil() as i32 + 1 {
            let v1 = (k as f32).min(end);
            let cell = (k - 1) as f32;
            if v1 > v0 {
                let (y_top, y_bot) = (length - (v0 - animation), (length - (v1 - animation)).max(0.0));
                piece(draw, a, b, y_top, y_bot, [u0, (v0 - cell) * 16.0, u1, (v1 - cell) * 16.0]);
            }
            v0 = v1;
            k += 1;
        }
    };
    let (p0, p1, p2, p3) = ((0.0, r), (r, 0.0), (-r, 0.0), (0.0, -r));
    strip(draw, p0, p3, min_u, max_u);
    strip(draw, p1, p2, min_u + uo, max_u + uo);
}

/// Контуры: выбор второго конвейера и выбранная ключом цепь (`drawCustomBlockSelection`).
pub(crate) fn draw_world(out: &mut Vec<mod_api::WorldLine>) {
    let (lines, sel) = with_client(|c| (c.lines.clone(), c.selected));
    for (a, b, color) in lines {
        out.push(mod_api::WorldLine::new(a.to_array(), b.to_array(), 0xFF00_0000 | color, 2.0, mod_api::WorldDepth::Tested));
    }
    let Some(s) = sel else { return };
    if !WRENCH_HELD.load(std::sync::atomic::Ordering::Relaxed) {
        // `Outliner.chaseAABB("ChainPointSelection", AABB(p, p))`: белая точка.
        let reversed = kinetics::world_speed(s.lift) < 0.0;
        let p = crate::chainpkg::package_position(s.lift, s.position, s.conn, reversed);
        let d = 1.0 / 12.0;
        for (a, b) in box_edges(p - DVec3::splat(d), p + DVec3::splat(d)) {
            out.push(mod_api::WorldLine::new(a.to_array(), b.to_array(), 0xFFFF_FFFF, 2.0, mod_api::WorldDepth::Tested));
        }
    }
    let base = s.lift.as_dvec3();
    let mut push = |a: DVec3, b: DVec3| out.push(mod_api::WorldLine::new((base + a).to_array(), (base + b).to_array(), 0x6600_0000, 2.0, mod_api::WorldDepth::Tested));
    match s.shape {
        Shape::Obb { lo, hi, .. } => {
            for (a, b) in box_edges(lo, hi) {
                push(s.shape.transform(a), s.shape.transform(b));
            }
        }
        Shape::Bb { .. } => {
            for (a, b) in interaction_edges() {
                push(a, b);
            }
        }
    }
}

pub(crate) fn box_edges(lo: DVec3, hi: DVec3) -> Vec<(DVec3, DVec3)> {
    let p = |x: bool, y: bool, z: bool| DVec3::new(if x { hi.x } else { lo.x }, if y { hi.y } else { lo.y }, if z { hi.z } else { lo.z });
    let mut out = Vec::new();
    for a in [false, true] {
        for b in [false, true] {
            out.push((p(false, a, b), p(true, a, b)));
            out.push((p(a, false, b), p(a, true, b)));
            out.push((p(a, b, false), p(a, b, true)));
        }
    }
    out
}

/// Рёбра `AllShapes.CHAIN_CONVEYOR_INTERACTION` (объединение коробок), как их рисует
/// `VoxelShape.forAllEdges`: по сетке в 1/16 блока.
fn interaction_edges() -> Vec<(DVec3, DVec3)> {
    static EDGES: OnceLock<Vec<(DVec3, DVec3)>> = OnceLock::new();
    EDGES
        .get_or_init(|| {
            // Клетки −10..26 по X/Z, 0..16 по Y.
            let boxes: [[i32; 6]; 4] = [[-10, 2, 0, 26, 14, 16], [0, 2, -10, 16, 14, 26], [-5, 2, -5, 21, 14, 21], [0, 0, 0, 16, 16, 16]];
            let filled = |x: i32, y: i32, z: i32| boxes.iter().any(|b| x >= b[0] && x < b[3] && y >= b[1] && y < b[4] && z >= b[2] && z < b[5]);
            let lo = [-10, 0, -10];
            let hi = [26, 16, 26];
            let mut out = Vec::new();
            for axis in 0..3 {
                let (b, c) = ((axis + 1) % 3, (axis + 2) % 3);
                for gb in lo[b]..=hi[b] {
                    for gc in lo[c]..=hi[c] {
                        let mut run: Option<i32> = None;
                        for ga in lo[axis]..=hi[axis] {
                            let edge = ga < hi[axis] && {
                                let cell = |db: i32, dc: i32| {
                                    let mut p = [0; 3];
                                    p[axis] = ga;
                                    p[b] = gb + db;
                                    p[c] = gc + dc;
                                    filled(p[0], p[1], p[2])
                                };
                                let (q00, q10, q01, q11) = (cell(-1, -1), cell(0, -1), cell(-1, 0), cell(0, 0));
                                let n = [q00, q10, q01, q11].iter().filter(|v| **v).count();
                                n == 1 || n == 3 || (n == 2 && q00 == q11)
                            };
                            match (edge, run) {
                                (true, None) => run = Some(ga),
                                (false, Some(s)) => {
                                    let mut a = [0.0; 3];
                                    let mut z = [0.0; 3];
                                    a[axis] = s as f64 / 16.0;
                                    z[axis] = ga as f64 / 16.0;
                                    a[b] = gb as f64 / 16.0;
                                    z[b] = gb as f64 / 16.0;
                                    a[c] = gc as f64 / 16.0;
                                    z[c] = gc as f64 / 16.0;
                                    out.push((DVec3::from_array(a), DVec3::from_array(z)));
                                    run = None;
                                }
                                _ => {}
                            }
                        }
                    }
                }
            }
            out
        })
        .clone()
}

/// `hideVanillaBlockSelection`: при выбранной цепи ванильной рамки нет.
pub(crate) fn hide_highlight() -> bool {
    with_client(|c| c.selected.is_some())
}

/// `BlueprintOverlayRenderer.renderOverlay` для цепей: ячейки с цепями над хотбаром.
pub(crate) fn hud(host: &dyn ClientHost, draw: &mut dyn DrawContext, gui_hidden: bool) {
    if gui_hidden || host.mod_screen().is_some() {
        return;
    }
    let Some((count, ok)) = with_client(|c| c.overlay) else { return };
    let Some(key) = mod_api::Identifier::parse(CHAIN).ok().and_then(|i| host.item_key(&i)) else { return };
    let mut stacks = Vec::new();
    let mut n = count;
    while n > 0 {
        stacks.push(n.min(64));
        n -= 64;
    }
    let size = draw.size();
    let w = 21.0 * stacks.len() as f32;
    let mut x = ((size[0] - w) / 2.0).floor();
    let y = size[1] - 100.0;
    for c in stacks {
        let src = if ok { [0.0, 46.0, 22.0, 22.0] } else { [0.0, 68.0, 22.0, 22.0] };
        draw.sprite("create:gui/widgets", src, [x, y, 22.0, 22.0], None);
        if let Some(st) = ItemStack::new(key, c as u32) {
            if ok {
                let text = if c > 1 { Some(c.to_string()) } else { None };
                match text {
                    Some(t) => draw.gui_draw_item_with(&st, [x + 3.0, y + 3.0], Some(&t)),
                    None => {
                        draw.item_stack(&st, [x + 3.0, y + 3.0], 16.0);
                    }
                }
            } else {
                draw.gui_draw_item_with(&st, [x + 3.0, y + 3.0], Some(&format!("\u{a7}6{c}")));
            }
        }
        x += 21.0;
    }
}

// ───────────────────────── поза игрока на цепи ─────────────────────────

pub(crate) fn register(r: &mut dyn mod_api::Registrar) {
    let _ = PARTICLE.set(r.particle_key("minecraft:block"));
    let _ = HANG_POSE.set(r.register_arm_pose("physblock:chain_hang", true, true));
}

/// `PlayerSkyhookRenderer`: висящий на цепи держит ключ над головой.
pub(crate) fn arm_pose(e: &mut mod_api::GetArmPoseEvent<'_>) -> Option<mod_api::ArmPose> {
    if !with_client(|c| c.hanging.contains(&(e.entity_id as i32))) {
        return None;
    }
    HANG_POSE.get().map(|p| mod_api::ArmPose::Custom(*p))
}

/// `setHangingPose`: рука с ключом — вверх (−150°, наклон 15°), другая отведена (−20°) и
/// качается. Тело, голову и ноги Horizon не даёт повернуть.
pub(crate) fn arm_pose_transform(host: &dyn ClientHost, e: &mut mod_api::ArmPoseTransformEvent<'_>) {
    if HANG_POSE.get().is_none_or(|p| *p != e.pose) {
        return;
    }
    let h = e.humanoid;
    let rideable = h.main_hand.is_some_and(|s| s.item().id(host) == WRENCH);
    let left_main = h.main_arm_left ^ !rideable;
    let time = with_client(|c| c.tick) as f32;
    let main_cycle = ((time + 10.0) * 0.3 / std::f32::consts::PI).sin();
    let limb_cycle = (time * 0.3 / std::f32::consts::PI).sin();
    let body_swing = (15.0 + main_cycle * 10.0).to_radians() * if left_main { -1.0 } else { 1.0 };
    let limb_swing = (limb_cycle * 15.0).to_radians();
    let sg = if left_main { -1.0 } else { 1.0 };
    let hanging = [-(150.0f32).to_radians(), 0.0, sg * 15.0f32.to_radians()];
    let other = [0.0, 0.0, sg * -(20.0f32).to_radians() + 0.5 * body_swing + limb_swing];
    let (left, right) = if left_main { (hanging, other) } else { (other, hanging) };
    if e.right_arm {
        e.angles.right = right;
    } else {
        e.angles.left = left;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cost_like_create() {
        assert_eq!(chain_cost(IVec3::new(3, 0, 0)), 1);
        assert_eq!(chain_cost(IVec3::new(10, 0, 0)), 4);
        assert_eq!(chain_cost(IVec3::new(32, 0, 0)), 13);
        assert_eq!(chain_cost(IVec3::new(1, 0, 0)), 1);
    }

    #[test]
    fn validation_like_create() {
        let o = IVec3::ZERO;
        assert_eq!(validate(o, o, &[]), Err(None));
        assert_eq!(validate(o, IVec3::new(2, 0, 0), &[]), Err(Some("chain_conveyor.too_close")));
        assert_eq!(validate(o, IVec3::new(32, 0, 0), &[]), Err(Some("chain_conveyor.too_far")));
        assert_eq!(validate(o, IVec3::new(5, 6, 0), &[]), Err(Some("chain_conveyor.too_steep")));
        assert_eq!(validate(o, IVec3::new(1, 5, 0), &[]), Err(Some("chain_conveyor.cannot_connect_vertically")));
        assert_eq!(validate(o, IVec3::new(5, 0, 0), &[IVec3::new(-5, 0, 0)]), Err(Some("chain_conveyor.already_connected")));
        assert_eq!(validate(o, IVec3::new(5, 0, 0), &[IVec3::X * 3; 4]), Err(Some("chain_conveyor.cannot_add_more_connections")));
        assert_eq!(validate(o, IVec3::new(5, 3, 0), &[]), Ok(()));
    }

    #[test]
    fn stats_leave_wheel_at_tangent() {
        let s = stats(IVec3::ZERO, IVec3::new(5, 0, 0), false);
        assert!((s.tangent - 55.0).abs() < 1e-4);
        assert!((s.start.y - 6.0 / 16.0).abs() < 1e-9);
        // Ветви цепи параллельны линии между конвейерами.
        assert!((s.end - s.start).normalize().dot(DVec3::X) > 0.999);
    }

    #[test]
    fn threshold_crossing() {
        assert!(threshold_crossed(11.0, 9.0, 10.0, false));
        assert!(!threshold_crossed(9.5, 9.0, 10.0, false));
        assert!(threshold_crossed(9.0, 11.0, 10.0, true));
    }

    #[test]
    fn clip_enters_box() {
        let hit = aabb_clip(DVec3::ZERO, DVec3::ONE, DVec3::new(-1.0, 0.5, 0.5), DVec3::new(2.0, 0.5, 0.5));
        assert_eq!(hit, Some(DVec3::new(0.0, 0.5, 0.5)));
        assert_eq!(aabb_clip(DVec3::ZERO, DVec3::ONE, DVec3::splat(0.5), DVec3::new(2.0, 0.5, 0.5)), None);
    }

    #[test]
    fn chains_carry_rotation() {
        use kinetics::{Kind, Node};
        let conv = Node { kind: Kind::ChainConveyor, axis: 1, dir: 0, reversed: false, rpm: 0 };
        let mut nodes = HashMap::new();
        // Мотор под конвейером A смотрит вверх; B и C — на цепях.
        nodes.insert(IVec3::NEG_Y, Node { kind: Kind::Motor, axis: 1, dir: 1, reversed: false, rpm: 32 });
        let (a, b, c) = (IVec3::ZERO, IVec3::new(6, 0, 0), IVec3::new(6, 2, 7));
        for p in [a, b, c] {
            nodes.insert(p, conv);
        }
        let mut links = HashMap::new();
        links.insert(a, vec![b]);
        links.insert(b, vec![a, c]);
        links.insert(c, vec![b]);
        let (sp, _) = kinetics::solve_nets_with(&nodes, &links);
        assert_eq!(sp.get(&b), Some(&32.0));
        assert_eq!(sp.get(&c), Some(&32.0));
        // Связь только с одной стороны — не связь.
        links.insert(c, vec![]);
        let (sp, _) = kinetics::solve_nets_with(&nodes, &links);
        assert_eq!(sp.get(&c), None);
    }

    #[test]
    fn chain_strip_runs_from_start_to_end() {
        let pos = IVec3::new(3, 64, -2);
        for c in [IVec3::new(6, 0, 0), IVec3::new(-4, 3, 5), IVec3::new(0, -2, -7)] {
            let s = stats(pos, c, false);
            let d = s.end - s.start;
            let yaw = RAD_TO_DEG * d.x.atan2(d.z) as f32;
            let pitch = RAD_TO_DEG * d.y.atan2(DVec3::new(d.x, 0.0, d.z).length()) as f32;
            let place = chain_place(s.start - pos.as_dvec3(), yaw, pitch);
            let end = place(DVec3::new(0.0, s.length as f64, 0.0)) + pos.as_dvec3();
            assert!(end.distance(s.end) < 1e-3, "{c}: {end} != {}", s.end);
        }
    }

    #[test]
    fn interaction_outline_has_edges() {
        let e = interaction_edges();
        assert!(!e.is_empty());
        // Нижний квадрат блока (0..1) снаружи креста: ребро y=0 от x=0 до x=1 при z=0.
        assert!(e.iter().any(|(a, b)| *a == DVec3::new(0.0, 0.0, 0.0) && *b == DVec3::new(1.0, 0.0, 0.0)));
    }
}
