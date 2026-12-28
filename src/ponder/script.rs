//! Сценарий Ponder: файл `assets/<пространство имён>/ponder/scenes/<имя>.json`.
//! Команды — те же, что у `SceneBuilder`/`CreateSceneBuilder` (Ponder и Create, MIT); описание
//! формата для авторов аддонов — `docs/addons/ponder.md`. Неизвестная команда или ключ —
//! ошибка с номером шага, а не молчаливый пропуск.
use mod_api::serde_json::{self, Map, Value};

pub type P = [i32; 3];
pub type V = [f32; 3];
pub type Link = u32;

/// Набор клеток: коробки включительно с обеих сторон.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Cells(pub Vec<(P, P)>);
impl Cells {
    pub fn has(&self, p: P) -> bool {
        self.0.iter().any(|(a, b)| (0..3).all(|i| p[i] >= a[i] && p[i] <= b[i]))
    }
    pub fn each(&self) -> impl Iterator<Item = P> + '_ {
        let mut seen = std::collections::BTreeSet::new();
        self.0
            .iter()
            .flat_map(|&(a, b)| (a[1]..=b[1]).flat_map(move |y| (a[2]..=b[2]).flat_map(move |z| (a[0]..=b[0]).map(move |x| [x, y, z]))))
            .filter(move |&p| seen.insert(p))
    }
    /// `Selection.getCenter`: середина охватывающей коробки.
    pub fn center(&self) -> V {
        let mut lo = [i32::MAX; 3];
        let mut hi = [i32::MIN; 3];
        for (a, b) in &self.0 {
            for i in 0..3 {
                lo[i] = lo[i].min(a[i]);
                hi[i] = hi[i].max(b[i]);
            }
        }
        std::array::from_fn(|i| (lo[i] as f32 + hi[i] as f32 + 1.0) / 2.0)
    }
}

/// Предмет сцены.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Stack {
    pub id: String,
    pub count: u32,
    /// Блеск зачарования.
    pub glint: bool,
    /// Остальные пометки (`clipboard`, `holds`, `address`).
    pub extra: Map<String, Value>,
}
impl Stack {
    pub fn is_empty(&self) -> bool {
        self.id.is_empty()
    }
    pub fn of(v: &Value) -> Result<Self, String> {
        match v {
            Value::String(s) => Ok(Self { id: s.clone(), count: u32::from(!s.is_empty()), ..Self::default() }),
            Value::Object(m) => {
                let mut extra = m.clone();
                let id = extra.remove("id").and_then(|v| v.as_str().map(str::to_owned)).ok_or("item without id")?;
                let count = extra.remove("count").map_or(Some(1), |v| v.as_u64()).ok_or("bad item count")? as u32;
                let glint = extra.remove("glint").is_some_and(|v| v == true);
                if let Some(k) = extra.keys().find(|k| !matches!(k.as_str(), "clipboard" | "holds" | "address")) {
                    return Err(format!("unknown item key {k}"));
                }
                Ok(Self { id, count, glint, extra })
            }
            _ => Err("item must be an id or an object".into()),
        }
    }
}

/// `SmoothMovementUtils` of Create Simulated (MIT): how a movement runs over its time.
#[derive(Clone, Debug, PartialEq, Default)]
pub enum Ease {
    #[default]
    Linear,
    Smooth,
    Quintic,
    Jump,
    Rise,
    Out,
    InOut,
    CubicRise,
    ElasticOut,
    SoftElasticOut,
    Asymptotic(f32),
    /// Any other curve, as evenly spaced values.
    Curve(Vec<f32>),
}
impl Ease {
    fn of(v: &Value) -> Option<Self> {
        Some(match v {
            Value::String(s) => match s.as_str() {
                "linear" => Self::Linear,
                "cubic_smoothing" => Self::Smooth,
                "quintic_smoothing" => Self::Quintic,
                "quadratic_jump" => Self::Jump,
                "quadratic_rise" => Self::Rise,
                "quadratic_rise_out" | "quadratic_rise_dual" => Self::Out,
                "quadratic_rise_in_out" => Self::InOut,
                "cubic_rise" => Self::CubicRise,
                "elastic_out" => Self::ElasticOut,
                "soft_elastic_out" => Self::SoftElasticOut,
                _ => return None,
            },
            Value::Array(l) if l.len() == 2 && l[0] == "asymptotic_acceleration" => Self::Asymptotic(l[1].as_f64()? as f32),
            Value::Array(l) if l.len() > 2 => Self::Curve(l.iter().map(|v| v.as_f64().map(|v| v as f32)).collect::<Option<_>>()?),
            _ => return None,
        })
    }
    pub fn at(&self, t: f32) -> f32 {
        let c4 = std::f32::consts::TAU / 3.0;
        match self {
            Self::Linear => t,
            Self::Smooth => t * t * (3.0 - 2.0 * t),
            Self::Quintic => t * t * t * (10.0 - 3.0 * t * (5.0 - 2.0 * t)),
            Self::Jump => 4.0 * t * (1.0 - t),
            Self::Rise => t * t,
            Self::Out => t * (2.0 - t),
            Self::InOut if t < 0.5 => 2.0 * t * t,
            Self::InOut => 2.0 * t * (2.0 - t) - 1.0,
            Self::CubicRise => t * t * t,
            Self::ElasticOut => (-10.0 * t).exp2() * ((t * 10.0 - 0.75) * c4).sin() + 1.0,
            Self::SoftElasticOut if t < 0.5 => 2.0 * t,
            Self::SoftElasticOut => (-10.0 * t).exp2() * ((t * (t + 1.0).powi(5) - 0.75) * c4).sin() + 1.0,
            Self::Asymptotic(s) => (t * s + (-s * t).exp() - 1.0) / (s + (-s).exp() - 1.0),
            Self::Curve(v) => {
                let x = t.clamp(0.0, 1.0) * (v.len() - 1) as f32;
                let i = (x as usize).min(v.len() - 2);
                v[i] + (v[i + 1] - v[i]) * (x - i as f32)
            }
        }
    }
}

/// The air a propeller moves (`PropellerParticleSpawningInstruction.ParticleSpawner`).
#[derive(Clone, Debug, PartialEq)]
pub struct Air {
    pub link: Option<Link>,
    pub at: P,
    pub amount: f32,
    pub speed: f32,
    pub radius: f32,
    /// Stops at blocks.
    pub solid: bool,
}
/// What `ChangePropellerRotateInstruction` changes on a turning propeller.
#[derive(Clone, Debug, PartialEq)]
pub enum Spin {
    Air(Option<Air>),
    Add(Link),
    Rate(f32),
    Stop(f32),
}
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Strand {
    pub a: Option<V>,
    pub b: Option<V>,
    pub length: Option<f32>,
    pub sag: Option<f32>,
}

/// Правка состояния блока (`modifyBlock`).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Change {
    pub state: Option<String>,
    pub keep: Vec<String>,
    pub set: Vec<(String, String)>,
    pub cycle: Vec<(String, Vec<String>)>,
    pub add: Vec<(String, i32)>,
    pub flip: Vec<String>,
    /// Only cells that hold this block.
    pub only: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Anim {
    Bearing,
    Pulley,
    Bogey,
    Deployer,
    /// Torsion spring, steering wheel, navigation table and altitude sensor.
    Spring,
    Wheel,
    Needle,
    Height,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pose {
    Poi,
    Cursor,
    Flap,
    Dance,
    Spin(P),
}

/// Реплика или подсказка управления.
#[derive(Clone, Debug, PartialEq)]
pub struct Text {
    /// Ключ перевода: `text_N` сцены или общий (`shared`).
    pub key: String,
    pub shared: bool,
    pub args: Vec<Value>,
    pub at: Option<V>,
    pub y: f32,
    pub color: u32,
    pub near: bool,
    /// Without the line to its target.
    pub bare: bool,
    pub outline: Option<Cells>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Input {
    pub at: V,
    pub side: String,
    pub item: Option<Stack>,
    pub mouse: Option<String>,
    pub icon: Option<String>,
    pub hold: Option<String>,
    /// A key binding shown before the mouse button.
    pub key: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Who {
    Link(Link),
    /// Все сущности типа; с `below` — только ниже этой высоты.
    Type(String, Option<f32>),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Op {
    Wait(u32),
    Finish,
    NextUp(bool),
    Camera { turn: f32, tilt: f32 },
    Zoom { to: f32, ticks: u32 },
    Lift { to: f32, ticks: u32, ease: Ease },
    /// The shadow of the base plate: on or off, or moving.
    Shadow { by: Option<V>, ticks: u32, ease: Ease },
    Keyframe { late: bool },
    Show { cells: Cells, side: V, into: Option<Link>, link: Option<Link>, ticks: u32 },
    HideCells { cells: Cells, side: V },
    HideLink { link: Link, side: V, ticks: u32 },
    Detach { cells: Cells, link: Link },
    Turn { link: Link, by: V, ticks: u32, ease: Ease },
    Move { link: Link, by: V, ticks: u32, ease: Ease },
    Pivot { link: Link, at: V },
    Steady { link: Link, at: V },
    Set { cells: Cells, state: String, dust: bool },
    Change { cells: Cells, change: Change, dust: bool },
    Power(Cells),
    /// `RedstoneSignalInstruction`.
    Signal { cells: Cells, power: i32 },
    Restore(Cells),
    Crack(P),
    Speed { cells: Cells, rpm: Option<f32>, times: f32, swivel: bool },
    Animate { what: Anim, at: P, by: f32, ticks: u32 },
    Height { at: P, a: f32, b: f32, ticks: u32, ease: Ease, radial: bool },
    /// The gyroscopic bearing leans against the tilt of a section.
    Tilt { link: Link, at: P, ticks: u32, direct: bool, back: bool },
    Propeller { run: Link, at: P, link: Link, side: P, rpm: f32, sails: f32 },
    Spin { run: Link, what: Spin },
    Air { run: Link, side: P, ticks: u32, air: Air },
    End(Link),
    Borehead { run: Link, at: P, link: Link, axis: usize, rpm: f32 },
    BoreheadStop { run: Link, at: P, now: bool },
    Rope { link: Link, a: V, b: V, length: f32, sag: f32, floor: f32 },
    RopeTo { link: Link, to: Strand, ticks: u32, ease: Ease },
    Flutter { link: Link, speed: Option<f32>, ticks: u32 },
    Perch { link: Link, on: Link, at: V, ticks: u32 },
    Flow(P),
    Flap { at: P, out: bool },
    Arm { at: P, phase: String, item: Stack, target: i32 },
    Data { cells: Cells, set: Map<String, Value> },
    Connect { a: P, b: P },
    Board { at: P, line: usize, text: Option<Value>, dye: Option<String> },
    Machine { at: P, call: String, args: Map<String, Value> },
    Put { at: P, side: P, item: Stack, link: Option<Link> },
    Take(P),
    Stall { link: Link, on: bool },
    Swap { who: Who, item: Stack },
    Entity { kind: String, at: V, motion: V, yaw: f32, color: Option<String>, item: Option<Stack>, link: Option<Link> },
    Push { link: Link, motion: V },
    Shear { link: Link, on: bool },
    Remove(Who),
    Parrot { at: V, pose: Pose, on: Option<P>, wrench: bool, ticks: u32, link: Link },
    SetPose { link: Link, pose: Pose },
    Conductor { link: Link, on: bool },
    Look(V),
    Cart { at: V, yaw: f32, kind: String, link: Link },
    Text { ticks: u32, text: Text },
    Input { ticks: u32, input: Input },
    /// `link` and `lag`: the box goes along with a section.
    Box { color: u32, slot: String, lo: V, hi: V, ticks: u32, follow: Option<(Link, f32)> },
    Stretch { color: u32, slot: String, a: [V; 2], b: [V; 2], width: f32, ticks: u32, hold: u32, ease: Ease },
    Wind { color: u32, slot: String, lo: V, hi: V, dir: V, width: f32, ticks: u32, hold: u32 },
    Airflow { color: u32, lo: V, hi: V, side: P, speed: f32, spacing: f32, ticks: u32, start: bool, stop: bool },
    Crumble { lo: V, hi: V, state: String },
    Outline { color: u32, slot: String, cells: Cells, ticks: u32 },
    Line { color: u32, a: V, b: V, ticks: u32, big: bool },
    ValueBox { at: V, size: V, ticks: u32 },
    Dust { at: P, color: u32, n: f32 },
    Particles { at: V, kind: Map<String, Value>, motion: V, jitter: f32, spread: f32, n: f32, ticks: u32, polish: bool },
    Glue { at: P, side: P, full: bool },
    Rotation { at: P, direction: bool },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Script {
    /// Часть ключа перевода (`<ns>.ponder.<id>.header`).
    pub id: String,
    /// Файл схемы; пустой — постройка описана прямо в сцене (`blocks`).
    pub template: String,
    pub size: P,
    pub blocks: Vec<(Cells, String)>,
    /// Пространство имён переводов (у сцен Create — `create`).
    pub lang: String,
    /// Подложка: x, z и сторона (`configureBasePlate`).
    pub plate: [i32; 3],
    pub scale: f32,
    pub y: f32,
    pub shadow: bool,
    /// Шаг и тик, на котором он выполняется.
    pub steps: Vec<(u32, Op)>,
    /// Длина шкалы времени и её отметки.
    pub total: u32,
    pub keyframes: Vec<u32>,
}

/// Цвета `PonderPalette`.
pub fn palette(name: &str) -> Option<u32> {
    Some(match name {
        "white" => 0xeeeeee,
        "black" => 0x221111,
        "red" => 0xff5d6c,
        "green" => 0x8cba51,
        "blue" => 0x5f6caf,
        "slow" => 0x22ff22,
        "medium" => 0x0084ff,
        "fast" => 0xff55ff,
        "input" => 0x7fcde0,
        "output" => 0xddc166,
        _ => return None,
    })
}

pub fn dir(name: &str) -> Option<P> {
    Some(match name {
        "down" => [0, -1, 0],
        "up" => [0, 1, 0],
        "north" => [0, 0, -1],
        "south" => [0, 0, 1],
        "west" => [-1, 0, 0],
        "east" => [1, 0, 0],
        _ => return None,
    })
}

type R<T> = Result<T, String>;
/// Поля одного шага; непрочитанное поле — ошибка.
struct Args(Map<String, Value>);
impl Args {
    fn opt(&mut self, k: &str) -> Option<Value> {
        self.0.remove(k)
    }
    fn need(&mut self, k: &str) -> R<Value> {
        self.opt(k).ok_or_else(|| format!("missing {k}"))
    }
    fn str(&mut self, k: &str) -> R<String> {
        self.need(k)?.as_str().map(str::to_owned).ok_or_else(|| format!("{k} must be a string"))
    }
    fn opt_str(&mut self, k: &str) -> R<Option<String>> {
        if self.0.contains_key(k) { self.str(k).map(Some) } else { Ok(None) }
    }
    fn num(&mut self, k: &str, default: Option<f32>) -> R<f32> {
        match (self.opt(k), default) {
            (Some(v), _) => v.as_f64().map(|v| v as f32).ok_or_else(|| format!("{k} must be a number")),
            (None, Some(d)) => Ok(d),
            (None, None) => Err(format!("missing {k}")),
        }
    }
    fn ticks(&mut self, default: Option<u32>) -> R<u32> {
        let v = self.num("ticks", default.map(|v| v as f32))?;
        if (0.0..=100_000.0).contains(&v) { Ok(v as u32) } else { Err("ticks out of range".into()) }
    }
    fn flag(&mut self, k: &str, default: bool) -> R<bool> {
        self.opt(k).map_or(Ok(default), |v| v.as_bool().ok_or_else(|| format!("{k} must be true or false")))
    }
    fn vec(&mut self, k: &str) -> R<V> {
        vec3(&self.need(k)?).ok_or_else(|| format!("{k} must be [x, y, z]"))
    }
    fn opt_vec(&mut self, k: &str) -> R<Option<V>> {
        if self.0.contains_key(k) { self.vec(k).map(Some) } else { Ok(None) }
    }
    fn pos(&mut self, k: &str) -> R<P> {
        pos3(&self.need(k)?).ok_or_else(|| format!("{k} must be three whole numbers"))
    }
    fn dir(&mut self, k: &str) -> R<P> {
        let s = self.str(k)?;
        dir(&s).ok_or_else(|| format!("unknown direction {s}"))
    }
    /// Сторона появления; без неё блоки не сдвигаются.
    fn slide(&mut self) -> R<V> {
        if self.0.contains_key("side") { Ok(self.dir("side")?.map(|v| v as f32)) } else { Ok([0.0; 3]) }
    }
    fn ease(&mut self) -> R<Ease> {
        self.opt("ease").map_or(Ok(Ease::Linear), |v| Ease::of(&v).ok_or_else(|| format!("unknown ease {v}")))
    }
    fn opt_num(&mut self, k: &str) -> R<Option<f32>> {
        if self.0.contains_key(k) { self.num(k, None).map(Some) } else { Ok(None) }
    }
    fn pair(&mut self, k: &str) -> R<[V; 2]> {
        let v = self.need(k)?;
        v.as_array().filter(|l| l.len() == 2).and_then(|l| Some([vec3(&l[0])?, vec3(&l[1])?])).ok_or_else(|| format!("{k} must be two points"))
    }
    fn air(&mut self) -> R<Air> {
        Ok(Air {
            link: self.opt_link("link")?,
            at: self.pos("at")?,
            amount: self.num("amount", Some(1.0))?,
            speed: self.num("speed", Some(1.0))?,
            radius: self.num("radius", Some(1.0))?,
            solid: self.flag("solid", false)?,
        })
    }
    fn cells_of(&mut self, k: &str) -> R<Cells> {
        let bad = || format!("{k} must be a list of [x0, y0, z0, x1, y1, z1]");
        let v = self.need(k)?;
        let mut out = vec![];
        for b in v.as_array().ok_or_else(bad)? {
            let n: Vec<i32> = b.as_array().ok_or_else(bad)?.iter().filter_map(|v| v.as_i64().map(|v| v as i32)).collect();
            let [a, b2, c, d, e, f] = n[..] else { return Err(bad()) };
            if d < a || e < b2 || f < c || [d - a, e - b2, f - c].iter().any(|&n| n > 128) {
                return Err(bad());
            }
            out.push(([a, b2, c], [d, e, f]));
        }
        Ok(Cells(out))
    }
    fn cells(&mut self) -> R<Cells> {
        self.cells_of("cells")
    }
    fn link(&mut self, k: &str) -> R<Link> {
        self.opt_link(k)?.ok_or_else(|| format!("missing {k}"))
    }
    fn opt_link(&mut self, k: &str) -> R<Option<Link>> {
        self.opt(k).map(|v| v.as_u64().map(|v| v as Link).ok_or_else(|| format!("{k} must be a number"))).transpose()
    }
    fn stack(&mut self, k: &str) -> R<Stack> {
        Stack::of(&self.need(k)?)
    }
    fn opt_stack(&mut self, k: &str) -> R<Option<Stack>> {
        self.opt(k).map(|v| Stack::of(&v)).transpose()
    }
    fn color(&mut self, default: &str) -> R<u32> {
        let s = self.opt_str("color")?.unwrap_or_else(|| default.to_owned());
        palette(&s).or_else(|| hex(&s)).ok_or_else(|| format!("unknown colour {s}"))
    }
    fn who(&mut self) -> R<Who> {
        if let Some(l) = self.opt_link("link")? {
            return Ok(Who::Link(l));
        }
        let below = if self.0.contains_key("below") { Some(self.num("below", None)?) } else { None };
        Ok(Who::Type(vanilla(self.str("type")?), below))
    }
    fn pose(&mut self, on: Option<P>) -> R<Pose> {
        Ok(match self.str("pose")?.as_str() {
            "poi" => Pose::Poi,
            "cursor" => Pose::Cursor,
            "flap" => Pose::Flap,
            "dance" => Pose::Dance,
            "spin" => Pose::Spin(on.ok_or("pose spin needs on")?),
            s => return Err(format!("unknown pose {s}")),
        })
    }
}
/// `pig` — то же, что `minecraft:pig`.
fn vanilla(id: String) -> String {
    if id.contains(':') { id } else { format!("minecraft:{id}") }
}
fn hex(s: &str) -> Option<u32> {
    (s.len() == 6).then(|| u32::from_str_radix(s, 16).ok()).flatten()
}
fn vec3(v: &Value) -> Option<V> {
    let a: Vec<f32> = v.as_array()?.iter().filter_map(|v| v.as_f64().map(|v| v as f32)).collect();
    a.try_into().ok()
}
pub fn pos3(v: &Value) -> Option<P> {
    let a: Vec<i32> = v.as_array()?.iter().filter_map(|v| v.as_i64().map(|v| v as i32)).collect();
    a.try_into().ok()
}
fn text_of(v: Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s),
        Value::Bool(b) => Some(b.to_string()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn op(kind: &str, a: &mut Args) -> R<Op> {
    Ok(match kind {
        "wait" => Op::Wait(a.ticks(None)?),
        "finish" => Op::Finish,
        "next_up" => Op::NextUp(a.flag("on", true)?),
        "camera" if !a.0.contains_key("turn") && !a.0.contains_key("tilt") => return Err("missing turn".into()),
        "camera" => Op::Camera { turn: a.num("turn", Some(0.0))?, tilt: a.num("tilt", Some(0.0))? },
        "zoom" => Op::Zoom { to: a.num("to", None)?, ticks: a.ticks(Some(1))? },
        "lift" => Op::Lift { to: a.num("to", None)?, ticks: a.ticks(Some(0))?, ease: a.ease()? },
        "shadow" => Op::Shadow { by: a.opt_vec("by")?, ticks: a.ticks(Some(1))?, ease: a.ease()? },
        "keyframe" => Op::Keyframe { late: a.flag("late", false)? },
        "show" => Op::Show { cells: a.cells()?, side: a.slide()?, into: a.opt_link("into")?, link: a.opt_link("as")?, ticks: a.ticks(Some(15))? },
        "hide" if a.0.contains_key("link") => Op::HideLink { link: a.link("link")?, side: a.slide()?, ticks: a.ticks(Some(15))? },
        "hide" => Op::HideCells { cells: a.cells()?, side: a.slide()? },
        "detach" => Op::Detach { cells: a.cells()?, link: a.link("as")? },
        "turn" => Op::Turn { link: a.link("link")?, by: a.vec("by")?, ticks: a.ticks(Some(0))?, ease: a.ease()? },
        "move" => Op::Move { link: a.link("link")?, by: a.vec("by")?, ticks: a.ticks(Some(0))?, ease: a.ease()? },
        "pivot" => Op::Pivot { link: a.link("link")?, at: a.vec("at")? },
        "steady" => Op::Steady { link: a.link("link")?, at: a.vec("at")? },
        "set" => Op::Set { cells: a.cells()?, state: a.str("state")?, dust: a.flag("dust", false)? },
        "change" => {
            let cells = a.cells()?;
            let dust = a.flag("dust", false)?;
            let names = |v: Option<Value>, what: &str| -> R<Vec<String>> {
                v.map_or(Ok(vec![]), |v| {
                    v.as_array().and_then(|l| l.iter().map(|v| v.as_str().map(str::to_owned)).collect()).ok_or(format!("{what} must be a list of names"))
                })
            };
            let table = |v: Option<Value>, what: &str| -> R<Map<String, Value>> {
                match v {
                    None => Ok(Map::new()),
                    Some(Value::Object(m)) => Ok(m),
                    _ => Err(format!("{what} must be an object")),
                }
            };
            let change = Change {
                state: a.opt_str("state")?,
                keep: names(a.opt("keep"), "keep")?,
                set: table(a.opt("set"), "set")?.into_iter().map(|(k, v)| text_of(v).map(|v| (k, v)).ok_or("bad value in set".to_owned())).collect::<R<_>>()?,
                cycle: table(a.opt("cycle"), "cycle")?.into_iter().map(|(k, v)| names(Some(v), "cycle").map(|v| (k, v))).collect::<R<_>>()?,
                add: table(a.opt("add"), "add")?.into_iter().map(|(k, v)| v.as_i64().map(|v| (k, v as i32)).ok_or("bad value in add".to_owned())).collect::<R<_>>()?,
                flip: names(a.opt("flip"), "flip")?,
                only: a.opt_str("only")?,
            };
            Op::Change { cells, change, dust }
        }
        "power" => Op::Power(a.cells()?),
        "signal" => Op::Signal { cells: a.cells()?, power: a.num("power", None)? as i32 },
        "restore" => Op::Restore(a.cells()?),
        "crack" => Op::Crack(a.pos("at")?),
        "speed" => {
            let cells = a.cells()?;
            let rpm = if a.0.contains_key("rpm") { Some(a.num("rpm", None)?) } else { None };
            let times = a.num("times", if rpm.is_some() { Some(1.0) } else { None })?;
            Op::Speed { cells, rpm, times, swivel: a.flag("swivel", false)? }
        }
        "bearing" | "pulley" | "bogey" | "deployer" => Op::Animate {
            what: match kind {
                "bearing" => Anim::Bearing,
                "pulley" => Anim::Pulley,
                "bogey" => Anim::Bogey,
                _ => Anim::Deployer,
            },
            at: a.pos("at")?,
            by: a.num("by", None)?,
            ticks: a.ticks(Some(0))?,
        },
        "value" => Op::Animate {
            what: match a.str("key")?.as_str() {
                "Angle" => Anim::Spring,
                "TargetAngle" => Anim::Wheel,
                "Needle" => Anim::Needle,
                k => return Err(format!("unknown value {k}")),
            },
            at: a.pos("at")?,
            by: a.num("by", None)?,
            ticks: a.ticks(Some(0))?,
        },
        "height" => Op::Height { at: a.pos("at")?, a: a.num("a", None)?, b: a.num("b", None)?, ticks: a.ticks(Some(0))?, ease: a.ease()?, radial: a.flag("radial", false)? },
        "tilt" => Op::Tilt { link: a.link("link")?, at: a.pos("at")?, ticks: a.ticks(None)?, direct: a.flag("direct", false)?, back: a.flag("back", false)? },
        "propeller" => Op::Propeller { run: a.link("as")?, at: a.pos("at")?, link: a.link("link")?, side: a.dir("side")?, rpm: a.num("rpm", None)?, sails: a.num("sails", None)? },
        "spin" => {
            let run = a.link("run")?;
            let what = if let Some(v) = a.opt("air") {
                let Value::Object(m) = v else { return Err("air must be an object".into()) };
                Spin::Air(if m.is_empty() { None } else { Some(Args(m).air()?) })
            } else if let Some(l) = a.opt_link("add")? {
                Spin::Add(l)
            } else if let Some(v) = a.opt_num("rpm")? {
                Spin::Rate(v)
            } else {
                Spin::Stop(a.num("stop", None)?)
            };
            Op::Spin { run, what }
        }
        "air" => Op::Air { run: a.link("as")?, side: a.dir("side")?, ticks: a.ticks(None)?, air: a.air()? },
        "end" => Op::End(a.link("run")?),
        "borehead" => Op::Borehead {
            run: a.link("as")?,
            at: a.pos("at")?,
            link: a.link("link")?,
            axis: ["x", "y", "z"].iter().position(|n| a.0.get("axis").is_some_and(|v| v == n)).and_then(|i| a.opt("axis").map(|_| i)).ok_or("axis must be x, y or z")?,
            rpm: a.num("rpm", None)?,
        },
        "borehead_stop" => Op::BoreheadStop { run: a.link("run")?, at: a.pos("at")?, now: a.flag("now", false)? },
        "rope" => Op::Rope { link: a.link("as")?, a: a.vec("a")?, b: a.vec("b")?, length: a.num("length", None)?, sag: a.num("sag", Some(0.0))?, floor: a.num("floor", Some(f32::MIN))? },
        "rope_to" => Op::RopeTo {
            link: a.link("link")?,
            to: Strand { a: a.opt_vec("a")?, b: a.opt_vec("b")?, length: a.opt_num("length")?, sag: a.opt_num("sag")? },
            ticks: a.ticks(None)?,
            ease: a.ease()?,
        },
        "flutter" => Op::Flutter { link: a.link("link")?, speed: a.opt_num("speed")?, ticks: a.ticks(Some(0))? },
        "perch" => Op::Perch { link: a.link("link")?, on: a.link("on")?, at: a.vec("at")?, ticks: a.ticks(None)? },
        "flow" => Op::Flow(a.pos("at")?),
        "flap" => Op::Flap { at: a.pos("at")?, out: a.flag("out", true)? },
        "arm" => {
            let phase = a.str("phase")?;
            if !matches!(phase.as_str(), "search_inputs" | "move_to_input" | "search_outputs" | "move_to_output" | "dancing") {
                return Err(format!("unknown arm phase {phase}"));
            }
            Op::Arm { at: a.pos("at")?, phase, item: a.stack("item")?, target: a.num("target", Some(-1.0))? as i32 }
        }
        "data" => Op::Data {
            cells: a.cells()?,
            set: match a.need("set")? {
                Value::Object(m) => m,
                _ => return Err("set must be an object".into()),
            },
        },
        "connect" => Op::Connect { a: a.pos("a")?, b: a.pos("b")? },
        "board" => Op::Board { at: a.pos("at")?, line: a.num("line", Some(0.0))? as usize, text: a.opt("text"), dye: a.opt_str("dye")? },
        "machine" => Op::Machine { at: a.pos("at")?, call: a.str("call")?, args: std::mem::take(&mut a.0) },
        "put" => Op::Put { at: a.pos("at")?, side: a.dir("side")?, item: a.stack("item")?, link: a.opt_link("as")? },
        "take" => Op::Take(a.pos("at")?),
        "stall" => Op::Stall { link: a.link("link")?, on: a.flag("on", true)? },
        "swap" => Op::Swap { who: a.who()?, item: a.stack("item")? },
        "entity" => Op::Entity {
            kind: vanilla(a.str("type")?),
            at: a.vec("at")?,
            motion: a.opt_vec("motion")?.unwrap_or_default(),
            yaw: a.num("yaw", Some(0.0))?,
            color: a.opt_str("color")?,
            item: a.opt_stack("item")?,
            link: a.opt_link("as")?,
        },
        "push" => Op::Push { link: a.link("link")?, motion: a.vec("motion")? },
        "shear" => Op::Shear { link: a.link("link")?, on: a.flag("on", true)? },
        "remove" => Op::Remove(a.who()?),
        "parrot" => {
            let on = if a.0.contains_key("on") { Some(a.pos("on")?) } else { None };
            Op::Parrot { at: a.vec("at")?, pose: a.pose(on)?, on, wrench: a.flag("wrench", false)?, ticks: a.ticks(Some(10))?, link: a.link("as")? }
        }
        "pose" => {
            let on = if a.0.contains_key("on") { Some(a.pos("on")?) } else { None };
            Op::SetPose { link: a.link("link")?, pose: a.pose(on)? }
        }
        "conductor" => Op::Conductor { link: a.link("link")?, on: a.flag("on", true)? },
        "look" => Op::Look(a.vec("at")?),
        "cart" => Op::Cart { at: a.vec("at")?, yaw: a.num("yaw", Some(0.0))?, kind: a.opt_str("kind")?.unwrap_or_default(), link: a.link("as")? },
        "text" => {
            let shared = a.opt_str("shared")?;
            let outline = if a.0.contains_key("outline") { Some(a.cells_of("outline")?) } else { None };
            Op::Text {
                ticks: a.ticks(None)?,
                text: Text {
                    shared: shared.is_some(),
                    key: match shared {
                        Some(s) => s,
                        None => a.str("text")?,
                    },
                    args: match a.opt("args") {
                        None => vec![],
                        Some(Value::Array(l)) => l,
                        _ => return Err("args must be a list".into()),
                    },
                    at: a.opt_vec("at")?,
                    y: a.num("y", Some(0.0))?,
                    color: a.color("white")?,
                    near: a.flag("near", false)?,
                    bare: a.flag("bare", false)?,
                    outline,
                },
            }
        }
        "input" => {
            let side = a.str("side")?;
            if !matches!(side.as_str(), "up" | "down" | "left" | "right") {
                return Err(format!("unknown side {side}"));
            }
            Op::Input {
                ticks: a.ticks(None)?,
                input: Input { at: a.vec("at")?, side, item: a.opt_stack("item")?, mouse: a.opt_str("mouse")?, icon: a.opt_str("icon")?, hold: a.opt_str("hold")?, key: a.opt_str("key")? },
            }
        }
        "box" => Op::Box { color: a.color("white")?, slot: a.str("slot")?, lo: a.vec("lo")?, hi: a.vec("hi")?, ticks: a.ticks(None)?, follow: a.opt_link("link")?.map(|l| Ok::<_, String>((l, a.num("lag", Some(1.0))?))).transpose()? },
        "stretch" => Op::Stretch { color: a.color("white")?, slot: a.str("slot")?, a: a.pair("a")?, b: a.pair("b")?, width: a.num("width", None)?, ticks: a.ticks(None)?, hold: a.num("hold", None)? as u32, ease: a.ease()? },
        "wind" => Op::Wind { color: a.color("white")?, slot: a.str("slot")?, lo: a.vec("lo")?, hi: a.vec("hi")?, dir: a.vec("dir")?, width: a.num("width", None)?, ticks: a.ticks(None)?, hold: a.num("hold", None)? as u32 },
        "airflow" => Op::Airflow {
            color: a.color("white")?,
            lo: a.vec("lo")?,
            hi: a.vec("hi")?,
            side: a.dir("side")?,
            speed: a.num("speed", None)?,
            spacing: a.num("spacing", None)?,
            ticks: a.ticks(None)?,
            start: a.flag("start", true)?,
            stop: a.flag("stop", false)?,
        },
        "crumble" => Op::Crumble { lo: a.vec("lo")?, hi: a.vec("hi")?, state: a.str("state")? },
        "outline" => Op::Outline { color: a.color("white")?, slot: a.str("slot")?, cells: a.cells()?, ticks: a.ticks(None)? },
        "line" => Op::Line { color: a.color("white")?, a: a.vec("a")?, b: a.vec("b")?, ticks: a.ticks(None)?, big: a.flag("big", false)? },
        "value_box" => Op::ValueBox { at: a.vec("at")?, size: a.vec("size")?, ticks: a.ticks(None)? },
        "dust" => Op::Dust { at: a.pos("at")?, color: a.color("ff0000")?, n: a.num("n", Some(10.0))? },
        "particles" => Op::Particles {
            at: a.vec("at")?,
            kind: match a.need("kind")? {
                Value::Object(m) => m,
                _ => return Err("kind must be an object".into()),
            },
            motion: a.opt_vec("motion")?.unwrap_or_default(),
            jitter: a.num("jitter", Some(0.0))?,
            spread: match a.0.get("spread") {
                Some(Value::Number(_)) => a.num("spread", None)?,
                _ => f32::from(a.flag("spread", false)? as u8),
            },
            n: a.num("n", Some(1.0))?,
            ticks: a.ticks(Some(1))?,
            polish: a.flag("polish", false)?,
        },
        "glue" => Op::Glue { at: a.pos("at")?, side: a.dir("side")?, full: a.flag("full", false)? },
        "rotation" => Op::Rotation { at: a.pos("at")?, direction: a.flag("direction", false)? },
        _ => return Err(format!("unknown step {kind}")),
    })
}

impl Script {
    /// `ns` — пространство имён файла: по умолчанию из него берутся и переводы.
    pub fn parse(text: &str, ns: &str) -> Result<Self, String> {
        let Value::Object(root) = serde_json::from_str::<Value>(text).map_err(|e| e.to_string())? else { return Err("a scene must be an object".into()) };
        let mut root = Args(root);
        let Value::Array(raw) = root.need("steps")? else { return Err("steps must be a list".into()) };
        let template = root.opt_str("template")?.unwrap_or_default();
        let (mut size, mut blocks) = ([0; 3], vec![]);
        if template.is_empty() {
            size = root.pos("size")?;
            if size.iter().any(|n| !(1..=64).contains(n)) {
                return Err("size must be 1 to 64 on each side".into());
            }
            let Value::Array(list) = root.need("blocks")? else { return Err("blocks must be a list".into()) };
            for (i, b) in list.into_iter().enumerate() {
                let fail = |e: String| format!("block {i}: {e}");
                let Value::Object(b) = b else { return Err(fail("must be an object".into())) };
                let mut b = Args(b);
                let at = b.cells().map_err(fail)?;
                if at.0.iter().any(|(lo, hi)| (0..3).any(|i| lo[i] < 0 || hi[i] >= size[i])) {
                    return Err(fail("outside of size".into()));
                }
                blocks.push((at, b.str("state").map_err(fail)?));
                if let Some(k) = b.0.keys().next() {
                    return Err(fail(format!("unknown key {k}")));
                }
            }
        }
        let lang = root.opt_str("lang")?.unwrap_or_else(|| template.split_once(':').map_or(ns, |t| t.0).to_owned());
        let plate = root.pos("plate")?;
        if !(1..=64).contains(&plate[2]) {
            return Err("plate size must be 1 to 64".into());
        }
        let mut out = Self {
            id: root.str("id")?,
            lang,
            template,
            size,
            blocks,
            plate,
            scale: root.num("scale", Some(1.0))?,
            y: root.num("y", Some(0.0))?,
            shadow: root.flag("shadow", true)?,
            steps: vec![],
            total: 0,
            keyframes: vec![],
        };
        if let Some(k) = root.0.keys().next() {
            return Err(format!("unknown key {k}"));
        }
        let mut time = 0u32;
        let mut counting = true;
        for (i, step) in raw.into_iter().enumerate() {
            let fail = |e: String| format!("step {i}: {e}");
            let Value::Object(m) = step else { return Err(fail("must be an object".into())) };
            let mut a = Args(m);
            let kind = a.str("do").map_err(fail)?;
            let o = op(&kind, &mut a).map_err(|e| fail(format!("{kind}: {e}")))?;
            if let Some(k) = a.0.keys().next() {
                return Err(fail(format!("{kind}: unknown key {k}")));
            }
            out.steps.push((time, o.clone()));
            match o {
                Op::Wait(n) => {
                    time += n.max(1);
                    if counting {
                        out.total += n;
                    }
                }
                Op::Finish => counting = false,
                Op::Keyframe { late } if counting => out.keyframes.push(out.total + if late { 6 } else { 0 }),
                _ => {}
            }
        }
        Ok(out)
    }
}
