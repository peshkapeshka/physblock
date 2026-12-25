//! Create 6.0.10 (MIT): DestinationSuggestions, AddressEditBoxHelper, подсказки AddressEditBox,
//! ScheduleScreen.getViableStations. Список — `CommandSuggestions.SuggestionsList` игры.
//! Станции и планшеты рядом клиент Horizon перечислить не может: их присылает сервер, когда
//! открывается окно с таким полем.
use crate::createui::{TO_SERVER_UI, UI_SUGGEST, UiMsg};
use rapier3d_f64::glamx::{DVec3, IVec3};
use mod_api::{ClientHost, DrawContext, LevelRef, PayloadCodec, PlayerRef, ServerHost, Text, ToClient};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};

const LIMIT: usize = 7;
const ROW: f32 = 12.;
const FILL: u32 = 0xEE_303030;
/// Предел ответа сервера.
const MOST: usize = 512;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Source {
    Addresses = 0,
    Stations = 1,
}

#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub(crate) struct Hint {
    pub graph: i32,
    pub name: String,
    pub distance: i32,
}
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub(crate) struct Hints {
    source: u8,
    list: Vec<Hint>,
}
pub(crate) static PACKET: OnceLock<ToClient<Hints>> = OnceLock::new();

#[derive(Default)]
struct Known {
    age: u64,
    lists: [Vec<Hint>; 2],
}
static KNOWN: Mutex<Known> = Mutex::new(Known { age: 0, lists: [Vec::new(), Vec::new()] });
static WANTED: AtomicU8 = AtomicU8::new(0);
fn known() -> MutexGuard<'static, Known> {
    KNOWN.lock().unwrap_or_else(|e| e.into_inner())
}
pub(crate) fn clear() {
    *known() = Known::default();
    WANTED.store(0, Ordering::Relaxed);
}
pub(crate) fn receive(m: Hints) {
    let mut k = known();
    if let Some(l) = k.lists.get_mut(usize::from(m.source)) {
        *l = m.list;
        k.age += 1;
    }
}
/// Спросить сервер: окно с полем открылось.
pub(crate) fn request(s: Source) {
    WANTED.fetch_or(1 << s as u8, Ordering::Relaxed);
}
pub(crate) fn tick(h: &mut dyn ClientHost) {
    let want = WANTED.swap(0, Ordering::Relaxed);
    if want == 0 {
        return;
    }
    if let Some(tx) = TO_SERVER_UI.get() {
        for s in 0..2 {
            if want & 1 << s != 0 {
                let mut m = UiMsg::at(UI_SUGGEST, IVec3::ZERO);
                m.a = s;
                let _ = tx.send(h, &m);
            }
        }
    }
}

/// Имена станций подходящих сетей: сеть годится, если в ней есть станция для каждого из
/// остальных пунктов расписания (`getViableStations`).
pub(crate) fn stations(others: &[&str]) -> (u64, Vec<(i32, String)>) {
    let k = known();
    (k.age, viable(&k.lists[1], others))
}
fn viable(all: &[Hint], others: &[&str]) -> Vec<(i32, String)> {
    let graphs: std::collections::BTreeSet<i32> = all.iter().map(|s| s.graph).collect();
    let mut good: std::collections::BTreeSet<i32> = graphs.iter().copied()
        .filter(|g| others.iter().filter(|o| !o.trim().is_empty())
            .all(|o| all.iter().any(|s| s.graph == *g && crate::package::glob_matches(o, &s.name))))
        .collect();
    if good.is_empty() {
        good = graphs;
    }
    let mut seen = std::collections::HashSet::new();
    all.iter().filter(|s| good.contains(&s.graph) && seen.insert(s.name.as_str())).map(|s| (s.distance, s.name.clone())).collect()
}

// ───────────────────────── сервер ─────────────────────────

/// `AddressEditBoxHelper.appendAddresses`: неотмеченные записи планшета, начинающиеся на «#».
fn addresses(book: &crate::clipboard::Book, out: &mut Vec<String>) {
    for e in book.pages.iter().flatten().filter(|e| !e.checked) {
        if let Some(a) = e.text.strip_prefix('#').map(str::trim)
            && !a.is_empty()
            && !out.iter().any(|x| x == a)
            && out.len() < MOST
        {
            out.push(a.to_owned());
        }
    }
}
pub(crate) fn answer(h: &mut dyn ServerHost, l: LevelRef, p: PlayerRef, m: &UiMsg) {
    let Some(packet) = PACKET.get() else { return };
    let Some(at) = p.entity().position(h) else { return };
    let at = DVec3::from_array(at);
    let list = match m.a {
        0 => {
            let mut out = vec![];
            for (_, s) in p.inventory_slots(h).unwrap_or_default().into_iter().filter(|(i, _)| *i < 36) {
                if s.item().id(h) == crate::clipboard::ID {
                    addresses(&crate::clipboard::read(crate::package::own(&s, crate::clipboard::CONTENT).as_ref()), &mut out);
                }
            }
            let c = at.floor().as_ivec3();
            let (lo, hi) = (c - IVec3::splat(33), c + IVec3::splat(34));
            for b in l.block_entities(h, lo.to_array(), hi.to_array()).unwrap_or_default() {
                let q = IVec3::from_array(b.pos);
                if b.id == crate::clipboard::ID && at.distance_squared(q.as_dvec3() + 0.5) <= 1024. {
                    addresses(&crate::clipboard::read(crate::clipboard::blocktag(h, l, b.pos).as_ref()), &mut out);
                }
            }
            out.into_iter().map(|name| Hint { graph: 0, name, distance: 0 }).collect()
        }
        1 => {
            let mut ids: Vec<u128> = vec![];
            crate::railway::network::named_stations().into_iter().take(MOST).map(|(graph, name, q)| {
                let n = ids.iter().position(|g| *g == graph).unwrap_or_else(|| {
                    ids.push(graph);
                    ids.len() - 1
                });
                Hint { graph: n as i32, name, distance: (q.as_dvec3() + DVec3::new(0.5, 0., 0.5)).distance(at) as i32 }
            }).collect()
        }
        _ => return,
    };
    let _ = packet.send(h, p, &Hints { source: m.a as u8, list });
}

// ───────────────────────── список под полем ─────────────────────────

/// Что сделала клавиша.
#[derive(Debug, PartialEq)]
pub(crate) enum Pressed {
    Pass,
    Taken,
    Use(String),
}
/// Поле глазами списка: текст, курсор (байты) и выделенное.
#[derive(Clone, Copy)]
pub(crate) struct Field<'a> {
    pub value: &'a str,
    pub cursor: usize,
    pub selected: &'a str,
    pub focused: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct Suggest {
    /// `localAddress`: первым, раньше прочих.
    local: Option<String>,
    options: Vec<(i32, String)>,
    age: Option<u64>,
    /// `AddressEditBox.tick` пересчитывает скрытый список каждый тик, расписание — по правке.
    steady: bool,
    above: bool,
    active: bool,
    seen: Option<String>,
    previous: Option<String>,
    list: Vec<String>,
    offset: usize,
    current: usize,
    cycles: bool,
    rect: [f32; 4],
    mouse: Option<[f32; 2]>,
}
impl Suggest {
    fn new(steady: bool, above: bool, local: Option<String>) -> Self {
        Self {
            local, options: vec![], age: None, steady, above, active: false, seen: None, previous: None,
            list: vec![], offset: 0, current: 0, cycles: false, rect: [0.; 4], mouse: None,
        }
    }
    /// Поле адреса (`AddressEditBox`).
    pub fn addresses(above: bool, local: Option<String>) -> Self {
        request(Source::Addresses);
        Self::new(true, above, local)
    }
    /// Пункт назначения расписания.
    pub fn stations() -> Self {
        Self::new(false, false, None)
    }
    /// Нет ни одного варианта: рисуется планшет с пояснением.
    pub fn is_empty(&self) -> bool {
        self.options.is_empty()
    }
    pub fn set_options(&mut self, age: u64, options: Vec<(i32, String)>) {
        if self.age != Some(age) {
            self.age = Some(age);
            self.options = options;
            self.previous = None;
        }
    }
    fn sync_addresses(&mut self) {
        let k = known();
        if self.age != Some(k.age) {
            let mut o: Vec<(i32, String)> = self.local.iter().map(|a| (-1, a.clone())).collect();
            o.extend(k.lists[0].iter().filter(|a| self.local.as_ref() != Some(&a.name)).map(|a| (0, a.name.clone())));
            self.set_options(k.age, o);
        }
    }
    /// `updateCommandInfo`.
    fn update(&mut self, f: Field<'_>) {
        let mut text = f.value.get(..f.cursor).unwrap_or(f.value).to_owned();
        if !f.selected.trim().is_empty() {
            text = text.replace(f.selected, "");
        }
        if self.previous.as_ref() == Some(&text) {
            return;
        }
        if !self.active {
            self.list.clear();
            return;
        }
        let low = text.to_lowercase();
        let mut found: Vec<&(i32, String)> = self.options.iter().filter(|(_, s)| *s != text && s.to_lowercase().starts_with(&low)).collect();
        found.sort_by_key(|(d, _)| *d);
        self.list = found.into_iter().map(|(_, s)| s.clone()).collect();
        self.previous = Some(text);
        (self.offset, self.current, self.cycles, self.mouse) = (0, 0, false, None);
    }
    /// Раз в кадр: правка поля, фокус, новые варианты.
    pub fn tick(&mut self, f: Field<'_>) {
        if self.steady {
            self.sync_addresses();
            if !f.focused {
                self.list.clear();
            } else if self.list.is_empty() {
                self.update(f);
            }
        }
        if self.seen.as_deref() != Some(f.value) {
            self.seen = Some(f.value.to_owned());
            self.update(f);
        }
        if self.active != f.focused {
            self.active = f.focused;
            self.update(f);
        } else if self.previous.is_none() {
            self.update(f);
        }
    }
    fn last(&self) -> usize {
        self.list.len().saturating_sub(LIMIT)
    }
    fn cycle(&mut self, by: i32) {
        let n = self.list.len() as i32;
        self.current = (self.current as i32 + by).rem_euclid(n) as usize;
        if self.current < self.offset {
            self.offset = self.current.min(self.last());
        } else if self.current > self.offset + LIMIT - 1 {
            self.offset = (self.current - LIMIT).min(self.last());
        }
    }
    fn take(&mut self) -> String {
        self.cycles = true;
        self.list[self.current].clone()
    }
    pub fn key(&mut self, k: &str, shift: bool) -> Pressed {
        let k = k.strip_prefix("key.keyboard.").unwrap_or(k);
        if self.list.is_empty() {
            // `showSuggestions(true)`: Tab в поле никуда не уходит.
            return if k == "tab" && self.active { Pressed::Taken } else { Pressed::Pass };
        }
        match k {
            "up" | "down" => {
                self.cycle(if k == "up" { -1 } else { 1 });
                self.cycles = false;
                Pressed::Taken
            }
            "tab" => {
                if self.cycles {
                    self.cycle(if shift { -1 } else { 1 });
                }
                Pressed::Use(self.take())
            }
            "escape" => {
                self.list.clear();
                Pressed::Taken
            }
            _ => Pressed::Pass,
        }
    }
    fn inside(&self, m: [f32; 2]) -> bool {
        let [x, y, w, h] = self.rect;
        !self.list.is_empty() && m[0] >= x && m[1] >= y && m[0] < x + w && m[1] < y + h
    }
    /// Клик по списку: выбранная строка.
    pub fn click(&mut self, m: [f32; 2]) -> Option<String> {
        if !self.inside(m) {
            return None;
        }
        self.current = (((m[1] - self.rect[1]) / ROW) as usize + self.offset).min(self.list.len() - 1);
        Some(self.take())
    }
    pub fn scroll(&mut self, m: [f32; 2], dy: f64) -> bool {
        if !self.inside(m) {
            return false;
        }
        self.offset = (self.offset as f64 - dy.clamp(-1., 1.)).clamp(0., self.last() as f64) as usize;
        true
    }
    /// Серый хвост в поле (`EditBox.setSuggestion`).
    pub fn suffix(&self, value: &str) -> Option<String> {
        self.list.get(self.current)?.strip_prefix(value).map(str::to_owned)
    }
    /// `field` — прямоугольник поля.
    pub fn draw(&mut self, d: &mut dyn DrawContext, field: [f32; 4], m: [f32; 2]) {
        if self.list.is_empty() {
            return;
        }
        let w = self.list.iter().map(|s| d.text_width(s)).fold(0., f32::max);
        let rows = self.list.len().min(LIMIT);
        let x = field[0].min(field[0] + field[2] - w).max(0.);
        let h = rows as f32 * ROW;
        let y = if self.above { field[1] - 3. - h } else { field[1] + field[3] };
        self.rect = [x - 1., y, w + 1., h];
        let [rx, ry, rw, _] = self.rect;
        let (up, down) = (self.offset > 0, self.list.len() > self.offset + rows);
        if up || down {
            for (on, line) in [(up, ry - 1.), (down, ry + h)] {
                d.fill([rx, line, rw, 1.], FILL);
                if on {
                    for i in (0..rw as i32).step_by(2) {
                        d.fill([rx + i as f32, line, 1., 1.], 0xFF_FFFFFF);
                    }
                }
            }
        }
        let moved = self.mouse != Some(m);
        self.mouse = Some(m);
        for i in 0..rows {
            let top = ry + ROW * i as f32;
            d.fill([rx, top, rw, ROW], FILL);
            if moved && m[0] > rx && m[0] < rx + rw && m[1] > top && m[1] < top + ROW {
                self.current = self.offset + i;
            }
            let at = self.offset + i;
            d.text(&self.list[at], [rx + 1., top + 2.], if at == self.current { 0xFF_FFFF00 } else { 0xFF_AAAAAA }, true);
        }
    }
}

/// Планшет справа от поля, когда предложить нечего.
pub(crate) fn clipboard_tip(h: &dyn ClientHost, d: &mut dyn DrawContext, field: [f32; 4], m: [f32; 2]) {
    let (x, y) = (field[0] + field[2] + 4., field[1] - 4.);
    if let Some(k) = mod_api::Identifier::parse(crate::clipboard::ID).ok().and_then(|i| h.item_key(&i)) {
        d.item(k, [x, y], 16.);
    }
    if m[0] >= x && m[0] < x + 16. && m[1] >= y && m[1] < y + 16. {
        let line = |n: &str, c: &str| Text::translate(format!("create.gui.address_box.clipboard_tip{n}"), vec![]).with_style(crate::package::color(c));
        let tip = [line("", "#5391e1"), line("_1", "gray"), line("_2", "gray"), line("_3", "gray"), line("_4", "dark_gray")];
        let _ = d.gui_tooltip(&tip, m);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn at<'a>(value: &'a str, selected: &'a str) -> Field<'a> {
        Field { value, cursor: value.len(), selected, focused: true }
    }
    #[test]
    fn list_follows_the_typed_prefix_and_distance() {
        let mut s = Suggest::stations();
        s.set_options(1, vec![(9, "Порт".into()), (3, "Поле".into()), (1, "Мост".into())]);
        s.tick(at("", ""));
        assert_eq!(s.list, ["Мост", "Поле", "Порт"]);
        s.tick(at("по", ""));
        assert_eq!(s.list, ["Поле", "Порт"]);
        assert_eq!(s.key("key.keyboard.down", false), Pressed::Taken);
        assert_eq!(s.key("key.keyboard.tab", false), Pressed::Use("Порт".into()));
        s.tick(at("Порт", ""));
        assert!(s.list.is_empty());
        assert_eq!(s.key("key.keyboard.escape", false), Pressed::Pass);
        assert_eq!(s.suffix("По"), None);
    }
    #[test]
    fn whole_selection_counts_as_empty_text() {
        let mut s = Suggest::stations();
        s.set_options(1, vec![(0, "Мост".into())]);
        s.tick(at("Порт", "Порт"));
        assert_eq!(s.list, ["Мост"]);
    }
    #[test]
    fn only_networks_with_every_other_stop_are_offered() {
        let h = |graph, name: &str| Hint { graph, name: name.into(), distance: 0 };
        let all = [h(0, "А"), h(0, "Б"), h(1, "В"), h(1, "Б")];
        let names = |o: &[&str]| viable(&all, o).into_iter().map(|x| x.1).collect::<Vec<_>>();
        assert_eq!(names(&["А"]), ["А", "Б"]);
        assert_eq!(names(&["", "Б"]), ["А", "Б", "В"]);
        assert_eq!(names(&["нет"]).len(), 3);
    }
    #[test]
    fn clipboard_addresses_skip_checked_and_plain_lines() {
        let e = |checked, text: &str| crate::clipboard::Entry { checked, text: text.into(), ..Default::default() };
        let b = crate::clipboard::Book { pages: vec![vec![e(false, "# Склад"), e(true, "#Нет"), e(false, "доски"), e(false, "#"), e(false, "#Склад")]], ..Default::default() };
        let mut out = vec![];
        addresses(&b, &mut out);
        assert_eq!(out, ["Склад"]);
    }
}
