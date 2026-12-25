//! A settled Ponder fluid contains at most seven original cells. Submit those
//! faces straight into Horizon's shared scene depth where safe, without model
//! tessellation per cell. A reveal lightmap or a rigid section cannot be expressed by the same
//! draw-with-quads API. In those frames retain the original single posed draw.
use super::{
    native_sections::PoseList,
    rotors::{Piece, Rotors},
    water_mesh::{Face, Pos},
};
use mod_api::{SceneBlock, SceneTexturedQuad};

fn face_at(pos: Pos, shift: [f32; 3], face: &Face) -> Option<SceneTexturedQuad> {
    // Vanilla's downward fluid face is one-sided and cannot be seen from
    // either original Water camera (35° above the scene); SDK quads are always
    // two-sided. The sides have the vanilla overworld cardinal shade.
    let factor = match face.normal {
        [0, 1, 0] => 1.,
        [0, 0, 1] | [0, 0, -1] => 0.8,
        [1, 0, 0] | [-1, 0, 0] => 0.6,
        _ => return None,
    };
    let rgb = [0x3f, 0x76, 0xe4].map(|c| (c as f32 * factor) as u32);
    let argb = (0xff << 24) | (rgb[0] << 16) | (rgb[1] << 8) | rgb[2];
    Some(SceneTexturedQuad::new(
        face.sprite,
        face.xyz
            .map(|p| std::array::from_fn(|i| (pos[i] as f32 + shift[i]) + p[i])),
        face.uv,
        argb,
    ))
}

pub(super) fn take(
    sections: &PoseList,
    shown: &[SceneBlock],
    rotors: &mut Rotors,
) -> Vec<SceneTexturedQuad> {
    if !sections.stationary()
        || shown
            .iter()
            .any(|b| b.light.is_some() && matches!(rotors.get(&b.pos), Some(Piece::Water(..))))
    {
        return Vec::new();
    }
    let mut out = Vec::new();
    for b in shown {
        let Some(piece @ Piece::Water(..)) = rotors.get_mut(&b.pos) else {
            continue;
        };
        let Piece::Water(faces, shift) = std::mem::replace(piece, Piece::WaterInSharedBatch) else {
            unreachable!()
        };
        out.extend(faces.iter().filter_map(|face| face_at(b.pos, shift, face)));
    }
    out
}

pub(super) fn draw(
    d: &mut dyn mod_api::DrawContext,
    rect: [f32; 4],
    scene: &mod_api::Scene,
    view: mod_api::SceneView,
    sections: &PoseList,
    water: &[SceneTexturedQuad],
) -> bool {
    if water.is_empty() {
        sections.draw(d, rect, scene, view)
    } else {
        sections.stationary() && d.draw_scene_with_quads(rect, scene, view, water).is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ponder::{bigwater, rotors, water, water_mesh};
    use mod_api::{BlockState, BlockStateRecord};

    fn state() -> BlockState {
        BlockStateRecord::new(mod_api::__private::parts_installation::block_key(1), 0).into()
    }
    fn dataset(large: bool) -> (Vec<SceneBlock>, Rotors, usize) {
        let level: fn(Pos) -> Option<u8> = if large { bigwater::level } else { water::level };
        let cells = (0..5)
            .flat_map(|x| (0..5).flat_map(move |y| (0..5).map(move |z| [x, y, z])))
            .filter(|p| level(*p).is_some())
            .collect::<Vec<_>>();
        let wheel = if large { bigwater::WHEEL } else { water::WHEEL };
        let mut shown = vec![rotors::carrier(wheel, state())];
        let mut rotors = Rotors::new();
        rotors.insert(wheel, Piece::WaterScaffold([0.; 3]));
        let translation = [0.375, 0.1875, -0.1875];
        let mut expected = 0;
        for p in cells {
            let polys = water_mesh::mesh(p, |p| {
                level(p)
                    .map(water_mesh::Cell::Water)
                    .unwrap_or(water_mesh::Cell::Air)
            });
            expected += polys.iter().filter(|q| q.normal[1] >= 0).count();
            rotors.insert(p, Piece::Water(polys, translation));
            shown.push(rotors::carrier(p, state()));
        }
        (shown, rotors, expected)
    }

    #[test]
    fn native_renderer_is_called_once_and_refused_faces_do_not_advance_another_path() {
        use mod_api::{DrawContext, Scene, SceneError, SceneView, SceneWithQuadsError};
        struct Recorder {
            calls: usize,
            reject: bool,
        }
        impl DrawContext for Recorder {
            fn draw_scene_with_quads(
                &mut self,
                _: [f32; 4],
                s: &Scene,
                _: SceneView,
                q: &[SceneTexturedQuad],
            ) -> Result<(), SceneWithQuadsError> {
                assert!(!q.is_empty());
                assert_eq!(s.blocks.len(), 6);
                self.calls += 1;
                if self.reject {
                    Err(SceneWithQuadsError::UnknownSprite { index: 0 })
                } else {
                    Ok(())
                }
            }
            fn draw_scene(
                &mut self,
                _: [f32; 4],
                _: &Scene,
                _: SceneView,
            ) -> Result<(), SceneError> {
                panic!("duplicate scene draw")
            }
        }
        let (shown, mut rotors, _) = dataset(false);
        let mut pose = PoseList::default();
        let q = take(&pose, &shown, &mut rotors);
        let scene = Scene::new(shown);
        let view = SceneView::new([0.; 3], 325., 35., 30.);
        let mut d = Recorder {
            calls: 0,
            reject: false,
        };
        assert!(draw(&mut d, [0., 0., 160., 160.], &scene, view, &pose, &q));
        assert_eq!(d.calls, 1);
        d.reject = true;
        assert!(!draw(&mut d, [0., 0., 160., 160.], &scene, view, &pose, &q));
        assert_eq!(d.calls, 2);
        pose.reveal(0, [0.2, 0., 0.], 0.5, false);
        assert!(!draw(&mut d, [0., 0., 160., 160.], &scene, view, &pose, &q));
        assert_eq!(d.calls, 2);
    }
    #[test]
    fn genuine_five_and_seven_cells_are_replaced_once_without_duplicating_wheel() {
        for (large, n) in [(false, 5), (true, 7)] {
            let (shown, mut rotors, expected) = dataset(large);
            assert_eq!(shown.len(), n + 1);
            let before = shown.clone();
            let q = take(&PoseList::default(), &shown, &mut rotors);
            assert_eq!(
                shown, before,
                "scene key and retained block-entity seeds must not change"
            );
            assert_eq!(
                rotors
                    .values()
                    .filter(|p| matches!(p, Piece::WaterInSharedBatch))
                    .count(),
                n
            );
            assert_eq!(
                (q.len(), shown.len(), rotors.len()),
                (expected, n + 1, n + 1)
            );
            assert!(q.iter().all(|q| matches!(
                q.sprite.as_str(),
                water_mesh::FLOW | water_mesh::STILL
            ) && q.tint >> 24 == 255));
            for quad in &q {
                assert!(quad.uv.iter().flatten().all(|c| (0.0..=1.).contains(c)));
            }
            assert!(take(&PoseList::default(), &shown, &mut rotors).is_empty());
            assert_eq!((shown.len(), rotors.len()), (n + 1, n + 1));
        }
    }
    #[test]
    fn either_unsettled_light_or_pose_keeps_every_original_carrier() {
        let (mut shown, mut rotors, _) = dataset(true);
        shown[2] = shown[2].clone().with_light(12, 12);
        assert!(take(&PoseList::default(), &shown, &mut rotors).is_empty());
        assert_eq!((shown.len(), rotors.len()), (8, 8));
        shown[2].light = None;
        let mut pose = PoseList::default();
        assert!(pose.reveal(0, [0., 0.25, 0.], 0.5, false));
        assert!(take(&pose, &shown, &mut rotors).is_empty());
        assert_eq!((shown.len(), rotors.len()), (8, 8));
    }
    #[test]
    fn translated_corner_and_independent_uv_color_are_exact_at_every_vertex() {
        let diagonal = |p: Pos| match p {
            [0, 0, 0] => water_mesh::Cell::Water(0),
            [1, 0, 0] | [0, 0, -1] => water_mesh::Cell::Water(2),
            _ => water_mesh::Cell::Air,
        };
        let faces = water_mesh::mesh([0; 3], diagonal);
        let at = [3, 2, 1];
        let shift = [0.5, 0.25, -0.25];
        let mut seen = 0;
        for f in &faces {
            let q = face_at(at, shift, f);
            if f.normal[1] < 0 {
                assert!(q.is_none());
                continue;
            }
            let q = q.unwrap();
            seen += 1;
            assert_eq!(q.uv, f.uv);
            for i in 0..4 {
                for j in 0..3 {
                    assert!(
                        (q.corners[i][j] - (f.xyz[i][j] + (at[j] as f32 + shift[j]))).abs()
                            < 1.0e-6
                    );
                }
            }
            assert_eq!(
                q.tint,
                match f.normal {
                    [0, 1, 0] => 0xff3f76e4,
                    [0, 0, _] => 0xff325eb6,
                    _ => 0xff254688,
                }
            );
        }
        assert!(seen >= 3);
    }
}

#[cfg(test)]
mod exact_frames {
    use super::*;
    use crate::ponder::{bigwater, rotors, water, water_mesh};
    use crate::ponder_story::{self as story};
    use mod_api::{
        BlockEntityDrawContext, BlockState, BlockStateRecord, ClientHost, Host, ModelPart,
        prelude::BlockStatesHost,
    };
    use std::collections::BTreeMap;

    struct States(Vec<String>);
    impl Host for States {}
    impl ClientHost for States {}
    mod_api::impl_client_host_areas!(States);
    mod_api::impl_host_areas!(States, except(block_states));
    impl BlockStatesHost for States {
        fn block_state_string(&self, s: BlockState) -> Option<String> {
            self.0.get(s.ordinal() as usize).cloned()
        }
    }
    #[derive(Default)]
    struct Old {
        parts: Vec<(String, ModelPart)>,
        shift: [f32; 3],
    }
    impl BlockEntityDrawContext for Old {
        fn push(&mut self) {}
        fn pop(&mut self) {}
        fn translate(&mut self, by: [f32; 3]) {
            self.shift = by
        }
        fn model_part(&mut self, p: &ModelPart, s: &str, t: u32) -> bool {
            assert_eq!(t, 0x3f76e4);
            self.parts.push((s.into(), p.clone()));
            true
        }
    }
    #[test]
    #[ignore = "supply the pinned original Create resources"]
    fn compare_every_original_fluid_face_before_and_after_detaching_both_wheels() {
        let root = std::path::PathBuf::from(std::env::var_os("PB_PONDER_FIXTURES").unwrap());
        for (s, large, t) in [
            (&water::WATER, false, 215),
            (&water::WATER, false, 260),
            (&bigwater::STORY, true, 350),
            (&bigwater::STORY, true, 493),
        ] {
            let res = s.resource.rsplit('/').next().unwrap();
            let bytes = std::fs::read(root.join(res)).unwrap();
            assert!(story::template_matches(&bytes, s.source_hash().unwrap()));
            let tmpl = crate::schematic_io::decode(&bytes).unwrap();
            let key = mod_api::__private::parts_installation::block_key(1);
            let cell = |i| BlockState::from(BlockStateRecord::new(key, i));
            let blocks = tmpl
                .blocks
                .iter()
                .map(|&(p, i)| (p, cell(i as u16)))
                .collect::<BTreeMap<_, _>>();
            let host = States(tmpl.palette);
            let cells = if large {
                bigwater::cells(&host, &blocks, t)
            } else {
                water::local_cells(&host, &blocks, t)
            };
            let shifted = if large {
                bigwater::shift(t)
            } else {
                water::shift(t)
            };
            let mut b = Vec::new();
            let mut pieces = Rotors::new();
            let mut expected = Vec::new();
            let mut calls = 0;
            for (&p, v) in &cells {
                if !matches!(v, water_mesh::Cell::Water(_)) {
                    continue;
                }
                let (offset, fade) = story::reveal_track(s, p, t.into()).unwrap();
                assert_eq!((offset, fade), ([0.; 3], 1.));
                let faces = water_mesh::mesh(p, |q| {
                    cells.get(&q).copied().unwrap_or(water_mesh::Cell::Air)
                });
                let mut old = Old::default();
                assert!(water::draw_fluid(&mut old, &faces, shifted));
                calls += old.parts.len();
                for (sprite, part) in old.parts {
                    for poly in part.polygons {
                        let xyz = poly.vertices.map(|v| {
                            std::array::from_fn::<_, 3, _>(|i| {
                                p[i] as f32 + old.shift[i] + v.pos[i] / 16.
                            })
                        });
                        let uv = poly.vertices.map(|v| [v.u, v.v]);
                        expected.push((sprite.clone(), xyz, uv));
                    }
                }
                b.push(rotors::carrier(p, cell(0)));
                pieces.insert(p, Piece::Water(faces, shifted));
            }
            let before = b.clone();
            let q = take(&PoseList::default(), &b, &mut pieces);
            assert_eq!(b, before);
            assert_eq!(b.len(), if large { 7 } else { 5 });
            assert_eq!(q.len(), expected.len());
            for face in &q {
                let i = expected
                    .iter()
                    .position(|(sprite, xyz, uv)| {
                        sprite == &face.sprite
                            && uv == &face.uv
                            && xyz
                                .iter()
                                .zip(face.corners)
                                .all(|(a, b)| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1.0e-6))
                    })
                    .unwrap();
                expected.swap_remove(i);
            }
            assert!(expected.is_empty());
            println!(
                "WATER_BATCH scene={} tick={t} cells={} previously_tessellated_parts={calls} exact_faces={}",
                s.id,
                b.len(),
                q.len()
            );
        }
    }
}
