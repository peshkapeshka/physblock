//! Create 6.0.10 (MIT): CouplingRenderer, CartEndpoint, AllPartialModels.
//! Draw the original moving attachment, ring and connector at the two live
//! tracked carts. Internal two-assembler couplings have no visible connector.
use super::*;
use mod_api::{
    LightCoords, LightLayer, ModelInstance, Overlay, PayloadCodec, ToClient, WorldDrawContext,
};
use rapier3d_f64::glamx::DMat4;

pub(crate) const MODELS: [&str; 3] = [
    "create:entity/minecart_coupling/attachment",
    "create:entity/minecart_coupling/ring",
    "create:entity/minecart_coupling/connector",
];
#[derive(Debug, Clone, PartialEq, PayloadCodec)]
pub(crate) struct EndVisual {
    entity: i32,
    x: f64,
    y: f64,
    z: f64,
}
impl EndVisual {
    fn axis(&self) -> DVec3 {
        DVec3::new(self.x, self.y, self.z).normalize_or_zero()
    }
    pub(super) fn new(entity: u32, axis: DVec3) -> Self {
        Self {
            entity: entity as i32,
            x: axis.x,
            y: axis.y,
            z: axis.z,
        }
    }
}
#[derive(Debug, Clone, PartialEq, PayloadCodec)]
pub(crate) struct Pair {
    pub a: EndVisual,
    pub b: EndVisual,
}
/// Постройка на вагонетке: её тела (первое — она сама), вагонетка и опорная точка.
#[derive(Debug, Clone, PartialEq, PayloadCodec)]
pub(crate) struct Load {
    pub bodies: Vec<i64>,
    pub entity: i32,
    pub x: f64,
    pub y: f64,
    pub z: f64,
}
#[derive(Debug, Clone, PartialEq, PayloadCodec)]
pub(crate) struct Wire {
    pub dim: String,
    pub pairs: Vec<Pair>,
    pub loads: Vec<Load>,
}
pub(crate) static PACKET: OnceLock<ToClient<Wire>> = OnceLock::new();
#[derive(Default)]
struct ClientView {
    dim: String,
    age: u8,
    pairs: Vec<Pair>,
    loads: Vec<Load>,
    poses: HashMap<i32, [DVec3; 2]>,
}
static CLIENT: LazyLock<Mutex<ClientView>> = LazyLock::new(Default::default);
pub(crate) fn clear() {
    *CLIENT.lock().unwrap() = ClientView::default();
}
pub(crate) fn receive(w: Wire) {
    let mut s = CLIENT.lock().unwrap();
    if s.dim != w.dim {
        *s = ClientView {
            dim: w.dim,
            ..ClientView::default()
        };
    }
    s.pairs = w.pairs;
    s.loads = w.loads;
    s.age = 0;
}
pub(crate) fn tick(h: &dyn ClientHost) {
    let mut s = CLIENT.lock().unwrap();
    s.age = s.age.saturating_add(1);
    if s.age > 30 {
        s.poses.clear();
        s.pairs.clear();
        s.loads.clear();
        crate::client::align_to_carts(&[]);
        return;
    }
    let ids: HashSet<i32> = s
        .pairs
        .iter()
        .flat_map(|p| [p.a.entity, p.b.entity])
        .chain(s.loads.iter().map(|l| l.entity))
        .collect();
    s.poses.retain(|id, _| ids.contains(id));
    for id in ids {
        if let Some(p) = h
            .entity(id as u32)
            .filter(|e| {
                e.kind(h)
                    .is_some_and(|k| MINECARTS.contains(&k.id(h).as_str()))
            })
            .and_then(|e| e.position(h))
            .map(v3)
        {
            let place = s.poses.entry(id).or_insert([p, p]);
            if place[1].distance_squared(p) > 4. {
                *place = [p, p];
            } else {
                *place = [place[1], p];
            }
        } else {
            s.poses.remove(&id);
        }
    }
    let loads: Vec<_> = s
        .loads
        .iter()
        .filter_map(|l| Some((l.bodies.iter().map(|b| *b as u64).collect(), DVec3::new(l.x, l.y, l.z), s.poses.get(&l.entity)?[1])))
        .collect();
    drop(s);
    crate::client::align_to_carts(&loads);
}
fn angles(v: DVec3) -> (f64, f64) {
    ((-v.z).atan2(v.x), v.y.atan2(v.z.hypot(v.x)))
}
fn rotation(v: DVec3) -> DMat4 {
    let (y, p) = angles(v);
    DMat4::from_quat(DQuat::from_rotation_y(y) * DQuat::from_rotation_z(p))
}
fn endpoint(p: DVec3, axis: DVec3, towards: DVec3) -> (DVec3, DVec3) {
    let axis = if axis == DVec3::ZERO {
        (towards - p).with_y(0.).normalize_or_zero()
    } else if axis.dot(towards - p) < 0. {
        -axis
    } else {
        axis
    };
    (p + DVec3::Y * 0.5 + axis * (13. / 16.), axis)
}
fn model(p: DVec3, t: DMat4, light: LightCoords) -> ModelInstance {
    let a = t.to_cols_array();
    ModelInstance::new(
        p.to_array(),
        [
            a[0], a[4], a[8], a[12], a[1], a[5], a[9], a[13], a[2], a[6], a[10], a[14],
        ]
        .map(|v| v as f32),
        0xffffffff,
        light,
        Overlay::NONE,
    )
}
pub(crate) fn render(h: &dyn ClientHost, d: &mut dyn WorldDrawContext, camera: [f64; 3], pt: f32) {
    let Some(l) = h.local_player().and_then(|p| p.level(h)) else {
        return;
    };
    let Some(dim) = l.dimension().id(h) else {
        return;
    };
    let camera = v3(camera);
    let mut batches: [Vec<ModelInstance>; 3] = Default::default();
    {
        let s = CLIENT.lock().unwrap();
        if s.dim != dim {
            return;
        }
        let light = |p: DVec3| {
            let pos = p.floor().as_ivec3().to_array();
            [
                l.brightness(h, LightLayer::Block, pos).unwrap_or(0) as u8,
                l.brightness(h, LightLayer::Sky, pos).unwrap_or(15) as u8,
            ]
        };
        let lm = |p: [u8; 2]| LightCoords::new(p[0], p[1]).unwrap_or(LightCoords::FULL_BRIGHT);
        for pair in &s.pairs {
            let pos = |e: &EndVisual| {
                let x = s.poses.get(&e.entity)?;
                Some(x[0].lerp(x[1], f64::from(pt.clamp(0., 1.))))
            };
            let (Some(a), Some(b)) = (pos(&pair.a), pos(&pair.b)) else {
                continue;
            };
            if a.distance_squared(camera) > 96. * 96. && b.distance_squared(camera) > 96. * 96. {
                continue;
            }
            let (a, da) = endpoint(a, pair.a.axis(), b);
            let (b, db) = endpoint(b, pair.b.axis(), a);
            let between = b - a;
            if between.length_squared() < 1e-8 || between.length_squared() > 48. * 48. {
                continue;
            }
            let al = light(a);
            let bl = light(b);
            for (p, axis, lc) in [(a, da, al), (b, db, bl)] {
                batches[0].push(model(p, rotation(axis), lm(lc)));
                batches[1].push(model(p, rotation(between), lm(lc)));
            }
            let combined = [(al[0] + bl[0]) / 2, (al[1] + bl[1]) / 2];
            batches[2].push(model(
                a,
                rotation(between) * DMat4::from_scale(DVec3::new(between.length(), 1., 1.)),
                lm(combined),
            ));
        }
    }
    for (m, items) in MODELS.into_iter().zip(batches) {
        if !items.is_empty()
            && let Some(model) = create::model_ref(m)
        {
            let _ = d.draw_model_instances(model, &items);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn connector_faces_each_cart_instead_of_inverting_with_rail_axis() {
        let (a, ad) = endpoint(DVec3::ZERO, DVec3::NEG_X, DVec3::new(3., 0., 0.));
        let (b, bd) = endpoint(DVec3::X * 3., DVec3::X, DVec3::ZERO);
        assert_eq!(ad, DVec3::X);
        assert_eq!(bd, DVec3::NEG_X);
        assert!(((b - a).length() - (3. - 26. / 16.)).abs() < 1e-8);
    }
}
