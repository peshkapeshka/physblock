//! Create (MIT) — AbstractChuteBlock, ChuteBlock, ChuteItem, SmartChuteBlock, ChuteBlockEntity,
//! SmartChuteBlockEntity (без фильтра — он в `transport.rs`), ChuteItemHandler, ChuteRenderer,
//! SmartChuteRenderer; формы ChuteShapes и AllShapes.CHUTE — в `tools/gen_chute.py`.
//!
//! Жёлоб: вертикальный и наклонный, с окном, на пересечении и обшитый промышленным железом;
//! тяга и напор вентиляторов по всей ветвящейся сети, ход предмета, забор снизу с ремня.
//!
//! Отличия от Create:
//! * `pull`/`push` не рассылаются по сети событиями, а считаются от вентиляторов каждый тик;
//! * обновление соседей по диагонали (`updateDiagonalNeighbour`) — из очереди `block_changed`;
//! * пересечение не проводит редстоун (в Create это полный куб): шаблон блока — не проводник.

use super::*;
use crate::kinetics::{block_of, prop};
use crate::transport::{accepts, facing_vec, insert_at, is_chute_block, is_funnel, state_at, CHUTE, SMART_CHUTE};
use mod_api::{
    BlockEntityPart, BlockEntityRenderBoundingBoxEvent, BlockEntitySubmitEvent, BlockEntityTickEvent, BlockEntityTickReply,
    BlockEntityTicksEvent, BlockEntityUpdateTagEvent, BlockPart, BlockUpdateFlags, ClientHost, Compound, Direction, HostBlockStates,
    HostTransaction,
    HostSide, InteractionResult, ItemResource, ItemStack, LevelHost, ParticleKey, ResourceHandler, Tag, Transaction, ITEMS,
};

/// Данные жёлоба в его блок-сущности.
pub(crate) const KEY: &str = "PbChute";
/// Чем обшивают жёлоб (`AllBlocks.INDUSTRIAL_IRON_BLOCK`).
const IRON: &str = "create:industrial_iron_block";

/// `instanceof ChuteBlock`: жёлоб Create или аддона, но не умный.
pub(crate) fn plain(block: &str) -> bool {
    block == CHUTE || crate::api::chutes::of(block).is_some()
}

/// Чем обшивается жёлоб `block`.
fn casing(block: &str) -> &'static str {
    crate::api::chutes::of(block).map_or(IRON, |c| c.casing)
}

/// `Iterate.horizontalDirections`.
const SIDES: [IVec3; 4] = [IVec3::NEG_Z, IVec3::X, IVec3::Z, IVec3::NEG_X];

// ───────────────────────── состояние блока ─────────────────────────

/// `AbstractChuteBlock.getChuteFacing`.
pub(crate) fn chute_facing(state: &str) -> Option<IVec3> {
    match block_of(state) {
        SMART_CHUTE => Some(IVec3::NEG_Y),
        b if plain(b) => Some(facing_vec(state).unwrap_or(IVec3::NEG_Y)),
        _ => None,
    }
}

/// `AbstractChuteBlock.isOpenChute`.
fn is_open(state: &str) -> bool {
    match block_of(state) {
        SMART_CHUTE => true,
        b if plain(b) => chute_facing(state) == Some(IVec3::NEG_Y) || prop(state, "shape") == Some("intersection"),
        _ => false,
    }
}

/// `FunnelBlock.getFunnelFacing`.
fn funnel_facing(state: &str) -> Option<IVec3> {
    is_funnel(block_of(state)).then(|| facing_vec(state)).flatten()
}

fn with_facing(state: &str, facing: IVec3) -> String {
    plotsrv::with_prop(state, "facing", plotsrv::direction_name(facing))
}

/// `ChuteBlock.updateChuteState`: наклон держится, пока внизу есть жёлоб; форма — от наклонных
/// жёлобов, которые сходятся сюда сверху.
pub(crate) fn updated(state: &str, pos: IVec3, at: &dyn Fn(IVec3) -> String) -> String {
    if !plain(block_of(state)) {
        return state.to_owned();
    }
    let facing = chute_facing(state).unwrap_or(IVec3::NEG_Y);
    let vertical = facing == IVec3::NEG_Y;
    let shape = prop(state, "shape").unwrap_or("normal");
    let set = |shape: &str| plotsrv::with_prop(state, "shape", shape);
    if !vertical && !is_chute_block(block_of(&at(pos - IVec3::Y - facing))) {
        return with_facing(&set("normal"), IVec3::NEG_Y);
    }
    let connected = |d: IVec3| {
        let s = at(pos + IVec3::Y + d);
        plain(block_of(&s)) && chute_facing(&s) == Some(d)
    };
    let links: Vec<IVec3> = SIDES.into_iter().filter(|d| connected(*d)).collect();
    if vertical {
        return if !links.is_empty() {
            set("intersection")
        } else if shape == "intersection" {
            set("normal")
        } else {
            state.to_owned()
        };
    }
    let above = at(pos + IVec3::Y);
    let straight = links.len() == 1
        && links[0] == facing
        && chute_facing(&above) != Some(IVec3::NEG_Y)
        && funnel_facing(&above) != Some(IVec3::NEG_Y);
    if straight {
        return set(if shape == "encased" { "encased" } else { "normal" });
    }
    set("intersection")
}

/// `ChuteBlock.canSurvive` (у умного жёлоба — всегда).
fn survives(above: &str) -> bool {
    chute_facing(above).is_none_or(|f| f == IVec3::NEG_Y)
}

/// Состояние, в котором жёлоб встаёт в `pos` при клике по грани `face`
/// (`ChuteBlock.getStateForPlacement`).
fn placed_state(block: &str, pos: IVec3, face: IVec3, sneaking: bool, wet: bool, at: &dyn Fn(IVec3) -> String) -> String {
    let s = format!("{block}[facing=down,shape=normal,waterlogged={wet}]");
    if face.y == 0 && !sneaking {
        return updated(&with_facing(&s, face), pos, at);
    }
    s
}

/// `ChuteBlock.useItemOn`: промышленное железо (у аддона — его блок) обшивает прямой или наклонный жёлоб.
fn encases(state: &str, held: &str) -> bool {
    plain(block_of(state)) && held == casing(block_of(state)) && matches!(prop(state, "shape"), Some("normal" | "window"))
}

/// Клик жёлобом: на чьей грани он стоит (`ChuteItem.place`: `placedOnPos`), и клетка установки.
fn placed_on(host: &dyn Host, level: LevelRef, clicked: IVec3, face: IVec3) -> (IVec3, IVec3) {
    let inside = level.block_state(host, clicked.to_array()).is_some_and(|s| host.block_states().replaceable(s) == Some(true));
    let pos = if inside { clicked } else { clicked + face };
    (pos - face, pos)
}

/// Клик, который жёлоб обрабатывает сам. Зовут сервер и `clicks.rs`.
pub(crate) fn takes(host: &dyn Host, level: LevelRef, state: &str, held: &str, sneaking: bool, clicked: IVec3, face: IVec3) -> bool {
    encases(state, held)
        || plain(held)
            && !sneaking
            && face.y == 0
            && is_chute_block(block_of(&state_at(host, level, placed_on(host, level, clicked, face).0)))
}

/// `ChuteBlock.onWrenched`: снять обшивку, у прямого — открыть или закрыть окно.
pub(crate) fn wrenched(host: &mut dyn ServerHost, level: LevelRef, dim: &str, pos: IVec3, state: &str) -> InteractionResult {
    let next = match prop(state, "shape") {
        Some("intersection") => return InteractionResult::Pass,
        Some("encased") => "normal",
        _ if chute_facing(state) != Some(IVec3::NEG_Y) => return InteractionResult::SuccessServer,
        Some("normal") => "window",
        _ => "normal",
    };
    let encased = prop(state, "shape") == Some("encased");
    if create::set_state_pub(host, dim, pos.to_array(), &plotsrv::with_prop(state, "shape", next)) && encased {
        crate::fx::block_broken(host, level, pos, casing(block_of(state)));
    }
    InteractionResult::SuccessServer
}

// ───────────────────────── соседи по диагонали ─────────────────────────

/// Жёлобы, которым пора пересчитать форму: (измерение, клетка).
static RECHECK: Mutex<Vec<(String, IVec3)>> = Mutex::new(Vec::new());

/// Из глобального `block_changed`: `onPlace` и `onRemove` жёлоба — `updateDiagonalNeighbour`, а у
/// снятого — ещё и четыре наклонных над ним.
pub(crate) fn changed(level: &dyn LevelHost, e: &mod_api::BlockChangedEvent) {
    let name = |s| level.state_string(s).unwrap_or_default();
    let (old, new) = (name(e.old), name(e.new));
    let (was, is) = (chute_facing(&old), chute_facing(&new));
    if was.is_none() && is.is_none() {
        return;
    }
    let pos = IVec3::new(e.pos.x, e.pos.y, e.pos.z);
    let below = |f: IVec3| pos - IVec3::Y - if f.y == 0 { f } else { IVec3::ZERO };
    let mut cells: Vec<IVec3> = is.map(below).into_iter().collect();
    if let Some(f) = was
        && block_of(&old) != block_of(&new)
    {
        cells.push(below(f));
        cells.extend(SIDES.map(|d| pos + IVec3::Y + d));
    }
    let dim = e.dimension.key().id();
    let mut q = RECHECK.lock().unwrap_or_else(|e| e.into_inner());
    for c in cells {
        if !q.iter().any(|(d, p)| *p == c && d.as_str() == dim) {
            q.push((dim.to_owned(), c));
        }
    }
}

/// `AbstractChuteBlock.tick`.
pub(crate) fn server_tick(host: &mut dyn ServerHost, dim: &str, level: LevelRef) {
    let todo: Vec<IVec3> = {
        let mut q = RECHECK.lock().unwrap_or_else(|e| e.into_inner());
        let (mine, rest): (Vec<_>, Vec<_>) = q.drain(..).partition(|(d, _)| d == dim);
        *q = rest;
        mine.into_iter().map(|(_, p)| p).collect()
    };
    for p in todo {
        let s = state_at(&*host, level, p);
        let new = updated(&s, p, &|q| state_at(&*host, level, q));
        if new != s {
            create::set_state_pub(host, dim, p.to_array(), &new);
        }
    }
}

pub(crate) fn clear() {
    RECHECK.lock().unwrap_or_else(|e| e.into_inner()).clear();
    *AIR.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

// ───────────────────────── воздух ─────────────────────────

/// `ChuteBlockEntity.getItemMotion` (блоков за тик): тяга сверху и напор снизу против тяжести.
pub(crate) fn item_motion(pull: f32, push: f32) -> f32 {
    let motion = (push + pull) / 64.0;
    (motion.clamp(-20.0, 20.0) + if motion <= 0.0 { -4.0 } else { 0.0 }) / 20.0
}

/// `getTargetChute`: куда ведёт жёлоб `state` в `pos`.
fn target_of(state: &str, pos: IVec3, at: &dyn Fn(IVec3) -> String) -> Option<IVec3> {
    let f = chute_facing(state)?;
    let to = pos - IVec3::Y - if f.y == 0 { f } else { IVec3::ZERO };
    is_chute_block(block_of(&at(to))).then_some(to)
}

/// `getInputChutes`: жёлобы, ведущие в `pos` (порядок `Iterate.directions`).
fn inputs_of(pos: IVec3, at: &dyn Fn(IVec3) -> String) -> Vec<IVec3> {
    let up = pos + IVec3::Y;
    [IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z, IVec3::X, IVec3::NEG_X]
        .into_iter()
        .filter_map(|d| {
            let q = if d.y == 0 { up + d } else { up };
            (chute_facing(&at(q)) == Some(d)).then_some(q)
        })
        .collect()
}

type Flow = (Option<f32>, Option<f32>);

/// Посчитанное в этом тике: (измерение, время) → клетка → (тяга, напор).
static AIR: Mutex<Option<((String, i64), HashMap<IVec3, Flow>)>> = Mutex::new(None);

/// `fan(клетка, куда смотрит)` — скорость вентилятора там, если он есть и смотрит так.
struct Net<'a> {
    at: &'a dyn Fn(IVec3) -> String,
    fan: &'a dyn Fn(IVec3, IVec3) -> Option<f32>,
}

impl Net<'_> {
    /// `calculatePull`.
    fn pull(&self, memo: &mut HashMap<IVec3, Flow>, pos: IVec3) -> f32 {
        if let Some((Some(v), _)) = memo.get(&pos) {
            return *v;
        }
        let v = match (self.fan)(pos + IVec3::Y, IVec3::NEG_Y) {
            Some(v) => v,
            None => inputs_of(pos, self.at).into_iter().map(|q| self.pull(memo, q)).sum(),
        };
        memo.entry(pos).or_default().0 = Some(v);
        v
    }

    /// `calculatePush`: напор делится поровну между входами следующего жёлоба.
    fn push(&self, memo: &mut HashMap<IVec3, Flow>, pos: IVec3) -> f32 {
        if let Some((_, Some(v))) = memo.get(&pos) {
            return *v;
        }
        let v = match (self.fan)(pos - IVec3::Y, IVec3::Y) {
            Some(v) => v,
            None => match target_of(&(self.at)(pos), pos, self.at) {
                Some(t) => self.push(memo, t) / inputs_of(t, self.at).len().max(1) as f32,
                None => 0.0,
            },
        };
        memo.entry(pos).or_default().1 = Some(v);
        v
    }
}

/// Тяга и напор в жёлобе `pos`.
fn air(host: &dyn Host, dim: &str, level: LevelRef, pos: IVec3) -> (f32, f32) {
    let stamp = (dim.to_owned(), level.game_time(host).unwrap_or(0));
    let mut memo = match AIR.lock().unwrap_or_else(|e| e.into_inner()).take() {
        Some((s, m)) if s == stamp => m,
        _ => HashMap::new(),
    };
    let at = |p: IVec3| state_at(host, level, p);
    let fan = |p: IVec3, towards: IVec3| {
        let s = at(p);
        (block_of(&s) == mech::ENCASED_FAN && facing_vec(&s) == Some(towards)).then(|| mech::speed_at(dim, p) as f32)
    };
    let net = Net { at: &at, fan: &fan };
    let r = (net.pull(&mut memo, pos), net.push(&mut memo, pos));
    *AIR.lock().unwrap_or_else(|e| e.into_inner()) = Some((stamp, memo));
    r
}

/// `updateAirFlow`: на сколько поток тянет предметы из-под жёлоба (по скорости потока).
fn pull_reach(speed: f32) -> f32 {
    if speed >= 128.0 {
        3.0
    } else if speed >= 64.0 {
        2.0
    } else if speed >= 32.0 {
        1.0
    } else {
        speed / 32.0
    }
}

// ───────────────────────── данные ─────────────────────────

#[derive(Clone, Default, Debug, PartialEq)]
struct ChuteState {
    /// Где предмет: 1 — наверху, 0 — внизу, меньше нуля — ещё под жёлобом (его тянет поток).
    pos: f32,
    /// Ход за тик (вниз — меньше нуля).
    motion: f32,
    /// Номер отправки клиентам (клиент отсчитывает движение от неё).
    seq: i32,
    /// Что было в жёлобе в прошлом тике: по смене предмета видно, что его положили снаружи.
    id: String,
    count: i32,
    /// Дальше середины не пройти (так ведёт себя копия жёлоба на клиенте Create).
    hold: bool,
    /// Умный жёлоб берёт из хранилища (`SmartChuteBlockEntity.isExtracting`): виден фильтр количества.
    extracting: bool,
    /// `pull` и `push`.
    pull: f32,
    push: f32,
    /// `bottomPullDistance`.
    reach: f32,
}

pub(crate) fn float(c: &Compound, k: &str) -> f32 {
    match c.get(&k.into()) {
        Some(Tag::Float(b)) => f32::from_bits(*b),
        _ => 0.0,
    }
}

pub(crate) fn int(c: &Compound, k: &str) -> i32 {
    match c.get(&k.into()) {
        Some(Tag::Int(v)) => *v,
        _ => 0,
    }
}

fn text(c: &Compound, k: &str) -> String {
    match c.get(&k.into()) {
        Some(Tag::String(s)) => s.to_string_lossy(),
        _ => String::new(),
    }
}

fn data(nbt: &Compound) -> Option<&Compound> {
    match nbt.get(&KEY.into()) {
        Some(Tag::Compound(c)) => Some(c),
        _ => None,
    }
}

fn read(nbt: &Compound) -> ChuteState {
    let Some(c) = data(nbt) else { return ChuteState { motion: item_motion(0.0, 0.0), ..Default::default() } };
    ChuteState {
        pos: float(c, "Pos"),
        motion: float(c, "Motion"),
        seq: int(c, "Seq"),
        id: text(c, "Id"),
        count: int(c, "Count"),
        hold: int(c, "Hold") != 0,
        extracting: int(c, "Extracting") != 0,
        pull: float(c, "Pull"),
        push: float(c, "Push"),
        reach: float(c, "Reach"),
    }
}

fn write(host: &dyn Host, st: &ChuteState, item: Option<&ItemStack>) -> Compound {
    let mut c = Compound::new();
    for (k, v) in [("Pos", st.pos), ("Motion", st.motion), ("Pull", st.pull), ("Push", st.push), ("Reach", st.reach)] {
        c.insert(k.into(), Tag::Float(v.to_bits()));
    }
    for (k, v) in [("Seq", st.seq), ("Hold", st.hold as i32), ("Extracting", st.extracting as i32), ("Count", st.count)] {
        c.insert(k.into(), Tag::Int(v));
    }
    c.insert("Id".into(), Tag::String(st.id.as_str().into()));
    if let Some(s) = item.and_then(|s| s.to_nbt(host)) {
        c.insert("Item".into(), Tag::Compound(s));
    }
    c
}

/// Клиент: воздух и предмет жёлоба (id, число) — для очков.
#[derive(Default)]
pub(crate) struct ChuteInfo {
    pub pull: f32,
    pub push: f32,
    pub item: Option<(String, i32)>,
}

pub(crate) fn client_info(nbt: &Compound) -> ChuteInfo {
    let st = read(nbt);
    ChuteInfo { pull: st.pull, push: st.push, item: (!st.id.is_empty()).then_some((st.id, st.count)) }
}

/// Клиент и сервер: берёт ли умный жёлоб из хранилища.
pub(crate) fn extracting(nbt: &Compound) -> bool {
    data(nbt).is_some_and(|c| int(c, "Extracting") != 0)
}

/// Настройки, которые у прямого и умного жёлоба свои (`canActivate`, `canAcceptItem`,
/// `getExtractionAmount`, `getExtractionMode`).
struct Rules {
    active: bool,
    filter: Option<ItemStack>,
    amount: u32,
    exact: bool,
}

fn rules(host: &dyn Host, state: &str, nbt: &Compound, extracting: bool) -> Rules {
    if block_of(state) != SMART_CHUTE {
        return Rules { active: true, filter: None, amount: crate::api::chutes::of(block_of(state)).map_or(16, |c| c.amount), exact: false };
    }
    let f = crate::transport::smart_filter(host, nbt);
    let counted = extracting && f.max > 1 && f.count != 0;
    Rules {
        active: prop(state, "powered") == Some("false"),
        filter: f.filter,
        amount: if counted { f.count.max(1) as u32 } else { 64 },
        exact: counted && !f.up_to,
    }
}

/// Тянет ли жёлоб вверх (`getItemMotion() > 0`).
pub(crate) fn lifts(host: &dyn Host, level: LevelRef, pos: IVec3) -> bool {
    if !is_chute_block(block_of(&state_at(host, level, pos))) {
        return false;
    }
    let Some(dim) = level.dimension().id(host) else { return false };
    let (pull, push) = air(host, &dim, level, pos);
    item_motion(pull, push) > 0.0
}

/// Пустому жёлобу — предмет снизу (`setItem(stack, 0)`).
pub(crate) fn feed(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, stack: &ItemStack) {
    let empty = host.block_entity(level, pos.to_array()).is_some_and(|be| !be.item_slot(&*host, 0).ok().flatten().is_some_and(|s| s.count() > 0));
    if empty {
        give(host, level, pos, stack, 0.0);
    }
}

/// `canAcceptItem` чужого жёлоба.
pub(crate) fn accepts_item(host: &dyn ServerHost, level: LevelRef, pos: IVec3, stack: &ItemStack) -> bool {
    let Some(be) = host.block_entity(level, pos.to_array()) else { return false };
    if be.item_slot(host, 0).ok().flatten().is_some_and(|s| s.count() > 0) {
        return false;
    }
    let state = state_at(host, level, pos);
    let r = rules(host, &state, &be.data(host).unwrap_or_default(), false);
    r.active && crate::filters::test(host, level, r.filter.as_ref(), stack)
}

/// `setItem(stack, insertionPos)` чужого жёлоба.
fn give(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, stack: &ItemStack, at: f32) -> bool {
    let Some(be) = host.block_entity(level, pos.to_array()) else { return false };
    if !host.transaction(|h, tx| be.set_item_slot(h, tx, 0, Some(stack.clone())).map_err(|_| ())).unwrap_or(false) {
        return false;
    }
    let mut nbt = be.data(&*host).unwrap_or_default();
    let mut st = read(&nbt);
    st.pos = at;
    (st.id, st.count) = (stack.item().id(&*host), stack.count() as i32);
    st.hold = false;
    st.seq = st.seq.wrapping_add(1);
    let mut c = Compound::new();
    c.insert(KEY.into(), Tag::Compound(write(&*host, &st, Some(stack))));
    let _ = be.merge_data(host, c);
    host.block_entity_sync(pos.to_array());
    if !plot::in_area(pos.x, pos.z) {
        nbt.remove(&KEY.into());
        crate::advancements::owned_event(&*host, level, &nbt, crate::advancements::Builtin::Chute);
    }
    true
}

/// `canDirectlyInsert`: берёт ли жёлоб предметы, которые ему отдают ремень, воронка, депо или
/// которые падают сверху. Не жёлобу — всегда да.
pub(crate) fn direct(host: &dyn Host, level: LevelRef, pos: IVec3) -> bool {
    let state = state_at(host, level, pos);
    if !is_chute_block(block_of(&state)) {
        return true;
    }
    let at = |p: IVec3| state_at(host, level, p);
    if chute_facing(&at(pos + IVec3::Y)) == Some(IVec3::NEG_Y) || !is_open(&state) {
        return false;
    }
    let Some(dim) = level.dimension().id(host) else { return false };
    let (pull, push) = air(host, &dim, level, pos);
    item_motion(pull, push) <= 0.0 || !inputs_of(pos, &at).is_empty()
}

// ───────────────────────── сервер ─────────────────────────

struct Cell<'a> {
    level: LevelRef,
    dim: &'a str,
    pos: IVec3,
    state: &'a str,
    motion: f32,
    rules: &'a Rules,
}

impl Cell<'_> {
    /// `canAcceptItem` (сам жёлоб пуст).
    fn takes(&self, host: &dyn ServerHost, stack: &ItemStack) -> bool {
        self.rules.active && crate::filters::test(host, self.level, self.rules.filter.as_ref(), stack)
    }

    /// `grabCapability`: хранилище сверху или снизу. Жёлобы — мимо него (кроме умного под
    /// падающими предметами), у воронок в Create хранилища нет.
    fn storage(&self, host: &mut dyn ServerHost, side: IVec3) -> Option<IVec3> {
        let q = self.pos + side;
        let s = state_at(&*host, self.level, q);
        let block = block_of(&s);
        if is_funnel(block) || is_chute_block(block) && (side != IVec3::NEG_Y || block != SMART_CHUTE || self.motion > 0.0) {
            return None;
        }
        self.level.capability(host, &ITEMS, q.to_array(), transport::dir_of(-side)).map(|_| q)
    }

    /// `insertItemStacked` в хранилище; `None` — не влезло ничего, иначе остаток.
    fn store(&self, host: &mut dyn ServerHost, q: IVec3, side: IVec3, stack: &ItemStack, simulate: bool) -> Option<Option<ItemStack>> {
        let dir = transport::dir_of(-side);
        if simulate {
            return (accepts(host, self.level, q, dir, stack) > 0).then_some(None);
        }
        let rest = insert_at(host, self.level, q, dir, stack.clone());
        (rest.as_ref().is_none_or(|r| r.count() != stack.count())).then_some(rest)
    }

    fn drop(&self, host: &mut dyn ServerHost, y: f64, vy: f64, stack: &ItemStack) -> bool {
        let at = self.pos.as_dvec3() + DVec3::new(0.5, y, 0.5);
        matches!(self.level.spawn_item_with_motion(host, at.x, at.y, at.z, stack.clone(), [0.0, vy, 0.0], 10), Ok(Some(_)))
    }

    /// `handleDownwardOutput`: `None` — некуда, иначе что осталось в жёлобе.
    fn down(&self, host: &mut dyn ServerHost, stack: &ItemStack, simulate: bool) -> Option<Option<ItemStack>> {
        let facing = chute_facing(self.state).filter(|_| self.rules.active)?;
        if let Some(q) = self.storage(host, IVec3::NEG_Y) {
            if let Some(rest) = self.store(host, q, IVec3::NEG_Y, stack, simulate) {
                return Some(rest);
            }
            if facing == IVec3::NEG_Y {
                return None;
            }
        }
        let target = target_of(self.state, self.pos, &|p| state_at(&*host, self.level, p));
        if let Some(q) = target {
            let ok = accepts_item(&*host, self.level, q, stack)
                && (simulate || give(host, self.level, q, stack, if facing == IVec3::NEG_Y { 1.0 } else { 0.51 }));
            return ok.then_some(None);
        }
        // Наклонный жёлоб не роняет предметы.
        if facing != IVec3::NEG_Y || self.closed_below(&*host) {
            return None;
        }
        (simulate || self.drop(host, 0.5 - 12.0 / 16.0, -0.25, stack)).then_some(None)
    }

    fn closed_below(&self, host: &dyn Host) -> bool {
        let q = self.pos - IVec3::Y;
        funnel_facing(&state_at(host, self.level, q)) == Some(IVec3::NEG_Y)
            || self.level.block_face_sturdy(host, q.to_array(), mod_api::BlockFace::Up, mod_api::SupportType::Rigid) == Some(true)
    }

    fn closed_above(&self, host: &dyn Host) -> bool {
        let q = self.pos + IVec3::Y;
        // `BlockHelper.hasBlockSolidSide`: листва не в счёт.
        let leaves = self.level.block_state(host, q.to_array()).is_some_and(|s| host.block_in_tag(s.block(), "minecraft:leaves") == Some(true));
        funnel_facing(&state_at(host, self.level, q)) == Some(IVec3::Y)
            || !leaves && mech::cell_boxes(host, self.level, q).is_some_and(|b| beltinv::face_solid(&b, IVec3::NEG_Y))
    }

    /// Самый быстрый из верхних жёлобов, куда предмет может подняться.
    fn best_input(&self, host: &dyn ServerHost, inputs: &[IVec3], stack: &ItemStack) -> Option<IVec3> {
        let mut best: Option<(IVec3, f32)> = None;
        for &q in inputs {
            if !accepts_item(host, self.level, q, stack) {
                continue;
            }
            let (pull, push) = air(host, self.dim, self.level, q);
            let m = item_motion(pull, push);
            if m >= 0.0 && best.is_none_or(|b| b.1 < m) {
                best = Some((q, m));
            }
        }
        best.map(|b| b.0)
    }

    /// `handleUpwardOutput`.
    fn up(&self, host: &mut dyn ServerHost, stack: &ItemStack, simulate: bool) -> Option<Option<ItemStack>> {
        if !self.rules.active {
            return None;
        }
        if is_open(self.state)
            && let Some(q) = self.storage(host, IVec3::Y)
        {
            return self.store(host, q, IVec3::Y, stack, simulate);
        }
        let inputs = inputs_of(self.pos, &|p| state_at(&*host, self.level, p));
        if let Some(q) = self.best_input(&*host, &inputs, stack) {
            return (simulate || give(host, self.level, q, stack, 0.0)).then_some(None);
        }
        if !inputs.is_empty() || self.closed_above(&*host) {
            return None;
        }
        (simulate || self.drop(host, 1.0, self.motion as f64 * 2.0, stack)).then_some(None)
    }

    /// Остановит ли предмет на середине копия жёлоба у клиента Create: она не видит, что примет
    /// хранилище, и ждёт пакета.
    fn hold(&self, host: &mut dyn ServerHost, stack: &ItemStack) -> bool {
        if self.motion < 0.0 {
            self.storage(host, IVec3::NEG_Y).is_some() || self.down(host, stack, true).is_none()
        } else {
            is_open(self.state) && self.storage(host, IVec3::Y).is_some() || self.up(host, stack, true).is_none()
        }
    }

    /// `AbstractChuteBlock.updateEntityAfterFallOn`: предмет лежит на открытом жёлобе.
    fn landed(&self, host: &mut dyn ServerHost) -> Option<ItemStack> {
        let lo = self.pos.as_dvec3() + DVec3::new(0.0, 0.95, 0.0);
        let grid = plotent::Grid::at(&*host, self.level, self.pos);
        let on_body = !matches!(grid, plotent::Grid::World);
        for e in grid.entities(&*host, self.level, lo, lo + DVec3::new(1.0, 0.5, 1.0)) {
            let Some(stack) = host.item_entity(e).and_then(|i| i.stack(&*host)) else { continue };
            let Some(at) = grid.position(&*host, e) else { continue };
            // На теле у предмета нет опоры мира: он просто не летит вверх.
            let rests = e.on_ground(&*host) == Some(true) || on_body && grid.velocity(&*host, e).is_some_and(|v| v.y <= 0.05);
            if !rests || (at + DVec3::Y * 0.5).floor().as_ivec3() - IVec3::Y != self.pos || !self.takes(&*host, &stack) {
                continue;
            }
            if e.discard(host) {
                return Some(stack);
            }
        }
        None
    }

    /// `findEntities`: предметы под жёлобом, которые достаёт поток.
    fn pulled_entity(&self, host: &mut dyn ServerHost, reach: f32) -> Option<(ItemStack, f32)> {
        let base = self.pos.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
        let r = DVec3::splat(0.45);
        let grid = plotent::Grid::at(&*host, self.level, self.pos);
        for e in grid.entities(&*host, self.level, base - DVec3::Y * reach as f64 - r, base + r) {
            let Some(stack) = host.item_entity(e).and_then(|i| i.stack(&*host)) else { continue };
            if !self.takes(&*host, &stack) {
                continue;
            }
            let Some([a, b]) = e.bounding_box(&*host).map(|b| b.map(DVec3::from_array)) else { continue };
            let y = grid.point((a + b) * 0.5).y - self.pos.y as f64;
            if e.discard(host) {
                return Some((stack, y as f32));
            }
        }
        None
    }

    /// `updateAirFlow` и `extractFromBelt`: предмет с середины ремня или депо под жёлобом.
    fn pulled_transported(&self, host: &mut dyn ServerHost, reach: f32) -> Option<(ItemStack, f32)> {
        let mut i = 1;
        while i as f32 <= reach + 1.0 {
            let q = self.pos - IVec3::Y * i;
            let block = state_at(&*host, self.level, q);
            let depot = block_of(&block) == logistics::DEPOT;
            if depot || beltinv::is_belt_at(&*host, self.level, q) {
                let level = self.level;
                let stack = if depot {
                    logistics::take_held(host, level, q, &|h, s| self.takes(h, s))
                } else {
                    beltinv::take_centered(host, self.dim, level, q, 0.5, &|h, s| self.takes(h, s))
                };
                return stack.map(|s| (s, -((i - 1) as f32)));
            }
            i += 1;
        }
        None
    }

    /// `handleInput`.
    fn input(&self, host: &mut dyn ServerHost) -> Option<ItemStack> {
        if !self.rules.active || self.motion == 0.0 {
            return None;
        }
        let side = if self.motion < 0.0 { IVec3::Y } else { IVec3::NEG_Y };
        let q = self.storage(host, side)?;
        transport::extract_counted(host, self.level, q, transport::dir_of(-side), &|h, s| self.takes(h, s), self.rules.exact, self.rules.amount)
    }
}

#[derive(Debug, PartialEq)]
enum Step<T> {
    /// Предмет ещё в жёлобе.
    At(f32),
    /// Отдан; остаток — в жёлобе на том же месте.
    Out(Option<T>),
}

/// Ход предмета за тик (`ChuteBlockEntity.tick`): на середине предмет ждёт, пока `out(true)` —
/// некуда, на конце отдаётся `out(false)`.
fn advance<T>(pos: f32, motion: f32, mut out: impl FnMut(bool) -> Option<Option<T>>) -> Step<T> {
    let next = pos + motion;
    let (past, end) = if motion < 0.0 { (next < 0.5, next < 0.0) } else { (next > 0.5, next > 1.0) };
    if motion == 0.0 || !past {
        return Step::At(next);
    }
    if out(true).is_none() {
        return Step::At(0.5);
    }
    if end && let Some(rest) = out(false) {
        return Step::Out(rest);
    }
    Step::At(if end { pos } else { next })
}

struct Chute;

#[mod_api::horizon_part]
impl BlockEntityPart for Chute {
    fn block_entity_ticks(&self, _host: &dyn Host, e: &mut BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut BlockEntityTickEvent<'_>) {
        *e.reply = BlockEntityTickReply::Unchanged;
        let dim = host.dimension().to_owned();
        let Some(level) = level_of(&*host, &dim) else { return };
        let pos = IVec3::from_array(e.pos);
        let state = state_at(&*host, level, pos);
        if !is_chute_block(block_of(&state)) {
            return;
        }
        let before = read(&e.entity.nbt);
        let mut st = before.clone();
        let mut item: Option<ItemStack> = e.entity.items.first().cloned().flatten().filter(|s| s.count() > 0);
        let item_before = item.clone();
        (st.pull, st.push) = air(&*host, &dim, level, pos);
        st.motion = item_motion(st.pull, st.push);
        st.extracting = block_of(&state) == SMART_CHUTE && crate::transport::smart_extracting(&*host, level, pos, st.motion);
        let rules = rules(&*host, &state, &e.entity.nbt, st.extracting);
        let cell = Cell { level, dim: &dim, pos, state: &state, motion: st.motion, rules: &rules };
        let start = if st.motion < 0.0 { 1.0 } else { 0.0 };
        // `setItem` был: положили, забрали часть, отдали дальше.
        let mut set = false;
        if let Some(s) = &item {
            if s.count() as i32 != st.count || s.item().id(&*host) != st.id {
                st.pos = start;
                set = true;
            }
        } else {
            if direct(&*host, level, pos)
                && let Some(s) = cell.landed(host)
            {
                item = Some(s);
                st.pos = start;
                set = true;
            }
        }
        // `tickAirStreams`.
        if st.motion > 0.0 {
            let mut reach = pull_reach(st.pull - st.push);
            if is_chute_block(block_of(&state_at(&*host, level, pos - IVec3::Y))) {
                reach = 0.0;
            }
            if reach > 0.0 {
                reach = mech::flow_limit(pos, IVec3::NEG_Y, reach as f64, |c| mech::flow_boxes(&*host, level, c)) as f32;
            }
            st.reach = reach.max(0.0);
            if item.is_none() && rules.active {
                let search = level.game_time(&*host).unwrap_or(0).rem_euclid(6) == (pos.x + pos.z).rem_euclid(6) as i64;
                let got = if search { cell.pulled_entity(host, st.reach) } else { None };
                if let Some((s, y)) = got.or_else(|| cell.pulled_transported(host, reach)) {
                    item = Some(s);
                    st.pos = y;
                    set = true;
                }
            }
        }
        if let Some(stack) = item.clone() {
            let step = advance(st.pos, st.motion, |simulate| {
                if st.motion < 0.0 { cell.down(host, &stack, simulate) } else { cell.up(host, &stack, simulate) }
            });
            match step {
                Step::At(y) => st.pos = y,
                Step::Out(rest) => {
                    // Остаток ждёт там же, где был предмет.
                    item = rest;
                    set = true;
                }
            }
        } else if let Some(s) = cell.input(host) {
            item = Some(s);
            st.pos = start;
            set = true;
        }
        (st.id, st.count) = item.as_ref().map_or_else(Default::default, |s| (s.item().id(&*host), s.count() as i32));
        st.hold = item.as_ref().is_some_and(|s| cell.hold(host, s));
        // Клиент ведёт предмет сам; ему нужны только перемены.
        let sync = set
            || st.hold != before.hold
            || st.extracting != before.extracting
            || (st.pull, st.push, st.reach) != (before.pull, before.push, before.reach);
        if sync {
            st.seq = st.seq.wrapping_add(1);
        }
        if item != item_before {
            e.entity.items = vec![item.clone()];
        }
        e.entity.nbt.insert(KEY.into(), Tag::Compound(write(&*host, &st, item.as_ref())));
        if set && !plot::in_area(pos.x, pos.z) {
            crate::advancements::owned_event(host, level, &e.entity.nbt, crate::advancements::Builtin::Chute);
        }
        if sync {
            host.block_entity_sync(e.pos);
        }
        if st != before || item != item_before {
            *e.reply = BlockEntityTickReply::Changed;
        }
    }

    fn block_entity_update_tag(&self, e: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let mut c = Compound::new();
        for k in [KEY, crate::transport::SMART_KEY] {
            if let Some(t) = e.entity.nbt.get(&k.into()) {
                c.insert(k.into(), t.clone());
            }
        }
        (!c.is_empty()).then_some(c)
    }

    fn block_entity_client_ticks(&self, _host: &dyn ClientHost, e: &mut mod_api::BlockEntityClientTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_client_tick(&self, host: &mut dyn ClientHost, e: &mut mod_api::BlockEntityClientTickEvent<'_>) {
        if let Some(s) = host.block_state_string(e.state) {
            client_tick(host, IVec3::from_array(e.pos), &s, &e.entity.nbt);
        }
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut BlockEntitySubmitEvent<'_>) {
        if e.block == SMART_CHUTE {
            crate::transport::draw_smart_filter(host, e);
        }
        let Some(c) = data(&e.entity.nbt) else { return };
        let Some(stack) = shown(host, c) else { return };
        let now = kinetics::clock(e.draw.partial());
        let st = read(&e.entity.nbt);
        let y = shown_at(&st, (now - since(IVec3::from_array(e.pos), st.seq, now)) as f32);
        if !visible(&host.block_state_string(e.state).unwrap_or_default(), st.reach, y) {
            return;
        }
        // `ChuteRenderer.renderItem`.
        let package = crate::package::is_package(host, &stack);
        let draw = &mut *e.draw;
        draw.still();
        draw.push();
        draw.translate([0.5, y, 0.5]);
        if package {
            draw.scale([1.5; 3]);
        } else {
            draw.scale([0.5; 3]);
            draw.rotate_about([1.0, 0.0, 0.0], y * 180.0, [0.0; 3]);
            draw.rotate_about([0.0, 1.0, 0.0], y * 180.0, [0.0; 3]);
        }
        draw.item(&stack, mod_api::ItemDisplayContext::Fixed, None, 0);
        draw.pop();
    }

    /// `createRenderBoundingBox`: предмет, который тянет снизу, — до трёх блоков под жёлобом.
    fn block_entity_render_bounding_box(&self, _host: &dyn ClientHost, e: &mut BlockEntityRenderBoundingBoxEvent<'_>) {
        *e.bounds = [0.0, -3.0, 0.0, 1.0, 1.0, 1.0];
    }
}

// ───────────────────────── клиент ─────────────────────────

/// Где клиент рисует предмет через `dt` тиков после пакета.
fn shown_at(st: &ChuteState, dt: f32) -> f32 {
    let y = st.pos + st.motion * dt;
    if st.motion < 0.0 {
        y.max(if st.hold { 0.5 } else { 0.0 })
    } else {
        y.min(if st.hold { 0.5 } else { 1.0 })
    }
}

/// `ChuteRenderer.renderSafe`, `SmartChuteRenderer.renderSafe`: когда предмет виден.
fn visible(state: &str, reach: f32, y: f32) -> bool {
    if block_of(state) == SMART_CHUTE {
        return y <= 0.0;
    }
    chute_facing(state) == Some(IVec3::NEG_Y) && (prop(state, "shape") == Some("window") || reach != 0.0 && y <= 0.5)
}

fn shown(host: &dyn ClientHost, c: &Compound) -> Option<ItemStack> {
    match c.get(&"Item".into()) {
        Some(Tag::Compound(i)) if int(c, "Count") > 0 => ItemStack::from_nbt(host, i),
        _ => None,
    }
}

/// С какого тика считать ход предмета (по номеру отправки).
fn since(pos: IVec3, seq: i32, now: f64) -> f64 {
    // В сцене Ponder номер — это тик команды.
    if crate::ponder::show::frame().is_some() {
        return f64::from(seq);
    }
    static SEEN: LazyLock<Mutex<HashMap<IVec3, (i32, f64)>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
    let mut g = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if g.len() > 4096 {
        g.clear();
    }
    match g.get(&pos) {
        Some(&(s, t)) if s == seq => t,
        _ => {
            g.insert(pos, (seq, now));
            now
        }
    }
}

static AIR_PARTICLE: std::sync::OnceLock<ParticleKey> = std::sync::OnceLock::new();
static FAN_AIR_PARTICLE: std::sync::OnceLock<ParticleKey> = std::sync::OnceLock::new();
static BODY_AIR_PARTICLE: std::sync::OnceLock<ParticleKey> = std::sync::OnceLock::new();

/// Клиентский тик: крошка нового предмета (`read`) и воздух (`spawnParticles`).
fn client_tick(host: &mut dyn ClientHost, pos: IVec3, state: &str, nbt: &Compound) {
    static LAST: LazyLock<Mutex<HashMap<IVec3, (String, i32)>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
    let st = read(nbt);
    let shows = (st.id.clone(), st.count);
    let last = {
        let mut g = LAST.lock().unwrap_or_else(|e| e.into_inner());
        if g.len() > 4096 {
            g.clear();
        }
        g.insert(pos, shows.clone())
    };
    let base = pos.as_dvec3();
    if last.is_some_and(|l| l != shows)
        && st.count > 0
        && fx::rand() < 1.0 / 3.0
        && let Some(o) = data(nbt).and_then(|c| shown(&*host, c)).and_then(|s| host.item_particle_options(&s))
    {
        host.add_particle(&o, potato::offset_randomly(base + 0.5, 0.5).to_array(), [0.0; 3]);
    }
    if st.pull == 0.0 && st.push == 0.0 {
        return;
    }
    let up = st.motion > 0.0;
    let speed = st.motion.abs();
    let Some(level) = host.local_player().and_then(|p| p.entity().level(&*host)) else { return };
    let free = |host: &dyn ClientHost, q: IVec3| mech::cell_boxes(host, level, q).is_some_and(|b| b.is_empty());
    if up && is_open(state) && free(&*host, pos + IVec3::Y) {
        air_flow(host, pos, 1.0, 2.0, speed, 0.5);
    }
    if chute_facing(state) != Some(IVec3::NEG_Y) {
        return;
    }
    if prop(state, "shape") == Some("window") {
        let (a, b) = if up { (0.0, 1.0) } else { (1.0, 0.0) };
        air_flow(host, pos, a, b, speed, 1.0);
    }
    if !up && free(&*host, pos - IVec3::Y) {
        air_flow(host, pos, 0.0, -1.0, speed, 0.5);
    }
    let active = block_of(state) != SMART_CHUTE || prop(state, "powered") == Some("false");
    if up && active && st.reach > 0.0 {
        air_flow(host, pos, -st.reach, 0.0, speed, 2.0);
        air_flow(host, pos, -st.reach, 0.0, speed, 2.0);
    }
}

/// `AirCurrent.tick` клиента: частица потока вентилятора (`fanParticleDensity`).
pub(crate) fn fan_air(host: &mut dyn ClientHost, origin: DVec3, facing: DVec3, pushing: bool, length: f64) {
    if fx::rand() as f32 >= cfg::FAN_PARTICLE_DENSITY.get() || length <= 0.0 {
        return;
    }
    let Some(&key) = FAN_AIR_PARTICLE.get() else { return };
    let at = origin + facing * if pushing { 0.5 } else { length + 0.5 };
    let way = if pushing { facing * length } else { -facing * (length + crate::potato::PULL) };
    host.add_particle(&mod_api::ParticleOptions::simple(key), at.to_array(), way.to_array());
}

/// `spawnAirFlow`. Поток всегда вертикален, поэтому скорость и сопротивление `AirParticleData`
/// едут в свободных x и z «скорости» частицы (`potato::ChuteAir`). На теле частицу поворачивает
/// миксин — там обычный клуб воздуха.
fn air_flow(host: &mut dyn ClientHost, pos: IVec3, from: f32, to: f32, motion: f32, drag: f32) {
    let v = pos.as_dvec3() + DVec3::new(fx::rand() * 0.5 + 0.25, from as f64, fx::rand() * 0.5 + 0.25);
    if fx::rand() >= 2.0 * motion as f64 {
        return;
    }
    let dy = (to - from) as f64;
    let (key, d) = if plot::in_area(pos.x, pos.z) { (&BODY_AIR_PARTICLE, [0.0, dy, 0.0]) } else { (&AIR_PARTICLE, [motion as f64, dy, drag as f64]) };
    if let Some(&k) = key.get() {
        host.add_particle(&mod_api::ParticleOptions::simple(k), v.to_array(), d);
    }
}

// ───────────────────────── блок ─────────────────────────

fn wet(fluid: &mod_api::FluidState) -> bool {
    fluid.is_source() && WATER.get() == Some(&fluid.fluid)
}

static WATER: std::sync::OnceLock<mod_api::FluidKey> = std::sync::OnceLock::new();
static SMART_CHUTE_KEY: std::sync::OnceLock<mod_api::BlockKey> = std::sync::OnceLock::new();

#[mod_api::horizon_part]
impl BlockPart for Chute {
    fn on_destroyed_by_player(&self, host: &mut dyn ServerHost, e: &mut mod_api::OnDestroyedByPlayerEvent<'_>) -> Option<bool> {
        crate::transport::drop_filter_item(host, e);
        None
    }

    /// Умный жёлоб — как есть: `POWERED` по сигналу ставит `SmartItem` (здесь сигнала не узнать).
    fn state_for_placement(&self, level: &dyn LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<mod_api::BlockState>> {
        if level.state_string(e.state).is_some_and(|s| block_of(&s) == SMART_CHUTE) {
            return None;
        }
        let c = e.context;
        let pos = IVec3::new(c.pos.x, c.pos.y, c.pos.z);
        let at = |p: IVec3| level.block_state(p.to_array()).and_then(|s| level.state_string(s)).unwrap_or_default();
        let own = level.state_string(e.state)?;
        level.block_state_id(&placed_state(block_of(&own), pos, mech::face_vec(c.face), c.sneaking, wet(&e.fluid), &at)).map(Some)
    }

    fn can_survive(&self, level: &dyn LevelHost, e: &mut mod_api::CanSurviveEvent) -> Option<bool> {
        if level.state_string(e.state).is_some_and(|s| block_of(&s) == SMART_CHUTE) {
            return Some(true);
        }
        let above = level.block_state([e.pos.x, e.pos.y + 1, e.pos.z]).and_then(|s| level.state_string(s)).unwrap_or_default();
        Some(survives(&above))
    }

    /// `AbstractChuteBlock.updateShape`: форма зависит от блока над жёлобом.
    fn update_shape(&self, level: &mut dyn mod_api::LevelTicksHost, e: &mut mod_api::UpdateShapeEvent) -> Option<mod_api::BlockState> {
        if !matches!(e.direction, Direction::Up) {
            return None;
        }
        let s = level.state_string(e.state)?;
        let pos = IVec3::new(e.pos.x, e.pos.y, e.pos.z);
        let above = level.state_string(e.neighbour).unwrap_or_default();
        let new = updated(&s, pos, &|p| {
            if p == pos + IVec3::Y {
                return above.clone();
            }
            level.block_state(p.to_array()).and_then(|s| level.state_string(s)).unwrap_or_default()
        });
        if new == s { None } else { level.block_state_id(&new) }
    }

    /// `SmartChuteBlock.neighborChanged`: проверить сигнал в следующем тике.
    fn neighbor_changed(&self, level: &mut dyn mod_api::LevelTicksHost, e: &mut mod_api::NeighborChangedEvent) {
        if level.state_string(e.state).is_none_or(|s| block_of(&s) != SMART_CHUTE) {
            return;
        }
        if let Some(key) = SMART_CHUTE_KEY.get() {
            level.schedule_block_tick([e.pos.x, e.pos.y, e.pos.z], *key, 1);
        }
    }

    /// `SmartChuteBlock.tick`: `POWERED` — есть ли сигнал рядом (`UPDATE_CLIENTS`).
    fn tick_block(&self, level: &mut dyn mod_api::LevelWriteHost, e: &mut mod_api::TickBlockEvent) -> mod_api::Flow {
        let Some(s) = level.state_string(e.state) else { return mod_api::Flow::Continue };
        if block_of(&s) != SMART_CHUTE {
            return mod_api::Flow::Continue;
        }
        let pos = [e.pos.x, e.pos.y, e.pos.z];
        let signal = level.has_neighbor_signal(pos);
        if (prop(&s, "powered") == Some("true")) != signal {
            let new = plotsrv::with_prop(&s, "powered", if signal { "true" } else { "false" });
            if let Some(id) = level.block_state_id(&new) {
                level.set_block(pos, id, BlockUpdateFlags::CLIENTS);
            }
        }
        mod_api::Flow::Cancel
    }

    /// `ChuteBlock.useItemOn`: обшить промышленным железом (блок не тратится).
    fn use_item_on(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseItemOnEvent<'_>) -> Option<InteractionResult> {
        let held = e.click.stack?.item().id(&*host);
        let state = host.block_state_string(e.state)?;
        if !encases(&state, &held) {
            return None;
        }
        let dim = e.click.dimension.key().id().to_owned();
        let level = level_of(&*host, &dim)?;
        if create::set_state_pub(host, &dim, e.click.pos, &plotsrv::with_prop(&state, "shape", "encased")) {
            sound(host, level, IVec3::from_array(e.click.pos), "minecraft:block.netherite_block.hit", 0.5, 1.05);
        }
        Some(InteractionResult::SuccessServer)
    }

    /// `AbstractChuteBlock.useItemOn` пустой рукой: забрать предмет.
    fn use_without_item(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        let player = host.player(e.click.player)?;
        let hand = mod_api::LivingRef::new(player.entity()).hand_item(&*host, mod_api::Hand::Main);
        if hand.is_some_and(|s| s.count() > 0) {
            return None;
        }
        let level = level_of(&*host, e.click.dimension.key().id())?;
        let be = host.block_entity(level, e.click.pos)?;
        let stack = be.item_slot(&*host, 0).ok().flatten().filter(|s| s.count() > 0)?;
        if !host.transaction(|h, tx| be.set_item_slot(h, tx, 0, None).map_err(|_| ())).unwrap_or(false) {
            return None;
        }
        let _ = player.give_stack(host, stack);
        Some(InteractionResult::SuccessServer)
    }
}

fn sound(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, id: &str, volume: f32, pitch: f32) {
    crate::sounds::play(host, level, id, (pos.as_dvec3() + 0.5).to_array(), mod_api::SoundSource::Blocks, volume, pitch);
}

/// `ChuteItem`: жёлоб, поставленный на бок жёлоба, встаёт наклонным на клетку выше.
struct Item;

#[mod_api::horizon_part]
impl mod_api::ItemPart for Item {
    fn use_on(&self, host: HostSide, e: &mut mod_api::UseOnEvent<'_>) -> Option<InteractionResult> {
        let HostSide::Server(host) = host else { return None };
        let player = host.player(e.player)?;
        let level = player.entity().level(&*host)?;
        let face = IVec3::from_array(e.face);
        if face.y != 0 || player.entity().is_shift_key_down(&*host) == Some(true) {
            return None;
        }
        let (on, beside) = placed_on(&*host, level, IVec3::from_array(e.pos), face);
        if !is_chute_block(block_of(&state_at(&*host, level, on))) {
            return None;
        }
        Some(if place_above(host, player, level, beside + IVec3::Y, face, e).is_some() { InteractionResult::SuccessServer } else { InteractionResult::Fail })
    }
}

/// `ChuteItem.place` в исправленной клетке `pos`.
fn place_above(host: &mut dyn ServerHost, player: mod_api::PlayerRef, level: LevelRef, pos: IVec3, face: IVec3, e: &mod_api::UseOnEvent<'_>) -> Option<()> {
    let dim = level.dimension().id(&*host)?;
    let there = level.block_state(&*host, pos.to_array())?;
    if player.may_use_item_at(&*host, pos.to_array(), decor::block_face(face), e.stack) != Some(true) {
        return None;
    }
    if host.block_states().replaceable(there) != Some(true) {
        // Там прямой жёлоб — наклонить его, предмет не тратится.
        let s = host.block_state_string(there)?;
        if !plain(block_of(&s)) || chute_facing(&s) != Some(IVec3::NEG_Y) {
            return None;
        }
        let new = updated(&with_facing(&s, face), pos, &|p| state_at(&*host, level, p));
        create::set_state_pub(host, &dim, pos.to_array(), &new);
        return Some(());
    }
    if !survives(&state_at(&*host, level, pos + IVec3::Y)) {
        return None;
    }
    let wet = level.fluid_state(&*host, pos.to_array()).is_some_and(|f| wet(&f));
    let item = e.stack.item().id(&*host).to_string();
    let state = placed_state(&item, pos, face, false, wet, &|p| state_at(&*host, level, p));
    let st = host.block_state_id(&state)?;
    // `Level.isUnobstructed`.
    for b in level.block_shape(&*host, st, pos.to_array(), mod_api::BlockShapeKind::Collision).unwrap_or_default() {
        let o = pos.as_dvec3();
        let (lo, hi) = (o + DVec3::new(b[0], b[1], b[2]), o + DVec3::new(b[3], b[4], b[5]));
        let blocks = |e: &mod_api::EntityRef| e.kind(&*host).is_some_and(|k| !matches!(k.id(&*host).as_str(), "minecraft:item" | "minecraft:experience_orb"));
        if level.entities_in(&*host, lo.to_array(), hi.to_array()).is_some_and(|v| v.iter().any(blocks)) {
            return None;
        }
    }
    player.place_block(host, level, pos.to_array(), st, true).ok()?;
    if plot::in_area(pos.x, pos.z) {
        plot::push_change(pos);
    } else if let Some(be) = host.block_entity(level, pos.to_array()) {
        let mut data = Compound::new();
        crate::advancements::set_owner(&mut data, player);
        let _ = be.merge_data(host, data);
    }
    sound(host, level, pos, "minecraft:block.netherite_block.place", 1.0, 0.8);
    let context = mod_api::GameEventContext { source_entity: Some(player.entity()), affected_state: Some(st) };
    let _ = level.game_event(host, "minecraft:block_place", (pos.as_dvec3() + 0.5).to_array(), context);
    if player.is_creative(&*host) != Some(true) {
        let _ = mod_api::LivingRef::new(player.entity()).set_hand_item(host, e.hand, e.stack.clone().shrink(1));
    }
    Some(())
}

/// `SmartChuteBlock.getStateForPlacement`: `POWERED` — есть ли сигнал там, куда ставят.
struct SmartItem;

#[mod_api::horizon_part]
impl mod_api::ItemPart for SmartItem {
    fn on_block_placed_by(&self, host: &mut dyn ServerHost, e: &mut mod_api::OnBlockPlacedByEvent<'_>) {
        let dim = host.dimension().to_owned();
        let Some(level) = level_of(&*host, &dim) else { return };
        let pos = IVec3::from_array(e.pos);
        let s = state_at(&*host, level, pos);
        if block_of(&s) != SMART_CHUTE {
            return;
        }
        let signal = level.has_neighbor_signal(&*host, e.pos);
        if (prop(&s, "powered") == Some("true")) != signal {
            create::set_state_pub(host, &dim, e.pos, &plotsrv::with_prop(&s, "powered", if signal { "true" } else { "false" }));
        }
    }
}

// ───────────────────────── хранилище ─────────────────────────

/// `ChuteItemHandler`: кладут, только если жёлоб примет (`canAcceptItem`: пуст; у умного — ещё без
/// сигнала и фильтр пропускает); брать можно всегда.
struct Items {
    be: mod_api::BlockEntityRef,
    active: bool,
    filter: Option<ItemStack>,
}

impl Items {
    fn item(&self, host: &mut dyn ServerHost) -> Option<ItemStack> {
        self.be.item_slot(&*host, 0).ok().flatten().filter(|s| s.count() > 0)
    }
}

impl ResourceHandler<ItemResource> for Items {
    fn size(&self, _host: &mut dyn ServerHost) -> usize {
        1
    }
    fn resource(&self, host: &mut dyn ServerHost, _index: usize) -> Option<ItemResource> {
        self.item(host).map(|s| ItemResource::of(&s))
    }
    fn amount(&self, host: &mut dyn ServerHost, _index: usize) -> u32 {
        self.item(host).map_or(0, |s| s.count())
    }
    fn capacity(&self, _host: &mut dyn ServerHost, _index: usize, _resource: &ItemResource) -> u32 {
        99
    }
    fn insert(&self, host: &mut dyn ServerHost, tx: &Transaction, _index: usize, resource: &ItemResource, amount: u32) -> u32 {
        if !self.active || self.item(host).is_some() || amount == 0 {
            return 0;
        }
        let Some(level) = level_of(&*host, host.dimension()) else { return 0 };
        if !crate::filters::test(&*host, level, self.filter.as_ref(), resource.as_stack()) {
            return 0;
        }
        // `ItemHelper.limitCountToMaxStackSize`.
        let n = amount.min(host.max_stack_size(resource.item()).unwrap_or(64));
        let mut st = resource.as_stack().clone();
        if st.set_count(n).is_err() {
            return 0;
        }
        if self.be.set_item_slot(host, tx, 0, Some(st)) == Ok(true) { n } else { 0 }
    }
    fn extract(&self, host: &mut dyn ServerHost, tx: &Transaction, _index: usize, resource: &ItemResource, amount: u32) -> u32 {
        let Some(cur) = self.item(host) else { return 0 };
        let want = resource.as_stack();
        if !(cur.same_item(want) && cur.same_components(want)) {
            return 0;
        }
        let n = amount.min(cur.count());
        let rest = if n >= cur.count() { None } else { cur.shrink(n) };
        if self.be.set_item_slot(host, tx, 0, rest) == Ok(true) { n } else { 0 }
    }
}

pub(crate) fn register(r: &mut dyn Registrar) {
    let _ = WATER.set(r.fluid_key("minecraft:water"));
    let _ = FAN_AIR_PARTICLE.set(r.particle_key("physblock:air_fan"));
    let _ = AIR_PARTICLE.set(r.particle_key("physblock:air_chute"));
    let _ = BODY_AIR_PARTICLE.set(r.particle_key("create:air"));
    add(r, CHUTE);
    add(r, SMART_CHUTE);
}

/// Подключить жёлоб `id`; аддоны — через `api::chutes`.
pub(crate) fn add(r: &mut dyn Registrar, id: &str) {
    let ty = r.block_entity_type(id).blocks(&[id]).build();
    if let Err(e) = r.block_entity_part(&ty, Chute) {
        eprintln!("physblock: {id} не подключён: {e:?}");
    }
    let key = r.block_key(id);
    r.block_container(
        &key,
        mod_api::ModContainer { slots: 1, faces: std::array::from_fn(|_| vec![0]), inputs: vec![0], outputs: vec![0], menu: None },
    );
    r.block_capability_before_game(&ITEMS, &key, |host, _side, state, be| {
        let be = be?;
        let s = host.block_state_string(state)?;
        let r = rules(&*host, &s, &be.data(&*host).unwrap_or_default(), false);
        Some(Box::new(Items { be, active: r.active, filter: r.filter }) as Box<dyn ResourceHandler<ItemResource>>)
    });
    if id == SMART_CHUTE {
        let _ = SMART_CHUTE_KEY.set(key);
    }
    let item = r.item_key(id);
    if id == SMART_CHUTE {
        r.item_part(item, SmartItem);
    } else {
        r.item_part(item, Item);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type World = HashMap<IVec3, String>;

    fn chute(facing: &str, shape: &str) -> String {
        format!("{CHUTE}[facing={facing},shape={shape},waterlogged=false]")
    }

    fn at(w: &World) -> impl Fn(IVec3) -> String + '_ {
        |p| w.get(&p).cloned().unwrap_or_else(|| "minecraft:air".into())
    }

    fn shape_of(w: &World, p: IVec3) -> String {
        updated(&w[&p], p, &at(w))
    }

    #[test]
    fn fans_against_gravity() {
        // `getItemMotion`: 4 жёлоба в секунду вниз; 256 об/мин снизу — столько же вверх.
        assert_eq!(item_motion(0.0, 0.0), -0.2);
        assert_eq!(item_motion(0.0, 256.0), 0.2);
        assert_eq!(item_motion(-256.0, 0.0), -0.4);
    }

    #[test]
    fn slope_leans_on_the_chute_below_and_joins_it() {
        let mut w = World::new();
        w.insert(IVec3::ZERO, chute("down", "normal"));
        let up = IVec3::new(1, 1, 0);
        // Клик по восточному боку: наклонный жёлоб выше и восточнее, вход у него сверху-сбоку.
        let s = placed_state(CHUTE, up, IVec3::X, false, false, &at(&w));
        w.insert(up, s);
        assert_eq!(w[&up], chute("east", "intersection"));
        assert_eq!(shape_of(&w, IVec3::ZERO), chute("down", "intersection"));
        // Ещё один такой же над ним — средний становится просто наклонным.
        let top = up + IVec3::new(1, 1, 0);
        let s = placed_state(CHUTE, top, IVec3::X, false, false, &at(&w));
        w.insert(top, s);
        assert_eq!(shape_of(&w, up), chute("east", "normal"));
        // Обшивка наклонного держится, пока он не стал пересечением.
        w.insert(up, chute("east", "encased"));
        assert_eq!(shape_of(&w, up), chute("east", "encased"));
        w.insert(up + IVec3::Y, chute("down", "normal"));
        assert_eq!(shape_of(&w, up), chute("east", "intersection"));
        // Опоры не стало — жёлоб снова прямой.
        w.remove(&IVec3::ZERO);
        assert_eq!(shape_of(&w, up), chute("down", "normal"));
    }

    #[test]
    fn vertical_keeps_window_until_a_slope_joins() {
        let mut w = World::new();
        w.insert(IVec3::ZERO, chute("down", "window"));
        assert_eq!(shape_of(&w, IVec3::ZERO), chute("down", "window"));
        w.insert(IVec3::new(0, 1, -1), chute("north", "intersection"));
        assert_eq!(shape_of(&w, IVec3::ZERO), chute("down", "intersection"));
        w.insert(IVec3::ZERO, chute("down", "intersection"));
        w.clear();
        w.insert(IVec3::ZERO, chute("down", "intersection"));
        assert_eq!(shape_of(&w, IVec3::ZERO), chute("down", "normal"));
        // На грани не жёлоба, сверху и с Shift — прямой.
        assert_eq!(placed_state(CHUTE, IVec3::ZERO, IVec3::X, false, true, &|_| "minecraft:stone".into()), format!("{CHUTE}[facing=down,shape=normal,waterlogged=true]"));
        assert!(!survives(&chute("north", "normal")));
        assert!(survives(&chute("down", "normal")) && survives("minecraft:stone") && survives(SMART_CHUTE));
    }

    #[test]
    fn push_splits_between_branches_and_pull_adds_up() {
        let mut w = World::new();
        w.insert(IVec3::ZERO, chute("down", "intersection"));
        w.insert(IVec3::new(1, 1, 0), chute("east", "intersection"));
        w.insert(IVec3::new(0, 1, -1), chute("north", "intersection"));
        w.insert(IVec3::Y, chute("down", "normal"));
        let at = at(&w);
        assert_eq!(inputs_of(IVec3::ZERO, &at).len(), 3);
        let below = |p: IVec3, d: IVec3| (p == IVec3::NEG_Y && d == IVec3::Y).then_some(96.0);
        let net = Net { at: &at, fan: &below };
        let mut m = HashMap::new();
        assert_eq!(net.push(&mut m, IVec3::ZERO), 96.0);
        assert_eq!(net.push(&mut m, IVec3::Y), 32.0);
        assert_eq!(net.push(&mut m, IVec3::new(1, 1, 0)), 32.0);
        assert_eq!(net.pull(&mut m, IVec3::ZERO), 0.0);
        let above = |p: IVec3, d: IVec3| ((p == IVec3::Y * 2 || p == IVec3::new(1, 2, 0)) && d == IVec3::NEG_Y).then_some(64.0);
        let net = Net { at: &at, fan: &above };
        assert_eq!(net.pull(&mut HashMap::new(), IVec3::ZERO), 128.0);
    }

    #[test]
    fn item_waits_in_the_middle_and_leaves_at_the_end() {
        // Вниз с 1 по 0.2: пять тиков до нуля, шестой отдаёт.
        let (mut y, mut ticks, mut asked) = (1.0, 0, 0);
        let gave = loop {
            ticks += 1;
            match advance(y, -0.2, |simulate| {
                asked += simulate as i32;
                Some(None::<u8>)
            }) {
                Step::At(v) => y = v,
                Step::Out(rest) => break rest,
            }
        };
        assert!((5..=6).contains(&ticks) && asked >= 3 && gave.is_none());
        // Некуда — стоит на середине, путь открылся — едет дальше.
        assert_eq!(advance(0.6, -0.2, |_| None::<Option<u8>>), Step::At(0.5));
        assert_eq!(advance(0.5, -0.2, |_| None::<Option<u8>>), Step::At(0.5));
        assert_eq!(advance(0.4, 0.2, |_| None::<Option<u8>>), Step::At(0.5));
        assert_eq!(advance(0.5, 0.2, |_| Some(None::<u8>)), Step::At(0.7));
        // Верхняя половина хода вниз ни о чём не спрашивает; остаток возвращается.
        assert_eq!(advance(1.0, -0.2, |_| -> Option<Option<u8>> { panic!() }), Step::At(0.8));
        assert_eq!(advance(0.1, -0.2, |_| Some(Some(3u8))), Step::Out(Some(3)));
        // Согласился, но отдать не смог: предмет не теряется.
        assert_eq!(advance(0.1, -0.2, |simulate| simulate.then_some(None::<u8>)), Step::At(0.1));
        assert_eq!((pull_reach(16.0), pull_reach(32.0), pull_reach(64.0), pull_reach(256.0)), (0.5, 1.0, 2.0, 3.0));
    }

    #[test]
    fn encasing_and_visibility() {
        assert!(encases(&chute("down", "window"), IRON) && encases(&chute("east", "normal"), IRON));
        assert!(!encases(&chute("down", "intersection"), IRON) && !encases(&chute("down", "encased"), IRON));
        assert!(!encases(SMART_CHUTE, IRON) && !encases(&chute("down", "normal"), "minecraft:stone"));
        assert!(visible(&chute("down", "window"), 0.0, 0.9));
        assert!(!visible(&chute("down", "normal"), 0.0, 0.1) && visible(&chute("down", "normal"), 1.0, 0.1));
        assert!(!visible(&chute("east", "normal"), 1.0, 0.1));
        assert!(is_open(&chute("east", "intersection")) && !is_open(&chute("east", "normal")) && is_open(&chute("down", "encased")));
        let st = ChuteState { pos: 1.0, motion: -0.2, hold: true, ..Default::default() };
        assert_eq!((shown_at(&st, 1.0), shown_at(&st, 9.0)), (0.8, 0.5));
        assert_eq!(shown_at(&ChuteState { hold: false, ..st }, 9.0), 0.0);
    }
}
