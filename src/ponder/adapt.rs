//! Данные сцен Ponder в наш формат. Схемы хранят блоки так, как их записал Create 6.0.10
//! (`*BlockEntity.write`), а рендеры мода ждут свои ключи (`Pb…`). Здесь же команды сцены
//! (`PonderWorldInstructions`, `CreateSceneBuilder.WorldInstructions`, MIT) становятся
//! состоянием машины на нужный тик. Всё считается заново из сцены, без памяти между кадрами.
use super::script::{Anim, P, Stack, dir};
use super::show::{self, Frame};
use super::stage::{Call, Cell, Stage, ivec, number, with};

use crate::kinetics::{block_of, prop};
use mod_api::{ClientHost, Compound, ItemStack, Tag, serde_json::Value};
use rapier3d_f64::glamx::IVec3;
use std::borrow::Cow;
use std::collections::BTreeMap;

/// Тик мира, с которого идёт время сцены: моменты в данных блоков не бывают отрицательными.
pub const BASE: i64 = 100_000;

/// Блоки, которые Minecraft переименовал после 1.21.1.
pub fn renamed(state: &str) -> Cow<'_, str> {
    for (old, new) in [("minecraft:grass", "minecraft:short_grass"), ("minecraft:chain", "minecraft:iron_chain")] {
        if block_of(state) == old {
            return Cow::Owned(state.replacen(old, new, 1));
        }
    }
    Cow::Borrowed(state)
}
/// Состояние как в схеме: недостающие свойства игра дополнит сама.
pub fn state_nbt(state: &str) -> Compound {
    let mut c = Compound::new();
    put(&mut c, "Name", text(block_of(state)));
    if let Some((_, body)) = state.trim_end_matches(']').split_once('[') {
        let mut p = Compound::new();
        for (k, v) in body.split(',').filter_map(|kv| kv.split_once('=')) {
            put(&mut p, k, text(v));
        }
        put(&mut c, "Properties", Tag::Compound(p));
    }
    c
}

// ───────────────────────── помощники ─────────────────────────

fn put(c: &mut Compound, k: &str, v: Tag) {
    c.insert(k.into(), v);
}
fn text(s: &str) -> Tag {
    Tag::String(s.into())
}
fn float(v: f32) -> Tag {
    Tag::Float(v.to_bits())
}
fn flag(v: bool) -> Tag {
    Tag::Byte(v as i8)
}
fn sub<'a>(c: &'a Compound, k: &str) -> Option<&'a Compound> {
    match c.get(&k.into()) {
        Some(Tag::Compound(c)) => Some(c),
        _ => None,
    }
}
fn list<'a>(c: &'a Compound, k: &str) -> &'a [Tag] {
    match c.get(&k.into()) {
        Some(Tag::List(l)) => l,
        _ => &[],
    }
}
fn num(c: &Compound, k: &str) -> Option<f32> {
    c.get(&k.into()).and_then(number)
}
fn int(c: &Compound, k: &str) -> i32 {
    num(c, k).unwrap_or(0.0) as i32
}
fn string(c: &Compound, k: &str) -> String {
    match c.get(&k.into()) {
        Some(Tag::String(s)) => s.to_string_lossy().to_string(),
        _ => String::new(),
    }
}
/// Точка: `{X, Y, Z}`, список или массив чисел.
fn point(t: Option<&Tag>) -> Option<IVec3> {
    match t? {
        Tag::Compound(c) => Some(IVec3::new(num(c, "X")? as i32, num(c, "Y")? as i32, num(c, "Z")? as i32)),
        Tag::IntArray(v) if v.len() == 3 => Some(IVec3::new(v[0], v[1], v[2])),
        Tag::List(l) if l.len() == 3 => Some(IVec3::new(number(&l[0])? as i32, number(&l[1])? as i32, number(&l[2])? as i32)),
        _ => None,
    }
}
fn vec3(t: Option<&Tag>) -> Option<[f64; 3]> {
    let l = match t? {
        Tag::Compound(c) => list(c, "V"),
        Tag::List(l) => l,
        _ => return None,
    };
    let v: Vec<f64> = l
        .iter()
        .filter_map(|t| match t {
            Tag::Double(b) => Some(f64::from_bits(*b)),
            t => number(t).map(f64::from),
        })
        .collect();
    v.try_into().ok()
}
/// Предмет из данных Create; пустой — None.
fn item_of(t: Option<&Tag>) -> Option<Stack> {
    let Some(Tag::Compound(c)) = t else { return None };
    let id = string(c, "id");
    if id.is_empty() || id == "minecraft:air" {
        return None;
    }
    let count = num(c, "count").or_else(|| num(c, "Count")).unwrap_or(1.0).max(1.0) as u32;
    Some(Stack { id, count, ..Stack::default() })
}
fn show_item(s: &Stack) -> Compound {
    let mut c = Compound::new();
    put(&mut c, "Id", text(&s.id));
    put(&mut c, "Count", Tag::Int(s.count.max(1) as i32));
    c
}

/// Клетка сцены, которую переводят.
struct Of<'a> {
    h: &'a dyn ClientHost,
    f: &'a Frame,
    p: P,
    cell: &'a Cell,
    /// Данные из схемы.
    was: &'a Compound,
    out: Compound,
}
impl Of<'_> {
    fn stage(&self) -> &Stage {
        &self.f.stage
    }
    fn now(&self) -> i32 {
        self.stage().time as i32
    }
    fn data(&self, k: &str) -> Option<&Value> {
        self.cell.data.get(k)
    }
    fn data_num(&self, k: &str) -> Option<f32> {
        match self.data(k)? {
            Value::Bool(b) => Some(f32::from(*b as u8)),
            v => v.as_f64().map(|v| v as f32),
        }
    }
    /// Число: правка сценария важнее схемы.
    fn num(&self, k: &str) -> Option<f32> {
        self.data_num(k).or_else(|| num(self.was, k))
    }
    /// Предмет: правка сценария важнее схемы.
    fn item(&self, k: &str) -> Option<Stack> {
        match self.data(k) {
            Some(v) => Stack::of(v).ok().filter(|s| !s.is_empty()),
            None => item_of(self.was.get(&k.into())),
        }
    }
    fn nbt_of(&self, s: &Stack) -> Option<Compound> {
        show::stack(self.h, s).and_then(|s| s.to_nbt(self.h))
    }
    fn slot(&self, c: &mut Compound, k: &str, s: Option<&Stack>) {
        let s = s.and_then(|s| show::stack(self.h, s));
        crate::filters::slot_save(self.h, c, k, s.as_ref());
    }
    fn put(&mut self, k: &str, v: Tag) {
        put(&mut self.out, k, v);
    }
    fn at(&self, p: IVec3) -> String {
        self.f.state(p.to_array()).to_owned()
    }
    fn near(&self, by: IVec3) -> Option<&Cell> {
        self.stage().cells.get(&(ivec(self.p) + by).to_array())
    }
    /// Последняя правка ключа `k` и её тик.
    fn data_at(&self, k: &str) -> Option<u32> {
        self.cell.calls.iter().rev().find_map(|(t, c)| matches!(c, Call::Data(set) if set.contains_key(k)).then_some(*t))
    }
    /// Заслонка: номер — тик взмаха (`FunnelBlockEntity.flap`, `BeltTunnelBlockEntity.flap`).
    fn flaps(&self) -> Option<(u32, bool)> {
        self.cell.calls.iter().rev().find_map(|(t, c)| match c {
            Call::Flap { out } => Some((*t, !out)),
            _ => None,
        })
    }
    /// Лежащие предметы: положенные командами `put` и ещё не взятые.
    fn lying(&self) -> Vec<(u32, P, Stack)> {
        lying(self.cell)
    }
}
fn lying(cell: &Cell) -> Vec<(u32, P, Stack)> {
    let mut out: Vec<(u32, P, Stack)> = vec![];
    for (t, c) in &cell.calls {
        match c {
            Call::Put { side, item } => out.push((*t, *side, item.clone())),
            Call::Take => out.clear(),
            _ => {}
        }
    }
    out
}

/// Положение, пока сценарий его не менял.
pub fn rest(c: &Cell, what: Anim) -> f32 {
    match what {
        Anim::Bearing => num(&c.nbt, "Angle").unwrap_or(0.0),
        Anim::Pulley => num(&c.nbt, "Offset").or_else(|| sub(&c.nbt, "Offset").and_then(|c| num(c, "Value"))).unwrap_or(0.0),
        Anim::Spring => sub(&c.nbt, "Internal").and_then(|c| num(c, "Angle")).unwrap_or(0.0),
        Anim::Wheel => num(&c.nbt, "TargetAngle").unwrap_or(0.0),
        _ => 0.0,
    }
}
/// Ручка рычага догоняет значение на пятую часть разницы за тик.
pub fn lever(c: &Cell, time: f32) -> f32 {
    let mut v = num(&c.nbt, "State").unwrap_or(0.0);
    let (mut goal, mut from) = (v, 0.0);
    for (t, call) in &c.calls {
        let Call::Data(set) = call else { continue };
        let Some(n) = set.get("State").and_then(Value::as_f64) else { continue };
        v = goal + (v - goal) * 0.8f32.powf(*t as f32 - from);
        (goal, from) = (n as f32, *t as f32);
    }
    goal + (v - goal) * 0.8f32.powf((time - from).max(0.0))
}

// ───────────────────────── состояния ─────────────────────────

/// Блок, модель которого рисует сама блок-сущность (`ENTITYBLOCK_ANIMATED`).
pub fn carried(state: &str) -> bool {
    let b = block_of(state).strip_prefix("create:").unwrap_or("");
    b.ends_with("_valve_handle")
        || matches!(
            b,
            "belt" | "cogwheel" | "large_cogwheel" | "crushing_wheel" | "flywheel" | "gantry_shaft" | "hand_crank" | "large_water_wheel" | "powered_shaft" | "shaft" | "turntable"
        )
}

/// Место блока в составном хранилище: клетка главного блока и его данные.
fn controller<'a>(stage: &'a Stage, p: P, cell: &'a Cell) -> (P, &'a Compound) {
    let at = |c: &Compound| Some((ivec(p) + point(c.get(&"Controller".into()))? - point(c.get(&"LastKnownPos".into()))?).to_array());
    match at(&cell.nbt).and_then(|q| Some((q, stage.cells.get(&q)?))) {
        Some((q, c)) if c.block() == cell.block() => (q, &*c.nbt),
        _ => (p, &*cell.nbt),
    }
}
fn set(state: String, pairs: &[(&str, &str)]) -> String {
    pairs.iter().fold(state, |s, (k, v)| if prop(&s, k).is_some() { with(&s, k, v) } else { s })
}
fn yes(v: bool) -> &'static str {
    if v { "true" } else { "false" }
}
fn rpm_name(v: i32) -> String {
    if v < 0 { format!("n{}", -v) } else { format!("p{v}") }
}

/// Состояние клетки с нашими свойствами: Create держит эти вещи в данных или в модели.
pub fn state(stage: &Stage, p: P, cell: &Cell) -> String {
    let s = cell.state.clone();
    let Some(name) = block_of(&s).strip_prefix("create:").map(str::to_owned) else { return s };
    let pos = ivec(p);
    let at = |q: IVec3| stage.cells.get(&q.to_array()).map_or_else(|| super::stage::AIR.to_owned(), |c| c.state.clone());
    let scroll = || cell.data.get("ScrollValue").and_then(Value::as_f64).map(|v| v as f32).or_else(|| num(&cell.nbt, "ScrollValue"));
    match name.as_str() {
        "fluid_tank" | "creative_fluid_tank" => {
            let (c, n) = controller(stage, p, cell);
            let w = int(n, "Size").clamp(1, 3);
            let (col, row, up) = (p[0] - c[0], p[2] - c[2], p[1] - c[1]);
            let h = int(n, "Height").max(1);
            let window = num(n, "Window").is_none_or(|v| v != 0.0);
            let shape = if window { crate::fluids::tank_shape(w, col, row) } else { "plain" };
            set(s, &[("width", &w.to_string()), ("col", &col.to_string()), ("row", &row.to_string()), ("bottom", yes(up == 0)), ("top", yes(up == h - 1)), ("shape", shape)])
        }
        "item_vault" => {
            let (c, n) = controller(stage, p, cell);
            let w = int(n, "Size").clamp(1, 3);
            let len = int(n, "Length").max(1);
            let x = prop(&s, "axis") == Some("x");
            let (along, across) = if x { (p[0] - c[0], p[2] - c[2]) } else { (p[2] - c[2], p[0] - c[0]) };
            let part = match along {
                _ if len == 1 => "single",
                0 => "start",
                n if n == len - 1 => "end",
                _ => "middle",
            };
            set(s, &[("width", &w.to_string()), ("large", yes(w > 2)), ("col", &across.to_string()), ("row", &(p[1] - c[1]).to_string()), ("part", part)])
        }
        "fluid_pipe" => crate::fluids::pipe_state(&at, pos, Some(&s), IVec3::ZERO),
        "chute" => crate::chute::updated(&s, pos, &at),
        "display_board" => crate::flapdisplay::update_column(&at, pos, &s),
        "factory_gauge" => {
            let has = |k: &str| yes(panel_of(stage, p, cell, k).is_some());
            set(s, &[("top_left", has("top_left")), ("top_right", has("top_right")), ("bottom_left", has("bottom_left")), ("bottom_right", has("bottom_right"))])
        }
        "contraption_controls" => {
            let off = cell.data.get("Disabled").and_then(Value::as_bool).unwrap_or_else(|| int(&cell.nbt, "Disabled") != 0);
            set(s, &[("disabled", yes(off))])
        }
        "creative_motor" | "rotation_speed_controller" => match scroll() {
            Some(v) => set(s, &[("rpm", &rpm_name(v as i32))]),
            None => s,
        },
        "linear_chassis" | "radial_chassis" => match scroll() {
            Some(v) => set(s, &[("range", &(v as i32).clamp(1, 16).to_string())]),
            None => s,
        },
        "brass_tunnel" => match cell.data.get("ScrollValue").and_then(Value::as_str) {
            Some(m) => set(s, &[("mode", m)]),
            None => s,
        },
        "belt" => set(s, &[("casing", yes(casing(cell).is_some()))]),
        "metal_girder" => crate::girders::attached(&s, pos, &at),
        "blaze_burner" => s.replace("heat_level=", "blaze="),
        "cart_assembler" => {
            let shape = prop(&s, "rail_shape").or_else(|| prop(&s, "shape")).unwrap_or("north_south").to_owned();
            set(without(&s, &["rail_shape"]), &[("shape", &shape)])
        }
        // Старое свойство схем: игра такие при загрузке отбрасывает.
        "nixie_tube" => without(&s, &["ceiling"]),
        "stockpile_switch" => match prop(&s, "level").and_then(|v| v.parse::<i32>().ok()) {
            Some(v) => set(s, &[("level", &v.clamp(0, 5).to_string())]),
            None => s,
        },
        _ => s,
    }
}
/// Speed of the second network of a block: the cog of a swivel bearing, the shaftless cog of an analog
/// transmission, the far end of a torsion spring.
pub fn outer_speed(c: &Cell) -> f32 {
    const NAMES: [&str; 3] = ["SwivelCog", "ExtraCogwheel", "TorsionSpringOutput"];
    let told = NAMES.iter().find_map(|k| c.data.get(*k)?.get("Speed")?.as_f64()).map(|v| v as f32);
    told.or_else(|| NAMES.iter().find_map(|k| num(sub(&c.nbt, k)?, "Speed"))).unwrap_or(0.0)
}

/// Blocks of Create Simulated, Aeronautics and Offroad: their own data with the changes of the story,
/// and the keys our renderers read instead.
fn flying(o: &mut Of, name: &str) {
    const SLOTS: [&str; 4] = ["Item", "CurrentStack", "Filter", "Material"];
    let mut out = o.was.clone();
    for (k, v) in &o.cell.data {
        let tag = match v {
            _ if SLOTS.contains(&k.as_str()) => continue,
            Value::Bool(b) => flag(*b),
            Value::String(s) => text(s),
            Value::Number(n) if n.is_i64() && !matches!(o.was.get(&k.as_str().into()), Some(Tag::Float(_))) => Tag::Int(n.as_i64().unwrap_or(0) as i32),
            Value::Number(n) => float(n.as_f64().unwrap_or(0.0) as f32),
            _ => continue,
        };
        put(&mut out, k, tag);
    }
    // The strengths by side: down, up, north, south, west, east.
    let powers = |key: &str| -> Vec<i32> {
        ["down", "up", "north", "south", "west", "east"]
            .map(|d| {
                let told = o.data(key).and_then(|v| v.get(d)).and_then(Value::as_i64).map(|v| v as i32);
                told.or_else(|| sub(o.was, key).map(|c| int(c, d))).unwrap_or(0)
            })
            .to_vec()
    };
    match name {
        "simulated:gimbal_sensor" => put(&mut out, "Powers", Tag::IntArray(powers("Powers"))),
        "simulated:navigation_table" => {
            put(&mut out, "PbPowers", Tag::IntArray(powers("Powers")));
            let s = o.item("CurrentStack");
            o.slot(&mut out, "CurrentStack", s.as_ref());
        }
        "simulated:optical_sensor" | "simulated:laser_sensor" | "simulated:docking_connector" => {
            let s = o.item("Filter");
            o.slot(&mut out, crate::api::filters::KEY, s.as_ref());
        }
        // `getBestNeighborSignal`, which the original asks its scene for.
        "simulated:laser_pointer" => {
            let near = [[0, -1, 0], [0, 1, 0], [0, 0, -1], [0, 0, 1], [-1, 0, 0], [1, 0, 0]].into_iter().filter_map(|d| {
                let c = o.stage().cells.get(&std::array::from_fn(|i| o.p[i] + d[i]))?;
                let on = prop(&c.state, "powered") == Some("true");
                match block_of(&c.state) {
                    "minecraft:redstone_wire" => prop(&c.state, "power")?.parse().ok(),
                    "create:analog_lever" => c.data.get("State").and_then(Value::as_i64).map(|v| v as i32),
                    "minecraft:lever" | "create:redstone_link" if on => Some(15),
                    _ => None,
                }
            });
            put(&mut out, "BestPower", Tag::Int(near.max().unwrap_or(0)));
        }
        "simulated:steering_wheel" => {
            let v = o.cell.anim.get(&Anim::Wheel).map_or_else(|| rest(o.cell, Anim::Wheel), |v| v.at(o.f.partial));
            put(&mut out, "TargetAngle", float(v));
            put(&mut out, "TargetAngleToUpdate", float(v));
            if let Some(m) = o.data("Material").and_then(Value::as_str) {
                put(&mut out, "Material", Tag::Compound(state_nbt(m)));
            }
        }
        "aeronautics:mounted_potato_cannon" => {
            if let Some(c) = o.item("Item").and_then(|s| o.nbt_of(&s)) {
                put(&mut out, "PbItem", Tag::Compound(c));
            }
        }
        "simulated:directional_linked_receiver" | "simulated:modulating_linked_receiver" => {
            let one = |k: &str| {
                let mut c = Compound::new();
                put(&mut c, "Item", text(&o.item(k).map_or(String::new(), |s| s.id)));
                Tag::Compound(c)
            };
            put(&mut out, "PbFreq", Tag::List(vec![one("FrequencyFirst"), one("FrequencyLast")]));
        }
        _ => {}
    }
    o.out = out;
}
/// Состояние без перечисленных свойств.
fn without(state: &str, keys: &[&str]) -> String {
    let Some((id, list)) = state.trim_end_matches(']').split_once('[') else { return state.to_owned() };
    let list: Vec<_> = list.split(',').filter(|kv| !keys.iter().any(|k| kv.split('=').next() == Some(k))).collect();
    if list.is_empty() { id.to_owned() } else { format!("{id}[{}]", list.join(",")) }
}
/// Корпус ремня (`BeltBlockEntity.CasingType`).
fn casing(cell: &Cell) -> Option<&'static str> {
    let was = string(&cell.nbt, "Casing");
    let name = cell.data.get("Casing").and_then(Value::as_str).unwrap_or(&was);
    match name {
        "ANDESITE" => Some("Andesite"),
        "BRASS" => Some("Brass"),
        _ if name.is_empty() && prop(&cell.state, "casing") == Some("true") => Some("Brass"),
        _ => None,
    }
}

/// Ось, вокруг которой блок крутится (`RotationIndicator`).
pub fn rotation_axis(state: &str) -> Option<usize> {
    crate::kinetics::parse(state).map(|n| n.axis)
}
/// Малый круг частиц: `getParticleInitialRadius` не больше 1.
pub fn small_rotation(state: &str) -> bool {
    !matches!(block_of(state), "create:large_cogwheel" | "create:large_water_wheel" | "create:crushing_wheel" | "create:flywheel")
}

// ───────────────────────── данные ─────────────────────────

/// Данные блок-сущности в нашем формате.
pub fn nbt(h: &dyn ClientHost, f: &Frame, p: P, cell: &Cell) -> Compound {
    let mut o = Of { h, f, p, cell, was: &cell.nbt, out: Compound::new() };
    let name = cell.block().to_owned();
    let Some(name) = name.strip_prefix("create:") else {
        if !["simulated:", "aeronautics:", "offroad:"].iter().any(|n| name.starts_with(n)) {
            return (*cell.nbt).clone();
        }
        flying(&mut o, &name);
        return o.out;
    };
    match name {
        "belt" => {
            if let Some(k) = casing(cell) {
                let mut c = Compound::new();
                put(&mut c, "Casing", text(k));
                put(&mut c, "Covered", flag(int(o.was, "Covered") != 0));
                o.put(crate::beltcase::KEY, Tag::Compound(c));
            }
            let dye = cell.data.get("Dye").and_then(Value::as_str).map(str::to_lowercase).unwrap_or_else(|| string(o.was, "Dye").to_lowercase());
            if !dye.is_empty() {
                o.put("Dye", text(&dye));
            }
        }
        "depot" => depot(&mut o),
        "weighted_ejector" => ejector(&mut o),
        "basin" => basin(&mut o),
        "mechanical_mixer" => mixer(&mut o),
        "mechanical_arm" => arm(&mut o),
        "deployer" => {
            let mut c = Compound::new();
            put(&mut c, "Mode", Tag::Int(i32::from(cell.data.get("Mode").and_then(Value::as_str) == Some("PUNCH") || string(o.was, "Mode") == "PUNCH")));
            for (k, from) in [("Held", "HeldItem"), ("Filter", "Filter")] {
                if let Some(s) = o.item(from) {
                    put(&mut c, k, text(&s.id));
                }
            }
            o.put("PbDeployerShow", Tag::Compound(c));
        }
        "mechanical_crafter" => o.put("PbCrafter", Tag::Compound(crafter(&o))),
        "mechanical_saw" => saw(&mut o),
        "chute" | "smart_chute" => chute(&mut o, name == "smart_chute"),
        "fluid_tank" | "creative_fluid_tank" => {
            let (c, n) = controller(o.stage(), p, cell);
            let (w, tall) = (int(n, "Size").clamp(1, 3), int(n, "Height").max(1));
            let full = 8000.0 * (w * w * tall) as f32;
            let first = sub(n, "TankContent").and_then(fluid_in);
            let cells = (0..tall).flat_map(|y| (0..w * w).map(move |i| [c[0] + i % w, c[1] + y, c[2] + i / w]));
            if let Some((id, a)) = held_fluid(o.stage(), cells, first, full) {
                let a = if name == "creative_fluid_tank" { full } else { a };
                // `FluidTankRenderer`: уровень считается на всю высоту, без дна и крышки.
                let k = 8000.0;
                let level = (a / full * tall as f32 - (p[1] - c[1]) as f32).clamp(0.0, 1.0);
                if level > 0.0 {
                    let mut s = fluid_tag(&id, level * k);
                    if name == "creative_fluid_tank" {
                        put(&mut s, "A", Tag::Int(k as i32));
                    }
                    o.put("PbFluidShow", Tag::Compound(s));
                }
            }
        }
        "spout" => {
            let mut c = tank_show(&o, 1000.0);
            // `ProcessingTicks` убывает до −1 (`SpoutBlockEntity.tick`).
            if let Some((t, v)) = o.data_at("ProcessingTicks").zip(o.data_num("ProcessingTicks")) {
                put(&mut c, "Timer", Tag::Int((v as i32 - (o.now() - t as i32)).max(-1)));
            }
            o.put("PbFluidShow", Tag::Compound(c));
        }
        "item_drain" => {
            let mut c = tank_show(&o, 1500.0);
            if let Some((t, side, s)) = o.lying().pop() {
                put(&mut c, "Item", text(&s.id));
                put(&mut c, "Count", Tag::Int(s.count as i32));
                put(&mut c, "Ins", Tag::Int(t as i32));
                put(&mut c, "DX", Tag::Int(-side[0]));
                put(&mut c, "DZ", Tag::Int(-side[2]));
                put(&mut c, "Stop", flag(true));
            }
            o.put("PbFluidShow", Tag::Compound(c));
        }
        "glass_fluid_pipe" => {
            if let Some(id) = f.flow(p) {
                o.put("PbFlow", text(&id));
            }
        }
        "smart_fluid_pipe" => {
            let mut c = Compound::new();
            let s = o.item("Filter");
            o.slot(&mut c, "Filter", s.as_ref());
            o.put(crate::pipes::FILTER, Tag::Compound(c));
        }
        "fluid_valve" => {
            let from = sub(o.was, "Pointer").and_then(|c| num(c, "Value")).unwrap_or(0.0);
            // `FluidValveBlockEntity.onSpeedChanged`: указатель идёт со скоростью вала.
            let v = from + cell.rpm / 480.0 * (o.now() - cell.spun as i32).max(0) as f32;
            o.put("PbPointer", float(if cell.rpm == 0.0 { from } else { v.clamp(0.0, 1.0) }));
        }
        "hose_pulley" => {
            let v = cell.anim.get(&Anim::Pulley);
            let was = sub(o.was, "Offset").and_then(|c| num(c, "Value")).unwrap_or(0.0);
            let mut c = Compound::new();
            put(&mut c, "Offset", float(v.map_or(was, |v| v.0)));
            put(&mut c, "Move", float(v.map_or(0.0, |v| v.1 - v.0)));
            o.put("PbHose", Tag::Compound(c));
        }
        "blaze_burner" => {
            for k in ["fuelLevel", "burnTimeRemaining"] {
                o.put(k, Tag::Int(int(o.was, k)));
            }
            for k in ["isCreative", "Goggles", "TrainHat"] {
                if o.num(k).is_some_and(|v| v != 0.0) {
                    o.put(k, flag(true));
                }
            }
        }
        "analog_lever" => {
            // Показание (`clientState`) догоняет с шагом 0.2 от разницы за тик.
            let v = o.num("State").unwrap_or(0.0);
            o.put("State", Tag::Int(v as i32));
        }
        "brass_tunnel" | "andesite_tunnel" => tunnel(&mut o),
        "packager" | "repackager" => packager(&mut o),
        "package_frogport" => frogport(&mut o),
        "chain_conveyor" => {
            let mut c: Vec<IVec3> = list(o.was, "Connections").iter().filter_map(|t| point(Some(t))).collect();
            for (_, args) in calls(cell, "chain") {
                let Some(to) = args.get("to").and_then(super::script::pos3) else { continue };
                c.retain(|v| *v != ivec(to));
                if args.get("on") != Some(&Value::Bool(false)) {
                    c.push(ivec(to));
                }
            }
            let mut k = Compound::new();
            put(&mut k, "Connections", Tag::List(c.iter().map(|v| Tag::IntArray(v.to_array().to_vec())).collect()));
            o.put(crate::chainconv::KEY, Tag::Compound(k));
        }
        "factory_gauge" => {
            for k in SLOTS {
                if let Some(c) = panel_of(o.stage(), p, cell, k) {
                    let c = panel(&o, k, c);
                    o.put(k, Tag::Compound(c));
                }
            }
            o.put("Restocker", flag(int(o.was, "Restocker") != 0));
        }
        "display_board" => board(&mut o),
        "track" => track(&mut o),
        "track_station" | "track_signal" | "track_observer" => {
            if let Some(t) = point(o.was.get(&"TargetTrack".into())) {
                o.put("TargetTrack", Tag::IntArray(t.to_array().to_vec()));
            }
            let d = int(o.was, "TargetDirection");
            o.put("TargetDirection", flag(d != 0));
            if let Some(Tag::IntArray(id)) = o.was.get(&"Id".into()) {
                o.put("StationId", Tag::IntArray(id.clone()));
            }
            o.put("PbAspect", Tag::Int(1));
            let lay = match string(o.was, "Overlay").as_str() {
                "DUAL" => 1,
                "RENDER" => 0,
                _ => -1,
            };
            o.put("PbOverlay", Tag::Int(lay));
            let s = o.item("Filter");
            let mut out = std::mem::take(&mut o.out);
            if name == "track_observer" {
                o.slot(&mut out, "Filter", s.as_ref());
            }
            o.out = out;
            // `DepotBehaviour` станции: расписание сверху.
            if let Some((_, _, s)) = o.lying().pop() {
                crate::railway::operations::schedule::show_on_station(h, &mut o.out, show::stack(h, &s).as_ref());
            }
        }
        "portable_storage_interface" | "portable_fluid_interface" => {
            let v = interface(&o);
            if name == "portable_fluid_interface" {
                o.put("PbPfiView", float(v));
            } else {
                let mut c = Compound::new();
                put(&mut c, "Reach", float(v));
                o.put("PbPsi", Tag::Compound(c));
            }
        }
        "redstone_link" => {
            let one = |k: &str| {
                let mut c = Compound::new();
                put(&mut c, "Item", text(&o.item(k).map_or(String::new(), |s| s.id)));
                Tag::Compound(c)
            };
            let l = vec![one("FrequencyFirst"), one("FrequencyLast")];
            o.put("PbFreq", Tag::List(l));
        }
        "nixie_tube" => nixie(&mut o),
        "stressometer" | "speedometer" => {
            let v = o.num("Value").unwrap_or(0.0);
            o.put("Value", float(v));
        }
        "stock_link" => {
            if let Some(t) = o.was.get(&"Freq".into()) {
                let t = t.clone();
                o.put("Freq", t);
            }
            let v = if prop(&cell.state, "powered") == Some("true") { 15 } else { 0 };
            o.put("Power", Tag::Int(v));
        }
        "pulse_repeater" | "pulse_extender" | "pulse_timer" => {
            // Полоска: сколько тиков набрано и до скольких считать.
            let max = o.num("ScrollValue").unwrap_or(2.0).max(2.0) as i32;
            let (v, r, t) = diode(&o, name, max);
            let mut c = Compound::new();
            for (k, v) in [("S", v), ("R", r), ("M", max)] {
                put(&mut c, k, Tag::Int(v));
            }
            put(&mut c, "T", Tag::Long(BASE + i64::from(t)));
            o.put("PbShow", Tag::Compound(c));
        }
        "copycat_panel" | "copycat_step" | "copycat_bars" => {
            let was = sub(o.was, "Material").map(state_of);
            if let Some(m) = cell.data.get("Material").and_then(Value::as_str).map(str::to_owned).or(was).filter(|m| m != "create:copycat_base") {
                o.put("PbCopycatMaterial", text(&f.full(h, &m)));
            }
        }
        "item_hatch" | "content_observer" | "contraption_controls" | "mechanical_roller" => {
            let key = match name {
                "item_hatch" => crate::hatch::KEY,
                "content_observer" => crate::detector::FILTER,
                "contraption_controls" => crate::controls::KEY,
                _ => crate::roller::KEY,
            };
            let mut c = Compound::new();
            let s = o.item("Filter");
            o.slot(&mut c, "Filter", s.as_ref());
            if name == "mechanical_roller" {
                put(&mut c, "ScrollValue", Tag::Int(o.num("ScrollValue").unwrap_or(0.0) as i32));
            }
            o.put(key, Tag::Compound(c));
        }
        "schematicannon" => {
            let mut c = Compound::new();
            put(&mut c, "Yaw", float(num(o.was, "DefaultYaw").unwrap_or(0.0)));
            o.put("PbSchematicannon", Tag::Compound(c));
        }
        "steam_whistle" => o.put("PbWhistle", {
            let mut c = Compound::new();
            put(&mut c, "Pitch", Tag::Int(int(&cell.nbt, "Pitch")));
            Tag::Compound(c)
        }),
        n if n.ends_with("funnel") => {
            let mut c = Compound::new();
            if n.contains("brass") && let Some(s) = o.item("Filter") {
                put(&mut c, "Filter", text(&s.id));
            }
            if let Some((t, inward)) = o.flaps() {
                put(&mut c, "Flap", Tag::Int(t as i32));
                put(&mut c, "FlapIn", flag(inward));
            }
            o.put("PbFunnel", Tag::Compound(c));
        }
        n if n.ends_with("table_cloth") => shop(&mut o),
        n if n.ends_with("_postbox") => {
            let mut c = Compound::new();
            put(&mut c, "Empty", Tag::Int(1));
            o.put("PbPort", Tag::Compound(c));
        }
        _ => {}
    }
    o.out
}
/// Команды `call` машине по порядку.
fn calls<'a>(cell: &'a Cell, call: &'a str) -> impl Iterator<Item = (u32, &'a mod_api::serde_json::Map<String, Value>)> + 'a {
    cell.calls.iter().filter_map(move |(t, c)| match c {
        Call::Machine { call: c, args } if c == call => Some((*t, args)),
        _ => None,
    })
}
fn state_of(c: &Compound) -> String {
    let name = string(c, "Name");
    let props: Vec<String> = sub(c, "Properties").map(|p| p.iter().map(|(k, _)| format!("{}={}", k.to_string_lossy(), string(p, &k.to_string_lossy()))).collect()).unwrap_or_default();
    if props.is_empty() { name } else { format!("{name}[{}]", props.join(",")) }
}

// ───────────────────────── жидкости ─────────────────────────

fn fluid_in(c: &Compound) -> Option<(String, f32)> {
    let id = ["FluidName", "id"].map(|k| string(c, k)).into_iter().find(|s| !s.is_empty())?;
    let a = num(c, "Amount").or_else(|| num(c, "amount")).unwrap_or(0.0);
    (id != "minecraft:empty" && a > 0.0).then_some((id, a))
}
fn fluid_tag(id: &str, amount: f32) -> Compound {
    let mut c = Compound::new();
    put(&mut c, "F", text(id));
    put(&mut c, "A", Tag::Int(amount.round() as i32));
    c
}
/// Сколько жидкости осталось после команд `fill` и `drain` во всех клетках хранилища.
fn held_fluid(stage: &Stage, cells: impl Iterator<Item = P>, first: Option<(String, f32)>, cap: f32) -> Option<(String, f32)> {
    let mut all: Vec<(u32, bool, String, f32)> = vec![];
    for c in cells.filter_map(|p| stage.cells.get(&p)) {
        for (name, add) in [("fill", true), ("drain", false)] {
            for (t, args) in calls(c, name) {
                let id = args.get("fluid").and_then(Value::as_str).unwrap_or("").to_owned();
                all.push((t, add, id, args.get("amount").and_then(Value::as_f64).unwrap_or(0.0) as f32));
            }
        }
    }
    all.sort_by_key(|a| a.0);
    let mut now = first;
    for (_, add, id, a) in all {
        now = match (now, add) {
            (None, true) => Some((id, a.min(cap))),
            (Some((was, n)), true) => Some((was, (n + a).min(cap))),
            (Some((was, n)), false) if n > a => Some((was, n - a)),
            _ => None,
        };
    }
    now
}
fn tank_show(o: &Of, cap: f32) -> Compound {
    let first = list(o.was, "Tanks").first().and_then(|t| match t {
        Tag::Compound(c) => sub(c, "TankContent").and_then(fluid_in),
        _ => None,
    });
    held_fluid(o.stage(), [o.p].into_iter(), first, cap).map_or_else(Compound::new, |(id, a)| fluid_tag(&id, a))
}
/// Жидкость, которую держит блок (для потока в трубах).
fn contents(stage: &Stage, p: P) -> Option<String> {
    let c = stage.cells.get(&p)?;
    let first = |k: &str| match list(&c.nbt, k).first() {
        Some(Tag::Compound(c)) => sub(c, "TankContent").and_then(fluid_in),
        _ => None,
    };
    Some(match c.block() {
        "create:fluid_tank" | "create:creative_fluid_tank" => {
            let (at, n) = controller(stage, p, c);
            let (w, tall) = (int(n, "Size").clamp(1, 3), int(n, "Height").max(1));
            let cells = (0..tall).flat_map(|y| (0..w * w).map(move |i| [at[0] + i % w, at[1] + y, at[2] + i / w]));
            held_fluid(stage, cells, sub(n, "TankContent").and_then(fluid_in), f32::MAX)?.0
        }
        "create:item_drain" | "create:spout" => held_fluid(stage, [p].into_iter(), first("Tanks"), f32::MAX)?.0,
        "create:basin" => held_fluid(stage, [p].into_iter(), first("InputTanks").or_else(|| first("OutputTanks")), f32::MAX)?.0,
        "create:hose_pulley" => sub(&c.nbt, "Tank").and_then(fluid_in).or_else(|| held_fluid(stage, [p].into_iter(), None, f32::MAX))?.0,
        "minecraft:water_cauldron" => "minecraft:water".to_owned(),
        "minecraft:lava_cauldron" => "minecraft:lava".to_owned(),
        b @ ("minecraft:water" | "minecraft:lava" | "create:honey" | "create:chocolate") if prop(&c.state, "level").is_none_or(|l| l == "0") => b.to_owned(),
        _ => return None,
    })
}

const SIX: [IVec3; 6] = [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z];
/// Проходит ли труба в сторону `d`.
fn pipe_open(state: &str, d: IVec3) -> bool {
    let axis = if d.x != 0 { "x" } else if d.y != 0 { "y" } else { "z" };
    let name = SIX.iter().position(|x| *x == d).map(|i| ["east", "west", "up", "down", "south", "north"][i]).unwrap_or("up");
    match block_of(state) {
        "create:fluid_pipe" | "create:encased_fluid_pipe" => prop(state, name).is_some_and(|v| v != "false"),
        "create:glass_fluid_pipe" => prop(state, "axis") == Some(axis),
        "create:fluid_valve" => prop(state, "enabled") == Some("true") && crate::pipes::pipe_axis(state).is_some_and(|a| ["x", "y", "z"][a] == axis),
        "create:smart_fluid_pipe" => crate::pipes::pipe_axis(state).is_some_and(|a| ["x", "y", "z"][a] == axis),
        "create:mechanical_pump" => prop(state, "facing").and_then(dir).is_some_and(|f| ivec(f) == d || ivec(f) == -d),
        _ => false,
    }
}
/// Потоки труб сцены (`FluidTransportBehaviour`, `FluidNetwork`): насос тянет жидкость с задней
/// стороны и гонит её вперёд; дальше края трубы поток не рисуется.
pub fn flows(stage: &Stage) -> BTreeMap<P, String> {
    let mut out = BTreeMap::new();
    for (p, c) in stage.cells.iter().filter(|(_, c)| c.block() == "create:mechanical_pump" && c.rpm != 0.0) {
        let Some(f) = prop(&c.state, "facing").and_then(dir).map(ivec) else { continue };
        // `PumpBlockEntity.getPumpRange` — 16 блоков.
        let walk = |first: IVec3, id: Option<&str>| {
            let mut seen = vec![(ivec(*p) + first, -first)];
            let mut ends = vec![];
            let mut i = 0;
            while i < seen.len() && i < 256 {
                let (q, from) = seen[i];
                i += 1;
                let s = stage.cells.get(&q.to_array()).map_or("", |c| c.state.as_str());
                let shut = id.is_some_and(|id| stage.cells.get(&q.to_array()).is_some_and(|c| c.block() == "create:smart_fluid_pipe" && blocked(c, id)));
                if shut || !pipe_open(s, from) || block_of(s) == "create:mechanical_pump" {
                    ends.push(q);
                    continue;
                }
                for d in SIX {
                    if d != from && pipe_open(s, d) && !seen.iter().any(|(x, _)| *x == q + d) {
                        seen.push((q + d, -d));
                    }
                }
            }
            (seen, ends)
        };
        let (back, sources) = walk(-f, None);
        let Some(id) = sources.iter().find_map(|q| contents(stage, q.to_array())) else { continue };
        let (front, _) = walk(f, Some(&id));
        for (q, _) in back.into_iter().chain(front) {
            let q = q.to_array();
            let Some(c) = stage.cells.get(&q) else { continue };
            if !c.block().contains("pipe") && c.block() != "create:fluid_valve" {
                continue;
            }
            out.entry(q).or_insert_with(|| id.clone());
        }
    }
    out
}
fn blocked(c: &Cell, id: &str) -> bool {
    let want = c.data.get("Filter").and_then(Value::as_str).map(str::to_owned).or_else(|| item_of(c.nbt.get(&"Filter".into())).map(|s| s.id));
    want.is_some_and(|w| !w.is_empty() && w.trim_end_matches("_bucket").rsplit(':').next() != id.rsplit(':').next())
}

// ───────────────────────── предметы ─────────────────────────

fn depot(o: &mut Of) {
    let mut l = vec![];
    let held = o.lying().pop().or_else(|| o.item("HeldItem").or_else(|| item_of(sub(o.was, "HeldItem").and_then(|c| c.get(&"Item".into())))).map(|s| (0, [0; 3], s)));
    if let Some((t, side, s)) = held {
        let mut c = show_item(&s);
        put(&mut c, "Slot", Tag::Int(0));
        put(&mut c, "Angle", Tag::Int((t as i32 * 137) % 360));
        put(&mut c, "Ins", Tag::Int(t as i32));
        // Сторона, с которой положили; рендер ждёт направление хода.
        let d = if side[1] != 0 { [0, side[1].signum(), 0] } else { side.map(|v| -v) };
        put(&mut c, "From", Tag::Int((d[0] + 1) * 9 + (d[1] + 1) * 3 + d[2] + 1));
        l.push(Tag::Compound(c));
    }
    o.put("PbDepotShow", Tag::List(l));
}
fn ejector(o: &mut Of) {
    let now = o.now();
    let (h, v) = (o.num("HorizontalDistance").unwrap_or(1.0) as i32, o.num("VerticalDistance").unwrap_or(0.0) as i32);
    let mut c = Compound::new();
    put(&mut c, "H", Tag::Int(h));
    put(&mut c, "V", Tag::Int(v));
    put(&mut c, "Batch", Tag::Int(o.num("ScrollValue").unwrap_or(0.0) as i32));
    // `State`: 0 — взведён, 1 — бросок, 2 — возврат крышки (`EjectorBlockEntity`).
    let fired = calls(o.cell, "eject").last().map(|c| c.0);
    let back = o.data_at("State");
    let (st, since) = match (fired, back) {
        (Some(t), b) if b.is_none_or(|b| b <= t) => {
            // Крышка поднимается быстро и сразу опускается со скоростью вала.
            if now - t as i32 <= 3 { (1, t) } else { (2, t + 3) }
        }
        (_, Some(t)) => (2, t),
        _ => (0, 0),
    };
    put(&mut c, "St", Tag::Int(st));
    let forced = o.data_num("ForceAngle").filter(|_| o.data_at("State").is_none_or(|t| t == now as u32));
    put(&mut c, "Lid", float(if st == 2 || forced.is_some() { 1.0 } else { 0.0 }));
    put(&mut c, "Wind", float(1.0));
    put(&mut c, "Since", Tag::Long(BASE + i64::from(since)));
    let mut plate = vec![];
    let mut fly = vec![];
    for (t, call) in &o.cell.calls {
        match call {
            Call::Put { item, .. } => plate.push(item.clone()),
            Call::Take => plate.clear(),
            Call::Machine { call, .. } if call == "eject" => {
                for s in plate.drain(..) {
                    let mut f = show_item(&s);
                    put(&mut f, "T0", Tag::Long(BASE + i64::from(*t)));
                    put(&mut f, "End", float(-1.0));
                    fly.push(Tag::Compound(f));
                }
            }
            _ => {}
        }
    }
    put(&mut c, "Plate", Tag::List(plate.iter().map(|s| Tag::Compound(show_item(s))).collect()));
    put(&mut c, "Fly", Tag::List(fly));
    o.put("PbEjectorShow", Tag::Compound(c));
}
fn basin(o: &mut Of) {
    let mut c = Compound::new();
    let mut items: Vec<Stack> = vec![];
    for k in ["InputItems", "OutputItems"] {
        items.extend(sub(o.was, k).into_iter().flat_map(|c| list(c, "Items")).filter_map(|t| item_of(Some(t))));
    }
    if let Some(t) = o.cell.calls.iter().rev().find_map(|(t, c)| matches!(c, Call::Take).then_some(*t)) {
        let _ = t;
        items.clear();
    }
    items.extend(o.lying().into_iter().map(|l| l.2));
    put(&mut c, "Items", Tag::List(items.iter().map(|s| Tag::Compound(show_item(s))).collect()));
    let mut tanks = vec![];
    for k in ["InputTanks", "OutputTanks"] {
        for t in list(o.was, k) {
            if let Tag::Compound(t) = t {
                tanks.extend(sub(t, "TankContent").and_then(fluid_in));
            }
        }
    }
    let first = tanks.first().cloned();
    let own = held_fluid(o.stage(), [o.p].into_iter(), first, 1000.0);
    let rest = tanks.into_iter().skip(1);
    put(&mut c, "Tanks", Tag::List(own.into_iter().chain(rest).map(|(id, a)| Tag::Compound(fluid_tag(&id, a))).collect()));
    if let Some(s) = o.item("Filter") {
        put(&mut c, "Filter", text(&s.id));
    }
    if let (Some(Value::Array(l)), Some(t)) = (o.data("VisualizedItems"), o.data_at("VisualizedItems")) {
        put(&mut c, "OutI", Tag::List(l.iter().filter_map(|v| Stack::of(v).ok()).map(|s| text(&s.id)).collect()));
        put(&mut c, "OutT", Tag::Long(BASE + i64::from(t)));
    }
    if let Some(m) = o.near(IVec3::Y * 2).filter(|m| m.block() == "create:mechanical_mixer") {
        let on = mixing(o.stage(), m).is_some();
        put(&mut c, "Spin", Tag::Int(i32::from(on)));
    }
    o.put("PbBasinShow", Tag::Compound(c));
}
/// Ход венчика (`MechanicalMixerBlockEntity.tick`): вниз 20 тиков, работа, вверх 20.
fn mixing(stage: &Stage, m: &Cell) -> Option<i32> {
    let (t, _) = m.machine("process")?;
    let now = stage.time as i32 - t as i32;
    let speed = m.rpm.abs();
    if speed == 0.0 {
        return None;
    }
    let work = (((512.0 / speed).log2()) * 15.0).ceil() as i32 + 1;
    let ticks = if now <= 20 { now } else { 20.max(now - work.clamp(1, 512)) };
    (ticks < 40).then_some(ticks)
}
fn mixer(o: &mut Of) {
    let ticks = mixing(o.stage(), o.cell);
    let mut c = Compound::new();
    put(&mut c, "Running", flag(ticks.is_some()));
    put(&mut c, "Ticks", Tag::Int(ticks.unwrap_or(0)));
    o.put("PbMixer", Tag::Compound(c));
}
fn arm(o: &mut Of) {
    let mut c = Compound::new();
    let pts: Vec<Tag> = list(o.was, "InteractionPoints")
        .iter()
        .filter_map(|t| {
            let Tag::Compound(t) = t else { return None };
            let at = point(t.get(&"Pos".into()))?;
            let mut c = Compound::new();
            for (k, v) in [("X", at.x), ("Y", at.y), ("Z", at.z)] {
                put(&mut c, k, Tag::Int(v));
            }
            put(&mut c, "Take", flag(string(t, "Mode") == "TAKE"));
            Some(Tag::Compound(c))
        })
        .collect();
    put(&mut c, "Points", Tag::List(pts));
    let last = o.cell.calls.iter().rev().find_map(|(t, c)| match c {
        Call::Arm { phase, item, target } => Some((*t, phase.as_str(), item, *target)),
        _ => None,
    });
    let held = match last {
        Some((_, _, s, _)) => (!s.is_empty()).then(|| s.clone()),
        None => o.item("HeldItem"),
    };
    let phase = match last {
        Some((_, "move_to_input", ..)) => 1,
        Some((_, "move_to_output", ..)) => 3,
        _ => 0,
    };
    put(&mut c, "Phase", Tag::Int(phase));
    put(&mut c, "Index", Tag::Int(last.map_or(-1, |l| l.3)));
    put(&mut c, "Progress", float(if last.is_some() { 0.0 } else { 1.0 }));
    put(&mut c, "Since", Tag::Long(BASE + last.map_or(0, |l| i64::from(l.0))));
    if let Some(n) = held.and_then(|s| o.nbt_of(&s)) {
        put(&mut c, "Held", Tag::Compound(n));
    }
    put(&mut c, "Goggles", flag(int(o.was, "Goggles") != 0));
    o.put("PbArmShow", Tag::Compound(c));
}
fn saw(o: &mut Of) {
    let mut c = Compound::new();
    if let Some(s) = o.item("Filter") {
        put(&mut c, "Filter", text(&s.id));
    }
    // `SawBlockEntity.start`: предмет идёт по лезвию 50·max(1, штук/5) единиц.
    if let Some((t, _, s)) = o.lying().pop() {
        let dur = 50.0 * (s.count as f32 / 5.0).max(1.0);
        let step = (o.cell.rpm.abs() / 24.0).clamp(1.0, 128.0);
        let rem = dur - step * (o.now() - t as i32) as f32;
        let (applied, rem, from) = if rem > 0.0 {
            (0, dur, t as f32)
        } else {
            // Вторая половина пути — уже после распила (`appliedRecipe`).
            (1, dur, t as f32 + dur / step)
        };
        if o.now() as f32 - from < dur / step || applied == 0 {
            put(&mut c, "Items", Tag::List(vec![Tag::Compound(show_item(&s))]));
        }
        put(&mut c, "Dur", float(dur));
        put(&mut c, "Rem", float(rem));
        put(&mut c, "Seq", Tag::Int(from as i32));
        put(&mut c, "Applied", Tag::Int(applied));
    }
    o.put("PbSawShow", Tag::Compound(c));
}

/// Предмет в жёлобе: падает со скоростью `ChuteBlockEntity.getItemMotion` и переходит в
/// следующий. Считается от клетки, куда его положили.
fn chute(o: &mut Of, smart: bool) {
    let here = ivec(o.p);
    let mut found = None;
    for (p, c) in o.stage().cells.iter().filter(|(_, c)| matches!(c.block(), "create:chute" | "create:smart_chute")) {
        let mut at = ivec(*p);
        for (t, _, s) in lying(c) {
            let push = chute_push(o.stage(), at);
            let up = push > 0.0;
            let mut y = if up { 0.0f32 } else { 1.0 };
            let v = crate::chute::item_motion(0.0, push);
            for _ in t..o.stage().time {
                y += v;
                if (0.0..=1.0).contains(&y) {
                    continue;
                }
                let next = match (up, crate::chute::chute_facing(o.f.state(at.to_array()))) {
                    (true, _) => at + IVec3::Y,
                    (false, Some(d)) if d.y == 0 => at - IVec3::Y - d,
                    _ => at - IVec3::Y,
                };
                at = next;
                if !matches!(block_of(o.f.state(at.to_array())), "create:chute" | "create:smart_chute") {
                    break;
                }
                y -= y.signum() * 1.0;
                y = y.clamp(0.0, 1.0);
            }
            if at == here {
                found = Some((s, y, v));
            }
        }
    }
    let mut c = Compound::new();
    if let Some((s, y, v)) = found {
        put(&mut c, "Pos", float(y));
        put(&mut c, "Motion", float(v));
        put(&mut c, "Seq", Tag::Int(o.now()));
        put(&mut c, "Id", text(&s.id));
        put(&mut c, "Count", Tag::Int(s.count as i32));
        if let Some(n) = o.nbt_of(&s) {
            put(&mut c, "Item", Tag::Compound(n));
        }
    }
    o.put(crate::chute::KEY, Tag::Compound(c));
    if smart {
        let mut c = Compound::new();
        let s = o.item("Filter");
        o.slot(&mut c, "Filter", s.as_ref());
        o.put(crate::transport::SMART_KEY, Tag::Compound(c));
    }
}
/// Напор вентилятора под жёлобом.
fn chute_push(stage: &Stage, mut at: IVec3) -> f32 {
    for _ in 0..16 {
        at.y -= 1;
        let Some(c) = stage.cells.get(&at.to_array()) else { return 0.0 };
        match c.block() {
            "create:chute" | "create:smart_chute" => {}
            "create:encased_fan" => return if prop(&c.state, "facing") == Some("up") { c.rpm.abs() } else { 0.0 },
            _ => return 0.0,
        }
    }
    0.0
}

fn tunnel(o: &mut Of) {
    let sides = |k: &str| list(o.was, k).iter().filter_map(|t| number(t).map(|v| v as i32)).collect::<Vec<_>>();
    let ints = |k: &str| match o.was.get(&k.into()) {
        Some(Tag::IntArray(v)) => v.clone(),
        _ => sides(k),
    };
    let flaps = ints("Flaps");
    let mut c = Compound::new();
    let tags = |v: &[i32]| Tag::List(v.iter().map(|v| Tag::Int(*v)).collect());
    put(&mut c, "Flaps", tags(&flaps));
    put(&mut c, "Sides", tags(&ints("Sides")));
    let n = o.flaps().map_or(0, |(t, inward)| t as i32 * 2 + i32::from(inward));
    put(&mut c, "FlapN", tags(&[n; 4]));
    let mut filters: BTreeMap<i32, Stack> = list(o.was, "Filters")
        .iter()
        .filter_map(|t| match t {
            Tag::Compound(c) => Some((int(c, "Side"), item_of(c.get(&"Filter".into()))?)),
            _ => None,
        })
        .collect();
    for (_, args) in calls(o.cell, "side_filter") {
        let side = args.get("side").and_then(Value::as_str).unwrap_or("");
        let Some(i) = ["down", "up", "north", "south", "west", "east"].iter().position(|s| *s == side) else { continue };
        if let Some(s) = args.get("item").and_then(|v| Stack::of(v).ok()) {
            filters.insert(i as i32, s);
        }
    }
    for (side, s) in &filters {
        let k = format!("Filter{}", crate::tunnel::side_index(*side));
        o.slot(&mut c, &k, Some(s));
    }
    for k in ["ConnectedLeft", "ConnectedRight"] {
        put(&mut c, k, flag(int(o.was, k) != 0));
    }
    o.put("PbTunnel", Tag::Compound(c));
}
fn packager(o: &mut Of) {
    let mut c = Compound::new();
    // `PackagerBlockEntity.CYCLE` — 20 тиков.
    let last = o.cell.calls.iter().rev().find_map(|(t, c)| match c {
        Call::Machine { call, args } if call == "pack" || call == "pack_clear" => Some((*t, call.clone(), args.clone())),
        _ => None,
    });
    let (mut held, mut gone) = (o.item("HeldBox"), o.item("InsertedBox"));
    if let Some((t, call, args)) = last {
        (held, gone) = (None, None);
        if call == "pack" {
            let inward = args.get("inward") == Some(&Value::Bool(true));
            let s = args.get("item").and_then(|v| Stack::of(v).ok());
            put(&mut c, "AnimationInward", flag(inward));
            put(&mut c, "AnimationTicks", Tag::Int(20));
            put(&mut c, "AnimTime", Tag::Long(BASE + i64::from(t)));
            if inward { gone = s } else { held = s }
        }
    }
    for (k, s) in [("HeldBox", held), ("InsertedBox", gone)] {
        if let Some(n) = s.and_then(|s| o.nbt_of(&s)) {
            put(&mut c, k, Tag::Compound(n));
        }
    }
    o.put("PbPackager", Tag::Compound(c));
}
fn frogport(o: &mut Of) {
    let mut c = Compound::new();
    put(&mut c, "PlacedYaw", float(num(o.was, "PlacedYaw").unwrap_or(0.0)));
    put(&mut c, "Goggles", flag(int(o.was, "Goggles") != 0));
    if let Some(t) = sub(o.was, "Target") {
        let t = crate::frogport::target_nbt(point(t.get(&"relative_pos".into())).unwrap_or_default(), point(t.get(&"connection".into())), num(t, "chain_pos").unwrap_or(0.0), int(t, "flipped") != 0);
        put(&mut c, "Target", t);
    }
    if let Some((t, args)) = o.cell.machine("frog") {
        let at = (o.now() - t as i32) as f32 * 0.1;
        let out = args.get("out") == Some(&Value::Bool(true));
        // Отданная посылка пропадает на середине хода (`currentlyDepositing`).
        if at < 1.0 {
            let s = args.get("item").and_then(|v| Stack::of(v).ok()).and_then(|s| o.nbt_of(&s));
            if let Some(n) = s {
                put(&mut c, "AnimatedPackage", Tag::Compound(n));
            }
            put(&mut c, "Progress", float(at));
            put(&mut c, "Deposit", flag(out));
        }
    }
    o.put("PbPort", Tag::Compound(c));
}
fn shop(o: &mut Of) {
    let Some((_, args)) = o.cell.machine("shop") else { return };
    let items: Vec<Stack> = args.get("items").and_then(Value::as_array).map(|l| l.iter().filter_map(|v| Stack::of(v).ok()).collect()).unwrap_or_default();
    let mut out = Compound::new();
    for (i, s) in items.iter().take(4).enumerate() {
        o.slot(&mut out, &format!("PbDisplay{i}"), Some(s));
    }
    let side = args.get("side").and_then(Value::as_str).unwrap_or("north");
    crate::shop::facing_nbt(&mut out, dir(side).map_or(IVec3::NEG_Z, ivec));
    if let Some(s) = args.get("price").and_then(|v| Stack::of(v).ok()).filter(|s| !s.is_empty()) {
        let price = show::stack(o.h, &s);
        let goods: Vec<ItemStack> = items.iter().filter_map(|s| show::stack(o.h, s)).collect();
        crate::shop::scene_offer(o.h, &mut out, &goods, price.as_ref(), args.get("cost").and_then(Value::as_i64).unwrap_or(1) as i32);
    }
    o.out = out;
}

// ───────────────────────── показания ─────────────────────────

fn nixie(o: &mut Of) {
    let plain = |s: String| s;
    let own = o.data("CustomText").and_then(Value::as_str).map(str::to_owned);
    let (cut, was) = (o.data_at("CustomText"), string(o.was, "CustomText"));
    // Последняя правка решает, что показывать: текст или силу сигнала.
    let power = o.data_at("RedstoneStrength");
    let shown = match (own, cut, power) {
        (Some(t), Some(a), b) if b.is_none_or(|b| b <= a) => Some(plain(t)),
        (_, _, None) if !was.is_empty() => Some(was),
        _ => None,
    };
    match shown {
        Some(t) => {
            o.put("CustomText", text(&t));
            o.put("CustomTextIndex", Tag::Int(o.num("CustomTextIndex").unwrap_or(0.0) as i32));
        }
        None => o.put("RedstoneStrength", Tag::Int(o.num("RedstoneStrength").unwrap_or(0.0) as i32)),
    }
}
/// `BrassDiodeBlockEntity`: повторитель и продлитель считают вниз и вверх по сигналу, таймер — сам.
fn diode(o: &Of, name: &str, max: i32) -> (i32, i32, u32) {
    let since = o.cell.changed;
    let powered = prop(&o.cell.state, "powered") == Some("true");
    match name {
        "pulse_extender" if powered => (max, 0, since),
        "pulse_extender" => (if since == 0 { 0 } else { max }, -1, since),
        "pulse_timer" if powered => (0, 0, since),
        "pulse_timer" => ((o.now() - since as i32).rem_euclid(max.max(1)), 0, since),
        _ if powered => (0, 1, since),
        _ => (0, 0, since),
    }
}
/// `PortableStorageInterfaceBlockEntity.tick`: выход за 4 тика, отсчёт стоит на соединении.
fn interface(o: &Of) -> f32 {
    let (Some(t), Some(v)) = (o.data_at("Timer"), o.data_num("Timer")) else { return 0.0 };
    let left = v - (o.now() - t as i32) as f32;
    // `ANIMATION` — 4 тика; связь держится, пока отсчёт больше.
    let k = if v > 4.0 { 1.0 } else { (left / 4.0).clamp(0.0, 1.0) };
    k * k * o.num("Distance").unwrap_or(0.0) / 2.0
}
fn board(o: &mut Of) {
    let edits: Vec<_> = o
        .cell
        .calls
        .iter()
        .filter_map(|(at, c)| {
            let Call::Board { line, text, dye } = c else { return None };
            let words = text.as_ref().and_then(|t| match t {
                Value::Null => None,
                Value::String(s) => Some(s.clone()),
                Value::Object(m) => Some(m.get("lang").and_then(Value::as_str).map_or_else(|| t.to_string(), |k| format!("{{\"translate\":\"{k}\"}}"))),
                v => Some(v.to_string()),
            });
            Some((*line, words, dye.clone(), *at))
        })
        .collect();
    crate::flapdisplay::Board::scene(o.was, &edits, &mut o.out);
}
fn track(o: &mut Of) {
    let me = ivec(o.f.lifted(o.p));
    let l = list(o.was, "Connections")
        .iter()
        .filter_map(|t| {
            let Tag::Compound(c) = t else { return None };
            let end = |i: usize| -> Option<Tag> {
                let at = point(list(c, "Positions").get(i))?;
                let v = |k: &str| vec3(list(c, k).get(i));
                let base = me.as_dvec3().to_array();
                let s = v("Starts")?;
                Some(crate::railway::end_nbt(me + at, v("Axes")?, v("Normals")?, std::array::from_fn(|k| s[k] + base[k])))
            };
            let mut n = Compound::new();
            put(&mut n, "A", end(0)?);
            put(&mut n, "B", end(1)?);
            put(&mut n, "Primary", flag(int(c, "Primary") != 0));
            put(&mut n, "Girder", flag(int(c, "Girder") != 0));
            Some(Tag::Compound(n))
        })
        .collect();
    o.put("PbTrackConnections", Tag::List(l));
}

// ───────────────────────── фабричный контроллер ─────────────────────────

const SLOTS: [&str; 4] = ["top_left", "top_right", "bottom_left", "bottom_right"];
/// Данные панели из схемы, если она есть и не снята сценарием.
fn panel_of<'a>(_: &Stage, _: P, cell: &'a Cell, slot: &str) -> Option<&'a Compound> {
    let off = calls(cell, "panel").filter(|(_, a)| slot_name(a.get("slot")) == Some(slot)).filter_map(|(_, a)| a.get("active").and_then(Value::as_bool)).last();
    if off == Some(false) {
        return None;
    }
    static EMPTY: std::sync::LazyLock<Compound> = std::sync::LazyLock::new(Compound::new);
    sub(&cell.nbt, slot).filter(|c| !c.is_empty()).or_else(|| (off == Some(true)).then_some(&*EMPTY))
}
/// Сдвиг координат мира, где снимали схему: по взаимным ссылкам панелей, а без них — по
/// блокам, которые помнят своё место.
fn panel_origin(stage: &Stage) -> Option<IVec3> {
    let gauges: Vec<(IVec3, Vec<IVec3>, Vec<IVec3>)> = stage
        .cells
        .iter()
        .filter(|(_, c)| c.block() == "create:factory_gauge")
        .map(|(p, c)| {
            let all = |k: &str| SLOTS.iter().filter_map(|s| sub(&c.nbt, s)).flat_map(|c| list(c, k)).filter_map(|t| point(Some(t))).collect::<Vec<_>>();
            (ivec(*p), [all("TargetedBy"), all("TargetedByLinks")].concat(), all("Targeting"))
        })
        .collect();
    let mut best: Option<(usize, IVec3)> = None;
    for (g, by, _) in &gauges {
        for q in by {
            for (p, _, to) in &gauges {
                let s = *q - *p;
                if !to.contains(&(*g + s)) {
                    continue;
                }
                let score = gauges.iter().flat_map(|x| &x.1).filter(|q| stage.cells.get(&(**q - s).to_array()).is_some_and(|c| !c.air())).count();
                if best.is_none_or(|b| b.0 < score) {
                    best = Some((score, s));
                }
            }
        }
    }
    best.map(|b| b.1).or_else(|| stage.cells.iter().find_map(|(p, c)| Some(point(c.nbt.get(&"LastKnownPos".into()))? - ivec(*p))))
}
fn slot_name(v: Option<&Value>) -> Option<&'static str> {
    match v? {
        Value::String(s) => SLOTS.into_iter().find(|n| s.eq_ignore_ascii_case(n)),
        v => SLOTS.get(v.as_u64()? as usize).copied(),
    }
}
/// Панель вместе с командами `panel` (`FactoryPanelBehaviour`).
fn panel(o: &Of, slot: &str, was: &Compound) -> Compound {
    let mut out = Compound::new();
    let mut filter = item_of(was.get(&"Filter".into()));
    for k in ["FilterAmount", "RecipeOutput"] {
        put(&mut out, k, Tag::Int(int(was, k)));
    }
    let mut on: BTreeMap<&str, bool> = ["UpTo", "Satisfied", "PromisedSatisfied", "Waiting", "RedstonePowered"].into_iter().map(|k| (k, int(was, k) != 0)).collect();
    put(&mut out, "RecipeAddress", text(&string(was, "RecipeAddress")));
    if let Some(t) = was.get(&"Freq".into()) {
        put(&mut out, "Freq", t.clone());
    }
    // В схеме координаты мира, где её снимали; сдвиг — от этого же блока.
    let shift = panel_origin(o.stage());
    let mut links: Vec<(IVec3, usize, i32, i32, bool)> = vec![];
    for (k, link) in [("TargetedBy", false), ("TargetedByLinks", true)] {
        for t in list(was, k) {
            let Tag::Compound(c) = t else { continue };
            let Some(at) = point(Some(t)).zip(shift).map(|(a, s)| a - s) else { continue };
            links.push((at, int(c, "Slot").clamp(0, 3) as usize, int(c, "Amount"), num(c, "ArrowBending").unwrap_or(-1.0) as i32, link));
        }
    }
    for (_, a) in calls(o.cell, "panel") {
        if slot_name(a.get("slot")) != Some(slot) {
            continue;
        }
        let target = |v: Option<&Value>| -> Option<(IVec3, usize)> {
            let l = v?.as_array()?;
            let n = |i: usize| l.get(i).and_then(Value::as_i64).map(|v| v as i32);
            Some((IVec3::new(n(0)?, n(1)?, n(2)?), l.get(3).and_then(|v| slot_name(Some(v))).and_then(|n| SLOTS.iter().position(|s| *s == n)).unwrap_or(0)))
        };
        if let Some((at, s)) = target(a.get("connect")) {
            links.retain(|l| (l.0, l.1) != (at, s));
            let link = !o.at(at).starts_with("create:factory_gauge");
            links.push((at, s, 1, -1, link));
        }
        match a.get("disconnect") {
            Some(Value::Bool(true)) => links.clear(),
            v => {
                if let Some(t) = target(v) {
                    links.retain(|l| (l.0, l.1) != t);
                }
            }
        }
        if let Some(b) = a.get("bend").and_then(Value::as_i64) {
            let src = target(a.get("source"));
            for l in links.iter_mut().filter(|l| src.is_none_or(|s| (l.0, l.1) == s)) {
                l.3 = b as i32;
            }
        }
        if let Some(n) = a.get("count").and_then(Value::as_i64) {
            put(&mut out, "FilterAmount", Tag::Int(n as i32));
        }
        if let Some(v) = a.get("item") {
            filter = Stack::of(v).ok().filter(|s| !s.is_empty());
        }
        for (k, name) in [("powered", "RedstonePowered"), ("satisfied", "Satisfied"), ("waiting", "Waiting"), ("promised", "PromisedSatisfied")] {
            if let Some(v) = a.get(k).and_then(Value::as_bool) {
                on.insert(name, v);
            }
        }
    }
    for (k, v) in on {
        put(&mut out, k, flag(v));
    }
    if let Some(n) = filter.and_then(|s| o.nbt_of(&s)) {
        put(&mut out, "Filter", Tag::Compound(n));
    }
    for (k, link) in [("TargetedBy", false), ("TargetedByLinks", true)] {
        let l = links
            .iter()
            .filter(|l| l.4 == link)
            .map(|l| {
                let mut at = Compound::new();
                put(&mut at, "pos", Tag::IntArray(o.f.lifted(l.0.to_array()).to_vec()));
                put(&mut at, "slot", text(SLOTS[l.1]));
                let mut c = Compound::new();
                put(&mut c, "position", Tag::Compound(at));
                put(&mut c, "amount", Tag::Int(l.2));
                put(&mut c, "arrow_bending", Tag::Int(l.3));
                Tag::Compound(c)
            })
            .collect();
        put(&mut out, k, Tag::List(l));
    }
    out
}

// ───────────────────────── механический сборщик ─────────────────────────

type Grid = BTreeMap<(i32, i32), Option<Stack>>;
#[derive(Clone, Default)]
pub struct Craft {
    slot: Option<Stack>,
    phase: i32,
    count: f32,
    grid: Grid,
    before: Grid,
}
const IDLE: i32 = 0;
const ACCEPTING: i32 = 1;
const ASSEMBLING: i32 = 2;
const EXPORTING: i32 = 3;
const WAITING: i32 = 4;
const CRAFTING: i32 = 5;
/// Ход сборщиков сцены (`MechanicalCrafterBlockEntity.tick`) от первой команды до этого тика.
pub fn crafters(stage: &Stage) -> BTreeMap<P, Craft> {
    let all: BTreeMap<P, &Cell> = stage.cells.iter().filter(|(_, c)| c.block() == "create:mechanical_crafter").map(|(p, c)| (*p, c)).collect();
    let mut m: BTreeMap<P, Craft> = all
        .iter()
        .map(|(p, c)| (*p, Craft { slot: sub(&c.nbt, "Inventory").and_then(|i| list(i, "Items").first()).and_then(|t| item_of(Some(t))), ..Craft::default() }))
        .collect();
    let mut events: Vec<(u32, P, &Call)> = all.iter().flat_map(|(p, c)| c.calls.iter().map(|(t, c)| (*t, *p, c))).collect();
    let Some(first) = events.iter().map(|e| e.0).min() else { return m };
    events.sort_by_key(|e| e.0);
    // Куда сборщик отдаёт (`getTargetingCrafter`).
    let next: BTreeMap<P, P> = all
        .iter()
        .filter_map(|(p, c)| {
            let to = (ivec(*p) + crate::crafter::output_of(&c.state)?.0).to_array();
            let t = all.get(&to)?;
            let back = ivec(to) + crate::crafter::output_of(&t.state)?.0;
            (prop(&t.state, "facing") == prop(&c.state, "facing") && back.to_array() != *p).then_some((*p, to))
        })
        .collect();
    let root = |mut p: P| {
        for _ in 0..81 {
            match next.get(&p) {
                Some(n) => p = *n,
                None => break,
            }
        }
        p
    };
    let covered = |p: &P| all[p].data.get("Cover").and_then(Value::as_bool).unwrap_or_else(|| int(&all[p].nbt, "Cover") != 0);
    let mut goal: BTreeMap<P, Stack> = BTreeMap::new();
    let mut ev = events.into_iter().peekable();
    for t in first..=stage.time {
        let mut start: Vec<(P, bool)> = vec![];
        while let Some((_, p, c)) = ev.next_if(|e| e.0 <= t) {
            match c {
                Call::Put { item, .. } => m.get_mut(&p).into_iter().for_each(|c| c.slot = Some(item.clone())),
                Call::Take => m.get_mut(&p).into_iter().for_each(|c| c.slot = None),
                Call::Machine { call, args } => match call.as_str() {
                    "insert" => m.get_mut(&p).into_iter().for_each(|c| c.slot = args.get("item").and_then(|v| Stack::of(v).ok()).filter(|s| !s.is_empty())),
                    "craft_result" => {
                        if let Some(s) = args.get("item").and_then(|v| Stack::of(v).ok()) {
                            goal.insert(root(p), s);
                        }
                    }
                    "craft" => start.push((root(p), true)),
                    "eject_grid" => m.get_mut(&p).into_iter().for_each(|c| *c = Craft::default()),
                    _ => {}
                },
                _ => {}
            }
        }
        if t % 10 == 0 {
            start.extend(all.keys().filter(|p| !next.contains_key(*p)).map(|p| (*p, false)));
        }
        for (r, forced) in start {
            let group: Vec<P> = all.keys().copied().filter(|p| root(*p) == r).collect();
            let ready = group.iter().all(|p| m[p].phase == IDLE && all[p].rpm != 0.0) && group.iter().any(|p| m[p].slot.is_some());
            if !ready || !forced && !group.iter().all(|p| m[p].slot.is_some() || covered(p)) {
                continue;
            }
            for p in &group {
                let first = !next.values().any(|n| n == p);
                let Some(c) = m.get_mut(p) else { continue };
                c.grid = BTreeMap::from([((0, 0), c.slot.take())]);
                (c.phase, c.count) = if first { (ASSEMBLING, 1.0) } else { (ACCEPTING, 0.0) };
            }
        }
        if t == stage.time {
            break;
        }
        for p in all.keys() {
            let step = all[p].rpm.abs().clamp(4.0, 250.0);
            let Some(c) = m.get_mut(p) else { continue };
            if c.phase == IDLE || c.phase == ACCEPTING || c.phase == WAITING {
                continue;
            }
            c.count -= step;
            if c.count >= 0.0 {
                continue;
            }
            match (c.phase, next.get(p)) {
                (ASSEMBLING, Some(_)) => {
                    c.phase = EXPORTING;
                    c.count = if c.grid.values().all(Option::is_none) { 0.0 } else { 1000.0 };
                }
                (ASSEMBLING, None) => match goal.get(p) {
                    Some(s) => {
                        c.before = std::mem::replace(&mut c.grid, BTreeMap::from([((0, 0), Some(s.clone()))]));
                        (c.phase, c.count) = (CRAFTING, 2000.0);
                    }
                    None => *c = Craft::default(),
                },
                (EXPORTING, Some(to)) => {
                    // `GroupedItems.mergeOnto`.
                    let (dx, dy) = crate::crafter::output_of(&all[p].state).map_or((0, 0), |o| o.1);
                    let g = std::mem::take(&mut c.grid);
                    c.phase = WAITING;
                    if let Some(t) = m.get_mut(to) {
                        t.grid.extend(g.into_iter().map(|((x, y), s)| ((x + dx, y + dy), s)));
                    }
                    if next.iter().filter(|(_, n)| *n == to).all(|(q, _)| m[q].phase == WAITING)
                        && let Some(t) = m.get_mut(to)
                    {
                        (t.phase, t.count) = (ASSEMBLING, 1.0);
                    }
                }
                _ => {
                    let r = *p;
                    for q in all.keys().copied().filter(|q| root(*q) == r).collect::<Vec<_>>() {
                        m.insert(q, Craft::default());
                    }
                }
            }
        }
    }
    m
}
fn crafter(o: &Of) -> Compound {
    let mut c = Compound::new();
    let craft = o.f.crafters.get(&o.p).cloned().unwrap_or_default();
    o.slot(&mut c, "Inventory", craft.slot.as_ref());
    for (k, g) in [("GroupedItems", &craft.grid), ("BeforeCraft", &craft.before)] {
        let l = g
            .iter()
            .map(|((x, y), s)| {
                let mut e = Compound::new();
                put(&mut e, "X", Tag::Int(*x));
                put(&mut e, "Y", Tag::Int(*y));
                o.slot(&mut e, "Item", s.as_ref());
                Tag::Compound(e)
            })
            .collect();
        put(&mut c, k, Tag::List(l));
    }
    put(&mut c, "Phase", Tag::Int(craft.phase));
    put(&mut c, "CountDown", Tag::Int(craft.count as i32));
    put(&mut c, "Cover", flag(o.data("Cover").and_then(Value::as_bool).unwrap_or_else(|| int(o.was, "Cover") != 0)));
    c
}
