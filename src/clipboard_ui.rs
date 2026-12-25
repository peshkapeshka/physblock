//! Create 6.0.10 (MIT): ClipboardScreen, ClipboardEntry, ClipboardEditPacket,
//! AllGuiTextures / AllIcons. Native font splitting and literal Unicode editing.
use super::*;
use crate::clipboard::{Book, Entry, Stamp};
use mod_api::{BlockEntityRef, DrawContext, ItemStack, LevelRef, Text};
#[derive(Clone, Debug)]
struct Board {
    pos: [i32; 3],
    dim: String,
    level: LevelRef,
    handle: BlockEntityRef,
    stamp: Stamp,
}
#[derive(Clone, Debug)]
enum Target {
    Slot(usize),
    Block(Board),
}
struct View {
    b: Book,
    target: Target,
    edit: Option<usize>,
    cursor: usize,
    anchor: usize,
    origin: [f32; 2],
    blink: u32,
    changed: bool,
    written_index: usize,
    pending_legacy: u8,
}
#[derive(Default)]
struct Ui {
    pending: Option<View>,
    v: Option<View>,
    out: Option<View>,
    close: bool,
}
static UI: LazyLock<Mutex<Ui>> = LazyLock::new(Default::default);
fn ui() -> std::sync::MutexGuard<'static, Ui> {
    UI.lock().unwrap_or_else(|e| e.into_inner())
}
fn view(t: Target, mut b: Book) -> View {
    if b.pages.is_empty() {
        b.pages.push(vec![]);
    }
    let start = b.pages[b.index].is_empty();
    if start {
        b.pages[b.index].push(Entry::default());
    }
    let edit = if start && !b.readonly { Some(0) } else { None };
    let written_index = b.index;
    View {
        b,
        target: t,
        edit,
        cursor: 0,
        anchor: 0,
        origin: [0.; 2],
        blink: 0,
        changed: false,
        written_index,
        pending_legacy: 0,
    }
}
pub fn open_item(h: &dyn ClientHost, s: &ItemStack) {
    let Some(slot) = h.local_player().and_then(|p| p.selected_slot(h)) else {
        return;
    };
    ui().pending = Some(view(
        Target::Slot(slot),
        crate::clipboard::read(crate::package::own(s, crate::clipboard::CONTENT).as_ref()),
    ));
}
pub fn open_block(h: &dyn ClientHost, level: LevelRef, pos: [i32; 3]) {
    let Some(dim) = level.dimension().id(h) else {
        return;
    };
    let Some((handle, stamp, book)) = crate::clipboard::visible_board(h, level, pos) else {
        return;
    };
    ui().pending = Some(view(
        Target::Block(Board {
            pos,
            dim,
            level,
            handle,
            stamp,
        }),
        book,
    ));
}

pub fn clear() {
    *ui() = Ui::default();
}

fn message_book(book: &Book, written_index: usize, closing: bool) -> Book {
    let mut b = book.clone();
    if closing {
        let index = b.index;
        for page in &mut b.pages {
            page.retain(|e| !e.text.trim().is_empty());
        }
        b.index = b.pages.iter().take(index).filter(|p| !p.is_empty()).count();
        b.pages.retain(|p| !p.is_empty());
        b.index = b.index.min(b.pages.len().saturating_sub(1));
    } else {
        b.index = written_index.min(b.pages.len().saturating_sub(1));
    }
    b
}

fn msg(v: &View, closing: bool) -> crate::createui::UiMsg {
    let mut m = crate::createui::UiMsg::at(
        crate::createui::UI_CLIPBOARD,
        if let Target::Block(t) = &v.target {
            IVec3::from_array(t.pos)
        } else {
            IVec3::ZERO
        },
    );
    let pages = crate::clipboard::wire(&message_book(&v.b, v.written_index, closing));
    match &v.target {
        Target::Block(t) => {
            m.value = if closing { 1 } else { 2 };
            m.body = t.stamp.board;
            m.state = format!("{};{pages}", t.dim);
        }
        Target::Slot(i) => {
            m.a = *i as i32;
            m.state = pages;
        }
    }
    m
}

pub fn closing() {
    let mut u = ui();
    if let Some(v) = u.v.take() {
        u.out = Some(v);
    }
}

#[derive(PartialEq, Debug)]
enum Change {
    Unchanged,
    Own,
    Other,
    Replaced,
}
fn update_kind(was: Stamp, now: Stamp, local: u128) -> Change {
    if was == now {
        return Change::Unchanged;
    }
    if was.board != 0 && was.board != now.board {
        return Change::Replaced;
    }
    if now.editor == Some(local) {
        Change::Own
    } else {
        Change::Other
    }
}

fn observe(v: &mut View, t: Board, stamp: Stamp, mut book: Book, local: u128) -> bool {
    match update_kind(t.stamp, stamp, local) {
        Change::Replaced => false,
        Change::Unchanged => true,
        Change::Own => {
            // A native BE update is also the sender's acknowledgement. It
            // must not interrupt typing or revert newer unsent input.
            v.target = Target::Block(Board { stamp, ..t });
            v.pending_legacy = 0;
            true
        }
        Change::Other => {
            // ClipboardBlockEntity.reopenWith: keep the page when possible,
            // cancel selection/editing for a nonempty replacement page.
            let written_index = book.index;
            book.index = v.b.index.min(book.pages.len().saturating_sub(1));
            let origin = v.origin;
            let blink = v.blink;
            *v = view(Target::Block(Board { stamp, ..t }), book);
            v.origin = origin;
            v.blink = blink;
            v.written_index = written_index;
            true
        }
    }
}

fn current(h: &dyn ClientHost, t: &Board) -> Option<(PlayerRef, Stamp, Book)> {
    let local = h.local_player().filter(|p| p.level(h) == Some(t.level))?;
    if kinetics::block_of(&transport::state_at(h, t.level, IVec3::from_array(t.pos)))
        != crate::clipboard::ID
    {
        return None;
    }
    let (handle, stamp, book) = crate::clipboard::visible_board(h, t.level, t.pos)?;
    (handle == t.handle).then_some((local, stamp, book))
}
pub fn tick(h: &mut dyn ClientHost) {
    let pending = ui().pending.take();
    if let Some(v) = pending {
        if h.mod_screen_open(crate::createui::MOD_ID) {
            ui().v = Some(v);
        }
    }
    let (mut close, mut discard, mut live) = (std::mem::take(&mut ui().close), false, None);
    let screen_open = h.mod_screen() == Some(crate::createui::MOD_ID);
    {
        let mut u = ui();
        if let Some(v) = &mut u.v {
            v.blink = v.blink.wrapping_add(1);
            if let Target::Block(t) = v.target.clone() {
                if let Some((p, stamp, book)) = current(h, &t)
                    && observe(v, t.clone(), stamp, book, p.uuid())
                {
                    close |= !crate::clipboard::reaches(h, p, t.pos, 10.);
                    // Original sendIfEditingBlock only runs with multiple
                    // online players. The pinned port exposes the listed
                    // tab entries; no multiplayer presence is fabricated.
                    v.pending_legacy = v.pending_legacy.saturating_sub(1);
                    if !close
                        && screen_open
                        && v.changed
                        && v.pending_legacy == 0
                        && h.client_session()
                            .client_tab_list()
                            .is_some_and(|list| list.entries.len() > 1)
                    {
                        live = Some(msg(v, false));
                        if stamp.board == 0 {
                            v.pending_legacy = 24;
                        }
                        v.changed = false;
                    }
                } else {
                    close = true;
                    discard = true;
                }
            }
        }
        if discard {
            u.v = None;
        }
    }
    if close || !screen_open {
        closing();
        live = None;
        if close && screen_open {
            h.mod_screen_close(crate::createui::MOD_ID);
        }
    }
    let out = ui().out.take();
    let final_msg = out.and_then(|mut v| {
        if let Target::Block(t) = v.target.clone() {
            let (p, stamp, book) = current(h, &t)?;
            if !observe(&mut v, t, stamp, book, p.uuid()) {
                return None;
            }
            if stamp.board == 0 && v.pending_legacy > 0 {
                v.pending_legacy -= 1;
                ui().out = Some(v);
                return None;
            }
        }
        Some(msg(&v, true))
    });
    if let Some(m) = final_msg.or(live)
        && let Some(tx) = crate::createui::TO_SERVER_UI.get()
    {
        let _ = tx.send(h, &m);
    }
}
fn wrap(h: &dyn ClientHost, s: &str, width: i32) -> Vec<String> {
    let t = Text::literal(s);
    h.text_split(&t, width)
        .ok()
        .map(|v| v.iter().filter_map(|l| h.text_string(l).ok()).collect())
        .unwrap_or_default()
}
fn row_icon(h: &dyn ClientHost, e: &Entry) -> Option<ItemStack> {
    e.icon
        .as_ref()
        .and_then(|tag| ItemStack::from_nbt(h, tag))
        .filter(|s| s.count() > 0)
}
fn height(h: &dyn ClientHost, e: &Entry) -> i32 {
    12.max(3 + 9 * wrap(h, &e.text, if row_icon(h, e).is_some() { 134 } else { 150 }).len() as i32)
}
impl View {
    fn rows(&self) -> &[Entry] {
        &self.b.pages[self.b.index]
    }
    fn rows_mut(&mut self) -> &mut Vec<Entry> {
        &mut self.b.pages[self.b.index]
    }
    fn page(&mut self, d: i32) {
        let next = (self.b.index as i32 + d).clamp(0, 50) as usize;
        if next == self.b.index || self.b.readonly && next >= self.b.pages.len() {
            return;
        }
        if d < 0 && self.rows().iter().all(|e| e.text.trim().is_empty()) {
            let i = self.b.index;
            self.b.pages.remove(i);
        }
        self.b.index = next;
        if self.b.pages.len() <= next {
            self.b.pages.push(vec![])
        }
        self.edit = None;
        if self.rows().is_empty() {
            self.rows_mut().push(Entry::default());
            if !self.b.readonly {
                self.edit = Some(0);
                self.cursor = 0;
                self.anchor = 0
            }
        }
    }
    fn goto(&mut self, pos: usize, shift: bool) {
        self.cursor = pos;
        if !shift {
            self.anchor = pos;
        }
    }
    fn insert(&mut self, h: &dyn ClientHost, text: &str) {
        let Some(i) = self.edit else { return };
        if self.b.readonly || text.len() > 4096 {
            return;
        }
        let start = self.cursor.min(self.anchor);
        let end = self.cursor.max(self.anchor);
        let mut val = self.rows()[i].text.clone();
        if !val.is_char_boundary(start) || !val.is_char_boundary(end) || end > val.len() {
            return;
        }
        val.replace_range(start..end, text);
        if val.len() > 4096 {
            return;
        }
        let mut e = self.rows()[i].clone();
        e.text = val;
        if self
            .rows()
            .iter()
            .enumerate()
            .map(|(k, r)| height(h, if k == i { &e } else { r }))
            .sum::<i32>()
            >= 185
        {
            return;
        }
        self.changed |= self.rows()[i].text != e.text;
        self.rows_mut()[i] = e;
        self.goto(start + text.len(), false);
    }
    fn activate(&mut self, i: usize) {
        if self.b.readonly {
            return;
        }
        self.edit = Some(i);
        let n = self.rows()[i].text.len();
        self.goto(n, false);
    }
}
pub fn char_typed(h: &dyn ClientHost, c: char) -> bool {
    let mut u = ui();
    let Some(v) = &mut u.v else { return false };
    if !c.is_control() && c != '§' {
        v.insert(h, &c.to_string());
    }
    true
}
pub fn key(h: &dyn ClientHost, k: &str, mods: u32) -> bool {
    let mut u = ui();
    let Some(v) = &mut u.v else { return false };
    let shift = mods & 1 != 0;
    let ctrl = mods & 2 != 0;
    if k == "key.keyboard.escape" {
        return false;
    }
    if k == "key.keyboard.page.up" {
        v.page(-1);
        return true;
    }
    if k == "key.keyboard.page.down" {
        v.page(1);
        return true;
    }
    let Some(i) = v.edit else {
        if k == "key.keyboard.e" {
            u.close = true;
        }
        return true;
    };
    let s = v.rows()[i].text.clone();
    let a = v.cursor.min(v.anchor);
    let b = v.anchor.max(v.cursor);
    let prev = s[..v.cursor]
        .char_indices()
        .next_back()
        .map_or(0, |(n, _)| n);
    let next = s[v.cursor..]
        .chars()
        .next()
        .map_or(s.len(), |c| v.cursor + c.len_utf8());
    match k {
        "key.keyboard.a" if ctrl => {
            v.anchor = 0;
            v.cursor = s.len();
        }
        "key.keyboard.c" | "key.keyboard.x" if ctrl => {
            let _ = h.set_clipboard_text(&s[a..b]);
            if k.ends_with('x') {
                v.insert(h, "")
            }
        }
        "key.keyboard.v" if ctrl => {
            if let Some(t) = h.clipboard_text() {
                let t: String = t
                    .chars()
                    .filter(|c| !c.is_control() || *c == '\n')
                    .take(4096)
                    .collect();
                v.insert(h, &t)
            }
        }
        "key.keyboard.enter" | "key.keyboard.keypad.enter" => {
            if shift {
                v.insert(h, "\n")
            } else if ctrl {
                v.edit = None
            } else if v.rows().iter().map(|e| height(h, e)).sum::<i32>() + 12 < 185 {
                if v.rows().get(i + 1).is_none_or(|e| !e.text.is_empty()) {
                    v.rows_mut().insert(i + 1, Entry::default());
                }
                v.activate(i + 1);
            }
        }
        "key.keyboard.left" => v.goto(
            if ctrl {
                s[..v.cursor]
                    .trim_end()
                    .rfind(char::is_whitespace)
                    .map_or(0, |j| j + s[j..].chars().next().map_or(0, char::len_utf8))
                    .min(v.cursor)
            } else {
                prev
            },
            shift,
        ),
        "key.keyboard.right" => v.goto(
            if ctrl {
                s[v.cursor..]
                    .find(char::is_whitespace)
                    .map_or(s.len(), |j| {
                        v.cursor + j + s[v.cursor + j..].chars().next().map_or(0, char::len_utf8)
                    })
            } else {
                next
            },
            shift,
        ),
        "key.keyboard.home" => v.goto(0, shift),
        "key.keyboard.end" => v.goto(s.len(), shift),
        "key.keyboard.up" if i > 0 => v.activate(i - 1),
        "key.keyboard.down" if i + 1 < v.rows().len() => v.activate(i + 1),
        "key.keyboard.backspace" => {
            if s.is_empty() && v.rows().len() > 1 {
                v.rows_mut().remove(i);
                v.activate(i.saturating_sub(1));
            } else {
                if a == b {
                    v.anchor = prev
                }
                v.insert(h, "")
            }
        }
        "key.keyboard.delete" => {
            if a == b {
                v.anchor = next
            }
            v.insert(h, "")
        }
        _ => {}
    }
    true
}
pub fn scroll(dy: f64) -> bool {
    let mut u = ui();
    let Some(v) = &mut u.v else { return false };
    if dy != 0. {
        v.page(if dy < 0. { 1 } else { -1 });
    }
    true
}
pub fn mouse(h: &dyn ClientHost, m: [f32; 2], b: i32, up: bool) -> bool {
    let mut u = ui();
    let Some(v) = &mut u.v else { return false };
    if b != 0 || up {
        return true;
    }
    let x = m[0] - v.origin[0];
    let y = m[1] - v.origin[1];
    let inside = |a: f32, b: f32, w: f32, ht: f32| x >= a && x < a + w && y >= b && y < b + ht;
    if inside(234., 175., 18., 18.) {
        u.close = true;
        return true;
    }
    if inside(234., 153., 18., 18.) {
        if !v.b.readonly {
            let before = v.rows().len();
            v.rows_mut().retain(|e| !e.checked);
            v.changed |= before != v.rows().len();
            if v.rows().is_empty() {
                v.rows_mut().push(Entry::default())
            }
            v.edit = None;
        }
        return true;
    }
    if inside(53., 229., 23., 13.) {
        v.page(-1);
        return true;
    }
    if inside(176., 229., 23., 13.) {
        v.page(1);
        return true;
    }
    if !inside(35., 49., 183., 190.) {
        return true;
    }
    let mut top = 49.;
    let mut idx = v.rows().len();
    for (i, e) in v.rows().iter().enumerate() {
        let n = height(h, e) as f32;
        if y < top + n {
            idx = i;
            break;
        }
        top += n;
    }
    if x < 55. {
        v.edit = None;
        if let Some(row) = v.rows_mut().get_mut(idx) {
            row.checked = !row.checked;
            let sound = if row.checked {
                "create:clipboard_check"
            } else {
                "create:clipboard_erase"
            };
            let _ = h.play_local_sound(&mod_api::SoundPlay::ui(sound), 0);
            v.changed = true;
        }
    } else if !v.b.readonly {
        if idx == v.rows().len() {
            if top - 49. + 12. >= 185. {
                return true;
            }
            v.rows_mut().push(Entry::default());
        }
        v.activate(idx);
        let text = &v.rows()[idx].text;
        let lines = wrap(h, text, 150);
        let line = ((y - top) / 9.).max(0.) as usize;
        if let Some(s) = lines.get(line) {
            let mut from = 0;
            for prev in lines.iter().take(line) {
                if let Some(i) = text[from..].find(prev) {
                    from += i + prev.len()
                }
            }
            let base = from + text[from..].find(s).unwrap_or(0);
            let mut width = 0;
            let mut pos = base;
            for ch in s.chars() {
                let n = h.text_width(&Text::literal(ch.to_string())).unwrap_or(6);
                if (width + n / 2) as f32 > x - 58. {
                    break;
                }
                width += n;
                pos += ch.len_utf8();
            }
            v.goto(pos.min(text.len()), false);
        }
    }
    true
}
pub fn render(h: &dyn ClientHost, d: &mut dyn DrawContext, m: [f32; 2]) {
    let mut u = ui();
    let Some(v) = u.v.as_mut() else { return };
    let [w, ht] = d.size();
    let x = ((w - 256.) / 2.).floor();
    let y = ((ht - 256.) / 2.).floor() - 8.;
    v.origin = [x, y];
    d.fill_gradient([0., 0., w, ht], 0xc0101010, 0xd0101010);
    d.sprite(
        "create:gui/clipboard",
        [0., 0., 256., 256.],
        [x, y, 256., 256.],
        None,
    );
    let ind = Text::translate(
        "book.pageIndicator",
        vec![
            Text::literal((v.b.index + 1).to_string()),
            Text::literal(v.b.pages.len().to_string()),
        ],
    );
    d.text(
        &h.text_string(&ind).unwrap_or_default(),
        [x + 150., y + 9.],
        0x43ffffff,
        false,
    );
    let mut tip = None;
    for (by, ix, iy, key) in [(153., 4, 7, "gui.clipboard.erase_checked"), (175., 4, 0, "station.close")] {
        let hover = m[0] >= x + 234. && m[0] < x + 252. && m[1] >= y + by && m[1] < y + by + 18.;
        d.sprite(
            "create:gui/widgets",
            [if hover { 18. } else { 0. }, 0., 18., 18.],
            [x + 234., y + by, 18., 18.],
            None,
        );
        d.sprite(
            "create:gui/icons",
            [(ix * 16) as f32, (iy * 16) as f32, 16., 16.],
            [x + 235., y + by + 1., 16., 16.],
            None,
        );
        if hover {
            tip = Some(Text::literal(crate::createui::tr(h, key)));
        }
    }
    for (bx, on, side) in [
        (53., v.b.index > 0, "backward"),
        (
            176.,
            v.b.index < 50 && (!v.b.readonly || v.b.index + 1 < v.b.pages.len()),
            "forward",
        ),
    ] {
        if on {
            let hov = m[0] >= x + bx && m[0] < x + bx + 23. && m[1] >= y + 229. && m[1] < y + 242.;
            d.sprite(
                &format!(
                    "gui/sprites/widget/page_{side}{}",
                    if hov { "_highlighted" } else { "" }
                ),
                [0., 0., 23., 13.],
                [x + bx, y + 229., 23., 13.],
                None,
            );
        }
    }
    let mut top = y + 50.;
    for (i, e) in v.rows().iter().enumerate() {
        let address = e.text.strip_prefix('#').filter(|s| !s.trim().is_empty());
        let editing = v.edit == Some(i);
        if address.is_some() {
            d.sprite(
                "create:gui/widgets",
                [if e.checked { 125. } else { 116. }, 7., 8., 8.],
                [x + 44., top, 8., 8.],
                None,
            );
        } else {
            d.text(
                "□",
                [x + 45., top + 1.],
                if e.checked { 0x668d7f6b } else { 0xff8d7f6b },
                false,
            );
            if e.checked {
                d.text("✔", [x + 45., top], 0xff31b25d, false);
            }
        }
        let text = if editing {
            &e.text
        } else {
            address.map(str::trim_start).unwrap_or(&e.text)
        };
        let icon = row_icon(h, e);
        let icon_offset = if icon.is_some() { 16 } else { 0 };
        let lines = wrap(h, text, if editing { 150 } else { 150 - icon_offset });
        if !lines.is_empty()
            && let Some(icon) = icon
        {
            d.item_stack(&icon, [x + 54., top], 16.);
        }
        for (j, s) in lines.iter().enumerate() {
            d.text(
                s,
                [
                    x + 58. + if editing { 0. } else { icon_offset as f32 },
                    top + 9. * j as f32,
                ],
                if e.checked && !editing {
                    if address.is_some() {
                        0x668d7f6b
                    } else {
                        0xff31b25d
                    }
                } else {
                    0xff311a00
                },
                false,
            );
        }
        if editing && v.blink / 6 % 2 == 0 {
            let p = &e.text[..v.cursor];
            let l = wrap(h, p, 150);
            let cw = l.last().map(|s| d.text_width(s)).unwrap_or(0.);
            let yy = top + 9. * l.len().saturating_sub(1) as f32;
            d.fill([x + 58. + cw, yy, 1., 9.], 0xff311a00);
        }
        top += height(h, e) as f32;
    }
    if let Some(t) = tip {
        let _ = d.gui_tooltip(&[t], m);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(text: &str) -> Entry {
        let mut r = Entry::default();
        r.text = text.into();
        r
    }

    fn board(stamp: Stamp) -> Board {
        let level = mod_api::testing::FakeHost::new().level.level();
        let pos = [1, 65, 3];
        let handle = mod_api::__private::game::block_entity_ref(level, pos, 12);
        Board {
            pos,
            level,
            handle,
            stamp,
            dim: "minecraft:overworld".into(),
        }
    }

    #[test]
    fn own_echo_retains_typing_remote_edit_reopens_on_same_valid_page() {
        let stamp = Stamp {
            board: 333,
            revision: 5,
            editor: Some(7),
        };
        let t = board(stamp);
        let mut v = view(
            Target::Block(t.clone()),
            Book {
                pages: vec![vec![row("a")], vec![row("typing")]],
                index: 1,
                readonly: false,
            },
        );
        v.activate(0);
        v.changed = true;
        let ack = Stamp {
            revision: 6,
            ..stamp
        };
        assert!(observe(&mut v, t, ack, Book::default(), 7));
        assert_eq!(v.rows()[0].text, "typing");
        assert_eq!(v.edit, Some(0));
        assert_eq!(v.cursor, "typing".len());
        assert!(v.changed);
        let Target::Block(t) = v.target.clone() else {
            panic!()
        };
        let foreign = Stamp {
            revision: 7,
            editor: Some(9),
            ..stamp
        };
        let remote = Book {
            pages: vec![vec![row("a")], vec![row("theirs")]],
            index: 0,
            readonly: false,
        };
        assert!(observe(&mut v, t, foreign, remote, 7));
        assert_eq!(v.b.index, 1);
        assert_eq!(v.rows()[0].text, "theirs");
        assert_eq!(v.edit, None);
        assert!(!v.changed);
        let Target::Block(t) = v.target.clone() else {
            panic!()
        };
        let shorter = Stamp {
            revision: 8,
            ..foreign
        };
        assert!(observe(&mut v, t, shorter, Book::default(), 7));
        assert_eq!(v.b.index, 0);
        assert_eq!(v.edit, Some(0));
    }

    #[test]
    fn live_snapshot_does_not_normalize_pages_but_close_does_once_without_mutating_ui() {
        let stamp = Stamp {
            board: 87,
            revision: 3,
            editor: None,
        };
        let book = Book {
            pages: vec![vec![row("")], vec![row("Unicode 🍎")], vec![row(" ")]],
            index: 2,
            readonly: false,
        };
        let mut v = view(Target::Block(board(stamp)), book.clone());
        v.written_index = 0;
        let live = msg(&v, false);
        assert_eq!(live.value, 2);
        assert_eq!(live.body, 87);
        assert_eq!(
            live.state,
            format!(
                "minecraft:overworld;{}",
                crate::clipboard::wire(&Book {
                    index: 0,
                    ..book.clone()
                })
            )
        );
        let done = msg(&v, true);
        assert_eq!(done.value, 1);
        assert_eq!(
            done.state,
            format!(
                "minecraft:overworld;{}",
                crate::clipboard::wire(&Book {
                    pages: vec![vec![row("Unicode 🍎")]],
                    index: 0,
                    readonly: false
                })
            )
        );
        assert_eq!(v.b, book);
        assert_eq!(
            update_kind(stamp, Stamp { board: 99, ..stamp }, 7),
            Change::Replaced
        );
    }
}
