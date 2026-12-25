//! Horizon only. Ponder's original section transform and lightmap are
//! applied to the original SceneBlock; no screen-space substitute, level mutation
//! or intermediate full-world mesh. Ponder ranges may be sparse: inclusive spans
//! here always index the submitted block Vec, never XYZ or unshown cells.
use mod_api::{DrawContext, Scene, SceneBlock, SceneSection, SceneView};

#[derive(Default)]
pub(super) struct PoseList(Vec<SceneSection>);

impl PoseList {
    pub(super) fn stationary(&self) -> bool { self.0.is_empty() }
    pub(super) fn reveal(
        &mut self,
        index: usize,
        shift: [f32; 3],
        fade: f32,
        already_posed: bool,
    ) -> bool {
        if fade <= 0. || !fade.is_finite() {
            return false;
        }
        if !already_posed {
            self.record(index, shift);
        }
        true
    }
    pub(super) fn rotate(&mut self, index: usize, rotation: [f32; 3], pivot: [f32; 3]) -> bool {
        let Ok(ix) = u32::try_from(index) else {
            return false;
        };
        if self.0.last().is_some_and(|p| p.first + p.count > ix) {
            return false;
        }
        if let Some(p)=self.0.last_mut() && p.first+p.count==ix && p.translation==[0.;3] && p.rotation==rotation && p.pivot==pivot {p.count+=1;return true}
        self.0.push(SceneSection::new(ix, 1, [0.; 3], rotation, pivot));
        true
    }
    pub(super) fn pose(&mut self, index: usize, shift: [f32;3], angles: [f32;3], pivot: [f32;3]) {
        if angles == [0.;3] { self.record(index, shift); return; }
        let ix=index as u32;
        if let Some(prev)=self.0.last_mut()
            && prev.first+prev.count==ix && prev.translation==shift && prev.rotation==angles && prev.pivot==pivot {
            prev.count+=1;
        } else { self.0.push(SceneSection::new(ix,1,shift,angles,pivot)); }
    }
    /// Подряд идущие блоки одной секции.
    pub(super) fn section(&mut self, first: usize, count: usize, shift: [f32; 3], rotation: [f32; 3], pivot: [f32; 3]) {
        if count == 0 || shift == [0.0; 3] && rotation == [0.0; 3] {
            return;
        }
        self.0.push(SceneSection::new(first as u32, count as u32, shift, rotation, pivot));
    }
    fn record(&mut self, index: usize, shift: [f32; 3]) {
        if shift == [0.; 3] {
            return;
        }
        let i = u32::try_from(index).expect("bounded source template");
        if let Some(prev) = self.0.last_mut() {
            if prev.first + prev.count == i && prev.translation == shift && prev.rotation == [0.; 3]
            {
                prev.count += 1;
                return;
            }
        }
        self.0
            .push(SceneSection::new(i, 1, shift, [0.; 3], [0.; 3]));
    }
    pub(super) fn draw(
        &self,
        d: &mut dyn DrawContext,
        r: [f32; 4],
        scene: &Scene,
        view: SceneView,
    ) -> bool {
        self.try_draw(d, r, scene, view).is_ok()
    }
    /// То же с причиной отказа.
    pub(super) fn try_draw(&self, d: &mut dyn DrawContext, r: [f32; 4], scene: &Scene, view: SceneView) -> Result<(), String> {
        if self.0.is_empty() {
            d.draw_scene(r, scene, view).map_err(|e| format!("{e:?}"))
        } else {
            d.draw_scene_with_sections(r, scene, view, &self.0).map_err(|e| format!("{e:?}"))
        }
    }
}
/// Original Ponder 1.0.82 AnimatedSceneElementBase.lightCoordsFromFade for
/// baked terrain and WorldSectionElementImpl.renderBlockEntities pushFakeLight.
fn scene_light(fade: f32) -> Option<[u8; 2]> {
    if fade >= 1. {
        None
    } else {
        Some([(5. + 10. * fade.clamp(0., 1.)) as u8; 2])
    }
}
pub(super) fn lit(b: SceneBlock, fade: f32) -> SceneBlock {
    match scene_light(fade) {
        None => b,
        Some([sky, block]) => b.with_light(sky, block),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use mod_api::{SceneError, SceneSectionError};
    #[test]
    fn real_java_fullbright_and_both_partial_light_channels() {
        for (f, v) in [
            (0., Some(5)),
            (0.01, Some(5)),
            (0.2, Some(7)),
            (0.75, Some(12)),
            (0.9999, Some(14)),
            (1., None),
        ] {
            assert_eq!(scene_light(f), v.map(|n| [n, n]));
        }
    }
    #[test]
    fn section_spans_are_indexed_only_by_submitted_cells_and_never_include_a_gap() {
        let mut p = PoseList::default();
        let a = [0., 0.3, 0.];
        let b = [0., 0., -0.3];
        for (i, t) in [a, a, [0.; 3], a, b, b, [0.; 3]].into_iter().enumerate() {
            p.record(i, t);
        }
        let actual =
            p.0.iter()
                .map(|s| (s.first, s.count, s.translation, s.rotation, s.pivot))
                .collect::<Vec<_>>();
        assert_eq!(
            actual,
            [
                (0, 2, a, [0.; 3], [0.; 3]),
                (3, 1, a, [0.; 3], [0.; 3]),
                (4, 2, b, [0.; 3], [0.; 3])
            ]
        );
    }
    #[test]
    fn beginning_middle_end_and_restart_move_each_cell_exactly_once() {
        // Ponder 1.0.82 WorldSection show's first frame, halfway through
        // the original 15-tick slide, and its settled frame.
        let mid = [0., -0.125, 0.];
        let end = [0.; 3];
        let mut p = PoseList::default();
        assert!(!p.reveal(0, [0., -0.5, 0.], 0., false));
        assert!(p.reveal(0, mid, 0.75, false));
        assert!(p.reveal(1, mid, 0.75, true)); // bespoke carrier already moves this cell 
        assert!(p.reveal(2, end, 1., false));
        assert!(!p.reveal(3, mid, f32::NAN, false));
        assert_eq!(p.0.len(), 1);
        assert_eq!(
            (p.0[0].first, p.0[0].count, p.0[0].translation),
            (0, 1, mid)
        );
        let mut restart = PoseList::default();
        assert!(restart.reveal(0, mid, 0.75, false));
        assert_eq!(restart.0, p.0);
    }
    #[derive(Default)]
    struct Recorder {
        ordinary: usize,
        posed: usize,
        fail: bool,
    }
    impl DrawContext for Recorder {
        fn draw_scene(&mut self, _: [f32; 4], _: &Scene, _: SceneView) -> Result<(), SceneError> {
            self.ordinary += 1;
            Ok(())
        }
        fn draw_scene_with_sections(
            &mut self,
            _: [f32; 4],
            _: &Scene,
            _: SceneView,
            spans: &[SceneSection],
        ) -> Result<(), SceneSectionError> {
            assert_eq!(spans.len(), 1);
            self.posed += 1;
            if self.fail {
                Err(SceneSectionError::Scene(SceneError::Unavailable))
            } else {
                Ok(())
            }
        }
    }
    #[test]
    fn submits_one_shared_scene_and_does_not_fall_back_to_flattened_geometry_on_refusal() {
        let mut d = Recorder::default();
        let view = SceneView::new([0.; 3], 0., 0., 1.);
        let s = Scene::new(vec![]);
        let mut p = PoseList::default();
        assert!(p.draw(&mut d, [0., 0., 5., 5.], &s, view));
        p.record(0, [0., 0.2, 0.]);
        assert!(p.draw(&mut d, [0., 0., 5., 5.], &s, view));
        d.fail = true;
        assert!(!p.draw(&mut d, [0., 0., 5., 5.], &s, view));
        assert_eq!((d.ordinary, d.posed), (1, 2));
    }
}

#[cfg(test)]
mod rotation_ranges{
    use super::*;
    #[test]
    fn same_rigid_assembly_coalesces_only_adjacent_real_indices_and_never_swallow_stationary_floor_or_another_pivot(){
        let mut p=PoseList::default();let pivot=[2.5,1.5,2.5];let r=[0.,90.,0.];
        for i in [0,1,2,4,5,8]{assert!(p.rotate(i,r,pivot));}
        assert!(p.rotate(9,r,[0.;3]));assert!(p.rotate(10,[0.,180.,0.],[0.;3]));
        assert!(!p.rotate(10,r,pivot));
        let ranges=p.0.iter().map(|x|(x.first,x.count,x.rotation,x.pivot)).collect::<Vec<_>>();
        assert_eq!(ranges,[(0,3,r,pivot),(4,2,r,pivot),(8,1,r,pivot),(9,1,r,[0.;3]),(10,1,[0.,180.,0.],[0.;3])]);
    }
}
