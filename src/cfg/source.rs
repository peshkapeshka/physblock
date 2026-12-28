//! Откуда меню берёт настройки мода: файлы, о которых сообщила игра, файлы рядом (`config/<мод>…`,
//! `horizon-mod-data/<мод>/…`) и настройки, заявленные моду Horizon (`SettingSpec`).

use super::doc::{self, Entry, Format, Value};
use super::{replace, Kind};
use crate::createui::MOD_ID;
use mod_api::{ClientHost, SettingKind, SettingSpec, SettingValue};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

#[derive(Clone, Debug)]
pub(super) enum Store {
    /// Файл, который читает игра: изменения мод увидит сам.
    Known(String),
    /// Файл, который мод читает при запуске.
    File(PathBuf),
    /// `horizon-mods/.horizon-mod-data/<мод>/<ключ>`.
    Setting(String),
}

#[derive(Clone, Debug)]
pub(super) struct Item {
    pub mod_id: String,
    pub kind: Kind,
    pub store: Store,
    pub entry: Entry,
    /// Путь в меню: у мода с несколькими файлами начинается с имени файла.
    pub shown: Vec<String>,
    /// Ключ перевода названия.
    pub label: Option<String>,
    pub notes: Vec<String>,
    pub unit: Option<String>,
    /// `IntDisplay`.
    pub radix: Option<String>,
    pub relog: bool,
    pub restart: bool,
}

impl Item {
    fn new(mod_id: &str, kind: Kind, store: Store, entry: Entry) -> Self {
        let restart = !matches!(store, Store::Known(_));
        let mut i = Self {
            mod_id: mod_id.to_owned(),
            kind,
            store,
            shown: entry.path.clone(),
            label: None,
            notes: Vec::new(),
            unit: None,
            radix: None,
            relog: false,
            restart,
            entry,
        };
        // `ConfigHelper.readMetadataFromComment`.
        for line in i.entry.comment.clone() {
            let inner = line.trim().strip_prefix('[').and_then(|l| l.strip_suffix(']'));
            if let Some(a) = inner.and_then(|l| l.strip_prefix("@cui:")) {
                let (name, value) = a.split_once(':').unwrap_or((a, ""));
                match name {
                    "IntDisplay" => i.radix = Some(value.to_owned()),
                    "RequiresReload" => i.restart = true,
                    "RequiresRelog" => i.relog = true,
                    _ => {}
                }
                continue;
            }
            if let Some(u) = inner.filter(|l| l.to_lowercase().starts_with("in ")) {
                i.unit = Some(u.to_owned());
            }
            if !line.trim().is_empty() {
                i.notes.push(line);
            }
        }
        i
    }

    /// `мод:вид.путь`.
    pub fn address(&self) -> String {
        format!("{}:{}.{}", self.mod_id, self.kind.name(), self.shown.join("."))
    }
}

pub(super) fn mods(host: &dyn ClientHost) -> Vec<String> {
    let mut all: Vec<String> = host.mods().iter().map(|m| m.id().to_owned()).collect();
    for k in super::known() {
        if !all.contains(&k.mod_id) {
            all.push(k.mod_id);
        }
    }
    all
}

/// Файлы, похожие на настройки мода, которых игра не назвала.
fn loose(ids: &[String], id: &str) -> Vec<PathBuf> {
    let plain = |s: &str| s.to_lowercase().replace('-', "_");
    let known: Vec<String> = super::known().into_iter().map(|k| k.file.replace('\\', "/")).collect();
    // Имя принадлежит самому длинному подходящему id: `stash_extra.toml` — не файл мода `stash`.
    let owner = |name: &str| {
        let name = plain(name);
        ids.iter().filter(|i| name.strip_prefix(&plain(i)).is_some_and(|r| r.is_empty() || r.starts_with(['.', '_']))).max_by_key(|i| i.len())
    };
    let mut out = Vec::new();
    let mut add = |dir: &Path, own: bool| {
        for f in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let (path, name) = (f.path(), f.file_name().to_string_lossy().into_owned());
            let Ok(t) = f.file_type() else { continue };
            // `.txt` — только явные настройки, не журналы.
            let named = |s: &str| ["config", "settings", "options"].contains(&s);
            let fits = match name.rsplit_once('.') {
                Some((stem, "txt")) => named(stem),
                _ => Format::of(&name).is_some(),
            };
            if t.is_file() && fits && (own || owner(&name).is_some_and(|o| o == id)) && f.metadata().is_ok_and(|m| m.len() <= 262_144) {
                let at = path.strip_prefix("config").unwrap_or(&path).to_string_lossy().replace('\\', "/");
                if !known.contains(&at) {
                    out.push(path);
                }
            }
        }
    };
    add(Path::new("config"), false);
    for dir in ["config", "horizon-mod-data", "horizon-mods/.horizon-mod-data"] {
        let dir = Path::new(dir).join(id);
        if std::fs::symlink_metadata(&dir).is_ok_and(|m| m.is_dir()) {
            add(&dir, true);
        }
    }
    out.sort();
    out
}

fn kind_of(file: &Path) -> Kind {
    if file.file_name().is_some_and(|n| n.to_string_lossy().to_lowercase().contains("client")) { Kind::Client } else { Kind::Common }
}

fn setting_file(id: &str, key: &str) -> PathBuf {
    Path::new("horizon-mods/.horizon-mod-data").join(id).join(key)
}

fn settings(id: &str) -> impl Iterator<Item = &'static SettingSpec> + '_ {
    mod_api::__private::settings().iter().filter(move |(o, _)| *o == id).map(|(_, s)| s)
}

fn setting(host: &dyn ClientHost, id: &str, s: &SettingSpec) -> Item {
    let stored = std::fs::read_to_string(setting_file(id, &s.key)).ok();
    let show = |v: SettingValue| match (v, &s.kind) {
        (SettingValue::Choice(n), SettingKind::Choice { options, .. }) => Value::Text(options.get(n).cloned().unwrap_or_default()),
        (SettingValue::Toggle(b), _) => Value::Bool(b),
        (SettingValue::Range(v), _) => Value::Float(v),
        (SettingValue::Color(c), _) => Value::Int(i64::from(c)),
        _ => Value::Other(String::new()),
    };
    let mut e = Entry::new(s.key.split('.').map(str::to_owned).collect(), show(s.read(stored.as_deref())));
    e.default = Some(show(s.default_value()));
    match &s.kind {
        SettingKind::Choice { options, .. } => e.options = options.clone(),
        SettingKind::Range { min, max, .. } => (e.min, e.max) = (Some(*min), Some(*max)),
        SettingKind::Color { .. } => (e.min, e.max) = (Some(0.0), Some(16_777_215.0)),
        _ => {}
    }
    e.comment = s.tooltip.iter().filter_map(|t| host.translate(t)).flat_map(|t| t.lines().map(str::to_owned).collect::<Vec<_>>()).collect();
    let mut i = Item::new(id, Kind::Client, Store::Setting(s.key.clone()), e);
    i.label = Some(s.label.clone());
    if matches!(s.kind, SettingKind::Color { .. }) {
        i.radix = Some("#".into());
    }
    i
}

/// Все настройки мода одного вида.
pub(super) fn items(host: &dyn ClientHost, id: &str, kind: Kind) -> Vec<Item> {
    let mut files: Vec<(String, Vec<Item>)> = Vec::new();
    let mut add = |name: &str, store: Store, text: &str| {
        let Some(format) = Format::of(name) else { return };
        let all: Vec<Item> = doc::parse(text, format).into_iter().map(|e| Item::new(id, kind, store.clone(), e)).collect();
        if !all.is_empty() {
            files.push((name.to_owned(), all));
        }
    };
    for k in super::known().into_iter().filter(|k| k.mod_id == id && k.kind == kind) {
        add(&k.file, Store::Known(k.file.clone()), &k.text);
    }
    // Прежние файлы своих настроек уже перенесены.
    if id != MOD_ID {
        for p in loose(&mods(host), id).into_iter().filter(|p| kind_of(p) == kind) {
            if let Ok(text) = std::fs::read_to_string(&p) {
                add(&p.file_name().unwrap_or_default().to_string_lossy(), Store::File(p.clone()), &text);
            }
        }
        if kind == Kind::Client {
            let own: Vec<Item> = settings(id).map(|s| setting(host, id, s)).collect();
            if !own.is_empty() {
                files.push(("settings".into(), own));
            }
        }
    }
    let many = files.len() > 1;
    files
        .into_iter()
        .flat_map(|(name, items)| {
            let stem = Path::new(&name).file_stem().unwrap_or_default().to_string_lossy().into_owned();
            items.into_iter().map(move |mut i| {
                if many {
                    i.shown.insert(0, stem.clone());
                }
                i
            })
        })
        .collect()
}

pub(super) fn has(host: &dyn ClientHost, id: &str, kind: Kind) -> bool {
    !items(host, id, kind).is_empty()
}

static LATER: Mutex<Vec<(Item, Value)>> = Mutex::new(Vec::new());

/// Записать на ближайшем такте.
pub(super) fn later(work: Vec<(Item, Value)>) {
    LATER.lock().unwrap_or_else(|e| e.into_inner()).extend(work);
}

pub(crate) fn tick(host: &mut dyn ClientHost) {
    for (i, v) in std::mem::take(&mut *LATER.lock().unwrap_or_else(|e| e.into_inner())) {
        save(host, &i, &v);
    }
}

/// `SubMenuConfigScreen.saveChanges` для одного значения.
pub(super) fn save(host: &mut dyn ClientHost, i: &Item, v: &Value) {
    let ok = match &i.store {
        Store::Known(file) if i.kind == Kind::Server && !super::local_server() => {
            super::request(host, &i.mod_id, file, &i.entry.path, &v.show());
            super::expect(&i.mod_id, file, &i.entry.path, v);
            true
        }
        Store::Known(file) => super::change(&i.mod_id, file, &i.entry.path, &v.show()),
        Store::File(p) => std::fs::read_to_string(p)
            .ok()
            .and_then(|t| doc::set(&t, Format::of(&p.to_string_lossy())?, &i.entry.path, v))
            .is_some_and(|t| replace(p, &t).is_ok()),
        Store::Setting(key) => settings(&i.mod_id).find(|s| s.key == *key).is_some_and(|s| {
            let v = match (v, &s.kind) {
                (Value::Bool(b), _) => SettingValue::Toggle(*b),
                (Value::Text(t), SettingKind::Choice { options, .. }) => SettingValue::Choice(options.iter().position(|o| o == t).unwrap_or(0)),
                (Value::Float(f), _) => SettingValue::Range(*f),
                (Value::Int(n), _) => SettingValue::Color(*n as u32),
                _ => return false,
            };
            let p = setting_file(&i.mod_id, key);
            let _ = p.parent().map(std::fs::create_dir_all);
            s.store(v).is_some_and(|t| replace(&p, &t).is_ok())
        }),
    };
    if !ok {
        let text = format!("{}: ", i.address());
        let _ = host.chat_line(mod_api::Text::literal(text + "the setting could not be saved"));
    }
}
