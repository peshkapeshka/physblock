//! Create (MIT) — ElevatorContactBlock.callToContactAndUpdate.
//! Контакты лифта и редстоун-контакты (`ElevatorColumn`, `ElevatorContactBlock`,
//! `ElevatorContactBlockEntity`, `ElevatorContactEditPacket`, `RedstoneContactBlock`,
//! `RedstoneContactItem`, `ContactMovementBehaviour` из Create, MIT, см. THIRD_PARTY_NOTICES.md).
//! Имена этажей, режим дверей и последний сообщённый этаж — в блок-сущности контакта
//! (`PbElevator`, `PbDoorControl`); окно контакта — `elevator_ui.rs`.
//!
//! Колонна — все контакты в одной клетке (x, z), смотрящие в одну сторону. Сигнал на
//! контакт вызывает кабину на его этаж; прибывшая кабина зажигает контакт этажа.

use super::*;
use mod_api::{Compound, Tag};

pub(crate) const CONTACT: &str = "create:redstone_contact";
pub(crate) const ELEVATOR_CONTACT: &str = "create:elevator_contact";

/// Колонна: (измерение, x, z, сторона `facing` контактов).
pub(crate) type ColumnKey = (String, i32, i32, IVec3);

#[derive(Default, Clone, Copy)]
pub(crate) struct Column {
    /// Этаж (Y контакта), куда вызвана кабина.
    pub target: Option<i32>,
    /// Кабина собрана.
    pub active: bool,
    /// Мир уже просмотрен в поисках вызванного контакта (после перезапуска).
    pub scanned: bool,
}

static COLUMNS: Mutex<Option<HashMap<ColumnKey, Column>>> = Mutex::new(None);

pub(crate) fn with<R>(f: impl FnOnce(&mut HashMap<ColumnKey, Column>) -> R) -> R {
    let mut g = COLUMNS.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(HashMap::new))
}

pub(crate) fn clear() {
    *COLUMNS.lock().unwrap_or_else(|e| e.into_inner()) = None;
    *LAST.lock().unwrap_or_else(|e| e.into_inner()) = None;
    UNNAMED.lock().unwrap_or_else(|e| e.into_inner()).clear();
    RELEASED.lock().unwrap_or_else(|e| e.into_inner()).clear();
    SEEN.lock().unwrap_or_else(|e| e.into_inner()).clear();
}

fn facing(state: &str) -> Option<IVec3> {
    contraption::dir_of(kinetics::prop(state, "facing")?)
}

fn is_contact(block: &str) -> bool {
    block == CONTACT || block == ELEVATOR_CONTACT
}

/// `RedstoneContactBlock.hasValidContact`: напротив — контакт, смотрящий навстречу.
fn has_valid_contact(at: &dyn Fn(IVec3) -> Option<String>, pos: IVec3, f: IVec3) -> bool {
    at(pos + f).is_some_and(|s| is_contact(kinetics::block_of(&s)) && facing(&s) == Some(-f))
}

/// Колонна контакта, если он смотрит вбок.
pub(crate) fn column_of(dim: &str, pos: IVec3, state: &str) -> Option<ColumnKey> {
    let f = facing(state)?;
    (f.y == 0).then(|| (dim.to_owned(), pos.x, pos.z, f))
}

/// Высоты уровня (низ, высота).
fn bounds(min_y: i32, height: i32) -> std::ops::Range<i32> {
    min_y..min_y + height
}

/// Контакты колонны в мире (их Y и состояния).
pub(crate) fn contacts(host: &dyn Host, level: LevelRef, key: &ColumnKey) -> Vec<(i32, String)> {
    let shape = level.dimension_shape(host);
    let (min_y, h) = shape.map_or((-64, 384), |s| (s.min_y, s.height));
    let mut out = Vec::new();
    for y in bounds(min_y, h) {
        let p = IVec3::new(key.1, y, key.2);
        let Some(s) = level.block_state(host, arr_i(p)).and_then(|b| host.block_state_string(b)) else { continue };
        if is_contact(kinetics::block_of(&s)) && facing(&s) == Some(key.3) {
            out.push((y, s));
        }
    }
    out
}

/// Кабина собрана: редстоун-контакты колонны становятся контактами лифта (`gatherAll`),
/// цель — этаж `target`.
pub(crate) fn activate(host: &mut dyn ServerHost, level: LevelRef, key: &ColumnKey, target: i32) {
    for (y, s) in contacts(&*host, level, key) {
        if kinetics::block_of(&s) == CONTACT {
            let f = kinetics::prop(&s, "facing").unwrap_or("north");
            let new = format!("{ELEVATOR_CONTACT}[calling=false,facing={f},powered=false,powering=false]");
            set(host, level, IVec3::new(key.1, y, key.2), &new);
        }
    }
    with(|c| {
        let col = c.entry(key.clone()).or_default();
        col.target = Some(target);
        col.active = true;
        col.scanned = true;
    });
}

pub(crate) fn deactivate(key: &ColumnKey) {
    with(|c| {
        if let Some(col) = c.get_mut(key) {
            col.active = false;
        }
    });
}

/// Куда вызвана кабина колонны (после перезапуска — по вызванному контакту).
pub(crate) fn target(host: &dyn Host, level: LevelRef, key: &ColumnKey) -> Option<i32> {
    let col = with(|c| c.get(key).copied()).unwrap_or_default();
    if col.target.is_some() || col.scanned {
        return col.target;
    }
    let t = contacts(host, level, key).into_iter().find(|(_, s)| kinetics::prop(s, "calling") == Some("true")).map(|(y, _)| y);
    with(|c| {
        let e = c.entry(key.clone()).or_default();
        e.scanned = true;
        if e.target.is_none() {
            e.target = t;
        }
        e.target
    })
}

pub(crate) fn is_active(key: &ColumnKey) -> bool {
    with(|c| c.get(key).is_some_and(|c| c.active))
}

/// Последний этаж, о котором сообщила колонна (чтобы не искать заново каждый тик).
static LAST: Mutex<Option<HashMap<ColumnKey, i32>>> = Mutex::new(None);

const NBT: &str = "PbElevator";

fn text(n: &Compound, key: &str) -> String {
    let Some(Tag::Compound(c)) = n.get(&NBT.into()) else { return String::new() };
    match c.get(&key.into()) {
        Some(Tag::String(s)) => s.to_string_lossy(),
        _ => String::new(),
    }
}

/// `ElevatorContactBlockEntity.getNames`: короткое и длинное имя этажа.
pub(crate) fn names_in(n: &Compound) -> (String, String) {
    (text(n, "ShortName"), text(n, "LongName"))
}

fn data_at(host: &dyn Host, level: LevelRef, pos: IVec3) -> Compound {
    host.block_entity(level, pos.to_array()).and_then(|b| b.data(host)).unwrap_or_default()
}

fn write_text(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, values: &[(&str, &str)]) {
    let Some(be) = host.block_entity(level, pos.to_array()) else { return };
    let mut c = Compound::new();
    for (k, v) in values {
        c.insert((*k).into(), Tag::String((*v).into()));
    }
    let mut n = Compound::new();
    n.insert(NBT.into(), Tag::Compound(c));
    let _ = be.merge_data(host, n);
    host.block_entity_sync(pos.to_array());
}

/// `ElevatorContactBlockEntity.lastReportedCurrentFloor`.
pub(crate) fn reported_floor(host: &dyn Host, level: LevelRef, pos: IVec3) -> String {
    text(&data_at(host, level, pos), "LastReportedCurrentFloor")
}

/// Контакты лифта колонны, снизу вверх.
fn elevator_contacts(host: &dyn Host, level: LevelRef, key: &ColumnKey) -> Vec<i32> {
    contacts(host, level, key).into_iter().filter(|(_, s)| kinetics::block_of(s) == ELEVATOR_CONTACT).map(|(y, _)| y).collect()
}

/// `ElevatorColumn.compileNamesList`: высота, короткое и длинное имя каждого этажа.
pub(crate) fn names_list(host: &dyn Host, level: LevelRef, key: &ColumnKey) -> Vec<(i32, String, String)> {
    elevator_contacts(host, level, key)
        .into_iter()
        .map(|y| {
            let (short, long) = names_in(&data_at(host, level, IVec3::new(key.1, y, key.2)));
            (y, short, long)
        })
        .collect()
}

/// `ElevatorColumn.initNames`: новые короткие имена этажей по нынешним, снизу вверх.
fn init_names(short: &mut [String]) {
    let number = |s: &str| s.parse::<i32>().ok();
    let mut prev: Option<i32> = None;
    for i in 0..short.len() {
        let mut current = None;
        if !short[i].trim().is_empty() {
            current = number(&short[i]);
            if current.is_none() {
                continue;
            }
        }
        if let Some(p) = prev {
            current = Some(p.saturating_add(1));
        }
        let mut next = None;
        for peek in &mut short[i + 1..] {
            let Some(n) = number(peek) else { continue };
            if current.is_some_and(|c| c >= n) {
                peek.clear();
                break;
            }
            next = Some(n);
            break;
        }
        let current = current.unwrap_or_else(|| next.map_or(0, |n| n.saturating_sub(1)));
        short[i] = current.to_string();
        prev = Some(current);
    }
}

/// Колонны с новыми безымянными контактами (`deferNameGenerator`).
static UNNAMED: LazyLock<Mutex<HashSet<ColumnKey>>> = LazyLock::new(|| Mutex::new(HashSet::new()));

/// Контакты с пустым именем, уже просившие назвать их.
static SEEN: LazyLock<Mutex<HashSet<(String, IVec3)>>> = LazyLock::new(|| Mutex::new(HashSet::new()));

/// Раз в тик измерения: имена новым этажам.
pub(crate) fn server_tick(host: &mut dyn ServerHost, dim: &str, level: LevelRef) {
    let keys: Vec<ColumnKey> = {
        let mut g = UNNAMED.lock().unwrap_or_else(|e| e.into_inner());
        let (mine, rest) = g.drain().partition(|k: &ColumnKey| k.0 == dim);
        *g = rest;
        let mine: HashSet<ColumnKey> = mine;
        mine.into_iter().collect()
    };
    let released: Vec<(String, IVec3)> = {
        let mut g = RELEASED.lock().unwrap_or_else(|e| e.into_inner());
        let (mine, rest) = g.drain(..).partition(|(d, _)| d == dim);
        *g = rest;
        mine
    };
    for (_, pos) in released {
        recheck(host, level, pos);
    }
    for key in keys {
        let list = names_list(&*host, level, &key);
        let mut short: Vec<String> = list.iter().map(|(_, s, _)| s.clone()).collect();
        init_names(&mut short);
        for ((y, old, _), new) in list.iter().zip(&short) {
            if old != new {
                write_text(host, level, IVec3::new(key.1, *y, key.2), &[("ShortName", new)]);
            }
        }
    }
}

/// Разделитель имён в сообщении окна.
pub(crate) const SEP: char = '\u{1f}';

/// `ElevatorContactEditPacket.applySettings`: имена и режим дверей из окна.
pub(crate) fn edit(host: &mut dyn ServerHost, level: LevelRef, player: PlayerRef, m: &createui::UiMsg) {
    let pos = m.pos();
    // `BlockEntityConfigurationPacket`: не дальше 20 блоков, не наблюдатель.
    if m.body != 0 || player.is_spectator(&*host) == Some(true) || player.may_build(&*host) != Some(true) || !level.is_loaded(&*host, pos.to_array()) {
        return;
    }
    let near = player.entity().position(&*host).is_some_and(|p| (DVec3::from_array(p) - (pos.as_dvec3() + 0.5)).length_squared() < 400.0);
    let Some(state) = level.block_state(&*host, pos.to_array()).and_then(|b| host.block_state_string(b)) else { return };
    if !near || kinetics::block_of(&state) != ELEVATOR_CONTACT {
        return;
    }
    let mut parts = m.state.split(SEP);
    let cut = |s: Option<&str>, n: usize| s.unwrap_or_default().chars().filter(|c| !c.is_control()).take(n).collect::<String>();
    let (short, long) = (cut(parts.next(), 4), cut(parts.next(), 30));
    write_text(host, level, pos, &[("ShortName", &short), ("LongName", &long)]);
    if let Some(be) = host.block_entity(level, pos.to_array()) {
        let mut n = Compound::new();
        n.insert(crate::railway::train::doors::KEY.into(), Tag::Byte(m.a.clamp(0, 5) as i8));
        let _ = be.merge_data(host, n);
        host.block_entity_sync(pos.to_array());
    }
}

/// Режим дверей этажа `y` (`SlidingDoorMovementBehaviour.getElevatorDoorControl`).
pub(crate) fn door_mode(host: &dyn Host, level: LevelRef, key: &ColumnKey, y: i32) -> Option<usize> {
    let pos = IVec3::new(key.1, y, key.2);
    let state = level.block_state(host, pos.to_array()).and_then(|b| host.block_state_string(b))?;
    (kinetics::block_of(&state) == ELEVATOR_CONTACT).then(|| crate::railway::train::doors::mode(&data_at(host, level, pos)))
}

/// `ElevatorContraption.broadcastFloorData` → `ElevatorColumn.floorReached`: кабина на уровне
/// `y`; если там контакт колонны — все контакты узнают его короткое имя и сообщают
/// передатчикам информации.
pub(crate) fn floor_reached(host: &mut dyn ServerHost, level: LevelRef, key: &ColumnKey, y: i32) {
    if LAST.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).insert(key.clone(), y) == Some(y) {
        return;
    }
    let p = IVec3::new(key.1, y, key.2);
    let Some(s) = level.block_state(&*host, arr_i(p)).and_then(|b| host.block_state_string(b)) else { return };
    if kinetics::block_of(&s) != ELEVATOR_CONTACT || facing(&s) != Some(key.3) {
        return;
    }
    let name = names_in(&data_at(&*host, level, p)).0;
    for cy in elevator_contacts(&*host, level, key) {
        let at = IVec3::new(key.1, cy, key.2);
        if reported_floor(&*host, level, at) != name {
            write_text(host, level, at, &[("LastReportedCurrentFloor", &name)]);
            crate::displaylink::notify_gatherers(&*host, &key.0, level, at);
        }
    }
}

/// `ElevatorColumn.get(level, coords) != null`: есть контакты лифта или кабина.
fn column_exists(host: &dyn Host, level: LevelRef, key: &ColumnKey, except: IVec3) -> bool {
    is_active(key) || elevator_contacts(host, level, key).into_iter().any(|y| y != except.y)
}

/// Поставлен или повёрнут ключом контакт (`RedstoneContactItem.getPlacementState`, `onWrenched`
/// обоих контактов): в колонне лифта — контакт лифта, вне её — редстоун-контакт.
pub(crate) fn settle_kind(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3) {
    let Some(s) = level.block_state(&*host, arr_i(pos)).and_then(|b| host.block_state_string(b)) else { return };
    let block = kinetics::block_of(&s);
    if !is_contact(block) || crate::plot::in_area(pos.x, pos.z) {
        return;
    }
    let Some(dim) = level.dimension().id(&*host) else { return };
    let lift = column_of(&dim, pos, &s).is_some_and(|key| column_exists(&*host, level, &key, pos));
    if lift == (block == ELEVATOR_CONTACT) {
        return;
    }
    let f = kinetics::prop(&s, "facing").unwrap_or("north");
    let powered = kinetics::prop(&s, "powered").unwrap_or("false");
    let new = if lift { format!("{ELEVATOR_CONTACT}[calling=false,facing={f},powered={powered},powering=false]") } else { format!("{CONTACT}[facing={f},powered={powered}]") };
    set(host, level, pos, &new);
}

// ───────────────────────── контакт на движущейся постройке ─────────────────────────

/// `ContactMovementBehaviour.visitNewPosition`: контакт постройки, смотрящий в `dir`, прошёл через
/// клетку `cell`. Ответ — зажжённый контакт, который потом погасит `release`.
pub(crate) fn visit(host: &mut dyn ServerHost, level: LevelRef, cell: IVec3, dir: IVec3) -> Option<IVec3> {
    let s = level.block_state(&*host, arr_i(cell)).and_then(|b| host.block_state_string(b))?;
    if kinetics::block_of(&s) != CONTACT || facing(&s) != Some(-dir) {
        return None;
    }
    if kinetics::prop(&s, "powered") != Some("true") {
        set(host, level, cell, &plotsrv::with_prop(&s, "powered", "true"));
    }
    Some(cell)
}

/// Горит ли контакт `cell` от контакта постройки, смотрящего в `dir` (после загрузки мира
/// постройка заново узнаёт свой `lastContact`).
pub(crate) fn adopt(host: &dyn Host, level: LevelRef, cell: IVec3, dir: IVec3) -> Option<IVec3> {
    let s = level.block_state(host, arr_i(cell)).and_then(|b| host.block_state_string(b))?;
    (kinetics::block_of(&s) == CONTACT && facing(&s) == Some(-dir) && kinetics::prop(&s, "powered") == Some("true")).then_some(cell)
}

/// Контакты, мимо которых проехали: через тик каждый сам решит, гореть ли ему.
static RELEASED: LazyLock<Mutex<Vec<(String, IVec3)>>> = LazyLock::new(|| Mutex::new(Vec::new()));

/// `deactivateLastVisitedContact`.
pub(crate) fn release(dim: &str, cell: IVec3) {
    RELEASED.lock().unwrap_or_else(|e| e.into_inner()).push((dim.to_owned(), cell));
}

/// `RedstoneContactBlock.tick`.
fn recheck(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3) {
    let at = |host: &dyn Host, p: IVec3| level.block_state(host, arr_i(p)).and_then(|b| host.block_state_string(b));
    let Some(s) = at(&*host, pos).filter(|s| kinetics::block_of(s) == CONTACT) else { return };
    let Some(f) = facing(&s) else { return };
    let valid = has_valid_contact(&|p| at(&*host, p), pos, f);
    if (kinetics::prop(&s, "powered") == Some("true")) != valid {
        set(host, level, pos, &plotsrv::with_prop(&s, "powered", if valid { "true" } else { "false" }));
    }
}

/// Кабина прибыла на этаж `y`: его контакт даёт сигнал (`triggerContact`).
pub(crate) fn arrived(host: &mut dyn ServerHost, level: LevelRef, key: &ColumnKey, y: i32) {
    floor_reached(host, level, key, y);
    let p = IVec3::new(key.1, y, key.2);
    let Some(s) = level.block_state(&*host, arr_i(p)).and_then(|b| host.block_state_string(b)) else { return };
    if kinetics::block_of(&s) != ELEVATOR_CONTACT || facing(&s) != Some(key.3) || kinetics::prop(&s, "powering") == Some("true") {
        return;
    }
    set(host, level, p, &plotsrv::with_prop(&s, "powering", "true"));
}

fn set(host: &mut dyn ServerHost, level: LevelRef, p: IVec3, state: &str) {
    if let Some(id) = host.block_state_id(state) {
        let _ = level.set_block(host, arr_i(p), id, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS);
    }
}

// ───────────────────────── блоки ─────────────────────────

/// Редстоун-контакт: даёт сигнал, когда напротив — другой контакт, смотрящий навстречу.
pub(crate) struct Contact;

#[mod_api::horizon_part]
impl mod_api::BlockPart for Contact {
    /// `ElevatorContactBlock.useItemOn`: окно открывает клиент.
    fn use_item_on(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseItemOnEvent<'_>) -> Option<mod_api::InteractionResult> {
        let level = level_of(&*host, e.click.dimension.key().id())?;
        let s = level.block_state(&*host, e.click.pos).and_then(|b| host.block_state_string(b))?;
        let held = e.click.stack.map(|s| s.item().id(&*host).to_string()).unwrap_or_default();
        takes_click(&s, &held, false).then_some(mod_api::InteractionResult::SuccessServer)
    }

    fn use_without_item(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseWithoutItemEvent<'_>) -> Option<mod_api::InteractionResult> {
        let level = level_of(&*host, e.click.dimension.key().id())?;
        let s = level.block_state(&*host, e.click.pos).and_then(|b| host.block_state_string(b))?;
        let held = e.click.stack.map(|s| s.item().id(&*host).to_string()).unwrap_or_default();
        takes_click(&s, &held, false).then_some(mod_api::InteractionResult::SuccessServer)
    }

    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        // `RedstoneContactBlock.getStateForPlacement`: против взгляда; с Shift или когда за гранью
        // клика уже стоит контакт — к этой грани.
        let name = level.state_string(e.state)?;
        let c = e.context;
        let pos = IVec3::new(c.pos.x, c.pos.y, c.pos.z);
        let at = |p: IVec3| level.block_state(p.to_array()).and_then(|b| level.state_string(b));
        let place = -create::direction_vec(c.face);
        let mut f = -mech::nearest_dir(mech::look_vec(c.yaw, c.pitch));
        if c.sneaking || has_valid_contact(&at, pos, place) {
            f = place;
        }
        let (a, s) = kinetics::axis_sign(f);
        let powered = has_valid_contact(&at, pos, f);
        let s = plotsrv::with_prop(&plotsrv::with_prop(&name, "facing", mech::facing_name(a, s)), "powered", if powered { "true" } else { "false" });
        level.block_state_id(&s).map(Some)
    }

    fn update_shape(&self, level: &mut dyn mod_api::LevelTicksHost, e: &mut mod_api::UpdateShapeEvent) -> Option<BlockState> {
        let s = level.state_string(e.state)?;
        let f = facing(&s)?;
        if create::direction_vec(e.direction) != f {
            return None;
        }
        let other = level.state_string(e.neighbour);
        let valid = other.is_some_and(|o| is_contact(kinetics::block_of(&o)) && facing(&o) == Some(-f));
        if kinetics::block_of(&s) == ELEVATOR_CONTACT {
            // `scheduleActivation`: решит через тик.
            if (kinetics::prop(&s, "powering") == Some("true")) != valid
                && let Some(key) = ELEVATOR_KEY.get()
            {
                level.schedule_block_tick([e.pos.x, e.pos.y, e.pos.z], *key, 1);
            }
            return None;
        }
        let want = if valid { "true" } else { "false" };
        if kinetics::prop(&s, "powered") == Some(want) {
            return None;
        }
        level.block_state_id(&plotsrv::with_prop(&s, "powered", want))
    }

    fn neighbor_changed(&self, level: &mut dyn mod_api::LevelTicksHost, e: &mut mod_api::NeighborChangedEvent) {
        let Some(s) = level.state_string(e.state) else { return };
        if kinetics::block_of(&s) != ELEVATOR_CONTACT {
            return;
        }
        let pos = [e.pos.x, e.pos.y, e.pos.z];
        if (kinetics::prop(&s, "powered") == Some("true")) != level.has_neighbor_signal(pos) {
            if let Some(key) = ELEVATOR_KEY.get() {
                level.schedule_block_tick(pos, *key, 1);
            }
        }
    }

    fn tick_block(&self, level: &mut dyn mod_api::LevelWriteHost, e: &mut mod_api::TickBlockEvent) -> mod_api::Flow {
        let Some(s) = level.state_string(e.state) else { return mod_api::Flow::Continue };
        if kinetics::block_of(&s) != ELEVATOR_CONTACT {
            return mod_api::Flow::Continue;
        }
        let pos = IVec3::new(e.pos.x, e.pos.y, e.pos.z);
        let dim = e.dimension.key().id().to_owned();
        let signal = level.has_neighbor_signal(pos.to_array());
        let was = kinetics::prop(&s, "powered") == Some("true");
        let mut new = s.clone();
        if signal != was {
            new = plotsrv::with_prop(&new, "powered", if signal { "true" } else { "false" });
            // Сигнал появился — вызвать кабину сюда (`callToContactAndUpdate`).
            if signal && kinetics::prop(&s, "calling") != Some("true") {
                if let Some(key) = column_of(&dim, pos, &s) {
                    let (min_y, h) = (level.min_y(), level.height());
                    for y in bounds(min_y, h) {
                        if y == pos.y {
                            continue;
                        }
                        let q = [key.1, y, key.2];
                        let Some(os) = level.block_state(q).and_then(|b| level.state_string(b)) else { continue };
                        if kinetics::block_of(&os) != ELEVATOR_CONTACT || facing(&os) != Some(key.3) {
                            continue;
                        }
                        let off = plotsrv::with_prop(&plotsrv::with_prop(&os, "calling", "false"), "powering", "false");
                        if off != os {
                            if let Some(id) = level.block_state_id(&off) {
                                level.set_block(q, id, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS);
                            }
                        }
                    }
                    new = plotsrv::with_prop(&new, "calling", "true");
                    with(|c| c.entry(key).or_default().target = Some(pos.y));
                }
            }
        } else if let Some(f) = facing(&s) {
            // `ElevatorContactBlock.tick`: горит от контакта напротив; прибывшая кабина зажжёт сама.
            let at = |p: IVec3| level.block_state(p.to_array()).and_then(|b| level.state_string(b));
            new = plotsrv::with_prop(&new, "powering", if has_valid_contact(&at, pos, f) { "true" } else { "false" });
        }
        if new != s {
            if let Some(id) = level.block_state_id(&new) {
                level.set_block(pos.to_array(), id, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS);
            }
        }
        mod_api::Flow::Cancel
    }

    fn is_signal_source(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::IsSignalSourceEvent) {
        if let Some(s) = level.state_string(e.state) {
            e.source = lit(&s);
        }
    }

    fn block_signal(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::BlockSignalEvent) {
        if e.direct {
            return;
        }
        let Some(s) = level.state_string(e.state) else { return };
        if !lit(&s) {
            return;
        }
        // Редстоун-контакт не даёт сигнал вперёд (`RedstoneContactBlock.getSignal`), контакт
        // лифта — соседнему контакту лифта (`ElevatorContactBlock.getSignal`).
        let d = create::direction_vec(e.face);
        if kinetics::block_of(&s) == CONTACT {
            if facing(&s) != Some(d) {
                e.signal = 15;
            }
            return;
        }
        let reader = IVec3::new(e.pos.x, e.pos.y, e.pos.z) + d;
        let same = level.block_state(reader.to_array()).and_then(|b| level.state_string(b)).is_some_and(|o| kinetics::block_of(&o) == kinetics::block_of(&s));
        if !same {
            e.signal = 15;
        }
    }
}

/// Клик открывает окно контакта: всем, кроме ключа; с Shift — только пустой рукой.
pub(crate) fn takes_click(state: &str, held: &str, sneaking: bool) -> bool {
    kinetics::block_of(state) == ELEVATOR_CONTACT && held != "create:wrench" && (!sneaking || held.is_empty() || held == "minecraft:air")
}

/// Даёт ли контакт сигнал.
fn lit(s: &str) -> bool {
    match kinetics::block_of(s) {
        ELEVATOR_CONTACT => kinetics::prop(s, "powering") == Some("true"),
        CONTACT => kinetics::prop(s, "powered") == Some("true"),
        _ => false,
    }
}

static ELEVATOR_KEY: std::sync::OnceLock<mod_api::BlockKey> = std::sync::OnceLock::new();

pub(crate) fn register(r: &mut dyn Registrar) {
    let key = r.block_key(CONTACT);
    r.block_part(key, Contact);
    let key = r.block_key(ELEVATOR_CONTACT);
    let _ = ELEVATOR_KEY.set(key);
    // Блок-сущность с той же частью сама подключает её к блоку.
    let ty = r.block_entity_type(ELEVATOR_CONTACT).blocks(&[ELEVATOR_CONTACT]).build();
    if let Err(e) = r.block_entity_part(&ty, Contact) {
        eprintln!("physblock: {ELEVATOR_CONTACT}: {e:?}");
    }
    let item = r.item_key(CONTACT);
    r.item_part(item, Item);
}

/// `RedstoneContactItem`.
struct Item;

#[mod_api::horizon_part]
impl mod_api::ItemPart for Item {
    fn on_block_placed_by(&self, host: &mut dyn ServerHost, e: &mut mod_api::OnBlockPlacedByEvent<'_>) {
        let dim = host.dimension().to_owned();
        if let Some(level) = level_of(&*host, &dim) {
            settle_kind(host, level, IVec3::from_array(e.pos));
        }
    }
}

/// `ElevatorContactBlockEntity`.
#[mod_api::horizon_part]
impl mod_api::BlockEntityPart for Contact {
    fn block_entity_ticks(&self, _: &dyn Host, e: &mut mod_api::BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }

    /// `initialize`: контакт без имени просит колонну назвать этажи.
    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut mod_api::BlockEntityTickEvent<'_>) {
        *e.reply = mod_api::BlockEntityTickReply::Unchanged;
        if !text(&e.entity.nbt, "ShortName").trim().is_empty() {
            return;
        }
        let pos = IVec3::from_array(e.pos);
        let dim = host.dimension().to_owned();
        // Имя, стёртое в окне, остаётся пустым до загрузки мира.
        let fresh = SEEN.lock().unwrap_or_else(|e| e.into_inner()).insert((dim.clone(), pos));
        if !fresh && matches!(e.entity.nbt.get(&NBT.into()), Some(Tag::Compound(c)) if c.contains_key(&"ShortName".into())) {
            return;
        }
        let Some(level) = level_of(&*host, &dim) else { return };
        let Some(s) = level.block_state(&*host, e.pos).and_then(|b| host.block_state_string(b)) else { return };
        if let Some(key) = column_of(&dim, pos, &s) {
            UNNAMED.lock().unwrap_or_else(|e| e.into_inner()).insert(key);
        }
    }

    fn block_entity_update_tag(&self, e: &mut mod_api::BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let mut tag = Compound::new();
        for key in [NBT, crate::railway::train::doors::KEY] {
            if let Some(v) = e.entity.nbt.get(&key.into()) {
                tag.insert(key.into(), v.clone());
            }
        }
        Some(tag)
    }
}

/// ElevatorContactBlock.callToContactAndUpdate: вызов с панели внутри кабины.
pub(crate) fn call(host: &mut dyn ServerHost, level: LevelRef, key: &ColumnKey, target: i32) -> bool {
    let floors = contacts(&*host, level, key);
    if !floors.iter().any(|(y,s)| *y == target && kinetics::block_of(s) == ELEVATOR_CONTACT) { return false; }
    for (y, state) in floors {
        if kinetics::block_of(&state) != ELEVATOR_CONTACT { continue; }
        let mut next = plotsrv::with_prop(&state, "calling", if y == target { "true" } else { "false" });
        if y != target { next = plotsrv::with_prop(&next, "powering", "false"); }
        if state != next { set(host, level, IVec3::new(key.1,y,key.2), &next); }
    }
    with(|c| c.entry(key.clone()).or_default().target = Some(target));
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(v: &[&str]) -> Vec<String> {
        let mut v: Vec<String> = v.iter().map(|s| s.to_string()).collect();
        init_names(&mut v);
        v
    }

    #[test]
    fn floors_are_numbered_like_create() {
        assert_eq!(named(&["", "", ""]), ["0", "1", "2"]);
        // Новый этаж снизу — на единицу меньше следующего; выше нумерация идёт подряд.
        assert_eq!(named(&["", "0", "1"]), ["-1", "0", "1"]);
        assert_eq!(named(&["0", "", "1", "2"]), ["0", "1", "2", "3"]);
        // Имена не числом не трогают и счёт не сбивают.
        assert_eq!(named(&["0", "B", ""]), ["0", "B", "1"]);
        assert_eq!(named(&["5", "", "9"]), ["5", "6", "7"]);
    }
}
