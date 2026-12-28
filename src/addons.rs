//! Other mods inside this one. Each has its folder `src/addons/<mod>/`, its own namespace for blocks, items
//! and data, and a switch in the common settings (`addons.<mod>`).
//!
//! Switched off, a mod keeps its blocks and items registered, so a world never loses them. What goes away:
//! - its files with the load condition `{"type": "physblock:addon", "mod": "<mod>"}` (recipes, their
//!   advancements, world generation), when a world opens or on `/reload`;
//! - its items in the creative tabs;
//! - its behaviour, where the mod's own code asks [`Addon::on`].
//!
//! To add one: a line in [`ALL`], and at the end of `cfg/table.rs` a value in `VALUES` and a line in `SPECS`.

pub(crate) mod crafts;
pub(crate) mod deco;
pub(crate) mod dndecor;
pub(crate) mod falling_trees;
pub(crate) mod farmers;
pub(crate) mod loconautics;

use crate::cfg::{Bool, addon_switch};
use mod_api::{ConditionError, CreativeTabEdit, Identifier, LoadCondition};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Addon {
    /// Its name in the settings and in load conditions.
    pub id: &'static str,
    /// The namespace of its blocks, items and data; empty for one that only adds behaviour.
    pub namespace: &'static str,
}

pub(crate) const ALL: &[Addon] = &[crafts::ADDON, deco::ADDON, dndecor::ADDON, falling_trees::ADDON, farmers::ADDON, loconautics::ADDON, crate::viewer::ADDON];

pub(crate) fn register(r: &mut dyn mod_api::Registrar) {
    crafts::register(r);
    dndecor::register(r);
    deco::register(r);
    farmers::register(r);
    loconautics::register(r);
}

impl Addon {
    fn switch(self) -> Option<Bool> {
        addon_switch(self.id)
    }

    pub fn on(self) -> bool {
        self.switch().is_some_and(Bool::get)
    }
}

/// The name of a mod for the settings screen: its setting's comment up to the author.
pub(crate) fn title(id: &str) -> Option<&'static str> {
    let about = crate::cfg::addon_comment(id)?;
    let end = [", by ", " by ", ": "].iter().find_map(|s| about.find(s)).unwrap_or(about.len());
    Some(&about[..end])
}

/// Whether the settings under `group` belong to the mod `id` (`falling_trees` and `fallingTrees`).
pub(crate) fn settings_of(id: &str, group: &str) -> bool {
    id.replace('_', "").eq_ignore_ascii_case(&group.replace('_', ""))
}

/// The mod that `namespace` belongs to.
fn owner(all: &[Addon], namespace: &str) -> Option<Addon> {
    all.iter().copied().find(|a| !a.namespace.is_empty() && a.namespace == namespace)
}

/// Whether `id` belongs to a mod that is switched off.
pub(crate) fn hidden(id: &str) -> bool {
    id.split_once(':').and_then(|(ns, _)| owner(ALL, ns)).is_some_and(|a| !a.on())
}

struct Loaded;

impl LoadCondition for Loaded {
    fn test(&self, args: &mod_api::serde_json::Value) -> Result<bool, ConditionError> {
        let id = args["mod"].as_str().unwrap_or_default();
        match ALL.iter().find(|a| a.id == id) {
            Some(a) => Ok(a.on()),
            None => Err(ConditionError { message: format!("no such mod: {id:?}") }),
        }
    }
}

/// `VanillaCrateEnabledCondition` of Farmer's Delight.
struct VanillaCrates;

impl LoadCondition for VanillaCrates {
    fn test(&self, _: &mod_api::serde_json::Value) -> Result<bool, ConditionError> {
        Ok(crate::cfg::FARMERS_VANILLA_CRATES.get())
    }
}

pub(crate) fn register_load_conditions(event: &mut mod_api::RegisterLoadConditionsEvent<'_>) {
    let id = Identifier::parse("physblock:addon").unwrap();
    if let Err(e) = event.conditions.register(id, Loaded) {
        eprintln!("physblock: load condition: {}", e.message);
    }
    let id = Identifier::parse("physblock:vanilla_crates_enabled").unwrap();
    if let Err(e) = event.conditions.register(id, VanillaCrates) {
        eprintln!("physblock: load condition: {}", e.message);
    }
}

/// Items of mods that are off leave every creative tab.
pub(crate) fn edit_creative_tab(host: &dyn mod_api::Host, event: &mut mod_api::EditCreativeModeTabContentsEvent<'_>) {
    if ALL.iter().all(|a| a.namespace.is_empty() || a.on()) {
        return;
    }
    let Ok(tabs) = host.creative_tabs() else { return };
    let Some(tab) = tabs.tab(&event.tab) else { return };
    for stack in &tab.display_items {
        let id = stack.item().id(host);
        if id.split_once(':').and_then(|(n, _)| owner(ALL, n)).is_some_and(|a| !a.on()) {
            event.edits.push(CreativeTabEdit::Remove { stack: stack.clone() });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};

    fn files(dir: &Path, out: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() { files(&p, out) } else if p.extension().is_some_and(|x| x == "json") { out.push(p) }
        }
    }

    /// A table with a list of `conditions` or `functions` is dropped by the game: the block then drops nothing.
    #[test]
    fn loot_tables_use_the_spelling_of_today() {
        let mut all = Vec::new();
        for e in std::fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("data")).unwrap().flatten() {
            files(&e.path().join("loot_table"), &mut all);
        }
        assert!(all.len() > 500, "{}", all.len());
        for f in all {
            let t = std::fs::read_to_string(&f).unwrap();
            for old in ["\"conditions\"", "\"functions\"", "\"function\"", "block_state_property"] {
                assert!(!t.contains(old), "{}: {old}", f.display());
            }
        }
    }

    #[test]
    fn every_mod_has_a_switch_and_a_name_of_its_own() {
        for (i, a) in ALL.iter().enumerate() {
            assert!(a.switch().is_some(), "no setting addons.{}", a.id);
            assert!(title(a.id).is_some_and(|t| t.len() > 3 && !t.contains(',')), "no name for {}", a.id);
            assert!(title(a.id) != Some("Create"), "{}", a.id);
            assert!(ALL[..i].iter().all(|b| b.id != a.id && (a.namespace.is_empty() || b.namespace != a.namespace)), "{a:?}");
        }
    }

    /// A recipe without the condition would stay when its mod is switched off.
    #[test]
    fn recipes_and_world_generation_ask_for_the_switch() {
        for a in ALL.iter().filter(|a| !a.namespace.is_empty()) {
            let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("data").join(a.namespace);
            for part in ["recipe", "advancement/recipes", "neoforge/biome_modifier", "neoforge/global_loot_modifiers"] {
                let mut all = Vec::new();
                files(&root.join(part), &mut all);
                for f in all {
                    let v: mod_api::serde_json::Value = mod_api::serde_json::from_slice(&std::fs::read(&f).unwrap()).unwrap();
                    let has = v["neoforge:conditions"].as_array().is_some_and(|c| c.iter().any(|c| c["type"] == "physblock:addon" && c["mod"] == a.id));
                    assert!(has, "{} lacks the condition", f.display());
                }
            }
        }
    }

    #[test]
    fn an_unknown_mod_is_an_error() {
        assert!(Loaded.test(&mod_api::serde_json::json!({ "mod": "nothing" })).is_err());
        assert!(Loaded.test(&mod_api::serde_json::json!({})).is_err());
    }

    #[test]
    fn behaviour_alone_owns_no_items() {
        let all = [Addon { id: "a", namespace: "" }, Addon { id: "b", namespace: "bb" }];
        assert_eq!(owner(&all, "bb").map(|a| a.id), Some("b"));
        assert_eq!((owner(&all, ""), owner(&all, "create")), (None, None));
    }
}
