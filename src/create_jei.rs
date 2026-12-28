//! Optional bridge to the installed Horizon JEI 0.6.2 add-on API.
//! Category ids/titles and their machines follow Create 6.0.10 CreateJEI
//! (MIT). Runtime data comes only from the server's accepted recipe snapshot.

use mod_api::ClientHost;

#[cfg(any(test, feature = "jei"))]
#[path = "create_jei_extra.rs"]
mod extra;

const CATEGORIES: [(&str, &str, &str, &str); 10] = [
    (
        "create:crushing",
        "create:crushing_wheel",
        "create.recipe.crushing",
        "Crushing",
    ),
    (
        "create:mixing",
        "create:mechanical_mixer",
        "create.recipe.mixing",
        "Mixing",
    ),
    (
        "create:pressing",
        "create:mechanical_press",
        "create.recipe.pressing",
        "Pressing",
    ),
    (
        "create:cutting",
        "create:mechanical_saw",
        "create.recipe.sawing",
        "Wood Cutting",
    ),
    (
        "create:milling",
        "create:millstone",
        "create.recipe.milling",
        "Milling",
    ),
    (
        "create:compacting",
        "create:basin",
        "create.recipe.packing",
        "Compacting",
    ),
    (
        "create:splashing",
        "create:encased_fan",
        "create.recipe.fan_washing",
        "Bulk Washing",
    ),
    (
        "create:haunting",
        "create:encased_fan",
        "create.recipe.fan_haunting",
        "Bulk Haunting",
    ),
    (
        crate::materials::SEQUENCED_ASSEMBLY,
        "create:precision_mechanism",
        "create.recipe.sequenced_assembly",
        "Sequenced Assembly",
    ),
    (
        crate::crafter::RECIPE_KIND,
        crate::crafter::ID,
        "create.recipe.mechanical_crafting",
        "Mechanical Crafting",
    ),
];

pub(crate) fn sync_types(to: &mut Vec<String>) {
    // `crate::viewer` reads these too.
    for kind in crate::viewer::synced_types() {
        if !to.iter().any(|id| id == kind) {
            to.push(kind.to_owned());
        }
    }
    for (kind, ..) in CATEGORIES {
        // Sequenced assembly is also synced for the intermediate item tooltip.
        if !to.iter().any(|id| id == kind) {
            to.push(kind.to_owned());
        }
    }
}

#[cfg(any(test, feature = "jei"))]
mod cards {
    use mod_api::Host;
    #[cfg(feature = "jei")]
    use mod_api::Text;

    use crate::processing::{FluidMatch, Rec};

    #[derive(Debug, PartialEq)]
    pub(super) struct Output {
        pub id: String,
        pub count: u32,
        pub chance: f32,
    }

    #[derive(Debug, PartialEq)]
    pub(super) struct Card {
        pub inputs: Vec<Vec<String>>,
        pub outputs: Vec<Output>,
        pub notes: Vec<String>,
    }

    #[cfg(feature = "jei")]
    pub(super) fn language(host: &dyn mod_api::ClientHost) -> bool {
        host.client_session().client_language().as_deref() == Some("ru_ru")
    }

    #[cfg(feature = "jei")]
    pub(super) fn translate(host: &dyn mod_api::ClientHost, key: &str, fallback: &str) -> String {
        let v = host
            .text_string(&Text::translate(key, vec![]))
            .unwrap_or_default();
        if v.is_empty() || v == key {
            fallback.to_owned()
        } else {
            v
        }
    }

    pub(super) fn convert(
        host: &dyn Host,
        recipe: &Rec,
        russian: bool,
        heat: &str,
    ) -> Option<Card> {
        // JEI 0.6 classifies arbitrary components as ordinary items. Rather
        // than show a false plain stack, skip unsupported component-based
        // datapack rows. The eight original raw recipe families are plain.
        let inputs = recipe
            .ings
            .iter()
            .map(|ing| {
                if ing.order.is_empty()
                    || ing.custom.is_some()
                    || ing.children.is_some()
                    || ing.rule.is_some()
                    || ing.display.is_some()
                {
                    return None;
                }
                Some(ing.order.clone())
            })
            .collect::<Option<Vec<_>>>()?;
        let outputs = recipe
            .out
            .iter()
            .map(|(s, chance)| {
                if s.components().is_some()
                    || s.damage_component().is_some()
                    || !(0. ..=1.).contains(chance)
                {
                    return None;
                }
                let id = s.item().id(host);
                (id != "minecraft:air" && !id.is_empty() && s.count() > 0).then_some(Output {
                    id,
                    count: s.count(),
                    chance: *chance,
                })
            })
            .collect::<Option<Vec<_>>>()?;
        // JEI's add-on API has item-only R/U matching, so a fluid-to-fluid
        // card would be unreachable. Never fake a bucket as an ingredient.
        if inputs.is_empty() && outputs.is_empty() {
            return None;
        }
        let mut notes = Vec::new();
        if !heat.is_empty() {
            notes.push(heat.to_owned());
        }
        for input in &recipe.fluids {
            let id = match &input.m {
                FluidMatch::Id(id) => id.clone(),
                FluidMatch::Tag(id) => format!("#{}", id.trim_start_matches('#')),
                // Exact potion combinations need a fluid renderer/identity.
                FluidMatch::Exact(_) => return None,
            };
            notes.push(fluid_note(russian, true, input.amount, &id));
        }
        for (fluid, amount) in &recipe.fluid_out {
            if !fluid.is_plain() {
                return None;
            }
            notes.push(fluid_note(russian, false, *amount, fluid.id()));
        }
        Some(Card {
            inputs,
            outputs,
            notes,
        })
    }

    fn fluid_note(russian: bool, input: bool, amount: u32, id: &str) -> String {
        let (label, unit) = match (russian, input) {
            (true, true) => ("Жидкий вход", "мБ"),
            (true, false) => ("Жидкий результат", "мБ"),
            (false, true) => ("Fluid in", "mB"),
            (false, false) => ("Fluid out", "mB"),
        };
        format!("{label}: {amount} {unit} {id}")
    }

    #[cfg(feature = "jei")]
    pub(super) fn into_jei(host: &dyn mod_api::ClientHost, r: &Rec) -> Option<jei::ChanceRecipe> {
        let russian = language(host);
        let heat = match r.heat {
            1 => translate(host, "create.recipe.heat_requirement.heated", "Heated"),
            2 => translate(
                host,
                "create.recipe.heat_requirement.superheated",
                "Super-Heated",
            ),
            _ => String::new(),
        };
        Some(jei_card(convert(host, r, russian, &heat)?, russian))
    }

    #[cfg(feature = "jei")]
    fn jei_card(c: Card, russian: bool) -> jei::ChanceRecipe {
        jei::ChanceRecipe {
            inputs: c
                .inputs
                .iter()
                .map(|slot| slot.iter().map(|id| jei::Stack::item(id)).collect())
                .collect(),
            outputs: c
                .outputs
                .into_iter()
                .map(|out| {
                    let mut stack = jei::Stack::item(&out.id);
                    stack.count = out.count;
                    let mut chance = jei::Chance::new(stack, out.chance);
                    chance.min = if out.chance == 1. {
                        out.count
                    } else {
                        u32::from(out.chance > 0.)
                    };
                    chance.max = if out.chance > 0. { out.count } else { 0 };
                    if out.count > 1 && out.chance < 1. {
                        chance.notes.push(if russian {
                            format!(
                                "Шанс на каждый из {} предметов; броски независимые",
                                out.count
                            )
                        } else {
                            format!("Chance per item; {} independent rolls", out.count)
                        });
                    }
                    chance
                })
                .collect(),
            notes: c.notes,
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use crate::{material_potions::Kind, processing::FluidIng};
        use mod_api::{Ingredient, ItemStack, testing::FakeHost};

        fn sample() -> (FakeHost, Rec) {
            let mut host = FakeHost::new();
            host.registries
                .resolve_items(
                    ["minecraft:iron_ingot"]
                        .into_iter()
                        .map(|id| mod_api::Identifier::parse(id).unwrap()),
                )
                .unwrap();
            let out = crate::sawing::stack_of(&host, "minecraft:iron_ingot", 2).unwrap();
            let r = Rec {
                ings: vec![Ingredient::of(vec![
                    "minecraft:iron_ore".into(),
                    "minecraft:deepslate_iron_ore".into(),
                ])],
                out: vec![(out, 0.25)],
                time: 100,
                heat: 1,
                fluids: vec![FluidIng {
                    m: FluidMatch::Tag("minecraft:water".into()),
                    amount: 250,
                }],
                fluid_out: vec![(Kind::plain("minecraft:water"), 200)],
            };
            (host, r)
        }

        #[test]
        fn keeps_alternatives_native_count_and_per_item_chance_fluid_notes_and_heat() {
            let (h, r) = sample();
            let card = convert(&h, &r, false, "Heated").unwrap();
            assert_eq!(
                card.inputs,
                vec![vec!["minecraft:iron_ore", "minecraft:deepslate_iron_ore"]]
            );
            assert_eq!(
                card.outputs,
                vec![Output {
                    id: "minecraft:iron_ingot".into(),
                    count: 2,
                    chance: 0.25
                }]
            );
            assert_eq!(
                card.notes,
                vec![
                    "Heated",
                    "Fluid in: 250 mB #minecraft:water",
                    "Fluid out: 200 mB minecraft:water"
                ]
            );
        }

        #[test]
        fn unsupported_components_do_not_turn_into_false_plain_outputs() {
            let (h, mut r) = sample();
            let s: &mut ItemStack = &mut r.out[0].0;
            let patch = [(
                "minecraft:custom_name".into(),
                mod_api::Tag::String("Not a plain ingot".into()),
            )]
            .into_iter()
            .collect();
            s.apply_components(&patch).unwrap();
            assert!(convert(&h, &r, false, "").is_none());
        }

        #[cfg(feature = "jei")]
        #[test]
        fn the_installed_jei_viewer_finds_a_machine_card_by_result_and_input() {
            use jei::{Category, Context, Event, Item, Lang, Layout, Out, Stack, Viewer};
            let (host, r) = sample();
            let card = jei_card(convert(&host, &r, false, "Heated").unwrap(), false);
            let items = [
                "minecraft:iron_ingot",
                "minecraft:iron_ore",
                "minecraft:deepslate_iron_ore",
            ]
            .map(|id| Item {
                id: id.into(),
                name: id.into(),
                tags: vec![],
            })
            .to_vec();
            let (mut v, _) = Viewer::new(items, vec![], Lang::En);
            v.set_categories(vec![Category {
                id: "create:crushing".into(),
                title: "Crushing".into(),
                layout: Layout::Chance,
                recipes: vec![card],
                ..Category::default()
            }]);
            let ctx = Context {
                recipe_key: "key.keyboard.r",
                uses_key: "key.keyboard.u",
                give: false,
                creative: false,
                grid: 0,
            };
            for (id, uses) in [
                ("minecraft:iron_ingot", false),
                ("minecraft:deepslate_iron_ore", true),
            ] {
                let out = v.handle(
                    Event::Open {
                        stack: Stack::item(id),
                        uses,
                    },
                    &ctx,
                );
                let Out::Recipes { views, names, .. } = &out[0] else {
                    panic!("{out:?}")
                };
                assert_eq!(names, &["Crushing"]);
                assert_eq!(views[0].results[0].count, 2);
                assert_eq!(views[0].chances[0].chance, 0.25);
                assert!(views[0].note.contains("250 mB #minecraft:water"));
            }
        }

        #[test]
        fn a_fluid_only_result_keeps_item_uses_without_inventing_a_bucket() {
            let (h, mut r) = sample();
            r.out.clear();
            let card = convert(&h, &r, false, "").unwrap();
            assert!(card.outputs.is_empty());
            assert_eq!(card.inputs[0].len(), 2);
            r.ings.clear();
            assert!(convert(&h, &r, false, "").is_none());
        }
    }
}

#[cfg(feature = "jei")]
mod bridge {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicU16, Ordering::Relaxed};
    static RECEIVED: AtomicU16 = AtomicU16::new(0);
    static DIRTY: AtomicBool = AtomicBool::new(false);

    pub(super) fn received(types: &[String]) {
        let bits = CATEGORIES
            .iter()
            .enumerate()
            .fold(0, |bits, (i, (kind, ..))| {
                if types.iter().any(|id| id == kind) {
                    bits | (1 << i)
                } else {
                    bits
                }
            });
        RECEIVED.store(bits, Relaxed);
        DIRTY.store(true, Relaxed);
    }
    pub(super) fn invalidate_tags() {
        DIRTY.store(true, Relaxed);
    }
    pub(super) fn tick(host: &dyn ClientHost) {
        if host.local_player().is_none() || !DIRTY.swap(false, Relaxed) {
            return;
        }
        mod_api::if_installed!(host, jei, {
            let bits = RECEIVED.load(Relaxed);
            for (i, (kind, icon, title, fallback)) in CATEGORIES.into_iter().enumerate() {
                if bits & (1 << i) == 0 {
                    jei::clear_category(kind);
                    continue;
                }
                #[cfg(feature = "jei")]
                if kind == crate::materials::SEQUENCED_ASSEMBLY {
                    let title = cards::translate(host, title, fallback);
                    let list = host
                        .recipes_of_type(kind)
                        .iter()
                        .filter_map(|raw| extra::into_panel_recipe(host, raw))
                        .collect();
                    jei::register_category(kind, &title, icon, jei::Layout::Chance);
                    jei::set_panel_recipes(kind, list);
                    continue;
                }
                let list = host
                    .recipes_of_type(kind)
                    .iter()
                    .filter_map(|raw| match kind {
                        crate::materials::SEQUENCED_ASSEMBLY | crate::crafter::RECIPE_KIND => {
                            extra::into_jei(host, raw)
                        }
                        _ => crate::processing::registered_machine_recipe(host, kind, raw)
                            .and_then(|rec| cards::into_jei(host, &rec)),
                    })
                    .collect();
                let title = cards::translate(host, title, fallback);
                jei::register_category(kind, &title, icon, jei::Layout::Chance);
                jei::set_chance_recipes(kind, list);
            }
        });
    }
    pub(super) fn clear(host: &dyn ClientHost) {
        RECEIVED.store(0, Relaxed);
        DIRTY.store(false, Relaxed);
        mod_api::if_installed!(host, jei, {
            for (kind, ..) in CATEGORIES {
                jei::clear_category(kind);
            }
        });
    }
}

pub(crate) fn received(_types: &[String]) {
    #[cfg(feature = "jei")]
    bridge::received(_types);
}
pub(crate) fn invalidate_tags() {
    #[cfg(feature = "jei")]
    bridge::invalidate_tags();
}
pub(crate) fn tick(_host: &dyn ClientHost) {
    #[cfg(feature = "jei")]
    bridge::tick(_host);
}
pub(crate) fn clear(_host: &dyn ClientHost) {
    #[cfg(feature = "jei")]
    bridge::clear(_host);
}
