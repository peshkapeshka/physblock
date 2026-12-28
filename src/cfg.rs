//! Настройки Create (`AllConfigs`: клиентские, общие, серверные) и доступ меню к настройкам всех модов.
//!
//! Перенесено из Create (MIT): infrastructure/config `AllConfigs`, `CClient`, `CCommon`, `CServer`,
//! `CKinetics`, `CStress`, `CFluids`, `CLogistics`, `CTrains`, `CSchematics`, `CEquipment`, `CRecipes`,
//! `CWorldGen` (таблица — `cfg/table.rs`, её пишет `tools/gen_config.py`), и из Catnip (MIT)
//! `ConfigBase`, `ConfigHelper`, `ServerboundConfigPacket`.
//!
//! Файлы: `config/physblock-client.toml`, `physblock-common.toml`, `physblock-server.toml`; серверный
//! мир может заменить своим `serverconfig/physblock-server.toml`. Меню — `cfg/ui.rs`.

pub(crate) mod doc;
pub(crate) mod source;
pub(crate) mod ui;
#[rustfmt::skip]
#[allow(dead_code)]
mod table;

pub(crate) use table::*;

use crate::createui::MOD_ID;
use doc::{Format, Value};
use mod_api::{ConfigFile, ConfigKind, PayloadCodec, PayloadId, PlayerRef, Registrar, ServerHost};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) enum Kind {
    Client,
    Common,
    Server,
}

impl Kind {
    pub const ALL: [Self; 3] = [Self::Client, Self::Common, Self::Server];

    /// `ModConfig.Type.extension`.
    pub fn name(self) -> &'static str {
        ["client", "common", "server"][self as usize]
    }

    fn of(k: ConfigKind) -> Self {
        match k {
            ConfigKind::Client => Self::Client,
            ConfigKind::Server => Self::Server,
            _ => Self::Common,
        }
    }
}

#[derive(Debug)]
pub(crate) enum Type {
    Bool(bool),
    Int(i32, i32, i32),
    Float(f32, f32, f32),
    Enum(u32, &'static [&'static str]),
    /// `CStress`: число без пределов.
    Stress(f32),
}

#[derive(Debug)]
pub(crate) struct Spec {
    kind: Kind,
    path: &'static [&'static str],
    ty: Type,
    comment: &'static [&'static str],
}

#[derive(Debug)]
pub(crate) struct Group {
    kind: Kind,
    path: &'static [&'static str],
    comment: &'static [&'static str],
}

#[derive(Clone, Copy)]
pub(crate) struct Bool(usize);
#[derive(Clone, Copy)]
pub(crate) struct Int(usize);
#[derive(Clone, Copy)]
pub(crate) struct Float(usize);
#[derive(Clone, Copy)]
pub(crate) struct Enum(usize);

impl Bool {
    pub fn get(self) -> bool {
        VALUES[self.0].load(Relaxed) != 0
    }
}
impl Int {
    pub fn get(self) -> i32 {
        VALUES[self.0].load(Relaxed) as i32
    }
}
impl Float {
    pub fn get(self) -> f32 {
        f32::from_bits(VALUES[self.0].load(Relaxed))
    }
    /// `getF()` where the sums are in doubles.
    pub fn wide(self) -> f64 {
        f64::from(self.get())
    }
}
impl Enum {
    pub fn get(self) -> &'static str {
        match SPECS[self.0].ty {
            Type::Enum(_, all) => all[VALUES[self.0].load(Relaxed) as usize % all.len()],
            _ => "",
        }
    }
    pub fn index(self) -> usize {
        VALUES[self.0].load(Relaxed) as usize
    }
}

const fn same(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

/// The setting `group.name`; a name that does not exist stops the build. Its number may change freely.
pub(crate) const fn at(group: &str, name: &str) -> usize {
    let mut i = 0;
    while i < SPECS.len() {
        let p = SPECS[i].path;
        if same(p[0], group) && same(p[p.len() - 1], name) {
            return i;
        }
        i += 1;
    }
    panic!("no such setting")
}

/// Место настройки нагрузки (`impact`) или мощности (`capacity`) блока; для `const`-таблиц.
const fn stress_at(part: &str, block: &str) -> Option<usize> {
    let mut i = 0;
    while i < SPECS.len() {
        let p = SPECS[i].path;
        if matches!(SPECS[i].ty, Type::Stress(_)) && same(p[p.len() - 1], block) && same(p[p.len() - 2], part) {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// Настройка нагрузки одного блока; неизвестный блок — ошибка сборки.
#[derive(Clone, Copy)]
pub(crate) struct Stress(usize);

impl Stress {
    pub const fn impact(block: &str) -> Self {
        match stress_at("impact", block) {
            Some(i) => Self(i),
            None => panic!("the block has no impact setting"),
        }
    }
    pub const fn capacity(block: &str) -> Self {
        match stress_at("capacity", block) {
            Some(i) => Self(i),
            None => panic!("the block has no capacity setting"),
        }
    }
    pub fn get(self) -> f64 {
        f32::from_bits(VALUES[self.0].load(Relaxed)) as f64
    }
}

/// The setting of a block of Simulated, Aeronautics or Offroad, by its full id.
pub(crate) fn addon_stress(part: &str, id: &str) -> Option<Stress> {
    let (space, block) = id.split_once(':')?;
    let i = stress_at(part, block)?;
    (SPECS[i].path[0] == space).then_some(Stress(i))
}

/// Нагрузка (`impact`) или мощность (`capacity`) блока Create по имени.
pub(crate) fn stress(part: &str, block: &str) -> Option<f64> {
    stress_at(part, block).map(|i| Stress(i).get())
}

// ───────────────────────── значения ─────────────────────────

/// The switch of one of the other mods in this one (`addons.<id>`).
pub(crate) fn addon_switch(id: &str) -> Option<Bool> {
    SPECS.iter().position(|s| s.kind == Kind::Common && matches!(s.path, ["addons", name] if *name == id)).map(Bool)
}

/// The first line of the comment of `addons.<id>`.
pub(crate) fn addon_comment(id: &str) -> Option<&'static str> {
    addon_switch(id).and_then(|s| SPECS[s.0].comment.first().copied())
}

const fn defaults<const N: usize>(specs: &[Spec]) -> [AtomicU32; N] {
    let mut out = [const { AtomicU32::new(0) }; N];
    let mut i = 0;
    while i < N {
        out[i] = AtomicU32::new(default(&specs[i].ty));
        i += 1;
    }
    out
}

const fn default(ty: &Type) -> u32 {
    match *ty {
        Type::Bool(v) => v as u32,
        Type::Int(v, ..) => v as u32,
        Type::Float(v, ..) | Type::Stress(v) => v.to_bits(),
        Type::Enum(v, _) => v,
    }
}

/// Значение из файла; вне пределов — ближайший предел (`ModConfigSpec.correct`).
fn bits(ty: &Type, v: &Value) -> Option<u32> {
    let n = match v {
        Value::Int(n) => *n as f64,
        Value::Float(n) => *n,
        _ => f64::NAN,
    };
    Some(match (ty, v) {
        (Type::Bool(_), Value::Bool(v)) => *v as u32,
        (Type::Int(_, lo, hi), Value::Int(v)) => (*v).clamp(*lo as i64, *hi as i64) as i32 as u32,
        (Type::Float(_, lo, hi), _) if n.is_finite() => (n as f32).clamp(*lo, *hi).to_bits(),
        (Type::Stress(_), _) if n.is_finite() => (n as f32).to_bits(),
        (Type::Enum(_, all), Value::Text(v)) => all.iter().position(|a| a.eq_ignore_ascii_case(v))? as u32,
        _ => return None,
    })
}

fn show(ty: &Type, v: u32) -> String {
    match ty {
        Type::Bool(_) => (v != 0).to_string(),
        Type::Int(..) => (v as i32).to_string(),
        Type::Float(..) | Type::Stress(_) => format!("{:?}", f32::from_bits(v)),
        Type::Enum(_, all) => format!("\"{}\"", all[v as usize % all.len()]),
    }
}

/// Текст файла с нынешними значениями, как его пишет NeoForge.
pub(crate) fn text(kind: Kind) -> String {
    write(kind, |i| VALUES[i].load(Relaxed))
}

fn write(kind: Kind, value: impl Fn(usize) -> u32) -> String {
    let mut out = String::new();
    for g in GROUPS.iter().filter(|g| g.kind == kind) {
        if !out.is_empty() {
            out.push('\n');
        }
        let tab = "\t".repeat(g.path.len() - 1);
        for c in g.comment {
            out += &format!("{tab}#{c}\n");
        }
        out += &format!("{tab}[{}]\n", g.path.join("."));
        for (i, s) in SPECS.iter().enumerate().filter(|(_, s)| s.kind == kind && s.path[..s.path.len() - 1] == *g.path) {
            for c in s.comment {
                out += &format!("{tab}\t#{c}\n");
            }
            out += &format!("{tab}\t#Default: {}\n", show(&s.ty, default(&s.ty)).trim_matches('"'));
            match s.ty {
                Type::Int(_, i32::MIN, i32::MAX) => {}
                Type::Int(_, lo, i32::MAX) => out += &format!("{tab}\t#Range: > {lo}\n"),
                Type::Int(_, lo, hi) => out += &format!("{tab}\t#Range: {lo} ~ {hi}\n"),
                Type::Float(_, lo, f32::MAX) => out += &format!("{tab}\t#Range: > {lo:?}\n"),
                Type::Float(_, lo, hi) => out += &format!("{tab}\t#Range: {lo:?} ~ {hi:?}\n"),
                Type::Enum(_, all) => out += &format!("{tab}\t#Allowed Values: {}\n", all.join(", ")),
                _ => {}
            }
            let key = s.path[s.path.len() - 1];
            // As TOML wants it, names with a space stand in quotes.
            let key = if key.contains(' ') { format!("\"{key}\"") } else { key.to_owned() };
            out += &format!("{tab}\t{key} = {}\n", show(&s.ty, value(i)));
        }
    }
    out
}

/// Прочитать значения файла; чего в нём нет — по умолчанию.
fn read(kind: Kind, text: &str) -> Vec<(usize, u32)> {
    let entries = doc::parse(text, Format::Toml);
    SPECS
        .iter()
        .enumerate()
        .filter(|(_, s)| s.kind == kind)
        .map(|(i, s)| {
            let e = entries.iter().find(|e| e.path == s.path).or_else(|| {
                // Прежние файлы мода держали эти же ключи без разделов Create.
                (!matches!(s.ty, Type::Stress(_))).then(|| entries.iter().find(|e| e.path.len() <= 2 && e.path.last().is_some_and(|k| k == s.path[s.path.len() - 1])))?
            });
            (i, e.and_then(|e| bits(&s.ty, &e.value)).unwrap_or(default(&s.ty)))
        })
        .collect()
}

fn apply(kind: Kind, text: &str) {
    for (i, v) in read(kind, text) {
        VALUES[i].store(v, Relaxed);
    }
}

fn reset(kind: Kind) {
    for (s, v) in SPECS.iter().zip(&VALUES).filter(|(s, _)| s.kind == kind) {
        v.store(default(&s.ty), Relaxed);
    }
}

// ───────────────────────── файлы ─────────────────────────

/// Файл настроек любого мода, который прочитала игра.
#[derive(Clone, Debug)]
pub(crate) struct Known {
    pub mod_id: String,
    pub kind: Kind,
    /// Имя в `config/`.
    pub file: String,
    pub text: String,
}

static FILES: Mutex<Vec<Known>> = Mutex::new(Vec::new());
/// Папка открытого мира (`serverconfig/` в ней главнее `config/`).
static WORLD: Mutex<Option<PathBuf>> = Mutex::new(None);
/// В этом процессе работает сервер: его значения и файлы — здесь же.
static LOCAL: AtomicBool = AtomicBool::new(false);
static PENDING: AtomicBool = AtomicBool::new(false);
/// Растёт при каждой смене значений.
static REVISION: AtomicU32 = AtomicU32::new(0);

fn files() -> std::sync::MutexGuard<'static, Vec<Known>> {
    FILES.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn known() -> Vec<Known> {
    files().clone()
}

/// Наибольшее значение настройки сервера в файлах игры и её миров: до открытия мира, при запуске.
pub(crate) fn largest(key: &str) -> i32 {
    let file = own_file(Kind::Server);
    let mut paths = vec![PathBuf::from("config").join(&file), PathBuf::from("defaultconfigs").join(&file)];
    for dir in ["saves", "."] {
        paths.extend(std::fs::read_dir(dir).into_iter().flatten().flatten().map(|d| d.path().join("serverconfig").join(&file)));
    }
    let of = |text: String| {
        read(Kind::Server, &text).into_iter().find(|(i, _)| SPECS[*i].path.last() == Some(&key)).map(|(_, v)| v as i32)
    };
    paths.iter().filter_map(|p| std::fs::read_to_string(p).ok()).filter_map(of).max().unwrap_or(0)
}

pub(crate) fn revision() -> u32 {
    REVISION.load(Relaxed)
}

/// Сервер в этом же процессе (`minecraft.hasSingleplayerServer`).
pub(crate) fn local_server() -> bool {
    LOCAL.load(Relaxed)
}

fn own_file(kind: Kind) -> String {
    format!("{MOD_ID}-{}.toml", kind.name())
}

pub(crate) fn register_configs(event: &mut mod_api::RegisterConfigsEvent<'_>) {
    for (kind, k) in Kind::ALL.into_iter().zip([ConfigKind::Client, ConfigKind::Common, ConfigKind::Server]) {
        event.configs.push(mod_api::Config::new(MOD_ID, k, &write(kind, |i| default(&SPECS[i].ty))));
    }
}

/// `ModConfigEvent.Loading` и `Reloading` любого мода.
pub(crate) fn load(file: &ConfigFile) {
    let kind = Kind::of(file.kind);
    if kind == Kind::Server {
        LOCAL.store(true, Relaxed);
        PENDING.store(true, Relaxed);
    }
    let mut known = Known { mod_id: file.mod_id.clone(), kind, file: file.file.clone(), text: file.text.clone() };
    if file.mod_id == MOD_ID && file.file == own_file(kind) {
        let mut text = file.text.clone();
        // Настройки, жившие в отдельных файлах до переноса `AllConfigs`.
        let old = Path::new("config").join(match kind {
            Kind::Client => "physblock-create-client.toml",
            _ => "physblock-materials-server.toml",
        });
        if kind != Kind::Common && let Ok(more) = std::fs::read_to_string(&old) {
            text = merge_old(kind, &text, &more);
            let _ = std::fs::remove_file(&old);
        }
        apply(kind, &text);
        // `ModConfigSpec.correct`: недостающее и неверное дописывается в файл.
        let full = self::text(kind);
        if full != file.text {
            let _ = save(kind, &file.file, &full);
        }
        known.text = full;
        REVISION.fetch_add(1, Relaxed);
    }
    let mut all = files();
    match all.iter_mut().find(|k| k.mod_id == known.mod_id && k.file == known.file) {
        Some(k) => *k = known,
        None => all.push(known),
    }
}

/// Значения старого файла главнее: новый только что создан из умолчаний.
fn merge_old(kind: Kind, text: &str, old: &str) -> String {
    let entries = doc::parse(old, Format::Toml);
    let mut values = read(kind, text);
    for (i, v) in &mut values {
        let s = &SPECS[*i];
        if let Some(e) = entries.iter().find(|e| e.path.last().is_some_and(|k| k == s.path[s.path.len() - 1])) {
            *v = bits(&s.ty, &e.value).unwrap_or(*v);
        }
    }
    write(kind, |i| values.iter().find(|(n, _)| *n == i).map_or(0, |(_, v)| *v))
}

pub(crate) fn unload(file: &ConfigFile) {
    files().retain(|k| k.kind != Kind::Server || k.mod_id != file.mod_id || k.file != file.file);
    LOCAL.store(false, Relaxed);
    *WORLD.lock().unwrap_or_else(|e| e.into_inner()) = None;
    if file.mod_id == MOD_ID && file.kind == ConfigKind::Server {
        reset(Kind::Server);
        REVISION.fetch_add(1, Relaxed);
    }
}

/// Файл, который читает игра: серверный — из мира, если он там есть.
fn path_of(kind: Kind, file: &str) -> PathBuf {
    if kind == Kind::Server
        && let Some(w) = &*WORLD.lock().unwrap_or_else(|e| e.into_inner())
    {
        let p = w.join("serverconfig").join(file);
        if p.is_file() {
            return p;
        }
    }
    Path::new("config").join(file)
}

/// Заменить файл целиком: читатель не увидит половину записи.
pub(crate) fn replace(path: &Path, text: &str) -> std::io::Result<()> {
    if std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(std::io::Error::other("symlink"));
    }
    let tmp = path.with_extension("pbtmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

fn save(kind: Kind, file: &str, text: &str) -> std::io::Result<()> {
    replace(&path_of(kind, file), text)
}

/// `ConfigHelper.setConfigValue`: одно значение в файле известного мода. Игра перечитывает файлы раз в
/// секунду и сообщает моду; свои значения меняются сразу.
pub(crate) fn change(mod_id: &str, file: &str, path: &[String], value: &str) -> bool {
    let Some(k) = known().into_iter().find(|k| k.mod_id == mod_id && k.file == file) else { return false };
    let Some(format) = Format::of(file) else { return false };
    let text = std::fs::read_to_string(path_of(k.kind, file)).unwrap_or(k.text);
    let Some(v) = doc::parse(&text, format).iter().find(|e| e.path == path).and_then(|e| e.value.read(value)) else { return false };
    let Some(new) = doc::set(&text, format, path, &v) else { return false };
    if save(k.kind, file, &new).is_err() {
        return false;
    }
    if mod_id == MOD_ID && file == own_file(k.kind) {
        apply(k.kind, &new);
        REVISION.fetch_add(1, Relaxed);
    }
    if let Some(f) = files().iter_mut().find(|k| k.mod_id == mod_id && k.file == file) {
        f.text = new;
    }
    if k.kind == Kind::Server {
        PENDING.store(true, Relaxed);
    }
    true
}

/// Поменять свою настройку из игры (`ConfigValue.set` + `save`).
pub(crate) fn set_enum(e: Enum, index: usize) {
    if let Type::Enum(_, all) = SPECS[e.0].ty {
        set_own(e.0, all[index % all.len()]);
    }
}
pub(crate) fn set_bool(e: Bool, v: bool) {
    set_own(e.0, &v.to_string());
}
pub(crate) fn set_int(e: Int, v: i32) {
    set_own(e.0, &v.to_string());
}
fn set_own(i: usize, v: &str) {
    let s = &SPECS[i];
    let path: Vec<String> = s.path.iter().map(|p| (*p).to_owned()).collect();
    change(MOD_ID, &own_file(s.kind), &path, v);
}

// ───────────────────────── сеть ─────────────────────────

/// Серверные настройки — клиентам (NeoForge `ConfigSync`). Чужие моды — только операторам.
#[derive(Clone, Debug, PayloadCodec)]
struct Sync {
    mod_id: String,
    file: String,
    text: String,
    /// Сколько файлов в этой рассылке; первый стирает прежние.
    first: bool,
    /// Игрок вправе менять (`hasPermissions(2)`).
    op: bool,
}

/// `ServerboundConfigPacket`.
#[derive(Clone, Debug, PayloadCodec)]
struct Change {
    mod_id: String,
    file: String,
    path: Vec<String>,
    value: String,
}

static TO_CLIENT: OnceLock<mod_api::ToClient<Sync>> = OnceLock::new();
static TO_SERVER: OnceLock<mod_api::ToServer<Change>> = OnceLock::new();
static QUEUE: Mutex<Vec<(PlayerRef, Change)>> = Mutex::new(Vec::new());
static OP: AtomicBool = AtomicBool::new(false);

pub(crate) fn register(r: &mut dyn Registrar) {
    let mut payloads = r.payload_handlers();
    let mut v = payloads.registrar("1");
    let _ = TO_CLIENT.set(v.play_to_client_typed(PayloadId("physblock:config_sync".into()), |m: Sync, _| {
        receive(m);
        Ok(())
    }));
    let _ = TO_SERVER.set(v.play_to_server_typed(PayloadId("physblock:config_change".into()), |m: Change, cx| {
        let p = cx.player().map_err(|e| format!("{e:?}"))?;
        let mut q = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
        if q.len() < 256 && m.path.len() <= 32 && m.value.len() <= 4096 {
            q.push((p, m));
        }
        Ok(())
    }));
}

/// Клиент: ответ сервера. На своём же сервере значения и так общие.
fn receive(m: Sync) {
    OP.store(m.op, Relaxed);
    if local_server() {
        return;
    }
    let mut all = files();
    if m.first {
        all.retain(|k| k.kind != Kind::Server);
    }
    if m.mod_id == MOD_ID && m.file == own_file(Kind::Server) {
        apply(Kind::Server, &m.text);
        REVISION.fetch_add(1, Relaxed);
    }
    all.push(Known { mod_id: m.mod_id, kind: Kind::Server, file: m.file, text: m.text });
}

/// Может ли игрок менять серверные настройки: хозяин мира — всегда.
pub(crate) fn can_edit_server() -> bool {
    local_server() || OP.load(Relaxed)
}

pub(crate) fn request(host: &mut dyn mod_api::ClientHost, mod_id: &str, file: &str, path: &[String], value: &str) {
    if let Some(tx) = TO_SERVER.get() {
        let _ = tx.send(host, &Change { mod_id: mod_id.to_owned(), file: file.to_owned(), path: path.to_vec(), value: value.to_owned() });
    }
}

/// Показать отправленное значение до ответа сервера.
fn expect(mod_id: &str, file: &str, path: &[String], v: &doc::Value) {
    if let Some(k) = files().iter_mut().find(|k| k.mod_id == mod_id && k.file == file)
        && let Some(t) = Format::of(file).and_then(|f| doc::set(&k.text, f, path, v))
    {
        k.text = t;
    }
}

/// Клиент вышел с чужого сервера: его настройки больше не действуют.
pub(crate) fn left_server() {
    if !local_server() {
        reset(Kind::Server);
        files().retain(|k| k.kind != Kind::Server);
        OP.store(false, Relaxed);
        REVISION.fetch_add(1, Relaxed);
    }
}

pub(crate) fn sync(host: &mut dyn ServerHost, player: PlayerRef) {
    let Some(tx) = TO_CLIENT.get() else { return };
    let op = player.permission_level(&*host).is_some_and(|l| l >= 2);
    let list = known().into_iter().filter(|k| k.kind == Kind::Server && k.text.len() <= 65536 && (op || k.mod_id == MOD_ID));
    for (i, k) in list.enumerate() {
        let _ = tx.send(host, player, &Sync { mod_id: k.mod_id, file: k.file, text: k.text, first: i == 0, op });
    }
}

pub(crate) fn server_tick(host: &mut dyn ServerHost) {
    {
        let mut w = WORLD.lock().unwrap_or_else(|e| e.into_inner());
        if w.is_none() {
            *w = host.world_dir();
        }
    }
    let queue = std::mem::take(&mut *QUEUE.lock().unwrap_or_else(|e| e.into_inner()));
    for (p, m) in queue {
        let server = known().iter().any(|k| k.kind == Kind::Server && k.mod_id == m.mod_id && k.file == m.file);
        if server && p.permission_level(&*host).is_some_and(|l| l >= 2) {
            change(&m.mod_id, &m.file, &m.path, &m.value);
        }
    }
    if PENDING.swap(false, Relaxed) {
        for p in host.players().server_players() {
            sync(host, p);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn own_files_survive_a_round_trip() {
        for kind in Kind::ALL {
            let t = write(kind, |i| default(&SPECS[i].ty));
            let e = doc::parse(&t, Format::Toml);
            let all: Vec<_> = SPECS.iter().filter(|s| s.kind == kind).collect();
            assert_eq!(e.len(), all.len());
            for s in all {
                // The file lists them by group, the table by age.
                let e = e.iter().find(|e| e.path == s.path).unwrap_or_else(|| panic!("{:?} is missing", s.path));
                assert_eq!(e.default.as_ref(), Some(&e.value), "{:?}", s.path);
                assert_eq!(bits(&s.ty, &e.value), Some(default(&s.ty)));
                assert_eq!(e.comment, s.comment);
            }
        }
    }

    #[test]
    fn values_are_clamped_and_old_files_are_read() {
        let t = "[client]\nsyncRecipeViewerSearch = \"NONE\"\nfanParticleDensity = 7\n";
        let v = read(Kind::Client, t);
        let of = |i: usize| v.iter().find(|(n, _)| *n == i).unwrap().1;
        assert_eq!(of(SYNC_RECIPE_VIEWER_SEARCH.0), 3);
        assert_eq!(f32::from_bits(of(FAN_PARTICLE_DENSITY.0)), 1.0);
        let t = merge_old(Kind::Server, "", "[recipes]\nlightSourceCountForRefinedRadiance = 0\nenableShadowSteelRecipe = false\n");
        assert!(t.contains("lightSourceCountForRefinedRadiance = 1\n") && t.contains("enableShadowSteelRecipe = false"));
        assert_eq!(Stress::impact("mechanical_press").get(), 8.0);
        assert_eq!(Stress::capacity("creative_motor").get(), 16384.0);
    }
}
