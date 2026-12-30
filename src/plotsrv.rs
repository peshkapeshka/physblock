//! Сервер: участки тел (что это — в plot.rs).
//!
//! * `run_jobs` — загрузить чанки участка, расчистить его и поставить блоки тела;
//! * `apply_changes` — изменения блоков на участке (пойманные хуком `block_changed`)
//!   перенести на тела: вид, форму, физику; новый блок рядом с телом — к телу;
//! * `pull_items` — предметы, выпавшие на участке, перенести к телу в мир;
//! * `use_on` / `break_at` — клик игрока по телу выполняет фейковый игрок на участке;
//! * `release` — убрать блоки тела с участка, когда тела больше нет.

use super::*;
use mod_api::Compound;
use std::sync::atomic::{AtomicU32, Ordering};

/// Команда мода; неудачные пишутся в лог игры (не больше 100 за запуск).
pub(crate) fn run_logged(host: &mut dyn ServerHost, line: &str) -> bool {
    static FAILED: AtomicU32 = AtomicU32::new(0);
    let ok = host.commands().run_command(line);
    if !ok && FAILED.fetch_add(1, Ordering::Relaxed) < 100 {
        eprintln!("physblock: команда не выполнена: {line}");
    }
    ok
}

/// Участок, который ждёт загрузки чанков.
pub(crate) struct Job {
    base: IVec3,
    /// Локальные границы тела (включительно).
    lo: IVec3,
    hi: IVec3,
    /// Что поставить на участок. None — участок уже заполнен (тело из сохранения).
    write: Option<Vec<(IVec3, BlockState, Option<Compound>)>>,
    /// Тик, когда участок последний раз просили загрузить.
    asked: u64,
    forced: bool,
    /// Запись осталась от прошлой игры: если участок уже заполнен, она не нужна.
    resumed: bool,
    /// Тик, когда загруженный участок впервые оказался пустым.
    empty: Option<u64>,
}

/// Столько тиков ждать, что пустой участок всё-таки прочитается с диска, прежде чем ставить блоки
/// постройки заново.
const EMPTY_WAIT: u64 = 60;

impl Job {
    pub fn new(base: IVec3, lo: IVec3, hi: IVec3, write: Option<Vec<(IVec3, BlockState, Option<Compound>)>>, tick: u64) -> Self {
        Job { base, lo, hi, write, asked: tick, forced: false, resumed: false, empty: None }
    }

    /// Запись, которую прошлая игра не успела закончить.
    pub fn resumed(base: IVec3, lo: IVec3, hi: IVec3, write: crate::keep::Cells, tick: u64) -> Self {
        Job { resumed: true, ..Job::new(base, lo, hi, Some(write), tick) }
    }

    /// Блоки, которых на участке ещё нет: они есть только в памяти.
    pub fn unwritten(&self) -> Option<(IVec3, &crate::keep::Cells)> {
        Some((self.base, self.write.as_ref()?))
    }
}

/// Мировые границы области участка вокруг тела (с запасом).
pub(crate) fn area(base: IVec3, lo: IVec3, hi: IVec3) -> (IVec3, IVec3) {
    (base + lo - plot::MARGIN, base + hi + plot::MARGIN)
}

pub(crate) fn forceload(host: &mut dyn ServerHost, dim: &str, a: IVec3, b: IVec3, add: bool) {
    let verb = if add { "add" } else { "remove" };
    host.commands().run_command(&format!("execute in {dim} run forceload {verb} {} {} {} {}", a.x, a.z, b.x, b.z));
}

pub(crate) fn chunks_loaded(host: &dyn ServerHost, level: LevelRef, a: IVec3, b: IVec3) -> bool {
    for cx in a.x.div_euclid(16)..=b.x.div_euclid(16) {
        for cz in a.z.div_euclid(16)..=b.z.div_euclid(16) {
            if host.chunk(level, [cx, cz]).is_none() {
                return false;
            }
        }
    }
    true
}

/// Расчистить область (воздухом, командой fill кусками до 32³).
fn clear_area(host: &mut dyn ServerHost, dim: &str, a: IVec3, b: IVec3) {
    let mut x = a.x;
    while x <= b.x {
        let mut y = a.y;
        while y <= b.y {
            let mut z = a.z;
            while z <= b.z {
                let e = IVec3::new((x + 31).min(b.x), (y + 31).min(b.y), (z + 31).min(b.z));
                host.commands().run_command(&format!(
                    "execute in {dim} run fill {} {} {} {} {} {} minecraft:air",
                    x, y, z, e.x, e.y, e.z
                ));
                z += 32;
            }
            y += 32;
        }
        x += 32;
    }
}

/// Флаги записи блоков участка: без обновления соседей (иначе факел, поставленный раньше
/// своей опоры, отвалится) и без высыпания содержимого.
fn quiet() -> BlockUpdateFlags {
    BlockUpdateFlags::CLIENTS | BlockUpdateFlags::KNOWN_SHAPE | BlockUpdateFlags::SUPPRESS_DROPS
}

/// Поставить блоки `write` на участок `base` с их содержимым, хрупкие — последними.
pub(crate) fn put_blocks(host: &mut dyn ServerHost, dim: &str, level: LevelRef, base: IVec3, mut write: crate::keep::Cells) {
    write.sort_by_key(|(_, s, _)| contraption::brittle_state(&*host, *s));
    for (local, state, _) in &write {
        let _ = level.set_block(host, arr_i(base + *local), *state, quiet());
    }
    for (local, state, data) in &write {
        if let Some(data) = data.clone() {
            put_data(host, dim, level, base + *local, *state, data);
        }
    }
    // Всё стоит — теперь редстоун пересчитывается, как после обычной установки:
    // провода, повторители, лампы и поршни приходят в верное состояние.
    for (local, state, _) in &write {
        let _ = level.update_neighbors(host, arr_i(base + *local), *state, mod_api::NeighbourUpdate::Neighbours);
    }
}

/// Данные компаратора (его выход): игра держит их отдельно и блок-сущностью их не отдаёт. Без них
/// он после сборки показывал 0.
pub(crate) fn comparator_data(host: &dyn ServerHost, level: LevelRef, at: IVec3, state: BlockState) -> Option<Compound> {
    if block_id(host, state) != "minecraft:comparator" {
        return None;
    }
    use mod_api::Direction::*;
    let out = [North, South, West, East].into_iter().filter_map(|d| level.signal(host, arr_i(at), d)).max()?;
    let mut c = Compound::new();
    c.insert("OutputSignal".into(), mod_api::Tag::Int(out));
    Some(c)
}

/// Вернуть блоку его данные.
pub(crate) fn put_data(host: &mut dyn ServerHost, dim: &str, level: LevelRef, at: IVec3, state: BlockState, data: Compound) {
    if let Some(be) = host.block_entity(level, arr_i(at)) {
        let _ = be.merge_data(host, data);
    } else if block_id(&*host, state) == "minecraft:comparator"
        && let Some(mod_api::Tag::Int(out)) = data.get(&"OutputSignal".into())
    {
        host.commands().run_command(&format!("execute in {dim} run data merge block {} {} {} {{OutputSignal:{out}}}", at.x, at.y, at.z));
    }
}

/// Сверить недавно вставшие компараторы с соседями.
pub(crate) fn recheck(host: &mut dyn ServerHost, level: LevelRef, world: &mut LevelWorld) {
    let tick = world.tick;
    let mut due: Vec<IVec3> = world.recheck.iter().filter(|r| r.1 <= tick).map(|r| r.0).collect();
    world.recheck.retain(|r| r.1 > tick);
    due.sort_unstable_by_key(|p| p.to_array());
    due.dedup();
    for at in due {
        let Some(state) = level.block_state(&*host, arr_i(at)) else { continue };
        if block_id(&*host, state) == "minecraft:comparator" {
            let _ = level.neighbor_changed(host, arr_i(at), state);
        }
    }
}

/// Стоит ли на участке `base` хоть один блок из `cells`.
fn holds_any(host: &dyn ServerHost, level: LevelRef, base: IVec3, mut cells: impl Iterator<Item = IVec3>) -> bool {
    cells.any(|c| level.block_state(host, arr_i(base + c)).is_some_and(|s| !is_air(&block_id(host, s))))
}

/// Каждый тик: довести участки, ждущие загрузки.
pub(crate) fn run_jobs(host: &mut dyn ServerHost, dim: &str, level: LevelRef, world: &mut LevelWorld) {
    if world.jobs.is_empty() {
        return;
    }
    let tick = world.tick;
    let mut jobs = std::mem::take(&mut world.jobs);
    jobs.retain_mut(|job| {
        let (a, b) = area(job.base, job.lo, job.hi);
        // Тело уже вернулось блоками или исчезло: его клетки на участке стали бы второй копией.
        if !world.subs.values().any(|s| s.plot == Some(job.base)) {
            if job.forced {
                forceload(host, dim, a, b, false);
            }
            return false;
        }
        if !job.forced || tick.saturating_sub(job.asked) > 400 {
            forceload(host, dim, a, b, true);
            job.forced = true;
            job.asked = tick;
        }
        if !chunks_loaded(&*host, level, a, b) {
            return true;
        }
        if job.write.is_none() {
            // Тело из сохранения, а участок пуст. Не дошедшее до диска или ещё не прочитанное — не
            // сломанное: подождать, потом поставить блоки по виду тела.
            let cells = || world.subs.values().filter(|s| s.plot == Some(job.base) && s.train.is_none()).flat_map(|s| s.visuals.iter().map(|v| v.local));
            if cells().next().is_some() && !holds_any(&*host, level, job.base, cells()) && tick < *job.empty.get_or_insert(tick) + EMPTY_WAIT {
                return true;
            }
        }
        if job.resumed && job.write.as_ref().is_some_and(|w| holds_any(&*host, level, job.base, w.iter().map(|c| c.0))) {
            job.write = None; // успела записаться
        }
        if let Some(write) = job.write.take() {
            clear_area(host, dim, a, b);
            for old in create::glue_boxes(&*host, dim) {
                if old.lo.cmpge(a).all() && old.lo.cmple(b).all() {
                    create::remove_glue(host, dim, old);
                }
            }
            for (local, state, _) in &write {
                world.recheck_later(&*host, job.base + *local, *state);
            }
            put_blocks(host, dim, level, job.base, write);
        }
        crate::keep::restore_missing(host, dim, level, world, job.base);
        for (&child, sub) in &mut world.subs {
            if sub.plot == Some(job.base) {
                sub.plot_ready = true;
                // Клей тела теперь стоит метками на его участке.
                let glue = sub.taken_glue();
                sub.bearing_glue.clear();
                for b in glue {
                    create::add_glue(host, dim, b.shift(job.base));
                }
                crate::advancements::bearing_ready(&*host, level, dim, child, &world.scene, sub);
                // Сверить вид с участком: его блоки могли поменяться, пока тело не видело.
                // Воздух здесь — не сломанный блок, а не вставший: тело его не теряет.
                for v in &sub.visuals {
                    let at = job.base + v.local;
                    if level.block_state(&*host, arr_i(at)).is_some_and(|s| !is_air(&block_id(&*host, s))) {
                        plot::push_change(at);
                    }
                }
            }
        }
        false
    });
    jobs.append(&mut world.jobs);
    world.jobs = jobs;
}

/// How many pieces a tick may move: a crash makes dozens at once.
const PIECES: usize = 4;

/// Pieces of a broken structure lie on one plot at first. Each gets its own, as in Sable; otherwise
/// a block placed in the gap between two of them belongs to either.
pub(crate) fn separate(host: &mut dyn ServerHost, dim: &str, level: LevelRef, world: &mut LevelWorld) {
    for id in crowded(world).into_iter().take(PIECES) {
        move_to_own_plot(host, dim, level, world, id);
    }
}

/// Bodies that lie on the plot of another one: all but the biggest, or the one a mechanism holds.
fn crowded(world: &LevelWorld) -> Vec<u64> {
    let mut plots: std::collections::BTreeMap<[i32; 3], Vec<u64>> = Default::default();
    for (id, s) in &world.subs {
        if let (Some(base), true) = (s.plot, s.plot_ready) {
            plots.entry(base.to_array()).or_default().push(*id);
        }
    }
    let mut out = Vec::new();
    for mut ids in plots.into_values().filter(|ids| ids.len() > 1) {
        ids.sort_by_key(|id| {
            let s = &world.subs[id];
            (!crate::transport::is_contraption(s), std::cmp::Reverse(s.visuals.len()), *id)
        });
        out.extend(ids.into_iter().skip(1).filter(|id| {
            let s = &world.subs[id];
            !crate::transport::is_contraption(s) && s.visuals.iter().all(|v| v.display.is_some())
        }));
    }
    out
}

fn move_to_own_plot(host: &mut dyn ServerHost, dim: &str, level: LevelRef, world: &mut LevelWorld, id: u64) {
    let Some(sub) = world.subs.get(&id) else { return };
    let (Some(old), Some(air)) = (sub.plot, host.block_state_id("minecraft:air")) else { return };
    let mut write = Vec::with_capacity(sub.visuals.len());
    for v in &sub.visuals {
        let state = cell_state(&*host, level, sub, v.local).filter(|s| !is_air(&block_id(&*host, *s))).unwrap_or(v.state);
        if block_id(&*host, state) == "minecraft:moving_piston" {
            return; // when it has arrived
        }
        write.push((v.local, state, cell_data(&*host, level, sub, v.local)));
    }
    let Some(lo) = write.iter().map(|w| w.0).reduce(|a, b| a.min(b)) else { return };
    let hi = write.iter().map(|w| w.0).fold(lo, |a, b| a.max(b));
    let glue = create::body_glue(&*host, dim, sub);
    let others: HashSet<IVec3> = world.subs.iter().filter(|(o, s)| **o != id && s.plot == Some(old)).flat_map(|(_, s)| s.visuals.iter().map(|v| v.local)).collect();
    plot::bind_world(host.world_dir());
    let new = plot::base(dim, id.wrapping_mul(0x1_0000_01B3) ^ world.tick, lo, hi, world.scene.kill_y as i32 + 128, world.top_y as i32);
    let mut order: Vec<_> = write.iter().map(|w| (w.0, w.1)).collect();
    order.sort_by_key(|(_, s)| !contraption::brittle_state(&*host, *s));
    for (local, _) in order {
        let _ = level.set_block(host, arr_i(old + local), air, quiet() | BlockUpdateFlags::SKIP_BLOCK_ENTITY_SIDE_EFFECTS);
    }
    for b in &glue {
        if !others.iter().any(|p| b.contains(*p)) {
            create::remove_glue(host, dim, b.shift(old));
        }
    }
    let moves = write.iter().map(|w| (old + w.0, new + w.0)).collect();
    let tick = world.tick;
    if let Some(sub) = world.subs.get_mut(&id) {
        for d in sub.visuals.iter().filter_map(|v| v.display) {
            let _ = d.entity().remove_tag(host, &cell_tag("pbq", old));
            let _ = d.entity().add_tag(host, &cell_tag("pbq", new));
        }
        sub.plot = Some(new);
        sub.plot_ready = false;
        sub.bearing_glue = glue;
        sub.last_pose = None;
        sub.rev = next_rev();
    }
    world.jobs.push(Job::new(new, lo, hi, Some(write), tick));
    crate::rope::moved(dim, &moves);
    crate::bearing::moved(host, dim, world, &moves);
}

/// Что сделать с клеткой тела по изменению на участке.
enum Edit {
    Remove,
    /// Новый блок, его форма и, если он едет поршнем, откуда (в клетках).
    Update(BlockState, Vec<Box6>, Option<DVec3>),
    Add(BlockState, Vec<Box6>, Option<DVec3>),
}

/// Направление по имени (`north`...).
pub(crate) fn direction_named(n: &str) -> Option<IVec3> {
    Some(match n {
        "down" => IVec3::NEG_Y,
        "up" => IVec3::Y,
        "north" => IVec3::NEG_Z,
        "south" => IVec3::Z,
        "west" => IVec3::NEG_X,
        "east" => IVec3::X,
        _ => return None,
    })
}

pub(crate) fn direction_name(d: IVec3) -> &'static str {
    match (d.x, d.y, d.z) {
        (0, -1, 0) => "down",
        (0, 1, 0) => "up",
        (0, 0, -1) => "north",
        (0, 0, 1) => "south",
        (-1, 0, 0) => "west",
        _ => "east",
    }
}

fn prop<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let props = &text[text.find('[')? + 1..text.len() - 1];
    props.split(',').find_map(|kv| kv.split_once('=').filter(|(k, _)| *k == key).map(|(_, v)| v))
}

pub(crate) fn with_prop(text: &str, key: &str, value: &str) -> String {
    let Some(i) = text.find('[') else { return text.to_owned() };
    let props: Vec<String> = text[i + 1..text.len() - 1]
        .split(',')
        .map(|kv| match kv.split_once('=') {
            Some((k, _)) if k == key => format!("{k}={value}"),
            _ => kv.to_owned(),
        })
        .collect();
    format!("{}[{}]", &text[..i], props.join(","))
}

/// Что поршни этого тика сделали на участках: какой блок показать в клетке, куда въезжает
/// движущийся блок (и откуда он едет), и какие клетки уезжают с тела (втягиваемая голова).
#[derive(Default)]
struct PistonPlan {
    arrive: HashMap<IVec3, (BlockState, DVec3)>,
    leave: HashMap<IVec3, DVec3>,
}

/// По событиям поршней (хук `piston_pre`) и прежним блокам тел (`cells`) расписать движение.
fn plan_pistons(host: &dyn ServerHost, moves: &[plot::PistonMove], cells: &HashMap<IVec3, (u64, IVec3, BlockState)>) -> PistonPlan {
    let mut plan = PistonPlan::default();
    for m in moves {
        let Some(&(_, _, piston)) = cells.get(&m.piston) else { continue };
        let Some(text) = host.block_state_string(piston) else { continue };
        // Сторона поршня — из его блока; иначе из события.
        let facing = prop(&text, "facing").and_then(direction_named).unwrap_or(m.direction);
        let step = if m.extending { facing } else { -facing };
        for p in &m.push {
            if let Some(&(_, _, s)) = cells.get(p) {
                plan.arrive.insert(*p + step, (s, -step.as_dvec3()));
            }
        }
        let head = m.piston + facing;
        if m.extending {
            let kind = if text.contains("sticky") { "sticky" } else { "normal" };
            let name = format!("minecraft:piston_head[facing={},short=false,type={kind}]", direction_name(facing));
            if let Some(h) = host.block_state_id(&name) {
                plan.arrive.insert(head, (h, -facing.as_dvec3()));
            }
        } else {
            plan.leave.insert(head, -facing.as_dvec3());
            if let Some(base) = host.block_state_id(&with_prop(&text, "extended", "false")) {
                plan.arrive.insert(m.piston, (base, DVec3::ZERO));
            }
        }
    }
    plan
}

/// Перенести на тела изменения блоков их участков.
pub(crate) fn apply_changes(host: &mut dyn ServerHost, st: &mut State) {
    let changes = plot::take_changes();
    let moves = plot::take_pistons();
    if changes.is_empty() {
        return;
    }
    let dims: Vec<String> = st.worlds.keys().cloned().collect();
    for dim in dims {
        let Some(level) = level_of(&*host, &dim) else { continue };
        let Some(world) = st.worlds.get(&dim) else { continue };
        // Клетка участка → (тело, начало участка, его блок сейчас).
        let mut cells: HashMap<IVec3, (u64, IVec3, BlockState)> = HashMap::new();
        for (id, sub) in &world.subs {
            let (Some(base), true) = (sub.plot, sub.plot_ready) else { continue };
            for v in &sub.visuals {
                cells.insert(base + v.local, (*id, base, v.state));
            }
        }
        if cells.is_empty() {
            continue;
        }
        let plan = plan_pistons(&*host, &moves, &cells);
        let mut edits: Vec<(u64, IVec3, Edit)> = Vec::new();
        let mut done = HashSet::new();
        for c in &changes {
            if !done.insert(c.pos) {
                continue;
            }
            let Some(mut state) = level.block_state(&*host, arr_i(c.pos)) else { continue };
            let air = is_air(&block_id(&*host, state));
            // Поршень двигает блок: на теле показать сам блок, едущим.
            let mut slide = None;
            if block_id(&*host, state) == "minecraft:moving_piston" {
                match plan.arrive.get(&c.pos) {
                    Some(&(s, from)) => {
                        state = s;
                        slide = (from != DVec3::ZERO).then_some(from);
                    }
                    // Неизвестно, что едет: оставить, как было (иначе блок мигнёт пустотой).
                    None => continue,
                }
            }
            match cells.get(&c.pos) {
                Some(&(id, base, old)) => {
                    if old == state {
                        continue;
                    }
                    let local = c.pos - base;
                    if air {
                        edits.push((id, local, Edit::Remove));
                    } else {
                        edits.push((id, local, Edit::Update(state, block_boxes(&*host, level, c.pos), slide)));
                    }
                }
                None if !air => {
                    // Новый блок рядом с телом (поставлен, выдвинут поршнем) — к этому телу.
                    // Сосед гранью, ребром или углом (шестерня по диагонали — тоже к телу).
                    let near = crate::physics::neighbors26().find_map(|d| cells.get(&(c.pos + d)).copied());
                    if let Some((id, base, _)) = near {
                        let local = c.pos - base;
                        cells.insert(c.pos, (id, base, state));
                        edits.push((id, local, Edit::Add(state, block_boxes(&*host, level, c.pos), slide)));
                    }
                }
                None => {}
            }
        }
        // Убранное за тик — разом: иначе вырезаемая постройка успевает расколоться на куски.
        let mut gone: std::collections::BTreeMap<u64, Vec<IVec3>> = Default::default();
        let mut rest = Vec::new();
        for (id, local, edit) in edits {
            match edit {
                Edit::Remove if st.worlds.get(&dim).and_then(|w| w.subs.get(&id)).is_some_and(|s| s.train.is_none()) => {
                    if let Some(&to) = plan.leave.get(&(local + base_of(st, &dim, id))) {
                        retract_ghost(st, &dim, id, local, to);
                    }
                    gone.entry(id).or_default().push(local);
                }
                edit => rest.push((id, local, edit)),
            }
        }
        for (id, local, edit) in rest {
            match edit {
                Edit::Remove => {
                    if let Some(&to) = plan.leave.get(&(local + base_of(st, &dim, id))) {
                        retract_ghost(st, &dim, id, local, to);
                    }
                    let _ = st.break_on_body(host, &dim, id, local);
                }
                Edit::Update(state, boxes, slide) => st.update_cell(host, &dim, id, local, state, boxes, slide),
                Edit::Add(state, boxes, slide) => {
                    let _ = st.add_cell(host, &dim, id, local, state, boxes, slide);
                }
            }
        }
        for (id, cells) in gone {
            if cells.len() > 1 && st.worlds.get(&dim).and_then(|w| w.subs.get(&id)).is_some_and(|s| s.visuals.len() == cells.len()) {
                eprintln!("physblock: постройка {id} разобрана: с её участка убраны все {} блоков", cells.len());
            }
            let _ = st.break_cells(host, &dim, id, &cells);
        }
    }
}

fn base_of(st: &State, dim: &str, id: u64) -> IVec3 {
    st.worlds.get(dim).and_then(|w| w.subs.get(&id)).and_then(|s| s.plot).unwrap_or(IVec3::MAX)
}

/// Голова втягивающегося поршня исчезает с участка сразу; на теле её display доезжает до
/// поршня (на `to` клеток) и только потом исчезает.
fn retract_ghost(st: &mut State, dim: &str, id: u64, local: IVec3, to: DVec3) {
    let Some(world) = st.worlds.get_mut(dim) else { return };
    let tick = world.tick;
    let Some(sub) = world.subs.get_mut(&id) else { return };
    let Some(v) = sub.visuals.iter_mut().find(|v| v.local == local) else { return };
    let Some(display) = v.display.take() else { return };
    world.ghosts.push(Ghost { body: id, display, local, to, start: tick, shown: false });
}

/// Предметы, оказавшиеся на участке (выпали из сломанного блока, выброшены
/// воронкой), переносятся к телу в мир, в ту же точку тела.
pub(crate) fn pull_items(host: &mut dyn ServerHost, level: LevelRef, world: &LevelWorld) {
    for (id, sub) in &world.subs {
        let (Some(base), true) = (sub.plot, sub.plot_ready) else { continue };
        let (Some(body), Some(pose)) = (world.scene.body(*id), world.scene.pose(*id)) else { continue };
        let Some((lo, hi)) = local_bounds(body) else { continue };
        let a = (base + lo - 2).as_dvec3();
        let b = (base + hi + 3).as_dvec3();
        let Some(found) = level.entities_in(&*host, arr(a), arr(b)) else { continue };
        for e in found {
            if host.item_entity(e).is_none() && !crate::pkgentity::is_package(&*host, e) {
                continue;
            }
            let (Some(p), v) = (e.position(&*host), e.velocity(&*host).unwrap_or([0.0; 3])) else { continue };
            let local = v3(p) - base.as_dvec3();
            let to = pose.to_world(local);
            let _ = e.teleport_to(host, arr(to), None);
            let _ = e.set_velocity(host, arr(pose.rotation * v3(v)));
        }
    }
}

/// Локальные границы клеток тела (включительно).
fn local_bounds(body: &physics::Body) -> Option<(IVec3, IVec3)> {
    let mut it = body.specs.keys();
    let first = *it.next()?;
    Some(it.fold((first, first), |(lo, hi), c| (lo.min(*c), hi.max(*c))))
}

/// Где тела этого уровня: для проверки досягаемости меню их блоков (миксин меню).
pub(crate) fn publish_reach(dim: &str, world: &LevelWorld) {
    let mut list = Vec::new();
    for (id, sub) in &world.subs {
        let Some(base) = sub.plot else { continue };
        let (Some(body), Some(pose)) = (world.scene.body(*id), world.scene.pose(*id)) else { continue };
        let Some((lo, hi)) = local_bounds(body) else { continue };
        list.push(plot::Reach { dim: dim.to_owned(), lo: base + lo, hi: base + hi, base, pose, rides: crate::transport::is_contraption(sub) });
    }
    plot::publish_reach(dim, list);
}

/// Тела `id` больше нет (вернулось в мир, удалено, упало за мир): убрать его блоки с
/// участка, ничего не высыпая; если участком больше никто не пользуется — отпустить чанки.
pub(crate) fn release(host: &mut dyn ServerHost, dim: &str, world: &LevelWorld, id: u64) {
    let Some(sub) = world.subs.get(&id) else { return };
    if let Some(base) = sub.plot
        && !world.subs.iter().any(|(other, s)| *other != id && s.plot == Some(base))
    {
        plot::free(dim, base);
    }
    let (Some(base), true) = (sub.plot, sub.plot_ready) else { return };
    let Some(level) = level_of(&*host, dim) else { return };
    let Some(air) = host.block_state_id("minecraft:air") else { return };
    let mut lo = IVec3::MAX;
    let mut hi = IVec3::MIN;
    let mut order: Vec<&Visual> = sub.visuals.iter().collect();
    order.sort_by_key(|v| !contraption::brittle_state(&*host, v.state));
    for v in order {
        let _ = level.set_block(host, arr_i(base + v.local), air, quiet() | BlockUpdateFlags::SKIP_BLOCK_ENTITY_SIDE_EFFECTS);
        lo = lo.min(v.local);
        hi = hi.max(v.local);
    }
    let shared = world.subs.iter().any(|(other, s)| *other != id && s.plot == Some(base));
    if !shared && lo.x <= hi.x {
        let (a, b) = area(base, lo, hi);
        forceload(host, dim, a, b, false);
    }
}

/// Данные блок-сущности клетки `local` тела с участка (для возврата тела в мир).
pub(crate) fn cell_data(host: &dyn ServerHost, level: LevelRef, sub: &SubLevel, local: IVec3) -> Option<Compound> {
    let (Some(base), true) = (sub.plot, sub.plot_ready) else { return None };
    let at = base + local;
    match host.block_entity(level, arr_i(at)) {
        Some(be) => be.data(host),
        None => comparator_data(host, level, at, level.block_state(host, arr_i(at))?),
    }
}

/// То же для возврата в мир: пока участок не готов, данные клетки ждут в его задании.
pub(crate) fn kept_data(host: &dyn ServerHost, level: LevelRef, world: &LevelWorld, sub: &SubLevel, local: IVec3) -> Option<Compound> {
    if sub.plot_ready {
        return cell_data(host, level, sub, local);
    }
    let write = world.jobs.iter().find(|j| Some(j.base) == sub.plot)?.write.as_ref()?;
    write.iter().find(|w| w.0 == local)?.2.clone()
}

/// Участок тела из сохранения ещё не загружен: содержимое его блоков пока только на диске.
pub(crate) fn unread(world: &LevelWorld, sub: &SubLevel) -> bool {
    !sub.plot_ready && world.jobs.iter().any(|j| Some(j.base) == sub.plot && j.write.is_none())
}

/// Настоящий блок клетки `local` тела на участке (None — участок не готов).
pub(crate) fn cell_state(host: &dyn ServerHost, level: LevelRef, sub: &SubLevel, local: IVec3) -> Option<BlockState> {
    let (Some(base), true) = (sub.plot, sub.plot_ready) else { return None };
    level.block_state(host, arr_i(base + local))
}

/// Идентификатор фейкового игрока, который выполняет клики по телам.
pub(crate) const FAKE: u128 = 0x7068_7973_626c_6f63_6b00_0000_0000_0001;

/// Взгляд Minecraft (рыскание, тангаж, градусы) по направлению.
pub(crate) fn look_angles(d: DVec3) -> (f32, f32) {
    let d = d.normalize_or_zero();
    let pitch = (-d.y).clamp(-1.0, 1.0).asin().to_degrees();
    let yaw = (-d.x).atan2(d.z).to_degrees();
    (yaw as f32, pitch as f32)
}

/// Чем кончился клик через участок.
pub(crate) enum Used {
    /// Выполнен (или ничего не сделал, но и ставить нечего).
    Done,
    /// Участок ещё не готов.
    NotReady,
    /// Игра или ваниль отказали; клик выполняется по-старому.
    Refused(String),
}

/// Поставить блок `state` на участок тела в клетку `cell` (если там пусто): запасной
/// путь, когда ванильная установка через фейкового игрока не сработала.
pub(crate) fn place_plain(host: &mut dyn ServerHost, st:&State, dim:&str, id:u64, cell:IVec3, state:BlockState) -> Result<(),String> {
    let level = level_of(host, dim).ok_or("нет уровня")?;
    let sub = st.worlds.get(dim).and_then(|w|w.subs.get(&id)).ok_or("нет тела")?;
    let base = sub.plot.filter(|_|sub.plot_ready).ok_or("участок не готов")?;
    let pos = base.checked_add(cell).ok_or("нет координаты")?;
    if let Some(train) = sub.train && !railway::train::cells::can_place(dim,train,id,base,cell,1) {
        return Err(format!("участок {pos:?}: нет права роста вагона"));
    }
    let before = level.block_state(host,pos.to_array()).ok_or_else(||format!("участок {pos:?}: не загружен"))?;
    if !is_air(&block_id(host,before)) {return Err(format!("участок {pos:?} занят {}",block_id(host,before)));}
    let wrote=level.set_block(host,pos.to_array(),state,BlockUpdateFlags::NEIGHBORS | BlockUpdateFlags::CLIENTS);
    if !matches!(wrote,Ok(true)) {return Err(format!("участок {pos:?}: запись {wrote:?}"));}
    if sub.train.is_some() && level.block_state(host,pos.to_array())!=Some(state) {
        return Err(format!("участок {pos:?}: чтение после записи отличается"));
    }
    plot::push_change(pos);
    Ok(())
}

/// ПКМ игрока по клетке `local` тела (грань `face` в сетке тела, точка `hit` в мире):
/// фейковый игрок на участке делает то же, что сделал бы игрок, стоя так же относительно
/// блока, — с тем же предметом в руке. Предмет после действия возвращается игроку;
/// если блок открывает меню — оно открывается игроку.
/// Настоящий игрок, за которого сейчас кликает фейк (для сообщений в чат).
static REAL_PLAYER: Mutex<Option<u128>> = Mutex::new(None);

/// Кому писать о клике `player` (фейк на участке — тому, за кого он кликает).
pub(crate) fn real_player(player: u128) -> u128 {
    REAL_PLAYER.lock().unwrap_or_else(|e| e.into_inner()).unwrap_or(player)
}

pub(crate) fn use_on(host: &mut dyn ServerHost, st: &mut State, player: PlayerRef, dim: &str, id: u64, local: IVec3, face: IVec3, hit: DVec3) -> Used {
    *REAL_PLAYER.lock().unwrap_or_else(|e| e.into_inner()) = Some(player.uuid());
    let r = use_on_inner(host, st, player, dim, id, local, face, hit);
    *REAL_PLAYER.lock().unwrap_or_else(|e| e.into_inner()) = None;
    r
}

fn use_on_inner(host: &mut dyn ServerHost, st: &mut State, player: PlayerRef, dim: &str, id: u64, local: IVec3, face: IVec3, hit: DVec3) -> Used {
    let Some(level) = level_of(&*host, dim) else { return Used::NotReady };
    let Some(world) = st.worlds.get(dim) else { return Used::NotReady };
    let (Some(sub), Some(pose)) = (world.subs.get(&id), world.scene.pose(id)) else { return Used::NotReady };
    let (Some(base), true) = (sub.plot, sub.plot_ready) else { return Used::NotReady };
    let e = player.entity();
    let living = mod_api::LivingRef::new(e);
    let Some(eye) = e.eye_position(&*host).map(v3) else { return Used::NotReady };
    let look = e.view_vector(&*host).map(v3).unwrap_or(DVec3::Z);
    let to_plot = |w: DVec3| base.as_dvec3() + pose.to_local(w);
    let (yaw, pitch) = look_angles(pose.rotation.inverse() * look);
    let stack = living.hand_item(&*host, Hand::Main);
    if let Some(train) = sub.train
        && stack.as_ref().is_some_and(|s|host.item_block(s.item()).is_some())
        && !railway::train::cells::can_place(dim,train,id,base,local+face,2)
    { return Used::Refused("за пределами вагона".into()); }
    let sneaking = e.is_shift_key_down(&*host).unwrap_or(false);
    let pos = base + local;
    let Some(fake) = host.fake_player(level, FAKE, "physblock") else { return Used::Refused("фейковый игрок не создан".into()) };
    let setup = mod_api::PlayerActionSetup::new(stack.clone(), arr(to_plot(eye)), yaw, pitch, sneaking);
    let action = mod_api::PlayerAction::UseOn {
        hand: Hand::Main,
        pos: arr_i(pos),
        hit: mod_api::BlockHit::new(arr(to_plot(hit)), arr_i(face), false),
    };
    let before = level.block_state(&*host, arr_i(pos + face));
    let res = match fake.perform_action_scoped(host, action, setup) {
        Ok(r) => r,
        Err(e) => { return Used::Refused(format!("{e:?}")) }
    };
    // Изменения ловит хук block_changed; на всякий случай сверить обе клетки и так.
    plot::push_change(pos);
    plot::push_change(pos + face);
    if !creative(&*host, Some(player)) {
        let _ = living.set_hand_item(host, Hand::Main, res.held.clone());
        if let Some(at) = e.position(&*host) {
            for s in res.other.iter().cloned() {
                let _ = level.spawn_item(host, at[0], at[1], at[2], s, 0);
            }
        }
    }
    let passed = matches!(res.outcome, mod_api::backend::ActionOutcome::Passed);
    // Меню блока (сундук, печь, бочка) открывается игроку: фейк сам его не держит.
    let menu = matches!(res.outcome, mod_api::backend::ActionOutcome::EffectBlocked(mod_api::FakeEffect::Menu));
    if menu || (!passed && !sneaking) {
        if let Some(be) = host.block_entity(level, arr_i(pos)) {
            let _ = player.open_menu(host, be);
        }
    }
    if passed {
        // Ничего не произошло: если в руке блок и рядом пусто — поставить его по-старому.
        let placed = level.block_state(&*host, arr_i(pos + face)) != before;
        if !placed && stack.as_ref().is_some_and(|s| host.item_block(s.item()).is_some()) {
            return Used::Refused("ваниль не поставила блок (Passed)".into());
        }
        return Used::Done;
    }
    let _ = living.swing(host, Hand::Main, false);
    Used::Done
}

/// ЛКМ игрока по клетке `local` тела: блок ломается на участке с инструментом игрока,
/// добыча выпадает у тела в мире. Ложь — участок не готов.
/// `quiet` — клиент игрока сам показал звук и частицы (предсказал ломание).
pub(crate) fn break_at(host: &mut dyn ServerHost, st: &mut State, player: PlayerRef, dim: &str, id: u64, local: IVec3, quiet: bool) -> bool {
    let Some(level) = level_of(&*host, dim) else { return false };
    let Some(world) = st.worlds.get(dim) else { return false };
    let (Some(sub), Some(pose)) = (world.subs.get(&id), world.scene.pose(id)) else { return false };
    let (Some(base), true) = (sub.plot, sub.plot_ready) else { return false };
    let living = mod_api::LivingRef::new(player.entity());
    let creative = creative(&*host, Some(player));
    let tool = living.hand_item(&*host, Hand::Main);
    let at = pose.to_world(local.as_dvec3() + 0.5);
    let state = level.block_state(&*host, arr_i(base + local));
    let crumbs = state.and_then(|s| crumbs_of(&*host, level, Some(arr_i(base + local)), s));
    if let Ok(Some(drops)) = level.destroy_block(host, arr_i(base + local), !creative, tool.as_ref(), true) {
        for s in drops {
            let _ = level.spawn_item(host, at.x, at.y, at.z, s, 10);
        }
    }
    if let Some(state) = state {
        let except = if quiet { player.name(&*host) } else { None };
        broken_effects(host, dim, level, state, crumbs, at, except.as_deref());
    }
    let _ = living.swing(host, Hand::Main, false);
    true
}

/// Чьими крошками сыплется блок `state` из клетки участка `plot`: копикет — своим материалом.
/// Спрашивать, пока блок стоит: вместе с ним пропадают и его данные.
pub(crate) fn crumbs_of(host: &dyn Host, level: LevelRef, plot: Option<[i32; 3]>, state: BlockState) -> Option<String> {
    let name = host.block_state_string(state)?;
    if !crate::copycats::is_copycat(&name) {
        return Some(name);
    }
    let data = plot.and_then(|p| host.block_entity(level, p)).and_then(|be| be.data(host));
    crate::copycats::crumbs(&name, data.as_ref())
}

/// Частицы и звук сломанного блока у тела (на участке их некому увидеть и услышать).
/// `crumbs` — ответ [`crumbs_of`], взятый до ломания.
/// `except` — игрок, которому их не слать (его клиент уже показал их сам).
pub(crate) fn broken_effects(host: &mut dyn ServerHost, dim: &str, level: LevelRef, state: BlockState, crumbs: Option<String>, at: DVec3, except: Option<&str>) {
    if is_air(&block_id(&*host, state)) {
        return;
    }
    // Кроме ломающего, на уровне никого — слать некому.
    let except = except.map(|n| n.to_owned());
    let alone = except.is_some() && level_players(&*host, level).len() <= 1;
    if alone {
        return;
    }
    let except = except.as_deref();
    if let Some(s) = host.block_states().sound(state) {
        match except {
            None => {
                crate::sounds::play(host, level, &s.break_sound, arr(at), mod_api::SoundSource::Blocks, (s.volume + 1.0) / 2.0, s.pitch * 0.8);
            }
            Some(name) => {
                run_logged(host, &format!(
                    "execute in {dim} run playsound {} block @a[name=!{name}] {:.3} {:.3} {:.3} {} {}",
                    s.break_sound,
                    at.x,
                    at.y,
                    at.z,
                    (s.volume + 1.0) / 2.0,
                    s.pitch * 0.8
                ));
            }
        }
    }
    if let Some(text) = crumbs {
        let viewers = except.map(|n| format!(" normal @a[name=!{n}]")).unwrap_or_default();
        run_logged(host, &format!(
            "execute in {dim} run particle minecraft:block{{block_state:\"{}\"}} {:.3} {:.3} {:.3} 0.25 0.25 0.25 0 48{viewers}",
            text.replace('"', ""),
            at.x,
            at.y,
            at.z
        ));
    }
}

/// Частицы, которые клиент рисует у настоящих блоков сам (`animateTick`: пламя факела,
/// дым печи, искры редстоуна), у блоков тел он не рисует: их шлёт сервер.
pub(crate) fn ambient_particles(host: &mut dyn ServerHost, dim: &str, world: &LevelWorld) {
    let tick = world.tick;
    let mut sent = 0;
    for (id, sub) in &world.subs {
        let Some(pose) = world.scene.pose(*id) else { continue };
        for v in &sub.visuals {
            if sent >= 48 {
                return;
            }
            let roll = |salt: u64| {
                let mut h = (v.uid ^ salt).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ tick.wrapping_mul(0xD1B5_4A32_D192_ED03);
                h ^= h >> 31;
                h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
                (h >> 11) as f64 / (1u64 << 53) as f64
            };
            let Some(text) = host.block_state_string(v.state) else { continue };
            let Some(list) = ambient_of(&text, roll(1), roll(2), roll(3)) else { continue };
            for (particle, local, chance) in list {
                if roll(4) >= chance {
                    continue;
                }
                let at = pose.to_world(v.local.as_dvec3() + local);
                run_logged(host, &format!("execute in {dim} run particle {particle} {:.3} {:.3} {:.3} 0 0 0 0 1", at.x, at.y, at.z));
                sent += 1;
            }
        }
    }
}

/// Как часто клиент зовёт `animateTick` блока рядом с игроком (667 случайных клеток куба 32³
/// и 667 клеток куба 64³ за тик): примерно раз в 43 тика.
const AMBIENT: f64 = 667.0 / 32768.0 + 667.0 / 262144.0;

/// Частицы блока `text` (`minecraft:wall_torch[facing=north]`): (частица, точка в клетке,
/// вероятность за тик). `a`, `b`, `c` — случайные числа 0..1 для разброса.
pub(crate) fn ambient_of(text: &str, a: f64, b: f64, c: f64) -> Option<Vec<(String, DVec3, f64)>> {
    let (name, props) = match text.find('[') {
        Some(i) => (&text[..i], &text[i + 1..text.len() - 1]),
        None => (text, ""),
    };
    let prop = |k: &str| props.split(',').find_map(|kv| kv.split_once('=').filter(|(key, _)| *key == k).map(|(_, v)| v));
    let lit = prop("lit") != Some("false");
    let facing = match prop("facing") {
        Some("north") => DVec3::NEG_Z,
        Some("south") => DVec3::Z,
        Some("west") => DVec3::NEG_X,
        Some("east") => DVec3::X,
        _ => DVec3::ZERO,
    };
    let center = DVec3::new(0.5, 0.0, 0.5);
    let name = name.trim_start_matches("minecraft:");
    let flame_of = |n: &str| if n.starts_with("soul") { "minecraft:soul_fire_flame" } else { "minecraft:flame" };
    Some(match name {
        "torch" | "soul_torch" => {
            let p = center + DVec3::new(0.0, 0.7, 0.0);
            vec![("minecraft:smoke".into(), p, AMBIENT), (flame_of(name).into(), p, AMBIENT)]
        }
        "wall_torch" | "soul_wall_torch" => {
            let p = center + DVec3::new(0.0, 0.92, 0.0) - facing * 0.27;
            vec![("minecraft:smoke".into(), p, AMBIENT), (flame_of(name).into(), p, AMBIENT)]
        }
        "redstone_torch" if lit => vec![("minecraft:dust{color:[1.0,0.0,0.0],scale:1.0}".into(), center + DVec3::new((a - 0.5) * 0.2, 0.7 + (b - 0.5) * 0.2, (c - 0.5) * 0.2), AMBIENT)],
        "redstone_wall_torch" if lit => {
            vec![("minecraft:dust{color:[1.0,0.0,0.0],scale:1.0}".into(), center + DVec3::new(0.0, 0.92, 0.0) - facing * 0.27, AMBIENT)]
        }
        "redstone_wire" => {
            let power: f64 = prop("power").and_then(|p| p.parse().ok()).unwrap_or(0.0);
            if power <= 0.0 {
                return None;
            }
            let k = power / 15.0;
            let color = format!("minecraft:dust{{color:[{:.2},{:.2},0.0],scale:1.0}}", k * 0.6 + 0.4, (k * k * 0.7 - 0.5).max(0.0));
            vec![(color, DVec3::new(a, 0.06, b), AMBIENT)]
        }
        "furnace" | "blast_furnace" | "smoker" if lit && prop("lit") == Some("true") => {
            let p = center + DVec3::new(0.0, a * 0.375, 0.0) + facing * 0.52 + DVec3::new(facing.z, 0.0, facing.x) * ((b - 0.5) * 0.6);
            vec![("minecraft:smoke".into(), p, AMBIENT), (if name == "smoker" { "minecraft:smoke" } else { "minecraft:flame" }.into(), p, AMBIENT)]
        }
        "campfire" | "soul_campfire" if prop("lit") == Some("true") => {
            vec![("minecraft:campfire_cosy_smoke".into(), center + DVec3::new((a - 0.5) * 0.6, 0.5, (b - 0.5) * 0.6), 0.1)]
        }
        "candle" | "white_candle" if prop("lit") == Some("true") => vec![("minecraft:small_flame".into(), center + DVec3::new(0.0, 0.5, 0.0), AMBIENT)],
        _ if name.ends_with("_candle") && prop("lit") == Some("true") => vec![("minecraft:small_flame".into(), center + DVec3::new(0.0, 0.5, 0.0), AMBIENT)],
        _ => return None,
    })
}

// ───────────────────────── ломание по времени ─────────────────────────

/// Игрок ломает блок тела: ванильное `MultiPlayerGameMode.continueDestroyBlock`.
pub(crate) struct Mining {
    dim: String,
    body: u64,
    local: IVec3,
    state: BlockState,
    progress: f32,
    stage: i32,
    /// Тик последнего удара (ЛКМ держат, пока удары идут каждый тик).
    last: u64,
    ticks: u32,
}

/// Номер ломающего для трещин клиента: у каждого игрока свой.
fn breaker_of(player: PlayerRef) -> i64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    player.hash(&mut h);
    h.finish() as i64
}

fn send_crack(host: &mut dyn ServerHost, dim: &str, breaker: i64, body: u64, local: IVec3, stage: i32, state: BlockState, rate: f32) {
    let (Some(tok), Some(level)) = (TO_CLIENT_CRACK.get(), level_of(&*host, dim)) else { return };
    let mut msg = look::CrackMsg {
        dim: dim.to_owned(),
        breaker,
        body: body as i64,
        x: local.x,
        y: local.y,
        z: local.z,
        stage,
        rate,
        state: host.block_state_string(state).unwrap_or_default(),
    };
    for p in level_players(&*host, level) {
        // Everyone sees the crack, but only its owner may use this tool's
        // speed for local mining prediction.
        msg.rate = if breaker_of(p) == breaker { rate } else { 0.0 };
        let _ = tok.send(host, p, &msg);
    }
}

/// `Player.getDestroySpeed / BlockState.getDestroySpeed / (30 или 100)`: доля блока за тик.
/// Скорость инструмента берётся у блока на участке (`plot`), у тела без участка — рукой.
pub(crate) fn dig_delta(host: &dyn Host, player: PlayerRef, level: LevelRef, plot: Option<[i32; 3]>, state: BlockState) -> f32 {
    let hard = host.block_states().destroy_speed(state).unwrap_or(1.0);
    if hard < 0.0 {
        return 0.0;
    }
    if hard == 0.0 {
        return f32::INFINITY;
    }
    let living = mod_api::LivingRef::new(player.entity());
    let tool = living.hand_item(host, Hand::Main);
    let mut speed = plot.and_then(|p| level.block_break_speed(host, p, tool.as_ref())).unwrap_or(1.0);
    if speed > 1.0 {
        speed += living.attribute_value(host, "minecraft:mining_efficiency").unwrap_or(0.0) as f32;
    }
    let effects = living.effects(host).unwrap_or_default();
    let amp = |name: &str| effects.iter().filter(|e| e.id.id(host) == name).map(|e| e.amplifier).max();
    if let Some(a) = amp("minecraft:haste").max(amp("minecraft:conduit_power")) {
        speed *= 1.0 + (a + 1) as f32 * 0.2;
    }
    if let Some(a) = amp("minecraft:mining_fatigue") {
        speed *= match a {
            0 => 0.3,
            1 => 0.09,
            2 => 0.0027,
            _ => 8.1e-4,
        };
    }
    speed *= living.attribute_value(host, "minecraft:block_break_speed").unwrap_or(1.0) as f32;
    let bs = host.block_states();
    let correct = !bs.requires_correct_tool(state).unwrap_or(false)
        || tool.as_ref().is_some_and(|t| bs.is_correct_tool_for_drops(state, t).unwrap_or(false));
    speed / hard / if correct { 30.0 } else { 100.0 }
}

/// Клиент доломал клетку тела и уже убрал её у себя (`ServerPlayerGameMode` на
/// `STOP_DESTROY_BLOCK`): ломать, если прогресс сервера с учётом прошедших тиков не меньше
/// 0.7 (пакеты идут неровно, и счёт сервера отстаёт от клиентского). В творческом —
/// если пауза между блоками почти вышла. Истина — блок пора сломать.
pub(crate) fn finish_mine(host: &mut dyn ServerHost, st: &mut State, player: PlayerRef, dim: &str, id: u64, local: IVec3) -> bool {
    let Some(level) = level_of(&*host, dim) else { return false };
    let Some(world) = st.worlds.get(dim) else { return false };
    let tick = world.tick;
    let Some(sub) = world.subs.get(&id) else { return false };
    let plot = sub.plot.filter(|_| sub.plot_ready).map(|b| arr_i(b + local));
    let state = match plot {
        Some(p) => level.block_state(&*host, p),
        None => sub.visuals.iter().find(|v| v.local == local).map(|v| v.state),
    };
    // Уже сломан (последний удар сервер засчитал сам).
    let Some(state) = state.filter(|s| !is_air(&block_id(&*host, *s))) else { return false };
    if creative(&*host, Some(player)) {
        if st.mine_wait.get(&player).is_some_and(|&t| tick + 2 < t) {
            return false;
        }
        st.mine_wait.insert(player, tick + DESTROY_DELAY);
        return true;
    }
    let Some(m) = st.mining.get(&player) else { return false };
    if m.dim != dim || m.body != id || m.local != local {
        return false;
    }
    let delta = dig_delta(&*host, player, level, plot, state);
    let progress = m.progress + delta * tick.saturating_sub(m.last).min(3) as f32;
    if progress < 0.7 {
        return false;
    }
    if st.mining.remove(&player).is_some_and(|o| o.stage >= 0) {
        send_crack(host, dim, breaker_of(player), id, local, -1, state, 0.0);
    }
    st.mine_wait.insert(player, tick + DESTROY_DELAY);
    true
}

/// Задержка между сломанными блоками (`destroyDelay`), тиков.
const DESTROY_DELAY: u64 = 5;

/// Показал ли клиент сам, что блок сломан в творческом режиме. Блок другого мода он не
/// предсказывает (`client_mine_action`: удар может забрать его мод), поэтому звук и частицы
/// ломающему, как и остальным, шлёт сервер.
fn creative_break_shown(block: &str) -> bool {
    !crate::native_use::foreign(block)
}

/// Удар по блоку тела (ЛКМ нажата или держится): копит прогресс, показывает трещину,
/// стучит и сыплет крошкой.
/// Удар ЛКМ по клетке тела. Some — блок ломается сейчас (истина — клиент игрока предсказал
/// это сам и уже показал звук и частицы). `held` — ЛКМ удерживают: взмах виден и самому.
pub(crate) fn mine(host: &mut dyn ServerHost, st: &mut State, player: PlayerRef, dim: &str, id: u64, local: IVec3, face: IVec3, hit: DVec3, held: bool) -> Option<bool> {
    let Some(level) = level_of(&*host, dim) else { return None };
    let Some(world) = st.worlds.get(dim) else { return None };
    let tick = world.tick;
    let (Some(sub), Some(pose)) = (world.subs.get(&id), world.scene.pose(id)) else { return None };
    let plot = sub.plot.filter(|_| sub.plot_ready).map(|b| arr_i(b + local));
    let state = match plot {
        Some(p) => level.block_state(&*host, p),
        None => sub.visuals.iter().find(|v| v.local == local).map(|v| v.state),
    };
    let Some(state) = state else { return None };
    if is_air(&block_id(&*host, state)) {
        return None;
    }
    let living = mod_api::LivingRef::new(player.entity());
    // Клик клиент машет сам; при удержании ЛКМ по телу клиент не машет — взмах шлёт сервер.
    let _ = living.swing(host, Hand::Main, held);
    // Each fresh creative press can mine immediately. Held attack keeps the ordinary cadence.
    if !held && sub.train.is_some() && creative(&*host,Some(player)) {
        st.mine_wait.insert(player,tick + DESTROY_DELAY);
        return Some(true);
    }
    if st.mine_wait.get(&player).is_some_and(|&t| tick < t) {
        return None;
    }
    let breaker = breaker_of(player);
    if creative(&*host, Some(player)) {
        st.mine_wait.insert(player, tick + DESTROY_DELAY);
        return Some(creative_break_shown(&block_id(&*host, state)));
    }
    // Новый блок — новый прогресс (старая трещина гаснет).
    let same = st.mining.get(&player).is_some_and(|m| m.dim == dim && m.body == id && m.local == local && m.state == state && m.last + 2 >= tick);
    if !same {
        if let Some(old) = st.mining.remove(&player) {
            if old.stage >= 0 {
                send_crack(host, &old.dim, breaker, old.body, old.local, -1, old.state, 0.0);
            }
        }
        st.mining.insert(player, Mining { dim: dim.to_owned(), body: id, local, state, progress: 0.0, stage: -1, last: tick, ticks: 0 });
    }
    if !same && let Some(p) = plot {
        strike_note(host, level, p, state);
    }
    let delta = dig_delta(&*host, player, level, plot, state);
    let center = pose.to_world(local.as_dvec3() + 0.5);
    let Some(m) = st.mining.get_mut(&player) else { return None };
    if m.last == tick && same {
        // Второй удар за тик (пакеты пришли пачкой) не ускоряет ломание.
        return None;
    }
    // Прогресс идёт по тикам сервера, как в ванилле: пакеты ЛКМ приходят неровно (тик без
    // пакета, потом два сразу), и пропущенный тик не должен замедлять ломание.
    let gained = if same { tick.saturating_sub(m.last).clamp(1, 3) } else { 1 };
    m.last = tick;
    m.progress += delta * gained as f32;
    if m.ticks % 4 == 0 {
        if let Some(s) = host.block_states().sound(state) {
            crate::sounds::play(host, level, &s.hit, arr(center), mod_api::SoundSource::Blocks, (s.volume + 1.0) / 8.0, s.pitch * 0.5);
        }
    }
    m.ticks += 1;
    if m.progress >= 1.0 {
        let old = st.mining.remove(&player);
        // Трещина уже была — клиент знал скорость ломания и предсказал конец сам.
        let predicted = old.is_some_and(|o| o.stage >= 0);
        if predicted {
            send_crack(host, dim, breaker, id, local, -1, state, 0.0);
        }
        st.mine_wait.insert(player, tick + DESTROY_DELAY);
        return Some(predicted);
    }
    let stage = ((m.progress * 10.0) as i32).clamp(0, 9);
    if stage != m.stage {
        m.stage = stage;
        send_crack(host, dim, breaker, id, local, stage, state, delta);
    }
    // Крошка от удара (`ParticleEngine.crack`): одна частица у грани.
    if let Some(name) = crumbs_of(&*host, level, plot, state) {
        let n = pose.rotation * face.as_dvec3();
        let at = hit + n * 0.1;
        run_logged(host, &format!(
            "execute in {dim} run particle minecraft:block{{block_state:\"{}\"}} {:.3} {:.3} {:.3} 0.05 0.05 0.05 0 1",
            name.replace('"', ""),
            at.x,
            at.y,
            at.z
        ));
    }
    None
}

/// Удар по нотному блоку играет его ноту (`NoteBlock.attack`, в творческом игра его не зовёт).
fn strike_note(host: &mut dyn ServerHost, level: LevelRef, p: [i32; 3], state: BlockState) {
    if block_id(&*host, state) != "minecraft:note_block" {
        return;
    }
    let Some(name) = host.block_state_string(state) else { return };
    let above = level.block_state(&*host, [p[0], p[1] + 1, p[2]]).is_none_or(|s| is_air(&block_id(&*host, s)));
    if note_plays(kinetics::prop(&name, "instrument").unwrap_or("harp"), above) {
        let _ = level.block_event(host, p, state.block(), 0, 0);
    }
}

/// `NoteBlock.playNote`: сверху должно быть пусто, если это не голова на самом блоке.
fn note_plays(instrument: &str, air_above: bool) -> bool {
    air_above || matches!(instrument, "zombie" | "skeleton" | "creeper" | "dragon" | "wither_skeleton" | "piglin" | "custom_head")
}

/// Игроки, отпустившие ЛКМ или отвернувшиеся: их трещины гаснут.
pub(crate) fn mining_tick(host: &mut dyn ServerHost, st: &mut State, dim: &str) {
    let Some(tick) = st.worlds.get(dim).map(|w| w.tick) else { return };
    let gone: Vec<PlayerRef> = st.mining.iter().filter(|(_, m)| m.dim == dim && m.last + 2 < tick).map(|(p, _)| *p).collect();
    for p in gone {
        if let Some(m) = st.mining.remove(&p) {
            if m.stage >= 0 {
                send_crack(host, dim, breaker_of(p), m.body, m.local, -1, m.state, 0.0);
            }
        }
    }
    st.mine_wait.retain(|_, t| *t > tick);
}

// ───────────────────────── крышки сундуков ─────────────────────────

/// Сколько игроков держат открытым каждый сундук на участках.
static OPENERS: std::sync::Mutex<Option<HashMap<IVec3, u32>>> = std::sync::Mutex::new(None);

/// Игрок открыл или закрыл меню блока `pos` на участке. Первый открывший поднимает крышку
/// сундука, последний закрывший опускает (`ContainerOpenersCounter`); у двойного сундука —
/// обеих половин. Звук сундука Horizon играет мимо хука звуков, поэтому считаем сами.
pub(crate) fn opener(host: &dyn ServerHost, dim: &str, pos: IVec3, open: bool) {
    let Some(level) = level_of(host, dim) else { return };
    let Some(state) = level.block_state(host, arr_i(pos)) else { return };
    if !block_id(host, state).ends_with("chest") {
        return;
    }
    let edge = {
        let mut g = OPENERS.lock().unwrap_or_else(|e| e.into_inner());
        let map = g.get_or_insert_with(HashMap::new);
        let n = map.entry(pos).or_insert(0);
        let before = *n;
        *n = if open { *n + 1 } else { n.saturating_sub(1) };
        let after = *n;
        if after == 0 {
            map.remove(&pos);
        }
        (before == 0) != (after == 0)
    };
    if !edge {
        return;
    }
    let mut cells = vec![pos];
    let text = host.block_state_string(state).unwrap_or_default();
    if matches!(prop(&text, "type"), Some("left") | Some("right")) {
        for d in [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z] {
            let Some(other) = level.block_state(host, arr_i(pos + d)) else { continue };
            let t = host.block_state_string(other).unwrap_or_default();
            if block_id(host, other) == block_id(host, state)
                && prop(&t, "facing") == prop(&text, "facing")
                && matches!(prop(&t, "type"), Some("left") | Some("right"))
                && prop(&t, "type") != prop(&text, "type")
            {
                cells.push(pos + d);
                break;
            }
        }
    }
    for c in cells {
        plot::push_lid(plot::LidEvent { at: c.as_dvec3() + 0.5, open });
    }
}

/// Сундук на участке открылся или закрылся: сказать клиентам, какой сундук тела открыт, —
/// у display крышка своя.
pub(crate) fn send_lids(host: &mut dyn ServerHost, st: &State) {
    let lids = plot::take_lids();
    if lids.is_empty() {
        return;
    }
    let Some(tok) = TO_CLIENT_LID.get() else { return };
    for (dim, world) in &st.worlds {
        let Some(level) = level_of(&*host, dim) else { continue };
        let mut msgs = Vec::new();
        for (id, sub) in &world.subs {
            let (Some(base), true) = (sub.plot, sub.plot_ready) else { continue };
            for v in &sub.visuals {
                let center = (base + v.local).as_dvec3() + 0.5;
                for lid in &lids {
                    if center.distance(lid.at) < 0.25 {
                        msgs.push(look::LidMsg { dim: dim.clone(), body: *id as i64, x: v.local.x, y: v.local.y, z: v.local.z, open: lid.open });
                    }
                }
            }
        }
        if msgs.is_empty() {
            continue;
        }
        for p in level_players(&*host, level) {
            for m in &msgs {
                let _ = tok.send(host, p, m);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Сломанный блок показывает ровно одна сторона: свои блоки предсказывает клиент, чужие — нет.
    #[test]
    fn creative_breaks_of_other_mods_blocks_are_shown_by_the_server() {
        for own in ["minecraft:stone", "create:andesite_casing", "physblock:glue", "aeronautics:levitite", "simulated:sail", "offroad:tire"] {
            assert!(creative_break_shown(own), "{own}");
        }
        for foreign in ["rechiseled:oak_planks", "storagedrawers:oak_full_drawers_1"] {
            assert!(!creative_break_shown(foreign), "{foreign}");
        }
    }

    #[test]
    fn a_struck_note_block_needs_air_above_unless_a_head_stands_on_it() {
        assert!(note_plays("harp", true));
        assert!(!note_plays("harp", false));
        assert!(note_plays("skeleton", false));
    }

    #[test]
    fn ambient_particles_follow_the_block() {
        let t = ambient_of("minecraft:wall_torch[facing=north]", 0.5, 0.5, 0.5).unwrap();
        assert_eq!(t[1].0, "minecraft:flame");
        assert!((t[1].1 - DVec3::new(0.5, 0.92, 0.77)).length() < 1e-9);
        assert!(ambient_of("minecraft:redstone_wire[east=none,north=none,power=0,south=none,west=none]", 0.5, 0.5, 0.5).is_none());
        assert!(ambient_of("minecraft:redstone_wire[east=none,north=none,power=15,south=none,west=none]", 0.5, 0.5, 0.5).is_some());
        assert!(ambient_of("minecraft:furnace[facing=east,lit=false]", 0.5, 0.5, 0.5).is_none());
        assert!(ambient_of("minecraft:furnace[facing=east,lit=true]", 0.5, 0.5, 0.5).is_some());
        assert!(ambient_of("minecraft:redstone_torch[lit=false]", 0.5, 0.5, 0.5).is_none());
        assert!(ambient_of("minecraft:stone", 0.5, 0.5, 0.5).is_none());
        assert_eq!(prop("minecraft:piston[extended=true,facing=east]", "facing"), Some("east"));
        assert_eq!(with_prop("minecraft:piston[extended=true,facing=east]", "extended", "false"), "minecraft:piston[extended=false,facing=east]");
        assert_eq!(direction_named(direction_name(IVec3::NEG_Z)), Some(IVec3::NEG_Z));
        // Блок, выдвинутый на клетку по +X, едет из −X за 2 тика.
        assert_eq!(slide_offset(DVec3::NEG_X, 10, 10), Some(DVec3::NEG_X));
        assert_eq!(slide_offset(DVec3::NEG_X, 10, 11), Some(DVec3::NEG_X * 0.5));
        assert_eq!(slide_offset(DVec3::NEG_X, 10, 12), None);
    }
}
