//! Показ сцены, описанной файлом (`ponder::script`), в окне Ponder.
//! Порядок и размеры — из Ponder 1.0.82 (`PonderUI.renderScene`, `PonderScene.SceneTransform`,
//! `WorldSectionElementImpl`, `ParrotElementImpl`, `MinecartElementImpl`, `TextWindowElement`,
//! `InputWindowElement`, Catnip `Outliner`, `AABBOutline`, `BlockClusterOutline`, `LineOutline`)
//! и Create 6.0.10 (`SuperGlueItem.spawnParticles`), MIT.
//!
//! Блоки сцены рисуют те же рендеры, что и в мире. Чтобы их клиентские таблицы (по клетке) не
//! смешивались с настоящими блоками, сцена стоит на высоте, которой в мире не бывает
//! (`LIFT`), и после каждой перемотки переезжает на новый этаж.
use super::adapt;
use super::script::{Input, P, Stack, Text, V};
use super::stage::{Actor, Cell, Entity, Outline, Shape, Spark, Stage, World};
use super::{CHROME, WIDGETS, bounds, fan_parrot, library, native_sections, orbit, rotors, water_mesh};
use mod_api::HostBlockStates;
use mod_api::{BlockEntityDrawContext, BlockState, ClientHost, DrawContext, Identifier, ItemDisplayContext, ItemStack, ModelPart, ParticleKey, ParticleOptions, Scene, SceneBlock, SceneBlockEntity, SceneEntity, SceneParticle, SceneView, serde_json::Value};
use rapier3d_f64::glamx::IVec3;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

/// Нижний этаж сцен: выше любого мира.
const LIFT: i32 = 4096;
const FLOOR: i32 = 64;
const FLOORS: i32 = 60;
/// Клетка носителя всего, что не блок (под сценой).
const EXTRAS: P = [0, -24, 0];
/// Дальше этого от сцены секции прячут (`moveSection` на −1000).
const FAR: f32 = 64.0;

// ───────────────────────── игра глазами проигрывателя ─────────────────────────

pub(super) struct Eyes<'a>(pub &'a dyn ClientHost);
impl World for Eyes<'_> {
    fn boxes(&self, state: &str) -> Vec<[f64; 6]> {
        use mod_api::StateCollision::*;
        match self.0.block_state_id(state).and_then(|s| self.0.block_states().collision(s)) {
            Some(Fixed(b) | Contextual(b)) => b,
            Some(_) => vec![[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]],
            None => vec![],
        }
    }
    fn full(&self, state: &str) -> String {
        let s = adapt::renamed(state);
        let id = self.0.block_state_id(&s).or_else(|| self.0.block_state_from_nbt(&adapt::state_nbt(&s)));
        id.and_then(|b| self.0.block_state_string(b)).unwrap_or_else(|| s.into_owned())
    }
}

/// `/ponder check`: разобрать и проиграть сцены мода (или всех), назвать всё, чего не хватает.
pub(super) fn check(h: &dyn ClientHost, only: Option<&str>) -> Vec<String> {
    let mut out = std::collections::BTreeSet::new();
    let mut n = 0;
    let kinds: std::collections::HashSet<String> = h.entity_type_keys().into_iter().map(|k| k.id(h).to_string()).collect();
    for file in &super::library::get().scenes {
        if only.is_some_and(|m| file.split(':').next() != Some(m)) {
            continue;
        }
        n += 1;
        let eyes = Eyes(h);
        let s = match super::library::Source::load(h, file, &eyes) {
            Ok(s) => s,
            Err(e) => {
                out.insert(format!("{file}: {e}"));
                continue;
            }
        };
        let mut st = s.stage();
        let mut lost = |key: String| {
            if h.translate(&key).is_none() {
                out.insert(format!("{file}: no text {key}"));
            }
        };
        lost(format!("{}.ponder.{}.header", st.script.lang, st.script.id));
        let (mut items, mut strangers) = (Vec::new(), Vec::new());
        for (_, op) in &st.script.steps {
            match op {
                super::script::Op::Text { text: t, .. } => {
                    lost(format!("{}.ponder.{}.{}", st.script.lang, if t.shared { "shared" } else { &st.script.id }, t.key));
                }
                super::script::Op::Put { item, .. } | super::script::Op::Arm { item, .. } | super::script::Op::Swap { item, .. } => items.push(item.clone()),
                super::script::Op::Entity { kind, .. } if !kinds.contains(kind) => {
                    strangers.push(kind);
                }
                _ => {}
            }
        }
        for i in items.iter().filter(|i| !i.is_empty() && stack(h, i).is_none()) {
            out.insert(format!("{file}: no item {i:?}"));
        }
        out.extend(strangers.into_iter().map(|kind| format!("{file}: no entity {kind}")));
        let mut seen = std::collections::BTreeSet::new();
        for i in 0..20_000 {
            // После первого тика: сцена со схемой другого мода сначала заменяет её блоки своими.
            if i % 4 == 1 {
                seen.extend(st.cells.iter().filter(|c| !c.1.air()).map(|(p, c)| adapt::state(&st, *p, c)));
            }
            if st.done() {
                break;
            }
            st.tick(&eyes);
        }
        for s in seen.iter().filter(|s| h.block_state_id(s).is_none()) {
            out.insert(format!("{file}: no state {s}"));
        }
    }
    let mut lines: Vec<_> = out.iter().take(30).cloned().collect();
    lines.push(format!("Ponder: {n} scenes, {} problems", out.len()));
    lines
}

// ───────────────────────── кадр ─────────────────────────

/// Сцена, которую рисуют прямо сейчас. Рендеры блоков спрашивают её вместо мира.
pub(crate) struct Frame {
    pub stage: Arc<Stage>,
    pub partial: f32,
    /// Часы Ponder: не сбрасываются перемоткой (`PonderUI.ponderTicks`).
    pub clock: u32,
    /// Время мира; моменты прошлого в данных блоков отсчитываются от него.
    pub now: i64,
    pub view: SceneView,
    floor: i32,
    carried: HashMap<P, (BlockState, SceneBlockEntity)>,
    states: Arc<BTreeMap<P, String>>,
    flows: Arc<BTreeMap<P, String>>,
    pub crafters: Arc<BTreeMap<P, adapt::Craft>>,
}
thread_local! {
    static FRAME: RefCell<Option<Rc<Frame>>> = const { RefCell::new(None) };
}
impl Frame {
    fn local(&self, pos: [i32; 3]) -> P {
        [pos[0], pos[1] - self.floor, pos[2]]
    }
    pub fn lifted(&self, p: P) -> P {
        [p[0], p[1] + self.floor, p[2]]
    }
    /// Состояние клетки с нашими свойствами.
    pub fn state(&self, p: P) -> &str {
        self.states.get(&p).map_or("minecraft:air", |s| s.as_str())
    }
    /// Жидкость, которая сейчас идёт через трубу.
    pub fn flow(&self, p: P) -> Option<String> {
        self.flows.get(&p).cloned()
    }
    pub fn full(&self, h: &dyn ClientHost, state: &str) -> String {
        Eyes(h).full(state)
    }
    /// Направление от сцены к зрителю.
    pub fn toward(&self) -> [f64; 3] {
        let (sy, cy) = (self.view.yaw as f64).to_radians().sin_cos();
        let (sp, cp) = (self.view.pitch as f64).to_radians().sin_cos();
        [sy * cp, sp, -cy * cp]
    }
    pub fn time(&self) -> f32 {
        self.stage.time as f32 + self.partial
    }
}
/// Кадр и клетка сцены, если `pos` — блок сцены, которую сейчас рисуют.
pub(crate) fn at(pos: [i32; 3]) -> Option<(Rc<Frame>, P)> {
    if pos[1] < LIFT - FLOOR {
        return None;
    }
    let f = FRAME.with(|f| f.borrow().clone())?;
    let p = f.local(pos);
    Some((f, p))
}
pub(crate) fn frame() -> Option<Rc<Frame>> {
    FRAME.with(|f| f.borrow().clone())
}
/// Состояние соседа блока сцены (None — это не сцена).
pub(crate) fn seen(pos: [i32; 3]) -> Option<String> {
    at(pos).map(|(f, p)| f.state(p).to_owned())
}
/// Скорость вращения блока сцены.
pub(crate) fn rpm(pos: [i32; 3]) -> Option<f32> {
    // The second network of a block of the flying mods.
    let outer = crate::kinetics::OUTER.y;
    if pos[1] >= outer {
        return at([pos[0], pos[1] - outer, pos[2]]).map(|(f, p)| f.stage.cells.get(&p).map_or(0.0, adapt::outer_speed));
    }
    at(pos).map(|(f, p)| f.stage.cells.get(&p).map_or(0.0, |c| c.rpm))
}
/// Данные соседа по сцене в нашем формате.
pub(crate) fn seen_nbt(host: &dyn ClientHost, pos: [i32; 3]) -> Option<mod_api::Compound> {
    let (f, p) = at(pos)?;
    Some(f.stage.cells.get(&p).map(|c| adapt::nbt(host, &f, p, c)).unwrap_or_default())
}

/// Команда блоку сцены и число тиков после неё.
fn elapsed(pos: [i32; 3], call: &str) -> Option<Option<f32>> {
    let (f, p) = at(pos)?;
    Some(f.stage.cells.get(&p).and_then(|c| c.machine(call)).map(|(t, _)| f.time() - t as f32))
}
/// Заслонка: `counter` — момент взмаха по часам вызова и направление.
pub(crate) fn flap(counter: Option<(i32, bool)>, now: f64) -> f32 {
    // `LerpedFloat.chase(0, .05, EXP)` от ±1 (`FunnelBlockEntity.flap`).
    counter.map_or(0.0, |(t, inward)| 0.95f32.powf((now - f64::from(t)).max(0.0) as f32) * if inward { -1.0 } else { 1.0 })
}
/// Ход подшипника, блока или руки, которым управляет сценарий. None — не сцена.
pub(crate) fn anim(pos: [i32; 3], what: super::script::Anim) -> Option<f32> {
    let (f, p) = at(pos)?;
    let c = f.stage.cells.get(&p)?;
    Some(c.anim.get(&what).map_or_else(|| adapt::rest(c, what), |v| v.at(f.partial)))
}
/// A moving part of a block of the flying mods (`looks`). None: not in a scene.
pub(crate) fn look(pos: [i32; 3], i: usize) -> Option<f32> {
    let (f, p) = at(pos)?;
    f.stage.cells.get(&p).map(|c| c.looks[i].at(f.partial))
}
/// Насколько опущен пресс (`PressingBehaviour`).
pub(crate) fn press(pos: [i32; 3]) -> Option<f32> {
    let (f, p) = at(pos)?;
    let Some(c) = f.stage.cells.get(&p) else { return Some(0.0) };
    Some(c.machine("press").map_or(0.0, |(t, args)| {
        crate::machines::press_offset(f.stage.time.saturating_sub(t), f.partial, f64::from(c.rpm), args.get("mode").and_then(Value::as_str) == Some("basin"))
    }))
}
/// Вспышка лампочки (`LinkBulbRenderer`): None — не сцена.
pub(crate) fn flash_of(pos: [i32; 3]) -> Option<f32> {
    elapsed(pos, "flash").map(|t| t.map_or(0.0, |t| 0.5f32.powf(t.max(0.0))))
}
/// Показание аналогового рычага (`clientState.chase(state, .2f, EXP)`).
pub(crate) fn lever(pos: [i32; 3]) -> Option<f32> {
    let (f, p) = at(pos)?;
    f.stage.cells.get(&p).map(|c| adapt::lever(c, f.time()))
}
pub(crate) fn boxes_of(host: &dyn mod_api::Host, state: &str) -> Vec<[f64; 6]> {
    use mod_api::StateCollision::*;
    match host.block_state_id(state).and_then(|s| host.block_states().collision(s)) {
        Some(Fixed(b) | Contextual(b)) => b,
        Some(_) => vec![[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]],
        None => vec![],
    }
}
/// Коробки клетки сцены (None — не сцена).
pub(crate) fn boxes(host: &dyn ClientHost, pos: [i32; 3]) -> Option<Vec<[f64; 6]>> {
    seen(pos).map(|s| boxes_of(host, &s))
}

struct Scope;
impl Scope {
    fn enter(f: Frame) -> Self {
        FRAME.with(|c| c.replace(Some(Rc::new(f))));
        Scope
    }
}
impl Drop for Scope {
    fn drop(&mut self) {
        FRAME.with(|c| c.replace(None));
    }
}

// ───────────────────────── показ ─────────────────────────

/// Открытая сцена.
pub(super) struct Show {
    /// Почему движок отказался рисовать последний кадр.
    pub error: Option<String>,
    pub stage: Arc<Stage>,
    /// Состояния клеток с нашими свойствами на этот тик.
    states: Arc<BTreeMap<P, String>>,
    flows: Arc<BTreeMap<P, String>>,
    crafters: Arc<BTreeMap<P, adapt::Craft>>,
    known: HashMap<String, Option<BlockState>>,
    floor: i32,
    clock: u32,
    stamp: Instant,
    /// Тики ожидания удобного чтения: осталось и всего.
    wait: u32,
    length: u32,
    yaw: (f32, f32),
    pitch: (f32, f32),
    frozen: Option<f32>,
    /// Тики после конца (`finishingFlash`, `nextUp`).
    pub after: Option<u32>,
    skins: u32,
    /// Перемотать на этот тик, когда окно снова тикнет.
    pub rewind: Option<u32>,
}
fn next_floor() -> i32 {
    use std::sync::atomic::{AtomicI32, Ordering};
    static NEXT: AtomicI32 = AtomicI32::new(0);
    LIFT + NEXT.fetch_add(1, Ordering::Relaxed).rem_euclid(FLOORS) * FLOOR
}
impl Show {
    pub fn open(h: &dyn ClientHost, file: &str) -> Option<Self> {
        let w = Eyes(h);
        let stage = match library::Source::load(h, file, &w) {
            Ok(s) => s.stage(),
            Err(e) => {
                eprintln!("physblock: Ponder {file}: {e}");
                return None;
            }
        };
        bake(h);
        let mut s = Self {
            error: None,
            stage: Arc::new(stage),
            states: Arc::default(),
            flows: Arc::default(),
            crafters: Arc::default(),
            known: HashMap::new(),
            floor: next_floor(),
            clock: 0,
            stamp: Instant::now(),
            wait: 0,
            length: 0,
            yaw: (0.0, 0.0),
            pitch: (0.0, 0.0),
            frozen: None,
            after: None,
            skins: fan_parrot::choose(0) as u32,
            rewind: None,
        };
        s.refresh();
        Some(s)
    }
    fn refresh(&mut self) {
        let st = &self.stage;
        self.states = Arc::new(st.cells.iter().map(|(p, c)| (*p, adapt::state(st, *p, c))).collect());
        self.flows = Arc::new(adapt::flows(st));
        self.crafters = Arc::new(adapt::crafters(st));
    }
    /// Один тик окна.
    pub fn tick(&mut self, h: &dyn ClientHost, paused: bool, slow: bool) {
        if let Some(t) = self.rewind.take() {
            self.seek(h, t);
        }
        if paused {
            self.frozen.get_or_insert_with(|| self.stamp.elapsed().as_secs_f32().mul_add(20.0, 0.0).clamp(0.0, 1.0));
            return;
        }
        self.frozen = None;
        self.stamp = Instant::now();
        self.yaw.0 = self.yaw.1;
        self.pitch.0 = self.pitch.1;
        if self.wait > 0 {
            self.wait -= 1;
            return;
        }
        let st = Arc::make_mut(&mut self.stage);
        st.tick(&Eyes(h));
        self.clock = self.clock.wrapping_add(1);
        self.yaw.1 += (st.turn - self.yaw.1) * 0.1;
        self.pitch.1 += (st.tilt - self.pitch.1) * 0.1;
        self.length = if slow && st.texts.iter().any(Option::is_some) { 2 } else { 0 };
        self.wait = self.length;
        self.after = if st.time >= st.script.total.saturating_sub(1) { Some(self.after.map_or(0, |n| n + 1)) } else { None };
        self.refresh();
    }
    /// Перейти к тику шкалы.
    pub fn seek(&mut self, h: &dyn ClientHost, time: u32) {
        let st = Arc::make_mut(&mut self.stage);
        st.seek(time, &Eyes(h));
        self.yaw = (st.turn, st.turn);
        self.pitch = (st.tilt, st.tilt);
        self.floor = next_floor();
        self.after = None;
        self.wait = 0;
        self.refresh();
    }
    /// Название сцены (`header`).
    pub fn title(&self, h: &dyn ClientHost) -> String {
        let s = &self.stage.script;
        let k = format!("{}.ponder.{}.header", s.lang, s.id);
        h.translate(&k).unwrap_or(k)
    }
    fn partial(&self) -> f32 {
        let f = self.frozen.unwrap_or_else(|| (self.stamp.elapsed().as_secs_f32() * 20.0).clamp(0.0, 1.0));
        ((self.length - self.wait.min(self.length)) as f32 + f) / (self.length + 1) as f32
    }
    pub fn progress(&self) -> (u16, Vec<u16>, u16) {
        let s = &self.stage.script;
        (s.total as u16, s.keyframes.iter().map(|&k| k as u16).collect(), self.stage.time.min(u32::from(u16::MAX)) as u16)
    }
    fn view(&self, partial: f32) -> SceneView {
        let s = &self.stage.script;
        let side = s.plate[2] as f32 / 2.0;
        SceneView::new([s.plate[0] as f32 + side, 1.0 - self.stage.lift.at(partial), s.plate[1] as f32 + side], 325.0 + self.yaw.0 + (self.yaw.1 - self.yaw.0) * partial, 35.0 + self.pitch.0 + (self.pitch.1 - self.pitch.0) * partial, 30.0 * self.stage.zoom.at(partial))
    }
    fn block(&mut self, h: &dyn ClientHost, state: &str) -> Option<BlockState> {
        if let Some(b) = self.known.get(state) {
            return *b;
        }
        let b = h.block_state_id(state);
        if b.is_none() {
            eprintln!("physblock: Ponder {}: no state {state}", self.stage.script.id);
        }
        self.known.insert(state.to_owned(), b);
        b
    }

    /// Нарисовать сцену. Возвращает название блока под курсором, если его ищут.
    pub fn draw(&mut self, h: &dyn ClientHost, d: &mut dyn DrawContext, size: [f32; 2], find: Option<[f32; 2]>) -> Option<Option<String>> {
        let empty = h.block_state_id(rotors::CARRIER)?;
        let stage = self.stage.clone();
        let states = self.states.clone();
        let partial = self.partial();
        let view = self.view(partial);
        let mut blocks: Vec<SceneBlock> = Vec::new();
        let mut poses = native_sections::PoseList::default();
        let mut found: Option<(f32, String)> = None;
        let mut entities: Vec<(usize, P, Option<BlockState>)> = Vec::new();
        for s in &stage.sections {
            let fade = s.fade.at(partial);
            if !s.visible || fade <= 0.0 {
                continue;
            }
            let (shift, turn, pivot) = s.pose(partial);
            if shift.iter().any(|v| v.abs() > FAR) {
                continue;
            }
            let first = blocks.len();
            for &p in &s.cells {
                let (Some(cell), Some(state)) = (stage.cells.get(&p), states.get(&p)) else { continue };
                if cell.air() {
                    continue;
                }
                let Some(b) = self.block(h, state) else { continue };
                let pos = [p[0], p[1] + self.floor, p[2]];
                let light = |b| native_sections::lit(b, fade);
                if let Some(at) = find {
                    let c: V = std::array::from_fn(|i| p[i] as f32 + 0.5);
                    let r = super::stage::rotate(std::array::from_fn(|i| c[i] - pivot[i]), turn);
                    let q = super::projection(view, size, std::array::from_fn(|i| pivot[i] + r[i] + shift[i]));
                    let near = (q[0] - at[0]).powi(2) + (q[1] - at[1]).powi(2) < (view.scale * 0.5).powi(2);
                    if near && found.as_ref().is_none_or(|f| q[2] > f.0) {
                        found = Some((q[2], state.clone()));
                    }
                }
                if fluid_of(state).is_some() || adapt::carried(state) {
                    entities.push((blocks.len(), p, Some(b)));
                    blocks.push(light(rotors::carrier(pos, empty)));
                } else {
                    if h.block_states().has_block_entity(b) == Some(true) || h.block_states().block_entity_type(b).is_some() {
                        entities.push((blocks.len(), p, None));
                    }
                    blocks.push(light(SceneBlock::new(pos, b, None)));
                }
            }
            let mut lifted = pivot;
            lifted[1] += self.floor as f32;
            poses.section(first, blocks.len() - first, shift, engine_angles(turn), lifted);
        }
        blocks.push(rotors::carrier([EXTRAS[0], EXTRAS[1] + self.floor, EXTRAS[2]], empty));

        let scope = Scope::enter(Frame {
            stage: stage.clone(),
            partial,
            clock: self.clock,
            now: adapt::BASE + i64::from(stage.time),
            view,
            floor: self.floor,
            carried: HashMap::new(),
            states,
            flows: self.flows.clone(),
            crafters: self.crafters.clone(),
        });
        // Данные блок-сущностей собираются уже внутри кадра: соседей они тоже берут из сцены.
        let f = frame()?;
        let mut carried = HashMap::new();
        for (i, p, own) in entities {
            let Some(cell) = stage.cells.get(&p) else { continue };
            let b = own.unwrap_or(blocks[i].state);
            let Some(be) = entity_of(h, &f, p, cell, b) else { continue };
            match own {
                Some(b) => {
                    carried.insert(p, (b, be));
                }
                None => blocks[i].entity = Some(be),
            }
        }
        drop(f);
        FRAME.with(|c| {
            if let Some(f) = c.borrow_mut().as_mut().and_then(Rc::get_mut) {
                f.carried = carried;
            }
        });

        if stage.shadow {
            let by = stage.shade.at(partial);
            let mut under = view;
            under.center = std::array::from_fn(|i| view.center[i] - by[i]);
            super::platform_shadow_of(d, under, size, stage.script.plate.map(|v| v as f32), flash(self.after, partial));
        }
        let mut lifted = view;
        lifted.center[1] += self.floor as f32;
        let mut living = Vec::new();
        for e in stage.entities.iter().flatten().filter(|e| !matches!(e.kind.as_str(), "minecraft:item" | "create:package")) {
            living.push(living_entity(e, partial, self.floor));
        }
        let scene = Scene::new(blocks)
            .with_clock(mod_api::SceneClock::new(0x5043_0000 | self.floor as u32, u64::from(self.clock), partial))
            .with_entities(living)
            .with_particles(sparks(h, &stage, self.floor, self.skins));
        let drawn = poses.try_draw(d, [0.0, 0.0, size[0], size[1]], &scene, lifted);
        drop(scope);
        self.error = drawn.err();
        self.error.is_none().then(|| found.map(|f| f.1))
    }

    /// Подписи и подсказки управления поверх сцены.
    pub fn overlays(&self, h: &dyn ClientHost, d: &mut dyn DrawContext, size: [f32; 2]) {
        let partial = self.partial();
        let view = self.view(partial);
        let s = &self.stage.script;
        for t in self.stage.texts.iter().flatten() {
            text(h, d, view, size, &s.lang, &s.id, &t.what, t.fade.at(partial));
        }
        for i in self.stage.inputs.iter().flatten() {
            input(h, d, view, size, &i.what, i.fade.at(partial));
        }
    }
}
/// Вспышка подложки в конце сцены (`finishingFlash`): через 30 тиков, потом гаснет.
fn flash(after: Option<u32>, partial: f32) -> f32 {
    match after {
        Some(n) if n >= 30 => 0.9 * 0.9f32.powf((n - 30) as f32 + partial),
        _ => 0.0,
    }
}
/// «Дальше»: насколько видна подсказка (`nextUp`).
pub(super) fn next_up(after: Option<u32>) -> f32 {
    after.and_then(|n| n.checked_sub(50)).map_or(0.0, |n| 1.0 - 0.6f32.powi(n as i32 + 1))
}

/// Углы движка: он поворачивает вокруг X, потом Y, потом Z, а Ponder — Z, Y, X.
fn engine_angles(turn: V) -> V {
    if turn.iter().filter(|v| **v != 0.0).count() < 2 {
        return turn;
    }
    let col = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]].map(|v| super::stage::rotate(v, turn));
    let y = (-col[0][2]).clamp(-1.0, 1.0).asin();
    let (x, z) = if y.cos().abs() > 1e-4 { (col[1][2].atan2(col[2][2]), col[0][1].atan2(col[0][0])) } else { ((-col[2][1]).atan2(col[1][1]), 0.0) };
    [x, y, z].map(f32::to_degrees)
}

fn entity_of(h: &dyn ClientHost, f: &Rc<Frame>, p: P, cell: &Cell, b: BlockState) -> Option<SceneBlockEntity> {
    let kind = h.block_states().block_entity_type(b)?;
    let nbt = if kind.starts_with("minecraft:") { (*cell.nbt).clone() } else { adapt::nbt(h, f, p, cell) };
    let mut fields = mod_api::item::containers::ModBlockEntityFields::default();
    fields.nbt = nbt;
    Some(SceneBlockEntity::new(Identifier::parse(&kind).ok()?, fields))
}

/// Носитель: блок, который рисует сама блок-сущность, жидкость или всё остальное.
pub(super) fn submit(h: &dyn ClientHost, pos: [i32; 3], d: &mut dyn BlockEntityDrawContext) -> bool {
    let Some((f, p)) = at(pos) else { return false };
    if p == EXTRAS {
        d.push();
        d.translate(EXTRAS.map(|v| -v as f32));
        extras(h, &f, d);
        d.pop();
        return true;
    }
    if let Some((b, be)) = f.carried.get(&p) {
        d.block_entity(*b, be);
    }
    if let Some((id, _)) = fluid_of(f.state(p)) {
        fluid(h, &f, p, id, d);
    }
    true
}

// ───────────────────────── жидкости ─────────────────────────

/// Жидкость блока и её уровень (0 — источник).
fn fluid_of(state: &str) -> Option<(&str, u8)> {
    let id = crate::kinetics::block_of(state);
    if matches!(id, "minecraft:water" | "minecraft:lava" | "create:honey" | "create:chocolate") || crate::api::fluids::placeable(id) {
        return Some((id, crate::kinetics::prop(state, "level").and_then(|v| v.parse().ok()).unwrap_or(0)));
    }
    None
}
fn fluid(h: &dyn ClientHost, f: &Frame, p: P, id: &str, d: &mut dyn BlockEntityDrawContext) {
    let sprites = match id {
        "minecraft:water" => ("block/water_still", "block/water_flow", 0x3f76e4),
        "minecraft:lava" => ("block/lava_still", "block/lava_flow", 0xffffff),
        "create:honey" => ("create:fluid/honey_still", "create:fluid/honey_flow", 0xffffff),
        "create:chocolate" => ("create:fluid/chocolate_still", "create:fluid/chocolate_flow", 0xffffff),
        _ => match (crate::api::fluids::sprite(id), crate::api::fluids::flow(id)) {
            (Some(still), Some(flow)) => (still, flow, 0xffffff),
            _ => return,
        },
    };
    let mut faces = water_mesh::mesh(p, |q| {
        let s = f.state(q);
        match fluid_of(s) {
            Some((other, l)) if other == id => water_mesh::Cell::Water(l),
            _ if h.block_state_id(s).and_then(|b| h.block_states().is_solid_render(b)) == Some(true) => water_mesh::Cell::Full,
            _ => water_mesh::Cell::Air,
        }
    });
    for x in &mut faces {
        x.sprite = if x.sprite == water_mesh::STILL { sprites.0 } else { sprites.1 };
    }
    super::water::draw_fluid_as(d, &faces, [0.0; 3], [sprites.0, sprites.1], sprites.2);
}

// ───────────────────────── всё, что не блоки ─────────────────────────

static PARTS: Mutex<Option<(Option<Arc<ModelPart>>, Option<Arc<ModelPart>>)>> = Mutex::new(None);
/// Модели попугая и вагонетки (после загрузки ресурсов).
pub(crate) fn bake(h: &dyn ClientHost) {
    super::belt::bake(h);
    let mut g = PARTS.lock().unwrap_or_else(|e| e.into_inner());
    let old = g.take().unwrap_or_default();
    *g = Some((
        fan_parrot::bake(h).map(Arc::new).or(old.0),
        h.bake_layer("minecraft:minecart#main").map(Arc::new).or(old.1),
    ));
}
fn parts() -> (Option<Arc<ModelPart>>, Option<Arc<ModelPart>>) {
    PARTS.lock().unwrap_or_else(|e| e.into_inner()).clone().unwrap_or_default()
}

pub(crate) fn stack(h: &dyn mod_api::Host, s: &Stack) -> Option<ItemStack> {
    let key = Identifier::parse(&s.id).ok().and_then(|i| h.item_key(&i))?;
    let mut out = ItemStack::new(key, s.count.max(1))?;
    if s.glint {
        let mut c = mod_api::Compound::new();
        c.insert("minecraft:enchantment_glint_override".into(), mod_api::Tag::Byte(1));
        let _ = out.set_components(c);
    }
    Some(out)
}

fn extras(h: &dyn ClientHost, f: &Frame, d: &mut dyn BlockEntityDrawContext) {
    let (parrot, cart) = parts();
    let light = d.light();
    for e in f.stage.entities.iter().flatten() {
        dropped(h, f, d, e);
    }
    for a in &f.stage.actors {
        let fade = a.fade.at(f.partial);
        if !a.visible || fade <= 0.0 {
            continue;
        }
        let level = if fade >= 1.0 { 0xF0F0 } else { ((5.0 + 10.0 * fade) as u32 * 16) * 0x101 };
        d.set_light(level);
        d.push();
        let o = a.offset.at(f.partial);
        d.translate(std::array::from_fn(|i| a.at[i] + o[i] + a.fade_dir[i] * (fade - 1.0)));
        actor(h, f, d, a, parrot.as_deref(), cart.as_deref());
        d.pop();
    }
    d.set_light(light);
    for (&p, &n) in &f.stage.cracks {
        if !(0..10).contains(&n) {
            continue;
        }
        let sprite = format!("block/destroy_stage_{n}");
        let boxes = h.block_state_id(f.state(p)).and_then(|b| match h.block_states().collision(b) {
            Some(mod_api::StateCollision::Fixed(b) | mod_api::StateCollision::Contextual(b)) if !b.is_empty() => Some(b),
            _ => None,
        });
        for b in boxes.unwrap_or_else(|| vec![[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]]) {
            let face = Some(mod_api::CubeFace::new(&sprite));
            let e = 0.02;
            d.cube(
                std::array::from_fn(|i| (p[i] as f32 + b[i] as f32) * 16.0 - e),
                std::array::from_fn(|i| (p[i] as f32 + b[i + 3] as f32) * 16.0 + e),
                [face; 6],
                0xFF_FFFF,
            );
        }
    }
    for r in f.stage.ropes.values() {
        rope(d, &r.points(f.partial));
    }
    d.set_light(0xF0F0);
    for o in f.stage.outlines.values() {
        outline(d, o, f.partial);
    }
    d.set_light(light);
}

/// Предмет или посылка, лежащие в сцене (`ItemEntityRenderer`, `PackageRenderer`).
fn dropped(h: &dyn ClientHost, f: &Frame, d: &mut dyn BlockEntityDrawContext, e: &Entity) {
    let Some(item) = e.item.as_ref().and_then(|s| stack(h, s)) else { return };
    let at = e.pos.at(f.partial);
    d.push();
    d.translate(at);
    if e.kind == "create:package" {
        let id = &e.item.as_ref().expect("checked").id;
        d.translate([-0.5, 0.0, -0.5]);
        d.rotate_about([0.0, 1.0, 0.0], -(e.yaw + 90.0), [0.5, 0.0, 0.5]);
        crate::create::draw_model(d, &format!("create:item/{}", id.trim_start_matches("create:")), &[], None);
        d.pop();
        return;
    }
    let id = item.item().id(h).to_string();
    let block = crate::beltinv::item_is_3d(h, &id, item.item());
    let t = e.age as f32 + f.partial;
    let bob = (t / 10.0).sin() * 0.1 + 0.1;
    d.translate([0.0, bob + 0.25 * if block { 0.25 } else { 0.5 }, 0.0]);
    d.rotate_about([0.0, 1.0, 0.0], (t / 20.0).to_degrees(), [0.0; 3]);
    // `ItemEntityRenderer.getRenderedAmount`.
    let copies = match item.count() {
        0..=1 => 1,
        2..=16 => 2,
        17..=32 => 3,
        33..=48 => 4,
        _ => 5,
    };
    for i in 0..copies {
        d.push();
        if i > 0 {
            let r = |k: u32| ((i as u32 * 31 + k * 17) % 13) as f32 / 6.0 - 1.0;
            d.translate(if block { [r(1) * 0.15, r(2) * 0.15, r(3) * 0.15] } else { [r(1) * 0.075, r(2) * 0.075, i as f32 * 0.09375 * 0.5] });
        }
        d.item(&item, ItemDisplayContext::Ground, None, i);
        d.pop();
    }
    d.pop();
}

fn actor(h: &dyn ClientHost, f: &Frame, d: &mut dyn BlockEntityDrawContext, a: &Actor, parrot: Option<&ModelPart>, cart: Option<&ModelPart>) {
    let turn = a.turn.at(f.partial);
    if let Some(kind) = &a.cart {
        let Some(m) = cart else { return };
        // `MinecartRenderer` при нулевом повороте сущности.
        d.rotate_about([0.0, 1.0, 0.0], a.yaw.at(f.partial) + turn[1], [0.0; 3]);
        d.translate([0.0, 0.375, 0.0]);
        d.rotate_about([0.0, 1.0, 0.0], 180.0, [0.0; 3]);
        let (block, offset) = match kind.as_str() {
            "chest" => (Some("minecraft:chest"), 8.0),
            "furnace" => (Some("minecraft:furnace"), 6.0),
            _ => (None, 6.0),
        };
        if let Some(k) = block.and_then(|b| h.block_key(b)) {
            d.push();
            d.scale([0.75; 3]);
            d.translate([-0.5, (offset - 8.0) / 16.0, 0.5]);
            d.rotate_about([0.0, 1.0, 0.0], 90.0, [0.0; 3]);
            d.block(k, &[("facing", "north")]);
            d.pop();
        }
        d.scale([-1.0, -1.0, 1.0]);
        d.model_part(m, "entity/minecart/minecart", 0xFF_FFFF);
        return;
    }
    let Some(m) = parrot else { return };
    let mut m = m.clone();
    let yaw = a.yaw.at(f.partial) + turn[1];
    let flap = a.flap.at(f.partial);
    // Ponder поворачивает саму матрицу, а сущность смотрит на юг.
    d.rotate_about([0.0, 1.0, 0.0], if matches!(a.pose, super::script::Pose::Poi | super::script::Pose::Cursor) { -yaw } else { yaw }, [0.0; 3]);
    let dance = a.pose == super::script::Pose::Dance;
    fan_parrot::pose(&mut m, a.age as f32 + f.partial, flap, a.pitch.at(f.partial), dance, a.pose == super::script::Pose::Flap);
    d.push();
    d.scale([1.0, -1.0, -1.0]);
    d.translate([0.0, -1.501, 0.0]);
    let skin = fan_parrot::SKINS[a.skin % fan_parrot::SKINS.len()];
    d.model_part(&m, skin, 0xFF_FFFF);
    d.pop();
    if a.wrench
        && let Some(k) = Identifier::parse("create:wrench").ok().and_then(|i| h.item_key(&i))
        && let Some(s) = ItemStack::new(k, 1)
    {
        // `ParrotElement` с ключом: в лапе.
        d.push();
        d.translate([0.0, 0.25, 0.25]);
        d.scale([0.5; 3]);
        d.item(&s, ItemDisplayContext::Ground, None, 0);
        d.pop();
    }
    if a.conductor {
        // `TrainHatRenderer` на попугае.
        d.push();
        d.translate([-0.5, 0.55, -0.5]);
        d.translate([0.5, 0.5, 0.5]);
        d.scale([0.5; 3]);
        d.translate([-0.5, -0.5, -0.5]);
        crate::create::draw_model(d, "create:entity/train_hat", &[], None);
        d.pop();
    }
}

fn living_entity(e: &Entity, partial: f32, floor: i32) -> SceneEntity {
    use mod_api::{Compound, Tag};
    let mut c = Compound::new();
    if let Some(color) = &e.color {
        let n = crate::nixie::DYES.iter().position(|d| d.0 == color).unwrap_or(0) as i8;
        c.insert("Color".into(), Tag::Byte(n as _));
    }
    if e.sheared {
        c.insert("Sheared".into(), Tag::Byte(1));
    }
    let p = e.pos.at(partial);
    SceneEntity::new(mod_api::GuiEntity::with_data(e.kind.clone(), c), [p[0] as f64, (p[1] + floor as f32) as f64, p[2] as f64]).turned(e.yaw, e.yaw, 0.0)
}

// ───────────────────────── обводки ─────────────────────────

/// `RopeStrandElement.renderLast`: a link between every two points and a knot at each inner one.
fn rope(d: &mut dyn BlockEntityDrawContext, points: &[V]) {
    use rapier3d_f64::glamx::{DQuat, DVec3};
    let points: Vec<DVec3> = points.iter().map(|p| DVec3::from_array(p.map(f64::from))).collect();
    let mut last = DQuat::IDENTITY;
    for (i, w) in points.windows(2).enumerate() {
        let len = w[0].distance(w[1]);
        if len < 1e-3 {
            continue;
        }
        let q = crate::rope::turn((w[1] - w[0]) / len);
        let mut part = |name: &str, q: DQuat, at: DVec3, long: f64, low: f32| {
            d.push();
            d.translate(at.as_vec3().to_array());
            crate::bigprops::turn(d, q, DVec3::ZERO);
            d.scale([1.0, long as f32, 1.0]);
            d.translate([-0.5, low, -0.5]);
            crate::create::draw_model(d, name, &[], None);
            d.pop();
        };
        part("simulated:block/rope/rope", q, w[0], len, 0.0);
        if i > 0 {
            part("simulated:block/rope/knot", last.slerp(q, 0.5), w[0], 1.0, -0.5);
        }
        last = q;
    }
}

fn outline(d: &mut dyn BlockEntityDrawContext, o: &Outline, partial: f32) {
    let a = o.alpha(partial);
    if a < 0.125 {
        return;
    }
    let r = o.width * a / 2.0;
    let color = o.color & 0xFF_FFFF;
    let face = Some(bounds::white());
    let (lo, hi) = o.bounds(partial);
    let ends;
    let shape = if let Shape::Stretch(..) = o.shape {
        ends = Shape::Line(lo, hi);
        &ends
    } else {
        &o.shape
    };
    match shape {
        Shape::Stretch(..) => {}
        Shape::Box(..) => {
            let e = 1.0 / 128.0;
            for (from, to) in bounds::edges(lo.map(|v| v - e), hi.map(|v| v + e), r) {
                d.cube(from, to, [face; 6], color);
            }
        }
        Shape::Line(a, b) => {
            let v: V = std::array::from_fn(|i| b[i] - a[i]);
            let len = v.iter().map(|x| x * x).sum::<f32>().sqrt();
            if len < 1e-4 {
                return;
            }
            d.push();
            d.translate(*a);
            d.rotate_about([0.0, 1.0, 0.0], v[0].atan2(v[2]).to_degrees(), [0.0; 3]);
            d.rotate_about([1.0, 0.0, 0.0], -(v[1] / len).clamp(-1.0, 1.0).asin().to_degrees(), [0.0; 3]);
            let r = r * 16.0;
            d.cube([-r, -r, -r], [r, r, len * 16.0 + r], [face; 6], color);
            d.pop();
        }
        Shape::Cells(cells) => {
            for (from, to) in cluster_edges(cells) {
                let e = 1.0 / 128.0;
                let _ = e;
                d.cube(from.map(|v| (v as f32 - r) * 16.0), to.map(|v| (v as f32 + r) * 16.0), [face; 6], color);
            }
        }
    }
}
/// Рёбра поверхности набора клеток (`BlockClusterOutline`): там, где вокруг ребра не все клетки
/// одинаковы и грани не лежат в одной плоскости.
fn cluster_edges(cells: &super::script::Cells) -> Vec<(P, P)> {
    let set: std::collections::BTreeSet<P> = cells.each().collect();
    let mut out: Vec<(P, P)> = Vec::new();
    for axis in 0..3 {
        let (j, k) = ((axis + 1) % 3, (axis + 2) % 3);
        let mut edges = std::collections::BTreeSet::new();
        for c in &set {
            for (a, b) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let mut p = *c;
                p[j] += a;
                p[k] += b;
                edges.insert(p);
            }
        }
        for p in edges {
            let has = |a: i32, b: i32| {
                let mut q = p;
                q[j] -= a;
                q[k] -= b;
                set.contains(&q)
            };
            let n = [has(0, 0), has(1, 0), has(0, 1), has(1, 1)];
            let count = n.iter().filter(|v| **v).count();
            if count == 1 || count == 3 || count == 2 && n[0] == n[3] {
                let mut q = p;
                q[axis] += 1;
                // Соседние отрезки одной линии — одним бруском.
                match out.iter_mut().rev().find(|(a, b)| *b == p && a[j] == p[j] && a[k] == p[k] && b[axis] - a[axis] > 0) {
                    Some(prev) => prev.1 = q,
                    None => out.push((p, q)),
                }
            }
        }
    }
    out
}

// ───────────────────────── частицы ─────────────────────────

const PARTICLES: [&str; 15] = [
    "minecraft:dust",
    "minecraft:block",
    "minecraft:large_smoke",
    "minecraft:smoke",
    "minecraft:spit",
    "minecraft:poof",
    "minecraft:cloud",
    "minecraft:flame",
    "minecraft:end_rod",
    "minecraft:happy_villager",
    "create:wifi",
    "create:air",
    "physblock:air_propeller",
    "minecraft:soul_fire_flame",
    "minecraft:lava",
];
static KEYS: OnceLock<Vec<ParticleKey>> = OnceLock::new();
pub(super) fn register(r: &mut dyn mod_api::Registrar) {
    let _ = KEYS.set(PARTICLES.iter().map(|id| r.particle_key(id)).collect());
}
fn particle(id: &str) -> Option<ParticleKey> {
    PARTICLES.iter().position(|p| *p == id).and_then(|i| KEYS.get()?.get(i).copied())
}

fn sparks(h: &dyn ClientHost, stage: &Stage, floor: i32, seed: u32) -> Vec<SceneParticle> {
    let mut out = Vec::new();
    let up = |p: V| [p[0] as f64, (p[1] + floor as f32) as f64, p[2] as f64];
    let vel = |v: V| v.map(f64::from);
    let mut n = seed.wrapping_add(stage.time.wrapping_mul(0x9e37_79b9)) | 1;
    let mut rnd = || {
        n ^= n << 13;
        n ^= n >> 17;
        n ^= n << 5;
        (n >> 8) as f32 / 16_777_216.0
    };
    let slime = || stack(h, &Stack { id: "minecraft:slime_ball".into(), count: 1, ..Stack::default() }).and_then(|s| h.item_particle_options(&s));
    for s in &stage.sparks {
        match s {
            Spark::Dust { at, color } => {
                let rgb = [16, 8, 0].map(|i| (color >> i & 255) as f32 / 255.0);
                if let Some(k) = particle("minecraft:dust") {
                    out.push(SceneParticle::new(ParticleOptions::dust(k, rgb, 1.0), up(*at), [0.0; 3]));
                }
            }
            Spark::Kind { at, motion, kind } => {
                let text = |k: &str| kind.get(k).and_then(Value::as_str).unwrap_or_default();
                let o = match text("type") {
                    "minecraft:item" => stack(h, &Stack { id: text("item").into(), count: 1, ..Stack::default() }).and_then(|s| h.item_particle_options(&s)),
                    "minecraft:block" => crumb(h, text("state")),
                    // Своей частицы жидкости в Horizon нет: крошка с её текстурой.
                    "create:fluid_particle" => particle("minecraft:block").map(|k| ParticleOptions::block(k, crate::material_fluids::sprite(text("fluid")).unwrap_or("block/water_still").to_owned(), 0xFF_FFFF)),
                    "minecraft:dust" => particle("minecraft:dust").map(|k| {
                        let color = kind.get("color").and_then(Value::as_u64).unwrap_or(0xFF_0000);
                        ParticleOptions::dust(k, [16, 8, 0].map(|i| (color >> i & 255) as f32 / 255.0), kind.get("size").and_then(Value::as_f64).unwrap_or(1.0) as f32)
                    }),
                    id => particle(id).map(ParticleOptions::simple),
                };
                if let Some(o) = o {
                    out.push(SceneParticle::new(o, up(*at), vel(*motion)));
                }
            }
            Spark::Break { at, state } => {
                let Some(o) = crumb(h, state) else { continue };
                for i in 0..64 {
                    let q: V = [i & 3, i >> 2 & 3, i >> 4 & 3].map(|v| (v as f32 + 0.5) / 4.0);
                    out.push(SceneParticle::new(o.clone(), up(std::array::from_fn(|j| at[j] as f32 + q[j])), vel(q.map(|v| v - 0.5))));
                }
            }
            Spark::Gust { at, motion, .. } => {
                if let Some(k) = particle("physblock:air_propeller") {
                    out.push(SceneParticle::new(ParticleOptions::simple(k), up(*at), vel(*motion)));
                }
            }
            Spark::Crumble { lo, hi, state } => {
                let Some(o) = crumb(h, state) else { continue };
                for i in 0..64 {
                    let q: V = [i & 3, i >> 2 & 3, i >> 4 & 3].map(|v| (v as f32 + 0.5) / 4.0);
                    out.push(SceneParticle::new(o.clone(), up(std::array::from_fn(|j| lo[j] + (hi[j] - lo[j]) * q[j])), vel(q.map(|v| v - 0.5))));
                }
            }
            Spark::Rotation { at, direction } => {
                let Some(c) = stage.cells.get(at) else { continue };
                let Some(axis) = adapt::rotation_axis(&c.state) else { continue };
                if c.rpm != 0.0 {
                    orbit::emit(&mut out, [at[0], at[1] + floor, at[2]], axis, c.rpm, *direction, adapt::small_rotation(&c.state));
                }
            }
            Spark::Glue { at, side, full } => {
                let Some(o) = slime() else { continue };
                let axis = side.iter().position(|v| *v != 0).unwrap_or(1);
                let (j, k) = ((axis + 1) % 3, (axis + 2) % 3);
                for _ in 0..if *full { 40 } else { 15 } {
                    let r = if *full { 1.0 } else { 0.25 + 0.25 * (rnd() - 0.5) };
                    let (sin, cos) = (std::f32::consts::TAU * rnd()).sin_cos();
                    let mut off = [0.0f32; 3];
                    off[j] = (cos - sin) * r;
                    off[k] = (sin + cos) * r;
                    let len = (off[j] * off[j] + off[k] * off[k]).sqrt().max(1e-4);
                    let motion = off.map(|v| v / len / 16.0);
                    if *full {
                        off = off.map(|v| v.clamp(-0.5, 0.5));
                    }
                    let p = std::array::from_fn(|i| at[i] as f32 + 0.5 + side[i] as f32 * 0.5 + off[i]);
                    out.push(SceneParticle::new(o.clone(), up(p), vel(motion)));
                }
            }
        }
    }
    // Предел движка на кадр.
    out.truncate(mod_api::SCENE_MAX_PARTICLES);
    out
}
fn crumb(h: &dyn ClientHost, state: &str) -> Option<ParticleOptions> {
    let b = h.block_state_id(state)?;
    let s = h.block_sprites(&[b]).into_iter().next()??;
    // Имя спрайта крошек движок не говорит: берём грань с тем же спрайтом, иначе первую.
    let faces = || s.sides.iter().flatten();
    let sprite = faces().find(|f| Some(f.sprite) == s.particle).or_else(|| faces().next())?.texture.clone();
    Some(ParticleOptions::block(particle("minecraft:block")?, sprite, 0xFF_FFFF))
}

// ───────────────────────── подписи и управление ─────────────────────────

/// Текст реплики с подстановками `%1$s`, `%s`.
fn line(h: &dyn ClientHost, lang: &str, scene: &str, t: &Text) -> String {
    let key = if t.shared { format!("{lang}.ponder.shared.{}", t.key) } else { format!("{lang}.ponder.{scene}.{}", t.key) };
    let mut s = h.translate(&key).unwrap_or(key);
    for (i, a) in t.args.iter().enumerate() {
        let a = match a {
            Value::String(k) => h.translate(k).unwrap_or_else(|| k.clone()),
            v => v.to_string(),
        };
        let numbered = format!("%{}$s", i + 1);
        s = if s.contains(&numbered) { s.replace(&numbered, &a) } else { s.replacen("%s", &a, 1) };
    }
    s
}
#[allow(clippy::too_many_arguments)]
fn text(h: &dyn ClientHost, d: &mut dyn DrawContext, view: SceneView, size: [f32; 2], lang: &str, scene: &str, t: &Text, fade: f32) {
    let s = line(h, lang, scene, t);
    let tint = Some(0xFF00_0000 | t.color);
    match t.at {
        Some(p) => {
            let [x, y, _] = super::projection(view, size, p);
            super::box_text(d, &s, [x, y], size, tint, t.near, t.bare, fade);
        }
        None => super::free_text(d, &s, size, (size[1] - 200.0) / 2.0 + t.y - 8.0, tint, fade),
    }
}

/// Клетка значка `AllIcons` по его имени.
fn icon(name: &str) -> Option<[f32; 2]> {
    let [x, y] = match name {
        "i_add" => [0, 0],
        "i_trash" => [1, 0],
        "i_3x3" => [2, 0],
        "i_target" => [3, 0],
        "i_confirm" => [0, 1],
        "i_none" => [1, 1],
        "i_active" => [4, 1],
        "i_passive" => [5, 1],
        "i_tunnel_split" => [4, 3],
        "i_tunnel_forced_split" => [5, 3],
        "i_tunnel_round_robin" => [6, 3],
        "i_tunnel_forced_round_robin" => [7, 3],
        "i_tunnel_prefer_nearest" => [8, 3],
        "i_tunnel_randomize" => [9, 3],
        "i_tunnel_synchronize" => [10, 3],
        "i_roller_pave" => [9, 4],
        "i_roller_fill" => [10, 4],
        "i_roller_wide_fill" => [11, 4],
        "i_play" => [0, 5],
        "i_pause" => [1, 5],
        "i_stop" => [2, 5],
        "i_mtd_left" => [0, 9],
        "i_mtd_close" => [1, 9],
        "i_mtd_right" => [2, 9],
        _ => return None,
    };
    Some([x as f32 * 16.0, y as f32 * 16.0])
}
/// `InputWindowElement`: куда смотрит указатель (`side`), клавиша, кнопка мыши или значок, предмет.
fn input(h: &dyn ClientHost, d: &mut dyn DrawContext, view: SceneView, size: [f32; 2], i: &Input, fade: f32) {
    if fade < 1.0 / 16.0 {
        return;
    }
    let [x, y, _] = super::projection(view, size, i.at);
    let label = i.hold.as_deref().map(|k| {
        let (key, plain) = if k == "sneak" { ("sneak_and", "Shift +") } else { ("ctrl_and", "Ctrl +") };
        h.translate(&format!("ponder.ponder.shared.{key}")).unwrap_or_else(|| plain.to_owned())
    });
    // A key binding of the player, like the original's `Keybind` text.
    let label = label.or_else(|| i.key.as_deref().map(|k| format!("{} +", h.translate(k).unwrap_or_else(|| k.to_owned()))));
    let sign = i.mouse.as_deref().map(|m| {
        (WIDGETS, match m {
            "left" => [0.0, 64.0],
            "scroll" => [16.0, 64.0],
            _ => [32.0, 64.0],
        })
    });
    let sign = sign.or_else(|| i.icon.as_deref().and_then(icon).map(|c| (crate::valueboard::ICONS, c)));
    let item = i.item.as_ref().and_then(|s| stack(h, s));
    let words = label.as_deref().map_or(0.0, |s| d.text_width(s));
    let w = words + if sign.is_some() { 24.0 } else { 0.0 } + if item.is_some() { 24.0 } else { 0.0 };
    let tall = if sign.is_some() || item.is_some() { 24.0 } else { 0.0 };
    let off = 10.0 * (1.0 - fade);
    // `PonderUI.renderSpeechBox(…, returnWithLocalTransform)`.
    let (rect, tip, turns, tint) = match i.side.as_str() {
        "up" => ([x - w / 2.0, y + off + 10.0, w, tall], [x - 4.0, y + off + 1.0], 2, CHROME.0),
        "left" => ([x + off + 10.0, y - tall / 2.0, w, tall], [x + off + 1.0, y - 4.0], 1, 0x30ff_eedd),
        "right" => ([x - off - 10.0 - w, y - tall / 2.0, w, tall], [x - off - 9.0, y - 4.0], 3, 0x30ff_eedd),
        _ => ([x - w / 2.0, y - off - 10.0 - tall, w, tall], [x - 4.0, y - off - 9.0], 0, CHROME.1),
    };
    super::box_element(d, rect, 0xff00_0000, CHROME);
    for (u, tint) in [(0.0, None), (8.0, Some(tint))] {
        super::turned_tip(d, u, tip, turns, tint);
    }
    let mut at = rect[0];
    if let Some(s) = &label {
        d.text(s, [at + 2.0, rect[1] + ((tall - 9.0) / 2.0 + 2.0).floor()], super::alpha(super::WHITE, fade), false);
        at += words;
    }
    if let Some((sheet, [u, v])) = sign {
        d.sprite(sheet, [u, v, 16.0, 16.0], [at, rect[1], 24.0, 24.0], None);
        at += 24.0;
    }
    if let Some(s) = item {
        d.item_stack(&s, [at, rect[1]], 24.0);
    }
}

pub(super) fn ivec(p: P) -> IVec3 {
    IVec3::from_array(p)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ponder::script::Cells;
    #[test]
    fn two_axis_turns_reach_the_engine_as_the_same_rotation() {
        for turn in [[30.0, 40.0, 0.0], [90.0, 0.0, 45.0], [-20.0, 70.0, 110.0]] {
            let [x, y, z] = engine_angles(turn).map(f32::to_radians);
            for v in [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.3, -0.7, 2.0]] {
                let mut p: V = v;
                p = [p[0], p[1] * x.cos() - p[2] * x.sin(), p[1] * x.sin() + p[2] * x.cos()];
                p = [p[0] * y.cos() + p[2] * y.sin(), p[1], p[2] * y.cos() - p[0] * y.sin()];
                p = [p[0] * z.cos() - p[1] * z.sin(), p[0] * z.sin() + p[1] * z.cos(), p[2]];
                let q = crate::ponder::stage::rotate(v, turn);
                assert!((0..3).all(|i| (p[i] - q[i]).abs() < 1e-3), "{turn:?} {p:?} {q:?}");
            }
        }
    }
    #[test]
    fn cluster_outline_has_no_inner_edges() {
        assert_eq!(cluster_edges(&Cells(vec![([0, 0, 0], [0, 0, 0])])).len(), 12);
        assert_eq!(cluster_edges(&Cells(vec![([0, 0, 0], [3, 1, 2])])).len(), 12, "ровный брус — 12 рёбер");
        assert!(cluster_edges(&Cells(vec![([0, 0, 0], [1, 0, 0]), ([0, 1, 0], [0, 1, 0])])).len() > 12);
    }
}

#[cfg(test)]
mod state_tests {
    use super::super::{adapt, stage::tests as scenes};
    use mod_api::serde_json::{self, Value};
    use std::collections::{BTreeMap, BTreeSet};

    /// Каждое состояние блока Create, которое рисует сцена, есть в наших описаниях блоков.
    #[test]
    fn every_drawn_state_exists() {
        let Some(jar) = scenes::Jar::open() else { return eprintln!("no Create jar, skipped") };
        let mut known: BTreeMap<String, Value> = BTreeMap::new();
        for f in std::fs::read_dir(scenes::root().join("data/create/horizon/block")).unwrap().flatten() {
            let name = f.file_name().into_string().unwrap();
            known.insert(format!("create:{}", name.trim_end_matches(".json")), serde_json::from_slice(&std::fs::read(f.path()).unwrap()).unwrap());
        }
        let mut bad: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for s in scenes::scripts() {
            let mut st = scenes::load(&jar, &s);
            let mut seen = BTreeSet::new();
            let mut n = 0;
            loop {
                if n % 5 == 0 {
                    seen.extend(st.cells.iter().filter(|c| !c.1.air()).map(|(p, c)| adapt::state(&st, *p, c)));
                }
                n += 1;
                if st.done() {
                    break;
                }
                st.tick(&scenes::Plain);
            }
            for state in seen.iter().filter(|s| s.starts_with("create:") && super::fluid_of(s).is_none()) {
                let id = crate::kinetics::block_of(state);
                let mut note = |why: String| {
                    bad.entry(why).or_default().insert(s.id.clone());
                };
                let Some(def) = known.get(id) else {
                    note(format!("no block {id}"));
                    continue;
                };
                let Some((_, list)) = state.trim_end_matches(']').split_once('[') else { continue };
                for kv in list.split(',') {
                    let (k, v) = kv.split_once('=').unwrap();
                    match &def["state_properties"][k] {
                        Value::Null if def["state_properties"].is_null() => {}
                        // Свойства ванильного образца.
                        Value::Null if matches!(k, "waterlogged" | "facing" | "axis" | "shape" | "powered") => {}
                        Value::Null => note(format!("{id}: no property {k}={v}")),
                        p => {
                            let ok = match p["type"].as_str() {
                                Some("int") => v.parse::<i64>().is_ok_and(|v| p["min"].as_i64().is_none_or(|m| v >= m) && p["max"].as_i64().is_none_or(|m| v <= m)),
                                Some("bool") => matches!(v, "true" | "false"),
                                _ => p["values"].as_array().is_none_or(|a| a.iter().any(|x| x.as_str() == Some(v))),
                            };
                            if !ok {
                                note(format!("{id}: {k}={v} is not a value"));
                            }
                        }
                    }
                }
            }
        }
        for (k, v) in &bad {
            println!("{k}  <- {v:?}");
        }
        assert!(bad.is_empty());
    }
}
