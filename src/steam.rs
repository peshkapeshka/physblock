//! Create (MIT) — BoilerData.evaluate, WhistleBlock.getAttachedDirection, WhistleBlockEntity.tick.
//! Котёл Create (MIT) — BoilerData, BoilerFluidHandler, BoilerHeater, BoilerHeaters,
//! FluidTankBlockEntity, FluidTankRenderer.renderAsBoiler, BoilerDisplaySource,
//! BlockHelper.isNotUnheated, AllPartialModels, AllBlocks.
use super::*;
use crate::{
    flapdisplay::{Board, Layout, Section},
    kinetics::{block_of, prop},
    transport::state_at,
};
use mod_api::{Compound, Tag};
use std::collections::HashMap;

pub(crate) const KEY: &str = "PbBoiler";
pub(crate) const GAUGE: &str = "create:block/steam_engine/gauge";
pub(crate) const DIAL: &str = "create:block/steam_engine/gauge_dial";
const SIDES: [IVec3; 6] = [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z, IVec3::Y, IVec3::NEG_Y];
const SAMPLE_RATE: u8 = 5;
const LABELS: [&str; 3] = ["size", "water", "heat"];
/// Ширина подписей на языке этой игры: `labelWidthOf` считает её на стороне сервера, а в
/// одиночной игре язык у них общий. На отдельном сервере — английские `Size`, `Water`, `Heat`.
static WIDTHS: std::sync::Mutex<[usize; 3]> = std::sync::Mutex::new([4, 5, 4]);

fn widths() -> [usize; 3] {
    *WIDTHS.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn client_tick(host: &dyn ClientHost) {
    let w = LABELS.map(|l| host.translate(&format!("create.boiler.{l}")).map_or(4, |s| s.chars().count()));
    *WIDTHS.lock().unwrap_or_else(|e| e.into_inner()) = w;
}

fn label(key: &str, args: &[String]) -> String {
    crate::displaylink::tr_json(&format!("create.boiler.{key}"), args)
}

#[derive(Default, Clone, Copy)]
struct Status {
    size: i32,
    /// Размер по x и по z.
    width: i32,
    depth: i32,
    /// Какую долю мощности котёл теряет.
    loss: f32,
    heat: i32,
    passive: bool,
    engines: i32,
    /// Прочие потребители пара (`api::heat::steam_consumer`).
    others: i32,
    whistles: i32,
    water: f32,
}
impl Status {
    fn active(self) -> bool {
        self.users() > 0 || self.whistles > 0
    }
    fn users(self) -> i32 {
        self.engines + self.others
    }
    fn can_whistle(self) -> bool {
        self.active() && (self.passive || self.heat > 0)
    }
    fn limits(self) -> [i32; 3] {
        [(self.size / 4).min(18), ((self.water.ceil() as i32) / 10).min(18), self.heat.max(self.passive as i32)]
    }
    fn level(self) -> i32 {
        let [size, water, _] = self.limits();
        size.min(water).min(self.heat)
    }
    fn passive(self) -> bool {
        let [size, water, _] = self.limits();
        self.passive && size > 0 && water > 0
    }
    fn efficiency(self) -> f32 {
        if self.users() == 0 {
            return 0.;
        }
        let share = if self.passive() { 0.125 / self.users() as f32 } else { (self.level() as f32 / self.users() as f32).min(1.) };
        share * (1. - self.loss)
    }
    fn pressure(self) -> f32 {
        if self.passive() { 0.125 } else { self.level() as f32 / self.limits()[0].max(1) as f32 }
    }
    fn status(self) -> String {
        if self.passive() {
            return label("passive", &[]);
        }
        match self.level() {
            0 => label("idle", &[]),
            18 => label("max_lvl", &[]),
            n => label("lvl", &[n.to_string()]),
        }
    }
    fn bars(self, index: usize) -> Vec<(String, &'static str)> {
        let values = self.limits();
        let min = *values.iter().min().unwrap();
        let max = *values.iter().max().unwrap();
        let n = values[index];
        let end = ((max / 5 + 1) * 5).min(18);
        [((min - 1).max(0), "dark_green"), (min.min(1), "green"), (n - min, "dark_green"), (max - n, "dark_red"), (end - max, "dark_gray")]
            .into_iter()
            .filter(|(count, _)| *count > 0)
            .map(|(count, color)| ("|".repeat(count as usize), color))
            .collect()
    }
    fn lines(self, board: bool) -> Vec<Vec<String>> {
        let values = self.limits();
        let min = *values.iter().min().unwrap() as usize;
        let max = *values.iter().max().unwrap() as usize;
        let mut lines = vec![vec![label(if board { "status" } else { "status_short" }, &[self.status()])]];
        let wide = widths();
        let most = wide.into_iter().max().unwrap_or(0);
        for (i, value) in values.into_iter().enumerate() {
            let n = value as usize;
            if board {
                lines.push(vec![format!(r#"["{}",{}]"#, " ".repeat(most - wide[i]), label(LABELS[i], &[])), format!("{}{}{}", "█".repeat(min), "▒".repeat(n - min), "░".repeat(max - n))]);
            } else {
                let mut line = vec![label(LABELS[i], &[]), label(&format!("{}_dots", LABELS[i]), &[])];
                for (bars, color) in self.bars(i) {
                    line.push(format!(r#"{{"text":"{bars}","color":"{color}"}}"#));
                }
                lines.push(vec![format!(r#"["",{}]"#, line.join(","))]);
            }
        }
        lines
    }
    fn tag(self) -> Tag {
        let mut t = Compound::new();
        for (k, v) in [("Size", self.size), ("Width", self.width), ("Depth", self.depth), ("ActiveHeat", self.heat), ("Engines", self.engines), ("SimVents", self.others), ("Whistles", self.whistles)] {
            t.insert(k.into(), Tag::Int(v));
        }
        t.insert("PassiveHeat".into(), Tag::Byte(self.passive as i8));
        t.insert("Supply".into(), Tag::Float(self.water.to_bits()));
        t.insert("Loss".into(), Tag::Float(self.loss.to_bits()));
        Tag::Compound(t)
    }
    fn read(nbt: &Compound) -> Option<Self> {
        let Some(Tag::Compound(c)) = nbt.get(&KEY.into()) else { return None };
        let int = |k: &str| match c.get(&k.into()) {
            Some(Tag::Int(n)) => *n,
            _ => 0,
        };
        let float = |k: &str| match c.get(&k.into()) {
            Some(Tag::Float(f)) => f32::from_bits(*f).max(0.),
            _ => 0.,
        };
        let (water, loss) = (float("Supply"), float("Loss").min(1.));
        let width = int("Width").clamp(1, 32);
        Some(Self {
            size: int("Size").clamp(0, 288),
            width,
            // У записей до лежачих баков глубины нет: там она равна ширине.
            depth: if int("Depth") > 0 { int("Depth").min(32) } else { width },
            loss,
            heat: int("ActiveHeat").clamp(0, 18),
            engines: int("Engines").max(0),
            others: int("SimVents").max(0),
            whistles: int("Whistles").max(0),
            water,
            passive: matches!(c.get(&"PassiveHeat".into()), Some(Tag::Byte(1))),
        })
    }
}

#[derive(Default)]
struct Boiler {
    status: Status,
    samples: [f32; 10],
    index: usize,
    countdown: u8,
    gathered: u32,
    dirty: bool,
    last_tick: i64,
}
impl Boiler {
    fn sample(&mut self) {
        self.countdown = self.countdown.saturating_sub(1);
        if self.countdown > 0 {
            return;
        }
        self.countdown = SAMPLE_RATE;
        let rate = std::mem::take(&mut self.gathered) as f32 / SAMPLE_RATE as f32;
        self.samples[self.index] = rate;
        self.index = (self.index + 1) % self.samples.len();
        self.status.water = if self.index == 0 { self.samples.iter().copied().fold(0., f32::max) } else { self.status.water.max(rate) };
    }
}
type Boilers = HashMap<(String, IVec3), Boiler>;
static BOILERS: LazyLock<Mutex<Boilers>> = LazyLock::new(|| Mutex::new(HashMap::new()));
fn boilers() -> std::sync::MutexGuard<'static, Boilers> {
    BOILERS.lock().unwrap_or_else(|e| e.into_inner())
}
pub(crate) fn clear() {
    boilers().clear()
}
pub(crate) fn changed(dim: &str, p: IVec3) {
    for ((d, q), b) in boilers().iter_mut() {
        let delta = p - *q;
        // Бак длинный только в одну сторону.
        let near = delta.to_array().into_iter().filter(|v| (-1..=3).contains(v)).count();
        if d == dim && near >= 2 && delta.to_array().iter().all(|v| (-1..=32).contains(v)) {
            b.dirty = true;
        }
    }
}
pub(crate) fn active(dim: &str, cells: &[IVec3]) -> bool {
    cells.first().is_some_and(|p| boilers().get(&(dim.to_owned(), *p)).is_some_and(|b| b.status.active()))
}
pub(crate) fn supply(dim: &str, cells: &[IVec3], water: bool, n: u32, simulate: bool) -> Option<u32> {
    let mut map = boilers();
    let b = map.get_mut(&(dim.to_owned(), *cells.first()?))?;
    if !b.status.active() {
        return None;
    }
    if !water {
        return Some(0);
    }
    if !simulate {
        b.gathered = b.gathered.saturating_add(n)
    }
    Some(n)
}
fn status(host: &dyn Host, dim: &str, level: LevelRef, p: IVec3) -> Status {
    let cells = fluids::tank_cells_at(host, level, p);
    let Some(base) = cells.first() else { return Status::default() };
    boilers().get(&(dim.to_owned(), *base)).map(|b| b.status).unwrap_or(Status { size: cells.len() as i32, ..Status::default() })
}
pub(crate) fn efficiency(host: &dyn Host, dim: &str, level: LevelRef, tank: IVec3) -> f32 {
    status(host, dim, level, tank).efficiency()
}

fn heat(state: &str) -> i32 {
    if let Some(h) = crate::api::heat::of(state) {
        return h as i32 - 1;
    }
    match block_of(state) {
        burner::BURNER => match burner::heat_of(state) {
            0 => -1,
            1 => 0,
            4 => 2,
            _ => 1,
        },
        burner::LIT | "minecraft:magma_block" | "minecraft:lava" | "minecraft:fire" | "minecraft:soul_fire" => 0,
        "minecraft:campfire" | "minecraft:soul_campfire" if prop(state, "lit") == Some("true") => 0,
        _ => -1,
    }
}
fn evaluate(host: &mut dyn ServerHost, level: LevelRef, p: IVec3, nbt: &mut Compound) -> Status {
    let cells = fluids::tank_cells_at(host, level, p);
    let own = crate::api::fluids::lying(block_of(&state_at(host, level, p)));
    let mut s = Status { size: cells.len() as i32, width: 1, depth: 1, loss: own.map_or(0., |l| 1. - l.power), ..Status::default() };
    for &q in &cells {
        if q.y == p.y {
            s.width = s.width.max(q.x - p.x + 1);
            s.depth = s.depth.max(q.z - p.z + 1);
            let h = heat(&state_at(host, level, q - IVec3::Y));
            s.heat += h.max(0);
            s.passive |= h == 0;
        }
        for d in SIDES {
            let neighbor = q + d;
            if cells.contains(&neighbor) {
                continue;
            }
            let state = state_at(host, level, neighbor);
            if block_of(&state) == engine::ID && engine::facing(&state) == d {
                s.engines += 1;
            } else if crate::api::heat::consumes(&state) {
                s.others += 1;
            } else if block_of(&state) == whistle::ID && whistle::attached(&state) == -d {
                s.whistles += 1;
            }
        }
    }
    if let Some(l) = own {
        s.heat = ((s.heat as f32 * l.heat).floor() as i32).clamp(0, 18);
    }
    s.passive &= s.heat == 0;
    if s.active() {
        fluids::close_windows(host, level, &cells, nbt);
    }
    s
}
pub(crate) fn tick(host: &mut dyn ServerHost, dim: &str, level: LevelRef, p: IVec3, now: i64, nbt: &mut Compound) -> bool {
    let key = (dim.to_owned(), p);
    let mut b = boilers().remove(&key).unwrap_or_else(|| {
        let status = Status::read(nbt).unwrap_or_default();
        Boiler { samples: [status.water.floor(); 10], status, dirty: true, ..Boiler::default() }
    });
    if b.dirty || now - b.last_tick != 1 || now % 100 == 0 {
        let mut next = evaluate(host, level, p, nbt);
        if !next.active() || next.size != b.status.size {
            b = Boiler::default()
        } else {
            next.water = b.status.water;
        }
        b.status = next;
        b.dirty = false;
    }
    b.last_tick = now;
    if b.status.active() {
        b.sample();
        if b.countdown == SAMPLE_RATE {
            if !fluids::boils(block_of(&state_at(host, level, p))) {
                b.status.water = 200.; // BoilerData.tick, waterSupplyPerLevel * 20
            }
            if b.status.level() == 18 && !crate::plot::in_area(p.x, p.z) {
                crate::advancements::owned_event(&*host, level, nbt, crate::advancements::Builtin::SteamEngineMaxed);
            }
        }
    }
    let tag = b.status.tag();
    let dirty = nbt.get(&KEY.into()) != Some(&tag);
    if dirty {
        nbt.insert(KEY.into(), tag);
    }
    boilers().insert(key, b);
    dirty
}
pub(crate) fn pitch_changed(
    host: &dyn ServerHost,
    level: LevelRef,
    changed: IVec3,
    state: &str,
    new_pitch: i32,
) {
    let tank = changed + whistle::attached(state);
    let cells = fluids::tank_cells_at(host, level, tank);
    let Some(base) = cells.first() else { return };
    let Some(owner) = host.block_entity(level, base.to_array()).and_then(|be| be.data(host))
        .filter(crate::advancements::has_owner)
    else {
        return;
    };
    let mut pitches = std::collections::HashSet::new();
    for cell in cells {
        for d in SIDES {
            let p = cell + d;
            let other = state_at(host, level, p);
            if block_of(&other) != whistle::ID || whistle::attached(&other) != -d {
                continue;
            }
            let pitch = if p == changed {
                new_pitch
            } else if let Some(data) = host.block_entity(level, p.to_array()).and_then(|be| be.data(host)) {
                whistle::pitch(&data)
            } else {
                continue;
            };
            pitches.insert(whistle::pitch_id(&other, pitch));
        }
    }
    if pitches.len() >= 12 {
        crate::advancements::owned_event(host, level, &owner, crate::advancements::Builtin::PipeOrgan);
    }
}

pub(crate) fn sweep(host: &dyn Host, dim: &str, level: LevelRef) {
    boilers().retain(|(d, p), _| {
        if d != dim {
            return true;
        }
        let s = state_at(host, level, *p);
        fluids::is_base(&s)
    });
}

fn no_space() -> [String; 2] {
    ["not_enough_space", "for_boiler_status"].map(|k| crate::displaylink::tr_json(&format!("create.display_source.boiler.{k}"), &[]))
}

pub(crate) fn boiler_text(host: &dyn Host, dim: &str, l: LevelRef, p: IVec3, rows: i32, book: bool) -> Vec<String> {
    if rows < 2 {
        return vec![format!("[{},{}]", no_space()[0], no_space()[1])];
    }
    if rows < 4 {
        return no_space().to_vec();
    }
    let lines: Vec<_> = status(host, dim, l, p).lines(false).into_iter().map(|x| if x.len() == 1 { x.concat() } else { format!("[\"\",{}]", x.join(",")) }).collect();
    if book {
        vec![format!(r#"["",{},{}]"#, lines[0], lines[1..].iter().map(|l| format!(r#""\n",{l}"#)).collect::<Vec<_>>().join(","))]
    } else {
        lines
    }
}
pub(crate) fn boiler_flap_text(host: &dyn Host, dim: &str, l: LevelRef, p: IVec3, rows: i32, cols: i32) -> Vec<Vec<String>> {
    let lines = status(host, dim, l, p).lines(true);
    if rows < 4 || cols * 7 < 42 + lines[1][1].chars().count() as i32 * 9 {
        return no_space().map(|s| vec![s]).to_vec();
    }
    lines
}
pub(crate) fn boiler_layout(b: &Board, layout: &mut Layout, line: usize, short: bool) {
    if line == 0 || short {
        if !layout.is("Default") {
            *layout = Layout::default_for(b.max_chars(0))
        }
    } else if !layout.is("Boiler") {
        let label = widths().into_iter().max().unwrap_or(0) as f32 * 7.;
        layout.configure(
            "Boiler",
            vec![
                Section::new(label, "alphabet", false, true),
                Section::new(b.max_chars(1) as f32 * 7. - label, "pixel", false, false).wide_flaps(),
            ],
        );
    }
}
pub(crate) fn can_whistle(host: &dyn ClientHost, level: LevelRef, tank: IVec3) -> bool {
    let Some(base) = fluids::tank_base_at(host, level, tank) else { return false };
    host.block_entity(level, base.to_array()).and_then(|be| be.data(host))
        .and_then(|nbt| Status::read(&nbt)).is_some_and(Status::can_whistle)
}

pub(crate) fn client_boiler(host: &dyn ClientHost, tank: IVec3) -> Option<(IVec3, i32)> {
    let level = host.local_player()?.entity().level(host)?;
    let base = fluids::tank_base_at(host, level, tank)?;
    let status = Status::read(&host.block_entity(level, base.to_array())?.data(host)?)?;
    (status.engines > 0).then_some((base, status.engines))
}

/// `BoilerData.addToGoggleTooltip`: показан ли котёл (иначе бак показывает жидкость).
pub(crate) fn goggles(host: &dyn ClientHost, p: IVec3, tip: &mut crate::goggles::Tip) -> bool {
    use crate::goggles::{AQUA, BLUE, DARK_GRAY, DARK_GREEN, DARK_RED, GRAY, GREEN, WHITE, fill, number, tr};
    let status = || {
        let l = host.local_player()?.entity().level(host)?;
        if !fluids::boils(block_of(&state_at(host, l, p))) {
            return None;
        }
        let base = fluids::tank_base_at(host, l, p)?;
        Status::read(&host.block_entity(l, base.to_array())?.data(host)?)
    };
    let Some(s) = status().filter(|s| s.active()) else { return false };
    let level = if s.passive() {
        tr(host, "boiler.passive")
    } else {
        match s.level() {
            0 => tr(host, "boiler.idle"),
            18 => tr(host, "boiler.max_lvl"),
            n => tr(host, "boiler.lvl").replace("%1$s", &n.to_string()),
        }
    };
    tip.push(0, fill(&tr(host, "boiler.status"), WHITE, &[(level, GREEN)]));
    for (i, key) in ["size", "water", "heat"].into_iter().enumerate() {
        let mut line = vec![(tr(host, &format!("boiler.{key}")), GRAY), (tr(host, &format!("boiler.{key}_dots")), DARK_GRAY)];
        line.extend(s.bars(i).into_iter().map(|(bars, color)| {
            (bars, match color {
                "green" => GREEN,
                "dark_green" => DARK_GREEN,
                "dark_red" => DARK_RED,
                _ => DARK_GRAY,
            })
        }));
        tip.push(1, line);
    }
    if s.users() == 0 {
        return true;
    }
    tip.blank();
    let limits = s.limits();
    if limits[0] > 0 && limits[1] == 0 && limits[2] > 0 {
        let mb = tr(host, "generic.unit.millibuckets");
        tip.push(0, vec![(tr(host, "boiler.water_input_rate"), GRAY)]);
        // `waterSupplyPerLevel` = 10.
        let per_tick = tr(host, "boiler.per_tick").replace("%1$s", &format!("10{mb}"));
        tip.push(1, vec![(format!("{}{mb}", number(host, s.water as f64)), BLUE), (" / ".into(), GRAY), (per_tick, DARK_GRAY)]);
        return true;
    }
    if s.others > 0 {
        // `BoilerDataMixin` Aeronautics: мощность котла и кто сколько её берёт.
        let stress = tr(host, "generic.unit.stress");
        let total = if s.passive() { 0.125 } else { 1.0 } * 16384.0 * s.level().max(1) as f64;
        let share = if s.passive() { s.efficiency() / 0.125 } else { s.efficiency() } as f64;
        tip.push(0, vec![(tr(host, "tooltip.capacityProvided"), GRAY)]);
        tip.push(1, vec![(format!("{}{stress}", number(host, total)), AQUA)]);
        let used = |n: i32| total * share * n as f64 / s.level().max(1) as f64;
        let own = |key: &str| host.translate(key).unwrap_or_else(|| key.to_owned());
        if used(s.users()) > 0.0 {
            tip.push(0, vec![(own("aeronautics.tooltip.capacity_used"), GRAY)]);
        }
        let engines = if s.engines == 1 { tr(host, "boiler.via_one_engine") } else { tr(host, "boiler.via_engines").replace("%1$s", &s.engines.to_string()) };
        let vents = if s.others == 1 { own("aeronautics.boiler.via_one_vent") } else { own("aeronautics.boiler.via_vents").replace("%1$s", &s.others.to_string()) };
        for (n, via) in [(s.engines, engines), (s.others, vents)] {
            if used(n) > 0.0 {
                tip.push(1, vec![(format!("{}{stress} ", number(host, used(n))), AQUA), (via, DARK_GRAY)]);
            }
        }
        return true;
    }
    let su = s.efficiency() as f64 * 16384.0 * s.level().max(s.engines) as f64;
    let via = match s.engines {
        1 => tr(host, "boiler.via_one_engine"),
        n => tr(host, "boiler.via_engines").replace("%1$s", &n.to_string()),
    };
    tip.push(0, vec![(tr(host, "tooltip.capacityProvided"), GRAY)]);
    tip.push(1, vec![(format!("{}{} ", number(host, su), tr(host, "generic.unit.stress")), AQUA), (via, DARK_GRAY)]);
    true
}

#[derive(Default)]
struct Dial {
    last: i64,
    prev: f32,
    current: f32,
}
static GAUGES: LazyLock<Mutex<HashMap<IVec3, Dial>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
pub(crate) fn clear_client() {
    GAUGES.lock().unwrap_or_else(|e| e.into_inner()).clear()
}
pub(crate) fn render(host: &dyn ClientHost, e: &mut mod_api::BlockEntitySubmitEvent<'_>) {
    let Some(s) = Status::read(&e.entity.nbt).filter(|s| s.active()) else { return };
    let Some(l) = host.local_player().and_then(|u| u.entity().level(host)) else { return };
    let p = IVec3::from_array(e.pos);
    let draw = &mut *e.draw;
    let now = crate::create::game_time(&*draw);
    let progress = {
        let mut map = GAUGES.lock().unwrap_or_else(|e| e.into_inner());
        let gauge = map.entry(p).or_default();
        if gauge.last != now {
            gauge.prev = gauge.current;
            gauge.current += (s.pressure() - gauge.current) * 0.125;
            gauge.last = now;
        }
        gauge.prev + (gauge.current - gauge.prev) * draw.partial()
    };
    let (half_x, half_z) = (s.width as f32 * 0.5, s.depth as f32 * 0.5);
    for d in &SIDES[..4] {
        let half = if d.x != 0 { half_x } else { half_z };
        let center = p.as_dvec3() + DVec3::new(half_x as f64, 0.5, half_z as f64) + d.as_dvec3() * (half as f64 + 0.25);
        let radius = DVec3::new(0.125 + 0.5 * d.z.abs() as f64, 0.375, 0.125 + 0.5 * d.x.abs() as f64);
        let lo = center - radius;
        let hi = center + radius;
        let mut blocked = false;
        for x in lo.x.floor() as i32..=hi.x.floor() as i32 {
            for z in lo.z.floor() as i32..=hi.z.floor() as i32 {
                let q = IVec3::new(x, p.y, z);
                if let Some(boxes) = mech::cell_boxes(host, l, q) {
                    blocked |= boxes.iter().any(|b| (0..3).all(|i| q[i] as f64 + b[i] < hi[i] && q[i] as f64 + b[i + 3] > lo[i]));
                }
            }
        }
        if blocked {
            continue;
        }
        draw.push();
        draw.translate([half_x, 0.5, half_z]);
        draw.rotate_about([0., 1., 0.], transport::horizontal_angle(*d) - 90., [0.; 3]);
        draw.translate([half - 0.875, -0.5, -0.5]);
        create::draw_model(draw, GAUGE, &[], None);
        draw.rotate_about([1., 0., 0.], 90. - 145. * progress, [0., 0.375, 0.5]);
        create::draw_model(draw, DIAL, &[], None);
        draw.pop();
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn whistle_only_needs_heat_and_an_active_boiler() {
        let mut s = Status { size: 1, whistles: 1, ..Status::default() };
        assert!(s.active());
        assert!(!s.can_whistle());
        s.passive = true;
        assert!(s.can_whistle());
        assert_eq!(s.efficiency(), 0.);
        let mut tag = Compound::new();
        tag.insert(KEY.into(), s.tag());
        assert!(Status::read(&tag).unwrap().can_whistle());
        s.passive = false;
        s.heat = 1;
        assert!(s.can_whistle());
        s.whistles = 0;
        assert!(!s.can_whistle());
    }
    #[test]
    fn sample_peak_expires_on_ring_wrap() {
        let mut b = Boiler::default();
        b.gathered = 46;
        b.sample();
        assert_eq!(b.status.limits()[1], 1);
        for _ in 0..94 {
            b.sample();
        }
        assert_eq!(b.status.water, 9.2);
        b.sample();
        assert_eq!(b.status.water, 0.);
    }
    #[test]
    fn engines_share_the_limiting_input() {
        let mut s = Status { size: 8, heat: 3, engines: 4, water: 30., ..Status::default() };
        assert_eq!(s.efficiency(), 0.5);
        s.water = 10.;
        assert_eq!(s.efficiency(), 0.25);
        s.heat = 0;
        s.passive = true;
        assert_eq!(s.efficiency(), 0.03125);
        s.water = 0.;
        assert_eq!(s.efficiency(), 0.);
    }
}
