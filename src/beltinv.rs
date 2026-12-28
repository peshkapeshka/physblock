//! Create (MIT) — BeltInventory.applyToEachWithin, TransportedItemStack (fan processing).
//! Create (MIT) — SmartObserverBlockEntity.tick.
//! Инвентарь механического ремня Create: предметы лежат «в ремне» и едут по нему.
//!
//! Поведение перенесено с исходного кода Create (github.com/Creators-of-Create/Create,
//! лицензия MIT, Copyright (c) The Create Team / The Creators of Create; текст — в
//! THIRD_PARTY_NOTICES.md):
//!  * `BeltInventory` — движение предметов, промежуток между ними, конец ремня (выброс,
//!    передача на следующий ремень, упор в блок), проверка места для вставки;
//!  * `TransportedItemStack` — предмет на ремне (позиция, боковой сдвиг, угол);
//!  * `BeltBlockEntity.tryInsertingFromSide`, `BeltBlock.entityInside` — вставка сверху и
//!    сбоку, упавшие на ремень предметы;
//!  * `BeltBlock.use` — пустой рукой забрать предметы с сегмента;
//!  * `BeltHelper.getVectorForOffset`, `getPositionForOffset`, `BeltRenderer` — положение и
//!    отрисовка предметов.
//!
//! Модели и текстуры Create не копируются.

use super::*;
use kinetics::{Belt, Part, Slope};
use mod_api::{Compound, HostTransaction, Identifier, ItemDisplayContext, ItemStack, PayloadCodec, Tag};
use std::sync::atomic::{AtomicU32, Ordering};

// ───────────────────────── геометрия цепочки ─────────────────────────

/// Цепочка ремня: первый сегмент (контроллер, `part=start`), его состояние и длина.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Chain {
    pub start: IVec3,
    pub belt: Belt,
    pub len: i32,
}

/// Наклон цепочки: +1 вверх по `facing`, −1 вниз, 0 — горизонтальная.
pub fn verticality(b: &Belt) -> i32 {
    match b.slope {
        Slope::Upward => 1,
        Slope::Downward => -1,
        _ => 0,
    }
}

/// Скорость предметов вдоль цепочки, блоков за тик (`getDirectionAwareBeltMovementSpeed`).
pub fn dir_speed(b: &Belt, speed: f32) -> f32 {
    let (axis, step) = b.facing_axis();
    let o = if axis == 0 { -step } else { step } as f32;
    speed / 480.0 * o
}

/// Куда по горизонтали едут предметы (`getMovementFacing`).
pub fn movement_facing(b: &Belt, speed: f32) -> IVec3 {
    if dir_speed(b, speed) > 0.0 { b.facing_vec() } else { -b.facing_vec() }
}

/// Точка цепочки на расстоянии `offset` от её начала (`BeltHelper.getVectorForOffset`).
pub fn vector_for_offset(c: &Chain, offset: f32) -> DVec3 {
    let vm = if offset < 0.5 { 0.0 } else { verticality(&c.belt) as f32 * (offset.min(c.len as f32 - 0.5) - 0.5) };
    c.start.as_dvec3() + 0.5 + c.belt.facing_vec().as_dvec3() * (offset as f64 - 0.5) + DVec3::new(0.0, vm as f64, 0.0)
}

/// Клетка цепочки с номером `offset` (`BeltHelper.getPositionForOffset`): за концами — по
/// горизонтали от крайнего сегмента.
pub fn position_for_offset(c: &Chain, offset: i32) -> IVec3 {
    let f = c.belt.facing_vec();
    let y = offset.clamp(0, c.len - 1) * verticality(&c.belt);
    c.start + IVec3::new(f.x * offset, y, f.z * offset)
}

/// Цепочка сегмента `seg` и его номер в ней. `belt_at` — состояние ремня в клетке.
pub fn chain_of(belt_at: &impl Fn(IVec3) -> Option<Belt>, seg: IVec3) -> Option<(Chain, i32)> {
    let mut p = seg;
    let mut b = belt_at(p)?;
    let mut idx = 0;
    while let Some(q) = b.next(p, false) {
        b = belt_at(q)?;
        p = q;
        idx += 1;
        if idx > 64 {
            return None;
        }
    }
    if b.part != Part::Start {
        return None;
    }
    let (start, sb) = (p, b);
    let mut n = 1;
    while let Some(q) = b.next(p, true) {
        b = belt_at(q)?;
        p = q;
        n += 1;
        if n > 64 {
            return None;
        }
    }
    Some((Chain { start, belt: sb, len: n }, idx))
}

// ───────────────────────── предметы и их движение ─────────────────────────

/// Предмет на ремне (`TransportedItemStack`): `pos` — расстояние от начала цепочки, `side` —
/// сдвиг поперёк ремня (по мировой оси), `at`/`from` — сегмент и сторона, откуда вставлен.
#[derive(Clone, Debug)]
pub struct Item<S> {
    pub data: S,
    pub uid: u32,
    pub pos: f32,
    pub prev: f32,
    pub side: f32,
    pub prev_side: f32,
    pub angle: i32,
    pub at: i32,
    pub from: IVec3,
    /// Держит обработка (пресс над сегментом).
    pub locked: bool,
    pub(crate) wash: crate::materials::washing::Timer,
}

/// Обработка предметов на сегментах (`BeltProcessingBehaviour`): пресс.
pub trait Processor<S> {
    /// Предмет подъехал к середине сегмента `seg`; true — задержать его там (`HOLD`).
    fn received(&mut self, _it: &Item<S>, _seg: i32) -> bool {
        false
    }
    /// Задержанный предмет на сегменте `seg`.
    fn held(&mut self, _it: &Item<S>, _seg: i32) -> Held<S> {
        Held::Pass
    }
    /// Шлюзы на ремне (`BeltFunnelInteractionHandler.checkForFunnels`): предмет едет к `next`.
    fn funnels(&mut self, _it: &mut Item<S>, _next: f32, _positive: bool) -> FunnelHit {
        FunnelHit::Pass
    }
    /// Туннели (`BeltTunnelInteractionHandler.flapTunnelsAndCheckIfStuck`): предмет едет к `next`.
    fn tunnels(&mut self, _it: &mut Item<S>, _next: f32, _positive: bool) -> FunnelHit {
        FunnelHit::Pass
    }
    /// Предмет ушёл с конца ремня (выброшен или передан дальше).
    fn ended(&mut self, _positive: bool) {}
}

/// Что шлюз на ремне сделал с предметом.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FunnelHit {
    /// Ехать дальше.
    Pass,
    /// Не двигать в этот тик (стоит у шлюза).
    Stop,
    /// Шлюз забрал весь предмет.
    Gone,
}

/// Что делать с задержанным предметом.
pub enum Held<S> {
    /// Отпустить.
    Pass,
    /// Держать дальше.
    Hold,
    /// Заменить этими предметами.
    Convert(Vec<Item<S>>),
}

/// Без обработки.
pub struct NoProc;
impl<S> Processor<S> for NoProc {}

/// Что на конце ремня (`BeltInventory.Ending`) и насколько не доезжает до края.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ending {
    Eject,
    Insert,
    Blocked,
}

impl Ending {
    fn margin(self) -> f32 {
        match self {
            Ending::Eject => 0.0,
            Ending::Insert => 0.25,
            Ending::Blocked => 0.45,
        }
    }
}

/// Промежуток между предметами.
const SPACING: f32 = 1.0;

/// Тик предметов цепочки длины `len` со скоростью `speed` вдоль неё (`BeltInventory.tick`).
/// `ending` — что на конце (спрашивается, только когда кто-то к нему подъехал), `insert` —
/// передать доехавший предмет дальше (true — забран). Ответ — выброшенные с конца.
pub fn step_items<S>(
    items: &mut Vec<Item<S>>,
    len: i32,
    speed: f32,
    mut ending: impl FnMut() -> Ending,
    mut insert: impl FnMut(&Item<S>) -> bool,
    proc: &mut dyn Processor<S>,
) -> Vec<Item<S>> {
    for it in items.iter_mut() {
        it.prev = it.pos;
        it.prev_side = it.side;
    }
    if speed == 0.0 {
        return Vec::new();
    }
    let positive = speed > 0.0;
    // Первым — тот, кто ближе всех к концу по ходу.
    items.sort_by(|a, b| if positive { b.pos.total_cmp(&a.pos) } else { a.pos.total_cmp(&b.pos) });
    let mut end: Option<Ending> = None;
    let mut front: Option<f32> = None;
    let mut out = Vec::new();
    let mut keep = Vec::with_capacity(items.len());
    let mut converted = Vec::new();
    'items: for mut it in items.drain(..) {
        let mut mv = speed;
        let mut no_movement = false;
        if let Some(f) = front {
            no_movement = (f - it.pos).abs() <= SPACING;
            mv = if positive { mv.min(f - it.pos - SPACING).max(0.0) } else { mv.max(f - it.pos + SPACING).min(0.0) };
        }
        // Обработка (`BeltInventory.handleBeltProcessingAndCheckIfRemoved`).
        if it.locked {
            let seg = (it.pos.max(0.0) as i32).min(len - 1);
            match proc.held(&it, seg) {
                Held::Hold => {
                    front = Some(it.pos);
                    keep.push(it);
                    continue;
                }
                Held::Convert(v) => {
                    if let Some(first) = v.first() {
                        front = Some(first.pos);
                    }
                    converted.extend(v);
                    continue;
                }
                Held::Pass => it.locked = false,
            }
        } else if !no_movement && (it.pos > 0.5 || positive) {
            let next = it.pos + mv;
            let mut seg = (it.pos + if positive { 0.5 } else { -0.5 }) as i32;
            while seg >= 0 && seg < len && if positive { seg as f32 + 0.5 <= next } else { seg as f32 + 0.5 >= next } {
                if proc.received(&it, seg) {
                    it.pos = seg as f32 + 0.5 + if positive { 1.0 / 512.0 } else { -1.0 / 512.0 };
                    it.locked = true;
                    front = Some(it.pos);
                    keep.push(it);
                    continue 'items;
                }
                seg += if positive { 1 } else { -1 };
            }
        }
        let mut diff = if positive { len as f32 - it.pos } else { -it.pos };
        let mut reached = None;
        if diff.abs() < mv.abs() + 1.0 {
            let e = *end.get_or_insert_with(&mut ending);
            diff += if positive { -e.margin() } else { e.margin() };
            if (positive && mv >= diff) || (!positive && mv <= diff) {
                mv = diff;
                reached = Some(e);
            }
        }
        // Шлюзы на ремне.
        let next = it.pos + mv;
        match proc.funnels(&mut it, next, positive) {
            FunnelHit::Pass => {}
            FunnelHit::Stop => {
                front = Some(it.pos);
                keep.push(it);
                continue;
            }
            FunnelHit::Gone => continue,
        }
        // `if (noMovement) continue;` — дальше туннели.
        if !no_movement {
            match proc.tunnels(&mut it, next, positive) {
                FunnelHit::Pass => {}
                FunnelHit::Stop => {
                    front = Some(it.pos);
                    keep.push(it);
                    continue;
                }
                FunnelHit::Gone => continue,
            }
        }
        it.pos += mv;
        // К середине ремня.
        let ds = target_side(it.angle) - it.side;
        let step = ds * mv.abs() * 6.0;
        it.side += if step.abs() > ds.abs() { ds } else { step };
        match reached {
            Some(Ending::Eject) => {
                proc.ended(positive);
                out.push(it);
                continue;
            }
            Some(Ending::Insert) if insert(&it) => {
                proc.ended(positive);
                continue;
            }
            _ => {}
        }
        front = Some(it.pos);
        keep.push(it);
    }
    keep.extend(converted);
    *items = keep;
    out
}

/// Есть ли место на сегменте `segment` для предмета, пришедшего со стороны `side` (вверх —
/// упал сверху; иначе — куда он ехал) (`BeltInventory.canInsertAtFromSide`).
pub fn can_insert<S>(items: &[Item<S>], segment: i32, side: IVec3, b: &Belt, speed: f32) -> bool {
    let mf = movement_facing(b, speed);
    if mf == -side {
        return false;
    }
    let positive = dir_speed(b, speed) > 0.0;
    let mut seg_pos = segment as f32;
    if mf != side {
        seg_pos += 0.5;
    } else if !positive {
        seg_pos += 1.0;
    }
    !items.iter().any(|s| s.at == segment && s.from == side && if positive { s.pos <= seg_pos + 1.0 } else { s.pos >= seg_pos - 1.0 })
}

static NEXT_UID: AtomicU32 = AtomicU32::new(1);

pub fn new_uid() -> u32 {
    NEXT_UID.fetch_add(1, Ordering::Relaxed)
}

fn random_angle() -> i32 {
    (new_uid().wrapping_mul(2_654_435_761) >> 8) as i32 % 360
}

/// Новый предмет на сегменте `segment` со стороны `side` (`tryInsertingFromSide`).
pub fn inserted<S>(data: S, segment: i32, side: IVec3, b: &Belt, speed: f32) -> Item<S> {
    let ds = dir_speed(b, speed);
    let sign = if ds > 0.0 { 1.0 } else if ds < 0.0 { -1.0 } else { 0.0 };
    let mut pos = segment as f32 + 0.5 - sign / 16.0;
    let mut side_off = 0.0;
    if side.y == 0 {
        if movement_facing(b, speed) != side {
            // Сбоку: с края ремня, откуда предмет въехал.
            let k = if b.facing_axis().0 == 0 { 2 } else { 0 };
            side_off = -(side[k] as f32) * 0.675;
        } else {
            pos = if ds > 0.0 { segment as f32 } else { segment as f32 + 1.0 };
        }
    }
    Item { data, uid: new_uid(), pos, prev: pos, side: side_off, prev_side: side_off, angle: random_angle(), at: segment, from: side, locked: false, wash: Default::default() }
}

/// Что на конце цепочки по ходу (`BeltInventory.resolveEnding`): ремень — передать, твёрдая
/// сторона блока — упор, иначе — выброс.
pub fn resolve_ending(c: &Chain, speed: f32, belt_at: &impl Fn(IVec3) -> Option<Belt>, solid: &impl Fn(IVec3, IVec3) -> bool) -> Ending {
    let positive = dir_speed(&c.belt, speed) > 0.0;
    let next = position_for_offset(c, if positive { c.len } else { -1 });
    if belt_at(next).is_some_and(|b| b.can_transport()) {
        return Ending::Insert;
    }
    if solid(next, -movement_facing(&c.belt, speed)) {
        return Ending::Blocked;
    }
    Ending::Eject
}

/// Закрывают ли коробки клетки (относительно её угла) всю её грань в сторону `face`.
pub fn face_solid(boxes: &[[f64; 6]], face: IVec3) -> bool {
    let (k, sign) = kinetics::axis_sign(face);
    let others: Vec<usize> = (0..3).filter(|&i| i != k).collect();
    [(0.02, 0.02), (0.02, 0.98), (0.98, 0.02), (0.98, 0.98), (0.5, 0.5)].iter().all(|&(u, v)| {
        boxes.iter().any(|b| {
            let touches = if sign > 0 { b[k + 3] >= 1.0 - 1e-6 } else { b[k] <= 1e-6 };
            touches && b[others[0]] <= u && b[others[0] + 3] >= u && b[others[1]] <= v && b[others[1] + 3] >= v
        })
    })
}

// ───────────────────────── сервер ─────────────────────────

#[derive(Default)]
struct Inv {
    items: Vec<Item<ItemStack>>,
    chain: Option<Chain>,
    /// Записать в данные блока контроллера.
    save: bool,
}

#[derive(Default)]
struct Server {
    dims: HashMap<String, HashMap<IVec3, Inv>>,
    /// Контроллеры, чьи сохранённые предметы уже прочитаны.
    loaded: HashSet<(String, IVec3)>,
    dirty: HashSet<String>,
    /// Слот-выход сегмента (измерение, клетка) держит одну штуку предмета `uid` ремня с
    /// контроллером `start`: (start, uid). Штука при этом всё ещё числится в стопке.
    reserved: HashMap<(String, IVec3), (IVec3, u32)>,
}

static SERVER: Mutex<Option<Server>> = Mutex::new(None);

fn with_server<R>(f: impl FnOnce(&mut Server) -> R) -> R {
    let mut g = SERVER.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Server::default))
}

pub(crate) fn clear_server() {
    *SERVER.lock().unwrap_or_else(|e| e.into_inner()) = None;
    crate::materials::washing::clear();
}

const NBT_KEY: &str = "PbBeltItems";

fn read_nbt(host: &dyn Host, nbt: &Compound) -> Vec<Item<ItemStack>> {
    let Some((_, Tag::List(list))) = nbt.iter().find(|(k, _)| k.to_string_lossy() == NBT_KEY) else { return Vec::new() };
    let f = |t: &Tag, k: &str| match t.get(k) {
        Some(Tag::Float(b)) => f32::from_bits(*b),
        _ => 0.0,
    };
    let i = |t: &Tag, k: &str| match t.get(k) {
        Some(Tag::Int(v)) => *v,
        _ => 0,
    };
    list.iter()
        .filter_map(|t| {
            let Some(Tag::Compound(c)) = t.get("Item") else { return None };
            let stack = ItemStack::from_nbt(host, c)?;
            let from = match t.get("From") {
                Some(Tag::IntArray(v)) if v.len() == 3 => IVec3::new(v[0], v[1], v[2]),
                _ => IVec3::Y,
            };
            let pos = f(t, "Pos");
            let side = f(t, "Side");
            let wash = crate::materials::washing::Timer::load(t.get("Wash"), host, &stack);
            Some(Item { wash, data: stack, uid: new_uid(), pos, prev: pos, side, prev_side: side, angle: i(t, "Angle"), at: i(t, "At"), from, locked: matches!(t.get("Locked"), Some(Tag::Byte(1))) })
        })
        .collect()
}

fn write_nbt(host: &dyn Host, nbt: &mut Compound, items: &[Item<ItemStack>]) {
    let list: Vec<Tag> = items
        .iter()
        .filter_map(|it| {
            let s = it.data.to_nbt(host)?;
            let mut fields = vec![
                ("Item", Tag::Compound(s)),
                ("Pos", Tag::Float(it.pos.to_bits())),
                ("Side", Tag::Float(it.side.to_bits())),
                ("Angle", Tag::Int(it.angle)),
                ("At", Tag::Int(it.at)),
                ("From", Tag::IntArray(vec![it.from.x, it.from.y, it.from.z])),
            ];
            if it.locked { fields.push(("Locked", Tag::Byte(1))); }
            if let Some(wash) = it.wash.save(host) { fields.push(("Wash", wash)); }
            Some(Tag::compound(fields))
        })
        .collect();
    nbt.insert(NBT_KEY.into(), Tag::List(list));
}

/// Тик блока-контроллера ремня: при первом тике читает сохранённые предметы, при изменениях
/// записывает их. true — данные блока поменялись.
pub(crate) fn be_tick(host: &dyn Host, dim: &str, pos: IVec3, nbt: &mut Compound) -> bool {
    with_server(|s| {
        let key = (dim.to_owned(), pos);
        if !s.loaded.contains(&key) {
            s.loaded.insert(key);
            let items = read_nbt(host, nbt);
            if !items.is_empty() {
                let inv = s.dims.entry(dim.to_owned()).or_default().entry(pos).or_default();
                inv.items.extend(items);
                s.dirty.insert(dim.to_owned());
            }
        }
        let Some(inv) = s.dims.get_mut(dim).and_then(|m| m.get_mut(&pos)) else { return false };
        if !inv.save {
            return false;
        }
        inv.save = false;
        write_nbt(host, nbt, &inv.items);
        true
    })
}

fn is_depot(host: &dyn Host, level: LevelRef, p: IVec3) -> bool {
    level.block_state(host, p.to_array()).and_then(|b| host.block_state_string(b)).is_some_and(|s| kinetics::block_of(&s) == crate::logistics::DEPOT)
}

fn is_drain(host: &dyn Host, level: LevelRef, p: IVec3) -> bool {
    level.block_state(host, p.to_array()).and_then(|b| host.block_state_string(b)).is_some_and(|s| kinetics::block_of(&s) == crate::fluids::DRAIN)
}

pub(crate) fn server_belt(host: &dyn ServerHost, level: LevelRef, p: IVec3) -> Option<Belt> {
    let s = level.block_state(host, p.to_array())?;
    kinetics::parse_belt(&host.block_state_string(s)?)
}

/// Положить предмет `data` на ремень в клетке `seg` со стороны `side`, если есть место.
pub(crate) fn try_insert(host: &dyn ServerHost, dim: &str, level: LevelRef, speeds: &HashMap<IVec3, f64>, seg: IVec3, side: IVec3, data: &ItemStack, not: IVec3) -> bool {
    let Some((chain, idx)) = chain_of(&|p| server_belt(host, level, p), seg) else { return false };
    if chain.start == not || !chain.belt.can_transport() {
        return false;
    }
    let speed = speeds.get(&chain.start).copied().unwrap_or(0.0) as f32;
    with_server(|s| {
        let inv = s.dims.entry(dim.to_owned()).or_default().entry(chain.start).or_default();
        if !can_insert(&inv.items, idx, side, &chain.belt, speed) {
            return false;
        }
        let mut it = inserted(data.clone(), idx, side, &chain.belt, speed);
        it.angle = angle_for(host, data);
        if side.y != 0 {
            it.side = target_side(it.angle);
            it.prev_side = it.side;
        }
        inv.items.push(it);
        inv.chain = Some(chain);
        inv.save = true;
        s.dirty.insert(dim.to_owned());
        true
    })
}

/// Куда едут предметы ремня в клетке `seg` (`BeltBlockEntity.getMovementFacing`), сервер.
pub(crate) fn movement_at(host: &dyn ServerHost, dim: &str, level: LevelRef, seg: IVec3) -> Option<IVec3> {
    let (chain, _) = chain_of(&|p| server_belt(host, level, p), seg)?;
    Some(movement_facing(&chain.belt, mech::speed_at(dim, chain.start) as f32))
}

/// Ремень ли в `p` (сервер).
pub(crate) fn is_belt_at(host: &dyn ServerHost, level: LevelRef, p: IVec3) -> bool {
    server_belt(host, level, p).is_some()
}

/// Машина отдаёт предмет на ремень в `seg`, двигаясь в сторону `side`
/// (`DirectBeltInputBehaviour.handleInsertion` ремня): true — взял.
pub(crate) fn offer(host: &dyn ServerHost, dim: &str, level: LevelRef, seg: IVec3, side: IVec3, data: &ItemStack) -> bool {
    let Some((chain, _)) = chain_of(&|p| server_belt(host, level, p), seg) else { return false };
    let speeds = HashMap::from([(chain.start, mech::speed_at(dim, chain.start))]);
    try_insert(host, dim, level, &speeds, seg, side, data, IVec3::MAX)
}

/// Есть ли место для `data` на ремне в `seg` со стороны `side` (`DirectBeltInputBehaviour`:
/// `canInsertFromSide` и `isOccupied`).
pub(crate) fn can_offer(host: &dyn ServerHost, dim: &str, level: LevelRef, seg: IVec3, side: IVec3, _data: &ItemStack) -> bool {
    let Some((chain, idx)) = chain_of(&|p| server_belt(host, level, p), seg) else { return false };
    if !chain.belt.can_transport() {
        return false;
    }
    let speed = mech::speed_at(dim, chain.start) as f32;
    with_server(|s| s.dims.get(dim).and_then(|m| m.get(&chain.start)).is_none_or(|inv| can_insert(&inv.items, idx, side, &chain.belt, speed)))
}

/// Тик инвентарей ремней измерения: рассыпать предметы сломанных ремней, везти предметы,
/// принять упавшие на ремни, разослать клиентам.
pub(crate) fn server_tick(
    host: &mut dyn ServerHost,
    dim: &str,
    level: LevelRef,
    nodes: &HashMap<IVec3, kinetics::Node>,
    speeds: &HashMap<IVec3, f64>,
    tick: u64,
) {
    // Слоты сегментов: что забрала воронка — списать, остальное вернуть на ремень.
    release_reserved(host, dim, level);
    // Сломанные ремни: предметы выпадают там, где лежали (`ejectAll`).
    let keys: Vec<IVec3> = with_server(|s| s.dims.get(dim).map(|m| m.keys().copied().collect()).unwrap_or_default());
    for k in &keys {
        let Some(state) = level.block_state(&*host, k.to_array()) else { continue };
        let ok = host.block_state_string(state).and_then(|s| kinetics::parse_belt(&s)).is_some_and(|b| b.part == Part::Start);
        if ok {
            continue;
        }
        let Some(inv) = with_server(|s| {
            s.loaded.remove(&(dim.to_owned(), *k));
            s.dirty.insert(dim.to_owned());
            s.dims.get_mut(dim)?.remove(k)
        }) else {
            continue;
        };
        for it in inv.items {
            let at = inv.chain.map_or(k.as_dvec3() + 0.5, |c| vector_for_offset(&c, it.pos));
            let _ = level.spawn_item(host, at.x, at.y, at.z, it.data, 10);
        }
    }

    // Слоты-входы: положенное воронкой уходит на ремень, если на сегменте есть место
    // (`ItemHandlerBeltSegment.insertItem`).
    for (p, n) in nodes {
        let kinetics::Kind::Belt(b) = n.kind else { continue };
        if !b.can_transport() {
            continue;
        }
        let Some(be) = host.block_entity(level, p.to_array()) else { continue };
        let Some(stack) = be.item_slot(&*host, SLOT_IN).ok().flatten() else { continue };
        if try_insert(&*host, dim, level, speeds, *p, IVec3::Y, &stack, IVec3::new(i32::MIN, 0, 0)) {
            let _ = host.transaction(|h, tx| be.set_item_slot(h, tx, SLOT_IN, None).map_err(|_| ()));
        }
    }

    // Движение.
    let mut ejected: Vec<(DVec3, DVec3, ItemStack)> = Vec::new();
    for k in keys {
        if !nodes.contains_key(&k) {
            continue;
        }
        let h: &dyn ServerHost = &*host;
        let Some((chain, _)) = chain_of(&|p| server_belt(h, level, p), k) else { continue };
        let Some(mut items) = with_server(|s| {
            let inv = s.dims.get_mut(dim)?.get_mut(&k)?;
            inv.chain = Some(chain);
            if tick % 20 == 0 && !inv.items.is_empty() {
                inv.save = true;
            }
            Some(std::mem::take(&mut inv.items))
        }) else {
            continue;
        };
        // Timers advance even on stopped belts. Hoppers have already committed
        // the previous tick's reserved outputs, so inputs cannot be washed twice.
        let mut washed = false;
        if !items.is_empty() {
            let mut converted = Vec::with_capacity(items.len());
            for mut it in items.drain(..) {
                let idx = it.pos.floor() as i32;
                let mut result = None;
                for seg in (idx - 1).max(0)..=(idx + 1).min(chain.len - 1) {
                    if (it.pos - (seg as f32 + 0.5)).abs() >= 0.51 { continue }
                    result = it.wash.process(h, dim, position_for_offset(&chain, seg), &it.data);
                    if result.is_some() { break }
                }
                match result {
                    None => converted.push(it),
                    Some((stacks, fan)) => {
                        washed = true;
                        crate::mech::fan_processed(h, level, fan);
                        for data in stacks {
                            let mut new = it.clone();
                            new.angle = angle_for(&*h, &data);
                            new.data = data;
                            new.uid = new_uid();
                            new.locked = false;
                            new.wash = Default::default();
                            converted.push(new);
                        }
                    }
                }
            }
            items = converted;
        }
        let speed = speeds.get(&k).copied().unwrap_or(0.0) as f32;
        let ds = dir_speed(&chain.belt, speed);
        let mf = movement_facing(&chain.belt, speed);
        // Шлюзы над ремнём: сколько примут их хранилища — заранее (нужен изменяемый мир).
        let mut funnels = crate::transport::belt_funnels(host, level, &chain, mf, &items);
        let mut tunnels = crate::tunnel::belt_tunnels(host, dim, level, &chain, mf, &items);
        let h: &dyn ServerHost = &*host;
        let before = items.len();
        let snap_before = {
            let mut x: Vec<_> = items.iter().map(|i| (i.uid, i.locked, i.data.count(), i.data.item())).collect();
            x.sort_by_key(|e| e.0);
            x
        };
        let mut moved_on = false;
        // Жёлоб на конце (`DirectBeltInputBehaviour`): сам предмет отдаётся после шага.
        let ahead = position_for_offset(&chain, if ds > 0.0 { chain.len } else { -1 });
        let chute = crate::transport::is_chute_block(kinetics::block_of(&crate::transport::state_at(h, level, ahead)));
        let chute_open = chute && crate::chute::direct(h, level, ahead);
        let mut chuted: Option<ItemStack> = None;
        let out = step_items(
            &mut items,
            chain.len,
            ds,
            || {
                if chute {
                    return if chute_open { Ending::Insert } else { Ending::Blocked };
                }
                // Депо на конце принимает предметы (`DirectBeltInputBehaviour`).
                let next = position_for_offset(&chain, if ds > 0.0 { chain.len } else { -1 });
                if is_depot(h, level, next) {
                    return if crate::logistics::depot_free(dim, next) { Ending::Insert } else { Ending::Blocked };
                }
                // Слив — тоже (`ItemDrainBlockEntity`: `DirectBeltInputBehaviour`).
                if is_drain(h, level, next) {
                    return if crate::fluids::drain_free(dim, next) { Ending::Insert } else { Ending::Blocked };
                }
                resolve_ending(&chain, speed, &|p| server_belt(h, level, p), &|p, face| {
                    mech::cell_boxes(h, level, p).is_some_and(|b| face_solid(&b, face))
                })
            },
            |it| {
                let next = position_for_offset(&chain, if ds > 0.0 { chain.len } else { -1 });
                if chute {
                    let ok = chuted.is_none() && crate::chute::accepts_item(h, level, next, &it.data);
                    if ok {
                        chuted = Some(it.data.clone());
                        moved_on = true;
                    }
                    return ok;
                }
                if is_depot(h, level, next) {
                    let last = position_for_offset(&chain, if ds > 0.0 { chain.len - 1 } else { 0 });
                    let ok = crate::logistics::give(dim, next, it.data.clone(), next - last);
                    moved_on |= ok;
                    return ok;
                }
                if is_drain(h, level, next) {
                    let last = position_for_offset(&chain, if ds > 0.0 { chain.len - 1 } else { 0 });
                    let ok = crate::fluids::drain_insert(h, dim, next, it.data.clone(), next - last).is_none();
                    moved_on |= ok;
                    return ok;
                }
                let ok = try_insert(h, dim, level, speeds, next, mf, &it.data, k);
                moved_on |= ok;
                ok
            },
            &mut WithFunnels { press: machines::BeltPress { host: h, level, dim, chain, speeds, positive: ds > 0.0 }, funnels: &mut funnels, tunnels: &mut tunnels, host: h },
        );
        let snap = |v: &Vec<Item<ItemStack>>| {
            let mut x: Vec<_> = v.iter().map(|i| (i.uid, i.locked, i.data.count(), i.data.item())).collect();
            x.sort_by_key(|e| e.0);
            x
        };
        let changed_lock = snap(&items) != snap_before;
        let changed = washed || moved_on || !out.is_empty() || items.len() != before || changed_lock;
        for it in out {
            // `BeltInventory.eject`.
            let at = vector_for_offset(&chain, it.pos);
            let sp = (speed.abs() / 480.0).max(1.0 / 8.0) as f64;
            let motion = mf.as_dvec3() * sp + DVec3::new(0.0, 1.0 / 8.0, 0.0);
            let at = at + motion.normalize() * 0.001 + DVec3::new(0.0, 6.0 / 16.0, 0.0);
            ejected.push((at, motion, it.data));
        }
        with_server(|s| {
            let inv = s.dims.entry(dim.to_owned()).or_default().entry(k).or_default();
            // Пока ехали, на этот ремень могли что-то положить.
            items.append(&mut inv.items);
            inv.items = items;
            if changed {
                inv.save = true;
                s.dirty.insert(dim.to_owned());
            }
        });
        funnels.finish(host, dim, level, &chain);
        tunnels.finish(host, level);
        if let Some(stack) = chuted
            && let Some(rest) = crate::transport::insert_at(host, level, ahead, crate::transport::dir_of(-mf), stack)
        {
            let at = ahead.as_dvec3() + DVec3::new(0.5, 1.0, 0.5);
            ejected.push((at, DVec3::ZERO, rest));
        }
    }
    for (at, motion, stack) in ejected {
        let _ = level.spawn_item_with_motion(host, at.x, at.y, at.z, stack, motion.to_array(), 10);
    }

    // Упавшие на ремень предметы (`BeltBlock.entityInside`).
    let mut crowd = crate::plotent::Crowd::default();
    for (p, n) in nodes {
        let kinetics::Kind::Belt(b) = n.kind else { continue };
        if !b.can_transport() {
            continue;
        }
        let lo = p.as_dvec3();
        let grid = crate::plotent::Grid::at(&*host, level, *p);
        for ent in crowd.entities(&grid, &*host, level, lo, lo + DVec3::new(1.0, 1.25, 1.0)) {
            if host.item_entity(ent).is_none() && !crate::pkgentity::is_package(&*host, ent) {
                continue;
            }
            let (Some(pos), Some(v)) = (grid.position(&*host, ent), grid.velocity(&*host, ent)) else { continue };
            if v.y > 0.0 {
                continue;
            }
            let cell = pos.floor().as_ivec3();
            if cell != *p && cell - IVec3::Y != *p {
                continue;
            }
            let Some(stack) = crate::pkgentity::landed(host, ent, grid.world(lo + DVec3::new(0.5, 13.0 / 16.0, 0.5))) else { continue };
            if try_insert(&*host, dim, level, speeds, *p, IVec3::Y, &stack, IVec3::new(i32::MIN, 0, 0)) {
                let _ = ent.discard(host);
            }
        }
    }

    // Слоты-выходы: над воронкой одна штука предмета сегмента ждёт в слоте
    // (`ItemHandlerBeltSegment.extractItem`).
    reserve(host, dim, level, nodes);

    // Клиентам: при изменениях и раз в секунду.
    let dirty = with_server(|s| s.dirty.remove(dim));
    if !dirty && tick % 20 != 0 {
        return;
    }
    let msg = with_server(|s| BeltMsg {
        dim: dim.to_owned(),
        belts: s
            .dims
            .get(dim)
            .map(|m| {
                m.iter()
                    .filter(|(_, inv)| !inv.items.is_empty())
                    .map(|(p, inv)| NetBelt {
                        x: p.x,
                        y: p.y,
                        z: p.z,
                        items: inv
                            .items
                            .iter()
                            .map(|it| NetItem {
                                id: it.data.item().id(&*host),
                                count: it.data.count() as i32,
                                uid: it.uid as i32,
                                pos: it.pos,
                                side: it.side,
                                angle: it.angle,
                                locked: it.locked,
                            })
                            .collect(),
                    })
                    .collect()
            })
            .unwrap_or_default(),
    });
    if msg.belts.is_empty() && !dirty {
        return;
    }
    if let Some(tok) = TO_CLIENT.get() {
        for p in level_players(&*host, level) {
            let _ = tok.send(host, p, &msg);
        }
    }
}

/// Обработка на ремне и шлюзы над ним (сервер).
struct WithFunnels<'a, 'b> {
    press: machines::BeltPress<'a>,
    funnels: &'b mut crate::transport::BeltFunnels,
    tunnels: &'b mut crate::tunnel::BeltTunnels,
    host: &'a dyn ServerHost,
}

impl Processor<ItemStack> for WithFunnels<'_, '_> {
    fn received(&mut self, it: &Item<ItemStack>, seg: i32) -> bool {
        self.press.received(it, seg)
    }
    fn held(&mut self, it: &Item<ItemStack>, seg: i32) -> Held<ItemStack> {
        self.press.held(it, seg)
    }
    fn funnels(&mut self, it: &mut Item<ItemStack>, next: f32, positive: bool) -> FunnelHit {
        self.funnels.check(self.host, it, next, positive)
    }
    fn tunnels(&mut self, it: &mut Item<ItemStack>, next: f32, positive: bool) -> FunnelHit {
        let p = &self.press;
        let belt_in = |seg: IVec3, side: IVec3, st: &ItemStack| try_insert(p.host, p.dim, p.level, p.speeds, seg, side, st, IVec3::MAX);
        self.tunnels.check(self.host, p.level, it, next, positive, &belt_in)
    }
    fn ended(&mut self, positive: bool) {
        self.tunnels.ended(positive);
    }
}

/// Предметы сегмента `seg` не дальше `r` от его центра (`handleCenteredProcessingOnAllItems`).
pub(crate) fn centered_within(host: &dyn ServerHost, dim: &str, level: LevelRef, seg: IVec3, r: f32) -> Vec<ItemStack> {
    let Some((chain, idx)) = chain_of(&|p| server_belt(host, level, p), seg) else { return Vec::new() };
    with_server(|s| s.dims.get(dim).and_then(|m| m.get(&chain.start)).into_iter()
        .flat_map(|inv| inv.items.iter()).filter(|it| (it.pos - idx as f32 - 0.5).abs() <= r)
        .map(|it| it.data.clone()).collect())
}

pub(crate) fn centered(host: &dyn ServerHost, dim: &str, level: LevelRef, seg: IVec3) -> Vec<ItemStack> {
    let Some((chain, idx)) = chain_of(&|p| server_belt(host, level, p), seg) else { return Vec::new() };
    with_server(|s| s.dims.get(dim).and_then(|m| m.get(&chain.start)).into_iter()
        .flat_map(|inv| inv.items.iter()).filter(|it| (it.pos - idx as f32 - 0.5).abs() < 0.45)
        .map(|it| it.data.clone()).collect())
}

/// Забрать пустой рукой предметы с сегмента `seg` (`BeltBlock.use`: в пределах 0.55 от его
/// середины).
pub(crate) fn take_at(host: &mut dyn ServerHost, dim: &str, level: LevelRef, seg: IVec3) -> Vec<ItemStack> {
    release_reserved(host, dim, level);
    let host: &dyn ServerHost = &*host;
    let Some((chain, idx)) = chain_of(&|p| server_belt(host, level, p), seg) else { return Vec::new() };
    with_server(|s| {
        let Some(inv) = s.dims.get_mut(dim).and_then(|m| m.get_mut(&chain.start)) else { return Vec::new() };
        let mid = idx as f32 + 0.5;
        let (took, keep): (Vec<_>, Vec<_>) = std::mem::take(&mut inv.items).into_iter().partition(|it| (it.pos - mid).abs() < 0.55);
        inv.items = keep;
        if !took.is_empty() {
            inv.save = true;
            s.dirty.insert(dim.to_owned());
        }
        took.into_iter().map(|it| it.data).collect()
    })
}

/// Забрать с ремня первый подходящий предмет ближе `r` от середины сегмента `seg`
/// (`TransportedItemStackHandlerBehaviour.handleCenteredProcessingOnAllItems`).
pub(crate) fn take_centered(host: &mut dyn ServerHost, dim: &str, level: LevelRef, seg: IVec3, r: f32, test: &dyn Fn(&dyn ServerHost, &ItemStack) -> bool) -> Option<ItemStack> {
    if !centered_within(&*host, dim, level, seg, r).iter().any(|s| test(&*host, s)) {
        return None;
    }
    release_reserved(host, dim, level);
    let host: &dyn ServerHost = &*host;
    let (chain, idx) = chain_of(&|p| server_belt(host, level, p), seg)?;
    let mid = idx as f32 + 0.5;
    let near: Vec<(u32, ItemStack)> = with_server(|s| {
        let inv = s.dims.get(dim)?.get(&chain.start)?;
        Some(inv.items.iter().filter(|it| (it.pos - mid).abs() < r).map(|it| (it.uid, it.data.clone())).collect())
    })?;
    let uid = near.into_iter().find(|(_, st)| test(host, st))?.0;
    with_server(|s| {
        let inv = s.dims.get_mut(dim)?.get_mut(&chain.start)?;
        let i = inv.items.iter().position(|it| it.uid == uid)?;
        inv.save = true;
        let it = inv.items.remove(i);
        s.dirty.insert(dim.to_owned());
        Some(it.data)
    })
}

// ───────────────────────── слоты для воронок ─────────────────────────

/// Слот, куда воронки кладут (вход), и слот, откуда забирают (выход).
pub const SLOT_IN: u32 = 0;
pub const SLOT_OUT: u32 = 1;

/// Контейнер сегмента ремня: вход и выход, с любой стороны.
pub fn container() -> mod_api::ModContainer {
    mod_api::ModContainer {
        slots: 2,
        faces: std::array::from_fn(|_| vec![SLOT_IN as usize, SLOT_OUT as usize]),
        inputs: vec![SLOT_IN as usize],
        outputs: vec![SLOT_OUT as usize],
        menu: None,
    }
}

/// Держит ли слот-выход сегмента штуку с ремня (иначе то, что в нём, — устаревшее).
pub(crate) fn is_reserved(dim: &str, pos: IVec3) -> bool {
    with_server(|s| s.reserved.contains_key(&(dim.to_owned(), pos)))
}

/// Снять все штуки со слотов-выходов измерения: пустой слот — воронка (или поломка блока)
/// её забрала, и стопка на ремне уменьшается; иначе штука просто возвращается.
fn release_reserved(host: &mut dyn ServerHost, dim: &str, level: LevelRef) {
    let list: Vec<(IVec3, IVec3, u32)> = with_server(|s| {
        let keys: Vec<(String, IVec3)> = s.reserved.keys().filter(|k| k.0 == dim).cloned().collect();
        keys.into_iter().filter_map(|k| s.reserved.remove(&k).map(|(start, uid)| (k.1, start, uid))).collect()
    });
    for (p, start, uid) in list {
        let be = host.block_entity(level, p.to_array());
        let held = be.and_then(|be| be.item_slot(&*host, SLOT_OUT).ok().flatten());
        match (be, held) {
            (Some(be), Some(_)) => {
                let _ = host.transaction(|h, tx| be.set_item_slot(h, tx, SLOT_OUT, None).map_err(|_| ()));
            }
            _ => with_server(|s| {
                let Some(inv) = s.dims.get_mut(dim).and_then(|m| m.get_mut(&start)) else { return };
                let Some(i) = inv.items.iter().position(|it| it.uid == uid) else { return };
                let n = inv.items[i].data.count();
                if n <= 1 {
                    inv.items.remove(i);
                } else {
                    let _ = inv.items[i].data.set_count(n - 1);
                }
                inv.save = true;
                s.dirty.insert(dim.to_owned());
            }),
        }
    }
}

/// Над воронкой положить в слот-выход сегмента одну штуку предмета, что на нём лежит.
fn reserve(host: &mut dyn ServerHost, dim: &str, level: LevelRef, nodes: &HashMap<IVec3, kinetics::Node>) {
    for (p, n) in nodes {
        let kinetics::Kind::Belt(b) = n.kind else { continue };
        if !b.can_transport() {
            continue;
        }
        let below = level.block_state(&*host, (*p - IVec3::Y).to_array()).and_then(|s| host.block_state_string(s)).unwrap_or_default();
        if !below.starts_with("minecraft:hopper") {
            continue;
        }
        let h: &dyn ServerHost = &*host;
        let Some((chain, idx)) = chain_of(&|q| server_belt(h, level, q), *p) else { continue };
        let found = with_server(|s| {
            let inv = s.dims.get(dim)?.get(&chain.start)?;
            let it = inv.items.iter().find(|it| it.pos.floor() as i32 == idx)?;
            let mut one = it.data.clone();
            one.set_count(1).ok()?;
            Some((it.uid, one))
        });
        let Some((uid, one)) = found else { continue };
        let Some(be) = host.block_entity(level, p.to_array()) else { continue };
        if be.item_slot(&*host, SLOT_OUT).ok().flatten().is_some() {
            continue;
        }
        let ok = host.transaction(|h, tx| be.set_item_slot(h, tx, SLOT_OUT, Some(one)).map_err(|_| ())).unwrap_or(false);
        if ok {
            with_server(|s| s.reserved.insert((dim.to_owned(), *p), (chain.start, uid)));
        }
    }
}

// ───────────────────────── сеть ─────────────────────────

#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct NetItem {
    pub id: String,
    pub count: i32,
    pub uid: i32,
    pub pos: f32,
    pub side: f32,
    pub angle: i32,
    pub locked: bool,
}

#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct NetBelt {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub items: Vec<NetItem>,
}

/// Предметы на ремнях измерения (сервер → клиент).
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct BeltMsg {
    pub dim: String,
    pub belts: Vec<NetBelt>,
}

pub(crate) static TO_CLIENT: OnceLock<ToClient<BeltMsg>> = OnceLock::new();

// ───────────────────────── клиент ─────────────────────────

#[derive(Clone, Debug)]
pub struct CItem {
    id: String,
    count: u32,
    stack: Option<ItemStack>,
    block: bool,
}

#[derive(Default)]
struct CBelt {
    items: Vec<Item<CItem>>,
    chain: Option<Chain>,
}

#[derive(Default)]
struct Client {
    dim: String,
    belts: HashMap<IVec3, CBelt>,
    /// Сегмент → (контроллер, номер).
    segs: HashMap<IVec3, (IVec3, i32)>,
}

static CLIENT: Mutex<Option<Client>> = Mutex::new(None);

fn with_client<R>(f: impl FnOnce(&mut Client) -> R) -> R {
    let mut g = CLIENT.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Client::default))
}

pub fn client_clear() {
    *CLIENT.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// Снимок с сервера. Предметы, что клиент уже везёт почти там же, не дёргаются.
pub fn on_msg(msg: BeltMsg) {
    with_client(|c| {
        if c.dim != msg.dim {
            c.belts.clear();
            c.segs.clear();
            c.dim = msg.dim.clone();
        }
        let mut next: HashMap<IVec3, CBelt> = HashMap::new();
        for nb in msg.belts {
            let p = IVec3::new(nb.x, nb.y, nb.z);
            let old = c.belts.remove(&p).unwrap_or_default();
            let items = nb
                .items
                .into_iter()
                .map(|ni| {
                    let uid = ni.uid as u32;
                    let prev = old.items.iter().find(|o| o.uid == uid && o.data.id == ni.id && o.data.count == ni.count as u32);
                    match prev {
                        Some(o) if (o.pos - ni.pos).abs() < 0.35 && !ni.locked && !o.locked => o.clone(),
                        _ => Item {
                            data: CItem { id: ni.id, count: ni.count.max(1) as u32, stack: None, block: false },
                            uid,
                            pos: ni.pos,
                            prev: prev.map_or(ni.pos, |o| o.pos),
                            side: ni.side,
                            prev_side: prev.map_or(ni.side, |o| o.side),
                            angle: ni.angle,
                            at: 0,
                            from: IVec3::Y,
                            locked: ni.locked,
                            wash: Default::default(),
                        },
                    }
                })
                .collect();
            next.insert(p, CBelt { items, chain: old.chain });
        }
        c.belts = next;
    })
}

/// Тик клиента: предметы едут так же, как на сервере, до следующего снимка.
pub(crate) fn client_tick(host: &dyn ClientHost) {
    let Some(player) = host.local_player() else { return };
    let Some(level) = player.entity().level(host) else { return };
    let belt_at = |p: IVec3| level.block_state(host, p.to_array()).and_then(|b| host.block_state_string(b)).and_then(|s| kinetics::parse_belt(&s));
    with_client(|c| {
        c.segs.clear();
        for (start, cb) in c.belts.iter_mut() {
            let Some((chain, 0)) = chain_of(&belt_at, *start) else { continue };
            cb.chain = Some(chain);
            for i in 0..chain.len {
                // Сегменты по цепочке (у наклонных — со сдвигом по высоте).
                let p = chain.start + chain.belt.step(true) * i;
                c.segs.insert(p, (*start, i));
            }
            for it in cb.items.iter_mut() {
                if it.data.stack.is_none() {
                    if let Some(key) = Identifier::parse(&it.data.id).ok().and_then(|id| host.item_key(&id)) {
                        it.data.stack = ItemStack::new(key, it.data.count);
                        it.data.block = item_is_3d(host, &it.data.id, key);
                    }
                }
            }
            let speed = kinetics::world_speed(*start);
            let ds = dir_speed(&chain.belt, speed);
            step_items(
                &mut cb.items,
                chain.len,
                ds,
                || {
                    let next = position_for_offset(&chain, if ds > 0.0 { chain.len } else { -1 });
                    if is_depot(host, level, next) {
                        return Ending::Insert;
                    }
                    resolve_ending(&chain, speed, &belt_at, &|p, face| {
                        mech::cell_boxes(host, level, p).is_some_and(|b| face_solid(&b, face))
                    })
                },
                |_| false,
                &mut ClientHold { host, level, chain, movement: movement_facing(&chain.belt, speed) },
            );
        }
    })
}

/// Клиент держит задержанные сервером предметы на месте и останавливает их у шлюзов
/// поперёк хода (`checkForFunnels` на клиенте: `if blocking return true`).
struct ClientHold<'a> {
    host: &'a dyn ClientHost,
    level: LevelRef,
    chain: Chain,
    movement: IVec3,
}
impl Processor<CItem> for ClientHold<'_> {
    fn held(&mut self, _it: &Item<CItem>, _seg: i32) -> Held<CItem> {
        Held::Hold
    }
    /// Латунный туннель впереди (`stuckAtTunnel`, распределение): предмет стоит, пока сервер
    /// не скажет иначе.
    fn tunnels(&mut self, it: &mut Item<CItem>, next: f32, positive: bool) -> FunnelHit {
        let current = it.pos as i32;
        let mut upcoming = next as i32;
        if !positive && next == 0.0 {
            upcoming = -1;
        }
        if current == upcoming {
            return FunnelHit::Pass;
        }
        let tunnel = position_for_offset(&self.chain, upcoming) + IVec3::Y;
        if crate::tunnel::client_blocks(self.host, tunnel, -self.movement, it.data.stack.as_ref()) {
            it.pos = current as f32 + if positive { 0.99 } else { 0.01 };
            return FunnelHit::Stop;
        }
        FunnelHit::Pass
    }
    fn funnels(&mut self, it: &mut Item<CItem>, next: f32, positive: bool) -> FunnelHit {
        let step = if positive { 1 } else { -1 };
        let mut seg = (it.pos.floor() as i32).clamp(0, self.chain.len - 1);
        while if positive { seg as f32 <= next } else { seg as f32 + 1.0 >= next } {
            let cur = seg;
            seg += step;
            let p = position_for_offset(&self.chain, cur) + IVec3::Y;
            let Some(s) = self.level.block_state(self.host, p.to_array()).and_then(|b| self.host.block_state_string(b)) else { continue };
            let Some((facing, shape)) = crate::transport::belt_funnel_at(&s) else { continue };
            if facing == self.movement || shape == "pushing" {
                continue;
            }
            let mut entry = cur as f32 + 0.5;
            if shape == "extended" {
                entry += 0.499 * if positive { -1.0 } else { 1.0 };
            }
            if !((positive && next > entry) || (!positive && next < entry)) {
                return FunnelHit::Pass;
            }
            if facing == -self.movement {
                it.pos = entry;
                return FunnelHit::Stop;
            }
        }
        FunnelHit::Pass
    }
}

/// Нарисовать предметы, лежащие на сегменте `seg` (`BeltRenderer.renderItems`).
pub(crate) fn draw_items(host: &dyn ClientHost, draw: &mut dyn mod_api::BlockEntityDrawContext, seg: IVec3) {
    if let Some((frame, p)) = crate::ponder::show::at(seg.to_array()) {
        let Some((chain, idx)) = frame.stage.chain(p) else { return };
        let Some(items) = frame.stage.belts.get(&chain.start.to_array()) else { return };
        for it in items {
            let Some(stack) = crate::ponder::show::stack(host, &it.data) else { continue };
            let block = item_is_3d(host, &it.data.id, stack.item());
            draw_on_belt(host, draw, &chain, idx, IVec3::from_array(p), it, &stack, block, it.data.count);
        }
        return;
    }
    with_client(|c| {
        let Some(&(start, idx)) = c.segs.get(&seg) else { return };
        let Some(cb) = c.belts.get(&start) else { return };
        let Some(chain) = cb.chain else { return };
        for it in &cb.items {
            let Some(stack) = &it.data.stack else { continue };
            draw_on_belt(host, draw, &chain, idx, seg, it, stack, it.data.block, it.data.count);
        }
    })
}
/// Один предмет ремня, если он сейчас над сегментом `idx`.
#[allow(clippy::too_many_arguments)]
fn draw_on_belt<S>(host: &dyn ClientHost, draw: &mut dyn mod_api::BlockEntityDrawContext, chain: &Chain, idx: i32, seg: IVec3, it: &Item<S>, stack: &ItemStack, block: bool, count: u32) {
    let partial = draw.partial();
    let f = chain.belt.facing_vec().as_vec3();
    let vert = verticality(&chain.belt) as f32;
    let lateral = if chain.belt.facing_axis().0 == 0 { glam_z() } else { glam_x() };
    let rel = (chain.start - seg).as_vec3();
    let o = it.prev + (it.pos - it.prev) * partial;
    let side = it.prev_side + (it.side - it.prev_side) * partial;
    if (o.floor() as i32).clamp(0, chain.len - 1) != idx {
        return;
    }
    let vm = if o < 0.5 { 0.0 } else { vert * (o.min(chain.len as f32 - 0.5) - 0.5) };
    let base = rel + rapier3d_f64::glamx::Vec3::new(0.5, 15.0 / 16.0, 0.5) - f * 0.5 + f * o + rapier3d_f64::glamx::Vec3::new(0.0, vm, 0.0) + lateral * side;
    draw.push();
    draw.translate(base.to_array());
    let on_slope = vert != 0.0 && o >= 0.5 && o <= chain.len as f32 - 0.5;
    if on_slope {
        // Вдоль наклона: ось поперёк ремня (facing × вверх).
        // Upright items stay so; all are lifted by an eighth along it (`slopeOffset`).
        let upright = is_upright(host, stack);
        if !upright {
            draw.rotate_about([-f.z, 0.0, f.x], 45.0 * vert, [0.0; 3]);
        }
        draw.translate([0.0, 0.125, 0.0]);
    }
    let at = crate::client::drawn_center(seg) + base.as_dvec3() - 0.5;
    draw_stack(host, draw, stack, block, count, it.angle, at, Surface::Belt);
    draw.pop();
}

/// Стопка предметов, лежащая на поверхности (`BeltRenderer.renderItem`: несколько копий
/// по числу штук; плоские — лёжа). Точка отсчёта — середина поверхности.
/// Объёмная ли модель предмета (`BakedModel.isGui3d`): плоские (`item/generated` —
/// фонарь, факел, цветы) лежат на ремне и депо плашмя, объёмные стоят блоком.
/// Читается из моделей ресурс-паков по цепочке `parent`; ответ кэшируется.
pub(crate) fn item_is_3d(host: &dyn Host, id: &str, key: mod_api::ItemKey) -> bool {
    static CACHE: LazyLock<Mutex<HashMap<String, bool>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
    if let Some(v) = CACHE.lock().unwrap_or_else(|e| e.into_inner()).get(id) {
        return *v;
    }
    let v = model_is_3d(host, id).unwrap_or_else(|| host.item_block(key).is_some());
    CACHE.lock().unwrap_or_else(|e| e.into_inner()).insert(id.to_owned(), v);
    v
}

fn split_id(id: &str) -> (&str, &str) {
    match id.split_once(':') {
        Some((ns, path)) => (ns, path),
        None => ("minecraft", id),
    }
}

/// Первая строка-значение ключа `key` в JSON (без полного разбора).
fn json_str(text: &str, key: &str) -> Option<String> {
    let pat = format!("\"{key}\"");
    let mut from = 0;
    while let Some(i) = text[from..].find(&pat) {
        let rest = text[from + i + pat.len()..].trim_start();
        from += i + pat.len();
        let Some(rest) = rest.strip_prefix(':') else { continue };
        let Some(rest) = rest.trim_start().strip_prefix('"') else { continue };
        let end = rest.find('"')?;
        return Some(rest[..end].to_owned());
    }
    None
}

fn read(host: &dyn Host, ns: &str, path: &str) -> Option<String> {
    let id = Identifier::parse(&format!("{ns}:{path}")).ok()?;
    String::from_utf8(host.resource(mod_api::PackType::ClientResources, &id)?).ok()
}

fn model_is_3d(host: &dyn Host, id: &str) -> Option<bool> {
    let (ns, path) = split_id(id);
    let def = read(host, ns, &format!("items/{path}.json"))?;
    if def.contains("\"minecraft:special\"") || def.contains("\"special\"") {
        return Some(true);
    }
    let mut model = json_str(&def, "model")?;
    for _ in 0..8 {
        let (mns, mpath) = split_id(&model);
        if mpath == "item/generated" || mpath == "builtin/generated" {
            return Some(false);
        }
        if mpath.starts_with("block/") || mpath == "builtin/entity" {
            return Some(true);
        }
        let text = read(host, mns, &format!("models/{mpath}.json"))?;
        match json_str(&text, "parent") {
            Some(p) => model = p,
            // Свои элементы без родителя — объёмная модель.
            None => return Some(text.contains("\"elements\"")),
        }
    }
    None
}

/// `BeltHelper.isItemUpright`: bottles, bowls, cakes and whatever holds a fluid stand on belts.
pub(crate) fn is_upright(host: &dyn Host, stack: &ItemStack) -> bool {
    use crate::filters::{in_tag, item_fluids};
    (in_tag(host, stack, "create:upright_on_belt") || item_fluids(host, stack).is_some())
        && !in_tag(host, stack, "create:not_upright_on_belt")
}

/// The angle a `TransportedItemStack` starts with.
pub(crate) fn angle_for(host: &dyn Host, stack: &ItemStack) -> i32 {
    if crate::package::is_package(host, stack) {
        (crate::fx::rand() * 4.0) as i32 * 90 + (crate::fx::rand() * 20.0) as i32 - 10
    } else if is_upright(host, stack) {
        180
    } else {
        (crate::fx::rand() * 360.0) as i32
    }
}

/// `getTargetSideOffset`.
fn target_side(angle: i32) -> f32 {
    (angle - 180) as f32 / (360.0 * 3.0)
}

/// `java.util.Random`, for the small offsets of stacked blocks.
#[derive(Clone, Copy)]
pub(crate) struct JavaRandom(u64);
impl JavaRandom {
    pub(crate) fn new(seed: i64) -> Self {
        Self((seed as u64 ^ 0x5_DEEC_E66D) & ((1 << 48) - 1))
    }
    pub(crate) fn next_float(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(0x5_DEEC_E66D).wrapping_add(0xB) & ((1 << 48) - 1);
        (self.0 >> 24) as f32 / (1 << 24) as f32
    }
}

/// The turn that shows an upright item at `at` (in the world) to the camera, in degrees.
fn to_camera(host: &dyn ClientHost, at: DVec3) -> f32 {
    let Some(c) = host.camera() else { return 0.0 };
    let d = at - DVec3::from_array(c.position);
    d.x.atan2(d.z).to_degrees() as f32 + 180.0
}

/// How a stack lies: `BeltRenderer.renderItem`, `DepotRenderer.renderItem` or `ItemDrainRenderer`.
#[derive(Clone, Copy)]
pub(crate) enum Surface {
    Belt,
    /// With its `Random`.
    Depot(JavaRandom),
    /// `alwaysUpright`: goods on a table cloth.
    Shown,
    /// Rolling over the drain: which way it goes, and how far it is.
    Drain(IVec3, f32),
}

/// The angle of the finished item `i` around a depot, and its `Random` after that.
pub(crate) fn depot_angle(host: &dyn Host, stack: &ItemStack, i: i32) -> (i32, JavaRandom) {
    let mut r = JavaRandom::new(i64::from(i) + 1);
    let angle = (360.0 * r.next_float()) as i32;
    (if is_upright(host, stack) { angle + 90 } else { angle }, r)
}

/// A stack on a belt, depot or drain. The origin is the middle of the surface; `at` is its place in the world.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_stack(host: &dyn ClientHost, draw: &mut dyn mod_api::BlockEntityDrawContext, stack: &ItemStack, block: bool, count: u32, angle: i32, at: DVec3, on: Surface) {
    const X: [f32; 3] = [1.0, 0.0, 0.0];
    const Y: [f32; 3] = [0.0, 1.0, 0.0];
    const Z: [f32; 3] = [0.0, 0.0, 1.0];
    let shown = matches!(on, Surface::Shown);
    let upright = is_upright(host, stack) || shown && !block;
    let package = crate::package::is_package(host, stack) && !shown && !matches!(on, Surface::Drain(..));
    let near = || host.camera().is_none_or(|c| at.distance(DVec3::from_array(c.position)) < 16.0);
    let copies = if matches!(on, Surface::Belt) && !near() { 0 } else { count.max(1).ilog2() / 2 };
    let mut r = match on {
        Surface::Belt => JavaRandom::new(i64::from(angle)),
        Surface::Depot(r) => r,
        Surface::Drain(..) | Surface::Shown => JavaRandom::new(0),
    };
    let turn = |draw: &mut dyn mod_api::BlockEntityDrawContext, axis, degrees| draw.rotate_about(axis, degrees, [0.0; 3]);
    draw.push();
    match on {
        Surface::Belt if upright => {
            turn(draw, Y, to_camera(host, at));
            draw.translate([0.0, 3.0 / 32.0, 1.0 / 16.0]);
        }
        Surface::Belt => {}
        Surface::Depot(_) | Surface::Shown => {
            turn(draw, Y, angle as f32);
            if upright {
                turn(draw, Y, to_camera(host, at));
                draw.translate([0.0, 3.0 / 32.0, -1.0 / 16.0]);
            }
        }
        Surface::Drain(way, along) => {
            if upright {
                draw.translate([0.0, 3.0 / 32.0, 0.0]);
            }
            // `insertedFrom` is the side it comes from.
            let positive = if way.x + way.z > 0 { -1.0 } else { 1.0 };
            let roll = positive * along * 360.0;
            let mut away = host.camera().map_or(DVec3::ZERO, |c| at - DVec3::from_array(c.position));
            if way.x == 0 {
                turn(draw, X, roll);
                away = rapier3d_f64::glamx::DQuat::from_rotation_x(f64::from(roll).to_radians()) * away;
            }
            if way.z == 0 {
                turn(draw, Z, -roll);
                away = rapier3d_f64::glamx::DQuat::from_rotation_z(-f64::from(roll).to_radians()) * away;
            }
            if upright {
                turn(draw, Y, away.z.atan2(-away.x).to_degrees() as f32 - 90.0);
                draw.translate([0.0, 0.0, -1.0 / 16.0]);
            }
        }
    }
    for i in 0..=copies {
        draw.push();
        if matches!(on, Surface::Belt) {
            turn(draw, Y, angle as f32);
        }
        if !block && !upright {
            if !matches!(on, Surface::Drain(..)) {
                draw.translate([0.0, -0.09375, 0.0]);
            }
            turn(draw, X, 90.0);
        }
        if block && !shown && !(package && matches!(on, Surface::Belt)) {
            let x = r.next_float() * 0.0625 * i as f32;
            draw.translate([x, 0.0, r.next_float() * 0.0625 * i as f32]);
        }
        if package {
            draw.translate([0.0, 0.25, 0.0]);
            draw.scale([1.5; 3]);
        } else if shown && block {
            draw.translate([0.0, 1.0 / 16.0, 0.0]);
            draw.scale([0.755; 3]);
        } else {
            draw.scale([0.5; 3]);
        }
        draw.item(stack, ItemDisplayContext::Fixed, None, 0);
        draw.pop();
        if upright {
            draw.translate([0.0, 0.0, -1.0 / 16.0]);
        } else {
            if !block {
                turn(draw, Y, 10.0);
            }
            draw.translate([0.0, if block { 1.0 / 64.0 } else { 1.0 / 16.0 }, 0.0]);
        }
    }
    draw.pop();
}

fn glam_x() -> rapier3d_f64::glamx::Vec3 {
    rapier3d_f64::glamx::Vec3::X
}

fn glam_z() -> rapier3d_f64::glamx::Vec3 {
    rapier3d_f64::glamx::Vec3::Z
}

#[cfg(test)]
mod tests {
    use super::*;

    fn belt(facing: u8, slope: Slope, part: Part) -> Belt {
        Belt { facing, slope, part, casing: false }
    }

    #[test]
    fn items_keep_spacing_and_eject() {
        let b = belt(1, Slope::Horizontal, Part::Start);
        // Скорость 32: вдоль +X (восток) предметы едут назад по цепочке.
        assert!(dir_speed(&b, 32.0) < 0.0);
        assert_eq!(movement_facing(&b, 32.0), IVec3::NEG_X);
        let speed = 48.0; // 0.1 блока за тик
        let mut items = vec![inserted((), 2, IVec3::Y, &b, -speed), inserted((), 2, IVec3::Y, &b, -speed)];
        items[1].pos = 2.3;
        let mut ejected = 0;
        // Задний ждёт, пока передний не отъедет на промежуток.
        step_items(&mut items, 3, dir_speed(&b, -speed), || Ending::Eject, |_| false, &mut NoProc);
        assert!((items[1].pos - 2.3).abs() < 1e-6);
        for _ in 0..200 {
            let out = step_items(&mut items, 3, dir_speed(&b, -speed), || Ending::Eject, |_| false, &mut NoProc);
            ejected += out.len();
        }
        assert_eq!(ejected, 2);
    }

    #[test]
    fn blocked_end_and_insert_rules() {
        let b = belt(2, Slope::Horizontal, Part::Start);
        let ds = dir_speed(&b, 96.0);
        assert!(ds > 0.0);
        let mut items = vec![inserted((), 0, IVec3::Y, &b, 96.0)];
        // Пока предмет не уехал на блок дальше, туда же сверху не положить.
        assert!(!can_insert(&items, 0, IVec3::Y, &b, 96.0));
        for _ in 0..100 {
            step_items(&mut items, 4, ds, || Ending::Blocked, |_| false, &mut NoProc);
        }
        assert!((items[0].pos - 3.55).abs() < 1e-4);
        assert!(can_insert(&items, 0, IVec3::Y, &b, 96.0));
        // Навстречу движению вставить нельзя.
        assert!(!can_insert(&items, 0, -movement_facing(&b, 96.0), &b, 96.0));
        // Сбоку — с края.
        let it = inserted((), 1, IVec3::X, &b, 96.0);
        assert!((it.side + 0.675).abs() < 1e-6);
    }

    #[test]
    fn chain_geometry() {
        let c = Chain { start: IVec3::ZERO, belt: belt(1, Slope::Upward, Part::Start), len: 3 };
        assert_eq!(position_for_offset(&c, 3), IVec3::new(3, 2, 0));
        assert_eq!(position_for_offset(&c, -1), IVec3::new(-1, 0, 0));
        let v = vector_for_offset(&c, 2.0);
        assert!((v - DVec3::new(2.0, 2.0, 0.5)).length() < 1e-6);
        let full = [[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]];
        assert!(face_solid(&full, IVec3::X));
        let slab = [[0.0, 0.0, 0.0, 1.0, 0.5, 1.0]];
        assert!(!face_solid(&slab, IVec3::X));
        assert!(face_solid(&slab, IVec3::NEG_Y));
    }
}
