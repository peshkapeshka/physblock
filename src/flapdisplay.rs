//! Механическое табло Create (`create:display_board`). Порт (Create, MIT): `FlapDisplayBlock`
//! (кинетика по оси `facing`, малая шестерня, состояния `up`/`down` — `updateColumn`,
//! `updateShape`, установка рядом с табло, клики: пустая рука, светящийся мешок чернил, бирка,
//! краситель), `FlapDisplayBlockEntity` (контроллер — верхний левый блок, `xSize`/`ySize`,
//! строки, цвета, свечение, строки «вручную», `getController`, `getLineIndexAt`,
//! `getMaxCharCount`, звуки щелчков), `FlapDisplayLayout`, `FlapDisplaySection` (секции,
//! прокрутка флапов, `refresh`, `tick`), `FlapDisplayRenderer` (буквы по ячейкам, крутящиеся
//! флапы, шестерня без вала), `DisplayBoardTarget` (приём текста от передатчика —
//! `accept_flap_text`, `is_reserved`).
//!
//! Данные контроллера сервер держит в карте (`BOARDS`) и пишет в NBT кинетической
//! блок-сущности в её тике (ключи Create: `Controller`, `XSize`, `YSize`, `CustomLine<j>`,
//! `GlowingLine<j>`, `Dye<j>`, `Display<i>`).

use crate::cfg;
use super::*;
use crate::{kinetics, transport};
use mod_api::{BlockEntityDrawContext, ClientHost, Compound, InteractionResult, Tag, Text};
use std::collections::HashMap;

pub(crate) const BOARD: &str = "create:display_board";
/// `FlapDisplaySection.MONOSPACE`, `WIDE_MONOSPACE`.
const MONOSPACE: f32 = 7.0;
const WIDE: f32 = 9.0;

// ───────────────────────── секции и строки ─────────────────────────

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Section {
    pub size: f32,
    pub cycle: String,
    pub single: bool,
    pub gap: bool,
    pub right: bool,
    pub wide: bool,
    /// `component.getString()`; None — текста не задавали.
    pub text: Option<String>,
}

/// Тик сцены, на котором строка сменилась.
const SINCE: &str = "PbSince";
/// Перелистывание строки в сцене: `FlapDisplaySection.tick` без памяти между кадрами.
fn scene_anim(host: &dyn ClientHost, s: &Section, age: Option<i32>) -> Anim {
    let options = cycle(host, &s.cycle);
    let text = s.shown().unwrap_or_default();
    let max = 4.max((options.len() as f32 * 1.75) as i32);
    let ticks = age.unwrap_or(i32::MAX / 2);
    let spinning = (0..s.cells())
        .map(|i| {
            let end = 5 + (i as i32 * 7919 + 13) % (max - 4).clamp(1, 24);
            ticks < end.min(max) && text.chars().nth(i).is_some_and(|c| c != ' ')
        })
        .collect();
    Anim { text, spinning, ticks, options }
}

impl Section {
    pub(crate) fn new(width: f32, cycle: &str, single: bool, gap: bool) -> Self {
        Section { size: width, cycle: cycle.into(), single, gap, right: false, wide: false, text: None }
    }

    pub(crate) fn right_aligned(mut self) -> Self {
        self.right = true;
        self
    }

    pub(crate) fn wide_flaps(mut self) -> Self {
        self.wide = true;
        self
    }

    /// Длина `spinning` (`singleFlap ? 1 : width / 7`).
    fn cells(&self) -> usize {
        if self.single { 1 } else { (self.size / MONOSPACE).max(0.0) as usize }
    }

    /// `refresh`: строка, которую показывают флапы.
    fn shown(&self) -> Option<String> {
        let t = self.text.as_ref()?;
        if self.single {
            return Some(t.clone());
        }
        let n = self.cells();
        let mut s = if self.right { t.trim().to_string() } else { t.clone() };
        s = s.to_uppercase();
        let s: String = s.chars().take(n).collect();
        let pad = " ".repeat(n - s.chars().count());
        Some(if self.right { pad + &s } else { s + &pad })
    }

    fn write(&self) -> Compound {
        let mut c = Compound::new();
        c.insert("Width".into(), Tag::Float(self.size.to_bits()));
        c.insert("Cycle".into(), Tag::String(self.cycle.as_str().into()));
        for (k, on) in [("RightAligned", self.right), ("SingleFlap", self.single), ("Gap", self.gap), ("Wide", self.wide)] {
            if on {
                c.insert(k.into(), Tag::Byte(1));
            }
        }
        if let Some(t) = &self.text {
            c.insert("Text".into(), Tag::String(t.as_str().into()));
        }
        c
    }

    fn read(c: &Compound) -> Self {
        let has = |k: &str| c.contains_key(&k.into());
        let width = match c.get(&"Width".into()) {
            Some(Tag::Float(f)) => f32::from_bits(*f),
            Some(Tag::Double(f)) => f64::from_bits(*f) as f32,
            Some(Tag::Int(i)) => *i as f32,
            _ => 0.0,
        };
        let s = |k: &str| match c.get(&k.into()) {
            Some(Tag::String(s)) => Some(s.to_string_lossy()),
            _ => None,
        };
        Section {
            size: width,
            cycle: s("Cycle").unwrap_or_default(),
            single: has("SingleFlap"),
            gap: has("Gap"),
            right: has("RightAligned"),
            wide: has("Wide"),
            text: s("Text"),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Layout {
    pub key: String,
    pub sections: Vec<Section>,
}

impl Layout {
    /// `loadDefault`.
    pub(crate) fn default_for(max: i32) -> Self {
        Layout { key: "Default".into(), sections: vec![Section::new(max as f32 * MONOSPACE, "alphabet", false, false)] }
    }

    pub(crate) fn is(&self, key: &str) -> bool {
        self.key == key
    }

    pub(crate) fn configure(&mut self, key: &str, sections: Vec<Section>) {
        self.key = key.into();
        self.sections = sections;
    }

    fn write(&self) -> Compound {
        let mut c = Compound::new();
        c.insert("Key".into(), Tag::String(self.key.as_str().into()));
        c.insert("Sections".into(), Tag::List(self.sections.iter().map(|s| Tag::Compound(s.write())).collect()));
        c
    }

    fn read(c: &Compound) -> Self {
        let key = match c.get(&"Key".into()) {
            Some(Tag::String(s)) => s.to_string_lossy(),
            _ => "Default".into(),
        };
        let sections = match c.get(&"Sections".into()) {
            Some(Tag::List(l)) => l
                .iter()
                .filter_map(|t| match t {
                    Tag::Compound(c) => Some(Section::read(c)),
                    _ => None,
                })
                .collect(),
            _ => Vec::new(),
        };
        Layout { key, sections }
    }
}

/// Данные блок-сущности табло.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Board {
    pub controller: bool,
    pub x: i32,
    pub y: i32,
    pub dye: Vec<Option<usize>>,
    pub glowing: Vec<bool>,
    pub manual: Vec<bool>,
    lines: Option<Vec<Layout>>,
}

impl Default for Board {
    fn default() -> Self {
        Board { controller: false, x: 1, y: 1, dye: vec![None; 2], glowing: vec![false; 2], manual: vec![false; 2], lines: None }
    }
}

const DYE_NAMES: [&str; 16] =
    ["WHITE", "ORANGE", "MAGENTA", "LIGHT_BLUE", "YELLOW", "LIME", "PINK", "GRAY", "LIGHT_GRAY", "CYAN", "PURPLE", "BLUE", "BROWN", "GREEN", "RED", "BLACK"];

impl Board {
    /// Табло сцены Ponder: данные схемы и надписи сценария (строка, текст, цвет).
    pub(crate) fn scene(was: &Compound, edits: &[(usize, Option<String>, Option<String>, u32)], out: &mut Compound) {
        let mut b = Board::read(was);
        for (line, text, dye, since) in edits {
            if *line >= b.dye.len() {
                continue;
            }
            if let Some(d) = dye {
                b.dye[*line] = DYE_NAMES.iter().position(|n| n.eq_ignore_ascii_case(d));
            }
            if text.is_some() || dye.is_none() {
                b.apply_text_manually(*line, text.clone());
                out.insert(format!("{SINCE}{line}").as_str().into(), Tag::Int(*since as i32));
            }
        }
        b.write(out);
    }

    /// `getMaxCharCount(gaps)`.
    pub(crate) fn max_chars(&self, gaps: i32) -> i32 {
        ((self.x as f32 * 16.0 - 2.0 - 4.0 * gaps as f32) / 3.5) as i32
    }

    /// `getLines` (с `initDefaultSections`).
    pub(crate) fn lines(&mut self) -> &mut Vec<Layout> {
        let n = (self.y * 2) as usize;
        let max = self.max_chars(0);
        self.lines.get_or_insert_with(|| (0..n).map(|_| Layout::default_for(max)).collect())
    }

    /// `getLineColor`.
    pub(crate) fn line_color(&self, line: usize) -> u32 {
        match self.dye.get(line).copied().flatten() {
            Some(d) => crate::nixie::DYES[d].1,
            None => 0xD3C6BA,
        }
    }

    pub(crate) fn read(c: &Compound) -> Self {
        let int = |k: &str| match c.get(&k.into()) {
            Some(Tag::Int(v)) => *v,
            Some(Tag::Byte(v)) => *v as i32,
            _ => 0,
        };
        let mut b = Board { controller: int("Controller") != 0, x: int("XSize").max(1), y: int("YSize").max(1), ..Default::default() };
        let n = (b.y * 2) as usize;
        let marker = |k: String| matches!(c.get(&k.as_str().into()), Some(Tag::Byte(v)) if *v != 0);
        b.manual = (0..n).map(|i| marker(format!("CustomLine{i}"))).collect();
        b.glowing = (0..n).map(|i| marker(format!("GlowingLine{i}"))).collect();
        b.dye = (0..n)
            .map(|i| match c.get(&format!("Dye{i}").as_str().into()) {
                Some(Tag::String(s)) => DYE_NAMES.iter().position(|d| *d == s.to_string_lossy()),
                _ => None,
            })
            .collect();
        let max = b.max_chars(0);
        b.lines = Some(
            (0..n)
                .map(|i| match c.get(&format!("Display{i}").as_str().into()) {
                    Some(Tag::Compound(d)) => Layout::read(d),
                    _ => Layout::default_for(max),
                })
                .collect(),
        );
        b
    }

    /// `write`; маркеры — байтом 1/0 (`merge_data` не стирает ключи).
    pub(crate) fn write(&mut self, c: &mut Compound) {
        let old: Vec<_> = c
            .iter()
            .map(|(k, _)| k.to_string_lossy())
            .filter(|k| ["CustomLine", "GlowingLine", "Dye", "Display"].iter().any(|p| k.starts_with(p)))
            .collect();
        for k in old {
            c.remove(&k.as_str().into());
        }
        c.insert("Controller".into(), Tag::Byte(self.controller as i8));
        c.insert("XSize".into(), Tag::Int(self.x));
        c.insert("YSize".into(), Tag::Int(self.y));
        for (j, on) in self.manual.iter().enumerate() {
            c.insert(format!("CustomLine{j}").as_str().into(), Tag::Byte(*on as i8));
        }
        for (j, on) in self.glowing.iter().enumerate() {
            c.insert(format!("GlowingLine{j}").as_str().into(), Tag::Byte(*on as i8));
        }
        for (j, d) in self.dye.iter().enumerate() {
            if let Some(d) = d {
                c.insert(format!("Dye{j}").as_str().into(), Tag::String(DYE_NAMES[*d].into()));
            }
        }
        let lines = self.lines().clone();
        for (i, l) in lines.iter().enumerate() {
            c.insert(format!("Display{i}").as_str().into(), Tag::Compound(l.write()));
        }
    }

    /// `applyTextManually`.
    pub(crate) fn apply_text_manually(&mut self, line: usize, text: Option<String>) {
        let max = self.max_chars(0);
        let lines = self.lines();
        if line >= lines.len() {
            return;
        }
        let layout = &mut lines[line];
        if !layout.is("Default") {
            *layout = Layout::default_for(max);
        }
        match text {
            None => {
                if let Some(s) = layout.sections.get_mut(0) {
                    s.text = Some(String::new());
                }
                if let Some(m) = self.manual.get_mut(line) {
                    *m = false;
                }
            }
            Some(t) => {
                if let Some(s) = layout.sections.get_mut(0) {
                    s.text = Some(t);
                }
                if let Some(m) = self.manual.get_mut(line) {
                    *m = true;
                }
            }
        }
    }
}

// ───────────────────────── сервер: данные ─────────────────────────

type Key = (String, IVec3);

/// Табло сервера: данные и «надо записать в NBT».
static BOARDS: Mutex<Option<HashMap<Key, (Board, bool)>>> = Mutex::new(None);

fn boards<R>(f: impl FnOnce(&mut HashMap<Key, (Board, bool)>) -> R) -> R {
    let mut g = BOARDS.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(HashMap::new))
}

pub(crate) fn clear_server() {
    *BOARDS.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// Данные табло в `pos` (из карты или из NBT блок-сущности).
pub(crate) fn board_at(host: &dyn Host, dim: &str, level: LevelRef, pos: IVec3) -> Option<Board> {
    if let Some(b) = boards(|m| m.get(&(dim.to_owned(), pos)).map(|b| b.0.clone())) {
        return Some(b);
    }
    if kinetics::block_of(&transport::state_at(host, level, pos)) != BOARD {
        return None;
    }
    let d = host.block_entity(level, pos.to_array()).and_then(|b| b.data(host)).unwrap_or_default();
    Some(Board::read(&d))
}

/// Изменить табло сервера (`notifyUpdate` — запись в его тике).
pub(crate) fn edit<R>(host: &dyn Host, dim: &str, level: LevelRef, pos: IVec3, f: impl FnOnce(&mut Board) -> R) -> Option<R> {
    let mut b = board_at(host, dim, level, pos)?;
    let r = f(&mut b);
    boards(|m| m.insert((dim.to_owned(), pos), (b, true)));
    Some(r)
}

fn state_is_board(s: &str) -> bool {
    kinetics::block_of(s) == BOARD
}

fn facing_of(s: &str) -> IVec3 {
    transport::facing_vec(s).unwrap_or(IVec3::Z)
}

/// `getClockWise` по горизонтали.
fn clockwise(d: IVec3) -> IVec3 {
    IVec3::new(-d.z, 0, d.x)
}

fn up_of(s: &str) -> Option<bool> {
    state_is_board(s).then(|| kinetics::prop(s, "up") == Some("true"))
}

fn down_of(s: &str) -> Option<bool> {
    state_is_board(s).then(|| kinetics::prop(s, "down") == Some("true"))
}

/// `canConnect`.
fn can_connect(state: &str, other: &str) -> bool {
    state_is_board(other) && kinetics::prop(state, "facing") == kinetics::prop(other, "facing")
}

/// `updateColumn`: `up`/`down` — ряд сверху (снизу) ровно той же длины.
pub(crate) fn update_column(at: &dyn Fn(IVec3) -> String, pos: IVec3, state: &str) -> String {
    let axis = clockwise(facing_of(state)).abs();
    let mut state = state.to_owned();
    for (conn, prop) in [(IVec3::NEG_Y, "down"), (IVec3::Y, "up")] {
        let mut connect = true;
        'mv: for movement in [-axis, axis] {
            let mut cur = pos;
            for _ in 0..1000 {
                let o1 = if cur == pos { state.clone() } else { at(cur) };
                let o2 = at(cur + conn);
                let c1 = can_connect(&state, &o1);
                let c2 = can_connect(&state, &o2);
                cur += movement;
                if !c1 && !c2 {
                    break;
                }
                if c1 && c2 {
                    continue;
                }
                connect = false;
                break 'mv;
            }
        }
        state = crate::plotsrv::with_prop(&state, prop, if connect { "true" } else { "false" });
    }
    state
}

/// `getStateForPlacement`.
pub(crate) fn placement(level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<mod_api::BlockState>> {
    let s = level.state_string(e.state)?;
    if !state_is_board(&s) {
        return None;
    }
    let c = e.context;
    let pos = IVec3::new(c.pos.x, c.pos.y, c.pos.z);
    let at = |p: IVec3| level.block_state(p.to_array()).and_then(|b| level.state_string(b)).unwrap_or_default();
    let face = crate::create::direction_vec(c.face);
    let on = at(pos - face);
    let facing = if !state_is_board(&on) || c.sneaking {
        // `HorizontalKineticBlock`: к игроку.
        crate::nixie::name_of(-crate::nixie::horizontal_of(c.yaw))
    } else {
        kinetics::prop(&on, "facing").unwrap_or("south")
    };
    let mut new = crate::plotsrv::with_prop(&s, "facing", facing);
    new = crate::plotsrv::with_prop(&new, "waterlogged", if crate::fluids::placed_in_water(level, pos) { "true" } else { "false" });
    let new = update_column(&at, pos, &new);
    Some(level.block_state_id(&new))
}

/// `updateShape`.
pub(crate) fn update_shape(level: &mut dyn mod_api::LevelTicksHost, e: &mod_api::UpdateShapeEvent) -> Option<Option<mod_api::BlockState>> {
    let s = level.state_string(e.state)?;
    if !state_is_board(&s) {
        return None;
    }
    let nb = level.state_string(e.neighbour).unwrap_or_default();
    let d = crate::create::direction_vec(e.direction);
    let pos = IVec3::new(e.pos.x, e.pos.y, e.pos.z);
    let row = clockwise(facing_of(&s)).abs();
    let new = if !can_connect(&s, &nb) {
        if d == row || d == -row {
            // `onRemove` соседа по ряду: заново `updateColumn` (Create делает это в onRemove).
            let at = |p: IVec3| level.block_state(p.to_array()).and_then(|b| level.state_string(b)).unwrap_or_default();
            update_column(&at, pos, &s)
        } else if d.y > 0 {
            crate::plotsrv::with_prop(&s, "up", "false")
        } else if d.y < 0 {
            crate::plotsrv::with_prop(&s, "down", "false")
        } else {
            s.clone()
        }
    } else if d == row || d == -row {
        // `withPropertiesOf(neighbour)`, вода своя.
        let w = kinetics::prop(&s, "waterlogged").unwrap_or("false");
        crate::plotsrv::with_prop(&nb, "waterlogged", w)
    } else if d.y > 0 {
        crate::plotsrv::with_prop(&s, "up", if down_of(&nb) == Some(true) { "true" } else { "false" })
    } else if d.y < 0 {
        crate::plotsrv::with_prop(&s, "down", if up_of(&nb) == Some(true) { "true" } else { "false" })
    } else {
        s.clone()
    };
    if new == s {
        return Some(None);
    }
    Some(level.block_state_id(&new))
}

/// `updateControllerStatus`.
fn controller_status(host: &dyn Host, level: LevelRef, pos: IVec3, state: &str, b: &mut Board) -> bool {
    let left = clockwise(facing_of(state));
    let at = |p: IVec3| transport::state_at(host, level, p);
    let controller = up_of(state) == Some(false) && at(pos + left) != state;
    let (mut nx, mut ny) = (1, 1);
    if controller {
        for i in 1..32 {
            if at(pos - left * i) != state {
                break;
            }
            nx += 1;
        }
        for i in 0..32 {
            if down_of(&at(pos - IVec3::Y * i)) != Some(true) {
                break;
            }
            ny += 1;
        }
    }
    if b.controller == controller && b.x == nx && b.y == ny {
        return false;
    }
    b.controller = controller;
    b.x = nx;
    b.y = ny;
    let n = (ny * 2) as usize;
    b.dye.resize(n, None);
    b.glowing.resize(n, false);
    b.manual = vec![false; n];
    b.lines = None;
    true
}

/// Тик блок-сущности табло (из кинетической): ленивый тик раз в 10 тиков, запись данных.
pub(crate) fn be_tick(host: &mut dyn ServerHost, dim: &str, level: LevelRef, pos: IVec3, state: &str, nbt: &mut Compound) -> bool {
    let key = (dim.to_owned(), pos);
    let mut entry = boards(|m| m.remove(&key)).unwrap_or_else(|| (Board::read(nbt), false));
    // `FlapDisplayBlock.tick` после установки: край ряда не сцеплен — заново `updateColumn`.
    let row = clockwise(facing_of(state)).abs();
    let neg = transport::state_at(&*host, level, pos - row);
    let at = |p: IVec3| transport::state_at(&*host, level, p);
    let fixed = if !can_connect(state, &neg) { update_column(&at, pos, state) } else { state.to_owned() };
    if fixed != state
        && let Some(id) = host.block_state_id(&fixed)
    {
        let _ = level.set_block(host, pos.to_array(), id, mod_api::BlockUpdateFlags::CLIENTS | mod_api::BlockUpdateFlags::NEIGHBORS);
    }
    let lazy = (level.game_time(&*host).unwrap_or(0) + (pos.x ^ pos.z) as i64).rem_euclid(10) == 0 || !nbt.contains_key(&"XSize".into());
    if lazy && controller_status(&*host, level, pos, &fixed, &mut entry.0) {
        entry.1 = true;
    }
    let changed = entry.1;
    if changed {
        entry.0.write(nbt);
        entry.1 = false;
        host.block_entity_sync(pos.to_array());
    }
    boards(|m| m.insert(key, entry));
    changed
}

/// Ключи табло для клиента (`block_entity_update_tag`).
pub(crate) fn update_tag(nbt: &Compound) -> Option<Compound> {
    if !nbt.contains_key(&"XSize".into()) {
        return None;
    }
    let mut c = Compound::new();
    for (k, v) in nbt.iter() {
        let k = k.to_string_lossy();
        if ["Controller", "XSize", "YSize", "CustomLine", "GlowingLine", "Dye", "Display"].iter().any(|p| k.starts_with(p)) {
            c.insert(k.as_str().into(), v.clone());
        }
    }
    Some(c)
}

/// `getController`.
pub(crate) fn controller_of(host: &dyn Host, dim: &str, level: LevelRef, pos: IVec3) -> Option<IVec3> {
    let state = transport::state_at(host, level, pos);
    if !state_is_board(&state) {
        return None;
    }
    let side = clockwise(facing_of(&state));
    let mut p = pos;
    for _ in 0..64 {
        let other = transport::state_at(host, level, p);
        if up_of(&other) == Some(true) {
            p += IVec3::Y;
            continue;
        }
        if up_of(&transport::state_at(host, level, p + side)) == Some(false) {
            p += side;
            continue;
        }
        return board_at(host, dim, level, p).filter(|b| b.controller).map(|_| p);
    }
    None
}

/// `isSpeedRequirementFulfilled` на сервере.
pub(crate) fn running(dim: &str, pos: IVec3) -> bool {
    crate::mech::speed_at(dim, pos).abs() >= (cfg::MEDIUM_SPEED.get() as f64)
}

/// `getLineIndexAt`.
fn line_index_at(ctrl: IVec3, b: &Board, y: f64) -> usize {
    ((2.0 * (ctrl.y as f64 - y + 1.0)).floor()).clamp(0.0, (b.y * 2 - 1) as f64) as usize
}

/// Клики по табло, которые забирает сервер (`clicks.rs`; пустая рука — без предмета).
pub(crate) fn takes_click(state: &str, held: &str, sneaking: bool) -> bool {
    state_is_board(state) && !sneaking && (held == BOARD || held == "minecraft:glow_ink_sac" || held == "minecraft:name_tag" || crate::nixie::dye_of(held).is_some())
}

/// `FlapDisplayBlock.useItemOn` (и пустая рука).
pub(crate) fn click(host: &mut dyn ServerHost, click: &mod_api::BlockClick<'_>) -> Option<InteractionResult> {
    let p = host.player(click.player)?;
    if p.entity().is_shift_key_down(&*host).unwrap_or(false) {
        return None;
    }
    let level = p.entity().level(&*host)?;
    let dim = level.dimension().id(&*host)?;
    let pos = IVec3::from_array(click.pos);
    let state = transport::state_at(&*host, level, pos);
    if !state_is_board(&state) {
        return None;
    }
    let stack = click.stack.filter(|s| s.count() > 0);
    let id = stack.map(|s| s.item().id(&*host).to_string()).unwrap_or_default();
    if id == BOARD {
        return place_helper(host, p, level, pos, &state, click);
    }
    let ctrl = controller_of(&*host, &dim, level, pos)?;
    let b = board_at(&*host, &dim, level, ctrl)?;
    let face = IVec3::from_array(click.hit.face);
    let y = click.hit.point[1] - face.y as f64 * 0.125;
    let line = line_index_at(ctrl, &b, y);
    let run = running(&dim, ctrl);
    let Some(stack) = stack else {
        if !run {
            return None;
        }
        edit(&*host, &dim, level, ctrl, |b| b.apply_text_manually(line, None));
        return Some(InteractionResult::Success);
    };
    if id == "minecraft:glow_ink_sac" {
        let _ = level.play_sound(host, "minecraft:item.ink_sac.use", (pos.as_dvec3() + 0.5).to_array(), mod_api::SoundSource::Blocks, 1.0, 1.0);
        edit(&*host, &dim, level, ctrl, |b| {
            if let Some(g) = b.glowing.get_mut(line) {
                *g = true;
            }
        });
        return Some(InteractionResult::Success);
    }
    let name = crate::package::own(stack, "minecraft:custom_name");
    let display = id == "minecraft:name_tag" && name.is_some();
    let dye = crate::nixie::dye_of(&id);
    if !display && dye.is_none() {
        return None;
    }
    if dye.is_none() && !run {
        return None;
    }
    if display {
        let text = name.as_ref().map(crate::nixie::plain).unwrap_or_default();
        edit(&*host, &dim, level, ctrl, |b| b.apply_text_manually(line, Some(text)));
    }
    if let Some(d) = dye {
        let _ = level.play_sound(host, "minecraft:item.dye.use", (pos.as_dvec3() + 0.5).to_array(), mod_api::SoundSource::Blocks, 1.0, 1.0);
        edit(&*host, &dim, level, ctrl, |b| {
            if let Some(c) = b.dye.get_mut(line) {
                *c = if d == 0 { None } else { Some(d) };
            }
        });
    }
    Some(InteractionResult::Success)
}

/// `FlapDisplayBlock.PlacementHelper`: табло в руке по табло — в ближайшую свободную сторону
/// (кроме оси `facing`).
fn place_helper(host: &mut dyn ServerHost, p: mod_api::PlayerRef, level: LevelRef, pos: IVec3, state: &str, click: &mod_api::BlockClick<'_>) -> Option<InteractionResult> {
    let facing = facing_of(state);
    let hit = DVec3::from_array(click.hit.point);
    let center = pos.as_dvec3() + 0.5;
    let mut dirs: Vec<IVec3> = [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z]
        .into_iter()
        .filter(|d| *d != facing && *d != -facing)
        .filter(|d| crate::machines::replaceable(&transport::state_at(&*host, level, pos + *d)))
        .collect();
    dirs.sort_by(|a, b| {
        let da = (center + a.as_dvec3() * 0.5).distance(hit);
        let db = (center + b.as_dvec3() * 0.5).distance(hit);
        da.total_cmp(&db)
    });
    let Some(d) = dirs.first().copied() else { return Some(InteractionResult::Fail) };
    let at_pos = pos + d;
    let base = format!("{BOARD}[down=false,facing={},up=false,waterlogged=false]", kinetics::prop(state, "facing").unwrap_or("south"));
    let at = |q: IVec3| if q == at_pos { base.clone() } else { transport::state_at(&*host, level, q) };
    let new = update_column(&at, at_pos, &base);
    let id = host.block_state_id(&new)?;
    let _ = level.set_block(host, at_pos.to_array(), id, mod_api::BlockUpdateFlags::CLIENTS | mod_api::BlockUpdateFlags::NEIGHBORS);
    let _ = level.play_sound(host, "minecraft:block.netherite_block.place", (at_pos.as_dvec3() + 0.5).to_array(), mod_api::SoundSource::Blocks, 1.0, 0.8);
    if !p.is_creative(&*host).unwrap_or(false) {
        let living = mod_api::LivingRef::new(p.entity());
        if let Some(held) = living.hand_item(&*host, click.hand) {
            let n = held.count().saturating_sub(1);
            let rest = (n > 0).then(|| {
                let mut s = held.clone();
                let _ = s.set_count(n);
                s
            });
            let _ = living.set_hand_item(host, click.hand, rest);
        }
    }
    Some(InteractionResult::Success)
}

// ───────────────────────── цель передатчика ─────────────────────────

/// `DisplayBoardTarget.provideStats`: (строк, столбцов).
pub(crate) fn stats(host: &dyn Host, dim: &str, level: LevelRef, pos: IVec3) -> (i32, i32) {
    match controller_of(host, dim, level, pos).and_then(|c| board_at(host, dim, level, c)) {
        Some(b) => (b.y * 2, b.max_chars(0)),
        None => (1, 1),
    }
}

/// Резервы строк: (измерение, контроллер, строка) → передатчик (`DisplayLink` в
/// `persistentData` Create; здесь — в памяти сервера).
static RESERVED: Mutex<Option<HashMap<(String, IVec3, usize), IVec3>>> = Mutex::new(None);

pub(crate) fn reserved<R>(f: impl FnOnce(&mut HashMap<(String, IVec3, usize), IVec3>) -> R) -> R {
    let mut g = RESERVED.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(HashMap::new))
}

pub(crate) fn clear_reserved() {
    *RESERVED.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// `DisplayTarget.reserve`.
pub(crate) fn reserve(dim: &str, target: IVec3, line: usize, link: IVec3) {
    if line == 0 {
        return;
    }
    reserved(|m| m.insert((dim.to_owned(), target, line), link));
}

/// `DisplayTarget.isReserved`: строку держит другой передатчик.
pub(crate) fn is_reserved(host: &dyn Host, dim: &str, level: LevelRef, target: IVec3, line: usize, link: IVec3) -> bool {
    let key = (dim.to_owned(), target, line);
    let Some(by) = reserved(|m| m.get(&key).copied()) else { return false };
    if by != link && kinetics::block_of(&transport::state_at(host, level, by)) == crate::displaylink::LINK {
        return true;
    }
    reserved(|m| m.remove(&key));
    false
}

/// Как источник раскладывает строку табло (`loadFlapDisplayLayout`).
pub(crate) type LayoutFn<'a> = &'a dyn Fn(&Board, &mut Layout, usize);

/// `DisplayBoardTarget.acceptFlapText`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn accept_flap_text(host: &dyn Host, dim: &str, level: LevelRef, target: IVec3, line: usize, text: &[Vec<String>], layout: LayoutFn<'_>, single_line: bool, link: IVec3) {
    let Some(ctrl) = controller_of(host, dim, level, target) else { return };
    if !running(dim, ctrl) {
        return;
    }
    let Some(mut b) = board_at(host, dim, level, ctrl) else { return };
    let n = b.lines().len();
    let mut i = 0;
    while i + line < n {
        if i == 0 {
            reserve(dim, ctrl, i + line, link);
        }
        if i > 0 && (is_reserved(host, dim, level, ctrl, i + line, link) || b.manual.get(i + line).copied().unwrap_or(false)) {
            break;
        }
        if i >= text.len() {
            if single_line {
                break;
            }
            b.apply_text_manually(i + line, None);
            i += 1;
            continue;
        }
        let snapshot = b.clone();
        let mut l = b.lines()[i + line].clone();
        layout(&snapshot, &mut l, i);
        for (k, sec) in l.sections.iter_mut().enumerate() {
            let Some(row) = text.get(i) else { break };
            let Some(t) = row.get(k) else { break };
            sec.text = Some(t.clone());
        }
        b.lines()[i + line] = l;
        i += 1;
    }
    boards(|m| m.insert((dim.to_owned(), ctrl), (b, true)));
}

// ───────────────────────── клиент ─────────────────────────

/// Секция на клиенте: что показывают флапы и что крутится.
#[derive(Clone, Default)]
struct Anim {
    text: String,
    spinning: Vec<bool>,
    ticks: i32,
    options: Vec<String>,
}

#[derive(Default)]
struct ClientBoard {
    /// Раскладки последнего чтения (для сравнения).
    layouts: Vec<Layout>,
    anim: Vec<Vec<Anim>>,
    seen: u64,
    x: i32,
    y: i32,
    facing: IVec3,
}

#[derive(Default)]
struct Client {
    tick: u64,
    boards: HashMap<IVec3, ClientBoard>,
    cycles: HashMap<String, Vec<String>>,
    /// Строки компонентов JSON.
    resolved: HashMap<String, String>,
}

static CLIENT: Mutex<Option<Client>> = Mutex::new(None);

fn client<R>(f: impl FnOnce(&mut Client) -> R) -> R {
    let mut g = CLIENT.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Client::default))
}

pub(crate) fn clear_client() {
    *CLIENT.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// `getFlapCycle`: строки из языка клиента (нет перевода — сам ключ, как у Create).
fn cycle(host: &dyn ClientHost, key: &str) -> Vec<String> {
    if let Some(c) = client(|c| c.cycles.get(key).cloned()) {
        return c;
    }
    let k = format!("create.flap_display.cycles.{key}");
    let s = host.translate(&k).unwrap_or(k);
    let v: Vec<String> = s.split(';').map(str::to_owned).collect();
    client(|c| c.cycles.insert(key.to_owned(), v.clone()));
    v
}

/// Текст секции — компонент JSON (`Component.Serializer.toJson`, так пишет передатчик); его
/// строка (`getString`) на языке клиента. Простой текст (бирка) остаётся как есть.
pub(crate) fn resolve_text(host: &dyn ClientHost, t: &str) -> String {
    let trimmed = t.trim_start();
    if !(trimmed.starts_with('{') || trimmed.starts_with('[')) {
        return t.to_owned();
    }
    if let Some(r) = client(|c| c.resolved.get(t).cloned()) {
        return r;
    }
    let r = host.text_from_json(t).ok().flatten().and_then(|x| host.text_string(&x).ok()).unwrap_or_else(|| t.to_owned());
    client(|c| {
        if c.resolved.len() > 4096 {
            c.resolved.clear();
        }
        c.resolved.insert(t.to_owned(), r.clone());
    });
    r
}

fn resolve_texts(host: &dyn ClientHost, b: &mut Board) {
    for l in b.lines() {
        for sec in &mut l.sections {
            if let Some(t) = &sec.text {
                sec.text = Some(resolve_text(host, t));
            }
        }
    }
}

/// Новые данные с сервера: `FlapDisplayLayout.read` + `FlapDisplaySection.refresh(transition)`.
fn sync(host: &dyn ClientHost, pos: IVec3, b: &mut Board, facing: IVec3) {
    let lines = b.lines().clone();
    let (x, y) = (b.x, b.y);
    let opts: Vec<Vec<Vec<String>>> = lines.iter().map(|l| l.sections.iter().map(|s| cycle(host, &s.cycle)).collect()).collect();
    client(|c| {
        let now = c.tick;
        let fresh = !c.boards.contains_key(&pos);
        let cb = c.boards.entry(pos).or_default();
        cb.seen = now;
        cb.facing = facing;
        let resized = cb.x != x || cb.y != y;
        cb.x = x;
        cb.y = y;
        if cb.layouts == lines && !resized {
            return;
        }
        if resized {
            cb.anim.clear();
            cb.layouts.clear();
        }
        cb.anim.resize(lines.len(), Vec::new());
        for (i, l) in lines.iter().enumerate() {
            let old = cb.layouts.get(i);
            let rebuilt = old.is_none_or(|o| o.key != l.key || o.sections.len() != l.sections.len());
            if rebuilt {
                cb.anim[i] = l.sections.iter().enumerate().map(|(k, s)| Anim { text: " ".repeat(s.cells()), spinning: vec![false; s.cells()], ticks: 0, options: opts[i][k].clone() }).collect();
            }
            for (k, s) in l.sections.iter().enumerate() {
                let Some(new) = s.shown() else { continue };
                let a = &mut cb.anim[i][k];
                if a.options.is_empty() {
                    a.options = opts[i][k].clone();
                }
                let transition = !fresh && old.is_none_or(|o| o.sections.get(k).is_none_or(|os| os.text != s.text) || rebuilt);
                if !s.single {
                    let oc: Vec<char> = a.text.chars().collect();
                    let nc: Vec<char> = new.chars().collect();
                    if !a.text.is_empty() {
                        for j in 0..a.spinning.len() {
                            a.spinning[j] |= transition && oc.get(j) != nc.get(j);
                        }
                    }
                } else if !a.text.is_empty() {
                    if a.spinning.is_empty() {
                        a.spinning.push(false);
                    }
                    a.spinning[0] |= transition && new != a.text;
                }
                a.text = new;
                a.ticks = 0;
            }
        }
        cb.layouts = lines;
    });
}

fn rand_int(n: i32) -> i32 {
    if n <= 0 { 0 } else { (crate::fx::rand() * n as f64) as i32 }
}

/// `FlapDisplaySection.tick`.
fn tick_section(a: &mut Anim, instant: bool) -> i32 {
    if a.options.is_empty() {
        return 0;
    }
    let max = 4.max((a.options.len() as f32 * 1.75) as i32);
    if a.ticks > max {
        return 0;
    }
    a.ticks += 1;
    if a.ticks <= max && a.ticks < 2 {
        return if a.ticks == 1 { 0 } else { a.spinning.len() as i32 };
    }
    let n = a.spinning.len();
    let mut count = 0;
    for i in 0..n {
        let chance = (8 - a.ticks).clamp(1, 10);
        let mut cont = !instant && rand_int(chance * max / 4) != 0;
        cont &= max > 5 || a.ticks < 2;
        a.spinning[i] &= cont;
        if i > 0 && rand_int(3) > 0 {
            a.spinning[i - 1] &= cont;
        }
        if i + 1 < n && rand_int(3) > 0 {
            a.spinning[i + 1] &= cont;
        }
        if a.ticks > max {
            a.spinning[i] = false;
        }
        if a.spinning[i] {
            count += 1;
        }
    }
    count
}

/// `FlapDisplayBlockEntity.tick` на клиенте: флапы и щелчки.
pub(crate) fn client_tick(host: &mut dyn ClientHost) {
    let sounds = client(|c| {
        c.tick += 1;
        let now = c.tick;
        c.boards.retain(|_, b| now <= b.seen + 40);
        let mut out = Vec::new();
        for (pos, b) in c.boards.iter_mut() {
            let speed = kinetics::world_speed(*pos).abs() as f64;
            if speed < (cfg::MEDIUM_SPEED.get() as f64) {
                continue;
            }
            let instant = speed > 128.0;
            let mut active = 0;
            for line in b.anim.iter_mut() {
                for a in line.iter_mut() {
                    active += tick_section(a, instant);
                }
            }
            if active == 0 {
                continue;
            }
            let volume = (active as f32 / 20.0).clamp(0.25, 1.5);
            let bg = (active as f32 / 40.0).clamp(0.25, 1.0);
            // `getDirection().getClockWise()` = `facing.getCounterClockWise()`.
            let dir = -clockwise(b.facing);
            let middle = *pos + dir * (b.x / 2) - IVec3::Y * (b.y / 2);
            out.push((middle, volume, bg));
        }
        out
    });
    for (m, volume, bg) in sounds {
        // `AllSoundEvents.SCROLL_VALUE.playAt` (note_block.hat ×0.124) и стук кальцита.
        let c = m.as_dvec3() + 0.5;
        let s = mod_api::SoundPlay::at("minecraft:block.note_block.hat", mod_api::SoundSource::Players, c.to_array()).with_volume(volume * 0.124).with_pitch(0.56);
        let _ = host.play_local_sound(&s, 0);
        let s = mod_api::SoundPlay::at("minecraft:block.calcite.hit", mod_api::SoundSource::Blocks, m.as_dvec3().to_array()).with_volume(0.35 * bg).with_pitch(1.95);
        let _ = host.play_local_sound(&s, 0);
    }
}

/// Рамка отрисовки контроллера (`createRenderBoundingBox`).
pub(crate) fn render_bounds(nbt: &Compound, state: &str) -> Option<[f32; 6]> {
    let b = Board::read(nbt);
    if !b.controller {
        return None;
    }
    let n = -clockwise(facing_of(state));
    let (x, y) = (b.x as f32, b.y as f32);
    let mut lo = [0.0f32, -y + 1.0 - 1.0, 0.0];
    let mut hi = [1.0f32, 1.0, 1.0];
    lo[1] = -y;
    for (i, v) in [n.x, 0, n.z].into_iter().enumerate() {
        if v > 0 {
            hi[i] += v as f32 * x;
        } else if v < 0 {
            lo[i] += v as f32 * x;
        }
    }
    Some([lo[0] - 1.0, lo[1] - 1.0, lo[2] - 1.0, hi[0] + 1.0, hi[1] + 1.0, hi[2] + 1.0])
}

/// `FlapDisplayRenderer.renderSafe` (шестерня — в `create.rs`).
pub(crate) fn render(host: &dyn ClientHost, draw: &mut dyn BlockEntityDrawContext, nbt: &Compound, state: &str, pos: IVec3) {
    let mut b = Board::read(nbt);
    resolve_texts(host, &mut b);
    let facing = facing_of(state);
    let scene = crate::ponder::show::frame();
    if scene.is_none() {
        sync(host, pos, &mut b, facing);
    }
    if !b.controller {
        return;
    }
    let paused = (kinetics::world_speed(pos).abs() as f64) < (cfg::MEDIUM_SPEED.get() as f64);
    let time = if paused { 0.0 } else { draw.animation_time() as f32 };
    let ticks = if paused { 0 } else { time as i64 };
    let lines = b.lines().clone();
    let anim = match &scene {
        Some(f) => lines
            .iter()
            .enumerate()
            .map(|(j, l)| {
                let age = match nbt.get(&format!("{SINCE}{j}").as_str().into()) {
                    Some(Tag::Int(t)) => Some(f.stage.time as i32 - t),
                    _ => None,
                };
                l.sections.iter().map(|s| scene_anim(host, s, age)).collect()
            })
            .collect(),
        None => client(|c| c.boards.get(&pos).map(|cb| cb.anim.clone())).unwrap_or_default(),
    };
    let light = draw.light();
    draw.push();
    draw.rotate_about([0.0, 1.0, 0.0], transport::horizontal_angle(facing), [0.5; 3]);
    draw.translate([0.0, 0.0, -3.0 / 16.0]);
    draw.translate([0.0, 1.0, 1.0]);
    let s = 1.0 / 32.0;
    draw.scale([s, -s, s]);
    draw.translate([0.0, 0.0, 0.5]);
    for (j, line) in lines.iter().enumerate() {
        let color = b.line_color(j);
        let glowing = b.glowing.get(j).copied().unwrap_or(false);
        draw.push();
        let w: f32 = line.sections.iter().map(|s| s.size + if s.gap { 8.0 } else { 1.0 }).sum();
        draw.translate([b.x as f32 * 16.0 - w / 2.0 + 1.0, 4.5, 0.0]);
        for (i, sec) in line.sections.iter().enumerate() {
            let a = anim.get(j).and_then(|l| l.get(i)).cloned().unwrap_or_else(|| Anim { text: sec.shown().unwrap_or_default(), ..Default::default() });
            let opts = if a.options.is_empty() { cycle(host, &sec.cycle) } else { a.options.clone() };
            let individual = !sec.single;
            let spinning0 = a.spinning.first().copied().unwrap_or(false);
            let text = if individual || !spinning0 || opts.is_empty() { a.text.clone() } else { opts[(((ticks / 3) as usize) + i * 13) % opts.len()].clone() };
            draw_section(draw, sec, &a, &opts, &text, j, color, glowing, light, paused, time, ticks);
            draw.translate([sec.size + if sec.gap { 8.0 } else { 1.0 }, 0.0, 0.0]);
        }
        draw.pop();
        draw.translate([0.0, 16.0, 0.0]);
    }
    draw.pop();
    draw.set_light(light);
}

fn dim(c: u32, f: f32) -> u32 {
    let ch = |s: u32| ((((c >> s) & 0xFF) as f32 * f) as u32) << s;
    ch(16) | ch(8) | ch(0)
}

/// `FlapDisplayRenderOutput.accept` для каждой буквы секции.
#[allow(clippy::too_many_arguments)]
fn draw_section(draw: &mut dyn BlockEntityDrawContext, sec: &Section, a: &Anim, opts: &[String], text: &str, line: usize, color: u32, glowing: bool, light: u32, paused: bool, time: f32, ticks: i64) {
    let mut style = mod_api::text::TextStyle::default();
    style.italic = Some(false);
    style.bold = Some(false);
    let individual = !sec.single;
    let standard = if sec.wide { WIDE } else { MONOSPACE };
    let mut x = 0.0f32;
    if !glowing {
        draw.set_light(light);
    }
    for (ci, ch) in text.chars().enumerate() {
        let mut glyph = ch;
        let mut dimf = 1.0;
        if individual && a.spinning.get(ci.min(a.spinning.len().saturating_sub(1))).copied().unwrap_or(false) && !opts.is_empty() {
            let speed = if a.ticks > 5 && a.ticks < 20 { 1.75 } else { 2.5 };
            let cyc = time / speed + ci as f32 * 16.83 + line as f32 * 0.75;
            let partial = cyc % 1.0;
            let cg = opts[(cyc as usize) % opts.len()].chars().next().unwrap_or(' ');
            glyph = if paused {
                cg
            } else if partial > 0.5 {
                if partial > 0.75 { '_' } else { '-' }
            } else {
                cg
            };
            dimf = 0.75;
        }
        let t = Text::literal(glyph.to_string()).with_style(style.clone());
        let gw = draw.text_width(&t).unwrap_or(6.0);
        if !individual && a.spinning.first().copied().unwrap_or(false) {
            let m = ticks.rem_euclid(3);
            if m == 0 {
                glyph = if gw == 6.0 { '-' } else if gw == 1.0 { '\'' } else { glyph };
            }
            if m == 2 {
                glyph = if gw == 6.0 { '_' } else if gw == 1.0 { '.' } else { glyph };
            }
            if m != 1 {
                dimf = 0.75;
            }
        }
        let t = Text::literal(glyph.to_string()).with_style(style.clone());
        if individual {
            x += (standard - gw) / 2.0;
        }
        if glyph != ' ' {
            let _ = draw.text(&t, [x, 0.0], dim(color, dimf), glowing, None);
        }
        if individual {
            x += standard - (standard - gw) / 2.0;
        } else {
            x += gw;
        }
    }
}

pub(crate) fn register(_r: &mut dyn Registrar) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chars_per_width() {
        let b = Board { x: 1, ..Default::default() };
        assert_eq!(b.max_chars(0), 4);
        let b = Board { x: 3, ..Default::default() };
        assert_eq!(b.max_chars(0), 13);
    }

    #[test]
    fn section_padding() {
        let mut s = Section::new(4.0 * MONOSPACE, "alphabet", false, false);
        s.text = Some("ab".into());
        assert_eq!(s.shown().unwrap(), "AB  ");
        let mut s = s.right_aligned();
        s.text = Some(" 7 ".into());
        assert_eq!(s.shown().unwrap(), "   7");
    }

    #[test]
    fn column_connects_equal_rows() {
        let rows: HashMap<IVec3, &str> = [IVec3::new(0, 0, 0), IVec3::new(1, 0, 0), IVec3::new(0, 1, 0), IVec3::new(1, 1, 0)].into_iter().map(|p| (p, "create:display_board[down=false,facing=south,up=false,waterlogged=false]")).collect();
        let at = |p: IVec3| rows.get(&p).map(|s| s.to_string()).unwrap_or_else(|| "minecraft:air".into());
        let s = update_column(&at, IVec3::ZERO, rows[&IVec3::ZERO]);
        assert_eq!(kinetics::prop(&s, "up"), Some("true"));
        assert_eq!(kinetics::prop(&s, "down"), Some("false"));
    }
}
