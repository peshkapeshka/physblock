//! FanScenes.direction's independent visual piece. This is not registered as
//! a public Ponder chapter until the local fan airflow and draw preflight pass.
//! FlappyPose has its own body/wing parameters; ordinary GuiEntity::parrot
//! would tick vanilla aiStep and animate a different bird.
use mod_api::{ClientHost, ModelPart};
pub(super) const LAYER: &str = "minecraft:parrot#main";
// Exact Ponder 1.0.82 curated four; vanilla's blue variant isn't in VARIANTS.
pub(super) const SKINS: [&str; 4] = [
    "entity/parrot/parrot_red_blue",
    "entity/parrot/parrot_green",
    "entity/parrot/parrot_yellow_blue",
    "entity/parrot/parrot_grey",
];
const PARTS: [&str; 7] = [
    "head",
    "body",
    "tail",
    "left_leg",
    "right_leg",
    "left_wing",
    "right_wing",
];
pub(super) fn bake(h: &dyn ClientHost) -> Option<ModelPart> {
    let layer = h.bake_layer(LAYER)?;
    structurally_suited(&layer).then_some(layer)
}
fn structurally_suited(layer: &ModelPart) -> bool {
    PARTS.iter().all(|name| {
        layer
            .get_child(name)
            .is_some_and(|p| !p.polygons.is_empty())
    })
}
/// A private replay chooses from the original four once, not a new plumage on every frame.
pub(super) fn choose(clock: u32) -> usize {
    use std::sync::atomic::{AtomicU32, Ordering};
    static TICKET: AtomicU32 = AtomicU32::new(0);
    // Scene-local seeded diversity; do not touch level RNG or use a system clock.
    let n = TICKET.fetch_add(0x9e3779b9, Ordering::Relaxed) ^ clock.rotate_left(13);
    ((n ^ (n >> 16)).wrapping_mul(0x85ebca6b) >> 30) as usize
}
/// The Ponder pose uses the UI clock and distance travelled in scene space,
/// not gameplay velocity. ParrotElementImpl stores previous flap and speed
/// but never calls vanilla calculateFlapping (regular flap angle stays at 0).
fn speed(clock: u32, distance: f64) -> f32 {
    if distance <= 0. {
        return 0.;
    }
    let x = (f64::from(clock % 100) * (distance * 15.).min(8.)) as f32;
    // Mth.sin uses a 65,536-cell table indexed after float multiplication.
    let idx = (x * 10430.378) as i32 & 65535;
    (std::f64::consts::TAU * f64::from(idx) / 65536.).sin() as f32 + 1.
}
/// Bare deltas: the trajectory updates for 30 authored animation ticks
/// (not speed per second). Initial yaw is 180 per ParrotElementImpl.
pub(super) fn offset(t: f64) -> (f64, f64) {
    let mut z = 0.;
    let mut y = 180.;
    for (at, dz, dy) in [(57., -2.5, 235.), (167., 2.5, 430.), (268., -20., 980.)] {
        let p = ((t - at) / 30.).clamp(0., 1.);
        z += dz * p;
        y += dy * p;
    }
    (z, y)
}
pub(super) fn set_pose(layer: &mut ModelPart, t: u16, clock: u32, partial: f32) -> bool {
    if !structurally_suited(layer) {
        return false;
    }
    let distance =
        |at: u16| (offset(f64::from(at)).0 - offset(f64::from(at.saturating_sub(1))).0).abs();
    let old = speed(clock.saturating_sub(1), distance(t.saturating_sub(1)));
    let now = speed(clock, distance(t));
    let flap = old + (now - old) * partial.clamp(0., 1.);
    let bob = flap * 0.3;
    for name in PARTS {
        let Some(p) = layer.get_child_mut(name) else {
            return false;
        };
        p.reset_pose();
        p.y += bob;
        match name {
            "left_leg" | "right_leg" => p.x_rot += std::f32::consts::TAU / 9.,
            "left_wing" => p.z_rot = -0.0873 - flap,
            "right_wing" => p.z_rot = 0.0873 + flap,
            _ => {}
        }
    }
    true
}

/// Поза попугая сцены (`ParrotModel.setupAnim`): танец, машущий или стоящий.
/// `head` — наклон головы в градусах.
pub(super) fn pose(layer: &mut ModelPart, time: f32, flap: f32, head: f32, dance: bool, flying: bool) {
    let bob = flap * 0.3;
    let (sway, dip) = if dance { (time.cos(), time.sin()) } else { (0.0, 0.0) };
    for name in PARTS.into_iter().chain(["head"]) {
        let Some(p) = layer.get_child_mut(name) else { continue };
        p.reset_pose();
        if dance {
            // `State.PARTY`.
            match name {
                "head" => {
                    p.x += sway;
                    p.y += dip;
                    p.x_rot = 0.0;
                    p.y_rot = 0.0;
                    p.z_rot = time.sin() * 0.4;
                }
                "body" | "tail" => {
                    p.x += sway;
                    p.y += dip;
                }
                "left_wing" => {
                    p.x += sway;
                    p.y += dip;
                    p.z_rot = -0.0873 - flap;
                }
                "right_wing" => {
                    p.x += sway;
                    p.y += dip;
                    p.z_rot = 0.0873 + flap;
                }
                "left_leg" => p.z_rot = -std::f32::consts::PI / 9.0,
                "right_leg" => p.z_rot = std::f32::consts::PI / 9.0,
                _ => {}
            }
            continue;
        }
        p.y += bob;
        match name {
            "head" => p.x_rot = head.to_radians(),
            "left_leg" | "right_leg" if flying => p.x_rot += std::f32::consts::TAU / 9.0,
            "left_wing" => p.z_rot = -0.0873 - flap,
            "right_wing" => p.z_rot = 0.0873 + flap,
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mod_api::{ModelPart, ModelPolygon, ModelVertex, PartPose};
    use std::collections::BTreeMap;
    #[test]
    fn original_three_authored_moves_replay_and_never_use_default_blue() {
        assert_eq!(SKINS.len(), 4);
        assert!(!SKINS.contains(&"entity/parrot/parrot_blue"));
        assert_eq!((offset(55.), offset(57.)), ((0., 180.), (0., 180.)));
        assert_eq!(offset(87.), (-2.5, 415.));
        assert_eq!(offset(167.), (-2.5, 415.));
        assert_eq!(offset(197.), (0., 845.));
        assert_eq!(offset(268.), (0., 845.));
        assert_eq!(offset(298.), (-20., 1825.));
        assert!((offset(72.).0 + 1.25).abs() < 1e-9);
        assert_eq!(speed(63, 0.), 0.);
        assert_eq!(speed(0, 0.23), 1.);
        assert_eq!(speed(17, 90.), speed(117, 8. / 15.));
    }
    #[test]
    #[ignore = "exact official model; records real checked mesh submit, not GPU evidence"]
    fn canonical_bird_calls_real_layer_at_the_authored_spawn_and_checks_skin_refusal() {
        #[derive(Default)]
        struct D {
            ops: Vec<(char, [f32; 3])>,
            skin: Option<String>,
            ok: bool,
            submitted: usize,
        }
        impl mod_api::BlockEntityDrawContext for D {
            fn push(&mut self) {
                self.ops.push(('p', [0.; 3]));
            }
            fn pop(&mut self) {
                self.ops.push(('e', [0.; 3]));
            }
            fn translate(&mut self, a: [f32; 3]) {
                self.ops.push(('t', a));
            }
            fn scale(&mut self, a: [f32; 3]) {
                self.ops.push(('s', a));
            }
            fn rotate_about(&mut self, a: [f32; 3], deg: f32, p: [f32; 3]) {
                assert_eq!(p, [0.; 3]);
                assert_eq!(a, [0., 1., 0.]);
                self.ops.push(('r', [0., deg, 0.]));
            }
            fn model_part(&mut self, p: &ModelPart, skin: &str, tint: u32) -> bool {
                self.skin = Some(skin.to_owned());
                assert_eq!(tint, 0xffffff);
                assert!(p.get_child("head").is_some());
                self.submitted += 1;
                self.ok
            }
        }
        let art = load_model();
        for (t, dy, z, yaw) in [
            (60, 0.125, 0.25, 203.5),
            (87, 0., -2., 415.),
            (197, 0., 0.5, 845.),
            (298, 0., -19.5, 1825.),
        ] {
            for variant in 0..4 {
                let mut d = D {
                    ok: true,
                    ..Default::default()
                };
                assert!(super::super::fan::bird_draw(&mut d, &art, t, 8, variant));
                assert_eq!(
                    d.ops,
                    vec![
                        ('p', [0.; 3]),
                        ('t', [0.5, dy, z]),
                        ('r', [0., yaw, 0.]),
                        ('s', [1., -1., -1.]),
                        ('t', [0., -1.501, 0.]),
                        ('e', [0.; 3])
                    ]
                );
                assert_eq!((d.submitted, d.skin.as_deref()), (1, Some(SKINS[variant])));
                d.ok = false;
                assert!(!super::super::fan::bird_draw(&mut d, &art, t, 8, variant));
                assert_eq!(d.ops.last(), Some(&('e', [0.; 3])));
            }
        }
        let mut d = D::default();
        assert!(super::super::fan::bird_draw(&mut d, &art, 54, 0, 0));
        assert!(d.ops.is_empty());
    }
    fn load_model() -> ModelPart {
        let raw =
            std::fs::read_to_string(std::env::var("PB_PONDER_PARROT_LAYER").unwrap()).unwrap();
        let mut c = BTreeMap::<String, (PartPose, Vec<ModelPolygon>)>::new();
        let mut name = String::new();
        for line in raw.lines() {
            let mut tokens = line.split_whitespace();
            let tag = tokens.next().unwrap();
            if tag == "P" {
                name = tokens.next().unwrap().to_owned();
            }
            let v = tokens
                .map(|x| x.parse::<f32>().unwrap())
                .collect::<Vec<_>>();
            if tag == "P" {
                assert_eq!(v.len(), 9);
                let mut p = PartPose::offset_and_rotation(v[0], v[1], v[2], v[3], v[4], v[5]);
                p.x_scale = v[6];
                p.y_scale = v[7];
                p.z_scale = v[8];
                c.insert(name.clone(), (p, vec![]));
            } else {
                assert_eq!(tag, "Q");
                assert_eq!(v.len(), 23);
                c.get_mut(&name).unwrap().1.push(ModelPolygon::new(
                    std::array::from_fn(|i| {
                        let j = 3 + 5 * i;
                        ModelVertex::new([v[j], v[j + 1], v[j + 2]], v[j + 3], v[j + 4])
                    }),
                    [v[0], v[1], v[2]],
                ));
            }
        }
        fn build(c: &BTreeMap<String, (PartPose, Vec<ModelPolygon>)>, path: &str) -> ModelPart {
            let (p, polys) = c.get(path).unwrap();
            let start = format!("{path}/");
            let kids = c
                .keys()
                .filter_map(|key| {
                    let n = key.strip_prefix(&start)?;
                    (!n.contains('/')).then(|| (n.to_owned(), build(c, key)))
                })
                .collect();
            ModelPart::new(polys.clone(), kids, *p)
        }
        build(&c, "root")
    }
    #[test]
    #[ignore = "supply layer extracted from exact official assets"]
    fn real_sixty_six_polygon_parrot_animates_real_wings_without_replacing_skin_or_faces() {
        let baked = load_model();
        fn count(p: &ModelPart) -> usize {
            p.polygons.len() + p.children().map(|(_, c)| count(c)).sum::<usize>()
        }
        assert_eq!(count(&baked), 66);
        assert!(structurally_suited(&baked));
        let mut anim = baked.clone();
        for (t, clock) in [
            (67, 19),
            (97, 49),
            (178, 63),
            (278, 77),
            (299, 99),
            (67, 19),
        ] {
            assert!(set_pose(&mut anim, t, clock, 1.));
            let z = anim.get_child("left_wing").unwrap().z_rot;
            assert!((z + anim.get_child("right_wing").unwrap().z_rot).abs() < 1.0e-6);
            let resting = matches!(t, 97 | 299);
            if resting {
                assert!((z + 0.0873).abs() < 1.0e-6);
            } else {
                assert!(z < -0.0873);
            }
            let bob = -0.3 * (z + 0.0873);
            for n in PARTS {
                let org = baked.get_child(n).unwrap();
                let a = anim.get_child(n).unwrap();
                assert_eq!(org.polygons, a.polygons);
                assert!((a.y - org.y - bob).abs() < 2e-6);
            }
            assert_eq!(count(&anim), 66);
        }
        let mut malformed = ModelPart::new(vec![], vec![], PartPose::ZERO);
        assert!(!set_pose(&mut malformed, 67, 19, 1.));
    }
}
