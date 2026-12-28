//! Create Simulated (MIT) — PhysicsAssemblerBlock, PhysicsAssemblerBlockEntity,
//! PhysicsAssemblerRenderer, PhysicsAssemblerGUIHandler, BlockHoldInteraction, HoldTipManager,
//! SimAssemblyHelper, SimAssemblyContraption, AssemblePacket, PhysicsAssemblerFailedPacket,
//! PhysicsAssemblerFlickAndHoldLeverPacket.
//! Физический сборщик: рычаг тянут мышью, блоки собираются в тело, тело перед разборкой
//! выравнивается по сетке мира.

use super::*;
use create::GlueBox;
use kinetics::ASSEMBLER;
use mod_api::InteractionResult;
use mod_api::PayloadCodec;

/// `SimAssembly`: наибольшие скорость и вращение при разборке, допуск наклона, тики.

const FAIL: &str = "simulated:block.physics_assembler.fail";

/// Рычаг сборщика `pos` (настоящая клетка): щёлкнуть и держать либо отпустить обратно.
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct LeverMsg {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    /// 0 — к миру и держать, 1 — к телу и держать, 2 — не вышло.
    pub kind: u8,
}

pub(crate) static TO_CLIENT: OnceLock<ToClient<LeverMsg>> = OnceLock::new();

/// Разборка, которая ещё выравнивает тело.
struct Align {
    dim: String,
    pos: IVec3,
    ticks: u32,
    ready: u32,
    q: DQuat,
}

#[derive(Default)]
struct Queue {
    jobs: Vec<(String, IVec3)>,
    aligns: Vec<Align>,
}

static QUEUE: Mutex<Option<Queue>> = Mutex::new(None);

fn queue<R>(f: impl FnOnce(&mut Queue) -> R) -> R {
    f(QUEUE.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(Queue::default))
}

pub(crate) fn clear() {
    queue(|q| *q = Queue::default());
}

/// `assembleOrDisassemble` — в тике уровня: сейчас состояние мода может быть занято.
pub(crate) fn request(dim: &str, pos: IVec3) {
    queue(|q| {
        if q.jobs.len() < 64 {
            q.jobs.push((dim.to_owned(), pos));
        }
    });
}

fn is_assembler(host: &dyn Host, level: LevelRef, pos: IVec3) -> Option<String> {
    let s = transport::state_at(host, level, pos);
    (kinetics::block_of(&s) == ASSEMBLER).then_some(s)
}

/// `AssemblePacket`: игрок дотягивается до сборщика (запас 4).
pub(crate) fn from_player(host: &mut dyn ServerHost, level: LevelRef, dim: &str, p: PlayerRef, pos: IVec3, center: DVec3) {
    let ent = p.entity();
    let reach = mod_api::LivingRef::new(ent).attribute_value(&*host, "minecraft:block_interaction_range").unwrap_or(4.5) + 4.0;
    if is_assembler(&*host, level, pos).is_some() && ent.eye_position(&*host).is_some_and(|e| v3(e).distance(center) < reach) {
        request(dim, pos);
        crate::simulated::awards::stat(host, p, "interact_with_assembler");
    }
}

fn lever(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, kind: u8) {
    let Some(tok) = TO_CLIENT.get() else { return };
    let msg = LeverMsg { x: pos.x, y: pos.y, z: pos.z, kind };
    for p in level_players(&*host, level) {
        let _ = tok.send(host, p, &msg);
    }
}

/// `assemblyFailed`.
fn failed(host: &mut dyn ServerHost, level: LevelRef, dim: &str, pos: IVec3, why: String) {
    exception::record(host, level, pos, &Err(why));
    lever(host, level, pos, 2);
    create::play_cmd(host, dim, FAIL, pos, 1.0, 1.0);
}

/// Тело, на участке которого стоит клетка `pos`.
fn body_of(world: &LevelWorld, pos: IVec3) -> Option<u64> {
    world.subs.iter().find_map(|(id, s)| {
        let base = s.plot?;
        s.visuals.iter().any(|v| base + v.local == pos).then_some(*id)
    })
}

pub(crate) fn run(host: &mut dyn ServerHost, st: &mut State) {
    // Данные блоков пишутся только в тике их измерения.
    let dim = host.dimension();
    let (jobs, aligns): (Vec<_>, Vec<_>) = queue(|q| (q.jobs.extract_if(.., |j| j.0 == dim).collect(), q.aligns.extract_if(.., |a| a.dim == dim).collect()));
    if jobs.is_empty() && aligns.is_empty() {
        return;
    }
    let Some(level) = level_of(&*host, &dim) else { return };
    for a in aligns {
        if let Some(a) = tick_align(host, st, level, a) {
            queue(|q| q.aligns.push(a));
        }
    }
    for (_, pos) in jobs {
        let Some(state) = is_assembler(&*host, level, pos) else { continue };
        let on_body = plot::in_area(pos.x, pos.z);
        lever(host, level, pos, !on_body as u8);
        let done = if on_body { start_disassembly(host, st, &dim, level, pos) } else { assemble(host, st, &dim, level, pos, &state) };
        if let Err(e) = done {
            failed(host, level, &dim, pos, e);
        }
    }
}

// ───────────────────────── сборка ─────────────────────────

/// К чему сборщик прикреплён (`getStickyFacing`).
fn sticky(state: &str) -> IVec3 {
    match (kinetics::prop(state, "face"), kinetics::prop(state, "facing").and_then(kinetics::facing_axis)) {
        (Some("ceiling"), _) => IVec3::Y,
        (Some("wall"), Some((axis, dir))) => -kinetics::unit(axis) * dir,
        _ => IVec3::NEG_Y,
    }
}

fn gather(host: &dyn Host, level: LevelRef, glue: &[GlueBox], start: IVec3) -> Result<(Vec<IVec3>, Vec<GlueBox>), String> {
    contraption::Search { host, level, glue, running: &|_| false, loose: true, steady: crate::stabil::NONE }.collect(&[start], &mut HashSet::new(), None)
}

/// Работающие постройки механизмов, что вошли в тело, сначала встают блоками, и блоки эти
/// тоже едут — со своим клеем.
pub(crate) fn settle_inner(host: &mut dyn ServerHost, st: &mut State, dim: &str, level: LevelRef, glue: &[GlueBox], cells: &mut Vec<IVec3>, used: &mut Vec<GlueBox>) {
    let mut have: HashSet<IVec3> = cells.iter().copied().collect();
    let children: Vec<u64> = st
        .world(dim)
        .subs
        .iter()
        .filter(|(_, s)| s.bearing.is_some_and(|b| have.contains(&b.0)))
        .map(|(id, _)| *id)
        .collect();
    if !children.is_empty() {
        for id in children {
            let targets = st.world(dim).scene.settle_targets(id).unwrap_or_default();
            if bearing::disassemble(host, st, dim, level, id, true) {
                cells.extend(targets.iter().map(|t| t.1).filter(|c| have.insert(*c)));
            }
        }
        for b in create::glue_boxes(&*host, dim) {
            if !b.honey && !used.contains(&b) && !glue.contains(&b) && cells.iter().any(|c| b.contains(*c)) {
                used.push(b);
            }
        }
    }
}

/// `assembleFromSingleBlock`.
fn assemble(host: &mut dyn ServerHost, st: &mut State, dim: &str, level: LevelRef, pos: IVec3, state: &str) -> Result<(), String> {
    let start = pos + sticky(state);
    let glue = create::glue_boxes(&*host, dim);
    let (mut cells, mut used) = gather(&*host, level, &glue, start)?;
    settle_inner(host, st, dim, level, &glue, &mut cells, &mut used);
    if cells.is_empty() {
        return Err(String::new());
    }
    // Прошлая ошибка с телом не уезжает.
    exception::record(host, level, pos, &Ok(()));
    // This assembler is the one of the structure; others in it no longer are.
    for c in cells.iter().filter(|c| **c != pos && is_assembler(&*host, level, **c).is_some()).copied().collect::<Vec<_>>() {
        set_primary(host, level, c, false);
    }
    set_primary(host, level, pos, true);
    let (made, _) = st.assemble_one(host, dim, &cells);
    let id = st.last_made.first().copied().filter(|_| made > 0).ok_or_else(String::new)?;
    let world = st.world(dim);
    let min = world.scene.pose(id).ok_or_else(String::new)?.origin.round().as_ivec3();
    if let Some(sub) = world.subs.get_mut(&id) {
        sub.bearing_glue = used.iter().map(|b| b.shift(-min)).collect();
    }
    for b in used {
        create::remove_glue(host, dim, b);
    }
    create::play_cmd(host, dim, "simulated:block.physics_assembler.assemble", pos, 1.0, 1.0);
    Ok(())
}

// ───────────────────────── разборка ─────────────────────────

fn too(key: &str) -> String {
    exception::error(key, &[])
}

/// `PhysicsAssemblerBlockEntity.primaryAssembler`: it put its structure together.
const PRIMARY: &str = "IsPrimary";

fn is_primary(host: &dyn Host, level: LevelRef, pos: IVec3) -> bool {
    let data = host.block_entity(level, pos.to_array()).and_then(|b| b.data(host));
    data.is_some_and(|d| matches!(d.get(&PRIMARY.into()), Some(mod_api::Tag::Byte(1))))
}

fn set_primary(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, on: bool) {
    if is_primary(&*host, level, pos) == on {
        return;
    }
    let Some(be) = host.block_entity(level, pos.to_array()) else { return };
    let mut data = mod_api::Compound::new();
    data.insert(PRIMARY.into(), mod_api::Tag::Byte(i8::from(on)));
    let _ = be.merge_data(host, data);
}

/// `DisassemblyPrevention.checkSubLevelForPrimary`: does another assembler of the structure have the say?
fn other_primary(host: &dyn Host, world: &LevelWorld, level: LevelRef, id: u64, pos: IVec3) -> bool {
    let Some((base, sub)) = world.subs.get(&id).and_then(|s| Some((s.plot?, s))) else { return false };
    let mut cells = sub.visuals.iter().map(|v| base + v.local);
    cells.any(|c| c != pos && is_assembler(host, level, c).is_some() && is_primary(host, level, c))
}

/// `throwDisassemblyExceptions`.
fn check(host: &dyn ServerHost, world: &LevelWorld, level: LevelRef, id: u64) -> Result<(), String> {
    let (lo, hi) = world.scene.body_aabb(id).ok_or_else(String::new)?;
    let (min_y, max_y) = level.dimension_shape(host).map_or((-64, 320), |s| (s.min_y, s.min_y + s.height));
    if hi.y > max_y as f64 || lo.y < min_y as f64 {
        return Err(too("outOfWorld"));
    }
    if world.scene.linvel(id).length() > crate::cfg::SIM_DISASSEMBLY_MAX_VELOCITY.wide() || world.scene.angvel(id).length() > crate::cfg::SIM_DISASSEMBLY_MAX_ANGULAR_VELOCITY.wide() {
        return Err(too("tooFast"));
    }
    if !crate::cfg::SIM_DISALLOW_MID_AIR_DISASSEMBLY.get() {
        return Ok(());
    }
    let (a, b) = (lo.floor().as_ivec3().div_euclid(IVec3::splat(16)) - 1, hi.floor().as_ivec3().div_euclid(IVec3::splat(16)) + 1);
    let near = (a.x..=b.x).any(|x| {
        (a.z..=b.z).any(|z| {
            level
                .chunk_ref(host, [x, z])
                .and_then(|c| c.sections(host))
                .is_some_and(|s| s.iter().any(|s| s.non_empty_blocks > 0 && (a.y..=b.y).contains(&s.y)))
        })
    });
    if near { Ok(()) } else { Err(too("tooFarFromGround")) }
}

/// Ближайший поворот на четверти вокруг вертикали (`getClosestYaw`).
fn upright(q: DQuat) -> DQuat {
    let quarter = std::f64::consts::FRAC_PI_2;
    let yaw = 2.0 * q.y.atan2(q.w);
    DQuat::from_rotation_y((yaw / quarter).round() * quarter)
}

fn start_disassembly(host: &mut dyn ServerHost, st: &mut State, dim: &str, level: LevelRef, pos: IVec3) -> Result<(), String> {
    let world = st.world(dim);
    // Поезда, постройки механизмов и вагонеток разбирает их хозяин.
    let id = body_of(world, pos)
        .filter(|id| world.subs.get(id).is_some_and(|s| s.train.is_none() && s.bearing.is_none() && s.cart.is_none() && s.plot_ready))
        .ok_or_else(String::new)?;
    if crate::cfg::SIM_PRIMARY_DISASSEMBLY.get() && other_primary(&*host, world, level, id, pos) {
        return Err(exception::error("simulated.prevent_disassembly", &[]));
    }
    check(&*host, world, level, id)?;
    let q = upright(world.scene.pose(id).ok_or_else(String::new)?.rotation);
    // Постройки механизмов на этом теле встают в него блоками.
    let cells: HashSet<IVec3> = world.subs.get(&id).and_then(|s| Some((s.plot?, s))).map(|(b, s)| s.visuals.iter().map(|v| b + v.local).collect()).unwrap_or_default();
    let children: Vec<u64> = world.subs.iter().filter(|(_, s)| s.bearing.is_some_and(|b| cells.contains(&b.0))).map(|(id, _)| *id).collect();
    for c in children {
        bearing::disassemble(host, st, dim, level, c, true);
    }
    queue(|x| {
        x.aligns.retain(|a| a.dim != dim || a.pos != pos);
        x.aligns.push(Align { dim: dim.to_owned(), pos, ticks: 0, ready: 0, q });
    });
    Ok(())
}

/// `tickDisassembling`; None — закончилась.
fn tick_align(host: &mut dyn ServerHost, st: &mut State, level: LevelRef, mut a: Align) -> Option<Align> {
    let world = st.world(&a.dim);
    let id = body_of(world, a.pos)?;
    if is_assembler(&*host, level, a.pos).is_none() {
        world.scene.stop_align(id);
        return None;
    }
    a.ticks += 1;
    if a.ticks >= (crate::cfg::SIM_MAX_DISASSEMBLY_TICKS.get() as u32).saturating_mul(5) {
        world.scene.stop_align(id);
        failed(host, level, &a.dim, a.pos, too("couldNotAlign"));
        return None;
    }
    let (angle, far) = world.scene.align(id, a.q)?;
    a.ready = if angle <= crate::cfg::SIM_DISASSEMBLY_DEGREE_TOLERANCE.wide() && far < 0.2 { a.ready + 1 } else { 0 };
    if a.ready <= 5 {
        return Some(a);
    }
    world.scene.stop_align(id);
    let at = plot::seen_center(a.pos);
    let done = check(&*host, world, level, id).and_then(|()| if settle_body(host, &a.dim, world, id, Settle::Overwrite) { Ok(()) } else { Err(too("couldNotAlign")) });
    match done {
        Ok(()) => create::play_at_pub(host, &a.dim, "simulated:block.physics_assembler.disassemble", at, 1.0, 1.0),
        Err(e) => failed(host, level, &a.dim, a.pos, e),
    }
    None
}

// ───────────────────────── блок ─────────────────────────

pub(crate) struct Assembler;

#[mod_api::horizon_part]
impl mod_api::BlockPart for Assembler {
    fn use_without_item(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        // Рычаг тянет клиент и присылает итог пакетом; сам блок срабатывает только от автомата
        // (`DeployerFakePlayer`).
        if host.player(e.click.player).is_none() {
            request(e.click.dimension.key().id(), IVec3::from_array(e.click.pos));
        }
        Some(InteractionResult::Success)
    }
}

#[mod_api::horizon_part]
impl mod_api::BlockEntityPart for Assembler {
    fn block_entity_update_tag(&self, e: &mut mod_api::BlockEntityUpdateTagEvent<'_>) -> Option<mod_api::Compound> {
        exception::update_tag(&e.entity.nbt)
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut mod_api::BlockEntitySubmitEvent<'_>) {
        let Some(s) = host.block_state_string(e.state) else { return };
        let Some(model) = create::model_ref(kinetics::LEVER_MODEL) else { return };
        let (x, y) = kinetics::lever_turns(kinetics::prop(&s, "face").unwrap_or("floor"), kinetics::prop(&s, "facing").unwrap_or("north"));
        let draw = &mut *e.draw;
        let angle = crate::ponder::show::look(e.pos, 0).map_or_else(|| client::angle((0, IVec3::from_array(e.pos)), draw.partial()), |v| v * client::FLICKED);
        draw.push();
        draw.rotate_about([0.0, 1.0, 0.0], -(y as f32), [0.5; 3]);
        draw.rotate_about([1.0, 0.0, 0.0], -(x as f32), [0.5; 3]);
        draw.rotate_about([1.0, 0.0, 0.0], angle, kinetics::LEVER_PIVOT);
        let _ = crate::create::terrain(draw, model, mod_api::TerrainModelOptions::default());
        draw.pop();
    }
}

// ───────────────────────── рычаг на клиенте ─────────────────────────

pub(crate) mod client {
    use super::*;

    /// Тело (0 — мир) и клетка в его сетке.
    pub(crate) type Key = (u64, IVec3);

    pub(super) const FLICKED: f32 = 45.0;
    const PULLED: f32 = 0.015;

    /// `LerpedFloat`: прошлое и нынешнее положение (0..1), цель, держать ли.
    #[derive(Clone, Copy, Debug)]
    struct Arm {
        old: f32,
        now: f32,
        target: f32,
        hold: bool,
    }

    impl Arm {
        fn rest(body: u64) -> Self {
            let v = (body != 0) as u8 as f32;
            Arm { old: v, now: v, target: v, hold: false }
        }
        fn set(&mut self, v: f32) {
            (self.old, self.now) = (self.now, v);
        }
        fn chase(&mut self) {
            let gap = self.target - self.now;
            self.set(if gap.abs() < 1.0 / 2048.0 { self.target } else { self.now + gap * 0.75 });
        }
    }

    /// Рычаг, который тянет этот игрок.
    #[derive(Clone, Copy, Debug)]
    struct Pull {
        key: Key,
        old: f32,
        now: f32,
        velocity: f32,
    }

    impl Pull {
        /// `activeOnMouseMove`.
        fn drag(&mut self, pitch: f64) {
            let scalar = 0.5 - (0.5 - self.now as f64).abs() + 0.05;
            self.now -= ((pitch / 80.0) * scalar) as f32;
            if self.now > 1.0 {
                self.now = 1.0;
            } else if self.now < 0.0 {
                self.now = 0.0;
                self.velocity = 0.0;
            }
        }
        /// Дотянут ли до конца (`release`).
        fn pulled(&self) -> bool {
            if self.key.0 != 0 { self.now < PULLED && self.old < PULLED } else { self.old > 1.0 - PULLED && self.now > 1.0 - PULLED }
        }
    }

    #[derive(Default)]
    struct St {
        arms: HashMap<Key, Arm>,
        pull: Option<Pull>,
        signal: i32,
    }

    static ST: Mutex<Option<St>> = Mutex::new(None);

    fn with<R>(f: impl FnOnce(&mut St) -> R) -> R {
        f(ST.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(St::default))
    }

    pub(crate) fn clear() {
        with(|s| *s = St::default());
    }

    /// Наклон рычага в кадре, градусы.
    pub(crate) fn angle(key: Key, partial: f32) -> f32 {
        let a = with(|s| s.arms.get(&key).copied()).unwrap_or(Arm::rest(key.0));
        (a.old + (a.now - a.old) * partial) * FLICKED
    }

    pub(crate) fn active() -> bool {
        with(|s| s.pull.is_some())
    }

    /// `startHold`.
    pub(crate) fn press(key: Key) {
        with(|s| {
            let v = (key.0 != 0) as u8 as f32;
            s.pull = Some(Pull { key, old: v, now: v, velocity: 0.0 });
        });
    }

    fn center(key: Key) -> Option<DVec3> {
        let c = key.1.as_dvec3() + 0.5;
        if key.0 == 0 { Some(c) } else { Some(crate::client::body_pose(key.0)?.to_world(c)) }
    }

    /// Мышь двигает рычаг вместо взгляда; true — взгляд не поворачивать.
    pub(crate) fn turn(host: &dyn ClientHost, pitch: f64) -> bool {
        let sound = with(|s| {
            let p = s.pull.as_mut()?;
            p.drag(pitch);
            let signal = (p.now * 4.0).round() as i32;
            let (key, now) = (p.key, p.now);
            let changed = std::mem::replace(&mut s.signal, signal) != signal;
            Some((key, now, signal, changed))
        });
        let Some((key, now, signal, changed)) = sound else { return false };
        if changed && let Some(c) = center(key) {
            let name = if signal == 0 || signal == 4 { "simulated:block.physics_assembler.shift" } else { "simulated:block.physics_assembler.tick" };
            createui::play(host, name, c, 0.5, 0.8 + now * 0.3);
        }
        true
    }

    /// Стоит ли в клетке сборщик.
    fn there(host: &dyn ClientHost, key: Key) -> bool {
        let is = |s: &str| kinetics::block_of(s) == ASSEMBLER;
        if key.0 != 0 {
            return crate::client::cell_state(key.0, key.1).is_some_and(|s| is(&s));
        }
        host.local_player().and_then(|p| p.entity().level(host)).is_some_and(|l| is(&transport::state_at(host, l, key.1)))
    }

    pub(crate) fn tick(host: &dyn ClientHost, use_down: bool, screen: bool) {
        let keys = with(|s| s.arms.keys().copied().chain(s.pull.map(|p| p.key)).collect::<Vec<_>>());
        if keys.is_empty() {
            return;
        }
        let gone: HashSet<Key> = keys.into_iter().filter(|k| !there(host, *k)).collect();
        let near = with(|s| s.pull).is_some_and(|p| {
            let Some(player) = host.local_player() else { return false };
            let reach = mod_api::LivingRef::new(player.entity()).attribute_value(host, "minecraft:block_interaction_range").unwrap_or(4.5) + 2.0;
            center(p.key).zip(player.entity().eye_position(host)).is_some_and(|(c, e)| c.distance(DVec3::from_array(e)) < reach)
        });
        let send = with(|s| {
            s.arms.retain(|k, _| !gone.contains(k));
            let mut p = s.pull?;
            if gone.contains(&p.key) {
                s.pull = None;
                return None;
            }
            let arm = s.arms.entry(p.key).or_insert(Arm::rest(p.key.0));
            if !use_down || screen || !near {
                // Отпустили (`release`) или отошли: рычаг щёлкает на место, дотянутый — ждёт ответа.
                s.pull = None;
                if arm.hold {
                    return None;
                }
                let done = !use_down && near && p.pulled();
                arm.set(p.now);
                arm.hold = done;
                arm.target = ((p.key.0 != 0) ^ done) as u8 as f32;
                return done.then_some(p.key);
            }
            p.old = p.now;
            p.now += p.velocity;
            p.velocity *= 0.8;
            if !arm.hold {
                arm.set(p.now);
            }
            s.pull = Some(p);
            None
        });
        with(|s| {
            let pulled = s.pull.map(|p| p.key);
            for (k, a) in s.arms.iter_mut() {
                if a.hold {
                    a.old = a.now;
                } else if pulled != Some(*k) {
                    a.chase();
                }
            }
            s.arms.retain(|k, a| a.hold || pulled == Some(*k) || a.old != a.now || a.now != Arm::rest(k.0).now);
        });
        if let Some((body, pos)) = send {
            let mut m = createui::UiMsg::at(createui::UI_LEVER, pos);
            m.body = body as i64;
            createui::send(m);
        }
    }

    pub(crate) fn on_msg(m: LeverMsg) {
        let key = kinetics::client_key(IVec3::new(m.x, m.y, m.z));
        with(|s| {
            let a = s.arms.entry(key).or_insert(Arm::rest(key.0));
            a.hold = m.kind != 2;
            a.target = if a.hold { m.kind as f32 } else { Arm::rest(key.0).now };
        });
    }

    /// Подсказка под прицелом (`HoldTipManager`).
    pub(crate) fn tip(host: &dyn ClientHost, body: u64) -> Vec<(String, u32)> {
        let key = if body != 0 { "simulated.gui.hold_tip.hold_to_disassemble" } else { "simulated.gui.hold_tip.hold_to_assemble" };
        vec![(String::new(), 0xFF_FFFF), (host.translate(key).unwrap_or_default(), 0xFF_FFFF)]
    }

    /// `renderOverlay`: дорожка рычага у прицела.
    pub(crate) fn hud(draw: &mut dyn mod_api::DrawContext, partial: f32) {
        let Some(p) = with(|s| s.pull) else { return };
        let size = draw.size();
        let (x, y) = ((size[0] as i32 / 2 + 10) as f32, (size[1] as i32 / 2 - 36) as f32);
        let mut blit = |u: f32, v: f32, w: f32, h: f32, x: f32, y: f32| draw.sprite("simulated:gui/assembler", [u, v, w, h], [x, y, w, h], None);
        blit(0.0, 0.0, 14.0, 6.0, x, y);
        for c in 0..6 {
            blit(0.0, 7.0, 14.0, 10.0, x, y + 6.0 + c as f32 * 10.0);
        }
        blit(0.0, 18.0, 14.0, 6.0, x, y + 66.0);
        blit(14.0, 0.0, 18.0, 14.0, x - 2.0, y + 54.0 - 51.0 * (p.old + (p.now - p.old) * partial));
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn lever_needs_a_full_pull_both_ways() {
            let mut p = Pull { key: (0, IVec3::ZERO), old: 0.0, now: 0.0, velocity: 0.0 };
            // Мышь вверх (отрицательный наклон) ведёт рычаг к 1; у краёв он идёт медленнее.
            p.drag(-80.0);
            assert!((p.now - 0.05).abs() < 1e-6);
            for _ in 0..40 {
                p.drag(-80.0);
            }
            assert_eq!(p.now, 1.0);
            assert!(!p.pulled(), "прошлый тик ещё не дотянут");
            p.old = p.now;
            assert!(p.pulled());
            let back = Pull { key: (3, IVec3::ZERO), old: 0.0, now: 0.0, velocity: 0.0 };
            assert!(back.pulled());
        }

        #[test]
        fn lever_flicks_to_rest() {
            let mut a = Arm { old: 0.4, now: 0.4, target: 0.0, hold: false };
            a.chase();
            assert!((a.now - 0.1).abs() < 1e-6);
            for _ in 0..12 {
                a.chase();
            }
            assert_eq!(a.now, 0.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn support_side() {
        let s = |f: &str| format!("{ASSEMBLER}[face={f},facing=east]");
        assert_eq!(sticky(&s("floor")), IVec3::NEG_Y);
        assert_eq!(sticky(&s("ceiling")), IVec3::Y);
        assert_eq!(sticky(&s("wall")), IVec3::NEG_X);
    }

    #[test]
    fn nearest_quarter_turn() {
        let q = DQuat::from_rotation_y(1.4) * DQuat::from_rotation_x(0.2);
        assert!(upright(q).angle_between(DQuat::from_rotation_y(std::f64::consts::FRAC_PI_2)) < 1e-9);
        assert!(upright(-q).angle_between(upright(q)) < 1e-9);
    }
}
