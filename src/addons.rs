//! Optional built-in integrations (currently JEI recipe viewer).
//! External addons (Crafts & Additions, Deco, Design n' Decor, Falling Trees, Farmer's Delight,
//! Loconautics) live in separate repos connecting via `physblock::api`.

use crate::cfg::{Bool, addon_switch};
use mod_api::{ConditionError, CreativeTabEdit, Identifier, LoadCondition};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Addon {
    /// Its name in the settings and in load conditions.
    pub id: &'static str,
    /// The namespace of its blocks, items and data; empty for one that only adds behaviour.
    pub namespace: &'static str,
}

pub(crate) const ALL: &[Addon] = &[crate::viewer::ADDON];

pub(crate) fn register(_r: &mut dyn mod_api::Registrar) {}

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

/// Whether the settings under `group` belong to the mod `id`.
pub(crate) fn settings_of(id: &str, group: &str) -> bool {
    id.replace('_', "").eq_ignore_ascii_case(&group.replace('_', ""))
}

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

pub(crate) fn register_load_conditions(event: &mut mod_api::RegisterLoadConditionsEvent<'_>) {
    let id = Identifier::parse("physblock:addon").unwrap();
    if let Err(e) = event.conditions.register(id, Loaded) {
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

    #[test]
    fn loot_tables_use_the_spelling_of_today() {
        let mut all = Vec::new();
        for e in std::fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("data")).unwrap().flatten() {
            files(&e.path().join("loot_table"), &mut all);
        }
        assert!(all.len() > 200, "{}", all.len());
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
