//! Клиентская сторона: копия тел, столкновения игрока, перенос, прицел.
//!
//! Сервер присылает форму каждого тела один раз (и заново после правки) и позы — каждый тик.
//! Отсюда их читают миксины в коде клиента Horizon (см. `horizon-mod.toml` и `src/mixins/`):
//!  * `entity_boxes` — коробки тел вокруг игрока добавляются к коробкам сущностей, о которые
//!    он упирается при движении (как у лодки и счастливого гаста);
//!  * `carry` — стоящего на теле игрока тело несёт с собой, поворачивая и взгляд;
//!  * `pick_blocked` — если тело ближе блока мира, ванильный прицел ничего не выбирает
//!    (нет рамки на блоке за телом, нет ванильной установки блока и её «вспышки»);
//!    клик по телу отправляется серверу пакетом с точной клеткой и гранью тела.

use crate::cfg;
use crate::physics::BodyPose;
use crate::shape::{BodyShape, CellShape};
use crate::walk;
use mod_api::PayloadCodec;
use rapier3d_f64::glamx::{DQuat, DVec3, IVec3};
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::sync::Mutex;

// ───────────────────────── пакеты ─────────────────────────

#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct NetBox {
    pub x0: f32,
    pub y0: f32,
    pub z0: f32,
    pub x1: f32,
    pub y1: f32,
    pub z1: f32,
}

#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct NetCell {
    /// Added after assembly, outside the protected train structure.
    pub train_edit: bool,
    pub x: i32,
    pub y: i32,
    pub z: i32,
    /// Пусто — у блока нет коллизии.
    pub boxes: Vec<NetBox>,
    /// Рамка выделения блока (`BlockState.getShape`): по ней прицел, как в ванилле.
    pub outline: Vec<NetBox>,
}

/// Форма тела (сервер → клиент): при появлении тела и после каждой правки.
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct ShapeMsg {
    /// This body is a wagon; only server-marked nonstructural cells may be predicted.
    pub train: bool,
    pub dim: String,
    pub body: i64,
    pub cells: Vec<NetCell>,
}

#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct PoseMsg {
    pub body: i64,
    pub ox: f64,
    pub oy: f64,
    pub oz: f64,
    pub qx: f64,
    pub qy: f64,
    pub qz: f64,
    pub qw: f64,
}

/// Local seat attachment for the recipient, never inferred from proximity.
#[derive(Clone, Copy, Debug, PartialEq, PayloadCodec)]
pub struct SeatMsg {
    pub anchor: i64,
    pub body: i64,
    pub x: i32,
    pub y: i32,
    pub z: i32,
}

/// Позы тел (сервер → клиент), каждый тик, только изменившиеся.
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct SyncMsg {
    pub seat: Option<SeatMsg>,
    pub dim: String,
    /// This recipient’s current authority over a physical train control.
    pub train_control: Option<i64>,
    /// Забыть все тела (смена измерения, вход).
    pub reset: bool,
    pub removed: Vec<i64>,
    pub poses: Vec<PoseMsg>,
}

/// Вид одной клетки тела: какой блок в ней рисуется. Пустое `state` — клетка опустела.
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct NetLook {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub state: String,
    /// Блок въезжает поршнем: откуда (в клетках тела, от своей клетки) и сколько тиков уже едет.
    pub sx: f32,
    pub sy: f32,
    pub sz: f32,
    pub age: i32,
}

/// Блоки тела для отрисовки (сервер → клиент): все при появлении тела (`full`), потом только
/// изменившиеся клетки. Тело клиент рисует сам — display-сущности тела не видны.
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct LooksMsg {
    pub dim: String,
    pub body: i64,
    pub full: bool,
    pub cells: Vec<NetLook>,
}

/// Действие игрока над телом (клиент → сервер).
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct ActionMsg {
    /// 0 — использовать (поставить блок, толкнуть), 1 — сломать.
    pub kind: u8,
    pub body: i64,
    /// Клетка тела в его локальной сетке.
    pub x: i32,
    pub y: i32,
    pub z: i32,
    /// Грань клетки, в которую попал луч, в локальной сетке.
    pub nx: i32,
    pub ny: i32,
    pub nz: i32,
    /// Мировая точка попадания.
    pub hx: f64,
    pub hy: f64,
    pub hz: f64,
    pub floor: Option<i32>,
    /// Per-cell visual receipt (Creative mining or placing on a train). Never grants edit permission.
    pub train_break: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct TrainBreakReply {
    pub body: i64,
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub ticket: i64,
    pub accepted: bool,
}

pub const ACTION_USE: u8 = 0;
pub const ACTION_BREAK: u8 = 1;
/// Клиент просит прислать все формы заново (пришла поза тела, формы которого у него нет).
pub const ACTION_RESYNC: u8 = 2;
/// Ломать (ЛКМ нажата или удерживается): каждый тик удержания, как ванильное `continueAttack`.
pub const ACTION_MINE: u8 = 3;
/// Средняя кнопка: взять блок клетки в руку, как ванильный pick block.
pub const ACTION_PICK: u8 = 4;
/// Same pick intent with Ctrl held; the server itself checks creative mode.
pub const ACTION_PICK_DATA: u8 = 8;
/// Толчок рукой (Sable punch): первый удар ЛКМ по телу.
pub const ACTION_PUNCH: u8 = 5;
/// Ломание при удержанной ЛКМ: сервер показывает взмах руки и самому ломающему (его клиент
/// при удержании по телу не машет). Клик (`ACTION_MINE`) клиент машет сам.
pub const ACTION_MINE_HELD: u8 = 6;
/// Клиент доломал блок и уже убрал его у себя (ванильный `STOP_DESTROY_BLOCK`): сервер
/// ломает, если его прогресс не меньше 0.7, иначе блок вернётся откатом предсказания.
pub const ACTION_MINE_DONE: u8 = 7;

pub fn pose_from_msg(p: &PoseMsg) -> BodyPose {
    BodyPose {
        origin: DVec3::new(p.ox, p.oy, p.oz),
        rotation: DQuat::from_xyzw(p.qx, p.qy, p.qz, p.qw).normalize(),
        com_local: DVec3::ZERO,
    }
}

/// Рамки выделения из сообщения; у блока без рамки (старый сервер) — его коллизия.
fn outline_from_msg(cells: &[NetCell]) -> HashMap<IVec3, Vec<[f64; 6]>> {
    let b6 = |b: &NetBox| [b.x0 as f64, b.y0 as f64, b.z0 as f64, b.x1 as f64, b.y1 as f64, b.z1 as f64];
    cells
        .iter()
        .map(|c| {
            let src = if c.outline.is_empty() { &c.boxes } else { &c.outline };
            (IVec3::new(c.x, c.y, c.z), src.iter().map(b6).collect())
        })
        .filter(|(_, v): &(IVec3, Vec<[f64; 6]>)| !v.is_empty())
        .collect()
}

/// Луч по рамкам выделения тела: (t, клетка, нормаль грани в сетке тела).
pub fn outline_raycast(outline: &HashMap<IVec3, Vec<[f64; 6]>>, pose: &BodyPose, origin: DVec3, dir: DVec3, max: f64) -> Option<(f64, IVec3, IVec3)> {
    raycast_outlines(outline.iter(), pose, origin, dir, max)
}

fn raycast_outlines<'a>(outline: impl Iterator<Item=(&'a IVec3, &'a Vec<[f64; 6]>)>, pose: &BodyPose,
    origin: DVec3, dir: DVec3, max: f64) -> Option<(f64, IVec3, IVec3)> {
    let o = pose.to_local(origin);
    let d = pose.rotation.inverse() * dir.normalize_or_zero();
    let mut best: Option<(f64, IVec3, IVec3)> = None;
    for (cell, boxes) in outline {
        let c = cell.as_dvec3();
        for b in boxes {
            let (lo, hi) = (c + DVec3::new(b[0], b[1], b[2]), c + DVec3::new(b[3], b[4], b[5]));
            let mut t0 = f64::NEG_INFINITY;
            let mut t1 = f64::INFINITY;
            let mut n = IVec3::ZERO;
            let mut ok = true;
            for k in 0..3 {
                if d[k].abs() < 1e-12 {
                    if o[k] < lo[k] || o[k] > hi[k] {
                        ok = false;
                        break;
                    }
                    continue;
                }
                let (a, bb) = ((lo[k] - o[k]) / d[k], (hi[k] - o[k]) / d[k]);
                let (near, far) = if a < bb { (a, bb) } else { (bb, a) };
                if near > t0 {
                    t0 = near;
                    n = IVec3::ZERO;
                    n[k] = if d[k] > 0.0 { -1 } else { 1 };
                }
                t1 = t1.min(far);
            }
            if !ok || t0 > t1 || t0 < 0.0 || t0 > max {
                continue;
            }
            if best.is_none_or(|x| t0 < x.0) {
                best = Some((t0, *cell, n));
            }
        }
    }
    best
}

/// Рамка выделения блока тела под прицелом: отрезки в мире.
pub fn aim_outline_lines(partial: f64) -> Vec<(DVec3, DVec3)> {
    with(|st| {
        let Some(hit) = st.aimed else { return Vec::new() };
        let Some(b) = st.bodies.get(&hit.body) else { return Vec::new() };
        // Поза кадра, как у самих блоков: по позе тика рамка на ходу дёргалась.
        let (Some(pose), Some(boxes)) = (frame_pose_of(b, partial), b.outline.get(&hit.cell)) else { return Vec::new() };
        let c = hit.cell.as_dvec3();
        let mut out = Vec::new();
        for bx in boxes {
            let g = 0.002;
            let lo = c + DVec3::new(bx[0] - g, bx[1] - g, bx[2] - g);
            let hi = c + DVec3::new(bx[3] + g, bx[4] + g, bx[5] + g);
            let p = |x: bool, y: bool, z: bool| pose.to_world(DVec3::new(if x { hi.x } else { lo.x }, if y { hi.y } else { lo.y }, if z { hi.z } else { lo.z }));
            for i in 0..4 {
                let (a, bb) = (i & 1 == 1, i & 2 == 2);
                out.push((p(false, a, bb), p(true, a, bb)));
                out.push((p(a, false, bb), p(a, true, bb)));
                out.push((p(a, bb, false), p(a, bb, true)));
            }
        }
        out
    })
}

pub fn shape_from_msg(cells: &[NetCell]) -> BodyShape {
    BodyShape::new(
        cells
            .iter()
            .map(|c| {
                let boxes = c
                    .boxes
                    .iter()
                    .map(|b| [b.x0 as f64, b.y0 as f64, b.z0 as f64, b.x1 as f64, b.y1 as f64, b.z1 as f64])
                    .collect();
                (IVec3::new(c.x, c.y, c.z), CellShape { boxes })
            })
            .collect(),
    )
}

// ───────────────────────── состояние клиента ─────────────────────────

struct ClientBody {
    train_edits: std::collections::HashSet<IVec3>,
    train: bool,
    shape: BodyShape,
    /// Рамки выделения блоков (клетка → коробки в клетке).
    outline: HashMap<IVec3, Vec<[f64; 6]>>,
    /// Поза этого тика: последняя от сервера, сдвинутая на `shift`.
    pose: Option<BodyPose>,
    /// Поза от сервера без сдвига и сдвиг к видимому месту вагонетки (`align_to_carts`).
    raw: Option<BodyPose>,
    shift: DVec3,
    /// Поза, относительно которой стоял игрок на прошлом тике (для переноса).
    consumed: Option<BodyPose>,
    /// Позы тела на двух прошлых тиках предметов (для предметов, лежащих на теле).
    item_seen: [Option<BodyPose>; 2],
    /// Позы этого тика предметов: (два тика назад, тик назад, сейчас).
    item_poses: Option<(BodyPose, BodyPose, BodyPose)>,
    /// Позы от сервера, ещё не показанные, с тиком клиента, когда пришли: по одной за тик
    /// (`advance_poses`). Пакеты приходят неровно — то ни одного за тик, то два; очередь
    /// держит запас в тик и их выравнивает (буфер интерполяции Sable).
    queue: VecDeque<(BodyPose, u64)>,
    /// Сколько ещё тиков держать запас в очереди: пакеты недавно шли неровно (два за тик).
    /// Пока они идут ровно, тело показывается без задержки.
    jitter: u32,
    /// Сколько поз сервера вступило в силу в этот тик: ноль, если пакет опоздал, больше одной —
    /// если тело догоняло.
    steps: u32,
    /// Поза на прошлом тике клиента: кадры рисуют тело между ней и `pose`, как и игрока.
    prev_frame: Option<BodyPose>,
}

/// `CameraDistanceModifier.multiplier`: прошлый тик и этот.
static ZOOM: Mutex<[f32; 2]> = Mutex::new([1.0; 2]);

/// Во сколько раз дальше камера от третьего лица (`mountedZoomMultiplier` — в поезде).
pub fn zoom(partial: f32) -> f32 {
    let z = *ZOOM.lock().unwrap_or_else(|e| e.into_inner());
    z[0] + (z[1] - z[0]) * partial
}

/// `CameraDistanceModifier.tick`: `chase` по экспоненте.
pub fn zoom_tick() {
    let train = with(|st| st.seat.as_ref().and_then(|s| u64::try_from(s.body).ok()).and_then(|id| st.bodies.get(&id)).is_some_and(|b| b.train));
    let (to, rate) = if train { (cfg::MOUNTED_ZOOM_MULTIPLIER.get(), 0.075) } else { (1.0, 0.1) };
    let mut z = ZOOM.lock().unwrap_or_else(|e| e.into_inner());
    z[0] = z[1];
    z[1] += (to - z[1]) * rate;
    if (z[1] - to).abs() < 1.0 / 4096.0 {
        z[1] = to;
    }
}

#[derive(Default)]
struct ClientState {
    seat: Option<SeatMsg>,
    dim: String,
    bodies: HashMap<u64, ClientBody>,
    /// Луч прицела последнего выбора цели: глаза, направление, досягаемость.
    aim: Option<(DVec3, DVec3, f64)>,
    /// Попадание в тело, которое закрыло ванильную цель.
    aimed: Option<AimHit>,
    /// Поворот взгляда, накопленный переносом (градусы), — применяется в тике клиента.
    yaw: f64,
    /// Поворот взгляда, ещё не применённый кадрами (градусы), и его скорость (градусы за тик):
    /// тело рисуется плавно, поэтому и взгляд поворачивается по кадрам, а не рывком в тик.
    turn_left: f64,
    turn_rate: f64,
    /// То же для наклона взгляда: его меняет вагон, въезжая на уклон.
    pitch: f64,
    pitch_left: f64,
    pitch_rate: f64,
    /// Сдвиг игрока последним переносом (для плавной отрисовки).
    carried: [f64; 3],
    /// Вагон, который сейчас касается стоящего на земле игрока, и ещё не отправленный удар.
    run_over: Option<u64>,
    run_over_send: Option<(u64, [f64; 3])>,
    /// Игрок идёт по телу, прижатый к его поверхности.
    following: bool,
    /// Ход тела, перенёсшего игрока в прошлый тик (блоков за тик).
    last_carry: DVec3,
    /// Сколько тиков подряд телу под игроком не приходила поза (`last_carry` — ещё прежний).
    carry_age: u32,
    /// Ход стены тела, толкнувшей игрока в этот тик (Sable: толчок тоже даёт `inheritedMotion`).
    push: DVec3,
    /// Body and pre/post carry feet for the current tick only (unmounted F5 visual).
    standing_frame: Option<(u64, DVec3, DVec3)>,
    /// Унаследованный ход (Sable `inheritedMotion`): сошедший или спрыгнувший с движущегося
    /// тела игрок продолжает лететь с ним, а не останавливается в воздухе. Блоков за тик.
    inherit: DVec3,
    /// Сколько унаследованного хода добавлено к скорости в этот тик (убирается после шага).
    inherit_added: DVec3,
    /// Когда последний раз просили сервер прислать формы заново.
    resync_at: Option<std::time::Instant>,
    /// Позиция и «на земле» игрока перед ванильным шагом (для `after_move`).
    before: Option<([f64; 3], bool)>,
    /// Блоки тел для отрисовки: тело → клетка → вид.
    looks: HashMap<u64, Cells>,
    /// Списки клеток для отрисовки: пересобираются, только когда вид тела изменился.
    draws: HashMap<u64, DrawCache>,
    /// Тики клиента (для хода поршня).
    tick: u64,
    /// Номер состояния блока в игре по его строке (миксин отрисовки разбирает строку один раз).
    state_ids: HashMap<Arc<str>, u32>,
    /// Тела, на которых игрок стоял в начале этого тика (их поза уже учтена переносом).
    riding: Vec<u64>,
    /// Предсказанные правки блоков тел (как ванильное предсказание установки и ломания):
    /// клиент показывает их сразу, не дожидаясь сервера.
    predicted: HashMap<(u64, IVec3), Prediction>,
    /// Ломание ЛКМ: (тело, клетка, тиков держим), доля за тик от сервера, тик, до которого
    /// новое ломание ждёт (ванильная пауза 5 тиков после сломанного блока).
    hold: Option<(u64, IVec3, u32, u64)>,
    mine_rate: Option<(u64, IVec3, f32)>,
    mine_wait: u64,
    // Only used for continued attack input; never for crosshair or placement.
    train_mine_pending: Option<(u64, IVec3)>,
    /// Сколько тиков подряд зажата ЛКМ.
    attack_ticks: u32,
    // Consumed by the engine after the same ClientTickPost dispatch.
    train_mine_swing: bool,
    /// Клетка, по которой клиент бил последней.
    last_mined: Option<(u64, IVec3)>,
    /// Предсказанно сломанные блоки, ждущие частиц (состояние, центр в мире): частицы
    /// рисует миксин тика игрока.
    break_fx: Vec<BreakFx>,
}

/// Предсказанная правка клетки тела и то, что было в клетке до неё (для отката).
#[derive(Clone, Debug)]
struct Prediction {
    tick: u64,
    placed: bool,
    train_break: Option<i64>,
    look: Option<Look>,
    cell: Option<CellShape>,
    outline: Option<Vec<[f64; 6]>>,
}

/// Трещина на клетке, которую клиент ломал последней, пришла, когда ЛКМ уже отпущена:
/// это ответ на последние удары, догнавший отпускание, — не показывать её.
pub fn stale_own_crack(body: u64, cell: IVec3) -> bool {
    with(|st| st.attack_ticks == 0 && st.last_mined == Some((body, cell)))
}

/// Через сколько тиков клиента неподтверждённое сервером предсказание откатывается.
const PREDICT_TICKS: u64 = 12;
// Only a lost reply uses this watchdog. The normal path commits or restores
// immediately on the ordered, explicitly correlated response.
const TRAIN_BREAK_WATCHDOG_TICKS: u64 = 600;
static TRAIN_BREAK_TICKET: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(1);

/// Вид клетки тела на клиенте.
#[derive(Clone, Debug)]
struct Look {
    state: Arc<str>,
    /// Въезжает поршнем: (откуда, тик клиента начала).
    slide: Option<(DVec3, u64)>,
}

/// Ход поршня в тиках (как на сервере: `SLIDE_TICKS`).
const SLIDE_TICKS: f64 = 2.0;

impl Look {
    fn shift(&self, tick: u64, partial: f64) -> DVec3 {
        let Some((from, start)) = self.slide else { return DVec3::ZERO };
        let k = 1.0 - ((tick.saturating_sub(start)) as f64 + partial) / SLIDE_TICKS;
        if k > 0.0 { from * k } else { DVec3::ZERO }
    }
}

/// Виды клеток тела. Любое изменение даёт новый номер `version`: по нему отрисовка узнаёт, что
/// готовую сетку тела пора собрать заново.
#[derive(Clone, Debug, Default)]
struct Cells {
    map: HashMap<IVec3, Look>,
    version: u64,
}

static LOOKS_VERSION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn next_version() -> u64 {
    LOOKS_VERSION.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1
}

impl std::ops::Deref for Cells {
    type Target = HashMap<IVec3, Look>;
    fn deref(&self) -> &Self::Target {
        &self.map
    }
}

impl std::ops::DerefMut for Cells {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.version = next_version();
        &mut self.map
    }
}

impl<'a> IntoIterator for &'a Cells {
    type Item = (&'a IVec3, &'a Look);
    type IntoIter = std::collections::hash_map::Iter<'a, IVec3, Look>;
    fn into_iter(self) -> Self::IntoIter {
        self.map.iter()
    }
}

struct DrawCache {
    /// `Cells::version`, по которой собран список.
    of: u64,
    version: u64,
    cells: Arc<Vec<DrawCell>>,
    lo: IVec3,
    hi: IVec3,
    /// Клетки, поставленные поршнем: пока едут, рисуются отдельно от сетки.
    slides: Vec<usize>,
}

#[derive(Clone, Copy, Debug)]
pub struct AimHit {
    pub body: u64,
    pub cell: IVec3,
    pub normal: IVec3,
    pub point: DVec3,
    /// Точка попадания в сетке тела — по той позе, в которой тело видно на экране.
    pub local: DVec3,
    pub distance: f64,
}

static CLIENT: Mutex<Option<ClientState>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut ClientState) -> R) -> R {
    let mut g = CLIENT.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(ClientState::default))
}

pub fn on_shape(msg: ShapeMsg) {
    with(|st| {
        if st.dim != msg.dim {
            crate::controls::client_clear();
            st.bodies.clear();
            st.standing_frame = None;
            st.predicted.clear();
            reset_mining(st);
            st.looks.clear();
            st.dim = msg.dim.clone();
        }
        let train_edits = msg.cells.iter().filter(|c| msg.train && c.train_edit)
            .map(|c| IVec3::new(c.x, c.y, c.z)).collect();
        let shape = shape_from_msg(&msg.cells);
        let outline = outline_from_msg(&msg.cells);
        let id = msg.body as u64;
        if msg.train {
            // This message is the WHOLE topology, unlike batched LooksMsg.
            // Once the server removed a cell it must not reappear at timeout.
            st.predicted.retain(|&(body, cell), prediction| {
                body != id || prediction.placed || prediction.train_break.is_some() || shape.cells.contains_key(&cell)
            });
        }
        match st.bodies.get_mut(&id) {
            Some(b) => {
                b.train_edits = train_edits;
                b.train = msg.train;
                b.shape = shape;
                b.outline = outline;
            }
            None => {
                st.bodies.insert(id, ClientBody { train_edits, train: msg.train, shape, outline, pose: None, raw: None, shift: DVec3::ZERO, consumed: None, item_seen: [None; 2], item_poses: None, queue: VecDeque::new(), jitter: 0, steps: 0, prev_frame: None });
            }
        }
        for (&(body, cell), pred) in &mut st.predicted {
            if body == id && !pred.placed && pred.train_break.is_some() && !st.bodies[&id].shape.cells.contains_key(&cell) {
                // A canonical shape contains every owned cell, even with no collision boxes.
                // Looks may follow in chunks without an explicit removal, so never restore
                // any copy of a cell this shape already confirmed absent.
                pred.cell = None;
                pred.outline = None;
                pred.look = None;
            }
        }
        reapply_predictions(st, id);
    });
}

/// Истина — у клиента нет формы какого-то тела, надо попросить сервер о повторной рассылке.
pub fn on_sync(msg: SyncMsg) -> bool {
    with(|st| {
        if msg.reset || st.dim != msg.dim {
            st.bodies.clear();
            st.standing_frame = None;
            st.predicted.clear();
            reset_mining(st);
            st.looks.clear();
            st.dim = msg.dim.clone();
        }
        st.seat = msg.seat;
        for id in &msg.removed {
            if st.seat.is_some_and(|s| s.body == *id) { st.seat = None; }
            crate::controls::remove_body(*id as u64);
            st.bodies.remove(&(*id as u64));
            st.looks.remove(&(*id as u64));
            st.predicted.retain(|k, _| k.0 != *id as u64);
        }
        let mut missing = false;
        for p in &msg.poses {
            match st.bodies.get_mut(&(p.body as u64)) {
                Some(b) => {
                    // Поза вступит в силу тиком клиента (`advance_poses`): пакеты приходят
                    // неровно (то ни одного за тик, то два), а игрок переносится по тикам.
                    let pose = pose_from_msg(p);
                    if b.pose.is_none() {
                        b.raw = Some(pose);
                        b.pose = Some(pose);
                    } else {
                        b.queue.push_back((pose, st.tick));
                    }
                }
                None => missing = true,
            }
        }
        // Не чаще раза в две секунды: ответ сервера приходит через тик-другой.
        let now = std::time::Instant::now();
        if missing && st.resync_at.is_none_or(|t| now.duration_since(t).as_secs_f64() > 2.0) {
            st.resync_at = Some(now);
            return true;
        }
        false
    })
}

/// Поза тела `id` на клиенте (последняя от сервера).
pub fn body_pose(id: u64) -> Option<BodyPose> {
    with(|st| st.bodies.get(&id).and_then(|b| b.pose.clone()))
}

/// Точка участка (частица, звук) — там, где её видно у тела; `v` — направление с ней.
pub fn shown_point(at: [f64; 3], v: [f64; 3]) -> Option<([f64; 3], [f64; 3])> {
    let q = DVec3::from_array(at);
    let cell = q.floor().as_ivec3();
    if !crate::plot::in_area(cell.x, cell.z) {
        return None;
    }
    let (body, c) = crate::kinetics::client_key(cell);
    let pose = body_pose(body)?;
    let to = pose.to_world(c.as_dvec3() + (q - cell.as_dvec3()));
    Some((to.to_array(), (pose.rotation * DVec3::from_array(v)).to_array()))
}

pub fn shown_sound(sound: &mod_api::SoundPlay) -> Option<mod_api::SoundPlay> {
    if sound.relative {
        return None;
    }
    let (at, _) = shown_point(sound.position, [0.0; 3])?;
    let mut s = sound.clone();
    s.position = at;
    Some(s)
}

/// Середина блока `p` в мире (у блока участка — у тела).
pub fn seen_center(p: IVec3) -> DVec3 {
    let c = p.as_dvec3() + 0.5;
    shown_point(c.to_array(), [0.0; 3]).map_or(c, |(at, _)| DVec3::from_array(at))
}

/// The middle of block `p` where the camera of the current drawing sees it: while the blocks of a
/// structure are drawn, `host.camera()` is in the plot as well.
pub fn drawn_center(p: IVec3) -> DVec3 {
    if plot_camera().is_some() { p.as_dvec3() + 0.5 } else { seen_center(p) }
}

/// Сообщение для измерения `dim` относится к текущему уровню клиента.
pub fn in_dim(dim: &str) -> bool {
    with(|st| st.dim.is_empty() || st.dim == dim)
}

pub fn clear() {
    crate::look::clear();
    with(|st| {
        st.bodies.clear();
            st.standing_frame = None;
        st.looks.clear();
        st.following = false;
        st.inherit = DVec3::ZERO;
        st.inherit_added = DVec3::ZERO;
        st.last_carry = DVec3::ZERO;
        st.seat = None;
        st.carried = [0.;3];
        reset_mining(st);
        st.aimed = None;
        st.aim = None;
        st.resync_at = None;
        st.before = None;
        st.riding.clear();
        st.predicted.clear();
    });
}

// Entity/body IDs and queued visual effects belong to a single world/session.
fn reset_mining(st: &mut ClientState) {
    st.hold = None;
    st.mine_rate = None;
    st.mine_wait = 0;
    st.train_mine_pending = None;
    st.last_mined = None;
    st.attack_ticks = 0;
    st.train_mine_swing = false;
    st.break_fx.clear();
}

/// Наложить предсказания на тело `id` заново (после формы или блоков от сервера): то, что
/// сервер ещё не подтвердил, остаётся предсказанным, а «что было» обновляется его данными.
fn reapply_predictions(st: &mut ClientState, id: u64) {
    let keys: Vec<(u64, IVec3)> = st.predicted.keys().filter(|k| k.0 == id).copied().collect();
    for key in keys {
        let Some(pr) = st.predicted.get_mut(&key) else { continue };
        let Some(b) = st.bodies.get_mut(&id) else { continue };
        if pr.placed {
            if let Some(look) = &pr.look { st.looks.entry(id).or_default().entry(key.1).or_insert_with(|| look.clone()); }
            b.outline.entry(key.1).or_insert_with(|| vec![[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]]);
        } else {
            if let Some(c) = b.shape.cells.remove(&key.1) {
                pr.cell = Some(c);
            }
            if let Some(o) = b.outline.remove(&key.1) {
                pr.outline = Some(o);
            }
            if let Some(l) = st.looks.get_mut(&id).and_then(|c| c.remove(&key.1)) {
                pr.look = Some(l);
            }
        }
    }
}

/// Откатить предсказания, которые сервер так и не подтвердил.
fn expire_predictions(st: &mut ClientState) {
    let tick = st.tick;
    let old: Vec<(u64, IVec3)> = st.predicted.iter().filter(|(_, p)| {
        let limit = if p.train_break.is_some() { TRAIN_BREAK_WATCHDOG_TICKS } else { PREDICT_TICKS };
        tick.saturating_sub(p.tick) > limit
    }).map(|(k, _)| *k).collect();
    for key in old {
        rollback_prediction(st, key);
    }
}

fn rollback_prediction(st: &mut ClientState, key: (u64, IVec3)) {
    let Some(pr) = st.predicted.remove(&key) else { return };
    let (id, cell) = key;
    if pr.placed {
        if let Some(cells) = st.looks.get_mut(&id) {
            cells.remove(&cell);
        }
        if let Some(b) = st.bodies.get_mut(&id) && !b.shape.cells.contains_key(&cell) {
            b.outline.remove(&cell);
        }
    } else {
        if let Some(l) = pr.look {
            st.looks.entry(id).or_default().insert(cell, l);
        }
        if let Some(b) = st.bodies.get_mut(&id) {
            if let Some(c) = pr.cell {
                b.shape.cells.insert(cell, c);
            }
            if let Some(o) = pr.outline {
                b.outline.insert(cell, o);
            }
        }
    }
}

/// Keep an already predicted Creative edit hidden while the server decides.
pub(crate) fn tag_train_break(id: u64, cell: IVec3) -> Option<i64> {
    with(|st| {
        if !st.bodies.get(&id).is_some_and(|b| b.train) {
            return None;
        }
        let p = st.predicted.get_mut(&(id, cell))?;
        if p.placed || p.tick != st.tick || p.train_break.is_some() {
            return None;
        }
        let ticket = TRAIN_BREAK_TICKET.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        p.train_break = Some(ticket);
        Some(ticket)
    })
}

pub(crate) fn finish_train_break(msg: TrainBreakReply) {
    with(|st| {
        let key = (msg.body as u64, IVec3::new(msg.x, msg.y, msg.z));
        if !st.predicted.get(&key).is_some_and(|p| p.train_break == Some(msg.ticket)) {
            return;
        }
        if msg.accepted {
            st.predicted.remove(&key);
        } else {
            rollback_prediction(st, key);
        }
    });
}

/// Клиент сразу убирает сломанный блок тела (сервер подтвердит или вернёт его).
/// Возвращает блок и его центр в мире — для звука и частиц.
pub fn predict_break(id: u64, cell: IVec3) -> Option<(Arc<str>, DVec3)> {
    with(|st| {
        if st.bodies.get(&id).is_none_or(|b| b.train && !b.train_edits.contains(&cell)) || st.predicted.get(&(id, cell)).is_some_and(|p| !p.placed) {
            return None;
        }
        let state = st.looks.get(&id).and_then(|c| c.get(&cell)).map(|l| l.state.clone());
        let center = st.bodies.get(&id).and_then(|b| b.pose).map(|p| p.to_world(cell.as_dvec3() + 0.5));
        // Trains broadcast effects on successful native destruction. Only
        // predict the geometry here, so particles and sound play exactly once.
        let fx = state.zip(center).filter(|_| !st.bodies[&id].train);
        if let Some((s, c)) = &fx {
            let plot = crate::kinetics::client_plot(id).map(|base| (base + cell).to_array());
            st.break_fx.push(BreakFx { state: s.clone(), at: c.to_array(), plot });
        }
        let tick = st.tick;
        st.predicted.insert((id, cell), Prediction { tick, placed: false, train_break: None, look: None, cell: None, outline: None });
        reapply_predictions(st, id);
        st.aimed = None;
        fx
    })
}

/// Частицы предсказанно сломанных блоков (для миксина тика игрока).
pub fn take_break_fx() -> Vec<BreakFx> {
    with(|st| std::mem::take(&mut st.break_fx))
}

/// Сломанный блок тела, крошку которого ещё не показали.
pub struct BreakFx {
    pub state: Arc<str>,
    /// Центр блока в мире.
    pub at: [f64; 3],
    /// Его клетка на участке: там лежат данные блока.
    pub plot: Option<[i32; 3]>,
}

/// Чьими крошками сыплется блок вместо своих; `None` — своими. См. `copycats::crumbs`.
pub fn crumbs(state: &str, data: Option<&mod_api::Compound>) -> Option<String> {
    crate::copycats::crumbs(state, data)
}

/// ЛКМ зажата (`down`) в этом тике: сколько тиков подряд.
pub fn attack_held(down: bool) -> u32 {
    with(|st| {
        st.attack_ticks = if down { st.attack_ticks + 1 } else { 0 };
        st.attack_ticks
    })
}

// Vanilla held mining only swings for a real world BlockHit. Our train
// hit is deliberately absent from that path; use the same local engine swing
// after our held request, without sending another vanilla attack packet.
pub(crate) fn request_train_mine_swing(id: u64, cell: IVec3, held: u32, creative: Option<bool>, may_edit: bool) {
    with(|st| {
        st.train_mine_swing = held > 4 && creative == Some(false) && may_edit
            && st.bodies.get(&id).is_some_and(|b| b.train && b.train_edits.contains(&cell));
    });
}

/// Взмах рукой у своего игрока (`LocalPlayer.swing`).
pub(crate) fn request_swing() {
    with(|st| st.train_mine_swing = true);
}

#[doc(hidden)]
pub fn take_train_mine_swing() -> bool {
    with(|st| std::mem::take(&mut st.train_mine_swing))
}

/// Клиент сразу показывает поставленный блок `state` в клетке тела.
pub fn predict_place(id: u64, cell: IVec3, state: &str, may_edit_train: bool) -> Option<i64> {
    with(|st| {
        if st.bodies.get(&id).is_none_or(|b| b.train && !may_edit_train) {
            return None;
        }
        let tick = st.tick;
        let ticket = st.bodies[&id].train.then(|| TRAIN_BREAK_TICKET.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
        let cells = st.looks.entry(id).or_default();
        if cells.contains_key(&cell) {
            return None;
        }
        let preview = Look { state: Arc::from(state), slide: None };
        cells.insert(cell, preview.clone());
        st.predicted.insert((id, cell), Prediction { tick, placed: true, train_break: ticket, look: Some(preview), cell: None, outline: None });
        reapply_predictions(st, id);
        ticket
    })
}

/// Занята ли клетка тела (блоком или его видом).
pub fn cell_taken(id: u64, cell: IVec3) -> bool {
    with(|st| st.bodies.get(&id).is_some_and(|b| b.shape.cells.contains_key(&cell) || b.outline.contains_key(&cell)) || st.looks.get(&id).is_some_and(|c| c.contains_key(&cell)))
}

/// Состояние блока клетки тела, как его видит клиент.
pub fn cell_state(id: u64, cell: IVec3) -> Option<Arc<str>> {
    with(|st| st.looks.get(&id).and_then(|c| c.get(&cell)).map(|l| l.state.clone()))
}

/// Тик ломания ЛКМ по клетке `cell` тела `id` (клиент держит ЛКМ). `creative` — ломать
/// сразу. Блок и его центр — если блок предсказан сломанным в этот тик.
pub fn train_edit_target(id:u64, cell:IVec3) -> bool {
    with(|st| st.bodies.get(&id).is_some_and(|b| b.train && b.train_edits.contains(&cell)))
}
pub(crate) fn fresh_train_press(id:u64, cell:IVec3) {
    with(|st| {
        if st.bodies.get(&id).is_some_and(|b|b.train && b.train_edits.contains(&cell)) {
            st.mine_wait = st.tick;
        }
    });
}

pub fn mining_tick(id: u64, cell: IVec3, creative: bool, may_edit_train: bool) -> Option<(Arc<str>, DVec3)> {
    let done = with(|st| {
        if st.train_mine_pending != Some((id, cell)) {
            st.train_mine_pending = None;
        }
        if st.bodies.get(&id).is_some_and(|b| b.train && (!may_edit_train || !b.train_edits.contains(&cell))) {
            st.last_mined = Some((id, cell));
            st.hold = None;
            return false;
        }
        if st.tick < st.mine_wait {
            st.hold = None;
            return false;
        }
        let ticks = match st.hold {
            // Второй вызов за тот же тик (нажатие и удержание) не ускоряет ломание.
            Some((b, c, _, at)) if b == id && c == cell && at == st.tick => return false,
            Some((b, c, t, _)) if b == id && c == cell => t + 1,
            _ => 1,
        };
        st.hold = Some((id, cell, ticks, st.tick));
        st.last_mined = Some((id, cell));
        let rate = st.mine_rate.filter(|r| r.0 == id && r.1 == cell).map(|r| r.2);
        let done = creative || rate.is_some_and(|r| r * ticks as f32 >= 1.0);
        if done {
            st.hold = None;
            st.mine_wait = st.tick + 5;
            if !creative && st.bodies.get(&id).is_some_and(|b| b.train) {
                st.train_mine_pending = Some((id, cell));
            }
        }
        done
    });
    if done { predict_break(id, cell) } else { None }
}

/// ЛКМ отпущена или ушла с тела.
pub fn mining_stop() {
    with(|st| {
        st.train_mine_swing = false;
        st.hold = None;
        st.train_mine_pending = None;
        st.mine_rate = None;
    });
}

/// Доля блока за тик, с которой сервер ломает клетку (из трещины).
pub fn set_mine_rate(id: u64, cell: IVec3, rate: f32) {
    with(|st| {
        if rate > 0.0 {
            st.mine_rate = Some((id, cell, rate));
        }
    });
}

// ───────────────────────── отрисовка тел ─────────────────────────

pub fn on_looks(msg: LooksMsg) {
    with(|st| {
        if st.dim != msg.dim {
            st.bodies.clear();
            st.standing_frame = None;
            st.predicted.clear();
            reset_mining(st);
            st.looks.clear();
            st.dim = msg.dim.clone();
        }
        let tick = st.tick;
        let id = msg.body as u64;
        // Сервер ответил по предсказанной клетке: сломал (пусто) или поставил (блок).
        for c in &msg.cells {
            let key = (id, IVec3::new(c.x, c.y, c.z));
            if let Some(p) = st.predicted.get_mut(&key) {
                if p.train_break.is_some() && !p.placed {
                    if c.state.is_empty() {
                        p.look = None;
                    }
                } else if p.placed != c.state.is_empty() {
                    st.predicted.remove(&key);
                }
            }
        }
        // Полный список блоков тела: сломанной клетки в нём нет — сервер её сломал.
        if msg.full && !st.bodies.get(&id).is_some_and(|b| b.train) {
            let has = |cell: IVec3| msg.cells.iter().any(|c| IVec3::new(c.x, c.y, c.z) == cell && !c.state.is_empty());
            st.predicted.retain(|k, p| k.0 != id || p.placed || p.train_break.is_some() || has(k.1));
        }
        let cells = st.looks.entry(id).or_default();
        if msg.full {
            cells.clear();
        }
        for c in msg.cells {
            let cell = IVec3::new(c.x, c.y, c.z);
            if c.state.is_empty() {
                cells.remove(&cell);
                continue;
            }
            let from = DVec3::new(c.sx as f64, c.sy as f64, c.sz as f64);
            let slide = (from != DVec3::ZERO).then(|| (from, tick.saturating_sub(c.age.max(0) as u64)));
            // Строка состояния одна на все клетки с этим блоком.
            let state = cells.values().find(|l| *l.state == *c.state).map_or_else(|| Arc::from(c.state.as_str()), |l| l.state.clone());
            cells.insert(cell, Look { state, slide });
        }
        reapply_predictions(st, id);
    });
}

/// Блок тела для отрисовки.
#[derive(Clone, Debug)]
pub struct DrawCell {
    pub cell: [i32; 3],
    pub state: Arc<str>,
    /// Едет поршнем: рисуется отдельно, со сдвигом из `DrawBody::shifts`.
    pub sliding: bool,
    /// Свой вид на теле, даже если настоящая блок-сущность есть (см. `own_look`).
    pub own: bool,
    /// Модель меняется от кадра к кадру, если её не рисует блок-сущность участка.
    pub moving: bool,
}

/// Тело для отрисовки в этом кадре: поза кадра (та же, что у прицела, столкновений и
/// переноса игрока), границы в мире и блоки.
#[derive(Clone, Debug)]
pub struct DrawBody {
    pub body: u64,
    pub rotation: [f64; 4],
    /// Где в мире начало сетки тела.
    pub origin: [f64; 3],
    pub lo: [f64; 3],
    pub hi: [f64; 3],
    /// Меняется вместе с `cells`.
    pub version: u64,
    pub cells: Arc<Vec<DrawCell>>,
    /// Сдвиги едущих клеток: (номер в `cells`, сдвиг в сетке тела).
    pub shifts: Vec<(usize, [f64; 3])>,
}

impl DrawBody {
    /// Угол клетки `cells[index]` в мире.
    pub fn corner(&self, index: usize) -> [f64; 3] {
        let c = &self.cells[index];
        let shift = if c.sliding { self.shifts.iter().find(|s| s.0 == index).map_or([0.0; 3], |s| s.1) } else { [0.0; 3] };
        let q = rapier3d_f64::glamx::DQuat::from_array(self.rotation);
        (DVec3::from_array(self.origin) + q * (IVec3::from_array(c.cell).as_dvec3() + DVec3::from_array(shift))).to_array()
    }
}

/// Тела, которые надо нарисовать в кадре с долей тика `partial`.
pub fn draw_list(partial: f64) -> Vec<DrawBody> {
    with(|st| {
        let tick = st.tick;
        let mut out = Vec::new();
        let (looks, draws) = (&st.looks, &mut st.draws);
        draws.retain(|id, _| looks.contains_key(id));
        for (id, cells) in looks {
            let Some(b) = st.bodies.get(id) else { continue };
            let Some(pose) = frame_pose_of(b, partial) else { continue };
            if cells.is_empty() {
                continue;
            }
            // Поршень доехал — клетка возвращается в общую сетку.
            let arrived = |d: &DrawCache| d.slides.iter().any(|&i| cells.get(&IVec3::from_array(d.cells[i].cell)).is_none_or(|l| l.shift(tick, partial) == DVec3::ZERO));
            if draws.get(id).is_none_or(|d| d.of != cells.version || arrived(d)) {
                draws.insert(*id, draw_cache(cells, tick, partial));
            }
            let d = &draws[id];
            let shifts = d.slides.iter().map(|&i| (i, cells[&IVec3::from_array(d.cells[i].cell)].shift(tick, partial).to_array())).collect();
            // Границы — по углам клеток в сетке тела, повёрнутым позой.
            let mut lo = DVec3::splat(f64::MAX);
            let mut hi = DVec3::splat(f64::MIN);
            for i in 0..8 {
                let p = DVec3::new(
                    if i & 1 == 0 { d.lo.x as f64 } else { d.hi.x as f64 + 1.0 },
                    if i & 2 == 0 { d.lo.y as f64 } else { d.hi.y as f64 + 1.0 },
                    if i & 4 == 0 { d.lo.z as f64 } else { d.hi.z as f64 + 1.0 },
                );
                let w = pose.to_world(p);
                lo = lo.min(w);
                hi = hi.max(w);
            }
            let q = pose.rotation;
            out.push(DrawBody {
                body: *id,
                rotation: [q.x, q.y, q.z, q.w],
                origin: pose.to_world(DVec3::ZERO).to_array(),
                lo: lo.to_array(),
                hi: hi.to_array(),
                version: d.version,
                cells: d.cells.clone(),
                shifts,
            });
        }
        out
    })
}

fn draw_cache(cells: &Cells, tick: u64, partial: f64) -> DrawCache {
    let mut list: Vec<DrawCell> = cells
        .iter()
        .map(|(cell, look)| {
            let name = crate::kinetics::block_of(&look.state);
            let own = own_look(name);
            DrawCell {
                cell: cell.to_array(),
                state: look.state.clone(),
                sliding: look.shift(tick, partial) != DVec3::ZERO,
                own,
                moving: !name.starts_with("minecraft:") && (own || moving_model(&look.state)),
            }
        })
        .collect();
    // Порядок `HashMap` случаен, а сетка от него зависеть не должна.
    list.sort_unstable_by_key(|c| c.cell);
    let (lo, hi) = cells.keys().fold((IVec3::MAX, IVec3::MIN), |(a, b), c| (a.min(*c), b.max(*c)));
    let slides = list.iter().enumerate().filter(|(_, c)| c.sliding).map(|(i, _)| i).collect();
    DrawCache { of: cells.version, version: next_version(), cells: Arc::new(list), lo, hi, slides }
}

/// Рисует ли `kinetics::display_spin` этому блоку вращение или детали.
fn moving_model(state: &str) -> bool {
    let name = crate::kinetics::block_of(state);
    let ours = ["create:", "aeronautics:", "simulated:"].iter().any(|ns| name.starts_with(ns));
    ours && (name == crate::controls::ID || crate::kinetics::parse(state).is_some())
}

/// Номер состояния блока по строке, если его уже разобрали.
pub fn cached_state_id(state: &Arc<str>) -> Option<u32> {
    with(|st| st.state_ids.get(state).copied())
}

pub fn cache_state_id(state: &Arc<str>, id: u32) {
    with(|st| {
        st.state_ids.insert(state.clone(), id);
    });
}

thread_local! {
    /// Клетка тела, которую сейчас рисует миксин отрисовки тел (тело, клетка, угол клетки в
    /// мире). Миксины модели блока, сундука и кинетики узнают из неё свой блок точно, а не
    /// ищут его по положению.
    static DRAWING: std::cell::Cell<Option<(u64, IVec3, DVec3)>> = const { std::cell::Cell::new(None) };
}

pub fn set_drawing(body: u64, cell: [i32; 3], corner: [f64; 3]) {
    DRAWING.with(|d| d.set(Some((body, IVec3::from_array(cell), DVec3::from_array(corner)))));
}

/// Original burner parts localized to the exact mounted cage; a read-only
/// bridge for the pinned body draw, not a BE or server operation.
pub fn mounted_blaze_parts(
    state: &str, body: u64, cell: [i32; 3], partial: f64, animation_time: f64,
) -> Vec<(&'static str, [f32; 16])> {
    crate::burner::mounted_parts(state, body, IVec3::from_array(cell), partial, animation_time)
}

pub const MOUNTED_BLAZE_LIGHT: u32 = crate::burner::BLAZE_LIGHT;

pub fn end_drawing() {
    DRAWING.with(|d| d.set(None));
}

thread_local! {
    /// Камера кадра в координатах участка, пока рисуется настоящая блок-сущность тела.
    static PLOT_CAMERA: std::cell::Cell<Option<[f64; 3]>> = const { std::cell::Cell::new(None) };
    /// Модель блока сейчас рисуется без деталей: их рисует его блок-сущность.
    static BASE_ONLY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Модель блока сейчас рисует блок-сущность этого мода (`draw_block`).
    static BY_ENTITY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub fn set_plot_camera(at: Option<[f64; 3]>) {
    PLOT_CAMERA.with(|c| c.set(at));
}
pub fn plot_camera() -> Option<[f64; 3]> {
    PLOT_CAMERA.with(|c| c.get())
}
pub fn set_base_only(on: bool) {
    BASE_ONLY.with(|c| c.set(on));
}
pub fn base_only() -> bool {
    BASE_ONLY.with(|c| c.get())
}

/// `draw.block` блок-сущности: только сама модель, на месте и с поворотом рисунка. Миксин
/// `kin_display` рисует через ту же функцию игры блоки тел и иначе добавил бы к ней детали
/// (вторую ручку рукоятки) и сдвинул её на место тела.
pub(crate) fn draw_block(draw: &mut dyn mod_api::BlockEntityDrawContext, block: mod_api::BlockKey, properties: &[(&str, &str)]) -> bool {
    struct Back(bool);
    impl Drop for Back {
        fn drop(&mut self) {
            BY_ENTITY.set(self.0);
        }
    }
    let _back = Back(BY_ENTITY.replace(true));
    draw.block(block, properties)
}

/// Рисует ли модель блока сейчас блок-сущность: наша (`draw_block`) или любая на теле. Её
/// рисунок — в координатах блока, место тела добавит миксин отрисовки тел.
pub fn drawn_by_entity() -> bool {
    BY_ENTITY.get() || plot_camera().is_some()
}

/// Вагон ли тело.
pub fn is_train(body: u64) -> bool {
    with(|st| st.bodies.get(&body).is_some_and(|b| b.train))
}

/// Свой ли вид у блока на теле (рычаг сборщика, рабочие механизмы на ходу, пульты): такие
/// рисует мод, а не настоящая блок-сущность участка.
fn own_look(name: &str) -> bool {
    name == crate::kinetics::ASSEMBLER
        || name == crate::sticker::ID
        || name == crate::transport::PSI
        || name == crate::pfi::PFI
        || name == crate::burner::BURNER
        || name == crate::deployer::DEPLOYER
        || name == crate::roller::ID
        || name == "create:mechanical_harvester"
        || name == "create:gantry_carriage"
        || name == crate::railway::train::controls::ID
        || name.starts_with("minecraft:")
}

/// Тело и клетка, которые сейчас рисуются (см. `DRAWING`).
pub fn drawing() -> Option<(u64, IVec3)> {
    DRAWING.with(|d| d.get()).map(|(b, c, _)| (b, c))
}

// ───────────────────────── для миксинов ─────────────────────────

/// Ход игрока `m` (мир, за тик) с учётом всех тел; ступни в `pos`. Каждое близкое тело
/// по очереди ограничивает ход в своей системе координат (`walk::collide`).
/// Ход `m` уже ограничен блоками мира (ванильным шагом).
pub fn collide_bodies(pos: [f64; 3], m: [f64; 3], max_step: f64, on_ground: bool) -> [f64; 3] {
    collide_bodies_hit(pos, m, max_step, on_ground).0
}

/// То же, и что тела сделали с ходом.
pub fn collide_bodies_hit(pos: [f64; 3], m: [f64; 3], max_step: f64, on_ground: bool) -> ([f64; 3], walk::Hit) {
    let (m, hit, _) = collide_bodies_push(pos, m, max_step, on_ground);
    (m, hit)
}

/// То же и ход стены тела, толкнувшей игрока.
fn collide_bodies_push(pos: [f64; 3], m: [f64; 3], max_step: f64, on_ground: bool) -> ([f64; 3], walk::Hit, DVec3) {
    let mut push = DVec3::ZERO;
    let mut hit = walk::Hit::default();
    let feet = DVec3::from_array(pos);
    let mut m = DVec3::from_array(m);
    let reach = m.length() + max_step.max(0.0) + 1.0;
    let lo = feet - DVec3::new(walk::HALF + reach, reach, walk::HALF + reach);
    let hi = feet + DVec3::new(walk::HALF + reach, walk::HEIGHT + reach, walk::HALF + reach);
    with(|st| {
        for (id, b) in &st.bodies {
            let Some(pose) = &b.pose else { continue };
            let (blo, bhi) = b.shape.world_aabb(pose);
            let (plo, phi) = b.prev_frame.map_or((blo, bhi), |p| b.shape.world_aabb(&p));
            let (blo, bhi) = (blo.min(plo), bhi.max(phi));
            if bhi.x < lo.x || blo.x > hi.x || bhi.y < lo.y || blo.y > hi.y || bhi.z < lo.z || blo.z > hi.z {
                continue;
            }
            // Тело, сдвинувшееся с прошлого тика, проходится подшагами (Sable: 8 подшагов для
            // своего игрока): поза тела и ход игрока идут вместе маленькими долями, и стена,
            // въехавшая в игрока за тик, выталкивает его в свою сторону, а не насквозь.
            // Тело, на котором игрок стоит, уже перенесло его в новую позу — без подшагов.
            let moved = b.prev_frame.filter(|p| p != pose && !st.riding.contains(id));
            let Some(from) = moved else {
                let (r, h) = walk::collide_hit(&b.shape, pose, feet, m, max_step, on_ground);
                m = r;
                hit = hit.or(h);
                continue;
            };
            let (r, h) = collide_substeps(&b.shape, &from, pose, feet, m, max_step, on_ground);
            if h.horizontal {
                push = pushed(r - m, crate::shape::carry_point(&from, pose, feet) - feet).unwrap_or(push);
            }
            m = r;
            hit = hit.or(h);
        }
    });
    (m.to_array(), hit, push)
}

/// Ход стены, вытолкнувшей игрока на `out`, вдоль этого толчка; `body` — ход точки тела у игрока.
/// `None` — игрок сам упёрся в стену, а она от него уходит или стоит.
fn pushed(out: DVec3, body: DVec3) -> Option<DVec3> {
    let n = DVec3::new(out.x, 0.0, out.z).normalize_or_zero();
    let speed = body.dot(n);
    (speed > 1e-4).then_some(n * speed)
}

/// Подшаги столкновения с телом, сдвинувшимся из `from` в `to` за этот тик.
fn collide_substeps(shape: &crate::shape::BodyShape, from: &BodyPose, to: &BodyPose, feet: DVec3, m: DVec3, max_step: f64, on_ground: bool) -> (DVec3, walk::Hit) {
    const SUBSTEPS: usize = 8;
    let mut hit = walk::Hit::default();
    let mut p = feet;
    let mut total = DVec3::ZERO;
    let step = m / SUBSTEPS as f64;
    for i in 1..=SUBSTEPS {
        let t = i as f64 / SUBSTEPS as f64;
        let rotation = from.rotation.slerp(to.rotation, t).normalize();
        let com = from.com_world().lerp(to.com_world(), t);
        let pose = BodyPose { origin: com - rotation * to.com_local, rotation, com_local: to.com_local };
        let (r, h) = walk::collide_hit(shape, &pose, p, step, max_step, on_ground || hit.ground);
        p += r;
        total += r;
        hit = hit.or(h);
    }
    if !hit.vertical && !hit.horizontal && !hit.ground && (total - m).length_squared() < 1e-18 {
        return (m, hit);
    }
    (total, hit)
}

/// Начало тика выброшенных предметов на клиенте (миксин в `tick_items`): клиент сам
/// ведёт их полёт между поправками сервера и тел не видит, поэтому каждый предмет
/// получает ту же скорость, что ему дал бы сервер (`walk::item_velocity`).
pub fn items_tick_begin() {
    with(|st| {
        for b in st.bodies.values_mut() {
            let Some(cur) = b.pose else {
                b.item_poses = None;
                continue;
            };
            let prev = b.item_seen[1].unwrap_or(cur);
            let older = b.item_seen[0].unwrap_or(prev);
            b.item_poses = Some((older, prev, cur));
            b.item_seen = [b.item_seen[1], Some(cur)];
        }
    });
}

/// Скорость предмета в `p` со скоростью `v` с учётом тел (None — тела рядом нет).
pub fn item_velocity(p: [f64; 3], v: [f64; 3]) -> Option<[f64; 3]> {
    let p = DVec3::from_array(p);
    with(|st| {
        let mut near = Vec::new();
        for b in st.bodies.values() {
            let Some((older, prev, cur)) = &b.item_poses else { continue };
            let (lo, hi) = b.shape.world_aabb(cur);
            let (lo2, hi2) = b.shape.world_aabb(prev);
            let (lo, hi) = (lo.min(lo2) - 1.5, hi.max(hi2) + 1.5);
            if p.cmpge(lo).all() && p.cmple(hi).all() {
                near.push((&b.shape, older, prev, cur));
            }
        }
        if near.is_empty() {
            return None;
        }
        walk::item_velocity(&near, p, DVec3::from_array(v), walk::ITEM, 0.04).map(|v| v.to_array())
    })
}

/// Поправка ванильного шага игрока телами.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MoveFix {
    pub position: [f64; 3],
    pub velocity: [f64; 3],
    pub on_ground: bool,
}

/// После ванильного шага игрока (миксин в `tick_local_player_body`): ваниль тел не видит,
/// поэтому её ход `before → after` (уже ограниченный блоками мира) пересчитывается с телами
/// (`collide_bodies`). Что тело изменило по вертикали — гасит вертикальную скорость, как
/// ванильное столкновение, и, если ход шёл вниз, ставит игрока на землю; что остановило по
/// горизонтали — гасит горизонтальную.
/// None — тела хода не меняют.
/// Трение шага по земле у ванили (скользкость 0.6 × 0.91): скорость после шага — это
/// намеренный ход, умноженный на него.
const GROUND_FRICTION: f64 = 0.6 * 0.91;
/// Зазор под ступнями стоящего на теле игрока: после столкновения он касается тела вплотную.
const HELD_GAP: f64 = 1e-3;
/// Вертикальный хвост поправки повёрнутым телом, который у стоящего на полу мира — шум.
const MAX_TAIL: f64 = 1e-4;

/// Может ли игрок, сдвинувшись на (dx, dz), упасть с тел (под ним в пределах `step` нет тела).
fn can_fall_off(feet: DVec3, dx: f64, dz: f64, step: f64) -> bool {
    let p = feet + DVec3::new(dx, 0.0, dz);
    with(|st| !st.bodies.values().any(|b| b.pose.as_ref().is_some_and(|pose| walk::rests_on(&b.shape, pose, p, step))))
}

/// Ванильное «не сойти с края» на Shift, но по телам: уменьшать ход шагами по 0.05, пока
/// под игроком не окажется тело.
fn back_off_bodies(feet: DVec3, m: DVec3, step: f64) -> DVec3 {
    let (mut x, mut z) = (m.x, m.z);
    let (dx, dz) = (x.signum() * 0.05, z.signum() * 0.05);
    while x != 0.0 && can_fall_off(feet, x, 0.0, step) {
        if x.abs() <= 0.05 {
            x = 0.0;
            break;
        }
        x -= dx;
    }
    while z != 0.0 && can_fall_off(feet, 0.0, z, step) {
        if z.abs() <= 0.05 {
            z = 0.0;
            break;
        }
        z -= dz;
    }
    while x != 0.0 && z != 0.0 && can_fall_off(feet, x, z, step) {
        x = if x.abs() <= 0.05 { 0.0 } else { x - dx };
        z = if z.abs() <= 0.05 { 0.0 } else { z - dz };
    }
    DVec3::new(x, m.y, z)
}

pub fn after_move(before: [f64; 3], before_on_ground: bool, after: [f64; 3], velocity: [f64; 3], on_ground: bool, max_step: f64) -> Option<MoveFix> {
    after_move_sneak(before, before_on_ground, after, velocity, on_ground, max_step, false)
}

/// То же для летящего в творческом режиме: он упирается в тела, как в блоки мира, но ни на чём не
/// стоит и на ступеньки не поднимается. Вертикальную скорость полёта ваниль уже погасила (×0.6), и
/// вычитать из неё ход тика нельзя: игрока, спускающегося на палубу, подбрасывало бы.
pub fn after_move_flying(before: [f64; 3], after: [f64; 3], velocity: [f64; 3]) -> Option<MoveFix> {
    let mut fix = after_move_sneak(before, false, after, velocity, false, 0.0, false)?;
    let (went, wanted) = (fix.position[1] - before[1], after[1] - before[1]);
    fix.velocity[1] = if (went - wanted).abs() > 1e-5 { 0.0 } else { velocity[1] };
    with(|st| st.push = DVec3::ZERO);
    Some(fix)
}

/// То же; `sneaking` — игрок на Shift. Ваниль на Shift не даёт сойти с края, но тел не
/// видит: под стоящим на теле игроком для неё пустота, и она обнуляет весь шаг. Тогда
/// намеренный ход восстанавливается из скорости, а край проверяется по телам.
pub fn after_move_sneak(before: [f64; 3], before_on_ground: bool, after: [f64; 3], velocity: [f64; 3], on_ground: bool, max_step: f64, sneaking: bool) -> Option<MoveFix> {
    let b = DVec3::from_array(before);
    let mut m = DVec3::from_array(after) - b;
    if sneaking && before_on_ground && m.y <= 0.0 && !can_fall_off(b, 0.0, 0.0, 0.1) {
        let want = DVec3::new(velocity[0] / GROUND_FRICTION, m.y, velocity[2] / GROUND_FRICTION);
        if want.x * want.x + want.z * want.z > m.x * m.x + m.z * m.z + 1e-9 {
            m = back_off_bodies(b, want, max_step.max(0.0));
        }
    }
    let (r, hit, push) = collide_bodies_push(before, m.to_array(), max_step, before_on_ground);
    with(|st| st.push = push);
    let mut r = DVec3::from_array(r);
    let mut hit = hit;
    // Стоящий на земле мира игрок упёрся в стену или нижний край наклонённого тела. Шаг
    // обрезается в сетке тела, а там «горизонталь» наклонена: обрезанный шаг тянул игрока в
    // пол или приподнимал. Ваниль тут же возвращала его, и у стены игрока трясло. Тело,
    // на котором игрок не стоит, не меняет его вертикальный ход: горизонтальный ход
    // укорачивается до касания.
    // По той же причине тело не опускает ниже пола мира игрока, которого ваниль на нём
    // держит (тело просело в землю, его поверхность ниже пола).
    if on_ground && (r.y < m.y - 1e-6 || (!hit.ground && !hit.vertical && (r.y - m.y).abs() > 1e-6)) {
        if let Some((fixed, h)) = keep_vertical(before, m, r) {
            r = fixed;
            hit = h;
        }
    }
    // Поправка в кадре слегка повёрнутого тела (выталкивание вбок) даёт в мире вертикальный
    // хвост порядка 1e-7: игрок, стоящий на полу мира, оказывался чуть ниже пола, ваниль
    // переставала видеть под ним блок, он падал и его выталкивало обратно — тряска. Тело,
    // на котором он не стоит и в которое не упёрся по вертикали, его высоту не меняет.
    // Так же у стены и угла повёрнутого тела, когда оно задело ход и по вертикали кадра
    // (выталкивание у угла): хвост меньше 1e-4 — шум поворота, а не подъём на тело. Ниже пола
    // глубже 1e-7 ваниль пол уже не видит — игрок проваливался, его возвращало, и так по кругу.
    if on_ground && (r.y - m.y).abs() <= MAX_TAIL {
        r.y = m.y;
    }
    if r == m && !hit.vertical && b + r == DVec3::from_array(after) {
        return None;
    }
    let mut v = velocity;
    let ground = on_ground || hit.ground;
    // Только настоящий удар вдоль вертикали тела гасит вертикальную скорость: прыжок с
    // наклонённого тела меняет мировой ход (поворот), но не упирается ни во что.
    if hit.vertical {
        // Ваниль при вертикальном столкновении обнуляет скорость до гравитации и сопротивления
        // воздуха (×0.98), а ход за тик и есть та скорость: убрать её вклад.
        v[1] -= 0.98 * m.y;
    }
    if hit.horizontal && (r.x - m.x).abs() > 1e-5 {
        v[0] = 0.0;
    }
    if hit.horizontal && (r.z - m.z).abs() > 1e-5 {
        v[2] = 0.0;
    }
    Some(MoveFix { position: (b + r).to_array(), velocity: v, on_ground: ground })
}

/// Заходит ли игрок, идущий из `from` на `d`, в какое-нибудь тело (по пути, шагами не
/// длиннее 0.05: тонкие блоки не проскочить).
fn path_enters_bodies(from: DVec3, d: DVec3) -> bool {
    let n = ((d.length() / 0.05).ceil() as usize).max(1);
    with(|st| {
        st.bodies.values().any(|b| {
            let Some(pose) = &b.pose else { return false };
            (1..=n).any(|i| walk::overlaps(&b.shape, pose, from + d * (i as f64 / n as f64)))
        })
    })
}

/// Ход для игрока, которого держит пол мира: с ванильной вертикалью `m.y` (тело его не
/// тянет ни в пол, ни вверх). Сам ванильный ход `m`, если он в тело не заходит; иначе ход
/// обычной поправки `r` (со скольжением вдоль стены) с ванильной вертикалью; иначе самая
/// длинная доля этого хода, которая в тело не заходит. None — заходит и стоя на месте
/// (тело само давит на игрока): тогда остаётся обычная поправка.
fn keep_vertical(before: [f64; 3], m: DVec3, r: DVec3) -> Option<(DVec3, walk::Hit)> {
    let from = DVec3::from_array(before);
    if !path_enters_bodies(from, m) {
        return Some((m, walk::Hit::default()));
    }
    let wall = walk::Hit { horizontal: true, ..Default::default() };
    let slide = DVec3::new(r.x, m.y, r.z);
    if !path_enters_bodies(from, slide) {
        return Some((slide, wall));
    }
    let still = DVec3::new(0.0, m.y, 0.0);
    if path_enters_bodies(from, still) {
        return None;
    }
    let (mut lo, mut hi) = (0.0f64, 1.0f64);
    for _ in 0..14 {
        let mid = (lo + hi) * 0.5;
        if path_enters_bodies(from, DVec3::new(r.x * mid, m.y, r.z * mid)) {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    Some((DVec3::new(r.x * lo, m.y, r.z * lo), wall))
}

/// Тик игрока, до его движения (миксин в `tick_local_player_body`).
///
/// Перенос: если игрок стоял на теле, которое с тех пор сдвинулось, точка ступней,
/// связанная с телом, переходит в его новую позу; вертикальный поворот тела поворачивает
/// и взгляд. Возвращает новую позицию ступней, если она изменилась. Сдвиг запоминается,
/// чтобы отрисовка шла плавно (`take_carry_delta`).
pub fn carry(pos: [f64; 3], _vel: [f64; 3], on_ground: bool, flying: bool) -> Option<[f64; 3]> {
    let p0 = DVec3::from_array(pos);
    with(|st| {
        advance_poses(st);
        let mut moved: Option<(DVec3, f64, u32)> = None;
        let mut best_rise = f64::MIN;
        let mut supported = false;
        let mut riding = Vec::new();
        for (id, b) in &st.bodies {
            let (Some(from), Some(to)) = (&b.consumed, &b.pose) else { continue };
            if flying || !walk::rests_on(&b.shape, from, p0, 0.08) {
                continue;
            }
            // Стоящего на земле игрока, под которым тело ниже ступней (тело просело ниже
            // пола мира рядом), держит пол мира, а не тело: прошлым тиком тело его ставило
            // бы вплотную. Иначе каждое дрожание тела двигало и поворачивало игрока на полу.
            if on_ground && !walk::rests_on(&b.shape, from, p0, HELD_GAP) {
                continue;
            }
            supported = true;
            riding.push(*id);
            if from == to {
                continue;
            }
            let np = crate::shape::carry_point(from, to, p0);
            if np.y - p0.y > best_rise {
                best_rise = np.y - p0.y;
                moved = Some((np, crate::shape::yaw_delta(from, to), b.steps));
            }
        }
        let run_over = (on_ground && !supported && !flying).then(|| run_over_by(st, p0)).flatten();
        if run_over.is_some() && st.run_over.is_none() {
            st.run_over_send = run_over.map(|id| (id, _vel));
        }
        st.run_over = run_over;
        for b in st.bodies.values_mut() {
            b.consumed = b.pose;
        }
        st.riding = riding;
        let was = st.following;
        st.following = supported;
        st.before = Some((p0.to_array(), on_ground));
        if supported {
            st.inherit = DVec3::ZERO;
        } else if was && !flying {
            // Сошёл с тела: дальше летит с его ходом (Sable `inheritedMotion`).
            st.inherit = st.last_carry;
        }
        if flying {
            st.inherit = DVec3::ZERO;
        }
        // Поза опоздала — тело не остановилось: ход прошлых тиков ещё в силе, и прыжок именно в
        // этот тик не оставит игрока висеть на месте. Стоящее тело поз не шлёт.
        st.carry_age += 1;
        if !supported || st.carry_age > LATE_POSES {
            st.last_carry = DVec3::ZERO;
        }
        st.standing_frame = None;
        let (p, yaw, steps) = moved?;
        st.yaw += yaw;
        let d = p - p0;
        // Догоняя, тело проходит за тик несколько поз; его ход — один шаг.
        st.last_carry = d / f64::from(steps.max(1));
        st.carry_age = 0;
        if d.length_squared() < 1e-14 {
            return None;
        }
        if let [id] = st.riding.as_slice() { st.standing_frame = Some((*id, p0, p)); }
        st.carried = d.to_array();
        st.before = Some((p.to_array(), on_ground));
        Some(p.to_array())
    })
}

/// Столько тиков без позы сервера тело под игроком считается движущимся по-прежнему.
const LATE_POSES: u32 = 3;

/// Вагон, который за этот тик наехал на игрока, стоящего на земле мира
/// (`ContraptionCollider.handleDamageFromTrain`, сторона клиента).
fn run_over_by(st: &ClientState, feet: DVec3) -> Option<u64> {
    st.bodies.iter().filter(|(_, b)| b.train).find_map(|(id, b)| {
        let (from, to) = (b.consumed.as_ref()?, b.pose.as_ref()?);
        ((to.origin - from.origin).length() > crate::railway::train::roadkill::MIN_SPEED && walk::overlaps(&b.shape, to, feet)).then_some(*id)
    })
}

/// Сообщить серверу о наезде (`TrainCollisionPacket`).
pub(crate) fn send_run_over(host: &mut dyn mod_api::ClientHost) {
    let Some((body, v)) = with(|st| st.run_over_send.take()) else { return };
    if let Some(p) = crate::railway::train::roadkill::PACKET.get() {
        let _ = p.send(host, &crate::railway::train::roadkill::Message { body: body as i64, x: v[0], y: v[1], z: v[2] });
    }
}

/// Поза тела на этот тик клиента: последняя пришедшая с сервера. Применяется тиком клиента
/// (а не по приходу пакета), и тело рисуется по ней же (`frame_pose`), что и перенос игрока:
/// камера и тело под ней не расходятся. (Предсказывать шаг, когда пакет опоздал, нельзя:
/// остановившееся тело поз не шлёт, и оно качалось туда-обратно.)
fn advance_poses(st: &mut ClientState) {
    st.tick += 1;
    expire_predictions(st);
    let now = st.tick;
    for b in st.bodies.values_mut() {
        b.prev_frame = b.pose;
        b.steps = 0;
        // Как буфер интерполяции Sable: тело показывается на тик позже, чем пришла поза,
        // зато пропущенный или опоздавший пакет не останавливает его на тик (поза в запасе
        // уже есть). Одна поза за тик; запас больше одной — догнать, пропустив лишние (задержка
        // не копится); последняя поза остановившегося тела показывается через тик.
        if b.queue.len() >= 2 {
            b.jitter = 100; // два пакета за тик: прошлый опоздал
        }
        b.jitter = b.jitter.saturating_sub(1);
        let (hold, ready) = if b.jitter > 0 { (2, b.queue.len() >= 2 || b.queue.front().is_some_and(|(_, at)| now >= at + 2)) } else { (1, true) };
        if ready {
            if let Some((p, _)) = b.queue.pop_front() {
                b.raw = Some(p);
                b.steps += 1;
            }
        }
        while b.queue.len() > hold {
            b.raw = b.queue.pop_front().map(|(p, _)| p);
            b.steps += 1;
        }
        b.pose = b.raw.map(|p| moved(p, b.shift));
    }
}

fn moved(p: BodyPose, by: DVec3) -> BodyPose {
    BodyPose { origin: p.origin + by, ..p }
}

/// Постройка в Create — пассажир вагонетки и сидит на ней точно. Вагонетку же сглаживает игра,
/// тело — мы, и тело уезжало вперёд: сдвинуть постройку (и её части) к видимой вагонетке.
/// Загрузка — тела (первое — сама постройка), опорная точка в её сетке, место вагонетки.
pub(crate) fn align_to_carts(loads: &[(Vec<u64>, DVec3, DVec3)]) {
    with(|st| {
        let mut shifts: HashMap<u64, DVec3> = HashMap::new();
        for (bodies, anchor, at) in loads {
            let Some(raw) = bodies.first().and_then(|b| st.bodies.get(b)?.raw) else { continue };
            let by = *at - raw.to_world(*anchor);
            if by.length() < 2.0 {
                shifts.extend(bodies.iter().map(|b| (*b, by)));
            }
        }
        for (id, b) in &mut st.bodies {
            let by = shifts.get(id).copied().unwrap_or(DVec3::ZERO);
            if by != b.shift {
                b.shift = by;
                b.pose = b.raw.map(|p| moved(p, by));
            }
        }
    });
}

/// Поза тела в кадре: между прошлым и этим тиком клиента на долю `partial` — та же
/// интерполяция, что у перенесённого телом игрока, так что камера и тело не расходятся.
fn frame_pose_of(b: &ClientBody, partial: f64) -> Option<BodyPose> {
    let to = b.pose?;
    let Some(from) = b.prev_frame else { return Some(to) };
    let t = partial.clamp(0.0, 1.0);
    let rotation = from.rotation.slerp(to.rotation, t).normalize();
    let com = from.com_world().lerp(to.com_world(), t);
    Some(BodyPose { origin: com - rotation * to.com_local, rotation, com_local: to.com_local })
}

/// Preserve the same two pose samples as the moving mesh. The engine
/// subtracts the player's riding attachment vertically, after transforming
/// the marker. It must not be rotated as part of the seat offset.
pub fn rider_samples(anchor: u32, offset: f64) -> Option<[[f64; 3]; 2]> {
    with(|st| Some([
        seated_frame_in(st, anchor, offset, 0.)?,
        seated_frame_in(st, anchor, offset, 1.)?,
    ]))
}

/// Feet of the local, actually mounted player at the same phase as the rendered seat
/// mesh. For rotating platforms lerping the world-space tick endpoints cuts a chord.
/// Keep the marker height in body axes, and the player's own attachment in world Y.
fn seated_frame_in(st: &ClientState, anchor: u32, offset: f64, partial: f64) -> Option<[f64; 3]> {
    if !offset.is_finite() || !partial.is_finite() { return None; }
    let seat = st.seat.filter(|s| s.anchor == i64::from(anchor))?;
    let id = u64::try_from(seat.body).ok()?;
    let cell = IVec3::new(seat.x, seat.y, seat.z);
    let look = st.looks.get(&id)?.get(&cell)?;
    if !crate::seat::is_seat(crate::kinetics::block_of(&look.state)) { return None; }
    let t = partial.clamp(0., 1.);
    let frame = frame_pose_of(st.bodies.get(&id)?, t)?;
    let local = cell.as_dvec3() + look.shift(st.tick, t) + DVec3::new(0.5, 0.35 + 1./16., 0.5);
    Some((frame.to_world(local) - DVec3::Y * offset).to_array())
}

pub fn seated_render_feet(anchor: u32, offset: f64, world_alpha: f64) -> Option<[f64; 3]> {
    with(|st| seated_frame_in(st, anchor, offset, world_alpha))
}

/// Стоит ли игрок на этом теле.
pub fn rides(body: u64) -> bool {
    with(|st| st.riding.contains(&body))
}

/// Render-only camera-origin adjustment for the F5 avatar standing still on a single
/// rigid deck. Subtracting this from the rendered position replaces the stock world-space
/// chord with the platform mesh's actual frame. No player, camera or physics state is edited.
pub fn standing_model_camera_delta(old: [f64; 3], now: [f64; 3], player_alpha: f64, world_alpha: f64) -> Option<[f64; 3]> {
    if !player_alpha.is_finite() || !world_alpha.is_finite() { return None; }
    with(|st| {
        let (id, foot0, foot1) = st.standing_frame?;
        let (old, now) = (DVec3::from_array(old), DVec3::from_array(now));
        // Voluntary walking, collision correction, teleports and stale snapshots belong to vanilla.
        if !old.is_finite() || !now.is_finite()
            || old.distance_squared(foot0) > 1e-12 || now.distance_squared(foot1) > 1e-12 { return None; }
        let body = st.bodies.get(&id)?;
        let (prev, cur) = (body.prev_frame?, body.pose?);
        let point = prev.to_local(foot0);
        if cur.to_world(point).distance_squared(foot1) > 1e-12 { return None; }
        let arc = frame_pose_of(body, world_alpha)?.to_world(point);
        let linear = old.lerp(now, player_alpha.clamp(0., 1.));
        Some((linear - arc).to_array())
    })
}

pub fn pose_delta_for_animation() -> [f64; 3] {
    with(|st| st.last_carry.to_array())
}

/// Тела со своими участками: поза, начало участка и границы клеток (включительно).
pub(crate) fn plotted() -> Vec<(u64, BodyPose, IVec3, [IVec3; 2])> {
    let bodies: Vec<_> = with(|st| {
        st.bodies.iter().filter_map(|(id, b)| {
            let first = *b.outline.keys().next().or_else(|| b.shape.cells.keys().next())?;
            let (lo, hi) = b.outline.keys().chain(b.shape.cells.keys()).fold((first, first), |(lo, hi), c| (lo.min(*c), hi.max(*c)));
            Some((*id, b.pose?, [lo, hi]))
        }).collect()
    });
    bodies.into_iter().filter_map(|(id, pose, cells)| Some((id, pose, crate::kinetics::client_plot(id)?, cells))).collect()
}

/// Клетка участка, на сиденье в которой сидит местный игрок.
pub(crate) fn seat_cell() -> Option<IVec3> {
    let seat = with(|st| st.seat)?;
    Some(crate::kinetics::client_plot(u64::try_from(seat.body).ok()?)? + IVec3::new(seat.x, seat.y, seat.z))
}

pub fn frame_pose(id: u64, partial: f64) -> Option<BodyPose> {
    with(|st| st.bodies.get(&id).and_then(|b| frame_pose_of(b, partial)))
}

pub(crate) fn rail_model_cells(id:u64)->Vec<(IVec3,Arc<str>)>{
 with(|st|st.looks.get(&id).into_iter().flatten().filter(|(_,v)| { let id=crate::kinetics::block_of(&v.state); crate::sliding_doors::is_door(id) || id==crate::railway::train::controls::ID }).map(|(&p,v)|(p,v.state.clone())).collect())
}

/// Блок тела, который display рисует с центром `p` (мир) и поворотом `q`: где он в кадре по
/// позе клиента — центр (мир) и поворот (xyzw). `None` — это не блок тела.
pub fn body_block_frame(p: [f64; 3], partial: f64) -> Option<([f64; 3], [f64; 4])> {
    // Блок рисует миксин отрисовки тел: место уже посчитано по позе кадра.
    if let Some((body, _, corner)) = DRAWING.with(|d| d.get()) {
        return with(|st| {
            let f = frame_pose_of(st.bodies.get(&body)?, partial)?;
            let q = f.rotation;
            Some(((corner + q * DVec3::splat(0.5)).to_array(), [q.x, q.y, q.z, q.w]))
        });
    }
    let p = DVec3::from_array(p);
    with(|st| {
        for b in st.bodies.values() {
            let Some(pose) = &b.pose else { continue };
            // Display отстаёт от клиентской позы не больше чем на шаг: ищем с запасом.
            let l = pose.to_local(p) - 0.5;
            let c = l.round();
            let cell = c.as_ivec3();
            if (l - c).length_squared() >= 0.2 || !(b.outline.contains_key(&cell) || b.shape.cells.contains_key(&cell)) {
                continue;
            }
            let f = frame_pose_of(b, partial)?;
            let q = f.rotation;
            return Some((f.to_world(c + 0.5).to_array(), [q.x, q.y, q.z, q.w]));
        }
        None
    })
}


/// Позиция и «на земле» игрока перед ванильным шагом этого тика (после переноса), со сбросом.
pub fn take_before() -> Option<([f64; 3], bool)> {
    with(|st| st.before.take())
}

/// Унаследованный от тела ход, который надо прибавить к скорости игрока перед его шагом
/// (миксин carry). Ваниль сама проведёт его через столкновения с миром.
pub fn inherit_pre() -> Option<[f64; 3]> {
    with(|st| {
        st.inherit_added = st.inherit;
        (st.inherit != DVec3::ZERO).then(|| st.inherit.to_array())
    })
}

/// После шага игрока (миксин after_move): убрать из скорости затухший с ней унаследованный
/// ход — он затухает сам, медленнее ванильного сопротивления воздуха (как в Sable: ×0.99 за
/// тик в воздухе, на земле горизонталь ×0.7 и вертикаль 0, упёрся в стену — ×0.8).
pub fn inherit_post(velocity: [f64; 3], was_on_ground: bool, on_ground: bool, wall: bool) -> Option<[f64; 3]> {
    with(|st| {
        let added = std::mem::take(&mut st.inherit_added);
        let push = std::mem::take(&mut st.push);
        if added == DVec3::ZERO {
            // Толкнула стена постройки: игрок летит с её ходом и дальше.
            if push != DVec3::ZERO {
                st.inherit = push;
            }
            return None;
        }
        // Ванильное затухание скорости за тик: по горизонтали 0.91 в воздухе (на земле —
        // ещё и скользкость блока, обычно 0.6), по вертикали 0.98. Земля — та, что была до шага:
        // в тик посадки скорость гаснет ещё как в воздухе.
        let h = if was_on_ground { 0.546 } else { 0.91 };
        let mut v = DVec3::from_array(velocity) - added * DVec3::new(h, 0.98, h);
        // Удар уже обнулил ход по этой оси, вместе с унаследованным: вычесть его ещё раз —
        // отбросить игрока назад, а при посадке подкинуть.
        for k in [0, 2] {
            if velocity[k] == 0.0 {
                v[k] = 0.0;
            }
        }
        if on_ground {
            v.y = velocity[1];
        }
        let mut i = st.inherit * 0.99;
        if on_ground {
            i.x *= 0.7;
            i.z *= 0.7;
            i.y = 0.0;
        }
        if wall {
            i.x *= 0.8;
            i.z *= 0.8;
            i.y *= 0.6;
        }
        if i.length_squared() < 1e-7 {
            i = DVec3::ZERO;
        }
        st.inherit = if push == DVec3::ZERO { i } else { DVec3::new(push.x, i.y, push.z) };
        Some(v.to_array())
    })
}

/// Стоит ли игрок на теле: тогда не копится высота падения.
pub fn following() -> bool {
    with(|st| st.following)
}

/// Сдвиг последнего переноса, со сбросом.
pub fn take_carry_delta() -> [f64; 3] {
    with(|st| std::mem::take(&mut st.carried))
}

/// Игрока сдвинуло ещё чем-то до его шага (ремень): сдвиг тоже сглаживается при отрисовке,
/// а позиция «до шага» сдвигается вместе с ним.
pub fn add_shift(d: [f64; 3]) {
    with(|st| {
        for i in 0..3 {
            st.carried[i] += d[i];
        }
        if let Some((b, _)) = st.before.as_mut() {
            for i in 0..3 {
                b[i] += d[i];
            }
        }
    })
}

/// Добавить поворот взгляда (градусы), применяется со следующим переносом.
pub fn add_yaw(d: f64) {
    with(|st| st.yaw += d);
}

/// Накопленный переносом поворот взгляда (градусы), со сбросом.
pub fn take_yaw() -> f64 {
    with(|st| std::mem::take(&mut st.yaw))
}

/// Тик клиента: поворот взгляда этого тика встаёт в очередь кадров (за следующий тик, как
/// и тело, которое display-сущности рисуют с интерполяцией в тик). Возвращает остаток
/// прошлого тика, который кадры не успели применить: его — сразу.
pub fn begin_turn() -> [f64; 2] {
    with(|st| {
        let rest = std::mem::take(&mut st.turn_left);
        let new = std::mem::take(&mut st.yaw);
        st.turn_left = new;
        st.turn_rate = new;
        let rest_pitch = std::mem::take(&mut st.pitch_left);
        let new = std::mem::take(&mut st.pitch);
        st.pitch_left = new;
        st.pitch_rate = new;
        [rest, rest_pitch]
    })
}

/// Взгляд сидящего поворачивается вместе с постройкой (`ContraptionPlayerPassengerRotation`),
/// а в вагоне ещё и наклоняется на уклоне. `look` — куда игрок смотрит (градусы). Звать после `carry`.
pub fn seat_turn(look: f64) {
    if !cfg::ROTATE_WHEN_SEATED.get() {
        return;
    }
    with(|st| {
        let Some(b) = st.seat.and_then(|s| u64::try_from(s.body).ok()).and_then(|id| st.bodies.get(&id)) else { return };
        let (Some(from), Some(to)) = (b.prev_frame, b.pose) else { return };
        let (yaw, pitch) = (crate::shape::yaw_delta(&from, &to), if b.train { slope_turn(from.rotation, to.rotation, look) } else { 0.0 });
        st.yaw += yaw;
        st.pitch += pitch;
    })
}

/// Насколько наклонить взгляд `look` (градусы), когда вагон повернулся из `from` в `to`: вперёд и
/// назад — вместе с вагоном, вбок — никак.
fn slope_turn(from: DQuat, to: DQuat, look: f64) -> f64 {
    let rise = |q: DQuat, a: DVec3| (q * a).y.clamp(-1.0, 1.0).asin();
    // Вагон не кренится: наклоняется только ось, вдоль которой он едет.
    let (axis, up) = [DVec3::X, DVec3::Z].map(|a| (a, rise(to, a) - rise(from, a))).into_iter().max_by(|a, b| a.1.abs().total_cmp(&b.1.abs())).unwrap_or((DVec3::X, 0.0));
    let ahead = to * axis;
    let flat = DVec3::new(ahead.x, 0.0, ahead.z).normalize_or_zero();
    let look = look.to_radians();
    let along = DVec3::new(-look.sin(), 0.0, look.cos()).dot(flat).clamp(-1.0, 1.0).acos().to_degrees();
    match along {
        a if a > 120.0 => up.to_degrees(),
        a if a > 60.0 => 0.0,
        _ => -up.to_degrees(),
    }
}

/// Кадр: доля поворота взгляда за `frame_ticks` тиков (градусы).
pub fn frame_turn(frame_ticks: f64) -> [f64; 2] {
    with(|st| {
        let part = |left: &mut f64, rate: f64| {
            if *left == 0.0 {
                return 0.0;
            }
            let step = rate * frame_ticks.clamp(0.0, 1.0);
            let step = if step.abs() >= left.abs() || step.signum() != left.signum() { *left } else { step };
            *left -= step;
            step
        };
        [part(&mut st.turn_left, st.turn_rate), part(&mut st.pitch_left, st.pitch_rate)]
    })
}

/// Выбор цели прицелом (Game::pick): глаза `origin`, направление `dir`, досягаемость
/// `reach`, расстояние до ванильной цели `vanilla` (None — промах). Истина — тело ближе,
/// и ванильную цель надо отбросить.
pub fn pick_blocked(origin: [f64; 3], dir: [f64; 3], reach: f64, vanilla: Option<f64>) -> bool {
    pick_blocked_at(origin, dir, reach, vanilla, f64::from(crate::look::camera().1))
}

/// Глаза в кадре. Игра отдаёт глаза на конец тика, а тело под прицелом берётся там, где оно
/// нарисовано, — на доле `partial` между тиками. На летящей постройке эти моменты расходились
/// до целого хода за тик: рамку игрок видел на рукоятке, а луч у её края уходил мимо.
/// `position` и `previous` — ступни на конец и на начало тика.
pub fn frame_eye(eye: [f64; 3], position: [f64; 3], previous: [f64; 3], partial: f64) -> [f64; 3] {
    let back = 1.0 - partial.clamp(0.0, 1.0);
    std::array::from_fn(|i| eye[i] + (previous[i] - position[i]) * back)
}

/// `pick_blocked` для кадра на доле `partial`; `origin` — глаза в том же кадре (`frame_eye`).
pub fn pick_blocked_at(origin: [f64; 3], dir: [f64; 3], reach: f64, vanilla: Option<f64>, partial: f64) -> bool {
    let o = DVec3::from_array(origin);
    let d = DVec3::from_array(dir).normalize_or_zero();
    with(|st| {
        st.aim = Some((o, d, reach));
        let max = vanilla.unwrap_or(reach).min(reach);
        let mut best: Option<AimHit> = None;
        // Луч — по позе тела в кадре (между прошлым и этим тиком), то есть по тому, что
        // игрок видит. По последней позе сервера движущееся тело стоит на долю тика впереди
        // своей картинки, и прицел попадал в соседнюю клетку: блок ставился не туда.
        for (id, b) in &st.bodies {
            let Some(pose) = frame_pose_of(b, partial) else { continue };
            let pose = &pose;
            let (lo, hi) = b.shape.world_aabb(pose);
            if !ray_box(o, d, lo, hi, max) {
                continue;
            }
            let hit = if b.outline.is_empty() { b.shape.raycast(pose, o, d, max) } else { outline_raycast(&b.outline, pose, o, d, max) };
            if let Some((t, cell, normal)) = hit {
                if best.is_none_or(|h| t < h.distance) {
                    let point = o + d * t;
                    best = Some(AimHit { body: *id, cell, normal, point, local: pose.to_local(point), distance: t });
                }
            }
        }
        st.aimed = best;
        best.is_some()
    })
}

/// While Survival's real mining request is in flight, keep sampling the original
/// hit volume for attack alone. Removing its rendered block must not cut short
/// the server's independent progress. A released click, a different target or
/// a closer obstruction immediately ends this continuation.
pub(crate) fn mining_aimed(origin: [f64; 3], dir: [f64; 3], reach: f64, vanilla: Option<f64>) -> Option<AimHit> {
    let o = DVec3::from_array(origin);
    let d = DVec3::from_array(dir).normalize_or_zero();
    let partial = f64::from(crate::look::camera().1);
    with(|st| {
        let pending = (|| {
            let (id, cell) = st.train_mine_pending?;
            let b = st.bodies.get(&id)?;
            if !b.train || !b.train_edits.contains(&cell) { return None; }
            let pr = st.predicted.get(&(id, cell)).filter(|p| !p.placed)?;
            let pose = frame_pose_of(b, partial)?;
            let outline = pr.outline.as_ref()?;
            let limit = vanilla.map_or(reach, |v| reach.min(v-1e-7));
            let (distance, _, normal) = raycast_outlines(std::iter::once((&cell, outline)), &pose, o, d, limit)?;
            if st.aimed.is_some_and(|other| other.distance <= distance) { return None; }
            let point = o + d * distance;
            Some(AimHit { body:id, cell, normal, point, local:pose.to_local(point), distance })
        })();
        if pending.is_none() { st.train_mine_pending = None; }
        pending.or_else(|| st.aimed.filter(|h| vanilla.is_none_or(|v| h.distance < v - 1e-7)))
    })
}

/// Есть ли у тела блок в клетке `cell` (по его форме).
/// Стоит ли в мировой точке `p` центр блока одного из тел (по последней позе сервера,
/// с запасом в полблока на движение между позами). Для освещения display-блоков тел.
pub fn body_block_center(p: [f64; 3]) -> bool {
    let p = DVec3::from_array(p);
    with(|st| {
        st.bodies.values().any(|b| {
            let Some(pose) = &b.pose else { return false };
            let l = pose.to_local(p) - 0.5;
            let c = l.round();
            (l - c).length_squared() < 0.2 && (b.outline.contains_key(&c.as_ivec3()) || b.shape.cells.contains_key(&c.as_ivec3()))
        })
    })
}

pub fn body_has_cell(body: u64, cell: IVec3) -> bool {
    with(|st| st.bodies.get(&body).is_some_and(|b| b.shape.cells.contains_key(&cell)))
}

/// Тело под прицелом (по последнему выбору цели).
pub fn aimed() -> Option<AimHit> {
    with(|st| st.aimed)
}

fn ray_box(o: DVec3, d: DVec3, lo: DVec3, hi: DVec3, max: f64) -> bool {
    let mut t0: f64 = 0.0;
    let mut t1 = max;
    for k in 0..3 {
        if d[k].abs() < 1e-12 {
            if o[k] < lo[k] || o[k] > hi[k] {
                return false;
            }
            continue;
        }
        let a = (lo[k] - o[k]) / d[k];
        let b = (hi[k] - o[k]) / d[k];
        t0 = t0.max(a.min(b));
        t1 = t1.min(a.max(b));
        if t0 > t1 {
            return false;
        }
    }
    true
}

/// Состояние клиента одно на процесс: тесты с ним идут по очереди.
#[cfg(test)]
static SERIAL: Mutex<()> = Mutex::new(());
#[cfg(test)]
fn tests_lock() -> std::sync::MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    include!("client/standing_model_tests.rs");


    #[test]
    fn a_seated_view_tilts_with_the_wagon_only_along_its_way() {
        // Вагон вдоль X задирает нос на 10°.
        let (from, to) = (DQuat::IDENTITY, DQuat::from_rotation_z(10f64.to_radians()));
        assert!((slope_turn(from, to, -90.0) + 10.0).abs() < 1e-6, "вперёд — вверх");
        assert!((slope_turn(from, to, 90.0) - 10.0).abs() < 1e-6, "назад — вниз");
        assert_eq!(slope_turn(from, to, 0.0), 0.0);
    }

    pub(super) fn slab_msg() -> ShapeMsg {
        let mut cells = Vec::new();
        for x in 0..4 {
            for z in 0..4 {
                cells.push(NetCell { train_edit: false, x, y: 0, z, boxes: vec![NetBox { x0: 0.0, y0: 0.0, z0: 0.0, x1: 1.0, y1: 1.0, z1: 1.0 }], outline: vec![] });
            }
        }
        ShapeMsg { train: false, dim: "test".into(), body: 7, cells }
    }

    pub(super) fn pose_msg(x: f64, y: f64) -> PoseMsg {
        PoseMsg { body: 7, ox: x, oy: y, oz: 0.0, qx: 0.0, qy: 0.0, qz: 0.0, qw: 1.0 }
    }

    #[test]
    fn passenger_tracks_rotated_seat_and_releases_on_dismount() {
        let _g = super::tests_lock();
        clear();
        on_shape(slab_msg());
        on_looks(LooksMsg { dim:"test".into(),body:7,full:true,cells:vec![
            NetLook { x:2,y:1,z:0,state:"create:red_seat".into(),sx:0.,sy:0.,sz:0.,age:0 }
        ] });
        let seat = SeatMsg {anchor:123,body:7,x:2,y:1,z:0};
        let send = |seat, poses| on_sync(SyncMsg { dim:"test".into(),seat,train_control:None,reset:false,removed:vec![],poses });
        send(Some(seat),vec![pose_msg(1.,64.)]);
        let mut target = pose_msg(4.,65.);
        target.qy = 0.7071067811865476;
        target.qw = target.qy;
        send(Some(seat),vec![target]);
        carry([0.;3],[0.;3],false,true);
        let samples = rider_samples(123,0.6).unwrap();
        for i in 0..2 {
            let anchor = frame_pose(7,i as f64).unwrap().to_world(DVec3::new(2.5,1.4125,0.5));
            assert!((DVec3::from_array(samples[i])+DVec3::Y*0.6-anchor).length()<1e-9);
        }
        assert_ne!(samples[0],samples[1]);
        assert!(rider_samples(124,0.6).is_none());
        send(None,vec![]);
        assert!(rider_samples(123,0.6).is_none());
    }

    // Compare to the actual drawn cell corner and its rotation (not the
    // implementation's calculated seat endpoints). Includes the frames between ticks.
    #[test]
    fn passenger_render_frame_matches_visible_cell_through_motion_and_release() {
        let _g = tests_lock();
        let cell = [2, 1, 0];
        let look = |state: &str, shift: f32| NetLook { x:cell[0], y:cell[1], z:cell[2], state:state.into(), sx:shift, sy:0., sz:0., age:0 };
        let looks = |state: &str, shift| on_looks(LooksMsg { dim:"test".into(),body:7,full:true,cells:vec![look(state,shift)] });
        let binding = SeatMsg {anchor:123,body:7,x:2,y:1,z:0};
        let send = |seat,poses| on_sync(SyncMsg { dim:"test".into(),seat,train_control:None,reset:false,removed:vec![],poses });
        for (yaw,tilt,dx,dy) in [(0.,0.,0.,0.),(0.,0.,4.,1.),(1.57,0.,0.,0.),(-1.1,0.8,4.,2.)] {
            clear(); on_shape(slab_msg()); looks("create:red_seat",0.);
            send(Some(binding), vec![pose_msg(1.,64.)]);
            let mut end = pose_msg(1.+dx,64.+dy);
            let q = DQuat::from_rotation_y(yaw)*DQuat::from_rotation_x(tilt);
            (end.qx,end.qy,end.qz,end.qw)=(q.x,q.y,q.z,q.w);
            send(Some(binding), vec![end]); carry([0.;3],[0.;3],false,true);
            for offset in [0.3,0.6,1.2] {
                let [l,r]=rider_samples(123,offset).unwrap().map(DVec3::from_array);
                for i in 0..=32 {
                    let t=i as f64 /32.;
                    let mesh=draw_list(t).pop().unwrap();
                    let at=mesh.corner(mesh.cells.iter().position(|v| v.cell==cell).unwrap());
                    let q=DQuat::from_array(mesh.rotation);
                    let target=DVec3::from_array(at)+q*DVec3::new(0.5,0.4125,0.5)-DVec3::Y*offset;
                    let got=DVec3::from_array(seated_render_feet(123,offset,t).unwrap());
                    assert!(got.distance(target)<2e-7, "frame {i}: {got:?} != {target:?}");
                    if i==16 && yaw==1.57 { assert!(l.lerp(r,t).distance(target)>0.5); }
                }
            }
            // Real per-cell mesh shift from a piston; do not leave the passenger at the destination.
            looks("create:red_seat",1.);
            let t=0.25; let mesh=draw_list(t).pop().unwrap(); let at=mesh.corner(mesh.cells.iter().position(|v| v.cell==cell).unwrap());
            let q=DQuat::from_array(mesh.rotation);
            let target=DVec3::from_array(at)+q*DVec3::new(0.5,0.4125,0.5)-DVec3::Y*0.6;
            assert!(DVec3::from_array(seated_render_feet(123,0.6,t).unwrap()).distance(target)<2e-7);
            assert!(seated_render_feet(999,0.6,0.5).is_none());
            assert!(seated_render_feet(123,0.6,f64::NAN).is_none());
            send(None,vec![]);
            assert!(seated_render_feet(123,0.6,0.5).is_none());
            send(Some(binding),vec![]); looks("minecraft:stone",0.);
            assert!(seated_render_feet(123,0.6,0.5).is_none());
            looks("create:red_seat",0.);
            on_sync(SyncMsg {dim:"test".into(),seat:Some(binding),train_control:None,reset:false,removed:vec![7],poses:vec![]});
            assert!(seated_render_feet(123,0.6,0.5).is_none());
        }
        clear();
    }

    #[test]
    fn sliding_cell_joins_the_mesh_when_it_arrives() {
        let _g = tests_lock();
        clear();
        on_shape(slab_msg());
        on_sync(SyncMsg { seat: None, dim: "test".into(), train_control: None, reset: false, removed: vec![], poses: vec![pose_msg(10.0, 64.0)] });
        let still = NetLook { x: 0, y: 0, z: 0, state: "minecraft:stone".into(), sx: 0.0, sy: 0.0, sz: 0.0, age: 0 };
        let moving = NetLook { x: 1, sx: -1.0, ..still.clone() };
        on_looks(LooksMsg { dim: "test".into(), body: 7, full: true, cells: vec![still, moving] });
        let b = draw_list(0.0).pop().unwrap();
        assert_eq!(b.cells.iter().map(|c| c.sliding).collect::<Vec<_>>(), [false, true]);
        assert_eq!(b.corner(1), [10.0, 64.0, 0.0]);
        with(|st| st.tick += 100);
        let b2 = draw_list(0.0).pop().unwrap();
        assert!(b2.cells.iter().all(|c| !c.sliding) && b2.shifts.is_empty());
        assert_eq!(b2.corner(1), [11.0, 64.0, 0.0]);
        assert_ne!(b.version, b2.version);
        clear();
    }

    #[test]
    fn looks_update_cells_and_follow_the_frame_pose() {
        let _g = tests_lock();
        clear();
        on_shape(slab_msg());
        on_sync(SyncMsg { seat: None, dim: "test".into(), train_control: None, reset: false, removed: vec![], poses: vec![pose_msg(10.0, 64.0)] });
        let look = |x: i32, state: &str| NetLook { x, y: 0, z: 0, state: state.into(), sx: 0.0, sy: 0.0, sz: 0.0, age: 0 };
        on_looks(LooksMsg { dim: "test".into(), body: 7, full: true, cells: vec![look(0, "minecraft:stone"), look(1, "minecraft:stone")] });
        let list = draw_list(0.0);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].cells.len(), 2);
        let corner = |b: &DrawBody, cell: [i32; 3]| b.corner(b.cells.iter().position(|c| c.cell == cell).unwrap());
        assert_eq!(corner(&list[0], [0, 0, 0]), [10.0, 64.0, 0.0]);
        // Блоки те же — список и его номер прежние: готовую сетку тела не собирают заново.
        let same = draw_list(0.5);
        assert_eq!(same[0].version, list[0].version);
        assert!(Arc::ptr_eq(&same[0].cells, &list[0].cells));
        let version = list[0].version;
        // Новый блок — сразу в своей клетке; опустевшая клетка исчезает.
        on_looks(LooksMsg { dim: "test".into(), body: 7, full: false, cells: vec![look(2, "minecraft:dirt"), look(1, "")] });
        let list = draw_list(0.0);
        let cells: Vec<[i32; 3]> = { let mut v: Vec<_> = list[0].cells.iter().map(|c| c.cell).collect(); v.sort(); v };
        assert_eq!(cells, vec![[0, 0, 0], [2, 0, 0]]);
        let c2 = list[0].cells.iter().find(|c| c.cell == [2, 0, 0]).unwrap();
        assert_eq!(corner(&list[0], [2, 0, 0]), [12.0, 64.0, 0.0]);
        assert_ne!(list[0].version, version);
        assert_eq!(&*c2.state, "minecraft:dirt");
        clear();
    }

    #[test]
    fn uneven_poses_play_one_per_tick() {
        let _g = tests_lock();
        clear();
        on_shape(slab_msg());
        on_sync(SyncMsg { seat: None, dim: "test".into(), train_control: None, reset: false, removed: vec![], poses: vec![pose_msg(0.0, 64.0)] });
        // Тик без пакета, потом два пакета разом: тело идёт ровно, по позе за тик.
        on_sync(SyncMsg { seat: None, dim: "test".into(), train_control: None, reset: false, removed: vec![], poses: vec![pose_msg(1.0, 64.0)] });
        on_sync(SyncMsg { seat: None, dim: "test".into(), train_control: None, reset: false, removed: vec![], poses: vec![pose_msg(2.0, 64.0)] });
        let x = || body_pose(7).unwrap().origin.x;
        with(advance_poses);
        assert_eq!(x(), 1.0);
        with(advance_poses);
        assert_eq!(x(), 2.0);
        with(advance_poses);
        assert_eq!(x(), 2.0, "новых поз нет — тело стоит");
        // Сильно отстали — догоняем, пропуская лишние.
        for i in 3..7 {
            on_sync(SyncMsg { seat: None, dim: "test".into(), train_control: None, reset: false, removed: vec![], poses: vec![pose_msg(i as f64, 64.0)] });
        }
        // Пакеты шли неровно — буфер держит одну позу в запасе (как у Sable).
        with(advance_poses);
        assert_eq!(x(), 4.0);
        // Пакет пропал — тело не встаёт: идёт по запасу.
        with(advance_poses);
        assert_eq!(x(), 5.0);
        with(advance_poses);
        assert_eq!(x(), 6.0);
        clear();
    }

    /// Летящая постройка везёт игрока, и он целится в самый край рукоятки: луч попадает в неё
    /// в каждом кадре так же, как на стоящей. По глазам на конец тика он уходил мимо.
    #[test]
    fn rider_aims_at_the_edge_of_a_crank_like_on_a_standing_build() {
        let _g = tests_lock();
        clear();
        let mut msg = slab_msg();
        // Рукоятка под потолком (`facing=down`): диск высотой с 0.5 до 0.8125 блока.
        let disc = NetBox { x0: 0.0625, y0: 0.5, z0: 0.0625, x1: 0.9375, y1: 0.8125, z1: 0.9375 };
        msg.cells.push(NetCell { train_edit: false, x: 1, y: 2, z: 0, boxes: vec![disc.clone()], outline: vec![disc] });
        on_shape(msg);
        let sync = |y: f64| on_sync(SyncMsg { seat: None, dim: "test".into(), train_control: None, reset: false, removed: vec![], poses: vec![pose_msg(0.0, y)] });
        sync(64.0);
        let mut feet = [1.5, 65.0, 2.5];
        let _ = carry(feet, [0.0; 3], true, false);
        let crank = IVec3::new(1, 2, 0);
        let mut y = 64.0;
        for step in [0.0, 0.25, 0.25, -0.25, -0.25, 0.05, -0.05] {
            y += step;
            sync(y);
            let old = feet;
            if let Some(n) = carry(feet, [0.0; 3], true, false) {
                feet = n;
            }
            assert!((feet[1] - y - 1.0).abs() < 1e-6, "игрок едет с постройкой: {feet:?}, {y}");
            let eye = [feet[0], feet[1] + 1.62, feet[2]];
            for partial in [0.0, 0.3, 0.7, 1.0] {
                let seen = frame_eye(eye, feet, old, partial);
                // Взгляд — на переднюю грань диска, чуть выше и чуть ниже его нижнего края.
                for (at, hits) in [(2.505, true), (2.495, false), (2.807, true)] {
                    let dir = [0.0, at - 2.62, 0.9375 - 2.5];
                    pick_blocked_at(seen, dir, 4.5, None, partial);
                    assert_eq!(aimed().is_some_and(|h| h.cell == crank), hits, "ход {step}, доля {partial}, высота {at}");
                }
            }
        }
        clear();
    }

    #[test]
    fn first_sync_keeps_shapes_and_asks_for_missing_ones() {
        let _g = super::tests_lock();
        clear();
        // Порядок сервера: сброс, потом формы, потом позы — формы остаются.
        assert!(!on_sync(SyncMsg { seat: None, dim: "test".into(), train_control: None, reset: true, removed: vec![], poses: vec![] }));
        on_shape(slab_msg());
        assert!(!on_sync(SyncMsg { seat: None, dim: "test".into(), train_control: None, reset: false, removed: vec![], poses: vec![pose_msg(0.0, 64.0)] }));
        assert_eq!(collide_bodies([1.5, 65.0, 0.5], [0.0, -0.08, 0.0], 0.6, true), [0.0, 0.0, 0.0]);
        // Поза тела без формы — клиент просит прислать формы заново, но не каждый пакет.
        clear();
        assert!(on_sync(SyncMsg { seat: None, dim: "test".into(), train_control: None, reset: false, removed: vec![], poses: vec![pose_msg(0.0, 64.0)] }));
        assert!(!on_sync(SyncMsg { seat: None, dim: "test".into(), train_control: None, reset: false, removed: vec![], poses: vec![pose_msg(0.0, 64.0)] }));
    }

    #[test]
    fn walking_follows_a_tilted_body_smoothly() {
        let _g = super::tests_lock();
        clear();
        let mut cells = Vec::new();
        for x in 0..10 {
            for z in 0..4 {
                cells.push(NetCell { train_edit: false, x, y: 0, z, boxes: vec![NetBox { x0: 0.0, y0: 0.0, z0: 0.0, x1: 1.0, y1: 1.0, z1: 1.0 }], outline: vec![] });
            }
        }
        on_shape(ShapeMsg { train: false, dim: "slope".into(), body: 9, cells });
        let q = DQuat::from_rotation_z(20f64.to_radians());
        on_sync(SyncMsg {
            dim: "slope".into(), seat: None, train_control: None,
            reset: false,
            removed: vec![],
            poses: vec![PoseMsg { body: 9, ox: 0.0, oy: 64.0, oz: 0.0, qx: q.x, qy: q.y, qz: q.z, qw: q.w }],
        });
        // Игрок идёт вверх по склону со скоростью 0.2 блока за тик: высота растёт
        // равномерно, без ступенек, вбок не уводит.
        let pose = BodyPose { origin: DVec3::new(0.0, 64.0, 0.0), rotation: q, com_local: DVec3::ZERO };
        let mut p = pose.to_world(DVec3::new(3.0, 1.0, 2.0));
        let expect = 0.2 * 20f64.to_radians().tan();
        for _ in 0..10 {
            let m = collide_bodies(p.to_array(), [0.2, -0.08, 0.0], 0.6, true);
            assert!((m[0] - 0.2).abs() < 1e-12 && m[2] == 0.0 && (m[1] - expect).abs() < 1e-6, "{m:?}");
            p += DVec3::from_array(m);
        }
        // В прыжке над телом ход не меняется.
        let up = [0.0, 0.4, 0.0];
        assert_eq!(collide_bodies((p + DVec3::Y).to_array(), up, 0.6, false), up);
        // Прыжок с наклонённого тела: ни во что не упёрся — скорость прыжка остаётся,
        // подъём прямо вверх.
        let after = (p + DVec3::new(0.0, 0.42, 0.0)).to_array();
        let fix = after_move(p.to_array(), true, after, [0.0, 0.3332, 0.0], false, 0.6);
        if let Some(f) = fix {
            assert!((f.velocity[1] - 0.3332).abs() < 1e-12, "{f:?}");
            assert!((f.position[1] - after[1]).abs() < 1e-9 && (f.position[0] - after[0]).abs() < 1e-9, "{f:?}");
        }
        clear();
    }

    #[test]
    fn sneaking_walks_on_a_body_and_stops_at_its_edge() {
        let _g = super::tests_lock();
        clear();
        on_shape(slab_msg());
        on_sync(SyncMsg { seat: None, dim: "test".into(), train_control: None, reset: false, removed: vec![], poses: vec![pose_msg(0.0, 64.0)] });
        // Ваниль на Shift обнулила шаг (под ней пусто); скорость после шага 0.03 по X.
        let v = [0.03, -0.0784, 0.0];
        let fix = after_move_sneak([2.0, 65.0, 2.0], true, [2.0, 64.9216, 2.0], v, false, 0.6, true).unwrap();
        assert!((fix.position[0] - (2.0 + 0.03 / GROUND_FRICTION)).abs() < 1e-9, "{fix:?}");
        assert_eq!(fix.position[1], 65.0);
        // У края тела шаг за край обрезается.
        let edge = 4.0;
        let fix = after_move_sneak([edge - 0.31, 65.0, 2.0], true, [edge - 0.31, 64.9216, 2.0], v, false, 0.6, true).unwrap();
        assert!(fix.position[0] < edge + 0.3, "{fix:?}");
        clear();
    }

    #[test]
    fn standing_and_walking_on_a_body_keep_the_player_grounded() {
        let _g = super::tests_lock();
        clear();
        on_shape(slab_msg());
        on_sync(SyncMsg { seat: None, dim: "test".into(), train_control: None, reset: false, removed: vec![], poses: vec![pose_msg(0.0, 64.0)] });
        // Ваниль тел не видит: стоящий игрок падает на −0.0784, скорость становится −0.1552.
        let mut p = [2.0, 65.0, 2.0];
        let mut vy = -0.0784;
        for _ in 0..5 {
            let after = [p[0] + 0.1, p[1] + vy, p[2]];
            let v_after = [0.1, (vy - 0.08) * 0.98, 0.0];
            let f = after_move(p, true, after, v_after, false, 0.6).unwrap();
            assert!(f.on_ground);
            assert!((f.position[1] - 65.0).abs() < 1e-9 && (f.position[0] - p[0] - 0.1).abs() < 1e-12);
            assert!((f.velocity[1] + 0.0784).abs() < 1e-9, "{f:?}");
            p = f.position;
            vy = f.velocity[1];
        }
        // В воздухе над телом — ничего не меняется.
        assert!(after_move([2.0, 68.0, 2.0], false, [2.0, 67.9, 2.0], [0.0, -0.2, 0.0], false, 0.6).is_none());
        clear();
    }

    /// Летящий в творческом режиме упирается в палубу и в борт, но не подпрыгивает на ней и не стоит.
    #[test]
    fn a_flying_player_stops_at_a_body_without_bouncing() {
        let _g = super::tests_lock();
        clear();
        on_shape(slab_msg());
        on_sync(SyncMsg { seat: None, dim: "test".into(), train_control: None, reset: false, removed: vec![], poses: vec![pose_msg(0.0, 64.0)] });
        // Снижается на 0.4 за тик; ваниль уже оставила от скорости 0.6.
        let f = after_move_flying([2.0, 65.1, 2.0], [2.3, 64.7, 2.0], [0.27, -0.24, 0.0]).unwrap();
        assert!((f.position[1] - 65.0).abs() < 1e-6 && (f.position[0] - 2.3).abs() < 1e-6, "{f:?}");
        assert_eq!((f.velocity[0], f.velocity[1]), (0.27, 0.0));
        // Вбок в торец плиты: стоит у него, высота и вертикальная скорость прежние.
        let f = after_move_flying([-0.5, 64.2, 2.0], [0.3, 64.2, 2.0], [0.7, 0.1, 0.0]).unwrap();
        assert!((f.position[0] + 0.3).abs() < 1e-6 && f.position[1] == 64.2, "{f:?}");
        assert_eq!((f.velocity[0], f.velocity[1]), (0.0, 0.1));
        // Мимо тела — ничего не меняется.
        assert!(after_move_flying([2.0, 70.0, 2.0], [2.5, 70.0, 2.0], [0.4, 0.0, 0.0]).is_none());
        clear();
    }

    #[test]
    fn client_flow() {
        let _g = super::tests_lock();
        clear();
        on_shape(slab_msg());
        on_sync(SyncMsg { seat: None, dim: "test".into(), train_control: None, reset: false, removed: vec![], poses: vec![pose_msg(0.0, 64.0)] });
        // Игрок стоит на плите (верх на 65): падать некуда.
        assert_eq!(collide_bodies([2.0, 65.0, 2.0], [0.1, -0.08, 0.0], 0.6, true), [0.1, 0.0, 0.0]);
        // Первый перенос только запоминает позу.
        assert!(carry([2.0, 65.0, 2.0], [0.0; 3], true, false).is_none());
        // Плита сдвинулась на 0.5 по x и поднялась на 0.25 — игрок едет с ней.
        on_sync(SyncMsg { seat: None, dim: "test".into(), train_control: None, reset: false, removed: vec![], poses: vec![pose_msg(0.5, 64.25)] });
        let np = carry([2.0, 65.0, 2.0], [0.0; 3], true, false).unwrap();
        assert!((np[0] - 2.5).abs() < 1e-9 && (np[1] - 65.25).abs() < 1e-9);
        // Прицел сверху попадает в тело ближе, чем земля в 10 блоках.
        assert!(pick_blocked([2.2, 67.0, 2.2], [0.0, -1.0, 0.0], 4.5, Some(10.0)));
        let a = aimed().unwrap();
        assert_eq!(a.body, 7);
        assert_eq!(a.normal, IVec3::Y);
        // А ближе тела есть блок мира — тело не мешает.
        assert!(!pick_blocked([2.2, 67.0, 2.2], [0.0, -1.0, 0.0], 4.5, Some(0.5)));
        on_sync(SyncMsg { seat: None, dim: "test".into(), train_control: None, reset: false, removed: vec![7], poses: vec![] });
        assert_eq!(collide_bodies([2.0, 65.0, 2.0], [0.1, -0.08, 0.0], 0.6, true), [0.1, -0.08, 0.0]);
    }
}

#[cfg(test)]
mod fall_tests {
    use super::*;

    #[test]
    fn long_nearly_flat_body_holds_the_player_everywhere() {
        let _g = super::tests_lock();
        clear();
        let mut cells = Vec::new();
        for x in 0..3 {
            for z in 0..24 {
                cells.push(NetCell { train_edit: false, x, y: 0, z, boxes: vec![NetBox { x0: 0.0, y0: 0.0, z0: 0.0, x1: 1.0, y1: 1.0, z1: 1.0 }], outline: vec![] });
            }
        }
        on_shape(ShapeMsg { train: false, dim: "f".into(), body: 3, cells });
        for (i, q) in [DQuat::IDENTITY, DQuat::from_rotation_x(0.0004), DQuat::from_rotation_z(0.003) * DQuat::from_rotation_y(0.7), DQuat::from_rotation_x(0.2)].iter().enumerate() {
            on_sync(SyncMsg { seat: None, dim: "f".into(), train_control: None, reset: false, removed: vec![], poses: vec![PoseMsg { body: 3, ox: 100.3, oy: 64.0, oz: -5.2, qx: q.x, qy: q.y, qz: q.z, qw: q.w }] });
            // Поза вступает в силу тиком клиента.
            with(advance_poses);
            let pose = BodyPose { origin: DVec3::new(100.3, 64.0, -5.2), rotation: *q, com_local: DVec3::ZERO };
            for k in 1..23 {
                let c = pose.to_world(DVec3::new(1.5, 1.0, k as f64 + 0.5));
                // Падение с высоты 0.5 над поверхностью кончается на ней.
                let m = collide_bodies([c.x, c.y + 0.5, c.z], [0.0, -1.0, 0.0], 0.6, false);
                assert!(m[1] > -0.6, "поворот {i}, клетка {k}: провал ({m:?})");
            }
        }
        clear();
    }

    /// Игрок идёт в стену тела `pose` (куб 5×3×5) по миру с полом на y = 64 и упирается.
    /// Возвращает позиции ступней по тикам.
    fn walk_into(q: DQuat, origin: DVec3, dir: DVec3) -> Vec<DVec3> {
        walk_into_shaking(q, origin, dir, 0.0)
    }

    /// То же, а тело каждый тик чуть дрожит (поворот и сдвиг до `noise`), как лежащее тело,
    /// которое физика ещё не усыпила.
    fn walk_into_shaking(q: DQuat, origin: DVec3, dir: DVec3, noise: f64) -> Vec<DVec3> {
        clear();
        let mut cells = Vec::new();
        for x in 0..5 {
            for y in 0..3 {
                for z in 0..5 {
                    cells.push(NetCell { train_edit: false, x, y, z, boxes: vec![NetBox { x0: 0.0, y0: 0.0, z0: 0.0, x1: 1.0, y1: 1.0, z1: 1.0 }], outline: vec![] });
                }
            }
        }
        on_shape(ShapeMsg { train: false, dim: "j".into(), body: 9, cells });
        on_sync(SyncMsg { seat: None, dim: "j".into(), train_control: None, reset: false, removed: vec![], poses: vec![PoseMsg { body: 9, ox: origin.x, oy: origin.y, oz: origin.z, qx: q.x, qy: q.y, qz: q.z, qw: q.w }] });
        let pose = BodyPose { origin, rotation: q, com_local: DVec3::ZERO };
        let c = pose.to_world(DVec3::new(2.5, 1.5, 2.5));
        let mut pos = DVec3::new(c.x, 64.0, c.z) - dir * 5.0;
        let mut v = DVec3::ZERO;
        let mut on_ground = true;
        let mut out = Vec::new();
        for t in 0..80u32 {
            if noise > 0.0 {
                // Детерминированный «шум»: знаки и величины меняются от тика к тику.
                let r = |k: u32| (((t.wrapping_mul(2654435761).wrapping_add(k * 97)) % 1000) as f64 / 500.0 - 1.0) * noise;
                let nq = (q * DQuat::from_rotation_x(r(1)) * DQuat::from_rotation_y(r(2)) * DQuat::from_rotation_z(r(3))).normalize();
                let no = origin + DVec3::new(r(4), r(5).abs(), r(6));
                on_sync(SyncMsg { seat: None, dim: "j".into(), train_control: None, reset: false, removed: vec![], poses: vec![PoseMsg { body: 9, ox: no.x, oy: no.y, oz: no.z, qx: nq.x, qy: nq.y, qz: nq.z, qw: nq.w }] });
            }
            if let Some(n) = carry(pos.to_array(), v.to_array(), on_ground, false) {
                pos = DVec3::from_array(n);
            }
            let before = pos;
            // Ваниль: разгон к стене, гравитация, пол мира на 64.
            v += dir * 0.1;
            v.y -= 0.08;
            let mut after = before + v;
            let mut ground = false;
            if after.y < 64.0 {
                after.y = 64.0;
                v.y = 0.0;
                ground = true;
            }
            match after_move(before.to_array(), on_ground, after.to_array(), v.to_array(), ground, 0.6) {
                Some(f) => {
                    pos = DVec3::from_array(f.position);
                    v = DVec3::from_array(f.velocity);
                    on_ground = f.on_ground;
                }
                None => {
                    pos = after;
                    on_ground = ground;
                }
            }
            v.x *= GROUND_FRICTION;
            v.z *= GROUND_FRICTION;
            v.y *= 0.98;
            out.push(pos);
        }
        out
    }

    #[test]
    fn walking_into_a_body_wall_does_not_shake() {
        let _g = super::tests_lock();
        let poses = [
            ("ровно", DQuat::IDENTITY, 64.0),
            ("повёрнуто 30°", DQuat::from_rotation_y(0.52), 64.0),
            ("повёрнуто 45°", DQuat::from_rotation_y(0.785), 64.0),
            ("наклон 3° по x", DQuat::from_rotation_x(0.05), 64.0),
            ("наклон 3° по z и поворот", DQuat::from_rotation_y(0.35) * DQuat::from_rotation_z(0.05), 64.0),
            ("просело в землю", DQuat::from_rotation_y(0.2) * DQuat::from_rotation_x(0.03), 63.7),
        ];
        let dirs = [DVec3::X, -DVec3::X, DVec3::Z, -DVec3::Z, DVec3::new(0.7071, 0.0, 0.7071)];
        let mut bad = Vec::new();
        for (name, q, y) in poses {
            for dir in dirs {
                let path = walk_into(q, DVec3::new(10.0, y, 10.0), dir);
                // Рывок: смена хода от тика к тику (вторая разность). Скольжение вдоль
                // повёрнутой стены плавное, тряска — нет.
                let tail = &path[30..];
                let jerk = tail.windows(3).map(|w| ((w[2] - w[1]) - (w[1] - w[0])).length()).fold(0.0, f64::max);
                // Выход из-за угла (ход снова свободен) даёт рывок до 0.07 — так и в ванилле.
                if jerk > 0.08 {
                    let at = tail.windows(3).position(|w| ((w[2] - w[1]) - (w[1] - w[0])).length() > 0.08).unwrap();
                    bad.push(format!("{name}, ход {dir}: рывок {jerk:.3}; позиции {:.3?}", &tail[at..(at + 5).min(tail.len())]));
                }
            }
        }
        clear();
        assert!(bad.is_empty(), "игрока трясёт у стены тела:\n{}", bad.join("\n"));
    }

    #[test]
    fn bodies_at_any_height_do_not_shake_the_player() {
        let _g = super::tests_lock();
        let mut bad = Vec::new();
        let turns = [
            ("ровно", DQuat::IDENTITY),
            ("поворот", DQuat::from_rotation_y(0.4)),
            ("наклон x", DQuat::from_rotation_x(0.06)),
            ("наклон -x", DQuat::from_rotation_x(-0.06)),
            ("наклон z и поворот", DQuat::from_rotation_y(0.9) * DQuat::from_rotation_z(0.08)),
            ("сильный наклон", DQuat::from_rotation_y(0.3) * DQuat::from_rotation_x(0.3)),
        ];
        for (name, q) in turns {
            for k in 0..30 {
                let y = 62.0 + k as f64 * 0.15;
                for dir in [DVec3::X, -DVec3::X, DVec3::Z, -DVec3::Z] {
                    let path = walk_into(q, DVec3::new(10.0, y, 10.0), dir);
                    let tail = &path[30..];
                    let jerk = tail.windows(3).map(|w| ((w[2] - w[1]) - (w[1] - w[0])).length()).fold(0.0, f64::max);
                    // Сколько раз ход менял знак по вертикали — подпрыгивания на месте.
                    let flips = tail.windows(3).filter(|w| (w[2].y - w[1].y) * (w[1].y - w[0].y) < -1e-6).count();
                    let lowest = tail.iter().map(|p| p.y).fold(f64::MAX, f64::min);
                    let _ = jerk;
                    if lowest < 64.0 - 1e-6 || flips > 3 {
                        bad.push(format!("{name}, низ тела {y:.2}, ход {dir}: ниже пола {lowest:.3}, прыжков {flips}, конец {:.3}", tail[tail.len() - 1]));
                    }
                }
            }
        }
        clear();
        assert!(bad.is_empty(), "{} случаев:\n{}", bad.len(), bad.join("\n"));
    }

    #[test]
    fn a_trembling_body_does_not_shake_the_player_at_its_wall() {
        let _g = super::tests_lock();
        let mut bad = Vec::new();
        for (name, q) in [("ровно", DQuat::IDENTITY), ("повёрнуто 30°", DQuat::from_rotation_y(0.52)), ("наклон", DQuat::from_rotation_y(0.3) * DQuat::from_rotation_x(0.04))] {
            for dir in [DVec3::X, -DVec3::X, DVec3::Z, -DVec3::Z] {
                let path = walk_into_shaking(q, DVec3::new(10.0, 64.0, 10.0), dir, 0.003);
                let tail = &path[30..];
                let jerk = tail.windows(3).map(|w| ((w[2] - w[1]) - (w[1] - w[0])).length()).fold(0.0, f64::max);
                if jerk > 0.05 {
                    let at = tail.windows(3).position(|w| ((w[2] - w[1]) - (w[1] - w[0])).length() > 0.05).unwrap();
                    bad.push(format!("{name}, ход {dir}: рывок {jerk:.3}; позиции {:.3?}", &tail[at..(at + 5).min(tail.len())]));
                }
            }
        }
        clear();
        assert!(bad.is_empty(), "игрока трясёт у дрожащего тела:\n{}", bad.join("\n"));
    }

    /// Спрыгнувший с движущейся пластины игрок летит дальше с её ходом (Sable
    /// `inheritedMotion`), а не останавливается в воздухе; ход затухает медленно.
    #[test]
    fn jumping_off_a_moving_body_keeps_its_motion() {
        let _g = super::tests_lock();
        clear();
        let cells = (0..3)
            .flat_map(|x| (0..3).map(move |z| NetCell { train_edit: false, x, y: 0, z, boxes: vec![NetBox { x0: 0.0, y0: 0.0, z0: 0.0, x1: 1.0, y1: 1.0, z1: 1.0 }], outline: vec![] }))
            .collect();
        on_shape(ShapeMsg { train: false, dim: "r".into(), body: 7, cells });
        let pose = |x: f64| on_sync(SyncMsg { seat: None, dim: "r".into(), train_control: None, reset: false, removed: vec![], poses: vec![PoseMsg { body: 7, ox: x, oy: 0.0, oz: 0.0, qx: 0.0, qy: 0.0, qz: 0.0, qw: 1.0 }] });
        pose(0.0);
        let mut p = [1.5, 1.0, 1.5];
        let _ = carry(p, [0.0; 3], true, false);
        pose(0.3);
        p = carry(p, [0.0; 3], true, false).expect("тело несёт игрока");
        assert!((p[0] - 1.8).abs() < 1e-9);
        assert!(inherit_pre().is_none(), "на теле ход не наследуется");
        let _ = inherit_post([0.0; 3], true, true, false);
        // Прыжок: ступни над телом.
        pose(0.6);
        p[1] = 1.6;
        let _ = carry(p, [0.0, 0.4, 0.0], false, false);
        let i = inherit_pre().expect("сошёл — наследует ход");
        assert!((i[0] - 0.3).abs() < 1e-9 && i[1].abs() < 1e-9, "{i:?}");
        // Ваниль погасила скорость в воздухе (×0.91): поправка убирает затухшую часть.
        let v = inherit_post([0.3 * 0.91, 0.3, 0.0], false, false, false).unwrap();
        assert!(v[0].abs() < 1e-9, "{v:?}");
        assert!((inherit_pre().unwrap()[0] - 0.297).abs() < 1e-9);
        let _ = inherit_post([0.0; 3], true, true, false);
        clear();
    }

    /// Поза опоздала ровно в тик прыжка: игрок всё равно летит с ходом тела. Приземление и удар
    /// о стену не вычитают унаследованный ход второй раз.
    #[test]
    fn jump_on_a_late_pose_keeps_the_motion() {
        let _g = super::tests_lock();
        clear();
        on_shape(super::tests::slab_msg());
        let pose = |x: f64| on_sync(SyncMsg { seat: None, dim: "test".into(), train_control: None, reset: false, removed: vec![], poses: vec![super::tests::pose_msg(x, 64.0)] });
        pose(0.0);
        let mut p = [1.5, 65.0, 1.5];
        let _ = carry(p, [0.0; 3], true, false);
        for i in 1..4 {
            pose(f64::from(i) * 0.5);
            p = carry(p, [0.0; 3], true, false).expect("тело несёт игрока");
        }
        assert!(carry(p, [0.0; 3], true, false).is_none(), "позы нет — тело на месте");
        p[1] += 0.42;
        let _ = carry(p, [0.0, 0.33, 0.0], false, false);
        assert!((inherit_pre().expect("ход не потерян")[0] - 0.5).abs() < 1e-9);
        // Посадка: скорость погасла как в воздухе, и лишнего толчка вперёд не остаётся.
        let v = inherit_post([0.5 * 0.91, -0.0784, 0.0], false, true, false).unwrap();
        assert!(v[0].abs() < 1e-9 && v[1] == -0.0784, "{v:?}");
        let _ = inherit_pre();
        assert_eq!(inherit_post([0.0, -0.0784, 0.0], true, true, true).unwrap(), [0.0, -0.0784, 0.0]);
        clear();
    }

    /// Стена постройки толкает игрока: он получает её ход, но не когда сам упёрся в неё.
    #[test]
    fn wall_hands_its_motion_to_the_pushed_player() {
        assert_eq!(pushed(DVec3::new(0.2, 0.0, 0.0), DVec3::new(0.5, 0.1, 0.3)), Some(DVec3::new(0.5, 0.0, 0.0)));
        assert_eq!(pushed(DVec3::new(-0.2, 0.0, 0.0), DVec3::new(0.5, 0.0, 0.0)), None);
        assert_eq!(pushed(DVec3::new(-0.2, 0.0, 0.0), DVec3::ZERO), None);
    }

    /// Пластина из игры, чуть повёрнутая, лежит на песке; игрок стоит вплотную к ней на полу
    /// мира. Он не должен ни проваливаться под пол, ни дёргаться.
    /// Стена в 1 блок толщиной въезжает в стоящего игрока на 1.2 блока за тик: без подшагов
    /// его выталкивало на ту сторону, сквозь стену. С подшагами она толкает его перед собой.
    #[test]
    fn fast_wall_pushes_player_instead_of_passing_through() {
        let _g = super::tests_lock();
        clear();
        let mut cells = Vec::new();
        for y in 0..3 {
            for z in -2..3 {
                cells.push(NetCell { train_edit: false, x: 0, y, z, boxes: vec![NetBox { x0: 0.0, y0: 0.0, z0: 0.0, x1: 1.0, y1: 1.0, z1: 1.0 }], outline: vec![] });
            }
        }
        on_shape(ShapeMsg { train: false, dim: "w".into(), body: 9, cells });
        let at = |x: f64| PoseMsg { body: 9, ox: x, oy: 0.0, oz: 0.0, qx: 0.0, qy: 0.0, qz: 0.0, qw: 1.0 };
        on_sync(SyncMsg { seat: None, dim: "w".into(), train_control: None, reset: false, removed: vec![], poses: vec![at(0.0)] });
        // Игрок справа от стены (стена x 0..1, игрок с x 1.35).
        let mut pos = DVec3::new(1.35, 0.0, 0.5);
        let mut x = 0.0;
        for _ in 0..5 {
            x += 1.2;
            on_sync(SyncMsg { seat: None, dim: "w".into(), train_control: None, reset: false, removed: vec![], poses: vec![at(x)] });
            let _ = carry(pos.to_array(), [0.0; 3], true, false);
            let (r, _) = collide_bodies_hit(pos.to_array(), [0.0; 3], 0.6, true);
            pos += DVec3::from_array(r);
            assert!(pos.x >= x + 1.0 + walk::HALF - 1e-3, "игрок {pos:?} прошёл в стену на x {x}");
        }
    }

    #[test]
    fn train_place_waits_for_its_real_receipt_and_can_be_denied() {
        let _g=super::tests_lock();
        clear();
        let at=IVec3::new(2,1,1);
        on_shape(ShapeMsg{train:true,dim:"place_ack".into(),body:103,cells:vec![]});
        let receipt=|ticket, accepted|TrainBreakReply{body:103,x:at.x,y:at.y,z:at.z,ticket,accepted};
        let tick=||{let _=carry([50.;3],[0.;3],false,false);};
        let t=predict_place(103,at,"minecraft:gold_block",true).unwrap();
        for _ in 0..PREDICT_TICKS+2 {tick();}
        assert!(cell_taken(103,at));
        finish_train_break(receipt(t+1,false)); assert!(cell_taken(103,at));
        finish_train_break(receipt(t,false)); assert!(!cell_taken(103,at));
        let t=predict_place(103,at,"minecraft:gold_block",true).unwrap();
        finish_train_break(receipt(t,true)); assert!(cell_taken(103,at));
        clear();
    }

    #[test]
    fn no_build_rights_produce_no_train_placement_preview() {
        let _g = super::tests_lock();
        clear();
        let p = IVec3::Y;
        on_shape(ShapeMsg { train:true, dim:"right_click_perms".into(),body:10,cells:vec![] });
        on_shape(ShapeMsg { train:false,dim:"right_click_perms".into(),body:11,cells:vec![] });
        predict_place(10,p,"minecraft:sea_lantern",false);
        assert!(!cell_taken(10,p), "no visual train edit on denied right-click");
        predict_place(10,p,"minecraft:sea_lantern",true);
        assert!(cell_taken(10,p), "authorized train placement preview remains");
        predict_place(11,p,"minecraft:sea_lantern",false);
        assert!(cell_taken(11,p), "non-train prediction does not change");
    }

    /// Предсказанный сломанным блок пропадает сразу; если сервер его так и не сломал,
    /// через `PREDICT_TICKS` он возвращается. Подтверждённый — остаётся сломанным.
    #[test]
    fn assembled_train_waits_for_real_break_even_in_creative() {
        let _g = super::tests_lock();
        clear();
        let c = IVec3::ZERO;
        let cells = vec![NetCell { train_edit: false,x:0,y:0,z:0,boxes:vec![NetBox{x0:0.,y0:0.,z0:0.,x1:1.,y1:1.,z1:1.}],outline:vec![]}];
        on_shape(ShapeMsg {train:true,dim:"edit".into(),body:41,cells});
        assert!(mining_tick(41,c,true,true).is_none());
        assert!(predict_break(41,c).is_none());
        assert!(cell_taken(41,c));
        assert!(take_break_fx().is_empty());
        on_shape(ShapeMsg {train:true,dim:"edit".into(),body:41,cells:vec![]});
        assert!(!cell_taken(41,c));
    }
    // Exercise the same attack-ray and DrawBody paths used by the input and render mixins.
    mod moving_train_latency {
        use super::*;
        const ID: u64 = 57;
        const EYE: [f64;3] = [0.5,0.5,-2.];
        const DIR: [f64;3] = [0.,0.,1.];
        fn shape(zs: &[i32]) -> ShapeMsg {
            ShapeMsg { train:true, dim:"lag".into(),body:ID as i64,
                 cells:zs.iter().map(|&z|NetCell { train_edit:z==0,x:0,y:0,z,
                    boxes:vec![NetBox{x0:0.,y0:0.,z0:0.,x1:1.,y1:1.,z1:1.}], outline:vec![] }).collect() }
        }
        fn looks(full: bool, zs: &[i32]) -> LooksMsg {
            LooksMsg { dim:"lag".into(), body:ID as i64, full,
                cells:zs.iter().map(|&z| NetLook{x:0,y:0,z,state:"minecraft:stone".into(),sx:0.,sy:0.,sz:0.,age:0}).collect() }
        }
        fn time() { let _ = carry([70.;3], [0.;3], false, false); }
        fn visible(z:i32) -> bool {
            draw_list(0.5).iter().any(|b| b.body==ID && b.cells.iter().any(|c| c.cell==[0,0,z]))
        }
        fn start() {
            clear();
            on_shape(shape(&[0,2]));
            on_looks(looks(true,&[0,2]));
            on_sync(SyncMsg { seat:None, dim:"lag".into(), reset:false, removed:vec![],
                train_control:None,poses:vec![PoseMsg{body:ID as i64,ox:0.,oy:0.,oz:0.,qx:0.,qy:0.,qz:0.,qw:1.}] });
            assert!(visible(0));
            let _=attack_held(true);
            set_mine_rate(ID, IVec3::ZERO, 0.5);
            mining_tick(ID, IVec3::ZERO, false, true);
            assert!(visible(0), "must pay both mining ticks");
            time();
            let _=attack_held(true);
            mining_tick(ID, IVec3::ZERO, false, true);
            assert!(!visible(0) && visible(2), "first frame after completion, before acknowledgment");
            assert!(take_break_fx().is_empty());
        }
        #[test]
        fn holding_a_pending_train_break_keeps_real_mining_on_the_original_hit_only() {
            let _g=super::super::tests_lock();
            start();
            assert!(pick_blocked(EYE, DIR, 6., None));
            assert_eq!(aimed().unwrap().cell.z,2,"normal pick sees through hidden decoration");
            assert_eq!(mining_aimed(EYE, DIR, 6., None).unwrap().cell.z,0,"server must receive another genuine held tick if its progress lags");
            mining_stop();
            assert_eq!(mining_aimed(EYE, DIR, 6., None).unwrap().cell.z,2,"release stops continuation");
            start();
            assert!(!pick_blocked(EYE,DIR,6.,Some(1.)));
            assert!(mining_aimed(EYE,DIR,6.,Some(1.)).is_none(),"nearer world obstruction wins");
            start();
            assert!(!pick_blocked(EYE,[1.,0.,0.],6.,None));
            assert!(mining_aimed(EYE,[1.,0.,0.],6.,None).is_none(),"don't chase a cell after turning away");
            start();
            on_shape(shape(&[-1,0,2]));
            assert!(pick_blocked(EYE, DIR, 6., None));
            assert_eq!(mining_aimed(EYE,DIR,6.,None).unwrap().cell.z,-1,"nearer moving cell wins");
        }
        #[test]
        fn world_reset_discards_unplayed_break_effects_and_old_attack_state() {
            let _g=super::super::tests_lock();
            start();
            let mut ordinary = shape(&[0,2]);
            ordinary.train = false;
            on_shape(ordinary);
            predict_break(ID, IVec3::new(0,0,2));
            assert!(with(|st| !st.break_fx.is_empty()));
            clear();
            assert!(take_break_fx().is_empty());
            assert!(with(|st| st.last_mined.is_none() && st.attack_ticks==0 && st.mine_wait==0));
        }
        #[test]
        fn absence_in_first_looks_batch_is_not_a_server_train_break() {
            let _g=super::super::tests_lock();
            start();
            // The actual sender marks only chunk 0 full; this cell comes in chunk 1.
            on_looks(looks(true,&[2]));
            on_looks(looks(false,&[0]));
            assert!(!visible(0), "late appearance batch should not revive a pending block");
            on_shape(shape(&[2]));
            for _ in 0..=PREDICT_TICKS+2 { time(); }
            assert!(!cell_taken(ID, IVec3::ZERO) && !visible(0), "full topology acknowledged deletion independently of look");
        }
        #[test]
        fn server_shape_alone_confirms_but_an_unconfirmed_train_break_rolls_back() {
            let _g=super::super::tests_lock();
            start();
            on_shape(shape(&[2]));
            for _ in 0..=PREDICT_TICKS+2 { time(); }
            assert!(!visible(0) && !cell_taken(ID,IVec3::ZERO), "real removal not undone by timeout");
            start();
            on_shape(shape(&[0,2]));
            on_looks(looks(false,&[0]));
            for _ in 0..=PREDICT_TICKS+2 { time(); }
            assert!(visible(0) && cell_taken(ID, IVec3::ZERO), "failed real break restores original rendered/solid cell");
        }
    }
    #[test]
    fn train_addition_disappears_now_and_rolls_back_only_on_denial() {
        let _g = super::tests_lock();
        clear();
        let c = IVec3::X;
        let scene = |can_edit| ShapeMsg { train: true, dim: "wagon".into(), body: 42, cells: vec![
            NetCell { train_edit: can_edit, x: 1, y: 0, z: 0, boxes: vec![NetBox { x0:0.,y0:0.,z0:0.,x1:1.,y1:1.,z1:1. }], outline: vec![] }
        ] };
        let look = |name: &str| LooksMsg { dim: "wagon".into(), body: 42, full: false, cells: vec![
            NetLook { x:1,y:0,z:0,state:name.into(),sx:0.,sy:0.,sz:0.,age:0 }
        ] };
        on_shape(scene(true));
        on_looks(look("minecraft:stone"));
        mining_tick(42,c,true,false);
        assert!(cell_taken(42,c));
        mining_tick(42,c,true,true);
        assert!(!cell_taken(42,c));
        assert!(cell_state(42,c).is_none());
        assert!(take_break_fx().is_empty());
        on_shape(scene(true));
        on_looks(look("minecraft:stone"));
        assert!(!cell_taken(42,c));
        let advance = || { let _ = carry([50.;3], [0.;3], false, false); };
        for _ in 0..=PREDICT_TICKS + 1 { advance(); }
        assert_eq!(cell_state(42,c).as_deref(), Some("minecraft:stone"));
        set_mine_rate(42,c,0.5);
        mining_tick(42,c,false,true);
        mining_tick(42,c,false,true);
        assert!(cell_taken(42,c));
        advance();
        mining_tick(42,c,false,true);
        assert!(!cell_taken(42,c));
        on_looks(look(""));
        on_shape(ShapeMsg { cells: vec![], ..scene(false) });
        for _ in 0..=PREDICT_TICKS + 1 { advance(); }
        assert!(!cell_taken(42,c));
    }

    #[test]
    fn held_survival_swings_only_on_editable_train_cells_and_consumes_once() {
        let _g = super::tests_lock();
        clear();
        let scene = |train, edit| ShapeMsg { train, dim: "train_swing".into(), body: 73, cells: vec![
            NetCell { train_edit: edit, x: 0, y: 0, z: 0, boxes: Vec::new(), outline: Vec::new() }
        ] };
        let request = |held, creative, may_edit| request_train_mine_swing(73, IVec3::ZERO, held, creative, may_edit);
        for (train, edit, held, creative, may_edit, expected) in [
            (true, true,  5, Some(false), true,  true),
            (true, true,  4, Some(false), true,  false),
            (true, true,  5, Some(true),  true,  false),
            (true, true,  5, None,        true,  false),
            (true, true,  5, Some(false), false, false),
            (true, false, 5, Some(false), true,  false),
            (false,true,  5, Some(false), true,  false),
        ] {
            on_shape(scene(train, edit));
            request(held, creative, may_edit);
            assert_eq!(take_train_mine_swing(), expected);
            assert!(!take_train_mine_swing());
        }
        on_shape(scene(true, true));
        request(5, Some(false), true);
        mining_stop();
        assert!(!take_train_mine_swing());
        request(5, Some(false), true);
        clear();
        assert!(!take_train_mine_swing());
    }

    #[test]
    fn rapid_creative_train_breaks_resolve_delayed_replies_per_cell() {
        let _g = super::tests_lock();
        clear();
        let cube = || vec![NetBox { x0: 0., y0: 0., z0: 0., x1: 1., y1: 1., z1: 1. }];
        let net_cell = |x| NetCell { train_edit: true, x, y: 0, z: 0, boxes: cube(), outline: cube() };
        let scene = |cells| ShapeMsg { train: true, dim: "rapid_train".into(), body: 90, cells };
        let look = |x, state: &str| NetLook { x, y: 0, z: 0, state: state.into(), sx: 0., sy: 0., sz: 0., age: 0 };
        let looks = |full, cells| LooksMsg { dim: "rapid_train".into(), body: 90, full, cells };
        let cell = |x| IVec3::new(x, 0, 0);
        let advance = || { let _ = carry([50.;3], [0.;3], false, false); };
        let reply = |x, ticket, accepted| TrainBreakReply { body: 90, x, y: 0, z: 0, ticket, accepted };
        on_shape(scene((0..15).map(net_cell).collect()));
        on_looks(looks(true, (0..15).map(|x| look(x, "minecraft:stone")).collect()));
        let mut tickets = Vec::new();
        for x in 0..15 {
            mining_tick(90, cell(x), true, true);
            tickets.push(tag_train_break(90, cell(x)).unwrap());
            assert!(tag_train_break(90, cell(x)).is_none());
            assert!(!cell_taken(90, cell(x)));
            for _ in 0..5 { advance(); }
        }
        // Full stale resends and render updates are not an outcome. Wait far
        // past the ordinary prediction timeout while earlier cells stay hidden.
        on_shape(scene((0..15).map(net_cell).collect()));
        on_looks(looks(true, (0..15).map(|x| look(x, "minecraft:stone")).collect()));
        for _ in 0..PREDICT_TICKS + 30 { advance(); }
        for (x, ticket) in (0..15).zip(tickets.iter().copied()) {
            assert!(!cell_taken(90, cell(x)));
            finish_train_break(reply(x, ticket + 10000, false));
            assert!(!cell_taken(90, cell(x)));
            let accepted = x % 3 != 0;
            finish_train_break(reply(x, ticket, accepted));
            assert_eq!(cell_taken(90, cell(x)), !accepted);
        }
        // The next attempt on the same rejected cell is independent of old replies.
        mining_tick(90, cell(0), true, true);
        let retry = tag_train_break(90, cell(0)).unwrap();
        assert_ne!(retry, tickets[0]);
        finish_train_break(reply(0, tickets[0], false));
        assert!(!cell_taken(90, cell(0)));
        on_shape(scene((3..15).step_by(3).map(net_cell).collect()));
        // A full resync need not contain an explicit air row for the removed cell.
        on_looks(looks(true, (3..15).step_by(3).map(|x| look(x, "minecraft:stone")).collect()));
        for _ in 0..TRAIN_BREAK_WATCHDOG_TICKS + 1 { advance(); }
        assert!(!cell_taken(90, cell(0)), "missing explicit acknowledgement must not resurrect authoritative air");
        assert_eq!(cell_state(90, cell(3)).as_deref(), Some("minecraft:stone"));
        clear();
    }

    #[test]
    fn predicted_break_rolls_back_or_confirms() {
        let _g = super::tests_lock();
        clear();
        let cube = || vec![NetBox { x0: 0.0, y0: 0.0, z0: 0.0, x1: 1.0, y1: 1.0, z1: 1.0 }];
        let cells = vec![NetCell { train_edit: false, x: 0, y: 0, z: 0, boxes: cube(), outline: cube() }, NetCell { train_edit: false, x: 1, y: 0, z: 0, boxes: cube(), outline: cube() }];
        on_shape(ShapeMsg { train: false, dim: "p".into(), body: 4, cells });
        let look = |x: i32, s: &str| NetLook { x, y: 0, z: 0, state: s.into(), sx: 0.0, sy: 0.0, sz: 0.0, age: 0 };
        on_looks(LooksMsg { dim: "p".into(), body: 4, full: true, cells: vec![look(0, "minecraft:stone"), look(1, "minecraft:dirt")] });
        on_sync(SyncMsg { seat: None, dim: "p".into(), train_control: None, reset: false, removed: vec![], poses: vec![PoseMsg { body: 4, ox: 0.0, oy: 0.0, oz: 0.0, qx: 0.0, qy: 0.0, qz: 0.0, qw: 1.0 }] });
        predict_break(4, IVec3::new(0, 0, 0));
        predict_break(4, IVec3::new(1, 0, 0));
        assert!(!cell_taken(4, IVec3::new(0, 0, 0)) && !cell_taken(4, IVec3::new(1, 0, 0)));
        // Сервер сломал только второй; потом прислал форму, где первый ещё есть.
        on_looks(LooksMsg { dim: "p".into(), body: 4, full: false, cells: vec![look(1, "")] });
        on_shape(ShapeMsg { train: false, dim: "p".into(), body: 4, cells: vec![NetCell { train_edit: false, x: 0, y: 0, z: 0, boxes: cube(), outline: cube() }] });
        assert!(!cell_taken(4, IVec3::new(0, 0, 0)), "неподтверждённое предсказание держится");
        for _ in 0..=PREDICT_TICKS + 1 {
            let _ = carry([50.0, 50.0, 50.0], [0.0; 3], false, false);
        }
        assert!(body_has_cell(4, IVec3::new(0, 0, 0)) && cell_state(4, IVec3::new(0, 0, 0)).as_deref() == Some("minecraft:stone"), "откат вернул блок");
        assert!(!cell_taken(4, IVec3::new(1, 0, 0)), "подтверждённый блок остался сломанным");
        // Полная пересылка без клетки — тоже подтверждение.
        predict_break(4, IVec3::new(0, 0, 0));
        on_looks(LooksMsg { dim: "p".into(), body: 4, full: true, cells: vec![] });
        on_shape(ShapeMsg { train: false, dim: "p".into(), body: 4, cells: vec![] });
        for _ in 0..=PREDICT_TICKS + 1 {
            let _ = carry([50.0, 50.0, 50.0], [0.0; 3], false, false);
        }
        assert!(!cell_taken(4, IVec3::new(0, 0, 0)), "полный список без клетки подтвердил ломание");
    }

    #[test]
    fn standing_next_to_slightly_tilted_plate_is_still() {
        let _g = super::tests_lock();
        clear();
        let mut cells = Vec::new();
        for x in 0..3 {
            for z in 0..4 {
                cells.push(NetCell { train_edit: false, x, y: 0, z, boxes: vec![NetBox { x0: 0.0, y0: 0.0, z0: 0.0, x1: 1.0, y1: 1.0, z1: 1.0 }], outline: vec![] });
            }
        }
        on_shape(ShapeMsg { train: false, dim: "r".into(), body: 5, cells });
        let q = DQuat::from_xyzw(2.4797e-7, -1.184949e-11, 3.3834758e-6, 1.0).normalize();
        let o = DVec3::new(-83.50157346584865 - 1.4999967, 65.4998725424476 - 0.5000092, 168.99999999999758 - 2.0000002);
        on_sync(SyncMsg { seat: None, dim: "r".into(), train_control: None, reset: false, removed: vec![], poses: vec![PoseMsg { body: 5, ox: o.x, oy: o.y, oz: o.z, qx: q.x, qy: q.y, qz: q.z, qw: q.w }] });
        let floor = 65.0;
        for start in [DVec3::new(-84.22575, 65.0, 171.30010), DVec3::new(-84.22575, 65.0, 171.13752)] {
            let mut pos = start;
            let mut v = DVec3::ZERO;
            let mut on_ground = true;
            for t in 0..8 {
                if let Some(n) = carry(pos.to_array(), v.to_array(), on_ground, false) {
                    pos = DVec3::from_array(n);
                }
                let before = pos;
                v.y -= 0.08;
                let mut after = before + v;
                let mut ground = false;
                if after.y < floor && before.y >= floor - 1e-9 {
                    after.y = floor;
                    v.y = 0.0;
                    ground = true;
                }
                let (rr, hh) = collide_bodies_hit(before.to_array(), (after - before).to_array(), 0.6, on_ground);
                match after_move(before.to_array(), on_ground, after.to_array(), v.to_array(), ground, 0.6) {
                    Some(f) => {
                        pos = DVec3::from_array(f.position);
                        v = DVec3::from_array(f.velocity);
                        on_ground = f.on_ground;
                    }
                    None => {
                        pos = after;
                        on_ground = ground;
                    }
                }
                v *= DVec3::new(GROUND_FRICTION, 0.98, GROUND_FRICTION);
                let _ = (rr, hh);
                assert!(on_ground && pos.y == floor, "тик {t}: {pos:?} на земле {on_ground}");
                if t > 0 {
                    assert!((pos.z - 171.3).abs() < 1e-3, "тик {t}: {pos:?}");
                }
            }
        }
        clear();
    }
    /// Игрок стоит на полу мира у стены, угла или над краем просевшего тела, тело лежит и
    /// чуть дрожит: игрока не трясёт, неподвижное тело его не двигает вовсе.
    #[test]
    fn standing_near_a_resting_body_is_still() {
        let _g = super::tests_lock();
        let mut bad = Vec::new();
        let mut seed = 12345u64;
        let mut rnd = || { seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); ((seed >> 11) as f64 / (1u64 << 53) as f64) * 2.0 - 1.0 };
        for case in 0..6000 {
            clear();
            let (nx, ny, nz) = (3 + (case % 3), 1 + (case / 3 % 3), 4);
            let mut cells = Vec::new();
            for x in 0..nx { for y in 0..ny { for z in 0..nz {
                cells.push(NetCell { train_edit: false, x, y, z, boxes: vec![NetBox { x0: 0.0, y0: 0.0, z0: 0.0, x1: 1.0, y1: 1.0, z1: 1.0 }], outline: vec![] });
            }}}
            on_shape(ShapeMsg { train: false, dim: "f".into(), body: 3, cells });
            let tilt = [1e-6, 1e-4, 1e-3, 1e-2][case as usize % 4];
            let tremble = [0.0, 1e-5, 1e-4, 1e-3][case as usize / 4 % 4];
            let q0 = (DQuat::from_rotation_y(rnd() * 3.0) * DQuat::from_rotation_x(rnd() * tilt) * DQuat::from_rotation_z(rnd() * tilt)).normalize();
            let floor = 65.0;
            let resting = (case / 128) % 2 == 1;
            let o0 = DVec3::new(10.0 + rnd(), if resting { floor + rnd() * 0.02 } else { floor - ny as f64 + rnd() * 0.12 }, 10.0 + rnd());
            let pose0 = BodyPose { origin: o0, rotation: q0, com_local: DVec3::ZERO };
            // Точка у одной из боковых стен.
            let side = (case / 16) % 4;
            let corner = (case / 64) % 2 == 1;
            let (lx, lz) = if corner {
                let cx = if side & 1 == 0 { -0.3 - rnd().abs() * 0.02 } else { nx as f64 + 0.3 + rnd().abs() * 0.02 };
                let cz = if side & 2 == 0 { -0.3 + rnd() * 0.4 } else { nz as f64 + 0.3 + rnd() * 0.4 };
                (cx, cz)
            } else { match side { 0 => (-0.3 + rnd().abs() * 0.6, nz as f64 * 0.5 + rnd()), 1 => (nx as f64 + 0.3 - rnd().abs() * 0.6, nz as f64 * 0.5 + rnd()), 2 => (nx as f64 * 0.5 + rnd(), -0.3 + rnd().abs() * 0.6), _ => (nx as f64 * 0.5 + rnd(), nz as f64 + 0.3 - rnd().abs() * 0.6) } };
            let w = pose0.to_world(DVec3::new(lx, 0.5, lz));
            let mut pos = DVec3::new(w.x, floor, w.z);
            let mut v = DVec3::ZERO;
            let mut on_ground = true;
            let mut path = Vec::new();
            for t in 0..40u32 {
                let r = |k: u32| (((t.wrapping_mul(2654435761).wrapping_add(k * 97)) % 1000) as f64 / 500.0 - 1.0) * tremble;
                let nq = (q0 * DQuat::from_rotation_x(r(1)) * DQuat::from_rotation_y(r(2)) * DQuat::from_rotation_z(r(3))).normalize();
                let no = o0 + DVec3::new(r(4), r(5), r(6));
                on_sync(SyncMsg { seat: None, dim: "f".into(), train_control: None, reset: false, removed: vec![], poses: vec![PoseMsg { body: 3, ox: no.x, oy: no.y, oz: no.z, qx: nq.x, qy: nq.y, qz: nq.z, qw: nq.w }] });
                if let Some(n) = carry(pos.to_array(), v.to_array(), on_ground, false) { pos = DVec3::from_array(n); }
                let before = pos;
                v.y -= 0.08;
                let mut after = before + v;
                let mut ground = false;
                if after.y < floor { after.y = floor; v.y = 0.0; ground = true; }
                match after_move(before.to_array(), on_ground, after.to_array(), v.to_array(), ground, 0.6) {
                    Some(f) => { pos = DVec3::from_array(f.position); v = DVec3::from_array(f.velocity); on_ground = f.on_ground; }
                    None => { pos = after; on_ground = ground; }
                }
                v *= DVec3::new(GROUND_FRICTION, 0.98, GROUND_FRICTION);
                path.push(pos);
            }
            let tail = &path[10..];
            let flips = tail.windows(3).filter(|w| { let a = w[1] - w[0]; let b = w[2] - w[1]; a.dot(b) < 0.0 && a.length() > 2e-3 && b.length() > 2e-3 }).count();
            let maxstep = tail.windows(2).map(|w| (w[1] - w[0]).length()).fold(0.0, f64::max);
            let on_floor = tail.iter().all(|p| (p.y - floor).abs() < 1e-9);
            let sticky = if on_floor { tail.windows(2).map(|w| (w[1] - w[0]).length()).sum::<f64>() } else { 0.0 };
            if (on_floor && flips > 2) || maxstep > 0.12 || (tremble == 0.0 && sticky > 1e-6) || (on_floor && sticky > 200.0 * tremble + 1e-6) {
                bad.push(format!("case {case} n=({nx},{ny},{nz}) tilt {tilt} tremble {tremble} side {side} corner {corner}: flips {flips} max {maxstep:.4} sum {sticky:.5} top {:.3} path {:.4?}", o0.y + ny as f64 - floor, &tail[..6]));
            }
        }
        clear();
        assert!(bad.is_empty(), "{} случаев:\n{}", bad.len(), bad.iter().take(15).cloned().collect::<Vec<_>>().join("\n"));
    }

    /// Пластина из лога игры (повёрнута на ~120°, наклон 1e-7) на полу y = 71: игрок ходит
    /// вдоль её стен и упирается в углы. Стоящий на полу мира не уходит под пол ни на миг:
    /// ваниль, оказавшись в блоке глубже 1e-7, перестаёт его видеть — игрок падал, его
    /// возвращало, и так по кругу.
    #[test]
    fn walking_along_a_turned_plate_never_sinks_into_the_floor() {
        let _g = super::tests_lock();
        clear();
        let mut cells = Vec::new();
        for x in 0..2 {
            for z in 0..3 {
                cells.push(NetCell { train_edit: false, x, y: 0, z, boxes: vec![NetBox { x0: 0.0, y0: 0.0, z0: 0.0, x1: 1.0, y1: 1.0, z1: 1.0 }], outline: vec![] });
            }
        }
        on_shape(ShapeMsg { train: false, dim: "t".into(), body: 1, cells });
        let q = DQuat::from_xyzw(2.5996884498694035e-7, 0.8656957592957786, 1.5039585868992878e-7, 0.5005705268363441);
        let o = DVec3::new(-440.08559873203995, 70.99988195865926, 234.7643527849823);
        on_sync(SyncMsg { seat: None, dim: "t".into(), train_control: None, reset: false, removed: vec![], poses: vec![PoseMsg { body: 1, ox: o.x, oy: o.y, oz: o.z, qx: q.x, qy: q.y, qz: q.z, qw: q.w }] });
        let pose = BodyPose { origin: o, rotation: q, com_local: DVec3::ZERO };
        let floor = 71.0;
        let mut bad = Vec::new();
        for k in 0..48 {
            // Старт снаружи у периметра, ход — к центру и вдоль стены.
            let a = k as f64 / 48.0 * std::f64::consts::TAU;
            let c = pose.to_world(DVec3::new(1.0, 0.5, 1.5));
            let start = DVec3::new(c.x + a.cos() * 2.4, floor, c.z + a.sin() * 2.4);
            for turn in [-1.2, -0.6, 0.0, 0.6, 1.2] {
                let inward = DVec3::new(-(a + turn).cos(), 0.0, -(a + turn).sin());
                let mut pos = start;
                let mut v = DVec3::ZERO;
                let mut on_ground = true;
                for t in 0..60 {
                    if let Some(n) = carry(pos.to_array(), v.to_array(), on_ground, false) {
                        pos = DVec3::from_array(n);
                    }
                    let before = pos;
                    v += inward * 0.1;
                    v.y -= 0.08;
                    let mut after = before + v;
                    let mut ground = false;
                    // Ванильный пол: виден, если ступни не глубже 1e-7 в нём.
                    if after.y < floor && before.y >= floor - 1e-7 {
                        after.y = floor;
                        v.y = 0.0;
                        ground = true;
                    }
                    match after_move(before.to_array(), on_ground, after.to_array(), v.to_array(), ground, 0.6) {
                        Some(f) => {
                            pos = DVec3::from_array(f.position);
                            v = DVec3::from_array(f.velocity);
                            on_ground = f.on_ground;
                        }
                        None => {
                            pos = after;
                            on_ground = ground;
                        }
                    }
                    v *= DVec3::new(GROUND_FRICTION, 0.98, GROUND_FRICTION);
                    if pos.y < floor - 1e-9 || pos.y > floor + 1e-9 && pos.y < floor + 0.5 {
                        bad.push(format!("угол {k}, поворот {turn}, тик {t}: y {:.10}", pos.y));
                        break;
                    }
                }
            }
        }
        clear();
        assert!(bad.is_empty(), "{} случаев:\n{}", bad.len(), bad.iter().take(10).cloned().collect::<Vec<_>>().join("\n"));
    }

}
