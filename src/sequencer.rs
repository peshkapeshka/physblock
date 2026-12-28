//! Create (MIT) — SequencedGearshiftBlock, SequencedGearshiftBlockEntity (SequenceContext),
//! Instruction, SequencerInstructions, InstructionSpeedModifiers, OnIsPoweredResult,
//! ConfigureSequencedGearshiftPacket, KineticBlockEntity, LinearActuatorBlockEntity,
//! GantryCarriageBlockEntity, MechanicalBearingBlockEntity, IWrenchable.
use super::*;
use crate::kinetics::{Kind, Net, Node, Split, block_of, prop};
use mod_api::{Compound, Tag};
use std::collections::HashMap;

pub(crate) const BLOCK: &str = "create:sequenced_gearshift";
const KEY: &str = "PbSequencer";
static BLOCK_KEY: OnceLock<mod_api::BlockKey> = OnceLock::new();

pub(crate) fn register(r: &mut dyn Registrar) {
    let _ = BLOCK_KEY.set(r.block_key(BLOCK));
}

pub(crate) fn takes(state: &str, held: &str, face: IVec3) -> bool {
    if block_of(state) != BLOCK || held == "create:wrench" {
        return false;
    }
    let kinetic = create::KINETIC_BLOCKS.contains(&held) || held == "create:vertical_gearbox";
    !(kinetic && kinetics::parse(state).is_some_and(|n| kinetics::port(&n, face)))
}

pub(crate) fn wrench(s: &str, face: usize) -> String {
    let x = prop(s, "axis") == Some("x");
    if face == 1 {
        plotsrv::with_prop(s, "axis", if x { "z" } else { "x" })
    } else if x != (face == 0) {
        plotsrv::with_prop(
            s,
            "vertical",
            if prop(s, "vertical") == Some("true") {
                "false"
            } else {
                "true"
            },
        )
    } else {
        s.to_owned()
    }
}

pub(crate) fn indicator(s: &str) -> i32 {
    prop(s, "state").and_then(|v| v.parse().ok()).unwrap_or(0)
}

pub(crate) fn schedule(level: &mut dyn mod_api::LevelTicksHost, e: &mod_api::NeighborChangedEvent) {
    if level
        .state_string(e.state)
        .is_some_and(|s| block_of(&s) == BLOCK)
        && let Some(k) = BLOCK_KEY.get()
    {
        level.schedule_block_tick([e.pos.x, e.pos.y, e.pos.z], *k, 1);
    }
}

type PerLevel<T> = LazyLock<Mutex<HashMap<String, HashMap<IVec3, T>>>>;
static SIGNALS: PerLevel<bool> = LazyLock::new(Default::default);
pub(crate) fn signal(
    level: &dyn mod_api::LevelWriteHost,
    e: &mod_api::TickBlockEvent,
) -> mod_api::Flow {
    if !level
        .state_string(e.state)
        .is_some_and(|s| block_of(&s) == BLOCK)
    {
        return mod_api::Flow::Continue;
    }
    let pos = IVec3::new(e.pos.x, e.pos.y, e.pos.z);
    let powered = level.has_neighbor_signal(pos.to_array());
    SIGNALS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .entry(e.dimension.key().id().to_owned())
        .or_default()
        .insert(pos, powered);
    mod_api::Flow::Cancel
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Op {
    Angle,
    Distance,
    Delay,
    Await,
    End,
    /// Крутить до следующего импульса; с этой строки — шаги, которые разрешает `api::sequencer`.
    Sustain,
    /// Крутить заданное время.
    Time,
    /// Сначала.
    Loop,
}
use Op::*;

pub(crate) const OPS: [Op; 8] = [Angle, Distance, Delay, Await, End, Sustain, Time, Loop];
const TYPES: [&str; 8] = ["TURN_ANGLE", "TURN_DISTANCE", "DELAY", "AWAIT", "END", "TURN_AWAIT", "TURN_TIME", "LOOP"];

static EXTRA: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
pub(crate) fn allow(op: Op) {
    EXTRA.fetch_or(1 << op as u8, std::sync::atomic::Ordering::Relaxed);
}
/// Шаги в списке окна.
pub(crate) fn available() -> Vec<Op> {
    let extra = EXTRA.load(std::sync::atomic::Ordering::Relaxed);
    OPS.into_iter().filter(|o| *o as u8 <= End as u8 || extra & (1 << *o as u8) != 0).collect()
}
const MODIFIERS: [&str; 4] = ["FORWARD_FAST", "FORWARD", "BACK", "BACK_FAST"];
pub(crate) const SPEEDS: [i32; 4] = [2, 1, -1, -2];

impl Op {
    pub(crate) fn maximum(self) -> i32 {
        [360, 128, 600, -1, -1, -1, 600, -1][self as usize]
    }
    /// Крутит ли выход: у таких шагов есть скорость.
    pub(crate) fn moves(self) -> bool {
        matches!(self, Angle | Distance | Sustain | Time)
    }
    /// Отмеряет ли шаг ход механизмов.
    fn measures(self) -> bool {
        matches!(self, Angle | Distance)
    }
    /// Последний ли шаг программы.
    pub(crate) fn ends(self) -> bool {
        matches!(self, End | Loop)
    }
    pub(crate) fn instruction(self) -> Instruction {
        Instruction {
            op: self,
            speed: 1,
            value: [90, 5, 10, -1, 1, -1, 10, -1][self as usize],
        }
    }
    fn progress(self, rpm: f32) -> f32 {
        match self {
            Angle => rpm * 360. / 60. / 20.,
            Distance => rpm / 512.,
            Delay | Time => 1.,
            _ => 0.,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Instruction {
    pub op: Op,
    pub speed: usize,
    pub value: i32,
}

impl Instruction {
    fn modifier(self) -> i32 {
        if self.op.moves() {
            SPEEDS[self.speed]
        } else {
            0
        }
    }
    fn duration(self, progress: f32, rpm: f32) -> i32 {
        let target = self.value as f32 - progress;
        match self.op {
            Angle | Distance => ((target as f64
                / self.op.progress((rpm * self.modifier() as f32).abs()) as f64)
                .ceil() as i32)
                .saturating_add(2),
            Delay | Time => target as i32,
            Await | Sustain => -1,
            End | Loop => 0,
        }
    }
    fn tag(self) -> Tag {
        let mut c = Compound::new();
        c.insert("Type".into(), Tag::String(TYPES[self.op as usize].into()));
        c.insert("Modifier".into(), Tag::String(MODIFIERS[self.speed].into()));
        c.insert("Value".into(), Tag::Int(self.value));
        Tag::Compound(c)
    }
    fn read(t: &Tag) -> Option<Self> {
        let Tag::Compound(c) = t else {
            return None;
        };
        let index = |k: &str, names: &[&str]| {
            let Tag::String(v) = c.get(&k.into())? else {
                return None;
            };
            names.iter().position(|&n| n == v.to_string_lossy())
        };
        let op = OPS[index("Type", &TYPES)?];
        let speed = index("Modifier", &MODIFIERS)?;
        let Tag::Int(value) = c.get(&"Value".into())? else {
            return None;
        };
        Self::checked(op, speed, *value)
    }
    fn checked(op: Op, speed: usize, value: i32) -> Option<Self> {
        if speed >= 4 || op.maximum() > 0 && !(1..=op.maximum()).contains(&value) {
            return None;
        }
        Some(Self { op, speed, value })
    }
}

pub(crate) fn encode(program: &[Instruction]) -> String {
    program
        .iter()
        .map(|i| format!("{},{},{}", i.op as usize, i.speed, i.value))
        .collect::<Vec<_>>()
        .join("|")
}
fn decode(s: &str) -> Option<Vec<Instruction>> {
    if s.len() > 80 {
        return None;
    }
    let mut out = vec![];
    for row in s.split('|') {
        let mut f = row.split(',');
        let op = *OPS.get(f.next()?.parse::<usize>().ok()?).filter(|o| available().contains(o))?;
        let i = Instruction::checked(op, f.next()?.parse().ok()?, f.next()?.parse().ok()?)?;
        if f.next().is_some()
            || out.len() >= 5
            || out.last().is_some_and(|i: &Instruction| i.op.ends())
        {
            return None;
        }
        out.push(i);
    }
    (out.len() == 5 || out.last()?.op.ends()).then_some(out)
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Sequence {
    pub program: Vec<Instruction>,
    index: i32,
    timer: i32,
    duration: i32,
    progress: f32,
    previous: bool,
    rpm: f32,
    // Остаток на выходе, отдельно от InstructionProgress (в Create он на входе).
    remaining: f64,
}
impl Default for Sequence {
    fn default() -> Self {
        Self {
            program: vec![Angle.instruction(), End.instruction()],
            index: -1,
            timer: 0,
            duration: -1,
            progress: 0.,
            previous: false,
            rpm: 0.,
            remaining: 0.,
        }
    }
}

impl Sequence {
    pub(crate) fn read(nbt: &Compound) -> Self {
        let Some(Tag::Compound(c)) = nbt.get(&KEY.into()) else {
            return Self::default();
        };
        let Some(Tag::List(l)) = c.get(&"Instructions".into()) else {
            return Self::default();
        };
        let Some(program) = l
            .iter()
            .take(5)
            .map(Instruction::read)
            .collect::<Option<Vec<_>>>()
        else {
            return Self::default();
        };
        if program.is_empty() {
            return Self::default();
        }
        let int = |k: &str, d| match c.get(&k.into()) {
            Some(Tag::Int(v)) => *v,
            _ => d,
        };
        let float = |k: &str| match c.get(&k.into()) {
            Some(Tag::Float(v)) => f32::from_bits(*v),
            _ => 0.,
        };
        let remaining = match c.get(&"Remaining".into()) {
            Some(Tag::Double(v)) => f64::from_bits(*v),
            _ => 0.,
        };
        Self {
            program,
            index: int("InstructionIndex", -1),
            timer: int("Timer", 0),
            duration: int("InstructionDuration", -1),
            progress: float("InstructionProgress"),
            previous: int("PrevPowered", 0) != 0,
            rpm: float("Speed"),
            remaining,
        }
    }
    fn data(&self) -> Compound {
        let mut c = Compound::new();
        c.insert(
            "Instructions".into(),
            Tag::List(self.program.iter().map(|i| i.tag()).collect()),
        );
        c.insert("InstructionIndex".into(), Tag::Int(self.index));
        c.insert(
            "InstructionProgress".into(),
            Tag::Float(self.progress.to_bits()),
        );
        c.insert("InstructionDuration".into(), Tag::Int(self.duration));
        c.insert("Timer".into(), Tag::Int(self.timer));
        c.insert("PrevPowered".into(), Tag::Int(self.previous as i32));
        c.insert("Speed".into(), Tag::Float(self.rpm.to_bits()));
        c.insert("Remaining".into(), Tag::Double(self.remaining.to_bits()));
        let mut out = Compound::new();
        out.insert(KEY.into(), Tag::Compound(c));
        out
    }
    fn current(&self) -> Option<Instruction> {
        self.program.get(self.index as usize).copied()
    }
    fn modifier(&self) -> i32 {
        self.current().map_or(0, Instruction::modifier)
    }
    fn run(&mut self, mut index: i32, powered: bool, state: &mut i32) {
        if self.program.get(index as usize).is_some_and(|i| i.op == Loop) {
            index = if index == 0 { -1 } else { 0 };
        }
        self.progress = 0.;
        self.timer = 0;
        self.index = index;
        if let Some(i) = self.current().filter(|i| i.op != End) {
            self.duration = i.duration(0., self.rpm);
            self.remaining = i.value as f64;
            *state = index + 1;
        } else {
            self.index = -1;
            self.duration = -1;
            self.remaining = 0.;
            if !powered {
                *state = 0;
            }
        }
    }
    fn step(&mut self, rpm: f32, signal: Option<bool>, powered: bool, state: &mut i32) {
        let changed = self.rpm.abs() != rpm.abs();
        self.rpm = rpm;
        if let Some(i) = self.current() {
            if rpm == 0. {
                self.run(-1, powered, state);
            } else if changed {
                self.duration = i.duration(self.progress, rpm);
                self.timer = 0;
            }
        }
        if let Some(p) = signal {
            let running = *state != 0;
            if p && !self.previous && self.current().is_some_and(|i| matches!(i.op, Await | Sustain)) {
                self.run(self.index + 1, powered, state);
            }
            self.previous = p;
            if self.index == -1 && p != running {
                // Сигнал считан в запланированном тике блока. К расчёту сети
                // однотиковый импульс уже может закончиться.
                if !p {
                    *state = 0;
                } else if rpm != 0. {
                    self.run(0, powered, state);
                }
            }
        }
        let Some(i) = self.current() else { return };
        if self.duration < 0 {
            return;
        }
        if self.timer < self.duration {
            self.timer += 1;
            self.progress += i.op.progress(rpm);
        } else {
            self.run(self.index + 1, powered, state);
        }
    }
}

pub(crate) fn update_tag(nbt: &Compound) -> Option<Compound> {
    let mut c = Compound::new();
    c.insert(KEY.into(), nbt.get(&KEY.into())?.clone());
    Some(c)
}
pub(crate) fn client_modifier(nbt: &Compound) -> f32 {
    Sequence::read(nbt).modifier() as f32
}

fn save(
    host: &mut dyn ServerHost,
    level: LevelRef,
    dim: &str,
    pos: IVec3,
    s: &str,
    state: i32,
    seq: &Sequence,
    sync: bool,
) {
    if indicator(s) != state {
        create::set_state_pub(
            host,
            dim,
            pos.to_array(),
            &plotsrv::with_prop(s, "state", &state.to_string()),
        );
    }
    if let Some(be) = host.block_entity(level, pos.to_array()) {
        let _ = be.merge_data(host, seq.data());
        if sync {
            host.block_entity_sync(pos.to_array());
        }
    }
}

pub(crate) fn configure(
    host: &mut dyn ServerHost,
    level: LevelRef,
    dim: &str,
    pos: IVec3,
    msg: &str,
) {
    let s = transport::state_at(host, level, pos);
    if block_of(&s) != BLOCK {
        return;
    }
    let Some(program) = decode(msg) else { return };
    let Some(be) = host.block_entity(level, pos.to_array()) else {
        return;
    };
    let mut seq = Sequence::read(&be.data(host).unwrap_or_default());
    let mut state = indicator(&s);
    seq.run(
        -1,
        level.has_neighbor_signal(host, pos.to_array()),
        &mut state,
    );
    seq.program = program;
    save(host, level, dim, pos, &s, state, &seq, true);
}

pub(crate) fn prepare(
    host: &dyn ServerHost,
    level: LevelRef,
    nodes: &mut HashMap<IVec3, Node>,
) -> HashMap<IVec3, Sequence> {
    let mut all = HashMap::new();
    for (&p, n) in nodes {
        if n.kind != Kind::Split(Split::Sequenced) {
            continue;
        }
        let Some(be) = host.block_entity(level, p.to_array()) else {
            continue;
        };
        let seq = Sequence::read(&be.data(host).unwrap_or_default());
        n.rpm = seq.modifier();
        all.insert(p, seq);
    }
    all
}

static LIMITS: PerLevel<(Op, f64)> = LazyLock::new(Default::default);
pub(crate) fn clear() {
    LIMITS.lock().unwrap_or_else(|e| e.into_inner()).clear();
    SIGNALS.lock().unwrap_or_else(|e| e.into_inner()).clear();
}

// Входная скорость определена решателем сети. Изменение множителя вступает в силу
// в этом же тике, до срабатывания машин и расчёта нагрузки.
pub(crate) fn step(
    host: &mut dyn ServerHost,
    level: LevelRef,
    dim: &str,
    nodes: &mut HashMap<IVec3, Node>,
    speeds: &HashMap<IVec3, f64>,
    all: &mut HashMap<IVec3, Sequence>,
) -> bool {
    let signals = SIGNALS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(dim)
        .unwrap_or_default();
    let mut changed = false;
    for (&p, seq) in all {
        let s = transport::state_at(host, level, p);
        if block_of(&s) != BLOCK {
            continue;
        }
        let mut state = indicator(&s);
        let old = seq.clone();
        let rpm = speeds.get(&p).copied().unwrap_or(0.) as f32;
        let powered = level.has_neighbor_signal(host, p.to_array());
        seq.step(rpm, signals.get(&p).copied(), powered, &mut state);
        if old.modifier() != seq.modifier() {
            changed = true;
            nodes.get_mut(&p).unwrap().rpm = seq.modifier();
        }
        if old != *seq || indicator(&s) != state {
            // Два запасных тика не должны двигать механизмы дальше цели.
            let mut next = seq.clone();
            if let Some(i) = seq.current().filter(|i| i.op.measures()) {
                let advance = i.op.progress((rpm * i.modifier() as f32).abs());
                next.remaining = (seq.remaining - advance as f64).max(0.);
            }
            save(
                host,
                level,
                dim,
                p,
                &s,
                state,
                &next,
                old.index != seq.index || old.rpm != seq.rpm,
            );
        }
    }
    changed
}

// Контекст проходит только по ведомой ветви и останавливается на следующей
// последовательной передаче. Множитель сети масштабирует и скорость, и цель.
pub(crate) fn propagate(dim: &str, nets: &[Net], all: &HashMap<IVec3, Sequence>) {
    let mut limits = HashMap::new();
    for net in nets {
        for (&p, source) in &net.sequences {
            let Some(seq) = all.get(source) else {
                continue;
            };
            let Some(i) = seq.current().filter(|i| i.op.measures()) else {
                continue;
            };
            let rpm = net.cells[source] * i.modifier() as f64;
            if rpm != 0. {
                limits.insert(p, (i.op, seq.remaining * (net.cells[&p] / rpm).abs()));
            }
        }
    }
    let mut map = LIMITS.lock().unwrap_or_else(|e| e.into_inner());
    if limits.is_empty() {
        map.remove(dim);
    } else {
        map.insert(dim.to_owned(), limits);
    }
}
fn limit(dim: &str, p: IVec3, rpm: f64, op: Op, per_tick: f64) -> f64 {
    let map = LIMITS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(&(mode, left)) = map.get(dim).and_then(|m| m.get(&p))
        && mode == op
    {
        let max = left / per_tick;
        return rpm.clamp(-max, max);
    }
    rpm
}
pub(crate) fn limit_distance(dim: &str, p: IVec3, rpm: f64) -> f64 {
    limit(dim, p, rpm, Distance, 1. / 512.)
}
pub(crate) fn limit_angle(dim: &str, p: IVec3, rpm: f64) -> f64 {
    limit(dim, p, rpm, Angle, 0.3)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn program_and_current_step_survive_reload() {
        let mut seq = Sequence::default();
        let mut state = 0;
        seq.step(16., Some(true), true, &mut state);
        assert_eq!(
            (state, seq.duration, seq.timer, seq.modifier()),
            (1, 21, 1, 1)
        );
        let mut reloaded = Sequence::read(&seq.data());
        assert_eq!(seq, reloaded);
        for _ in 1..21 {
            reloaded.step(16., None, true, &mut state);
        }
        assert_eq!(reloaded.index, 0);
        reloaded.step(16., None, true, &mut state);
        assert_eq!((state, reloaded.index, reloaded.modifier()), (1, -1, 0));
        reloaded.step(16., Some(true), true, &mut state);
        assert_eq!(reloaded.index, -1);
        reloaded.step(16., Some(false), false, &mut state);
        assert_eq!(state, 0);
        reloaded.step(16., Some(true), true, &mut state);
        reloaded.step(0., None, false, &mut state);
        assert_eq!((state, reloaded.index), (0, -1));
    }
    #[test]
    fn short_pulse_starts_even_if_low_by_network_tick() {
        let mut s = Sequence::default();
        let mut state = 0;
        s.step(32., Some(true), false, &mut state);
        s.step(32., Some(false), false, &mut state);
        assert_eq!((s.index, state), (0, 1));
        for _ in 0..20 {
            s.step(32., None, false, &mut state);
        }
        assert_eq!((s.index, state), (-1, 0));
    }
    #[test]
    fn wait_requires_another_rising_edge() {
        let mut seq = Sequence {
            program: vec![
                Await.instruction(),
                Instruction {
                    op: Distance,
                    speed: 3,
                    value: 5,
                },
                End.instruction(),
            ],
            ..Sequence::default()
        };
        assert_eq!(decode(&encode(&seq.program)), Some(seq.program.clone()));
        assert!(decode("0,1,361|4,1,1").is_none());
        assert!(decode("4,1,1|4,1,1").is_none());
        let mut state = 0;
        for signal in [true, true, false, false] {
            seq.step(32., Some(signal), signal, &mut state);
            assert_eq!((state, seq.modifier(), seq.duration), (1, 0, -1));
        }
        seq.step(32., Some(true), true, &mut state);
        assert_eq!((state, seq.modifier(), seq.duration), (2, -2, 42));
        seq.step(64., Some(false), false, &mut state);
        assert_eq!((state, seq.duration, seq.timer), (2, 22, 1));
    }
    #[test]
    fn extra_steps_sustain_time_and_loop() {
        let step = |op: Op, speed, value| Instruction { op, speed, value };
        let program = vec![step(Time, 0, 3), step(Sustain, 2, -1), Loop.instruction()];
        for op in [Sustain, Time, Loop] {
            allow(op);
        }
        assert_eq!(decode(&encode(&program)), Some(program.clone()));
        let mut s = Sequence { program, ..Sequence::default() };
        let mut state = 0;
        s.step(16., Some(true), true, &mut state);
        assert_eq!((s.index, s.modifier(), s.duration), (0, 2, 3));
        for _ in 0..3 {
            s.step(16., Some(false), false, &mut state);
        }
        assert_eq!((s.index, s.modifier(), s.duration, state), (1, -1, -1, 2));
        for _ in 0..50 {
            s.step(16., None, false, &mut state);
        }
        assert_eq!(s.index, 1);
        s.step(16., Some(true), true, &mut state);
        assert_eq!((s.index, state), (0, 1), "после последнего шага программа идёт сначала");
        // Программа из одного повтора ничего не делает.
        let mut s = Sequence { program: vec![Loop.instruction()], ..Sequence::default() };
        s.step(16., Some(true), true, &mut state);
        assert_eq!(s.index, -1);
    }
    #[test]
    fn split_transmits_in_both_directions_and_only_limits_the_output() {
        let seq = "create:sequenced_gearshift[axis=x,state=1,vertical=false]";
        let mut n = kinetics::parse(seq).unwrap();
        assert_eq!(n.axis, 0);
        assert!(takes(seq, "minecraft:stone", IVec3::X));
        assert!(!takes(seq, "create:shaft", IVec3::X));
        assert!(takes(seq, "create:shaft", IVec3::Y));
        assert_eq!(kinetics::parse(&wrench(seq, 2)).unwrap().axis, 1);
        assert_eq!(kinetics::parse(&wrench(seq, 1)).unwrap().axis, 2);
        for sign in [-1, 1] {
            let input = IVec3::X * sign;
            let mut nodes = HashMap::from([
                (-input, kinetics::parse("create:shaft[axis=x]").unwrap()),
                (
                    input,
                    kinetics::parse(if sign > 0 {
                        "create:creative_motor[facing=west,rpm=p16]"
                    } else {
                        "create:creative_motor[facing=east,rpm=p16]"
                    })
                    .unwrap(),
                ),
            ]);
            for factor in [0, 2, 1, -1, -2] {
                n.rpm = factor;
                nodes.insert(IVec3::ZERO, n);
                let (speeds, nets) = kinetics::solve_nets(&nodes);
                assert_eq!(speeds[&IVec3::ZERO], (-sign * 16) as f64);
                let rpm = (-sign * 16 * factor) as f64;
                assert_eq!(speeds.get(&-input).copied().unwrap_or(0.), rpm);
                if factor == 0 {
                    continue;
                }
                assert_eq!(nets[0].sequences[&-input], IVec3::ZERO);
                assert_eq!(nets[0].sequences.len(), 1);
                let mut s = Sequence::default();
                s.index = 0;
                s.program[0].speed = SPEEDS.iter().position(|v| *v == factor).unwrap();
                s.remaining = 1.5;
                propagate("test:sequencer", &nets, &HashMap::from([(IVec3::ZERO, s)]));
                assert_eq!(
                    limit_angle("test:sequencer", -input, rpm),
                    rpm.signum() * 5.
                );
                assert_eq!(limit_distance("test:sequencer", -input, rpm), rpm);
            }
        }
    }
}
