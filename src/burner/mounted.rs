//! Create 6.0.10 BlazeBurnerMovementBehaviour and
//! BlazeBurnerRenderer.renderInContraption for real mounted body cells.
use super::*;
use rapier3d_f64::glamx::{DQuat, DVec3, Mat4, Vec3};

type Cell = (u64, IVec3);
type Mesh = (&'static str, [f32; 16]);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Accessories {
    goggles: bool,
    train_hat: bool,
}

impl Accessories {
    fn of(nbt: &Compound) -> Self {
        // Unlike original Java, the port always writes a Goggles byte;
        // a false byte must not be interpreted as attached by its presence.
        let train_hat = matches!(nbt.get(&"TrainHat".into()), Some(Tag::Byte(v)) if *v != 0)
            || matches!(nbt.get(&"TrainHat".into()), Some(Tag::Int(v)) if *v != 0);
        Self {
            goggles: Fuel::read(nbt).goggles,
            train_hat,
        }
    }

    fn code(self) -> &'static str {
        match (self.goggles, self.train_hat) {
            (false, false) => "",
            (true, false) => "blaze:goggles",
            (false, true) => "blaze:hat",
            (true, true) => "blaze:both",
        }
    }

    fn read(code: &str) -> Self {
        Self {
            goggles: matches!(code, "blaze:goggles" | "blaze:both"),
            train_hat: matches!(code, "blaze:hat" | "blaze:both"),
        }
    }
}

pub(crate) fn extra(host: &dyn Host, level: LevelRef, plot_pos: IVec3) -> String {
    host.block_entity(level, plot_pos.to_array())
        .and_then(|be| be.data(host))
        .map_or_else(String::new, |data| Accessories::of(&data).code().to_owned())
}

#[derive(Clone, Copy)]
struct Aim {
    prev: f32,
    now: f32,
}
impl Aim {
    fn new(target: f32) -> Self {
        Self {
            prev: target,
            now: target,
        }
    }

    fn follow(&mut self, target: f32) {
        self.prev = self.now;
        // Original Chaser.exp(5) at chase speed .5. Ordinary mounted
        // burners look at the viewer, not at their placement facing.
        self.now = chase(self.now, self.now + shortest(self.now, target), 0.5, 5.0);
    }

    fn at(self, partial: f64) -> f32 {
        self.prev + shortest(self.prev, self.now) * partial.clamp(0., 1.) as f32
    }
}

static AIMS: Mutex<Option<HashMap<Cell, Aim>>> = Mutex::new(None);

pub(super) fn clear() {
    *AIMS.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

fn angle_to_viewer(rotation: DQuat, center: DVec3, viewer: Option<DVec3>) -> f32 {
    let Some(viewer) = viewer else { return 0. };
    // Same as original reverseRotation(player.position - context.position).
    let local = rotation.inverse() * (viewer - center);
    if !local.is_finite() || (local.x.abs() < 1.0e-9 && local.z.abs() < 1.0e-9) {
        return 0.;
    }
    (-local.z.atan2(local.x)).to_degrees() as f32 - 90.
}

pub(crate) fn client_tick(host: &dyn ClientHost) {
    let cells = kinetics::body_burners();
    if cells.is_empty() {
        clear();
        return;
    }
    let viewer = host.camera_entity().and_then(|p| {
        (p.is_invisible(host) != Some(true))
            .then(|| p.position(host))
            .flatten()
            .map(DVec3::from_array)
    });
    // Do not hold the animation cache while asking the pose/client cache.
    let targets: Vec<_> = cells
        .into_iter()
        .filter_map(|key @ (body, cell)| {
            let pose = crate::client::body_pose(body)?;
            let center = pose.to_world(cell.as_dvec3() + 0.5);
            Some((key, angle_to_viewer(pose.rotation, center, viewer)))
        })
        .collect();
    let mut aims = AIMS.lock().unwrap_or_else(|e| e.into_inner());
    let mut old = aims.take().unwrap_or_default();
    *aims = Some(
        targets
            .into_iter()
            .map(|(key, target)| {
                let mut aim = old.remove(&key).unwrap_or_else(|| Aim::new(target));
                aim.follow(target);
                (key, aim)
            })
            .collect(),
    );
}

pub(crate) fn parts(state: &str, body: u64, cell: IVec3, partial: f64, time: f64) -> Vec<Mesh> {
    let heat = heat_of(state);
    if heat == NONE || !time.is_finite() {
        return Vec::new();
    }
    let aim = AIMS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .and_then(|aims| aims.get(&(body, cell)).copied());
    let angle = aim.map_or(0., |a| a.at(if partial.is_finite() { partial } else { 0. }));
    let accessories = kinetics::body_burner_extra(body, cell)
        .as_deref()
        .map(Accessories::read)
        .unwrap_or_default();
    mesh_parts(heat, angle, accessories, kinetics::block_of(state) == LIQUID_BURNER, time as f32, bob_seed(cell))
}

fn around_center(degrees: f32) -> Mat4 {
    let center = Vec3::new(0.5, 0., 0.5);
    Mat4::from_translation(center)
        * Mat4::from_rotation_y(degrees.to_radians())
        * Mat4::from_translation(-center)
}

fn mesh_parts(
    physical_heat: u8,
    angle: f32,
    accessories: Accessories,
    liquid: bool,
    time: f32,
    seed: i32,
) -> Vec<Mesh> {
    if physical_heat == NONE {
        return Vec::new();
    }
    // Original moving render keeps a present Blaze at least FADING visually,
    // turns off the stationary pot geometry/scroll flame, and preserves a
    // superheated head/rods. This is not a new physical heat level.
    let view = BlazeVisual::at(physical_heat.max(FADING), 0., time, seed);
    let lift = |y| Mat4::from_translation(Vec3::new(0., y, 0.));
    let turn = around_center(angle);
    let mut parts = Vec::with_capacity(
        3 + usize::from(accessories.goggles) + usize::from(accessories.train_hat),
    );
    parts.push((view.head, (lift(view.head_y) * turn).to_cols_array()));
    if accessories.goggles {
        parts.push((MODELS[5], (lift(view.head_y + 0.5) * turn).to_cols_array()));
    }
    if accessories.train_hat || liquid {
        let matrix = lift(view.head_y + 0.75)
            * around_center(angle + 180.)
            * Mat4::from_translation(Vec3::new(0.5, 0., 0.5));
        parts.push((if liquid { LIQUID_HAT } else { TRAIN_HAT }, matrix.to_cols_array()));
        if liquid {
            parts.push((LIQUID_HAT_CANS, matrix.to_cols_array()));
        }
    }
    if let Some(rods) = view.rods {
        for (model, y) in rods {
            parts.push((model, lift(y).to_cols_array()));
        }
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn original_mounted_head_and_rods_not_fake_fuel_heat_or_stationary_flame() {
        let ids = |heat| {
            mesh_parts(heat, 0., Accessories::default(), false, 15., 0)
                .into_iter()
                .map(|(name, _)| name)
                .collect::<Vec<_>>()
        };
        assert!(ids(NONE).is_empty());
        for h in [SMOULDERING, FADING, KINDLED] {
            assert_eq!(ids(h), [MODELS[1], MODELS[8], MODELS[9]]);
        }
        assert_eq!(ids(SEETHING), [MODELS[3], MODELS[10], SUPER_RODS_2]);
        // Exact stationary branches remain distinct: no movement fallback
        // for a cold burner, and original active shape under a basin.
        assert_eq!(BlazeVisual::at(SMOULDERING, 0., 15., 0).head, MODELS[0]);
        assert_eq!(BlazeVisual::at(KINDLED, 0.175, 15., 0).head, MODELS[2]);
        assert_eq!(BlazeVisual::at(SEETHING, 0.175, 15., 0).head, MODELS[4]);
        assert_eq!(
            heat_of("create:blaze_burner[blaze=smouldering]"),
            SMOULDERING
        );
        assert!(parts("create:lit_blaze_burner", 1, IVec3::ZERO, 0., 2.).is_empty());
    }

    #[test]
    fn head_aim_and_bob_are_in_rotating_body_space() {
        let center = DVec3::new(12., -14., 21.);
        let q = DQuat::from_rotation_y(0.6) * DQuat::from_rotation_x(0.4);
        let target = DVec3::new(7., 3., -4.);
        let original = angle_to_viewer(DQuat::IDENTITY, DVec3::ZERO, Some(target));
        let mounted = angle_to_viewer(q, center, Some(center + q * target));
        assert!(shortest(original, mounted).abs() < 0.0001);
        let mut aim = Aim::new(178.);
        aim.follow(-170.);
        assert_eq!(aim.now, 183.); // five-degree cap across the seam
        assert_eq!(aim.at(0.5), 180.5);

        let p0 = mesh_parts(FADING, 52., Accessories::default(), false, 0., 0);
        let p1 = mesh_parts(FADING, 52., Accessories::default(), false, 16., 0);
        let origin = Vec3::new(0.5, 0., 0.5);
        let y = |p: Vec<Mesh>| Mat4::from_cols_array(&p[0].1).transform_point3(origin).y;
        assert!(y(p0).abs() < 0.0001);
        assert!((y(p1) - 1.0f32.sin() / 64.).abs() < 0.0001);
    }

    #[test]
    fn mounted_accessories_only_follow_actual_plot_flags() {
        let mut tag = Compound::new();
        tag.insert("Goggles".into(), Tag::Byte(0));
        tag.insert("burnTimeRemaining".into(), Tag::Int(1900));
        assert_eq!(Accessories::of(&tag).code(), "");
        tag.insert("Goggles".into(), Tag::Byte(1));
        tag.insert("TrainHat".into(), Tag::Byte(1));
        let accessories = Accessories::read(Accessories::of(&tag).code());
        let meshes = mesh_parts(FADING, 30., accessories, false, 16., 0);
        assert_eq!(meshes.len(), 5);
        assert_eq!(meshes[1].0, MODELS[5]);
        assert_eq!(meshes[2].0, TRAIN_HAT);
        assert_eq!(Accessories::read("minecraft:glass"), Accessories::default());
        assert_eq!(tag.get(&"burnTimeRemaining".into()), Some(&Tag::Int(1900)));
    }
}
