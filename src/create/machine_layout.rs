//! Create 6.0.10-280 (MIT), `compat/jei/category/*Category`: each page's size, the place of
//! every slot and widget, exactly as the original's `setRecipe` and `draw` give them (a slot's
//! coordinates there are its item's; its frame starts a pixel up and left, as `SlotPos` does).
use super::{Graphic, Op, View, machine_scene::Machine};
use crate::recipes::{Deco, Layout, Shape, Skin, SlotPos};

pub(super) fn size(kind: &str) -> (f32, f32) {
    match kind {
        "create:sequenced_assembly" => (180., 115.),
        "create:milling" => (177., 53.),
        "create:crushing" => (177., 100.),
        "create:pressing" | "create:cutting" | "create:block_cutting" | "create:deploying" | "create:filling" => (177., 70.),
        "create:haunting" | "create:splashing" | "create:fan_smoking" | "create:fan_blasting" => (178., 72.),
        "create:compacting" | "create:mixing" | "create:automatic_brewing" => (177., 103.),
        "create:automatic_shapeless" | "create:automatic_packing" => (177., 85.),
        "create:sandpaper_polishing" => (177., 55.),
        "create:item_application" => (177., 60.),
        "create:emptying" | "create:mystery_conversion" => (177., 50.),
        _ => (177., 107.),
    }
}

/// A slot whose item is at `(x, y)`.
fn at(x: i32, y: i32) -> SlotPos {
    SlotPos { x: (x - 1) as f32, y: (y - 1) as f32, big: false, skin: Skin::Create, scale: 1. }
}
fn g(x: i32, y: i32, deco: Graphic) -> Deco {
    Deco::Create { x: x as f32, y: y as f32, deco }
}
fn sprite(x: i32, y: i32, s: [f32; 4]) -> Deco {
    g(x, y, Graphic::Widget(s))
}
fn shadow(x: i32, y: i32) -> Deco {
    sprite(x, y, [0., 56., 52., 11.])
}
fn light(x: i32, y: i32) -> Deco {
    sprite(x, y, [0., 42., 52., 11.])
}
fn arrow(x: i32, y: i32) -> Deco {
    sprite(x, y, [19., 10., 42., 10.])
}
fn long(x: i32, y: i32) -> Deco {
    sprite(x, y, [19., 0., 71., 10.])
}
fn down(x: i32, y: i32) -> Deco {
    sprite(x, y, [0., 21., 18., 14.])
}
fn scene(x: i32, y: i32, m: Machine) -> Deco {
    Deco::Create { x: x as f32, y: y as f32, deco: Graphic::Scene(m, 1.) }
}
/// Results in two columns, the rows going up.
fn pairs(n: usize, x: i32, y: i32) -> Vec<SlotPos> {
    (0..n as i32).map(|i| at(x + i % 2 * 19, y - i / 2 * 19)).collect()
}
fn first_fluid(list: &[super::Fluid]) -> Option<super::Fluid> {
    list.first().cloned()
}

pub(super) fn layout(view: &View, kind: &str, s: &Shape) -> Option<Layout> {
    if kind == "create:sequenced_assembly" {
        return Some(sequence(view));
    }
    let outs = s.outputs as i32;
    let one = |x, y| vec![at(x, y)];
    let mut fluids: Vec<Deco> = Vec::new();
    let mut fluid = |x: i32, y: i32, f: &super::Fluid| fluids.push(g(x - 1, y - 1, Graphic::Fluid(f.clone())));
    let (inputs, mut outputs, decos) = match kind {
        "create:milling" => (
            one(15, 9),
            if outs == 1 { one(139, 27) } else { pairs(s.outputs, 133, 27) },
            vec![arrow(85, 32), down(43, 4), shadow(32, 40), scene(48, 27, Machine::Mill)],
        ),
        "create:crushing" => (
            one(51, 3),
            // `LayoutHelper.centeredHorizontal(size, 1, 18, 18, 1)` about the middle, 88.
            (0..outs).map(|i| at(88 - (19 * outs - 1) / 2 + 19 * i + 1, 78)).collect(),
            vec![down(72, 7), scene(62, 59, Machine::Crush)],
        ),
        "create:pressing" => (
            one(27, 51),
            (0..outs).map(|i| at(131 + 19 * i, 50)).collect(),
            vec![shadow(61, 41), long(52, 54), scene(71, 22, Machine::Press(false, 0))],
        ),
        "create:splashing" | "create:haunting" | "create:fan_smoking" | "create:fan_blasting" => {
            let (medium, lit) = match kind {
                "create:splashing" => ("minecraft:water", false),
                "create:haunting" => ("minecraft:soul_fire", true),
                "create:fan_smoking" => ("minecraft:fire", true),
                _ => ("minecraft:lava", true),
            };
            let off = 1 - outs.min(3);
            (
                one(5 * off + 21, 48),
                (0..outs).map(|i| at(141 + i % 3 * 19 + 9 * off, 48 - i / 3 * 19 + if outs > 9 { 8 } else { 0 })).collect(),
                vec![
                    shadow(46, 29),
                    if lit { light(65, 39) } else { shadow(65, 39) },
                    long(7 * off + 54, 51),
                    scene(56, 33, Machine::Fan(medium)),
                ],
            )
        }
        "create:automatic_packing" => {
            let rows = if s.inputs == 4 { 2 } else { 3 };
            (
                (0..s.inputs as i32).map(|i| at(if rows == 2 { 27 } else { 18 } + i % rows * 19, 51 - i / rows * 19)).collect(),
                one(142, 51),
                vec![down(136, 32), shadow(81, 68), scene(91, 34, Machine::Press(true, 0))],
            )
        }
        "create:compacting" | "create:mixing" | "create:automatic_shapeless" | "create:automatic_brewing" => {
            let superheated = view.heat.as_deref() == Some("superheated");
            let heated = superheated || view.heat.as_deref() == Some("heated");
            // The last input of a superheated recipe is its Blaze Cake, a slot of its own.
            let items = s.inputs - usize::from(superheated);
            let count = (items + view.fluids_in.len()) as i32;
            let xo = if count < 3 { (3 - count) * 19 / 2 } else { 0 };
            let cell = |i: i32| (17 + xo + i % 3 * 19, 51 - i / 3 * 19);
            let mut inputs: Vec<SlotPos> = (0..items as i32).map(|i| cell(i)).map(|(x, y)| at(x, y)).collect();
            for (i, f) in view.fluids_in.iter().enumerate() {
                let (x, y) = cell((items + i) as i32);
                fluid(x, y, f);
            }
            let made = outs + view.fluids_out.len() as i32;
            let place = |i: i32| (142 - if made % 2 != 0 && i == made - 1 { 0 } else if i % 2 == 0 { 10 } else { -9 }, 51 - 19 * (i / 2));
            let outputs = (0..outs).map(place).map(|(x, y)| at(x, y)).collect();
            for (i, f) in view.fluids_out.iter().enumerate() {
                let (x, y) = place(outs + i as i32);
                fluid(x, y, f);
            }
            let mut decos = Vec::new();
            let rows = (1 + made) / 2;
            if rows <= 2 {
                decos.push(down(136, 32 - 19 * (rows - 1)));
            }
            decos.push(if heated { light(81, 88) } else { shadow(81, 68) });
            if kind != "create:automatic_shapeless" {
                decos.push(sprite(4, 80, [0., if heated { 201. } else { 221. }, 169., 19.]));
                let (key, color) = match (superheated, heated) {
                    (true, _) => ("create.recipe.heat_requirement.superheated", 0xFF5C_93E8),
                    (_, true) => ("create.recipe.heat_requirement.heated", 0xFFE8_8300),
                    _ => ("create.recipe.heat_requirement.none", 0xFFFF_FFFF),
                };
                decos.push(g(9, 86, Graphic::Words(key, color)));
            }
            if heated {
                decos.push(g(134, 81, Graphic::Item("create:blaze_burner")));
                decos.push(scene(91, 55, Machine::Burner(superheated)));
            }
            if superheated {
                inputs.push(SlotPos { skin: Skin::None, ..at(153, 81) });
            }
            decos.push(scene(91, 34, if kind == "create:compacting" { Machine::Press(true, 0) } else { Machine::Mixer }));
            (inputs, outputs, decos)
        }
        "create:cutting" => (one(44, 5), pairs(s.outputs, 118, 48), vec![down(70, 6), shadow(55, 55), scene(72, 42, Machine::Saw)]),
        "create:block_cutting" => (
            one(5, 5),
            (0..outs).map(|i| at(78 + i % 5 * 19, 48 - i / 5 * 19)).collect(),
            vec![down(31, 6), shadow(16, 50), scene(33, 37, Machine::Saw)],
        ),
        "create:sandpaper_polishing" => (
            one(27, 29),
            one(132, 29),
            vec![shadow(61, 21), long(52, 32), g(72, 0, Graphic::Polishing)],
        ),
        "create:item_application" => (
            vec![at(27, 38), at(51, 5)],
            pairs(s.outputs, 132, 38),
            vec![shadow(62, 47), down(74, 10), g(74, 51, Graphic::AppliedBlock)],
        ),
        "create:deploying" => (
            vec![at(27, 51), at(51, 5)],
            pairs(s.outputs, 132, 51),
            vec![shadow(62, 57), down(126, if outs > 2 { 10 } else { 29 }), scene(75, 22, Machine::Deploy(0))],
        ),
        "create:filling" => {
            let f = first_fluid(&view.fluids_in)?;
            fluid(27, 32, &f);
            (one(27, 51), one(132, 51), vec![shadow(62, 57), down(126, 29), scene(75, 22, Machine::Spout(f, 0))])
        }
        "create:emptying" => {
            let f = first_fluid(&view.fluids_out)?;
            fluid(132, 8, &f);
            (one(27, 8), if outs > 0 { one(132, 27) } else { vec![] }, vec![shadow(62, 37), down(73, 4), scene(75, 40, Machine::Drain(f))])
        }
        "create:mechanical_crafting" | "create:automatic_shaped" => {
            let w = view.cols.max(1) as i32;
            let h = (s.inputs as i32 + w - 1) / w;
            let scale = (100. / (19. * w.max(h) as f32)).min(1.);
            let pad = |n: i32| 53 - (f64::from(scale * n as f32 * 19.) * 0.5) as i32;
            let (x0, y0) = (pad(w) as f32, pad(h) as f32);
            let cells = (0..s.inputs as i32)
                .map(|i| SlotPos { x: x0 + (i % w * 19) as f32 * scale, y: y0 + (i / w * 19) as f32 * scale, big: false, skin: Skin::Create, scale })
                .collect();
            (
                cells,
                one(134, 81),
                vec![down(128, 59), shadow(113, 38), scene(129, 25, Machine::Crafter), g(142, 39, Graphic::CellCount)],
            )
        }
        "create:mystery_conversion" => (one(27, 17), one(132, 17), vec![long(52, 20), sprite(77, 5, [0., 178., 12., 16.])]),
        _ => return None,
    };
    for (p, c) in outputs.iter_mut().zip(&view.probabilities) {
        if *c != 1. {
            p.skin = Skin::Chance;
        }
    }
    let mut decos = decos;
    decos.extend(fluids);
    Some(Layout { inputs, outputs, decos })
}

/// The width of a step's column and the gap after it (`SequencedAssemblySubCategory`).
pub(super) const STEP: i32 = 25;
pub(super) const STEP_GAP: i32 = 3;
/// Where the first step's column starts.
pub(super) fn first_step(steps: usize) -> i32 {
    let width = steps as i32 * (STEP + STEP_GAP) - STEP_GAP;
    -(width / 2) + 90
}

/// `SequencedAssemblyCategory`.
fn sequence(view: &View) -> Layout {
    let sure = view.probabilities.first().is_none_or(|c| *c == 1.);
    let xo = if sure { 0 } else { -7 };
    let mut inputs = vec![at(27 + xo, 91)];
    let out = at(132 + xo, 91);
    let outputs = vec![if sure { out } else { SlotPos { skin: Skin::Chance, ..out } }];
    let mut decos = vec![long(52 + xo, 94)];
    if view.loops > 1 {
        decos.push(g(65 + xo, 99, Graphic::Repeat(view.loops, sure)));
    }
    if !sure {
        decos.push(g(150 + xo, 90, Graphic::Junk(view.probabilities[0])));
    }
    let mut x = first_step(view.stages.len());
    for (i, stage) in view.stages.iter().enumerate() {
        decos.push(g(x, 0, Graphic::Step(stage.op, i, stage.fluid.clone(), stage.input)));
        if stage.input.is_some() {
            inputs.push(at(x + 4, 15));
        }
        if let Some(f) = &stage.fluid {
            decos.push(g(x + 3, 14, Graphic::Fluid(f.clone())));
        }
        let i = i as f32;
        // Each step's `draw`: its own offset and scale around the machine's.
        let (dx, y, k, machine) = match stage.op {
            Op::Deploy => (-7. + 12. * 0.75, 50., 0.75, Machine::Deploy(i as u32)),
            Op::Press => (-5. + 12. * 0.6, 50., 0.6, Machine::Press(false, i as u32)),
            Op::Cut => (12. * 0.6, 51.5 + 30. * 0.6, 0.6, Machine::Saw),
            Op::Fill => (-7. + 12. * 0.75, 50., 0.75, Machine::Spout(stage.fluid.clone().unwrap_or_default(), i as u32)),
        };
        decos.push(Deco::Create { x: x as f32 + dx, y, deco: Graphic::Scene(machine, k) });
        x += STEP + STEP_GAP;
    }
    Layout { inputs, outputs, decos }
}
