// The real BlockPart entry point over SDK-owned event/state values, without a game process.
use super::*;
use mod_api::{
    BlockPos, BlockStateRecord, Direction, LevelDimension, LevelHost, PlacementContext,
    StateForPlacementEvent,
};
use std::cell::RefCell;

#[derive(Default)]
struct Level {
    states: RefCell<Vec<String>>,
    cells: std::collections::HashMap<[i32; 3], String>,
}
impl LevelHost for Level {
    fn block_state(&self, pos: [i32; 3]) -> Option<BlockState> {
        self.block_state_id(self.cells.get(&pos).map_or("minecraft:air", String::as_str))
    }
    fn state_string(&self, state: BlockState) -> Option<String> {
        self.states
            .borrow()
            .get(usize::from(state.ordinal()))
            .cloned()
    }
    fn block_state_id(&self, name: &str) -> Option<BlockState> {
        let mut states = self.states.borrow_mut();
        let i = states.iter().position(|s| s == name).unwrap_or_else(|| {
            states.push(name.to_owned());
            states.len() - 1
        });
        Some(
            BlockStateRecord::new(
                mod_api::__private::parts_installation::block_key(1),
                i.try_into().unwrap(),
            )
            .into(),
        )
    }
}
fn place(
    name: &str,
    yaw: f32,
    pitch: f32,
    face: Direction,
    crouch: bool,
    cells: &[([i32; 3], &str)],
    source: bool,
) -> String {
    let mut l = Level::default();
    for &(p, s) in cells {
        l.cells.insert(p, s.to_owned());
    }
    let mut c = PlacementContext::new(BlockPos::new(0, 0, 0), face, None);
    let [dx, dy, dz] = face.normal();
    c.hit_pos = BlockPos::new(-dx, -dy, -dz);
    c.yaw = yaw;
    c.pitch = pitch;
    c.sneaking = crouch;
    let water = mod_api::__private::parts_installation::fluid_key(1);
    let fluid = mod_api::__private::fluid_state(
        if source {
            water
        } else {
            mod_api::__private::parts_installation::fluid_key(0)
        },
        if source { 8 } else { 0 },
        false,
        source,
    );
    let mut event = StateForPlacementEvent {
        dimension: LevelDimension::Overworld,
        state: l.block_state_id(name).unwrap(),
        context: &c,
        fluid,
    };
    let placed = Kinetic
        .state_for_placement(&l, &mut event)
        .expect("Create handler, not template fallback")
        .expect("legal placement");
    l.state_string(placed).unwrap()
}
const MOTOR: &str = "create:creative_motor[facing=up,rpm=p16]";
const SHAFT: &str = "create:shaft[axis=y,waterlogged=false]";
const FACES: [Direction; 6] = [
    Direction::Down,
    Direction::Up,
    Direction::North,
    Direction::South,
    Direction::West,
    Direction::East,
];
#[test]
fn placement_real_hook_all_faces_look_shift_and_neighbors() {
    for (yaw, pitch, look) in [
        (0., 0., IVec3::Z),
        (90., 0., IVec3::NEG_X),
        (-90., 0., IVec3::X),
        (180., 0., IVec3::NEG_Z),
        (34., 80., IVec3::NEG_Y),
        (0., -75., IVec3::Y),
        (135., 0., IVec3::NEG_Z),
        (-135., 0., IVec3::NEG_Z),
        (0., 45., IVec3::Z),
        (0., -45., IVec3::Z),
    ] {
        let ax = ["x", "y", "z"][kinetics::axis_sign(look).0];
        for f in FACES {
            for sneak in [false, true] {
                let motor = place(MOTOR, yaw, pitch, f, sneak, &[], false);
                assert_eq!(
                    kinetics::prop(&motor, "facing"),
                    Some(plotsrv::direction_name(if sneak { look } else { -look })),
                    "motor yaw={yaw} pitch={pitch} {f:?}"
                );
                assert_eq!(kinetics::prop(&motor, "rpm"), Some("p16"));
                assert_eq!(
                    kinetics::prop(&place(SHAFT, yaw, pitch, f, sneak, &[], false), "axis"),
                    Some(ax)
                );
                let x = [([1, 0, 0], "create:shaft[axis=x,waterlogged=false]")];
                let faxis = ["x", "y", "z"][kinetics::axis_sign(mech::face_vec(f)).0];
                assert_eq!(
                    kinetics::prop(&place(SHAFT, yaw, pitch, f, sneak, &x, false), "axis"),
                    Some(if sneak { faxis } else { "x" })
                );
                assert_eq!(
                    kinetics::prop(&place(MOTOR, yaw, pitch, f, sneak, &x, false), "facing"),
                    Some(plotsrv::direction_name(if sneak { look } else { IVec3::X }))
                );
                let conflict = [x[0], ([0, 0, 1], "create:shaft[axis=z,waterlogged=false]")];
                assert_eq!(
                    kinetics::prop(
                        &place(SHAFT, yaw, pitch, f, sneak, &conflict, false),
                        "axis"
                    ),
                    Some(ax)
                );
                assert_eq!(
                    kinetics::prop(
                        &place(MOTOR, yaw, pitch, f, sneak, &conflict, false),
                        "facing"
                    ),
                    Some(plotsrv::direction_name(if sneak { look } else { -look }))
                );
            }
        }
    }
}
#[test]
fn placement_face_exceptions_and_wet_shaft() {
    let fan = "create:encased_fan[facing=up]";
    for f in FACES {
        let v = mech::face_vec(f);
        let behind = ((-v).to_array(), "create:chute");
        let ahead = (v.to_array(), "create:smart_chute");
        for sneak in [false, true] {
            for (cells, want) in [
                (vec![behind], -v),
                (vec![ahead], v),
                (vec![ahead, behind], -v),
            ] {
                assert_eq!(
                    kinetics::prop(&place(fan, 90., 0., f, sneak, &cells, false), "facing"),
                    Some(plotsrv::direction_name(want))
                );
            }
            assert_eq!(
                kinetics::prop(
                    &place(
                        fan,
                        0.,
                        0.,
                        f,
                        sneak,
                        &[([1, 0, 0], "create:shaft[axis=x]")],
                        false
                    ),
                    "facing"
                ),
                Some(if sneak { "east" } else { "west" })
            );
            assert_eq!(
                kinetics::prop(
                    &place("create:cogwheel[axis=x]", 0., 0., f, sneak, &[], false),
                    "axis"
                ),
                Some(["x", "y", "z"][kinetics::axis_sign(v).0])
            );
        }
    }
    crate::mech::seed_test_water_for_placement();
    assert_eq!(
        place(SHAFT, 0., 0., Direction::Up, false, &[], true),
        "create:shaft[axis=z,waterlogged=true]"
    );
}
#[test]
fn placement_audited_kinetic_families_use_look_without_forcing_cog_or_click_helpers() {
    let shafts = [
        "shaft",
        "powered_shaft",
        "flywheel",
        "crushing_wheel",
        "gearshift",
        "clutch",
        "andesite_encased_shaft",
        "brass_encased_shaft",
        "andesite_encased_cogwheel",
        "brass_encased_cogwheel",
        "andesite_encased_large_cogwheel",
        "brass_encased_large_cogwheel",
        "encased_chain_drive",
        "adjustable_chain_gearshift",
    ];
    let dirs = [
        "creative_motor",
        "encased_fan",
        "mechanical_bearing",
        "windmill_bearing",
        "clockwork_bearing",
        "mechanical_drill",
        "gantry_shaft",
        "water_wheel",
    ];
    for (yaw, pitch, axis, back) in [
        (0., 0., "z", "north"),
        (-90., 0., "x", "west"),
        (60., -73., "y", "down"),
    ] {
        for face in FACES {
            for path in shafts {
                let input = format!("create:{path}[axis=y]");
                assert_eq!(
                    kinetics::prop(&place(&input, yaw, pitch, face, false, &[], false), "axis"),
                    Some(axis),
                    "{path}, {face:?}"
                );
            }
            for path in dirs {
                let input = format!("create:{path}[facing=up]");
                assert_eq!(
                    kinetics::prop(
                        &place(&input, yaw, pitch, face, false, &[], false),
                        "facing"
                    ),
                    Some(back),
                    "{path}, {face:?}"
                );
            }
        }
    }
}
