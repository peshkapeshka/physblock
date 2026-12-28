//! Create (MIT) — RollerValueBox, ContraptionControlsBlockEntity.ControlsSlot.
//! Create (MIT) — EdgeInteractionRenderer.
//! Create (MIT) — RollerBlockEntity.RollerValueBox, ScrollOptionBehaviour, ValueSettingsScreen.
//! Create (MIT) — GoggleOverlayRenderer, RemovedGuiUtils.drawHoveringText.
//! Create (MIT) — ConfigureSequencedGearshiftPacket.
//! Create (MIT) — HosePulleyBlock, HosePulleyBlockEntity, HosePulleyFluidHandler, HosePulleyRenderer.
//! Create (MIT) — WhistleBlockEntity.addToGoggleTooltip.
//! Create (MIT) — SteamEngineBlock.PlacementHelper, SteamEngineValueBox, GeneratingKineticBlockEntity.addToGoggleTooltip.
//! Create (MIT) — BoilerData.addToGoggleTooltip.
//! Create (MIT) — TableClothFilteringBehaviour, TableClothFilterSlot, FilteredDetectorFilterSlot, ValueSettingsBoard.
//! Клиент: взаимодействие с блоками Create, Simulated и Aeronautics, как в этих модах.
//!
//!  * Подсказка установки: держишь вал, шестерню, мотор или пропеллер и смотришь на
//!    кинетический блок — там, где новый блок с ним сцепится, висит его призрак; ПКМ ставит
//!    блок туда, сразу в нужном положении (Shift — обычная установка).
//!  * Творческий мотор: наводишься на окошко значения на боку мотора — подсказка со
//!    скоростью; удерживаешь ПКМ — открывается доска настройки (ряды ⟳ и ⟲, отметки через
//!    32 об/мин), курсор выбирает значение, колесо подстраивает на 1, отпускаешь ПКМ —
//!    скорость поставлена. Escape — без изменений.
//!  * Медовый клей: в руке — склеенные области видны полупрозрачными коробками; ПКМ по
//!    блоку — первый угол, дальше рамка тянется за прицелом, ПКМ — склеить; ЛКМ по
//!    склеенной области — убрать её; Shift+ПКМ — сбросить выделение.
//!  * Физический сборщик: удерживать ПКМ, пока ручка не дотянется, — постройка
//!    собирается в тело.
//!
//! Сервер получает итог пакетом `physblock:create_ui` (`UiMsg`) и проверяет его сам
//! (src/create.rs).

use crate::cfg;
use crate::kinetics::{self, Cell, Kind, Node};
use crate::valueboard::{Content, Hover, Layout, Shown, Spec};
use mod_api::{
    ClientHost, CrosshairTarget, DrawContext, Flow, Hand, InteractionAttempt, InteractionKey, InteractionKeyMappingTriggeredEvent,
    LightCoords, ModelInstance, Overlay, PayloadCodec, ToServer, WorldDepth, WorldDrawContext, WorldLine, WorldQuad,
};
use rapier3d_f64::glamx::{DVec3, IVec3};
use std::sync::{Mutex, OnceLock};

pub const MOD_ID: &str = "physblock";

// ───────────────────────── пакеты ─────────────────────────

/// Действие игрока с блоками Create (клиент → сервер).
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct UiMsg {
    pub kind: u8,
    /// Тело (клетки — в его сетке); 0 — мир.
    pub body: i64,
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub a: i32,
    pub b: i32,
    pub c: i32,
    pub value: i32,
    pub state: String,
}

/// Поставить блок `state` в (x, y, z) по подсказке установки.
pub const UI_PLACE: u8 = 1;
/// Скорость мотора в (x, y, z) — `value` об/мин.
pub const UI_RPM: u8 = 2;
/// Медовый клей: область между клетками (x, y, z) и (a, b, c).
pub const UI_GLUE_ADD: u8 = 3;
/// ЛКМ для удаления; углы подтверждают ожидание, сервер сам выбирает маркер лучом.
pub const UI_GLUE_DEL: u8 = 4;
/// Ручка сборщика в (x, y, z) дотянута.
pub const UI_LEVER: u8 = 5;
/// Режим механизма в (x, y, z) — `value`-й из его режимов.
pub const UI_MODE: u8 = 6;
/// Жёсткость подвески крепления колеса в (x, y, z) — `value` (5..180).
pub const UI_STRENGTH: u8 = 8;
/// Съехать по верёвке: (x, y, z) — клетка её первого конца (на участке, если на теле),
/// `value` — доля пути × 10000.
pub const UI_ZIPLINE: u8 = 7;
/// Интервал латунного диода в (x, y, z): `value` = ряд × 100 + значение ряда.
pub const UI_DIODE: u8 = 9;
/// Размер партии метателя, 0 означает любую стопку.
pub const UI_BATCH: u8 = 21;
/// Короткий клик по окошку значения в (x, y, z) (`onShortInteract`).
pub const UI_SHORT: u8 = 10;
/// Количество фильтра в (x, y, z): `value` = ряд («до» 0, «ровно» 1) × 100 + число.
pub const UI_FILTER: u8 = 11;
pub const UI_THRESHOLD: u8 = 12;
/// Фабричный контроллер: действие `a` (`factory_ui::OP_*`), ячейка `b`.
pub const UI_GAUGE: u8 = 13;
/// Контроллер частот: действие `a` (`controller::OP_*`).
pub const UI_CONTROLLER: u8 = 14;
/// Окно передатчика информации (`DisplayLinkConfigurationPacket`).
pub const UI_DISPLAY_LINK: u8 = 15;
pub const UI_SEQUENCE: u8 = 16;
pub const UI_GLUE_CANCEL: u8 = 17;
pub const UI_SHAPER: u8 = 18;
pub const UI_CLIPBOARD: u8 = 19;
pub const UI_STRESS_OBSERVED: u8 = 20;
pub const UI_TRACK_EXTEND: u8 = 71;
pub const UI_ARM_DESELECT: u8 = 76;
/// Метатель: снять выбранную цель.
pub const UI_EJECTOR_DESELECT: u8 = 80;
pub const UI_ELEVATOR: u8 = 78;
pub const UI_SUGGEST: u8 = 79;
/// Медовый клей: область (x, y, z)..(a, b, c) в настоящих клетках стала `state`; пусто — убрать.
pub const UI_HONEY: u8 = 81;
/// Число блока аддона в (x, y, z) (`api::values::Amount`).
pub const UI_AMOUNT: u8 = 82;
/// Wand of Symmetry: mirror `a`, orientation `b`, hand `value`.
pub const UI_SYMMETRY: u8 = 83;
/// A window of a Simulated block: heights in `state`, ranges in `a` and `b`.
pub const UI_SIM: u8 = 84;
/// Пружина: клетки (x, y, z) и (a, b, c), стороны в `value`; `state` «+» или «-» — длина.
pub const UI_SPRING: u8 = 85;
/// Соединяющая слизь: как у пружины, в `a/b/c` — второй блок, в `value` — грани и рука.
pub const UI_MERGE: u8 = 86;
/// Штурвал в (x, y, z): `a` — держат (0), отпустили (1), поднесли доски (2); `value` — биты угла.
pub const UI_STEER: u8 = 87;
pub const UI_TRAIN_STATION: u8 = 72;
pub const UI_TRAIN_SCHEDULE: u8 = 73;
pub const UI_TRAIN_INPUT: u8 = 74;
pub const UI_TRAIN_THROTTLE: u8 = 75;
const _: () = {
    let ids = [UI_PLACE, UI_RPM, UI_GLUE_ADD, UI_GLUE_DEL, UI_LEVER,
        UI_MODE, UI_STRENGTH, UI_ZIPLINE, UI_BATCH, UI_DIODE, UI_SHORT, UI_FILTER,
        UI_THRESHOLD, UI_GAUGE, UI_CONTROLLER, UI_DISPLAY_LINK, UI_SEQUENCE,
        UI_GLUE_CANCEL, UI_SHAPER, UI_CLIPBOARD, UI_STRESS_OBSERVED, UI_TRACK_EXTEND, UI_TRAIN_STATION,
        UI_TRAIN_SCHEDULE, UI_TRAIN_INPUT, UI_TRAIN_THROTTLE, UI_ARM_DESELECT, UI_EJECTOR_DESELECT, UI_ELEVATOR, UI_SUGGEST, UI_HONEY, UI_AMOUNT, UI_SYMMETRY, UI_SIM, UI_SPRING, UI_MERGE, UI_STEER];
    let mut i = 0;
    while i < ids.len() {
        let mut j = i + 1;
        while j < ids.len() {
            assert!(ids[i] != ids[j], "UiMsg channel IDs must be unique");
            j += 1;
        }
        i += 1;
    }
};

impl UiMsg {
    pub fn at(kind: u8, p: IVec3) -> Self {
        UiMsg { kind, body: 0, x: p.x, y: p.y, z: p.z, a: 0, b: 0, c: 0, value: 0, state: String::new() }
    }
    pub fn pos(&self) -> IVec3 {
        IVec3::new(self.x, self.y, self.z)
    }
    pub fn other(&self) -> IVec3 {
        IVec3::new(self.a, self.b, self.c)
    }
}

/// Склеенная область (клетки включительно).
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct NetGlue {
    pub x0: i32,
    pub y0: i32,
    pub z0: i32,
    pub x1: i32,
    pub y1: i32,
    pub z1: i32,
    /// Медовый клей Simulated, а не суперклей.
    pub honey: bool,
}

/// Все склеенные области измерения (сервер → клиент).
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct GlueMsg {
    pub dim: String,
    pub boxes: Vec<NetGlue>,
}

pub static TO_SERVER_UI: OnceLock<ToServer<UiMsg>> = OnceLock::new();

/// Наибольшая сторона склеенной области (как проверяет сервер).

// ───────────────────────── состояние ─────────────────────────

#[derive(Clone, Debug)]
struct Aim {
    /// Тело (0 — мир); у тела клетка, точка и грань — в его сетке.
    body: u64,
    pos: IVec3,
    state: String,
    point: [f64; 3],
    face: [i32; 3],
}

impl ValueBox {
    /// Окошко настоящего блока — в сетке тела прицела `a`.
    fn of(mut self, a: &Aim) -> ValueBox {
        if self.body != a.body {
            let shift = self.pos - a.pos;
            self.body = a.body;
            self.pos = a.pos;
            self.center = (DVec3::from_array(self.center) - shift.as_dvec3()).to_array();
        }
        self
    }

    /// Настоящая клетка блока (на участке — у тела).
    fn real_pos(&self) -> IVec3 {
        if self.body == 0 { self.pos } else { kinetics::client_plot(self.body).map_or(self.pos, |b| b + self.pos) }
    }
}

impl Aim {
    /// Тот же прицел по настоящему блоку на участке; None — блок мира или участка ещё нет.
    fn real(&self) -> Option<Aim> {
        let base = kinetics::client_plot(self.body).filter(|_| self.body != 0)?;
        let point = (DVec3::from_array(self.point) + base.as_dvec3()).to_array();
        Some(Aim { body: 0, pos: self.pos + base, state: self.state.clone(), point, face: self.face })
    }

    /// Клетка настоящего блока; None — у тела ещё нет участка.
    fn real_pos(&self) -> Option<IVec3> {
        if self.body == 0 { Some(self.pos) } else { kinetics::client_plot(self.body).map(|b| b + self.pos) }
    }
}

#[derive(Clone, Copy, Debug)]
struct ValueBox {
    /// Число блока аддона (`api::values::Amount`); само значение — в `rpm`.
    amount: Option<&'static crate::api::values::Number>,
    body: u64,
    pos: IVec3,
    /// Нормаль грани с окошком.
    face: IVec3,
    /// Середина окошка (в сетке мира или тела).
    center: [f64; 3],
    rpm: i32,
    /// Окошко режима механизма: режимы и текущий (иначе — скорость мотора).
    mode: Option<(&'static crate::bearing::ModeSet, usize)>,
    /// Окошко жёсткости подвески крепления колеса (значение — в `rpm`).
    strength: bool,
    batch: bool,
    /// Окошко интервала латунного диода (`BrassDiodeScrollSlot`; интервал в тиках — в `rpm`).
    diode: bool,
    /// Окошко угла ручки вентиля (`ValveHandleScrollValueBehaviour`; угол — в `rpm`).
    handle: bool,
    /// Окошко фильтра (`FilteringBehaviour`): наибольшее количество, видно ли количество
    /// (`acceptsValueSettings`), есть ли фильтр; в `rpm` — ряд («до» 0, «ровно» 1) × 100 + число.
    filter: Option<(i32, bool, bool)>,
    /// Наклонное окошко (люк): две полуоси в мире; иначе — квадрат на грани `face`.
    axes: Option<[[f64; 3]; 2]>,
    /// Панель фабричного контроллера (ячейка).
    gauge: Option<usize>,
    /// Ключ подписи в языке Create (ставит `title_key`).
    title: &'static str,
}

#[derive(Clone, Copy, Debug)]
struct Board {
    amount: Option<&'static crate::api::values::Number>,
    /// Грань окошка.
    face: IVec3,
    body: u64,
    pos: IVec3,
    /// Скорость, с которой открыли.
    start: i32,
    /// Выбранная сейчас.
    value: i32,
    /// Раскладка на экране; None — ещё не показана.
    layout: Option<Layout>,
    /// Поправка к курсору: Create двигает сам курсор (`setCursor`), здесь это нельзя.
    shift: [f32; 2],
    /// Выбранные ряд и столбец.
    cell: (i32, i32),
    opened: Option<std::time::Instant>,
    sound: Option<std::time::Instant>,
    /// Ключ названия в языке Create.
    title: &'static str,
    apply: bool,
    /// Доска выбора режима (значение — номер режима).
    opts: Option<&'static crate::bearing::ModeSet>,
    /// Доска жёсткости подвески (`SuspensionStrengthValueBehaviour`).
    strength: bool,
    batch: bool,
    /// Доска интервала диода (`BrassDiodeScrollValueBehaviour`): значение — ряд × 100 + число.
    diode: bool,
    /// Доска угла ручки вентиля: те же ряды ⟳/⟲, что у мотора, до 180 с отметками через 45.
    handle: bool,
    /// Доска количества фильтра (`FilteringBehaviour.createBoard`): наибольшее; значение —
    /// ряд × 100 + число.
    filter: Option<i32>,
    /// Доска панели фабричного контроллера (ячейка).
    gauge: Option<usize>,
}

#[derive(Default)]
struct Ui {
    dim: String,
    /// Окошко значения на блоке под прицелом.
    shown: Option<Shown>,
    /// Количество в окошке фильтра под прицелом: блок, грань, подпись.
    count: Option<(IVec3, IVec3, String)>,
    /// Подсказка к окошку внизу экрана.
    hover: Hover,
    glue: Vec<crate::create::GlueBox>,
    glue_target: Option<crate::create::GlueBox>,
    /// В главной руке буфер обмена; его подсказка вместо подсказки окошка.
    holding_clipboard: bool,
    copy_tip: bool,
    holding_super_glue: bool,
    empty_hands: bool,
    /// На голове инженерные очки.
    goggles: bool,
    stress_seen: Option<(IVec3, Option<[u32; 3]>, std::time::Instant)>,
    sneaking: bool,
    aim: Option<Aim>,
    /// Обычный блок тела под прицелом (`aim` тогда пуст).
    plain: Option<Aim>,
    crafter_edge: Option<crate::crafter::Edge>,
    /// Ключ в руке нацелен на верёвку (клетка её первого конца, доля пути).
    /// Призрак установки: тело (0 — мир), клетка, блок.
    ghost: Option<(u64, IVec3, Node)>,
    /// Призрак паруса (`SailBlock.PlacementHelper`): тело, клетка, куда смотрит, рама ли.
    sail: Option<(u64, IVec3, IVec3, bool)>,
    /// Призрак штока/рельса (`PoleHelper`): тело, клетка, состояние блока.
    pole: Option<(u64, IVec3, String)>,
    /// A sail or nameplate the block itself will put here: model and its turns.
    hint: Option<(u64, IVec3, String, i32, i32)>,
    value_box: Option<ValueBox>,
    board: Option<Board>,
    /// ПКМ держат на окошке значения: окошко и тики удержания (`ValueSettingsClient`).
    hold: Option<(ValueBox, u32)>,
    outbox: Vec<UiMsg>,
    ticks: u64,
    last_place: u64,
}

static UI: Mutex<Option<Ui>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut Ui) -> R) -> R {
    let mut g = UI.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Ui::default))
}

pub fn clear() {
    with(|u| *u = Ui::default());
}

pub fn on_glue(msg: GlueMsg) {
    with(|u| {
        u.dim = msg.dim;
        u.glue = msg
            .boxes
            .iter()
            .map(|b| crate::create::GlueBox { honey: b.honey, ..crate::create::GlueBox::new(IVec3::new(b.x0, b.y0, b.z0), IVec3::new(b.x1, b.y1, b.z1)) })
            .collect();
    });
}

/// Сетка мира или тела `body`: начало и оси в мировых координатах.
pub(crate) fn frame(body: u64) -> Option<(DVec3, [DVec3; 3])> {
    if body == 0 {
        return Some((DVec3::ZERO, [DVec3::X, DVec3::Y, DVec3::Z]));
    }
    let pose = crate::client::body_pose(body)?;
    Some((pose.origin, [pose.rotation * DVec3::X, pose.rotation * DVec3::Y, pose.rotation * DVec3::Z]))
}

fn to_world(f: &(DVec3, [DVec3; 3]), p: DVec3) -> DVec3 {
    f.0 + f.1[0] * p.x + f.1[1] * p.y + f.1[2] * p.z
}

/// Короткий клик по окошку панели контроллера: подключение или окно — на клиенте, прочее —
/// серверу.
fn gauge_short(host: &dyn ClientHost, v: &ValueBox) {
    let Some(slot) = v.gauge else { return };
    if crate::factory_ui::short_click(host, v.real_pos(), slot) {
        return;
    }
    let mut m = msg(UI_GAUGE, 0, v.real_pos());
    m.a = crate::factory_ui::OP_SHORT;
    m.b = slot as i32;
    with(|u| u.outbox.push(m));
}

/// Короткий клик по окошку: грань — в (a, b, c) (сторона фильтра туннеля).
fn short_msg(v: &ValueBox) -> UiMsg {
    let mut m = msg(UI_SHORT, v.body, v.pos);
    (m.a, m.b, m.c) = (v.face.x, v.face.y, v.face.z);
    m
}

fn msg(kind: u8, body: u64, p: IVec3) -> UiMsg {
    let mut m = UiMsg::at(kind, p);
    m.body = body as i64;
    m
}

// ───────────────────────── мир на клиенте ─────────────────────────

/// Что стоит в клетке для подсказки установки.
fn classify(state: &str) -> Cell {
    if let Some(n) = kinetics::parse(state) {
        return Cell::Node(n);
    }
    if replaceable(kinetics::block_of(state)) { Cell::Free } else { Cell::Blocked }
}

/// Блоки, на место которых можно ставить (как ванильная «заменяемость» для них).
pub fn replaceable(block: &str) -> bool {
    matches!(
        block,
        "minecraft:air"
            | "create:crushing_wheel_controller"
            | "minecraft:cave_air"
            | "minecraft:void_air"
            | "minecraft:water"
            | "minecraft:lava"
            | "minecraft:short_grass"
            | "minecraft:tall_grass"
            | "minecraft:fern"
            | "minecraft:large_fern"
            | "minecraft:dead_bush"
            | "minecraft:seagrass"
            | "minecraft:tall_seagrass"
            | "minecraft:vine"
            | "minecraft:glow_lichen"
            | "minecraft:fire"
            | "minecraft:soul_fire"
            | "minecraft:structure_void"
            | "minecraft:light"
    )
}

fn held_block(host: &dyn ClientHost, stack: &mod_api::ItemStack) -> Option<String> {
    let b = host.item_block(stack.item())?;
    let s = host.block_state_string(host.block_state_default(b)?)?;
    Some(kinetics::block_of(&s).to_owned())
}

// ───────────────────────── тик ─────────────────────────

/// Тик клиента: что под прицелом, призрак установки, окошко мотора, ручка сборщика;
/// отправка накопленных действий. `body_hit` — прицел на физическом теле: тогда всё то же
/// в сетке тела, по состояниям его блоков Create, что прислал сервер.
pub fn tick(host: &mut dyn ClientHost, body_hit: Option<crate::client::AimHit>) {
    // Доска мотора закрылась с выбором — отправить скорость.
    let ctrl = host.modifiers().bits & 2 != 0;
    let (apply, out) = with(|u| {
        u.ticks += 1;
        let apply = match u.board {
            Some(b) if b.apply => {
                u.board = None;
                if let Some(slot) = b.gauge {
                    let mut m = msg(UI_GAUGE, b.body, b.pos);
                    m.a = crate::factory_ui::OP_AMOUNT;
                    m.b = slot as i32;
                    m.value = b.value;
                    u.outbox.push(m);
                    return (true, std::mem::take(&mut u.outbox));
                }
                let mut m = msg(if b.amount.is_some() { UI_AMOUNT } else if b.filter.is_some() { UI_FILTER } else if b.diode { UI_DIODE } else if b.batch { UI_BATCH } else if b.strength { UI_STRENGTH } else if b.opts.is_some() { UI_MODE } else { UI_RPM }, b.body, b.pos);
                m.value = b.value;
                // Ctrl при отпускании — вся группа шасси (`BulkScrollValueBehaviour`).
                m.a = (ctrl && m.kind == UI_MODE) as i32;
                if m.kind == UI_AMOUNT {
                    // У граней бывают свои числа.
                    [m.a, m.b, m.c] = b.face.to_array();
                }
                u.outbox.push(m);
                true
            }
            _ => false,
        };
        (apply, std::mem::take(&mut u.outbox))
    });
    if apply {
        host.mod_screen_close(MOD_ID);
    }
    if let Some(tok) = TO_SERVER_UI.get() {
        for m in &out {
            let _ = tok.send(host, m);
        }
    }

    let Some(player) = host.local_player() else { return };
    let entity = player.entity();
    let sneaking = entity.is_shift_key_down(&*host).unwrap_or(false);
    let living = mod_api::LivingRef::new(entity);
    let hands: Vec<mod_api::ItemStack> = [Hand::Main, Hand::Off].iter().filter_map(|&h| living.hand_item(&*host, h)).collect();
    // Суперклей действует только из основной руки.
    let holding_super_glue = living.hand_item(&*host, Hand::Main).is_some_and(|s| s.item().id(&*host) == crate::super_glue::ID);
    let goggles = living.equipment(&*host, mod_api::EquipmentSlot::Head).is_some_and(|s| crate::api::goggles::is_goggles(&s.item().id(&*host)));
    let held_kind = hands.first().and_then(|s| held_block(&*host, s)).and_then(|b| kinetics::kind_of(&b));
    let use_down = host.mapping("key.use").ok().flatten().is_some_and(|m| m.down);
    let screen_open = host.mod_screen().is_some();

    let mut plain = None;
    let aim = if let Some(h) = body_hit {
        let state = kinetics::client_block(h.body, h.cell);
        let pose = crate::client::body_pose(h.body);
        // Пружину и слизь ставят и на обычный блок тела — о нём таблицы Create не знают.
        plain = crate::client::cell_state(h.body, h.cell)
            .filter(|_| state.is_none() && pose.is_some())
            .map(|s| Aim { body: h.body, pos: h.cell, state: s.to_string(), point: h.local.to_array(), face: h.normal.to_array() });
        match (state, pose) {
            (Some(state), Some(_)) => Some(Aim { body: h.body, pos: h.cell, state, point: h.local.to_array(), face: h.normal.to_array() }),
            _ => None,
        }
    } else {
        match host.crosshair_target() {
            Some(CrosshairTarget::Block { pos, state, hit }) => host.block_state_string(state).map(|s| Aim {
                body: 0,
                pos: IVec3::new(pos.x, pos.y, pos.z),
                state: s,
                point: hit.point,
                face: hit.face,
            }),
            _ => None,
        }
    };

    let crafter_edge = (|| {
        let a = aim.as_ref()?;
        if sneaking || a.body != 0 || kinetics::block_of(&a.state) != crate::crafter::ID
            || living.hand_item(host, Hand::Main)?.item().id(host) != "create:wrench" { return None; }
        crate::crafter::edge(host, entity.level(host)?, a.pos, &a.state, IVec3::from_array(a.face), DVec3::from_array(a.point), true)
    })();
    // Призрак установки.
    let ghost = (|| {
        let a = aim.as_ref()?;
        if sneaking {
            return None;
        }
        let held = held_kind?;
        if a.body == 0 && kinetics::block_of(&a.state) == crate::engine::ID && held == Kind::Shaft {
            let q = a.pos + crate::engine::facing(&a.state) * 2;
            let current = crate::transport::state_at(&*host, entity.level(&*host)?, q);
            let [yaw, pitch] = entity.rotation(&*host)?;
            let axis = crate::engine::shaft_axis(&a.state, yaw, pitch);
            return replaceable(kinetics::block_of(&current)).then_some((0, q, Node { kind: held, axis, dir: 0, rpm: 0, reversed: false }));
        }
        let target = kinetics::parse(&a.state)?;
        let body = a.body;
        let found = if body != 0 {
            // На теле: блоки Create знаем по присланным состояниям, прочие — по форме тела.
            kinetics::place_helper(held, a.pos, &target, a.point, a.face, |q| match kinetics::client_block(body, q) {
                Some(s) => classify(&s),
                None if crate::client::body_has_cell(body, q) => Cell::Blocked,
                None => Cell::Free,
            })
        } else {
            let level = entity.level(&*host)?;
            let h = &*host;
            kinetics::place_helper(held, a.pos, &target, a.point, a.face, |q| {
                level
                    .block_state(h, q.to_array())
                    .and_then(|s| h.block_state_string(s))
                    .map_or(Cell::Blocked, |s| classify(&s))
            })
        };
        found.map(|(q, n)| (body, q, n))
    })();

    // Подсказка парусов: держим парус или раму, смотрим на парус — следующий встанет рядом
    // в той же плоскости, со стороны, ближайшей к точке прицела.
    let sail = (|| {
        let a = aim.as_ref()?;
        if sneaking {
            return None;
        }
        let held = hands.first().and_then(|s| held_block(&*host, s))?;
        if held != "create:white_sail" && held != "create:sail_frame" {
            return None;
        }
        if !crate::bearing::is_sail(kinetics::block_of(&a.state)) {
            return None;
        }
        let (axis, sign) = kinetics::facing_axis(kinetics::prop(&a.state, "facing")?)?;
        let body = a.body;
        let free = |q: IVec3| -> bool {
            if body != 0 {
                return match kinetics::client_block(body, q) {
                    Some(s) => replaceable(kinetics::block_of(&s)),
                    None => !crate::client::body_has_cell(body, q),
                };
            }
            entity
                .level(&*host)
                .and_then(|l| l.block_state(&*host, q.to_array()))
                .and_then(|s| host.block_state_string(s))
                .is_some_and(|s| replaceable(kinetics::block_of(&s)))
        };
        let q = sail_offset(a.pos, DVec3::from_array(a.point), axis, free)?;
        Some((body, q, kinetics::unit(axis) * sign, held == "create:sail_frame"))
    })();

    // `SymmetricSailPlacementHelper` and the one of `NameplateBlock`.
    let hint = (|| {
        let a = aim.as_ref().filter(|_| !sneaking)?;
        let held = hands.first().and_then(|s| held_block(&*host, s))?;
        let target = kinetics::block_of(&a.state);
        let free = |q: IVec3| -> bool {
            if a.body != 0 {
                return kinetics::client_block(a.body, q).map_or_else(|| !crate::client::body_has_cell(a.body, q), |s| replaceable(kinetics::block_of(&s)));
            }
            let there = entity.level(&*host).and_then(|l| l.block_state(&*host, q.to_array())).and_then(|s| host.block_state_string(s));
            there.is_some_and(|s| replaceable(kinetics::block_of(&s)))
        };
        let at = DVec3::from_array(a.point);
        if held == crate::addons::crafts::rotor::STATOR {
            let there = |q: IVec3| {
                if a.body != 0 {
                    return kinetics::client_block(a.body, q);
                }
                entity.level(&*host).and_then(|l| l.block_state(&*host, q.to_array())).and_then(|s| host.block_state_string(s))
            };
            let (q, state) = crate::addons::crafts::rotor::next_stator(&there, a.pos, IVec3::from_array(a.face), &free)?;
            let (model, x, y) = crate::addons::crafts::rotor::ghost(&state)?;
            return Some((a.body, q, model, x, y));
        }
        if held == crate::symsail::WHITE && crate::symsail::is_ours(target) {
            let axis = crate::symsail::axis_of(&a.state)?;
            let (x, y) = [(90, 90), (0, 0), (90, 180)][axis];
            return Some((a.body, sail_offset(a.pos, at, axis, free)?, "simulated:block/symmetric_sail/block".to_owned(), x, y));
        }
        if held == target && crate::simulated::nameplate::is_plate(target) {
            let q = crate::simulated::nameplate::beside(a.pos, &crate::api::State::new(&a.state), at, free)?;
            let y = match kinetics::prop(&a.state, "facing")? {
                "east" => 90,
                "south" => 180,
                "west" => 270,
                _ => 0,
            };
            return Some((a.body, q, format!("simulated:block/{}_single", target.strip_prefix("simulated:")?), 0, y));
        }
        None
    })();

    // Подсказка штоков поршня и рельсов портального крана (`PoleHelper`): держим шток —
    // смотрим на шток (или на поршень сзади) — следующий встанет в конце линии.
    let pole = (|| {
        let a = aim.as_ref()?;
        if sneaking {
            return None;
        }
        let held = hands.first().and_then(|s| held_block(&*host, s))?;
        let target = kinetics::block_of(&a.state);
        let auger = crate::auger::is_auger(target);
        // У шнека вместо направления — ось.
        let line = |s: &str| if auger { ["x", "y", "z"].iter().position(|a| kinetics::prop(s, "axis") == Some(a)).map(|a| (a, 1)) } else { kinetics::prop(s, "facing").and_then(kinetics::facing_axis) };
        let (axis, sign) = line(&a.state)?;
        if held == crate::roller::ID && target == held && a.body == 0 {
            let level = entity.level(&*host)?;
            let q = crate::roller::extension(&*host, level, mod_api::LivingRef::new(entity), a.pos, kinetics::unit(axis) * sign, DVec3::from_array(a.point))?;
            return Some((0, q, a.state.clone()));
        }
        let piston = matches!(target, "create:mechanical_piston" | "create:sticky_mechanical_piston");
        let ok = match held.as_str() {
            "create:piston_extension_pole" => target == held || piston,
            "create:gantry_shaft" => target == held,
            h if crate::auger::is_auger(h) => auger,
            _ => false,
        };
        if !ok {
            return None;
        }
        let body = a.body;
        let state_at = |q: IVec3| -> Option<String> {
            if body != 0 {
                return kinetics::client_block(body, q);
            }
            entity.level(&*host).and_then(|l| l.block_state(&*host, q.to_array())).and_then(|s| host.block_state_string(s))
        };
        let free = |q: IVec3| -> bool {
            match state_at(q) {
                Some(s) => replaceable(kinetics::block_of(&s)),
                None => body != 0 && !crate::client::body_has_cell(body, q),
            }
        };
        let matches = |q: IVec3| {
            state_at(q).is_some_and(|s| {
                (kinetics::block_of(&s) == held || auger && crate::auger::is_auger(kinetics::block_of(&s))) && line(&s).is_some_and(|(a2, _)| a2 == axis)
            })
        };
        let to_hit = DVec3::from_array(a.point) - (a.pos.as_dvec3() + 0.5);
        let mut dirs = [kinetics::unit(axis), -kinetics::unit(axis)];
        dirs.sort_by(|x, y| x.as_dvec3().distance(to_hit).total_cmp(&y.as_dvec3().distance(to_hit)));
        let facing = crate::mech::facing_name(axis, sign);
        for d in dirs {
            // У поршня — только сзади (там штоки втянутого поршня).
            if piston && d != -kinetics::unit(axis) * sign {
                continue;
            }
            let mut n = 0;
            while n < cfg::PLACEMENT_ASSIST_RANGE.get() && matches(a.pos + d * (n + 1)) {
                n += 1;
            }
            if n >= cfg::PLACEMENT_ASSIST_RANGE.get() {
                continue;
            }
            let q = a.pos + d * (n + 1);
            if free(q) {
                return Some((body, q, if auger { format!("{held}[axis={}]", ["x", "y", "z"][axis]) } else { format!("{held}[facing={facing}]") }));
            }
        }
        None
    })();

    // Окошко значения творческого мотора и режима механизмов.
    let holding_wrench = hands.iter().any(|s| s.item().id(&*host) == "create:wrench");
    let block_box = |a: &Aim| -> Option<ValueBox> {
        if kinetics::block_of(&a.state) == crate::ejector::EJECTOR {
            if a.body != 0 || sneaking { return None; }
            let face = IVec3::from_array(a.face);
            let (center, rpm) = crate::ejector::batch_box(&a.state, a.pos, face, a.point)?;
            return Some(ValueBox { amount: None, title: "", gauge: None, axes: None, body: 0, pos: a.pos, face, center,
                rpm, mode: None, batch: true, strength: false, diode: false, handle: false, filter: None });
        }
        if crate::valuesettings::boxed(kinetics::block_of(&a.state)) {
            if a.body != 0 || sneaking { return None; }
            let (face, at) = crate::valuesettings::filter_slot(&a.state, IVec3::from_array(a.face))?;
            let center = a.pos.as_dvec3() + at;
            if !near(center.distance(DVec3::from_array(a.point)), 0.25) { return None; }
            let has = crate::valuesettings::client_has_filter(&*host, entity.level(&*host)?, a.pos);
            return Some(ValueBox { amount: None, title: "", gauge: None, axes: None, body: 0, pos: a.pos, face, center: center.to_array(), rpm: 0, mode: None, batch: false, strength: false, diode: false, handle: false, filter: Some((1, false, has)) });
        }
        if kinetics::block_of(&a.state) == crate::roller::ID {
            if a.body != 0 || sneaking { return None; }
            let (filter, mut center) = crate::roller::hit(&a.state, a.pos, a.point)?;
            if filter {
                // Линии Horizon должны быть снаружи закрытой верхней грани.
                center[1] = a.pos.y as f64 + 1.;
            }
            let settings = crate::roller::settings(&*host, entity.level(&*host)?, a.pos).unwrap_or_default();
            return Some(ValueBox {
                amount: None,
                title: "", gauge: None, axes: None, body: 0, pos: a.pos, face: IVec3::Y, center, rpm: 0,
                mode: (!filter).then_some((&crate::roller::MODES, settings.mode)),
                batch: false, strength: false, diode: false, handle: false, filter: filter.then_some((1, false, settings.filter.is_some())),
            });
        }
        // Фабричный контроллер: окошко каждой панели (`FactoryPanelSlotPositioning`); с Shift — нет.
        if kinetics::block_of(&a.state) == crate::factory::GAUGE {
            if a.body != 0 || sneaking {
                return None;
            }
            let (slot, center, axes) = crate::factory::value_box(&a.state, a.pos, a.point)?;
            let (rpm, has) = crate::factory_ui::value(&*host, a.pos, slot)?;
            let face = crate::factory::connected(&a.state);
            return Some(ValueBox { amount: None, title: "", gauge: Some(slot), axes: Some(axes), body: 0, pos: a.pos, face, center, rpm, mode: None, batch: false, strength: false, diode: false, handle: false, filter: Some((GAUGE_MAX, has, has)) });
        }
        // Латунный туннель: фильтры на открытых сторонах (`BrassTunnelFilterSlot`) и режим
        // сверху (`BrassTunnelModeSlot`, только при распределении); с Shift — нет.
        if kinetics::block_of(&a.state) == crate::tunnel::BRASS {
            if a.body != 0 || sneaking {
                return None;
            }
            let v = crate::tunnel::client_view(&*host, a.pos)?;
            if a.face == [0, 1, 0] {
                return if v.dist { crate::bearing::mode_of(&a.state).and_then(|m| mode_box_at(a, &[0, 2], m)) } else { None };
            }
            let (side, center) = crate::tunnel::filter_side(&a.state, a.pos, a.point, &v.sides)?;
            let has = v.filters.get([IVec3::Z, IVec3::NEG_X, IVec3::NEG_Z, IVec3::X].iter().position(|&d| d == side).unwrap_or(0)).is_some_and(|f| f.is_some());
            return Some(ValueBox { amount: None, title: "", gauge: None, axes: None, body: a.body, pos: a.pos, face: side, center, rpm: 0, mode: None, batch: false, strength: false, diode: false, handle: false, filter: Some((1, false, has)) });
        }
        if crate::shop::cloth(kinetics::block_of(&a.state)) {
            if a.body != 0 || sneaking { return None; }
            let (face, center, has, rpm) = crate::shop::price_box(&*host, a.pos, a.point)?;
            return Some(ValueBox { amount: None, title: "", gauge: None, axes: None, body: 0, pos: a.pos, face, center, rpm, mode: None, batch: false, strength: false, diode: false, handle: false, filter: Some((PRICE_MAX, has, has)) });
        }
        if matches!(kinetics::block_of(&a.state), crate::detector::OBS | crate::detector::SWITCH) {
            if a.body != 0 || sneaking { return None; }
            let (face, center) = crate::detector::filter_box(&a.state, a.pos, a.point)?;
            let has = crate::detector::has_filter(&*host, a.pos);
            return Some(ValueBox { amount: None, title: "", gauge: None, axes: None, body: a.body, pos: a.pos, face, center, rpm: 0, mode: None, batch: false, strength: false, diode: false, handle: false, filter: Some((1, false, has)) });
        }
        // Ручка вентиля: окошко угла перед ручкой (`ValveHandleValueBox`), пока она не крутится.
        if crate::valve::is_handle(kinetics::block_of(&a.state)) {
            if a.body != 0 || sneaking {
                return None;
            }
            let value = crate::valve::client_value(&*host, a.pos)?;
            let (center, face) = crate::valve::handle_box(&a.state, a.pos, a.point)?;
            if face.to_array() != a.face {
                return None;
            }
            return Some(ValueBox { amount: None, title: "", gauge: None, axes: None, body: 0, pos: a.pos, face, center, rpm: value, mode: None, batch: false, strength: false, diode: false, handle: true, filter: None });
        }
        // Умная труба: окошко фильтра жидкости (`SmartPipeFilterSlot`); с Shift — нет.
        if kinetics::block_of(&a.state) == crate::fluids::SMART {
            if a.body != 0 || sneaking {
                return None;
            }
            let (center, axes, face) = crate::pipes::smart_box(&a.state, a.pos, a.point)?;
            let has = crate::pipes::client_has_filter(&*host, a.pos);
            return Some(ValueBox { amount: None, title: "", gauge: None, axes: Some(axes), body: a.body, pos: a.pos, face, center, rpm: 0, mode: None, batch: false, strength: false, diode: false, handle: false, filter: Some((1, false, has)) });
        }
        // Складской люк: окошко фильтра на наклонной грани (`HatchFilterSlot`); с Shift — нет.
        if kinetics::block_of(&a.state) == crate::hatch::HATCH {
            if a.body != 0 || sneaking {
                return None;
            }
            let (center, axes) = crate::hatch::filter_box(&a.state, a.pos, a.point)?;
            let face = crate::transport::facing_vec(&a.state).map(|f| -f).unwrap_or(IVec3::Z);
            let has = crate::hatch::client_has_filter(&*host, a.pos);
            return Some(ValueBox { amount: None, title: "", gauge: None, axes: Some(axes), body: a.body, pos: a.pos, face, center, rpm: 0, mode: None, batch: false, strength: false, diode: false, handle: false, filter: Some((1, false, has)) });
        }
        // Контроллер штуковины: окошко «Целевой компонент» на наклонной панели (`ControlsSlot`).
        if kinetics::block_of(&a.state) == crate::controls::ID {
            if a.body != 0 || sneaking {
                return None;
            }
            let (center, axes, face) = crate::controls::filter_box(&a.state, a.pos, a.point)?;
            let has = crate::controls::client_has_filter(&*host, a.pos);
            return Some(ValueBox { amount: None, title: "", gauge: None, axes: Some(axes), body: a.body, pos: a.pos, face, center, rpm: 0, mode: None, batch: false, strength: false, diode: false, handle: false, filter: Some((1, false, has)) });
        }
        // Train observer cargo filter (TrackObserverBlockEntity.createFilter).
        if kinetics::block_of(&a.state) == crate::railway::operations::OBSERVER {
            if a.body != 0 || sneaking {return None;}
            let center = crate::railway::operations::filter_box(&a.state,a.pos,a.point)?;
            let level = entity.level(host)?;
            let has = crate::railway::operations::has_filter(host,level,a.pos);
            return Some(ValueBox { amount: None, title: "", gauge: None, axes: None, body: 0, pos: a.pos, face: IVec3::Y, center, rpm: 0, mode: None, batch: false, strength: false, diode: false, handle: false, filter: Some((1, false, has)) });
        }
        // Творческий ящик: окошко фильтра сверху; с Shift — нет.
        if kinetics::block_of(&a.state) == crate::creative::CRATE {
            if a.body != 0 || sneaking {
                return None;
            }
            let center = crate::creative::filter_box(&a.state, a.pos, a.point)?;
            let has = crate::creative::client_has_filter(&*host, a.pos);
            return Some(ValueBox { amount: None, title: "", gauge: None, axes: None, body: a.body, pos: a.pos, face: IVec3::Y, center, rpm: 0, mode: None, batch: false, strength: false, diode: false, handle: false, filter: Some((1, false, has)) });
        }
        // Умный жёлоб: окошко фильтра на боках (`SmartChuteFilterSlotPositioning`); с Shift — нет.
        if kinetics::block_of(&a.state) == crate::transport::SMART_CHUTE {
            return if a.body == 0 && !sneaking { smart_box_at(a) } else { None };
        }
        // Латунный шлюз: окошко фильтра (`FunnelFilterSlotPositioning`); с Shift — нет.
        if a.body == 0 && kinetics::block_of(&a.state).starts_with("create:brass_") && kinetics::block_of(&a.state).ends_with("funnel") {
            if sneaking {
                return None;
            }
            let (face, center, axes, (count, up_to, max, countable, has)) = crate::transport::funnel_box(&*host, entity.level(&*host)?, &a.state, a.pos, a.point)?;
            let rpm = if up_to { 0 } else { 100 } + count;
            return Some(ValueBox { amount: None, title: "", gauge: None, axes: Some(axes), body: a.body, pos: a.pos, face, center, rpm, mode: None, batch: false, strength: false, diode: false, handle: false, filter: Some((max, countable, has)) });
        }
        // Латунный диод: окошко интервала сверху (`BrassDiodeScrollSlot`); с Shift — нет
        // (`ValueSettingsInputHandler.canInteract`).
        if crate::redstone::is_brass(kinetics::block_of(&a.state)) {
            return if a.body == 0 && !sneaking { diode_box_at(a) } else { None };
        }
        // Шасси: окошко радиуса на любой грани, только с ключом (`requiresWrench`).
        if crate::contraption::is_chassis(kinetics::block_of(&a.state)) {
            return if holding_wrench { crate::bearing::mode_of(&a.state).and_then(|m| mode_box_at(a, &[], m)) } else { None };
        }
        // Сборщик вагонеток: окошко режима на боках поперёк рельса.
        if kinetics::block_of(&a.state) == crate::cart::ASSEMBLER {
            let ns = kinetics::prop(&a.state, "shape") == Some("north_south");
            return crate::bearing::mode_of(&a.state).and_then(|m| mode_box_at(a, &[1, if ns { 2 } else { 0 }], m));
        }
        // Крепление колеса: окошко жёсткости сверху, ближе к валу (`SuspensionStrengthValueBox`).
        if kinetics::block_of(&a.state) == crate::wheel::MOUNT {
            return strength_box_at(a);
        }
        if kinetics::block_of(&a.state) == crate::engine::ID {
            if a.body != 0 || sneaking || !crate::engine::can_configure(&*host, entity.level(&*host)?, a.pos, &a.state) {
                return None;
            }
            let (face, center) = crate::engine::value_box(&a.state, a.pos, IVec3::from_array(a.face), a.point)?;
            return Some(ValueBox { amount: None, title: "", gauge: None, axes: None, body: 0, pos: a.pos, face, center, rpm: 0, mode: crate::bearing::mode_of(&a.state), batch: false, strength: false, diode: false, handle: false, filter: None });
        }
        if !sneaking && let Some(place) = crate::api::filters::aimed(&a.state, a.face, DVec3::from_array(a.point) - a.pos.as_dvec3()) {
            let data = host.block_entity(entity.level(&*host)?, a.real_pos()?.to_array())?.data(&*host)?;
            let has = crate::api::filters::item(&*host, &data).is_some();
            let center = (a.pos.as_dvec3() + DVec3::from_array(place.center)).to_array();
            return Some(ValueBox { amount: None, title: "", gauge: None, axes: None, body: a.body, pos: a.pos, face: IVec3::from_array(place.face), center, rpm: 0, mode: None, batch: false, strength: false, diode: false, handle: false, filter: Some((1, false, has)) });
        }
        if let Some(set) = crate::api::values::amount_on(&a.state, a.face) {
            return if sneaking { None } else { amount_box_at(&*host, a, set) };
        }
        if crate::portable::color(kinetics::block_of(&a.state)).is_some() {
            return if sneaking || a.body != 0 { None } else { crate::bearing::mode_of(&a.state).and_then(|m| mode_box_at(a, &[0, 2], m)) };
        }
        // Блок аддона может и не крутиться (`api::values`).
        if crate::api::values::set(kinetics::block_of(&a.state)).is_some() {
            let node = kinetics::parse(&a.state);
            let face = crate::transport::facing_vec(&a.state).map(|f| kinetics::axis_sign(f).0);
            let skip: Vec<usize> = node.map(|n| n.axis).into_iter().chain(face).collect();
            return if sneaking { None } else { crate::bearing::mode_of(&a.state).and_then(|m| mode_box_at(a, &skip, m)) };
        }
        let n = kinetics::parse(&a.state)?;
        if let Some(mode) = crate::bearing::mode_of(&a.state) {
            // Не на гранях вала и хода (`ValueBoxTransform` механизмов Create — на боках).
            let mut skip = vec![n.axis];
            if let Some((fa, _)) = kinetics::prop(&a.state, "facing").and_then(kinetics::facing_axis) {
                skip.push(fa);
            }
            // `PulleyBlockEntity.getMovementModeSlot`: только сверху.
            if n.kind == Kind::Pulley {
                if a.face != [0, 1, 0] {
                    return None;
                }
                skip.clear();
            }
            return mode_box_at(a, &skip, mode);
        }
        if !matches!(n.kind, Kind::Motor | Kind::SpeedController) {
            return None;
        }
        value_box_at(a, &n)
    };
    // Блок тела стоит на участке: окошко считаем по нему (`Aim::real`).
    let box_at = |a: &Aim| -> Option<ValueBox> { block_box(a.real().as_ref().unwrap_or(a)) };
    let mut value_box = aim.as_ref().and_then(&box_at);
    let mut on_block = None;
    let mut count = None;
    if let Some(a) = &aim {
        if let Some(v) = &mut value_box {
            v.title = title_key(&a.state, v);
        }
        let any = value_box.or_else(|| {
            LOOSE.set(true);
            let v = box_at(a);
            LOOSE.set(false);
            v
        });
        on_block = any.as_ref().and_then(|v| shown(&*host, &a.state, v, value_box.is_some()));
        count = any.as_ref().and_then(count_shown);
        // Дальше (рамка, доска, сообщения) окошко живёт в сетке тела.
        value_box = value_box.map(|v| v.of(a));
    }
    // Буфер обмена в руке (`ClipboardValueSettingsHandler`): свои подсказки, окошки не жмутся.
    let holding_clipboard = hands.first().is_some_and(|s| s.item().id(&*host) == crate::clipboard::ID);
    let copy_tip = if holding_clipboard { aim.as_ref().and_then(|a| {
        let r = a.real();
        let r = r.as_ref().unwrap_or(a);
        crate::clipboard::tip(&*host, player, r.pos, &r.state, IVec3::from_array(r.face), a.body != 0)
    }) } else { None };
    // `HoldTipBehaviour` сборщика.
    let hold_tip = aim.as_ref().filter(|a| kinetics::block_of(&a.state) == kinetics::ASSEMBLER).map(|a| crate::assembler::client::tip(&*host, a.body));
    // Блоки аддонов, которые держат и тянут (`api::hold`).
    let hit = aim.as_ref().and_then(|a| {
        let at = DVec3::from_array(a.point);
        let at = if a.body == 0 { at } else { crate::client::body_pose(a.body)?.to_world(at) };
        Some(at.distance(DVec3::from_array(entity.eye_position(&*host)?)))
    });
    crate::api::hold::look(&*host, hit);
    let hold_tip = hold_tip.or_else(|| crate::api::hold::tip(&*host, aim.as_ref().map(|a| a.state.as_str())));
    let tip_on = (value_box.is_some() || copy_tip.is_some() || hold_tip.is_some()) && !screen_open;

    let glue_ray = if holding_super_glue && !screen_open && aim.as_ref().is_none_or(|a| a.body == 0) {
        crate::glue_removal::ray(&*host, player)
    } else {
        None
    };
    with(|u| {
        u.sneaking = sneaking;
        if u.holding_super_glue != holding_super_glue {
            if u.holding_super_glue && crate::super_glue::select::busy() {
                u.outbox.push(UiMsg::at(UI_GLUE_CANCEL, IVec3::ZERO));
            }
            u.holding_super_glue = holding_super_glue;
        }
        u.goggles = goggles;
        u.empty_hands = hands.iter().all(|s| s.count() <= 0);
        u.glue_target = glue_ray
            .filter(|(level, _)| level.dimension_id() == u.dim && !crate::super_glue::select::busy())
            .and_then(|(_, ray)| crate::glue_removal::highlight(
                ray, super_boxes(&u.glue).into_iter()
            ));
        u.ghost = ghost;
        u.sail = sail;
        u.pole = pole;
        u.hint = hint;
        u.value_box = value_box;
        u.shown = on_block;
        u.count = count;
        u.hover.tick(tip_on);
        u.holding_clipboard = holding_clipboard;
        if let Some(lines) = hold_tip.as_ref().or(copy_tip.as_ref()) {
            u.hover.lines = lines.clone();
        }
        u.copy_tip = copy_tip.is_some();
        crate::factory_ui::set_aimed(aim.as_ref().filter(|a| kinetics::block_of(&a.state) == crate::factory::GAUGE).and_then(Aim::real_pos));
        u.crafter_edge = crafter_edge;
        u.aim = aim;
        u.plain = plain;
    });
    // Удержание ПКМ на окошке (`ValueSettingsClient.tick`): отпустили раньше 5 тиков —
    // короткий клик, иначе — доска.
    let hold_end = with(|u| {
        let (v, t) = u.hold?;
        let cur = u.value_box.filter(|b| b.body == v.body && b.pos == v.pos && b.gauge == v.gauge && b.diode == v.diode && b.handle == v.handle && b.batch == v.batch && b.strength == v.strength && b.mode.is_some() == v.mode.is_some() && b.filter.is_some() == v.filter.is_some());
        let Some(cur) = cur.filter(|_| !sneaking && !screen_open) else {
            u.hold = None;
            return None;
        };
        if !use_down {
            u.hold = None;
            return Some((cur, false));
        }
        if t < 5 {
            u.hold = Some((v, t + 1));
            return None;
        }
        u.hold = None;
        Some((cur, true))
    });
    match hold_end {
        Some((v, true)) => open_board(host, v),
        Some((v, false)) if v.gauge.is_some() => gauge_short(&*host, &v),
        Some((v, false)) if v.diode || v.handle || v.filter.is_some() || v.time().is_some_and(|t| t.click.is_some()) => with(|u| u.outbox.push(short_msg(&v))),
        _ => {}
    }
}

pub(crate) fn lever_tick(host: &dyn ClientHost) {
    let down = host.mapping("key.use").ok().flatten().is_some_and(|m| m.down);
    crate::assembler::client::tick(host, down, host.mod_screen().is_some());
    crate::api::hold::tick(host, down, host.mod_screen().is_some());
}

/// Отправить действие серверу в ближайшем тике клиента.
pub(crate) fn send(m: UiMsg) {
    with(|u| u.outbox.push(m));
}

pub(crate) fn play(host: &dyn ClientHost, sound: &str, at: DVec3, volume: f32, pitch: f32) {
    crate::sounds::play_local(host, sound, at.to_array(), mod_api::SoundSource::Blocks, volume, pitch);
}

/// Окошко значения на боку мотора под прицелом (как у Create: на каждой грани, кроме
/// граней по оси вала и низа лежачего мотора).
fn value_box_at(a: &Aim, n: &Node) -> Option<ValueBox> {
    let face = IVec3::from_array(a.face);
    let fa = (0..3).find(|&i| face[i] != 0)?;
    if fa == n.axis || (n.axis != 1 && face.y == -1) {
        return None;
    }
    // Регулятор скорости: окошко на боках поперёк вала (`ControllerValueBoxTransform`).
    let controller = n.kind == Kind::SpeedController;
    if controller && fa == 1 {
        return None;
    }
    let center = if controller {
        DVec3::new(0.5, 11.0 / 16.0, 0.5) + face.as_dvec3() * (7.5 / 16.0)
    } else {
        // `MotorValueBox`: (8, 8, 12.5) и на 1/16 назад.
        let back = kinetics::prop(&a.state, "facing").and_then(crate::machines::facing_vec).unwrap_or(IVec3::ZERO);
        DVec3::splat(0.5) + face.as_dvec3() * (4.5 / 16.0) - back.as_dvec3() / 16.0
    };
    let local = DVec3::from_array(a.point) - a.pos.as_dvec3();
    near(local.distance(center), 0.25).then(|| ValueBox { amount: None, title: "", gauge: None, axes: None, body: a.body, pos: a.pos, face, center: (a.pos.as_dvec3() + center).to_array(), rpm: n.rpm, mode: None, batch: false, strength: false, diode: false, handle: false, filter: None })
}

/// Окошко жёсткости подвески: на верхней грани, 3/16 от середины к валу, ловится в 1/6 блока
/// (`SuspensionStrengthValueBox`: voxelSpace(8, 15.5, 11), повёрнут с `facing` + 180°).
fn strength_box_at(a: &Aim) -> Option<ValueBox> {
    let face = IVec3::from_array(a.face);
    if face != IVec3::Y {
        return None;
    }
    let f = crate::wheel::facing_of(&a.state).as_dvec3();
    let center = DVec3::new(0.5, 15.5 / 16.0, 0.5) - f * (3.0 / 16.0);
    let local = DVec3::from_array(a.point) - a.pos.as_dvec3();
    if !near(local.distance(center), 0.5 / 3.0) {
        return None;
    }
    let value = crate::wheel::client_strength(a.body, a.pos)?;
    Some(ValueBox { amount: None, title: "", gauge: None, axes: None, body: a.body, pos: a.pos, face, center: (a.pos.as_dvec3() + center).to_array(), rpm: value, mode: None, batch: false, strength: true, diode: false, handle: false, filter: None })
}

/// Окошко числа блока аддона (`scale` 0.45, ловится ближе половины).
fn amount_box_at(host: &dyn ClientHost, a: &Aim, set: &'static crate::api::values::Number) -> Option<ValueBox> {
    let local = DVec3::from_array(a.point) - a.pos.as_dvec3();
    let (face, center, reach) = match &set.time {
        Some(t) => ([0, 1, 0], t.center, 0.25),
        None => {
            let (face, center) = (set.slot)(&crate::api::State::new(&a.state), a.face, local.to_array())?;
            (face, center, 0.225)
        }
    };
    let center = DVec3::from_array(center);
    if !near(local.distance(center), reach) {
        return None;
    }
    let level = host.local_player()?.entity().level(host)?;
    let value = crate::api::values::stored(&host.block_entity(level, a.real_pos()?.to_array())?.data(host)?, set, set.key_at(&a.state, face));
    Some(ValueBox { amount: Some(set), title: set.title, gauge: None, axes: None, body: a.body, pos: a.pos, face: IVec3::from_array(face), center: (a.pos.as_dvec3() + center).to_array(), rpm: value, mode: None, batch: false, strength: false, diode: false, handle: false, filter: None })
}

/// Окошко интервала латунного диода: (8, 2.6, 8)/16, ловится ближе `scale / 2` = 0.25
/// (`BrassDiodeScrollSlot`, `ValueBoxTransform.testHit`).
fn diode_box_at(a: &Aim) -> Option<ValueBox> {
    let center = DVec3::new(0.5, 2.6 / 16.0, 0.5);
    let local = DVec3::from_array(a.point) - a.pos.as_dvec3();
    if !near(local.distance(center), 0.25) {
        return None;
    }
    let value = crate::redstone::client_interval(a.pos)?;
    Some(ValueBox { amount: None, title: "", gauge: None, axes: None, body: a.body, pos: a.pos, face: IVec3::Y, center: (a.pos.as_dvec3() + center).to_array(), rpm: value, mode: None, batch: false, strength: false, diode: true, handle: false, filter: None })
}

/// Окошко фильтра умного жёлоба под прицелом.
fn smart_box_at(a: &Aim) -> Option<ValueBox> {
    let (side, center) = crate::transport::smart_filter_side(&a.state, a.pos, a.point)?;
    let (count, up_to, max, countable, has) = crate::transport::smart_view(a.pos).unwrap_or((99, true, 99, false, false));
    let rpm = if up_to { 0 } else { 100 } + count;
    Some(ValueBox { amount: None, title: "", gauge: None, axes: None, body: a.body, pos: a.pos, face: side, center, rpm, mode: None, batch: false, strength: false, diode: false, handle: false, filter: Some((max, countable, has)) })
}

/// `FilteringBehaviour.formatValue`, `FactoryPanelBehaviour.formatValue`,
/// `TableClothFilteringBehaviour.formatValue`.
fn filter_format(host: &dyn ClientHost, row: i32, value: i32, max: i32) -> String {
    match max {
        PRICE_MAX => value.max(1).to_string(),
        GAUGE_MAX if value == 0 => tr(host, "gui.factory_panel.inactive"),
        GAUGE_MAX => format!("{}{}", value.max(0), if row == 0 { "" } else { "\u{25A4}" }),
        _ if row == 0 && value == max => tr(host, "logistics.filter.any_amount_short"),
        _ => format!("{}{}", if row == 0 { "≤" } else { "=" }, value.max(1)),
    }
}

/// Блок мира под прицелом.
/// All glue the client knows of (schematics).
pub(crate) fn glue_areas() -> Vec<crate::create::GlueBox> {
    with(|u| u.glue.clone())
}

/// `SuperGlueSelectionHandler.tick`.
pub(crate) fn glue_tick(host: &mut dyn ClientHost) {
    let (aim, sneaking, glued) = with(|u| {
        let glued = super_boxes(&u.glue);
        (u.aim.as_ref().filter(|a| a.body == 0).map(|a| a.pos), u.sneaking, glued)
    });
    crate::super_glue::select::tick(host, aim, sneaking, &glued);
}

/// Области суперклея в мире: клей тел стоит на их участках.
fn super_boxes(all: &[crate::create::GlueBox]) -> Vec<crate::create::GlueBox> {
    all.iter().filter(|b| !b.honey && !crate::plot::in_area(b.lo.x, b.lo.z)).copied().collect()
}

pub(crate) fn honey_tick(host: &mut dyn ClientHost) {
    let glue = with(|u| u.glue.clone());
    crate::honey::client::tick(host, &glue);
}

/// Грань под прицелом для пружины и состояние её блока.
fn spring_spot() -> Option<(crate::spring::client::Spot, String)> {
    with(|u| {
        let a = u.aim.as_ref().or(u.plain.as_ref())?;
        Some((crate::spring::client::Spot { body: a.body, cell: a.pos, real: a.real_pos()?, face: IVec3::from_array(a.face) }, a.state.clone()))
    })
}

pub(crate) fn spring_tick(host: &mut dyn ClientHost) {
    let spot = spring_spot().map(|s| s.0);
    crate::spring::client::tick(host, spot);
    crate::merging_glue::client::tick(host, spot);
}

/// Клиент сдвинул грань области, не дожидаясь ответа сервера.
pub(crate) fn glue_changed(old: crate::create::GlueBox, new: crate::create::GlueBox) {
    with(|u| {
        if let Some(b) = u.glue.iter_mut().find(|b| **b == old) {
            *b = new;
        }
    });
}

/// `EjectorTargetHandler.tick`.
pub(crate) fn ejector_tick(host: &mut dyn ClientHost) {
    let aim = with(|u| u.aim.as_ref().filter(|a| a.body == 0).map(|a| (a.pos, IVec3::from_array(a.face))));
    let now = host.clock().map_or(0, |k| k.game_time);
    crate::ejector::client_tick(host, aim, now);
}

/// Клетка мира под прицелом.
pub(crate) fn aimed_world_cell() -> Option<IVec3> {
    with(|u| u.aim.as_ref().filter(|a| a.body == 0).map(|a| a.pos))
}

/// Настоящий блок под прицелом: в мире или на участке тела.
pub(crate) fn aimed_cell() -> Option<IVec3> {
    with(|u| u.aim.as_ref().and_then(|a| if a.body == 0 { Some(a.pos) } else { a.real().map(|r| r.pos) }))
}

/// Доска радиуса шасси: клетка и выбранный радиус.
pub(crate) fn chassis_board() -> Option<(IVec3, i32)> {
    with(|u| u.board.filter(|b| b.body == 0 && b.opts.is_some_and(|o| o.title == "contraptions.chassis.range")).map(|b| (b.pos, b.value + 1)))
}

/// Открыть доску окошка `v` (`ScreenOpener.open(new ValueSettingsScreen(...))`).
fn open_board(host: &mut dyn ClientHost, v: ValueBox) {
    if !host.mod_screen_open(MOD_ID) {
        return;
    }
    let (start, opts) = match v.mode {
        Some((set, cur)) => (cur as i32, Some(set)),
        None if v.diode => {
            let (row, value) = crate::redstone::value_settings(v.rpm);
            (row * 100 + value, None)
        }
        None => (v.rpm, None),
    };
    let (strength, diode) = (v.strength, v.diode);
    let filter = v.filter.map(|(max, _, _)| max);
    let gauge = v.gauge;
    with(|u| u.board = Some(Board { amount: v.amount, face: v.face, body: v.body, pos: v.pos, start, value: start, layout: None, shift: [0.0; 2], cell: (0, 0), opened: None, sound: None, title: v.title, apply: false, opts, batch: v.batch, strength, diode, handle: v.handle, filter, gauge }));
}

thread_local! {
    /// Считаем окошко грани, даже если прицел мимо него (`addBox` показывает его и тогда).
    static LOOSE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// `ValueBoxTransform.testHit`: прицел ближе `r` к середине окошка.
pub(crate) fn near(d: f64, r: f64) -> bool {
    d < r || LOOSE.get()
}

/// Середина окошка режима в клетке блока (`getMovementModeSlot`): `along` — сдвиг по грани.
fn mode_slot(state: &str, face: IVec3) -> DVec3 {
    let mid = DVec3::splat(0.5);
    if kinetics::block_of(state) == crate::cart::ASSEMBLER {
        // `CartAssemblerValueBoxTransform`: (8, 7, 17.5).
        return mid + face.as_dvec3() * (9.5 / 16.0) - DVec3::Y / 16.0;
    }
    if kinetics::block_of(state) == crate::arm::ARM {
        // `ArmBlockEntity.SelectionModeValueBox`: (8, 3 или 13, 15.5).
        let y = if kinetics::prop(state, "ceiling") == Some("true") { 13.0 } else { 3.0 };
        return DVec3::new(0.5, y / 16.0, 0.5) + face.as_dvec3() * (7.5 / 16.0);
    }
    if crate::portable::color(kinetics::block_of(state)).is_some() {
        // `PortableEngineValueBoxTransform`: (8, 13.5, 7.4) у двигателя на юг.
        let back = kinetics::prop(state, "facing").and_then(crate::machines::facing_vec).unwrap_or(IVec3::Z);
        return mid + face.as_dvec3() * (5.5 / 16.0) - back.as_dvec3() * (0.6 / 16.0);
    }
    if kinetics::block_of(state) == crate::swivel::ID {
        // `SwivelBearingValueBox`: (8, 8, 15.75), на 0.3125 назад от направления.
        let f = kinetics::prop(state, "facing").and_then(crate::machines::facing_vec).unwrap_or(IVec3::Y);
        return mid + face.as_dvec3() * (7.75 / 16.0) - f.as_dvec3() * 0.3125;
    }
    let c = mid + face.as_dvec3() * (7.5 / 16.0);
    // `DirectionalExtenderScrollOptionSlot` — у подшипников и поршней.
    match extender(state) {
        Some(f) => c - f.as_dvec3() * (2.0 / 16.0),
        None => c,
    }
}

/// Направление подшипника или поршня (их окошко сдвинуто назад).
fn extender(state: &str) -> Option<IVec3> {
    let block = kinetics::block_of(state);
    if !(block.ends_with("_bearing") || block.ends_with("mechanical_piston") || block == crate::torsion::ID || block == crate::addons::crafts::servo::SERVO) {
        return None;
    }
    kinetics::prop(state, "facing").and_then(crate::machines::facing_vec)
}

/// Окошко режима на грани под прицелом (кроме граней по осям `skip`).
fn mode_box_at(a: &Aim, skip: &[usize], mode: (&'static crate::bearing::ModeSet, usize)) -> Option<ValueBox> {
    let face = IVec3::from_array(a.face);
    let fa = (0..3).find(|&i| face[i] != 0)?;
    if skip.contains(&fa) {
        return None;
    }
    let center = mode_slot(&a.state, face);
    let local = DVec3::from_array(a.point) - a.pos.as_dvec3();
    near(local.distance(center), 0.25).then(|| ValueBox { amount: None, title: "", gauge: None, axes: None, body: a.body, pos: a.pos, face, center: (a.pos.as_dvec3() + center).to_array(), rpm: 0, mode: Some(mode), batch: false, strength: false, diode: false, handle: false, filter: None })
}

/// Подпись окошка (`ScrollValueBehaviour.label`).
fn title_key(state: &str, v: &ValueBox) -> &'static str {
    let block = kinetics::block_of(state);
    if let Some((set, _)) = v.mode {
        return if block == crate::contraption::RADIAL { "contraptions.chassis.radius" } else { set.title };
    }
    if let Some(set) = v.amount {
        set.title
    } else if v.diode {
        "logistics.redstone_interval"
    } else if v.handle {
        "kinetics.valve_handle.rotated_angle"
    } else if v.batch {
        "weighted_ejector.stack_size"
    } else if v.strength {
        "offroad.scroll_option.suspension_strength"
    } else if v.filter.is_some_and(|f| f.0 == PRICE_MAX) {
        "table_cloth.price_per_order"
    } else if block == crate::kinetic_milestones::CONTROLLER {
        "kinetics.speed_controller.rotation_speed"
    } else {
        "kinetics.creative_motor.rotation_speed"
    }
}

impl ValueBox {
    fn time(&self) -> Option<&'static crate::api::values::Time> {
        self.amount?.time.as_ref()
    }
}

/// Слово вместо нулевого промежутка.
fn zero_word(host: &dyn ClientHost, t: &crate::api::values::Time, state: &str) -> String {
    t.zero.map(|f| tr(host, f(&crate::api::State::new(state)))).unwrap_or_default()
}

/// Что рисовать в окошке `v` на блоке `state` (`ScrollValueRenderer.addBox`).
fn shown(host: &dyn ClientHost, state: &str, v: &ValueBox, hit: bool) -> Option<Shown> {
    if v.body != 0 || v.filter.is_some() {
        return None;
    }
    let block = kinetics::block_of(state);
    let content = match v.mode {
        Some((set, cur)) if set.icons.is_empty() => Content::Text((cur + 1).to_string()),
        Some((set, cur)) => Content::Icon(*set.icons.get(cur)?),
        None if let Some((set, t)) = v.amount.zip(v.time()) => {
            Content::Text(set.short(t, v.rpm).unwrap_or_else(|| zero_word(host, t, state)))
        }
        None if let Some(a) = v.amount => Content::Text(format!("{}{}", v.rpm.abs(), ["°", "%"].into_iter().find(|u| a.format.ends_with(u) && a.format != "%s").unwrap_or(""))),
        None if v.diode => Content::Text(crate::redstone::format_interval(v.rpm)),
        None if v.handle => Content::Text(format!("{}°", v.rpm.abs())),
        None if v.batch && v.rpm == 0 => Content::Text("*".into()),
        None => Content::Text(v.rpm.abs().to_string()),
    };
    let facing = || kinetics::prop(state, "facing").and_then(crate::machines::facing_vec);
    let default = crate::valueboard::default_up(v.face);
    // Повороты (`ValueBoxTransform.rotate`).
    let up = if v.face.y != 0 {
        if v.diode || v.strength || v.time().is_some() {
            facing().map(|f| -f)
        } else if v.batch || block == crate::roller::ID || crate::portable::color(block).is_some() {
            facing()
        } else if v.mode.is_none() && !v.handle && v.amount.is_none() {
            // `MotorValueBox`: сверху лежачего мотора надпись смотрит вдоль него.
            facing()
        } else {
            extender(state).map(|f| f * v.face.y)
        }
    } else if block == crate::engine::ID {
        Some(crate::engine::facing(state))
    } else {
        None
    };
    let up = up.filter(|u| u.dot(v.face) == 0).unwrap_or(default);
    let color = (v.diode || v.time().is_some() || block == crate::tunnel::BRASS).then_some(0x592424);
    Some(Shown { pos: v.pos, face: v.face, center: DVec3::from_array(v.center) - v.pos.as_dvec3(), up, content, hit, color })
}

/// `filterItemRenderDistance`: предмет в окошке фильтра рисуется только вблизи.
pub(crate) fn filter_near(host: &dyn ClientHost, pos: [i32; 3]) -> bool {
    let far = cfg::FILTER_ITEM_RENDER_DISTANCE.get() as f64;
    let center = crate::client::drawn_center(IVec3::from_array(pos));
    host.camera().is_none_or(|c| center.distance_squared(DVec3::from_array(c.position)) <= far * far)
}

/// Количество в окошке фильтра (`getCountLabelForValueBox`).
fn count_shown(v: &ValueBox) -> Option<(IVec3, IVec3, String)> {
    let (max, countable, has) = v.filter?;
    if v.body != 0 || v.gauge.is_some() || max == PRICE_MAX || !(countable && has) {
        return None;
    }
    let (row, n) = filter_coords(v.rpm, max);
    Some((v.pos, v.face, if row == 0 && n == max { "*".into() } else { n.to_string() }))
}

/// Количество у фильтра `item` на грани `side` блока `pos`, если игрок смотрит на неё.
pub(crate) fn submit_count(draw: &mut dyn mod_api::BlockEntityDrawContext, pos: IVec3, side: IVec3, item: &str, block3d: bool) {
    if crate::ponder::show::frame().is_some() {
        return;
    }
    if let Some(t) = with(|u| u.count.as_ref().filter(|c| c.0 == pos && c.1 == side).map(|c| c.2.clone())) {
        crate::valueboard::submit_count(draw, &t, item.starts_with("create:") && item.ends_with("filter"), block3d);
    }
}

/// Окошко блока `pos`, на который смотрит игрок, — из отрисовки его блок-сущности.
pub(crate) fn submit_box(draw: &mut dyn mod_api::BlockEntityDrawContext, pos: IVec3) {
    if crate::ponder::show::frame().is_some() {
        return;
    }
    if let Some(b) = with(|u| u.shown.clone().filter(|b| b.pos == pos)) {
        crate::valueboard::submit(draw, &b);
    }
}

// ───────────────────────── клики ─────────────────────────

/// Клик ЛКМ/ПКМ по миру (не по телу). Some — клик наш, ванильный отменён.
pub fn interaction(host: &mut dyn ClientHost, e: &mut InteractionKeyMappingTriggeredEvent) -> Option<Flow> {
    let press = e.attempt == InteractionAttempt::Press;
    let main = e.hand == Hand::Main;
    enum Act {
        None,
        Cancel(bool),
        Gauge(ValueBox),
    }
    // `FactoryPanelConnectionHandler.onRightClick` — раньше всего прочего.
    if e.key == InteractionKey::Use && with(|u| u.board.is_none()) {
        if !(press && main) {
            if crate::factory_ui::connecting() {
                return Some(Flow::Cancel);
            }
        } else if let Some(swing) = crate::factory_ui::right_click(&*host) {
            e.swing_hand = swing;
            return Some(Flow::Cancel);
        }
    }
    // `SuperGlueSelectionHandler.onMouseInput`: оба угла серверу даёт обычный клик по блоку.
    if e.key == InteractionKey::Use
        && let Some((sneaking, face)) = with(|u| {
            (u.board.is_none() && u.holding_super_glue && !u.aim.as_ref().is_some_and(|a| a.body != 0))
                .then(|| (u.sneaking, u.aim.as_ref().map_or(IVec3::ZERO, |a| IVec3::from_array(a.face))))
        })
    {
        if !main {
            return None;
        }
        if !press {
            return Some(Flow::Cancel);
        }
        let cancel = crate::super_glue::select::press(host, sneaking, face)?;
        if cancel {
            with(|u| u.outbox.push(UiMsg::at(UI_GLUE_CANCEL, IVec3::ZERO)));
        }
        return Some(Flow::Cancel);
    }
    if e.key == InteractionKey::Attack && crate::api::hold::active() {
        e.swing_hand = false;
        return Some(Flow::Cancel);
    }
    // С Shift и предметом в руке игра блок не спрашивает.
    if e.key == InteractionKey::Use && with(|u| u.board.is_none() && (!u.sneaking || u.empty_hands)) {
        let aim = with(|u| u.aim.as_ref().and_then(|a| Some((a.real_pos()?.to_array(), a.state.clone()))));
        let item = host.local_player().and_then(|p| mod_api::LivingRef::new(p.entity()).hand_item(&*host, Hand::Main)).map(|s| s.item().id(&*host).to_string()).unwrap_or_default();
        if let Some(swing) = crate::api::hold::press(&*host, press, main, &item, aim.as_ref().map(|(p, s)| (*p, s.as_str()))) {
            e.swing_hand = swing;
            return Some(Flow::Cancel);
        }
    }
    if with(|u| u.board.is_none()) {
        // Рычаг сборщика (`BlockHoldInteraction`) раньше медового клея.
        let aim = with(|u| {
            u.aim.as_ref().filter(|a| kinetics::block_of(&a.state) != kinetics::ASSEMBLER || u.sneaking && !u.empty_hands).map(|a| (a.body, a.pos))
        });
        if e.key == InteractionKey::Use {
            let spot = spring_spot();
            let sneaking = with(|u| u.sneaking);
            if let Some(swing) = crate::spring::client::press_use(&*host, press, e.hand, spot.as_ref().map(|(s, b)| (*s, b.as_str())), sneaking) {
                e.swing_hand = swing;
                return Some(Flow::Cancel);
            }
            if let Some(swing) = crate::merging_glue::client::press_use(&*host, press, e.hand, spot.map(|s| s.0), sneaking) {
                e.swing_hand = swing;
                return Some(Flow::Cancel);
            }
        }
        let ours = match e.key {
            InteractionKey::Use => crate::honey::client::press_use(&*host, press, e.hand, aim),
            InteractionKey::Attack if crate::assembler::client::active() => Some(false),
            InteractionKey::Attack => crate::honey::client::press_attack(&*host, press, aim.is_some()),
            _ => None,
        };
        if let Some(swing) = ours {
            e.swing_hand = swing;
            return Some(Flow::Cancel);
        }
    }
    let act = with(|u| {
        if u.board.is_some() {
            return Act::Cancel(false);
        }
        match e.key {
            InteractionKey::Use => {
                let Some(a) = u.aim.as_ref() else { return Act::None };
                if kinetics::block_of(&a.state) == kinetics::ASSEMBLER && (!u.sneaking || u.empty_hands) {
                    // `BlockHoldInteraction`: ПКМ берётся за рычаг.
                    if press && main {
                        crate::assembler::client::press((a.body, a.pos));
                    }
                    return Act::Cancel(press && main);
                }
                if u.hold.is_some() {
                    return Act::Cancel(false);
                }
                if let Some(v) = u.value_box.filter(|_| !u.holding_clipboard) {
                    // Количество не настроить (`acceptsValueSettings`) — сразу короткий клик
                    // (`ValueSettingsInputHandler`).
                    if v.filter.is_some_and(|(_, countable, _)| !countable) {
                        if press && main && v.gauge.is_some() {
                            return Act::Gauge(v);
                        }
                        if press && main {
                            u.outbox.push(short_msg(&v));
                            return Act::Cancel(true);
                        }
                        return Act::Cancel(false);
                    }
                    if press && main {
                        u.hold = Some((v, 0));
                        return Act::Cancel(true);
                    }
                    return Act::Cancel(false);
                }
                if let Some((body, q, state)) = u.pole.clone() {
                    if kinetics::block_of(&state) == crate::roller::ID {
                        // Место и направление повторно вычисляет RollerItem.use_on.
                        return Act::None;
                    }
                    if !main {
                        return Act::Cancel(false);
                    }
                    if !press && u.ticks < u.last_place + 4 {
                        return Act::Cancel(false);
                    }
                    u.last_place = u.ticks;
                    let mut m = msg(UI_PLACE, body, q);
                    m.state = state;
                    u.outbox.push(m);
                    u.pole = None;
                    return Act::Cancel(true);
                }
                if let Some((body, q, f, frame)) = u.sail {
                    if !main {
                        return Act::Cancel(false);
                    }
                    if !press && u.ticks < u.last_place + 4 {
                        return Act::Cancel(false);
                    }
                    u.last_place = u.ticks;
                    let mut m = msg(UI_PLACE, body, q);
                    let (axis, sign) = kinetics::axis_sign(f);
                    m.state = format!("{}[facing={}]", sail_block(frame), crate::mech::facing_name(axis, sign));
                    u.outbox.push(m);
                    u.sail = None;
                    return Act::Cancel(true);
                }
                if let Some((body, q, n)) = u.ghost {
                    // Отрисовываем обычный вал, а ставит его SteamEngineBlock.useItemOn.
                    if kinetics::block_of(&a.state) == crate::engine::ID { return Act::None; }
                    if !main {
                        return Act::Cancel(false);
                    }
                    // Удержание ПКМ ставит дальше, но не чаще ванильного (4 тика).
                    if !press && u.ticks < u.last_place + 4 {
                        return Act::Cancel(false);
                    }
                    u.last_place = u.ticks;
                    let mut m = msg(UI_PLACE, body, q);
                    m.state = kinetics::state_string(&n);
                    u.outbox.push(m);
                    u.ghost = None;
                    return Act::Cancel(true);
                }
                Act::None
            }
            InteractionKey::Attack => {
                if !u.holding_super_glue {
                    return Act::None;
                }
                let Some(b) = u.glue_target else {
                    // `SuperGlueItem.canAttackBlock`: клеем блоки не ломают.
                    return Act::Cancel(press);
                };
                if press {
                    let mut m = UiMsg::at(UI_GLUE_DEL, b.lo);
                    (m.a, m.b, m.c) = (b.hi.x, b.hi.y, b.hi.z);
                    u.outbox.push(m);
                }
                Act::Cancel(press)
            }
            _ => Act::None,
        }
    });
    match act {
        Act::None => None,
        Act::Cancel(swing) => {
            e.swing_hand = swing;
            Some(Flow::Cancel)
        }
        Act::Gauge(v) => {
            gauge_short(&*host, &v);
            e.swing_hand = true;
            Some(Flow::Cancel)
        }
    }
}

// ───────────────────────── доски значений ─────────────────────────

/// Наибольшее значение и шаг отметок доски: мотор (`256`, `32`) или ручка вентиля (`180`, `45`).
fn board_scale(handle: bool) -> (i32, i32) {
    if handle { (180, 45) } else { (kinetics::MOTOR_MAX, 32) }
}

fn our_screen(host: &dyn ClientHost) -> bool {
    host.mod_screen() == Some(MOD_ID)
}

/// Строка языка Create (без `create.`); если её нет — сам ключ.
pub(crate) fn tr(host: &dyn ClientHost, key: &str) -> String {
    let full = if key.starts_with("offroad.") { key.to_owned() } else { format!("create.{key}") };
    // Подписи аддонов — со своим полным ключом.
    host.translate(&full).or_else(|| host.translate(key)).unwrap_or_else(|| key.to_owned())
}

/// Дальность подсказки штоков (`placementAssistRange`).
/// Метатель (`Item.ABSOLUTE_MAX_STACK_SIZE`).
pub(crate) const BATCH_MAX: i32 = 99;
/// `SuspensionStrengthValueBehaviour`: от 5 до 180.
const STRENGTH_MIN: i32 = 5;
const STRENGTH_MAX: i32 = 180;
const DIODE_MAX: i32 = 60;
// У ценника один ряд, 100 — последнее значение, а не первый столбец второго ряда.
const PRICE_MAX: i32 = 100;
/// Доска панели контроллера (`ValueSettingsBoard(target_amount, 100, 10, [штук, стаков])`).
const GAUGE_MAX: i32 = 1100;

fn filter_coords(v: i32, max: i32) -> (i32, i32) {
    if max == PRICE_MAX { (0, v) } else { (v / 100, v % 100) }
}

impl Board {
    /// Наибольший столбец и шаг отметок (`createBoard`).
    fn range(&self) -> (i32, i32) {
        if let Some(a) = self.amount {
            return if a.time.is_some() { (DIODE_MAX, 10) } else { (a.top() / a.step, 10) };
        }
        match (self.opts, self.filter) {
            (Some(set), _) => (set.values.len() as i32 - 1, 1),
            (_, Some(GAUGE_MAX)) => (100, 10),
            (_, Some(PRICE_MAX)) => (100, 10),
            (_, Some(max)) => (max, 16),
            _ if self.diode => (DIODE_MAX, 10),
            _ if self.batch => (BATCH_MAX, 10),
            _ if self.strength => (STRENGTH_MAX, 20),
            _ => board_scale(self.handle),
        }
    }

    /// Ряд и столбец значения (`getValueSettings`).
    fn cell_of(&self, v: i32) -> (i32, i32) {
        if let Some(a) = self.amount {
            return a.cell(v);
        }
        if self.opts.is_some() || self.batch || self.strength {
            (0, v)
        } else if let Some(max) = self.filter {
            filter_coords(v, max)
        } else if self.diode {
            (v / 100, v % 100)
        } else {
            (i32::from(v >= 0), v.abs())
        }
    }

    /// Значение ряда и столбца (`setValueSettings`).
    fn value_of(&self, (row, c): (i32, i32)) -> i32 {
        if let Some(a) = self.amount {
            return a.value((row, c));
        }
        if self.opts.is_some() || self.batch {
            c
        } else if self.strength {
            c.max(STRENGTH_MIN)
        } else if let Some(max) = self.filter {
            match max {
                PRICE_MAX => c.max(1),
                GAUGE_MAX => row * 100 + c,
                _ => row * 100 + c.max(1),
            }
        } else if self.diode {
            row * 100 + c
        } else if row == 0 {
            -c.max(1)
        } else {
            c.max(1)
        }
    }

    /// Подпись выбранного (`ValueSettingsFormatter`).
    fn label(&self, host: &dyn ClientHost, (row, c): (i32, i32)) -> String {
        if let Some((a, t)) = self.amount.and_then(|a| Some((a, a.time.as_ref()?))) {
            return a.chosen(t, (row, c)).unwrap_or_else(|| {
                let state = kinetics::client_state(host, self.body, self.pos).unwrap_or_default();
                zero_word(host, t, &state)
            });
        }
        if let Some(a) = self.amount {
            // `ScrollValueBehaviour.withFormatter` is for the block; its board shows the bare number.
            let format = if a.format == "%s%" { "%s" } else { a.format };
            return tr(host, format).replace("%s", &a.value((row, c)).abs().to_string());
        }
        if let Some(set) = self.opts {
            return if set.icons.is_empty() { (c + 1).to_string() } else { set.values.get(c as usize).map(|v| tr(host, v.1)).unwrap_or_default() };
        }
        if let Some(max) = self.filter {
            return filter_format(host, row, c, max);
        }
        if self.diode {
            return crate::redstone::format_settings(row, c);
        }
        if self.batch {
            // `ScrollValueBehaviour.formatValue`.
            return if c == 0 { tr(host, "logistics.filter.any_amount_short") } else { c.to_string() };
        }
        if self.strength {
            return c.max(STRENGTH_MIN).to_string();
        }
        if self.handle {
            return format!("{}{}", c.max(1), tr(host, "generic.unit.degrees"));
        }
        format!("{}{}", c.max(1), if row == 0 { "⟳" } else { "⟲" })
    }

    fn spec(&self, host: &dyn ClientHost) -> Spec {
        let (max, step) = self.range();
        let time = self.diode || self.amount.is_some_and(|a| a.time.is_some());
        let rows: Vec<(String, bool)> = if let Some(a) = self.amount.filter(|_| !time) {
            a.above.into_iter().chain([a.row]).map(|k| (tr(host, k), k == "⟳")).collect()
        } else if let Some(set) = self.opts {
            let row = match set.title {
                _ if !set.icons.is_empty() => String::new(),
                "contraptions.chassis.range" => tr(host, "contraptions.chassis.distance"),
                // Обычный `ScrollValueBehaviour` (блоки аддонов): слово не переведено и в Create.
                _ => "Value".into(),
            };
            vec![(row, false)]
        } else if let Some(m) = self.filter {
            let keys: &[&str] = match m {
                PRICE_MAX => &["table_cloth.amount"],
                GAUGE_MAX => &["schedule.condition.threshold.items", "schedule.condition.threshold.stacks"],
                _ => &["logistics.filter.up_to", "logistics.filter.exactly"],
            };
            keys.iter().map(|k| (tr(host, k), false)).collect()
        } else if time {
            ["ticks", "seconds", "minutes"].iter().map(|k| (tr(host, &format!("generic.unit.{k}")), false)).collect()
        } else if self.batch {
            // `ScrollValueBehaviour.createBoard`: непереведённое слово, как в Create.
            vec![("Value".into(), false)]
        } else if self.strength {
            vec![(tr(host, "offroad.scroll_option.suspension_strength_label"), false)]
        } else {
            vec![("⟳".into(), true), ("⟲".into(), true)]
        };
        let title = match self.filter {
            Some(GAUGE_MAX) => tr(host, "factory_panel.target_amount"),
            Some(PRICE_MAX) | None => tr(host, self.title),
            Some(_) => tr(host, "logistics.filter.extracted_amount"),
        };
        let key = host.mapping("key.use").ok().flatten().map(|m| host.text_string(&m.label).unwrap_or_else(|_| m.label.plain())).unwrap_or_default();
        let tip = tr(host, "gui.value_settings.release_to_confirm").replace("%1$s", &key).replace("%s", &key);
        Spec { title, rows, max, step, icons: self.opts.map_or(&[], |s| s.icons), tip }
    }
}

fn shift_down(host: &dyn ClientHost) -> bool {
    host.is_key_down("key.keyboard.left.shift") || host.is_key_down("key.keyboard.right.shift")
}

pub fn screen_render(host: &dyn ClientHost, draw: &mut dyn DrawContext, mouse: [f32; 2]) {
    if !our_screen(host) {
        return;
    }
    let Some(board) = with(|u| u.board) else { return };
    let spec = board.spec(host);
    let options: Vec<String> = if spec.icons.is_empty() { Vec::new() } else { (0..=spec.max).map(|c| board.label(host, (0, c))).collect() };
    let mut layout = Layout::new(&spec, &options, |t| draw.text_width(t).round() as i32);
    let size = draw.size();
    let marks = shift_down(host);
    let now = std::time::Instant::now();
    let Some((board, ticks, sound)) = with(|u| {
        let b = u.board.as_mut()?;
        let first = b.layout.is_none();
        if first {
            b.cell = b.cell_of(b.start);
            layout.place(mouse, b.cell, size);
            b.layout = Some(layout);
            let at = layout.at(b.cell.0, b.cell.1);
            b.shift = [at[0] - mouse[0], at[1] - mouse[1]];
            b.opened = Some(now);
        }
        layout = b.layout?;
        let cell = layout.closest([mouse[0] + b.shift[0], mouse[1] + b.shift[1]], marks);
        let changed = first || cell != b.cell;
        b.cell = cell;
        b.value = b.value_of(cell);
        // `soundCoolDown`: не чаще раза в тик.
        let sound = changed && b.sound.is_none_or(|t| now.duration_since(t).as_millis() >= 50);
        if sound {
            b.sound = Some(now);
        }
        Some((*b, b.opened.map_or(0.0, |t| now.duration_since(t).as_secs_f32() * 20.0), sound))
    }) else {
        return;
    };
    if sound {
        let pitch = 1.15 + 0.35 * board.cell.1 as f32 / spec.max.max(1) as f32;
        let _ = host.play_local_sound(&mod_api::SoundPlay::ui("create:scroll_value").with_volume(0.25).with_pitch(pitch), 0);
    }
    crate::valueboard::render(draw, &spec, &layout, ticks, board.cell, &board.label(host, board.cell));
}

/// Кнопка мыши над доской: ПКМ отпущена или ЛКМ нажата — применить.
pub fn screen_button(host: &dyn ClientHost, button: i32, released: bool) -> bool {
    if !our_screen(host) {
        return false;
    }
    with(|u| match u.board.as_mut() {
        Some(b) if released && button == 1 => {
            b.apply = b.layout.is_some();
            true
        }
        Some(_) => true,
        None => false,
    })
}

pub fn screen_scroll(host: &dyn ClientHost, dy: f64, mouse: [f32; 2]) -> bool {
    if !our_screen(host) || dy == 0.0 {
        return false;
    }
    let marks = shift_down(host);
    with(|u| {
        let Some(b) = u.board.as_mut() else { return false };
        let Some(layout) = b.layout else { return true };
        b.cell.1 = layout.scrolled(b.cell.1, dy > 0.0, marks);
        b.value = b.value_of(b.cell);
        // Create ставит курсор на новое значение; здесь к нему сдвигается поправка.
        let at = layout.at(b.cell.0, b.cell.1);
        b.shift = [at[0] - mouse[0], at[1] - mouse[1]];
        true
    })
}

pub fn screen_closing(host: &dyn ClientHost) {
    // Escape — доска закрывается без изменений (с выбором её закрывает тик, уже без доски).
    let _ = host;
    with(|u| {
        if u.board.is_some_and(|b| !b.apply) {
            u.board = None;
        }
    });
}

// ───────────────────────── интерфейс поверх мира ─────────────────────────

fn tooltip(draw: &mut dyn DrawContext, at: [f32; 2], lines: &[(String, u32)]) {
    let w = lines.iter().map(|(t, _)| draw.text_width(t)).fold(0.0, f32::max);
    let h = lines.len() as f32 * 10.0;
    let (x, y) = (at[0], at[1]);
    draw.fill([x - 3.0, y - 3.0, w + 6.0, h + 4.0], 0xF0_100010);
    draw.fill_gradient([x - 3.0, y - 3.0, 1.0, h + 4.0], 0x50_5000FF, 0x50_28007F);
    draw.fill_gradient([x + w + 2.0, y - 3.0, 1.0, h + 4.0], 0x50_5000FF, 0x50_28007F);
    draw.fill([x - 3.0, y - 3.0, w + 6.0, 1.0], 0x50_5000FF);
    draw.fill([x - 3.0, y + h, w + 6.0, 1.0], 0x50_28007F);
    for (i, (t, c)) in lines.iter().enumerate() {
        draw.text(t, [x, y + i as f32 * 10.0], *c, true);
    }
}

/// Подсказка окошка (`ScrollValueRenderer`, `FilteringRenderer`: подпись и что делать).
fn box_tip(host: &dyn ClientHost, v: &ValueBox, block: &str) -> Vec<(String, u32)> {
    const TITLE: u32 = 0xFB_DC7D;
    const HINT: u32 = 0xFF_FFFF;
    if let Some(slot) = v.gauge {
        return crate::factory_ui::tip(host, v.real_pos(), slot);
    }
    let Some((_, countable, has)) = v.filter else {
        return vec![(tr(host, v.title), TITLE), (tr(host, "gui.value_settings.hold_to_edit"), HINT)];
    };
    let label = if block == crate::roller::ID {
        "contraptions.mechanical_roller.pave_material"
    } else if crate::shop::cloth(block) {
        "table_cloth.price_per_order"
    } else if block == crate::creative::CRATE {
        "logistics.creative_crate.supply"
    } else if block == crate::fluids::SMART {
        "logistics.fluid_filter"
    } else if matches!(block, crate::sawing::SAW | crate::processing::BASIN) {
        "logistics.recipe_filter"
    } else if block == crate::controls::ID {
        "contraptions.contoller.target"
    } else if block == crate::railway::operations::OBSERVER {
        "logistics.train_observer.cargo_filter"
    } else {
        "logistics.filter"
    };
    let tip = if has { "logistics.filter.click_to_replace" } else { "logistics.filter.click_to_set" };
    let mut l = vec![(tr(host, label), TITLE), (tr(host, tip), HINT)];
    if countable {
        l.push((tr(host, "logistics.filter.hold_to_set_amount"), HINT));
    }
    l
}

/// Подсказки: окошко значения (внизу экрана), клей и ручка сборщика (у прицела).
pub fn hud(host: &dyn ClientHost, draw: &mut dyn DrawContext, gui_hidden: bool) {
    if gui_hidden || host.mod_screen().is_some() || !host.playing() {
        return;
    }
    let size = draw.size();
    ghost_arrow(host, draw, size);
    let at = [size[0] / 2.0 + 12.0, size[1] / 2.0 + 8.0];
    if let Some((v, block)) = with(|u| Some((u.value_box.filter(|_| !u.copy_tip)?, kinetics::block_of(&u.aim.as_ref()?.state).to_owned()))) {
        let lines = box_tip(host, &v, &block);
        with(|u| u.hover.lines = lines);
    }
    with(|u| u.hover.render(draw));
    crate::assembler::client::hud(draw, 1.0);
    crate::api::hold::hud(draw);
    let lines: Vec<(String, u32)> = with(|u| {
        if let Some(e) = u.crafter_edge.as_ref().filter(|e| e.hit) {
            let hint = if e.linked { "logistics.crafter.click_to_separate" } else { "logistics.crafter.click_to_merge" };
            return vec![(tr(host, "logistics.crafter.connected"), 0xFF_FFFFFF), (tr(host, hint), 0xFF_A0A0A0)];
        }
        Vec::new()
    });
    if !lines.is_empty() {
        tooltip(draw, at, &lines);
        return;
    }
    // Инженерные очки (`GoggleOverlayRenderer`): под окошком значения подсказки нет.
    let aim = with(|u| if u.value_box.is_some() { None } else { u.aim.as_ref().map(|a| (crate::goggles::Target { body: a.body, pos: a.pos, real: a.real_pos(), state: a.state.clone() }, u.goggles, u.sneaking)) });
    let Some((target, goggles, sneaking)) = aim else {
        with(|u| u.stress_seen = None);
        return crate::goggles::hidden();
    };
    with(|u| {
        if !goggles || target.body != 0 || kinetics::block_of(&target.state) != crate::kinetic_milestones::GAUGE {
            u.stress_seen = None;
            return;
        }
        let reading = kinetics::client_net(0, target.pos).map(|(stress, cap, rpm)| [stress.to_bits(), cap.to_bits(), rpm.to_bits()]);
        let now = std::time::Instant::now();
        if u.stress_seen.is_none_or(|(pos, last, when)| pos != target.pos || last != reading || now.duration_since(when).as_secs() >= 2) {
            u.outbox.push(UiMsg::at(UI_STRESS_OBSERVED, target.pos));
            u.stress_seen = Some((target.pos, reading, now));
        }
    });
    crate::goggles::render(host, draw, &target, goggles, sneaking);
}

pub(crate) const GOGGLES: &str = "create:goggles";

/// `GogglesItem.isWearingGoggles`.
pub(crate) fn wears_goggles(host: &dyn ClientHost) -> bool {
    let head = host.local_player().and_then(|p| mod_api::LivingRef::new(p.entity()).equipment(host, mod_api::EquipmentSlot::Head));
    head.is_some_and(|s| crate::api::goggles::is_goggles(&s.item().id(host)))
}

/// `PlacementClient`: указатель у прицела поворачивается к месту, куда встанет блок.
struct Pointer {
    /// `animationTick`: 0–10.
    shown: i32,
    /// Градусы по часовой стрелке от направления вверх.
    angle: f32,
    tick: i64,
}

static POINTER: std::sync::Mutex<Pointer> = std::sync::Mutex::new(Pointer { shown: 0, angle: 0.0, tick: 0 });

impl Pointer {
    fn step(&mut self, goal: Option<f32>, placing: bool) {
        self.shown = if placing { (self.shown + 1).min(10) } else { (self.shown - 2).max(0) };
        if let Some(goal) = goal {
            if self.shown < 10 {
                self.angle = goal;
            } else {
                let turn = (goal - self.angle + 180.0).rem_euclid(360.0) - 180.0;
                self.angle = (self.angle + turn * 0.25).rem_euclid(360.0);
            }
        }
    }

    /// Кадр листа: по 22,5°.
    fn row(&self) -> f32 {
        (self.angle / 22.5).round().rem_euclid(16.0)
    }

    fn alpha(&self) -> f32 {
        (self.shown as f32 / 10.0).powi(2)
    }
}

/// `PlacementClient.onRenderCrosshairOverlay`, вид `TEXTURE`.
fn ghost_arrow(host: &dyn ClientHost, draw: &mut dyn DrawContext, size: [f32; 2]) {
    let to = with(|u| u.ghost.map(|g| (g.0, g.1)).or(u.sail.map(|g| (g.0, g.1))).or(u.pole.as_ref().map(|g| (g.0, g.1))).or(u.hint.as_ref().map(|g| (g.0, g.1))));
    let goal = to.and_then(|(body, q)| {
        let v = host.project(to_world(&frame(body)?, q.as_dvec3() + 0.5).to_array())?;
        let (x, y) = (v[0] * size[0], v[1] * size[1]);
        (x * x + y * y > 1e-4).then(|| x.atan2(y).to_degrees().rem_euclid(360.0))
    });
    let tick = host.clock().map_or(0, |k| k.game_time);
    let (row, alpha) = {
        let mut p = POINTER.lock().unwrap_or_else(|e| e.into_inner());
        for _ in 0..(tick - p.tick).clamp(0, 10) {
            p.step(goal, to.is_some());
        }
        p.tick = tick;
        (p.row(), p.alpha())
    };
    if alpha > 0.0 {
        // 12 × 0,75 в каждую сторону от прицела.
        let at = [size[0] / 2.0 - 9.0, size[1] / 2.0 - 9.0, 18.0, 18.0];
        draw.sprite("ponder:gui/placement_indicator", [0.0, row * 16.0, 16.0, 16.0], at, Some(((alpha * 255.0) as u32) << 24 | 0xFF_FFFF));
    }
}

#[cfg(test)]
#[test]
fn placement_pointer_fades_in_and_turns_the_short_way() {
    let mut p = Pointer { shown: 0, angle: 0.0, tick: 0 };
    p.step(Some(90.0), true);
    assert_eq!((p.shown, p.row()), (1, 4.0));
    (0..20).for_each(|_| p.step(Some(350.0), true));
    p.step(Some(10.0), true);
    assert!((p.angle - 355.0).abs() < 1.0, "{}", p.angle);
    assert_eq!(p.alpha(), 1.0);
    (0..5).for_each(|_| p.step(None, false));
    assert_eq!(p.alpha(), 0.0);
}

// ───────────────────────── геометрия в мире ─────────────────────────

fn line(from: DVec3, to: DVec3, color: u32, width: f32) -> WorldLine {
    WorldLine::new(from.to_array(), to.to_array(), color, width, WorldDepth::Tested)
}

fn box_lines(lo: DVec3, hi: DVec3, color: u32, width: f32, out: &mut Vec<WorldLine>) {
    let c = |x: bool, y: bool, z: bool| DVec3::new(if x { hi.x } else { lo.x }, if y { hi.y } else { lo.y }, if z { hi.z } else { lo.z });
    for i in 0..4 {
        let (a, b) = (i & 1 == 1, i & 2 == 2);
        out.push(line(c(false, a, b), c(true, a, b), color, width));
        out.push(line(c(a, false, b), c(a, true, b), color, width));
        out.push(line(c(a, b, false), c(a, b, true), color, width));
    }
}

fn box_quads(lo: DVec3, hi: DVec3, color: u32, out: &mut Vec<WorldQuad>) {
    let c = |x: bool, y: bool, z: bool| [if x { hi.x } else { lo.x }, if y { hi.y } else { lo.y }, if z { hi.z } else { lo.z }];
    let faces = [
        [c(false, false, false), c(true, false, false), c(true, false, true), c(false, false, true)],
        [c(false, true, false), c(false, true, true), c(true, true, true), c(true, true, false)],
        [c(false, false, false), c(false, true, false), c(true, true, false), c(true, false, false)],
        [c(false, false, true), c(true, false, true), c(true, true, true), c(false, true, true)],
        [c(false, false, false), c(false, false, true), c(false, true, true), c(false, true, false)],
        [c(true, false, false), c(true, true, false), c(true, true, true), c(true, false, true)],
    ];
    for f in faces {
        out.push(WorldQuad::new(f, color, WorldDepth::Tested));
    }
}

pub const SAIL_MODEL: &str = "create:block/white_sail";
pub const SAIL_FRAME_MODEL: &str = "create:block/sail_frame";

fn sail_block(frame: bool) -> &'static str {
    if frame { "create:sail_frame" } else { "create:white_sail" }
}

/// Куда встанет следующий парус рядом с парусом `pos` (ось паруса `axis`): соседняя клетка в
/// его плоскости со стороны, ближайшей к точке прицела `hit`, если она свободна
/// (`IPlacementHelper.orderedByDistanceExceptAxis`, catnip — MIT).
pub fn sail_offset(pos: IVec3, hit: DVec3, axis: usize, free: impl Fn(IVec3) -> bool) -> Option<IVec3> {
    let to_hit = hit - (pos.as_dvec3() + 0.5);
    let mut dirs: Vec<IVec3> = [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z].into_iter().filter(|d| d[axis] == 0).collect();
    dirs.sort_by(|a, b| a.as_dvec3().distance(to_hit).total_cmp(&b.as_dvec3().distance(to_hit)));
    dirs.into_iter().map(|d| pos + d).find(|q| free(*q))
}

pub(crate) mod ghost;

/// Модель-призрак в клетке `q` сетки `body` с поворотом блокстейта (x, y), мерцающая.
fn ghost_model(draw: &mut dyn WorldDrawContext, name: &str, camera: DVec3, model: mod_api::ModelRef, body: &(DVec3, [DVec3; 3]), q: IVec3, x: i32, y: i32) {
    if ghost::draw(draw,name,body,q,x,y,camera) { return; }
    let b = body.1;
    let m = kinetics::turn_matrix(x, y).map(|r| r.map(|v| v * ghost::SCALE));
    // Поворот вокруг середины клетки: t = c − M·c.
    let c = [0.5f32; 3];
    let t: Vec<f32> = (0..3).map(|i| c[i] - (0..3).map(|k| m[i][k] * c[k]).sum::<f32>()).collect();
    // Затем оси сетки тела (у мира — единичные): T = B·[M | t].
    let mut tr = [0.0f32; 12];
    for i in 0..3 {
        for j in 0..3 {
            tr[i * 4 + j] = (0..3).map(|k| b[k][i] as f32 * m[k][j]).sum();
        }
        tr[i * 4 + 3] = (0..3).map(|k| b[k][i] as f32 * t[k]).sum();
    }
    let inst = ModelInstance::new(to_world(body, q.as_dvec3()).to_array(), tr, ghost::now(), LightCoords::FULL_BRIGHT, Overlay::NONE);
    let _ = draw.draw_model_instances(model, &[inst]);
}

/// Призрак, окошко мотора, склеенные области и выделение клеем.
pub fn draw_world(host: &dyn ClientHost, draw: &mut dyn WorldDrawContext, camera: [f64; 3], game_time: i64, partial: f32) {
    let cam = DVec3::from_array(camera);
    let breath = ((game_time as f32 + partial) * 0.15).sin() * 0.5 + 0.5;
    let (ghost, value_box, glue, sail, glue_target) =
        with(|u| (u.ghost, u.value_box, u.glue.clone(), u.sail, u.glue_target));
    let pole = with(|u| u.pole.clone());
    crate::rope::draw_world(host, draw, partial);
    crate::wheel::draw_world(host, draw, partial);
    let mut lines = Vec::new();
    let mut quads = Vec::new();
    with(|u| {
        if let Some(e) = &u.crafter_edge {
            let (lo, hi) = (e.center - e.half, e.center + e.half);
            box_lines(lo, hi, if e.hit { 0xFF_FFFFFF } else { 0xFF_7F7F7F }, 2.5, &mut lines);
            if e.hit { box_quads(lo, hi, 0x30_FFFFFF, &mut quads); }
        }
    });

    if let Some((body, q, f, frame_)) = sail.and_then(|g| Some((frame(g.0)?, g.1, g.2, g.3))) {
        let (axis, sign) = kinetics::axis_sign(f);
        let (x, y) = kinetics::facing_turns_up(axis, sign);
        if let Some(model) = crate::create::model_ref(if frame_ { SAIL_FRAME_MODEL } else { SAIL_MODEL }) {
            ghost_model(draw, if frame_ { SAIL_FRAME_MODEL } else { SAIL_MODEL }, cam, model, &body, q, x, y);
        }
    }

    if let Some((body, q, state)) = pole.and_then(|g| Some((frame(g.0)?, g.1, g.2))) {
        let auger = crate::auger::ghost(kinetics::block_of(&state));
        let way = kinetics::prop(&state, "facing").and_then(kinetics::facing_axis).or_else(|| ["x", "y", "z"].iter().position(|a| auger.is_some() && kinetics::prop(&state, "axis") == Some(a)).map(|a| (a, 1)));
        if let Some((axis, sign)) = way {
            let (x, y) = kinetics::facing_turns_up(axis, sign);
            let roller = kinetics::block_of(&state) == crate::roller::ID;
            let (x, y) = if roller { (0, kinetics::horizontal_turn(axis, sign)) } else { (x, y) };
            let model = if let Some(m) = auger { m } else if roller { crate::roller::BASE } else if kinetics::block_of(&state) == "create:gantry_shaft" { "create:block/gantry_shaft/block_middle" } else { "create:block/piston_extension_pole" };
            if let Some(key) = crate::create::model_ref(model) {
                ghost_model(draw, model, cam, key, &body, q, x, y);
            }
        }
    }

    if let Some((body, q, model, x, y)) = with(|u| u.hint.clone()).and_then(|g| Some((frame(g.0)?, g.1, g.2, g.3, g.4))) {
        ghost::draw(draw, &model, &body, q, x, y, cam);
    }

    if let Some((body, q, n)) = ghost.and_then(|g| Some((frame(g.0)?, g.1, g.2))) {
        for (name, (x, y)) in kinetics::models(&n) {
            let Some(model) = crate::create::model_ref(name) else { continue };
            ghost_model(draw, name, cam, model, &body, q, x, y);
        }
    }

    // Окошки чисел и режимов рисует сам блок (`submit_box`), фильтров — рамка здесь.
    if let Some((v, fr)) = value_box.filter(|v| v.filter.is_some() || (v.body != 0 && kinetics::client_plot(v.body).is_none())).and_then(|v| Some((v, frame(v.body)?))) {
        let (c, du, dv) = if let Some([u, w]) = v.axes {
            let (u, w) = (DVec3::from_array(u), DVec3::from_array(w));
            let n = u.cross(w).normalize_or_zero();
            let c = DVec3::from_array(v.center);
            // Наружу от блока.
            let n = if n.dot(c - (v.pos.as_dvec3() + 0.5)) < 0.0 { -n } else { n };
            (c + n * 0.004, u, w)
        } else {
            let c = DVec3::from_array(v.center) + v.face.as_dvec3() * 0.004;
            let fa = (0..3).find(|&i| v.face[i] != 0).unwrap_or(0);
            let others: Vec<usize> = (0..3).filter(|&i| i != fa).collect();
            let mut du = DVec3::ZERO;
            du[others[0]] = 0.25;
            let mut dv = DVec3::ZERO;
            dv[others[1]] = 0.25;
            (c, du, dv)
        };
        let corners = [c - du - dv, c + du - dv, c + du + dv, c - du + dv].map(|p| to_world(&fr, p));
        for i in 0..4 {
            lines.push(line(corners[i], corners[(i + 1) % 4], 0xFF_FFFFFF, 2.0));
        }
    }

    let list: Vec<_> = if with(|u| u.holding_super_glue) { super_boxes(&glue).iter().map(|b| (b.lo, b.hi)).collect() } else { Vec::new() };
    crate::super_glue::select::draw(draw, cam, partial, &list, glue_target.map(|b| (b.lo, b.hi)));
    crate::honey::client::draw(draw, cam, partial);
    crate::spring::client::draw(draw, cam, partial);
    crate::merging_glue::client::draw(draw, cam, partial);
    crate::zipline::draw(draw, cam, partial);
    crate::create_outlines::draw_arm(draw, cam, partial);
    crate::chassisrange::draw(draw, cam, partial);
    crate::create_outlines::draw_boxes(draw, cam, partial);
    // Рамка выделения блока тела под прицелом (как ванильная: чёрная, 40 %).
    for (a, b) in crate::client::aim_outline_lines(f64::from(partial)) {
        lines.push(line(a, b, 0x66_000000, 2.0));
    }
    for (a, b) in crate::api::hold::outline(partial) {
        lines.push(line(DVec3::from_array(a), DVec3::from_array(b), 0x66_000000, 2.0));
    }
    if !quads.is_empty() {
        let _ = draw.quads(&quads);
    }
    crate::chainconv::draw_world(&mut lines);
    crate::frogport::draw_world(&mut lines);
    crate::stocklink::draw_world(&mut lines);
    crate::factory_ui::draw_world(host, &mut lines);
    crate::controller::draw_world(host, &mut lines);
    crate::simulated::typewriter::outline(host, &mut lines);
    crate::displaylink::draw_world(host, &mut lines);
    crate::railway::preview::draw(draw, cam, partial);
    crate::railway::train::relocate::draw(draw, cam, partial);
    crate::railway::device_hint::draw(draw);
    crate::railway::outline::drain(&mut lines);
    if !lines.is_empty() {
        let _ = draw.lines(&lines);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn board(f: impl FnOnce(&mut Board)) -> Board {
        let mut b = Board { amount: None, face: IVec3::ZERO, body: 0, pos: IVec3::ZERO, start: 0, value: 0, layout: None, shift: [0.0; 2], cell: (0, 0), opened: None, sound: None, title: "", apply: false, opts: None, batch: false, strength: false, diode: false, handle: false, filter: None, gauge: None };
        f(&mut b);
        b
    }

    /// Доска открывается на своём значении и возвращает его же.
    #[test]
    fn boards_keep_the_value_they_open_with() {
        let check = |b: Board, values: &[i32]| {
            for &v in values {
                assert_eq!(b.value_of(b.cell_of(v)), v);
                assert!(b.cell_of(v).1 <= b.range().0);
            }
        };
        check(board(|_| ()), &[-256, -1, 1, 256]);
        check(board(|b| b.handle = true), &[-180, 45, 180]);
        check(board(|b| b.batch = true), &[0, 64, 99]);
        let amount: &'static crate::api::values::Number = Box::leak(Box::new(crate::api::values::Amount { key: "", side_key: None, title: "", row: "", above: None, format: "", min: 5, max: crate::api::values::Limit::Fixed(500), step: 5, default: 500, clipboard: "", slot: |_, _, _| None }.into()));
        check(board(|b| b.amount = Some(amount)), &[5, 10, 250, 500]);
        assert_eq!(board(|b| b.amount = Some(amount)).value_of((0, 0)), 5);
        let signed: &'static crate::api::values::Number = Box::leak(Box::new(crate::api::values::Amount { key: "", side_key: None, title: "", row: "", above: Some(""), format: "", min: 1, max: crate::api::values::Limit::Fixed(50), step: 1, default: -10, clipboard: "", slot: |_, _, _| None }.into()));
        check(board(|b| b.amount = Some(signed)), &[-50, -10, -1, 1, 10, 50]);
        check(board(|b| b.strength = true), &[5, 180]);
        check(board(|b| b.diode = true), &[2, 160, 260]);
        check(board(|b| b.filter = Some(64)), &[1, 64, 101, 164]);
        check(board(|b| b.filter = Some(PRICE_MAX)), &[1, 100]);
        check(board(|b| b.filter = Some(GAUGE_MAX)), &[0, 100, 200]);
        check(board(|b| b.opts = Some(&crate::bearing::RANGE_SET)), &[0, 15]);
    }

    #[test]
    fn zero_becomes_the_smallest_allowed_value() {
        assert_eq!(board(|_| ()).value_of((0, 0)), -1);
        assert_eq!(board(|b| b.strength = true).value_of((0, 0)), STRENGTH_MIN);
        assert_eq!(board(|b| b.filter = Some(64)).value_of((1, 0)), 101);
        assert_eq!(board(|b| b.filter = Some(PRICE_MAX)).value_of((0, 0)), 1);
    }

    #[test]
    fn boxes_sit_where_create_puts_them() {
        assert_eq!(mode_slot("create:mechanical_bearing[facing=up]", IVec3::X), DVec3::new(0.96875, 0.375, 0.5));
        assert_eq!(mode_slot("create:rope_pulley[axis=x]", IVec3::Y), DVec3::new(0.5, 0.96875, 0.5));
        assert_eq!(mode_slot("create:cart_assembler", IVec3::X), DVec3::new(1.09375, 0.4375, 0.5));
        for set in ["create:mechanical_bearing", "create:windmill_bearing", "create:clockwork_bearing", "create:rope_pulley", "create:cart_assembler", "create:brass_tunnel"] {
            let set = crate::bearing::mode_set(set).unwrap();
            assert_eq!(set.icons.len(), set.values.len());
        }
    }
}
