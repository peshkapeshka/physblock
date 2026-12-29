//! Участки: настоящие блоки тел.
//!
//! У каждого тела есть участок — место далеко в том же уровне (x, z ≥ 20 000 000, высоко
//! над рельефом), где его блоки стоят настоящими блоками, со своими блок-сущностями, в
//! принудительно загруженных чанках. Блок тела `local` стоит на участке в `base + local`.
//! Поэтому сундуки хранят вещи, печи плавят, двери открываются, а редстоун и поршни
//! работают как в обычном мире. Тело в мире — только вид (display-сущности) и физика;
//! изменение блока на участке переносится на тело.
//!
//! Части распавшегося тела остаются на том же участке: участок может держать несколько тел.

use rapier3d_f64::glamx::{DVec3, IVec3};
use std::sync::Mutex;

/// Начало области участков (кратно 16).
pub const X0: i32 = 20_000_000;
pub const Z0: i32 = 20_000_000;
/// Шаг сетки участков.
pub const SLOT: i32 = 512;
/// Участков по каждой оси: последний кончается до 29 000 000, внутри границы мира.
pub const SLOTS: u64 = 17_000;
/// Сколько вокруг тела на участке расчищается (место для новых блоков).
pub const MARGIN: i32 = 8;

/// Лежит ли точка в области участков (быстрая проверка для каждого изменения блока).
pub fn in_area(x: i32, z: i32) -> bool {
    x >= X0 && z >= Z0
}

/// Начало участка для тела: свободный слот (первый по `seed`, дальше — следующие хеши),
/// высота так, чтобы клетки тела `lo..=hi` с запасом `MARGIN` легли в уровень
/// `[min_y, max_y)`, как можно выше (над рельефом). Слот сразу помечается занятым.
pub fn base(dim: &str, seed: u64, lo: IVec3, hi: IVec3, min_y: i32, max_y: i32) -> IVec3 {
    let top = max_y - 1 - MARGIN;
    let y = (top - hi.y).max(min_y + MARGIN - lo.y);
    let mut occ = OCCUPANCY.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = seed;
    let (sx, sz) = loop {
        h = h.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (h >> 29);
        let slot = ((h % SLOTS) as i32, ((h / SLOTS) % SLOTS) as i32);
        // Слотов 17 000² — свободный находится почти всегда с первой попытки.
        if !occ.taken.contains(&(dim.to_string(), slot.0, slot.1)) {
            break slot;
        }
    };
    occ.taken.insert((dim.to_string(), sx, sz));
    occ.save();
    IVec3::new(X0 + sx * SLOT + SLOT / 2, y, Z0 + sz * SLOT + SLOT / 2)
}

// ───────────────────────── занятость участков ─────────────────────────
//
// Какие слоты заняты, хранится в папке мира (`physblock/plots.txt`): тело может лежать в
// незагруженной части мира, и без записи его слот выдался бы новому телу — два тела
// писали бы блоки в одни и те же клетки.

#[derive(Default)]
struct Occupancy {
    /// Файл мира, к которому относится `taken`.
    file: Option<std::path::PathBuf>,
    /// (измерение, слот x, слот z).
    taken: std::collections::BTreeSet<(String, i32, i32)>,
}

static OCCUPANCY: Mutex<Occupancy> = Mutex::new(Occupancy { file: None, taken: std::collections::BTreeSet::new() });

impl Occupancy {
    fn save(&self) {
        let Some(file) = &self.file else { return };
        let mut text = String::new();
        for (dim, x, z) in &self.taken {
            text.push_str(&format!("{dim} {x} {z}\n"));
        }
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        // Сначала во временный файл: оборванная запись не испортит список.
        let tmp = file.with_extension("tmp");
        if std::fs::write(&tmp, text).is_ok() {
            let _ = std::fs::rename(&tmp, file);
        }
    }
}

/// Открыт мир с папкой `world_dir` (None — мира нет): прочитать его список занятых слотов,
/// если он ещё не прочитан. Вызывать перед выдачей и освобождением участков.
pub fn bind_world(world_dir: Option<std::path::PathBuf>) {
    let file = world_dir.map(|d| d.join("physblock").join("plots.txt"));
    let mut occ = OCCUPANCY.lock().unwrap_or_else(|e| e.into_inner());
    if occ.file == file {
        return;
    }
    occ.taken.clear();
    if let Some(text) = file.as_ref().and_then(|f| std::fs::read_to_string(f).ok()) {
        occ.taken = parse_taken(&text);
    }
    occ.file = file;
}

fn parse_taken(text: &str) -> std::collections::BTreeSet<(String, i32, i32)> {
    text.lines()
        .filter_map(|l| {
            let mut it = l.split_whitespace();
            let dim = it.next()?.to_string();
            Some((dim, it.next()?.parse().ok()?, it.next()?.parse().ok()?))
        })
        .collect()
}

/// Слот участка с началом `base`.
pub fn slot_of(base: IVec3) -> (i32, i32) {
    ((base.x - X0).div_euclid(SLOT), (base.z - Z0).div_euclid(SLOT))
}

/// Участок с началом `base` занят (тело загружено из сохранения, сделанного до учёта).
pub fn mark(dim: &str, base: IVec3) {
    let (x, z) = slot_of(base);
    let mut occ = OCCUPANCY.lock().unwrap_or_else(|e| e.into_inner());
    if occ.taken.insert((dim.to_string(), x, z)) {
        occ.save();
    }
}

/// Участком с началом `base` больше никто не пользуется.
pub fn free(dim: &str, base: IVec3) {
    crate::controls::forget(dim, base);
    let (x, z) = slot_of(base);
    let mut occ = OCCUPANCY.lock().unwrap_or_else(|e| e.into_inner());
    if occ.taken.remove(&(dim.to_string(), x, z)) {
        occ.save();
    }
}

/// Изменение блока на участке, пойманное хуком `block_changed`.
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    pub pos: IVec3,
}

static CHANGES: Mutex<Vec<Change>> = Mutex::new(Vec::new());
/// Не больше стольких изменений в очереди (редстоун-часы на большом теле).
const MAX_CHANGES: usize = 65_536;

/// Участки разных тел не пересекаются, поэтому измерение не нужно: тело найдётся по клетке.
pub fn push_change(pos: IVec3) {
    let mut q = CHANGES.lock().unwrap_or_else(|e| e.into_inner());
    if q.len() < MAX_CHANGES {
        q.push(Change { pos });
    }
}

pub fn take_changes() -> Vec<Change> {
    std::mem::take(&mut *CHANGES.lock().unwrap_or_else(|e| e.into_inner()))
}

/// Где тело сейчас: для проверки, дотягивается ли игрок до меню блока на его участке.
#[derive(Clone, Debug)]
pub struct Reach {
    pub dim: String,
    /// Клетки участка тела (включительно).
    pub lo: IVec3,
    pub hi: IVec3,
    pub base: IVec3,
    /// Поза тела: мировые координаты клетки участка `p` — `origin + rotation * (p - base)`.
    pub pose: crate::physics::BodyPose,
    /// Постройка механизма Create, а не физическое тело.
    pub rides: bool,
}

static REACH: Mutex<Vec<Reach>> = Mutex::new(Vec::new());

pub fn publish_reach(dim: &str, list: Vec<Reach>) {
    let mut r = REACH.lock().unwrap_or_else(|e| e.into_inner());
    r.retain(|x| x.dim != dim);
    r.extend(list);
}

pub fn clear_reach() {
    REACH.lock().unwrap_or_else(|e| e.into_inner()).clear();
}

/// Точка участка `p` в мире: где она сейчас у тела (с запасом в пару блоков вокруг его
/// клеток). None — точка не у тела.
pub fn plot_to_world(p: [f64; 3]) -> Option<(String, DVec3)> {
    let q = DVec3::from_array(p);
    if !in_area(q.x.floor() as i32, q.z.floor() as i32) {
        return None;
    }
    let r = REACH.lock().unwrap_or_else(|e| e.into_inner());
    let found = r.iter().find(|x| q.cmpge(x.lo.as_dvec3() - 2.0).all() && q.cmple(x.hi.as_dvec3() + 3.0).all())?;
    Some((found.dim.clone(), found.pose.to_world(q - found.base.as_dvec3())))
}

/// Тело измерения `dim`, чья клетка стоит на участке в `p`: (начало участка, поза).
pub fn body_at(dim: &str, p: IVec3) -> Option<(IVec3, crate::physics::BodyPose)> {
    let r = REACH.lock().unwrap_or_else(|e| e.into_inner());
    let found = r.iter().find(|x| x.dim == dim && p.cmpge(x.lo - 2).all() && p.cmple(x.hi + 2).all())?;
    Some((found.base, found.pose.clone()))
}

/// Сервер: стоит ли клетка участка `p` на постройке механизма Create.
pub fn rides(dim: &str, p: IVec3) -> bool {
    let r = REACH.lock().unwrap_or_else(|e| e.into_inner());
    r.iter().any(|x| x.rides && x.dim == dim && p.cmpge(x.lo).all() && p.cmple(x.hi).all())
}

/// Середина блока `p` в мире: у блока на участке — там, где стоит его тело.
pub fn seen_center(p: IVec3) -> DVec3 {
    let c = p.as_dvec3() + 0.5;
    plot_to_world(c.to_array()).map_or(c, |(_, w)| w)
}

/// Частицы от блока на участке: место у тела и разброс (без числа — направление).
pub fn shown_particles(at: [f64; 3], spread: [f64; 3], count: i32) -> Option<([f64; 3], [f64; 3])> {
    let (_, to) = plot_to_world(at)?;
    if count != 0 {
        return Some((to.to_array(), spread));
    }
    let q = DVec3::from_array(at);
    let r = REACH.lock().unwrap_or_else(|e| e.into_inner());
    let pose = &r.iter().find(|x| q.cmpge(x.lo.as_dvec3() - 2.0).all() && q.cmple(x.hi.as_dvec3() + 3.0).all())?.pose;
    Some((to.to_array(), (pose.rotation * DVec3::from_array(spread)).to_array()))
}

/// Поршень на участке двигает блоки (хук `piston_pre`).
#[derive(Clone, Debug)]
pub struct PistonMove {
    pub piston: IVec3,
    pub direction: IVec3,
    pub extending: bool,
    pub push: Vec<IVec3>,
}

static PISTONS: Mutex<Vec<PistonMove>> = Mutex::new(Vec::new());

pub fn push_piston(m: PistonMove) {
    let mut q = PISTONS.lock().unwrap_or_else(|e| e.into_inner());
    if q.len() < 4096 {
        q.push(m);
    }
}

pub fn take_pistons() -> Vec<PistonMove> {
    std::mem::take(&mut *PISTONS.lock().unwrap_or_else(|e| e.into_inner()))
}

/// Сундук на участке открылся или закрылся (центр его клетки на участке).
#[derive(Clone, Debug)]
pub struct LidEvent {
    pub at: DVec3,
    pub open: bool,
}

static LIDS: Mutex<Vec<LidEvent>> = Mutex::new(Vec::new());

pub fn push_lid(e: LidEvent) {
    let mut q = LIDS.lock().unwrap_or_else(|e| e.into_inner());
    if q.len() < 256 {
        q.push(e);
    }
}

pub fn take_lids() -> Vec<LidEvent> {
    std::mem::take(&mut *LIDS.lock().unwrap_or_else(|e| e.into_inner()))
}

/// Звук, прозвучавший на участке: его надо проиграть у тела.
#[derive(Clone, Debug)]
pub struct Echo {
    pub dim: String,
    pub at: DVec3,
    pub sound: String,
    pub source: mod_api::SoundSource,
    pub volume: f32,
    pub pitch: f32,
}

static ECHOES: Mutex<Vec<Echo>> = Mutex::new(Vec::new());

pub fn push_echo(e: Echo) {
    let mut q = ECHOES.lock().unwrap_or_else(|e| e.into_inner());
    if q.len() < 256 {
        q.push(e);
    }
}

/// Звуки участков измерения `dim`: играть их можно только в его тике.
pub fn take_echoes(dim: &str) -> Vec<Echo> {
    ECHOES.lock().unwrap_or_else(|e| e.into_inner()).extract_if(.., |e| e.dim == dim).collect()
}

/// Насколько далеко от глаз игрок держит открытым меню блока (ванильный предел 4.5 + 4).
const MENU_REACH: f64 = 8.5;

/// Меню блока на участке `pos`: открыто ли оно ещё для игрока с глазами `eye` (в мире).
/// None — `pos` не на участке тела, решает ваниль.
pub fn menu_in_reach(pos: [i32; 3], eye: [f64; 3]) -> Option<bool> {
    if !in_area(pos[0], pos[2]) {
        return None;
    }
    let p = IVec3::from_array(pos);
    let r = REACH.lock().unwrap_or_else(|e| e.into_inner());
    let found = r.iter().find(|x| p.cmpge(x.lo).all() && p.cmple(x.hi).all())?;
    let center = found.pose.to_world((p - found.base).as_dvec3() + 0.5);
    Some(center.distance(DVec3::from_array(eye)) <= MENU_REACH)
}

/// Глаза игрока `eye` (в мире), перенесённые на участок тела, где стоит блок меню `pos`:
/// игра проверяет досягаемость меню при каждом клике по нему по расстоянию от глаз до блока,
/// и на время клика игрок как бы стоит у блока на участке так же, как стоит у тела.
/// None — блок не на участке тела или тело далеко.
pub fn menu_eye(pos: [i32; 3], eye: [f64; 3]) -> Option<[f64; 3]> {
    if !in_area(pos[0], pos[2]) {
        return None;
    }
    let p = IVec3::from_array(pos);
    let r = REACH.lock().unwrap_or_else(|e| e.into_inner());
    let found = r.iter().find(|x| p.cmpge(x.lo).all() && p.cmple(x.hi).all())?;
    let e = DVec3::from_array(eye);
    let center = found.pose.to_world((p - found.base).as_dvec3() + 0.5);
    if center.distance(e) > MENU_REACH {
        return None;
    }
    Some((found.base.as_dvec3() + found.pose.to_local(e)).to_array())
}

// ───────────────────────── чанки участков у игроков ─────────────────────────
//
// Игрок рядом с телом получает чанки его участка, как обычные чанки мира: у клиента есть
// настоящие блоки и блок-сущности тела, и их рисуют и обслуживают их собственные моды.

/// Ближе — чанки участка отправляются игроку, ещё на чанк дальше — забираются. Дальше этого, если
/// игрок и мир видит дальше: иначе у ещё видимой постройки пропадали бы сундуки и глохла песня.
const STREAM_NEAR: f64 = 128.0;

fn stream_near(view: i32) -> f64 {
    STREAM_NEAR.max(view as f64 * 16.0)
}

/// Лежит ли чанк в области участков.
pub fn chunk_in_area(x: i32, z: i32) -> bool {
    in_area(x.saturating_mul(16), z.saturating_mul(16))
}

/// Какие чанки участков нужны игроку в точке `at` измерения `dim` с дальностью обзора `view` чанков,
/// если у него уже есть `has`: (отправить, забрать).
pub fn stream_chunks(dim: &str, at: [f64; 3], view: i32, has: &[(i32, i32)]) -> (Vec<(i32, i32)>, Vec<(i32, i32)>) {
    let (at, reach) = (DVec3::from_array(at), stream_near(view));
    let (mut near, mut keep) = (std::collections::BTreeSet::new(), std::collections::BTreeSet::new());
    {
        let r = REACH.lock().unwrap_or_else(|e| e.into_inner());
        for b in r.iter().filter(|b| b.dim == dim) {
            let p = b.pose.to_local(at);
            let q = p.clamp((b.lo - b.base).as_dvec3(), (b.hi - b.base).as_dvec3() + 1.0);
            let d = p.distance(q);
            if d > reach + 16.0 {
                continue;
            }
            for x in b.lo.x >> 4..=b.hi.x >> 4 {
                for z in b.lo.z >> 4..=b.hi.z >> 4 {
                    keep.insert((x, z));
                    if d <= reach {
                        near.insert((x, z));
                    }
                }
            }
        }
    }
    let add = near.into_iter().filter(|c| !has.contains(c)).collect();
    let drop = has.iter().copied().filter(|&(x, z)| chunk_in_area(x, z) && !keep.contains(&(x, z))).collect();
    (add, drop)
}

thread_local! {
    /// Чанки участков, спрятанные от проверки «вышло из обзора» на время тика сети: (соединение, чанки).
    static HIDDEN: std::cell::RefCell<Vec<(u32, Vec<(i32, i32)>)>> = const { std::cell::RefCell::new(Vec::new()) };
}

pub fn hide_chunks(list: Vec<(u32, Vec<(i32, i32)>)>) {
    HIDDEN.with(|h| *h.borrow_mut() = list);
}

pub fn unhide_chunks() -> Vec<(u32, Vec<(i32, i32)>)> {
    HIDDEN.with(|h| std::mem::take(&mut *h.borrow_mut()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plot_chunks_follow_the_body_and_the_player() {
        let pose = crate::physics::BodyPose { origin: DVec3::new(100.0, 64.0, 0.0), rotation: Default::default(), com_local: DVec3::ZERO };
        let base = IVec3::new(X0 + 256, 250, Z0 + 270);
        publish_reach("stream", vec![Reach { dim: "stream".into(), lo: base, hi: base + IVec3::splat(3), base, pose, rides: false }]);
        let (cx, cz) = (base.x >> 4, base.z >> 4);
        let both = vec![(cx, cz), (cx, cz + 1)];
        assert_eq!(stream_chunks("stream", [90.0, 64.0, 0.0], 8, &[]), (both.clone(), vec![]));
        assert_eq!(stream_chunks("other", [90.0, 64.0, 0.0], 8, &[]), (vec![], vec![]));
        // Уже отправленные и чанки мира не трогаются.
        let has = [both[0], both[1], (3, 4)];
        assert_eq!(stream_chunks("stream", [90.0, 64.0, 0.0], 8, &has), (vec![], vec![]));
        // Между двумя порогами — ни отправлять, ни забирать.
        assert_eq!(stream_chunks("stream", [-36.0, 64.0, 0.0], 8, &[]), (vec![], vec![]));
        assert_eq!(stream_chunks("stream", [-36.0, 64.0, 0.0], 8, &has), (vec![], vec![]));
        assert_eq!(stream_chunks("stream", [-60.0, 64.0, 0.0], 8, &has), (vec![], both.clone()));
        // Мир виден на 12 чанков — и участок до них же: на 150 блоках песня с постройки ещё играет.
        assert_eq!(stream_chunks("stream", [-60.0, 64.0, 0.0], 12, &[]), (both.clone(), vec![]));
        assert_eq!(stream_chunks("stream", [-110.0, 64.0, 0.0], 12, &has), (vec![], both.clone()));
        // Мир виден на 2 чанка: постройку всё равно надо успеть прислать.
        assert_eq!(stream_chunks("stream", [90.0, 64.0, 0.0], 2, &[]), (both.clone(), vec![]));
        publish_reach("stream", vec![]);
        assert!(chunk_in_area(cx, cz) && !chunk_in_area(3, 4));
    }

    #[test]
    fn plots_are_far_high_and_inside_the_border() {
        for seed in [0u64, 1, 2, 12345, u64::MAX, 0xDEAD_BEEF] {
            let b = base("t:old", seed, IVec3::new(0, 0, 0), IVec3::new(10, 20, 10), -64, 320);
            assert!(b.x >= X0 && b.z >= Z0 && b.x < 29_500_000 && b.z < 29_500_000, "{b}");
            assert_eq!(b.y + 20 + MARGIN, 319);
            assert!(in_area(b.x - 200, b.z - 200));
        }
        // Высокое тело в низком уровне — снизу хватает запаса.
        let b = base("t:old", 7, IVec3::new(0, -5, 0), IVec3::new(0, 200, 0), 0, 128);
        assert_eq!(b.y - 5, MARGIN);
        assert!(!in_area(0, 0));
    }

    #[test]
    fn menu_reach_follows_the_body() {
        let pose = crate::physics::BodyPose { origin: DVec3::new(100.0, 64.0, 0.0), rotation: Default::default(), com_local: DVec3::ZERO };
        let base = IVec3::new(X0 + 256, 250, Z0 + 256);
        publish_reach("t", vec![Reach { dim: "t".into(), lo: base, hi: base + IVec3::splat(3), base, pose, rides: false }]);
        let chest = (base + IVec3::new(1, 0, 1)).to_array();
        assert_eq!(menu_in_reach(chest, [101.5, 66.0, 1.5]), Some(true));
        assert_eq!(menu_in_reach(chest, [130.0, 66.0, 1.5]), Some(false));
        assert_eq!(menu_in_reach([5, 64, 5], [5.0, 65.0, 5.0]), None);
        // На участке глаза стоят у сундука так же, как у тела в мире.
        let e = menu_eye(chest, [101.5, 66.0, 1.5]).unwrap();
        assert_eq!(e, [base.x as f64 + 1.5, base.y as f64 + 2.0, base.z as f64 + 1.5]);
        assert_eq!(menu_eye(chest, [130.0, 66.0, 1.5]), None);
        // Звук у сундука на участке звучит у сундука на теле.
        let (dim, at) = plot_to_world([chest[0] as f64 + 0.5, chest[1] as f64 + 0.5, chest[2] as f64 + 0.5]).unwrap();
        assert_eq!((dim.as_str(), at), ("t", DVec3::new(101.5, 64.5, 1.5)));
        assert_eq!(plot_to_world([1.0, 64.0, 1.0]), None);
        clear_reach();
    }
}

#[cfg(test)]
mod occupancy_tests {
    use super::*;

    #[test]
    fn taken_slot_is_not_given_again() {
        bind_world(None);
        let a = base("t:occ", 42, IVec3::ZERO, IVec3::splat(3), -64, 320);
        let b = base("t:occ", 42, IVec3::ZERO, IVec3::splat(3), -64, 320);
        assert_ne!(slot_of(a), slot_of(b), "один и тот же seed — разные слоты");
        free("t:occ", a);
        let c = base("t:occ", 42, IVec3::ZERO, IVec3::splat(3), -64, 320);
        assert_eq!(slot_of(a), slot_of(c), "освобождённый слот выдаётся снова");
        assert!(in_area(a.x, a.z) && a.x < 29_000_000 && a.z < 29_000_000);
    }

    #[test]
    fn taken_list_parses() {
        let t = parse_taken("minecraft:overworld 1 2\nbad line\nminecraft:the_nether 3 4\n");
        assert_eq!(t.len(), 2);
        assert!(t.contains(&("minecraft:overworld".to_string(), 1, 2)));
    }
}

// На время штатного lan_hub_click переносим глаза гостя к участку.
// Вложенные вызовы оставляют независимые записи, включая клики без переноса.
std::thread_local! {
    static MENU_MOVES: std::cell::RefCell<Vec<Option<(usize, [f64; 3])>>> =
        const { std::cell::RefCell::new(Vec::new()) };
}
pub fn begin_menu_click(moved: Option<(usize, [f64; 3])>) {
    MENU_MOVES.with(|stack| stack.borrow_mut().push(moved));
}
pub fn end_menu_click() -> Option<(usize, [f64; 3])> {
    MENU_MOVES.with(|stack| stack.borrow_mut().pop().flatten())
}
