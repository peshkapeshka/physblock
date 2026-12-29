//! Create 6.0.10 (MIT): CreatePaths, ClientSchematicLoader, ServerSchematicLoader,
//! SchematicItem.loadSchematic and SchematicExport. Validated gzip structure files.
use crate::cfg;
use mod_api::{Compound, Tag};
use std::io::{Read, Write};
/// Предел файла (`maxTotalSchematicSize`, КБ).
pub fn max() -> usize {
    cfg::MAX_TOTAL_SCHEMATIC_SIZE.get() as usize * 1000
}
/// Кусок файла в одном сообщении (`maxSchematicPacketSize`).
pub fn chunk() -> usize {
    cfg::MAX_SCHEMATIC_PACKET_SIZE.get() as usize
}
const RAW: usize = 8 * 1024 * 1024;
/// Сколько вложенных папок разрешено (`api::schematics::folders`); в Create — ни одной.
static FOLDERS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
pub(crate) fn allow_folders(depth: usize) {
    FOLDERS.fetch_max(depth, std::sync::atomic::Ordering::Relaxed);
}
/// Имя чертежа: файл или путь `папка/файл.nbt` не глубже разрешённого.
pub fn name(s: &str) -> bool {
    nested(s, FOLDERS.load(std::sync::atomic::Ordering::Relaxed))
}
fn nested(s: &str, folders: usize) -> bool {
    let mut parts: Vec<&str> = s.split('/').collect();
    let file = parts.pop().unwrap_or("");
    s.len() <= 180
        && parts.len() <= folders
        && parts.first() != Some(&"uploaded")
        && parts.iter().all(|d| plain(d))
        && file_name(file)
}
/// Одна папка пути: без выхода наверх и скрытых имён.
fn plain(s: &str) -> bool {
    !s.is_empty()
        && !s.starts_with('.')
        && !s.contains("..")
        && !s
            .chars()
            .any(|c| c.is_control() || matches!(c, '/' | '\\' | ':'))
}
/// Имя файла в `schematics` из того, что набрал игрок (`FilesHelper.slug` с папками): лишние черты склеиваются.
pub fn typed(s: &str) -> String {
    let s = s.replace(' ', "_");
    if FOLDERS.load(std::sync::atomic::Ordering::Relaxed) == 0 {
        return format!("{s}.nbt");
    }
    let parts: Vec<&str> = s.split(['/', '\\']).filter(|p| !p.is_empty()).collect();
    format!("{}.nbt", parts.join("/"))
}
fn file_name(s: &str) -> bool {
    let Some(stem) = s.strip_suffix(".nbt") else {
        return false;
    };
    !stem.is_empty() && s.len() <= 180 && plain(s)
}
pub fn digest(b: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    format!("{:x}", Sha256::digest(b))
}
pub fn address(d: &str) -> Option<String> {
    (d.len() == 64
        && d.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)))
    .then(|| format!("{d}.nbt"))
}
#[derive(Clone, Debug, PartialEq)]
pub struct Template {
    pub size: [i32; 3],
    pub palette: Vec<String>,
    pub blocks: Vec<([i32; 3], usize)>,
    pub version: i32,
    /// Settings of blocks by cell, under our own names.
    pub data: std::collections::BTreeMap<[i32; 3], Compound>,
    /// Glue areas in the cells of the schematic.
    pub glue: Vec<crate::create::GlueBox>,
}
pub fn xyz(v: &Tag) -> Option<[i32; 3]> {
    match v {
        Tag::IntArray(a) => a.as_slice().try_into().ok(),
        Tag::List(l) => {
            if l.len() != 3 {
                return None;
            }
            let mut a = [0; 3];
            for (i, t) in l.iter().enumerate() {
                let Tag::Int(n) = t else { return None };
                a[i] = *n
            }
            Some(a)
        }
        _ => None,
    }
}
pub fn string(v: Option<&Tag>) -> Option<String> {
    match v {
        Some(Tag::String(s)) => Some(s.to_string_lossy()),
        _ => None,
    }
}
pub fn int(v: Option<&Tag>) -> Option<i32> {
    match v {
        Some(Tag::Int(n)) => Some(*n),
        _ => None,
    }
}
pub fn state(n: &Tag) -> Option<String> {
    let mut id = string(n.get("Name"))?;
    if id.len() > 255 || mod_api::Identifier::parse(&id).is_err() {
        return None;
    }
    if let Some(v) = n.get("Properties") {
        let Tag::Compound(c) = v else { return None };
        if c.len() > 64 {
            return None;
        }
        let mut props = vec![];
        for (k, v) in c.iter() {
            let k = k.to_string_lossy();
            let v = string(Some(v))?;
            if [&k, &v].into_iter().any(|s| {
                s.is_empty()
                    || s.len() > 64
                    || !s
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
            }) {
                return None;
            }
            props.push(format!("{k}={v}"));
        }
        props.sort();
        if !props.is_empty() {
            id = format!("{id}[{}]", props.join(","));
        }
    }
    Some(id)
}
// Named NBT files start with the tag kind and a two-byte modified-UTF-8 name. The
// public mod API exposes the same payload in network framing. Verify structural
// limits on the bytes *before* handing any data to its allocating parser.
const NODES: usize = 450_000;
const DEPTH: usize = 32;
struct Scan<'a> {
    raw: &'a [u8],
    off: usize,
    nodes: usize,
}
impl Scan<'_> {
    fn take(&mut self, n: usize) -> Option<&[u8]> {
        let end = self.off.checked_add(n)?;
        let b = self.raw.get(self.off..end)?;
        self.off = end;
        Some(b)
    }
    fn byte(&mut self) -> Option<u8> {
        self.take(1)?.first().copied()
    }
    fn short(&mut self) -> Option<usize> {
        Some(u16::from_be_bytes(self.take(2)?.try_into().ok()?) as usize)
    }
    fn count(&mut self) -> Option<usize> {
        usize::try_from(i32::from_be_bytes(self.take(4)?.try_into().ok()?)).ok()
    }
    fn str(&mut self) -> Option<()> {
        let n = self.short()?;
        self.take(n)?;
        Some(())
    }
    fn charge(&mut self, n: usize) -> Option<()> {
        self.nodes = self.nodes.checked_add(n)?;
        (self.nodes <= NODES).then_some(())
    }
    fn payload(&mut self, t: u8, depth: usize) -> Option<()> {
        if depth > DEPTH {
            return None;
        }
        self.charge(1)?;
        match t {
            1..=6 => {
                self.take([1, 2, 4, 8, 4, 8][(t - 1) as usize])?;
            }
            7 | 11 | 12 => {
                let count = self.count()?;
                let width = if t == 7 {
                    1
                } else if t == 11 {
                    4
                } else {
                    8
                };
                self.take(count.checked_mul(width)?)?;
            }
            8 => self.str()?,
            9 => {
                let element = self.byte()?;
                let count = self.count()?;
                if element > 12
                    || element == 0 && count != 0
                    || count > NODES.saturating_sub(self.nodes)
                {
                    return None;
                }
                for _ in 0..count {
                    self.payload(element, depth + 1)?;
                }
            }
            10 => loop {
                let t = self.byte()?;
                if t == 0 {
                    break;
                }
                self.str()?;
                self.payload(t, depth + 1)?;
            },
            _ => return None,
        }
        Some(())
    }
}
fn validate_named_compound(raw: &[u8]) -> Option<usize> {
    if raw.len() > RAW {
        return None;
    }
    let mut s = Scan {
        raw,
        off: 0,
        nodes: 0,
    };
    if s.byte() != Some(10) {
        return None;
    }
    s.str()?;
    let start = s.off;
    s.payload(10, 0)?;
    (s.off == raw.len()).then_some(start)
}
fn bounded_named_compound(raw: &[u8]) -> Option<Tag> {
    let start = validate_named_compound(raw)?;
    let mut network = Vec::with_capacity(raw.len() - start + 1);
    network.push(10);
    network.extend_from_slice(&raw[start..]);
    Tag::try_from(network).ok()
}
pub fn decode(bytes: &[u8]) -> Option<Template> {
    decode_root(bytes).map(|(t, _)| t)
}
/// Схема и данные её блок-сущностей — только для показа в сценах Ponder.
pub fn decode_with_data(bytes: &[u8]) -> Option<(Template, std::collections::BTreeMap<[i32; 3], Compound>)> {
    let (t, root) = decode_root(bytes)?;
    let Tag::List(blocks) = root.get("blocks")? else { return None };
    let data = blocks
        .iter()
        .filter_map(|b| match b.get("nbt") {
            Some(Tag::Compound(c)) => Some((xyz(b.get("pos")?)?, c.clone())),
            _ => None,
        })
        .collect();
    Some((t, data))
}
fn decode_root(bytes: &[u8]) -> Option<(Template, Tag)> {
    if bytes.len() > max() || !bytes.starts_with(&[0x1f, 0x8b]) {
        return None;
    }
    let mut raw = vec![];
    let cursor = std::io::Cursor::new(bytes);
    let mut gzip = flate2::bufread::GzDecoder::new(cursor);
    gzip.by_ref()
        .take((RAW + 1) as u64)
        .read_to_end(&mut raw)
        .ok()?;
    if raw.len() > RAW || gzip.get_ref().position() != bytes.len() as u64 {
        return None;
    }
    let root = bounded_named_compound(&raw)?;
    let size = xyz(root.get("size")?)?;
    if size.iter().any(|&v| !(1..=1024).contains(&v))
        || size.iter().map(|&n| n as u64).product::<u64>() > 2_000_000
    {
        return None;
    }
    let ps = if let Some(v) = root.get("palette") {
        v
    } else {
        let Tag::List(ps) = root.get("palettes")? else {
            return None;
        };
        ps.first()?
    };
    let Tag::List(ps) = ps else { return None };
    if ps.is_empty() || ps.len() > 8192 {
        return None;
    }
    let mut palette = ps.iter().map(state).collect::<Option<Vec<_>>>()?;
    let from_file = palette.len();
    let Tag::List(bs) = root.get("blocks")? else {
        return None;
    };
    if bs.len() > 65536 {
        return None;
    }
    let mut data = std::collections::BTreeMap::new();
    let mut blocks = vec![];
    let mut visited = std::collections::HashSet::new();
    for b in bs.iter() {
        let p = xyz(b.get("pos")?)?;
        let i = int(b.get("state"))?;
        if p.iter().zip(size).any(|(&n, max)| n < 0 || n >= max)
            || i < 0
            || i as usize >= from_file
            || !visited.insert(p)
        {
            return None;
        }
        let mut i = i as usize;
        if let Some(Tag::Compound(c)) = b.get("nbt") {
            data.insert(p, crate::schematic_data::native(crate::kinetics::block_of(&palette[i]), c.clone()));
            if let Some(s) = crate::schematic_data::mode_state(&palette[i], int(c.get(&"ScrollValue".into()))) {
                i = palette.iter().position(|o| *o == s).unwrap_or_else(|| {
                    palette.push(s);
                    palette.len() - 1
                });
            }
        }
        blocks.push((p, i));
    }
    let version = int(root.get("DataVersion")).unwrap_or(3955);
    let glue = crate::schematic_data::read_glue(&root);
    Some((Template { size, palette, blocks, version, data, glue }, root))
}
pub fn list_xyz(p: [i32; 3]) -> Tag {
    Tag::List(p.into_iter().map(Tag::Int).collect())
}
pub fn palette_tag(s: &str) -> Tag {
    let mut c = Compound::new();
    c.insert(
        "Name".into(),
        Tag::String(crate::kinetics::block_of(s).into()),
    );
    if let Some((_, v)) = s.split_once('[') {
        let mut p = Compound::new();
        for pair in v.trim_end_matches(']').split(',') {
            if let Some((k, v)) = pair.split_once('=') {
                p.insert(k.into(), Tag::String(v.into()));
            }
        }
        if !p.is_empty() {
            c.insert("Properties".into(), Tag::Compound(p));
        }
    }
    Tag::Compound(c)
}
pub fn encode(t: &Template) -> Option<Vec<u8>> {
    let b: Vec<_> = t
        .blocks
        .iter()
        .map(|&(p, i)| {
            let (pos, state) = (("pos", list_xyz(p)), ("state", Tag::Int(i as i32)));
            let mode = t.palette.get(i).and_then(|s| crate::schematic_data::mode_number(s));
            match (t.data.get(&p).cloned().or(mode.map(|_| Compound::new())), t.palette.get(i)) {
                (Some(c), Some(s)) => {
                    let mut c = crate::schematic_data::original(crate::kinetics::block_of(s), c);
                    if let Some(n) = mode {
                        c.insert("ScrollValue".into(), Tag::Int(n));
                    }
                    Tag::compound([pos, state, ("nbt", Tag::Compound(c))])
                }
                _ => Tag::compound([pos, state]),
            }
        })
        .collect();
    let root = Tag::compound([
        ("size", list_xyz(t.size)),
        (
            "palette",
            Tag::List(t.palette.iter().map(|s| palette_tag(s)).collect()),
        ),
        ("blocks", Tag::List(b.into())),
        ("entities", crate::schematic_data::write_glue(&t.glue)),
        ("DataVersion", Tag::Int(t.version)),
    ]);
    let encoded = Vec::<u8>::try_from(&root).ok()?;
    if encoded.first() != Some(&10) || encoded.len().checked_add(2)? > RAW {
        return None;
    }
    // The public SDK writes the network form. A .nbt file adds the root's (empty) name.
    let mut bytes = Vec::with_capacity(encoded.len() + 2);
    bytes.extend_from_slice(&[10, 0, 0]);
    bytes.extend_from_slice(&encoded[1..]);
    validate_named_compound(&bytes)?;
    let mut gz = flate2::write::GzEncoder::new(vec![], flate2::Compression::default());
    gz.write_all(&bytes).ok()?;
    let bytes = gz.finish().ok()?;
    (bytes.len() <= max()).then_some(bytes)
}
/// Natural order: `a2` before `a10`.
fn sort_key(s: &str) -> Vec<(usize, String)> {
    let mut k = vec![];
    let mut start = 0;
    let mut digit = false;
    for (i, c) in s.char_indices() {
        if i > 0 && digit != c.is_ascii_digit() {
            let p = &s[start..i];
            k.push((if digit { p.len() } else { 0 }, p.into()));
            start = i;
        }
        digit = c.is_ascii_digit();
    }
    k.push((if digit { s.len() - start } else { 0 }, s[start..].into()));
    k
}
// Pin each directory by descriptor; no path validated by canonicalization is subsequently
// reopened by its former name. The remote value never controls a destination directory.
#[cfg(target_os = "linux")]
mod fs {
    use super::*;
    use std::{
        fs::{self, File, OpenOptions},
        os::{
            fd::AsRawFd,
            unix::fs::{MetadataExt, OpenOptionsExt},
        },
        path::{Path, PathBuf},
    };
    fn at(d: &File, k: &str) -> PathBuf {
        PathBuf::from(format!("/proc/self/fd/{}", d.as_raw_fd())).join(k)
    }
    fn dir(p: &Path, mkdir: bool) -> std::io::Result<File> {
        if mkdir {
            match fs::create_dir(p) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e),
            }
        }
        OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_DIRECTORY)
            .open(p)
    }
    fn root() -> Option<File> {
        let base = dir(Path::new("."), false).ok()?;
        dir(&at(&base, "schematics"), true).ok()
    }
    fn uploaded_dir(o: u128) -> Option<File> {
        let root = root()?;
        let up = dir(&at(&root, "uploaded"), true).ok()?;
        dir(&at(&up, &format!("{o:032x}")), true).ok()
    }
    fn files(d: &File) -> Vec<String> {
        let mut out = Vec::new();
        if let Ok(it) = fs::read_dir(at(d, ".")) {
            for ent in it.take(4096).flatten() {
                let s = ent.file_name();
                let Some(s) = s.to_str() else { continue };
                if file_name(s) && ent.file_type().is_ok_and(|m| m.is_file()) {
                    out.push(s.to_owned());
                }
            }
        }
        out.sort_by(|a, b| sort_key(a).cmp(&sort_key(b)));
        out
    }
    /// Папка файла `n` внутри `schematics` и само его имя: каждая папка открывается от предыдущей.
    fn folder_of(root: File, n: &str, mkdir: bool) -> Option<(File, &str)> {
        if !name(n) {
            return None;
        }
        let mut d = root;
        let mut parts: Vec<&str> = n.split('/').collect();
        let file = parts.pop()?;
        for p in parts {
            d = dir(&at(&d, p), mkdir).ok()?;
        }
        Some((d, file))
    }
    fn walk(d: &File, prefix: &str, depth: usize, out: &mut Vec<String>) {
        out.extend(files(d).into_iter().map(|f| format!("{prefix}{f}")));
        if depth == 0 || out.len() > 4096 {
            return;
        }
        let Ok(it) = fs::read_dir(at(d, ".")) else { return };
        for ent in it.take(4096).flatten() {
            let n = ent.file_name();
            let Some(n) = n.to_str().filter(|n| plain(n) && !(prefix.is_empty() && *n == "uploaded")) else { continue };
            // Ссылки на папки не открываются (O_NOFOLLOW).
            if let Ok(sub) = dir(&at(d, n), false) {
                walk(&sub, &format!("{prefix}{n}/"), depth - 1, out);
            }
        }
    }
    fn list_in(root: &File, depth: usize) -> Vec<String> {
        let mut out = Vec::new();
        walk(root, "", depth, &mut out);
        out.retain(|n| nested(n, depth));
        out.sort_by_cached_key(|a| sort_key(a));
        out
    }
    pub fn list() -> Vec<String> {
        root().as_ref().map_or_else(Vec::new, |r| list_in(r, FOLDERS.load(std::sync::atomic::Ordering::Relaxed)))
    }
    fn readfile(d: &File, n: &str) -> Option<Vec<u8>> {
        if !file_name(n) {
            return None;
        }
        let f = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(at(d, n))
            .ok()?;
        let m = f.metadata().ok()?;
        if !m.is_file() || m.nlink() != 1 || m.len() > max() as u64 {
            return None;
        }
        let mut b = vec![];
        f.take((max() + 1) as u64).read_to_end(&mut b).ok()?;
        (b.len() <= max()).then_some(b)
    }
    pub fn read(n: &str) -> Option<Vec<u8>> {
        let (d, file) = folder_of(root()?, n, false)?;
        readfile(&d, file)
    }
    pub fn uploaded(o: u128, key: &str) -> Option<Vec<u8>> {
        let b = readfile(&uploaded_dir(o)?, &address(key)?)?;
        (digest(&b) == key).then_some(b)
    }
    fn write_new(d: &File, n: &str, bytes: &[u8]) -> bool {
        if !file_name(n) || bytes.len() > max() {
            return false;
        }
        let tmp = at(
            d,
            &format!(".upload-{:032x}.tmp", crate::stocklink::random_uuid()),
        );
        let Ok(mut f) = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&tmp)
        else {
            return false;
        };
        let complete = f.write_all(bytes).is_ok() && f.sync_all().is_ok();
        // Publish only by link-to-new; the host must not overwrite an existing schematic.
        let ok = complete && fs::hard_link(&tmp, at(d, n)).is_ok();
        let _ = fs::remove_file(tmp);
        ok
    }
    pub fn write(o: u128, key: &str, bytes: &[u8]) -> bool {
        let Some(name) = address(key) else {
            return false;
        };
        if bytes.len() > max() || digest(bytes) != key {
            return false;
        }
        let Some(d) = uploaded_dir(o) else {
            return false;
        };
        if let Some(old) = readfile(&d, &name) {
            return old == bytes;
        }
        files(&d).len() < cfg::MAX_SCHEMATICS.get() as usize && write_new(&d, &name, bytes)
    }
    fn export_in(d: &File, n: &str, b: &[u8]) -> Option<String> {
        if !file_name(n) {
            return None;
        }
        let stem = n.strip_suffix(".nbt")?;
        for index in 0..1000 {
            let k = if index == 0 {
                n.to_owned()
            } else {
                format!("{stem}_{index}.nbt")
            };
            if at(d, &k).symlink_metadata().is_ok() {
                continue;
            }
            return write_new(d, &k, b).then_some(k);
        }
        None
    }
    pub fn export(n: &str, b: &[u8]) -> Option<String> {
        let (d, file) = folder_of(root()?, n, true)?;
        let saved = export_in(&d, file, b)?;
        Some(format!("{}{saved}", &n[..n.len() - file.len()]))
    }
    #[cfg(test)]
    #[test]
    fn export_is_exclusive_and_import_refuses_links() {
        let t = std::env::current_dir().unwrap().join(format!(
            ".test-schematic-{:032x}",
            crate::stocklink::random_uuid()
        ));
        let d = dir(&t, true).unwrap();
        assert_eq!(
            export_in(&d, "fixture.nbt", b"first").as_deref(),
            Some("fixture.nbt")
        );
        assert_eq!(
            export_in(&d, "fixture.nbt", b"second").as_deref(),
            Some("fixture_1.nbt")
        );
        assert_eq!(
            readfile(&d, "fixture.nbt").as_deref(),
            Some(b"first".as_slice())
        );
        // Папки: глубже разрешённого, `uploaded` и ссылки не видны.
        fs::create_dir_all(at(&d, "a/b/c")).unwrap();
        fs::create_dir(at(&d, "uploaded")).unwrap();
        for f in ["a/1.nbt", "a/b/2.nbt", "a/b/c/3.nbt", "uploaded/4.nbt"] {
            fs::write(at(&d, f), b"x").unwrap();
        }
        std::os::unix::fs::symlink("a", at(&d, "dirlink")).unwrap();
        assert_eq!(list_in(&d, 0), ["fixture.nbt", "fixture_1.nbt"]);
        assert_eq!(list_in(&d, 2), ["a/1.nbt", "a/b/2.nbt", "fixture.nbt", "fixture_1.nbt"]);
        for f in ["a", "uploaded"] {
            fs::remove_dir_all(at(&d, f)).unwrap();
        }
        fs::remove_file(at(&d, "dirlink")).unwrap();
        std::os::unix::fs::symlink("fixture.nbt", at(&d, "link.nbt")).unwrap();
        assert_eq!(readfile(&d, "link.nbt"), None);
        fs::hard_link(at(&d, "fixture.nbt"), at(&d, "hard.nbt")).unwrap();
        assert_eq!(readfile(&d, "hard.nbt"), None);
        assert!(!write_new(&d, "link.nbt", b"replacement"));
        for key in ["link.nbt", "hard.nbt", "fixture.nbt", "fixture_1.nbt"] {
            fs::remove_file(at(&d, key)).unwrap();
        }
        fs::remove_dir(&t).unwrap();
    }
    pub fn folder() {
        if root().is_some() {
            let _ = std::process::Command::new("xdg-open")
                .arg("./schematics")
                .spawn();
        }
    }
}
/// Windows and macOS have no `/proc/self/fd`, so links are refused by looking at each folder and
/// file itself. Folders are entered one by one (`folder_of`) and file names never contain a path
/// (`file_name`), so nothing outside `schematics` is reached.
#[cfg(not(target_os = "linux"))]
mod fs {
    use super::*;
    use std::{
        fs::{self, File, OpenOptions},
        path::{Path, PathBuf},
    };
    fn dir(p: PathBuf) -> Option<PathBuf> {
        match fs::create_dir(&p) {
            Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => return None,
            _ => {}
        }
        opened(p)
    }
    /// Not followed: a link or junction is not a folder here.
    fn opened(p: PathBuf) -> Option<PathBuf> {
        fs::symlink_metadata(&p).is_ok_and(|m| m.is_dir()).then_some(p)
    }
    fn root() -> Option<PathBuf> {
        dir(std::env::current_dir().ok()?.join("schematics"))
    }
    fn uploaded_dir(o: u128) -> Option<PathBuf> {
        dir(dir(root()?.join("uploaded"))?.join(format!("{o:032x}")))
    }
    fn files(d: &Path) -> Vec<String> {
        let mut out: Vec<String> = fs::read_dir(d)
            .into_iter()
            .flatten()
            .take(4096)
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|s| file_name(s))
            .collect();
        out.sort_by_cached_key(|s| sort_key(s));
        out
    }
    /// Папка файла `n` внутри `schematics` и само его имя.
    fn folder_of(root: PathBuf, n: &str, mkdir: bool) -> Option<(PathBuf, &str)> {
        if !name(n) {
            return None;
        }
        let mut d = root;
        let mut parts: Vec<&str> = n.split('/').collect();
        let file = parts.pop()?;
        for p in parts {
            let next = d.join(p);
            d = if mkdir { dir(next) } else { opened(next) }?;
        }
        Some((d, file))
    }
    fn walk(d: &Path, prefix: &str, depth: usize, out: &mut Vec<String>) {
        out.extend(files(d).into_iter().map(|f| format!("{prefix}{f}")));
        if depth == 0 || out.len() > 4096 {
            return;
        }
        let Ok(it) = fs::read_dir(d) else { return };
        for ent in it.take(4096).flatten() {
            let n = ent.file_name();
            let Some(n) = n.to_str().filter(|n| plain(n) && !(prefix.is_empty() && *n == "uploaded")) else { continue };
            if let Some(sub) = opened(d.join(n)) {
                walk(&sub, &format!("{prefix}{n}/"), depth - 1, out);
            }
        }
    }
    fn list_in(root: &Path, depth: usize) -> Vec<String> {
        let mut out = Vec::new();
        walk(root, "", depth, &mut out);
        out.retain(|n| nested(n, depth));
        out.sort_by_cached_key(|s| sort_key(s));
        out
    }
    pub fn list() -> Vec<String> {
        root().map_or_else(Vec::new, |d| list_in(&d, FOLDERS.load(std::sync::atomic::Ordering::Relaxed)))
    }
    fn readfile(d: &Path, n: &str) -> Option<Vec<u8>> {
        if !file_name(n) {
            return None;
        }
        let p = d.join(n);
        let m = fs::symlink_metadata(&p).ok()?;
        if !m.is_file() || m.len() > max() as u64 {
            return None;
        }
        let mut b = vec![];
        File::open(p).ok()?.take((max() + 1) as u64).read_to_end(&mut b).ok()?;
        (b.len() <= max()).then_some(b)
    }
    pub fn read(n: &str) -> Option<Vec<u8>> {
        let (d, file) = folder_of(root()?, n, false)?;
        readfile(&d, file)
    }
    pub fn uploaded(o: u128, key: &str) -> Option<Vec<u8>> {
        let b = readfile(&uploaded_dir(o)?, &address(key)?)?;
        (digest(&b) == key).then_some(b)
    }
    fn write_new(d: &Path, n: &str, bytes: &[u8]) -> bool {
        if !file_name(n) || bytes.len() > max() {
            return false;
        }
        let tmp = d.join(format!(".upload-{:032x}.tmp", crate::stocklink::random_uuid()));
        let Ok(mut f) = OpenOptions::new().write(true).create_new(true).open(&tmp) else {
            return false;
        };
        let complete = f.write_all(bytes).is_ok() && f.sync_all().is_ok();
        drop(f);
        // Linking to a new name never replaces a schematic that is already there.
        let ok = complete && fs::hard_link(&tmp, d.join(n)).is_ok();
        let _ = fs::remove_file(tmp);
        ok
    }
    pub fn write(o: u128, key: &str, bytes: &[u8]) -> bool {
        let Some(name) = address(key) else {
            return false;
        };
        if bytes.len() > max() || digest(bytes) != key {
            return false;
        }
        let Some(d) = uploaded_dir(o) else {
            return false;
        };
        if let Some(old) = readfile(&d, &name) {
            return old == bytes;
        }
        files(&d).len() < cfg::MAX_SCHEMATICS.get() as usize && write_new(&d, &name, bytes)
    }
    fn export_in(d: &Path, n: &str, b: &[u8]) -> Option<String> {
        if !file_name(n) {
            return None;
        }
        let stem = n.strip_suffix(".nbt")?;
        let k = (0..1000)
            .map(|i| if i == 0 { n.to_owned() } else { format!("{stem}_{i}.nbt") })
            .find(|k| fs::symlink_metadata(d.join(k)).is_err())?;
        write_new(d, &k, b).then_some(k)
    }
    pub fn export(n: &str, b: &[u8]) -> Option<String> {
        let (d, file) = folder_of(root()?, n, true)?;
        let saved = export_in(&d, file, b)?;
        Some(format!("{}{saved}", &n[..n.len() - file.len()]))
    }
    pub fn folder() {
        if let Some(d) = root() {
            let _ = std::process::Command::new(if cfg!(windows) { "explorer" } else { "open" }).arg(d).spawn();
        }
    }
    #[cfg(test)]
    #[test]
    fn exports_never_overwrite_and_files_are_listed_in_natural_order() {
        let d = std::env::temp_dir().join(format!("physblock-{:032x}", crate::stocklink::random_uuid()));
        let d = dir(d).unwrap();
        assert_eq!(export_in(&d, "a.nbt", b"first").as_deref(), Some("a.nbt"));
        assert_eq!(export_in(&d, "a.nbt", b"second").as_deref(), Some("a_1.nbt"));
        assert_eq!(readfile(&d, "a.nbt").as_deref(), Some(b"first".as_slice()));
        assert!(!write_new(&d, "a.nbt", b"third"));
        assert!(write_new(&d, "b10.nbt", b"x") && write_new(&d, "b9.nbt", b"x"));
        assert!(!write_new(&d, "../c.nbt", b"x") && readfile(&d, "..\\c.nbt").is_none());
        assert_eq!(files(&d), ["a.nbt", "a_1.nbt", "b9.nbt", "b10.nbt"]);
        let deep = opened(d.clone()).and_then(|d| dir(d.join("in"))).and_then(|d| dir(d.join("deep"))).unwrap();
        assert!(write_new(&deep, "c.nbt", b"x"));
        assert_eq!(list_in(&d, 1).len(), 4);
        assert_eq!(list_in(&d, 2)[4], "in/deep/c.nbt");
        fs::remove_dir_all(d.join("in")).unwrap();
        for k in files(&d) {
            fs::remove_file(d.join(k)).unwrap();
        }
        fs::remove_dir(d).unwrap();
    }
}
pub use fs::{export, folder, list, read, uploaded, write};

#[cfg(test)]
mod tests {
    use super::*;
    /// Reads one schematic from outside: `SCHEMATIC=<file> … --ignored reads_a_file`.
    #[test]
    #[ignore]
    fn reads_a_file() {
        let t = super::decode(&std::fs::read(std::env::var("SCHEMATIC").unwrap()).unwrap()).expect("not readable");
        println!("{:?}, {} blocks, {} states", t.size, t.blocks.len(), t.palette.len());
    }
    fn fixture() -> Template {
        Template {
            size: [2, 1, 1],
            palette: vec!["minecraft:stone".into()],
            blocks: vec![([0, 0, 0], 0), ([1, 0, 0], 0)],
            version: 3955,
            data: Default::default(),
            glue: vec![],
        }
    }
    #[test]
    fn folders_stay_inside_schematics() {
        assert!(nested("house.nbt", 0) && !nested("a/house.nbt", 0));
        assert!(nested("a/b/house.nbt", 2) && !nested("a/b/c/house.nbt", 2));
        for bad in ["../house.nbt", "a/../house.nbt", "/house.nbt", "a//house.nbt", "uploaded/house.nbt", ".a/house.nbt", "a\\b.nbt", "a/.nbt", "a/"] {
            assert!(!nested(bad, 5), "{bad}");
        }
        // Предмет помнит полный путь: он не длиннее обычного имени.
        assert!(!nested(&format!("{}/a.nbt", "b".repeat(200)), 5));
    }
    #[test]
    fn preflight_validates_named_header_depth_and_list_lengths() {
        // A named root may use a nonempty name; the public SDK still gets only its payload.
        let valid = [
            10, 0, 4, b'R', b'o', b'o', b't', 3, 0, 1, b'x', 0, 0, 0, 1, 0,
        ];
        let root = bounded_named_compound(&valid).unwrap();
        assert_eq!(root.get("x"), Some(&Tag::Int(1)));
        let mut too_deep = vec![10, 0, 0];
        for _ in 0..=DEPTH {
            too_deep.extend([10, 0, 0]);
        }
        too_deep.extend(std::iter::repeat_n(0, DEPTH + 2));
        assert!(bounded_named_compound(&too_deep).is_none());
        let mut list = vec![10, 0, 0, 9, 0, 1, b'x', 1];
        list.extend_from_slice(&((NODES + 1) as i32).to_be_bytes());
        list.extend(std::iter::repeat_n(0, NODES + 2));
        assert!(bounded_named_compound(&list).is_none());
        let truncated = &valid[..valid.len() - 1];
        assert!(bounded_named_compound(truncated).is_none());
    }
    #[test]
    fn vanilla_named_nbt_gzip_round_trip() {
        let t = fixture();
        let b = encode(&t).unwrap();
        assert_eq!(decode(&b), Some(t));
        let mut bad = b.clone();
        bad.push(0);
        assert!(decode(&bad).is_none());
        assert!(decode(&b[..b.len() - 2]).is_none());
    }
    #[test]
    fn refuses_duplicate_escaping_blocks_and_invalid_palette() {
        let t = fixture();
        for entries in [
            vec![([0, 0, 0], 0), ([0, 0, 0], 0)],
            vec![([0, 0, 0], 1)],
            vec![([-1, 0, 0], 0)],
            vec![([2, 0, 0], 0)],
        ] {
            assert!(
                decode(
                    &encode(&Template {
                        blocks: entries,
                        ..t.clone()
                    })
                    .unwrap()
                )
                .is_none()
            );
        }
        assert!(
            decode(
                &encode(&Template {
                    size: [1024, 1024, 1024],
                    ..t.clone()
                })
                .unwrap()
            )
            .is_none()
        );
        assert!(
            decode(
                &encode(&Template {
                    palette: vec!["minecraft:stone{Items:[]}".into()],
                    ..t
                })
                .unwrap()
            )
            .is_none()
        );
    }
    #[test]
    fn bounds_gzip_inflation_and_restricts_file_paths() {
        let mut c = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
        c.write_all(&vec![0; RAW + 1]).unwrap();
        assert!(decode(&c.finish().unwrap()).is_none());
        assert!(decode(&vec![0; max() + 1]).is_none());
        for p in [
            "../escape.nbt",
            "a/../b.nbt",
            "/etc/passwd.nbt",
            "C:\\fake.nbt",
            "hidden/blue.nbt",
            ".nbt",
            "name\n.nbt",
            "visible.nbt.gz",
        ] {
            assert!(!name(p), "{p}")
        }
        assert!(name("Крыша 12.nbt"));
    }
}
