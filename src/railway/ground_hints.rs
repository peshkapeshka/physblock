//! Create 6.0.10 TrackPlacement.clientTick and Catnip 1.0.82
//! BlockClusterOutline, MIT; original checker texture from Create's passive JAR.
use super::*;
use crate::create_outlines::opacity;
use mod_api::{
    Identifier, PipelineBlend, PipelineQuad, PipelineTexture, RenderPipeline, RenderPipelineRef,
    WorldDepth, WorldDrawContext,
};

const PIPELINE_ID: &str = "physblock:rail_ground_hint";
const TEXTURE_ID: &str = "create:special/thin_checkerboard";
const GREEN: u32 = 0x95_cd41;
const ORANGE: u32 = 0xea_5c2b;
const FACE_LIFT: f64 = 1. / 128.;
pub(crate) const NEIGHBORS: [(IVec3, [[f64; 3]; 4]); 6] = [
    (
        IVec3::NEG_Y,
        [[0., 0., 1.], [0., 0., 0.], [1., 0., 0.], [1., 0., 1.]],
    ),
    (
        IVec3::Y,
        [[0., 1., 0.], [0., 1., 1.], [1., 1., 1.], [1., 1., 0.]],
    ),
    (
        IVec3::NEG_Z,
        [[1., 1., 0.], [1., 0., 0.], [0., 0., 0.], [0., 1., 0.]],
    ),
    (
        IVec3::Z,
        [[0., 1., 1.], [0., 0., 1.], [1., 0., 1.], [1., 1., 1.]],
    ),
    (
        IVec3::NEG_X,
        [[0., 1., 0.], [0., 0., 0.], [0., 0., 1.], [0., 1., 1.]],
    ),
    (
        IVec3::X,
        [[1., 1., 1.], [1., 0., 1.], [1., 0., 0.], [1., 1., 0.]],
    ),
];
static PIPELINE: Mutex<Option<RenderPipelineRef>> = Mutex::new(None);

pub(crate) fn register(event: &mut mod_api::RegisterRenderPipelinesEvent<'_>) {
    let id = Identifier::parse(PIPELINE_ID).unwrap();
    event.pipelines.push(
        RenderPipeline::new(
            id.clone(),
            id,
            PipelineBlend::Translucent,
            WorldDepth::Tested,
        )
        .textured(PipelineTexture::Sprite(
            Identifier::parse(TEXTURE_ID).unwrap(),
        ))
        .optional(),
    );
}

pub(crate) fn resolve(host: &dyn ClientHost) {
    *PIPELINE.lock().unwrap_or_else(|e| e.into_inner()) = host
        .render_assets()
        .render_pipeline(&Identifier::parse(PIPELINE_ID).unwrap())
        .ok();
}

pub(super) fn available() -> bool {
    PIPELINE.lock().unwrap_or_else(|e| e.into_inner()).is_some()
}

#[derive(PartialEq)]
pub(super) struct Key {
    pub level: LevelRef,
    pub first: End,
    pub at: IVec3,
    pub shape: String,
    pub source_shape: String,
    pub demand: (bool, bool, u32), // Sprint, Creative, held stack size
    pub hand: Hand,
    pub yaw: i32,
}

pub(super) fn yaw_bucket(look: DVec3) -> i32 {
    let degrees = look.z.atan2(look.x).to_degrees();
    // Create truncates the signed yaw then performs integer division.
    (22.5 + degrees) as i32 / 8
}

fn neighborhood(at: IVec3, mut classify: impl FnMut(IVec3) -> Option<bool>) -> Vec<(IVec3, bool)> {
    (-2..=2)
        .flat_map(|dx| (-2..=2).map(move |dz| IVec3::new(dx, 0, dz)))
        .filter_map(|off| {
            let q = at.checked_add(off)?;
            Some((q.checked_add(IVec3::NEG_Y)?, classify(q)?))
        })
        .collect()
}

#[derive(Default)]
pub(super) struct Hints {
    key: Option<Key>,
    cells: Vec<(IVec3, bool)>,
    ticks: i32,
}

impl Hints {
    pub(super) fn age(&mut self) {
        self.ticks = self.ticks.saturating_sub(1);
    }

    pub(super) fn refresh(&mut self, key: Key, classify: impl FnMut(IVec3) -> Option<bool>) {
        if self.key.as_ref() != Some(&key) {
            self.cells = neighborhood(key.at, classify);
            self.key = Some(key);
        }
        self.ticks = 1;
    }

    pub(super) fn draw(&self, draw: &mut dyn WorldDrawContext, camera: DVec3, partial: f32) {
        let pipeline = *PIPELINE.lock().unwrap_or_else(|e| e.into_inner());
        let Some(pipeline) = pipeline else { return };
        let alpha = opacity(self.ticks, partial);
        if alpha == 0. || self.cells.is_empty() || !camera.is_finite() {
            return;
        }
        let visible: Vec<_> = faces(&self.cells, camera, alpha).collect();
        let usage = draw.usage();
        if !visible.is_empty()
            && visible.len() <= usage.quad_capacity.saturating_sub(usage.quads) as usize
        {
            let _ = draw.pipeline_quads(pipeline, &visible);
        }
    }
}

fn faces(
    cells: &[(IVec3, bool)],
    camera: DVec3,
    alpha: f64,
) -> impl Iterator<Item = PipelineQuad> + '_ {
    cells.iter().flat_map(move |&(at, valid)| {
        NEIGHBORS.into_iter().filter_map(move |(side, face)| {
            if let Some(adjacent) = at.checked_add(side)
                && cells.contains(&(adjacent, valid))
            {
                return None;
            }
            let side = side.as_dvec3();
            let base = at.as_dvec3() + side * FACE_LIFT;
            let corners = face.map(|point| base + DVec3::from_array(point));
            // The Catnip outline-translucent type culls backfaces and writes color only.
            if side.dot(camera - corners[0]) <= 0. {
                return None;
            }
            let rgb = if valid { GREEN } else { ORANGE };
            let color = ((alpha * 255.) as u32) << 24 | rgb;
            Some(PipelineQuad::spanning(corners.map(|p| p.to_array()), color))
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ground_hints_probe_twenty_five_positions_and_draw_one_block_below() {
        let at = IVec3::new(8, 30, 5);
        let cells = neighborhood(at, |p| Some(p.x >= 8));
        assert_eq!(cells.len(), 25);
        assert_eq!(cells.iter().filter(|(_, valid)| *valid).count(), 15);
        assert!(cells.contains(&(IVec3::new(6, 29, 3), false)));
        assert!(cells.contains(&(IVec3::new(10, 29, 7), true)));
        assert_eq!(yaw_bucket(DVec3::X), 2);
        assert_eq!(yaw_bucket(DVec3::Z), 14);
        assert_eq!(yaw_bucket(DVec3::NEG_Z), -8);
    }

    #[test]
    fn ground_hint_colors_texture_uv_offset_and_exterior_faces_match_create() {
        let top = faces(&[(IVec3::ZERO, true)], DVec3::new(0.5, 5., 0.5), 1.)
            .next()
            .unwrap();
        assert_eq!(top.color, 0xff95_cd41);
        assert_eq!(top.corners[0], [0., 1. + FACE_LIFT, 0.]);
        assert_eq!(top.uv, [[0., 0.], [0., 1.], [1., 1.], [1., 0.]]);
        let side = DVec3::new(3., 0.5, 0.5);
        let same = [(IVec3::ZERO, true), (IVec3::X, true)];
        let mixed = [(IVec3::ZERO, false), (IVec3::X, true)];
        assert_eq!(faces(&same, side, 0.5).count(), 1);
        assert!(faces(&mixed, side, 0.5).any(|face| face.color == 0x7fea_5c2b));
    }
}
