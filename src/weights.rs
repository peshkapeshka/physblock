//! How heavy, slippery and big blocks are on a structure, as data packs say it: files
//! `data/<namespace>/physics_block_properties/<name>.json` and the block tags `sable:heavy` and the like.
//! What they leave open is decided by `material_for`.

use crate::*;
use mod_api::serde_json::Value;
use mod_api::{PayloadCodec, ToClient};

/// Tag, and the mass, bounce or volume it stands for. Later ones win.
const TAGS: [(&str, &str, f64); 6] = [
    ("sable:light", "sable:mass", 0.5),
    ("sable:heavy", "sable:mass", 2.0),
    ("sable:super_heavy", "sable:mass", 4.0),
    ("sable:super_light", "sable:mass", 0.25),
    ("sable:bouncy", "sable:restitution", 0.5),
    ("sable:quarter_volume", "sable:volume", 0.25),
];

type Properties = Vec<(String, f64)>;

/// One file. `overrides` holds for some states only: `extended=true`.
#[derive(Clone, Debug, PartialEq)]
struct Rule {
    /// A block, or a tag with `#`.
    selector: String,
    priority: i64,
    properties: Properties,
    overrides: Vec<(Vec<(String, String)>, Properties)>,
}

fn properties(v: Option<&Value>) -> Properties {
    let number = |v: &Value| v.as_f64().or_else(|| v.as_bool().map(f64::from));
    v.and_then(Value::as_object).map(|o| o.iter().filter_map(|(k, v)| Some((k.clone(), number(v)?))).collect()).unwrap_or_default()
}

impl Rule {
    fn read(text: &str) -> Option<Self> {
        let v: Value = mod_api::serde_json::from_str(text).ok()?;
        let states = |text: &str| text.split(',').filter_map(|p| p.split_once('=')).map(|(k, v)| (k.trim().to_owned(), v.trim().to_owned())).collect();
        let overrides = v.get("overrides").and_then(Value::as_object);
        Some(Self {
            selector: v.get("selector")?.as_str()?.to_owned(),
            priority: v.get("priority").and_then(Value::as_i64).unwrap_or(1000),
            properties: properties(v.get("properties")),
            overrides: overrides.map(|o| o.iter().map(|(k, v)| (states(k), properties(Some(v)))).collect()).unwrap_or_default(),
        })
    }

    fn apply(&self, state: &str, m: &mut Material) {
        self.properties.iter().for_each(|(k, v)| put(m, k, *v));
        for (wanted, p) in &self.overrides {
            if wanted.iter().all(|(k, v)| kinetics::prop(state, k) == Some(v)) {
                p.iter().for_each(|(k, v)| put(m, k, *v));
            }
        }
    }
}

fn put(m: &mut Material, key: &str, v: f64) {
    match key {
        "sable:mass" => m.mass = v.max(0.0),
        "sable:friction" => m.friction = v.max(0.0),
        "sable:restitution" => m.restitution = v.max(0.0),
        "sable:volume" => m.volume = v.max(0.0),
        "sable:fragile" => m.fragile = v != 0.0,
        _ => {}
    }
}

#[derive(Default)]
struct Table {
    rules: Vec<Rule>,
    known: HashMap<BlockState, Material>,
    /// The data packs were read.
    read: bool,
}

static TABLE: LazyLock<Mutex<Table>> = LazyLock::new(Default::default);

fn table() -> std::sync::MutexGuard<'static, Table> {
    TABLE.lock().unwrap_or_else(|e| e.into_inner())
}

/// The material of a block in this state.
pub(crate) fn of(host: &dyn Host, state: BlockState) -> Material {
    if let Some(m) = table().known.get(&state) {
        return *m;
    }
    let block = state.block();
    let text = host.block_state_string(state).unwrap_or_else(|| block.id(host));
    let id = kinetics::block_of(&text);
    let mut m = material_for(id);
    for (tag, key, v) in TAGS {
        if host.block_in_tag(block, tag) == Some(true) {
            put(&mut m, key, v);
        }
    }
    let mut t = table();
    for r in &t.rules {
        let meant = match r.selector.strip_prefix('#') {
            Some(tag) => host.block_in_tag(block, tag) == Some(true),
            None => r.selector == id,
        };
        if meant {
            r.apply(&text, &mut m);
        }
    }
    t.known.insert(state, m);
    m
}

/// The files as they are, one in a line, for the weights in tooltips.
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct Rules {
    pub text: String,
}

pub(crate) static TO_CLIENT: OnceLock<ToClient<Rules>> = OnceLock::new();

pub fn heard(m: Rules) {
    let mut rules: Vec<Rule> = m.text.lines().filter_map(Rule::read).collect();
    rules.sort_by_key(|r| r.priority);
    *table() = Table { rules, known: HashMap::new(), read: true };
}

/// A world that opens reads its data packs before anything of this mod hears of it.
pub(crate) fn ready(host: &mut dyn ServerHost) {
    if !table().read {
        load(host);
    }
}

pub(crate) fn clear_server() {
    *table() = Table::default();
}

/// After every reading of the data packs, and for everybody who joins.
pub(crate) fn load(host: &mut dyn ServerHost) {
    let mut text = String::new();
    for id in host.list_resources(mod_api::PackType::ServerData, "physics_block_properties", ".json") {
        let file = host.resource(mod_api::PackType::ServerData, &id).and_then(|b| String::from_utf8(b.to_vec()).ok()).unwrap_or_default();
        match Rule::read(&file) {
            Some(_) => text += &(file.split_whitespace().collect::<Vec<_>>().join(" ") + "\n"),
            None => eprintln!("physblock: physics_block_properties {id:?} cannot be read"),
        }
    }
    let m = Rules { text };
    heard(m.clone());
    if let Some(t) = TO_CLIENT.get() {
        for p in host.players().server_players() {
            let _ = t.send(host, p, &m);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_says_what_a_state_weighs() {
        let r = Rule::read(include_str!("../data/simulated/physics_block_properties/docking_connector.json")).unwrap();
        let weight = |state: &str| {
            let mut m = Material::DEFAULT;
            r.apply(state, &mut m);
            (m.mass, m.volume)
        };
        assert_eq!(weight("simulated:docking_connector[extended=false,facing=up]"), (1.0, 1.0));
        assert_eq!(weight("simulated:docking_connector[extended=true,facing=up]"), (0.5, 0.5));
        assert!(Rule::read("{}").is_none());
    }
}
