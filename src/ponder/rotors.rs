//! Internal render carrier for pinned Horizon's GUI Scene. Its native
//! collector draws both baked faces and a BE even for ENTITYBLOCK_ANIMATED.
use crate::kinetics::{self, Kind};
use mod_api::{
    BlockEntityDrawContext, BlockEntityPart, BlockEntitySubmitEvent, BlockState, ClientHost,
    Identifier, SceneBlock, SceneBlockEntity, SceneView,
};
use rapier3d_f64::glamx::IVec3;
use std::{cell::RefCell, collections::BTreeMap, sync::Arc};

pub(crate) const CARRIER: &str = "physblock:ponder_scene_rotor";
const SHAFT: &str = "create:block/shaft";
const SMALL: &str = "create:block/cogwheel";
const LARGE_TEETH: &str = "create:block/large_cogwheel_shaftless";
pub(crate) const LARGE_HUB: &str = "create:block/cogwheel_shaft";

pub(super) fn register(r: &mut dyn mod_api::Registrar) {
    let kind = r.block_entity_type(CARRIER).blocks(&[CARRIER]).build();
    if let Err(e) = r.block_entity_part(&kind, Carrier) {
        eprintln!("physblock: Ponder scene rotor carrier cannot submit: {e:?}");
    }
}

#[derive(Clone, Copy)]
pub(super) struct Rotor {
    kind: Kind,
    axis: usize,
}
impl Rotor {
    pub(super) fn from_block(state: &str, node: kinetics::Node) -> Option<Self> {
        // Other kinds of shaft, e.g. the metal girder and powered shaft, may
        // have static geometry of their own. Only three whole rotors qualify.
        matches!(
            (kinetics::block_of(state), node.kind),
            ("create:shaft", Kind::Shaft)
                | ("create:cogwheel", Kind::Cog)
                | ("create:large_cogwheel", Kind::LargeCog)
        )
        .then_some(Self {
            kind: node.kind,
            axis: node.axis,
        })
    }

    fn parts(self, cell: [i32; 3], angle: f32) -> impl Iterator<Item = Part> {
        let o = kinetics::phase(self.kind, self.axis, IVec3::from_array(cell));
        let baked = kinetics::axis_turns(self.axis);
        let baked = [-(baked.1 as f32), -(baked.0 as f32)];
        // CachedBuffers.partialFacingVertical(..., positive face): Y then X.
        let partial = [[90., 90.], [0., 0.], [0., 90.]][self.axis];
        let model = match self.kind {
            Kind::Shaft => SHAFT,
            Kind::Cog => SMALL,
            Kind::LargeCog => LARGE_TEETH,
            _ => unreachable!("non-rotor put in scene carrier"),
        };
        [
            Some(Part {
                model,
                turn_yx: if self.kind == Kind::LargeCog {
                    partial
                } else {
                    baked
                },
                angle: angle + o,
            }),
            (self.kind == Kind::LargeCog).then(|| Part {
                model: LARGE_HUB,
                turn_yx: partial,
                angle: angle + kinetics::phase(Kind::Shaft, self.axis, IVec3::from_array(cell)),
            }),
        ]
        .into_iter()
        .flatten()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Part {
    model: &'static str,
    turn_yx: [f32; 2],
    angle: f32,
}

pub(super) fn carrier(pos: [i32; 3], empty: BlockState) -> SceneBlock {
    let id = Identifier::parse(CARRIER).expect("fixed Ponder carrier id");
    SceneBlock::new(
        pos,
        empty,
        Some(SceneBlockEntity::new(id, Default::default())),
    )
}

// All pieces come from the checked, immutable scene snapshot, not gameplay.
#[derive(Clone)]
pub(super) enum Piece {
    Water(Vec<super::water_mesh::Face>, [f32; 3]),
    // The native clock hashes block locations/states and their BE seeds.
    // Keep the actual neutral carrier alive when its fluid is already in the
    // same scene's textured batch; no duplicate mesh and no particle reset.
    WaterInSharedBatch,
    FanBird{art:Arc<mod_api::ModelPart>,tick:u16,clock:u32,variant:usize},
    CogCase(super::cogcase::Case,[f32;3]),
    BigWaterStrip(mod_api::BlockKey,([f32;3],[f32;3])),
    BigWaterWheel{tick:u16,slide:[f32;3]},
    WaterWheel { tick: u16, slide: [f32; 3] },
    WaterScaffold([f32; 3]),
    Rotor(Rotor, [f32; 3]),
    SectionRotor { rotor: Rotor, shift: [f32;3], turn_x: f32 },
    Gearbox { slide: [f32; 3], tick: u16 },
    Belt { art: Arc<super::belt::Art>, belt: kinetics::Belt, view: SceneView, degrees: f32, slide: [f32; 3] },
}
pub(super) type Rotors = BTreeMap<[i32; 3], Piece>;
struct Frame {
    pending: Rotors,
    pulse: Option<[i32;3]>,
    ok: bool,
}
thread_local! {
    static FRAME: RefCell<Option<Frame>> = const { RefCell::new(None) };
}

/// Narrow dynamic dispatch scope: no actual placement, no editable/saved data,
/// no authority from BE NBT, no submission outside this exact Ponder draw.
#[cfg(test)]
fn with_frame(rotors:Rotors,run:impl FnOnce()->bool)->bool { with_frame_and_pulse(rotors,None,run) }
pub(super) fn with_frame_and_pulse(rotors: Rotors, pulse:Option<[i32;3]>, run: impl FnOnce() -> bool) -> bool {
    struct Restore(Option<Frame>);
    impl Drop for Restore {
        fn drop(&mut self) {
            FRAME.with(|cell| cell.replace(self.0.take()));
        }
    }
    let _restore = Restore(FRAME.with(|cell| {
        cell.replace(Some(Frame {
            pending: rotors,
            pulse,
            ok: true,
        }))
    }));
    if !run() {
        return false;
    }
    FRAME.with(|cell| {
        cell.borrow()
            .as_ref()
            .is_some_and(|s| s.ok && s.pending.is_empty() && s.pulse.is_none())
    })
}

pub(super) fn submitted_pulse(pos:[i32;3],ok:bool) { submitted_actor(pos,ok); }
// Only one required ordinary BE in the current scene (either a pulse gauge or the fan), distinct from carriers.
pub(super) fn submitted_actor(pos:[i32;3],ok:bool) {
    FRAME.with(|f| {
        if let Some(state)=f.borrow_mut().as_mut() { state.ok &= state.pulse.take()==Some(pos) && ok; }
    })
}

pub(super) fn reject_draw() {
    FRAME.with(|frame| {
        if let Some(f) = frame.borrow_mut().as_mut() { f.ok = false; }
    });
}

#[test]
fn pulse_omission_double_submission_and_wrong_loc_do_not_become_a_visual_success() {
    let pos=[2,1,2];
    let run=|f:fn()->bool| with_frame_and_pulse(Rotors::new(),Some(pos),f);
    assert!(!run(|| true));
    assert!(!run(||{submitted_pulse([1,1,2],true);true}));
    assert!(!run(||{submitted_pulse([2,1,2],false);true}));
    assert!(!run(||{submitted_pulse([2,1,2],true);submitted_pulse([2,1,2],true);true}));
    assert!(run(||{submitted_pulse([2,1,2],true);true}));
}

struct Carrier;
#[mod_api::horizon_part]
impl mod_api::BlockPart for Carrier {}
#[mod_api::horizon_part]
impl BlockEntityPart for Carrier {
    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut BlockEntitySubmitEvent<'_>) {
        if e.block != CARRIER || e.entity.id() != CARRIER {
            return;
        }
        if super::show::submit(host, e.pos, &mut *e.draw) {
            return;
        }
        let Some((angle, _)) = super::kinetic_pose(e.pos) else {
            return;
        };
        let rotor = FRAME.with(|frame| {
            let mut f = frame.borrow_mut();
            let f = f.as_mut()?;
            let rotor = f.pending.remove(&e.pos);
            f.ok &= rotor.is_some();
            rotor
        });
        let ok = match rotor {
            Some(Piece::BigWaterStrip(key,offsets)) => super::bigwater::draw_strip(e.draw,key,offsets),
            Some(Piece::BigWaterWheel{tick,slide}) => super::bigwater::draw(e.draw,tick,angle,slide),
            Some(Piece::CogCase(case,slide)) => case.draw(e.draw,e.pos,angle,slide),
            Some(Piece::WaterInSharedBatch) => true,
            Some(Piece::FanBird{art,tick,clock,variant})=>super::fan::bird_draw(e.draw,&art,tick,clock,variant),
            Some(Piece::Water(faces, shift)) => super::water::draw_fluid(e.draw, &faces, shift),
            Some(Piece::WaterWheel { tick, slide }) => super::water::draw_wheel(e.draw, tick, angle, slide),
            Some(Piece::WaterScaffold(slide)) => super::water::draw_scaffold(e.draw, slide),
            Some(Piece::Rotor(r, slide)) => draw_rotor(e.draw, r, e.pos, angle, slide),
            Some(Piece::SectionRotor { rotor, shift, turn_x }) => {
                e.draw.push();
                e.draw.translate(shift);
                if turn_x != 0. {
                    let local = std::array::from_fn(|i| crate::ponder_story::COG_PIVOT[i] - e.pos[i] as f32);
                    e.draw.rotate_about([1.,0.,0.],turn_x,local);
                }
                let ok = draw_rotor_model_in_pose(e.draw,rotor,e.pos,angle);
                e.draw.pop();
                ok
            },
            Some(Piece::Gearbox { slide, tick }) => draw_gearbox(e.draw, e.pos, slide, tick),
            Some(Piece::Belt { art, belt, view, degrees, slide }) =>
                super::belt::draw(e.draw, &art, belt, e.pos, view, degrees, slide),
            None => false,
        };
        if !ok {
            reject_draw();
        }
    }
}

/// Original source-relative four ports. Native Ponder must not use the
/// world default gearbox phase/sign convention or read neighbouring blocks.
fn draw_gearbox(draw: &mut dyn BlockEntityDrawContext, pos: [i32; 3], slide: [f32; 3], tick: u16) -> bool {
    let (Some(body), Some(shaft)) = (
        crate::create::model_ref("create:block/gearbox/block"),
        crate::create::model_ref("create:block/shaft_half"),
    ) else { return false };
    draw.push();
    if slide != [0.; 3] {
        draw.translate(slide);
    }
    let mut ok = draw.model(body, u32::MAX).is_ok();
    for (axis, sign, rpm) in crate::ponder_story::GEARBOX_RPM {
        let mut turn = [0.; 3];
        turn[axis] = 1.;
        let phase = kinetics::phase(Kind::Shaft, axis, IVec3::from_array(pos));
        draw.push();
        draw.rotate_about(turn, rpm * 0.3 * f32::from(tick) + phase, [0.5; 3]);
        for (i, deg) in kinetics::turn_steps(kinetics::facing_turns_south(axis, sign)) {
            if deg != 0. {
                let mut vector = [0.; 3];
                vector[i] = 1.;
                draw.rotate_about(vector, deg, [0.5; 3]);
            }
        }
        ok &= draw.model(shaft, u32::MAX).is_ok();
        draw.pop();
    }
    draw.pop();
    ok
}

/// The two-piece source section already has an outer transform. Use
/// the local pose matrix (rather than global spin slots) under that pivot.
fn draw_rotor_model_in_pose(draw: &mut dyn BlockEntityDrawContext, rotor: Rotor, loc: [i32; 3], angle: f32) -> bool {
    let mut axis = [0.;3];
    axis[rotor.axis] = 1.;
    let mut ok = true;
    for part in rotor.parts(loc,angle) {
        let Some(model) = crate::create::model_ref(part.model) else { return false };
        draw.push();
        draw.rotate_about(axis,part.angle,[0.5;3]);
        for (vector, degrees) in [[0.,1.,0.],[1.,0.,0.]].into_iter().zip(part.turn_yx) {
            if degrees != 0. { draw.rotate_about(vector,degrees,[0.5;3]); }
        }
        ok &= draw.model(model,u32::MAX).is_ok();
        draw.pop();
    }
    ok
}

fn draw_rotor(
    draw: &mut dyn BlockEntityDrawContext,
    rotor: Rotor,
    loc: [i32; 3],
    angle: f32,
    slide: [f32; 3],
) -> bool {
    let mut axis = [0.0; 3];
    axis[rotor.axis] = 1.0;
    let mut ok = true;
    for part in rotor.parts(loc, angle) {
        let Some(model) = crate::create::model_ref(part.model) else {
            ok = false;
            continue;
        };
        let moving = slide != [0.; 3];
        if !moving {
            draw.spin(axis, [0.5; 3], 0., part.angle);
        }
        draw.push();
        if moving {
            // Compose offset before this part's local spin about its own
            // centre. Native draw.spin pivots around the integer cell.
            draw.translate(slide);
            draw.rotate_about(axis, part.angle, [0.5; 3]);
        }
        for (dir, degrees) in [[0., 1., 0.], [1., 0., 0.]].into_iter().zip(part.turn_yx) {
            if degrees != 0. {
                draw.rotate_about(dir, degrees, [0.5; 3]);
            }
        }
        // Standalone model uses the GUI atlas, not terrain-array UV layers.
        ok &= draw.model(model, u32::MAX).is_ok();
        draw.pop();
    }
    draw.still();
    ok
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn original_rotors_are_single_assemblies_with_split_large_pinion_phase() {
        let parts =
            |kind, axis, cell, angle| Rotor { kind, axis }.parts(cell, angle).collect::<Vec<_>>();
        let shaft = parts(Kind::Shaft, 0, [4, 1, 2], 48.);
        assert_eq!(
            shaft,
            [Part {
                model: SHAFT,
                turn_yx: [-90., -90.],
                angle: 48.
            }]
        );
        let small = parts(Kind::Cog, 0, [5, 1, 2], 48.);
        assert_eq!(
            small,
            [Part {
                model: SMALL,
                turn_yx: [-90., -90.],
                angle: 48.
            }]
        );
        let large = parts(Kind::LargeCog, 0, [5, 0, 1], -32.);
        assert_eq!(
            large,
            [
                Part {
                    model: LARGE_TEETH,
                    turn_yx: [90., 90.],
                    angle: -20.75
                },
                Part {
                    model: LARGE_HUB,
                    turn_yx: [90., 90.],
                    angle: -32.
                },
            ]
        );
        let row = parts(Kind::LargeCog, 2, [1, 1, 2], 12.);
        assert_eq!(row[0].angle, row[1].angle);
        assert_eq!(row[0].angle, 34.5);
        let neighboring = parts(Kind::Cog, 0, [0, 2, 2], 0.);
        assert_eq!(neighboring[0].angle, 22.5);
    }

    #[test]
    fn missing_carrier_submission_fails_cleanly_and_never_leaks_render_scope() {
        let one = BTreeMap::from([(
            [5, 0, 1],
            Piece::Rotor(Rotor {
                kind: Kind::LargeCog,
                axis: 0,
            }, [0.; 3]),
        )]);
        assert!(!with_frame(one.clone(), || true));
        assert!(!with_frame(one.clone(), || false));
        assert!(with_frame(one, || {
            assert!(with_frame(Rotors::new(), || true));
            FRAME.with(|slot| slot.borrow_mut().as_mut().unwrap().pending.clear());
            true
        }));
        assert!(FRAME.with(|slot| slot.borrow().is_none()));
    }

    #[test]
    fn gui_carrier_is_not_a_playable_block_and_has_no_baked_faces() {
        let def = include_str!("../../data/physblock/horizon/block/ponder_scene_rotor.json");
        let state = include_str!("../../assets/physblock/blockstates/ponder_scene_rotor.json");
        let model = include_str!("../../assets/physblock/models/block/ponder_scene_rotor.json");
        assert!(def.contains("\"item\": false"));
        assert!(def.contains("\"render_shape\": \"INVISIBLE\""));
        assert_eq!(def.matches("\"default\": []").count(), 2);
        assert!(state.contains("physblock:block/ponder_scene_rotor"));
        assert!(model.contains("\"elements\": []"));
    }
}
