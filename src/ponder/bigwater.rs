//! Large Water Wheel is a different original Ponder method/template, not an alias.
//! A render-only moving five-block strip briefly covers the future wheel trench.
//! All water remains the seven real source cells; structural proxy blocks are invisible.
use super::water_mesh::Cell;
use crate::ponder_story::{self as st, Action as A, Area, Step as S, Story};
use mod_api::{BlockEntityDrawContext, BlockKey, BlockState, ClientHost, Identifier};
use std::collections::BTreeMap;
type Pos = [i32; 3];
pub(crate) const HASH: [u8; 32] = [
    0x2a, 0x8a, 0x24, 0x1a, 0x2e, 0x78, 0xb5, 0xae, 0xb7, 0x52, 0x3f, 0x8a, 0x60, 0xf9, 0xdd, 0x98,
    0x65, 0xfa, 0xda, 0xd2, 0x21, 0x82, 0xb3, 0xc6, 0xc9, 0x85, 0x80, 0x78, 0xda, 0x1e, 0x4d, 0xe6,
];
pub(crate) const MODELS: [&str; 4] = [
    "physblock:block/ponder/large_water_wheel/spruce",
    "physblock:block/ponder/large_water_wheel/crimson",
    "physblock:block/ponder/large_water_wheel/birch",
    "physblock:block/ponder/large_water_wheel/jungle",
];
const ITEMS: [&str; 3] = [
    "minecraft:crimson_planks",
    "minecraft:birch_planks",
    "minecraft:jungle_planks",
];
pub(crate) const SUBJECT: &str = "create:large_water_wheel";
pub(super) const WHEEL: Pos = [3, 1, 2];
const GAUGE: Pos = [1, 1, 2];
const RIGHT: [f32; 3] = [3.5, 3., 3.5]; // top of centre block.south().above()
const ALL: Area = Area([0; 3], [15; 3]);
const fn show(t: u16, p: Pos, q: Pos) -> S {
    S(t, A::Show(Area(p, q), [0, -1, 0]))
}
const fn single(t: u16, p: Pos) -> S {
    show(t, p, p)
}
const fn base(a: Pos, b: Pos) -> S {
    S(0, A::Show(Area(a, b), [0, 1, 0]))
}
pub(crate) const STORY: Story = Story {
    id: "large_water_wheel",
    resource: "create:ponder/large_water_wheel.nbt",
    ticks: 574,
    steps: &[
        // Exact layer 0 minus [3,0,0]: do not reveal lower water before t170.
        base([0, 0, 0], [2, 0, 4]),
        base([3, 0, 1], [3, 0, 4]),
        base([4, 0, 0], [4, 0, 4]),
        S(0, A::Spin(ALL, -4.)),
        show(10, [3, 1, 3], [3, 2, 3]),
        S(10, A::Spin(ALL, 0.)),
        single(15, GAUGE),
        single(20, [2, 1, 2]),
        single(25, WHEEL),
        single(30, [4, 1, 2]),
        single(45, [3, 3, 3]),
        single(50, [3, 3, 2]),
        single(55, [3, 3, 1]),
        S(55, A::Spin(ALL, -4.)),
        S(55, A::Success(GAUGE)),
        S(55, A::RotationSpeed(WHEEL, 0, -4.)),
        S(
            55,
            A::Speak {
                len: 60,
                key: "text_1",
                at: [3.5, 2., 2.5],
            },
        ),
        S(
            65,
            A::Outline(80, 0xff0084ff, [2.875, 3., 1.], [4.125, 3.25, 4.]),
        ),
        S(
            70,
            A::Outline(75, 0xff0084ff, [2.875, 0., 0.75], [4.125, 3., 1.]),
        ),
        S(
            75,
            A::Outline(70, 0xff0084ff, [2.875, -0.25, 1.], [4.125, 0., 4.]),
        ),
        S(
            80,
            A::Outline(65, 0xff0084ff, [2.875, 0., 4.], [4.125, 3., 4.25]),
        ),
        S(155, A::Marker),
        single(155, [3, 3, 0]),
        single(160, [3, 2, 0]),
        single(165, [3, 1, 0]),
        single(170, [3, 0, 0]),
        S(
            180,
            A::Cue {
                len: 50,
                key: "text_2",
                at: [3.5, 1.5, 2.],
                tint: Some(0xffff5d6c),
                keyframe: false,
            },
        ),
        S(
            270,
            A::Cue {
                len: 70,
                key: "text_3",
                at: [1.5, 1.5, 2.],
                tint: Some(0xffeeeeee),
                keyframe: true,
            },
        ),
        S(
            348,
            A::Cue {
                len: 60,
                key: "text_4",
                at: [1., 1.5, 2.5],
                tint: Some(0xffeeeeee),
                keyframe: false,
            },
        ),
        S(428, A::Marker),
        S(433, A::Spin(ALL, 0.)),
        S(
            438,
            A::RightClick {
                len: 20,
                item: ITEMS[0],
                at: RIGHT,
                down: true,
            },
        ),
        S(
            445,
            A::Cue {
                len: 50,
                key: "text_5",
                at: [3., 2.5, 3.5],
                tint: Some(0xff5f6caf),
                keyframe: false,
            },
        ),
        S(
            485,
            A::RightClick {
                len: 20,
                item: ITEMS[1],
                at: RIGHT,
                down: true,
            },
        ),
        S(
            532,
            A::RightClick {
                len: 20,
                item: ITEMS[2],
                at: RIGHT,
                down: true,
            },
        ),
        S(569, A::Spin(ALL, -4.)),
        S(569, A::Success(GAUGE)),
    ],
};
pub(crate) fn preflight(h: &dyn ClientHost) -> Option<()> {
    for k in MODELS {
        crate::create::model_ref(k)?;
    }
    for k in ITEMS.into_iter().chain([SUBJECT]) {
        h.item_key(&Identifier::parse(k).ok()?)?;
    }
    for k in ["minecraft:snow_block", "minecraft:white_concrete"] {
        h.block_key(k)?;
    }
    h.block_state_id(super::rotors::CARRIER)?;
    Some(())
}
pub(super) fn level(pos: Pos) -> Option<u8> {
    match pos {
        [3, 0..=2, 0] => Some(8),
        [3, 3, 0] => Some(2),
        [3, 3, 1] => Some(1),
        [3, 3, 2 | 3] => Some(0),
        _ => None,
    }
}
pub(super) fn shift(t: u16) -> [f32; 3] {
    let fraction = |start| f32::from(t.saturating_sub(start).min(15)) / 15.;
    let d = fraction(428) - fraction(559);
    [d, d / 2., -d / 2.]
}
pub(super) fn cells(
    h: &dyn ClientHost,
    blocks: &BTreeMap<Pos, BlockState>,
    t: u16,
) -> BTreeMap<Pos, Cell> {
    blocks
        .iter()
        .filter_map(|(&p, &state)| {
            let (_, fade) = st::reveal_track(&STORY, p, f32::from(t))?;
            if fade == 0. {
                return None;
            }
            if let Some(l) = level(p) {
                return Some((p, Cell::Water(l)));
            }
            if t >= 428 {
                return None;
            }
            let name = h.block_state_string(state)?;
            matches!(
                crate::kinetics::block_of(&name),
                "minecraft:snow_block" | "minecraft:white_concrete" | "minecraft:dark_oak_planks"
            )
            .then_some((p, Cell::Full))
        })
        .collect()
}
pub(super) fn wood(t: u16) -> usize {
    [445, 492, 539].iter().filter(|&&a| a <= t).count()
}
pub(super) fn draw(
    d: &mut dyn BlockEntityDrawContext,
    t: u16,
    angle: f32,
    slide: [f32; 3],
) -> bool {
    let Some(model) = crate::create::model_ref(MODELS[wood(t)]) else {
        return false;
    };
    d.push();
    d.translate(slide);
    // Positive X (EAST), not WEST as on the small wheel. The phase offset for
    // X at [3,1,2] is zero because y+z is odd. Own OBJ includes its axle.
    d.rotate_about([1., 0., 0.], angle, [0.5; 3]);
    d.rotate_about([0., 1., 0.], 90., [0.5; 3]);
    d.rotate_about([1., 0., 0.], 90., [0.5; 3]);
    let ok = d.model(model, u32::MAX).is_ok();
    d.pop();
    ok && super::bounds::wheel(d,&STORY,t,WHEEL)
}
pub(super) fn strip(p: Pos) -> bool {
    matches!(p, [1, 0, 0..=4])
}
pub(super) fn strip_offsets(t: u16) -> Option<([f32; 3], [f32; 3])> {
    if t == 0 || t >= 30 {
        return None;
    }
    let show = 1. - f32::from(t.min(15)) / 15.;
    let hide = f32::from(t.saturating_sub(15).min(15)) / 15.;
    let anchored = [0., -0.5 * show * show, 0.];
    let independent = [2., anchored[1] - 0.5 * hide * hide, 0.];
    Some((anchored, independent))
}
pub(super) fn draw_strip(
    d: &mut dyn BlockEntityDrawContext,
    key: BlockKey,
    offsets: ([f32; 3], [f32; 3]),
) -> bool {
    let mut ok = true;
    for shift in [offsets.0, offsets.1] {
        d.push();
        d.translate(shift);
        ok &= crate::client::draw_block(d, key, &[]);
        d.pop();
    }
    ok
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn seven_liquid_cells_are_revealed_in_the_authored_order_and_small_wheel_is_not_substituted() {
        let levels = [
            ([3, 3, 3], 0, 45),
            ([3, 3, 2], 0, 50),
            ([3, 3, 1], 1, 55),
            ([3, 3, 0], 2, 155),
            ([3, 2, 0], 8, 160),
            ([3, 1, 0], 8, 165),
            ([3, 0, 0], 8, 170),
        ];
        for (p, l, t) in levels {
            assert_eq!(level(p), Some(l));
            assert!(!st::revealed(&STORY, p, t - 1));
            assert!(st::revealed(&STORY, p, t));
        }
        // On a detached fluid section absent neighbours really are air. Adjacent
        // source/top/falling cell faces still cull each other instead of drawing 7 cubes.
        let world = |p| level(p).map(Cell::Water).unwrap_or(Cell::Air);
        for (p, _, _) in levels {
            let mesh = super::super::water_mesh::mesh(p, world);
            assert!(!mesh.is_empty());
            for face in &mesh {
                let n = face.normal;
                let q = std::array::from_fn(|i| p[i] + n[i]);
                assert!(
                    level(q).is_none(),
                    "an internal water face was rendered at {p:?}"
                );
            }
        }
        assert_eq!(level(WHEEL), None);
        assert_ne!(STORY.resource, super::super::water::WATER.resource);
        let ix = st::choices(SUBJECT).unwrap();
        assert_eq!(ix.len(), 1);
        assert_eq!(st::at_scene(ix[0]).unwrap().resource, STORY.resource);
    }
    #[test]
    fn immediate_markers_stay_distinct_from_delayed_caption_and_water_strip_uses_both_endpoints() {
        assert_eq!(
            super::super::source_progress(&STORY),
            (569, &[155, 276, 428][..])
        );
        let keys: Vec<_> = STORY
            .steps
            .iter()
            .filter_map(|&S(i, a)| match a {
                A::Marker => Some(i),
                A::Cue { keyframe: true, .. } => Some(i + 6),
                _ => None,
            })
            .collect();
        assert_eq!(keys, [155, 276, 428]);
        assert_eq!(STORY.ticks, 574);
        assert_eq!(shift(428), [0., 0., -0.]);
        assert_eq!(shift(443), [1., 0.5, -0.5]);
        assert_eq!(shift(559), [1., 0.5, -0.5]);
        assert_eq!(shift(574), [0., 0., -0.]);
        assert!((shift(569)[0] - 1. / 3.).abs() < 1e-6);
        assert_eq!(strip_offsets(0), None);
        assert_eq!(strip_offsets(15), Some(([0.; 3], [2., 0., 0.])));
        assert!(strip_offsets(29).unwrap().1[1] < -0.4);
        assert!(strip_offsets(30).is_none());
        assert_eq!(
            (
                strip([1, 0, 0]),
                strip([1, 0, 4]),
                strip([1, 0, 5]),
                strip([3, 0, 0])
            ),
            (true, true, false, false)
        );
    }
    #[test]
    fn authentic_single_large_model_no_duplicate_hub_and_three_texture_slots_change_in_four_materials()
     {
        assert_eq!([444, 445, 491, 492, 538, 539].map(wood), [0, 1, 1, 2, 2, 3]);
        for (t, rpm) in [
            (10, 0.),
            (54, 0.),
            (55, -4.),
            (432, -4.),
            (433, 0.),
            (568, 0.),
            (569, -4.),
        ] {
            assert_eq!(st::phase(&STORY, WHEEL, t).1, rpm);
            assert_eq!(st::phase(&STORY, GAUGE, t).1, rpm);
        }
        for &id in &MODELS {
            let leaf = id.split('/').next_back().unwrap();
            let json =
                std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(
                    format!("assets/physblock/models/block/ponder/large_water_wheel/{leaf}.json"),
                ))
                .unwrap();
            assert!(json.contains("create:models/block/large_water_wheel/waterwheel_large.obj"));
            assert!(!json.contains("extension") && !json.contains("water_wheel/water_wheel.obj"));
            assert!(
                json.contains("\"log_top\"")
                    && json.contains("\"log\"")
                    && json.contains("\"planks\"")
            );
        }
        // [3,1,2], X axis: unlike small wheel +22.5°, odd y+z makes phase zero.
        assert_eq!(
            crate::kinetics::phase(
                crate::kinetics::Kind::Shaft,
                0,
                rapier3d_f64::glamx::IVec3::from_array(WHEEL)
            ),
            0.
        );
    }
}
