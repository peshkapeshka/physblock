//! Create 6.0.10-280 KineticsScenes.waterWheel: authentic, isolated Water Wheel.
//! Subject, marker, and Kinetic Sources metadata are bound to the original small wheel only.
use super::water_mesh::{self, Cell, Face};
use crate::ponder_story::{self as story, Action, Area, Step, Story};
use mod_api::{BlockEntityDrawContext, BlockState, ClientHost, Identifier};
use mod_api::{ModelPart, ModelPolygon, ModelVertex, PartPose};
use std::collections::BTreeMap;
type Pos = [i32; 3];

pub(crate) const SUBJECT: &str = "create:water_wheel";
pub(crate) const HASH: [u8; 32] = [
    0x01, 0xdf, 0xed, 0xfb, 0x54, 0x4f, 0x94, 0xfc, 0x4d, 0xc4, 0x5e, 0xa0, 0x8e, 0x1b, 0xd7, 0x51,
    0xf8, 0x50, 0xfb, 0xcf, 0x0b, 0x20, 0x2b, 0xf3, 0x87, 0x80, 0xca, 0x69, 0x52, 0x67, 0x5b, 0x88,
];
pub(super) const WHEEL: Pos = [3, 2, 2];
pub(super) const SCAFFOLD: &str = "create:andesite_scaffolding";
const SCAFFOLD_MODEL: &str = "create:block/andesite_scaffolding";
const HUB: &str = "create:block/water_wheel/block";
const WOODS: [&str; 4] = [
    "physblock:block/ponder/water_wheel/spruce",
    "physblock:block/ponder/water_wheel/crimson",
    "physblock:block/ponder/water_wheel/birch",
    "physblock:block/ponder/water_wheel/jungle",
];
const ITEMS: [&str; 3] = [
    "minecraft:crimson_planks",
    "minecraft:birch_planks",
    "minecraft:jungle_planks",
];
pub(crate) fn models() -> impl Iterator<Item = &'static str> {
    [HUB, SCAFFOLD_MODEL]
        .into_iter()
        .chain(WOODS)
}
pub(crate) fn scaffold(state: &str) -> bool {
    crate::kinetics::block_of(state) == SCAFFOLD
        && crate::kinetics::prop(state, "waterlogged") == Some("false")
        && crate::kinetics::prop(state, "distance") == Some("0")
        && crate::kinetics::prop(state, "bottom") == Some("false")
}
/// Same asset admission as the isolated renderer; the common loader also
/// validates the original template digest, every scripted setter, the scene
/// palette and its bounded size before replacing the current screen.
pub(crate) fn preflight(h: &dyn ClientHost) -> Option<()> {
    for model in models() {
        crate::create::model_ref(model)?;
    }
    for name in ITEMS.into_iter().chain([SUBJECT]) {
        h.item_key(&Identifier::parse(name).ok()?)?;
    }
    h.block_state_id(super::rotors::CARRIER)?;
    Some(())
}

pub(super) fn level(pos: Pos) -> Option<u8> {
    match pos {
        [3, 1, 1] | [3, 2, 1] => Some(8),
        [3, 3, 1] => Some(2),
        [3, 3, 2] => Some(1),
        [3, 3, 3] => Some(0),
        _ => None,
    }
}
pub(super) fn shift(t: u16) -> [f32; 3] {
    let slide = |start| f32::from(t.saturating_sub(start).min(15)) / 15.;
    let a = slide(245) - slide(376);
    [a, a * 0.5, -a * 0.5]
}
// Catnip AnimationTickHolder uses the unseeked UI clock, not the lesson
// timeline. Zero RPM returns to the vanilla 22.5° axle phase.
pub(super) fn angle(clock: u32, rpm: f32) -> f32 {
    ((clock as f32 * rpm * 3.) / 10.) % 360.
}
fn wood(t: u16) -> usize {
    [262, 309, 356]
        .into_iter()
        .filter(|&first| t >= first)
        .count()
}

const fn show(t: u16, from: Pos, to: Pos) -> Step {
    Step(t, Action::Show(Area(from, to), [0, -1, 0]))
}
const fn one(t: u16, at: Pos) -> Step {
    show(t, at, at)
}
const ALL: Area = Area([0; 3], [15; 3]);
const WHEEL_TOP: [f32; 3] = [3.5, 3., 2.5];
pub(crate) const WATER: Story = Story {
    id: "water_wheel",
    resource: "create:ponder/water_wheel.nbt",
    ticks: 391, // 386 authored ticks; settle the last five of the 15-tick return.
    steps: &[
        Step(0, Action::Show(Area([0; 3], [5, 0, 5]), [0, 1, 0])),
        show(5, [3, 1, 3], [3, 2, 3]),
        Step(5, Action::Spin(ALL, 0.)),
        show(10, [1, 1, 2], [1, 2, 2]),
        show(15, [2, 1, 2], [2, 2, 2]),
        show(20, [3, 1, 2], [3, 2, 2]),
        show(25, [4, 1, 2], [4, 2, 2]),
        one(40, [3, 3, 3]),
        one(45, [3, 3, 2]),
        Step(45, Action::Spin(ALL, -8.)),
        Step(45, Action::Success([1, 2, 2])),
        Step(45, Action::RotationSpeed(WHEEL, 0, -8.)),
        Step(
            45,
            Action::Speak {
                len: 60,
                key: "text_1",
                at: WHEEL_TOP,
            },
        ),
        Step(
            55,
            Action::Outline(80, 0xff_0084ff, [2.9375, 3., 2.], [4.0625, 3.25, 3.]),
        ),
        Step(
            60,
            Action::Outline(75, 0xff_0084ff, [2.9375, 2., 1.75], [4.0625, 3., 2.]),
        ),
        Step(
            65,
            Action::Outline(70, 0xff_0084ff, [2.9375, 1.75, 2.], [4.0625, 2., 3.]),
        ),
        Step(
            70,
            Action::Outline(65, 0xff_0084ff, [2.9375, 2., 3.], [4.0625, 3., 3.25]),
        ),
        Step(145, Action::Marker),
        one(145, [3, 3, 1]),
        one(150, [3, 2, 1]),
        one(155, [3, 1, 1]),
        Step(
            165,
            Action::Cue {
                len: 50,
                key: "text_2",
                at: [3.5, 2.5, 2.],
                tint: Some(0xff_ff5d6c),
                keyframe: false,
            },
        ),
        Step(245, Action::Marker),
        Step(250, Action::Spin(ALL, 0.)),
        Step(
            255,
            Action::RightClick {
                len: 20,
                item: ITEMS[0],
                at: WHEEL_TOP,
                down: true,
            },
        ),
        Step(
            262,
            Action::Cue {
                len: 50,
                key: "text_3",
                at: [3., 2.5, 2.5],
                tint: Some(0xff_5f6caf),
                keyframe: false,
            },
        ),
        Step(
            302,
            Action::RightClick {
                len: 20,
                item: ITEMS[1],
                at: WHEEL_TOP,
                down: true,
            },
        ),
        Step(
            349,
            Action::RightClick {
                len: 20,
                item: ITEMS[2],
                at: WHEEL_TOP,
                down: true,
            },
        ),
        Step(386, Action::Spin(ALL, -8.)),
        Step(386, Action::Success([1, 2, 2])),
    ],
};

pub(super) fn local_cells(
    h: &dyn ClientHost,
    blocks: &BTreeMap<Pos, BlockState>,
    t: u16,
) -> BTreeMap<Pos, Cell> {
    let detached = t >= 245;
    blocks
        .iter()
        .filter_map(|(&p, &state)| {
            let (_, fade) = story::reveal_track(&WATER, p, t.into())?;
            if fade == 0. {
                return None;
            }
            if let Some(l) = level(p) {
                return Some((p, Cell::Water(l)));
            }
            if detached {
                return None;
            }
            let name = h.block_state_string(state)?;
            matches!(
                crate::kinetics::block_of(&name),
                "minecraft:white_concrete"
                    | "minecraft:snow_block"
                    | "minecraft:dark_oak_planks"
                    | "create:andesite_casing"
            )
            .then_some((p, Cell::Full))
        })
        .collect()
}

pub(super) fn draw_fluid(
    d: &mut dyn BlockEntityDrawContext,
    faces: &[Face],
    slide: [f32; 3],
) -> bool {
    draw_fluid_as(d, faces, slide, [water_mesh::STILL, water_mesh::FLOW], 0x3f76e4)
}
/// То же для любой жидкости: её спокойный и текучий спрайты и цвет.
/// Стоячая жидкость в баке, трубе или чаше сцены (`FluidRenderHelper.renderFluidBox` без дна):
/// спрайт повторяется в каждом блоке.
pub(crate) fn fluid_box(d: &mut dyn BlockEntityDrawContext, b: [f32; 6], sprite: &'static str, tint: u32) {
    let (lo, hi) = ([b[0], b[1], b[2]], [b[3], b[4], b[5]]);
    let cuts = |a: usize| crate::material_fluids::tiles(lo[a], hi[a]);
    let mut faces = Vec::new();
    for (axis, positive) in [(0, false), (0, true), (1, true), (2, false), (2, true)] {
        // u — вдоль грани, v — сверху вниз (у верхней грани — по Z).
        let (a, v) = if axis == 1 { (0, 2) } else { (2 - axis, 1) };
        for (u0, u1) in cuts(a) {
            for (v0, v1) in cuts(v) {
                let at = |u: f32, w: f32| {
                    let mut p = [0.0; 3];
                    p[axis] = if positive { hi[axis] } else { lo[axis] };
                    p[a] = u;
                    p[v] = w;
                    p
                };
                let (fu, fv) = ((u0 + 1e-4).floor(), (v0 + 1e-4).floor());
                let tv = |w: f32| if axis == 1 { w - fv } else { 1.0 - (w - fv) };
                let mut c = [(u0, v0), (u0, v1), (u1, v1), (u1, v0)];
                // Обход против часовой стрелки, если смотреть снаружи.
                let e = |i: usize, j: usize| -> [f32; 3] {
                    let (p, q) = (at(c[i].0, c[i].1), at(c[j].0, c[j].1));
                    std::array::from_fn(|k| q[k] - p[k])
                };
                let (p, q) = (e(0, 1), e(1, 2));
                let n = p[(axis + 1) % 3] * q[(axis + 2) % 3] - p[(axis + 2) % 3] * q[(axis + 1) % 3];
                if (n > 0.0) != positive {
                    c.reverse();
                }
                let mut normal = [0; 3];
                normal[axis] = if positive { 1 } else { -1 };
                faces.push(Face { normal, sprite, xyz: c.map(|(u, w)| at(u, w)), uv: c.map(|(u, w)| [u - fu, tv(w)]) });
            }
        }
    }
    draw_fluid_as(d, &faces, [0.0; 3], [sprite, ""], tint);
}
pub(super) fn draw_fluid_as(
    d: &mut dyn BlockEntityDrawContext,
    faces: &[Face],
    slide: [f32; 3],
    sprites: [&str; 2],
    tint: u32,
) -> bool {
    d.push();
    d.translate(slide);
    let mut ok = true;
    for sprite in sprites {
        let polygons = faces
            .iter()
            .filter(|face| face.sprite == sprite)
            // Native view is above the scene. LiquidBlockRenderer's bottom
            // renders one-sided, while top + non-overlay sides are two-sided.
            .filter(|face| face.normal[1] >= 0)
            .map(|face| {
                ModelPolygon::new(
                    std::array::from_fn(|i| {
                        ModelVertex::new(face.xyz[i].map(|v| v * 16.), face.uv[i][0], face.uv[i][1])
                    }),
                    face.normal.map(|v| v as f32),
                )
            })
            .collect::<Vec<_>>();
        if !polygons.is_empty() {
            let part = ModelPart::new(polygons, Vec::new(), PartPose::ZERO);
            ok &= d.model_part(&part, sprite, tint);
        }
    }
    d.pop();
    ok
}
pub(super) fn draw_wheel(
    d: &mut dyn BlockEntityDrawContext,
    tick: u16,
    angle: f32,
    slide: [f32; 3],
) -> bool {
    let (Some(hub), Some(wheel)) = (
        crate::create::model_ref(HUB),
        crate::create::model_ref(WOODS[wood(tick)]),
    ) else {
        return false;
    };
    d.push();
    d.translate(slide);
    // West blockstate uses (-270° Y,-90° X); the OBJ's renderer instead
    // uses Catnip rotateToFaceVertical(WEST) = (-90° Y,+90° X).
    d.push();
    orient_west(d);
    let body = d.model(hub, u32::MAX).is_ok();
    d.pop();
    d.rotate_about([1., 0., 0.], angle + 22.5, [0.5; 3]);
    d.rotate_about([0., 1., 0.], -90., [0.5; 3]);
    d.rotate_about([1., 0., 0.], 90., [0.5; 3]);
    let animated = d.model(wheel, u32::MAX).is_ok();
    d.pop();
    body && animated && super::bounds::wheel(d,&WATER,tick,WHEEL)
}
fn orient_west(d: &mut dyn BlockEntityDrawContext) {
    d.rotate_about([0., 1., 0.], -270., [0.5; 3]);
    d.rotate_about([1., 0., 0.], -90., [0.5; 3]);
}
pub(super) fn draw_scaffold(d: &mut dyn BlockEntityDrawContext, slide: [f32; 3]) -> bool {
    let Some(model) = crate::create::model_ref(SCAFFOLD_MODEL) else {
        return false;
    };
    d.push();
    d.translate(slide);
    let drawn = d.model(model, u32::MAX).is_ok();
    d.pop();
    drawn
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ordinary_item_loads_the_small_wheel_not_the_different_large_story_or_alias() {
        let ix=story::choices(SUBJECT).expect("small wheel");
        assert_eq!(ix.len(),1);
        assert_eq!(story::at_scene(ix[0]).unwrap().resource, WATER.resource);
        assert_eq!(story::at_scene(story::choices(super::super::bigwater::SUBJECT).unwrap()[0]).unwrap().resource,super::super::bigwater::STORY.resource);
        assert!(story::choices("physblock:qa_water_wheel").is_none());
        assert_eq!(models().count(),6);
        assert!(!WATER.steps.iter().any(|Step(_, a)| matches!(a, Action::Set(..))));
    }
    #[derive(Default)]
    struct ObserveDraw {
        parts: Vec<(String, ModelPart, u32)>,
        shifts: Vec<[f32; 3]>,
        depth: i32,
    }
    impl BlockEntityDrawContext for ObserveDraw {
        fn push(&mut self) {
            self.depth += 1;
        }
        fn pop(&mut self) {
            self.depth -= 1;
        }
        fn translate(&mut self, by: [f32; 3]) {
            self.shifts.push(by);
        }
        fn model_part(&mut self, p: &ModelPart, sprite: &str, tint: u32) -> bool {
            self.parts.push((sprite.to_owned(), p.clone(), tint));
            true
        }
    }
    #[test]
    fn real_model_part_keeps_rotated_uv_vertices_and_only_original_texture() {
        let f = Face {
            normal: [0, 1, 0],
            sprite: water_mesh::FLOW,
            xyz: [[0., 0.8, 0.], [0., 0.6, 1.], [1., 0.4, 1.], [1., 0.7, 0.]],
            uv: [[0.25, 0.5], [0.5, 0.75], [0.75, 0.5], [0.5, 0.25]],
        };
        let mut draw = ObserveDraw::default();
        assert!(draw_fluid(&mut draw, &[f], shift(260)));
        assert_eq!(draw.depth, 0);
        assert_eq!(draw.shifts, vec![[1., 0.5, -0.5]]);
        assert_eq!(draw.parts.len(), 1);
        let (name, part, tint) = &draw.parts[0];
        assert_eq!((name.as_str(), *tint), (water_mesh::FLOW, 0x3f76e4));
        for (i, v) in part.polygons[0].vertices.iter().enumerate() {
            assert_eq!(v.pos, f.xyz[i].map(|p| p * 16.));
            assert_eq!([v.u, v.v], f.uv[i]);
        }
    }
    #[test]
    fn authored_phase_finish_and_recolor_are_local() {
        for (tick, rpm) in [
            (0, 0.),
            (44, 0.),
            (45, -8.),
            (249, -8.),
            (250, 0.),
            (385, 0.),
            (386, -8.),
        ] {
            assert_eq!(story::phase(&WATER, WHEEL, tick).1, rpm);
            assert_eq!(story::phase(&WATER, [1, 2, 2], tick).1, rpm);
        }
        assert_eq!(
            story::phase(&WATER, WHEEL, 250).0,
            story::phase(&WATER, WHEEL, 386).0
        );
        assert!((angle(6, -8.) + 14.4).abs() < 1e-5);
        assert_eq!(angle(987, 0.), 0.);
        assert_eq!(shift(245), [0.; 3]);
        assert_eq!(shift(260), [1., 0.5, -0.5]);
        assert_eq!(shift(376), [1., 0.5, -0.5]);
        assert_eq!(shift(391), [0.; 3]);
        assert_eq!(
            [0, 261, 262, 308, 309, 355, 356, 391].map(wood),
            [0, 0, 1, 1, 2, 2, 3, 3]
        );
    }
}
