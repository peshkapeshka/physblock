//! Сохранность построек: что не даёт телу пропасть, когда мир вокруг него загружается,
//! выгружается или закрывается.
//!
//! В файлах мира тело — это невидимые display-сущности (вид, поза) и блоки участка (содержимое).
//! Они лежат в разных местах и попадают на диск порознь, поэтому:
//!
//! * `restore_missing` — после загрузки пустая клетка участка значит «блок туда не дошёл», а не
//!   «блок сломали»: блок возвращается на участок по виду тела;
//! * `save` / `unwritten` — запись участка, которую выход из мира застал до загрузки чанков,
//!   лежит в `physblock/unwritten.nbt` вместе с содержимым сундуков и доделывается при входе;
//! * `relink` — чанк тела выгрузился и загрузился: его display-сущности те же, но ссылки новые;
//! * `heal` — display тела пропали, пока само тело живо: они создаются заново;
//! * `hold_at_edge` — тело на краю загруженного мира стоит и ждёт, а не падает сквозь него.

use super::*;
use mod_api::{Compound, Tag};

/// Блоки, которые ещё не встали на участок: клетка тела, состояние, данные блок-сущности.
pub(crate) type Cells = Vec<(IVec3, BlockState, Option<Compound>)>;

/// Незаконченные записи участков из прошлой игры в этом мире.
#[derive(Default)]
struct Store {
    /// Файл мира, к которому относится остальное.
    file: Option<std::path::PathBuf>,
    /// (измерение, начало участка) → клетки: состояние строкой и данные.
    cells: HashMap<(String, IVec3), Vec<(IVec3, String, Option<Compound>)>>,
    /// Display-сущности, которые надо убрать, когда их чанк загрузится.
    gone: HashSet<u64>,
}

static STORE: LazyLock<Mutex<Store>> = LazyLock::new(|| Mutex::new(Store::default()));

fn store() -> std::sync::MutexGuard<'static, Store> {
    STORE.lock().unwrap_or_else(|e| e.into_inner())
}

fn ints(v: IVec3) -> Tag {
    Tag::IntArray(v.to_array().to_vec())
}

fn cell_of(t: Option<&Tag>) -> Option<IVec3> {
    match t? {
        Tag::IntArray(v) if v.len() == 3 => Some(IVec3::new(v[0], v[1], v[2])),
        _ => None,
    }
}

fn text_of(t: Option<&Tag>) -> Option<String> {
    match t? {
        Tag::String(s) => s.to_string().ok(),
        _ => None,
    }
}

impl Store {
    fn encode(&self) -> Compound {
        let mut root = Compound::new();
        let mut list = Vec::new();
        for ((dim, base), cells) in &self.cells {
            let mut entry = Compound::new();
            entry.insert("dim".into(), Tag::String(dim.as_str().into()));
            entry.insert("base".into(), ints(*base));
            let cells = cells
                .iter()
                .map(|(at, state, data)| {
                    let mut c = Compound::new();
                    c.insert("at".into(), ints(*at));
                    c.insert("state".into(), Tag::String(state.as_str().into()));
                    if let Some(d) = data {
                        c.insert("data".into(), Tag::Compound(d.clone()));
                    }
                    Tag::Compound(c)
                })
                .collect();
            entry.insert("cells".into(), Tag::List(cells));
            list.push(Tag::Compound(entry));
        }
        root.insert("plots".into(), Tag::List(list));
        let mut gone: Vec<i64> = self.gone.iter().map(|u| *u as i64).collect();
        gone.sort_unstable();
        root.insert("gone".into(), Tag::LongArray(gone));
        root
    }

    fn decode(&mut self, root: &Compound) {
        if let Some(Tag::List(list)) = root.get(&"plots".into()) {
            for e in list {
                let Tag::Compound(e) = e else { continue };
                let (Some(dim), Some(base)) = (text_of(e.get(&"dim".into())), cell_of(e.get(&"base".into()))) else { continue };
                let Some(Tag::List(cells)) = e.get(&"cells".into()) else { continue };
                let cells = cells
                    .iter()
                    .filter_map(|c| {
                        let Tag::Compound(c) = c else { return None };
                        let data = match c.get(&"data".into()) {
                            Some(Tag::Compound(d)) => Some(d.clone()),
                            _ => None,
                        };
                        Some((cell_of(c.get(&"at".into()))?, text_of(c.get(&"state".into()))?, data))
                    })
                    .collect();
                self.cells.insert((dim, base), cells);
            }
        }
        if let Some(Tag::LongArray(gone)) = root.get(&"gone".into()) {
            self.gone.extend(gone.iter().map(|u| *u as u64));
        }
    }
}

/// Открыт мир с папкой `dir`: прочитать его незаконченные записи, если они ещё не прочитаны.
pub(crate) fn bind_world(dir: Option<std::path::PathBuf>) {
    let file = dir.map(|d| d.join("physblock").join("unwritten.nbt"));
    let mut s = store();
    if s.file == file {
        return;
    }
    *s = Store { file: file.clone(), ..Store::default() };
    let Some(bytes) = file.and_then(|f| std::fs::read(f).ok()) else { return };
    match Tag::from_network_bytes(&bytes, Some(u64::MAX)) {
        Ok((Tag::Compound(root), _)) => s.decode(&root),
        _ => eprintln!("physblock: physblock/unwritten.nbt не читается, пропущен"),
    }
}

/// Мир закрыт: при следующем входе файл читается заново.
pub(crate) fn close() {
    *store() = Store::default();
}

/// Записать на диск всё, что ещё не дошло до участков. Зовут при каждом сохранении мира.
pub(crate) fn save(host: &dyn ServerHost, st: &State) {
    let mut s = store();
    let Some(file) = s.file.clone() else { return };
    // Записи прошлой игры, до тел которых никто не дошёл, остаются в файле.
    let mut now = Store { file: None, cells: s.cells.clone(), gone: s.gone.clone() };
    for (dim, world) in &st.worlds {
        for job in &world.jobs {
            if let Some((base, cells)) = job.unwritten() {
                let cells = cells.iter().filter_map(|(at, state, data)| Some((*at, host.block_state_string(*state)?, data.clone()))).collect();
                now.cells.insert((dim.clone(), base), cells);
            }
        }
    }
    if now.cells.is_empty() && now.gone.is_empty() {
        let _ = std::fs::remove_file(&file);
        return;
    }
    s.gone = now.gone.clone();
    drop(s);
    let Ok(bytes) = Tag::Compound(now.encode()).to_network_bytes() else {
        eprintln!("physblock: незаконченные участки не записались");
        return;
    };
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    // Сначала во временный файл: оборванная запись не испортит прежнюю.
    let tmp = file.with_extension("tmp");
    if std::fs::write(&tmp, bytes).and_then(|()| std::fs::rename(&tmp, &file)).is_err() {
        eprintln!("physblock: незаконченные участки не записались");
    }
}

/// Display-сущность `uid` больше не нужна, но сейчас её не достать.
pub(crate) fn forget(uid: u64) {
    if uid != 0 {
        store().gone.insert(uid);
    }
}

/// Блоки, которые прошлая игра не успела поставить на участок `base`.
pub(crate) fn unwritten(host: &dyn ServerHost, dim: &str, base: IVec3) -> Option<Cells> {
    let cells = store().cells.remove(&(dim.to_owned(), base))?;
    Some(cells.into_iter().filter_map(|(at, state, data)| Some((at, host.block_state_id(&state)?, data))).collect())
}

/// Убрать display-сущность блока тела. Её чанк выгружен — убрать, когда загрузится: иначе она
/// вернулась бы отдельным телом.
pub(crate) fn drop_display(host: &mut dyn ServerHost, uid: u64, display: DisplayRef) {
    if !display.entity().discard(host) {
        forget(uid);
    }
}

/// Надо ли убрать загрузившуюся сущность `uid`: её блока на теле уже нет.
pub(crate) fn is_gone(uid: u64) -> bool {
    store().gone.remove(&uid)
}

/// Вернуть на участок блоки тел, которых там нет, хотя вид тела их помнит. Возвращает, сколько
/// клеток поставлено.
pub(crate) fn restore_missing(host: &mut dyn ServerHost, dim: &str, level: LevelRef, world: &LevelWorld, base: IVec3) -> usize {
    let mut put: Cells = Vec::new();
    let mut whole = 0;
    for sub in world.subs.values().filter(|s| s.plot == Some(base) && s.train.is_none()) {
        whole += sub.visuals.len();
        for v in &sub.visuals {
            let Some(real) = level.block_state(&*host, arr_i(base + v.local)) else { continue };
            if is_air(&block_id(&*host, real)) && !is_air(&block_id(&*host, v.state)) {
                put.push((v.local, v.state, None));
            }
        }
    }
    if put.is_empty() {
        return 0;
    }
    let n = put.len();
    eprintln!("physblock: на участке {base} не было {n} из {whole} блоков постройки, они поставлены заново");
    plotsrv::put_blocks(host, dim, level, base, put);
    n
}

/// Чанки, которые задевает тело (с запасом `margin` блоков), загружены.
pub(crate) fn around_loaded(scene: &Scene, id: u64, margin: f64, chunk: &dyn Fn([i32; 2]) -> bool) -> bool {
    let Some((lo, hi)) = scene.body_aabb(id) else { return true };
    let (lo, hi) = (lo - margin, hi + margin);
    // Улетевшее или огромное тело не держим: его чанки не пересчитать.
    if !(hi - lo).cmple(DVec3::splat(1024.0)).all() {
        return true;
    }
    let at = |v: f64| (v / 16.0).floor() as i32;
    (at(lo.x)..=at(hi.x)).all(|x| (at(lo.z)..=at(hi.z)).all(|z| chunk([x, z])))
}

/// Мир вплотную к телу прочитан целиком: нет секций, которые ещё ждут загрузки.
pub(crate) fn ground_known(world: &LevelWorld, id: u64) -> bool {
    if world.provisional.is_empty() {
        return true;
    }
    let Some((lo, hi)) = world.scene.body_aabb(id) else { return true };
    let (lo, hi) = (lo - 1.0, hi + 1.0);
    // Выше и ниже измерения блоков нет: там секция не прочитается никогда.
    let (bottom, top) = (world.scene.kill_y + 128.0, world.top_y);
    !world.provisional.iter().any(|k| {
        let a = (*k * 16).as_dvec3();
        let b = a + 16.0;
        a.y < top && b.y > bottom && a.cmplt(hi).all() && b.cmpgt(lo).all()
    })
}

/// Тела, вокруг которых мир выгружен, стоят до его загрузки (`wake_saved` отпустит их с прежней
/// скоростью). Земли в выгруженном чанке нет: тело упало бы за мир и удалилось.
pub(crate) fn hold_at_edge(world: &mut LevelWorld, chunk: &dyn Fn([i32; 2]) -> bool) {
    let lost: HashSet<u64> = world
        .subs
        .iter()
        .filter(|(id, s)| s.train.is_none() && !world.waking.contains_key(id) && !around_loaded(&world.scene, **id, 0.0, chunk))
        .map(|(id, _)| world.scene.chain_root(*id))
        .collect();
    if lost.is_empty() {
        return;
    }
    let tick = world.tick;
    let ids: Vec<u64> = world
        .subs
        .iter()
        // Постройку на вагонетке ведёт вагонетка, поезд — путь.
        .filter(|(id, s)| s.train.is_none() && s.cart.is_none() && !world.waking.contains_key(id) && lost.contains(&world.scene.chain_root(**id)))
        .map(|(id, _)| *id)
        .collect();
    for id in ids {
        if world.scene.on_rails(id) || world.scene.body(id).is_none_or(|b| b.carried) {
            continue;
        }
        let speed = (world.scene.linvel(id), world.scene.angvel(id));
        world.scene.set_velocity(id, DVec3::ZERO, DVec3::ZERO);
        world.scene.set_carried(id, true);
        world.waking.insert(id, (tick, speed.0, speed.1));
    }
}

/// Сколько тиков display тела должны отсутствовать, прежде чем создать их заново: два прохода
/// `adopt_saved_bodies`, чтобы загрузка чанка успела закончиться.
const MISSING: u64 = 60;

/// uid блока тела в тегах его display-сущности.
pub(crate) fn uid_of(tags: &[String]) -> Option<u64> {
    tags.iter().find_map(|t| t.strip_prefix("pb").and_then(|s| s.parse().ok()))
}

/// Связать тела с их display-сущностями из `all`: после выгрузки чанка сущности те же, а ссылки
/// новые. Возвращает uid сущностей, которые больше не нужны и убраны.
pub(crate) fn relink(host: &mut dyn ServerHost, world: &mut LevelWorld, all: &[EntityRef]) -> HashSet<u64> {
    let mut owner: HashMap<u64, u64> = HashMap::new();
    for (id, sub) in world.subs.iter().filter(|(_, s)| s.train.is_none()) {
        owner.extend(sub.visuals.iter().filter(|v| v.uid != 0).map(|v| (v.uid, *id)));
    }
    let mut dropped = HashSet::new();
    for &e in all {
        let Some(d) = host.display(e) else { continue };
        let Some(tags) = e.tags(&*host).filter(|t| t.iter().any(|t| t == TAG)) else { continue };
        let Some(uid) = uid_of(&tags) else { continue };
        let Some(sub) = owner.get(&uid).and_then(|id| world.subs.get_mut(id)) else {
            if !world.pending.contains_key(&uid) && is_gone(uid) {
                dropped.insert(uid);
                drop_display(host, uid, d);
            }
            continue;
        };
        let (plot, bearing) = (sub.plot, sub.bearing);
        let Some(v) = sub.visuals.iter_mut().find(|v| v.uid == uid) else { continue };
        match v.display {
            Some(old) if old == d => continue,
            // Вторая копия той же сущности: первая жива, эта лишняя.
            Some(old) if old.entity().position(&*host).is_some() => {
                let _ = e.discard(host);
                continue;
            }
            None if world.pending.contains_key(&uid) => continue, // найдёт `tick_world`
            _ => {}
        }
        v.display = Some(d);
        // Пока сущности не было, тело жило дальше: вид, участок, механизм и скорость — его.
        if d.block_state(&*host) != Some(v.state) {
            let _ = d.set_block_state(host, v.state);
        }
        for t in &tags {
            let stale = match parse_cell_tag("pbq", t) {
                Some(base) => Some(base) != plot,
                None => t.starts_with("pbm") || ["pbbr", "pbbs", "pbbx"].iter().any(|p| bearing.is_none() && t.starts_with(p)),
            };
            if stale {
                let _ = e.remove_tag(host, t);
            }
        }
        if let Some(tag) = plot.map(|base| cell_tag("pbq", base)).filter(|t| !tags.contains(t)) {
            let _ = e.add_tag(host, &tag);
        }
        let _ = d.set_view_range(host, 0.0);
        sub.last_pose = None;
        sub.motion_tag = None;
        sub.bearing_tagged = false;
    }
    dropped
}

/// Создать заново display тел, которые пропали, хотя место тела загружено: без них следующее
/// сохранение мира записало бы его без постройки. `now` — мир закрывается, ждать нельзя.
/// Прежние сущности, если ещё найдутся, лишние: новые получают новые uid.
pub(crate) fn heal(host: &mut dyn ServerHost, dim: &str, level: LevelRef, st: &mut State, now: bool) -> usize {
    let mut lost: Vec<(u64, Vec<usize>)> = Vec::new();
    {
        let Some(world) = st.worlds.get_mut(dim) else { return 0 };
        let tick = world.tick;
        let LevelWorld { scene, subs, pending, .. } = world;
        let loaded = |host: &dyn ServerHost, p: DVec3| {
            let c = (p / 16.0).floor().as_ivec3();
            host.chunk(level, [c.x, c.z]).is_some()
        };
        for (id, sub) in subs.iter_mut().filter(|(_, s)| s.train.is_none()) {
            let Some(pose) = scene.pose(*id) else { continue };
            let missing: Vec<usize> = (0..sub.visuals.len())
                .filter(|i| {
                    let v = &sub.visuals[*i];
                    v.uid != 0 && !pending.contains_key(&v.uid) && v.display.is_none_or(|d| d.entity().position(&*host).is_none())
                })
                .collect();
            let here = loaded(&*host, pose.to_world(sub.anchor)) && missing.iter().all(|i| loaded(&*host, pose.to_world(sub.visuals[*i].local.as_dvec3())));
            if missing.is_empty() || !here {
                sub.missing = None;
            } else if now || tick >= *sub.missing.get_or_insert(tick) + MISSING {
                sub.missing = None;
                lost.push((*id, missing));
            }
        }
    }
    let mut made = 0;
    for (id, missing) in lost {
        let uids: Vec<u64> = missing.iter().map(|_| st.new_uid()).collect();
        let Some(world) = st.worlds.get_mut(dim) else { break };
        let (Some(pose), Some(sub)) = (world.scene.pose(id), world.subs.get_mut(&id)) else { continue };
        eprintln!("physblock: у постройки {id} пропали {} сущностей из {}, они созданы заново", missing.len(), sub.visuals.len());
        for (i, uid) in missing.into_iter().zip(uids) {
            let (anchor, plot) = (sub.anchor, sub.plot);
            let v = &mut sub.visuals[i];
            let Some(text) = host.block_state_string(v.state) else { continue };
            forget(std::mem::replace(&mut v.uid, uid));
            v.display = None;
            let boxes = world.scene.body(id).and_then(|b| b.specs.get(&v.local)).map_or_else(|| vec![[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]], |s| s.boxes.clone());
            summon_visual_at(host, dim, &pose, anchor, v.local, DVec3::ZERO, &text, uid, &boxes, plot);
            world.pending.insert(uid, (id, world.tick));
            made += 1;
        }
        sub.bearing_tagged = false;
        sub.motion_tag = None;
        sub.last_pose = None;
    }
    made
}

/// Тело, от которого отстали блоки `specs`: тот же участок, та же поза, блоки рядом с его
/// блоками. Display-сущности тела могли сохраниться в разных чанках и загрузиться порознь.
pub(crate) fn part_of(world: &LevelWorld, base: IVec3, origin: DVec3, q: DQuat, specs: &[BlockSpec]) -> Option<u64> {
    let first = specs.first()?.local.as_dvec3();
    let at = origin + q * first;
    world.subs.iter().filter(|(_, s)| s.plot == Some(base) && s.train.is_none()).find_map(|(id, _)| {
        let pose = world.scene.pose(*id)?;
        let body = world.scene.body(*id)?;
        let same = pose.rotation.dot(q).abs() > 0.999_9 && pose.to_world(first).distance(at) < 0.3;
        let apart = specs.iter().all(|s| !body.specs.contains_key(&s.local));
        let near = specs.iter().any(|s| physics::neighbors26().any(|d| body.specs.contains_key(&(s.local + d))));
        (same && apart && near).then_some(*id)
    })
}

/// Вернуть телу `id` его отставшие блоки.
pub(crate) fn attach(world: &mut LevelWorld, id: u64, base: IVec3, visuals: Vec<Visual>, specs: Vec<BlockSpec>) {
    let (lo, hi) = specs.iter().fold((IVec3::MAX, IVec3::MIN), |(lo, hi), s| (lo.min(s.local), hi.max(s.local)));
    let Some(body) = world.scene.body(id) else { return };
    let all: Vec<BlockSpec> = body.specs.values().cloned().chain(specs).collect();
    world.scene.set_blocks(id, &all);
    if let Some(sub) = world.subs.get_mut(&id) {
        sub.visuals.extend(visuals);
        sub.last_pose = None;
        sub.bearing_tagged = false;
        sub.rev = next_rev();
    }
    // Их клетки участка сверятся, как у загруженного тела.
    world.jobs.push(plotsrv::Job::new(base, lo, hi, None, world.tick));
}

/// Мир закрывается, последнее сохранение впереди: вернуть телам их display и записать на диск то,
/// что не дошло до участков.
pub(crate) fn before_exit(host: &mut dyn ServerHost, st: &mut State) {
    let dims: Vec<String> = st.worlds.keys().cloned().collect();
    for dim in dims {
        let Some(level) = level_of(&*host, &dim) else { continue };
        let Some(all) = level.all_entities(&*host) else { continue };
        if let Some(world) = st.worlds.get_mut(&dim) {
            relink(host, world, &all);
        }
        heal(host, &dim, level, st, true);
    }
    save(&*host, st);
    close();
}


#[cfg(test)]
#[path = "keep_tests.rs"]
mod tests;
