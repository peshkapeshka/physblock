//! Проигрыватель сценариев Ponder без отрисовки: мир сцены, секции, сущности, подписи и часы.
//! Порядок и формулы — из Ponder 1.0.82 (`PonderScene`, `TickingInstruction`,
//! `FadeIntoScene/FadeOutOfScene/DisplayWorldSection/AnimateElement/ReplaceBlocks…Instruction`,
//! `WorldSectionElementImpl`, `PonderLevel`, `ParrotElementImpl`, `Outliner`) и Create 6.0.10
//! (`CreateSceneBuilder`, `AnimateBlockEntityInstruction`), MIT.
use super::script::{Air, Anim, Cells, Change, Ease, Input, Link, Op, P, Pose, Script, Spin, Stack, Strand, Text, V, Who};
use crate::beltinv::{self, Item as BeltItem};
use crate::kinetics::{self, block_of, prop};
use mod_api::Compound;
use mod_api::serde_json::{Map, Value};
use rapier3d_f64::glamx::IVec3;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

pub const AIR: &str = "minecraft:air";
/// Затухание обводки (`OutlineEntry.FADE_TICKS`).
const OUTLINE_FADE: i32 = 8;
/// A step that goes on until another one ends it.
const ENDLESS: u32 = u32::MAX;

/// Что проигрывателю нужно знать об игре.
pub trait World {
    /// Коробки столкновений состояния.
    fn boxes(&self, state: &str) -> Vec<[f64; 6]>;
    /// Все значения свойства `key` блока по порядку (для значений, которых нет в файле сцены).
    fn full(&self, state: &str) -> String;
}

/// Значение на прошлом и этом тике.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pair<T>(pub T, pub T);
impl Pair<f32> {
    pub fn at(self, partial: f32) -> f32 {
        self.0 + (self.1 - self.0) * partial
    }
}
impl Pair<V> {
    pub fn at(self, partial: f32) -> V {
        std::array::from_fn(|i| self.0[i] + (self.1[i] - self.0[i]) * partial)
    }
}
impl<T: Copy> Pair<T> {
    pub fn still(v: T) -> Self {
        Self(v, v)
    }
}

/// Блок сцены и его блок-сущность.
#[derive(Clone, Debug, Default)]
pub struct Cell {
    pub state: String,
    /// Данные блок-сущности из схемы (формат Create).
    pub nbt: Arc<Compound>,
    /// Правки данных из сценария.
    pub data: Map<String, Value>,
    pub rpm: f32,
    pub anim: BTreeMap<Anim, Pair<f32>>,
    /// Команды машине и тик, на котором они отданы.
    pub calls: Vec<(u32, Call)>,
    /// Тик, на котором блок появился в этом виде.
    pub since: u32,
    /// Тик, на котором сменилось состояние, и тик, на котором сменилась скорость.
    pub changed: u32,
    pub spun: u32,
    /// Where a gyroscopic bearing leans to; without a tilt it stands on its base.
    pub lean: Option<Pair<V>>,
    pub looks: super::looks::Looks,
}
#[derive(Clone, Debug)]
pub enum Call {
    /// Правка данных блок-сущности.
    Data(Map<String, Value>),
    Flap { out: bool },
    Arm { phase: String, item: Stack, target: i32 },
    Put { side: P, item: Stack },
    Take,
    Flow,
    Connect(P),
    Board { line: usize, text: Option<Value>, dye: Option<String> },
    Machine { call: String, args: Map<String, Value> },
}
impl Cell {
    pub fn block(&self) -> &str {
        block_of(&self.state)
    }
    pub fn air(&self) -> bool {
        self.state.is_empty() || matches!(self.block(), "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air" | "minecraft:structure_void")
    }
    /// Последняя команда машине `call` и её тик.
    pub fn machine(&self, call: &str) -> Option<(u32, &Map<String, Value>)> {
        self.calls.iter().rev().find_map(|(t, c)| match c {
            Call::Machine { call: c, args } if c == call => Some((*t, args)),
            _ => None,
        })
    }
}

#[derive(Clone, Debug, Default)]
pub struct Section {
    pub cells: BTreeSet<P>,
    pub visible: bool,
    pub fade: Pair<f32>,
    pub fade_dir: V,
    pub offset: Pair<V>,
    pub turn: Pair<V>,
    pub pivot: V,
    pub steady: Option<V>,
}
impl Section {
    fn new(cells: &Cells, dir: V) -> Self {
        Self { cells: cells.each().collect(), fade_dir: dir.map(|v| v * 0.5), pivot: cells.center(), ..Self::default() }
    }
    /// Сдвиг, поворот и центр поворота в кадре.
    pub fn pose(&self, partial: f32) -> (V, V, V) {
        let f = self.fade.at(partial) - 1.0;
        let o = self.offset.at(partial);
        let mut shift: V = std::array::from_fn(|i| o[i] + self.fade_dir[i] * f);
        let turn = self.turn.at(partial);
        if let Some(a) = self.steady {
            // Устойчивая секция не поворачивается, а только едет по кругу.
            let d = rotate(std::array::from_fn(|i| a[i] - self.pivot[i]), turn);
            for i in 0..3 {
                shift[i] += self.pivot[i] + d[i] - a[i];
            }
            return (shift, [0.0; 3], self.pivot);
        }
        (shift, turn, self.pivot)
    }
}

/// Поворот вектора: сначала Z, потом Y, потом X (матрица X·Y·Z, как у `rotateX/Y/Z` подряд).
pub fn rotate(v: V, deg: V) -> V {
    let [mut x, mut y, mut z] = v;
    let (s, c) = deg[2].to_radians().sin_cos();
    (x, y) = (x * c - y * s, x * s + y * c);
    let (s, c) = deg[1].to_radians().sin_cos();
    (x, z) = (x * c + z * s, z * c - x * s);
    let (s, c) = deg[0].to_radians().sin_cos();
    (y, z) = (y * c - z * s, y * s + z * c);
    [x, y, z]
}

/// Сущность мира сцены: предмет или моб.
#[derive(Clone, Debug)]
pub struct Entity {
    pub kind: String,
    pub pos: Pair<V>,
    pub motion: V,
    pub yaw: f32,
    pub color: Option<String>,
    pub item: Option<Stack>,
    pub sheared: bool,
    pub ground: bool,
    pub age: u32,
}

/// Попугай или вагонетка: появляются и движутся сами по себе.
#[derive(Clone, Debug)]
pub struct Actor {
    pub cart: Option<String>,
    pub at: V,
    pub visible: bool,
    pub fade: Pair<f32>,
    pub fade_dir: V,
    pub offset: Pair<V>,
    pub turn: Pair<V>,
    pub yaw: Pair<f32>,
    pub pitch: Pair<f32>,
    pub pose: Pose,
    pub flap: Pair<f32>,
    pub wrench: bool,
    pub conductor: bool,
    /// Номер окраски попугая.
    pub skin: usize,
    pub age: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Obj {
    Section(usize),
    Entity(usize),
    Actor(usize),
    /// Предмет на ремне (`uid`).
    Belt(u32),
}

#[derive(Clone, Debug)]
pub struct Shown<T> {
    pub what: T,
    pub fade: Pair<f32>,
}

/// Обводка в `Outliner`.
#[derive(Clone, Debug)]
pub struct Outline {
    pub shape: Shape,
    pub color: u32,
    pub width: f32,
    /// Коробка догоняет цель, поэтому хранит прошлое положение.
    lo: Pair<V>,
    hi: Pair<V>,
    keep: i32,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    Box(V, V),
    Line(V, V),
    /// A line whose ends run from the first point to the second in this tick.
    Stretch([V; 2], [V; 2]),
    Cells(Cells),
}
impl Outline {
    pub fn bounds(&self, partial: f32) -> (V, V) {
        (self.lo.at(partial), self.hi.at(partial))
    }
    pub fn alpha(&self, partial: f32) -> f32 {
        if self.keep >= 0 {
            return 1.0;
        }
        let f = |t: i32| if t >= 0 { 1.0 } else { 1.0 + t as f32 / OUTLINE_FADE as f32 };
        let a = f(self.keep + 1) + (f(self.keep) - f(self.keep + 1)) * partial;
        a * a * a
    }
}

/// Частицы, которые надо добавить в кадр.
#[derive(Clone, Debug, PartialEq)]
pub enum Spark {
    Dust { at: V, color: u32 },
    Kind { at: V, motion: V, kind: Map<String, Value> },
    /// Осколки блока.
    Break { at: P, state: String },
    Crumble { lo: V, hi: V, state: String },
    /// Air from a propeller.
    Gust { at: V, motion: V, solid: bool },
    Rotation { at: P, direction: bool },
    Glue { at: P, side: P, full: bool },
}

/// Команда, которая длится несколько тиков (`TickingInstruction`).
#[derive(Clone, Debug)]
struct Run {
    left: u32,
    total: u32,
    /// Its number, for the steps that change or end it.
    id: Option<Link>,
    what: Act,
}
#[derive(Clone, Debug)]
enum Act {
    FadeIn { obj: Obj, into: Option<Target> },
    FadeOut { obj: Obj },
    Move { obj: Obj, by: V, goal: V, ease: Ease },
    Turn { obj: Obj, by: V, goal: V, ease: Ease },
    Animate { what: Anim, at: P, by: f32, goal: f32 },
    Text(usize),
    Input(usize),
    Outline { slot: String, color: u32, width: f32, shape: Shape, point: Option<V> },
    Particles { at: V, kind: Map<String, Value>, motion: V, jitter: f32, spread: f32, n: f32, polish: bool },
    Dust { at: P, color: u32, n: f32 },
    Follow { slot: String, color: u32, lo: V, hi: V, link: Link, lag: f32, was: V },
    Stretch { slot: String, color: u32, width: f32, a: [V; 2], b: [V; 2], grow: u32, ease: Ease, was: [V; 2] },
    Wind { slot: String, color: u32, width: f32, lo: V, hi: V, dir: V, grow: u32, line: [V; 2], was: [V; 2] },
    Airflow { slot: String, color: u32, lo: V, hi: V, side: P, speed: f32, spacing: f32, start: bool, stop: bool },
    Zoom { from: f32, to: f32 },
    Lift { from: f32, to: f32, ease: Ease },
    Shadow { by: V, ease: Ease },
    Height { at: P, a: f32, b: f32, ease: Ease, radial: bool },
    Tilt { link: Link, at: P, direct: bool, back: bool },
    Rotor(Box<Rotor>),
    Air { side: P, air: Air },
    Borehead { at: P, link: Link, axis: usize, slowing: bool },
    Rope { link: Link, from: Strands, to: Strands, ease: Ease },
    Flutter { link: Link, speed: Option<f32> },
    Perch { link: Link, on: Link, at: V },
}

/// `PropellerRotateInstruction`: a propeller that speeds up slowly and glides out.
#[derive(Clone, Debug)]
struct Rotor {
    at: P,
    side: P,
    links: Vec<Link>,
    rpm: f32,
    speed: f32,
    sails: f32,
    air: Option<Air>,
    slow: Option<crate::bigprops::Slowdown>,
}
/// `PonderRopePose`
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Strands {
    pub a: V,
    pub b: V,
    pub length: f32,
    pub sag: f32,
    pub floor: f32,
}
impl Strands {
    fn to(self, o: Self, t: f32) -> Self {
        let l = |a: f32, b: f32| a + (b - a) * t;
        Self { a: std::array::from_fn(|i| l(self.a[i], o.a[i])), b: std::array::from_fn(|i| l(self.b[i], o.b[i])), length: l(self.length, o.length), sag: l(self.sag, o.sag), floor: self.floor }
    }
    /// `RopeStrandElement.renderLast`: the points the rope is drawn through, from its end to its start.
    fn points(self) -> Vec<V> {
        let knots = self.length.ceil() as i32 + 1;
        let extra = self.length - knots as f32;
        (0..knots)
            .map(|i| {
                let t = 1.0 - i as f32 / (knots as f32 + extra);
                let y = (t - 0.5) * (t - 0.5) * 4.0;
                let mut p: V = std::array::from_fn(|k| self.a[k] + (self.b[k] - self.a[k]) * t.max(0.0));
                p[1] = (p[1] - (1.0 - y).clamp(0.0, 1.0) * self.sag).max(self.floor);
                p
            })
            .collect()
    }
}
#[derive(Clone, Debug)]
pub struct Rope {
    pub pose: Pair<Strands>,
    goal: Strands,
}
impl Rope {
    pub fn points(&self, partial: f32) -> Vec<V> {
        self.pose.0.to(self.pose.1, partial).points()
    }
}
#[derive(Clone, Copy, Debug)]
enum Target {
    Base,
    Link(Link),
}

pub type Belts = BTreeMap<P, Vec<BeltItem<Stack>>>;

#[derive(Clone)]
pub struct Stage {
    pub script: Arc<Script>,
    pub size: P,
    original: Arc<BTreeMap<P, Cell>>,
    pub cells: BTreeMap<P, Cell>,
    /// Первая секция — основная.
    pub sections: Vec<Section>,
    pub entities: Vec<Option<Entity>>,
    pub actors: Vec<Actor>,
    pub texts: Vec<Option<Shown<Text>>>,
    pub inputs: Vec<Option<Shown<Input>>>,
    pub outlines: BTreeMap<String, Outline>,
    /// Предметы на ремнях по первой клетке ремня.
    pub belts: Belts,
    pub cracks: BTreeMap<P, i32>,
    pub ropes: BTreeMap<Link, Rope>,
    /// Scale and height of the view, and the shadow of the base plate.
    pub zoom: Pair<f32>,
    pub lift: Pair<f32>,
    pub shadow: bool,
    pub shade: Pair<V>,
    pub tilt: f32,
    /// Частицы этого тика.
    pub sparks: Vec<Spark>,
    links: HashMap<Link, Obj>,
    runs: Vec<Run>,
    next: usize,
    /// Тики со старта сценария; команды и часы шкалы.
    pub time: u32,
    pub finished: bool,
    pub next_up: bool,
    /// Поворот камеры, который ещё предстоит догнать.
    pub turn: f32,
    pub poi: Pair<V>,
    poi_goal: V,
    pub cursor: V,
    rng: u32,
}

/// Осталась ли у клетки прежняя блок-сущность (`BlockEntityType.isValid`).
fn same_entity(a: &str, b: &str) -> bool {
    let group = |s: &str| -> String {
        let id = block_of(s);
        let id = id.strip_prefix("create:").unwrap_or(id);
        match id {
            "shaft" | "cogwheel" | "large_cogwheel" => "bracketed_kinetic".into(),
            _ if id.ends_with("_encased_shaft") && !id.contains("girder") => "encased_shaft".into(),
            _ if id.ends_with("_encased_cogwheel") => "encased_cogwheel".into(),
            _ if id.ends_with("_belt_funnel") || id.ends_with("_funnel") => "funnel".into(),
            _ if id.ends_with("_valve_handle") => "valve_handle".into(),
            _ if id.ends_with("nixie_tube") => "nixie".into(),
            "blaze_burner" | "lit_blaze_burner" => "burner".into(),
            "smart_chute" => "smart_chute".into(),
            _ => id.to_owned(),
        }
    };
    group(a) == group(b)
}

/// Состояние `state` с другим значением свойства; без такого свойства — как было.
pub fn with(state: &str, key: &str, value: &str) -> String {
    if prop(state, key).is_none() {
        return state.to_owned();
    }
    let (id, rest) = state.split_once('[').unwrap_or((state, "]"));
    let props: Vec<String> = rest
        .trim_end_matches(']')
        .split(',')
        .map(|kv| match kv.split_once('=') {
            Some((k, _)) if k == key => format!("{k}={value}"),
            _ => kv.to_owned(),
        })
        .collect();
    format!("{id}[{}]", props.join(","))
}
fn opposite(d: &str) -> &str {
    match d {
        "north" => "south",
        "south" => "north",
        "east" => "west",
        "west" => "east",
        "up" => "down",
        "down" => "up",
        d => d,
    }
}
fn toggled(state: &str) -> String {
    let mut s = state.to_owned();
    if let Some(p) = prop(&s, "power").map(str::to_owned) {
        s = with(&s, "power", if p == "0" { "15" } else { "0" });
    }
    for key in ["powered", "lit"] {
        // `lit` — только у факела (`RedstoneTorchBlock.LIT` — общее свойство ламп и факелов).
        if let Some(p) = prop(&s, key).map(str::to_owned) {
            s = with(&s, key, if p == "true" { "false" } else { "true" });
        }
    }
    s
}
fn changed(old: &str, c: &Change, w: &dyn World) -> String {
    let mut s = match &c.state {
        Some(s) => w.full(s),
        None => old.to_owned(),
    };
    for k in &c.keep {
        if let Some(v) = prop(old, k) {
            s = with(&s, k, v);
        }
    }
    for (k, v) in &c.set {
        s = with(&s, k, v);
    }
    for (k, all) in &c.cycle {
        if let Some(i) = prop(&s, k).and_then(|v| all.iter().position(|a| a == v)) {
            s = with(&s, k, &all[(i + 1) % all.len()]);
        }
    }
    for (k, n) in &c.add {
        if let Some(v) = prop(&s, k).and_then(|v| v.parse::<i32>().ok()) {
            s = with(&s, k, &(v + n).to_string());
        }
    }
    for k in &c.flip {
        if let Some(v) = prop(&s, k).map(str::to_owned) {
            s = with(&s, k, opposite(&v));
        }
    }
    s
}

pub fn ivec(p: P) -> IVec3 {
    IVec3::from_array(p)
}
fn center(p: P) -> V {
    p.map(|v| v as f32 + 0.5)
}
fn add(a: V, b: V) -> V {
    std::array::from_fn(|i| a[i] + b[i])
}

impl Stage {
    pub fn new(script: Arc<Script>, size: P, cells: BTreeMap<P, Cell>) -> Self {
        let mut s = Self {
            script,
            size,
            original: Arc::new(cells),
            cells: BTreeMap::new(),
            sections: vec![],
            entities: vec![],
            actors: vec![],
            texts: vec![],
            inputs: vec![],
            outlines: BTreeMap::new(),
            belts: BTreeMap::new(),
            cracks: BTreeMap::new(),
            ropes: BTreeMap::new(),
            zoom: Pair::default(),
            lift: Pair::default(),
            shadow: true,
            shade: Pair::default(),
            tilt: 0.0,
            sparks: vec![],
            links: HashMap::new(),
            runs: vec![],
            next: 0,
            time: 0,
            finished: false,
            next_up: true,
            turn: 0.0,
            poi: Pair::default(),
            poi_goal: [0.0; 3],
            cursor: [0.0; 3],
            rng: 0x9e37_79b9,
        };
        s.begin();
        s
    }

    /// `PonderScene.begin`: всё в исходное положение.
    pub fn begin(&mut self) {
        self.cells = (*self.original).clone();
        self.sections = vec![Section { visible: true, fade: Pair::still(1.0), ..Section::default() }];
        self.entities.clear();
        self.actors.clear();
        self.texts.clear();
        self.inputs.clear();
        self.outlines.clear();
        self.belts.clear();
        self.cracks.clear();
        self.ropes.clear();
        self.zoom = Pair::still(self.script.scale);
        self.lift = Pair::still(self.script.y);
        self.shadow = self.script.shadow;
        self.shade = Pair::default();
        self.tilt = 0.0;
        self.sparks.clear();
        self.links.clear();
        self.runs.clear();
        self.next = 0;
        self.time = 0;
        self.finished = false;
        self.next_up = true;
        self.turn = 0.0;
        self.poi = Pair::still([0.0, 4.0, 0.0]);
        self.poi_goal = [0.0, 4.0, 0.0];
        self.rng = 0x9e37_79b9;
    }

    /// Перейти к тику `time` шкалы (`seekToTime`): назад — только с начала.
    pub fn seek(&mut self, time: u32, w: &dyn World) {
        if time < self.time {
            self.begin();
        }
        while self.time < time && !self.done() {
            self.tick(w);
        }
        // Частицы и выбросы перемотки не показываются.
        self.sparks.clear();
    }

    /// Все команды выполнены.
    pub fn done(&self) -> bool {
        self.next >= self.script.steps.len() && self.runs.is_empty()
    }

    fn random(&mut self) -> f32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        (self.rng >> 8) as f32 / 16_777_216.0
    }

    pub fn tick(&mut self, w: &dyn World) {
        self.sparks.clear();
        self.poi.0 = self.poi.1;
        self.poi.1 = std::array::from_fn(|i| self.poi.1[i] + (self.poi_goal[i] - self.poi.1[i]) * 0.25);
        self.tick_outlines();
        self.tick_entities(w);
        self.tick_belts(w);
        for c in self.cells.values_mut() {
            for p in c.anim.values_mut() {
                p.0 = p.1;
            }
            if let Some(p) = &mut c.lean {
                p.0 = p.1;
            }
        }
        for s in &mut self.sections {
            s.fade.0 = s.fade.1;
            s.offset.0 = s.offset.1;
            s.turn.0 = s.turn.1;
        }
        self.zoom.0 = self.zoom.1;
        self.lift.0 = self.lift.1;
        self.shade.0 = self.shade.1;
        for r in self.ropes.values_mut() {
            r.pose.0 = r.pose.1;
        }
        super::looks::tick(self);
        self.tick_actors();
        for t in self.texts.iter_mut().flatten() {
            t.fade.0 = t.fade.1;
        }
        for t in self.inputs.iter_mut().flatten() {
            t.fade.0 = t.fade.1;
        }
        // Длящиеся команды идут раньше новых, как в списке `activeSchedule`.
        let mut runs = std::mem::take(&mut self.runs);
        runs.retain_mut(|r| self.run(r));
        self.runs = runs;
        let script = self.script.clone();
        while let Some((at, op)) = script.steps.get(self.next) {
            if *at > self.time {
                break;
            }
            self.next += 1;
            self.start(op, w);
        }
        self.time += 1;
    }

    fn push_run(&mut self, total: u32, what: Act) {
        self.push_named(total, None, what);
    }
    fn push_named(&mut self, total: u32, id: Option<Link>, what: Act) {
        let mut r = Run { left: total, total, id, what };
        if self.run(&mut r) {
            self.runs.push(r);
        }
    }

    /// Один тик команды; false — закончилась.
    fn run(&mut self, r: &mut Run) -> bool {
        let first = r.left == r.total;
        r.left = r.left.saturating_sub(1);
        let (left, total) = (r.left, r.total);
        match &mut r.what {
            Act::FadeIn { obj, into } => {
                if first {
                    let base = into.and_then(|t| self.target(t)).map(|i| self.sections[i].offset);
                    if let (Obj::Section(i), Some(o)) = (*obj, base) {
                        self.sections[i].offset = Pair::still(o.1);
                    }
                    self.set_visible(*obj, true);
                    self.set_fade(*obj, 0.0, true);
                }
                let f = if total == 0 { 0.0 } else { left as f32 / total as f32 };
                self.set_fade(*obj, 1.0 - f * f, total == 0);
                if left == 0
                    && let (Obj::Section(i), Some(j)) = (*obj, into.and_then(|t| self.target(t)))
                    && i != j
                {
                    let add = std::mem::take(&mut self.sections[i].cells);
                    self.sections[i].visible = false;
                    self.sections[j].cells.extend(add);
                }
            }
            Act::FadeOut { obj } => {
                if first {
                    self.set_visible(*obj, true);
                }
                let f = 1.0 - left as f32 / total as f32;
                self.set_fade(*obj, 1.0 - f * f, false);
                if left == 0 {
                    self.set_visible(*obj, false);
                }
            }
            Act::Move { obj, by, ease, .. } | Act::Turn { obj, by, ease, .. } => {
                let (obj, by) = (*obj, *by);
                let ease = ease.clone();
                let turn = matches!(r.what, Act::Turn { .. });
                let Some(mut p) = self.pose(obj, turn) else { return false };
                let goal = match &mut r.what {
                    Act::Move { goal, .. } | Act::Turn { goal, .. } => goal,
                    _ => unreachable!(),
                };
                if first {
                    *goal = add(p.1, by);
                }
                if ease != Ease::Linear && total > 0 {
                    // `CustomAnimateElementInstruction`: only the step of the curve is added.
                    let t = |left: u32| ease.at((total - left) as f32 / total as f32);
                    let step = t(left) - t(left + 1);
                    p.1 = std::array::from_fn(|i| p.1[i] + by[i] * step);
                } else {
                    p.1 = if left == 0 { *goal } else { std::array::from_fn(|i| p.1[i] + by[i] / total as f32) };
                }
                if total == 0 {
                    p.0 = p.1;
                }
                self.set_pose(obj, turn, p);
            }
            Act::Animate { what, at, by, goal } => {
                let Some(c) = self.cells.get_mut(at) else { return false };
                let p = c.anim.entry(*what).or_default();
                if first {
                    *goal = p.1 + *by;
                }
                p.1 = if left == 0 { *goal } else { p.1 + *by / total as f32 };
                if total == 0 {
                    p.0 = p.1;
                }
            }
            Act::Text(i) => {
                let f = window_fade(left, total);
                if let Some(t) = &mut self.texts[*i] {
                    t.fade.1 = f;
                }
                let outline = self.texts[*i].as_ref().and_then(|t| t.what.outline.clone().map(|o| (o, t.what.color)));
                if left == 0 {
                    self.texts[*i] = None;
                } else if let Some((cells, color)) = outline {
                    self.outline(format!("text {i}"), Shape::Cells(cells), color, 1.0 / 16.0);
                }
            }
            Act::Input(i) => {
                let f = window_fade(left, total);
                if let Some(t) = &mut self.inputs[*i] {
                    t.fade.1 = f;
                }
                if left == 0 {
                    self.inputs[*i] = None;
                }
            }
            Act::Outline { slot, color, width, shape, point } => {
                let shape = match *point {
                    Some(p) if left + 1 >= total => Shape::Box(p, p),
                    _ => shape.clone(),
                };
                let (slot, color, width) = (slot.clone(), *color, *width);
                self.outline(slot, shape, color, width);
            }
            Act::Dust { at, color, n } => {
                let (at, color, n) = (*at, *color, *n);
                for _ in 0..self.count(n) {
                    let p = std::array::from_fn(|i| at[i] as f32 + self.random());
                    self.sparks.push(Spark::Dust { at: p, color });
                }
            }
            Act::Particles { at, kind, motion, jitter, spread, n, polish } => {
                let (at, kind, motion, jitter, spread, n, polish) = (*at, kind.clone(), *motion, *jitter, *spread, *n, *polish);
                for _ in 0..self.count(n) {
                    let mut p = at;
                    let mut v = motion;
                    if spread > 0.0 {
                        p = std::array::from_fn(|i| at[i].floor() + 0.5 + (self.random() - 0.5) * spread);
                    }
                    if jitter > 0.0 {
                        v = std::array::from_fn(|i| motion[i] + (self.random() * 2.0 - 1.0) * jitter);
                    }
                    if polish {
                        // `SandPaperItem.spawnParticles` / активатор: крошка во все стороны.
                        v = std::array::from_fn(|_| (self.random() * 2.0 - 1.0) * 0.125);
                    }
                    self.sparks.push(Spark::Kind { at: p, motion: v, kind: kind.clone() });
                }
            }
            what => {
                if self.run_special(what, first, left, total) {
                    r.left = 0;
                }
            }
        }
        r.left > 0
    }

    /// Steps of the flying mods; true — it ended by itself.
    fn run_special(&mut self, what: &mut Act, first: bool, left: u32, total: u32) -> bool {
        let done = if total == 0 { 1.0 } else { 1.0 - left as f32 / total as f32 };
        let grown = |ticks: u32| if ticks == 0 { 1.0 } else { ((total - left) as f32 / ticks as f32).clamp(0.0, 1.0) };
        let mix = |a: V, b: V, t: f32| -> V { std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t) };
        match what {
            Act::Follow { slot, color, lo, hi, link, lag, was } => {
                let Some(o) = self.section(*link).map(|s| s.offset.1) else { return true };
                if first {
                    *was = o;
                }
                let by = mix(*was, o, *lag);
                *was = o;
                self.outline(slot.clone(), Shape::Box(add(*lo, by), add(*hi, by)), *color, 1.0 / 16.0);
            }
            Act::Stretch { slot, color, width, a, b, grow, ease, was } => {
                if first {
                    *was = [a[0], b[0]];
                }
                let t = ease.at(grown(*grow));
                let now = [mix(a[0], a[1], t), mix(b[0], b[1], t)];
                self.outline(slot.clone(), Shape::Stretch([was[0], now[0]], [was[1], now[1]]), *color, *width);
                *was = now;
            }
            Act::Wind { slot, color, width, lo, hi, dir, grow, line, was } => {
                if first {
                    let from: V = std::array::from_fn(|i| lo[i] + (hi[i] - lo[i]) * self.random());
                    *line = [from, add(from, *dir)];
                    *was = [from, from];
                }
                let (come, go) = (grown(*grow), if *grow == 0 { 1.0 } else { (left.saturating_sub(1) as f32 / *grow as f32).clamp(0.0, 1.0) });
                let t = come.min(go);
                let now = [mix(line[1], line[0], t), mix(line[0], line[1], t)];
                let shape = if go < come { Shape::Stretch([line[1], line[1]], [was[0], now[0]]) } else { Shape::Stretch([was[1], now[1]], [line[0], line[0]]) };
                self.outline(slot.clone(), shape, *color, *width);
                *was = now;
            }
            Act::Airflow { slot, color, lo, hi, side, speed, spacing, start, stop } => {
                let axis = side.iter().position(|v| *v != 0).unwrap_or(1);
                let length = hi[axis] - lo[axis];
                let (offset, whole) = (*speed / 20.0 * (total - left) as f32, *speed / 20.0 * total as f32);
                let from = if *start { (offset - length).max(0.0) } else { offset - length };
                let to = if *stop { offset.min(whole - length) } else { offset };
                let (mut a, mut b) = (*lo, *hi);
                if side[axis] > 0 { b[axis] = a[axis] } else { a[axis] = b[axis] }
                for i in (from / *spacing).ceil() as i32..=(to / *spacing).floor() as i32 {
                    let by = (offset - i as f32 * *spacing) * side[axis] as f32;
                    let (mut p, mut q) = (a, b);
                    p[axis] += by;
                    q[axis] += by;
                    self.outline(format!("{slot} {i}"), Shape::Box(p, q), *color, 1.0 / 32.0);
                }
            }
            Act::Zoom { from, to } => {
                if first {
                    *from = self.zoom.1;
                }
                self.zoom.1 = *from + (*to - *from) * Ease::Smooth.at(done);
            }
            Act::Lift { from, to, ease } => {
                if first {
                    *from = self.lift.1;
                }
                // One tick longer than its movement.
                self.lift.1 = *from + (*to - *from) * ease.at(grown(total.saturating_sub(1)));
            }
            Act::Shadow { by, ease } => {
                if total <= 1 {
                    self.shade = Pair::still(by.map(|v| v * ease.at(1.0)));
                } else {
                    let step = ease.at(done) - ease.at(1.0 - (left + 1) as f32 / total as f32);
                    self.shade.1 = std::array::from_fn(|i| self.shade.1[i] + by[i] * step);
                }
            }
            Act::Height { at, a, b, ease, radial } => {
                let v = if total == 0 { *b } else { *a + (*b - *a) * ease.at(done) };
                let Some(c) = self.cells.get_mut(at) else { return true };
                c.data.insert("Radial".into(), Value::Bool(*radial));
                let p = c.anim.entry(Anim::Height).or_insert(Pair::still(v));
                p.1 = v;
                if first {
                    p.0 = v;
                }
            }
            Act::Tilt { link, at, direct, back } => {
                let turn = self.section(*link).map_or([0.0; 3], |s| s.turn.1);
                // `rotateX(-x).rotateZ(-z).rotateY(-y)` of the upward vector.
                let mut v = rotate([0.0, 1.0, 0.0], [-turn[0], 0.0, 0.0]);
                v = rotate(v, [0.0, 0.0, -turn[2]]);
                v = rotate(v, [0.0, -turn[1], 0.0]);
                let mut t = if *direct { 1.0 } else { done };
                if *back {
                    t = 1.0 - t;
                }
                let v = mix([0.0, 1.0, 0.0], v, t);
                if let Some(c) = self.cells.get_mut(at) {
                    c.lean.get_or_insert(Pair::still([0.0, 1.0, 0.0])).1 = v;
                }
            }
            Act::Rotor(r) => return self.run_rotor(r),
            Act::Air { side, air } => self.gust(*side, &air.clone(), air.speed / 20.0, air.amount),
            Act::Borehead { at, link, axis, slowing } => {
                let speed = super::looks::borehead(self, *at);
                let Some(s) = self.section_mut(*link) else { return false };
                s.turn.1[*axis] += speed;
                return *slowing && s.turn.1.iter().map(|v| v * v).sum::<f32>().sqrt() < 0.1;
            }
            Act::Rope { link, from, to, ease } => {
                let Some(r) = self.ropes.get_mut(link) else { return true };
                if first {
                    *from = r.pose.1;
                }
                r.pose.1 = from.to(*to, ease.at(done));
            }
            Act::Flutter { link, speed } => {
                let time = self.time;
                if let Some(Obj::Actor(i)) = self.links.get(link) {
                    self.actors[*i].flap.1 = speed.map_or(0.0, |s| ((time % 100) as f32 * s).sin() + 1.0);
                }
            }
            Act::Perch { link, on, at } => {
                let Some(s) = self.section(*on) else { return true };
                let (o, turn, pivot) = (s.offset.1, s.turn.1, s.pivot);
                let d = rotate(std::array::from_fn(|i| at[i] - pivot[i]), turn);
                let to: V = std::array::from_fn(|i| d[i] + pivot[i] + o[i] - at[i]);
                if let Some(Obj::Actor(i)) = self.links.get(link) {
                    let a = &mut self.actors[*i].offset;
                    a.1 = to;
                    if left + 2 >= total {
                        a.0 = to;
                    }
                }
            }
            _ => {}
        }
        false
    }

    /// Whether a borehead turns now.
    pub fn drilling(&self) -> bool {
        self.runs.iter().any(|r| matches!(r.what, Act::Borehead { slowing: false, .. }))
    }
    fn section(&self, l: Link) -> Option<&Section> {
        self.target(Target::Link(l)).map(|i| &self.sections[i])
    }
    fn section_mut(&mut self, l: Link) -> Option<&mut Section> {
        self.target(Target::Link(l)).map(|i| &mut self.sections[i])
    }

    /// `PropellerRotateInstruction.tick`
    fn run_rotor(&mut self, r: &mut Rotor) -> bool {
        let Some(angle) = self.cells.get(&r.at).map(|c| c.anim.get(&Anim::Bearing).map_or(0.0, |p| p.1)) else { return true };
        let (mut angle, mut stopped) = (angle, false);
        if let Some(s) = &mut r.slow {
            stopped = s.step();
            r.speed = s.speed() as f32;
            angle = s.angle() as f32;
        } else {
            r.speed += (r.rpm * 0.3 - r.speed) * 0.4 / r.sails.sqrt();
            angle += r.speed;
        }
        if let Some(a) = r.air.clone() {
            self.gust(r.side, &a, r.speed * a.speed / 200.0, r.speed.abs() * a.amount / 10.0);
        }
        for l in r.links.clone() {
            self.face(l, r.side, angle, false);
        }
        if let Some(c) = self.cells.get_mut(&r.at) {
            c.anim.entry(Anim::Bearing).or_default().1 = angle;
        }
        stopped
    }
    /// Turn a section to `angle` around the axis of `side`.
    fn face(&mut self, l: Link, side: P, angle: f32, jump: bool) {
        let Some(s) = self.section_mut(l) else { return };
        for i in (0..3).filter(|&i| side[i] != 0) {
            s.turn.1[i] = angle;
        }
        if jump {
            s.turn.0 = s.turn.1;
        }
    }
    /// `ParticleSpawner.tick`
    fn gust(&mut self, side: P, a: &Air, speed: f32, amount: f32) {
        let (offset, turn, pivot) = a.link.and_then(|l| self.section(l)).map_or(([0.0; 3], [0.0; 3], [0.0; 3]), |s| (s.offset.1, s.turn.1, s.pivot));
        let axis = side.iter().position(|v| *v != 0).unwrap_or(1);
        let n = amount + self.random() - 1.0;
        for _ in 0..n.ceil().max(0.0) as u32 {
            let r = a.radius * self.random().sqrt();
            let (sin, cos) = (std::f32::consts::TAU * self.random()).sin_cos();
            let mut p = center(a.at);
            p[(axis + 1) % 3] += cos * r + self.random() - 0.5;
            p[(axis + 2) % 3] += sin * r + self.random() - 0.5;
            let p = rotate(std::array::from_fn(|i| p[i] - pivot[i]), turn);
            let at = std::array::from_fn(|i| p[i] + pivot[i] + offset[i]);
            self.sparks.push(Spark::Gust { at, motion: rotate(side.map(|v| v as f32 * speed), turn), solid: a.solid });
        }
    }

    fn count(&mut self, n: f32) -> u32 {
        let whole = n as u32;
        whole + u32::from(self.random() < n - whole as f32)
    }

    fn target(&self, t: Target) -> Option<usize> {
        match t {
            Target::Base => Some(0),
            Target::Link(l) => match self.links.get(&l) {
                Some(Obj::Section(i)) => Some(*i),
                _ => None,
            },
        }
    }
    fn set_visible(&mut self, o: Obj, on: bool) {
        match o {
            Obj::Section(i) => self.sections[i].visible = on,
            Obj::Actor(i) => self.actors[i].visible = on,
            _ => {}
        }
    }
    fn set_fade(&mut self, o: Obj, f: f32, jump: bool) {
        let p = match o {
            Obj::Section(i) => &mut self.sections[i].fade,
            Obj::Actor(i) => &mut self.actors[i].fade,
            _ => return,
        };
        p.1 = f;
        if jump {
            p.0 = f;
        }
    }
    fn pose(&self, o: Obj, turn: bool) -> Option<Pair<V>> {
        Some(match (o, turn) {
            (Obj::Section(i), false) => self.sections[i].offset,
            (Obj::Section(i), true) => self.sections[i].turn,
            (Obj::Actor(i), false) => self.actors[i].offset,
            (Obj::Actor(i), true) => self.actors[i].turn,
            _ => return None,
        })
    }
    fn set_pose(&mut self, o: Obj, turn: bool, v: Pair<V>) {
        match (o, turn) {
            (Obj::Section(i), false) => self.sections[i].offset = v,
            (Obj::Section(i), true) => self.sections[i].turn = v,
            (Obj::Actor(i), false) => self.actors[i].offset = v,
            (Obj::Actor(i), true) => self.actors[i].turn = v,
            _ => {}
        }
    }

    /// Обновить обводку `slot` на этот тик (`Outliner`).
    fn outline(&mut self, slot: String, shape: Shape, color: u32, width: f32) {
        let (lo, hi) = match shape {
            Shape::Box(a, b) => (a, b),
            Shape::Stretch(a, b) => (a[0], b[0]),
            _ => ([0.0; 3], [0.0; 3]),
        };
        let ends = if let Shape::Stretch(a, b) = &shape { Some((*a, *b)) } else { None };
        let o = self.outlines.entry(slot).or_insert_with(|| Outline { shape: shape.clone(), color, width, lo: Pair::still(lo), hi: Pair::still(hi), keep: 1 });
        (o.shape, o.color, o.width, o.keep) = (shape, color, width, 1);
        if let Some((a, b)) = ends {
            (o.lo, o.hi) = (Pair(a[0], a[1]), Pair(b[0], b[1]));
        }
    }
    fn tick_outlines(&mut self) {
        self.outlines.retain(|_, o| {
            o.keep -= 1;
            (o.lo.0, o.hi.0) = (o.lo.1, o.hi.1);
            if let Shape::Box(a, b) = o.shape {
                o.lo.1 = std::array::from_fn(|i| o.lo.1[i] + (a[i] - o.lo.1[i]) * 0.5);
                o.hi.1 = std::array::from_fn(|i| o.hi.1[i] + (b[i] - o.hi.1[i]) * 0.5);
            }
            o.keep >= -OUTLINE_FADE
        });
    }

    /// Поставить состояние в клетку; блок-сущность остаётся, если подходит новому блоку.
    fn put_state(&mut self, p: P, state: String) {
        let time = self.time;
        let c = self.cells.entry(p).or_default();
        if !same_entity(&c.state, &state) {
            *c = Cell { since: time, ..Cell::default() };
        }
        if c.state != state {
            c.changed = time;
        }
        c.state = state;
    }
    fn inside(&self, p: P) -> bool {
        (0..3).all(|i| p[i] >= 0 && p[i] < self.size[i])
    }

    fn start(&mut self, op: &Op, w: &dyn World) {
        let time = self.time;
        match op {
            Op::Wait(_) | Op::Keyframe { .. } => {}
            Op::Finish => self.finished = true,
            Op::NextUp(on) => self.next_up = *on,
            Op::Camera { turn, tilt } => {
                self.turn += turn;
                self.tilt += tilt;
            }
            Op::Zoom { to, ticks } => self.push_run(*ticks, Act::Zoom { from: 0.0, to: *to }),
            Op::Lift { to, ticks, ease } => self.push_run(ticks + 1, Act::Lift { from: 0.0, to: *to, ease: ease.clone() }),
            Op::Shadow { by: None, .. } => self.shadow = !self.shadow,
            Op::Shadow { by: Some(by), ticks, ease } => self.push_run(*ticks, Act::Shadow { by: *by, ease: ease.clone() }),
            Op::Signal { cells, power } => {
                for p in cells.each() {
                    let Some(c) = self.cells.get_mut(&p).filter(|c| !c.air()) else { continue };
                    let key = match c.block() {
                        b if b.ends_with("nixie_tube") => Some("RedstoneStrength"),
                        "create:analog_lever" => Some("State"),
                        "aeronautics:adjustable_burner" | "aeronautics:steam_vent" => Some("SignalStrength"),
                        _ => None,
                    };
                    if let Some(k) = key {
                        let set = Map::from_iter([(k.to_owned(), Value::from(*power))]);
                        c.data.extend(set.clone());
                        c.calls.push((time, Call::Data(set)));
                    }
                    let on = if *power > 0 { "true" } else { "false" };
                    for (key, v) in [("lit", on), ("powered", on), ("power", power.to_string().as_str())] {
                        if prop(&c.state, key).is_some() {
                            c.state = with(&c.state, key, v);
                            break;
                        }
                    }
                }
            }
            Op::Height { at, a, b, ticks, ease, radial } => self.push_run(*ticks, Act::Height { at: *at, a: *a, b: *b, ease: ease.clone(), radial: *radial }),
            Op::Tilt { link, at, ticks, direct, back } => self.push_run(*ticks, Act::Tilt { link: *link, at: *at, direct: *direct, back: *back }),
            Op::Propeller { run, at, link, side, rpm, sails } => {
                let r = Rotor { at: *at, side: *side, links: vec![*link], rpm: *rpm, speed: 0.0, sails: *sails, air: None, slow: None };
                self.push_named(ENDLESS, Some(*run), Act::Rotor(Box::new(r)));
            }
            Op::Spin { run, what } => {
                let mut runs = std::mem::take(&mut self.runs);
                if let Some(Run { what: Act::Rotor(r), .. }) = runs.iter_mut().find(|r| r.id == Some(*run)) {
                    let angle = self.cells.get(&r.at).and_then(|c| c.anim.get(&Anim::Bearing)).map_or(0.0, |p| p.1);
                    match what {
                        Spin::Air(a) => r.air = a.clone(),
                        Spin::Add(l) => {
                            r.links.push(*l);
                            self.face(*l, r.side, angle, true);
                        }
                        Spin::Rate(v) => r.rpm = *v,
                        Spin::Stop(ticks) => r.slow = Some(crate::bigprops::Slowdown::lasting(f64::from(*ticks), f64::from(angle), f64::from(r.speed), 90.0)),
                    }
                }
                self.runs = runs;
            }
            Op::Air { run, side, ticks, air } => self.push_named(*ticks, Some(*run), Act::Air { side: *side, air: air.clone() }),
            Op::End(run) => self.runs.retain(|r| r.id != Some(*run)),
            Op::Borehead { run, at, link, axis, rpm } => {
                if let Some(c) = self.cells.get_mut(at) {
                    c.rpm = *rpm;
                }
                self.push_named(ENDLESS, Some(*run), Act::Borehead { at: *at, link: *link, axis: *axis, slowing: false });
            }
            Op::BoreheadStop { run, at, now } => {
                if let Some(c) = self.cells.get_mut(at) {
                    c.rpm = 0.0;
                }
                if *now {
                    self.runs.retain(|r| r.id != Some(*run));
                } else if let Some(Run { what: Act::Borehead { slowing, .. }, .. }) = self.runs.iter_mut().find(|r| r.id == Some(*run)) {
                    *slowing = true;
                }
            }
            Op::Rope { link, a, b, length, sag, floor } => {
                let s = Strands { a: *a, b: *b, length: *length, sag: *sag, floor: *floor };
                self.ropes.insert(*link, Rope { pose: Pair::still(s), goal: s });
            }
            Op::RopeTo { link, to: Strand { a, b, length, sag }, ticks, ease } => {
                let Some(r) = self.ropes.get_mut(link) else { return };
                r.goal = Strands { a: a.unwrap_or(r.goal.a), b: b.unwrap_or(r.goal.b), length: length.unwrap_or(r.goal.length), sag: sag.unwrap_or(r.goal.sag), floor: r.goal.floor };
                let to = r.goal;
                self.push_run(*ticks, Act::Rope { link: *link, from: to, to, ease: ease.clone() });
            }
            Op::Flutter { link, speed, ticks } => self.push_run(*ticks, Act::Flutter { link: *link, speed: *speed }),
            Op::Perch { link, on, at, ticks } => self.push_run(*ticks, Act::Perch { link: *link, on: *on, at: *at }),
            Op::Stretch { color, slot, a, b, width, ticks, hold, ease } => {
                let act = Act::Stretch { slot: slot.clone(), color: *color, width: *width, a: *a, b: *b, grow: *ticks, ease: ease.clone(), was: [a[0], b[0]] };
                self.push_run(ticks + hold, act);
            }
            Op::Wind { color, slot, lo, hi, dir, width, ticks, hold } => {
                let act = Act::Wind { slot: slot.clone(), color: *color, width: *width, lo: *lo, hi: *hi, dir: *dir, grow: *ticks, line: [[0.0; 3]; 2], was: [[0.0; 3]; 2] };
                self.push_run(2 * ticks + hold + 1, act);
            }
            Op::Airflow { color, lo, hi, side, speed, spacing, ticks, start, stop } => {
                let act = Act::Airflow { slot: format!("air {}", self.next), color: *color, lo: *lo, hi: *hi, side: *side, speed: *speed, spacing: *spacing, start: *start, stop: *stop };
                self.push_run(*ticks, act);
            }
            Op::Crumble { lo, hi, state } => self.sparks.push(Spark::Crumble { lo: *lo, hi: *hi, state: w.full(state) }),
            Op::Show { cells, side, into, link, ticks } => {
                let i = self.sections.len();
                self.sections.push(Section::new(cells, *side));
                if let Some(l) = link {
                    self.links.insert(*l, Obj::Section(i));
                }
                let into = match (into, link) {
                    (Some(l), _) => Some(Target::Link(*l)),
                    (None, None) => Some(Target::Base),
                    _ => None,
                };
                self.push_run(*ticks, Act::FadeIn { obj: Obj::Section(i), into });
            }
            Op::HideCells { cells, side } => {
                let i = self.split(cells, *side);
                self.push_run(15, Act::FadeOut { obj: Obj::Section(i) });
            }
            Op::HideLink { link, side, ticks } => {
                let Some(&obj) = self.links.get(link) else { return };
                // Исчезают в сторону `side`: вектор появления — обратный.
                let dir = side.map(|v| -v * 0.5);
                match obj {
                    Obj::Section(i) => self.sections[i].fade_dir = dir,
                    Obj::Actor(i) => self.actors[i].fade_dir = dir,
                    _ => {}
                }
                self.push_run(*ticks, Act::FadeOut { obj });
            }
            Op::Detach { cells, link } => {
                let i = self.split(cells, [0.0; 3]);
                self.links.insert(*link, Obj::Section(i));
            }
            Op::Turn { link, by, ticks, ease } => {
                if let Some(&obj) = self.links.get(link) {
                    self.push_run(*ticks, Act::Turn { obj, by: *by, goal: [0.0; 3], ease: ease.clone() });
                }
            }
            Op::Move { link, by, ticks, ease } => {
                if let Some(&obj) = self.links.get(link) {
                    self.push_run(*ticks, Act::Move { obj, by: *by, goal: [0.0; 3], ease: ease.clone() });
                }
            }
            Op::Pivot { link, at } => {
                if let Some(Obj::Section(i)) = self.links.get(link) {
                    self.sections[*i].pivot = *at;
                }
            }
            Op::Steady { link, at } => {
                if let Some(Obj::Section(i)) = self.links.get(link) {
                    self.sections[*i].steady = Some(*at);
                }
            }
            Op::Set { cells, state, dust } => {
                let state = w.full(state);
                for p in cells.each().filter(|&p| self.inside(p)).collect::<Vec<_>>() {
                    self.debris(p, *dust);
                    self.put_state(p, state.clone());
                }
            }
            Op::Change { cells, change, dust } => {
                for p in cells.each().collect::<Vec<_>>() {
                    let Some(c) = self.cells.get(&p).filter(|c| !c.air() && change.only.as_deref().is_none_or(|b| b == c.block())) else { continue };
                    let state = changed(&c.state, change, w);
                    self.debris(p, *dust);
                    self.put_state(p, state);
                }
            }
            Op::Power(cells) => {
                for p in cells.each() {
                    if let Some(c) = self.cells.get_mut(&p) {
                        c.state = toggled(&c.state);
                    }
                }
            }
            Op::Restore(cells) => {
                for p in cells.each() {
                    if let Some(c) = self.original.get(&p) {
                        self.cells.insert(p, Cell { since: time, ..c.clone() });
                    }
                }
                self.belts.retain(|p, _| !cells.has(*p));
            }
            Op::Crack(p) => {
                let n = self.cracks.get(p).map_or(0, |n| n + 1);
                if n == 9 {
                    self.debris(*p, true);
                    self.put_state(*p, AIR.into());
                    self.cracks.remove(p);
                } else {
                    self.cracks.insert(*p, n);
                }
            }
            Op::Speed { cells, rpm, times, swivel } => {
                for p in cells.each() {
                    if let Some(c) = self.cells.get_mut(&p) {
                        let new = rpm.unwrap_or(c.rpm) * times;
                        if *swivel && c.block() == "simulated:swivel_bearing" {
                            c.data.insert("SwivelCog".into(), Value::Object(Map::from_iter([("Speed".to_owned(), Value::from(-new))])));
                            continue;
                        }
                        if new != c.rpm {
                            c.spun = time;
                        }
                        c.rpm = new;
                    }
                }
            }
            Op::Animate { what, at, by, ticks } => self.push_run(*ticks, Act::Animate { what: *what, at: *at, by: *by, goal: 0.0 }),
            Op::Flow(p) => self.call(*p, Call::Flow),
            Op::Flap { at, out } => self.call(*at, Call::Flap { out: *out }),
            Op::Arm { at, phase, item, target } => self.call(*at, Call::Arm { phase: phase.clone(), item: item.clone(), target: *target }),
            Op::Data { cells, set } => {
                for p in cells.each() {
                    if let Some(c) = self.cells.get_mut(&p) {
                        for (k, v) in set {
                            match (c.data.get_mut(k), v) {
                                (Some(Value::Object(old)), Value::Object(new)) => old.extend(new.clone()),
                                _ => _ = c.data.insert(k.clone(), v.clone()),
                            }
                        }
                        c.calls.push((time, Call::Data(set.clone())));
                    }
                }
            }
            Op::Connect { a, b } => self.call(*a, Call::Connect(*b)),
            Op::Board { at, line, text, dye } => self.call(*at, Call::Board { line: *line, text: text.clone(), dye: dye.clone() }),
            Op::Machine { at, call, args } => self.call(*at, Call::Machine { call: call.clone(), args: args.clone() }),
            Op::Put { at, side, item, link } => {
                if let Some((chain, seg)) = self.chain(*at) {
                    let rpm = self.cells[&chain.start.to_array()].rpm;
                    let mut it = beltinv::inserted(item.clone(), seg, ivec(side.map(|v| -v)), &chain.belt, rpm);
                    it.uid = self.next as u32;
                    it.angle = (self.random() * 360.0) as i32;
                    if let Some(l) = link {
                        self.links.insert(*l, Obj::Belt(it.uid));
                    }
                    self.belts.entry(chain.start.to_array()).or_default().push(it);
                } else {
                    self.call(*at, Call::Put { side: *side, item: item.clone() });
                }
            }
            Op::Take(p) => {
                if let Some((chain, seg)) = self.chain(*p) {
                    if let Some(v) = self.belts.get_mut(&chain.start.to_array()) {
                        v.retain(|i| (i.pos - (seg as f32 + 0.5)).abs() >= 0.52);
                    }
                } else {
                    self.call(*p, Call::Take);
                }
            }
            Op::Stall { link, on } => {
                if let Some(i) = self.belt_item(*link) {
                    i.locked = *on;
                }
            }
            Op::Swap { who, item } => match who {
                Who::Link(l) => {
                    if let Some(i) = self.belt_item(*l) {
                        i.data = item.clone();
                    } else if let Some(Obj::Entity(i)) = self.links.get(l)
                        && let Some(e) = &mut self.entities[*i]
                    {
                        e.item = Some(item.clone());
                    }
                }
                Who::Type(k, below) => {
                    for e in self.entities.iter_mut().flatten().filter(|e| e.kind == *k && below.is_none_or(|b| e.pos.1[1] < b)) {
                        e.item = Some(item.clone());
                    }
                }
            },
            Op::Entity { kind, at, motion, yaw, color, item, link } => {
                if let Some(l) = link {
                    self.links.insert(*l, Obj::Entity(self.entities.len()));
                }
                self.entities.push(Some(Entity {
                    kind: kind.clone(),
                    pos: Pair::still(*at),
                    motion: *motion,
                    yaw: *yaw,
                    color: color.clone(),
                    item: item.clone(),
                    sheared: false,
                    ground: false,
                    age: 0,
                }));
            }
            Op::Push { link, motion } => {
                if let Some(e) = self.entity(*link) {
                    e.motion = *motion;
                }
            }
            Op::Shear { link, on } => {
                if let Some(e) = self.entity(*link) {
                    e.sheared = *on;
                }
            }
            Op::Remove(who) => match who {
                Who::Link(l) => {
                    if let Some(Obj::Entity(i)) = self.links.get(l) {
                        self.entities[*i] = None;
                    }
                    self.ropes.remove(l);
                }
                Who::Type(k, below) => {
                    for e in &mut self.entities {
                        if e.as_ref().is_some_and(|e| e.kind == *k && below.is_none_or(|b| e.pos.1[1] < b)) {
                            *e = None;
                        }
                    }
                }
            },
            Op::Parrot { at, pose, wrench, ticks, link, .. } => {
                let skin = (self.random() * 4.0) as usize;
                self.actor(*link, *ticks, Actor { pose: *pose, wrench: *wrench, skin, yaw: Pair::still(180.0), ..Actor::at(*at) });
            }
            Op::Cart { at, yaw, kind, link } => self.actor(*link, 10, Actor { cart: Some(kind.clone()), yaw: Pair::still(*yaw), ..Actor::at(*at) }),
            Op::SetPose { link, pose } => {
                if let Some(Obj::Actor(i)) = self.links.get(link) {
                    self.actors[*i].pose = *pose;
                }
            }
            Op::Conductor { link, on } => {
                if let Some(Obj::Actor(i)) = self.links.get(link) {
                    self.actors[*i].conductor = *on;
                }
            }
            Op::Look(v) => self.poi_goal = *v,
            Op::Text { ticks, text } => {
                self.texts.push(Some(Shown { what: text.clone(), fade: Pair::default() }));
                self.push_run(ticks + 10, Act::Text(self.texts.len() - 1));
            }
            Op::Input { ticks, input } => {
                self.inputs.push(Some(Shown { what: input.clone(), fade: Pair::default() }));
                self.push_run(ticks + 10, Act::Input(self.inputs.len() - 1));
            }
            Op::Box { color, slot, lo, hi, ticks, follow: Some((link, lag)) } => {
                self.push_run(*ticks, Act::Follow { slot: slot.clone(), color: *color, lo: *lo, hi: *hi, link: *link, lag: *lag, was: [0.0; 3] })
            }
            Op::Box { color, slot, lo, hi, ticks, .. } => {
                self.push_run(*ticks, Act::Outline { slot: slot.clone(), color: *color, width: 1.0 / 16.0, shape: Shape::Box(*lo, *hi), point: None })
            }
            Op::Outline { color, slot, cells, ticks } => {
                self.push_run(*ticks, Act::Outline { slot: slot.clone(), color: *color, width: 1.0 / 16.0, shape: Shape::Cells(cells.clone()), point: None })
            }
            Op::Line { color, a, b, ticks, big } => {
                let width = if *big { 1.0 / 8.0 } else { 1.0 / 16.0 };
                self.push_run(*ticks, Act::Outline { slot: format!("line {a:?}"), color: *color, width, shape: Shape::Line(*a, *b), point: None })
            }
            Op::ValueBox { at, size, ticks } => {
                let shape = Shape::Box(std::array::from_fn(|i| at[i] - size[i]), std::array::from_fn(|i| at[i] + size[i]));
                self.push_run(*ticks, Act::Outline { slot: format!("value {at:?}"), color: 0xeeeeee, width: 1.0 / 15.0, shape, point: Some(*at) })
            }
            Op::Dust { at, color, n } => self.push_run(2, Act::Dust { at: *at, color: *color, n: *n }),
            Op::Particles { at, kind, motion, jitter, spread, n, ticks, polish } => {
                self.push_run(*ticks, Act::Particles { at: *at, kind: kind.clone(), motion: *motion, jitter: *jitter, spread: *spread, n: *n, polish: *polish })
            }
            Op::Glue { at, side, full } => self.sparks.push(Spark::Glue { at: *at, side: *side, full: *full }),
            Op::Rotation { at, direction } => self.sparks.push(Spark::Rotation { at: *at, direction: *direction }),
        }
    }

    fn actor(&mut self, link: Link, ticks: u32, a: Actor) {
        let i = self.actors.len();
        self.actors.push(a);
        self.links.insert(link, Obj::Actor(i));
        self.push_run(ticks, Act::FadeIn { obj: Obj::Actor(i), into: None });
    }
    fn call(&mut self, p: P, c: Call) {
        let time = self.time;
        if let Some(cell) = self.cells.get_mut(&p) {
            cell.calls.push((time, c));
        }
    }
    fn debris(&mut self, p: P, on: bool) {
        if on && let Some(c) = self.cells.get(&p).filter(|c| !c.air()) {
            self.sparks.push(Spark::Break { at: p, state: c.state.clone() });
        }
    }
    /// Вынуть клетки из основной секции в отдельную.
    fn split(&mut self, cells: &Cells, side: V) -> usize {
        self.sections[0].cells.retain(|p| !cells.has(*p));
        let mut s = Section::new(cells, side.map(|v| -v));
        (s.visible, s.fade) = (true, Pair::still(1.0));
        self.sections.push(s);
        self.sections.len() - 1
    }
    fn entity(&mut self, l: Link) -> Option<&mut Entity> {
        match self.links.get(&l) {
            Some(Obj::Entity(i)) => self.entities[*i].as_mut(),
            _ => None,
        }
    }
    fn belt_item(&mut self, l: Link) -> Option<&mut BeltItem<Stack>> {
        let Some(&Obj::Belt(uid)) = self.links.get(&l) else { return None };
        self.belts.values_mut().flatten().find(|i| i.uid == uid)
    }

    /// Ремень с предметами в клетке и номер звена.
    pub fn chain(&self, p: P) -> Option<(beltinv::Chain, i32)> {
        let at = |q: IVec3| self.cells.get(&q.to_array()).and_then(|c| kinetics::parse_belt(&c.state));
        at(ivec(p)).filter(|b| b.can_transport())?;
        beltinv::chain_of(&at, ivec(p))
    }

    fn tick_belts(&mut self, w: &dyn World) {
        let mut belts = std::mem::take(&mut self.belts);
        let mut moved = vec![];
        for (start, items) in &mut belts {
            let Some((chain, _)) = self.chain(*start) else {
                items.clear();
                continue;
            };
            let rpm = self.cells[start].rpm;
            let speed = beltinv::dir_speed(&chain.belt, rpm);
            let belt_at = |q: IVec3| self.cells.get(&q.to_array()).and_then(|c| kinetics::parse_belt(&c.state));
            let solid = |q: IVec3, f: IVec3| self.cells.get(&q.to_array()).is_some_and(|c| !c.air() && beltinv::face_solid(&w.boxes(&c.state), f));
            let ending = || beltinv::resolve_ending(&chain, rpm, &belt_at, &solid);
            let mut hold = Hold { stage: self, chain, movement: beltinv::movement_facing(&chain.belt, rpm) };
            let next = beltinv::position_for_offset(&chain, if speed > 0.0 { chain.len } else { -1 });
            let mut passed = vec![];
            let out = beltinv::step_items(
                items,
                chain.len,
                speed,
                ending,
                |it| {
                    passed.push((next, hold_side(&chain, rpm), it.clone()));
                    true
                },
                &mut hold,
            );
            moved.extend(passed.into_iter().map(|m| (Some(m), None)));
            for it in out {
                // `BeltInventory.eject`: предмет падает с конца ремня.
                let at = beltinv::vector_for_offset(&chain, it.pos);
                let f = beltinv::movement_facing(&chain.belt, rpm);
                let up = f32::from(chain.belt.diagonal() as u8) * speed.abs() * beltinv::verticality(&chain.belt) as f32 * if speed > 0.0 { 1.0 } else { -1.0 };
                let n = speed.abs().max(1.0 / 20.0);
                moved.push((
                    None,
                    Some(Entity {
                        kind: "minecraft:item".into(),
                        pos: Pair::still([at.x as f32, at.y as f32 + 0.5, at.z as f32]),
                        motion: [f.x as f32 * n, 0.125 + up.max(0.0), f.z as f32 * n],
                        yaw: 0.0,
                        color: None,
                        item: Some(it.data),
                        sheared: false,
                        ground: false,
                        age: 0,
                    }),
                ));
            }
        }
        self.belts = belts;
        for (belt, fallen) in moved {
            if let Some((next, side, it)) = belt
                && let Some((chain, seg)) = self.chain(next.to_array())
            {
                let rpm = self.cells[&chain.start.to_array()].rpm;
                let mut n = beltinv::inserted(it.data, seg, side, &chain.belt, rpm);
                (n.uid, n.angle) = (it.uid, it.angle);
                self.belts.entry(chain.start.to_array()).or_default().push(n);
            }
            if let Some(e) = fallen {
                self.entities.push(Some(e));
            }
        }
    }

    /// Предметы и мобы: тяжесть, трение и столкновения с блоками сцены.
    fn tick_entities(&mut self, w: &dyn World) {
        let mut all = std::mem::take(&mut self.entities);
        for slot in &mut all {
            let Some(e) = slot else { continue };
            e.age += 1;
            e.pos.0 = e.pos.1;
            let item = e.kind == "minecraft:item";
            let (half, height) = if item { (0.125, 0.25) } else { (0.3, 0.9) };
            if item {
                e.motion[1] -= 0.04;
            } else {
                e.motion[1] = if e.ground { 0.0 } else { (e.motion[1] - 0.08) * 0.98 };
            }
            let want = e.motion;
            let mut pos = e.pos.1;
            for axis in [1, 0, 2] {
                let step = self.sweep(w, pos, half, height, axis, e.motion[axis]);
                pos[axis] += step;
                if (step - e.motion[axis]).abs() > 1e-6 {
                    e.motion[axis] = 0.0;
                }
            }
            e.ground = want[1] < 0.0 && e.motion[1] == 0.0;
            e.pos.1 = pos;
            let slip = if e.ground { 0.6 * 0.98 } else { 0.98 };
            e.motion = [e.motion[0] * slip, e.motion[1] * 0.98, e.motion[2] * slip];
            if pos[1] <= -0.5 {
                *slot = None;
            }
        }
        self.entities = all;
    }
    fn sweep(&self, w: &dyn World, pos: V, half: f32, height: f32, axis: usize, by: f32) -> f32 {
        if by == 0.0 {
            return 0.0;
        }
        const E: f64 = 1e-4;
        let lo = [pos[0] - half, pos[1], pos[2] - half].map(f64::from);
        let hi = [pos[0] + half, pos[1] + height, pos[2] + half].map(f64::from);
        let mut step = f64::from(by);
        let range = |i: usize| {
            let (a, b) = if i == axis { (lo[i].min(lo[i] + step), hi[i].max(hi[i] + step)) } else { (lo[i], hi[i]) };
            a.floor() as i32 - 1..=b.floor() as i32
        };
        let ranges = [range(0), range(1), range(2)];
        for x in ranges[0].clone() {
            // Ниже нуля сцена пуста (`PonderLevel.getBlockState` при движении сущностей).
            for y in ranges[1].clone().filter(|y| *y >= 0) {
                for z in ranges[2].clone() {
                    let Some(c) = self.cells.get(&[x, y, z]).filter(|c| !c.air()) else { continue };
                    for b in w.boxes(&c.state) {
                        let cell = [x, y, z].map(f64::from);
                        let hit = (0..3).filter(|&i| i != axis).all(|i| cell[i] + b[i] < hi[i] - E && cell[i] + b[i + 3] > lo[i] + E);
                        if !hit {
                            continue;
                        }
                        if step > 0.0 && cell[axis] + b[axis] >= hi[axis] - E {
                            step = step.min((cell[axis] + b[axis] - hi[axis]).max(0.0));
                        } else if step < 0.0 && cell[axis] + b[axis + 3] <= lo[axis] + E {
                            step = step.max((cell[axis] + b[axis + 3] - lo[axis]).min(0.0));
                        }
                    }
                }
            }
        }
        step as f32
    }

    fn tick_actors(&mut self) {
        let (poi, cursor) = (self.poi.1, self.cursor);
        for a in &mut self.actors {
            a.age += 1;
            a.fade.0 = a.fade.1;
            let before = a.offset.0;
            a.offset.0 = a.offset.1;
            a.turn.0 = a.turn.1;
            a.yaw.0 = a.yaw.1;
            a.pitch.0 = a.pitch.1;
            a.flap.0 = a.flap.1;
            if a.cart.is_some() {
                continue;
            }
            a.flap.1 = 0.0;
            match a.pose {
                Pose::Dance => a.yaw.1 -= 2.0,
                Pose::Spin(p) => a.yaw.1 += self.cells.get(&p).map_or(0.0, |c| c.rpm) * 0.3,
                Pose::Flap => {
                    // `FlappyPose`: крылья машут тем чаще, чем быстрее он едет.
                    let d: V = std::array::from_fn(|i| a.offset.1[i] - before[i]);
                    let len = d.iter().map(|v| v * v).sum::<f32>().sqrt();
                    let f = if len > 0.0 { ((a.age % 100) as f32 * (len * 15.0).min(8.0)).sin() + 1.0 } else { 0.0 };
                    a.flap.1 = f;
                }
                Pose::Poi | Pose::Cursor => {
                    let to = if a.pose == Pose::Poi { poi } else { cursor };
                    let eye = add(add(a.at, a.offset.1), [0.0, 0.54, 0.0]);
                    let d: V = std::array::from_fn(|i| to[i] - eye[i]);
                    let flat = (d[0] * d[0] + d[2] * d[2]).sqrt();
                    let pitch = -d[1].atan2(flat).to_degrees();
                    let yaw = -d[0].atan2(d[2]).to_degrees();
                    a.pitch.1 += wrap(pitch - a.pitch.1) * 0.4;
                    a.yaw.1 += wrap(yaw - a.yaw.1) * 0.4;
                }
            }
        }
    }
}

fn wrap(d: f32) -> f32 {
    (d + 180.0).rem_euclid(360.0) - 180.0
}
fn hold_side(chain: &beltinv::Chain, rpm: f32) -> IVec3 {
    beltinv::movement_facing(&chain.belt, rpm)
}
/// Появление и исчезновение окошка за 5 тиков.
fn window_fade(left: u32, total: u32) -> f32 {
    let elapsed = total - left;
    let f = if elapsed < 5 {
        elapsed as f32 / 5.0
    } else if left < 5 {
        left as f32 / 5.0
    } else {
        1.0
    };
    f * f
}

impl Actor {
    fn at(at: V) -> Self {
        Self {
            cart: None,
            at,
            visible: false,
            fade: Pair::default(),
            // Попугаи и вагонетки спускаются сверху.
            fade_dir: [0.0, -0.5, 0.0],
            offset: Pair::default(),
            turn: Pair::default(),
            yaw: Pair::default(),
            pitch: Pair::default(),
            pose: Pose::Poi,
            flap: Pair::default(),
            wrench: false,
            conductor: false,
            skin: 0,
            age: 0,
        }
    }
}

/// На клиенте шлюзы и туннели предметы не забирают, а только останавливают
/// (`BeltFunnelInteractionHandler`: `isClientSide → true`).
struct Hold<'a> {
    stage: &'a Stage,
    chain: beltinv::Chain,
    movement: IVec3,
}
impl beltinv::Processor<Stack> for Hold<'_> {
    fn held(&mut self, _: &BeltItem<Stack>, _: i32) -> beltinv::Held<Stack> {
        beltinv::Held::Hold
    }
    fn funnels(&mut self, it: &mut BeltItem<Stack>, next: f32, positive: bool) -> beltinv::FunnelHit {
        let step = if positive { 1 } else { -1 };
        let mut seg = (it.pos.floor() as i32).clamp(0, self.chain.len - 1);
        while seg >= 0 && seg < self.chain.len && if positive { seg as f32 <= next } else { seg as f32 + 1.0 >= next } {
            let cur = seg;
            seg += step;
            let p = beltinv::position_for_offset(&self.chain, cur) + IVec3::Y;
            let Some((facing, shape)) = self.stage.cells.get(&p.to_array()).and_then(|c| crate::transport::belt_funnel_at(&c.state)) else { continue };
            if facing == self.movement || shape == "pushing" {
                continue;
            }
            let mut entry = cur as f32 + 0.5;
            if shape == "extended" {
                entry += 0.499 * if positive { -1.0 } else { 1.0 };
            }
            if !((positive && next > entry) || (!positive && next < entry)) {
                return beltinv::FunnelHit::Pass;
            }
            if facing == -self.movement {
                it.pos = entry;
                return beltinv::FunnelHit::Stop;
            }
        }
        beltinv::FunnelHit::Pass
    }
}

/// Клетки схемы: состояния и данные блок-сущностей.
/// Постройка, описанная в самой сцене: шахматная подложка, как у схем Create, и блоки поверх.
pub fn inline(s: &Script, w: &dyn World) -> BTreeMap<P, Cell> {
    let mut out = BTreeMap::new();
    let [x0, z0, side] = s.plate;
    for x in 0..side {
        for z in 0..side {
            let state = if (x + z) % 2 == 0 { "minecraft:snow_block" } else { "minecraft:white_concrete" };
            out.insert([x0 + x, 0, z0 + z], state);
        }
    }
    for (cells, state) in &s.blocks {
        out.extend(cells.each().map(|p| (p, state.as_str())));
    }
    out.into_iter().map(|(p, s)| (p, Cell { state: w.full(s), ..Cell::default() })).filter(|(_, c)| !c.air()).collect()
}

pub fn cells(template: &crate::schematic_io::Template, mut data: BTreeMap<P, Compound>, w: &dyn World) -> BTreeMap<P, Cell> {
    template
        .blocks
        .iter()
        .map(|&(p, i)| {
            let nbt = data.remove(&p).unwrap_or_default();
            let rpm = nbt.get(&"Speed".into()).and_then(number).unwrap_or(0.0);
            (p, Cell { state: w.full(&template.palette[i]), nbt: Arc::new(nbt), rpm, ..Cell::default() })
        })
        .filter(|(_, c)| !c.air())
        .collect()
}
pub fn number(t: &mod_api::Tag) -> Option<f32> {
    use mod_api::Tag;
    Some(match t {
        Tag::Byte(v) => *v as f32,
        Tag::Short(v) => *v as f32,
        Tag::Int(v) => *v as f32,
        Tag::Long(v) => *v as f32,
        Tag::Float(v) => f32::from_bits(*v),
        Tag::Double(v) => f64::from_bits(*v) as f32,
        _ => return None,
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::schematic_io;
    use std::path::PathBuf;

    /// Мир без игры: любой блок — целый куб.
    pub struct Plain;
    impl World for Plain {
        fn boxes(&self, _: &str) -> Vec<[f64; 6]> {
            vec![[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]]
        }
        fn full(&self, state: &str) -> String {
            state.to_owned()
        }
    }
    pub fn root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
    }
    /// Файл из jar Create (`PB_CREATE_JAR` или кеш Gradle). Без jar проверки схем пропускаются.
    pub struct Jar(Vec<u8>, BTreeMap<String, (usize, usize, u16)>);
    impl Jar {
        pub fn open() -> Option<Self> {
            let path = std::env::var("PB_CREATE_JAR").ok().map(PathBuf::from).or_else(|| {
                let dir = PathBuf::from(std::env::var("HOME").ok()?).join(".gradle/caches/modules-2/files-2.1/com.simibubi.create/create-1.21.1/6.0.10-280");
                std::fs::read_dir(dir).ok()?.flatten().map(|d| d.path().join("create-1.21.1-6.0.10-280.jar")).find(|p| p.exists())
            })?;
            let b = std::fs::read(path).ok()?;
            let u16_ = |i: usize| u16::from_le_bytes([b[i], b[i + 1]]);
            let u32_ = |i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]) as usize;
            let end = (0..b.len() - 21).rev().find(|&i| b[i..].starts_with(b"PK\x05\x06"))?;
            let (mut i, n) = (u32_(end + 16), u16_(end + 10));
            let mut files = BTreeMap::new();
            for _ in 0..n {
                let (method, size, name, extra, note, local) = (u16_(i + 10), u32_(i + 20), u16_(i + 28) as usize, u16_(i + 30) as usize, u16_(i + 32) as usize, u32_(i + 42));
                let path = String::from_utf8_lossy(&b[i + 46..i + 46 + name]).into_owned();
                let start = local + 30 + u16_(local + 26) as usize + u16_(local + 28) as usize;
                files.insert(path, (start, size, method));
                i += 46 + name + extra + note;
            }
            Some(Self(b, files))
        }
        pub fn read(&self, path: &str) -> Option<Vec<u8>> {
            let &(at, size, method) = self.1.get(path)?;
            let raw = &self.0[at..at + size];
            if method == 0 {
                return Some(raw.to_vec());
            }
            let mut out = vec![];
            std::io::Read::read_to_end(&mut flate2::read::DeflateDecoder::new(raw), &mut out).ok()?;
            Some(out)
        }
    }
    pub fn scripts() -> Vec<Arc<Script>> {
        let mut out: Vec<_> = std::fs::read_dir(root().join("assets/physblock/ponder/scenes"))
            .unwrap()
            .flatten()
            .filter(|f| f.path().is_file())
            .map(|f| {
                let text = std::fs::read_to_string(f.path()).unwrap();
                Arc::new(Script::parse(&text, "physblock").unwrap_or_else(|e| panic!("{:?}: {e}", f.file_name())))
            })
            .collect();
        out.sort_by(|a, b| a.id.cmp(&b.id));
        out
    }
    pub fn load(jar: &Jar, s: &Arc<Script>) -> Stage {
        let (_, path) = s.template.split_once(':').unwrap();
        let data = jar.read(&format!("assets/create/{path}")).unwrap_or_else(|| panic!("{} missing", s.template));
        let (t, nbt) = schematic_io::decode_with_data(&data).unwrap_or_else(|| panic!("{} unreadable", s.template));
        Stage::new(s.clone(), t.size, cells(&t, nbt, &Plain))
    }

    #[test]
    fn every_scene_file_parses_and_has_a_timeline() {
        let all = scripts();
        assert_eq!(all.len(), 169);
        for s in &all {
            assert!(s.total > 40, "{}", s.id);
            assert!(s.keyframes.windows(2).all(|k| k[0] <= k[1]), "{}", s.id);
        }
    }

    #[test]
    fn every_scene_plays_to_the_end_within_engine_limits() {
        let Some(jar) = Jar::open() else { return eprintln!("no Create jar, skipped") };
        let lang: Map<String, Value> = mod_api::serde_json::from_slice(&jar.read("assets/create/lang/en_us.json").unwrap()).unwrap();
        for s in scripts() {
            let mut st = load(&jar, &s);
            assert!(lang.contains_key(&format!("create.ponder.{}.header", s.id)), "{}", s.id);
            let mut links = vec![];
            for (_, op) in &s.steps {
                if let Op::Text { text, .. } = op {
                    let key = if text.shared { format!("create.ponder.shared.{}", text.key) } else { format!("create.ponder.{}.{}", s.id, text.key) };
                    assert!(lang.contains_key(&key), "{key}");
                }
                links.push(op);
            }
            let mut ticks = 0;
            while !st.done() {
                st.tick(&Plain);
                ticks += 1;
                assert!(ticks < 20_000, "{} never ends", s.id);
                assert!(st.cells.len() <= 4096 && st.sparks.len() <= 512, "{}: {} sparks", s.id, st.sparks.len());
                assert!(st.entities.iter().flatten().filter(|e| e.kind != "minecraft:item").count() <= 16);
                for x in &st.sections {
                    assert!(x.pose(0.5).0.iter().all(|v| v.is_finite()), "{}", s.id);
                }
            }
            assert!(st.finished || !s.steps.iter().any(|(_, o)| matches!(o, Op::Finish)));
            assert!(st.sections.iter().any(|x| x.visible && !x.cells.is_empty()), "{} ends empty", s.id);
            // Перемотка назад даёт то же, что и проигрывание с начала.
            let half = s.total / 2;
            st.seek(half, &Plain);
            let a: Vec<_> = st.cells.iter().map(|(p, c)| (*p, c.state.clone(), c.rpm)).collect();
            let mut again = load(&jar, &s);
            again.seek(half, &Plain);
            assert_eq!(a, again.cells.iter().map(|(p, c)| (*p, c.state.clone(), c.rpm)).collect::<Vec<_>>(), "{}", s.id);
        }
    }

    #[test]
    fn a_shown_block_slides_in_and_joins_the_base() {
        let text = r#"{"id":"t","template":"x:y.nbt","plate":[0,0,5],"steps":[
            {"do":"show","cells":[[1,1,1,1,1,1]],"side":"down"},{"do":"wait","ticks":20},
            {"do":"show","cells":[[2,1,1,2,1,1]],"side":"up","as":1},{"do":"wait","ticks":20},
            {"do":"turn","link":1,"by":[0,90,0],"ticks":10},{"do":"wait","ticks":10},{"do":"finish"}]}"#;
        let s = Arc::new(Script::parse(text, "x").unwrap());
        assert_eq!((s.total, s.lang.as_str()), (50, "x"));
        let cells = [[1, 1, 1], [2, 1, 1]].map(|p| (p, Cell { state: "minecraft:stone".into(), ..Cell::default() })).into();
        let mut st = Stage::new(s, [5, 5, 5], cells);
        st.tick(&Plain);
        // Показанный «сверху вниз» блок начинает на полклетки выше.
        assert!((st.sections[1].pose(0.0).0[1] - 0.5).abs() < 1e-6);
        st.seek(16, &Plain);
        assert!(st.sections[0].cells.contains(&[1, 1, 1]) && !st.sections[1].visible);
        st.seek(60, &Plain);
        assert!(!st.sections[0].cells.contains(&[2, 1, 1]));
        assert_eq!(st.sections[2].pose(1.0).1, [0.0, 90.0, 0.0]);
        assert!(st.done());
    }

    #[test]
    fn scene_mistakes_are_reported_with_the_step() {
        let bad = |step: &str| Script::parse(&format!(r#"{{"id":"t","template":"x:y.nbt","plate":[0,0,5],"steps":[{step}]}}"#), "x").unwrap_err();
        assert_eq!(bad(r#"{"do":"wiat","ticks":1}"#), "step 0: wiat: unknown step wiat");
        assert_eq!(bad(r#"{"do":"wait","ticks":1,"tick":2}"#), "step 0: wait: unknown key tick");
        assert_eq!(bad(r#"{"do":"camera"}"#), "step 0: camera: missing turn");
    }
}
