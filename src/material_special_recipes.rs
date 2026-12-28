//! Create 6.0.10-280 (MIT): ToolboxDyeingRecipe, ItemCopyingRecipe, SupportsItemCopying,
//! ListFilterItem, AttributeFilterItem, PackageFilterItem, ClipboardBlockItem, ScheduleItem.
use mod_api::{
    CraftingGrid, CraftingRecipeCodec, CraftingRecipeKind, Host, Identifier, ItemKey, ItemStack,
    Registrar, Tag,
};
use std::collections::HashMap;
use std::sync::{LazyLock, RwLock};

const DYEING: &str = "create:toolbox_dyeing";
const COPYING: &str = "create:item_copying";
static DYE_TAGS: LazyLock<RwLock<HashMap<ItemKey, usize>>> = LazyLock::new(Default::default);

pub(crate) fn rebind_dyes(host: &dyn Host) {
    let t = host.tags();
    let get = |name: &str| {
        Identifier::parse(name)
            .ok()
            .and_then(|id| t.key(&id))
            .and_then(|key| t.items(key))
    };
    let brown = crate::frogport::COLORS
        .iter()
        .position(|c| *c == "brown")
        .unwrap_or(0);
    let mut m = HashMap::new();
    if let Some(all) = get("c:dyes") {
        for &key in all.iter() {
            m.insert(key, brown);
        }
        // Vanilla DyeColor.getColor uses the dye's own color before checking
        // NeoForge color tags; among non-vanilla items it takes the first matching tag.
        for (index, name) in crate::frogport::COLORS.iter().enumerate().rev() {
            if let Some(list) = get(&format!("c:dyes/{name}")) {
                for &key in list.iter() {
                    if let Some(color) = m.get_mut(&key) {
                        *color = index;
                    }
                }
            }
        }
        for (index, name) in crate::frogport::COLORS.iter().enumerate() {
            if let Ok(id) = Identifier::parse(&format!("minecraft:{name}_dye"))
                && let Some(key) = host.item_key(&id)
                && let Some(color) = m.get_mut(&key)
            {
                *color = index;
            }
        }
    }
    *DYE_TAGS.write().unwrap_or_else(|e| e.into_inner()) = m;
}

pub(crate) fn register(r: &mut dyn Registrar) {
    let boxes = crate::frogport::COLORS.map(|color| r.item_key(&format!("create:{color}_toolbox")));
    r.register_crafting_recipe_serializer(DYEING, Dye { boxes });
    // `PortableEngineDyeingRecipe` (Create Simulated, MIT): the same rule for engines.
    let engines = crate::frogport::COLORS.map(|color| r.item_key(&format!("simulated:{color}_portable_engine")));
    r.register_crafting_recipe_serializer("simulated:portable_engine_dyeing", Dye { boxes: engines });
    let items = [
        r.item_key(crate::filters::FILTER),
        r.item_key(crate::filters::ATTRIBUTE_FILTER),
        r.item_key(crate::filters::PACKAGE_FILTER),
        r.item_key(crate::clipboard::ID),
        r.item_key("create:schedule"),
    ];
    r.register_crafting_recipe_serializer(COPYING, CopyItem(items));
}

fn decode(json: &str) -> Result<bool, String> {
    let parsed: mod_api::serde_json::Value =
        mod_api::serde_json::from_str(json).map_err(|e| e.to_string())?;
    if parsed.get("category").and_then(|v| v.as_str()) == Some("misc") {
        Ok(true)
    } else {
        Err("Create special recipe expected category misc".into())
    }
}

struct Dye {
    boxes: [ItemKey; 16],
}
impl Dye {
    fn check(&self, grid: &CraftingGrid) -> Option<(ItemKey, ItemStack)> {
        if grid.width.checked_mul(grid.height)? < 2 {
            return None;
        }
        let mut source = None;
        let mut color = None;
        for stack in grid.cells.iter().flatten() {
            let item = stack.item();
            if self.boxes.contains(&item) {
                if source.is_some() {
                    return None;
                }
                source = Some(stack);
            } else {
                if color.is_some() {
                    return None;
                }
                let c = DYE_TAGS
                    .read()
                    .unwrap_or_else(|e| e.into_inner())
                    .get(&item)
                    .copied()?;
                color = Some(c);
            }
        }
        Some((self.boxes[color?], source?.clone()))
    }
}
impl CraftingRecipeKind for Dye {
    type Value = bool;
    fn codec(&self) -> Option<CraftingRecipeCodec<bool>> {
        Some(CraftingRecipeCodec::wire())
    }
    fn decode(&self, json: &str) -> Result<bool, String> {
        decode(json)
    }
    fn write(&self, _: &bool) -> Result<String, String> {
        Ok(r#"{"category":"misc"}"#.into())
    }
    fn matches(&self, _: &bool, grid: CraftingGrid) -> bool {
        self.check(&grid).is_some()
    }
    fn assemble(&self, _: &bool, grid: CraftingGrid) -> Option<ItemStack> {
        let (key, source) = self.check(&grid)?;
        let mut out = ItemStack::of(key);
        if let Some(data) = source.components() {
            out.apply_components(data.as_nbt()).ok()?;
        }
        Some(out)
    }
}

struct CopyItem([ItemKey; 5]);
fn has_data(kind: usize, item: &ItemStack) -> bool {
    let primary = match kind {
        0 => "create:filter_items",
        1 => "create:attribute_filter_matched_attributes",
        2 => crate::package::ADDRESS,
        3 => crate::clipboard::CONTENT,
        4 => "create:train_schedule",
        _ => return false,
    };
    if crate::package::own(item, primary).is_some() {
        return true;
    }
    // Filters in this port keep the two relevant components in their native
    // custom-data wrapper. Toggling respect/blacklist alone is not content.
    let key = match kind {
        0 => "Items",
        1 => "MatchedAttributes",
        _ => return false,
    };
    let Some(Tag::Compound(custom)) = crate::package::own(item, "minecraft:custom_data") else {
        return false;
    };
    let Some(Tag::Compound(data)) = custom.get(&"create_filter".into()) else {
        return false;
    };
    data.get(&key.into()).is_some()
}
impl CopyItem {
    fn check(&self, grid: &CraftingGrid) -> Option<(ItemStack, u32)> {
        if grid.width < 2 || grid.height < 2 {
            return None;
        }
        let mut stacks = grid.cells.iter().flatten();
        let first = stacks.next()?;
        let key = first.item();
        let kind = self.0.iter().position(|&i| i == key)?;
        let mut original = None;
        let mut count = 0;
        for i in std::iter::once(first).chain(stacks) {
            if i.item() != key {
                return None;
            }
            if has_data(kind, i) {
                if original.is_some() {
                    return None;
                }
                original = Some(i);
            }
            count += 1;
        }
        if count < 2 {
            return None;
        }
        Some((original?.clone(), count))
    }
}
impl CraftingRecipeKind for CopyItem {
    type Value = bool;
    fn codec(&self) -> Option<CraftingRecipeCodec<bool>> {
        Some(CraftingRecipeCodec::wire())
    }
    fn decode(&self, json: &str) -> Result<bool, String> {
        decode(json)
    }
    fn write(&self, _: &bool) -> Result<String, String> {
        Ok(r#"{"category":"misc"}"#.into())
    }
    fn matches(&self, _: &bool, grid: CraftingGrid) -> bool {
        self.check(&grid).is_some()
    }
    fn assemble(&self, _: &bool, grid: CraftingGrid) -> Option<ItemStack> {
        let (mut result, count) = self.check(&grid)?;
        result.set_count(count).ok()?;
        crate::package::set_component(&mut result, "minecraft:enchantments", None);
        crate::package::set_component(&mut result, "minecraft:stored_enchantments", None);
        Some(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mod_api::testing::FakeHost;
    fn fake() -> FakeHost {
        let mut host = FakeHost::new();
        let ids = crate::frogport::COLORS
            .iter()
            .flat_map(|c| [format!("create:{c}_toolbox"), format!("minecraft:{c}_dye")])
            .chain(
                [
                    "create:filter",
                    "create:attribute_filter",
                    "create:package_filter",
                    "create:clipboard",
                    "create:schedule",
                    "minecraft:stick",
                ]
                .map(str::to_owned),
            );
        host.registries
            .resolve_items(ids.map(|s| Identifier::parse(&s).unwrap()))
            .unwrap();
        host
    }
    fn key(host: &dyn Host, id: &str) -> ItemKey {
        host.item_key(&Identifier::parse(id).unwrap()).unwrap()
    }
    fn stack(host: &dyn Host, id: &str) -> ItemStack {
        ItemStack::of(key(host, id))
    }
    fn grid(items: Vec<ItemStack>) -> CraftingGrid {
        let mut cells: Vec<_> = items.into_iter().map(Some).collect();
        cells.resize(4, None);
        CraftingGrid::new(2, 2, cells).unwrap()
    }
    #[test]
    fn toolbox_dye_is_shapeless_preserves_exact_patch_and_yields_one() {
        let h = fake();
        let recipe = Dye {
            boxes: crate::frogport::COLORS.map(|n| key(&h, &format!("create:{n}_toolbox"))),
        };
        let red = stack(&h, "minecraft:red_dye");
        let red_index = crate::frogport::COLORS
            .iter()
            .position(|c| *c == "red")
            .unwrap();
        DYE_TAGS.write().unwrap().insert(red.item(), red_index);
        let mut original = stack(&h, "create:brown_toolbox");
        let payload = Tag::compound([
            ("Items", Tag::List(Vec::<Tag>::new().into())),
            ("Seed", Tag::Int(42)),
        ]);
        crate::package::set_component(
            &mut original,
            "minecraft:block_entity_data",
            Some(payload.clone()),
        );
        let new = recipe
            .assemble(
                &true,
                grid(vec![stack(&h, "minecraft:red_dye"), original.clone()]),
            )
            .unwrap();
        assert_eq!(new.item(), key(&h, "create:red_toolbox"));
        assert_eq!(new.count(), 1);
        assert_eq!(
            crate::package::own(&new, "minecraft:block_entity_data"),
            Some(payload)
        );
        assert!(!recipe.matches(
            &true,
            grid(vec![original.clone(), original.clone(), red.clone()])
        ));
        assert!(!recipe.matches(
            &true,
            grid(vec![original.clone(), stack(&h, "minecraft:blue_dye")])
        ));
        DYE_TAGS.write().unwrap().remove(&red.item());
        assert!(!recipe.matches(&true, grid(vec![original, red])));
    }
    #[test]
    fn copy_has_one_same_kind_source_and_counts_slots_not_stack_sizes() {
        let h = fake();
        let r = CopyItem(
            [
                "create:filter",
                "create:attribute_filter",
                "create:package_filter",
                "create:clipboard",
                "create:schedule",
            ]
            .map(|id| key(&h, id)),
        );
        let mut note = stack(&h, "create:clipboard");
        let content = Tag::compound([("Example", Tag::Int(1))]);
        crate::package::set_component(&mut note, crate::clipboard::CONTENT, Some(content.clone()));
        crate::package::set_component(
            &mut note,
            "minecraft:enchantments",
            Some(Tag::compound([("minecraft:unbreaking", Tag::Int(1))])),
        );
        let mut blank = stack(&h, "create:clipboard");
        blank.set_count(8).unwrap();
        let got = r
            .assemble(&true, grid(vec![blank.clone(), note.clone()]))
            .unwrap();
        assert_eq!(got.count(), 2);
        assert_eq!(
            crate::package::own(&got, crate::clipboard::CONTENT),
            Some(content)
        );
        assert!(crate::package::own(&got, "minecraft:enchantments").is_none());
        assert!(!r.matches(&true, grid(vec![blank.clone(), blank])));
        assert!(!r.matches(&true, grid(vec![note.clone(), note.clone()])));
        assert!(!r.matches(&true, grid(vec![note, stack(&h, "create:schedule")])));
    }
}
