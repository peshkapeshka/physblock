//! Клики по блокам других модов на телах — от лица настоящего игрока.
//!
//! Блок тела стоит на участке настоящим блоком. По блокам игры и Create кликает служебный
//! игрок (`plotsrv::use_on`), а блокам других модов нужен сам кликнувший: они открывают ему
//! меню, помнят его сеанс и проверяют, рядом ли он. Поэтому клиент отправляет обычный клик
//! игры по клетке участка, а сервер на время клика ставит игрока у этой клетки так же, как он
//! стоит у тела. Пока меню открыто, другим модам его место тоже называется на участке.

use crate::client::{self, ActionMsg, AimHit};
use crate::{kinetics, plot};
use mod_api::{ClientHost, EntityRef, Hand, PlayerRef};
use rapier3d_f64::glamx::{DVec3, IVec3};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{LazyLock, Mutex, MutexGuard};

/// Блок или предмет не из игры и не из семейства Create.
pub fn foreign(id: &str) -> bool {
    let ns = kinetics::block_of(id).split_once(':').map_or("minecraft", |(n, _)| n);
    !matches!(ns, "minecraft" | "create" | "simulated" | "aeronautics" | "offroad" | "physblock")
}

// ───────────────────────── клиент ─────────────────────────

/// Попадание клика по клетке участка: клетка, грань, точка.
#[derive(Clone, Copy, Debug)]
pub struct PlotHit {
    pub pos: [i32; 3],
    pub face: [i32; 3],
    pub point: [f64; 3],
}

thread_local! {
    static CLICK: Cell<Option<PlotHit>> = const { Cell::new(None) };
    static NO_AIR_USE: Cell<bool> = const { Cell::new(false) };
}

/// Цель обычного клика игры на этот тик (миксин прицела).
pub fn click() -> Option<PlotHit> {
    CLICK.with(|c| c.get())
}

/// Предмет игры в руке: после клика по телу его «использование в воздух» не нужно (ведро
/// вылилось бы в мир за телом).
pub fn no_air_use() -> bool {
    NO_AIR_USE.with(|c| c.get())
}

/// Цель игры `ask`, если о прицеле спрашивает чужой мод `owner` (подсказки вроде Jade). Самому physblock и его
/// аддонам отвечает игра: постройки они спрашивают у нас.
pub fn guest_asks<T>(owner: Option<&str>, ask: impl FnOnce() -> T) -> Option<T> {
    thread_local!(static ASKING: Cell<bool> = const { Cell::new(false) });
    if ASKING.get() || !guest(owner) {
        return None;
    }
    ASKING.set(true);
    let answer = ask();
    ASKING.set(false);
    Some(answer)
}

fn guest(owner: Option<&str>) -> bool {
    owner.is_some_and(|o| !o.starts_with("physblock"))
}

/// Блок постройки под прицелом на её участке, если постройка ближе цели игры — та в `at` от глаз `eye`.
pub fn guest_target(eye: [f64; 3], at: Option<[f64; 3]>) -> Option<PlotHit> {
    let hit = client::aimed()?;
    let far = at.map(|p| DVec3::from_array(p).distance(DVec3::from_array(eye)));
    if far.is_some_and(|far| far <= hit.distance) {
        return None;
    }
    let base = kinetics::client_plot(hit.body)?;
    let point = base.as_dvec3() + hit.local.clamp(hit.cell.as_dvec3(), hit.cell.as_dvec3() + 1.0);
    Some(PlotHit { pos: (base + hit.cell).to_array(), face: hit.normal.to_array(), point: point.to_array() })
}

/// Клик по блоку выполнен: прицел снова обычный.
pub fn click_done() {
    CLICK.with(|c| c.set(None));
}

pub(crate) fn clear_click() {
    click_done();
    NO_AIR_USE.with(|c| c.set(false));
}

/// Блоки Create, чей клик по телу разбирает сам мод (`run_action`): сборщик, контроллер,
/// крепление колеса, сиденья, пульт поезда.
fn own_click(block: &str) -> bool {
    block == kinetics::ASSEMBLER
        || block == crate::controls::ID
        || block == crate::wheel::MOUNT
        || block == crate::railway::train::controls::ID
        || block.ends_with("_seat")
}

/// Блок Create, по которому на теле кликает сам игрок: окна и списки ему открываются только так.
fn create_click(state: &str, held: &str, train: bool) -> bool {
    let block = kinetics::block_of(state);
    let family = !foreign(state) && !block.starts_with("minecraft:") && block.contains(':');
    // Ключ, сцепка верёвки, клей и расписание кондуктору — свои пути.
    // Копикету ключ нужен настоящий: он снимает с него материал.
    let tool = held == "create:wrench" && !crate::copycats::is_copycat(state) || matches!(held, "create:super_glue" | "simulated:honey_glue" | "create:schedule") || held == crate::rope::COUPLING;
    family && !own_click(block) && !tool && !(train && block == crate::burner::BURNER)
}

/// Блоки игры, чьё окно открывает только клик самого игрока: меню у них нет или оно не в блок-сущности,
/// поэтому служебный игрок (`plotsrv::use_on`) открыть его не может.
const WINDOWS: [&str; 11] = [
    "minecraft:crafting_table",
    "minecraft:stonecutter",
    "minecraft:grindstone",
    "minecraft:smithing_table",
    "minecraft:loom",
    "minecraft:cartography_table",
    "minecraft:anvil",
    "minecraft:chipped_anvil",
    "minecraft:damaged_anvil",
    "minecraft:enchanting_table",
    "minecraft:beacon",
];

/// Верстак, станция или кафедра с книгой: клик по ним открывает окно.
fn opens_window(state: &str) -> bool {
    let block = kinetics::block_of(state);
    WINDOWS.contains(&block) || block == "minecraft:lectern" && kinetics::prop(state, "has_book") == Some("true")
}

/// Клик по блоку игры или Create `state` делает сам игрок. `block` — в руке блок: с Shift он ставится рядом,
/// а на вагон — только своим путём. Окно станции открывается и с блоком в руке.
fn player_click(state: &str, held: &str, block: bool, sneaking: bool, train: bool) -> bool {
    // Ключ и клей у построек свои, как и у блоков Create.
    let tool = matches!(held, "create:wrench" | "create:super_glue" | "simulated:honey_glue" | "create:schedule") || held == crate::rope::COUPLING;
    if opens_window(state) && !tool {
        return !(block && sneaking);
    }
    (create_click(state, held, train) || crate::api::clicks::needs_player(kinetics::block_of(state))) && !(block && (sneaking || train))
}

/// ПКМ по клетке тела: выполнить его обычным кликом игры? Да — если блок или предмет в руке
/// чужой либо это блок Create, и у клиента есть настоящий блок участка.
pub(crate) fn client_click(host: &dyn ClientHost, hit: &AimHit, hand: Hand) -> bool {
    clear_click();
    let Some(player) = host.local_player() else { return false };
    let living = mod_api::LivingRef::new(player.entity());
    let held = living.hand_item(host, hand);
    let held_id = held.as_ref().map(|s| s.item().id(host).to_string()).unwrap_or_default();
    let Some(state) = client::cell_state(hit.body, hit.cell) else { return false };
    let train = client::is_train(hit.body);
    let block = held.as_ref().is_some_and(|s| host.item_block(s.item()).is_some());
    let sneaking = player.entity().is_shift_key_down(host).unwrap_or(false);
    let ours = player_click(&state, &held_id, block, sneaking, train);
    let target = foreign(&state) || ours;
    // Пушки стреляют и вплотную к постройке: сначала клик по её блоку, как по блоку мира, потом выстрел.
    let gun = held_id == crate::potato::CANNON;
    if !target && !gun && !foreign(&held_id) && !crate::api::clicks::acts(&held_id) {
        return false;
    }
    let Some(base) = kinetics::client_plot(hit.body) else { return gun };
    let pos = base + hit.cell;
    let Some(level) = player.entity().level(host) else { return false };
    let real = level.block_state(host, pos.to_array()).and_then(|b| host.block_state_string(b));
    if real.is_none_or(|s| kinetics::block_of(&s) != kinetics::block_of(&state)) {
        return gun;
    }
    // Вагон растёт только своим путём (права, журнал): на него чужой клик — лишь открыть блок.
    if train {
        if !target || (block && (sneaking || !opens_window(&state) && host.block_entity(level, pos.to_array()).is_none())) {
            return gun;
        }
    }
    let point = base.as_dvec3() + hit.local.clamp(hit.cell.as_dvec3(), hit.cell.as_dvec3() + 1.0);
    CLICK.with(|c| c.set(Some(PlotHit { pos: pos.to_array(), face: hit.normal.to_array(), point: point.to_array() })));
    NO_AIR_USE.with(|c| c.set(!foreign(&held_id) && !gun));
    true
}

// ───────────────────────── сервер: игрок у клетки участка ─────────────────────────

/// Где игрок стоит, пока выполняется его клик по участку.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stand {
    pub position: [f64; 3],
    pub yaw: f32,
    pub pitch: f32,
}

#[derive(Clone, Copy, Debug)]
struct Shift {
    index: usize,
    old: Stand,
    new: Stand,
    pos: [i32; 3],
    face: [i32; 3],
}

thread_local! {
    static SHIFTS: RefCell<Vec<Shift>> = const { RefCell::new(Vec::new()) };
}

/// Взгляд игры (градусы) → направление.
fn look(yaw: f32, pitch: f32) -> DVec3 {
    let (y, p) = (f64::from(yaw).to_radians(), f64::from(pitch).to_radians());
    DVec3::new(-y.sin() * p.cos(), -p.sin(), y.cos() * p.cos())
}

/// Место игрока у клетки участка `pos`: так же, как он стоит у тела в мире. None — клетка не
/// на участке тела измерения `dim` или игрок уже там (служебный игрок).
pub fn stand_at(dim: &str, pos: [i32; 3], at: Stand, eye: [f64; 3]) -> Option<Stand> {
    if !plot::in_area(pos[0], pos[2]) || plot::in_area(eye[0].floor() as i32, eye[2].floor() as i32) {
        return None;
    }
    let (base, pose) = plot::body_at(dim, IVec3::from_array(pos))?;
    let e = base.as_dvec3() + pose.to_local(DVec3::from_array(eye));
    let (yaw, pitch) = crate::plotsrv::look_angles(pose.rotation.inverse() * look(at.yaw, at.pitch));
    let position = DVec3::from_array(at.position) + (e - DVec3::from_array(eye));
    Some(Stand { position: position.to_array(), yaw, pitch })
}

/// Клик по участку начался: игрок `index` стоит в `new`, раньше стоял в `old`.
pub fn begin(index: usize, old: Stand, new: Stand, pos: [i32; 3], face: [i32; 3]) {
    SHIFTS.with(|s| s.borrow_mut().push(Shift { index, old, new, pos, face }));
}

/// Клик игрока `index` кончился: куда его вернуть. Если блок сам перенёс игрока — остаётся
/// там, куда перенёс; с участка — к телу.
pub fn end(index: usize, position: impl FnOnce() -> Option<[f64; 3]>) -> Option<Stand> {
    let s = SHIFTS.with(|s| {
        let mut s = s.borrow_mut();
        let i = s.iter().rposition(|x| x.index == index)?;
        Some(s.remove(i))
    })?;
    let p = IVec3::from_array(s.pos);
    // Клик мог изменить блок и поставить соседний.
    plot::push_change(p);
    plot::push_change(p + IVec3::from_array(s.face));
    let now = position()?;
    if now == s.new.position {
        return Some(s.old);
    }
    let position = plot::plot_to_world(now).map_or(now, |(_, p)| p.to_array());
    Some(Stand { position, ..s.old })
}

// ───────────────────────── сервер: открытое меню ─────────────────────────

struct Session {
    dim: String,
    pos: IVec3,
    entity: EntityRef,
    /// Сколько тиков меню уже нет.
    closed: u32,
}

static SESSIONS: LazyLock<Mutex<HashMap<u128, Session>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
static OPEN: AtomicUsize = AtomicUsize::new(0);
/// Меню может открыться не в том же тике, что клик.
const GRACE: u32 = 10;

fn sessions() -> MutexGuard<'static, HashMap<u128, Session>> {
    SESSIONS.lock().unwrap_or_else(|e| e.into_inner())
}

/// Игрок кликнул по блоку участка: пока его меню открыто, он «стоит» у этого блока.
pub fn opened(uuid: u128, entity: EntityRef, dim: &str, pos: [i32; 3]) {
    let mut s = sessions();
    s.insert(uuid, Session { dim: dim.to_owned(), pos: IVec3::from_array(pos), entity, closed: 0 });
    OPEN.store(s.len(), Ordering::Relaxed);
}

/// Каждый тик: есть ли у игрока открытое меню.
pub fn menu_tick(uuid: u128, open: bool) {
    if OPEN.load(Ordering::Relaxed) == 0 {
        return;
    }
    let mut s = sessions();
    if let Some(x) = s.get_mut(&uuid) {
        x.closed = if open { 0 } else { x.closed + 1 };
        if x.closed > GRACE {
            s.remove(&uuid);
        }
    }
    OPEN.store(s.len(), Ordering::Relaxed);
}

thread_local! {
    static ASKING: Cell<u32> = const { Cell::new(0) };
}

/// Игра сама читает место (учёт сущностей по чанкам) — ей нужно настоящее.
pub fn real_positions(on: bool) {
    ASKING.with(|a| a.set(if on { a.get() + 1 } else { a.get().saturating_sub(1) }));
}

/// Спрашивает ли место игрока `entity` другой мод, пока у того открыто меню блока на участке.
/// `read` — настоящее место.
pub fn seen_position(entity: EntityRef, read: impl FnOnce() -> Option<[f64; 3]>) -> Option<[f64; 3]> {
    if OPEN.load(Ordering::Relaxed) == 0 || ASKING.with(|a| a.get()) > 0 {
        return None;
    }
    // Моды wasm движок не помечает: для них владелец неизвестен (None).
    if mod_api::content::crash::current_native_mod().is_some_and(|m| m == "physblock") {
        return None;
    }
    let (dim, pos) = sessions().values().find(|s| s.entity == entity).map(|s| (s.dim.clone(), s.pos))?;
    real_positions(true);
    let real = read();
    real_positions(false);
    let real = real?;
    if plot::in_area(real[0].floor() as i32, real[2].floor() as i32) {
        return None;
    }
    let (base, pose) = plot::body_at(&dim, pos)?;
    Some((base.as_dvec3() + pose.to_local(DVec3::from_array(real))).to_array())
}

// ───────────────────────── сервер: ЛКМ ─────────────────────────

/// Нажатие ЛКМ по чужому блоку: сначала его мод решает, забирает ли он удар (ящик выдаёт
/// предмет), и только потом блок ломается.
#[derive(Clone, Debug)]
pub struct Punch {
    pub pos: [i32; 3],
    pub face: [i32; 3],
    dim: String,
    msg: ActionMsg,
}

#[derive(Default)]
struct Punches {
    waiting: HashMap<u128, Punch>,
    /// Мод забрал удар: удержание этой клетки не ломает её до нового нажатия.
    taken: HashMap<u128, [i32; 3]>,
    /// Мод удар не забрал: ломать дальше.
    passed: Vec<(u128, String, ActionMsg)>,
}

static PUNCHES: LazyLock<Mutex<Punches>> = LazyLock::new(Mutex::default);

fn punches() -> MutexGuard<'static, Punches> {
    PUNCHES.lock().unwrap_or_else(|e| e.into_inner())
}

/// ЛКМ по чужому блоку участка `pos`. Правда — ломать пока нельзя (мод ещё не ответил или
/// забрал удар).
pub(crate) fn hold_mining(player: PlayerRef, dim: &str, pos: IVec3, msg: &ActionMsg) -> bool {
    if RERUN.with(|r| r.get()) {
        return false;
    }
    let (uuid, at) = (player.uuid(), pos.to_array());
    let mut p = punches();
    match msg.kind {
        client::ACTION_MINE => {
            p.taken.remove(&uuid);
            if p.waiting.len() < 256 || p.waiting.contains_key(&uuid) {
                p.waiting.insert(uuid, Punch { pos: at, face: [msg.nx, msg.ny, msg.nz], dim: dim.to_owned(), msg: msg.clone() });
            }
            true
        }
        _ => p.waiting.get(&uuid).is_some_and(|w| w.pos == at) || p.taken.get(&uuid) == Some(&at),
    }
}

pub fn take_punch(uuid: u128, dim: &str) -> Option<Punch> {
    let mut p = punches();
    if p.waiting.get(&uuid)?.dim != dim {
        return None;
    }
    p.waiting.remove(&uuid)
}

/// Ответ мода на удар.
pub fn answer_punch(uuid: u128, punch: Punch, taken: bool) {
    let mut p = punches();
    if taken {
        p.taken.insert(uuid, punch.pos);
    } else {
        p.passed.push((uuid, punch.dim, punch.msg));
    }
}

pub(crate) fn passed_punches(dim: &str) -> Vec<(u128, ActionMsg)> {
    let mut p = punches();
    let (mine, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut p.passed).into_iter().partition(|x| x.1 == dim);
    p.passed = rest;
    mine.into_iter().map(|(u, _, m)| (u, m)).collect()
}

thread_local! {
    static RERUN: Cell<bool> = const { Cell::new(false) };
}

/// Удар, на который мод уже ответил, выполняется снова — без вопроса.
pub(crate) fn rerun(on: bool) {
    RERUN.with(|r| r.set(on));
}

pub(crate) fn clear() {
    sessions().clear();
    OPEN.store(0, Ordering::Relaxed);
    *punches() = Punches::default();
}

#[cfg(test)]
mod tests {
    use super::*;
    use rapier3d_f64::glamx::DQuat;

    #[test]
    fn other_mods_are_told_apart() {
        assert!(foreign("stash:oak_drawer[facing=north]") && foreign("ae2:cable"));
        assert!(!foreign("minecraft:chest") && !foreign("create:depot[waterlogged=false]") && !foreign("") && !foreign("offroad:x"));
    }

    #[test]
    fn wrench_reaches_copycats_only() {
        assert!(create_click("create:copycat_panel[facing=up]", "create:wrench", false));
        assert!(!create_click("create:cogwheel[axis=x]", "create:wrench", false));
    }

    #[test]
    fn station_windows_open_by_the_players_own_click() {
        for b in WINDOWS {
            // Пустой рукой, с предметом и с блоком в руке, стоя и в вагоне.
            for (held, block) in [("", false), ("minecraft:stick", false), ("minecraft:stone", true)] {
                for train in [false, true] {
                    assert!(player_click(b, held, block, false, train), "{b} {held} {train}");
                }
            }
            assert!(player_click(b, "", false, true, false), "{b}: Shift с пустой рукой");
            assert!(!player_click(b, "minecraft:stone", true, true, false), "{b}: Shift с блоком ставит блок");
            assert!(!player_click(b, "create:wrench", false, false, false), "{b}: ключ снимает постройку с вагонетки");
        }
        assert!(player_click("minecraft:anvil[facing=north]", "", false, false, false));
        assert!(player_click("minecraft:lectern[facing=north,has_book=true,powered=false]", "", false, false, false));
        // Книгу на пустую кафедру кладёт служебный игрок; сундук и печь тоже открываются через него.
        assert!(!player_click("minecraft:lectern[facing=north,has_book=false,powered=false]", "minecraft:written_book", false, false, false));
        for b in ["minecraft:chest[facing=north]", "minecraft:furnace[facing=north,lit=false]", "minecraft:stone", "minecraft:lever[face=floor]"] {
            assert!(!player_click(b, "", false, false, false), "{b}");
        }
    }

    #[test]
    fn station_window_holds_on_a_flying_build_and_closes_when_left_behind() {
        let base = IVec3::new(plot::X0 + 2300, 200, plot::Z0 + 2300);
        let cell = IVec3::new(2, 1, 0);
        let bench = (base + cell).to_array();
        let pose = |t: f64, flies: bool| {
            let t = if flies { t } else { 0.0 };
            crate::physics::BodyPose {
                origin: DVec3::new(10.0 + 9.0 * t, 90.0 + 2.0 * t, 10.0 - 4.0 * t),
                rotation: DQuat::from_rotation_y(0.3 * t) * DQuat::from_rotation_x(0.1 * t),
                com_local: DVec3::ZERO,
            }
        };
        let publish = |p: &crate::physics::BodyPose| plot::publish_reach("nu-fly", vec![plot::Reach { dim: "nu-fly".into(), lo: base, hi: base + 4, base, pose: p.clone(), rides: false }]);
        // Глаза пассажира в сетке постройки: верстак в двух с лишним блоках.
        let rider = DVec3::new(0.5, 2.62, 0.5);
        for flies in [false, true] {
            let start = pose(0.0, flies).to_world(rider);
            for tick in 0..200 {
                let p = pose(f64::from(tick) / 20.0, flies);
                publish(&p);
                let eye = p.to_world(rider);
                // Клик: игрок стоит у верстака участка так же, как на постройке.
                let feet = eye - DVec3::Y * 1.62;
                let s = stand_at("nu-fly", bench, Stand { position: feet.to_array(), yaw: 0.0, pitch: 0.0 }, eye.to_array()).unwrap();
                let near = (DVec3::from_array(s.position) + DVec3::Y * 1.62).distance((base + cell).as_dvec3() + 0.5);
                assert!((near - rider.distance(cell.as_dvec3() + 0.5)).abs() < 1e-6, "{flies} {tick}: {near}");
                // Окно: держится у пассажира и закрывается у того, от кого постройка улетела.
                assert_eq!(plot::menu_in_reach(bench, eye.to_array()), Some(true), "{flies} {tick}");
                let gap = start.distance(p.to_world(cell.as_dvec3() + 0.5));
                assert_eq!(plot::menu_in_reach(bench, start.to_array()), Some(gap <= 8.5), "{flies} {tick}: {gap}");
            }
            assert_eq!(plot::menu_in_reach(bench, start.to_array()), Some(!flies));
        }
        plot::publish_reach("nu-fly", vec![]);
    }

    #[test]
    fn only_guests_see_body_blocks_under_the_crosshair() {
        assert_eq!(guest_asks(Some("jade_horizon"), || guest_asks(Some("jade_horizon"), || 1)), Some(None));
        assert_eq!(guest_asks(Some("jade_horizon"), || 2), Some(2));
        assert!(!guest(Some("physblock")) && !guest(Some("physblock_aeronautics")) && !guest(None));
    }

    #[test]
    fn player_stands_by_the_plot_block_as_by_the_body() {
        let base = IVec3::new(plot::X0 + 1300, 200, plot::Z0 + 1300);
        // Тело повёрнуто на 90° вокруг Y.
        let pose = crate::physics::BodyPose { origin: DVec3::new(10.0, 64.0, 10.0), rotation: DQuat::from_rotation_y(std::f64::consts::FRAC_PI_2), com_local: DVec3::ZERO };
        plot::publish_reach("nu", vec![plot::Reach { dim: "nu".into(), lo: base, hi: base + 2, base, pose: pose.clone(), rides: false }]);
        let feet = DVec3::new(12.0, 64.0, 8.0);
        let eye = feet + DVec3::Y * 1.62;
        let target = pose.to_world(DVec3::splat(0.5));
        let (yaw, pitch) = crate::plotsrv::look_angles(target - eye);
        let at = Stand { position: feet.to_array(), yaw, pitch };
        let s = stand_at("nu", base.to_array(), at, eye.to_array()).unwrap();
        // Расстояние до блока то же, и взгляд по-прежнему на него.
        let e = DVec3::from_array(s.position) + DVec3::Y * 1.62;
        let c = base.as_dvec3() + 0.5;
        assert!((e.distance(c) - eye.distance(target)).abs() < 1e-6);
        assert!((look(s.yaw, s.pitch) - (c - e).normalize()).length() < 1e-4);
        assert!(stand_at("nu", [1, 2, 3], at, eye.to_array()).is_none());
        assert!(stand_at("nu", base.to_array(), at, c.to_array()).is_none());
        // Возврат: на прежнее место; перенесённого блоком — туда, куда перенёс.
        let (p, f) = (base.to_array(), [0, 1, 0]);
        begin(3, at, s, p, f);
        // Чужой клик внутри этого (раздатчик на теле) возвращает только своего игрока.
        begin(4, at, s, p, f);
        assert_eq!(end(4, || Some(s.position)), Some(at));
        assert_eq!(end(3, || Some(s.position)), Some(at));
        begin(3, at, s, p, f);
        assert_eq!(end(3, || Some([1.0, 2.0, 3.0])).unwrap().position, [1.0, 2.0, 3.0]);
        assert_eq!(end(3, || None), None);
        plot::publish_reach("nu", vec![]);
    }
}
