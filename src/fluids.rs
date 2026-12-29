//! Create (MIT) — AllFluids, CreateFillingRecipeGen/CreateEmptyingRecipeGen, GenericItemEmptying.
//! Create (MIT) — SpoutBlockEntity.whenItemHeld: материалы на депо.
//! Create (MIT) — HosePulleyBlock, HosePulleyBlockEntity, HosePulleyFluidHandler, HosePulleyRenderer.
//! Create (MIT) — CreativeFluidTankBlockEntity, BoilerData.tick.
//! Create (MIT) — FluidTankBlockEntity, BoilerData.BoilerFluidHandler, FluidTankRenderer.
//! Create (MIT) — SmartObserverBlockEntity.tick, ThresholdSwitchBlockEntity.updateCurrentLevel.
//! Жидкости Create: медная труба (`FluidPipeBlock`), механический насос (`PumpBlockEntity`),
//! бак (`FluidTankBlockEntity`), разливатель (`SpoutBlockEntity`) и слив (`ItemDrainBlockEntity`).
//! Порт поведения из Create (MIT, см. THIRD_PARTY_NOTICES.md).
//!
//! Труба соединяется с соседними трубами, насосами (по их оси) и ёмкостями; если соединение
//! одно, открыт и противоположный конец (открытый конец). Насос с вращением гонит жидкость от
//! задней стороны к передней (`facing`) по трубам до 16 блоков: `|об/мин| / 2` мБ за тик
//! (`FluidNetwork.transferSpeed`), поровну по приёмникам. Источник и приёмник — бак, чаша
//! (вход — во входные баки, выход — из выходных), разливатель (сверху), слив (не сверху),
//! ёмкость другого мода (`FLUIDS`) или открытый конец трубы: он черпает исходный блок жидкости
//! (вода с двумя соседними источниками не кончается) или ставит его, набрав 1000 мБ
//! (`OpenEndedPipe`).
//!
//! Бак — 8000 мБ на блок; соседние баки собираются в конструкцию: квадрат 1×1…3×3, высота до
//! 32 (`ConnectivityHandler`). Её положение — в свойствах блока (`width`, `col`, `row`,
//! `top`, `bottom`, `shape`). Жидкость лежит по блокам, слоями снизу вверх; ведро наливает и
//! черпает по 1000 мБ.
//!
//! Разливатель (1000 мБ) наполняет предметы на ремне или депо двумя блоками ниже. Слив
//! (1500 мБ) принимает предмет сверху (рукой, воронкой, жёлобом) и выливает ведро в себя за 20
//! тиков; пустое ведро остаётся на нём.
//!
//! Насос на движущемся теле сам не качает. Для переносного интерфейса
//! неподвижный насос совершает атомарный обмен между реальными FLUIDS-хранилищами.

use crate::cfg;
use crate::api::fluids::lying;
use super::*;
use kinetics::{Kind, Node};
use crate::material_potions::{self,Kind as FluidKind};
use mod_api::{
    BlockEntityPart, BlockEntityRenderBoundingBoxEvent, BlockEntitySubmitEvent, BlockEntityTickEvent, BlockEntityTickReply,
    BlockEntityTicksEvent, BlockEntityUpdateTagEvent, BlockPart, ClientHost, Compound, Direction,
    FluidResource, HostTransaction, InteractionResult, ItemResource, ItemStack, ResourceHandler, Tag, Transaction, FLUIDS, ITEMS,
};

pub(crate) const PIPE: &str = "create:fluid_pipe";
pub(crate) const PUMP: &str = "create:mechanical_pump";
pub(crate) const TANK: &str = "create:fluid_tank";
pub(crate) const SPOUT: &str = "create:spout";
pub(crate) const DRAIN: &str = "create:item_drain";
const SPOUT_CAP: u32 = 1000;
const DRAIN_CAP: u32 = 1500;
const BUCKET: u32 = 1000;
/// `SpoutBlockEntity.FILLING_TIME`, `ItemDrainBlockEntity.FILLING_TIME`.
const FILL_TIME: i32 = 20;
const SAVE_KEY: &str = "PbFluid";
const SHOW_KEY: &str = "PbFluidShow";

const DIRS: [IVec3; 6] = [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z];

fn dir_name(d: IVec3) -> &'static str {
    match (d.x, d.y, d.z) {
        (1, _, _) => "east",
        (-1, _, _) => "west",
        (_, 1, _) => "up",
        (_, -1, _) => "down",
        (_, _, 1) => "south",
        _ => "north",
    }
}

fn direction(d: IVec3) -> Direction {
    match (d.x, d.y, d.z) {
        (1, _, _) => Direction::East,
        (-1, _, _) => Direction::West,
        (_, 1, _) => Direction::Up,
        (_, -1, _) => Direction::Down,
        (_, _, 1) => Direction::South,
        _ => Direction::North,
    }
}

fn state_at(host: &dyn Host, level: LevelRef, p: IVec3) -> String {
    level.block_state(host, p.to_array()).and_then(|b| host.block_state_string(b)).unwrap_or_default()
}

fn flag(s: &str, k: &str) -> bool {
    kinetics::prop(s, k) == Some("true")
}

fn num(s: &str, k: &str) -> i32 {
    kinetics::prop(s, k).and_then(|v| v.parse().ok()).unwrap_or(0)
}

fn pump_facing(s: &str) -> Option<IVec3> {
    (kinetics::block_of(s) == PUMP).then_some(())?;
    kinetics::prop(s, "facing").and_then(kinetics::facing_axis).map(|(a, sg)| kinetics::unit(a) * sg)
}

// ───────────────────────── соединения труб ─────────────────────────

pub(crate) const GLASS: &str = "create:glass_fluid_pipe";
pub(crate) const ENCASED: &str = "create:encased_fluid_pipe";
pub(crate) const VALVE: &str = "create:fluid_valve";
pub(crate) const SMART: &str = "create:smart_fluid_pipe";
pub(crate) const CREATIVE_TANK: &str = "create:creative_fluid_tank";
pub(crate) const HOSE: &str = "create:hose_pulley";
pub(crate) const PFI: &str = "create:portable_fluid_interface";


/// Вместимость блока бака в мБ (`fluidTankCapacity`, в вёдрах).
pub(crate) fn tank_cap() -> u32 {
    cfg::FLUID_TANK_CAPACITY.get() as u32 * 1000
}

/// Ось прямой трубы (`IAxisPipe.getAxisOf`): стеклянная, вентиль, умная.
pub(crate) fn axis_pipe(s: &str) -> Option<usize> {
    match kinetics::block_of(s) {
        GLASS => kinetics::prop(s, "axis").and_then(|a| ["x", "y", "z"].iter().position(|x| *x == a)),
        VALVE => crate::pipes::pipe_axis(s),
        SMART => crate::pipes::smart_axis(s),
        _ => None,
    }
}

/// Может ли жидкость идти из блока `s` в сторону `d` (`FluidTransportBehaviour.canHaveFlowToward`).
pub(crate) fn flow_toward(s: &str, d: IVec3) -> bool {
    match kinetics::block_of(s) {
        PIPE => pipe_open(s, d),
        ENCASED => flag(s, dir_name(d)),
        PUMP => pump_facing(s).is_some_and(|f| f == d || f == -d),
        GLASS | VALVE | SMART => axis_pipe(s) == Some(kinetics::axis_sign(d).0),
        _ => false,
    }
}

/// Есть ли у блока `s` хранилище жидкости со стороны `side` (`FluidPropagator.hasFluidCapability`)
/// — для блоков, что знает мод.
fn fluid_cap(s: &str, side: IVec3) -> bool {
    match kinetics::block_of(s) {
        TANK | CREATIVE_TANK | PFI => true,
        SPOUT => side != IVec3::NEG_Y,
        DRAIN => side != IVec3::Y,
        crate::processing::BASIN => side != IVec3::NEG_Y,
        HOSE => crate::hose::has_pipe_towards(s, side),
        _ => false,
    }
}

/// Соединится ли труба с соседом `s`, стоящим в стороне `d` от неё (`FluidPipeBlock.canConnectTo`).
pub(crate) fn attaches(s: &str, d: IVec3) -> bool {
    match kinetics::block_of(s) {
        PIPE => true,
        _ => fluid_cap(s, -d) || flow_toward(s, -d),
    }
}

/// Базовый вид конца трубы в сторону `d` к соседу `n` (`FluidTransportBehaviour.getRenderedRimAttachment`):
/// `false` — ничего, `rim` — ободок, `drain` — фланец.
fn base_attachment(n: &str, d: IVec3) -> &'static str {
    if pump_facing(n) == Some(-d) {
        return "false";
    }
    if kinetics::block_of(n) == ENCASED && flag(n, dir_name(-d)) {
        return "rim";
    }
    if fluid_cap(n, -d) && kinetics::block_of(n) != HOSE {
        return "drain";
    }
    "rim"
}

/// Как обычная труба выглядит к соседу `n` в стороне `d` (`StandardPipeFluidTransportBehaviour.getRenderedRimAttachment`);
/// `straight` — ось трубы, если все её открытые стороны на одной оси.
fn attachment(n: &str, d: IVec3, straight: Option<usize>) -> &'static str {
    if !attaches(n, d) {
        return "false";
    }
    let a = base_attachment(n, d);
    let nb = kinetics::block_of(n);
    if a == "rim" {
        if !matches!(nb, PIPE | ENCASED | GLASS) && flow_toward(n, -d) {
            return "detailed";
        }
        // `shouldDrawRim` ложно: сосед — обычная труба, к которой можно подключиться.
        if nb == PIPE {
            return if straight == Some(kinetics::axis_sign(d).0) { "true" } else { "detailed" };
        }
    }
    if a == "false" {
        return "detailed";
    }
    a
}

/// Вид конца прямой трубы (стеклянная, вентиль, умная) в сторону `d`
/// (`StraightPipeFluidTransportBehaviour.getRenderedRimAttachment`): `None`, `rim`, `partial_rim`,
/// `drain`, `partial_drain`.
pub(crate) fn straight_attachment(own: &str, n: &str, d: IVec3) -> &'static str {
    if !flow_toward(own, d) {
        return "none";
    }
    let a = base_attachment(n, d);
    let ob = kinetics::block_of(own);
    let nb = kinetics::block_of(n);
    if a == "rim" && ob == VALVE {
        return "none";
    }
    if a == "rim" && ob != GLASS && nb == GLASS {
        return "partial_rim";
    }
    if a == "rim" && nb == PIPE {
        return "none";
    }
    let axis = axis_pipe(own);
    if axis.is_some() && axis == axis_pipe(n) {
        return "none";
    }
    if nb == VALVE && crate::pipes::pipe_axis(n) == Some(kinetics::axis_sign(d).0) {
        return "none";
    }
    match a {
        "rim" => "partial_rim",
        "drain" => "partial_drain",
        _ => "none",
    }
}

/// Вид конца трубы в корпусе: только фланец к ёмкости.
pub(crate) fn encased_attachment(own: &str, n: &str, d: IVec3) -> &'static str {
    if !flag(own, dir_name(d)) || base_attachment(n, d) != "drain" {
        return "none";
    }
    "drain"
}

/// Состояние трубы в `pos` по соседям (`FluidPipeBlock.updateBlockState`): одно соединение —
/// открыт и противоположный конец; ни одного — прежнее (или вдоль `axis_hint`). У каждой
/// стороны: `false`, `true`, `rim` или `drain` (модели — assets/create/blockstates/fluid_pipe.json).
pub(crate) fn pipe_state(read: &dyn Fn(IVec3) -> String, pos: IVec3, old: Option<&str>, axis_hint: IVec3) -> String {
    pipe_state_rule(read,pos,old,axis_hint,|_,_|true,None)
}

/// Remote bracket vetoes lateral topology, while a local bracket holds the existing
/// two opposite ports. End-rim appearance can still respond to changing neighbors.
pub(crate) fn pipe_state_live(h:&dyn Host,l:LevelRef,pos:IVec3,old:Option<&str>,hint:IVec3)->String {
    let read=|q|crate::transport::state_at(h,l,q);
    let permits=|d:IVec3,n:&str|{
        let a=kinetics::axis_sign(d).0;
        if kinetics::block_of(n)!=PIPE{return true;}
        crate::brackets::pipe_lock(h,l,pos+d,n).is_none_or(|locked|locked==a)
    };
    let locked=old.and_then(|s|crate::brackets::pipe_lock(h,l,pos,s));
    pipe_state_rule(&read,pos,old,hint,permits,locked)
}

fn pipe_state_rule(
    read: &dyn Fn(IVec3)->String,
    pos: IVec3, old: Option<&str>, axis_hint:IVec3,
    permits: impl Fn(IVec3,&str)->bool,
    locked: Option<usize>,
) -> String {
    let near: Vec<(IVec3, String)> = DIRS.iter().map(|d| (*d, read(pos + *d))).collect();
    let open: Vec<IVec3> = near.iter().filter(|(d, n)| permits(*d,n)&&attaches(n, *d)).map(|(d, _)| *d).collect();
    // `FluidPropagator.getStraightPipeAxis`: все открытые стороны на одной оси.
    let straight = match open.as_slice() {
        [] => Some(kinetics::axis_sign(axis_hint).0),
        [a, rest @ ..] => rest.iter().all(|d| kinetics::axis_sign(*d).0 == kinetics::axis_sign(*a).0).then_some(kinetics::axis_sign(*a).0),
    };
    let mut sides: Vec<(IVec3, &str)> = near.iter().map(|(d,n)|{
        let a=kinetics::axis_sign(*d).0;
        let permit=permits(*d,n);
        let attachment=if let Some(lock)=locked {
            if a!=lock {"false"}
            else if !permit||!attaches(n,*d) {"rim"}
            else {let r=attachment(n,*d,Some(lock)); if r=="false" {"rim"}else{r}}
        } else if permit {attachment(n,*d,straight)} else {"false"};
        (*d,attachment)
    }).collect();
    let on: Vec<IVec3> = sides.iter().filter(|(_, a)| *a != "false").map(|(d, _)| *d).collect();
    if on.is_empty() {
        if let Some(old) = old {
            return old.to_owned();
        }
        for (d, a) in sides.iter_mut() {
            if *d == axis_hint || *d == -axis_hint {
                *a = "rim";
            }
        }
    } else if on.len() == 1 {
        for (d, a) in sides.iter_mut() {
            if *d == -on[0] {
                *a = "rim";
            }
        }
    }
    let mut s = format!("{PIPE}[");
    for (i, d) in [IVec3::NEG_Y, IVec3::X, IVec3::NEG_Z, IVec3::Z, IVec3::Y, IVec3::NEG_X].iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        let a = sides.iter().find(|(x, _)| x == d).map_or("false", |x| x.1);
        s.push_str(&format!("{}={a}", dir_name(*d)));
    }
    let wet = old.is_some_and(|o| flag(o, "waterlogged"));
    s.push_str(&format!(",waterlogged={wet}]"));
    s
}

/// Ставят ли блок в исходник воды (тогда он встаёт залитым, `SimpleWaterloggedBlock`).
pub(crate) fn placed_in_water(level: &dyn mod_api::LevelHost, pos: IVec3) -> bool {
    let s = level.block_state(pos.to_array()).and_then(|b| level.state_string(b)).unwrap_or_default();
    kinetics::block_of(&s) == "minecraft:water" && kinetics::prop(&s, "level") == Some("0")
}

/// Открыта ли труба в сторону `d` (любое соединение, кроме `false`).
fn pipe_open(s: &str, d: IVec3) -> bool {
    kinetics::block_of(s) == PIPE && kinetics::prop(s, dir_name(d)).is_some_and(|v| v != "false")
}

/// Блок сети труб (не насос и не ёмкость): обычная, стеклянная, в корпусе, умная труба, вентиль.
pub(crate) fn is_conduit(s: &str) -> bool {
    matches!(kinetics::block_of(s), PIPE | GLASS | ENCASED | SMART | VALVE)
}

/// Пропускает ли звено сети жидкость в сторону `d`: открыт ли конец; закрытый вентиль
/// (`FluidValveBlock.ENABLED`) не пропускает ничего.
fn conduit_open(s: &str, d: IVec3) -> bool {
    if kinetics::block_of(s) == VALVE && !flag(s, "enabled") {
        return false;
    }
    flow_toward(s, d)
}

// ───────────────────────── хранилища ─────────────────────────

#[derive(Clone, Default)]
struct Store {
    loaded: bool,
    fluid: Option<(FluidKind, u32)>,
    /// Предмет на сливе.
    item: Option<ItemStack>,
    /// Таймер разлива/слива: −1 — ждёт, иначе тики до конца (действие на 5).
    timer: i32,
    /// Output for the current spout cycle has already consumed its fluid.
    spout_served: bool,
    /// `customProcess`: разливатель льёт в блок мира, а не в предмет. Не сохраняется, как в Create.
    pour: bool,
    spout_foods: u8,
    /// Когда начался разлив (клиенту — анимация).
    since: i64,
    /// Слив: где предмет на пути (`TransportedItemStack.beltPosition`, 0 — край входа, ½ — центр,
    /// 1 — край выхода), куда он едет (`insertedFrom`; ноль — положен сверху, стоит в центре) и
    /// номер появления (клиенту — начать анимацию заново).
    along: f32,
    dir: IVec3,
    ins: i32,
    save: bool,
    sync: bool,
}

/// Клиент: жидкость и вместимость бака, дозатора или слива; None — другой блок.
#[allow(clippy::type_complexity)]
pub(crate) fn client_contents(host: &dyn ClientHost, p: IVec3, state: &str) -> Option<(Option<(FluidKind, u32)>, u32)> {
    let level = host.local_player()?.entity().level(host)?;
    let shown = |q: IVec3| -> Option<(FluidKind, u32)> {
        let data = host.block_entity(level, q.to_array())?.data(host)?;
        let c = data.get(&SHOW_KEY.into())?;
        match (c.get("F"), c.get("A")) {
            (Some(Tag::String(f)), Some(Tag::Int(a))) if *a > 0 => Some((FluidKind::from_tag(f.to_string_lossy(), c.get("FC"))?, *a as u32)),
            _ => None,
        }
    };
    match kinetics::block_of(state) {
        SPOUT => Some((shown(p), SPOUT_CAP)),
        DRAIN => Some((shown(p), DRAIN_CAP)),
        b if boils(b) => {
            let cells = tank_cells_at(host, level, p);
            let mut sum: Option<(FluidKind, u32)> = None;
            for (kind, n) in cells.iter().filter_map(|c| shown(*c)) {
                sum = Some((kind, n + sum.map_or(0, |s| s.1)));
            }
            Some((sum, cells.len() as u32 * tank_cap()))
        }
        _ => None,
    }
}

/// Mounted tank queries use the actual FluidKind rather than a string key:
/// a potion tag and a plain potion-fluid ID are not the same train cargo.
pub(crate) fn mounted_tank(host:&dyn Host,level:LevelRef,dim:&str,p:IVec3)->Option<(FluidKind,u32)> {
    let cells=tank_cells_at(host,level,p);
    if crate::steam::active(dim,&cells){return None;}
    tank_total(host,level,&cells).flatten()
}
pub(crate) fn observed_tanks(host: &dyn Host, level: LevelRef, dim: &str, p: IVec3, block: &str) -> Vec<(Option<(String, u32)>, u32)> {
    match block {
        b if is_tank(b) => {
            let cells = tank_cells_at(host, level, p);
            if crate::steam::active(dim, &cells) { return vec![(None, 10000)]; }
            tank_total(host, level, &cells).map(|t| vec![(t.map(|(f,a)|(f.id().into(),a)), cells.len() as u32 * tank_cap())]).unwrap_or_default()
        }
        SPOUT | DRAIN => with_store(dim, p, |s| vec![(s.fluid.as_ref().map(|(f,a)|(f.id().into(),*a)), if block == SPOUT { SPOUT_CAP } else { DRAIN_CAP })]).unwrap_or_default(),
        HOSE => vec![crate::hose::observed(host, level, dim, p)],
        crate::processing::BASIN => crate::processing::observed_tanks(dim, p),
        _ => Vec::new(),
    }
}

pub(crate) fn drain_item(dim: &str, p: IVec3) -> Option<ItemStack> {
    with_store(dim, p, |s| s.item.clone().filter(|_| (s.along - 0.5).abs() < 0.45)).flatten()
}

// Жидкости на пройденных за последний тик участках. Не учитываем тупики и пробные переливы.
type FlowMap = HashMap<String, HashMap<IVec3, Vec<FluidKind>>>;
static FLOWS: LazyLock<Mutex<FlowMap>> = LazyLock::new(|| Mutex::new(HashMap::new()));

pub(crate) fn observed_rich_flow(dim: &str, p: IVec3) -> Vec<FluidKind> {
    FLOWS.lock().unwrap_or_else(|e| e.into_inner()).get(dim).and_then(|v| v.get(&p)).cloned().unwrap_or_default()
}

pub(crate) fn observed_flow(dim: &str, p: IVec3) -> Vec<String> {
    observed_rich_flow(dim,p).iter().map(|f| f.id().into()).collect()
}

impl Store {
    fn touched(&mut self) {
        self.save = true;
        self.sync = true;
    }
}

type Stores = HashMap<(String, IVec3), Store>;
static REFORM: LazyLock<Mutex<HashSet<(String,IVec3)>>> = LazyLock::new(||Mutex::new(HashSet::new()));
static STORES: Mutex<Option<Stores>> = Mutex::new(None);
/// Буферы открытых концов труб: клетка пространства → жидкость (`OpenEndedPipe`, до 1000 мБ).
static OPEN: Mutex<Option<HashMap<(String, IVec3), (FluidKind, u32)>>> = Mutex::new(None);

fn stores<R>(f: impl FnOnce(&mut Stores) -> R) -> R {
    let mut g = STORES.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(HashMap::new))
}

fn with_store<R>(dim: &str, p: IVec3, f: impl FnOnce(&mut Store) -> R) -> Option<R> {
    stores(|m| m.get_mut(&(dim.to_owned(), p)).filter(|s| s.loaded).map(f))
}

pub(crate) fn clear_server() {
    crate::hose::clear_server();
    crate::steam::clear();
    REFORM.lock().unwrap_or_else(|e|e.into_inner()).clear();
    FILLED.lock().unwrap_or_else(|e|e.into_inner()).clear();
    *SIGNALS.lock().unwrap_or_else(|e|e.into_inner())=None;
    FLOWS.lock().unwrap_or_else(|e| e.into_inner()).clear();
    CLASHES.lock().unwrap_or_else(|e| e.into_inner()).clear();
    *STORES.lock().unwrap_or_else(|e| e.into_inner()) = None;
    *OPEN.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// Бак или разливатель заменён другим блоком (`setblock`, взрыв, поршень): его жидкость
/// пропадает вместе с блок-сущностью. Слив не трогаем — его предмет выпадает в
/// `on_destroyed_by_player`.
pub(crate) fn block_replaced(dim: &str, p: IVec3, old: &str, new: &str) {
    crate::brackets::pipe_changed(dim,p,old,new);
    let (o, n) = (kinetics::block_of(old), kinetics::block_of(new));
    if o == HOSE && n != HOSE { crate::hose::forget(dim, p); }
    if o != n && o == SPOUT {
        stores(|m| m.remove(&(dim.to_owned(), p)));
    }
}

pub(crate) fn sweep(host: &dyn Host, dim: &str, level: LevelRef) {
    crate::steam::sweep(host, dim, level);
    stores(|m| m.retain(|(d, p), _| d != dim || matches!(kinetics::block_of(&state_at(host, level, *p)), SPOUT | DRAIN)));
}

fn load_cycle(c: &Compound, s: &mut Store) {
    if let (Some(Tag::String(f)), Some(Tag::Int(a))) = (c.get(&"Fluid".into()), c.get(&"Amount".into()))
        && *a > 0
    {
        s.fluid = FluidKind::from_tag(f.to_string_lossy(),c.get(&"Components".into())).map(|f|(f,*a as u32));
    }
    if let Some(Tag::Int(t)) = c.get(&"Timer".into()) {
        s.timer = *t;
    }
    s.spout_served = matches!(c.get(&"SpoutServed".into()), Some(Tag::Byte(1)));
    s.spout_foods = match c.get(&"SpoutFoods".into()) {
        Some(Tag::Byte(bits)) => (*bits as u8) & 0b111,
        _ => 0,
    };
}

fn load(host: &dyn Host, nbt: &Compound, s: &mut Store) {
    s.timer = -1;
    let Some(Tag::Compound(c)) = nbt.get(&SAVE_KEY.into()) else { return };
    load_cycle(c, s);
    if let Some(Tag::Compound(i)) = c.get(&"Item".into()) {
        s.item = ItemStack::from_nbt(host, i);
    }
    if let Some(Tag::Float(a)) = c.get(&"Along".into()) {
        s.along = f32::from_bits(*a);
    }
    if let (Some(Tag::Int(x)), Some(Tag::Int(z))) = (c.get(&"DX".into()), c.get(&"DZ".into())) {
        s.dir = IVec3::new(*x, 0, *z);
    }
}

fn save_cycle(c: &mut Compound, s: &Store) {
    if let Some((f, a)) = &s.fluid {
        c.insert("Fluid".into(), Tag::String(f.id().into()));
        c.insert("Amount".into(), Tag::Int(*a as i32));
        if let Some(data)=f.tag() { c.insert("Components".into(),data); }
    }
    c.insert("Timer".into(), Tag::Int(s.timer));
    if s.spout_served { c.insert("SpoutServed".into(), Tag::Byte(1)); }
    if s.spout_foods != 0 { c.insert("SpoutFoods".into(), Tag::Byte(s.spout_foods as i8)); }
}

fn save(host: &dyn Host, s: &Store) -> Compound {
    let mut c = Compound::new();
    save_cycle(&mut c, s);
    if let Some(n) = s.item.as_ref().and_then(|i| i.to_nbt(host)) {
        c.insert("Item".into(), Tag::Compound(n));
    }
    c.insert("Along".into(), Tag::Float(s.along.to_bits()));
    c.insert("DX".into(), Tag::Int(s.dir.x));
    c.insert("DZ".into(), Tag::Int(s.dir.z));
    c
}

fn show(host: &dyn Host, s: &Store) -> Compound {
    let mut c = Compound::new();
    if let Some((f, a)) = &s.fluid {
        c.insert("F".into(), Tag::String(f.id().into()));
        c.insert("A".into(), Tag::Int(*a as i32));
        if let Some(data)=f.tag() { c.insert("FC".into(),data); }
    }
    if let Some(i) = &s.item {
        c.insert("Item".into(), Tag::String(i.item().id(host).as_str().into()));
        c.insert("Count".into(), Tag::Int(i.count() as i32));
    }
    c.insert("Timer".into(), Tag::Int(s.timer));
    c.insert("Since".into(), Tag::Long(s.since));
    c.insert("Along".into(), Tag::Float(s.along.to_bits()));
    c.insert("DX".into(), Tag::Int(s.dir.x));
    c.insert("DZ".into(), Tag::Int(s.dir.z));
    c.insert("Ins".into(), Tag::Int(s.ins));
    // Остановится ли въезжающий предмет в центре (его можно слить).
    let stop = s.along < 0.5 && s.item.as_ref().is_some_and(|i| emptying(host,i).is_some());
    c.insert("Stop".into(), Tag::Byte(stop as i8));
    c
}

// ───────────────────────── бак: конструкция ─────────────────────────

/// Бак, творческий бак (`FluidTankBlock`, `creative`) или лежачий бак аддона (`api::fluids::lying_tank`).
pub(crate) fn is_tank(b: &str) -> bool {
    b == TANK || b == CREATIVE_TANK || lying(b).is_some()
}

fn is_creative(b: &str) -> bool {
    b == CREATIVE_TANK || lying(b).is_some_and(|l| l.creative)
}

/// Из такого бака получается котёл с двигателями.
pub(crate) fn boils(b: &str) -> bool {
    is_tank(b) && !is_creative(b)
}

fn key_of(b: &str) -> Option<mod_api::BlockKey> {
    match b {
        TANK => TANK_KEY.get().cloned(),
        CREATIVE_TANK => CREATIVE_KEY.get().cloned(),
        _ => lying(b).map(|l| l.key.clone()),
    }
}

/// Как стоит бак: куда идёт его длина, столбцы (`col`) и ряды (`row`) и какие свойства отмечают концы.
/// У стоячего бака длина — вверх, у лежачего — по `axis`, а ряды — вверх.
pub(crate) struct Frame {
    pub along: IVec3,
    pub across: IVec3,
    pub up: IVec3,
    pub start: &'static str,
    pub end: &'static str,
}

pub(crate) fn frame(s: &str) -> Frame {
    let (along, across) = match kinetics::prop(s, "axis") {
        Some("x") => (IVec3::X, IVec3::Z),
        Some("z") => (IVec3::Z, IVec3::X),
        _ => return Frame { along: IVec3::Y, across: IVec3::X, up: IVec3::Z, start: "bottom", end: "top" },
    };
    Frame { along, across, up: IVec3::Y, start: "negative", end: "positive" }
}

/// Клетка, которая держит данные всего бака.
pub(crate) fn is_base(s: &str) -> bool {
    is_tank(kinetics::block_of(s)) && flag(s, frame(s).start) && num(s, "col") == 0 && num(s, "row") == 0
}

/// Клетки одного бака: тот же блок с той же осью.
fn alike(a: &str, b: &str) -> bool {
    kinetics::block_of(a) == kinetics::block_of(b) && kinetics::prop(a, "axis") == kinetics::prop(b, "axis")
}

/// FluidTankBlockEntity.getControllerBE. Свисткам нужен только контроллер,
/// поэтому при воспроизведении звука не обходим все 288 клеток большого бака.
fn tank_base(read: &dyn Fn(IVec3) -> String, p: IVec3) -> Option<(String, IVec3, i32)> {
    let s = read(p);
    if !is_tank(kinetics::block_of(&s)) {
        return None;
    }
    let f = frame(&s);
    let w = num(&s, "width").clamp(1, 3);
    let mut base = p - f.across * num(&s, "col").min(w - 1) - f.up * num(&s, "row").min(w - 1);
    for _ in 0..cfg::FLUID_TANK_MAX_HEIGHT.get() {
        if !flag(&read(base), f.start) && alike(&read(base - f.along), &s) {
            base -= f.along;
        } else {
            break;
        }
    }
    Some((s, base, w))
}

pub(crate) fn tank_base_at(host: &dyn Host, level: LevelRef, p: IVec3) -> Option<IVec3> {
    tank_base(&|q| state_at(host, level, q), p).map(|(_, base, _)| base)
}

/// Блоки бака с `p`, снизу вверх (по свойствам блоков).
fn tank_cells(read: &dyn Fn(IVec3) -> String, p: IVec3) -> Vec<IVec3> {
    let Some((own, base, w)) = tank_base(read, p) else { return Vec::new() };
    let f = frame(&own);
    let is_tank = |q: IVec3| alike(&read(q), &own);
    let mut h = 1;
    while h < cfg::FLUID_TANK_MAX_HEIGHT.get() && !flag(&read(base + f.along * (h - 1)), f.end) && is_tank(base + f.along * h) {
        h += 1;
    }
    let mut cells = Vec::new();
    for y in 0..h {
        for z in 0..w {
            for x in 0..w {
                let q = base + f.across * x + f.along * y + f.up * z;
                if is_tank(q) {
                    cells.push(q);
                }
            }
        }
    }
    if cells.is_empty() {
        cells.push(p);
    }
    cells
}

/// Окошко блока бака (`FluidTankBlock.Shape`): у ширины 1 — везде, у 2 — угловые, у 3 —
/// середины сторон.
pub(crate) fn tank_shape(w: i32, col: i32, row: i32) -> &'static str {
    match w {
        1 => "window",
        2 => match (row, col) {
            (0, 0) => "window_nw",
            (0, _) => "window_ne",
            (_, 0) => "window_sw",
            _ => "window_se",
        },
        _ => {
            if ((col - 1).abs() - (row - 1).abs()).abs() == 1 {
                "window"
            } else {
                "plain"
            }
        }
    }
}

/// Вид окон лежачего бака (`FluidVesselBlockEntity.WindowType`): 0 — нет, 1 — во всю длину, 2 — по одному
/// у концов, 3 — на третях, 4 — полоса посередине. Нет отметки — 1, как у нового бака.
const WINDOW_KEY: &str = "PbWindow";

fn windows_in(nbt: &Compound) -> i32 {
    match nbt.get(&WINDOW_KEY.into()) {
        Some(Tag::Int(v)) => *v,
        _ => 1,
    }
}

fn windows_at(host: &dyn Host, level: LevelRef, p: IVec3) -> i32 {
    host.block_entity(level, p.to_array()).and_then(|b| b.data(host)).map_or(1, |n| windows_in(&n))
}

/// `FluidVesselBlockEntity.setWindows`: `l` — место по длине `len`.
fn lying_shape(kind: i32, w: i32, len: i32, l: i32, col: i32, row: i32) -> &'static str {
    let side = col == 0 || col == w - 1;
    let level = if w == 1 { 0 } else if row == 0 { 1 } else if row == w - 1 { 3 } else { 2 };
    match kind {
        0 => "plain",
        4 => if row == w / 2 { "window" } else { "plain" },
        k if k == 1 || len <= 1 => if side { ["window", "window_top", "window_middle", "window_bottom"][level] } else { "plain" },
        k => {
            let off = if k == 2 { 0 } else { (len / 3 - 1).max(1) };
            if side && (l == off || l == len - 1 - off) {
                ["window_single", "window_top_single", "window_middle_single", "window_bottom_single"][level]
            } else {
                "plain"
            }
        }
    }
}

/// Следующий вид окон от ключа (`toggleWindows`): виды, которым бак мал, пропускаются.
fn next_windows(kind: i32, w: i32, len: i32) -> i32 {
    (kind + 1..=4).find(|k| match k {
        2 => len >= 2,
        3 => len >= 3,
        4 => w == 3,
        _ => true,
    }).unwrap_or(0)
}

/// Записать лежачему баку вид окон; `cells` — все его клетки, первая — угол.
fn set_windows(host: &mut dyn ServerHost, level: LevelRef, cells: &[IVec3], kind: i32) {
    let Some(&base) = cells.first() else { return };
    let own = state_at(host, level, base);
    let f = frame(&own);
    let w = num(&own, "width").clamp(1, 3);
    let len = cells.len() as i32 / (w * w);
    for &q in cells {
        let state = state_at(host, level, q);
        let shape = lying_shape(kind, w, len, (q - base).dot(f.along), num(&state, "col"), num(&state, "row"));
        if windows_at(host, level, q) != kind && let Some(be) = host.block_entity(level, q.to_array()) {
            let mut data = Compound::new();
            data.insert(WINDOW_KEY.into(), Tag::Int(kind));
            let _ = be.merge_data(host, data);
            host.block_entity_sync(q.to_array());
        }
        if kinetics::prop(&state, "shape") != Some(shape)
            && let Some(id) = host.block_state_id(&plotsrv::with_prop(&state, "shape", shape))
        {
            let _ = level.set_block(host, q.to_array(), id, BlockUpdateFlags::CLIENTS);
        }
    }
}

/// Котёл заработал: стенки закрываются и сами уже не откроются.
pub(crate) fn close_windows(host: &mut dyn ServerHost, level: LevelRef, cells: &[IVec3], nbt: &mut Compound) {
    let open = cells.iter().any(|&q| kinetics::prop(&state_at(host, level, q), "shape").is_some_and(|v| v != "plain"));
    let Some(&base) = cells.first() else { return };
    if lying(kinetics::block_of(&state_at(host, level, base))).is_some() {
        if open || windows_in(nbt) != 0 {
            set_windows(host, level, cells, 0);
            nbt.insert(WINDOW_KEY.into(), Tag::Int(0));
        }
    } else if open {
        shut(host, level, cells);
    }
}

fn shut(host: &mut dyn ServerHost, level: LevelRef, cells: &[IVec3]) {
    for &q in cells {
        let old = state_at(host, level, q);
        if kinetics::prop(&old, "shape") != Some("plain")
            && let Some(id) = host.block_state_id(&plotsrv::with_prop(&old, "shape", "plain"))
        {
            let _ = level.set_block(host, q.to_array(), id, BlockUpdateFlags::CLIENTS);
        }
    }
}

/// FluidTankBlockEntity.toggleWindows: у котла стенки всегда закрыты.
pub(crate) fn toggle_windows(host: &mut dyn ServerHost, level: LevelRef, dim: &str, p: IVec3) {
    let cells = tank_cells_at(host, level, p);
    if crate::steam::active(dim, &cells) { return; }
    let own = state_at(host, level, p);
    if lying(kinetics::block_of(&own)).is_some() {
        let w = num(&own, "width").clamp(1, 3);
        let next = next_windows(windows_at(host, level, cells[0]), w, cells.len() as i32 / (w * w));
        set_windows(host, level, &cells, next);
        return;
    }
    let open = !cells.iter().any(|&q| kinetics::prop(&state_at(host, level, q), "shape").is_some_and(|v| v != "plain"));
    for q in cells {
        let state = state_at(host, level, q);
        let shape = if open { tank_shape(num(&state, "width"), num(&state, "col"), num(&state, "row")) } else { "plain" };
        if kinetics::prop(&state, "shape") != Some(shape)
            && let Some(id) = host.block_state_id(&plotsrv::with_prop(&state, "shape", shape))
        {
            let _ = level.set_block(host, q.to_array(), id, BlockUpdateFlags::CLIENTS);
        }
    }
}

/// Состояние одиночного бака, каким его ставят. `axis` — у лежачего.
pub(crate) fn fresh(block: &str, axis: &str) -> String {
    if lying(block).is_some() {
        format!("{block}[axis={axis},col=0,negative=true,positive=true,row=0,shape=window,width=1]")
    } else {
        format!("{block}[bottom=true,col=0,row=0,shape=window,top=true,width=1]")
    }
}

/// Пересобрать баки вокруг `p` (`ConnectivityHandler.formMulti`): от нижнего угла — самый
/// широкий квадрат, потом высота до 32.
fn reform(host: &mut dyn ServerHost,level: LevelRef,p: IVec3) {
    let initial=state_at(&*host,level,p);
    let block=kinetics::block_of(&initial);
    if !is_tank(block) {return;}
    let f=frame(&initial);
    let lies=lying(block).is_some();
    let at=|h:&dyn Host,q:IVec3| {
        let s=state_at(h,level,q);
        alike(&s,&initial).then_some(s)
    };
    let mut cells = HashSet::from([p]);
    let mut queue = std::collections::VecDeque::from([p]);
    while let Some(q) = queue.pop_front() {
        for d in DIRS {
            let n = q + d;
            if cells.len() >= 512 || cells.contains(&n) {
                continue;
            }
            if at(&*host, n).is_some() {
                cells.insert(n);
                queue.push_back(n);
            }
        }
    }
    // The state-only scheduled hook queues this work. Use live BE contents
    // before marrying differently filled segments, never a copied inventory.
    let mut filled = HashMap::new();
    for &q in &cells {
        let Some(v)=host.block_entity(level,q.to_array()).and_then(|b|b.data(&*host)).and_then(|n|tank_cell(&n))
        else {return;};
        if let Some((f,_))=v {filled.insert(q,f);}
    }
    let material_of = |layer:IVec3,w:i32,existing:&mut Option<FluidKind>| -> bool {
        let mut trial=existing.clone();
        for z in 0..w {
            for x in 0..w {
                let Some(f)=filled.get(&(layer+f.across*x+f.up*z)) else { continue };
                if trial.as_ref().is_some_and(|a|a!=f) { return false }
                trial.get_or_insert_with(||f.clone());
            }
        }
        *existing=trial;
        true
    };
    let mut order: Vec<IVec3> = cells.iter().copied().collect();
    order.sort_by_key(|q| (q.dot(f.across), q.dot(f.up), q.dot(f.along)));
    let mut taken: HashSet<IVec3> = HashSet::new();
    let mut want: Vec<(IVec3, String)> = Vec::new();
    let mut lying_groups: Vec<(Vec<IVec3>, i32)> = Vec::new();
    for o in order {
        if taken.contains(&o) {
            continue;
        }
        let layer_ok = |taken: &HashSet<IVec3>, base: IVec3, w: i32| {
            (0..w).all(|z| (0..w).all(|x| {
                let q = base + f.across * x + f.up * z;
                cells.contains(&q) && !taken.contains(&q)
            }))
        };
        let mut material=None;
        let w = (1..=3).rev().find(|&w| layer_ok(&taken, o, w) && material_of(o,w,&mut material)).unwrap_or(1);
        let mut h = 1;
        while h < cfg::FLUID_TANK_MAX_HEIGHT.get() && layer_ok(&taken, o + f.along * h, w)
            && material_of(o + f.along * h,w,&mut material) {
            h += 1;
        }
        let mut group = Vec::new();
        for y in 0..h {
            for z in 0..w {
                for x in 0..w {
                    let q = o + f.across * x + f.along * y + f.up * z;
                    taken.insert(q);
                    group.push(q);
                    let flags = [(f.start, y == 0), (f.end, y == h - 1)].map(|(k, v)| (k, v.to_string()));
                    let places = [("width", w), ("col", x), ("row", z)].map(|(k, v)| (k, v.to_string()));
                    let mut new = initial.clone();
                    for (k, v) in flags.iter().chain(&places) {
                        new = plotsrv::with_prop(&new, k, v);
                    }
                    if !lies {
                        new = plotsrv::with_prop(&new, "shape", tank_shape(w, x, z));
                    }
                    want.push((q, new));
                }
            }
        }
        if lies {
            // `modifyExtraData`: окна есть хоть у кого-то — будут у всех; вид важнее у того, кто уже был частью бака.
            let kinds = group.iter().filter_map(|&q| {
                let s = at(&*host, q)?;
                let joined = num(&s, "width") > 1 || !(flag(&s, f.start) && flag(&s, f.end));
                Some((joined, windows_at(&*host, level, q)))
            });
            let kind = kinds.filter(|k| k.1 != 0).max_by_key(|k| k.0).map_or(0, |k| k.1);
            lying_groups.push((group, kind));
        }
    }
    for (q, new) in want {
        let Some(old) = at(&*host, q) else { continue };
        if ["width", "col", "row", f.start, f.end].iter().all(|k| kinetics::prop(&old, k) == kinetics::prop(&new, k)) {
            continue;
        }
        if let Some(id)=host.block_state_id(&new) {
            // Только клиентам: без обновлений соседей (иначе снова пересборка).
            let _=level.set_block(host,q.to_array(),id,BlockUpdateFlags::CLIENTS);
        }
    }
    let dim=level.dimension().id(&*host).unwrap_or_default();
    for (group,kind) in lying_groups {
        if !crate::steam::active(&dim,&group) {set_windows(host,level,&group,kind);}
    }
    for q in cells {filled_changed(&*host,level,q);}
}

/// Баки, у которых могла смениться заполненность: их компараторы проверит тик.
static FILLED: Mutex<Vec<(String, IVec3)>> = Mutex::new(Vec::new());
/// Последний объявленный сигнал бака по его первой клетке.
static SIGNALS: Mutex<Option<HashMap<(String, IVec3), (usize, i32)>>> = Mutex::new(None);

fn filled_changed(host: &dyn Host, level: LevelRef, p: IVec3) {
    let Some(dim) = level.dimension().id(host) else { return };
    let mut list = FILLED.lock().unwrap_or_else(|e| e.into_inner());
    if !list.iter().any(|(d, q)| *q == p && *d == dim) {
        list.push((dim, p));
    }
}

/// `ComparatorUtil.fractionToRedstoneLevel`.
fn redstone(amount: u32, capacity: u32) -> i32 {
    if amount == 0 { 0 } else { (amount as f32 / capacity.max(1) as f32 * 14.0).floor() as i32 + 1 }
}

/// `onFluidStackChanged`: сигнал бака сменился — сказать у каждой его клетки.
fn announce(host: &mut dyn ServerHost, dim: &str, level: LevelRef) {
    let mine: Vec<IVec3> = {
        let mut list = FILLED.lock().unwrap_or_else(|e| e.into_inner());
        let (mine, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut *list).into_iter().partition(|(d, _)| d == dim);
        *list = rest;
        mine.into_iter().map(|(_, p)| p).collect()
    };
    let mut seen: HashSet<IVec3> = HashSet::new();
    for p in mine {
        if seen.contains(&p) {
            continue;
        }
        let cells = tank_cells_at(&*host, level, p);
        seen.extend(cells.iter().copied());
        let Some(&first) = cells.first() else { continue };
        let amount = tank_total(&*host, level, &cells).flatten().map_or(0, |(_, n)| n);
        let now = (cells.len(), redstone(amount, cells.len() as u32 * tank_cap()));
        if SIGNALS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default().insert((dim.to_owned(), first), now) == Some(now) {
            continue;
        }
        for q in cells {
            if let Some(state) = level.block_state(&*host, q.to_array()) {
                let _ = level.update_neighbors(host, q.to_array(), state, mod_api::NeighbourUpdate::OutputSignal);
            }
        }
    }
}

// The real stationary or hidden-plot BE is the sole tank owner. PbFluid is
// unchanged on disk; unlike the old STORES cache it participates in the host
// block-entity savepoint, including a nested capability probe or rollback.
fn tank_cell(nbt: &Compound) -> Option<Option<(FluidKind, u32)>> {
    let Some(raw) = nbt.get(&SAVE_KEY.into()) else { return Some(None) };
    let Tag::Compound(c) = raw else { return None };
    match (c.get(&"Fluid".into()), c.get(&"Amount".into())) {
        (None, None) | (_, Some(Tag::Int(0))) => Some(None),
        (Some(Tag::String(f)), Some(Tag::Int(a))) if (1..=tank_cap() as i32).contains(a) =>
            Some(Some((FluidKind::from_tag(f.to_string_lossy(),c.get(&"Components".into()))?, *a as u32))),
        _ => None,
    }
}

fn tank_total(host: &dyn Host, level: LevelRef, cells: &[IVec3]) -> Option<Option<(FluidKind, u32)>> {
    if cells.is_empty() { return None; }
    let mut sum: Option<(FluidKind,u32)> = None;
    for c in cells {
        let Some((f,a)) = tank_cell(&host.block_entity(level,c.to_array())?.data(host)?)? else { continue };
        match &mut sum {
            Some((last,n)) if *last==f => *n+=a,
            // Refuse to overwrite a mismatched or unavailable physical cell.
            Some(_) => return None,
            None => sum=Some((f,a)),
        }
    }
    Some(sum)
}

fn tank_shares(cells: &[IVec3], amount: u32) -> Option<Vec<(IVec3,u32)>> {
    if cells.is_empty() || amount > cells.len() as u32 * tank_cap() { return None; }
    let mut ordered=cells.to_vec();
    ordered.sort_by_key(|p|(p.y,p.z,p.x));
    ordered.dedup();
    if ordered.len()!=cells.len() { return None; }
    let mut left=amount;
    let mut shares=Vec::with_capacity(ordered.len());
    for layer in ordered.chunk_by(|a,b|a.y==b.y) {
        let n=layer.len() as u32;
        let here=left.min(n*tank_cap());
        left-=here;
        shares.extend(layer.iter().enumerate().map(|(i,p)|(*p,here/n+u32::from((i as u32)<here%n))));
    }
    Some(shares)
}

fn put_tank_cell(nbt: &mut Compound, fluid: Option<(&FluidKind,u32)>) {
    // Remove old component fields rather than merging compounds recursively.
    // A tank shares this key's schema with the old cache and saved worlds.
    let mut c=Compound::new();
    c.insert("Timer".into(),Tag::Int(-1));
    if let Some((kind,amount))=fluid.filter(|(_,a)|*a>0) {
        c.insert("Fluid".into(),Tag::String(kind.id().into()));
        c.insert("Amount".into(),Tag::Int(amount as i32));
        if let Some(data)=kind.tag(){c.insert("Components".into(),data);}
    }
    nbt.insert(SAVE_KEY.into(),Tag::Compound(c));
}

fn tank_set_in(host: &mut dyn ServerHost, tx: &Transaction, level: LevelRef, cells: &[IVec3], fluid: Option<(&FluidKind,u32)>) -> Result<(),()> {
    if host.transaction_current().as_ref()!=Some(tx) { return Err(()); }
    if fluid.is_some_and(|(f,_)|FluidKind::from_tag(f.id().to_owned(),f.tag().as_ref()).as_ref()!=Some(f)) {
        return Err(());
    }
    let shares=tank_shares(cells,fluid.map_or(0,|(_,n)|n)).ok_or(())?;
    let mut writes=Vec::new();
    for (p,share) in shares {
        let be=host.block_entity(level,p.to_array()).ok_or(())?;
        let mut nbt=be.data(&*host).ok_or(())?;
        let old=tank_cell(&nbt).ok_or(())?;
        let new=fluid.filter(|_|share>0).map(|(f,_)|(f,share));
        if old.as_ref().map(|(f,a)|(f,*a))!=new {
            put_tank_cell(&mut nbt,new);
            writes.push((be,nbt));
        }
    }
    for (be,nbt) in writes {
        // Native replace_data journals the old BE before replacing it. Unlike
        // set_changed/sync, authority is only the saved compound.
        if be.replace_data(host,nbt)!=Ok(true) { return Err(()); }
    }
    if let Some(&p)=cells.first() {filled_changed(&*host,level,p);}
    Ok(())
}

fn tank_set(host: &mut dyn ServerHost, level: LevelRef, cells: &[IVec3], fluid: Option<(&FluidKind,u32)>) -> bool {
    host.transaction(|h,tx|tank_set_in(h,tx,level,cells,fluid)).is_ok()
}

pub(crate) fn tank_cells_at(host: &dyn Host, level: LevelRef, p: IVec3) -> Vec<IVec3> {
    tank_cells(&|q| state_at(host, level, q), p)
}

/// Never expose a supposedly mounted group assembled from only the loaded
/// corner of a larger tank. Every reported cell must have consistent geometry.
fn strict_tank_cells(read:&dyn Fn(IVec3)->String,pos:IVec3)->Option<Vec<IVec3>> {
    let (own,base,width)=tank_base(read,pos)?;
    let f=frame(&own);
    if !flag(&read(base),f.start){return None;}
    let mut result=Vec::new();
    for y in 0..cfg::FLUID_TANK_MAX_HEIGHT.get() {
        let row_base=base+f.along*y;
        let top=flag(&read(row_base),f.end);
        for z in 0..width {
            for x in 0..width {
                let p=row_base+f.across*x+f.up*z;
                let s=read(p);
                if !alike(&s,&own) || num(&s,"width")!=width
                    || num(&s,"col")!=x || num(&s,"row")!=z
                    || flag(&s,f.start)!=(y==0) || flag(&s,f.end)!=top
                {return None;}
                result.push(p);
            }
        }
        if top { return result.contains(&pos).then_some(result); }
    }
    None
}

/// One real tank controller (one logical capability index). The stored
/// generation of every constituent cell rejects a torn-down/reused plot.
#[derive(Clone,Debug,PartialEq,Eq)]
pub(crate) struct TankHandle {
    level:LevelRef,
    cells:Vec<(IVec3,mod_api::BlockEntityRef)>,
    creative:bool,
}

impl TankHandle {
    pub(crate) fn at(host:&dyn Host,level:LevelRef,pos:IVec3,allowed:Option<&HashSet<IVec3>>)->Option<Self> {
        let s=state_at(host,level,pos);
        let b=kinetics::block_of(&s);
        if !is_tank(b) {return None;}
        let cells=strict_tank_cells(&|p|state_at(host,level,p),pos)?;
        if cells.is_empty() || !cells.contains(&pos)
            || allowed.is_some_and(|known|cells.iter().any(|p|!known.contains(p)))
        {return None;}
        let cells=cells.into_iter().map(|p|Some((p,host.block_entity(level,p.to_array())?))).collect::<Option<Vec<_>>>()?;
        Some(Self{level,cells,creative:is_creative(b)})
    }
    fn current(&self,host:&dyn Host)->Option<(Vec<IVec3>,Option<(FluidKind,u32)>)> {
        let dim=self.level.dimension().id(host)?;
        let cells=self.cells.iter().map(|(p,_)|*p).collect::<Vec<_>>();
        let root=*cells.first()?;
        // A changed shape or unloaded/replaced holder must never borrow fresh
        // tanks from a different contraption, even at the same coordinates.
        if strict_tank_cells(&|p|state_at(host,self.level,p),root).as_ref()!=Some(&cells) || crate::steam::active(&dim,&cells)
            || self.cells.iter().any(|(p,b)|host.block_entity(self.level,p.to_array())!=Some(*b))
        {return None;}
        let contents=tank_total(host,self.level,&cells)?;
        Some((cells,contents))
    }
    fn change(&self,host:&mut dyn ServerHost,tx:&Transaction,index:usize,res:&FluidResource,asked:u32,insert:bool)->u32 {
        if index!=0 || asked==0 || host.transaction_current().as_ref()!=Some(tx) {return 0;}
        let Some(want)=FluidKind::from_resource(&*host,res).filter(|f|f.id()!="minecraft:empty") else {return 0;};
        let Some((cells,contents))=self.current(&*host) else {return 0;};
        if self.creative {
            return if insert || contents.as_ref().is_some_and(|(f,_)|f.compatible(&*host,&want)) {asked}else{0};
        }
        let (kind,have)=match contents {
            Some((f,a)) if f.compatible(&*host,&want)=>(f,a),
            Some(_)=>return 0,
            None=>(want,0),
        };
        let n=asked.min(if insert {cells.len() as u32*tank_cap()-have}else{have});
        let new=if insert {have+n}else{have-n};
        if n==0 || !tank_set(host,self.level,&cells,Some((&kind,new))) {0}else{n}
    }
}
impl ResourceHandler<FluidResource> for TankHandle {
    fn size(&self,host:&mut dyn ServerHost)->usize {usize::from(self.current(&*host).is_some())}
    fn resource(&self,host:&mut dyn ServerHost,index:usize)->Option<FluidResource> {
        (index==0).then_some(())?;
        self.current(&*host)?.1?.0.resource(&*host)
    }
    fn amount(&self,host:&mut dyn ServerHost,index:usize)->u32 {
        if index!=0 {return 0;}
        self.current(&*host).and_then(|(_,stored)|stored).map_or(0,|(_,a)|a)
    }
    fn capacity(&self,host:&mut dyn ServerHost,index:usize,res:&FluidResource)->u32 {
        if index!=0 || FluidKind::from_resource(&*host,res).is_none_or(|x|x.id()=="minecraft:empty") {return 0;}
        self.current(&*host).map_or(0,|(cells,_)|cells.len() as u32*tank_cap())
    }
    fn insert(&self,h:&mut dyn ServerHost,tx:&Transaction,index:usize,r:&FluidResource,n:u32)->u32 {self.change(h,tx,index,r,n,true)}
    fn extract(&self,h:&mut dyn ServerHost,tx:&Transaction,index:usize,r:&FluidResource,n:u32)->u32 {self.change(h,tx,index,r,n,false)}
}

/// Get one mounted capability per real tank group. A controller straddling
/// another plot or missing a physical BE is unavailable, not copied.
pub(crate) fn mounted_tanks(host:&dyn Host,level:LevelRef,cells:&HashSet<IVec3>)->Vec<TankHandle> {
    let mut sorted:Vec<_>=cells.iter().copied().collect();
    sorted.sort_by_key(|p|(p.x,p.y,p.z));
    sorted.into_iter().filter_map(|p|{
        let root=tank_base_at(host,level,p)?;
        (root==p).then_some(())?;
        TankHandle::at(host,level,p,Some(cells))
    }).collect()
}

// ───────────────────────── концы сети ─────────────────────────

/// Куда труба (или насос) подаёт и откуда берёт.
#[derive(Clone, Debug, PartialEq)]
enum End {
    Hose(IVec3),
    Tank(IVec3),
    Basin(IVec3),
    Spout(IVec3),
    Drain(IVec3),
    Pfi(IVec3, Direction),
    /// Ёмкость другого мода, со стороны.
    Foreign(IVec3, Direction),
    /// Открытый конец: клетка пространства.
    Open(IVec3, IVec3),
}

/// Можно ли поставить сюда жидкость (`OpenEndedPipe`: заменяемое или не источник).
pub(crate) fn open_space(host: &dyn Host, level: LevelRef, p: IVec3) -> bool {
    let s = state_at(host, level, p);
    let b = kinetics::block_of(&s);
    matches!(
        b,
        "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air" | "minecraft:water" | "minecraft:lava" | crate::material_fluids::HONEY | crate::material_fluids::CHOCOLATE | "minecraft:short_grass" | "minecraft:tall_grass" | "minecraft:fern" | "minecraft:large_fern" | "minecraft:dead_bush" | "minecraft:seagrass" | "minecraft:tall_seagrass" | "minecraft:snow"
    ) || crate::api::fluids::placeable(b)
        || kinetics::prop(&s, "waterlogged").is_some()
        || level.block_state(host, p.to_array()).and_then(|b| host.block_states().replaceable(b)) == Some(true)
}

/// Конец сети в `n`, к которому подошли по направлению `d`.
fn end_at(host: &mut dyn ServerHost, level: LevelRef, n: IVec3, d: IVec3) -> Option<End> {
    let s = state_at(&*host, level, n);
    match kinetics::block_of(&s) {
        b if is_tank(b) => return Some(End::Tank(n)),
        crate::processing::BASIN => return (d != IVec3::Y).then_some(End::Basin(n)),
        SPOUT => return (d != IVec3::Y).then_some(End::Spout(n)),
        DRAIN => return (d != IVec3::NEG_Y).then_some(End::Drain(n)),
        HOSE => return crate::hose::has_pipe_towards(&s, -d).then_some(End::Hose(n)),
        PFI => return Some(End::Pfi(n,direction(-d))),
        PUMP => return None,
        b if is_conduit(b) => return None,
        _ => {}
    }
    let side = direction(-d);
    if level.capability(host, &FLUIDS, n.to_array(), Some(side)).is_some() {
        return Some(End::Foreign(n, side));
    }
    (open_space(&*host, level, n) || vanilla_drain_target(&s))
        .then_some(End::Open(n, n - d))
}

// Create's VanillaFluidTargets: these hold drainable fluid despite not having
// a FluidState source; an unfilled hive/cauldron isn't silently treated as air.
fn vanilla_drain_target(state: &str) -> bool {
    kinetics::prop(state, "honey_level").is_some()
        || matches!(kinetics::block_of(state), "minecraft:cauldron" | "minecraft:lava_cauldron" | "minecraft:water_cauldron")
}

fn vanilla_drain(state: &str) -> Option<(&'static str, u32, String, bool)> {
    if kinetics::prop(state, "honey_level").and_then(|s| s.parse::<u32>().ok()).is_some_and(|n| n >= 5) {
        return Some(("create:honey", 250, plotsrv::with_prop(state, "honey_level", "0"), true));
    }
    match kinetics::block_of(state) {
        "minecraft:lava_cauldron" => Some(("minecraft:lava", BUCKET, "minecraft:cauldron".to_owned(), false)),
        "minecraft:water_cauldron" if kinetics::prop(state, "level") == Some("3") =>
            Some(("minecraft:water", BUCKET, "minecraft:cauldron".to_owned(), false)),
        _ => None,
    }
}

fn pipe_supply(host: &dyn ServerHost, level: LevelRef, pipe: IVec3, event: crate::advancements::Builtin) {
    if kinetics::block_of(&state_at(host, level, pipe)) == PIPE {
        crate::advancements::machine_event(host, level, pipe.to_array(), event);
    }
}

pub(crate) fn same(host: &dyn Host, a: &str, b: &str) -> bool {
    a == b || host.fluid_is_same(a, b)
}

/// Налить в конец; ответ — сколько вошло (или вошло бы при `simulate`).
fn fill(host: &mut dyn ServerHost, level: LevelRef, dim: &str, e: &End, fluid: &FluidKind, amount: u32, simulate: bool) -> u32 {
    if amount == 0 {
        return 0;
    }
    match e {
        End::Tank(p) => {
            let cells = tank_cells_at(&*host, level, *p);
            if let Some(n) = crate::steam::supply(dim, &cells, fluid.matches_plain(host,"minecraft:water"), amount, simulate) {
                return n;
            }
            // `CreativeSmartFluidTank.fill`: принимает всё и ничего не хранит.
            if is_creative_tank(&*host, level, *p) {
                return amount;
            }
            let Some(cur) = tank_total(&*host, level, &cells) else { return 0 };
            let cap = cells.len() as u32 * tank_cap();
            let have = match &cur {
                Some((f, a)) if !f.compatible(&*host,fluid) => {
                    if *a > 0 {
                        return 0;
                    }
                    0
                }
                Some((_, a)) => *a,
                None => 0,
            };
            let n = amount.min(cap.saturating_sub(have));
            let kind=cur.as_ref().map_or(fluid,|(kind,_)|kind);
            if !simulate && n > 0 && !tank_set(host,level,&cells,Some((kind,have+n))) { return 0; }
            n
        }
        End::Hose(p) if fluid.is_plain() => crate::hose::fill(host, level, dim, *p, fluid.id(), amount, simulate),
        End::Basin(p) => crate::processing::basin_fill(&*host, dim, *p, fluid, amount, simulate),
        End::Hose(_) => 0,
        End::Spout(p) | End::Drain(p) => {
            let cap = if matches!(e, End::Spout(_)) { SPOUT_CAP } else { DRAIN_CAP };
            let h: &dyn ServerHost = host;
            with_store(dim, *p, |s| {
                let have = match &s.fluid {
                    Some((f, a)) if f.compatible(h,fluid) => *a,
                    Some(_) => return 0,
                    None => 0,
                };
                let n = amount.min(cap.saturating_sub(have));
                if !simulate && n > 0 {
                    s.fluid = Some((fluid.clone(), have + n));
                    s.touched();
                }
                n
            })
            .unwrap_or(0)
        }
        End::Foreign(p, side) | End::Pfi(p, side) => {
            let Some(res) = fluid.resource(host) else { return 0 };
            let Some(cap) = level.capability(host, &FLUIDS, p.to_array(), Some(*side)) else { return 0 };
            let mut went = 0;
            let wrote=host.transaction(|h,tx|{
                went=cap.insert_any(h,tx,&res,amount);
                if simulate || went>amount {Err(())} else {Ok(())}
            });
            if went>amount || (!simulate && wrote.is_err()) {0}else{went}
        }
        End::Open(p, pipe) => {
            if !crate::openpipe::accepts(host, level, *p, fluid) {
                return 0;
            }
            let key = (dim.to_owned(), *p);
            let mut buf = open_buffer(&key);
            // Прежнее содержимое с блоком жидкости: тогда эффект не ограничивает подачу.
            let solid = buf.as_ref().is_some_and(|(f, _)| crate::material_fluids::is_placeable(f.id()));
            if buf.as_ref().is_some_and(|(f, _)| !f.compatible(&*host, fluid)) {
                set_open(dim, *p, fluid, 0);
                buf = None;
            }
            let mut have = buf.map_or(0, |b| b.1);
            // Полный буфер ждёт места (клетку заняли): как только оно освободится — ставим
            // блок, иначе труба больше никогда не примет ни капли.
            // И примерка (`simulate`) должна видеть это место, иначе насос не дойдёт до налива.
            if have >= BUCKET && (simulate || crate::openpipe::provide(host, level, *p, fluid)) {
                have = 0;
            }
            let handled = crate::openpipe::has_effect(&*host, fluid);
            // `OpenEndFluidHandler.fill`: жидкость с действием, но без блока, идёт по 1 мБ.
            let amount = if handled && !solid { 1 } else { amount };
            let n = amount.min(BUCKET.saturating_sub(have));
            if simulate {
                return n;
            }
            if handled {
                crate::openpipe::apply(host, level, *p, p.y < pipe.y, fluid);
            }
            let mut total = have + n;
            // Буфер пустого конца в первый раз не выливается: `containedFluidStack` ещё пуст.
            if (total >= BUCKET || have > 0 && !solid) && crate::openpipe::provide(host, level, *p, fluid) {
                total = 0;
            }
            set_open(dim, *p, fluid, total);
            n
        }
    }
}

/// Забрать из конца до `max` (только `want`, если задано).
fn drain(host: &mut dyn ServerHost, level: LevelRef, dim: &str, e: &End, want: Option<&FluidKind>, max: u32, simulate: bool) -> Option<(FluidKind, u32)> {
    if max == 0 {
        return None;
    }
    match e {
        End::Tank(p) => {
            let cells = tank_cells_at(&*host, level, *p);
            if crate::steam::active(dim, &cells) { return None; }
            let (f, a) = tank_total(&*host, level, &cells)??;
            // `CreativeSmartFluidTank.drain`: всегда SIMULATE — бесконечный источник.
            if is_creative_tank(&*host, level, *p) {
                return (a > 0 && !want.is_some_and(|w| !w.compatible(&*host,&f))).then_some((f, max));
            }
            if want.is_some_and(|w| !w.compatible(&*host,&f)) || a == 0 {
                return None;
            }
            let n = a.min(max);
            if !simulate && !tank_set(host,level,&cells,Some((&f,a-n))) { return None; }
            Some((f, n))
        }
        End::Hose(p) if !want.is_some_and(|w|!w.is_plain()) => crate::hose::drain(host, level, dim, *p, want.map(FluidKind::id), max, simulate).map(|(id,a)|(FluidKind::plain(id),a)),
        End::Basin(p) => crate::processing::basin_drain(&*host, dim, *p, want, max, simulate),
        End::Hose(_) => None,
        // Из разливателя и слива насос откачивает их бак (`SmartFluidTankBehaviour`).
        End::Spout(p) | End::Drain(p) => {
            let h: &dyn ServerHost = host;
            with_store(dim, *p, |s| {
                let (f, a) = s.fluid.clone()?;
                if want.is_some_and(|w| !w.compatible(h,&f)) {
                    return None;
                }
                let n = a.min(max);
                if !simulate {
                    s.fluid = (a > n).then(|| (f.clone(), a - n));
                    s.touched();
                }
                Some((f, n))
            })
            .flatten()
        }
        End::Foreign(p, side) | End::Pfi(p, side) => {
            let cap = level.capability(host, &FLUIDS, p.to_array(), Some(*side))?;
            for i in 0..cap.size(host) {
                let Some(res) = cap.resource(host, i) else { continue };
                if cap.amount(host, i) == 0 {
                    continue;
                }
                let Some(id) = FluidKind::from_resource(host,&res) else { continue };
                if want.is_some_and(|w| !w.compatible(&*host,&id)) {
                    continue;
                }
                let mut got = 0;
                let wrote=host.transaction(|h,tx|{
                    got=cap.extract_any(h,tx,&res,max);
                    if simulate || got>max {Err(())} else {Ok(())}
                });
                if got>0 && got<=max && (simulate || wrote.is_ok()) {
                    return Some((id, got));
                }
            }
            None
        }
        End::Open(p, pipe) => {
            if max == 0 { return None; }
            let key = (dim.to_owned(), *p);
            // `drainInner`: чужой буфер не мешает взять жидкость из мира.
            let buf = open_buffer(&key).filter(|(f, _)| !want.is_some_and(|w| !w.compatible(&*host, f)));
            let (f, a) = match buf {
                Some(b) => b,
                None => {
                    let state = state_at(&*host, level, *p);
                    if let Some((fluid, amount, changed, honey)) = vanilla_drain(&state) {
                        if want.is_some_and(|w| !w.matches_plain(&*host, fluid)) || host.fluid_key(fluid).is_none() {
                            return None;
                        }
                        if !simulate {
                            let id = host.block_state_id(&changed)?;
                            if level.set_block(host, p.to_array(), id, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS) != Ok(true) {
                                return None;
                            }
                            if honey {
                                pipe_supply(&*host, level, *pipe, crate::advancements::Builtin::HoneyDrain);
                            }
                        }
                        (FluidKind::plain(fluid), amount)
                    } else {
                        // `removeFluidFromSpace` sees a full source, not a flowing tile.
                        let fs = level.fluid_state(&*host, p.to_array())?;
                        if fs.is_empty() || !fs.source {
                            return None;
                        }
                        let f = fs.fluid.id(&*host);
                        if want.is_some_and(|w| !w.matches_plain(&*host, &f)) {
                            return None;
                        }
                        if !simulate {
                            if !infinite(&*host, level, *p, &f) && !take_source(host, level, *p) {
                                return None;
                            }
                            if same(&*host, &f, "minecraft:water") {
                                pipe_supply(&*host, level, *pipe, crate::advancements::Builtin::WaterSupply);
                            }
                        }
                        (FluidKind::plain(f), BUCKET)
                    }
                }
            };
            let n = a.min(max);
            if !simulate {
                let mut g = OPEN.lock().unwrap_or_else(|e| e.into_inner());
                let m = g.get_or_insert_with(HashMap::new);
                if n == a {
                    m.remove(&key);
                } else {
                    m.insert(key, (f.clone(), a - n));
                }
            }
            Some((f, n))
        }
    }
}

/// Вода с двумя соседними источниками (как у ванильного бесконечного источника) не кончается.
fn infinite(host: &dyn Host, level: LevelRef, p: IVec3, fluid: &str) -> bool {
    if !same(host, fluid, "minecraft:water") {
        return false;
    }
    let n = [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z]
        .iter()
        .filter(|d| level.fluid_state(host, (p + **d).to_array()).is_some_and(|f| f.source && same(host, &f.fluid.id(host), "minecraft:water")))
        .count();
    n >= 2
}

/// Убрать исходный блок: залитый водой блок — осушить, иначе — воздух.
fn take_source(host: &mut dyn ServerHost, level: LevelRef, p: IVec3) -> bool {
    let s = state_at(&*host, level, p);
    let new = if flag(&s, "waterlogged") { plotsrv::with_prop(&s, "waterlogged", "false") } else { "minecraft:air".to_owned() };
    host.block_state_id(&new).is_some_and(|id| {
        level.set_block(host, p.to_array(), id, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS) == Ok(true)
    })
}

fn open_buffer(key: &(String, IVec3)) -> Option<(FluidKind, u32)> {
    OPEN.lock().unwrap_or_else(|e| e.into_inner()).as_ref()?.get(key).cloned()
}

/// Запомнить буфер открытого конца `p` (пустой — забыть).
fn set_open(dim: &str, p: IVec3, fluid: &FluidKind, total: u32) {
    let mut g = OPEN.lock().unwrap_or_else(|e| e.into_inner());
    let m = g.get_or_insert_with(HashMap::new);
    if total == 0 {
        m.remove(&(dim.to_owned(), p));
    } else {
        m.insert((dim.to_owned(), p), (fluid.clone(), total));
    }
}

// ───────────────────────── насос ─────────────────────────

/// Концы сети по одну сторону насоса `pump` (в сторону `d`): обход труб до 16 блоков
/// (`FluidPropagator.propagateChangedPipe`).
fn search(host: &mut dyn ServerHost, level: LevelRef, pump: IVec3, d: IVec3, paths: &mut Vec<Vec<IVec3>>) -> Vec<End> {
    let mut ends = Vec::new();
    let first = pump + d;
    let s = state_at(&*host, level, first);
    if !is_conduit(&s) {
        if let Some(e) = end_at(host, level, first, d) {
            paths.push(vec![pump]);
            ends.push(e);
        }
        return ends;
    }
    if !conduit_open(&s, -d) {
        return ends;
    }
    let mut prev = HashMap::from([(first, pump)]);
    let mut seen = HashSet::from([pump, first]);
    let mut queue = std::collections::VecDeque::from([(first, 1)]);
    while let Some((c, dist)) = queue.pop_front() {
        let cs = state_at(&*host, level, c);
        for e in DIRS {
            if !conduit_open(&cs, e) {
                continue;
            }
            let m = c + e;
            if seen.contains(&m) {
                continue;
            }
            let ms = state_at(&*host, level, m);
            match kinetics::block_of(&ms) {
                b if is_conduit(b) => {
                    if conduit_open(&ms, -e) && dist < cfg::MECHANICAL_PUMP_RANGE.get() {
                        seen.insert(m);
                        prev.insert(m, c);
                        queue.push_back((m, dist + 1));
                    }
                }
                PUMP => {}
                _ => {
                    seen.insert(m);
                    if let Some(end) = end_at(host, level, m, e)
                        && !ends.contains(&end)
                    {
                        let mut path = vec![c];
                        let mut v = c;
                        while let Some(&parent) = prev.get(&v) {
                            path.push(parent);
                            v = parent;
                        }
                        paths.push(path);
                        ends.push(end);
                    }
                }
            }
        }
    }
    ends
}

/// Струя, дошедшая до трубы: жидкость, откуда вошла (клетка или номер конца), за сколько тиков.
type Front = (FluidKind, (IVec3, usize), f32);
/// Встречи разных жидкостей: измерение, труба → сколько тиков струи уже идут.
static CLASHES: LazyLock<Mutex<HashMap<(String, IVec3), f32>>> = LazyLock::new(Default::default);

/// `PipeConnection.tickFlowProgress`: тиков на одну трубу при скорости насоса.
fn pipe_ticks(speed: f64) -> f32 {
    1.0 / (1.0 / 32.0 + (speed.abs() as f32 / 128.0).clamp(0.0, 1.0) * 31.0 / 32.0)
}

/// Записать струю вдоль пути по ходу жидкости. `end` — конец сети, из которого она входит.
fn advance_front(fronts: &mut HashMap<IVec3, Vec<Front>>, cells: impl Iterator<Item = IVec3>, mut from: (IVec3, usize), fluid: &FluidKind, step: f32) {
    let mut at = 0.0;
    for c in cells {
        at += step;
        let v = fronts.entry(c).or_default();
        match v.iter_mut().find(|f| f.0 == *fluid && f.1 == from) {
            Some(f) => f.2 = f.2.min(at),
            None => v.push((fluid.clone(), from, at)),
        }
        from = (c, usize::MAX);
    }
}

/// `FluidTransportBehaviour.tick`: труба, где первыми сойдутся две разные жидкости, вошедшие с
/// разных сторон.
fn meeting(fronts: &HashMap<IVec3, Vec<Front>>) -> Option<(IVec3, FluidKind, FluidKind, f32)> {
    let mut best: Option<(IVec3, FluidKind, FluidKind, f32)> = None;
    for (&c, v) in fronts {
        for (i, a) in v.iter().enumerate() {
            for b in &v[i + 1..] {
                let t = a.2.max(b.2);
                if a.0 != b.0
                    && a.1 != b.1
                    && best.as_ref().is_none_or(|x| (t, c.to_array()) < (x.3, x.0.to_array()))
                {
                    best = Some((c, a.0.clone(), b.0.clone(), t));
                }
            }
        }
    }
    best
}

/// Тик насосов мира: перегнать жидкость от зада к переду.
pub(crate) fn server_tick(host: &mut dyn ServerHost, dim: &str, level: LevelRef, nodes: &HashMap<IVec3, Node>, speeds: &HashMap<IVec3, f64>, on_body: &HashMap<IVec3, (u64, IVec3)>) {
    let reforming:Vec<_>={
        let mut queue=REFORM.lock().unwrap_or_else(|e|e.into_inner());
        let selected:Vec<_>=queue.iter().filter(|(d,_)|d==dim).cloned().collect();
        for q in &selected {queue.remove(q);}
        selected
    };
    for (_,p) in reforming {reform(host,level,p);}
    if level.game_time(&*host).unwrap_or(0)%4==0 {announce(host,dim,level);}
    crate::material_fluids::react(host,level,dim);
    let mut flows = HashMap::<IVec3, Vec<FluidKind>>::new();
    let mut fronts = HashMap::<IVec3, Vec<Front>>::new();
    let pumps: Vec<(IVec3, Node)> = nodes.iter().filter(|(p, n)| matches!(n.kind, Kind::Pump { .. }) && !on_body.contains_key(p)).map(|(p, n)| (*p, *n)).collect();
    for (p, n) in pumps {
        let speed = speeds.get(&p).copied().unwrap_or(0.0);
        if speed == 0.0 {
            continue;
        }
        let f = kinetics::unit(n.axis) * n.dir;
        let rate = ((speed.abs() / 2.0) as u32).max(1);
        let (mut incoming, mut outgoing) = (Vec::new(), Vec::new());
        let sources = search(host, level, p, -f, &mut incoming);
        if sources.is_empty() {
            continue;
        }
        let targets = search(host, level, p, f, &mut outgoing);
        if targets.is_empty() {
            continue;
        }
        // Умные трубы на пути пропускают только жидкость своего фильтра (`SmartFluidPipeBlockEntity`).
        let smart_in: Vec<Vec<IVec3>> = incoming.iter().map(|p| p.iter().copied().filter(|c| kinetics::block_of(&state_at(&*host, level, *c)) == SMART).collect()).collect();
        let smart_out: Vec<Vec<IVec3>> = outgoing.iter().map(|p| p.iter().copied().filter(|c| kinetics::block_of(&state_at(&*host, level, *c)) == SMART).collect()).collect();
        let allow = |host: &dyn Host, input: bool, i: usize, fluid: &FluidKind| {
            let cells = if input { &smart_in[i] } else { &smart_out[i] };
            cells.iter().all(|c| crate::pipes::smart_accepts(host, dim, *c, fluid))
        };
        let step = pipe_ticks(speed);
        // Каждый источник заполняет трубы своей жидкостью, даже если насос берёт из одного.
        if sources.len() > 1 {
            for (i, end) in sources.iter().enumerate() {
                if let Some((fluid, _)) = drain(host, level, dim, end, None, rate, true)
                    && allow(&*host, true, i, &fluid)
                {
                    let cells = incoming[i].iter().copied().filter(|c| *c != p);
                    advance_front(&mut fronts, cells, (p, i), &fluid, step);
                }
            }
        }
        let single = sources.len() == 1;
        pump_once(host, level, dim, &sources, &targets, rate, &allow, |input, i, fluid| {
            let path = if input { &incoming[i] } else { &outgoing[i] };
            if !input {
                advance_front(&mut fronts, path.iter().rev().copied().filter(|c| *c != p), (p, usize::MAX), fluid, step);
            } else if single {
                advance_front(&mut fronts, path.iter().copied().filter(|c| *c != p), (p, i), fluid, step);
            }
            for &cell in if input { &incoming[i] } else { &outgoing[i] } {
                let pipe=flows.entry(cell).or_default();
                if !pipe.contains(fluid) { pipe.push(fluid.clone()); }
            }
        });
    }
    let met = meeting(&fronts);
    let clash = {
        let mut waiting = CLASHES.lock().unwrap_or_else(|e| e.into_inner());
        let old = met.as_ref().and_then(|m| waiting.get(&(dim.to_owned(), m.0)).copied()).unwrap_or(0.0);
        waiting.retain(|(d, _), _| d != dim);
        met.filter(|m| {
            let now = old + 1.0;
            if now < m.3 {
                waiting.insert((dim.to_owned(), m.0), now);
            }
            now >= m.3
        })
    };
    if let Some((at, a, b, _)) = clash {
        crate::openpipe::clash(host, level, at, &a, &b);
    }
    FLOWS.lock().unwrap_or_else(|e| e.into_inner()).insert(dim.to_owned(), flows);
}

#[derive(Clone,Copy,PartialEq,Eq,Hash)]
enum FluidOwner { World(IVec3), Mounted(u64) }

fn atomic_owner(host:&dyn Host,l:LevelRef,dim:&str,end:&End)->Option<FluidOwner>{
    match end {
        End::Pfi(p,_)=>Some(FluidOwner::Mounted(crate::pfi::body(host,l,*p)?)),
        End::Tank(p)=>{
            let cells=tank_cells_at(host,l,*p);
            if crate::steam::active(dim,&cells){return None;}
            Some(FluidOwner::World(*cells.first()?))
        }
        // Legacy endpoints mutate state outside the holder journal. Arbitrary
        // foreign providers may also violate the rollback contract; opt these
        // all out of the port's pump path until their storage is verified.
        _=>None,
    }
}

type FluidCap=mod_api::Capability<dyn ResourceHandler<FluidResource>>;

fn atomic_cap(h:&mut dyn ServerHost,l:LevelRef,e:&End)->Option<FluidCap>{
    let (p,side)=match e {
        End::Pfi(p,d)=>(*p,Some(*d)),
        End::Tank(p)=>(*p,None),
        _=>return None,
    };
    l.capability(h,&FLUIDS,p.to_array(),side)
}

/// Either both holders keep the actual directed transfer, or neither does.
/// Do not emit pipe flow / PFI award from a speculative plan.
fn commit_pump(
    host:&mut dyn ServerHost,res:&FluidResource,sources:&[(usize,FluidCap)],targets:&[(usize,FluidCap,u32)],expected:u32,
)->Option<(Vec<usize>,Vec<usize>)>{
    if expected==0 || targets.iter().map(|(_,_,n)|u64::from(*n)).sum::<u64>()!=u64::from(expected){return None;}
    host.transaction(|h,tx|{
        let (mut incoming,mut outgoing)=(Vec::new(),Vec::new());
        let mut left=expected;
        for (i,cap) in sources {
            if left==0{break;}
            let n=cap.extract_any(h,tx,res,left);
            if n>left{return Err(());}
            if n>0{incoming.push(*i);left-=n;}
        }
        if left!=0{return Err(());}
        for (i,cap,want) in targets {
            if *want==0 {continue;}
            if cap.insert_any(h,tx,res,*want)!=*want {return Err(());}
            outgoing.push(*i);
        }
        Ok((incoming,outgoing))
    }).ok()
}

/// Одна порция: первая жидкость, что есть в источниках, — поровну по приёмникам.
fn pump_once(host: &mut dyn ServerHost, level: LevelRef, dim: &str, sources: &[End], targets: &[End], rate: u32, allow: &dyn Fn(&dyn Host, bool, usize, &FluidKind) -> bool, mut transfer: impl FnMut(bool, usize, &FluidKind)) {
    let atomic=sources.iter().chain(targets).any(|e|
        matches!(e,End::Pfi(..)) && atomic_owner(&*host,level,dim,e).is_some()
    );
    let mut from=Vec::new();
    let mut to=Vec::new();
    if atomic {
        let mut a=HashSet::new();
        let mut b=HashSet::new();
        for (i,e) in sources.iter().enumerate() {
            let Some(owner)=atomic_owner(&*host,level,dim,e) else {continue;};
            if a.insert(owner){from.push(i);}
        }
        for (i,e) in targets.iter().enumerate() {
            let Some(owner)=atomic_owner(&*host,level,dim,e) else {continue;};
            if a.contains(&owner){return;} // never extract & reinsert into the same real holder
            if b.insert(owner){to.push(i);}
        }
    } else {
        // A disconnected port can become live after an eager neighbor callback
        // in a different endpoint's probe. Never admit PFI to the legacy
        // non-atomic fallback, even if it was closed when this tick began.
        from.extend((0..sources.len()).filter(|i|!matches!(sources[*i],End::Pfi(..))));
        to.extend((0..targets.len()).filter(|i|!matches!(targets[*i],End::Pfi(..))));
    }
    let mut fluid = None;
    let mut available = 0;
    for &i in &from {
        let s=&sources[i];
        let got=drain(host,level,dim,s,fluid.as_ref(),rate-available,true);
        if let Some((f, a)) = got {
            if !allow(&*host, true, i, &f) {
                continue;
            }
            fluid.get_or_insert(f);
            available += a;
            if available >= rate {
                break;
            }
        }
    }
    let Some(fluid) = fluid else { return };
    // Сколько возьмёт каждый приёмник, и раздача поровну с остатком по одному.
    let mut room=vec![0u32;targets.len()];
    for &i in &to {
        if allow(&*host,false,i,&fluid) {room[i]=fill(host,level,dim,&targets[i],&fluid,available,true);}
    }
    let mut give = vec![0u32; targets.len()];
    let mut left = available.min(room.iter().sum());
    let total = left;
    while left > 0 {
        let open: Vec<usize> = (0..targets.len()).filter(|i| give[*i] < room[*i]).collect();
        if open.is_empty() {
            break;
        }
        let share = (left / open.len() as u32).max(1);
        for i in open {
            let n = share.min(room[i] - give[i]).min(left);
            give[i] += n;
            left -= n;
            if left == 0 {
                break;
            }
        }
    }
    let moved = total - left;
    if moved==0 {
        if atomic{return;}
        // Приёмники полны: трубы остаются заполненными, пока насос крутится (потоки Create
        // `complete` не пропадают, пока есть давление).
        for &i in &from {
            if allow(&*host, true, i, &fluid) {
                transfer(true, i, &fluid);
            }
        }
        for &i in &to {
            if allow(&*host, false, i, &fluid) {
                transfer(false, i, &fluid);
            }
        }
        return;
    }
    if atomic {
        let Some(res)=fluid.resource(&*host) else {return;};
        let mut source_caps=Vec::new();
        let mut target_caps=Vec::new();
        for i in from {
            if allow(&*host,true,i,&fluid) && let Some(c)=atomic_cap(host,level,&sources[i]){source_caps.push((i,c));}
        }
        for i in to {
            if give[i]==0 {continue;}
            let Some(c)=atomic_cap(host,level,&targets[i]) else {return;};
            target_caps.push((i,c,give[i]));
        }
        if let Some((a,b))=commit_pump(host,&res,&source_caps,&target_caps,moved){
            for i in a{transfer(true,i,&fluid);}
            for i in b{transfer(false,i,&fluid);}
        }
        return;
    }
    // Забрать столько из источников, налить приёмникам.
    let mut need = moved;
    for i in from {
        let s=&sources[i];
        if need == 0 {
            break;
        }
        if !allow(&*host, true, i, &fluid) {
            continue;
        }
        if let Some((_, a)) = drain(host, level, dim, s, Some(&fluid), need, false) {
            if a > 0 { transfer(true, i, &fluid); }
            need -= a.min(need);
        }
    }
    let got = moved - need;
    let mut rest = got;
    for (i, (t, g)) in targets.iter().zip(give).enumerate() {
        let n = g.min(rest);
        if n > 0 {
            let sent = fill(host, level, dim, t, &fluid, n, false).min(rest);
            if sent > 0 { transfer(false, i, &fluid); }
            rest -= sent;
        }
    }
}

struct FluidBlock;

// ───────────────────────── блок-сущности бака, разливателя и слива ─────────────────────────

#[mod_api::horizon_part]
impl BlockEntityPart for FluidBlock {
    fn pre_remove_side_effects(&self,_:&mut dyn mod_api::LevelRandomHost,e:&mut mod_api::PreRemoveSideEffectsEvent<'_>){
        if e.entity.id()==PIPE {crate::brackets::drops(e);}
    }
    fn block_entity_ticks(&self, _host: &dyn Host, e: &mut BlockEntityTicksEvent<'_>) {
        e.ticks = e.block != PIPE;
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut BlockEntityTickEvent<'_>) {
        *e.reply = BlockEntityTickReply::Unchanged;
        let dim = host.dimension().to_owned();
        let Some(level) = level_of(&*host, &dim) else { return };
        let pos = IVec3::from_array(e.pos);
        let s = state_at(&*host, level, pos);
        let block = kinetics::block_of(&s).to_owned();
        let now = level.game_time(&*host).unwrap_or(0);
        if is_tank(&block) {
            if is_base(&s)
                && crate::steam::tick(host, &dim, level, pos, now, &mut e.entity.nbt)
            {
                *e.reply=BlockEntityTickReply::Changed;
                host.block_entity_sync(e.pos);
            }
            let view=Store { fluid:tank_cell(&e.entity.nbt).flatten(), timer:-1, ..Store::default() };
            let tag=Tag::Compound(show(&*host,&view));
            if e.entity.nbt.get(&SHOW_KEY.into())!=Some(&tag) {
                e.entity.nbt.insert(SHOW_KEY.into(),tag);
                *e.reply=BlockEntityTickReply::Changed;
                host.block_entity_sync(e.pos);
            }
            return;
        }
        let key = (dim.clone(), pos);
        let mut st = stores(|m| m.remove(&key)).unwrap_or_default();
        if !st.loaded {
            load(&*host, &e.entity.nbt, &mut st);
            st.loaded = true;
            st.sync = true;
        }
        stores(|m| m.insert(key.clone(), st));
        match block.as_str() {
            SPOUT => spout_tick(host, &dim, level, pos, now, &e.entity.nbt),
            DRAIN => drain_tick(host, &dim, level, pos, now, &e.entity.nbt),
            _ => {}
        }
        let Some(mut st) = stores(|m| m.remove(&key)) else { return };
        if st.save {
            st.save = false;
            e.entity.nbt.insert(SAVE_KEY.into(), Tag::Compound(save(&*host, &st)));
            *e.reply = BlockEntityTickReply::Changed;
        }
        if st.sync {
            st.sync = false;
            e.entity.nbt.insert(SHOW_KEY.into(), Tag::Compound(show(&*host, &st)));
            *e.reply = BlockEntityTickReply::Changed;
            host.block_entity_sync(e.pos);
        }
        stores(|m| m.insert(key, st));
    }

    fn block_entity_update_tag(&self, e: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        if e.entity.id()==PIPE{return crate::brackets::sync_tag(&e.entity.nbt);}
        let t = e.entity.nbt.get(&SHOW_KEY.into())?.clone();
        let mut c = Compound::new();
        c.insert(SHOW_KEY.into(), t);
        for key in [crate::steam::KEY, WINDOW_KEY] {
            if let Some(tag) = e.entity.nbt.get(&key.into()) { c.insert(key.into(), tag.clone()); }
        }
        Some(c)
    }

    fn block_entity_render_bounding_box(&self, _host: &dyn ClientHost, e: &mut BlockEntityRenderBoundingBoxEvent<'_>) {
        if lying(e.block).is_some() {
            let far = cfg::FLUID_TANK_MAX_HEIGHT.get() as f32 + 1.0;
            *e.bounds = [-1.0, -1.0, -1.0, far, 4.0, far];
        } else if e.block!=PIPE{*e.bounds = [-1.0, -2.0, -1.0, 4.0, 2.0, 4.0];}
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut BlockEntitySubmitEvent<'_>) {
        #[cfg(feature = "jei")]
        if crate::jei_sequence_scene::submit(host, e) {
            return;
        }
        let Some(s) = host.block_state_string(e.state) else { return };
        if e.block==PIPE {crate::brackets::render(host,e.draw,&e.entity.nbt);return;}
        let c = match e.entity.nbt.get(&SHOW_KEY.into()) {
            Some(Tag::Compound(c)) => c.clone(),
            _ => Compound::new(),
        };
        if lying(kinetics::block_of(&s)).is_some() {
            if !is_base(&s) {
                return;
            }
            if windows_in(&e.entity.nbt) == 0 {
                crate::steam::render(host, e);
            } else {
                render_lying(host, &mut *e.draw, &s, &c, IVec3::from_array(e.pos));
            }
            return;
        }
        if is_tank(kinetics::block_of(&s)) && kinetics::prop(&s, "shape") == Some("plain") {
            if is_base(&s) {
                crate::steam::render(host, e);
            }
            return;
        }
        render(host, &mut *e.draw, &s, &c, IVec3::from_array(e.pos));
    }
}

fn accepts_item(host:&dyn Host,stack:&ItemStack,input:&mod_api::serde_json::Value)->bool {
    host.recipe_ingredient(&input.to_string()).ok().flatten().is_some_and(|i|i.test(host,stack))
}

fn filling_spec(rec:&mod_api::Recipe)->Option<(&mod_api::serde_json::Value,&mod_api::serde_json::Value,&mod_api::serde_json::Value)> {
    let [item,fluid]=rec.json.get("ingredients")?.as_array()?.as_slice() else {return None};
    let [out]=rec.json.get("results")?.as_array()?.as_slice() else {return None};
    Some((item,fluid,out))
}

/// FillingBySpout: recipe and its cost for one item, independent of the quantity currently in the tank.
fn spout_result(host: &dyn Host, item: &ItemStack, fluid: &FluidKind) -> Option<(ItemStack, u32)> {
    if fluid.is_plain() && let Some(result) = crate::materials::assembly::fill(host, item, fluid.id()) {
        return Some(result);
    }
    for recipe in host.recipes_of_type("create:filling").iter() {
        let Some((input,spec,out))=filling_spec(recipe) else {continue};
        if !accepts_item(host,item,input) {continue}
        let matches_id=if let Some(id)=spec.get("fluid").and_then(|v|v.as_str()) {
            id==fluid.id()||host.fluid_is_same(id,fluid.id())
        } else if let Some(tag)=spec.get("tag").and_then(|v|v.as_str()) {
            host.fluid_in_tag(fluid.id(),tag)==Some(true)
        } else {false};
        if !matches_id || spec.get("components").is_some_and(|c|!fluid.matches_components(c)) {continue}
        let Some(amount)=spec.get("amount").and_then(|v|v.as_u64()).and_then(|n|u32::try_from(n).ok()).filter(|n|*n>0) else {continue};
        let Ok(Some(result))=host.recipe_result(&out.to_string()) else {continue};
        return Some((result,amount));
    }
    let id = item.item().id(host);
    if id=="minecraft:glass_bottle" && let Some(potion)=material_potions::bottle(host,fluid) {
        return Some((potion,250));
    }
    if fluid.is_plain() && id == "minecraft:bucket" {
        return Some((ItemStack::new(crate::material_fluids::bucket(host,fluid.id())?, 1)?, BUCKET));
    }
    None
}

fn spout_candidate(host: &dyn Host, item: &ItemStack) -> bool {
    let id = item.item().id(host);
    if matches!(id.as_str(),"minecraft:bucket"|"minecraft:glass_bottle") || crate::materials::assembly::can_fill(host,item) {return true}
    host.recipes_of_type("create:filling").iter().any(|r| {
        filling_spec(r).is_some_and(|(input,_,_)|accepts_item(host,item,input))
    })
}

/// Debit exactly once even if two stacks are held at the same segment or the
/// world was saved on the conversion tick. Polling, stopped belts, and failed
/// matches must never consume fluid.
fn spout_debit(s: &mut Store, cost: u32) -> bool {
    if s.timer != 5 || s.spout_served { return false }
    let Some((fluid, have)) = &s.fluid else { return false };
    if cost > *have { return false }
    s.fluid = (*have > cost).then(|| (fluid.clone(), *have - cost));
    s.spout_served = true;
    s.touched();
    true
}

fn food_bit(item: &str) -> u8 {
    match item {
        "create:chocolate_glazed_berries" => 1,
        "create:honeyed_apple" => 2,
        "create:sweet_roll" => 4,
        _ => 0,
    }
}

fn spout_produced(host: &dyn ServerHost, level: LevelRef, dim: &str, pos: IVec3, owner: &Compound, item: &str) {
    use crate::advancements::{Builtin, has_owner, owned_event};
    if plot::in_area(pos.x, pos.z) || !has_owner(owner) {
        return;
    }
    owned_event(host, level, owner, Builtin::Spout);
    let all = with_store(dim, pos, |s| {
        let before = s.spout_foods;
        s.spout_foods |= food_bit(item);
        s.save |= s.spout_foods != before;
        s.spout_foods == 0b111
    }).unwrap_or(false);
    if all {
        owned_event(host, level, owner, Builtin::Foods);
    }
}

pub(crate) enum BeltFill { Pass, Hold, Filled(ItemStack) }

/// SpoutBlockEntity.onItemReceived/whenItemHeld. Store mutation and item conversion
/// happen in the same belt step; simulation/arrival never takes fluid.
pub(crate) fn belt_fill(host: &dyn ServerHost, level: LevelRef, dim: &str, pos: IVec3, item: &ItemStack, held: bool) -> BeltFill {
    let fill = with_store(dim, pos, |s| {
        if held && !matches!(s.timer, -1 | 5) { return BeltFill::Hold }
        let Some((fluid, have)) = &s.fluid else {
            return if spout_candidate(host, item) { BeltFill::Hold } else { BeltFill::Pass };
        };
        let Some((result, cost)) = spout_result(host, item, fluid) else { return BeltFill::Pass };
        if !held || cost > *have { return BeltFill::Hold }
        if s.timer < 0 {
            s.timer = FILL_TIME;
            s.spout_served = false;
            s.since = level.game_time(host).unwrap_or(0);
            s.touched();
            return BeltFill::Hold;
        }
        if !spout_debit(s, cost) { return BeltFill::Hold }
        BeltFill::Filled(result)
    }).unwrap_or_else(|| if spout_candidate(host, item) { BeltFill::Hold } else { BeltFill::Pass });
    if let BeltFill::Filled(result) = &fill
        && let Some(nbt) = host.block_entity(level, pos.to_array()).and_then(|be| be.data(host))
    {
        spout_produced(host, level, dim, pos, &nbt, &result.item().id(host));
    }
    fill
}

/// `AllBlockSpoutingBehaviours`: во что превратится блок под разливателем и сколько мБ уйдёт.
fn block_spouting(host: &dyn Host, state: &str, fluid: &FluidKind, have: u32) -> Option<(String, u32)> {
    let is = |id| fluid.matches_plain(host, id);
    spouted(state, is("minecraft:water"), is("minecraft:lava"), have)
}

fn spouted(state: &str, water: bool, lava: bool, have: u32) -> Option<(String, u32)> {
    let more = |prop: &str, max: u32| {
        let n = kinetics::prop(state, prop)?.parse::<u32>().ok().filter(|n| *n < max)?;
        Some(plotsrv::with_prop(state, prop, &(n + 1).to_string()))
    };
    let (new, cost) = match kinetics::block_of(state) {
        "minecraft:dirt" | "minecraft:coarse_dirt" | "minecraft:rooted_dirt" if water => ("minecraft:mud".to_owned(), 250),
        "minecraft:farmland" if water => (more("moisture", 7)?, 100),
        "minecraft:water_cauldron" if water => (more("level", 3)?, 250),
        "minecraft:cauldron" if water => ("minecraft:water_cauldron[level=1]".to_owned(), 250),
        "minecraft:cauldron" if lava => ("minecraft:lava_cauldron".to_owned(), BUCKET),
        _ => return None,
    };
    (have >= cost).then_some((new, cost))
}

/// Разливатель: ведро на депо двумя блоками ниже — наполнить (`SpoutBlockEntity.tick`).
fn spout_tick(host: &mut dyn ServerHost, dim: &str, level: LevelRef, pos: IVec3, now: i64, nbt: &Compound) {
    let below = pos - IVec3::Y * 2;
    let filled = with_store(dim, pos, |s| s.fluid.clone()).flatten();
    if let Some((fluid, have)) = &filled
        && with_store(dim, pos, |s| s.timer).unwrap_or(-1) < 0
        && block_spouting(&*host, &state_at(&*host, level, below), fluid, *have).is_some()
    {
        let _ = with_store(dim, pos, |s| {
            s.timer = FILL_TIME;
            s.pour = true;
            s.since = now;
            s.touched();
        });
    }
    if with_store(dim, pos, |s| s.pour).unwrap_or(false) {
        let next = with_store(dim, pos, |s| {
            s.timer -= 1;
            s.save = true;
            s.pour = s.timer >= 0;
            // Клиент рисует струю, пока счётчик не меньше 5.
            if matches!(s.timer, -1 | 4) {
                s.touched();
            }
            s.timer
        }).unwrap_or(-1);
        if next == 5
            && let Some((fluid, have)) = &filled
            && let Some((new, cost)) = block_spouting(&*host, &state_at(&*host, level, below), fluid, *have)
            && let Some(id) = host.block_state_id(&new)
            && level.set_block(host, below.to_array(), id, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS) == Ok(true)
        {
            let _ = with_store(dim, pos, |s| {
                s.fluid = (*have > cost).then(|| (fluid.clone(), have - cost));
                s.touched();
            });
            // `SpoutBlockEntity.spawnSplash`.
            fx::fluid_splash_at(host, level, pos.as_dvec3() + DVec3::new(0.5, -1.1875, 0.5), fluid.id());
        }
        return;
    }
    if crate::beltinv::is_belt_at(&*host, level, below) {
        let began = with_store(dim, pos, |s| {
            let began = s.timer == FILL_TIME;
            if s.timer >= 0 {
                s.timer -= 1;
                s.save = true;
                if matches!(s.timer, -1 | 4) { s.touched(); }
            }
            began
        }).unwrap_or(false);
        if began {
            crate::sounds::play(host, level, "create:spout", (pos.as_dvec3() + 0.5).to_array(), mod_api::SoundSource::Blocks, 0.75, 0.9 + 0.2 * fx::rand() as f32);
        }
        return;
    }
    let on_depot = kinetics::block_of(&state_at(&*host, level, below)) == crate::logistics::DEPOT;
    let held = on_depot.then(|| crate::logistics::depot_held(&*host, level, below)).flatten();
    let Some((fluid, have)) = with_store(dim, pos, |s| s.fluid.clone()).flatten() else {
        let _ = with_store(dim, pos, |s| {
            if s.timer >= 0 {
                s.timer = -1;
                s.touched();
            }
        });
        return;
    };
    let result = held.as_ref().and_then(|item| spout_result(&*host, item, &fluid)).filter(|(_, cost)| *cost <= have);
    let timer = with_store(dim, pos, |s| s.timer).unwrap_or(-1);
    let Some((result, cost)) = result else {
        if timer >= 0 {
            let _ = with_store(dim, pos, |s| {
                s.timer = -1;
                s.touched();
            });
        }
        return;
    };
    if timer < 0 {
        let _ = with_store(dim, pos, |s| {
            s.timer = FILL_TIME;
            s.since = now;
            s.touched();
        });
        crate::sounds::play(host, level, "create:spout", (pos.as_dvec3() + 0.5).to_array(), mod_api::SoundSource::Blocks, 0.75, 0.9 + 0.2 * fx::rand() as f32);
        return;
    }
    let next = timer - 1;
    if next == 5 {
        let produced = result.item().id(&*host);
        if crate::logistics::depot_process_one(host, level, below, result) {
            let _ = with_store(dim, pos, |s| {
                s.fluid = (have > cost).then(|| (fluid.clone(), have - cost));
                s.touched();
            });
            spout_produced(&*host, level, dim, pos, nbt, &produced);
        }
    }
    let _ = with_store(dim, pos, |s| {
        s.timer = if next <= 0 { -1 } else { next };
        s.save = true;
        if next <= 0 {
            s.touched();
        }
    });
}

/// Шаг предмета по сливу за тик (`ItemDrainBlockEntity.itemMovementPerTick`).
const DRAIN_STEP: f32 = 1.0 / 8.0;

/// Можно ли слить предмет (`GenericItemEmptying.canItemBeEmptied`): жидкость и что останется.
pub(crate) fn emptying(host: &dyn Host, item: &ItemStack) -> Option<(FluidKind,u32,Option<ItemStack>)> {
    if let Some(potion)=material_potions::from_item(host,item) {
        return Some((potion,250,Some(crate::sawing::stack_of(host,"minecraft:glass_bottle",1)?)));
    }
    let id=item.item().id(host);
    for recipe in host.recipes_of_type("create:emptying").iter() {
        let Some(inputs)=recipe.json.get("ingredients").and_then(|v|v.as_array()) else {continue};
        if inputs.len()!=1 || !accepts_item(host,item,&inputs[0]) {continue}
        let Some(outputs)=recipe.json.get("results").and_then(|v|v.as_array()) else {continue};
        let [out,fluid]=outputs.as_slice() else {continue};
        let Some(fluid_id)=fluid.get("id").and_then(|v|v.as_str()) else {continue};
        let Some(amount)=fluid.get("amount").and_then(|v|v.as_u64()).and_then(|a|u32::try_from(a).ok()).filter(|a|*a>0) else {continue};
        let fluid_id=if fluid_id=="minecraft:milk" {crate::material_fluids::milk(host)} else {fluid_id};
        if host.fluid_key(fluid_id).is_none() {continue}
        let Ok(Some(result))=host.recipe_result(&out.to_string()) else {continue};
        return Some((FluidKind::plain(fluid_id),amount,Some(result)));
    }
    let fluid=crate::processing::bucket_fluid(host,&id)?;
    Some((FluidKind::plain(fluid),BUCKET,Some(crate::sawing::stack_of(host,"minecraft:bucket",1)?)))
}

/// Свободен ли слив для предмета (`DirectBeltInputBehaviour.canInsertFromSide`).
pub(crate) fn drain_free(dim: &str, pos: IVec3) -> bool {
    with_store(dim, pos, |s| s.item.is_none()).unwrap_or(false)
}

/// Положить на слив `stack`, едущий в сторону `dir` (ноль — сверху, `tryInsertingFromSide`):
/// сливаемое — по одному, прочее — стопкой. Ответ — что не взял.
pub(crate) fn drain_insert(host: &dyn Host, dim: &str, pos: IVec3, stack: ItemStack, dir: IVec3) -> Option<ItemStack> {
    let one = stack.count() > 1 && emptying(host, &stack).is_some();
    let (take, rest) = if one {
        let mut a = stack.clone();
        if a.set_count(1).is_err() {
            return Some(stack);
        }
        (a, stack.clone().shrink(1))
    } else {
        (stack.clone(), None)
    };
    let ok = with_store(dim, pos, |s| {
        if s.item.is_some() {
            return false;
        }
        s.item = Some(take);
        s.dir = IVec3::new(dir.x, 0, dir.z);
        s.along = if s.dir == IVec3::ZERO { 0.5 } else { 0.0 };
        s.timer = -1;
        s.ins = s.ins.wrapping_add(1);
        s.touched();
        true
    })
    .unwrap_or(false);
    if ok { rest } else { Some(stack) }
}

/// Слив (`ItemDrainBlockEntity.tick`): предмет едет от края к центру, там из него за 20 тиков
/// выливается жидкость (на 5-м — в бак), дальше — к другому краю и в следующий приёмник:
/// ремень, депо, слив, воронку; без приёмника и стенки — вылетает предметом. Положенный сверху
/// стоит в центре.
fn drain_tick(host: &mut dyn ServerHost, dim: &str, level: LevelRef, pos: IVec3, now: i64, nbt: &Compound) {
    tx_settle(host, dim, pos);
    // Упавшие сверху (`ItemDrainBlock.updateEntityAfterFallOn`): едут по направлению броска.
    if with_store(dim, pos, |s| s.item.is_none()).unwrap_or(false) {
        let lo = pos.as_dvec3() + DVec3::new(0.0, 0.5, 0.0);
        let grid = crate::plotent::Grid::at(&*host, level, pos);
        {
            for ent in grid.entities(&*host, level, lo, lo + DVec3::new(1.0, 0.8, 1.0)) {
                let Some(item) = host.item_entity(ent) else { continue };
                let (Some(p), Some(v)) = (grid.position(&*host, ent), grid.velocity(&*host, ent)) else { continue };
                if v[1] > 0.01 || p.floor().as_ivec3() != pos && p.floor().as_ivec3() != pos + IVec3::Y || p.y > pos.y as f64 + 13.0 / 16.0 + 0.1 {
                    continue;
                }
                let Some(stack) = item.stack(&*host) else { continue };
                // `Direction.getNearest` горизонтальной скорости (ноль — север, как у Create).
                let dir = if v[0].abs() > v[2].abs() {
                    IVec3::new(v[0].signum() as i32, 0, 0)
                } else if v[2] != 0.0 {
                    IVec3::new(0, 0, v[2].signum() as i32)
                } else {
                    IVec3::NEG_Z
                };
                match drain_insert(&*host, dim, pos, stack, dir) {
                    None => {
                        let _ = ent.discard(host);
                    }
                    Some(rest) => {
                        let _ = item.set_stack(host, rest);
                    }
                }
                break;
            }
        }
    }
    let h: &dyn ServerHost = host;
    let Some((item, dir, timer)) = with_store(dim, pos, |s| s.item.clone().map(|i| (i, s.dir, s.timer))).flatten() else {
        let _ = with_store(dim, pos, |s| s.timer = -1);
        return;
    };
    let empt = emptying(h, &item);
    // Слив жидкости в центре.
    if timer > 0 {
        let Some((fluid, amount, result)) = empt else {
            let _ = with_store(dim, pos, |s| {
                s.timer = -1;
                s.touched();
            });
            return;
        };
        let poured = with_store(dim, pos, |s| {
            let fits = match &s.fluid {
                Some((f, a)) => f.compatible(h,&fluid) && a + amount <= DRAIN_CAP,
                None => true,
            };
            if s.timer > 5 {
                // Бак не примет — ждать с начала (`continueProcessing`).
                s.timer = if fits { s.timer - 1 } else { FILL_TIME };
                return false;
            }
            // На 5-м тике до конца — вылить (`processingTicks == 5`), потом уже считать дальше.
            let pour = s.timer == 5 && fits;
            s.timer -= 1;
            if pour {
                let have = s.fluid.as_ref().map_or(0, |f| f.1);
                s.fluid = Some((fluid.clone(), have + amount));
                s.item = result.clone();
                s.touched();
                return true;
            }
            if s.timer <= 0 {
                s.timer = -1;
                s.touched();
            }
            false
        })
        .unwrap_or(false);
        if poured {
            if !plot::in_area(pos.x, pos.z) {
                crate::advancements::owned_event(&*host, level, nbt, crate::advancements::Builtin::Drain);
            }
            let at = (pos.as_dvec3() + 0.5).to_array();
            let sound = if fluid.id() == "minecraft:lava" { "minecraft:item.bucket.empty_lava" } else { "minecraft:item.bucket.empty" };
            crate::sounds::play(host, level, sound, at, mod_api::SoundSource::Blocks, 0.5, 1.0);
        }
        return;
    }
    // Положенный сверху — слить на месте и стоять.
    if dir == IVec3::ZERO {
        if empt.is_some() && timer < 0 {
            let _ = with_store(dim, pos, |s| {
                s.timer = FILL_TIME;
                s.since = now;
                s.touched();
            });
        }
        return;
    }
    // Ехать.
    let crossed = with_store(dim, pos, |s| {
        let prev = s.along;
        s.along = (s.along + DRAIN_STEP).min(1.0 + DRAIN_STEP);
        prev < 0.5 && s.along >= 0.5
    })
    .unwrap_or(false);
    if crossed && empt.is_some() {
        let _ = with_store(dim, pos, |s| {
            s.along = 0.5;
            s.timer = FILL_TIME;
            s.since = now;
            s.touched();
        });
        return;
    }
    if with_store(dim, pos, |s| s.along <= 1.0).unwrap_or(true) {
        return;
    }
    let _ = with_store(dim, pos, |s| s.along = 1.0);
    // Выход (`beltPosition > 1`).
    let next = pos + dir;
    let ns = state_at(&*host, level, next);
    let nb = kinetics::block_of(&ns);
    let rest: Option<Option<ItemStack>> = if nb == DRAIN {
        Some(drain_insert(&*host, dim, next, item.clone(), dir))
    } else if nb == crate::logistics::DEPOT {
        Some(if crate::logistics::depot_free(dim, next) && crate::logistics::give(dim, next, item.clone(), dir) { None } else { Some(item.clone()) })
    } else if crate::beltinv::is_belt_at(&*host, level, next) {
        Some(if crate::beltinv::offer(&*host, dim, level, next, dir, &item) { None } else { Some(item.clone()) })
    } else if crate::transport::is_chute_block(nb) && !crate::chute::direct(&*host, level, next) {
        Some(Some(item.clone()))
    } else if crate::transport::is_funnel(nb) || crate::transport::is_chute_block(nb) {
        Some(crate::transport::insert_at(host, level, next, Some(direction(-dir)), item.clone()))
    } else {
        None
    };
    match rest {
        Some(rest) => {
            if rest.as_ref().map(|r| r.count()) != Some(item.count()) {
                if nb == DRAIN && rest.is_none() && !plot::in_area(pos.x, pos.z) {
                    crate::advancements::owned_event(&*host, level, nbt, crate::advancements::Builtin::ChainedDrain);
                }
                let _ = with_store(dim, pos, |s| {
                    s.item = rest;
                    s.touched();
                });
            }
        }
        None => {
            // Нет приёмника: вылететь, если с той стороны не стенка (`hasBlockSolidSide`).
            let solid = mech::cell_boxes(&*host, level, next).is_some_and(|b| crate::beltinv::face_solid(&b, -dir));
            if solid {
                return;
            }
            let out = pos.as_dvec3() + 0.5 + dir.as_dvec3() * 0.75;
            let motion = dir.as_dvec3() * DRAIN_STEP as f64 + DVec3::new(0.0, 1.0 / 8.0, 0.0);
            // У Create `outPos.add(...)` без присваивания — сдвига по движению нет.
            let out = out + DVec3::new(0.0, 6.0 / 16.0, 0.0);
            let _ = level.spawn_item_with_motion(host, out.x, out.y, out.z, item, motion.to_array(), 10);
            let _ = with_store(dim, pos, |s| {
                s.item = None;
                s.touched();
            });
        }
    }
}

// ───────────────────────── клики ─────────────────────────

/// Ведро по баку: клик забирает сервер. Общее правило сервера и клиента
/// (`clicks::client_takes_click`).
pub(crate) fn bucket_takes(state: &str, held: &str) -> bool {
    is_tank(kinetics::block_of(state)) && (held == "minecraft:bucket" || held.ends_with("_bucket"))
}

/// Клик по сливу (`ItemDrainBlock.useItemOn`) забирает сервер — кроме блока в руке (его ставят):
/// ведро обменивается жидкостью с баком слива, иначе лежащий предмет уходит в руку. Общее
/// правило сервера и клиента (`clicks::client_takes_click`).
pub(crate) fn drain_takes(host: &dyn Host, state: &str, held: Option<&ItemStack>) -> bool {
    kinetics::block_of(state) == DRAIN && held.is_none_or(|h| host.item_block(h.item()).is_none() || h.item().id(host).ends_with("_bucket"))
}

fn is_creative_tank(host: &dyn Host, level: LevelRef, p: IVec3) -> bool {
    is_creative(kinetics::block_of(&state_at(host, level, p)))
}

/// Творческий бак: задать жидкость (`setContainedFluid`) — полный бак этой жидкости или пусто.
fn creative_set(host: &mut dyn ServerHost, level: LevelRef, dim: &str, end: &End, fluid: Option<&str>) {
    let End::Tank(p) = end else { return };
    if !is_creative_tank(host, level, *p) {
        return;
    }
    let cells = tank_cells_at(host, level, *p);
    if crate::steam::active(dim, &cells) { return; }
    let cap = cells.len() as u32 * tank_cap();
    let kind=fluid.map(FluidKind::plain);
    tank_set(host,level,&cells,kind.as_ref().map(|f|(f,cap)));
}

fn tank_bucket(host: &mut dyn ServerHost, click: &mod_api::BlockClick<'_>, held: &str) -> Option<InteractionResult> {
    let end = End::Tank(IVec3::from_array(click.pos));
    bucket_exchange(host, click, held, &end)
}

/// Ведро с жидкостью — вылить в ёмкость `end`, пустое — набрать (`FluidHelper.tryExchange`).
fn bucket_exchange(host: &mut dyn ServerHost, click: &mod_api::BlockClick<'_>, held: &str, end: &End) -> Option<InteractionResult> {
    let dim = click.dimension.key().id().to_owned();
    let level = level_of(&*host, &dim)?;
    let pos = IVec3::from_array(click.pos);
    let creative = host.player(click.player).and_then(|p| p.is_creative(&*host)) == Some(true);
    let at = (pos.as_dvec3() + 0.5).to_array();
    let ent = host.entity(click.player_entity_id as u32).or_else(|| host.player(click.player).map(|p| p.entity()))?;
    if let Some(fluid) = crate::processing::bucket_fluid(&*host, held) {
        let kind=FluidKind::plain(fluid);
        if fill(host, level, &dim, end, &kind, BUCKET, true) < BUCKET {
            return Some(InteractionResult::Success);
        }
        if fill(host,level,&dim,end,&kind,BUCKET,false)!=BUCKET {return Some(InteractionResult::Success);}
        creative_set(host, level, &dim, end, Some(fluid));
        if !creative {
            let empty = crate::sawing::stack_of(&*host, "minecraft:bucket", 1);
            let _ = mod_api::LivingRef::new(ent).set_hand_item(host, click.hand, empty);
        }
        let sound = if fluid == "minecraft:lava" { "minecraft:item.bucket.empty_lava" } else { "minecraft:item.bucket.empty" };
        crate::sounds::play(host, level, sound, at, mod_api::SoundSource::Blocks, 1.0, 1.0);
        return Some(InteractionResult::Success);
    }
    if held != "minecraft:bucket" {
        return Some(InteractionResult::Success);
    }
    let Some((f, a)) = drain(host, level, &dim, end, None, BUCKET, true) else { return Some(InteractionResult::Success) };
    if !f.is_plain() { return Some(InteractionResult::Success) }
    let Some(full) = crate::material_fluids::bucket(host,f.id()).and_then(|k| ItemStack::new(k, 1)) else { return Some(InteractionResult::Success) };
    if a < BUCKET {
        return Some(InteractionResult::Success);
    }
    if !drain(host,level,&dim,end,Some(&f),BUCKET,false).is_some_and(|(_,n)|n==BUCKET) {
        return Some(InteractionResult::Success);
    }
    creative_set(host, level, &dim, end, None);
    if !creative {
        let living = mod_api::LivingRef::new(ent);
        let hand = click.stack.cloned();
        let rest = hand.and_then(|s| s.shrink(1));
        let _ = living.set_hand_item(host, click.hand, rest.clone().or(Some(full.clone())));
        if rest.is_some()
            && let Some(pl) = host.player(click.player)
            && pl.give_stack(host, full.clone()).is_err()
        {
            let _ = level.spawn_item_with_motion(host, at[0], at[1], at[2], full, [0.0, 0.1, 0.0], 10);
        }
    }
    let sound = if f.id() == "minecraft:lava" { "minecraft:item.bucket.fill_lava" } else { "minecraft:item.bucket.fill" };
    crate::sounds::play(host, level, sound, at, mod_api::SoundSource::Blocks, 1.0, 1.0);
    Some(InteractionResult::Success)
}

fn drain_click(host: &mut dyn ServerHost, click: &mod_api::BlockClick<'_>) -> Option<InteractionResult> {
    let dim = click.dimension.key().id().to_owned();
    let level = level_of(&*host, &dim)?;
    let pos = IVec3::from_array(click.pos);
    let held = click.stack.map(|s| s.item().id(&*host)).unwrap_or_default();
    if held == "minecraft:bucket" || held.ends_with("_bucket") {
        let before = with_store(&dim, pos, |s| s.fluid.clone());
        bucket_exchange(host, click, &held, &End::Drain(pos));
        // Обмен состоялся — клик потрачен; иначе (`tryExchange` не прошёл) снять лежащее.
        if with_store(&dim, pos, |s| s.fluid.clone()) != before {
            return Some(InteractionResult::Success);
        }
    }
    let player = host.player(click.player)?;
    let taken = with_store(&dim, pos, |s| {
        let t = s.item.take();
        if t.is_some() {
            s.timer = -1;
            s.touched();
        }
        t
    })
    .flatten();
    if let Some(t) = taken {
        let at = (pos.as_dvec3() + 0.5).to_array();
        if player.give_stack(host, t.clone()).is_err() {
            let _ = level.spawn_item_with_motion(host, at[0], at[1] + 0.5, at[2], t, [0.0, 0.1, 0.0], 10);
        }
        let _ = level.play_sound(host, "minecraft:entity.item.pickup", at, mod_api::SoundSource::Players, 0.2, 1.0 + fx::rand() as f32);
    }
    Some(InteractionResult::Success)
}

#[mod_api::horizon_part]
impl BlockPart for FluidBlock {
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<mod_api::BlockState>> {
        let name = level.state_string(e.state)?;
        let c = e.context;
        let pos = IVec3::new(c.pos.x, c.pos.y, c.pos.z);
        let read = |q: IVec3| level.block_state(q.to_array()).and_then(|b| level.state_string(b)).unwrap_or_default();
        match kinetics::block_of(&name) {
            PIPE => {
                let face = IVec3::new(c.pos.x - c.hit_pos.x, c.pos.y - c.hit_pos.y, c.pos.z - c.hit_pos.z);
                let hint = if face.abs().max_element() == 1 && face.abs().element_sum() == 1 { face } else { IVec3::Y };
                let mut s = pipe_state(&read, pos, None, hint);
                if placed_in_water(level, pos) {
                    s = plotsrv::with_prop(&s, "waterlogged", "true");
                }
                level.block_state_id(&s).map(Some)
            }
            b if is_tank(b) => {
                // `FluidVesselBlock.getStateForPlacement`: ось блока, по которому кликнули, если она бывает
                // только лежачей; с Shift — по взгляду.
                let clicked = IVec3::from_array([c.hit_pos.x, c.hit_pos.y, c.hit_pos.z]);
                let taken = (!c.sneaking).then(|| read(clicked)).and_then(|s| {
                    let axis = kinetics::prop(&s, "axis").filter(|a| *a != "y")?.to_owned();
                    level.block_state_id(&plotsrv::with_prop(&s, "axis", "y")).is_none().then_some(axis)
                });
                let axis = taken.unwrap_or_else(|| if crate::packager::ordered_by_nearest(c.yaw, 0.)[0].x != 0 { "x" } else { "z" }.to_owned());
                level.block_state_id(&fresh(b, &axis)).map(Some)
            }
            _ => None,
        }
    }

    /// Сосед сменился: труба — пересчитать соединения; бак — пересобрать в тике.
    fn update_shape(&self, level: &mut dyn mod_api::LevelTicksHost, e: &mut mod_api::UpdateShapeEvent) -> Option<mod_api::BlockState> {
        let s = level.state_string(e.state)?;
        let pos = IVec3::new(e.pos.x, e.pos.y, e.pos.z);
        match kinetics::block_of(&s) {
            PIPE => {
                // update_shape has no block-entity lookup. Keep current topology until
                // the authoritative world can see real local/neighbor bracket data.
                crate::pipes::queue_regular(e.dimension.key().id(), pos);
                if flag(&s,"waterlogged") {
                    level.schedule_fluid_tick([e.pos.x,e.pos.y,e.pos.z],"minecraft:water",5);
                }
                Some(e.state)
            }
            b if is_tank(b) => {
                if let Some(key) = key_of(b) {
                    level.schedule_block_tick([e.pos.x, e.pos.y, e.pos.z], key, 1);
                }
                None
            }
            _ => None,
        }
    }

    /// Запланированный тик бака — пересборка; остальным (вода в залитой трубе) — как обычно.
    fn tick_block(&self, level: &mut dyn mod_api::LevelWriteHost, e: &mut mod_api::TickBlockEvent) -> mod_api::Flow {
        let p = IVec3::new(e.pos.x, e.pos.y, e.pos.z);
        let tank = level.block_state(p.to_array()).and_then(|b| level.state_string(b)).is_some_and(|s| is_tank(kinetics::block_of(&s)));
        if !tank {
            return mod_api::Flow::Continue;
        }
        REFORM.lock().unwrap_or_else(|e|e.into_inner()).insert((e.dimension.key().id().to_owned(),p));
        mod_api::Flow::Cancel
    }

    fn has_analog_output(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::HasAnalogOutputEvent) {
        if level.state_string(e.state).is_some_and(|s| is_tank(kinetics::block_of(&s))) {
            e.output = true;
        }
    }

    /// `FluidTankBlock.getAnalogOutputSignal`: заполненность всего бака.
    fn analog_output(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::AnalogOutputEvent) {
        let read = |q: IVec3| level.block_state(q.to_array()).and_then(|b| level.state_string(b)).unwrap_or_default();
        let p = IVec3::new(e.pos.x, e.pos.y, e.pos.z);
        if !is_tank(kinetics::block_of(&read(p))) {
            return;
        }
        let cells = tank_cells(&read, p);
        let amount = cells.iter().filter_map(|q| tank_cell(&level.block_entity_data_at(q.to_array())?)?).map(|(_, n)| n).sum();
        e.output = redstone(amount, cells.len() as u32 * tank_cap());
    }

    fn use_item_on(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseItemOnEvent<'_>) -> Option<InteractionResult> {
        let s = host.block_state_string(e.state)?;
        let held = e.click.stack.map(|st| st.item().id(&*host)).unwrap_or_default();
        if bucket_takes(&s, &held) {
            return tank_bucket(host, e.click, &held);
        }
        if crate::pipes::encase_takes(&s, &held) {
            return crate::pipes::encase(host, e.click, &s);
        }
        if held != "create:wrench" && drain_takes(&*host, &s, e.click.stack) {
            return drain_click(host, e.click);
        }
        None
    }

    fn use_without_item(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        let s = host.block_state_string(e.state)?;
        if drain_takes(&*host, &s, None) {
            return drain_click(host, e.click);
        }
        None
    }

    /// Сломан игроком: предмет со слива выпадает.
    fn on_destroyed_by_player(&self, host: &mut dyn ServerHost, e: &mut mod_api::OnDestroyedByPlayerEvent<'_>) -> Option<bool> {
        let player = host.player(e.player)?;
        let level = player.entity().level(&*host)?;
        let dim = level.dimension().id(&*host)?;
        let pos = IVec3::from_array(e.pos);
        let s = stores(|m| m.remove(&(dim, pos)));
        if let Some(item) = s.and_then(|s| s.item) {
            let at = pos.as_dvec3() + 0.5;
            let _ = level.spawn_item_with_motion(host, at.x, at.y, at.z, item, [0.0, 0.1, 0.0], 10);
        }
        None
    }
}

static TANK_KEY: std::sync::OnceLock<mod_api::BlockKey> = std::sync::OnceLock::new();
static CREATIVE_KEY: std::sync::OnceLock<mod_api::BlockKey> = std::sync::OnceLock::new();

/// Журнал отката хранилища (`txundo`): сверить, затем снять содержимое до изменения.
fn tx_settle(host: &mut dyn ServerHost, dim: &str, pos: IVec3) {
    crate::txundo::settle(host, dim, pos.to_array());
}

fn tx_record(host: &mut dyn ServerHost, dim: &str, pos: IVec3) {
    tx_settle(host, dim, pos);
    let d = dim.to_owned();
    crate::txundo::record(host, dim, pos.to_array(), || {
        let old: Store = with_store(&d, pos, |x| x.clone())?;
        Some(move || {
            with_store(&d, pos, |x| {
                *x = old;
                x.touched();
            });
        })
    });
}

/// Предмет слива для воронок и жёлобов: вставить, когда пусто; забрать, когда не сливается.
struct DrainItems {
    dim: String,
    pos: IVec3,
    /// Грань, через которую кладут: сбоку — предмет поедет насквозь, сверху/снизу — встанет в центре.
    side: Option<Direction>,
}

impl ResourceHandler<ItemResource> for DrainItems {
    fn size(&self, _host: &mut dyn ServerHost) -> usize {
        1
    }
    fn resource(&self, host: &mut dyn ServerHost, _index: usize) -> Option<ItemResource> {
        tx_settle(host, &self.dim, self.pos);
        with_store(&self.dim, self.pos, |s| s.item.as_ref().map(ItemResource::of)).flatten()
    }
    fn amount(&self, host: &mut dyn ServerHost, _index: usize) -> u32 {
        tx_settle(host, &self.dim, self.pos);
        with_store(&self.dim, self.pos, |s| s.item.as_ref().map_or(0, |i| i.count())).unwrap_or(0)
    }
    fn capacity(&self, host: &mut dyn ServerHost, _index: usize, resource: &ItemResource) -> u32 {
        host.max_stack_size(resource.item()).unwrap_or(64)
    }
    fn insert(&self, _host: &mut dyn ServerHost, _tx: &Transaction, _index: usize, resource: &ItemResource, amount: u32) -> u32 {
        let mut st = resource.as_stack().clone();
        if amount == 0 || st.set_count(amount).is_err() {
            return 0;
        }
        // Едет от грани внутрь (`ItemDrainItemHandler.insertItem`).
        let dir = match self.side {
            Some(Direction::North) => IVec3::Z,
            Some(Direction::South) => IVec3::NEG_Z,
            Some(Direction::West) => IVec3::X,
            Some(Direction::East) => IVec3::NEG_X,
            _ => IVec3::ZERO,
        };
        tx_record(_host, &self.dim, self.pos);
        let rest = drain_insert(&*_host, &self.dim, self.pos, st, dir);
        amount - rest.map_or(0, |r| r.count())
    }
    fn extract(&self, host: &mut dyn ServerHost, _tx: &Transaction, _index: usize, resource: &ItemResource, amount: u32) -> u32 {
        tx_record(host, &self.dim, self.pos);
        with_store(&self.dim, self.pos, |s| {
            let Some(it) = s.item.as_mut() else { return 0 };
            if ItemResource::of(it) != *resource {
                return 0;
            }
            let n = amount.min(it.count());
            if n == it.count() {
                s.item = None;
            } else if it.set_count(it.count() - n).is_err() {
                return 0;
            }
            s.touched();
            n
        })
        .unwrap_or(0)
    }
}

// ───────────────────────── клиент ─────────────────────────

pub(crate) fn draw_rich(host: &dyn ClientHost, draw: &mut dyn mod_api::BlockEntityDrawContext, fluid: &FluidKind, amount: u32, b: [f32; 6]) {
    if fluid.id()==material_potions::POTION {
        crate::material_fluids::draw_sprite(draw,material_potions::STILL,material_potions::color(fluid),amount,b);
    } else {
        crate::material_fluids::draw(host,draw,fluid.id(),amount,b);
    }
}

/// Клиент: что слив показывал в прошлый раз (`ItemDrainRenderer` + `LerpedFloat` уровня):
/// отметка состояния с сервера и когда её увидели, показанный уровень жидкости и его время.
#[derive(Clone, Copy)]
struct DrainSeen {
    mark: (i32, i32, u32),
    seen: f64,
    level: f32,
    level_at: f64,
}
static DRAIN_SEEN: Mutex<Option<HashMap<IVec3, DrainSeen>>> = Mutex::new(None);

pub(crate) fn client_clear() {
    crate::steam::clear_client();
    *DRAIN_SEEN.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// Жидкость, которую показывает клетка.
fn shown_fluid(c: &Compound) -> Option<(FluidKind, u32)> {
    match (c.get(&"F".into()), c.get(&"A".into())) {
        (Some(Tag::String(f)), Some(Tag::Int(a))) => FluidKind::from_tag(f.to_string_lossy(),c.get(&"FC".into())).map(|f|(f,(*a).max(0) as u32)),
        _ => None,
    }
}

/// `FluidVesselRenderer`: жидкость лежачего бака — одна коробка на весь бак, рисует её угол.
fn render_lying(host: &dyn ClientHost, draw: &mut dyn mod_api::BlockEntityDrawContext, s: &str, c: &Compound, pos: IVec3) {
    let Some((fluid, own)) = shown_fluid(c) else { return };
    let f = frame(s);
    let w = num(s, "width").clamp(1, 3);
    let level = host.local_player().and_then(|u| u.entity().level(host));
    // Ряды наполняются снизу вверх: хватает по одной клетке из каждого.
    let above = |i: i32| {
        let data = host.block_entity(level?, (pos + IVec3::Y * i).to_array())?.data(host)?;
        let Some(Tag::Compound(c)) = data.get(&SHOW_KEY.into()) else { return None };
        shown_fluid(c).map(|(_, a)| a)
    };
    let amount = own + (1..w).filter_map(above).sum::<u32>();
    let read = |q: IVec3| level.map(|l| state_at(host, l, q)).unwrap_or_default();
    let mut len = 1;
    let mut end = flag(s, f.end);
    while !end && len < cfg::FLUID_TANK_MAX_HEIGHT.get() {
        let next = read(pos + f.along * len);
        if !alike(&next, s) {
            break;
        }
        end = flag(&next, f.end);
        len += 1;
    }
    let (cap, hull, puddle) = (0.25, 1.0 / 16.0 + 1.0 / 128.0, 1.0 / 16.0);
    let total = w as f32 - 2.0 * hull - puddle;
    let height = (amount as f32 / (w as u32 * tank_cap()) as f32).clamp(0.0, 1.0) * total;
    if height < 1.0 / 512.0 {
        return;
    }
    let (long, wide) = ((cap, len as f32 - cap), (hull, w as f32 - hull));
    let (x, z) = if f.along == IVec3::X { (long, wide) } else { (wide, long) };
    draw_rich(host, draw, &fluid, amount, [x.0, hull + puddle, z.0, x.1, hull + puddle + height, z.1]);
}

fn render(host: &dyn ClientHost, draw: &mut dyn mod_api::BlockEntityDrawContext, s: &str, c: &Compound, pos: IVec3) {
    let fluid = shown_fluid(c);
    let int = |k: &str| match c.get(&k.into()) {
        Some(Tag::Int(v)) => *v,
        _ => -1,
    };
    let px = 1.0 / 16.0;
    match kinetics::block_of(s) {
        TANK | CREATIVE_TANK => {
            let Some((f, a)) = fluid else { return };
            // Стенки — только по краям конструкции (`FluidTankRenderer`).
            let w = num(s, "width").clamp(1, 3);
            let (col, row) = (num(s, "col"), num(s, "row"));
            let x0 = if col == 0 { px } else { 0.0 };
            let x1 = if col == w - 1 { 1.0 - px } else { 1.0 };
            let z0 = if row == 0 { px } else { 0.0 };
            let z1 = if row == w - 1 { 1.0 - px } else { 1.0 };
            // Дно и крышка — по 4 пикселя (tools/gen_tank_models.py).
            let y0 = if flag(s, "bottom") { 4.0 * px } else { 0.0 };
            let top = if flag(s, "top") { 12.0 * px } else { 1.0 };
            let y1 = y0 + (top - y0) * (a as f32 / tank_cap() as f32).clamp(0.0, 1.0);
            draw_rich(host, draw, &f, a, [x0, y0, z0, x1, y1, z1]);
        }
        SPOUT => {
            // Носик (`SpoutRenderer`): три части; во время разлива — струя вниз.
            for m in ["create:block/spout/top", "create:block/spout/middle", "create:block/spout/bottom"] {
                create::draw_model(draw, m, &[], None);
            }
            let Some((f, a)) = fluid else { return };
            let lv = (a as f32 / SPOUT_CAP as f32).clamp(0.0, 1.0);
            draw_rich(host, draw, &f, a, [3.0 * px, 4.0 * px, 3.0 * px, 13.0 * px, 4.0 * px + 8.0 * px * lv, 13.0 * px]);
            if int("Timer") >= 5 {
                draw_rich(host, draw, &f, a, [7.0 * px, -1.0 - 3.0 * px, 7.0 * px, 9.0 * px, -7.0 * px, 9.0 * px]);
            }
        }
        DRAIN => {
            let now = kinetics::clock(draw.partial());
            let float = |k: &str| match c.get(&k.into()) {
                Some(Tag::Float(v)) => f32::from_bits(*v),
                _ => 0.0,
            };
            let timer = int("Timer");
            let along = float("Along");
            let mark = (int("Ins"), (timer >= 0) as i32, along.to_bits());
            let target = fluid.as_ref().map_or(0.0, |(_, a)| (*a as f32 / DRAIN_CAP as f32).clamp(0.0, 1.0));
            // Уровень догоняет настоящий (`LerpedFloat.chase(…, .5, Chaser.EXP)` за тик).
            let seen = {
                let mut g = DRAIN_SEEN.lock().unwrap_or_else(|e| e.into_inner());
                let m = g.get_or_insert_with(HashMap::new);
                let e = m.entry(pos).or_insert(DrainSeen { mark, seen: now, level: target, level_at: now });
                if e.mark != mark {
                    e.mark = mark;
                    e.seen = now;
                }
                let dt = (now - e.level_at).clamp(0.0, 20.0) as f32;
                e.level += (target - e.level) * (1.0 - 0.5f32.powf(dt));
                e.level_at = now;
                if crate::ponder::show::frame().is_some() {
                    e.seen = f64::from(int("Ins"));
                }
                *e
            };
            if let Some((f, a)) = &fluid {
                draw_rich(host, draw, f, *a, [2.0 * px, 5.0 * px, 2.0 * px, 14.0 * px, 5.0 * px + 7.0 * px * seen.level.max(0.02), 14.0 * px]);
            }
            if let Some(Tag::String(id)) = c.get(&"Item".into()) {
                let id = id.to_string_lossy();
                let Some(key) = mod_api::Identifier::parse(&id).ok().and_then(|i| host.item_key(&i)) else { return };
                let Some(stack) = ItemStack::new(key, 1) else { return };
                let block = crate::beltinv::item_is_3d(host, &id, stack.item());
                // Путь по сливу: едет с отметки, пока сервер не скажет иное; въезжающий
                // сливаемый — до центра, прочие — до края выхода.
                let axis = |k: &str| match c.get(&k.into()) {
                    Some(Tag::Int(v)) => (*v).clamp(-1, 1),
                    _ => 0,
                };
                let dir = IVec3::new(axis("DX"), 0, axis("DZ"));
                let stop = matches!(c.get(&"Stop".into()), Some(Tag::Byte(1)));
                let pos_along = if timer >= 0 || dir == IVec3::ZERO {
                    0.5
                } else {
                    let cap: f32 = if stop { 0.5 } else { 1.0 };
                    (along + (now - seen.seen) as f32 * DRAIN_STEP).min(cap.max(along))
                };
                let off = dir.as_vec3() * (pos_along - 0.5);
                draw.push();
                draw.translate([0.5 + off.x, 13.0 * px, 0.5 + off.z]);
                let at = crate::client::seen_center(pos) + off.as_dvec3();
                let along = if dir == IVec3::ZERO { 0.0 } else { pos_along };
                crate::beltinv::draw_stack(host, draw, &stack, block, int("Count").max(1) as u32, 0, at, crate::beltinv::Surface::Drain(dir, along));
                draw.pop();
            }
        }
        _ => {}
    }
}

/// Общая ёмкость бака для труб и других модов и укладка слоем.
fn connect(r: &mut dyn Registrar, name: &str) {
    let key=r.block_key(name);
    r.block_capability_before_game(&FLUIDS,&key,|host,side,_state,_be|{
        let h=TankHandle::at(&*host,side.level,IVec3::from_array(side.pos),None)?;
        Some(Box::new(h) as Box<dyn ResourceHandler<FluidResource>>)
    });
    let item=r.item_key(name);
    r.item_part(item,crate::vault::LayerItem);
}

/// Лежачий бак аддона.
pub(crate) fn add_lying(r: &mut dyn Registrar, id: &str) {
    let ty=r.block_entity_type(id).blocks(&[id]).build();
    if let Err(e)=r.block_entity_part(&ty,FluidBlock) {
        eprintln!("physblock: бак {id} не подключён: {e:?}");
    }
    connect(r,id);
}

pub(crate) fn register(r: &mut dyn Registrar) {
    for kind in ["create:filling", "create:emptying"] {
        r.register_recipe_type(kind);
        r.register_raw_recipe_serializer(kind, kind);
    }

    let ty = r.block_entity_type("create:fluid_tank").blocks(&[TANK, CREATIVE_TANK, SPOUT, DRAIN]).build();
    if let Err(e) = r.block_entity_part(&ty, FluidBlock) {
        eprintln!("physblock: баки не подключены: {e:?}");
    }
    // Бак, разливатель и слив получают часть блока через тип блок-сущности (выше); второй раз
    // её не подключать — Horizon откажет при запуске.
    let _ = TANK_KEY.set(r.block_key(TANK));
    let _ = CREATIVE_KEY.set(r.block_key(CREATIVE_TANK));
    for name in [TANK,CREATIVE_TANK] {
        connect(r,name);
    }
    let pipe=r.block_entity_type(PIPE).blocks(&[PIPE]).build();
    if let Err(e)=r.block_entity_part(&pipe,FluidBlock){
        eprintln!("physblock: обычная труба не подключена: {e:?}");
    }
    let drain_key = r.block_key(DRAIN);
    r.block_capability(&ITEMS, &drain_key, |host, side, _state, _be| {
        let dim = side.level.dimension().id(&*host)?;
        let pos = IVec3::from_array(side.pos);
        with_store(&dim, pos, |_| ())?;
        Some(Box::new(DrainItems { dim, pos, side: side.side }) as Box<dyn ResourceHandler<ItemResource>>)
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    fn tank_state(w: i32, col: i32, row: i32, top: bool, bottom: bool) -> String {
        format!("{TANK}[bottom={bottom},col={col},row={row},shape={},top={top},width={w}]", tank_shape(w, col, row))
    }

    #[test]
    fn lying_tank_windows_follow_the_original() {
        // Во всю длину: окна только по бокам, у нижнего ряда — вверху блока.
        assert_eq!(lying_shape(1, 1, 5, 2, 0, 0), "window");
        assert_eq!([0, 1, 2].map(|r| lying_shape(1, 3, 5, 2, 0, r)), ["window_top", "window_middle", "window_bottom"]);
        assert_eq!(lying_shape(1, 3, 5, 2, 1, 0), "plain");
        // У концов и на третях — по два коротких окна.
        assert_eq!([0, 1, 2, 3].map(|l| lying_shape(2, 1, 4, l, 0, 0)), ["window_single", "plain", "plain", "window_single"]);
        assert_eq!((0..9).filter(|&l| lying_shape(3, 2, 9, l, 1, 1) == "window_bottom_single").collect::<Vec<_>>(), [2, 6]);
        // Полоса — средний ряд целиком.
        assert_eq!([0, 1, 2].map(|r| lying_shape(4, 3, 2, 0, 1, r)), ["plain", "window", "plain"]);
        // Ключ пропускает виды, которым бак мал.
        assert_eq!([0, 1].map(|k| next_windows(k, 1, 1)), [1, 0]);
        assert_eq!([0, 1, 2, 3, 4].map(|k| next_windows(k, 3, 3)), [1, 2, 3, 4, 0]);
        assert_eq!([1, 2].map(|k| next_windows(k, 3, 2)), [2, 4]);
        // Сигнал: пустой бак молчит, полный — 15.
        assert_eq!([0, 1, 4000, 8000].map(|n| redstone(n, 8000)), [0, 1, 8, 15]);
        let f = frame("mymod:tank[axis=z,col=0]");
        assert_eq!((f.along, f.across, f.up, f.start), (IVec3::Z, IVec3::X, IVec3::Y, "negative"));
        assert_eq!(frame("create:fluid_tank[bottom=true]").along, IVec3::Y);
    }

    #[test]
    fn different_fluids_meet_where_the_later_one_arrives_first() {
        let c = |x: i32| IVec3::new(x, 0, 0);
        let (water, lava) = (FluidKind::plain("minecraft:water"), FluidKind::plain("minecraft:lava"));
        // Два насоса навстречу: первый x=0 и встречный x=6, трубы 1..=5.
        let mut f = HashMap::new();
        advance_front(&mut f, (1..=5).map(c), (c(0), usize::MAX), &water, 1.0);
        advance_front(&mut f, (1..=5).rev().map(c), (c(6), usize::MAX), &lava, 1.0);
        assert_eq!(meeting(&f).map(|m| (m.0, m.3)), Some((c(3), 3.0)));
        // Одинаковые жидкости не мешают друг другу.
        let mut f = HashMap::new();
        advance_front(&mut f, (1..=5).map(c), (c(0), usize::MAX), &water, 1.0);
        advance_front(&mut f, (1..=5).rev().map(c), (c(6), usize::MAX), &water, 1.0);
        assert!(meeting(&f).is_none());
        // Два источника у одной трубы сходятся в ней; дальше по пути повторной встречи нет.
        let mut f = HashMap::new();
        advance_front(&mut f, [c(1), c(2)].into_iter(), (c(9), 0), &water, 2.0);
        advance_front(&mut f, [c(1), c(2)].into_iter(), (c(9), 1), &lava, 2.0);
        assert_eq!(meeting(&f).map(|m| (m.0, m.3)), Some((c(1), 2.0)));
        assert_eq!((pipe_ticks(0.0), pipe_ticks(256.0)), (32.0, 1.0));
    }

    fn splash_swiftness()->FluidKind {
        let mut components=Compound::new();
        components.insert("minecraft:potion_contents".into(),Tag::String("minecraft:swiftness".into()));
        components.insert("create:potion_fluid_bottle_type".into(),Tag::String("splash".into()));
        FluidKind::from_tag("create:potion".into(),Some(&Tag::Compound(components))).unwrap()
    }

    #[test]
    fn tank_payload_keeps_legacy_quantity_and_full_potion_components() {
        let mut saved=Compound::new();
        saved.insert(SAVE_KEY.into(),Tag::compound([("Fluid",Tag::String("minecraft:water".into())),("Amount",Tag::Int(1000))]));
        saved.insert("Unrelated".into(),Tag::Byte(7));
        assert_eq!(tank_cell(&saved),Some(Some((FluidKind::plain("minecraft:water"),1000))));
        let potion=splash_swiftness();
        put_tank_cell(&mut saved,Some((&potion,779)));
        assert_eq!(tank_cell(&saved),Some(Some((potion,779))));
        assert_eq!(saved.get(&"Unrelated".into()),Some(&Tag::Byte(7)));
        put_tank_cell(&mut saved,Some((&FluidKind::plain("minecraft:water"),1000)));
        assert_eq!(tank_cell(&saved),Some(Some((FluidKind::plain("minecraft:water"),1000))));
        put_tank_cell(&mut saved,None);
        assert_eq!(tank_cell(&saved),Some(None));
    }

    #[test]
    fn transactional_controller_rejects_unloaded_or_torn_multiblock() {
        let mut world=HashMap::new();
        for y in 0..2 { for x in 0..2 { for z in 0..2 {
            world.insert(IVec3::new(x,y,z),tank_state(2,x,z,y==1,y==0));
        }}}
        let read=|p|world.get(&p).cloned().unwrap_or_default();
        assert_eq!(strict_tank_cells(&read,IVec3::new(1,1,1)).unwrap().len(),8);
        world.remove(&IVec3::new(1,1,1));
        let read=|p|world.get(&p).cloned().unwrap_or_default();
        assert!(strict_tank_cells(&read,IVec3::ZERO).is_none());
        world.insert(IVec3::new(1,1,1),tank_state(2,1,0,true,false));
        let read=|p|world.get(&p).cloned().unwrap_or_default();
        assert!(strict_tank_cells(&read,IVec3::ZERO).is_none());
    }

    #[test]
    fn physical_layer_shares_conserve_every_millibucket_and_reject_aliases() {
        let cells=[IVec3::X+IVec3::Y,IVec3::X,IVec3::Y,IVec3::ZERO];
        assert_eq!(tank_shares(&cells,16_003).unwrap(),[(IVec3::ZERO,8000),(IVec3::X,8000),(IVec3::Y,2),(IVec3::X+IVec3::Y,1)]);
        assert!(tank_shares(&cells,32_001).is_none());
        assert!(tank_shares(&[IVec3::ZERO,IVec3::ZERO],1000).is_none());
    }

    #[test]
    fn pfi_pump_uses_actual_sdk_fluids_journal_for_commit_refusal_and_abort() {
        use mod_api::testing::{FakeHost,FakeTank};
        mod_api::__private::initialize().unwrap();
        let _phase=mod_api::__private::PhaseOwner::scope(mod_api::__private::ModPhase::World);
        let mut h=FakeHost::new();
        h.registries.resolve_fluids(["create:potion","minecraft:water","minecraft:lava","minecraft:empty"]).unwrap();
        let potion=splash_swiftness();
        let res=potion.resource(&h).unwrap();
        let level=h.level.level();
        let source=[11,64,11];
        let first=[11,64,12];
        let second=[11,64,13];
        h.level.block_entity(source).tanks.push(FakeTank::new(8000));
        h.level.block_entity(source).tanks[0].held=Some(res.to_stack(1000));
        h.level.block_entity(first).tanks.push(FakeTank::new(8000));
        h.level.block_entity(second).tanks.push(FakeTank::new(499));
        let try_move=|host:&mut dyn ServerHost|{
            let a=level.capability(host,&FLUIDS,source,None).unwrap();
            let b=level.capability(host,&FLUIDS,first,None).unwrap();
            let c=level.capability(host,&FLUIDS,second,None).unwrap();
            commit_pump(host,&res,&[(0,a)],&[(0,b,500),(1,c,500)],1000)
        };
        let saved=|h:&FakeHost,p|h.level.block_entity_at(p).unwrap().tanks[0].held.clone();
        assert!(try_move(&mut h).is_none());
        assert_eq!(saved(&h,source).unwrap().amount,1000);
        assert!(saved(&h,first).is_none() && saved(&h,second).is_none());
        h.level.block_entity(second).tanks[0].capacity=500;
        let outer:Result<(),()>=h.transaction(|host,_| {
            assert_eq!(try_move(host),Some((vec![0],vec![0,1])));
            Err(())
        });
        assert!(outer.is_err());
        assert_eq!(saved(&h,source).unwrap().amount,1000);
        assert!(saved(&h,first).is_none() && saved(&h,second).is_none());
        assert_eq!(try_move(&mut h),Some((vec![0],vec![0,1])));
        assert!(saved(&h,source).is_none());
        for p in [first,second] {
            let result=saved(&h,p).unwrap();
            assert_eq!(result.amount,500);
            assert_eq!(FluidResource::of(&result),res);
        }
        // Reversing the pump takes fluid from its two earlier recipients and
        // returns it to the former source, preserving the exact component variant.
        let reverse=|host:&mut dyn ServerHost| {
            let a=level.capability(host,&FLUIDS,first,None).unwrap();
            let b=level.capability(host,&FLUIDS,second,None).unwrap();
            let c=level.capability(host,&FLUIDS,source,None).unwrap();
            commit_pump(host,&res,&[(0,a),(1,b)],&[(0,c,1000)],1000)
        };
        h.level.block_entity(source).tanks[0].held=Some(res.to_stack(8000));
        assert!(reverse(&mut h).is_none());
        for (p,n) in [(source,8000),(first,500),(second,500)] {
            assert_eq!(saved(&h,p),Some(res.to_stack(n)));
        }
        h.level.block_entity(source).tanks[0].held=None;
        assert_eq!(reverse(&mut h),Some((vec![0,1],vec![0])));
        assert_eq!(saved(&h,source),Some(res.to_stack(1000)));
        assert!(saved(&h,first).is_none() && saved(&h,second).is_none());
        assert_eq!(try_move(&mut h),Some((vec![0],vec![0,1])));
        // Losing an endpoint between probe and commit cannot keep the debit.
        h.level.remove_block_entity(source);
        let a=level.capability(&mut h,&FLUIDS,first,None).unwrap();
        assert!(commit_pump(&mut h,&res,&[(0,a)],&[],500).is_none());
        assert_eq!(saved(&h,first).unwrap().amount,500);
    }

    #[test]
    fn hive_and_cauldron_fallbacks_use_original_volumes_and_full_states() {
        assert_eq!(vanilla_drain("minecraft:bee_nest[honey_level=4]"), None);
        assert_eq!(vanilla_drain("minecraft:beehive[facing=north,honey_level=5]"),
            Some(("create:honey", 250, "minecraft:beehive[facing=north,honey_level=0]".to_owned(), true)));
        assert_eq!(vanilla_drain("minecraft:water_cauldron[level=2]"), None);
        for (block, fluid) in [("minecraft:water_cauldron[level=3]", "minecraft:water"),
                               ("minecraft:lava_cauldron", "minecraft:lava")] {
            assert_eq!(vanilla_drain(block), Some((fluid, BUCKET, "minecraft:cauldron".to_owned(), false)));
        }
    }

    #[test]
    fn lone_pipe_and_single_connection_open_both_ends() {
        let read = |_: IVec3| String::new();
        let s = pipe_state(&read, IVec3::ZERO, None, IVec3::X);
        assert_eq!((kinetics::prop(&s, "east"), kinetics::prop(&s, "west"), kinetics::prop(&s, "up")), (Some("rim"), Some("rim"), Some("false")));
        // У прямой трубы гладкий стык, противоположный конец открыт.
        let read = |q: IVec3| if q == IVec3::Y { format!("{PIPE}[down=true]") } else { String::new() };
        let s = pipe_state(&read, IVec3::ZERO, None, IVec3::X);
        assert_eq!((kinetics::prop(&s, "up"), kinetics::prop(&s, "down")), (Some("true"), Some("rim")));
        // Поворот к баку: ободок соединения на изгибе и фланец у бака.
        let read = |q: IVec3| match (q.x, q.y) {
            (0, 1) => format!("{PIPE}[down=true]"),
            (1, 0) => format!("{TANK}[top=true]"),
            _ => String::new(),
        };
        let s = pipe_state(&read, IVec3::ZERO, None, IVec3::X);
        assert_eq!((kinetics::prop(&s, "up"), kinetics::prop(&s, "east"), kinetics::prop(&s, "down")), (Some("detailed"), Some("drain"), Some("false")));
        assert!(pipe_open(&s, IVec3::Y) && pipe_open(&s, IVec3::X) && !pipe_open(&s, IVec3::NEG_Y));
    }

    #[test]
    fn bracketed_pipe_keeps_only_opposite_ports_and_rejects_remote_lateral_attachment(){
        let read=|p:IVec3|if p==IVec3::Y{format!("{PIPE}[up=rim,down=rim]")}
            else if p==IVec3::X{format!("{TANK}[top=true]")} else {String::new()};
        let s=pipe_state_rule(&read,IVec3::ZERO,None,IVec3::Y,|_,_|true,Some(0));
        assert_eq!(crate::pipes::straight_regular(&s),Some(0));
        assert_eq!(kinetics::prop(&s,"east"),Some("drain"));
        assert!(!pipe_open(&s,IVec3::Y));
        let s=pipe_state_rule(&read,IVec3::ZERO,None,IVec3::Y,|d,_|d!=IVec3::Y,None);
        assert_eq!(crate::pipes::straight_regular(&s),Some(0));
        assert!(!pipe_open(&s,IVec3::Y));
        assert!(crate::pipes::straight_regular("create:fluid_pipe[north=rim,east=rim]").is_none());
    }

    #[test]
    fn tank_windows_follow_create() {
        assert_eq!(tank_shape(1, 0, 0), "window");
        assert_eq!(tank_shape(2, 1, 0), "window_ne");
        assert_eq!(tank_shape(3, 1, 0), "window");
        assert_eq!(tank_shape(3, 0, 0), "plain");
        assert_eq!(tank_shape(3, 1, 1), "plain");
    }
}

#[cfg(test)]
mod material_spout_tests {
    use super::*;

    #[test]
    fn original_plain_nbt_loads_and_full_potion_patch_persists() {
        let p=Tag::compound([("custom",Tag::String("test".into()))]);
        let k=FluidKind::from_tag(material_potions::POTION.into(),Some(&p)).unwrap();
        let s=Store{fluid:Some((k,250)),..Default::default()};
        let mut nbt=Compound::new();
        save_cycle(&mut nbt,&s);
        let mut restored=Store::default();
        load_cycle(&nbt,&mut restored);
        assert_eq!(s.fluid,restored.fluid);
        nbt.remove(&"Components".into());
        nbt.insert("Fluid".into(),Tag::String("minecraft:water".into()));
        let mut legacy=Store::default();
        load_cycle(&nbt,&mut legacy);
        assert_eq!(legacy.fluid,Some((FluidKind::plain("minecraft:water"),250)));
    }

    #[test]
    fn no_drain_outside_impact_or_twice_on_same_impact() {
        let mut s = Store { fluid: Some((FluidKind::plain("minecraft:lava"), 1000)), timer: FILL_TIME, ..Default::default() };
        for tick in (6..=FILL_TIME).rev() {
            s.timer = tick;
            assert!(!spout_debit(&mut s, 500));
        }
        s.timer = 5;
        assert!(spout_debit(&mut s, 500));
        // Restored checkpoint at the exact conversion tick.
        let mut nbt = Compound::new();
        save_cycle(&mut nbt, &s);
        let mut reloaded = Store::default();
        load_cycle(&nbt, &mut reloaded);
        assert!(!spout_debit(&mut reloaded, 500));
        assert_eq!(reloaded.fluid.as_ref().map(|p| p.1), Some(500));
        // No held callback when stopped: its timer can expire without spending anything.
        reloaded.spout_served = false;
        reloaded.timer = -1;
        assert!(!spout_debit(&mut reloaded, 500));
    }
}

#[cfg(test)]
#[test]
fn aborted_transfer_restores_drain() {
    use mod_api::__private::{ModPhase, PhaseOwner};
    use mod_api::prelude::ItemsHost;
    use mod_api::{HostTransaction, Identifier, testing::FakeHost};
    mod_api::__private::part_tests::game_thread();
    let _scope = PhaseOwner::scope(ModPhase::World);
    let mut h = FakeHost::new();
    let id = Identifier::parse("create:wheat_flour").unwrap();
    h.registries.resolve_items([id.clone()]).unwrap();
    let s = mod_api::ItemStack::new(h.item_key(&id).unwrap(), 4).unwrap();
    let res = ItemResource::of(&s);
    let dim = String::from("qa:txundo");
    let pos = IVec3::new(120, 0, 40);
    let mut v = Store::default();
    v.loaded = true;
    v.item = Some(s.clone());
    stores(|m| m.insert((dim.clone(), pos), v));
    let items = DrainItems { dim, pos, side: None };
    let r: Result<(), ()> = h.transaction(|h, tx| {
        assert_eq!(items.extract(h, tx, 0, &res, 1), 1);
        Err(())
    });
    assert!(r.is_err());
    assert_eq!(items.amount(&mut h, 0), 4, "слив после отмены");
}

#[cfg(test)]
#[test]
fn spout_changes_blocks_like_create() {
    let (water, lava) = ("water", "lava");
    let pour = |s: &str, f: &str, have| spouted(s, f == water, f == lava, have);
    assert_eq!(pour("minecraft:rooted_dirt", water, 250), Some(("minecraft:mud".into(), 250)));
    assert_eq!(pour("minecraft:dirt", water, 249), None);
    assert_eq!(pour("minecraft:dirt", lava, 1000), None);
    assert_eq!(pour("minecraft:farmland[moisture=6]", water, 100), Some(("minecraft:farmland[moisture=7]".into(), 100)));
    assert_eq!(pour("minecraft:farmland[moisture=7]", water, 1000), None);
    assert_eq!(pour("minecraft:cauldron", water, 250), Some(("minecraft:water_cauldron[level=1]".into(), 250)));
    assert_eq!(pour("minecraft:water_cauldron[level=3]", water, 1000), None);
    assert_eq!(pour("minecraft:cauldron", lava, 1000), Some(("minecraft:lava_cauldron".into(), 1000)));
}
