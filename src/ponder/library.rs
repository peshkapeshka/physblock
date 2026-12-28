//! Указатель Ponder: какие сцены есть у предмета и какие есть категории.
//! Файл `assets/<пространство имён>/ponder/index.json` читается у каждого загруженного мода,
//! поэтому аддон добавляет сцены без кода (`docs/addons/ponder.md`).
//! Порядок и состав — `AllCreatePonderScenes`, `AllCreatePonderTags`, `PonderIndex` (MIT).
use super::script::{P, Script};
use super::stage::{self, Cell, Stage};
use crate::ponder_story::STORIES;
use mod_api::serde_json::{self, Value};
use mod_api::{ClientHost, Identifier, PackType};
use std::collections::BTreeMap;
use std::sync::{Arc, LazyLock, RwLock};

const OWN: &str = "physblock";
/// Свой указатель вшит в мод: он нужен и до загрузки ресурсов.
const OWN_INDEX: &str = include_str!("../../assets/physblock/ponder/index.json");
/// Scenes of Create Simulated, Aeronautics and Offroad (`tools/gen_aero_ponder.py`).
const FLYING_INDEX: &str = include_str!("../../assets/physblock/ponder/flying.json");

#[derive(Debug)]
pub struct Tag {
    pub id: &'static str,
    pub icon: &'static str,
    /// Показывать на первой странице (`addToIndex`).
    pub index: bool,
    pub items: Vec<&'static str>,
}
#[derive(Debug, Default)]
pub struct Library {
    /// Предмет и номера его сцен: меньше `STORIES.len()` — сцена из кода, дальше — `scenes`.
    pub subjects: Vec<(&'static str, Vec<usize>)>,
    /// Файлы сцен `<пространство имён>:<имя>`.
    pub scenes: Vec<&'static str>,
    pub tags: Vec<Tag>,
}

static LIBRARY: LazyLock<RwLock<&'static Library>> = LazyLock::new(|| {
    let mut l = Library::default();
    if let Err(e) = l.add(OWN, OWN_INDEX).and_then(|()| l.add(OWN, FLYING_INDEX)) {
        eprintln!("physblock: Ponder index: {e}");
    }
    RwLock::new(Box::leak(Box::new(l)))
});

pub fn get() -> &'static Library {
    *LIBRARY.read().unwrap_or_else(|e| e.into_inner())
}

/// Собрать указатель заново после загрузки ресурсов.
pub fn reload(h: &dyn ClientHost) {
    let mut l = Library::default();
    let _ = l.add(OWN, OWN_INDEX).and_then(|()| l.add(OWN, FLYING_INDEX));
    for ns in h.loaded_mod_ids() {
        if ns == OWN {
            continue;
        }
        let Some(text) = resource(h, &format!("{ns}:ponder/index.json")).and_then(|b| String::from_utf8(b).ok()) else { continue };
        if let Err(e) = l.add(&ns, &text) {
            eprintln!("physblock: {ns}:ponder/index.json: {e}");
        }
    }
    // Строки указателя живут до конца игры: перезагрузка ресурсов — редкость.
    *LIBRARY.write().unwrap_or_else(|e| e.into_inner()) = Box::leak(Box::new(l));
}

fn resource(h: &dyn ClientHost, id: &str) -> Option<Vec<u8>> {
    h.resource(PackType::ClientResources, &Identifier::parse(id).ok()?)
}

impl Library {
    fn text(&self, s: &str) -> &'static str {
        let known = self.subjects.iter().map(|s| s.0).chain(self.scenes.iter().copied()).chain(self.tags.iter().map(|t| t.id));
        known.into_iter().find(|k| *k == s).unwrap_or_else(|| Box::leak(s.to_owned().into_boxed_str()))
    }

    /// Дописать указатель мода `ns`. Уже известный предмет получает новые сцены в конец списка,
    /// известная категория — новые предметы.
    pub fn add(&mut self, ns: &str, text: &str) -> Result<(), String> {
        let v: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
        let root = v.as_object().ok_or("index must be an object")?;
        if let Some(k) = root.keys().find(|k| !matches!(k.as_str(), "scenes" | "tags")) {
            return Err(format!("unknown key {k}"));
        }
        let full = |s: &str| if s.contains(':') { s.to_owned() } else { format!("{ns}:{s}") };
        for (item, list) in root.get("scenes").and_then(Value::as_object).into_iter().flatten() {
            let item = self.text(&full(item));
            let files = list.as_array().ok_or_else(|| format!("scenes of {item} must be a list"))?;
            for f in files {
                let f = full(f.as_str().ok_or_else(|| format!("bad scene of {item}"))?);
                let id = self.scene(&f);
                let at = self.subjects.iter().position(|s| s.0 == item).unwrap_or_else(|| {
                    self.subjects.push((item, vec![]));
                    self.subjects.len() - 1
                });
                if !self.subjects[at].1.contains(&id) {
                    self.subjects[at].1.push(id);
                }
            }
        }
        for t in root.get("tags").and_then(Value::as_array).into_iter().flatten() {
            let id = self.text(&full(t["id"].as_str().ok_or("tag without id")?));
            let mut items = vec![];
            for i in t.get("items").and_then(Value::as_array).into_iter().flatten() {
                items.push(self.text(&full(i.as_str().ok_or_else(|| format!("bad item of tag {id}"))?)));
            }
            if let Some(old) = self.tags.iter_mut().find(|t| t.id == id) {
                items.retain(|i| !old.items.contains(i));
                old.items.extend(items);
                continue;
            }
            let icon = self.text(&full(t["icon"].as_str().ok_or_else(|| format!("tag {id} without icon"))?));
            self.tags.push(Tag { id, icon, index: t.get("index").and_then(Value::as_bool).unwrap_or(true), items });
        }
        Ok(())
    }

    fn scene(&mut self, file: &str) -> usize {
        // Двадцать пять первых сцен написаны в коде и проверены в игре.
        if let Some(i) = file.strip_prefix("physblock:").and_then(|id| STORIES.iter().position(|s| s.id == id)) {
            return i;
        }
        let at = self.scenes.iter().position(|s| *s == file).unwrap_or_else(|| {
            let s = self.text(file);
            self.scenes.push(s);
            self.scenes.len() - 1
        });
        STORIES.len() + at
    }
}

/// Имя файла сцены по номеру.
pub fn file(id: usize) -> Option<&'static str> {
    get().scenes.get(id.checked_sub(STORIES.len())?).copied()
}

/// Разобранная сцена со схемой.
pub struct Source {
    pub script: Arc<Script>,
    pub size: P,
    pub cells: BTreeMap<P, Cell>,
}
impl Source {
    pub fn read(file: &str, mut read: impl FnMut(&str) -> Option<Vec<u8>>, w: &dyn stage::World) -> Result<Self, String> {
        let (ns, name) = file.split_once(':').ok_or("bad scene name")?;
        let text = read(&format!("{ns}:ponder/scenes/{name}.json")).ok_or("no scene file")?;
        let script = Script::parse(std::str::from_utf8(&text).map_err(|e| e.to_string())?, ns)?;
        if script.template.is_empty() {
            return Ok(Self { size: script.size, cells: stage::inline(&script, w), script: Arc::new(script) });
        }
        let data = read(&script.template).ok_or_else(|| format!("no template {}", script.template))?;
        let (t, nbt) = crate::schematic_io::decode_with_data(&data).ok_or_else(|| format!("bad template {}", script.template))?;
        Ok(Self { size: t.size, cells: stage::cells(&t, nbt, w), script: Arc::new(script) })
    }
    pub fn load(h: &dyn ClientHost, file: &str, w: &dyn stage::World) -> Result<Self, String> {
        Self::read(file, |id| resource(h, id), w)
    }
    pub fn stage(self) -> Stage {
        Stage::new(self.script, self.size, self.cells)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn own_index_lists_every_scene_and_tag() {
        let mut l = Library::default();
        l.add(OWN, OWN_INDEX).unwrap();
        assert_eq!(l.subjects.len(), 161);
        assert_eq!(l.tags.len(), 18);
        let mut used: Vec<usize> = l.subjects.iter().flat_map(|s| s.1.iter().copied()).collect();
        used.sort_unstable();
        used.dedup();
        assert_eq!(used.len(), 169, "все сцены Create доступны");
        assert_eq!(used.iter().filter(|&&i| i < STORIES.len()).count(), STORIES.len(), "сцены из кода остались на месте");
    }
    #[test]
    fn every_flying_scene_has_a_file_and_a_subject() {
        let mut l = Library::default();
        l.add(OWN, OWN_INDEX).unwrap();
        let old = l.scenes.len();
        l.add(OWN, FLYING_INDEX).unwrap();
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/physblock/ponder/scenes");
        let files = std::fs::read_dir(root.join("flying")).unwrap().count();
        assert_eq!((l.scenes.len() - old, files), (56, 56));
        let mut bad = vec![];
        for s in &l.scenes[old..] {
            let name = s.strip_prefix("physblock:").unwrap();
            let text = std::fs::read_to_string(root.join(format!("{name}.json"))).unwrap();
            let script = match Script::parse(&text, OWN) {
                Ok(s) => s,
                Err(e) => {
                    bad.push(format!("{name}: {e}"));
                    continue;
                }
            };
            assert!(script.total > 40, "{name}");
            assert!(["simulated", "aeronautics", "offroad"].contains(&script.lang.as_str()), "{name}: {}", script.lang);
        }
        assert!(bad.is_empty(), "{bad:#?}");
    }
    #[test]
    fn an_addon_adds_its_scene_and_extends_a_create_tag() {
        let mut l = Library::default();
        l.add(OWN, OWN_INDEX).unwrap();
        let before = l.subjects.len();
        l.add("demo", r#"{"scenes":{"press2":["press2_intro"],"create:shaft":["demo:shaft_more"]},"tags":[{"id":"create:kinetic_appliances","items":["press2"]},{"id":"all","icon":"press2","items":["press2"]}]}"#).unwrap();
        assert_eq!(l.subjects.len(), before + 1);
        let shaft = l.subjects.iter().find(|s| s.0 == "create:shaft").unwrap();
        assert_eq!(shaft.1.len(), 3);
        assert_eq!(l.scenes[shaft.1[2] - STORIES.len()], "demo:shaft_more");
        assert!(l.tags.iter().find(|t| t.id == "create:kinetic_appliances").unwrap().items.contains(&"demo:press2"));
        assert_eq!(l.tags.last().unwrap().id, "demo:all");
        assert!(l.add("demo", r#"{"scene":{}}"#).is_err());
    }
    #[test]
    fn a_scene_may_describe_its_blocks_itself() {
        let text = r#"{"id":"mill","plate":[0,0,3],"size":[3,2,3],"blocks":[{"cells":[[1,1,1,1,1,1]],"state":"demo:mill"}],"steps":[{"do":"show","cells":[[0,0,0,2,1,2]]}]}"#;
        let read = |s: &str| Source::read("demo:mill", |_| Some(s.as_bytes().to_vec()), &stage::tests::Plain);
        let s = read(text).unwrap();
        assert_eq!((s.size, s.cells.len(), s.script.lang.as_str()), ([3, 2, 3], 10, "demo"));
        assert_eq!(s.cells[&[1, 1, 1]].state, "demo:mill");
        assert!(read(&text.replace("[[1,1,1,1,1,1]]", "[[1,1,1,1,2,1]]")).is_err_and(|e| e.contains("outside")));
    }
}
