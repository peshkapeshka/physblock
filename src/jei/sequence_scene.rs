//! Create 6.0.10-280 (MIT): SequencedAssemblySubCategory, AnimatedDeployer,
//! AnimatedPress, AnimatedSpout. Ponder/Catnip 1.0.82 (MIT): GuiGameElement,
//! UIRenderHelper, FluidRenderHelper. Native, display-only geometry; never
//! writes a level or calls a machine's real animation clock or inventory.
#![allow(dead_code)] // Until the optional ordered-JEI add-on can invoke draw.
use mod_api::{
    BlockEntityDrawContext, BlockEntitySubmitEvent, ClientHost, DrawContext, Identifier, Scene,
    SceneBlock, SceneBlockEntity, SceneError, SceneView, item::containers::ModBlockEntityFields,
};
use rapier3d_f64::glamx::glam::{Mat3, Vec3};
use std::cell::Cell;

const SHAFT: &str = "create:shaft";
const DEPOT: &str = "create:depot";
const PRESS_HEAD: &str = "create:block/mechanical_press/head";
const BELLOWS: [&str; 3] = [
    "create:block/spout/top",
    "create:block/spout/middle",
    "create:block/spout/bottom",
];
const POLE: &str = crate::deployer::POLE;
const HOLDING: &str = crate::deployer::HAND_HOLDING;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stage {
    Deploy,
    Press,
    /// Only combine this with a real lava input from the accepted recipe.
    /// No other fluid is implicitly rendered as lava.
    FillLava,
}
#[derive(Debug, PartialEq)]
pub(crate) enum SceneFailure {
    BadView,
    MissingBlock(&'static str),
    MissingModel(&'static str),
    /// The scene was not dispatched to our real block-entity Part, or
    /// its atlas/model call refused. Retain the card's textual step.
    PartsNotDrawn,
    Native(SceneError),
}
impl Stage {
    fn state(self) -> &'static str {
        match self {
            Self::Deploy => "create:deployer[axis_along_first=false,facing=down]",
            Self::Press => "create:mechanical_press[facing=north]",
            Self::FillLava => "create:spout",
        }
    }
    fn block(self) -> &'static str {
        match self {
            Self::Deploy => crate::deployer::DEPLOYER,
            Self::Press => "create:mechanical_press",
            Self::FillLava => crate::fluids::SPOUT,
        }
    }
    fn entity(self) -> &'static str {
        match self {
            Self::Deploy => crate::deployer::DEPLOYER,
            Self::Press => "create:kinetic",
            Self::FillLava => "create:fluid_tank",
        }
    }
    fn models(self) -> &'static [&'static str] {
        match self {
            Self::Deploy => &[POLE, HOLDING],
            Self::Press => &[PRESS_HEAD],
            Self::FillLava => &BELLOWS,
        }
    }
    fn has_depot(self) -> bool {
        self != Self::Press
    }
}

#[derive(Clone, Copy, Debug)]
struct Motion {
    shaft: f32,
    deploy: f32,
    press: f32,
    squeeze: f32,
}
impl Motion {
    fn at(index: usize, ticks: f32) -> Option<Self> {
        if !ticks.is_finite() || ticks < 0. || index > 32 {
            return None;
        }
        // AnimationTickHolder keeps f32 precision by wrapping every 24h
        // (1_728_000 client ticks). Java % keeps the sign at startup.
        let t = ticks % 1_728_000.;
        let cycle = (t - index as f32 * 8.) % 30.;
        let deploy = if cycle < 10. {
            cycle / 10.
        } else if cycle < 20. {
            (20. - cycle) / 10.
        } else {
            0.
        };
        let press = if cycle < 10. {
            let p = cycle / 10.;
            p * p * p
        } else if cycle < 15. {
            1.
        } else if cycle < 20. {
            1. - (1. - ((20. - cycle) / 5.))
        } else {
            0.
        };
        let squeeze = if cycle < 20. {
            // Mth.sin's 65536-entry float lookup, after Java's double PI
            // multiplication is converted back to the argument float.
            let arg = (f64::from(cycle / 20.) * std::f64::consts::PI) as f32;
            let i = (arg * 10430.378) as i32 & 0xffff;
            (f64::from(i) * std::f64::consts::TAU / 65536.).sin() as f32
        } else {
            0.
        };
        Some(Self {
            shaft: (t * 4.) % 360.,
            // Source applies 17 pixels to a 20px/block model before
            // Catnip's vertical flip; convert back to unflipped block space.
            deploy: -deploy * (17. / 20.),
            press: -press,
            squeeze,
        })
    }
}

/// `rect` is the stage's miniature region [x0,y0,x1,y1], nominally 25x55
/// starting y=31 pixels below the category origin. It excludes the input
/// slot and Roman number. For another size fit the original uniform scale.
fn view_for(rect: [f32; 4], stage: Stage) -> Option<SceneView> {
    let [x0, y0, x1, y1] = rect;
    let width = x1 - x0;
    let height = y1 - y0;
    if rect.iter().any(|v| !v.is_finite()) || width <= 0. || height <= 0. {
        return None;
    }
    let k = (width / 25.).min(height / 55.);
    let x_pad = (width - 25. * k) * 0.5;
    let y_pad = (height - 55. * k) * 0.5;
    let (scale, dx) = match stage {
        // Upstream outer translate -5; Java integer getWidth()/2 is 12.
        Stage::Press => (24. * 0.6 * k, -5. + 12. * 0.6),
        _ => (20. * 0.75 * k, -7. + 12. * 0.75),
    };
    // Source is Rx(-15.5)*Ry(22.5)*flipY. flipY = -I*Ry(180).
    // Horizon's scene uses -I*Rx(-pitch)*Ry(yaw).
    let yaw = 202.5_f32;
    let pitch = 15.5_f32;
    let transform = Mat3::from_rotation_x(-pitch.to_radians())
        * Mat3::from_rotation_y(yaw.to_radians())
        * -scale;
    let midpoint = Vec3::new(x0 + width * 0.5, y0 + height * 0.5, 0.);
    let original_anchor = Vec3::new(x0 + x_pad + dx * k, y0 + y_pad + 19. * k, 0.);
    let center = transform.inverse() * (midpoint - original_anchor);
    center
        .is_finite()
        .then(|| SceneView::new(center.to_array(), yaw, pitch, scale))
}

#[derive(Clone, Copy)]
struct Active {
    stage: Stage,
    motion: Motion,
    drawn: Option<bool>,
}
thread_local! {
    static ACTIVE: Cell<Option<Active>> = const { Cell::new(None) };
}
struct Scope(Option<Active>);
impl Scope {
    fn enter(stage: Stage, motion: Motion) -> Self {
        Self(ACTIVE.replace(Some(Active {
            stage,
            motion,
            drawn: None,
        })))
    }
}
impl Drop for Scope {
    fn drop(&mut self) {
        ACTIVE.set(self.0);
    }
}

/// Render one isolated machine into the same HUD batch as the owning JEI
/// card. The supplied time is client-render ticks (whole plus partial), not
/// recipe duration. Never triggers a world tick or Java simulation.
pub(crate) fn draw(
    h: &dyn ClientHost,
    d: &mut dyn DrawContext,
    rect: [f32; 4],
    stage: Stage,
    index: usize,
    ticks: f32,
) -> Result<(), SceneFailure> {
    let view = view_for(rect, stage).ok_or(SceneFailure::BadView)?;
    let motion = Motion::at(index, ticks).ok_or(SceneFailure::BadView)?;
    let state = h
        .block_state_id(stage.state())
        .ok_or(SceneFailure::MissingBlock(stage.state()))?;
    for &model in stage.models() {
        crate::create::model_ref(model).ok_or(SceneFailure::MissingModel(model))?;
    }
    if stage != Stage::FillLava {
        h.block_key(SHAFT)
            .ok_or(SceneFailure::MissingBlock(SHAFT))?;
    }
    let entity = SceneBlockEntity::new(
        Identifier::parse(stage.entity()).expect("fixed entity id"),
        ModBlockEntityFields {
            nbt: Default::default(),
            items: Vec::new(),
            data: Vec::new(),
        },
    );
    let mut blocks = vec![SceneBlock::new([0, 0, 0], state, Some(entity))];
    if stage.has_depot() {
        let depot = h
            .block_state_id(DEPOT)
            .ok_or(SceneFailure::MissingBlock(DEPOT))?;
        blocks.push(SceneBlock::new([0, -2, 0], depot, None));
    }
    let _scope = Scope::enter(stage, motion);
    // Pure geometry, not a kept scene clock: no 4-animated-scenes quota
    // when one Precision Mechanism card draws three little machines.
    d.draw_scene(rect, &Scene::new(blocks), view)
        .map_err(SceneFailure::Native)?;
    if ACTIVE.get().and_then(|active| active.drawn) != Some(true) {
        return Err(SceneFailure::PartsNotDrawn);
    }
    Ok(())
}

/// Entered only by the existing Parts; no duplicate registry BE and no
/// bleed into Ponder or world drawing. Own only this exact scene BE.
pub(crate) fn submit(h: &dyn ClientHost, e: &mut BlockEntitySubmitEvent<'_>) -> bool {
    let Some(mut active) = ACTIVE.get() else {
        return false;
    };
    if e.pos != [0, 0, 0]
        || e.block != active.stage.block()
        || e.entity.id() != active.stage.entity()
    {
        return false;
    }
    active.drawn = Some(draw_parts(
        e.draw,
        active.stage,
        active.motion,
        |d| {
            h.block_key(SHAFT)
                .is_some_and(|key| crate::client::draw_block(d, key, &[("axis", "z")]))
        },
        part,
    ));
    ACTIVE.set(Some(active));
    true
}

fn part(d: &mut dyn BlockEntityDrawContext, name: &str, dy: f32, rotate_x: f32) -> bool {
    let Some(model) = crate::create::model_ref(name) else {
        return false;
    };
    d.push();
    if dy != 0. {
        d.translate([0., dy, 0.]);
    }
    if rotate_x != 0. {
        d.rotate_about([1., 0., 0.], rotate_x, [0.5; 3]);
    }
    // Terrain model vertices contain sprite-array UVs, invalid in the
    // scene's HUD atlas (diagnosed natively on C21's Ponder arm).
    let ok = d.model(model, 0xffff_ffff).is_ok();
    d.pop();
    ok
}

fn draw_parts(
    d: &mut dyn BlockEntityDrawContext,
    stage: Stage,
    motion: Motion,
    shaft: impl FnOnce(&mut dyn BlockEntityDrawContext) -> bool,
    mut model: impl FnMut(&mut dyn BlockEntityDrawContext, &str, f32, f32) -> bool,
) -> bool {
    let mut ok = true;
    if stage != Stage::FillLava {
        d.push();
        d.rotate_about([0., 0., 1.], motion.shaft, [0.5; 3]);
        ok &= shaft(d);
        d.pop();
    }
    match stage {
        Stage::Deploy => {
            ok &= model(d, POLE, motion.deploy, 90.);
            ok &= model(d, HOLDING, motion.deploy, 90.);
        }
        Stage::Press => ok &= model(d, PRESS_HEAD, motion.press, 0.),
        Stage::FillLava => {
            for (i, name) in BELLOWS.into_iter().enumerate() {
                ok &= model(d, name, i as f32 * (3. / 32.) * motion.squeeze, 0.);
            }
            ok &= lava(d, [3. / 16.; 3], [17. / 16.; 3], [0.; 3]);
            let width = 20. / 128. * motion.squeeze;
            if width > 0. {
                let lo = 0.5 - width / 2.;
                let hi = 0.5 + width / 2.;
                ok &= lava(d, [lo, 0., lo], [hi, 2., hi], [0.1, -1.5, 0.1]);
            }
        }
    }
    ok
}

// Catnip FluidRenderHelper.renderStillTiledFace, adapted to atlas-backed SDK
// quads, omitting DOWN. Tile boundaries follow the original unscaled fluid
// coords. Scale 16/20 and translate before submitting the scene, NOT a
// world `fluid_box` (that also writes the incompatible terrain UV layer).
fn lava(d: &mut dyn BlockEntityDrawContext, lo: [f32; 3], hi: [f32; 3], origin: [f32; 3]) -> bool {
    let mut ok = true;
    for (axis, positive) in [(0, false), (0, true), (1, true), (2, false), (2, true)] {
        let (a, b) = match axis {
            0 => (2, 1),
            1 => (0, 2),
            _ => (0, 1),
        };
        let flip_u = (axis == 0 && positive) || (axis == 2 && !positive);
        let mut u = lo[a];
        while u < hi[a] {
            let u_end = (u.floor() + 1.).min(hi[a]);
            let us = if flip_u {
                [u_end.ceil() - u_end, u_end.ceil() - u]
            } else {
                [u - u.floor(), u_end - u.floor()]
            };
            let mut v = lo[b];
            while v < hi[b] {
                let v_end = (v.floor() + 1.).min(hi[b]);
                let vs = if axis == 1 {
                    [v - v.floor(), v_end - v.floor()]
                } else {
                    [v_end.ceil() - v_end, v_end.ceil() - v]
                };
                let (u0, u1) = if flip_u { (u_end, u) } else { (u, u_end) };
                let (v0, v1) = if axis == 1 { (v, v_end) } else { (v_end, v) };
                let corner = |u, v| {
                    let mut p = [0.; 3];
                    p[axis] = if positive { hi[axis] } else { lo[axis] };
                    p[a] = u;
                    p[b] = v;
                    std::array::from_fn(|i| p[i] * (16. / 20.) + origin[i])
                };
                ok &= d.quad(
                    "block/lava_still",
                    [
                        corner(u0, v0),
                        corner(u0, v1),
                        corner(u1, v1),
                        corner(u1, v0),
                    ],
                    [us[0] * 16., vs[0] * 16., us[1] * 16., vs[1] * 16.],
                    0xff_ffff,
                );
                v = v_end;
            }
            u = u_end;
        }
    }
    ok
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f32, b: f32) {
        assert!((a - b).abs() < 0.000_01, "{a} != {b}");
    }

    #[test]
    fn jei_sequence_motion_matches_original_stagger_and_three_distinct_profiles() {
        for (t, deploy, press) in [
            (0., 0., 0.),
            (5., -0.425, -0.125),
            (10., -0.85, -1.),
            (12., -0.68, -1.),
            (17., -0.255, -0.6),
            (20., 0., 0.),
        ] {
            let f = Motion::at(1, t + 8.).unwrap();
            close(f.deploy, deploy);
            close(f.press, press);
            close(f.shaft, (t + 8.) * 4.);
        }
        close(Motion::at(0, 10.).unwrap().squeeze, 1.);
        close(Motion::at(0, 20.).unwrap().squeeze, 0.);
        assert!(Motion::at(1, 0.).unwrap().squeeze < 0.);
        assert!(Motion::at(1, f32::INFINITY).is_none());
        close(Motion::at(0, 1_728_000. + 5.).unwrap().deploy, -0.425);
    }

    #[test]
    fn jei_sequence_scene_camera_reproduces_undeformed_java_projection() {
        let rect = [22., 61., 47., 116.];
        for stage in [Stage::Press, Stage::FillLava, Stage::Deploy] {
            let view = view_for(rect, stage).unwrap();
            let expected_scale = if stage == Stage::Press { 14.4 } else { 15. };
            let x_anchor = if stage == Stage::Press { 24.2 } else { 24. };
            let center = Vec3::from_array(view.center);
            let actual_basis = Mat3::from_rotation_x(-view.pitch.to_radians())
                * Mat3::from_rotation_y(view.yaw.to_radians())
                * -view.scale;
            let original_basis = Mat3::from_rotation_x((-15.5f32).to_radians())
                * Mat3::from_rotation_y((22.5f32).to_radians())
                * Mat3::from_diagonal(Vec3::new(1., -1., 1.))
                * expected_scale;
            for p in [
                Vec3::ZERO,
                Vec3::X,
                Vec3::Y,
                Vec3::Z,
                Vec3::new(1., -2., 1.),
            ] {
                let actual = Vec3::new(34.5, 88.5, 0.) + actual_basis * (p - center);
                let expected = Vec3::new(x_anchor, 80., 0.) + original_basis * p;
                close(actual.x, expected.x);
                close(actual.y, expected.y);
                close(actual.z, expected.z);
            }
        }
        assert!(view_for([0., 0., 99., 0.], Stage::Deploy).is_none());
    }

    #[derive(Default)]
    struct Mock {
        depth: usize,
        quads: Vec<([[f32; 3]; 4], [f32; 4])>,
        refuse_sprite: bool,
    }
    impl BlockEntityDrawContext for Mock {
        fn push(&mut self) {
            self.depth += 1;
        }
        fn pop(&mut self) {
            self.depth -= 1;
        }
        fn rotate_about(&mut self, axis: [f32; 3], deg: f32, pivot: [f32; 3]) {
            assert_eq!((axis, pivot), ([0., 0., 1.], [0.5; 3]));
            close(deg, 40.);
        }
        fn quad(&mut self, sprite: &str, corners: [[f32; 3]; 4], uv: [f32; 4], tint: u32) -> bool {
            assert_eq!((sprite, tint), ("block/lava_still", 0xff_ffff));
            self.quads.push((corners, uv));
            !self.refuse_sprite
        }
        fn fluid_box(
            &mut self,
            _: &mod_api::FluidStack,
            _: [f32; 6],
            _: mod_api::FluidBoxOptions,
        ) -> Result<(), mod_api::FluidBoxError> {
            panic!("a world fluid texture-array vertex is not GUI atlas geometry")
        }
    }

    #[test]
    fn jei_sequence_original_parts_and_depot_differ_by_recipe_operation() {
        let motion = Motion::at(0, 10.).unwrap();
        for stage in [Stage::Deploy, Stage::Press, Stage::FillLava] {
            let mut d = Mock::default();
            let shaft_calls = Cell::new(0);
            let mut models = Vec::new();
            assert!(draw_parts(
                &mut d,
                stage,
                motion,
                |_| {
                    shaft_calls.set(shaft_calls.get() + 1);
                    true
                },
                |_, name, height, x| {
                    models.push((name.to_owned(), height, x));
                    true
                }
            ));
            assert_eq!(d.depth, 0);
            assert_eq!(shaft_calls.get(), usize::from(stage != Stage::FillLava));
            assert_eq!(
                models
                    .iter()
                    .map(|(name, _, _)| name.as_str())
                    .collect::<Vec<_>>(),
                stage.models()
            );
            match stage {
                Stage::Deploy => {
                    assert!(stage.has_depot());
                    assert_eq!((models[0].2, models[1].2), (90., 90.));
                    close(models[0].1, -0.85);
                    close(models[1].1, -0.85);
                    assert!(d.quads.is_empty());
                }
                Stage::Press => {
                    assert!(!stage.has_depot());
                    assert_eq!(models[0].2, 0.);
                    close(models[0].1, -1.);
                    assert!(d.quads.is_empty());
                }
                Stage::FillLava => {
                    assert!(stage.has_depot());
                    close(models[0].1, 0.);
                    close(models[1].1, 3. / 32.);
                    close(models[2].1, 6. / 32.);
                    // Tiled 2x2 tank sides plus two segments on each of
                    // four stream sides and its top. No bottom on either.
                    assert_eq!(d.quads.len(), 20 + 9);
                    for (_, uv) in &d.quads {
                        assert!(uv.iter().all(|&x| (0.0..=16.0).contains(&x)));
                    }
                    let (_, max) = d.quads[20..]
                        .iter()
                        .flat_map(|(q, _)| q.iter().map(|p| p[1]))
                        .fold((f32::MAX, f32::MIN), |(lo, hi), y| (lo.min(y), hi.max(y)));
                    close(max, 0.1);
                }
            }
        }
        let mut missing = Mock {
            refuse_sprite: true,
            ..Mock::default()
        };
        assert!(!draw_parts(
            &mut missing,
            Stage::FillLava,
            motion,
            |_| true,
            |_, _, _, _| true
        ));
    }

    #[test]
    fn jei_sequence_uses_a_synchronous_scope_and_restores_other_passes() {
        assert!(ACTIVE.get().is_none());
        let f = Motion::at(0, 10.).unwrap();
        {
            let _outer = Scope::enter(Stage::Press, f);
            assert_eq!(ACTIVE.get().unwrap().stage, Stage::Press);
            {
                let _inner = Scope::enter(Stage::Deploy, f);
                assert_eq!(ACTIVE.get().unwrap().stage, Stage::Deploy);
            }
            assert_eq!(ACTIVE.get().unwrap().stage, Stage::Press);
        }
        assert!(ACTIVE.get().is_none());
    }
}
