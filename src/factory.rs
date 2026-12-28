//! Create (MIT) — FactoryPanelBlock, FactoryPanelBlockEntity, FactoryPanelBehaviour,
//! FactoryPanelBlockItem, FactoryPanelConnection, FactoryPanelPosition,
//! FactoryPanelSlotPositioning, FactoryPanelSupportBehaviour, FactoryPanelConfigurationPacket,
//! FactoryPanelConnectionPacket, FactoryPanelEffectPacket, FactoryPanelRenderer,
//! FactoryPanelModel, RequestPromise, RequestPromiseQueue, ValueBox.ItemValueBox (подпись
//! количества).
//!
//! Фабричный контроллер Create (`create:factory_gauge`): до четырёх панелей на одной грани.
//! Панель следит за количеством предмета в логистической сети (или в инвентаре упаковщика, к
//! которому прикреплена, — режим пополнителя) и, пока его меньше целевого, заказывает
//! ингредиенты с других панелей по адресу рецепта (или сам предмет для пополнения).
//!
//! Данные — в блок-сущности, как у Create: по ключу ячейки (`top_left` …) и `Restocker`.
//! Horizon не умеет форму блока из блок-сущности, поэтому какие ячейки заняты, дублируется в
//! свойствах состояния `top_left`/`top_right`/`bottom_left`/`bottom_right` (форма и рамка
//! выделения из них). Модели панелей, лампочек и стрелок — из jar Create.

use crate::cfg;
use super::*;
use crate::summary::{same, with_count};
use crate::{kinetics, transport};
use mod_api::{BlockEntityPart, BlockEntitySubmitEvent, BlockEntityTickEvent, BlockEntityTickReply, BlockEntityTicksEvent, BlockPart, ClientHost, Compound, InteractionResult, ItemStack, PayloadCodec, Tag, Text};
use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};

pub(crate) const GAUGE: &str = "create:factory_gauge";
const BE_TYPE: &str = "create:factory_panel";
/// `PanelSlot`: имя и смещения (x, y).
pub(crate) const SLOTS: [(&str, i32, i32); 4] = [("top_left", 1, 1), ("top_right", 0, 1), ("bottom_left", 1, 0), ("bottom_right", 0, 0)];
/// `FactoryPanelBehaviour.setLazyTickRate(40)`, `SmartBlockEntity` — 10.
const PANEL_LAZY: u64 = 40;
const BE_LAZY: u64 = 10;

pub(crate) const PANEL: &str = "create:block/factory_gauge/panel";
pub(crate) const PANEL_BULB: &str = "create:block/factory_gauge/panel_with_bulb";
pub(crate) const PANEL_RESTOCKER: &str = "create:block/factory_gauge/panel_restocker";
pub(crate) const PANEL_RESTOCKER_BULB: &str = "create:block/factory_gauge/panel_restocker_with_bulb";
pub(crate) const LIGHT: &str = "create:block/factory_gauge/bulb_light";
pub(crate) const RED_LIGHT: &str = "create:block/factory_gauge/bulb_red";

fn get<'a>(c: &'a Compound, k: &str) -> Option<&'a Tag> {
    c.get(&k.into())
}
fn int(c: &Compound, k: &str) -> i32 {
    match get(c, k) {
        Some(Tag::Int(v)) => *v,
        Some(Tag::Byte(v)) => *v as i32,
        Some(Tag::Short(v)) => *v as i32,
        Some(Tag::Long(v)) => *v as i32,
        _ => 0,
    }
}
fn boolean(c: &Compound, k: &str) -> bool {
    int(c, k) != 0
}
fn string(c: &Compound, k: &str) -> String {
    match get(c, k) {
        Some(Tag::String(s)) => s.to_string_lossy(),
        _ => String::new(),
    }
}

// ───────────────────────── геометрия ─────────────────────────

/// `VecHelper.rotate`.
pub(crate) fn rotate(v: DVec3, deg: f64, axis: usize) -> DVec3 {
    if deg == 0.0 {
        return v;
    }
    let (s, c) = deg.to_radians().sin_cos();
    match axis {
        0 => DVec3::new(v.x, v.y * c - v.z * s, v.z * c + v.y * s),
        1 => DVec3::new(v.x * c + v.z * s, v.y, v.z * c - v.x * s),
        _ => DVec3::new(v.x * c - v.y * s, v.y * c + v.x * s, v.z),
    }
}
fn rotate_c(v: DVec3, deg: f64, axis: usize) -> DVec3 {
    rotate(v - 0.5, deg, axis) + 0.5
}

/// `FactoryPanelBlock.getXRot`, в градусах.
pub(crate) fn x_rot(state: &str) -> f64 {
    match kinetics::prop(state, "face") {
        Some("ceiling") => 90.0,
        Some("wall") => 0.0,
        _ => -90.0,
    }
}
fn facing_dir(state: &str) -> IVec3 {
    match kinetics::prop(state, "facing") {
        Some("north") => IVec3::NEG_Z,
        Some("east") => IVec3::X,
        Some("west") => IVec3::NEG_X,
        _ => IVec3::Z,
    }
}
/// `FactoryPanelBlock.getYRot`, в градусах.
pub(crate) fn y_rot(state: &str) -> f64 {
    (if kinetics::prop(state, "face") == Some("ceiling") { 180.0 } else { 0.0 }) + transport::horizontal_angle(facing_dir(state)) as f64
}
/// `getConnectedDirection`: от опоры наружу.
pub(crate) fn connected(state: &str) -> IVec3 {
    crate::stocklink::connected(state)
}
/// `VecHelper.axisAlingedPlaneOf`.
pub(crate) fn plane(d: IVec3) -> DVec3 {
    DVec3::new((d.x == 0) as i32 as f64, (d.y == 0) as i32 as f64, (d.z == 0) as i32 as f64)
}

/// Точка ячейки на высоте `y` над опорой, в координатах блока.
fn slot_point(state: &str, slot: usize, y: f64) -> DVec3 {
    let (_, sx, sy) = SLOTS[slot];
    let v = DVec3::new(0.25 + sx as f64 * 0.5, y, 0.25 + sy as f64 * 0.5);
    let v = rotate_c(v, 180.0, 1);
    let v = rotate_c(v, x_rot(state) + 90.0, 0);
    rotate_c(v, y_rot(state), 1)
}

/// `FactoryPanelSlotPositioning.getCenterOfSlot`.
pub(crate) fn slot_center(state: &str, slot: usize) -> DVec3 {
    slot_point(state, slot, 1.5 / 16.0)
}

/// `FactoryPanelBlock.getTargetedSlot`.
pub(crate) fn targeted_slot(pos: IVec3, state: &str, point: DVec3) -> usize {
    let local = point - pos.as_dvec3();
    let mut best = (f64::MAX, 2);
    for i in 0..4 {
        let d = slot_point(state, i, 0.0).distance_squared(local);
        if d <= best.0 {
            best = (d, i);
        }
    }
    best.1
}

/// Клиент: окошко панели под точкой `point` (`FactoryPanelSlotPositioning.testHit`): ячейка,
/// середина окошка и две его полуоси (квадрат 0.5 на плоскости панели).
pub(crate) fn value_box(state: &str, pos: IVec3, point: [f64; 3]) -> Option<(usize, [f64; 3], [[f64; 3]; 2])> {
    if kinetics::block_of(state) != GAUGE {
        return None;
    }
    let local = DVec3::from_array(point) - pos.as_dvec3();
    let slot = (0..4).find(|&i| local.distance(slot_center(state, i)) < 0.25)?;
    if kinetics::prop(state, SLOTS[slot].0) != Some("true") {
        return None;
    }
    let p = plane(connected(state));
    let axes: Vec<DVec3> = [DVec3::X, DVec3::Y, DVec3::Z].into_iter().filter(|a| a.dot(p) > 0.5).map(|a| a * 0.25).collect();
    Some((slot, (pos.as_dvec3() + slot_center(state, slot)).to_array(), [axes[0].to_array(), axes[1].to_array()]))
}

// ───────────────────────── данные ─────────────────────────

/// `FactoryPanelPosition`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct PPos {
    pub pos: IVec3,
    pub slot: usize,
}

impl PPos {
    fn tag(&self) -> Tag {
        let mut c = Compound::new();
        c.insert("pos".into(), Tag::IntArray(vec![self.pos.x, self.pos.y, self.pos.z]));
        c.insert("slot".into(), Tag::String(SLOTS[self.slot].0.into()));
        Tag::Compound(c)
    }
    fn read(t: Option<&Tag>) -> Option<Self> {
        let Some(Tag::Compound(c)) = t else { return None };
        let pos = match get(c, "pos") {
            Some(Tag::IntArray(v)) if v.len() == 3 => IVec3::new(v[0], v[1], v[2]),
            _ => return None,
        };
        let name = string(c, "slot");
        let slot = SLOTS.iter().position(|s| s.0 == name)?;
        Some(PPos { pos, slot })
    }
}

/// `FactoryPanelConnection`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Conn {
    pub from: PPos,
    pub amount: i32,
    pub bend: i32,
}

impl Conn {
    fn tag(&self) -> Tag {
        let mut c = Compound::new();
        c.insert("position".into(), self.from.tag());
        c.insert("amount".into(), Tag::Int(self.amount));
        c.insert("arrow_bending".into(), Tag::Int(self.bend));
        Tag::Compound(c)
    }
    fn read(t: &Tag) -> Option<Self> {
        let Tag::Compound(c) = t else { return None };
        Some(Conn { from: PPos::read(get(c, "position"))?, amount: int(c, "amount"), bend: int(c, "arrow_bending") })
    }
}

/// `RequestPromise` / `RequestPromiseQueue`: обещанные предметы и сколько тиков они ждут.
#[derive(Clone, Default, Debug)]
pub(crate) struct Promises {
    pub list: Vec<(ItemStack, i32, i32)>,
}

impl Promises {
    pub(crate) fn add(&mut self, stack: &ItemStack, count: i32) {
        self.list.push((with_count(stack, 1), count, 0));
    }
    /// `getTotalPromisedAndRemoveExpired`.
    pub(crate) fn total_and_remove_expired(&mut self, stack: &ItemStack, expiry: i32) -> (i32, bool) {
        let mut total = 0;
        let mut changed = false;
        self.list.retain(|(s, n, t)| {
            if !same(s, stack) {
                return true;
            }
            if expiry != -1 && *t >= expiry {
                changed = true;
                return false;
            }
            total += *n;
            true
        });
        (total, changed)
    }
    /// `forceClear`.
    pub(crate) fn force_clear(&mut self, stack: &ItemStack) -> bool {
        let before = self.list.len();
        self.list.retain(|(s, _, _)| !same(s, stack));
        before != self.list.len()
    }
    /// `itemEnteredSystem`.
    pub(crate) fn item_entered(&mut self, stack: &ItemStack, mut amount: i32) -> bool {
        let mut changed = false;
        let mut i = 0;
        while i < self.list.len() && amount > 0 {
            if !same(&self.list[i].0, stack) {
                i += 1;
                continue;
            }
            let sub = amount.min(self.list[i].1);
            amount -= sub;
            self.list[i].1 -= sub;
            if self.list[i].1 <= 0 {
                self.list.remove(i);
                changed = true;
            } else {
                i += 1;
            }
        }
        changed
    }
    pub(crate) fn tick(&mut self) {
        for p in &mut self.list {
            p.2 += 1;
        }
    }
    pub(crate) fn is_empty(&self) -> bool {
        self.list.is_empty()
    }
    /// `write`: `{List: [{ticks_existed, promised_stack: {item_stack, count}}]}`.
    pub(crate) fn tag(&self, host: &dyn Host) -> Tag {
        let list: Vec<Tag> = self
            .list
            .iter()
            .map(|(s, n, t)| {
                let mut big = Compound::new();
                big.insert("item_stack".into(), Tag::Compound(s.to_nbt(host).unwrap_or_default()));
                big.insert("count".into(), Tag::Int(*n));
                let mut c = Compound::new();
                c.insert("ticks_existed".into(), Tag::Int(*t));
                c.insert("promised_stack".into(), Tag::Compound(big));
                Tag::Compound(c)
            })
            .collect();
        let mut c = Compound::new();
        c.insert("List".into(), Tag::List(list));
        Tag::Compound(c)
    }
    pub(crate) fn read(host: &dyn Host, t: Option<&Tag>) -> Self {
        let mut out = Promises::default();
        let Some(Tag::Compound(c)) = t else { return out };
        let Some(Tag::List(l)) = get(c, "List") else { return out };
        for e in l {
            let Tag::Compound(e) = e else { continue };
            let Some(Tag::Compound(big)) = get(e, "promised_stack") else { continue };
            let Some(Tag::Compound(s)) = get(big, "item_stack") else { continue };
            let Some(stack) = ItemStack::from_nbt(host, s) else { continue };
            out.list.push((stack, int(big, "count"), int(e, "ticks_existed")));
        }
        out
    }
}

/// Одна панель (`FactoryPanelBehaviour`).
#[derive(Clone, Debug)]
pub(crate) struct Panel {
    pub filter: Option<ItemStack>,
    pub count: i32,
    pub up_to: bool,
    pub freq: u128,
    pub address: String,
    pub output: i32,
    pub promise_interval: i32,
    pub targeting: Vec<PPos>,
    pub targeted_by: Vec<Conn>,
    pub links: Vec<Conn>,
    pub craft: Vec<Option<ItemStack>>,
    pub timer: i32,
    pub last_level: i32,
    pub last_promised: i32,
    pub last_unloaded: i32,
    pub satisfied: bool,
    pub promised_satisfied: bool,
    pub waiting: bool,
    pub redstone: bool,
    /// `forceClearPromises`.
    pub force_clear: bool,
}

impl Panel {
    pub(crate) fn new(freq: u128) -> Self {
        Panel {
            filter: None,
            count: 0,
            up_to: true,
            freq,
            address: String::new(),
            output: 1,
            promise_interval: -1,
            targeting: Vec::new(),
            targeted_by: Vec::new(),
            links: Vec::new(),
            craft: Vec::new(),
            timer: 0,
            last_level: 0,
            last_promised: 0,
            last_unloaded: 0,
            satisfied: false,
            promised_satisfied: false,
            waiting: false,
            redstone: false,
            force_clear: false,
        }
    }

    fn read(host: &dyn Host, c: &Compound) -> Self {
        let filter = match get(c, "Filter") {
            Some(Tag::Compound(f)) if !f.is_empty() => ItemStack::from_nbt(host, f),
            _ => None,
        };
        let list = |k: &str| match get(c, k) {
            Some(Tag::List(l)) => l.iter().filter_map(Conn::read).collect(),
            _ => Vec::new(),
        };
        let targeting = match get(c, "Targeting") {
            Some(Tag::List(l)) => l.iter().filter_map(|t| PPos::read(Some(t))).collect(),
            _ => Vec::new(),
        };
        let craft = match get(c, "Craft") {
            Some(Tag::List(l)) => l
                .iter()
                .map(|t| match t {
                    Tag::Compound(s) if !s.is_empty() => ItemStack::from_nbt(host, s),
                    _ => None,
                })
                .collect(),
            _ => Vec::new(),
        };
        Panel {
            filter,
            count: int(c, "FilterAmount"),
            up_to: boolean(c, "UpTo"),
            freq: crate::stocklink::uuid_from(get(c, "Freq")).unwrap_or(0),
            address: string(c, "RecipeAddress"),
            output: int(c, "RecipeOutput"),
            promise_interval: int(c, "PromiseClearingInterval"),
            targeting,
            targeted_by: list("TargetedBy"),
            links: list("TargetedByLinks"),
            craft,
            timer: int(c, "Timer"),
            last_level: int(c, "LastLevel"),
            last_promised: int(c, "LastPromised"),
            last_unloaded: int(c, "LastUnloadedLinks"),
            satisfied: boolean(c, "Satisfied"),
            promised_satisfied: boolean(c, "PromisedSatisfied"),
            waiting: boolean(c, "Waiting"),
            redstone: boolean(c, "RedstonePowered"),
            force_clear: boolean(c, "PbForceClear"),
        }
    }

    fn write(&self, host: &dyn Host) -> Compound {
        let mut c = Compound::new();
        let mut put = |k: &str, t: Tag| {
            c.insert(k.into(), t);
        };
        put("Filter", Tag::Compound(self.filter.as_ref().and_then(|f| f.to_nbt(host)).unwrap_or_default()));
        put("UpTo", Tag::Byte(self.up_to as i8));
        put("FilterAmount", Tag::Int(self.count));
        put("Freq", crate::stocklink::uuid_tag(self.freq));
        put("RecipeAddress", Tag::String(self.address.as_str().into()));
        put("RecipeOutput", Tag::Int(self.output));
        put("PromiseClearingInterval", Tag::Int(self.promise_interval));
        put("Timer", Tag::Int(self.timer));
        put("LastLevel", Tag::Int(self.last_level));
        put("LastPromised", Tag::Int(self.last_promised));
        put("LastUnloadedLinks", Tag::Int(self.last_unloaded));
        put("Satisfied", Tag::Byte(self.satisfied as i8));
        put("PromisedSatisfied", Tag::Byte(self.promised_satisfied as i8));
        put("Waiting", Tag::Byte(self.waiting as i8));
        put("RedstonePowered", Tag::Byte(self.redstone as i8));
        put("Targeting", Tag::List(self.targeting.iter().map(PPos::tag).collect()));
        put("TargetedBy", Tag::List(self.targeted_by.iter().map(Conn::tag).collect()));
        put("TargetedByLinks", Tag::List(self.links.iter().map(Conn::tag).collect()));
        put("Craft", Tag::List(self.craft.iter().map(|s| Tag::Compound(s.as_ref().and_then(|s| s.to_nbt(host)).unwrap_or_default())).collect()));
        if self.force_clear {
            put("PbForceClear", Tag::Byte(1));
        }
        c
    }

    pub(crate) fn demand(&self, host: &dyn Host) -> i32 {
        let max = self.filter.as_ref().map_or(64, |f| crate::filters::max_stack(host, f) as i32);
        self.count * if self.up_to { 1 } else { max }
    }

    /// `isMissingAddress`.
    pub(crate) fn missing_address(&self, restocker: bool) -> bool {
        (!self.targeted_by.is_empty() || restocker) && self.count != 0 && self.address.trim().is_empty()
    }

    /// `getIngredientStatusColor`.
    pub(crate) fn ingredient_color(&self, restocker: bool) -> u32 {
        if self.count == 0 || self.missing_address(restocker) || self.redstone {
            0x888898
        } else if self.waiting {
            0x5B3B3B
        } else if self.satisfied {
            0x9EFF7F
        } else if self.promised_satisfied {
            0x22AFAF
        } else {
            0x3D6EBD
        }
    }

    /// `getPromiseExpiryTimeInTicks`.
    fn expiry(&self) -> i32 {
        match self.promise_interval {
            -1 => -1,
            0 => 20 * 30,
            n => n * 20 * 60,
        }
    }
}

/// Блок-сущность (`FactoryPanelBlockEntity`).
#[derive(Clone, Debug, Default)]
pub(crate) struct Gauge {
    pub restocker: bool,
    pub panels: [Option<Panel>; 4],
}

impl Gauge {
    pub(crate) fn read(host: &dyn Host, c: &Compound) -> Self {
        let mut g = Gauge { restocker: boolean(c, "Restocker"), panels: Default::default() };
        for (i, (name, _, _)) in SLOTS.iter().enumerate() {
            // `merge_data` сливает вложенные данные и не стирает снятую панель: ячейку
            // без панели помечает `PbActive` = 0.
            if let Some(Tag::Compound(p)) = get(c, name)
                && !p.is_empty()
                && !matches!(get(p, "PbActive"), Some(Tag::Byte(0)))
            {
                g.panels[i] = Some(Panel::read(host, p));
            }
        }
        g
    }
    fn write_into(&self, host: &dyn Host, c: &mut Compound) {
        c.insert("Restocker".into(), Tag::Byte(self.restocker as i8));
        for (i, (name, _, _)) in SLOTS.iter().enumerate() {
            let mut t = self.panels[i].as_ref().map(|p| p.write(host)).unwrap_or_default();
            t.insert("PbActive".into(), Tag::Byte(self.panels[i].is_some() as i8));
            c.insert((*name).into(), Tag::Compound(t));
        }
    }
    pub(crate) fn active(&self) -> usize {
        self.panels.iter().flatten().count()
    }
}

/// Клиент и сервер: контроллер в клетке `pos` (данные блок-сущности).
pub(crate) fn gauge_at(host: &dyn Host, level: LevelRef, pos: IVec3) -> Option<Gauge> {
    let s = transport::state_at(host, level, pos);
    if kinetics::block_of(&s) != GAUGE {
        return None;
    }
    let data = host.block_entity(level, pos.to_array())?.data(host)?;
    Some(Gauge::read(host, &data))
}

/// `FactoryPanelBehaviour.at`: активная панель.
pub(crate) fn panel_at(host: &dyn Host, level: LevelRef, p: PPos) -> Option<Panel> {
    if !level.is_loaded(host, p.pos.to_array()) {
        return None;
    }
    gauge_at(host, level, p.pos)?.panels[p.slot].clone()
}

/// Записать контроллер (не из его собственного тика) и разослать клиентам.
fn save(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, g: &Gauge) {
    let Some(be) = host.block_entity(level, pos.to_array()) else { return };
    let mut c = Compound::new();
    g.write_into(&*host, &mut c);
    let _ = be.merge_data(host, c);
    host.block_entity_sync(pos.to_array());
}

/// Изменить панели контроллера `pos` (вне его тика). Если он тикает прямо сейчас, изменение
/// ждёт его следующего тика (`PENDING`).
fn edit(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, f: impl FnOnce(&mut Gauge)) {
    let Some(mut g) = gauge_at(&*host, level, pos) else { return };
    f(&mut g);
    save(host, level, pos, &g);
    sync_state(host, level, pos, &g);
}

/// Свойства ячеек в состоянии блока — по активным панелям.
fn sync_state(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, g: &Gauge) {
    let s = transport::state_at(&*host, level, pos);
    if kinetics::block_of(&s) != GAUGE {
        return;
    }
    let mut new = s.clone();
    for (i, (name, _, _)) in SLOTS.iter().enumerate() {
        new = crate::plotsrv::with_prop(&new, name, if g.panels[i].is_some() { "true" } else { "false" });
    }
    if new != s
        && let Some(id) = host.block_state_id(&new)
    {
        let _ = level.set_block(host, pos.to_array(), id, mod_api::BlockUpdateFlags::CLIENTS);
    }
}

// ───────────────────────── сервер: общее состояние ─────────────────────────

#[derive(Default)]
struct Server {
    /// `restockerPromises` панелей-пополнителей: (измерение, клетка, ячейка).
    restock: HashMap<(String, IVec3, usize), Promises>,
    /// Загружены ли обещания контроллера из его данных.
    loaded: HashSet<(String, IVec3)>,
    /// Изменились обещания пополнителя — записать в тике.
    dirty: HashSet<(String, IVec3)>,
    /// Точка клика при установке (`setPlacedBy` берёт ячейку по взгляду).
    placed_hit: HashMap<IVec3, DVec3>,
    /// Ячейки, которым редстоун-связь велела проверить сигнал (`notifyPanels`).
    notify: HashSet<(String, IVec3, usize)>,
    effects: Vec<(String, GaugeEffect)>,
    tick: u64,
}

static SERVER: Mutex<Option<Server>> = Mutex::new(None);

fn server<R>(f: impl FnOnce(&mut Server) -> R) -> R {
    let mut g = SERVER.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Server::default))
}

pub(crate) fn clear_server() {
    *SERVER.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// Сервер → клиент: `FactoryPanelEffectPacket`.
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct GaugeEffect {
    pub fx: i32,
    pub fy: i32,
    pub fz: i32,
    pub fslot: i32,
    pub tx: i32,
    pub ty: i32,
    pub tz: i32,
    pub tslot: i32,
    pub success: bool,
}

pub(crate) static TO_CLIENT: OnceLock<mod_api::ToClient<GaugeEffect>> = OnceLock::new();

fn send_effect(dim: &str, from: PPos, to: PPos, success: bool) {
    let e = GaugeEffect {
        fx: from.pos.x,
        fy: from.pos.y,
        fz: from.pos.z,
        fslot: from.slot as i32,
        tx: to.pos.x,
        ty: to.pos.y,
        tz: to.pos.z,
        tslot: to.slot as i32,
        success,
    };
    server(|s| s.effects.push((dim.to_owned(), e)));
}

/// Тик сервера: эффекты (`sendToClientsAround(…, 64, …)`).
/// Часы: раз за тик сервера (`server_tick` зовут в тике каждого измерения).
pub(crate) fn advance() {
    server(|s| s.tick += 1);
}

pub(crate) fn server_tick(host: &mut dyn ServerHost) {
    let effects = server(|s| {
        std::mem::take(&mut s.effects)
    });
    let Some(tok) = TO_CLIENT.get() else { return };
    for (dim, e) in effects {
        let at = crate::plot::seen_center(IVec3::new(e.tx as i32, e.ty as i32, e.tz as i32));
        for p in host.players().server_players() {
            let Some(level) = p.entity().level(&*host) else { continue };
            if level.dimension().id(&*host).as_deref() != Some(dim.as_str()) {
                continue;
            }
            if p.entity().position(&*host).is_some_and(|q| DVec3::from_array(q).distance(at) <= 64.0) {
                let _ = tok.send(host, p, &e);
            }
        }
    }
}

/// Редстоун-связь сообщает панели о смене сигнала (`FactoryPanelSupportBehaviour.notifyPanels`).
pub(crate) fn notify_panel(dim: &str, p: PPos) {
    server(|s| s.notify.insert((dim.to_owned(), p.pos, p.slot)));
}

/// `PackagerBlockEntity.submitNewArrivals`: в пополнитель на упаковщике пришли предметы.
pub(crate) fn restock_arrived(dim: &str, gauge: IVec3, stack: &ItemStack, amount: i32) {
    server(|s| {
        for slot in 0..4 {
            let key = (dim.to_owned(), gauge, slot);
            if let Some(q) = s.restock.get_mut(&key)
                && q.item_entered(stack, amount)
            {
                s.dirty.insert((dim.to_owned(), gauge));
            }
        }
    });
}

fn restock_queue<R>(dim: &str, pos: IVec3, slot: usize, f: impl FnOnce(&mut Promises) -> R) -> R {
    server(|s| {
        let r = f(s.restock.entry((dim.to_owned(), pos, slot)).or_default());
        s.dirty.insert((dim.to_owned(), pos));
        r
    })
}

/// `getRestockedPackager`: упаковщик (не переупаковщик) за опорой.
pub(crate) fn restocked_packager(host: &dyn Host, level: LevelRef, pos: IVec3, state: &str, restocker: bool) -> Option<IVec3> {
    if !restocker {
        return None;
    }
    let p = pos - connected(state);
    if !level.is_loaded(host, p.to_array()) {
        return None;
    }
    (kinetics::block_of(&transport::state_at(host, level, p)) == crate::packager::PACKAGER).then_some(p)
}

/// Контекст тика панели.
struct Ctx<'a> {
    dim: &'a str,
    level: LevelRef,
    pos: IVec3,
    state: &'a str,
    restocker: bool,
}

impl Ctx<'_> {
    fn packager(&self, host: &dyn Host) -> Option<IVec3> {
        restocked_packager(host, self.level, self.pos, self.state, self.restocker)
    }

    /// `getUnloadedLinks`.
    fn unloaded(&self, host: &dyn Host, p: &Panel) -> i32 {
        if self.restocker {
            return self.packager(host).is_none() as i32;
        }
        crate::stocklink::unloaded_link_count(p.freq) as i32
    }

    /// `getLevelInStorage`.
    fn level_in_storage(&self, host: &mut dyn ServerHost, p: &Panel) -> i32 {
        let Some(f) = &p.filter else { return 0 };
        if self.restocker {
            return match self.packager(&*host) {
                Some(pk) => crate::packager::available_items(host, self.level, pk).count_of(f),
                None => 0,
            };
        }
        crate::stocklink::summary_of_network(host, p.freq, false).count_of(f)
    }

    /// `getPromised` (со сбросом по `forceClearPromises` и сроку).
    fn promised(&self, slot: usize, p: &mut Panel) -> i32 {
        let Some(item) = p.filter.clone() else { return 0 };
        let force = std::mem::take(&mut p.force_clear);
        if force {
            p.timer = cfg::FACTORY_GAUGE_TIMER.get() / 2;
        }
        let expiry = p.expiry();
        if self.restocker {
            return restock_queue(self.dim, self.pos, slot, |q| {
                if force {
                    q.force_clear(&item);
                }
                q.total_and_remove_expired(&item, expiry).0
            });
        }
        crate::stocklink::with_promises(p.freq, |q| {
            let mut changed = false;
            if force {
                changed |= q.force_clear(&item);
            }
            let (n, c) = q.total_and_remove_expired(&item, expiry);
            (n, changed | c)
        })
        .unwrap_or(0)
    }
}

/// `tickStorageMonitor`. true — данные изменились (`sendData`).
fn tick_storage_monitor(host: &mut dyn ServerHost, ctx: &Ctx, slot: usize, p: &mut Panel) -> bool {
    let unloaded = ctx.unloaded(&*host, p);
    if !ctx.restocker && unloaded == 0 && p.last_unloaded != 0 {
        crate::stocklink::invalidate_summary(p.freq);
    }
    let in_storage = ctx.level_in_storage(host, p);
    let promised = ctx.promised(slot, p);
    let demand = p.demand(&*host);
    let should_satisfy = p.filter.is_none() || in_storage >= demand;
    let should_promise = p.filter.is_none() || in_storage + promised >= demand;
    let should_wait = unloaded > 0;
    if p.last_level == in_storage
        && p.last_promised == promised
        && p.last_unloaded == unloaded
        && p.satisfied == should_satisfy
        && p.promised_satisfied == should_promise
        && p.waiting == should_wait
    {
        return false;
    }
    if !p.satisfied && should_satisfy && demand > 0 {
        let at = (ctx.pos.as_dvec3() + 0.5).to_array();
        crate::sounds::play(host, ctx.level, "create:confirm", at, mod_api::SoundSource::Blocks, 0.075, 1.0);
        crate::sounds::play(host, ctx.level, "create:confirm_2", at, mod_api::SoundSource::Blocks, 0.125, 0.575);
    }
    p.last_level = in_storage;
    p.satisfied = should_satisfy;
    p.last_promised = promised;
    p.promised_satisfied = should_promise;
    p.last_unloaded = unloaded;
    p.waiting = should_wait;
    // `notifyRedstoneOutputs`: передатчики информации обновляют цель.
    for c in &p.links {
        crate::displaylink::notify_link(&*host, ctx.dim, ctx.level, c.from.pos);
    }
    true
}

/// `tickRequests`.
/// Отвечает, отправлен ли заказ.
fn tick_requests(host: &mut dyn ServerHost, ctx: &Ctx, slot: usize, me: &Gauge, p: &mut Panel) -> bool {
    if p.targeted_by.is_empty() && !ctx.restocker {
        return false;
    }
    if ctx.restocker {
        restock_queue(ctx.dim, ctx.pos, slot, |q| q.tick());
    }
    if p.satisfied || p.promised_satisfied || p.waiting || p.redstone {
        return false;
    }
    if p.timer > 0 {
        p.timer = p.timer.min(cfg::FACTORY_GAUGE_TIMER.get()) - 1;
        return false;
    }
    p.timer = cfg::FACTORY_GAUGE_TIMER.get();
    if p.address.trim().is_empty() {
        return false;
    }
    let here = PPos { pos: ctx.pos, slot };
    if ctx.restocker {
        try_restock(host, ctx, slot, p);
        return false;
    }
    // Ингредиенты по сетям и предметам (`ItemStackConnections`).
    struct Group {
        item: Option<ItemStack>,
        total: i32,
        from: Vec<PPos>,
    }
    let mut nets: Vec<(u128, Vec<Group>)> = Vec::new();
    for c in &p.targeted_by {
        let source = if c.from.pos == ctx.pos { me.panels[c.from.slot].clone() } else { panel_at(&*host, ctx.level, c.from) };
        let Some(source) = source else { return false };
        let groups = match nets.iter().position(|(n, _)| *n == source.freq) {
            Some(i) => &mut nets[i].1,
            None => {
                nets.push((source.freq, Vec::new()));
                &mut nets.last_mut().unwrap().1
            }
        };
        let found = groups.iter().position(|g| match (&g.item, &source.filter) {
            (Some(a), Some(b)) => same(a, b),
            (None, None) => true,
            _ => false,
        });
        let g = match found {
            Some(i) => &mut groups[i],
            None => {
                groups.push(Group { item: source.filter.clone(), total: 0, from: Vec::new() });
                groups.last_mut().unwrap()
            }
        };
        g.from.push(c.from);
        g.total += c.amount;
    }
    let mut failed = false;
    let mut to_request: Vec<(u128, Vec<(ItemStack, i32)>)> = Vec::new();
    for (net, groups) in &nets {
        let summary = crate::stocklink::summary_of_network(host, *net, true);
        for g in groups {
            let ok = g.total != 0 && g.item.as_ref().is_some_and(|i| summary.count_of(i) >= g.total);
            for f in &g.from {
                send_effect(ctx.dim, *f, here, ok);
            }
            if !ok {
                failed = true;
                continue;
            }
            let item = g.item.clone().unwrap();
            match to_request.iter_mut().find(|(n, _)| n == net) {
                Some((_, v)) => v.push((item, g.total)),
                None => to_request.push((*net, vec![(item, g.total)])),
            }
        }
    }
    if failed {
        return false;
    }
    let mut requests = Vec::new();
    for (net, stacks) in &to_request {
        let mut order = crate::stockticker::order_of(&*host, stacks);
        // Раскладка верстака (`PackageOrderWithCrafts.singleRecipe`).
        if !p.craft.is_empty()
            && let Tag::Compound(ctxt) = &mut order.context
        {
            let entries: Vec<Tag> = p
                .craft
                .iter()
                .map(|s| {
                    let mut c = Compound::new();
                    c.insert("item_stack".into(), Tag::Compound(s.as_ref().and_then(|s| with_count(s, 1).to_nbt(&*host)).unwrap_or_default()));
                    c.insert("count".into(), Tag::Int(1));
                    Tag::Compound(c)
                })
                .collect();
            let mut pattern = Compound::new();
            pattern.insert("entries".into(), Tag::List(entries));
            let mut craft = Compound::new();
            craft.insert("pattern".into(), Tag::Compound(pattern));
            craft.insert("count".into(), Tag::Int(1));
            ctxt.insert("ordered_crafts".into(), Tag::List(vec![Tag::Compound(craft)]));
        }
        requests.push(crate::stocklink::find_packagers_for_request(host, *net, &order, None, &p.address));
    }
    for r in &requests {
        for ((dim, pk), _) in r {
            if crate::packager::is_too_busy_for(dim, *pk, crate::stocklink::RequestType::Restock) {
                return false;
            }
        }
    }
    for r in requests {
        crate::stocklink::perform_package_requests(host, r);
    }
    // Обещание выхода.
    if let Some(f) = p.filter.clone() {
        let out = p.output;
        crate::stocklink::with_promises(p.freq, |q| {
            q.add(&f, out);
            ((), true)
        });
    }
    true
}

/// `tryRestock`.
fn try_restock(host: &mut dyn ServerHost, ctx: &Ctx, slot: usize, p: &mut Panel) {
    let Some(item) = p.filter.clone() else { return };
    let Some(pk) = ctx.packager(&*host) else { return };
    if !crate::packager::has_inventory(host, ctx.level, pk) {
        return;
    }
    let here = PPos { pos: ctx.pos, slot };
    let inv = crate::packager::inventory_id(host, ctx.dim, ctx.level, pk);
    let available = crate::stocklink::stock_of(host, p.freq, &item, inv.as_ref());
    if available == 0 {
        send_effect(ctx.dim, here, here, false);
        return;
    }
    let in_storage = ctx.level_in_storage(host, p);
    let promised = ctx.promised(slot, p);
    let max = crate::filters::max_stack(&*host, &item) as i32;
    let demand = p.demand(&*host);
    let to_order = (demand - promised - in_storage).clamp(0, max * 9);
    let n = to_order.min(available);
    let order = crate::stockticker::order_of(&*host, &[(item.clone(), n)]);
    send_effect(ctx.dim, here, here, true);
    if !crate::stocklink::broadcast_package_request(host, p.freq, crate::stocklink::RequestType::Restock, &order, inv.as_ref(), &p.address) {
        return;
    }
    restock_queue(ctx.dim, ctx.pos, slot, |q| q.add(&item, n));
}

/// `checkForRedstoneInput`.
fn check_redstone_input(host: &dyn Host, dim: &str, p: &mut Panel) -> bool {
    let mut power = false;
    for c in &p.links {
        match crate::redlink::panel_link(host, dim, c.from.pos) {
            Some((output, powered)) => power |= output && powered,
            // Передатчик информации: `isOutput` и `shouldPanelBePowered` — false.
            None if crate::displaylink::is_link_at(host, dim, c.from.pos) => {}
            None => return false,
        }
    }
    if power == p.redstone {
        return false;
    }
    p.redstone = power;
    p.timer = 1;
    true
}

/// Связь (`FactoryPanelSupportBehaviour.shouldBePoweredTristate`): None — панель не загружена.
pub(crate) fn should_be_powered(host: &dyn Host, level: LevelRef, panels: &[PPos]) -> Option<bool> {
    for p in panels {
        if !level.is_loaded(host, p.pos.to_array()) {
            return None;
        }
        if let Some(panel) = panel_at(host, level, *p)
            && panel.satisfied
            && panel.count != 0
        {
            return Some(true);
        }
    }
    Some(false)
}

fn be_tick(host: &mut dyn ServerHost, dim: &str, level: LevelRef, pos: IVec3, nbt: &mut Compound) -> bool {
    let state = transport::state_at(&*host, level, pos);
    if kinetics::block_of(&state) != GAUGE {
        return false;
    }
    let mut g = Gauge::read(&*host, nbt);
    let key = (dim.to_owned(), pos);
    // Обещания пополнителя — из данных, один раз.
    if !server(|s| s.loaded.contains(&key)) {
        for (i, (name, _, _)) in SLOTS.iter().enumerate() {
            if let Some(Tag::Compound(c)) = get(nbt, name) {
                let q = Promises::read(&*host, get(c, "Promises"));
                server(|s| s.restock.insert((dim.to_owned(), pos, i), q));
            }
        }
        server(|s| s.loaded.insert(key.clone()));
    }
    let now = level.game_time(&*host).unwrap_or(0) as u64;
    let phase = (pos.x.wrapping_mul(31) ^ pos.z.wrapping_mul(17) ^ pos.y) as u64;
    // `FactoryPanelBlockEntity.lazyTick`.
    if (now + phase) % BE_LAZY == 0 {
        if g.active() == 0 {
            if let Some(air) = host.block_state_id("minecraft:air") {
                let _ = level.set_block(host, pos.to_array(), air, mod_api::BlockUpdateFlags::CLIENTS | mod_api::BlockUpdateFlags::NEIGHBORS);
            }
            return false;
        }
        let should = kinetics::block_of(&transport::state_at(&*host, level, pos - connected(&state))) == crate::packager::PACKAGER;
        if should != g.restocker {
            g.restocker = should;
        }
    }
    let ctx = Ctx { dim, level, pos, state: &state, restocker: g.restocker };
    let me = g.clone();
    for slot in 0..4 {
        let Some(mut p) = g.panels[slot].take() else { continue };
        let notified = server(|s| s.notify.remove(&(dim.to_owned(), pos, slot)));
        if notified || (now + phase) % PANEL_LAZY == 0 {
            check_redstone_input(&*host, dim, &mut p);
        }
        tick_storage_monitor(host, &ctx, slot, &mut p);
        if tick_requests(host, &ctx, slot, &me, &mut p) {
            // Владелец лежит в данных самого контроллера: через хост их в его тике не прочесть.
            crate::advancements::owned_event(&*host, level, nbt, crate::advancements::Builtin::FactoryGauge);
        }
        g.panels[slot] = Some(p);
    }
    let mut out = nbt.clone();
    g.write_into(&*host, &mut out);
    // Обещания пополнителя (`write`, не клиенту).
    if g.restocker {
        for slot in 0..4 {
            if g.panels[slot].is_none() {
                continue;
            }
            let t = server(|s| s.restock.get(&(dim.to_owned(), pos, slot)).cloned()).unwrap_or_default().tag(&*host);
            if let Some(Tag::Compound(c)) = out.get_mut(&SLOTS[slot].0.into()) {
                c.insert("Promises".into(), t);
            }
        }
    }
    server(|s| s.dirty.remove(&key));
    if out != *nbt {
        // Клиенту — только когда меняется видимое (без таймера и обещаний).
        let visible = |c: &Compound| {
            let mut c = c.clone();
            for (name, _, _) in SLOTS {
                if let Some(Tag::Compound(p)) = c.get_mut(&name.into()) {
                    p.remove(&"Timer".into());
                    p.remove(&"Promises".into());
                }
            }
            c
        };
        let sync = visible(&out) != visible(nbt);
        *nbt = out;
        if sync {
            host.block_entity_sync(pos.to_array());
        }
        return true;
    }
    false
}

// ───────────────────────── панели: добавить, снять, связи ─────────────────────────

/// `addPanel`: включить ячейку. Звук — если панель не первая.
fn add_panel(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, slot: usize, freq: Option<u128>) -> bool {
    let Some(g) = gauge_at(&*host, level, pos) else { return false };
    if g.panels[slot].is_some() {
        return false;
    }
    let freq = freq.unwrap_or_else(crate::stocklink::random_uuid);
    edit(host, level, pos, |g| g.panels[slot] = Some(Panel::new(freq)));
    if g.active() + 1 > 1 {
        // `SoundType.COPPER`: громкость (1 + 1) / 2, высота 0.8.
        let _ = level.play_sound(host, "minecraft:block.copper.place", (pos.as_dvec3() + 0.5).to_array(), mod_api::SoundSource::Blocks, 1.0, 0.8);
    }
    true
}

/// `disconnectAll` панели `me` (её данные меняет вызывающий).
fn disconnect_all(host: &mut dyn ServerHost, level: LevelRef, dim: &str, me: PPos, p: &mut Panel) {
    disconnect_links(host, level, dim, me, p);
    for c in std::mem::take(&mut p.targeted_by) {
        if c.from.pos == me.pos {
            continue;
        }
        edit(host, level, c.from.pos, |g| {
            if let Some(src) = g.panels[c.from.slot].as_mut() {
                src.targeting.retain(|t| *t != me);
            }
        });
    }
    for t in std::mem::take(&mut p.targeting) {
        if t.pos == me.pos {
            continue;
        }
        edit(host, level, t.pos, |g| {
            if let Some(dst) = g.panels[t.slot].as_mut() {
                dst.targeted_by.retain(|c| c.from != me);
            }
        });
    }
}

/// Связи внутри одного контроллера (обе стороны в `g`).
fn disconnect_local(g: &mut Gauge, pos: IVec3, slot: usize) {
    let me = PPos { pos, slot };
    for (i, other) in g.panels.iter_mut().enumerate() {
        if i == slot {
            continue;
        }
        if let Some(o) = other {
            o.targeting.retain(|t| *t != me);
            o.targeted_by.retain(|c| c.from != me);
        }
    }
}

/// `disconnectAllLinks`.
fn disconnect_links(host: &mut dyn ServerHost, level: LevelRef, dim: &str, me: PPos, p: &mut Panel) {
    for c in std::mem::take(&mut p.links) {
        link_disconnect(host, level, dim, c.from.pos, me);
    }
}

/// `removePanel` / `disable`.
fn remove_panel(host: &mut dyn ServerHost, level: LevelRef, dim: &str, pos: IVec3, slot: usize) -> bool {
    let Some(mut g) = gauge_at(&*host, level, pos) else { return false };
    let Some(mut p) = g.panels[slot].take() else { return false };
    disconnect_all(host, level, dim, PPos { pos, slot }, &mut p);
    if let Some(f) = &p.filter {
        restock_queue(dim, pos, slot, |q| q.force_clear(f));
    }
    // Связи из соседних ячеек этого же контроллера.
    let mut g2 = gauge_at(&*host, level, pos).unwrap_or(g.clone());
    g2.panels[slot] = None;
    disconnect_local(&mut g2, pos, slot);
    g = g2;
    save(host, level, pos, &g);
    sync_state(host, level, pos, &g);
    if g.active() > 0 {
        let _ = level.play_sound(host, "minecraft:block.copper.break", (pos.as_dvec3() + 0.5).to_array(), mod_api::SoundSource::Blocks, 1.0, 0.8);
    }
    true
}

/// `FactoryPanelBlockEntity.remove`: блок сломан — разорвать все связи панелей.
fn removed(host: &mut dyn ServerHost, level: LevelRef, dim: &str, pos: IVec3, g: &Gauge) {
    for slot in 0..4 {
        let Some(mut p) = g.panels[slot].clone() else { continue };
        disconnect_all(host, level, dim, PPos { pos, slot }, &mut p);
    }
    server(|s| {
        s.loaded.remove(&(dim.to_owned(), pos));
        for slot in 0..4 {
            s.restock.remove(&(dim.to_owned(), pos, slot));
        }
    });
}

fn level_dim(host: &dyn Host, level: LevelRef) -> String {
    level.dimension().id(host).unwrap_or_default()
}

/// Сообщение на панели действий (`displayClientMessage(…, true)`).
fn status(host: &mut dyn ServerHost, player: u128, key: &str, args: Vec<Text>, color: Option<&str>) {
    let Some(p) = host.player(player) else { return };
    let mut t = Text::translate(format!("create.{key}"), args);
    if let Some(c) = color {
        let mut st = mod_api::text::TextStyle::default();
        st.color = Some(c.into());
        t = t.with_style(st);
    }
    let _ = p.action_bar(host, t);
}

/// `FactoryPanelBlockItem.fixCtrlCopiedStack` + `networkFromStack`.
fn network_of(stack: &ItemStack) -> Option<u128> {
    if !crate::stocklink::is_tuned(stack) {
        return None;
    }
    if let Some(f) = crate::stocklink::network_from_stack(stack) {
        return Some(f);
    }
    // Копия с Ctrl: частота — из данных ячеек.
    let Some(Tag::Compound(c)) = crate::package::own(stack, "minecraft:block_entity_data") else { return Some(crate::stocklink::random_uuid()) };
    let mut freq = crate::stocklink::random_uuid();
    for (name, _, _) in SLOTS {
        if let Some(Tag::Compound(p)) = get(&c, name)
            && let Some(f) = crate::stocklink::uuid_from(get(p, "Freq"))
        {
            freq = f;
        }
    }
    Some(freq)
}

/// Отказ: предмет не настроен (`tune_before_placing`).
pub(crate) fn deny_untuned(host: &mut dyn ServerHost, player: u128, level: LevelRef, pos: IVec3) {
    crate::sounds::play(host, level, "create:deny", (pos.as_dvec3() + 0.5).to_array(), mod_api::SoundSource::Blocks, 1.0, 1.0);
    status(host, player, "factory_panel.tune_before_placing", Vec::new(), None);
}

/// Клиент и сервер: клик предметом-контроллером по контроллеру забирает сервер
/// (`FactoryPanelBlock.useItemOn`).
pub(crate) fn takes_click(state: &str, held: &str) -> bool {
    kinetics::block_of(state) == GAUGE && held == GAUGE
}

/// Добавить панель из предмета в руке (`useItemOn` и `canBeReplaced` + `getStateForPlacement`).
fn add_from_item(host: &mut dyn ServerHost, player: mod_api::PlayerRef, level: LevelRef, pos: IVec3, state: &str, point: DVec3, stack: &ItemStack, hand: mod_api::Hand) {
    let slot = targeted_slot(pos, state, point);
    if add_panel(host, level, pos, slot, network_of(stack)) {
        status(host, player.uuid(), "logistically_linked.connected", Vec::new(), None);
        let _ = level.play_sound(host, "minecraft:block.copper.place", (pos.as_dvec3() + 0.5).to_array(), mod_api::SoundSource::Blocks, 1.0, 1.0);
        if !player.is_creative(&*host).unwrap_or(false) {
            let mut s = stack.clone();
            let n = s.count().saturating_sub(1);
            let slot = match hand {
                mod_api::Hand::Main => player.selected_slot(&*host).unwrap_or(0) as u32,
                mod_api::Hand::Off => 40,
            };
            let _ = s.set_count(n.max(1));
            let _ = player.set_inventory_slot(host, slot, (n > 0).then_some(s));
        }
    }
}

/// `FactoryPanelBlock.canBeReplaced`: клик настроенным контроллером по опоре, за которой уже
/// стоит контроллер со свободной ячейкой под точкой, — добавить панель (Horizon не спрашивает
/// блок, можно ли его заменить, поэтому это делает предмет). `Some` — клик забран.
pub(crate) fn replace_click(host: HostSide, e: &mod_api::UseOnEvent<'_>) -> Option<InteractionResult> {
    let target = IVec3::from_array(e.pos) + IVec3::from_array(e.face);
    let point = DVec3::from_array(e.hit.point);
    match host {
        HostSide::Client(h) => {
            let level = h.local_player()?.entity().level(&*h)?;
            let state = transport::state_at(&*h, level, target);
            if kinetics::block_of(&state) != GAUGE {
                return None;
            }
            let slot = targeted_slot(target, &state, point);
            gauge_at(&*h, level, target)?.panels[slot].is_none().then_some(InteractionResult::Success)
        }
        HostSide::Server(h) => {
            let player = h.player(e.player)?;
            let level = player.entity().level(&*h)?;
            let state = transport::state_at(&*h, level, target);
            if kinetics::block_of(&state) != GAUGE || !crate::stocklink::is_tuned(e.stack) {
                return None;
            }
            let slot = targeted_slot(target, &state, point);
            if gauge_at(&*h, level, target)?.panels[slot].is_some() {
                return None;
            }
            add_from_item(h, player, level, target, &state, point, e.stack, e.hand);
            Some(InteractionResult::Success)
        }
    }
}

/// `FactoryPanelBlockItem.setPlacedBy` → `addPanel` ячейки под взглядом.
pub(crate) fn placed(host: &mut dyn ServerHost, e: &mod_api::OnBlockPlacedByEvent<'_>) {
    let Some(placer) = e.placer else { return };
    let Some(level) = placer.entity().level(&*host) else { return };
    let pos = IVec3::from_array(e.pos);
    let state = transport::state_at(&*host, level, pos);
    if kinetics::block_of(&state) != GAUGE {
        return;
    }
    let hit = server(|s| s.placed_hit.remove(&pos)).unwrap_or(DVec3::from_array(e.click));
    let slot = targeted_slot(pos, &state, hit);
    let freq = network_of(e.stack);
    // Блок-сущность могла получить `Freq` из предмета: она не нужна, ячейки хранят свою.
    let fresh = Gauge::default();
    save(host, level, pos, &fresh);
    add_panel(host, level, pos, slot, freq);
    status(host, placer.uuid(), "logistically_linked.connected", Vec::new(), None);
}

/// Ключ с Shift: снять одну панель (`onSneakWrenched`).
pub(crate) fn sneak_wrenched(host: &mut dyn ServerHost, player: mod_api::PlayerRef, level: LevelRef, pos: IVec3, point: DVec3) -> InteractionResult {
    let state = transport::state_at(&*host, level, pos);
    let slot = targeted_slot(pos, &state, point);
    let dim = level_dim(&*host, level);
    if !gauge_at(&*host, level, pos).is_some_and(|g| g.panels[slot].is_some()) {
        return InteractionResult::Success;
    }
    if !remove_panel(host, level, &dim, pos, slot) {
        return InteractionResult::Success;
    }
    if !player.is_creative(&*host).unwrap_or(false)
        && let Some(stack) = mod_api::Identifier::parse(GAUGE).ok().and_then(|id| host.item_key(&id)).and_then(|k| ItemStack::new(k, 1))
    {
        crate::stockticker::give_back(host, player, stack);
    }
    // `IWrenchable.playRemoveSound`.
    crate::sounds::play(host, level, "create:wrench_remove", (pos.as_dvec3() + 0.5).to_array(), mod_api::SoundSource::Blocks, 1.0, 0.5 + crate::fx::rand() as f32 * 0.5);
    if gauge_at(&*host, level, pos).is_some_and(|g| g.active() == 0) {
        let _ = level.destroy_block(host, pos.to_array(), false, None, false);
    }
    InteractionResult::Success
}

// ───────────────────────── окошко: клики и настройки ─────────────────────────

/// Сервер: короткий клик по окошку панели (`FactoryPanelBehaviour.onShortInteract`).
pub(crate) fn short_interact(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, player: mod_api::PlayerRef, slot: usize) {
    let Some(g) = gauge_at(&*host, level, pos) else { return };
    let Some(p) = g.panels[slot].clone() else { return };
    let uuid = player.uuid();
    if !crate::stocklink::may_interact(p.freq, uuid) {
        status(host, uuid, "logistically_linked.protected", Vec::new(), Some("red"));
        return;
    }
    let held = mod_api::LivingRef::new(player.entity()).hand_item(&*host, mod_api::Hand::Main).filter(|s| s.count() > 0);
    let held_id = held.as_ref().map(|s| s.item().id(&*host).to_string()).unwrap_or_default();
    let me = PPos { pos, slot };
    // Ключ перебирает изгиб стрелок.
    if p.targeting.len() + p.links.len() > 0 && held_id == "create:wrench" {
        let mut shared = -1;
        for t in &p.targeting {
            let Some(at) = panel_at(&*host, level, *t) else { continue };
            let Some(c) = at.targeted_by.iter().find(|c| c.from == me) else { continue };
            if shared == -1 {
                shared = (c.bend + 1).rem_euclid(4);
            }
            let mode = shared;
            edit(host, level, t.pos, |g| {
                if let Some(dst) = g.panels[t.slot].as_mut()
                    && let Some(c) = dst.targeted_by.iter_mut().find(|c| c.from == me)
                {
                    c.bend = mode;
                }
            });
        }
        if !p.links.is_empty() {
            let mut links = p.links.clone();
            for c in &mut links {
                if shared == -1 {
                    shared = (c.bend + 1).rem_euclid(4);
                }
                c.bend = shared;
            }
            edit(host, level, pos, |g| {
                if let Some(me) = g.panels[slot].as_mut() {
                    me.links = links;
                }
            });
        }
        if shared == -1 {
            return;
        }
        let mut boxes = ['□'; 4];
        boxes[shared as usize] = '■';
        status(host, uuid, "factory_panel.cycled_arrow_path", vec![Text::literal(boxes.iter().collect::<String>())], None);
        return;
    }
    if p.filter.is_none() {
        match held {
            None => {
                let dim = level_dim(&*host, level);
                crate::filters::open_gauge_menu(host, player, dim, me);
            }
            Some(h) => {
                // `FilteringBehaviour.onShortInteract` → `setFilter` (предмет-фильтр нельзя).
                if crate::filters::is_filter_item(&*host, &h) {
                    status(host, uuid, "logistics.filter.invalid_item", Vec::new(), None);
                    return;
                }
                set_filter(host, level, me, Some(with_count(&h, 1)));
                let _ = level.play_sound(host, "minecraft:entity.item_frame.add_item", (pos.as_dvec3() + 0.5).to_array(), mod_api::SoundSource::Blocks, 0.25, 0.1);
            }
        }
        return;
    }
    if crate::stocklink::is_linked_item(&held_id)
        && let Some(h) = held
    {
        crate::stocklink::assign_frequency(host, uuid, mod_api::Hand::Main, &h, p.freq);
    }
}

/// `setFilter`.
pub(crate) fn set_filter(host: &mut dyn ServerHost, level: LevelRef, at: PPos, filter: Option<ItemStack>) {
    edit(host, level, at.pos, |g| {
        if let Some(p) = g.panels[at.slot].as_mut() {
            p.filter = filter;
        }
    });
}

/// `setValueSettings`: целевое количество (ряд 0 — штуки, 1 — стопки).
pub(crate) fn set_amount(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, player: mod_api::PlayerRef, slot: usize, row: i32, value: i32) {
    let Some(g) = gauge_at(&*host, level, pos) else { return };
    let Some(p) = &g.panels[slot] else { return };
    if !crate::stocklink::may_interact(p.freq, player.uuid()) {
        return;
    }
    let (count, up_to) = (value.clamp(0, 100), row == 0);
    if p.count == count && p.up_to == up_to {
        return;
    }
    edit(host, level, pos, |g| {
        if let Some(p) = g.panels[slot].as_mut() {
            p.count = count;
            p.up_to = up_to;
            p.timer = cfg::FACTORY_GAUGE_TIMER.get() / 2;
        }
    });
    // `playFeedbackSound`.
    let _ = level.play_sound(host, "minecraft:block.note_block.hat", (pos.as_dvec3() + 0.5).to_array(), mod_api::SoundSource::Blocks, 0.25, 2.0);
}

/// `FactoryPanelConnectionPacket`: `to` получает вход `from` или переезжает в `from`.
pub(crate) fn connect(host: &mut dyn ServerHost, level: LevelRef, player: mod_api::PlayerRef, from: PPos, to: PPos, relocate: bool) {
    let dim = level_dim(&*host, level);
    if relocate {
        move_to(host, level, &dim, player, to, from);
        return;
    }
    let Some(g) = gauge_at(&*host, level, to.pos) else { return };
    if g.panels[to.slot].is_none() {
        return;
    }
    // Редстоун-связь (`linkAt`).
    if matches!(kinetics::block_of(&transport::state_at(&*host, level, from.pos)), crate::redlink::LINK | crate::displaylink::LINK) {
        let conn = Conn { from, amount: 1, bend: -1 };
        edit(host, level, to.pos, |g| {
            if let Some(p) = g.panels[to.slot].as_mut() {
                p.links.retain(|c| c.from.pos != from.pos);
                p.links.push(conn);
            }
        });
        link_connect(host, level, &dim, from.pos, to);
        return;
    }
    if g.restocker || g.panels[to.slot].as_ref().is_some_and(|p| p.targeted_by.len() >= 9) {
        return;
    }
    if panel_at(&*host, level, from).is_none() {
        return;
    }
    if from.pos == to.pos {
        edit(host, level, to.pos, |g| {
            if let Some(src) = g.panels[from.slot].as_mut()
                && !src.targeting.contains(&to)
            {
                src.targeting.push(to);
            }
            if let Some(p) = g.panels[to.slot].as_mut() {
                p.targeted_by.retain(|c| c.from != from);
                p.targeted_by.push(Conn { from, amount: 1, bend: -1 });
            }
        });
        return;
    }
    edit(host, level, from.pos, |g| {
        if let Some(src) = g.panels[from.slot].as_mut()
            && !src.targeting.contains(&to)
        {
            src.targeting.push(to);
        }
    });
    edit(host, level, to.pos, |g| {
        if let Some(p) = g.panels[to.slot].as_mut() {
            p.targeted_by.retain(|c| c.from != from);
            p.targeted_by.push(Conn { from, amount: 1, bend: -1 });
        }
    });
}

/// `FactoryPanelSupportBehaviour.connect`: редстоун-связь или передатчик информации.
fn link_connect(host: &mut dyn ServerHost, level: LevelRef, dim: &str, pos: IVec3, panel: PPos) {
    if kinetics::block_of(&transport::state_at(&*host, level, pos)) == crate::displaylink::LINK {
        crate::displaylink::connect_panel(host, level, pos, panel, true);
    } else {
        crate::redlink::connect_panel(host, level, dim, pos, panel);
    }
}

/// `FactoryPanelSupportBehaviour.disconnect`.
fn link_disconnect(host: &mut dyn ServerHost, level: LevelRef, dim: &str, pos: IVec3, panel: PPos) {
    if kinetics::block_of(&transport::state_at(&*host, level, pos)) == crate::displaylink::LINK {
        crate::displaylink::connect_panel(host, level, pos, panel, false);
    } else {
        crate::redlink::disconnect_panel(host, level, dim, pos, panel);
    }
}

/// `FactoryPanelBehaviour.moveTo`.
fn move_to(host: &mut dyn ServerHost, level: LevelRef, dim: &str, player: mod_api::PlayerRef, me: PPos, new: PPos) {
    if panel_at(&*host, level, new).is_some() {
        return;
    }
    let my_state = transport::state_at(&*host, level, me.pos);
    let existing = transport::state_at(&*host, level, new.pos);
    let other_gauge = kinetics::block_of(&existing) == GAUGE;
    let air = matches!(kinetics::block_of(&existing), "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air");
    if !air && !other_gauge {
        return;
    }
    let strip = |s: &str| {
        let mut s = s.to_owned();
        for (name, _, _) in SLOTS {
            s = crate::plotsrv::with_prop(&s, name, "false");
        }
        s
    };
    if other_gauge && strip(&existing) != strip(&my_state) {
        return;
    }
    let Some(g) = gauge_at(&*host, level, me.pos) else { return };
    let Some(p) = g.panels[me.slot].clone() else { return };
    let far = |q: IVec3| (q - new.pos).as_dvec3().length_squared() >= 24.0 * 24.0;
    if p.links.iter().any(|c| far(c.from.pos)) || p.targeted_by.iter().any(|c| far(c.from.pos)) || p.targeting.iter().any(|t| far(t.pos)) {
        return;
    }
    if !other_gauge {
        let Some(id) = host.block_state_id(&strip(&my_state)) else { return };
        let _ = level.set_block(host, new.pos.to_array(), id, mod_api::BlockUpdateFlags::CLIENTS | mod_api::BlockUpdateFlags::NEIGHBORS);
        save(host, level, new.pos, &Gauge { restocker: false, panels: Default::default() });
    }
    for c in &p.links {
        link_disconnect(host, level, dim, c.from.pos, me);
    }
    // Новая клетка получает панель, старая — пустую ячейку.
    edit(host, level, new.pos, |g| g.panels[new.slot] = Some(p.clone()));
    edit(host, level, me.pos, |g| {
        g.panels[me.slot] = None;
    });
    // Переподключить связи.
    for t in &p.targeting {
        edit(host, level, t.pos, |g| {
            if let Some(dst) = g.panels[t.slot].as_mut() {
                for c in dst.targeted_by.iter_mut() {
                    if c.from == me {
                        c.from = new;
                    }
                }
            }
        });
    }
    for c in &p.targeted_by {
        edit(host, level, c.from.pos, |g| {
            if let Some(src) = g.panels[c.from.slot].as_mut() {
                for t in src.targeting.iter_mut() {
                    if *t == me {
                        *t = new;
                    }
                }
            }
        });
    }
    for c in &p.links {
        link_connect(host, level, dim, c.from.pos, new);
    }
    status(host, player.uuid(), "factory_panel.relocated", Vec::new(), Some("green"));
    let _ = level.play_sound(host, "minecraft:block.copper.break", (new.pos.as_dvec3() + 0.5).to_array(), mod_api::SoundSource::Blocks, 1.0, 1.0);
    // Пустой контроллер уберёт его `lazyTick`.
}

/// Сообщение `UI_GAUGE` от клиента: панель (`pos`, ячейка `m.b`).
pub(crate) fn ui(host: &mut dyn ServerHost, level: LevelRef, player: mod_api::PlayerRef, pos: IVec3, m: &crate::createui::UiMsg) {
    use crate::factory_ui as ui;
    let slot = m.b.clamp(0, 3) as usize;
    match m.a {
        ui::OP_SHORT => short_interact(host, level, pos, player, slot),
        ui::OP_AMOUNT => set_amount(host, level, pos, player, slot, m.value / 100, m.value % 100),
        ui::OP_CONNECT => {
            let v: Vec<i32> = m.state.split_whitespace().filter_map(|x| x.parse().ok()).collect();
            if v.len() != 5 {
                return;
            }
            let from = PPos { pos: IVec3::new(v[0], v[1], v[2]), slot: v[3].clamp(0, 3) as usize };
            if (from.pos - pos).as_dvec3().length() > 24.0 {
                return;
            }
            connect(host, level, player, from, PPos { pos, slot }, v[4] == 1);
        }
        ui::OP_CONFIG => {
            // Предмет клетки — фильтр панели, которая и вправду подключена входом.
            let from: Vec<PPos> = panel_at(&*host, level, PPos { pos, slot }).map(|p| p.targeted_by.iter().map(|c| c.from).collect()).unwrap_or_default();
            let item = |p: PPos| from.contains(&p).then(|| panel_at(&*host, level, p)?.filter).flatten();
            if let Some(cfg) = ui::parse_config(&m.state, &item) {
                configure(host, level, player, PPos { pos, slot }, cfg);
            }
        }
        ui::OP_STATUS => {
            let mut parts = m.state.split(ui::SEP);
            let key = parts.next().unwrap_or_default().to_owned();
            let args: Vec<Text> = parts.map(Text::literal).collect();
            let color = match m.value {
                1 => Some("red"),
                2 => Some("green"),
                _ => None,
            };
            if key.is_empty() {
                let _ = player.action_bar(host, Text::literal(""));
            } else {
                status(host, player.uuid(), &key, args, color);
            }
        }
        _ => {}
    }
}

/// `FactoryPanelConfigurationPacket` (поля — из `factory_ui::Config`).
pub(crate) struct Config {
    pub address: String,
    pub inputs: Vec<(PPos, i32)>,
    pub craft: Vec<Option<ItemStack>>,
    pub output: i32,
    pub promise_interval: i32,
    pub remove: Option<PPos>,
    pub clear_promises: bool,
    pub reset: bool,
    pub redstone_reset: bool,
}

pub(crate) fn configure(host: &mut dyn ServerHost, level: LevelRef, player: mod_api::PlayerRef, at: PPos, cfg: Config) {
    let Some(g) = gauge_at(&*host, level, at.pos) else { return };
    let Some(p) = g.panels[at.slot].clone() else { return };
    if !crate::stocklink::may_interact(p.freq, player.uuid()) {
        return;
    }
    let dim = level_dim(&*host, level);
    if cfg.reset {
        let mut p = p;
        disconnect_all(host, level, &dim, at, &mut p);
        edit(host, level, at.pos, |g| {
            disconnect_local(g, at.pos, at.slot);
            if let Some(q) = g.panels[at.slot].as_mut() {
                q.address.clear();
                q.output = 1;
                q.promise_interval = -1;
                q.craft.clear();
                q.force_clear = true;
                q.targeted_by.clear();
                q.targeting.clear();
                q.links.clear();
                q.filter = None;
                q.count = 0;
            }
        });
        return;
    }
    if cfg.redstone_reset {
        let mut p = p;
        disconnect_links(host, level, &dim, at, &mut p);
        edit(host, level, at.pos, |g| {
            if let Some(q) = g.panels[at.slot].as_mut() {
                q.address = cfg.address.clone();
                q.output = cfg.output;
                q.promise_interval = cfg.promise_interval;
                q.craft = cfg.craft.clone();
                q.links.clear();
            }
        });
        return;
    }
    if let Some(r) = cfg.remove {
        if r.pos != at.pos {
            edit(host, level, r.pos, |g| {
                if let Some(src) = g.panels[r.slot].as_mut() {
                    src.targeting.retain(|t| *t != at);
                }
            });
        }
    }
    edit(host, level, at.pos, |g| {
        if let Some(r) = cfg.remove
            && r.pos == at.pos
            && let Some(src) = g.panels[r.slot].as_mut()
        {
            src.targeting.retain(|t| *t != at);
        }
        if let Some(q) = g.panels[at.slot].as_mut() {
            q.address = cfg.address.clone();
            q.output = cfg.output;
            q.promise_interval = cfg.promise_interval;
            q.craft = cfg.craft.clone();
            for (from, n) in &cfg.inputs {
                if let Some(c) = q.targeted_by.iter_mut().find(|c| c.from == *from) {
                    c.amount = *n;
                }
            }
            if let Some(r) = cfg.remove {
                q.targeted_by.retain(|c| c.from != r);
            }
            if cfg.clear_promises {
                q.force_clear = true;
            }
        }
    });
}

// ───────────────────────── части блока ─────────────────────────

struct Part;

#[mod_api::horizon_part]
impl BlockEntityPart for Part {
    fn block_entity_ticks(&self, _host: &dyn Host, e: &mut BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut BlockEntityTickEvent<'_>) {
        *e.reply = BlockEntityTickReply::Unchanged;
        let dim = host.dimension().to_owned();
        let Some(level) = level_of(&*host, &dim) else { return };
        if be_tick(host, &dim, level, IVec3::from_array(e.pos), &mut e.entity.nbt) {
            *e.reply = BlockEntityTickReply::Changed;
        }
    }

    fn block_entity_update_tag(&self, e: &mut mod_api::BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let mut c = e.entity.nbt.clone();
        for (name, _, _) in SLOTS {
            if let Some(Tag::Compound(p)) = c.get_mut(&name.into()) {
                p.remove(&"Promises".into());
            }
        }
        Some(c)
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut BlockEntitySubmitEvent<'_>) {
        let Some(state) = host.block_state_string(e.state) else { return };
        let g = Gauge::read(host, &e.entity.nbt);
        crate::factory_ui::render(host, &mut *e.draw, IVec3::from_array(e.pos), &state, &g);
    }
}

#[mod_api::horizon_part]
impl BlockPart for Part {
    /// `FaceAttachedHorizontalDirectionalBlock.getStateForPlacement`; на полу — развёрнут.
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<mod_api::BlockState>> {
        let s = level.state_string(e.state)?;
        if kinetics::block_of(&s) != GAUGE {
            return None;
        }
        let c = e.context;
        let pos = IVec3::new(c.pos.x, c.pos.y, c.pos.z);
        let look = crate::packager::nearest_looking(c.yaw, c.pitch, mech::face_vec(c.face), c.replace_clicked)[0];
        let horiz = {
            let y = c.yaw.to_radians();
            let (x, z) = (-y.sin(), y.cos());
            if x.abs() > z.abs() { if x > 0.0 { "east" } else { "west" } } else if z > 0.0 { "south" } else { "north" }
        };
        let opposite = |f: &str| match f {
            "north" => "south",
            "south" => "north",
            "west" => "east",
            _ => "west",
        };
        let (face, facing) = match (look.x, look.y, look.z) {
            (0, 1, 0) => ("ceiling", horiz),
            (0, -1, 0) => ("floor", opposite(horiz)),
            (0, 0, -1) => ("wall", "south"),
            (0, 0, 1) => ("wall", "north"),
            (-1, 0, 0) => ("wall", "east"),
            _ => ("wall", "west"),
        };
        let wet = crate::fluids::placed_in_water(level, pos);
        server(|s| s.placed_hit.insert(pos, DVec3::from_array(c.hit)));
        level
            .block_state_id(&format!("{GAUGE}[bottom_left=false,bottom_right=false,face={face},facing={facing},powered=false,top_left=false,top_right=false,waterlogged={wet}]"))
            .map(Some)
    }

    /// `FactoryPanelBlock.useItemOn`: контроллер в руке — ещё одна панель.
    fn use_item_on(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseItemOnEvent<'_>) -> Option<InteractionResult> {
        let click = e.click;
        let stack = click.stack?;
        if stack.item().id(&*host) != GAUGE {
            return None;
        }
        let player = host.player(click.player)?;
        let level = player.entity().level(&*host)?;
        let pos = IVec3::from_array(click.pos);
        let state = transport::state_at(&*host, level, pos);
        if kinetics::block_of(&state) != GAUGE {
            return None;
        }
        if !crate::stocklink::is_tuned(stack) {
            deny_untuned(host, click.player, level, pos);
            return Some(InteractionResult::Fail);
        }
        add_from_item(host, player, level, pos, &state, DVec3::from_array(click.hit.point), stack, click.hand);
        Some(InteractionResult::Success)
    }

    /// `tryDestroySubPanelFirst`: при нескольких панелях ломается одна; иначе — весь блок
    /// (`FactoryPanelBlockEntity.destroy` роняет остальные панели).
    fn on_destroyed_by_player(&self, host: &mut dyn ServerHost, e: &mut mod_api::OnDestroyedByPlayerEvent<'_>) -> Option<bool> {
        let player = host.player(e.player)?;
        let level = player.entity().level(&*host)?;
        let pos = IVec3::from_array(e.pos);
        let state = transport::state_at(&*host, level, pos);
        if kinetics::block_of(&state) != GAUGE {
            return None;
        }
        let dim = level_dim(&*host, level);
        let g = gauge_at(&*host, level, pos)?;
        let creative = player.is_creative(&*host).unwrap_or(false);
        let key = mod_api::Identifier::parse(GAUGE).ok().and_then(|id| host.item_key(&id));
        let item = || key;
        let hit = player.entity().pick(&*host, 6.0).filter(|h| !h.miss).map(|h| DVec3::from_array(h.location));
        if let Some(hit) = hit
            && g.active() >= 2
        {
            let slot = targeted_slot(pos, &state, hit);
            if remove_panel(host, level, &dim, pos, slot) {
                if !creative
                    && let Some(s) = item().and_then(|k| ItemStack::new(k, 1))
                {
                    let c = pos.as_dvec3() + 0.5;
                    let _ = level.spawn_item(host, c.x, c.y, c.z, s, 10);
                }
                return Some(false);
            }
        }
        removed(host, level, &dim, pos, &g);
        let n = g.active() as u32;
        if n > 1
            && let Some(s) = item().and_then(|k| ItemStack::new(k, n - 1))
        {
            let c = pos.as_dvec3() + 0.5;
            let _ = level.spawn_item(host, c.x, c.y, c.z, s, 10);
        }
        None
    }

    /// `isSignalSource`.
    fn is_signal_source(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::IsSignalSourceEvent) {
        if level.state_string(e.state).is_some_and(|s| kinetics::block_of(&s) == GAUGE) {
            e.source = true;
        }
    }

    /// `getSignal` / `getDirectSignal`.
    fn block_signal(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::BlockSignalEvent) {
        let Some(s) = level.state_string(e.state) else { return };
        if kinetics::block_of(&s) != GAUGE {
            return;
        }
        let powered = kinetics::prop(&s, "powered") == Some("true");
        let toward = IVec3::from_array(e.face.normal());
        e.signal = if powered && (!e.direct || connected(&s) == toward) { 15 } else { 0 };
    }
}

pub(crate) fn register(r: &mut dyn Registrar) {
    let ty = r.block_entity_type(BE_TYPE).blocks(&[GAUGE]).build();
    if let Err(e) = r.block_entity_part(&ty, Part) {
        eprintln!("physblock: фабричный контроллер не подключён: {e:?}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slots_on_floor_and_wall() {
        let floor = "create:factory_gauge[face=floor,facing=north]";
        // Пол, север: верхний левый — (0.75, *, 0.75).
        let c = slot_center(floor, 0);
        assert!((c.x - 0.75).abs() < 1e-9 && (c.z - 0.75).abs() < 1e-9 && (c.y - 1.5 / 16.0).abs() < 1e-9);
        assert_eq!(targeted_slot(IVec3::ZERO, floor, DVec3::new(0.7, 0.1, 0.8)), 0);
        assert_eq!(targeted_slot(IVec3::ZERO, floor, DVec3::new(0.2, 0.1, 0.2)), 3);
        let wall = "create:factory_gauge[face=wall,facing=south]";
        let c = slot_center(wall, 3);
        assert!((c.x - 0.75).abs() < 1e-9 && (c.y - 0.25).abs() < 1e-9 && (c.z - 1.5 / 16.0).abs() < 1e-9);
    }
}

/// Меню выбора предмета ещё действует (`MenuBase.stillValid`): панель есть, игрок рядом.
pub(crate) fn menu_level(host: &dyn ServerHost, p: mod_api::PlayerRef, dim: &str, at: PPos) -> Option<LevelRef> {
    let level = p.entity().level(host)?;
    if level.dimension().id(host).as_deref() != Some(dim) {
        return None;
    }
    let me = DVec3::from_array(p.entity().position(host)?);
    if me.distance(crate::plot::seen_center(at.pos)) > 8.0 {
        return None;
    }
    panel_at(host, level, at).map(|_| level)
}
