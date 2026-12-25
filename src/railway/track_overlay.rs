//! Create 6.0.10-280 (MIT): TrackBlock.prepareTrackOverlay (linear rail
//! transform) and TrackTargetingBehaviour.render (light at the target track).
use super::*;

pub(super) fn target_light(h: &dyn Host, l: LevelRef, target: IVec3, fallback: u32) -> u32 {
    let p = target.to_array();
    packed_light(
        l.brightness(h, mod_api::LightLayer::Sky, p),
        l.brightness(h, mod_api::LightLayer::Block, p),
        fallback,
    )
}
fn packed_light(sky: Option<i32>, block: Option<i32>, fallback: u32) -> u32 {
    // BlockEntityDrawContext uses Horizon's 16-bit vertex light, not
    // Minecraft's externally serialized 0x00SS00BB layout.
    let sky = sky
        .map(|v| v.clamp(0, 15) as u32 * 16)
        .unwrap_or(fallback & 0xff);
    let block = block
        .map(|v| v.clamp(0, 15) as u32 * 16)
        .unwrap_or((fallback >> 8) & 0xff);
    sky | (block << 8)
}

pub(super) fn apply_linear(
    d: &mut dyn mod_api::BlockEntityDrawContext,
    delta: IVec3,
    axis: IVec3,
    front: bool,
) {
    let dir = axis.as_dvec3().normalize() * if front { 1. } else { -1. };
    let [yaw, pitch, _] = angles(DVec3::Y, dir); // the original markers do not apply roll
    d.translate(delta.as_vec3().to_array());
    d.rotate_about([0., 1., 0.], yaw, [0.5; 3]);
    d.rotate_about([1., 0., 0.], pitch, [0.5; 3]);
    if axis.y != 0 {
        // This offset must be composed AFTER yaw/pitch, in model-local axes.
        d.translate([0., 7. / 16., if front { 2.5 / 16. } else { -2.5 / 16. }]);
    }
}

pub(super) fn linear(
    h: &dyn Host,
    l: LevelRef,
    d: &mut dyn mod_api::BlockEntityDrawContext,
    origin: IVec3,
    target: IVec3,
    axis: IVec3,
    front: bool,
    model: &str,
) {
    let ambient = d.light();
    d.push();
    apply_linear(d, target - origin, axis, front);
    d.set_light(target_light(h, l, target, ambient));
    create::draw_model(d, model, &[], None);
    d.set_light(ambient);
    d.pop();
}

#[cfg(test)]
mod tests {
    use super::*;
    use rapier3d_f64::glamx::DMat4;
    #[derive(Clone, Copy)]
    struct Pose {
        matrix: DMat4,
        transformations: usize,
    }
    impl Default for Pose {
        fn default() -> Self {
            Self {
                matrix: DMat4::IDENTITY,
                transformations: 0,
            }
        }
    }
    impl mod_api::BlockEntityDrawContext for Pose {
        fn translate(&mut self, at: [f32; 3]) {
            self.transformations += 1;
            self.matrix *= DMat4::from_translation(DVec3::from_array(at.map(f64::from)));
        }
        fn rotate_about(&mut self, axis: [f32; 3], deg: f32, pivot: [f32; 3]) {
            self.transformations += 1;
            let p = DVec3::from_array(pivot.map(f64::from));
            self.matrix *= DMat4::from_translation(p)
                * DMat4::from_axis_angle(
                    DVec3::from_array(axis.map(f64::from)),
                    f64::from(deg).to_radians(),
                )
                * DMat4::from_translation(-p);
        }
    }
    #[test]
    fn east_and_west_slopes_move_the_marker_in_rail_local_axes_after_pitch() {
        let origin = IVec3::new(2, 4, 8);
        let axis = IVec3::new(1, 1, 0);
        let center = DVec3::splat(0.5);
        let mut upper = Pose::default();
        apply_linear(&mut upper, origin, axis, true);
        assert_eq!(upper.transformations, 4);
        let actual = upper.matrix.transform_point3(center) - center - origin.as_dvec3();
        // Ry(90) * Rx(-45) * (0, 7/16, 2.5/16)
        let unit = std::f64::consts::FRAC_1_SQRT_2;
        assert!(actual.distance(DVec3::new(-4.5 * unit / 16., 9.5 * unit / 16., 0.)) < 1e-10);
        let mut reverse = Pose::default();
        apply_linear(&mut reverse, origin, axis, false);
        let other = reverse.matrix.transform_point3(center) - center - origin.as_dvec3();
        assert!(other.distance(DVec3::new(-4.5 * unit / 16., 9.5 * unit / 16., 0.)) < 1e-10);
        assert!(
            (upper.matrix.transform_vector3(DVec3::Z) + reverse.matrix.transform_vector3(DVec3::Z))
                .length()
                < 1e-10
        );
        let mut flat = Pose::default();
        apply_linear(&mut flat, origin, IVec3::X, true);
        assert_eq!(flat.transformations, 3);
        assert!(
            flat.matrix
                .transform_point3(center)
                .distance(center + origin.as_dvec3())
                < 1e-10
        );
    }

    #[test]
    fn marker_samples_its_rail_not_the_full_bright_red_signal() {
        assert_eq!(packed_light(Some(2), Some(5), 0xF000), 0x5020);
        assert_eq!(packed_light(Some(4), None, 0x8120), 0x8140);
        assert_eq!(packed_light(None, Some(0), 0x8120), 0x20);
        assert_eq!(packed_light(None, None, 0x8260), 0x8260);
    }
}
