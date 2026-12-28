//! Поле адреса Create (MIT): AddressEditBox и PackageFilterScreen.onAddressEdited.
//! Позиции курсора и границы выделения хранятся в байтах по границам символов UTF-8.
use mod_api::{ClientHost, DrawContext};

#[derive(Default, Clone)]
pub(crate) struct Address {
    pub value: String,
    pub focused: bool,
    /// Наибольшая длина (UTF-16); 0 — 25, как у поля адреса.
    pub max: usize,
    cursor: usize,
    anchor: usize,
    start: usize,
    /// Автодополнение адресов (`DestinationSuggestions`).
    suggest: Option<crate::suggest::Suggest>,
    /// Место поля на экране при последней отрисовке.
    place: [f32; 4],
}
fn allowed(c: char) -> bool {
    !c.is_control() && c != '§'
}
pub(crate) fn sanitize(s: &str) -> String {
    let mut len = 0;
    s.chars()
        .filter(|&c| allowed(c))
        .take_while(|c| {
            len += c.len_utf16();
            len <= 25
        })
        .collect()
}

impl Address {
    pub fn new(text: &str) -> Self {
        let value = sanitize(text);
        Self { cursor: value.len(), value, focused: true, ..Default::default() }
    }
    /// Поле адреса со списком из планшетов; `above` — список над полем.
    pub fn suggesting(text: &str, above: bool, local: Option<String>) -> Self {
        Self { suggest: Some(crate::suggest::Suggest::addresses(above, local)), focused: false, ..Self::new(text) }
    }
    fn use_suggestion(&mut self, text: &str) {
        self.value = sanitize(text);
        self.start = 0;
        self.deselect();
    }
    /// Клик по раскрытому списку.
    pub fn popup_click(&mut self, m: [f32; 2]) -> bool {
        let Some(text) = self.suggest.as_mut().and_then(|s| s.click(m)) else { return false };
        self.use_suggestion(&text);
        true
    }
    pub fn popup_scroll(&mut self, m: [f32; 2], dy: f64) -> bool {
        self.suggest.as_mut().is_some_and(|s| s.scroll(m, dy))
    }
    /// Список и планшет-подсказка: поверх остального окна.
    pub fn draw_popup(&mut self, host: &dyn ClientHost, draw: &mut dyn DrawContext, m: [f32; 2]) {
        let place = self.place;
        let Some(s) = self.suggest.as_mut() else { return };
        s.draw(draw, place, m);
        if s.is_empty() {
            crate::suggest::clipboard_tip(host, draw, place, m);
        }
    }
    /// Cursor and the other end of the selection, in bytes.
    pub fn marks(&self) -> (usize, usize) {
        (self.cursor, self.anchor)
    }
    fn selection(&self) -> std::ops::Range<usize> {
        self.cursor.min(self.anchor)..self.cursor.max(self.anchor)
    }
    /// Поле без ограничения адреса (`EditBox`: `maxLength`).
    pub fn with_max(text: &str, max: usize) -> Self {
        let value: String = text.chars().filter(|&c| allowed(c)).collect();
        Self { cursor: value.len(), anchor: value.len(), value, focused: false, max, ..Default::default() }
    }
    fn replace(&mut self, text: &str) {
        let limit = if self.max == 0 { 25 } else { self.max };
        let range = self.selection();
        let mut n = self.value.encode_utf16().count() - self.value[range.clone()].encode_utf16().count();
        let added: String = text
            .chars()
            .filter(|&c| allowed(c))
            .take_while(|c| {
                n += c.len_utf16();
                n <= limit
            })
            .collect();
        self.cursor = range.start + added.len();
        self.anchor = self.cursor;
        self.value.replace_range(range, &added);
        self.start = 0;
    }
    fn next(&self, right: bool, word: bool) -> usize {
        if right {
            let s = &self.value[self.cursor..];
            if word {
                s.find(' ').map_or(self.value.len(), |i| self.value.len() - s[i..].trim_start().len())
            } else {
                self.cursor + s.chars().next().map_or(0, char::len_utf8)
            }
        } else {
            let s = &self.value[..self.cursor];
            if word { s.trim_end().rfind(' ').map_or(0, |i| i + 1) } else { s.char_indices().last().map_or(0, |p| p.0) }
        }
    }
    /// Выделить всё (`setHighlightPos(0)` с курсором в конце).
    pub fn select_all(&mut self) {
        self.anchor = 0;
        self.cursor = self.value.len();
    }
    /// Курсор в конец без выделения.
    pub fn deselect(&mut self) {
        self.cursor = self.value.len();
        self.anchor = self.cursor;
    }
    pub fn typed(&mut self, c: char) -> bool {
        if !self.focused || !allowed(c) {
            return false;
        }
        self.replace(&c.to_string());
        true
    }
    pub fn key(&mut self, host: &dyn ClientHost, k: &str, mods: u32) -> bool {
        if self.focused && let Some(s) = self.suggest.as_mut() {
            match s.key(k, mods & 1 != 0) {
                crate::suggest::Pressed::Pass => {}
                crate::suggest::Pressed::Taken => return true,
                crate::suggest::Pressed::Use(text) => {
                    self.use_suggestion(&text);
                    return true;
                }
            }
        }
        if !self.focused || k == "key.keyboard.escape" {
            return false;
        }
        let ctrl = mods & 2 != 0;
        let shift = mods & 1 != 0;
        match k.strip_prefix("key.keyboard.").unwrap_or(k) {
            "enter" | "keypad.enter" => {
                self.focused = false;
                self.cursor = self.value.len();
                self.anchor = self.cursor;
            }
            "a" if ctrl => {
                self.anchor = 0;
                self.cursor = self.value.len();
            }
            key @ ("c" | "x") if ctrl => {
                let _ = host.set_clipboard_text(&self.value[self.selection()]);
                if key == "x" {
                    self.replace("")
                }
            }
            "v" if ctrl => {
                if let Some(s) = host.clipboard_text() {
                    self.replace(&s)
                }
            }
            key @ ("left" | "right" | "home" | "end") => {
                self.cursor = match key {
                    "home" => 0,
                    "end" => self.value.len(),
                    _ => self.next(key == "right", ctrl),
                };
                if !shift {
                    self.anchor = self.cursor
                }
            }
            key @ ("backspace" | "delete") => {
                if self.anchor == self.cursor {
                    self.anchor = self.next(key == "delete", ctrl);
                }
                self.replace("");
            }
            _ => {}
        }
        true
    }
    pub fn click(&mut self, inside: bool, button: i32, offset: f32, host: &dyn ClientHost) {
        if inside && button == 1 {
            *self = Self { suggest: self.suggest.take(), max: self.max, place: self.place, ..Self::new("") };
            return;
        }
        if inside && self.focused {
            self.cursor = self.start;
            for c in self.value[self.start..].chars() {
                let end = self.cursor + c.len_utf8();
                if host.text_width(&mod_api::Text::literal(&self.value[self.start..end])).unwrap_or_default() as f32 > offset {
                    break;
                }
                self.cursor = end;
            }
            self.anchor = self.cursor;
        } else if inside {
            self.anchor = 0;
            self.cursor = self.value.len();
        }
        self.focused = inside;
    }
    pub fn draw(&mut self, draw: &mut dyn DrawContext, at: [f32; 2], width: f32, color: u32, shadow: bool) {
        self.place = [at[0], at[1], width, 10.];
        let range = self.selection();
        if let Some(s) = self.suggest.as_mut() {
            s.tick(crate::suggest::Field { value: &self.value, cursor: self.cursor, selected: &self.value[range], focused: self.focused });
        }
        self.start = self.start.min(self.cursor);
        while self.start < self.cursor && draw.text_width(&self.value[self.start..self.cursor]) > width - 1. {
            self.start += self.value[self.start..].chars().next().unwrap().len_utf8();
        }
        let mut end = self.value.len();
        while end > self.start && draw.text_width(&self.value[self.start..end]) > width {
            end = self.value[..end].char_indices().last().unwrap().0;
        }
        let xpos = |i: usize| at[0] + draw.text_width(&self.value[self.start..i.clamp(self.start, end)]);
        let (x, a) = (xpos(self.cursor), xpos(self.anchor));
        if self.focused && a != x {
            draw.fill([x.min(a), at[1] - 1., (x - a).abs(), 10.], 0xff0000ff);
        }
        draw.text(&self.value[self.start..end], at, color, shadow);
        // Хвост предложения (`EditBox.setSuggestion`): только в конце неполного текста.
        let limit = if self.max == 0 { 25 } else { self.max };
        if self.cursor == self.value.len() && self.value.encode_utf16().count() < limit
            && let Some(rest) = self.suggest.as_ref().and_then(|s| s.suffix(&self.value))
        {
            draw.text(&rest, [x - 1., at[1]], 0xFF_808080, shadow);
        }
        if self.focused && std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).is_ok_and(|d| d.as_millis() / 300 % 2 == 0) {
            if self.cursor == self.value.len() {
                draw.text("_", [x, at[1]], color, shadow);
            } else {
                draw.fill([x, at[1] - 1., 1., 10.], 0xffd0d0d0);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn address_edit() {
        let mut a = Address::new("Склад");
        a.typed('Я');
        assert_eq!(a.value, "Я");
        a.replace("щик *");
        assert_eq!(a.value, "Ящик *");
        a.replace(&"a".repeat(26));
        assert_eq!(a.value.encode_utf16().count(), 25);
        assert_eq!(sanitize("а\nб§в"), "абв");
    }
}
