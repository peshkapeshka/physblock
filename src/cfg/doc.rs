//! Разбор файлов настроек (TOML, JSON, ini) с местами значений в тексте: меню меняет только само
//! значение, комментарии и порядок остаются.

use mod_api::serde_json;
use std::ops::Range;

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Value {
    Bool(bool),
    Int(i64),
    Float(f64),
    Text(String),
    /// Списки, таблицы в строке и прочее: показать можно, менять — нет.
    Other(String),
}

impl Value {
    pub fn show(&self) -> String {
        match self {
            Self::Bool(v) => v.to_string(),
            Self::Int(v) => v.to_string(),
            Self::Float(v) => float(*v),
            Self::Text(v) | Self::Other(v) => v.clone(),
        }
    }

    /// `ServerboundConfigPacket.deserialize`: строка того же вида, что и `self`.
    pub fn read(&self, s: &str) -> Option<Self> {
        Some(match self {
            Self::Bool(_) => Self::Bool(s.parse().ok()?),
            Self::Int(_) => Self::Int(s.parse().ok()?),
            Self::Float(_) => Self::Float(s.parse::<f64>().ok().filter(|v| v.is_finite())?),
            Self::Text(_) => Self::Text(s.to_owned()),
            Self::Other(_) => return None,
        })
    }
}

/// Число с точкой — всегда с дробной частью, иначе при чтении станет целым.
pub(crate) fn float(v: f64) -> String {
    format!("{v:?}")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Format {
    Toml,
    Json,
    /// `ключ=значение` без кавычек.
    Ini,
}

impl Format {
    pub fn of(file: &str) -> Option<Self> {
        Some(match file.rsplit_once('.')?.1.to_ascii_lowercase().as_str() {
            "toml" => Self::Toml,
            "json" | "json5" | "jsonc" => Self::Json,
            "ini" | "cfg" | "properties" | "txt" => Self::Ini,
            _ => return None,
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Entry {
    pub path: Vec<String>,
    pub value: Value,
    pub default: Option<Value>,
    pub min: Option<f64>,
    pub max: Option<f64>,
    /// Допустимые значения (`Allowed Values`), если их конечное число.
    pub options: Vec<String>,
    pub comment: Vec<String>,
    /// Место значения в тексте.
    span: Range<usize>,
    /// Значение записано в кавычках.
    quote: Option<char>,
}

impl Entry {
    pub fn new(path: Vec<String>, value: Value) -> Self {
        Self { path, value, default: None, min: None, max: None, options: Vec::new(), comment: Vec::new(), span: 0..0, quote: None }
    }

    /// `ValueSpec.test`.
    pub fn accepts(&self, v: &Value) -> bool {
        let n = match v {
            Value::Int(n) => *n as f64,
            Value::Float(n) => *n,
            Value::Text(t) => return self.options.is_empty() || self.options.contains(t),
            Value::Other(_) => return false,
            Value::Bool(_) => return true,
        };
        self.min.is_none_or(|m| n >= m) && self.max.is_none_or(|m| n <= m)
    }

    /// Строки `Default: `, `Range: ` и `Allowed Values: ` из комментария NeoForge.
    fn read_comment(&mut self, comment: Vec<String>) {
        for line in &comment {
            if let Some(v) = line.strip_prefix("Default: ") {
                self.default = self.value.read(v.trim().trim_matches('"'));
            } else if let Some(v) = line.strip_prefix("Allowed Values: ") {
                self.options = v.split(',').map(|v| v.trim().trim_matches('"').to_owned()).collect();
            } else if let Some(v) = line.strip_prefix("Range: ") {
                let v = v.trim();
                if let Some((a, b)) = v.split_once('~') {
                    (self.min, self.max) = (a.trim().parse().ok(), b.trim().parse().ok());
                } else if let Some(a) = v.strip_prefix('>') {
                    self.min = a.trim_start_matches('=').trim().parse().ok();
                } else if let Some(b) = v.strip_prefix('<') {
                    self.max = b.trim_start_matches('=').trim().parse().ok();
                }
            }
        }
        self.comment = comment.into_iter().filter(|l| !["Default: ", "Range: ", "Allowed Values: "].iter().any(|p| l.starts_with(p))).collect();
    }
}

pub(crate) fn parse(text: &str, format: Format) -> Vec<Entry> {
    match format {
        Format::Json => json(text),
        f => lines(text, f),
    }
}

/// Записать значение на место старого. None — менять нельзя.
pub(crate) fn set(text: &str, format: Format, path: &[String], v: &Value) -> Option<String> {
    let e = parse(text, format).into_iter().find(|e| e.path == path)?;
    if std::mem::discriminant(&e.value) != std::mem::discriminant(v) || !e.accepts(v) {
        return None;
    }
    let new = match v {
        Value::Other(_) => return None,
        Value::Text(s) if format == Format::Ini && e.quote.is_none() => {
            if s.contains(['\n', '\r']) {
                return None;
            }
            s.clone()
        }
        // Строка JSON — и верная «базовая» строка TOML.
        Value::Text(s) => serde_json::to_string(s).ok()?,
        v => v.show(),
    };
    Some(format!("{}{new}{}", &text[..e.span.start], &text[e.span.end..]))
}

/// Ключ TOML: части через точку, части в кавычках точку не делят.
fn key_path(s: &str) -> Vec<String> {
    let (mut out, mut cur, mut quote) = (Vec::new(), String::new(), None);
    for c in s.trim().chars() {
        match (quote, c) {
            (None, '"' | '\'') => quote = Some(c),
            (Some(q), c) if c == q => quote = None,
            (None, '.') => out.push(std::mem::take(&mut cur).trim().to_owned()),
            (_, c) => cur.push(c),
        }
    }
    out.push(cur.trim().to_owned());
    out
}

/// Конец значения, начинающегося в `at`: до комментария или конца строки, списки — до скобки.
fn value_end(text: &str, at: usize, ini: bool) -> usize {
    let b = text.as_bytes();
    let (mut i, mut depth, mut quote) = (at, 0i32, None::<&str>);
    while i < b.len() {
        let rest = &text[i..];
        if let Some(q) = quote {
            if rest.starts_with('\\') && q.starts_with('"') {
                i += 1 + rest[1..].chars().next().map_or(0, char::len_utf8);
                continue;
            }
            if rest.starts_with(q) {
                i += q.len();
                quote = None;
                continue;
            }
            if q.len() == 1 && b[i] == b'\n' {
                break;
            }
        } else if !ini {
            if let Some(q) = ["\"\"\"", "'''", "\"", "'"].into_iter().find(|q| rest.starts_with(q)) {
                quote = Some(q);
                i += q.len();
                continue;
            }
            match b[i] {
                b'[' | b'{' => depth += 1,
                b']' | b'}' => depth -= 1,
                b'#' if depth <= 0 => break,
                b'#' => {
                    i += rest.find('\n').unwrap_or(rest.len());
                    continue;
                }
                b'\n' if depth <= 0 => break,
                _ => {}
            }
        } else if b[i] == b'\n' {
            break;
        }
        i += rest.chars().next().map_or(1, char::len_utf8);
    }
    at + text[at..i].trim_end().len()
}

fn scalar(raw: &str, ini: bool) -> (Value, Option<char>) {
    match raw {
        "true" => return (Value::Bool(true), None),
        "false" => return (Value::Bool(false), None),
        _ => {}
    }
    if let Some(q @ ('"' | '\'')) = raw.chars().next() {
        let triple = raw.len() >= 6 && raw.starts_with(&q.to_string().repeat(3));
        if !triple && raw.len() >= 2 && raw.ends_with(q) {
            let text = if q == '"' { serde_json::from_str::<String>(raw).ok() } else { Some(raw[1..raw.len() - 1].to_owned()) };
            if let Some(t) = text {
                return (Value::Text(t), Some(q));
            }
        }
        return (Value::Other(raw.to_owned()), None);
    }
    let digits = raw.trim_start_matches(['+', '-']);
    if digits.starts_with(|c: char| c.is_ascii_digit()) && raw.len() - digits.len() <= 1 {
        if let Ok(v) = raw.parse::<i64>() {
            return (Value::Int(v), None);
        }
        if let Ok(v) = raw.parse::<f64>() {
            return (Value::Float(v), None);
        }
    }
    (if ini { Value::Text(raw.to_owned()) } else { Value::Other(raw.to_owned()) }, None)
}

fn lines(text: &str, format: Format) -> Vec<Entry> {
    let ini = format == Format::Ini;
    let (mut out, mut section, mut comment) = (Vec::new(), Some(Vec::<String>::new()), Vec::<String>::new());
    let mut at = 0;
    while at < text.len() {
        let end = at + text[at..].find('\n').unwrap_or(text.len() - at);
        let line = &text[at..end];
        let t = line.trim();
        let start = at + (line.len() - line.trim_start().len());
        let mut next = end + 1;
        if t.is_empty() {
            comment.clear();
        } else if let Some(c) = t.strip_prefix('#').or_else(|| t.strip_prefix(';').or_else(|| t.strip_prefix("//")).filter(|_| ini)) {
            comment.push(c.strip_prefix(' ').unwrap_or(c).trim_end().to_owned());
        } else if t.starts_with("[[") {
            // Таблицы-списки: пути у них не единственные.
            section = None;
            comment.clear();
        } else if t.starts_with('[') {
            section = t[1..].split_once(']').map(|(name, _)| key_path(name));
            comment.clear();
        } else if let Some(eq) = t.find('=') {
            let vs = start + eq + 1;
            let vs = vs + (text[vs..end].len() - text[vs..end].trim_start().len());
            let ve = value_end(text, vs, ini);
            if let Some(section) = &section {
                let mut path = section.clone();
                path.extend(key_path(&t[..eq]));
                let (value, quote) = scalar(&text[vs..ve], ini);
                let mut e = Entry { span: vs..ve, quote, ..Entry::new(path, value) };
                e.read_comment(std::mem::take(&mut comment));
                out.push(e);
            }
            comment.clear();
            next = ve + text[ve..].find('\n').map_or(text.len() - ve, |n| n + 1);
        } else {
            comment.clear();
        }
        at = next;
    }
    out
}

/// JSON с комментариями `//` и `/* */`. Объект `{"//": …, "//default": …, "value": …}` — одна
/// настройка с описанием.
fn json(text: &str) -> Vec<Entry> {
    struct P<'a> {
        t: &'a str,
        i: usize,
        out: Vec<Entry>,
    }
    impl P<'_> {
        fn space(&mut self) {
            loop {
                let r = &self.t[self.i..];
                let s = r.trim_start();
                self.i += r.len() - s.len();
                if s.starts_with("//") {
                    self.i += s.find('\n').unwrap_or(s.len());
                } else if s.starts_with("/*") {
                    self.i += s.find("*/").map_or(s.len(), |n| n + 2);
                } else {
                    return;
                }
            }
        }
        fn string(&mut self) -> Option<Range<usize>> {
            let start = self.i;
            let b = self.t.as_bytes();
            if b.get(start) != Some(&b'"') {
                return None;
            }
            self.i += 1;
            while let Some(c) = b.get(self.i) {
                self.i += if *c == b'\\' { 2 } else { 1 };
                if *c == b'"' {
                    return Some(start..self.i);
                }
            }
            None
        }
        fn value(&mut self, path: &mut Vec<String>) -> Option<()> {
            if path.len() > 32 {
                return None;
            }
            self.space();
            let start = self.i;
            let b = self.t.as_bytes();
            match *b.get(self.i)? {
                b'{' => {
                    self.i += 1;
                    loop {
                        self.space();
                        match b.get(self.i)? {
                            b'}' => break,
                            b',' => {
                                self.i += 1;
                                continue;
                            }
                            _ => {}
                        }
                        let k = self.string()?;
                        path.push(serde_json::from_str(&self.t[k]).ok()?);
                        self.space();
                        if b.get(self.i)? != &b':' {
                            return None;
                        }
                        self.i += 1;
                        self.value(path)?;
                        path.pop();
                    }
                    self.i += 1;
                }
                b'[' => {
                    // Список целиком — одно неизменяемое значение.
                    let (keep, mut p) = (self.out.len(), Vec::new());
                    self.i += 1;
                    loop {
                        self.space();
                        match b.get(self.i)? {
                            b']' => break,
                            b',' => self.i += 1,
                            _ => self.value(&mut p)?,
                        }
                    }
                    self.i += 1;
                    self.out.truncate(keep);
                    self.push(path, Value::Other(self.t[start..self.i].split_whitespace().collect::<Vec<_>>().join(" ")), start, None);
                }
                b'"' => {
                    let s = self.string()?;
                    self.push(path, Value::Text(serde_json::from_str(&self.t[s]).ok()?), start, Some('"'));
                }
                _ => {
                    self.i += self.t[start..].find([',', '}', ']', ' ', '\t', '\r', '\n']).unwrap_or(self.t.len() - start);
                    let (v, _) = scalar(&self.t[start..self.i], false);
                    self.push(path, v, start, None);
                }
            }
            Some(())
        }
        fn push(&mut self, path: &[String], v: Value, start: usize, quote: Option<char>) {
            self.out.push(Entry { span: start..self.i, quote, ..Entry::new(path.to_vec(), v) });
        }
    }
    let mut p = P { t: text, i: 0, out: Vec::new() };
    if p.value(&mut Vec::new()).is_none() {
        return Vec::new();
    }
    let note = |path: &[String], key: &str| p.out.iter().find(|e| e.path.len() == path.len() + 1 && e.path.starts_with(path) && e.path[path.len()] == key);
    let mut out = Vec::new();
    for e in &p.out {
        let Some((last, at)) = e.path.split_last() else { continue };
        if e.path.iter().any(|k| k.starts_with("//")) {
            continue;
        }
        let mut e = e.clone();
        if last == "value" && let Some(c) = note(at, "//") {
            e.comment = c.value.show().lines().map(str::to_owned).collect();
            e.default = note(at, "//default").map(|d| d.value.clone()).filter(|d| std::mem::discriminant(d) == std::mem::discriminant(&e.value));
            // Путь файла остаётся полным, меню показывает его без `value`.
        }
        out.push(e);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> Vec<String> {
        s.split('.').map(str::to_owned).collect()
    }

    #[test]
    fn toml_edit_keeps_everything_else() {
        let t = "# шапка\n\n[blocks]\n# Комментарий\ntrader = true # хвост\n\t#Default: 5\n\t#Range: 1 ~ 9\n\tn = 5\nlist = [\n 1, # [\n 2\n]\n\"a.b\" = 'x'\n[c.\"d\"]\nf = 1.0\n";
        let e = parse(t, Format::Toml);
        let by = |s: &[&str]| e.iter().find(|e| e.path == s).unwrap();
        assert_eq!(e.len(), 5);
        assert_eq!(by(&["blocks", "trader"]).comment, ["Комментарий"]);
        assert_eq!((by(&["blocks", "n"]).min, by(&["blocks", "n"]).max, by(&["blocks", "n"]).default.clone()), (Some(1.0), Some(9.0), Some(Value::Int(5))));
        assert!(matches!(by(&["blocks", "list"]).value, Value::Other(_)));
        assert_eq!(by(&["blocks", "a.b"]).value, Value::Text("x".into()));
        assert_eq!(by(&["c", "d", "f"]).value, Value::Float(1.0));
        assert_eq!(set(t, Format::Toml, &p("blocks.trader"), &Value::Bool(false)).unwrap(), t.replace("trader = true", "trader = false"));
        assert_eq!(set(t, Format::Toml, &p("blocks.n"), &Value::Int(10)), None);
        assert_eq!(set(t, Format::Toml, &p("blocks.n"), &Value::Bool(true)), None);
        let s = set(t, Format::Toml, &["blocks".into(), "a.b".into()], &Value::Text("\"й\n".into())).unwrap();
        assert_eq!(parse(&s, Format::Toml).iter().find(|e| e.path[1] == "a.b").unwrap().value, Value::Text("\"й\n".into()));
    }

    #[test]
    fn json_with_descriptions_and_ini() {
        let t = "{\n // c\n \"on\": {\"//\": \"Опис\", \"//default\": true, \"value\": false},\n \"a\": [1, {\"b\": 2}], \"s\": {\"c\": \"x\"}\n}";
        let e = parse(t, Format::Json);
        assert_eq!(e.iter().map(|e| e.path.join(".")).collect::<Vec<_>>(), ["on.value", "a", "s.c"]);
        assert_eq!((e[0].default.clone(), e[0].comment.clone()), (Some(Value::Bool(true)), vec!["Опис".to_owned()]));
        assert_eq!(set(t, Format::Json, &p("on.value"), &Value::Bool(true)).unwrap(), t.replace("\"value\": false", "\"value\": true"));
        let t = "# Settings\nenabled=true\ncorner=top_right\nsize=128\n";
        assert_eq!(set(t, Format::Ini, &p("corner"), &Value::Text("left".into())).unwrap(), t.replace("top_right", "left"));
        assert!(parse("{\"a\": ", Format::Json).is_empty());
    }
}
