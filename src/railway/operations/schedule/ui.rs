//! ScheduleScreen, ScheduleMenu and the original typed condition widgets
//! (Create 6.0.10-280, MIT). Client view only; schedule encoding and runtime are unchanged.
use super::*;
use mod_api::client::widgets::{Outcome, TextField, WidgetId, Widgets};
use mod_api::{DrawContext, Text};

mod inventory;
mod layout;
mod paint;
use layout::{Field, FieldKind, Rect, Sheet, hit};

// Schedule.java's presentation order. Don't change the condition IDs or map
// ordinals used by imports, timing and the server protocol.
const CONDITION_ORDER: [usize; 9] = [0, 1, 5, 6, 7, 2, 8, 4, 3];

#[derive(Clone)]
enum Edit {
    Instruction(usize, Instr),
    Condition(usize, usize, usize, Condition),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Confirm,
    Cycle,
    Reset,
    Skip,
    New,
    Instr(usize),
    Del(usize),
    Dup(usize),
    Move(usize, i32),
    Cond(usize, usize, usize),
    NewCond(usize, usize),
    Save,
    Delete,
    Field(usize),
    Type(i32),
    Col(usize, i32),
    Sample(usize),
    Pick(u32),
    /// Только подсказка.
    Nothing,
}
struct Hit {
    rect: Rect,
    act: Act,
    tip: Vec<Text>,
}
struct View {
    prog: Schedule,
    initial: u64,
    slot: usize,
    y: f32,
    xs: Vec<usize>,
    x_steps: Vec<usize>,
    scroll_areas: Vec<(usize, Rect)>,
    edit: Option<Edit>,
    focus: usize,
    hits: Vec<Hit>,
    close: bool,
    sample_slot: Option<usize>,
    tray: Option<inventory::Tray>,
    widgets: Widgets,
    text: Option<WidgetId>,
    /// `DestinationSuggestions` пункта назначения.
    suggest: Option<crate::suggest::Suggest>,
}
impl View {
    fn new(prog: Schedule, slot: usize) -> Self {
        Self {
            initial: digest(&prog),
            xs: vec![0; prog.entries.len()],
            x_steps: vec![],
            scroll_areas: vec![],
            prog,
            slot,
            y: 0.,
            edit: None,
            focus: 0,
            hits: vec![],
            close: false,
            sample_slot: None,
            tray: None,
            widgets: Widgets::new(),
            text: None,
            suggest: None,
        }
    }
    fn reset_editor_widgets(&mut self) {
        self.widgets = Widgets::new();
        self.text = None;
        self.suggest = None;
        self.sample_slot = None;
        self.tray = None;
    }
    fn start(&mut self, edit: Edit) {
        self.edit = Some(edit);
        self.focus = 0;
        self.reset_editor_widgets();
        self.hits.clear();
    }
    fn action(&self, at: [f32; 2]) -> Option<Act> {
        self.hits
            .iter()
            .rev()
            .find(|h| hit(at, h.rect))
            .map(|h| h.act)
    }
    fn clamp_scroll(&mut self) {
        self.y = self.y.clamp(0., layout::max_vertical(&self.prog.entries));
    }
    fn shift_column(&mut self, i: usize, by: i32) -> bool {
        let (Some(x), Some(n)) = (self.xs.get_mut(i), self.x_steps.get(i)) else {
            return false;
        };
        let new = (*x)
            .saturating_add_signed(by as isize)
            .min(n.saturating_sub(1));
        let changed = new != *x;
        *x = new;
        changed
    }
}

#[derive(Default)]
struct Ui {
    pending: Option<(Schedule, usize)>,
    view: Option<View>,
    out: Vec<createui::UiMsg>,
}
static UI: LazyLock<Mutex<Ui>> = LazyLock::new(Default::default);
fn state() -> std::sync::MutexGuard<'static, Ui> {
    UI.lock().unwrap_or_else(|x| x.into_inner())
}
pub(crate) fn clear() {
    *state() = Ui::default();
}
pub fn open(h: &dyn ClientHost, s: &ItemStack) {
    let Some(slot) = h.local_player().and_then(|p| p.selected_slot(h)) else {
        return;
    };
    let prog = match package::own(s, COMPONENT) {
        Some(x) => {
            let Some(s) = Schedule::read(&x) else { return };
            s
        }
        None => Schedule::default(),
    };
    state().pending = Some((prog, slot));
}
pub(crate) fn tick(h: &mut dyn ClientHost) {
    let (pending, out, close) = {
        let mut s = state();
        (
            s.pending.take(),
            std::mem::take(&mut s.out),
            s.view.as_ref().is_some_and(|v| v.close),
        )
    };
    if close {
        closing();
        h.mod_screen_close(createui::MOD_ID);
    }
    if let Some((prog, slot)) = pending
        && h.mod_screen_open(createui::MOD_ID)
    {
        crate::suggest::request(crate::suggest::Source::Stations);
        state().view = Some(View::new(prog, slot));
    }
    if let Some(tx) = createui::TO_SERVER_UI.get() {
        for m in out {
            let _ = tx.send(h, &m);
        }
    }
}
pub(crate) fn closing() {
    let mut s = state();
    let Some(v) = s.view.take() else { return };
    if v.initial == digest(&v.prog) {
        return;
    }
    let mut m = createui::UiMsg::at(EDIT, IVec3::ZERO);
    m.a = v.slot as i32;
    m.state = format!("{}\n{}", v.initial, v.prog.wire());
    s.out.push(m);
}
pub(crate) fn render(h: &dyn ClientHost, d: &mut dyn DrawContext, mouse: [f32; 2]) {
    let mut lock = state();
    let Some(v) = lock.view.as_mut() else { return };
    paint::render(h, d, mouse, v);
}

impl Edit {
    fn may_delete(&self, prog: &Schedule) -> bool {
        match *self {
            // Original existing instruction has the trash action on the card,
            // not in the edit modal. A draft's trash acts as cancel.
            Self::Instruction(i, _) => i >= prog.entries.len(),
            Self::Condition(i, j, k, _) => prog.entries.get(i).is_some_and(|e| {
                e.conditions
                    .get(j)
                    .is_none_or(|a| k >= a.len() || a.len() > 1 || e.conditions.len() > 1)
            }),
        }
    }
    fn text_value(&self) -> Option<String> {
        match self {
            Edit::Instruction(_, Instr::Go(t) | Instr::Title(t) | Instr::Fetch(t)) => Some(t.clone()),
            Edit::Condition(_, _, _, Condition::Item(n, ..) | Condition::Fluid(n, ..)) => {
                Some(n.to_string())
            }
            _ => None,
        }
    }
    fn update_text(&mut self, s: &str) -> bool {
        if s.chars().any(char::is_control) {
            return false;
        }
        match self {
            Edit::Instruction(_, Instr::Go(t) | Instr::Fetch(t))
                if s.chars().filter(|&c| c == '*').count() <= 3
                    || s.chars().filter(|&c| c == '*').count()
                        < t.chars().filter(|&c| c == '*').count() =>
            {
                *t = s.into();
                true
            }
            Edit::Instruction(_, Instr::Title(t)) => {
                *t = s.into();
                true
            }
            Edit::Condition(_, _, _, Condition::Item(n, ..) | Condition::Fluid(n, ..)) => {
                let x = if s.is_empty() {
                    Some(0)
                } else if s.bytes().all(|c| c.is_ascii_digit()) {
                    s.parse::<u32>().ok().filter(|n| *n <= 99999)
                } else {
                    None
                };
                if let Some(x) = x {
                    *n = x;
                    true
                } else {
                    false
                }
            }
            _ => false,
        }
    }
}

fn sync_text(v: &mut View) {
    let (Some(id), Some(e)) = (v.text, v.edit.as_mut()) else {
        return;
    };
    let Some(w) = v.widgets.text_field_mut(id) else {
        return;
    };
    let raw = w.value().to_owned();
    if !e.update_text(&raw)
        && let Some(old) = e.text_value()
    {
        w.set_value(&old);
    }
}
fn reset_text_value(v: &mut View) {
    if let Some(id) = v.text
        && let Some(w) = v.widgets.text_field_mut(id)
        && let Some(s) = v.edit.as_ref().and_then(Edit::text_value)
    {
        w.set_value(&s);
    }
}
fn use_text_widget(h: &dyn ClientHost, v: &mut View, s: Sheet, f: Field, message: String) {
    let mut rect = f.rect(s);
    rect[0] += 4.;
    rect[1] += 3.;
    rect[2] -= 7.;
    rect[3] = 12.;
    if let Some(w) = v.text.and_then(|id| v.widgets.text_field_mut(id)) {
        w.rect = rect;
        w.message = message;
    } else {
        let mut w = TextField::new(
            rect,
            if f.kind == FieldKind::Integer {
                5
            } else {
                MAX_TEXT
            },
        );
        w.bordered = false;
        w.message = message;
        if let Some(initial) = v.edit.as_ref().and_then(Edit::text_value) {
            w.set_value(&initial);
        }
        let id = v.widgets.add_text_field(w);
        v.text = Some(id);
        if matches!(v.edit, Some(Edit::Instruction(_, Instr::Go(_)))) {
            v.suggest = Some(crate::suggest::Suggest::stations());
        }
        if f.kind == FieldKind::Text {
            v.widgets.set_focus(h, Some(id));
        }
    }
}

/// `ScheduleScreen.containerTick` для списка станций.
fn tick_suggestions(v: &mut View) {
    let (Some(s), Some(id)) = (v.suggest.as_mut(), v.text) else { return };
    let focused = v.widgets.focused() == Some(id);
    let Some(w) = v.widgets.text_field_mut(id) else { return };
    let own = match v.edit { Some(Edit::Instruction(i, _)) => i, _ => usize::MAX };
    let others: Vec<&str> = v.prog.entries.iter().enumerate().filter(|(i, _)| *i != own)
        .filter_map(|(_, e)| if let Instr::Go(t) = &e.instr { Some(t.as_str()) } else { None }).collect();
    let (age, options) = crate::suggest::stations(&others);
    s.set_options(age, options);
    let value = w.value().to_owned();
    let cursor = value.char_indices().nth(w.edit.cursor).map_or(value.len(), |p| p.0);
    s.tick(crate::suggest::Field { value: &value, cursor, selected: &w.edit.selected_text(), focused });
    w.suggestion = s.suffix(&value);
}
fn use_suggestion(v: &mut View, text: &str) {
    if let Some(w) = v.text.and_then(|id| v.widgets.text_field_mut(id)) {
        w.set_value(text);
    }
    sync_text(v);
}
fn confirm(v: &mut View) {
    sync_text(v);
    v.reset_editor_widgets();
    let keep_bottom = v
        .edit
        .as_ref()
        .is_some_and(|e| matches!(e,Edit::Instruction(i,_) if *i>=v.prog.entries.len()));
    match v.edit.take() {
        Some(Edit::Instruction(i, value)) => {
            let e = Entry::new(value);
            if i == v.prog.entries.len() && i < MAX {
                v.prog.entries.push(e);
                v.xs.push(0);
            } else if let Some(old) = v.prog.entries.get_mut(i) {
                if old.instr.travels() && e.instr.travels() {
                    old.instr = e.instr;
                } else {
                    *old = e;
                }
            }
        }
        Some(Edit::Condition(i, j, k, value)) => {
            let Some(e) = v.prog.entries.get_mut(i) else {
                return;
            };
            if j == e.conditions.len() && j < MAX_OR {
                e.conditions.push(vec![value]);
            } else if let Some(a) = e.conditions.get_mut(j) {
                if k == a.len() && k < MAX_AND {
                    a.push(value);
                } else if let Some(c) = a.get_mut(k) {
                    *c = value;
                }
            }
        }
        _ => {}
    }
    if keep_bottom {
        v.y = layout::max_vertical(&v.prog.entries);
    }
    v.clamp_scroll();
    v.hits.clear();
}
fn remove(v: &mut View, i: usize) {
    if i >= v.prog.entries.len() {
        return;
    }
    v.prog.entries.remove(i);
    v.xs.remove(i);
    if v.prog.progress > i {
        v.prog.progress -= 1;
    }
    v.prog.progress = v.prog.progress.min(v.prog.entries.len().saturating_sub(1));
    v.clamp_scroll();
    v.hits.clear();
}
fn delete(v: &mut View) {
    if !v.edit.as_ref().is_some_and(|e| e.may_delete(&v.prog)) {
        return;
    }
    v.reset_editor_widgets();
    match v.edit.take() {
        Some(Edit::Instruction(i, _)) => remove(v, i),
        Some(Edit::Condition(i, j, k, _)) => {
            if let Some(e) = v.prog.entries.get_mut(i)
                && let Some(and) = e.conditions.get_mut(j)
                && k < and.len()
            {
                and.remove(k);
                if and.is_empty() {
                    e.conditions.remove(j);
                }
            }
        }
        _ => {}
    }
    v.clamp_scroll();
    v.hits.clear();
}
fn cycle(v: &mut View, d: i32) {
    v.reset_editor_widgets();
    match v.edit.as_mut() {
        Some(Edit::Instruction(_, i)) => {
            let old = match i {
                Instr::Go(_) => 0,
                Instr::Deliver => 1,
                Instr::Fetch(_) => 2,
                Instr::Title(_) => 3,
                Instr::Throttle(_) => 4,
            };
            *i = match (old + d).rem_euclid(5) {
                0 => Instr::Go("*".into()),
                1 => Instr::Deliver,
                2 => Instr::Fetch(String::new()),
                3 => Instr::Title(String::new()),
                _ => Instr::Throttle(100),
            };
        }
        Some(Edit::Condition(_, _, _, c)) => {
            let old = CONDITION_ORDER
                .iter()
                .position(|&i| i == c.index())
                .unwrap_or_default();
            let next = (old as i32 + d).rem_euclid(CONDITION_ORDER.len() as i32) as usize;
            *c = Condition::defaults(CONDITION_ORDER[next]);
        }
        _ => {}
    }
    v.focus = 0;
    v.hits.clear();
}
fn nudge(v: &mut View, i: usize, d: i32, shift: bool) {
    fn bump(n: u8, d: i32, max: u8) -> u8 {
        (i32::from(n) + d).clamp(0, i32::from(max)) as u8
    }
    let Some(e) = v.edit.as_mut() else { return };
    match e {
        Edit::Instruction(_, Instr::Throttle(n)) => {
            *n = bump(*n, d * if shift { 25 } else { 5 }, 100).max(5)
        }
        Edit::Condition(_, _, _, c) => match c {
            Condition::Delay(n, u) | Condition::Idle(n, u) => {
                if i == 0 {
                    *n = (*n as i32 + d * if shift { 15 } else { 1 }).clamp(0, 120) as u32;
                } else {
                    *u = bump(*u, d, 2);
                }
            }
            Condition::Time(h, m, r) => match i {
                0 => *h = bump(*h, d * if shift { 6 } else { 1 }, 23),
                1 => *m = bump(*m, d * if shift { 15 } else { 1 }, 59),
                _ => *r = bump(*r, d, 9),
            },
            Condition::Passengers(n, y) => {
                if i == 0 {
                    *n = bump(*n, d * if shift { 5 } else { 1 }, 20);
                } else {
                    *y = d > 0;
                }
            }
            Condition::Fluid(n, op, _) => {
                if i == 0 {
                    *n = (*n as i32 + d).clamp(0, 99999) as u32;
                } else if i == 1 {
                    *op = bump(*op, d, 2);
                }
            }
            Condition::Item(n, op, stacks, _) => match i {
                0 => *n = (*n as i32 + d).clamp(0, 99999) as u32,
                1 => *op = bump(*op, d, 2),
                _ => *stacks = d > 0,
            },
            Condition::Link(low, _) => *low = d > 0,
            _ => {}
        },
        _ => {}
    }
    if i == 0
        && matches!(
            e,
            Edit::Condition(_, _, _, Condition::Item(..) | Condition::Fluid(..))
        )
    {
        reset_text_value(v);
    }
}
fn invoke(v: &mut View, a: Act, button: i32, shift: bool) {
    if button == 1
        && let Act::Cond(i, j, k) = a
    {
        let e = Edit::Condition(i, j, k, Condition::defaults(0));
        if e.may_delete(&v.prog) {
            v.start(e);
            delete(v);
        }
        return;
    }
    if button == 1
        && let Act::Sample(i) = a
    {
        if let Some(Edit::Condition(_, _, _, c)) = v.edit.as_mut() {
            c.set_sample(i, None);
        }
        v.sample_slot = None;
        return;
    }
    if let Act::Field(i) = a {
        if matches!(button, 0 | 1) {
            v.focus = i;
            nudge(v, i, if button == 0 { 1 } else { -1 }, shift);
        }
        return;
    }
    if button != 0 {
        return;
    }
    match a {
        Act::Confirm => v.close = true,
        Act::Cycle => v.prog.cyclic = !v.prog.cyclic,
        Act::Reset => v.prog.progress = 0,
        Act::Skip => {
            if v.prog.entries.len() > 1 {
                v.prog.progress = (v.prog.progress + 1) % v.prog.entries.len();
            }
        }
        Act::New => {
            if v.prog.entries.len() < MAX {
                v.start(Edit::Instruction(
                    v.prog.entries.len(),
                    Instr::Go("*".into()),
                ));
            }
        }
        Act::Instr(i) => {
            if let Some(e) = v.prog.entries.get(i) {
                v.start(Edit::Instruction(i, e.instr.clone()));
            }
        }
        Act::Del(i) => remove(v, i),
        Act::Dup(i) => {
            if v.prog.entries.len() < MAX
                && let Some(e) = v.prog.entries.get(i)
            {
                v.prog.entries.insert(i, e.clone());
                v.xs.insert(i, 0);
                v.clamp_scroll();
            }
        }
        Act::Move(i, step) => {
            let j = i.saturating_add_signed(step as isize);
            if i < v.prog.entries.len() && j < v.prog.entries.len() {
                v.prog.entries.swap(i, j);
                v.xs.swap(i, j);
                if v.prog.progress == i {
                    v.prog.progress = j;
                } else if v.prog.progress == j {
                    v.prog.progress = i;
                }
            }
        }
        Act::Cond(i, j, k) => {
            if let Some(c) = v
                .prog
                .entries
                .get(i)
                .and_then(|e| e.conditions.get(j))
                .and_then(|g| g.get(k))
            {
                v.start(Edit::Condition(i, j, k, c.clone()));
            }
        }
        Act::NewCond(i, j) => {
            if let Some(e) = v.prog.entries.get(i) {
                let k = e.conditions.get(j).map_or(0, Vec::len);
                if j <= e.conditions.len() && j < MAX_OR && k < MAX_AND {
                    v.start(Edit::Condition(i, j, k, Condition::defaults(0)));
                }
            }
        }
        Act::Save => confirm(v),
        Act::Delete => delete(v),
        Act::Type(dir) => cycle(v, dir),
        Act::Sample(i) => {
            v.sample_slot = if v.sample_slot == Some(i) {
                None
            } else {
                Some(i)
            };
        }
        Act::Pick(_) => {}
        Act::Col(i, dir) => {
            v.shift_column(i, dir);
        }
        Act::Field(_) | Act::Nothing => {}
    }
    v.hits.clear();
}
pub(crate) fn mouse(h: &dyn ClientHost, pos: [f32; 2], button: i32, release: bool) -> bool {
    let mut lock = state();
    let Some(v) = lock.view.as_mut() else {
        return false;
    };
    if release {
        let _ = v.widgets.mouse_released(button);
        return true;
    }
    if let Some(text) = v.suggest.as_mut().and_then(|s| s.click(pos)) {
        use_suggestion(v, &text);
        return true;
    }
    let modifiers = h.modifiers();
    if v.widgets
        .mouse_pressed(h, pos, button, modifiers.bits)
        .handled()
    {
        if let Some(Act::Field(i)) = v.action(pos) {
            v.focus = i;
        }
        return true;
    }
    if let Some(a) = v.action(pos) {
        if let Act::Pick(i) = a {
            if button == 0
                && let Some(slot) = v.sample_slot
                && let Some(Edit::Condition(_, _, _, c)) = v.edit.as_mut()
                && let Some(value) = v.tray.as_ref().and_then(|tray| tray.current(h, i))
            {
                c.set_sample(slot, value);
                v.sample_slot = None;
                v.hits.clear();
            }
        } else {
            invoke(v, a, button, modifiers.shift());
        }
    }
    true
}
pub(crate) fn drag(h: &dyn ClientHost, pos: [f32; 2], button: i32) -> bool {
    let mut s = state();
    s.view
        .as_mut()
        .is_some_and(|v| v.widgets.mouse_dragged(h, pos, button).handled())
}
pub(crate) fn scroll(pos: [f32; 2], dy: f64, modifiers: u32) -> bool {
    let mut s = state();
    let Some(v) = s.view.as_mut() else {
        return false;
    };
    if !dy.is_finite() || dy == 0. {
        return true;
    }
    if v.suggest.as_mut().is_some_and(|s| s.scroll(pos, dy)) {
        return true;
    }
    let dir = dy.signum() as i32;
    if v.edit.is_none() {
        if modifiers & 1 != 0
            && let Some(i) = v
                .scroll_areas
                .iter()
                .find_map(|(i, r)| hit(pos, *r).then_some(*i))
        {
            v.shift_column(i, -dir);
            return true;
        }
        v.y -= dy.clamp(-20., 20.) as f32 * 12.;
        v.clamp_scroll();
        v.hits.clear();
    } else if let Some(a) = v.action(pos) {
        match a {
            Act::Type(_) => cycle(v, -dir),
            Act::Field(i) => nudge(v, i, dir, modifiers & 1 != 0),
            _ => {}
        }
    }
    true
}
pub(crate) fn key(h: &dyn ClientHost, k: &str, modifiers: u32) -> bool {
    let mut s = state();
    let Some(v) = s.view.as_mut() else {
        return false;
    };
    match v.suggest.as_mut().map(|s| s.key(k, modifiers & 1 != 0)) {
        Some(crate::suggest::Pressed::Taken) => return true,
        Some(crate::suggest::Pressed::Use(text)) => {
            use_suggestion(v, &text);
            return true;
        }
        _ => {}
    }
    if k == "key.keyboard.escape" {
        if v.sample_slot.take().is_some() {
            return true;
        }
        if v.edit.take().is_some() {
            v.reset_editor_widgets();
            v.hits.clear();
            return true;
        }
        return false;
    }
    match v.widgets.key_pressed(h, k, modifiers) {
        Outcome::Changed(_) => {
            sync_text(v);
            return true;
        }
        Outcome::Submitted(_) => {
            confirm(v);
            return true;
        }
        a if a.handled() => return true,
        _ => {}
    }
    match k {
        "key.keyboard.enter" | "key.keyboard.keypad.enter" => {
            if v.edit.is_some() {
                confirm(v);
            } else {
                v.close = true;
            }
        }
        "key.keyboard.up"
        | "key.keyboard.down"
        | "key.keyboard.keypad.add"
        | "key.keyboard.keypad.subtract" => {
            let dir = if k.ends_with("up") || k.ends_with("add") {
                1
            } else {
                -1
            };
            nudge(v, v.focus, dir, modifiers & 1 != 0);
        }
        // Клавиши JEI над предметом.
        _ => return false,
    }
    true
}
pub(crate) fn typed(h: &dyn ClientHost, c: char) -> bool {
    let mut s = state();
    let Some(v) = s.view.as_mut() else {
        return false;
    };
    if matches!(v.widgets.char_typed(h, c), Outcome::Changed(_)) {
        sync_text(v);
    }
    true
}

/// Окно для JEI (`ScheduleScreen.getExtraAreas`: x + ширина, y + высота − 56, 48×48). Слоты
/// инвентаря и образца в Create действуют, только когда открыта правка.
pub(crate) fn jei_view(h: &dyn ClientHost, size: [f32; 2], m: [f32; 2]) -> Option<crate::jei::View> {
    let s = state();
    let v = s.view.as_ref()?;
    let sheet = layout::Sheet::new(size);
    let [x, y, w, height] = sheet.rect(0., 0., 256., 226.);
    let ghosts: Vec<_> = v
        .hits
        .iter()
        .filter_map(|z| match z.act {
            Act::Sample(i) => Some((i as i32, [z.rect[0] + 1., z.rect[1] + 1., 16., 16.])),
            _ => None,
        })
        .collect();
    let sample = match (v.edit.as_ref(), v.action(m)) {
        (Some(Edit::Condition(_, _, _, c)), Some(Act::Sample(i))) => c.sample(i).and_then(|n| ItemStack::from_nbt(h, n)),
        _ => None,
    };
    let pack = || {
        let tray = v.tray.as_ref().filter(|_| v.edit.is_some())?;
        tray.slots().find(|(i, _)| hit(m, sheet.inventory(*i)))?.1.clone()
    };
    let sample = sample.or_else(pack);
    Some(crate::jei::View {
        kind: "filter",
        rect: [x, y, w, height],
        extra: vec![[x + w, y + height - 56., 48., 48.]],
        ghosts,
        hover: sample.map(|s| crate::filters::id_of(h, &s)),
        typing: v.widgets.focused().is_some(),
        ..Default::default()
    })
}

pub(crate) fn jei_ghost(h: &dyn ClientHost, slot: i32, stack: &ItemStack) -> bool {
    let mut s = state();
    let Some(v) = s.view.as_mut() else { return false };
    if let Some(Edit::Condition(_, _, _, c)) = v.edit.as_mut()
        && (0..c.sample_count() as i32).contains(&slot)
    {
        c.set_sample(slot as usize, stack.to_nbt(h));
        v.sample_slot = None;
        v.hits.clear();
    }
    true
}

#[cfg(test)]
mod tests;
