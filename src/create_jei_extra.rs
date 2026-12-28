//! Original Create 6.0.10 (MIT): CreateJEI, SequencedAssemblyCategory,
//! MechanicalCraftingCategory. JEI 0.6.2 can show only Chance add-on
//! cards. Keep actual search slots and describe an ordered sequence or
//! a shaped pattern; never pass a flattened array as a crafting grid.

use mod_api::{Host, Ingredient, ItemStack, Recipe};

#[cfg(all(feature = "jei", feature = "jei"))]
#[path = "jei/sequence_panel.rs"]
mod sequence_panel;

use crate::{
    crafter::{MechanicalRecipe, RECIPE_KIND},
    materials::{
        SEQUENCED_ASSEMBLY,
        assembly::{self, DisplayStep},
    },
};

// The installed JEI takes at most 64 alternatives per slot. At narrow
// widths its Chance card lays out one row; five 18 px slots fit in 104 px.
const MAX_ALTERNATIVES: usize = 64;
const MAX_INPUTS: usize = 5;
const MAX_STEP_LINES: usize = 5;
const MAX_PATTERN_ROWS: usize = 5;

struct Outcome {
    id: String,
    count: u32,
    chance: f32,
    weight: Option<(f32, f32)>,
    intermediate: Option<String>,
}

struct Card {
    inputs: Vec<Vec<String>>,
    outcomes: Vec<Outcome>,
    notes: Vec<String>,
}

fn plain_input(i: &Ingredient) -> Option<Vec<String>> {
    (!i.order.is_empty()
        && i.order.len() <= MAX_ALTERNATIVES
        && i.custom.is_none()
        && i.children.is_none()
        && i.rule.is_none()
        && i.display.is_none())
    .then(|| i.order.clone())
}

fn plain_output(h: &dyn Host, s: &ItemStack) -> Option<(String, u32)> {
    let id = s.item().id(h);
    (s.count() != 0
        && id != "minecraft:air"
        && !id.is_empty()
        && s.components().is_none()
        && s.damage_component().is_none())
    .then_some((id, s.count()))
}

fn tr<'a>(ru: bool, en: &'a str, ru_text: &'a str) -> &'a str {
    if ru { ru_text } else { en }
}

fn assemble(h: &dyn Host, raw: &Recipe, ru: bool) -> Option<Card> {
    let r = assembly::display_recipe(h, raw)?;
    if r.steps.len() > MAX_STEP_LINES {
        return None;
    }
    // An intermediate is not a separate consumable or a completed result.
    // Use its name in the description, not a plain JEI input/output slot.
    let (intermediate, _) = plain_output(h, &r.intermediate)?;
    let mut inputs = vec![plain_input(&r.start)?];
    let mut notes = vec![tr(ru, "Slot 1: starting item", "Ячейка №1: основа").to_owned()];
    for (i, step) in r.steps.into_iter().enumerate() {
        let instruction = match step {
            DisplayStep::Deploy(ing) => {
                inputs.push(plain_input(&ing)?);
                // JEI wraps at 168 GUI px: repeating the full word for
                // "slot" after the official machine name splits every step.
                let caption = tr(ru, "Deployer adds slot ", "Автономный активатор: №");
                format!("{caption}{}", inputs.len())
            }
            DisplayStep::Fill(fluid, amount) => {
                let spout = tr(ru, "Spout", "Дозатор");
                let unit = tr(ru, "mB", "мБ");
                format!("{spout}: {amount} {unit} {fluid}")
            }
            DisplayStep::Press => tr(ru, "Mechanical press", "Механический пресс").to_owned(),
            DisplayStep::Cut => tr(ru, "Mechanical saw", "Механическая пила").to_owned(),
        };
        notes.push(format!("{}. {instruction}", i + 1));
    }
    if inputs.len() > MAX_INPUTS {
        return None;
    }
    if r.loops != 1 {
        let label = tr(ru, "Repeat the full sequence", "Повторить весь цикл");
        notes.push(format!("{label}: {}×", r.loops));
    }
    let weighted = r.pool.len() != 1;
    if weighted {
        notes.push(tr(ru, "One weighted result", "Один результат по весам").to_owned());
    }
    let outcomes = r
        .pool
        .iter()
        .map(|(stack, weight)| {
            let (id, count) = plain_output(h, stack)?;
            let chance = *weight / r.total_weight;
            if !(0.0 < chance && chance <= 1.0) {
                return None;
            }
            Some(Outcome {
                id,
                count,
                chance,
                weight: weighted.then_some((*weight, r.total_weight)),
                intermediate: Some(intermediate.clone()),
            })
        })
        .collect::<Option<Vec<_>>>()?;
    Some(Card {
        inputs,
        outcomes,
        notes,
    })
}

fn mechanical(h: &dyn Host, raw: &Recipe, ru: bool) -> Option<Card> {
    let r = MechanicalRecipe::parse(h, raw)?;
    if r.pattern.len() > MAX_PATTERN_ROWS || r.keys.len() > MAX_INPUTS {
        return None;
    }
    let mut keys = r.keys.iter().collect::<Vec<_>>();
    keys.sort_unstable_by_key(|p| *p.0);
    if !keys
        .iter()
        .all(|(symbol, _)| symbol.is_ascii_alphanumeric())
    {
        return None;
    }
    let inputs = keys
        .iter()
        .map(|(_, ing)| plain_input(ing))
        .collect::<Option<Vec<_>>>()?;

    let (id, count) = plain_output(h, &r.output(h)?)?;
    let w = r.pattern[0].len();
    let n = r.pattern.len();
    let mirror = match r.mirror {
        true => tr(ru, "mirror allowed", "зеркально можно"),
        false => tr(ru, "no mirror", "без зеркала"),
    };
    let gap = tr(ru, "· blank", "· пусто");
    let mut notes = vec![format!("{w}×{n}; {gap}; {mirror}")];
    // The installed viewer wraps text; visible empty cells survive the
    // wrapping (plain whitespace would be collapsed). Keep one line per row.
    for row in r.pattern {
        notes.push(
            row.iter()
                .map(|c| match c {
                    b' ' => '·',
                    symbol => char::from(*symbol),
                })
                .collect::<String>(),
        );
    }
    let symbols = keys
        .iter()
        .map(|p| char::from(*p.0).to_string())
        .collect::<Vec<_>>()
        .join(", ");
    let legend = tr(ru, "Key (icons left to right)", "Ключ (иконки слева)");
    notes.push(format!("{legend}: {symbols}"));
    Some(Card {
        inputs,
        outcomes: vec![Outcome {
            id,
            count,
            chance: 1.0,
            weight: None,
            intermediate: None,
        }],
        notes,
    })
}

fn describe(h: &dyn Host, raw: &Recipe, ru: bool) -> Option<Card> {
    match raw.kind.as_str() {
        SEQUENCED_ASSEMBLY => assemble(h, raw, ru),
        RECIPE_KIND => mechanical(h, raw, ru),
        _ => None,
    }
}

#[cfg(feature = "jei")]
fn viewer_card(card: Card, ru: bool) -> jei::ChanceRecipe {
    jei::ChanceRecipe {
        inputs: card
            .inputs
            .into_iter()
            .map(|slot| slot.iter().map(|id| jei::Stack::item(id)).collect())
            .collect(),
        outputs: card
            .outcomes
            .into_iter()
            .map(|out| {
                let mut stack = jei::Stack::item(&out.id);
                stack.count = out.count;
                let mut chance = jei::Chance::new(stack, out.chance);
                // A single weighted selection returns the whole stack, not an
                // independent trial per item as in crushing/milling.
                chance.min = out.count;
                chance.max = out.count;
                if let Some((w, total)) = out.weight {
                    let label = tr(ru, "Weight", "Вес");
                    chance.notes.push(format!("{label}: {w} / {total}"));
                }
                // Keep the real intermediate ID in the tooltip, not a
                // component-less clickable stack masquerading as progress.
                if let Some(id) = out.intermediate {
                    let label = tr(ru, "Intermediate", "Промежуточный предмет");
                    chance.notes.push(format!("{label}: {id}"));
                }
                chance
            })
            .collect(),
        notes: card.notes,
    }
}

#[cfg(feature = "jei")]
pub(super) fn into_jei(h: &dyn mod_api::ClientHost, raw: &Recipe) -> Option<jei::ChanceRecipe> {
    let ru = super::cards::language(h);
    Some(viewer_card(describe(h, raw, ru)?, ru))
}

#[cfg(all(feature = "jei", feature = "jei"))]
pub(super) fn into_panel_recipe(
    h: &dyn mod_api::ClientHost,
    raw: &Recipe,
) -> Option<jei::custom_panel::PanelRecipe> {
    Some(jei::custom_panel::PanelRecipe {
        recipe: into_jei(h, raw)?,
        panel: sequence_panel::make(h, raw),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use mod_api::{
        Backend, BackendRef, FluidKey, Identifier, IngredientKeysError, ItemKey, RecipeJsonError,
        prelude::{BlockStatesHost, ItemsHost, KeysBackend, RecipesBackend, RecipesHost},
        serde_json::Value,
        testing::FakeHost,
    };
    use std::sync::Arc;

    const TRACK: &str = include_str!("../data/create/recipe/sequenced_assembly/track.json");
    const PRECISION: &str =
        include_str!("../data/create/recipe/sequenced_assembly/precision_mechanism.json");
    const STURDY: &str = include_str!("../data/create/recipe/sequenced_assembly/sturdy_sheet.json");
    const WHEEL: &str =
        include_str!("../data/create/recipe/mechanical_crafting/crushing_wheel.json");
    const GRIP: &str = include_str!("../data/create/recipe/mechanical_crafting/extendo_grip.json");
    const POTATO: &str =
        include_str!("../data/create/recipe/mechanical_crafting/potato_cannon.json");

    struct TestHost(FakeHost);
    impl Host for TestHost {
        fn backend(&self) -> Option<BackendRef<'_>> {
            Some(mod_api::__private::parts_installation::backend_ref(self))
        }
    }
    impl Backend for TestHost {}
    mod_api::impl_host_areas!(TestHost, except(recipes, items, block_states));
    mod_api::impl_backend_areas!(TestHost, except(recipes, keys));

    impl ItemsHost for TestHost {
        fn item_key(&self, id: &Identifier) -> Option<ItemKey> {
            self.0.item_key(id)
        }
    }
    impl BlockStatesHost for TestHost {
        fn fluid_key(&self, id: &str) -> Option<FluidKey> {
            self.0.fluid_key(id)
        }
    }
    impl KeysBackend for TestHost {
        fn item_key_id(&self, key: ItemKey) -> String {
            key.id(&self.0)
        }
    }
    impl RecipesBackend for TestHost {
        fn recipe_ingredient_item_keys(
            &self,
            i: &Ingredient,
        ) -> Result<Arc<[ItemKey]>, IngredientKeysError> {
            Ok(i.order
                .iter()
                .filter_map(|id| self.item_key(&Identifier::parse(id).unwrap()))
                .collect())
        }
    }
    impl RecipesHost for TestHost {
        fn recipes_of_type(&self, _: &str) -> Arc<[Recipe]> {
            Arc::default()
        }
        fn recipe_result(&self, json: &str) -> Result<Option<ItemStack>, RecipeJsonError> {
            let v: Value =
                mod_api::serde_json::from_str(json).map_err(|_| RecipeJsonError::InvalidJson)?;
            let mut stack = crate::sawing::stack_of(
                self,
                v["id"].as_str().unwrap_or_default(),
                v["count"].as_u64().unwrap_or(1) as u32,
            );
            if v.get("components").is_some()
                && let Some(s) = &mut stack
            {
                s.apply_components(
                    &[(
                        "minecraft:custom_name".into(),
                        mod_api::Tag::String("Not plain".into()),
                    )]
                    .into_iter()
                    .collect(),
                )
                .unwrap();
            }
            Ok(stack)
        }
        fn recipe_ingredient(&self, json: &str) -> Result<Option<Ingredient>, RecipeJsonError> {
            let v: Value =
                mod_api::serde_json::from_str(json).map_err(|_| RecipeJsonError::InvalidJson)?;
            let members = v
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or(std::slice::from_ref(&v));
            let Some(list) = members
                .iter()
                .map(|m| {
                    Some(match m.as_str()? {
                        "#create:sleepers" => vec![
                            "minecraft:stone_slab",
                            "minecraft:smooth_stone_slab",
                            "minecraft:andesite_slab",
                        ],
                        "#c:nuggets/iron" => vec!["minecraft:iron_nugget"],
                        "#c:nuggets/zinc" => vec!["create:zinc_nugget"],
                        "#c:plates/gold" => vec!["create:golden_sheet"],
                        "#c:dusts/obsidian" => vec!["create:powdered_obsidian"],
                        "#minecraft:planks" => {
                            vec!["minecraft:oak_planks", "minecraft:spruce_planks"]
                        }
                        "#c:stones" => vec!["minecraft:stone"],
                        "#c:ingots/brass" => vec!["create:brass_ingot"],
                        "#c:rods/wooden" => vec!["minecraft:stick"],
                        "#c:ingots/copper" => vec!["minecraft:copper_ingot"],
                        m => vec![m],
                    })
                })
                .collect::<Option<Vec<_>>>()
            else {
                return Ok(None);
            };
            Ok(Some(Ingredient::of(
                list.into_iter().flatten().map(str::to_owned).collect(),
            )))
        }
    }

    fn fixture() -> TestHost {
        let mut h = FakeHost::new();
        h.registries
            .resolve_items(
                [
                    "create:incomplete_track",
                    "create:track",
                    "create:zinc_nugget",
                    "minecraft:iron_nugget",
                    "minecraft:stone_slab",
                    "minecraft:smooth_stone_slab",
                    "minecraft:andesite_slab",
                    "create:incomplete_precision_mechanism",
                    "create:precision_mechanism",
                    "create:golden_sheet",
                    "create:andesite_alloy",
                    "create:cogwheel",
                    "create:large_cogwheel",
                    "minecraft:gold_nugget",
                    "create:shaft",
                    "create:crushed_raw_gold",
                    "minecraft:iron_ingot",
                    "minecraft:clock",
                    "create:unprocessed_obsidian_sheet",
                    "create:powdered_obsidian",
                    "create:sturdy_sheet",
                    "create:crushing_wheel",
                    "create:extendo_grip",
                    "create:potato_cannon",
                    "create:brass_hand",
                    "create:fluid_pipe",
                    "create:brass_ingot",
                    "minecraft:stick",
                    "minecraft:stone",
                    "minecraft:oak_planks",
                    "minecraft:spruce_planks",
                    "minecraft:copper_ingot",
                ]
                .map(|id| Identifier::parse(id).unwrap()),
            )
            .unwrap();
        h.registries.resolve_fluids(["minecraft:lava"]).unwrap();
        TestHost(h)
    }

    fn read(text: &str) -> Recipe {
        let data: Value = mod_api::serde_json::from_str(text).unwrap();
        Recipe::new(
            "create:jei_test",
            data["type"].as_str().unwrap().to_owned(),
            Arc::new(data),
        )
    }

    #[test]
    fn rails_keep_two_identical_deploying_steps_as_two_independent_slots() {
        let card = describe(&fixture(), &read(TRACK), false).unwrap();
        assert_eq!(
            card.notes,
            [
                "Slot 1: starting item",
                "1. Deployer adds slot 2",
                "2. Deployer adds slot 3",
                "3. Mechanical press"
            ]
        );
        assert_eq!(
            card.inputs[0],
            [
                "minecraft:stone_slab",
                "minecraft:smooth_stone_slab",
                "minecraft:andesite_slab"
            ]
        );
        assert_eq!(
            card.inputs[1],
            ["minecraft:iron_nugget", "create:zinc_nugget"]
        );
        assert_eq!(card.inputs[1], card.inputs[2]);
        assert_eq!(card.outcomes.len(), 1);
        assert_eq!(card.outcomes[0].id, "create:track");
        assert_eq!(card.outcomes[0].chance, 1.0);
    }

    #[test]
    fn weighted_precision_keeps_order_repetitions_and_the_entire_single_roll_pool() {
        let card = describe(&fixture(), &read(PRECISION), false).unwrap();
        assert_eq!(
            card.inputs,
            [
                vec!["create:golden_sheet"],
                vec!["create:cogwheel"],
                vec!["create:large_cogwheel"],
                vec!["minecraft:iron_nugget"]
            ]
        );
        assert_eq!(
            card.notes[1..],
            [
                "1. Deployer adds slot 2",
                "2. Deployer adds slot 3",
                "3. Deployer adds slot 4",
                "Repeat the full sequence: 5×",
                "One weighted result"
            ]
        );
        assert_eq!(card.outcomes.len(), 9);
        assert_eq!(card.outcomes[0].id, "create:precision_mechanism");
        assert_eq!(card.outcomes[0].chance, 0.8);
        assert_eq!(
            card.outcomes
                .iter()
                .map(|o| o.weight.unwrap())
                .collect::<Vec<_>>(),
            [120., 8., 8., 5., 3., 2., 2., 1., 1.].map(|w| (w, 150.))
        );
        assert!((card.outcomes.iter().map(|o| o.chance).sum::<f32>() - 1.).abs() < 1e-6);
        assert!(card.outcomes.iter().all(|o| o.intermediate.as_deref() == Some("create:incomplete_precision_mechanism")));
    }

    #[test]
    fn sturdy_sheet_has_a_fluid_amount_and_two_distinct_presses_without_fake_bucket() {
        let card = describe(&fixture(), &read(STURDY), true).unwrap();
        assert_eq!(card.inputs, [vec!["create:powdered_obsidian"]]);
        assert_eq!(
            card.notes[1..],
            [
                "1. Дозатор: 500 мБ minecraft:lava",
                "2. Механический пресс",
                "3. Механический пресс"
            ]
        );
        assert_eq!(card.outcomes[0].id, "create:sturdy_sheet");
    }

    #[test]
    fn the_three_original_crafter_cards_keep_holes_counts_and_mirroring() {
        let h = fixture();
        let wheel = describe(&h, &read(WHEEL), false).unwrap();
        assert_eq!(
            wheel.notes,
            [
                "5×5; · blank; no mirror",
                "·AAA·",
                "AAPAA",
                "APSPA",
                "AAPAA",
                "·AAA·",
                "Key (icons left to right): A, P, S"
            ]
        );
        assert_eq!(
            wheel.inputs,
            [
                vec!["create:andesite_alloy"],
                vec!["minecraft:oak_planks", "minecraft:spruce_planks"],
                vec!["minecraft:stone"]
            ]
        );
        assert_eq!(wheel.outcomes[0].count, 2);
        let grip = describe(&h, &read(GRIP), false).unwrap();
        assert_eq!(grip.notes[1..6], ["·L·", "·R·", "SSS", "SSS", "·H·"]);
        let cannon = describe(&h, &read(POTATO), false).unwrap();
        assert_eq!(
            cannon.notes[..3],
            ["5×2; · blank; mirror allowed", "LRSSS", "CC···"]
        );
    }

    #[test]
    fn rejects_unsupported_steps_and_components_instead_of_leaving_a_partial_card() {
        let h = fixture();
        let mut raw = read(STURDY);
        Arc::make_mut(&mut raw.json)["sequence"][0]["type"] = Value::from("create:cutting");
        assert!(describe(&h, &raw, false).is_none());
        let mut raw = read(PRECISION);
        Arc::make_mut(&mut raw.json)["results"][6]["components"] = mod_api::serde_json::json!({
            "minecraft:custom_name": "Special"
        });
        assert!(describe(&h, &raw, false).is_none());
        let mut raw = read(POTATO);
        Arc::make_mut(&mut raw.json)["pattern"] = mod_api::serde_json::json!(["W", "C"]);
        assert!(describe(&h, &raw, false).is_none());
    }

    #[cfg(all(feature = "jei", feature = "jei"))]
    #[test]
    fn exact_graphical_geometry_for_all_three_original_sequences() {
        let h = fixture();
        let cases = [
            (TRACK, vec![26., 131., 53., 81.], 1, 1.0),
            (PRECISION, vec![19., 124., 53., 81., 109.], 5, 0.8),
            (STURDY, vec![26., 131.], 1, 1.0),
        ];
        for (src, expected, loops, chance) in cases {
            let (slots, cols, reps, result) =
                sequence_panel::fixture_geometry(&h, &read(src)).unwrap();
            assert_eq!(cols, [50., 78., 106.]);
            assert_eq!(slots.iter().map(|r| r[0]).collect::<Vec<_>>(), expected);
            assert_eq!([slots[0][1], slots[1][1]], [90., 90.]);
            assert_eq!((reps, result), (loops, chance));
            assert!(slots[2..].iter().all(|r| r[1] == 14.));
        }
    }

    #[cfg(feature = "jei")]
    #[test]
    fn precision_notes_fit_installed_jei_at_small_russian_gui() {
        use jei::{Layout, View, screen as geo};

        // Advances from the pinned 26.3 default font's providers for the
        // characters in these two note sets. JEI applies a 168 px wrapping
        // width (window::wrap_notes) before feeding these lines to geometry.
        let width = |line: &str| -> f32 {
            line.chars()
                .map(|ch| match ch {
                    '.' | ':' => 2.0,
                    ' ' => 4.0,
                    'к' => 5.0,
                    'д' | 'ы' => 7.0,
                    'ю' => 8.0,
                    '№' => 10.0,
                    _ if "12345×АОПЯавезийлмнопрстуцчья".contains(ch) => {
                        6.0
                    }
                    _ => panic!("unmeasured font glyph {ch}"),
                })
                .sum()
        };

        let card = viewer_card(describe(&fixture(), &read(PRECISION), true).unwrap(), true);
        assert_eq!(
            card.notes,
            [
                "Ячейка №1: основа",
                "1. Автономный активатор: №2",
                "2. Автономный активатор: №3",
                "3. Автономный активатор: №4",
                "Повторить весь цикл: 5×",
                "Один результат по весам",
            ]
        );
        assert_eq!(
            card.outputs[0].notes,
            [
                "Вес: 120 / 150",
                "Промежуточный предмет: create:incomplete_precision_mechanism",
            ]
        );
        assert_eq!(card.outputs[0].chance, 0.8);

        let measure = |lines: &[&str]| {
            let wrapped = jei::wrap(&lines.join("\n"), 168.0, width);
            let views = [View {
                layout: Layout::Chance,
                slots: card.inputs.clone(),
                chances: card.outputs.clone(),
                note: wrapped.join("\n"),
                ..View::default()
            }];
            let g = geo::geom([414.0, 247.0], 1, 0, 0, [geo::MIN_WIDTH, 350.0], false);
            let nav = geo::Nav {
                scrolling: false,
                offset: 0.0,
            };
            let pages = geo::pages(&views, g.content, nav);
            let bottom = geo::layout(&views, &pages[0], g.content, nav)[0].1[1]
                + geo::size(&views[0], &pages[0][0], g.content[2])[1]
                + geo::PAD;
            let outputs = pages.iter().map(|p| p[0].outputs.len()).collect::<Vec<_>>();
            (wrapped.len(), bottom, outputs)
        };

        // Baseline reproduces the review screenshot: the card intersects the
        // search bar at y≈225.5; all outputs and tooltip semantics are retained.
        assert_eq!(
            measure(&[
                "Ячейка 1: основа",
                "1. Автономный активатор: ячейка 2",
                "2. Автономный активатор: ячейка 3",
                "3. Автономный активатор: ячейка 4",
                "Повторить всю последовательность: 5×",
                "Один результат по весам",
            ]),
            (10, 229.0, vec![3, 3, 3])
        );
        let compact = card.notes.iter().map(String::as_str).collect::<Vec<_>>();
        assert_eq!(measure(&compact), (6, 209.0, vec![6, 3]));
    }

    #[cfg(feature = "jei")]
    #[test]
    fn authentic_jei_viewer_shows_real_sequence_and_legend_from_r_and_u() {
        use jei::{Category, Context, Event, Item, Lang, Layout, Out, Stack, Viewer};
        let h = fixture();
        let mut raw_precision = read(PRECISION);
        // Pack replacement, not a shipped recipe: a weighted result of count
        // 2 must remain exactly 2 when selected, never a per-item roll.
        Arc::make_mut(&mut raw_precision.json)["results"][0]["count"] = Value::from(2);
        let track = viewer_card(describe(&h, &read(TRACK), false).unwrap(), false);
        let precision = viewer_card(describe(&h, &raw_precision, false).unwrap(), false);
        let wheel = viewer_card(describe(&h, &read(WHEEL), false).unwrap(), false);
        let all = [&track, &precision, &wheel]
            .into_iter()
            .flat_map(|r| {
                r.inputs
                    .iter()
                    .flatten()
                    .map(|s| &s.item)
                    .chain(r.outputs.iter().map(|c| &c.stack.item))
            })
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .map(|id| Item {
                id: id.clone(),
                name: id.clone(),
                tags: vec![],
            })
            .collect();
        let (mut viewer, _) = Viewer::new(all, vec![], Lang::En);
        viewer.set_categories(vec![
            Category {
                id: SEQUENCED_ASSEMBLY.into(),
                title: "Sequenced Assembly".into(),
                layout: Layout::Chance,
                recipes: vec![track, precision],
                ..Category::default()
            },
            Category {
                id: RECIPE_KIND.into(),
                title: "Mechanical Crafting".into(),
                layout: Layout::Chance,
                recipes: vec![wheel],
                ..Category::default()
            },
        ]);
        let ctx = Context {
            recipe_key: "key.keyboard.r",
            uses_key: "key.keyboard.u",
            give: false,
            creative: false,
            grid: 0,
        };
        for (id, uses, title) in [
            ("create:track", false, "Sequenced Assembly"),
            ("create:zinc_nugget", true, "Sequenced Assembly"),
            ("create:precision_mechanism", false, "Sequenced Assembly"),
            ("create:crushing_wheel", false, "Mechanical Crafting"),
            ("minecraft:spruce_planks", true, "Mechanical Crafting"),
        ] {
            let out = viewer.handle(
                Event::Open {
                    stack: Stack::item(id),
                    uses,
                },
                &ctx,
            );
            let Out::Recipes { views, names, .. } = &out[0] else {
                panic!("{out:?}");
            };
            assert_eq!(names, &[title]);
            assert_eq!(views.len(), 1);
            let v = &views[0];
            assert_eq!(v.layout, Layout::Chance);
            assert!(v.action.is_none());
            match id {
                "create:track" | "create:zinc_nugget" => {
                    assert_eq!(v.slots[1], v.slots[2]);
                    assert_eq!(v.results[0].item, "create:track");
                }
                "create:precision_mechanism" => {
                    assert_eq!(v.chances.len(), 9);
                    assert_eq!(v.chances[0].chance, 0.8);
                    assert_eq!((v.chances[0].min, v.chances[0].max), (2, 2));
                    assert_eq!(v.chances[0].notes[0], "Weight: 120 / 150");
                    assert!(v.note.contains("5×"));
                }
                _ => {
                    assert_eq!(v.slots.len(), 3);
                    assert_eq!(v.results[0].count, 2);
                    assert!(v.note.contains("·AAA·\nAAPAA\nAPSPA\nAAPAA\n·AAA·"));
                }
            }
        }
    }
}
