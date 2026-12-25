//! Create 6.0.10 (MIT), PotionMixingRecipes: live brewing ingredients become
//! heated mixer recipes with 1000 mB in and out. No duplicate stand recipes.
use super::{FluidIng, FluidMatch, Rec, TANK, ingredient};
use crate::material_potions::{self, Kind};
use mod_api::serde_json::{Value, json};
use mod_api::{Host, Recipe, ServerHost};

const BREWING: &str = "minecraft:brewing";
const CONTENT: &str = "minecraft:potion_contents";
const BOTTLES: &[&str] = &[
    "minecraft:potion",
    "minecraft:splash_potion",
    "minecraft:lingering_potion",
];

fn names(v: &Value, accepts: impl Fn(&str) -> bool) -> Option<Vec<&str>> {
    let items = v
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(std::slice::from_ref(v));
    if !(1..=256).contains(&items.len()) {
        return None;
    }
    items
        .iter()
        .map(|i| i.as_str().filter(|i| accepts(i)))
        .collect()
}

fn fields(value: &Value, keys: &[&str]) -> Option<()> {
    value
        .as_object()?
        .keys()
        .all(|key| keys.contains(&key.as_str()))
        .then_some(())
}

struct Raw<'a> {
    input_bottles: Vec<&'a str>,
    input_potions: Vec<&'a str>,
    reagent: &'a Value,
    output: &'a Value,
}

fn raw(recipe: &Recipe) -> Option<Raw<'_>> {
    let path = recipe.id.split_once(':')?.1.strip_prefix("brewing/")?;
    if path.is_empty() || path.contains('/') || recipe.kind != BREWING {
        return None;
    }
    let j = &recipe.json;
    fields(
        j,
        &["type", "input", "output", "reagent", "neoforge:conditions"],
    )?;
    if j.get("type")?.as_str()? != BREWING {
        return None;
    }

    let input = j.get("input")?;
    fields(input, &["item", "potion_contents"])?;
    let input_bottles = names(input.get("item")?, |i| BOTTLES.contains(&i))?;
    let contents = input.get("potion_contents")?;
    fields(contents, &["potions"])?;
    let input_potions = names(contents.get("potions")?, |id| {
        mod_api::Identifier::parse_namespaced(id).is_some()
    })?;
    if input_bottles.len().checked_mul(input_potions.len())? > 256 {
        return None;
    }

    let reagent = j.get("reagent")?;
    fields(reagent, &["item"])?;
    let reagent = reagent.get("item")?;
    names(reagent, |id| {
        mod_api::Identifier::parse_namespaced(id.strip_prefix('#').unwrap_or(id)).is_some()
    })?;

    let output = j.get("output")?;
    fields(output, &["id", "count", "components"])?;
    if !BOTTLES.contains(&output.get("id")?.as_str()?) {
        return None;
    }
    let output_components = output.get("components")?;
    fields(output_components, &[CONTENT])?;
    let potion = output_components.get(CONTENT)?.get("potion")?.as_str()?;
    mod_api::Identifier::parse_namespaced(potion)?;
    // This is the stand's actual output representation. Refuse unknown or
    // unrepresentable predicates and outputs rather than discarding a field.
    fields(output_components.get(CONTENT)?, &["potion"])?;
    Some(Raw {
        input_bottles,
        input_potions,
        reagent,
        output,
    })
}

fn fluid_of(host: &dyn Host, item: &Value) -> Option<Kind> {
    let bottle = host.recipe_result(&item.to_string()).ok()??;
    if bottle.count() != 1 {
        return None;
    }
    if crate::package::own(&bottle, CONTENT).is_none() {
        return None;
    }
    material_potions::from_item(host, &bottle)
}

fn recipe(host: &dyn ServerHost, r: &Recipe) -> Option<Rec> {
    let raw = raw(r)?;
    let mut inputs = Vec::new();
    for bottle in raw.input_bottles {
        for &potion in &raw.input_potions {
            let kind = fluid_of(
                host,
                &json!({
                    "id": bottle,
                    "components": { (CONTENT): { "potion": potion } },
                }),
            )?;
            if !inputs.iter().any(|k: &Kind| k.compatible(host, &kind)) {
                inputs.push(kind);
            }
        }
    }
    let reagent = ingredient(host, &raw.reagent.to_string())?;
    let output = fluid_of(host, raw.output)?;
    Some(Rec {
        ings: vec![reagent],
        out: Vec::new(),
        time: 0,
        heat: 1,
        fluids: vec![FluidIng {
            m: FluidMatch::Exact(inputs),
            amount: TANK,
        }],
        fluid_out: vec![(output, TANK)],
    })
}

pub(super) fn recipes(host: &dyn ServerHost) -> Vec<Rec> {
    let snapshot = host.recipes_of_type(BREWING);
    let mut sorted = snapshot.iter().collect::<Vec<_>>();
    sorted.sort_by(|a, b| a.id.cmp(&b.id));
    sorted.into_iter().filter_map(|r| recipe(host, r)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example() -> Recipe {
        // Two of the exact types present in Horizon's merged brewing table.
        Recipe::new("minecraft:brewing/potion_water_nether_wart", BREWING, json!({
            "type": "minecraft:brewing",
            "input": { "item": "minecraft:potion", "potion_contents": { "potions": "minecraft:water" } },
            "output": { "id": "minecraft:potion", "components": {
                "minecraft:potion_contents": { "potion": "minecraft:awkward" }
            } },
            "reagent": { "item": "minecraft:nether_wart" },
        }).into())
    }

    #[test]
    fn exact_positive_and_unsupported_brewing_predicates_have_separate_outcomes() {
        let recipe = example();
        let route = raw(&recipe).unwrap();
        assert_eq!(route.input_bottles, ["minecraft:potion"]);
        assert_eq!(route.input_potions, ["minecraft:water"]);
        assert_eq!(route.reagent, "minecraft:nether_wart");
        assert_eq!(
            route.output["components"][CONTENT]["potion"],
            "minecraft:awkward"
        );
        let mut bad = example();
        std::sync::Arc::make_mut(&mut bad.json)["input"]["potion_contents"]["opaque"] = json!(true);
        assert!(raw(&bad).is_none());
        let mut bad = example();
        std::sync::Arc::make_mut(&mut bad.json)["output"]["components"]["minecraft:custom_data"] =
            json!({"Key": 1});
        assert!(raw(&bad).is_none());
    }
    fn fluid(name: &str, container: &str) -> Kind {
        use mod_api::Tag;
        let c = Tag::compound([
            (
                CONTENT,
                Tag::compound([("potion", Tag::String(name.into()))]),
            ),
            (material_potions::BOTTLE, Tag::String(container.into())),
        ]);
        Kind::from_tag(material_potions::POTION.into(), Some(&c)).unwrap()
    }

    #[test]
    fn brewing_debit_and_credit_are_atomic_and_never_merge_component_variants() {
        use super::super::{Basin, Outlet, basin_apply, fill};
        let host = mod_api::testing::FakeHost::new();
        let awkward = fluid("minecraft:awkward", "regular");
        let splash = fluid("minecraft:awkward", "splash");
        let speed = fluid("minecraft:swiftness", "regular");
        let recipe = Rec {
            ings: Vec::new(),
            out: Vec::new(),
            time: 0,
            heat: 1,
            fluids: vec![FluidIng {
                m: FluidMatch::Exact(vec![awkward.clone()]),
                amount: TANK,
            }],
            fluid_out: vec![(speed.clone(), TANK)],
        };
        let mut b = Basin {
            heat: 3,
            ..Basin::fresh()
        };
        assert_eq!(fill(&host, &mut b.tanks[..2], &awkward, 500, false), 500);
        assert_eq!(fill(&host, &mut b.tanks[..2], &splash, 500, false), 500);
        let before = b.tanks.clone();
        assert!(!basin_apply(&host, &mut b, &recipe, Outlet::default(), true));
        assert_eq!(b.tanks, before);
        assert_eq!(fill(&host, &mut b.tanks[..2], &awkward, 500, false), 500);
        b.tanks[2] = Some((splash.clone(), TANK));
        b.tanks[3] = Some((speed.clone(), TANK));
        let before_full = b.tanks.clone();
        assert!(!basin_apply(&host, &mut b, &recipe, Outlet::default(), true));
        assert_eq!(b.tanks, before_full);
        b.tanks[3] = None;
        let before_sim = b.tanks.clone();
        assert!(basin_apply(&host, &mut b, &recipe, Outlet::default(), false));
        assert_eq!(b.tanks, before_sim);
        assert!(basin_apply(&host, &mut b, &recipe, Outlet::default(), true));
        assert_eq!(
            b.tanks,
            [
                None,
                Some((splash.clone(), 500)),
                Some((splash, TANK)),
                Some((speed, TANK))
            ]
        );
    }

    #[test]
    fn tandem_tank_save_is_lossless_and_still_loads_the_legacy_format() {
        use super::super::{tank_load, tank_tag};
        use mod_api::Tag;
        let named = fluid("minecraft:healing", "lingering");
        assert_eq!(tank_load(&tank_tag(&named, 999)), Some((named, 999)));
        let legacy = Tag::compound([
            ("F", Tag::String("minecraft:water".into())),
            ("A", Tag::Int(250)),
        ]);
        assert_eq!(
            tank_load(&legacy),
            Some((Kind::plain("minecraft:water"), 250))
        );
    }
}
