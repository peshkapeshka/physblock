//! Layout/hover parity with Create 6.0.10's SequencedAssemblyCategory,
//! SequencedAssemblySubCategory, AllGuiTextures and AllIcons (MIT).
//! Real Create GUI sheets are referenced directly; no assets are copied.

use crate::materials::assembly::{self, DisplayStep};
use jei::{
    custom_panel::{PanelRef, PanelSlot, RecipePanel},
    screen::Part,
};
use mod_api::{ClientHost, DrawContext, Host, Identifier, Recipe, Text};
use std::sync::Arc;

const WIDGETS: &str = "create:gui/jei/widgets";
const ICONS: &str = "create:gui/icons";
const SIZE: [f32; 2] = [180., 115.];
const ROMAN: [&str; 7] = ["I", "II", "III", "IV", "V", "VI", "-"];
type Rect = [f32; 4];

#[derive(Debug)]
enum Stage {
    Deploy { first: String },
    Fill { id: String, amount: u32 },
    Press,
}
#[derive(Debug)]
pub(super) struct Panel {
    stages: Vec<Stage>,
    loops: usize,
    chance: f32,
    slots: Vec<PanelSlot>,
}

fn stage_x(n: usize, i: usize) -> f32 {
    // Java integer division, including its rounding for an odd total width.
    (90 - (28 * n as i32 - 3) / 2 + 28 * i as i32) as f32
}

impl Panel {
    fn new(h: &dyn Host, recipe: &Recipe) -> Option<Self> {
        let a = assembly::display_recipe(h, recipe)?;
        if !(1..=6).contains(&a.steps.len()) {
            return None;
        }
        let chance = a.pool.first()?.1 / a.total_weight;
        let offset = if chance == 1. { 0. } else { -7. };
        let mut slots = vec![
            PanelSlot {
                part: Part::Input(0),
                rect: [26. + offset, 90., 18., 18.],
            },
            PanelSlot {
                part: Part::Result(0),
                rect: [131. + offset, 90., 18., 18.],
            },
        ];
        let n = a.steps.len();
        let mut index = 1;
        let mut stages = Vec::with_capacity(n);
        for (i, s) in a.steps.into_iter().enumerate() {
            stages.push(match s {
                DisplayStep::Deploy(ing) => {
                    let first = ing.order.first()?.clone();
                    slots.push(PanelSlot {
                        part: Part::Input(index),
                        rect: [stage_x(n, i) + 3., 14., 18., 18.],
                    });
                    index += 1;
                    Stage::Deploy { first }
                }
                DisplayStep::Press => Stage::Press,
                // Сцены пилы пока нет: рецепт показан словами.
                DisplayStep::Cut => return None,
                DisplayStep::Fill(id, amount) if id == "minecraft:lava" => {
                    Stage::Fill { id, amount }
                }
                // The native panel must not animate lava instead of another pack's fluid.
                DisplayStep::Fill(..) => return None,
            });
        }
        Some(Self {
            stages,
            loops: a.loops,
            chance,
            slots,
        })
    }

    fn offset(&self) -> f32 {
        if self.chance == 1. { 0. } else { -7. }
    }

    fn step_hover(&self, [x, y]: [f32; 2]) -> Option<usize> {
        (y > 5. && y < 84.).then_some(())?;
        (0..self.stages.len()).find(|&i| {
            let at = stage_x(self.stages.len(), i);
            x >= at && x < at + 25.
        })
    }
}

fn translate(key: &str, args: Vec<Text>) -> Text {
    Text::translate(format!("create.recipe.{key}"), args)
}
fn chance_text(chance: f32) -> Text {
    let number = if chance < 0.01 {
        "<1".to_owned()
    } else if chance > 0.99 {
        ">99".to_owned()
    } else {
        format!("{}", (100. * chance).round())
    };
    translate("processing.chance", vec![Text::literal(number)])
        .with_style(crate::package::color("gold"))
}
fn at([x, y]: [f32; 2], [a, b, w, h]: Rect) -> Rect {
    [x + a, y + b, w, h]
}
fn sprite(d: &mut dyn DrawContext, id: &str, src: Rect, origin: [f32; 2], xy: [f32; 2]) {
    let _ = d.sprite(id, src, at(origin, [xy[0], xy[1], src[2], src[3]]), None);
}
fn center(d: &mut dyn DrawContext, text: &str, xy: [f32; 2], color: u32) {
    let half = (d.text_width(text) / 2.).floor();
    d.text(text, [xy[0] - half, xy[1]], color, false);
}
fn draw_stage(
    h: &dyn ClientHost,
    d: &mut dyn DrawContext,
    rect: Rect,
    stage: &Stage,
    idx: usize,
) -> bool {
    #[cfg(feature = "jei")]
    {
        use crate::jei_sequence_scene::{self, Stage as ModelStage};
        use std::{sync::OnceLock, time::Instant};
        static ORIGIN: OnceLock<Instant> = OnceLock::new();
        let t = ORIGIN.get_or_init(Instant::now).elapsed().as_secs_f32() * 20.;
        let model = match stage {
            Stage::Deploy { .. } => ModelStage::Deploy,
            Stage::Fill { .. } => ModelStage::FillLava,
            Stage::Press => ModelStage::Press,
        };
        return jei_sequence_scene::draw(h, d, rect, model, idx, t % 36000.).is_ok();
    }
    #[cfg(not(feature = "jei"))]
    {
        let _ = (h, d, rect, stage, idx);
        false
    }
}

impl RecipePanel for Panel {
    fn size(&self) -> [f32; 2] {
        SIZE
    }
    fn slots(&self) -> &[PanelSlot] {
        &self.slots
    }

    fn paint(&self, h: &dyn ClientHost, d: &mut dyn DrawContext, [x, y]: [f32; 2]) {
        let o = [x, y];
        // Numerals and column positions match the original 180 × 115 category.
        let off = self.offset();
        sprite(d, WIDGETS, [19., 0., 71., 10.], o, [52. + off, 94.]);
        if self.chance < 1. {
            sprite(d, WIDGETS, [20., 156., 18., 18.], o, [150. + off, 90.]);
            center(d, "§l?", [x + 158. + off, y + 80. + 15.], 0xffefefef);
        }
        if self.loops > 1 {
            sprite(d, ICONS, [16., 128., 16., 16.], o, [65. + off, 99.]);
            d.text(
                &format!("x{}", self.loops),
                [x + 81. + off, y + 104.],
                0xff888888,
                false,
            );
        }
        for s in &self.slots {
            let src = match s.part {
                Part::Result(_) if self.chance < 1. => [20., 156., 18., 18.],
                _ => [0., 0., 18., 18.],
            };
            sprite(d, WIDGETS, src, o, [s.rect[0], s.rect[1]]);
        }
        for (i, stage) in self.stages.iter().enumerate() {
            let col = stage_x(self.stages.len(), i);
            center(d, ROMAN[i], [x + col + 12., y + 2.], 0xff888888);
            if let Stage::Fill { id, .. } = stage {
                sprite(d, WIDGETS, [0., 0., 18., 18.], o, [col + 3., 14.]);
                d.fluid(id, [x + col + 4., y + 15.], 16.);
            }
            if !draw_stage(h, d, [x + col, y + 31., x + col + 25., y + 86.], stage, i) {
                // No fabricated material or static machine substitute on renderer refusal.
                center(d, "!", [x + col + 12., y + 53.], 0xffa80808);
            }
        }
    }

    fn tooltip(&self, h: &dyn ClientHost, at: [f32; 2]) -> Vec<Text> {
        if self.chance < 1. && jei::inside(at, [143., 90., 18., 18.]) {
            return vec![
                translate("assembly.junk", vec![]),
                chance_text(1. - self.chance),
            ];
        }
        if self.loops > 1 && jei::inside(at, [48., 92., 65., 24.]) {
            return vec![translate(
                "assembly.repeat",
                vec![Text::literal(self.loops.to_string())],
            )];
        }
        let Some(i) = self.step_hover(at) else {
            return Vec::new();
        };
        let detail = match &self.stages[i] {
            Stage::Deploy { first } => {
                let name = crate::sawing::stack_of(h, first, 1)
                    .map(|s| h.hover_name(&s))
                    .unwrap_or_else(|| first.clone());
                translate("assembly.deploying_item", vec![Text::literal(name)])
            }
            Stage::Press => translate("assembly.pressing", vec![]),
            Stage::Fill { id, amount } => {
                let name = h.fluid_name(id);
                let x = stage_x(self.stages.len(), i);
                // Original fluid renderer fills the 16px slot and gives a genuine fluid tooltip.
                if jei::inside(at, [x + 3., 14., 18., 18.]) {
                    return vec![Text::literal(name), Text::literal(format!("{amount} mB"))];
                }
                translate("assembly.spout_filling_fluid", vec![Text::literal(name)])
            }
        };
        vec![
            translate("assembly.step", vec![Text::literal((i + 1).to_string())]),
            detail.with_style(crate::package::color("dark_green")),
        ]
    }

    fn item_tooltip(&self, _: &dyn ClientHost, role: Part) -> Vec<Text> {
        if role == Part::Result(0) && self.chance < 1. {
            vec![chance_text(self.chance)]
        } else {
            vec![]
        }
    }
}

pub(super) fn make(h: &dyn ClientHost, raw: &Recipe) -> Option<PanelRef> {
    // Layout-only test builds and installations without the exact GPU parts
    // continue to show the stock card. In a paired build missing real sprites
    // also means fallback, not improvised squares.
    if !cfg!(feature = "jei") {
        return None;
    }
    for path in [WIDGETS, ICONS] {
        let id = Identifier::parse(path).ok()?;
        h.gui_sprite(&id)?;
    }
    Some(Arc::new(Panel::new(h, raw)?))
}

#[cfg(test)]
pub(super) fn fixture_geometry(
    h: &dyn Host,
    raw: &Recipe,
) -> Option<(Vec<Rect>, Vec<f32>, usize, f32)> {
    let p = Panel::new(h, raw)?;
    Some((
        p.slots.iter().map(|s| s.rect).collect(),
        (0..p.stages.len())
            .map(|i| stage_x(p.stages.len(), i))
            .collect(),
        p.loops,
        p.chance,
    ))
}
