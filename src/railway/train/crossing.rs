//! Переезд вагона между измерениями переживает сбой питания. В Create весь поезд лежит в
//! одном файле (`RailwaySavedData`); здесь его блоки стоят на участках двух измерений,
//! которые сохраняются порознь. Поэтому до снятия блоков они записываются с fsync в свой
//! файл, а он живёт, пока оба измерения не сохранились дважды (или с ожиданием).
//!
//! Чья запись поезда уцелела, не важно: вагон остаётся там, где он записан, а клетки его
//! участка, которых не хватает, ставятся из файла. Лишняя копия по другую сторону портала
//! лежит на занятом участке и никому не видна.
use super::*;
use std::{fs, path::{Path, PathBuf}, sync::Arc};

struct Crossing {
    hop: u32,
    rows: Arc<Tag>,
    dims: [String; 2],
    /// Покинутые участки: до конца записи их нельзя отдать другому телу.
    held: Vec<(String, IVec3)>,
    /// Сколько раз измерение сохранилось с переезда. Нет — ещё не открывалось.
    saves: HashMap<String, u8>,
}
type Key = (u128, usize);
#[derive(Default)]
struct Log {
    root: Option<PathBuf>,
    map: HashMap<Key, Crossing>,
}
static LOG: LazyLock<Mutex<Log>> = LazyLock::new(Default::default);
fn log() -> std::sync::MutexGuard<'static, Log> {
    LOG.lock().unwrap_or_else(|e| e.into_inner())
}
fn dir(root: &Path) -> PathBuf {
    root.join("physblock").join("train-portals")
}
fn path(root: &Path, (id, car): Key) -> PathBuf {
    dir(root).join(format!("{id:032x}-{car}.crossing"))
}

fn encode(x: &Crossing) -> Tag {
    let text = |s: &str| Tag::String(s.into());
    let mut c = Compound::new();
    c.insert("Version".into(), Tag::Int(1));
    c.insert("Hop".into(), Tag::Int(x.hop as i32));
    c.insert("Dims".into(), Tag::List(x.dims.iter().map(|d| text(d)).collect()));
    c.insert("Rows".into(), x.rows.as_ref().clone());
    let held = x.held.iter().map(|(d, p)| {
        let mut c = Compound::new();
        c.insert("Dim".into(), text(d));
        c.insert("Plot".into(), Tag::IntArray(p.to_array().to_vec()));
        Tag::Compound(c)
    });
    c.insert("Held".into(), Tag::List(held.collect()));
    Tag::Compound(c)
}
fn decode(t: Tag) -> Option<Crossing> {
    let Tag::Compound(mut c) = t else { return None };
    if c.get(&"Version".into()) != Some(&Tag::Int(1)) {
        return None;
    }
    let text = |t: &Tag| if let Tag::String(s) = t { Some(s.to_string_lossy().to_string()) } else { None };
    let Some(&Tag::Int(hop)) = c.get(&"Hop".into()) else { return None };
    let Some(Tag::List(dims)) = c.get(&"Dims".into()) else { return None };
    let dims: Vec<String> = dims.iter().map(text).collect::<Option<_>>()?;
    let Some(Tag::List(held)) = c.get(&"Held".into()) else { return None };
    let held = held
        .iter()
        .map(|t| {
            let Tag::Compound(c) = t else { return None };
            let Some(Tag::IntArray(p)) = c.get(&"Plot".into()) else { return None };
            Some((text(c.get(&"Dim".into())?)?, IVec3::from_array(p.as_slice().try_into().ok()?)))
        })
        .collect::<Option<_>>()?;
    let rows @ Tag::List(_) = c.remove(&"Rows".into())? else { return None };
    Some(Crossing { hop: hop as u32, rows: Arc::new(rows), dims: dims.try_into().ok()?, held, saves: HashMap::new() })
}

fn read_all(root: &Path) -> HashMap<Key, Crossing> {
    let mut map = HashMap::new();
    for e in fs::read_dir(dir(root)).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        let Some((id, car)) = name.strip_suffix(".crossing").and_then(|n| n.split_once('-')) else { continue };
        let (Ok(id), Ok(car)) = (u128::from_str_radix(id, 16), car.parse()) else { continue };
        match journal::read_sealed(&e.path()).and_then(decode) {
            Some(x) => {
                map.insert((id, car), x);
            }
            None => eprintln!("physblock: portal crossing {name} is unreadable"),
        }
    }
    map
}
fn bind(l: &mut Log, root: Option<PathBuf>) {
    if l.root != root {
        l.map = root.as_deref().map(read_all).unwrap_or_default();
        l.root = root;
    }
}

/// До снятия блоков вагона. `false` — записать не удалось, переезжать нельзя.
pub(super) fn begin(root: Option<PathBuf>, key: Key, hop: u32, rows: Arc<Tag>, from: (&str, IVec3), to: &str) -> bool {
    let mut l = log();
    bind(&mut l, root);
    let Some(root) = l.root.clone() else { return false };
    let mut held = l.map.get(&key).map(|x| x.held.clone()).unwrap_or_default();
    held.push((from.0.to_owned(), from.1));
    let dims = [from.0.to_owned(), to.to_owned()];
    let saves = dims.iter().map(|d| (d.clone(), 0)).collect();
    let x = Crossing { hop, rows, dims, held, saves };
    if !journal::write_sealed(&root, &path(&root, key), &encode(&x)) {
        return false;
    }
    l.map.insert(key, x);
    true
}

/// Поезда измерения прочитаны с диска: недостающие блоки вагонов вернутся из записи.
pub(super) fn recall(h: &dyn ServerHost, dim: &str) {
    let mut all = db();
    if let Some(e) = all.get_mut(dim).filter(|e| e.loaded && !e.recalled) {
        e.recalled = true;
        apply(h.world_dir(), dim, e.trains.values_mut().chain(e.recovered.values_mut()));
    }
}
fn apply<'a>(root: Option<PathBuf>, dim: &str, trains: impl Iterator<Item = &'a mut Train>) {
    let mut l = log();
    bind(&mut l, root);
    for x in l.map.values_mut().filter(|x| x.dims.iter().any(|d| d == dim)) {
        x.saves.insert(dim.to_owned(), 0);
    }
    if l.map.is_empty() {
        return;
    }
    for t in trains {
        for (i, c) in t.cars.iter_mut().enumerate() {
            if let Some(x) = l.map.get(&(t.id, i)).filter(|x| c.hop <= x.hop) {
                c.transit = Some(transfer::Transit { rows: x.rows.clone(), installed: false, check: true });
            }
        }
    }
}

/// Измерение сохранено; `waited` — запись на диск уже закончилась.
pub(super) fn saved(all: &HashMap<String, LevelTrains>, dim: Option<&str>, waited: bool) {
    let mut l = log();
    let Some(root) = l.root.clone() else { return };
    let mut done = vec![];
    for (&(id, car), x) in &mut l.map {
        let moving = all
            .values()
            .filter_map(|e| e.trains.get(&id)?.cars.get(car))
            .any(|c| c.transit.as_ref().is_some_and(|t| !t.installed));
        if moving {
            x.saves.values_mut().for_each(|n| *n = 0);
            continue;
        }
        for (d, n) in &mut x.saves {
            if dim.is_none_or(|dim| dim == d) {
                // С ожиданием: всё, что начали сохранять, уже на диске.
                *n = if waited && *n > 0 { 2 } else if waited { 0 } else { (*n + 1).min(2) };
            }
        }
        // Закрытое измерение сохранилось, когда закрывалось.
        if x.dims.iter().all(|d| x.saves.get(d).is_some_and(|&n| n >= 2 || !all.contains_key(d))) {
            done.push((id, car));
        }
    }
    for key in done {
        if fs::remove_file(path(&root, key)).is_err_and(|e| e.kind() != std::io::ErrorKind::NotFound) {
            continue;
        }
        let Some(x) = l.map.remove(&key) else { continue };
        for (d, p) in x.held {
            let used = all.iter().any(|(home, e)| {
                e.trains.values().flat_map(|t| &t.cars).any(|c| {
                    c.plot == p && (if c.away.is_none() { Some(home.as_str()) } else { crate::railway::portal::linked(home) }) == Some(d.as_str())
                })
            });
            if !used {
                plot::free(&d, p);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const OVER: &str = "minecraft:overworld";
    const NETHER: &str = "minecraft:the_nether";
    #[test]
    fn a_crossing_survives_until_both_worlds_are_on_disk() {
        let root = std::env::temp_dir().join(format!("pb-crossing-{:032x}", crate::stocklink::random_uuid()));
        fs::create_dir_all(&root).unwrap();
        let at = Some(root.clone());
        let (_, mut t) = super::super::tests::fixtures();
        t.id = 0xC705;
        let key = (t.id, 0);
        let rows = Arc::new(Tag::List(vec![Tag::Int(7)]));
        let plot = IVec3::new(plot::X0 + 256, 100, plot::Z0 + 256);
        assert!(!begin(None, key, 1, rows.clone(), (OVER, plot), NETHER));
        assert!(begin(at.clone(), key, 1, rows.clone(), (OVER, plot), NETHER));
        // «Сбой»: забыть всё, прочитать с диска. Обычный мир остался старым.
        *log() = Log::default();
        apply(at.clone(), OVER, std::iter::once(&mut t));
        let x = t.cars[0].transit.clone().unwrap();
        assert!(x.check && !x.installed && *x.rows == *rows);
        // Запись поезда новее переезда — блоки не трогать.
        let mut newer = t.clone();
        newer.cars[0].hop = 2;
        newer.cars[0].transit = None;
        apply(at.clone(), OVER, std::iter::once(&mut newer));
        assert!(newer.cars[0].transit.is_none());

        let file = path(&root, key);
        let mut all = HashMap::from([(OVER.to_owned(), LevelTrains::default()), (NETHER.to_owned(), LevelTrains::default())]);
        all.get_mut(OVER).unwrap().trains.insert(t.id, t.clone());
        // Блоки ещё не встали.
        for _ in 0..3 {
            saved(&all, Some(OVER), false);
        }
        assert!(file.exists());
        all.get_mut(OVER).unwrap().trains.get_mut(&t.id).unwrap().cars[0].transit = None;
        for _ in 0..3 {
            saved(&all, Some(OVER), false);
        }
        assert!(file.exists(), "the Nether has not been opened yet");
        apply(at.clone(), NETHER, std::iter::empty());
        saved(&all, Some(NETHER), false);
        assert!(file.exists());
        saved(&all, None, true);
        assert!(!file.exists());
        *log() = Log::default();
        fs::remove_dir_all(&root).unwrap();
    }
}
