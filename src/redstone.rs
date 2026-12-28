//! Редстоун-компоненты Create: аналоговый рычаг (`create:analog_lever`), импульсный
//! повторитель, удлинитель импульса и генератор импульса (`create:pulse_repeater`,
//! `pulse_extender`, `pulse_timer`), триггер и триггер-защёлка (`create:powered_latch`,
//! `powered_toggle_latch`). Порт `AnalogLeverBlock`, `AnalogLeverBlockEntity`,
//! `AnalogLeverRenderer`, `AbstractDiodeBlock`, `BrassDiodeBlock`, `BrassDiodeBlockEntity`,
//! `PulseRepeaterBlockEntity`, `PulseExtenderBlockEntity`, `PulseTimerBlockEntity`,
//! `BrassDiodeScrollSlot`, `BrassDiodeScrollValueBehaviour`, `BrassDiodeRenderer`,
//! `ToggleLatchBlock` и `PoweredLatchBlock` из Create (MIT, см. THIRD_PARTY_NOTICES.md).
//!
//! Диоды Create — наследники ванильного `DiodeBlock`. Его поведение здесь повторено по
//! ванильному коду: вход сзади (`getInputSignal`, с силой провода), запланированный тик через
//! `getDelay` тиков при смене входа (`checkTickOnNeighbor`), тик (`DiodeBlock.tick`),
//! обновление блока спереди и его соседей при каждой смене состояния
//! (`updateNeighborsInFront`), опора — «жёсткая» верхняя грань блока снизу
//! (`canSurviveOn`), тик через 1 после установки игроком при поданном входе (`setPlacedBy`).
//!
//! Рычаг — на шаблоне ванильного рычага: его частицы (`animateTick`, при `powered`), клик на
//! клиенте и обновление соседей при поломке совпадают с Create, если `powered` — «сила > 0».

use super::*;
use mod_api::{
    BlockEntityPart, BlockEntitySubmitEvent, BlockEntityTickEvent, BlockEntityTickReply, BlockEntityTicksEvent, BlockEntityUpdateTagEvent, BlockKey,
    BlockPart, ClientHost, Compound, Direction, InteractionResult, ItemPart, NeighbourUpdate, ParticleKey, ParticleOptions, Tag,
};

pub(crate) const ANALOG_LEVER: &str = "create:analog_lever";
pub(crate) const PULSE_REPEATER: &str = "create:pulse_repeater";
pub(crate) const PULSE_EXTENDER: &str = "create:pulse_extender";
pub(crate) const PULSE_TIMER: &str = "create:pulse_timer";
pub(crate) const POWERED_LATCH: &str = "create:powered_latch";
pub(crate) const TOGGLE_LATCH: &str = "create:powered_toggle_latch";

const DIODES: [&str; 5] = [PULSE_REPEATER, PULSE_EXTENDER, PULSE_TIMER, POWERED_LATCH, TOGGLE_LATCH];

/// `ScrollValueBehaviour.between(2, 60 * 20 * 60)`.
pub(crate) const INTERVAL_MIN: i32 = 2;
pub(crate) const INTERVAL_MAX: i32 = 60 * 20 * 60;

/// Сохранение (имена как у Create: `SmartBlockEntity.write`).
pub(crate) const KEY_STATE: &str = "State";
const KEY_VALUE: &str = "ScrollValue";
pub(crate) const KEY_CHANGE: &str = "ChangeTimer";
/// Что видит клиент.
const KEY_SHOW: &str = "PbShow";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Repeater,
    Extender,
    Timer,
    Powered,
    Toggle,
}

fn kind_of(block: &str) -> Option<Kind> {
    Some(match block {
        PULSE_REPEATER => Kind::Repeater,
        PULSE_EXTENDER => Kind::Extender,
        PULSE_TIMER => Kind::Timer,
        POWERED_LATCH => Kind::Powered,
        TOGGLE_LATCH => Kind::Toggle,
        _ => return None,
    })
}

pub(crate) fn is_brass(block: &str) -> bool {
    matches!(kind_of(block), Some(Kind::Repeater | Kind::Extender | Kind::Timer))
}

pub(crate) fn is_diode(block: &str) -> bool {
    kind_of(block).is_some()
}

impl Kind {
    /// `getDelay`: латунные диоды — 2, триггеры — 1.
    fn delay(self) -> i32 {
        match self {
            Kind::Powered | Kind::Toggle => 1,
            _ => 2,
        }
    }
    /// `BrassDiodeBlockEntity.defaultValue`.
    fn default_interval(self) -> i32 {
        if self == Kind::Timer { 20 } else { 2 }
    }
}

// ───────────────────────── направления и сигналы ─────────────────────────

fn dir(v: IVec3) -> Direction {
    match (v.x, v.y, v.z) {
        (0, -1, 0) => Direction::Down,
        (0, 1, 0) => Direction::Up,
        (0, 0, -1) => Direction::North,
        (0, 0, 1) => Direction::South,
        (-1, 0, 0) => Direction::West,
        _ => Direction::East,
    }
}

fn vec(d: Direction) -> IVec3 {
    IVec3::from_array(d.normal())
}

fn facing(s: &str) -> IVec3 {
    kinetics::prop(s, "facing").and_then(plotsrv::direction_named).unwrap_or(IVec3::NEG_Z)
}

fn flag(s: &str, key: &str) -> bool {
    kinetics::prop(s, key) == Some("true")
}

fn with_flag(s: &str, key: &str, v: bool) -> String {
    plotsrv::with_prop(s, key, if v { "true" } else { "false" })
}

/// `Direction.getClockWise()` (вокруг вертикали): север → восток → юг → запад.
fn clockwise(v: IVec3) -> IVec3 {
    IVec3::new(-v.z, 0, v.x)
}

fn counter_clockwise(v: IVec3) -> IVec3 {
    IVec3::new(v.z, 0, -v.x)
}

/// Чтение мира для логики диода: сила, с которой блок в `pos` питает соседа со стороны `d`
/// (`SignalGetter.getSignal`), и состояние блока строкой.
struct Reader<'a> {
    signal: &'a dyn Fn(IVec3, Direction) -> i32,
    state: &'a dyn Fn(IVec3) -> Option<String>,
}

impl Reader<'_> {
    fn wire_power(&self, p: IVec3) -> i32 {
        (self.state)(p)
            .filter(|s| kinetics::block_of(s) == "minecraft:redstone_wire")
            .and_then(|s| kinetics::prop(&s, "power").and_then(|v| v.parse().ok()))
            .unwrap_or(0)
    }

    /// `DiodeBlock.getInputSignal`: сзади (со стороны `facing`), провод — своей силой.
    fn input(&self, pos: IVec3, f: IVec3) -> i32 {
        let back = pos + f;
        let i = (self.signal)(back, dir(f));
        if i >= 15 {
            return i;
        }
        i.max(self.wire_power(back))
    }

    /// `PoweredLatchBlock.isPoweredOnSides`.
    fn sides(&self, pos: IVec3, f: IVec3) -> bool {
        [clockwise(f), counter_clockwise(f)].into_iter().any(|d| (self.signal)(pos + d, dir(d)) > 0 || self.wire_power(pos + d) > 0)
    }
}

/// `checkTickOnNeighbor`: нужен ли тик (тогда — через `delay`).
fn needs_tick(kind: Kind, s: &str, pos: IVec3, r: &Reader<'_>) -> bool {
    let f = facing(s);
    let back = flag(s, "powered");
    let should_back = r.input(pos, f) > 0;
    match kind {
        Kind::Powered => back != should_back || flag(s, "powered_side") != r.sides(pos, f),
        _ => back != should_back,
    }
}

/// Запланированный тик: новое состояние и нужен ли ещё один тик через `delay`.
fn tick_state(kind: Kind, s: &str, pos: IVec3, r: &Reader<'_>) -> (String, bool) {
    let f = facing(s);
    let back = flag(s, "powered");
    let should_back = r.input(pos, f) > 0;
    match kind {
        Kind::Powered => {
            // `PoweredLatchBlock.tick`.
            let side = flag(s, "powered_side");
            let should_side = r.sides(pos, f);
            let mut st = s.to_owned();
            if back != should_back {
                st = with_flag(&st, "powered", should_back);
                if should_back {
                    st = with_flag(&st, "powering", true);
                } else if side {
                    st = with_flag(&st, "powering", false);
                }
            }
            if side != should_side {
                st = with_flag(&st, "powered_side", should_side);
                if should_side {
                    st = with_flag(&st, "powering", false);
                } else if back {
                    st = with_flag(&st, "powering", true);
                }
            }
            (st, false)
        }
        _ => {
            // `DiodeBlock.tick` (без блокировки: `isLocked` у этих диодов — false).
            let mut again = false;
            let mut st = s.to_owned();
            if back && !should_back {
                st = with_flag(&st, "powered", false);
            } else if !back {
                st = with_flag(&st, "powered", true);
                again = !should_back;
            }
            // `ToggleLatchBlock.tick`: вход включился — переключить выход.
            if kind == Kind::Toggle && flag(&st, "powered") && !back {
                st = with_flag(&st, "powering", !flag(&st, "powering"));
            }
            (st, again)
        }
    }
}

/// Сила на грани `face` (сторона диода, которой он касается читающего блока): вперёд —
/// против `facing` (`getSignal`: `FACING == side` в ванильных направлениях).
fn diode_signal(kind: Kind, s: &str, face: IVec3) -> i32 {
    if face != -facing(s) {
        return 0;
    }
    let on = match kind {
        Kind::Repeater | Kind::Extender | Kind::Timer => flag(s, "powering") ^ flag(s, "inverted"),
        _ => flag(s, "powering"),
    };
    if on { 15 } else { 0 }
}

// ───────────────────────── сервер: отложенные действия ─────────────────────────

#[derive(Default)]
struct Pending {
    /// Обновить блок перед диодом и его соседей (`updateNeighborsInFront`): измерение,
    /// клетка, состояние диода.
    fronts: Vec<(String, IVec3, String)>,
    /// Проверить опору (`canSurvive` при обновлении снизу).
    survive: Vec<(String, IVec3)>,
    /// Тик после установки (`setPlacedBy`): измерение, клетка, игровое время.
    placed: Vec<(String, IVec3, i64)>,
}

static PENDING: LazyLock<Mutex<Pending>> = LazyLock::new(|| Mutex::new(Pending::default()));

fn pending<R>(f: impl FnOnce(&mut Pending) -> R) -> R {
    f(&mut PENDING.lock().unwrap_or_else(|e| e.into_inner()))
}

static KEYS: OnceLock<HashMap<&'static str, BlockKey>> = OnceLock::new();
pub(crate) static DUST: OnceLock<ParticleKey> = OnceLock::new();

fn key_of(block: &str) -> Option<BlockKey> {
    KEYS.get()?.get(block).copied()
}

/// Латунный диод на сервере.
#[derive(Clone, Copy, Default)]
struct Brass {
    state: i32,
    max: i32,
    loaded: bool,
    /// Отправленное клиенту: состояние, игровое время, прирост за тик, интервал.
    shown: Option<(i32, i64, i32, i32)>,
    prev: i32,
}

impl Brass {
    fn from_saved(nbt: &Compound, kind: Kind) -> Self {
        let state = nbt_int(nbt, KEY_STATE).unwrap_or(0);
        let max = nbt_int(nbt, KEY_VALUE).unwrap_or(kind.default_interval()).clamp(INTERVAL_MIN, INTERVAL_MAX);
        Self { state, max, loaded: true, shown: None, prev: state }
    }

    fn configure(&mut self, interval: i32) {
        self.max = interval;
        self.state = self.state.clamp(0, interval);
    }

    // Compare to the durable data, not this tick's first runtime read:
    // the value board can change both fields before an idle diode ticks.
    fn persist(self, nbt: &mut Compound) -> bool {
        if nbt_int(nbt, KEY_STATE) == Some(self.state) && nbt_int(nbt, KEY_VALUE) == Some(self.max) {
            return false;
        }
        nbt.insert(KEY_STATE.into(), Tag::Int(self.state));
        nbt.insert(KEY_VALUE.into(), Tag::Int(self.max));
        true
    }
}

/// Аналоговый рычаг на сервере.
#[derive(Clone, Copy, Default)]
struct Lever {
    state: i32,
    last_change: i32,
    loaded: bool,
    dirty: bool,
}

static BRASS: LazyLock<Mutex<HashMap<(String, IVec3), Brass>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
static LEVERS: LazyLock<Mutex<HashMap<(String, IVec3), Lever>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

fn brass<R>(f: impl FnOnce(&mut HashMap<(String, IVec3), Brass>) -> R) -> R {
    f(&mut BRASS.lock().unwrap_or_else(|e| e.into_inner()))
}

fn levers<R>(f: impl FnOnce(&mut HashMap<(String, IVec3), Lever>) -> R) -> R {
    f(&mut LEVERS.lock().unwrap_or_else(|e| e.into_inner()))
}

pub(crate) fn clear_server() {
    brass(|m| m.clear());
    levers(|m| m.clear());
    pending(|p| *p = Pending::default());
}

fn state_at(host: &dyn ServerHost, level: LevelRef, p: IVec3) -> Option<String> {
    level.block_state(host, p.to_array()).and_then(|b| host.block_state_string(b))
}

/// `setBlock(UPDATE_ALL)`.
fn set_state(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, s: &str) -> bool {
    let Some(id) = host.block_state_id(s) else { return false };
    level.set_block(host, pos.to_array(), id, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS).unwrap_or(false)
}

/// Выполнить отложенное измерения `dim` (только в клетке `only`, если задана).
fn flush(host: &mut dyn ServerHost, level: LevelRef, dim: &str, only: Option<IVec3>) {
    let take = |v: &mut Vec<(String, IVec3, String)>| {
        let (mine, rest): (Vec<_>, Vec<_>) = v.drain(..).partition(|(d, p, _)| d == dim && only.is_none_or(|o| o == *p));
        *v = rest;
        mine
    };
    let fronts = pending(|p| take(&mut p.fronts));
    for (_, pos, s) in fronts {
        // `DiodeBlock.updateNeighborsInFront`.
        let f = facing(&s);
        let front = (pos - f).to_array();
        let Some(id) = host.block_state_id(&s) else { continue };
        let _ = level.neighbor_changed(host, front, id);
        let _ = level.update_neighbors(host, front, id, NeighbourUpdate::NeighboursExcept(dir(f)));
    }
    if only.is_some() {
        return;
    }
    let survive: Vec<IVec3> = pending(|p| {
        let (mine, rest): (Vec<_>, Vec<_>) = p.survive.drain(..).partition(|(d, _)| d == dim);
        p.survive = rest;
        mine.into_iter().map(|(_, q)| q).collect::<HashSet<_>>().into_iter().collect()
    });
    for pos in survive {
        let Some(s) = state_at(&*host, level, pos) else { continue };
        if !is_diode(kinetics::block_of(&s)) {
            continue;
        }
        // `DiodeBlock.canSurviveOn`: верх блока снизу — «жёсткая» опора.
        let below = (pos - IVec3::Y).to_array();
        if level.block_face_sturdy(&*host, below, mod_api::BlockFace::Up, mod_api::SupportType::Rigid) != Some(true) {
            let _ = level.destroy_block(host, pos.to_array(), true, None, false);
        }
    }
    let now = level.game_time(&*host).unwrap_or(0);
    let due: Vec<IVec3> = pending(|p| {
        let (mine, rest): (Vec<_>, Vec<_>) = p.placed.drain(..).partition(|(d, _, t)| d == dim && *t <= now);
        p.placed = rest;
        mine.into_iter().map(|(_, q, _)| q).collect()
    });
    for pos in due {
        // Тик идёт тем же путём, что и запланированный (`tick_block` ниже).
        let _ = level.block_tick(host, pos.to_array());
    }
    // Тики могли сменить состояние — их обновления спереди тоже сейчас.
    let fronts = pending(|p| take(&mut p.fronts));
    for (_, pos, s) in fronts {
        let f = facing(&s);
        let front = (pos - f).to_array();
        let Some(id) = host.block_state_id(&s) else { continue };
        let _ = level.neighbor_changed(host, front, id);
        let _ = level.update_neighbors(host, front, id, NeighbourUpdate::NeighboursExcept(dir(f)));
    }
}

/// Конец тика уровня: обновления перед диодами, опора, тики после установки.
pub(crate) fn level_tick_post(host: &mut dyn ServerHost, level: LevelRef) {
    let Some(dim) = level.dimension().id(&*host) else { return };
    let dim = dim.as_str().to_owned();
    flush(host, level, &dim, None);
}

/// Установка диода (`BlockItem.canPlace` → `DiodeBlock.canSurvive`): без «жёсткой» опоры
/// снизу — нельзя.
pub(crate) fn entity_place(host: &mut dyn ServerHost, e: &mut mod_api::EntityPlaceEvent) -> Flow {
    let Some(s) = host.block_state_string(e.state) else { return Flow::Continue };
    if !is_diode(kinetics::block_of(&s)) {
        return Flow::Continue;
    }
    let Some(level) = e.placer.and_then(|p| p.level(&*host)) else { return Flow::Continue };
    let below = [e.pos.x, e.pos.y - 1, e.pos.z];
    if level.block_face_sturdy(&*host, below, mod_api::BlockFace::Up, mod_api::SupportType::Rigid) == Some(false) {
        e.cancelled = true;
        return Flow::Cancel;
    }
    Flow::Continue
}

// ───────────────────────── клики ─────────────────────────

fn mode_ok(host: &dyn Host, player: Option<PlayerRef>) -> bool {
    player.and_then(|p| p.may_build(host)).unwrap_or(true)
}

/// Клиент и сервер: заберёт ли блок `state` ПКМ предметом `held` (`useItemOn` диодов).
pub(crate) fn takes_click(state: &str, held: &str, sneaking: bool) -> bool {
    let Some(kind) = kind_of(kinetics::block_of(state)) else { return false };
    if sneaking || held == "create:wrench" {
        return false;
    }
    // `PoweredLatchBlock.activated`: со входом сзади или сбоку — не переключается.
    kind != Kind::Powered || flag(state, "powered") == flag(state, "powered_side")
}

/// Аналоговый рычаг Create или такой же у аддона.
pub(crate) fn is_lever(s: &str) -> bool {
    let block = kinetics::block_of(s);
    block == ANALOG_LEVER || crate::api::levers::is(block)
}

fn click(host: &mut dyn ServerHost, click: &mod_api::BlockClick<'_>) -> Option<InteractionResult> {
    let dim = click.dimension.key().id().to_owned();
    let level = level_of(&*host, &dim)?;
    let pos = IVec3::from_array(click.pos);
    let s = state_at(&*host, level, pos)?;
    let block = kinetics::block_of(&s).to_owned();
    if is_lever(&s) {
        return lever_click(host, level, &dim, pos, &s, click);
    }
    let kind = kind_of(&block)?;
    let held = click.stack.map(|st| st.item().id(&*host).as_str().to_owned()).filter(|id| id != "minecraft:air" && !id.is_empty()).unwrap_or_default();
    let sneak = create::sneaking(&*host, click.player_entity_id);
    let player = host.player(click.player);
    if !mode_ok(&*host, player) || !takes_click(&s, &held, sneak) {
        return None;
    }
    toggle(host, level, &dim, pos, &s, kind);
    Some(InteractionResult::Success)
}

/// `BrassDiodeBlock.toggle` и `ToggleLatchBlock.activated`.
fn toggle(host: &mut dyn ServerHost, level: LevelRef, dim: &str, pos: IVec3, s: &str, kind: Kind) {
    let key = if matches!(kind, Kind::Powered | Kind::Toggle) { "powering" } else { "inverted" };
    let pitch = if !flag(s, key) { 0.6 } else { 0.5 };
    let new = with_flag(s, key, !flag(s, key));
    set_state(host, level, pos, &new);
    let _ = level.play_sound(host, "minecraft:block.lever.click", (pos.as_dvec3() + 0.5).to_array(), mod_api::SoundSource::Blocks, 0.3, pitch);
    flush(host, level, dim, Some(pos));
}

/// Короткий клик по окошку интервала (`BrassDiodeScrollValueBehaviour.onShortInteract`).
pub(crate) fn short_interact(host: &mut dyn ServerHost, level: LevelRef, dim: &str, pos: IVec3, player: PlayerRef) {
    let Some(s) = state_at(&*host, level, pos) else { return };
    let Some(kind) = kind_of(kinetics::block_of(&s)) else { return };
    if !is_brass(kinetics::block_of(&s)) || !mode_ok(&*host, Some(player)) {
        return;
    }
    let sneak = player.entity().is_shift_key_down(&*host).unwrap_or(false);
    let held = mod_api::LivingRef::new(player.entity())
        .hand_item(&*host, mod_api::Hand::Main)
        .map(|st| st.item().id(&*host).as_str().to_owned())
        .unwrap_or_default();
    if sneak || held == "create:wrench" {
        return;
    }
    toggle(host, level, dim, pos, &s, kind);
}

/// Интервал с доски (`BrassDiodeScrollValueBehaviour.setValueSettings`): ряд и значение.
pub(crate) fn set_interval(host: &mut dyn ServerHost, level: LevelRef, dim: &str, pos: IVec3, row: i32, value: i32) {
    let Some(s) = state_at(&*host, level, pos) else { return };
    if !is_brass(kinetics::block_of(&s)) {
        return;
    }
    let key = (dim.to_owned(), pos);
    let Some(cur) = brass(|m| m.get(&key).filter(|b| b.loaded).map(|b| b.max)) else { return };
    let mult = match row {
        0 => 1,
        1 => 20,
        _ => 60 * 20,
    };
    if (row, value) != value_settings(cur) {
        // `playFeedbackSound`.
        let at = (pos.as_dvec3() + 0.5).to_array();
        let _ = level.play_sound(host, "minecraft:entity.item_frame.add_item", at, mod_api::SoundSource::Blocks, 0.25, 2.0);
        let _ = level.play_sound(host, "minecraft:block.note_block.iron_xylophone", at, mod_api::SoundSource::Blocks, 0.03, 1.125);
    }
    let v = (value.max(1) * mult).max(2).clamp(INTERVAL_MIN, INTERVAL_MAX);
    brass(|m| {
        if let Some(b) = m.get_mut(&key) {
            // `onMaxDelayChanged`.
            b.configure(v);
        }
    });
}

pub(crate) fn interval(dim: &str, pos: IVec3) -> Option<i32> {
    brass(|m| m.get(&(dim.to_owned(), pos)).filter(|b| b.loaded).map(|b| b.max))
}

/// `BrassDiodeScrollValueBehaviour.getValueSettings`: ряд (тики, секунды, минуты) и значение.
pub(crate) fn value_settings(v: i32) -> (i32, i32) {
    if v > 60 * 20 {
        (2, v / (60 * 20))
    } else if v > 60 {
        (1, v / 20)
    } else {
        (0, v)
    }
}

/// `BrassDiodeBlockEntity.format`.
pub(crate) fn format_interval(v: i32) -> String {
    if v < 60 {
        format!("{v}t")
    } else if v < 20 * 60 {
        format!("{}s", v / 20)
    } else {
        format!("{}m", v / 20 / 60)
    }
}

/// `BrassDiodeScrollValueBehaviour.formatSettings`.
pub(crate) fn format_settings(row: i32, value: i32) -> String {
    let v = value.max(1);
    match row {
        0 => format!("{}t", v.max(2)),
        1 => format!("0:{}{v}", if v < 10 { "0" } else { "" }),
        _ => format!("{v}:00"),
    }
}

// ───────────────────────── аналоговый рычаг ─────────────────────────

/// `getConnectedDirection`: пол — вверх, потолок — вниз, стена — `facing`.
fn lever_connected(s: &str) -> IVec3 {
    match kinetics::prop(s, "face") {
        Some("floor") => IVec3::Y,
        Some("ceiling") => IVec3::NEG_Y,
        _ => facing(s),
    }
}

/// `AnalogLeverBlock.useWithoutItem` → `AnalogLeverBlockEntity.changeState`.
fn lever_click(host: &mut dyn ServerHost, level: LevelRef, dim: &str, pos: IVec3, s: &str, click: &mod_api::BlockClick<'_>) -> Option<InteractionResult> {
    let key = (dim.to_owned(), pos);
    let back = create::sneaking(&*host, click.player_entity_id);
    // Данные ещё не прочитаны (не было тика блока) — подождать.
    let state = levers(|m| {
        let l = m.get_mut(&key).filter(|l| l.loaded)?;
        let prev = l.state;
        l.state = (l.state + if back { -1 } else { 1 }).clamp(0, 15);
        if prev != l.state {
            l.last_change = 15;
        }
        l.dirty = true;
        Some(l.state)
    })?;
    let f = 0.25 + ((state + 5) as f32 / 15.0) * 0.5;
    let _ = level.play_sound(host, "minecraft:block.lever.click", (pos.as_dvec3() + 0.5).to_array(), mod_api::SoundSource::Blocks, 0.2, f);
    if kinetics::block_of(s) == ANALOG_LEVER {
        sync_powered(host, level, pos, s, state);
    }
    Some(InteractionResult::Success)
}

/// `powered` шаблона-рычага = «сила > 0»: так его частицы совпадают с `AnalogLeverBlock.animateTick`.
/// Без обновления соседей и их форм: у Create состояние блока не меняется.
fn sync_powered(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, s: &str, state: i32) {
    if flag(s, "powered") == (state != 0) {
        return;
    }
    let new = with_flag(s, "powered", state != 0);
    if let Some(id) = host.block_state_id(&new) {
        let _ = level.set_block(host, pos.to_array(), id, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::KNOWN_SHAPE);
    }
}

fn nbt_int(nbt: &Compound, key: &str) -> Option<i32> {
    match nbt.get(&key.into()) {
        Some(Tag::Int(v)) => Some(*v),
        _ => None,
    }
}

// ───────────────────────── части ─────────────────────────

struct Diodes;

#[mod_api::horizon_part]
impl BlockPart for Diodes {
    /// `DiodeBlock.getStateForPlacement`: выходом от игрока.
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<mod_api::BlockState>> {
        let s = level.state_string(e.state)?;
        if !is_diode(kinetics::block_of(&s)) {
            return None;
        }
        // `Direction.fromYRot`: 0 юг, 1 запад, 2 север, 3 восток; `facing` — обратно.
        let q = ((e.context.yaw as f64 / 90.0 + 0.5).floor() as i64).rem_euclid(4);
        let f = ["north", "east", "south", "west"][q as usize];
        level.state_with_property(e.state, "facing", f).map(Some)
    }

    fn neighbor_changed(&self, level: &mut dyn mod_api::LevelTicksHost, e: &mut mod_api::NeighborChangedEvent) {
        let Some(s) = level.state_string(e.state) else { return };
        let block = kinetics::block_of(&s).to_owned();
        let Some(kind) = kind_of(&block) else { return };
        let pos = IVec3::new(e.pos.x, e.pos.y, e.pos.z);
        let dim = e.dimension.key().id().to_owned();
        // `DiodeBlock.neighborChanged`: сначала опора.
        pending(|p| p.survive.push((dim, pos)));
        let tick = {
            let lv: &dyn mod_api::LevelTicksHost = &*level;
            let signal = |p: IVec3, d: Direction| lv.signal(p.to_array(), d);
            let state = |p: IVec3| lv.block_state(p.to_array()).and_then(|b| lv.state_string(b));
            needs_tick(kind, &s, pos, &Reader { signal: &signal, state: &state })
        };
        if tick && let Some(k) = key_of(&block) {
            // Уже запланированный тик не повторяется (`LevelTicks` хранит один на клетку).
            let _ = level.schedule_block_tick(pos.to_array(), k, kind.delay());
        }
    }

    fn tick_block(&self, level: &mut dyn mod_api::LevelWriteHost, e: &mut mod_api::TickBlockEvent) -> Flow {
        let Some(s) = level.state_string(e.state) else { return Flow::Continue };
        let block = kinetics::block_of(&s).to_owned();
        let Some(kind) = kind_of(&block) else { return Flow::Continue };
        let pos = IVec3::new(e.pos.x, e.pos.y, e.pos.z);
        let (new, again) = {
            let lv: &dyn mod_api::LevelTicksHost = &*level;
            let signal = |p: IVec3, d: Direction| lv.signal(p.to_array(), d);
            let state = |p: IVec3| lv.block_state(p.to_array()).and_then(|b| lv.state_string(b));
            tick_state(kind, &s, pos, &Reader { signal: &signal, state: &state })
        };
        if new != s
            && let Some(id) = level.block_state_id(&new)
        {
            // Ванильный диод пишет с `UPDATE_CLIENTS` и обновляет блок спереди в `onPlace`;
            // здесь соседи — сразу, а соседи блока спереди — в серверной части тика.
            let _ = level.set_block(pos.to_array(), id, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS);
        }
        if again && let Some(k) = key_of(&block) {
            let _ = level.schedule_block_tick(pos.to_array(), k, kind.delay());
        }
        Flow::Cancel
    }

    /// `DiodeBlock.updateShape`: блок снизу сменился — проверить опору.
    fn update_shape(&self, level: &mut dyn mod_api::LevelTicksHost, e: &mut mod_api::UpdateShapeEvent) -> Option<mod_api::BlockState> {
        let s = level.state_string(e.state)?;
        if !is_diode(kinetics::block_of(&s)) {
            return None;
        }
        if e.direction == Direction::Down {
            let dim = e.dimension.key().id().to_owned();
            pending(|p| p.survive.push((dim, IVec3::new(e.pos.x, e.pos.y, e.pos.z))));
        }
        Some(e.state)
    }

    /// Свойства ванильного повторителя (`initialProperties(() -> Blocks.REPEATER)`): поршень
    /// ломает. Часть висит только на диодах.
    fn piston_push_reaction(&self, _e: &mut mod_api::PistonPushReactionEvent) -> Option<mod_api::PushReaction> {
        Some(mod_api::PushReaction::Popped)
    }

    fn is_signal_source(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::IsSignalSourceEvent) {
        if level.state_string(e.state).is_some_and(|s| is_diode(kinetics::block_of(&s))) {
            e.source = true;
        }
    }

    fn block_signal(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::BlockSignalEvent) {
        let Some(s) = level.state_string(e.state) else { return };
        if let Some(kind) = kind_of(kinetics::block_of(&s)) {
            e.signal = diode_signal(kind, &s, vec(e.face));
        }
    }

    /// `canConnectRedstone`: латунные диоды и триггер-защёлка — по оси, триггер — с любой
    /// горизонтальной стороны.
    fn should_redstone_wire_connect_to(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::ShouldRedstoneWireConnectToEvent) {
        let Some(s) = level.state_string(e.state) else { return };
        let Some(kind) = kind_of(kinetics::block_of(&s)) else { return };
        e.connected = match e.direction {
            None => false,
            Some(d) => {
                let v = vec(d);
                if kind == Kind::Powered { v.y == 0 } else { kinetics::axis_sign(v).0 == kinetics::axis_sign(facing(&s)).0 }
            }
        };
    }

    /// Каждая смена состояния диода — обновить блок спереди (`onPlace`); снятый диод — тоже
    /// (`affectNeighborsAfterRemoval`).
    fn on_block_state_change(&self, level: mod_api::LevelSide<'_>, e: &mut mod_api::OnBlockStateChangeEvent) {
        let mod_api::LevelSide::Server(level) = level else { return };
        if e.predicted {
            return;
        }
        let (Some(st), Some(old), Some(new)) = (level.state_string(e.state), level.state_string(e.old), level.state_string(e.new)) else { return };
        let (b, bo, bn) = (kinetics::block_of(&st), kinetics::block_of(&old), kinetics::block_of(&new));
        let dim = e.dimension.key().id().to_owned();
        let pos = IVec3::new(e.pos.x, e.pos.y, e.pos.z);
        if b == bn && is_diode(bn) {
            pending(|p| p.fronts.push((dim.clone(), pos, new.clone())));
        }
        if b == bo && bo != bn && is_diode(bo) {
            pending(|p| p.fronts.push((dim, pos, old.clone())));
        }
    }

    fn use_item_on(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseItemOnEvent<'_>) -> Option<InteractionResult> {
        click(host, e.click)
    }

    fn use_without_item(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        click(host, e.click)
    }
}

#[mod_api::horizon_part]
impl BlockEntityPart for Diodes {
    fn block_entity_ticks(&self, _host: &dyn Host, e: &mut BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }

    /// `BrassDiodeBlockEntity.tick` → `updateState` повторителя, удлинителя и генератора.
    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut BlockEntityTickEvent<'_>) {
        *e.reply = BlockEntityTickReply::Unchanged;
        let dim = host.dimension().to_owned();
        let Some(level) = level_of(&*host, &dim) else { return };
        let pos = IVec3::from_array(e.pos);
        // Обновления спереди от тика блока в этом тике — раньше логики, как у Create.
        flush(host, level, &dim, Some(pos));
        let Some(s) = state_at(&*host, level, pos) else { return };
        let Some(kind) = kind_of(kinetics::block_of(&s)) else { return };
        if !is_brass(kinetics::block_of(&s)) {
            return;
        }
        let key = (dim.clone(), pos);
        let mut b = brass(|m| m.get(&key).copied()).unwrap_or_default();
        if !b.loaded {
            b = Brass::from_saved(&e.entity.nbt, kind);
        }
        let powered = flag(&s, "powered");
        let powering = flag(&s, "powering");
        let max = b.max;
        let at_max = b.state >= max;
        let at_min = b.state <= 0;
        let _ = at_max;
        let mut set_powering: Option<bool> = None;
        match kind {
            Kind::Repeater => 'r: {
                // `PulseRepeaterBlockEntity.updateState`.
                if at_min && !powered {
                    break 'r;
                }
                if b.state > max + 1 {
                    if !powered && !powering {
                        b.state = 0;
                    }
                    break 'r;
                }
                b.state += 1;
                if b.state == max - 1 && !powering {
                    set_powering = Some(true);
                }
                if b.state == max + 1 && powering {
                    set_powering = Some(false);
                }
            }
            Kind::Extender => 'x: {
                // `PulseExtenderBlockEntity.updateState`.
                if at_min && !powered {
                    break 'x;
                }
                if at_min || powered {
                    set_powering = Some(true);
                    b.state = max;
                    break 'x;
                }
                if b.state == 1 {
                    if powering {
                        set_powering = Some(false);
                    }
                    if !powered {
                        b.state = 0;
                    }
                    break 'x;
                }
                if !powered {
                    b.state -= 1;
                }
            }
            _ => {
                // `PulseTimerBlockEntity.updateState`.
                if powered || b.state >= max - 1 {
                    b.state = 0;
                } else {
                    b.state += 1;
                }
                let should = !powered && if max == 2 { b.state == 0 } else { b.state <= 1 };
                if powering != should {
                    set_powering = Some(should);
                }
            }
        }
        if let Some(v) = set_powering
            && v != powering
        {
            set_state(host, level, pos, &with_flag(&s, "powering", v));
            flush(host, level, &dim, Some(pos));
        }
        if b.persist(&mut e.entity.nbt) {
            *e.reply = BlockEntityTickReply::Changed;
        }
        // Клиент считает состояние сам от последней присланной точки (как клиентский тик
        // Create); новая точка — когда счёт пошёл иначе.
        let now = level.game_time(&*host).unwrap_or(0);
        let rate = b.state - b.prev;
        let predicted = b.shown.map(|(st, t, r, m)| (st + r * (now - t) as i32, m));
        if predicted != Some((b.state, b.max)) {
            b.shown = Some((b.state, now, rate, b.max));
            let mut c = Compound::new();
            c.insert("S".into(), Tag::Int(b.state));
            c.insert("T".into(), Tag::Long(now));
            c.insert("R".into(), Tag::Int(rate));
            c.insert("M".into(), Tag::Int(b.max));
            e.entity.nbt.insert(KEY_SHOW.into(), Tag::Compound(c));
            *e.reply = BlockEntityTickReply::Changed;
            host.block_entity_sync(e.pos);
        }
        b.prev = b.state;
        brass(|m| m.insert(key, b));
    }

    fn block_entity_update_tag(&self, e: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let t = e.entity.nbt.get(&KEY_SHOW.into())?.clone();
        let mut c = Compound::new();
        c.insert(KEY_SHOW.into(), t);
        Some(c)
    }

    /// `BrassDiodeRenderer`: индикатор цветом хода (`getProgress`), без поворота.
    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut BlockEntitySubmitEvent<'_>) {
        crate::createui::submit_box(&mut *e.draw, IVec3::from_array(e.pos));
        let Some(s) = host.block_state_string(e.state) else { return };
        if !is_brass(kinetics::block_of(&s)) {
            return;
        }
        // A Ponder virtual block is never an in-world timed diode. Its clock,
        // and even its logical position, must not update the live brass cache.
        let scene = crate::ponder::show::frame().is_some();
        if !scene && crate::ponder::scene_rendering() {
            if let Some((state,max)) = crate::ponder::pulse_pose(e.pos, kinetics::block_of(&s)) {
                draw_diode_indicator(e.draw,state,max);
                crate::ponder::draw_pulse_box(e.pos,kinetics::block_of(&s),e.draw);
            }
            return;
        }
        let (state, max) = match e.entity.nbt.get(&KEY_SHOW.into()) {
            Some(Tag::Compound(c)) => {
                let i = |k: &str| match c.get(&k.into()) {
                    Some(Tag::Int(v)) => *v,
                    _ => 0,
                };
                let t = match c.get(&"T".into()) {
                    Some(Tag::Long(v)) => *v,
                    _ => 0,
                };
                let now = crate::create::game_time(&*e.draw);
                (i("S") + i("R") * (now - t).max(0) as i32, i("M"))
            }
            _ => (0, 2),
        };
        let pos = IVec3::from_array(e.pos);
        if !scene {
            client(|c| {
                let t = c.ticks;
                c.brass.insert(pos, (max.max(INTERVAL_MIN), t));
            });
        }
        draw_diode_indicator(e.draw,state,max);
    }
}

fn draw_diode_indicator(draw: &mut dyn mod_api::BlockEntityDrawContext, state: i32, max: i32) {
        let max = max.max(2);
        let progress = state.clamp(0, max) as f32 / max as f32;
        let color = mix_colors(0x2C0300, 0xCD0000, progress);
        element(draw, "create:block/diodes/pulse_repeater/idle", [3.96875, 1.96875, 3.96875], [12.03125, 3.0, 12.03125], &DIODE_INDICATOR, color);
}

/// Грани индикатора диода (`create:block/diodes/indicator`).
const DIODE_INDICATOR: [Face; 5] = [
    Face { dir: Direction::North, uv: [4.0, 4.0, 12.0, 5.0], rot: 180 },
    Face { dir: Direction::East, uv: [11.0, 4.0, 12.0, 12.0], rot: 90 },
    Face { dir: Direction::South, uv: [4.0, 11.0, 12.0, 12.0], rot: 0 },
    Face { dir: Direction::West, uv: [4.0, 12.0, 5.0, 4.0], rot: 90 },
    Face { dir: Direction::Up, uv: [4.0, 4.0, 12.0, 12.0], rot: 0 },
];

/// Грани индикатора рычага (`create:block/analog_lever/indicator`).
const LEVER_INDICATOR: [Face; 4] = [
    Face { dir: Direction::North, uv: [2.0, 10.0, 3.0, 16.0], rot: 270 },
    Face { dir: Direction::East, uv: [3.0, 9.0, 11.02, 10.0], rot: 0 },
    Face { dir: Direction::South, uv: [11.0, 10.0, 12.0, 16.0], rot: 90 },
    Face { dir: Direction::West, uv: [3.0, 9.0, 11.02, 10.0], rot: 0 },
];

struct Face {
    dir: Direction,
    uv: [f32; 4],
    rot: u32,
}

/// Элемент модели (`from`..`to` в шестнадцатых) гранями, как их печёт `FaceBakery`
/// (`FaceInfo`, поворот UV), каждая — умноженная на цвет (`SuperByteBuffer.color`).
fn element(draw: &mut dyn mod_api::BlockEntityDrawContext, sprite: &str, from: [f32; 3], to: [f32; 3], faces: &[Face], color: u32) {
    let [x0, y0, z0] = from.map(|v| v / 16.0);
    let [x1, y1, z1] = to.map(|v| v / 16.0);
    for f in faces {
        let v: [[f32; 3]; 4] = match f.dir {
            Direction::Down => [[x0, y0, z1], [x0, y0, z0], [x1, y0, z0], [x1, y0, z1]],
            Direction::Up => [[x0, y1, z0], [x0, y1, z1], [x1, y1, z1], [x1, y1, z0]],
            Direction::North => [[x1, y1, z0], [x1, y0, z0], [x0, y0, z0], [x0, y1, z0]],
            Direction::South => [[x0, y1, z1], [x0, y0, z1], [x1, y0, z1], [x1, y1, z1]],
            Direction::West => [[x0, y1, z0], [x0, y0, z0], [x0, y0, z1], [x0, y1, z1]],
            Direction::East => [[x1, y1, z1], [x1, y0, z1], [x1, y0, z0], [x1, y1, z0]],
        };
        // Вершина i берёт угол UV (i + rot/90) % 4: углу k — вершина (k - rot/90) % 4.
        let s = (f.rot / 90) as usize % 4;
        let corners = [0usize, 1, 2, 3].map(|k| v[(k + 4 - s) % 4]);
        draw.quad(sprite, corners, f.uv, color);
    }
}

/// `Color.mixColors`.
fn mix_colors(c1: u32, c2: u32, w: f32) -> u32 {
    let ch = |c: u32, s: u32| ((c >> s) & 0xFF) as f32;
    let mix = |s: u32| ((ch(c1, s) + (ch(c2, s) - ch(c1, s)) * w) as i32).clamp(0, 255) as u32;
    (mix(16) << 16) | (mix(8) << 8) | mix(0)
}

struct AnalogLever;

#[mod_api::horizon_part]
impl BlockPart for AnalogLever {
    /// `getSignal` — сила во все стороны, `getDirectSignal` — только в опору.
    fn block_signal(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::BlockSignalEvent) {
        let Some(s) = level.state_string(e.state) else { return };
        if !is_lever(&s) {
            return;
        }
        if e.direct && vec(e.face) != -lever_connected(&s) {
            e.signal = 0;
            return;
        }
        let dim = e.dimension.key().id().to_owned();
        let pos = IVec3::new(e.pos.x, e.pos.y, e.pos.z);
        e.signal = levers(|m| m.get(&(dim, pos)).map_or(0, |l| l.state));
    }

    fn use_without_item(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        click(host, e.click)
    }
}

#[mod_api::horizon_part]
impl BlockEntityPart for AnalogLever {
    fn block_entity_ticks(&self, _host: &dyn Host, e: &mut BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }

    /// `AnalogLeverBlockEntity.tick`: через 15 тиков после смены — обновить соседей и опору.
    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut BlockEntityTickEvent<'_>) {
        *e.reply = BlockEntityTickReply::Unchanged;
        let dim = host.dimension().to_owned();
        let Some(level) = level_of(&*host, &dim) else { return };
        let pos = IVec3::from_array(e.pos);
        let Some(s) = state_at(&*host, level, pos) else { return };
        if !is_lever(&s) {
            return;
        }
        let key = (dim, pos);
        // Сила пишется в первый же тик: нет её — рычаг новый, а память осталась от прежнего.
        let mut l = levers(|m| m.get(&key).copied()).filter(|_| e.entity.nbt.contains_key(&KEY_STATE.into())).unwrap_or_default();
        if !l.loaded {
            l.state = nbt_int(&e.entity.nbt, KEY_STATE).unwrap_or(0).clamp(0, 15);
            l.last_change = nbt_int(&e.entity.nbt, KEY_CHANGE).unwrap_or(0);
            l.loaded = true;
            l.dirty = true;
        }
        if l.last_change > 0 {
            l.last_change -= 1;
            if l.last_change == 0 {
                // `AnalogLeverBlock.updateNeighbors`.
                if let Some(id) = host.block_state_id(&s) {
                    let _ = level.update_neighbors(host, pos.to_array(), id, NeighbourUpdate::Neighbours);
                    let _ = level.update_neighbors(host, (pos - lever_connected(&s)).to_array(), id, NeighbourUpdate::Neighbours);
                }
            }
            e.entity.nbt.insert(KEY_CHANGE.into(), Tag::Int(l.last_change));
            *e.reply = BlockEntityTickReply::Changed;
        }
        if kinetics::block_of(&s) == ANALOG_LEVER {
            sync_powered(host, level, pos, &s, l.state);
        } else if l.last_change == 0 && flag(&s, "powered") != (l.state > 0) {
            set_state(host, level, pos, &with_flag(&s, "powered", l.state > 0));
        }
        if l.dirty {
            l.dirty = false;
            e.entity.nbt.insert(KEY_STATE.into(), Tag::Int(l.state));
            e.entity.nbt.insert(KEY_CHANGE.into(), Tag::Int(l.last_change));
            *e.reply = BlockEntityTickReply::Changed;
            host.block_entity_sync(e.pos);
        }
        levers(|m| m.insert(key, l));
    }

    fn block_entity_update_tag(&self, e: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let mut c = Compound::new();
        // Игра берёт один ответ, а у рычага с передатчиком клиенту нужны и частоты.
        crate::redlink::synced_slots(&e.entity.nbt, &mut c);
        c.insert(KEY_STATE.into(), Tag::Int(nbt_int(&e.entity.nbt, KEY_STATE).unwrap_or(0)));
        Some(c)
    }

    /// `AnalogLeverRenderer`: ручка повёрнута на силу/15 × 90°, индикатор — цветом силы.
    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut BlockEntitySubmitEvent<'_>) {
        let Some(s) = host.block_state_string(e.state) else { return };
        if !is_lever(&s) {
            return;
        }
        let target = nbt_int(&e.entity.nbt, KEY_STATE).unwrap_or(0) as f32;
        let pos = IVec3::from_array(e.pos);
        let partial = e.draw.partial();
        // A Ponder analogue lever is a synthetic draw BE with its own
        // authored Chaser.EXP. Do not touch the live coordinate cache.
        let state = crate::ponder::show::lever(e.pos).or_else(|| crate::ponder::analog_pose(e.pos)).unwrap_or_else(|| client(|c| {
            let l = c.levers.entry(pos).or_insert((0.0, 0.0, target, 0));
            l.2 = target;
            l.3 = c.ticks;
            l.0 + (l.1 - l.0) * partial
        }));
        // `transform`: поворот по `facing` вокруг вертикали, затем по `face` вокруг X.
        let f = facing(&s);
        let ry = match (f.x, f.z) {
            (0, 1) => 0.0,
            (-1, 0) => -90.0,
            (0, -1) => 180.0,
            _ => 90.0,
        };
        let rx = match kinetics::prop(&s, "face") {
            Some("floor") => 0.0,
            Some("wall") => 90.0,
            _ => 180.0,
        };
        let draw = &mut *e.draw;
        draw.push();
        draw.rotate_about([0.0, 1.0, 0.0], ry, [0.5; 3]);
        draw.rotate_about([1.0, 0.0, 0.0], rx, [0.5; 3]);
        draw.push();
        draw.rotate_about([1.0, 0.0, 0.0], state / 15.0 * 90.0, [0.5, 1.0 / 16.0, 0.5]);
        create::draw_model(draw, LEVER_HANDLE, &[], None);
        draw.pop();
        let color = mix_colors(0x2C0300, 0xCD0000, state / 15.0);
        element(draw, "create:block/analog_lever", [4.99, 1.0, 3.99], [11.01, 2.0, 12.01], &LEVER_INDICATOR, color);
        draw.pop();
    }
}

pub(crate) fn attach_lever(r: &mut dyn Registrar, kind: &mod_api::BlockEntityTypeKey) {
    if let Err(e) = r.block_entity_part(kind, AnalogLever) {
        eprintln!("physblock: аналоговый рычаг аддона не подключён: {e:?}");
    }
}

pub(crate) const LEVER_HANDLE: &str = "create:block/analog_lever/handle";

/// `BrassDiodeBlock`/`ToggleLatchBlock` после установки (`DiodeBlock.setPlacedBy`): вход
/// уже подан — тик через 1.
struct PlacedDiode;

#[mod_api::horizon_part]
impl ItemPart for PlacedDiode {
    fn on_block_placed_by(&self, host: &mut dyn ServerHost, e: &mut mod_api::OnBlockPlacedByEvent<'_>) {
        let Some(s) = host.block_state_string(e.state) else { return };
        let Some(kind) = kind_of(kinetics::block_of(&s)) else { return };
        let Some(level) = e.placer.and_then(|p| p.entity().level(&*host)) else { return };
        let Some(dim) = level.dimension().id(&*host) else { return };
        let pos = IVec3::from_array(e.pos);
        let signal = |p: IVec3, d: Direction| level.signal(&*host, p.to_array(), d).unwrap_or(0);
        let state = |p: IVec3| state_at(&*host, level, p);
        let r = Reader { signal: &signal, state: &state };
        let on = r.input(pos, facing(&s)) > 0;
        let _ = kind;
        if on {
            let now = level.game_time(&*host).unwrap_or(0);
            pending(|p| p.placed.push((dim.as_str().to_owned(), pos, now + 1)));
        }
    }
}

pub(crate) fn register(r: &mut dyn Registrar) {
    let mut keys = HashMap::new();
    for b in DIODES {
        keys.insert(b, r.block_key(b));
    }
    let _ = KEYS.set(keys);
    let _ = DUST.set(r.particle_key("minecraft:dust"));
    for b in [PULSE_REPEATER, PULSE_EXTENDER, PULSE_TIMER] {
        let ty = r.block_entity_type(b).blocks(&[b]).build();
        if let Err(e) = r.block_entity_part(&ty, Diodes) {
            eprintln!("physblock: {b} не подключён: {e:?}");
        }
    }
    for b in [POWERED_LATCH, TOGGLE_LATCH] {
        let k = r.block_key(b);
        r.block_part(k, Diodes);
    }
    for b in DIODES {
        let item = r.item_key(b);
        r.item_part(item, PlacedDiode);
    }
    let ty = r.block_entity_type(ANALOG_LEVER).blocks(&[ANALOG_LEVER]).build();
    if let Err(e) = r.block_entity_part(&ty, AnalogLever) {
        eprintln!("physblock: аналоговый рычаг не подключён: {e:?}");
    }
}

// ───────────────────────── клиент ─────────────────────────

#[derive(Default)]
struct Client {
    ticks: u64,
    /// Рычаги: значение прошлого тика, этого, цель (`LerpedFloat.chase(state, 0.2, EXP)`),
    /// тик, когда его рисовали.
    levers: HashMap<IVec3, (f32, f32, f32, u64)>,
    /// Латунные диоды в мире: интервал, тик, когда его рисовали.
    brass: HashMap<IVec3, (i32, u64)>,
}

static CLIENT: LazyLock<Mutex<Client>> = LazyLock::new(|| Mutex::new(Client::default()));

fn client<R>(f: impl FnOnce(&mut Client) -> R) -> R {
    f(&mut CLIENT.lock().unwrap_or_else(|e| e.into_inner()))
}

pub(crate) fn client_clear() {
    client(|c| *c = Client::default());
}

/// Тик клиента: рычаги догоняют силу (`clientState.tickChaser`).
pub(crate) fn client_tick() {
    client(|c| {
        c.ticks += 1;
        let now = c.ticks;
        c.levers.retain(|_, l| now <= l.3 + 40);
        for l in c.levers.values_mut() {
            l.0 = l.1;
            l.1 += (l.2 - l.1) * 0.2;
        }
        c.brass.retain(|_, b| now <= b.1 + 40);
    });
}

/// Сила рычага в `pos` для инженерных очков (`tooltip.analogStrength`).
pub(crate) fn client_lever_state(pos: IVec3) -> Option<i32> {
    client(|c| c.levers.get(&pos).map(|l| l.2 as i32))
}

/// Интервал латунного диода в `pos` (его рисуют — значит, видно).
pub(crate) fn client_interval(pos: IVec3) -> Option<i32> {
    client(|c| c.brass.get(&pos).map(|b| b.0))
}

/// Клиент: ПКМ по включённому рычагу — частица, как `AnalogLeverBlock.useWithoutItem` на
/// клиенте (шаблон-рычаг рисует её сам, только когда включает).
pub(crate) fn client_use(host: &mut dyn ClientHost, pos: [i32; 3], state: &str) {
    if !is_lever(state) || !flag(state, "powered") {
        return;
    }
    let Some(&dust) = DUST.get() else { return };
    let d = -facing(state);
    let d1 = -lever_connected(state);
    let at = IVec3::from_array(pos).as_dvec3() + 0.5 + d.as_dvec3() * 0.1 + d1.as_dvec3() * 0.2;
    let _ = host.add_particle(&ParticleOptions::dust(dust, [1.0, 0.0, 0.0], 1.0), at.to_array(), [0.0; 3]);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reader<'a>(signal: &'a dyn Fn(IVec3, Direction) -> i32, state: &'a dyn Fn(IVec3) -> Option<String>) -> Reader<'a> {
        Reader { signal, state }
    }

    #[test]
    fn interval_settings_round_trip_like_create() {
        assert_eq!(value_settings(2), (0, 2));
        assert_eq!(value_settings(60), (0, 60));
        assert_eq!(value_settings(61), (1, 3));
        assert_eq!(value_settings(1200), (1, 60));
        assert_eq!(value_settings(1201), (2, 1));
        assert_eq!(format_interval(20), "20t");
        assert_eq!(format_interval(60), "3s");
        assert_eq!(format_interval(1200), "1m");
        assert_eq!(format_settings(0, 0), "2t");
        assert_eq!(format_settings(1, 5), "0:05");
        assert_eq!(format_settings(2, 3), "3:00");
    }

    #[test]
    fn idle_extender_board_edit_is_durable_without_a_pulse() {
        let mut nbt = Compound::new();
        nbt.insert(KEY_STATE.into(), Tag::Int(0));
        nbt.insert(KEY_VALUE.into(), Tag::Int(2));
        // An unrelated stored field and a contradictory client presentation are
        // left alone and never used to reconstruct the server interval.
        nbt.insert("Other".into(), Tag::Int(91));
        let mut shown = Compound::new();
        shown.insert("M".into(), Tag::Int(2));
        nbt.insert(KEY_SHOW.into(), Tag::Compound(shown));
        let mut b = Brass::from_saved(&nbt, Kind::Extender);
        assert_eq!((b.state, b.max), (0, 2));
        assert!(!b.persist(&mut nbt));

        // UI is handled before the idle ticker sees the block. Neither redstone
        // input nor countdown changes b after this value-board edit.
        b.configure(40);
        assert_eq!(b.state, 0);
        assert!(b.persist(&mut nbt));
        assert_eq!(nbt_int(&nbt, KEY_VALUE), Some(40));
        assert_eq!(nbt_int(&nbt, "Other"), Some(91));
        let fresh = Brass::from_saved(&nbt, Kind::Extender);
        assert_eq!((fresh.state, fresh.max), (0, 40));
        assert_eq!(fresh.shown, None);
        assert!(!fresh.persist(&mut nbt), "an unchanged idle diode need not dirty its chunk");
    }

    #[test]
    fn shortened_active_interval_saves_the_clamped_countdown() {
        let mut nbt = Compound::new();
        nbt.insert(KEY_STATE.into(), Tag::Int(34));
        nbt.insert(KEY_VALUE.into(), Tag::Int(40));
        let mut b = Brass::from_saved(&nbt, Kind::Extender);
        b.configure(10);
        assert!(b.persist(&mut nbt));
        let reopened = Brass::from_saved(&nbt, Kind::Extender);
        assert_eq!((reopened.state, reopened.max), (10, 10));
    }

    #[test]
    fn diode_reads_back_and_outputs_front() {
        // Смотрит на север: вход с севера, выход на юг.
        let s = "create:pulse_repeater[facing=north,inverted=false,powered=false,powering=true]";
        assert_eq!(diode_signal(Kind::Repeater, s, IVec3::Z), 15);
        assert_eq!(diode_signal(Kind::Repeater, s, IVec3::NEG_Z), 0);
        let inv = with_flag(s, "inverted", true);
        assert_eq!(diode_signal(Kind::Repeater, &inv, IVec3::Z), 0);
        let sig = |p: IVec3, d: Direction| if p == IVec3::NEG_Z && d == Direction::North { 7 } else { 0 };
        let st = |_: IVec3| None;
        assert_eq!(reader(&sig, &st).input(IVec3::ZERO, IVec3::NEG_Z), 7);
        assert!(needs_tick(Kind::Repeater, s, IVec3::ZERO, &reader(&sig, &st)));
    }

    #[test]
    fn toggle_latch_flips_on_rising_edge() {
        let s = "create:powered_toggle_latch[facing=north,powered=false,powering=false]";
        let sig = |p: IVec3, _: Direction| if p == IVec3::NEG_Z { 15 } else { 0 };
        let st = |_: IVec3| None;
        let (new, again) = tick_state(Kind::Toggle, s, IVec3::ZERO, &reader(&sig, &st));
        assert!(flag(&new, "powered") && flag(&new, "powering") && !again);
        let (off, _) = tick_state(Kind::Toggle, &new, IVec3::ZERO, &reader(&|_, _| 0, &st));
        assert!(!flag(&off, "powered") && flag(&off, "powering"));
    }

    #[test]
    fn powered_latch_sets_and_resets() {
        let s = "create:powered_latch[facing=north,powered=false,powered_side=false,powering=false]";
        let st = |_: IVec3| None;
        let back = |p: IVec3, _: Direction| if p == IVec3::NEG_Z { 15 } else { 0 };
        let (set, _) = tick_state(Kind::Powered, s, IVec3::ZERO, &reader(&back, &st));
        assert!(flag(&set, "powering"));
        let (held, _) = tick_state(Kind::Powered, &set, IVec3::ZERO, &reader(&|_, _| 0, &st));
        assert!(flag(&held, "powering"));
        let side = |p: IVec3, _: Direction| if p == IVec3::X { 15 } else { 0 };
        let (reset, _) = tick_state(Kind::Powered, &held, IVec3::ZERO, &reader(&side, &st));
        assert!(!flag(&reset, "powering") && flag(&reset, "powered_side"));
    }

    #[test]
    fn colors_mix_like_create() {
        assert_eq!(mix_colors(0x2C0300, 0xCD0000, 0.0), 0x2C0300);
        assert_eq!(mix_colors(0x2C0300, 0xCD0000, 1.0), 0xCD0000);
    }
}
