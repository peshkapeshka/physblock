//! Main-hand selected or aimed rail device. Original TrackTargetingClient uses its
//! local synced graph. Horizon's port has a server-owned graph, so the server
//! pushes only validity for the holder's own current target, never a graph dump.
//! No client->server route, user action, chunk load, or stored state is added.
use super::*;
use mod_api::{
    BlockEntityDrawContext, LightCoords, ModelInstance, Overlay, PayloadCodec, ToClient,
    WorldDrawContext,
};
use rapier3d_f64::glamx::DMat4;

const REFRESH: u64 = 4;
const LEASE: u8 = 9;
#[derive(Clone, Debug, PartialEq, Eq, PayloadCodec)]
pub(crate) struct Address {
    x: i32,
    y: i32,
    z: i32,
}
impl From<IVec3> for Address {
    fn from(p: IVec3) -> Self {
        Self {
            x: p.x,
            y: p.y,
            z: p.z,
        }
    }
}
impl Address {
    fn xyz(&self) -> IVec3 {
        IVec3::new(self.x, self.y, self.z)
    }
}
#[derive(Clone, Debug, PartialEq, Eq, PayloadCodec)]
pub(crate) struct Turn {
    other: Address,
    segment: u16,
}
#[derive(Clone, Debug, PartialEq, Eq, PayloadCodec)]
pub(crate) struct Key {
    bound: bool,
    dim: String,
    device: u8,
    rail: Address,
    front: bool,
    turn: Option<Turn>,
}
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub(crate) struct Notice {
    key: Key,
    valid: bool,
}
pub(crate) static PACKET: OnceLock<ToClient<Notice>> = OnceLock::new();
const MODELS: [&str; 3] = [
    "physblock:block/target_hint/station",
    "physblock:block/target_hint/signal",
    "physblock:block/target_hint/observer",
];
fn kind(id: &str) -> Option<u8> {
    match id {
        station::ID => Some(0),
        operations::SIGNAL => Some(1),
        operations::OBSERVER => Some(2),
        _ => None,
    }
}
impl Key {
    fn resolve(
        h: &dyn Host,
        l: LevelRef,
        p: PlayerRef,
        stack: &ItemStack,
        client: bool,
        view: impl FnOnce() -> Option<curve_point::DeviceView>,
    ) -> Option<Self> {
        let device = kind(&stack.item().id(h))?;
        let dim = l.dimension().id(h)?;
        if package::own(stack, station::SELECT).is_some() {
            return Self::read_components(dim.as_str(), device, stack);
        }
        // An unbound targeting item follows the same actual segment used on a
        // subsequent click. Only an actual native block hit can select a straight.
        let (rail, front, point) = curve_point::device_aim(h, l, p, client, view())?;
        Some(Self {
            bound: false,
            dim: dim.to_string(),
            device,
            rail: rail.into(),
            front,
            turn: point.map(|c| Turn {
                other: c.other.into(),
                segment: c.segment,
            }),
        })
    }
    fn read_components(dim: &str, device: u8, stack: &ItemStack) -> Option<Self> {
        let (rail, front, curve) = station::select(stack)?;
        // A present but malformed curve component must never become a straight marker.
        if package::own(stack, curve_point::COMPONENT).is_some() && curve.is_none() {
            return None;
        }
        Some(Self {
            bound: true,
            dim: dim.to_owned(),
            device,
            rail: rail.into(),
            front,
            turn: curve.map(|c| Turn {
                other: c.other.into(),
                segment: c.segment,
            }),
        })
    }
    fn point(&self) -> Option<curve_point::CurvePoint> {
        self.turn.as_ref().map(|c| curve_point::CurvePoint {
            other: c.other.xyz(),
            segment: c.segment,
        })
    }
}
/// Adjacent original curve indices are exactly .5 units apart on the same
/// graph edge. Java allows coexisting signals only inside .25, not .75.
fn adjacent(i: u16) -> impl Iterator<Item = u16> {
    [i.checked_sub(1), i.checked_add(1)].into_iter().flatten()
}
fn valid(h: &dyn Host, l: LevelRef, key: &Key) -> bool {
    let rail = key.rail.xyz();
    if !l.is_loaded(h, rail.to_array()) {
        return false;
    }
    let state = state_at(h, l, rail);
    graph_valid(&key.dim, key.device, rail, key.front, key.point(), &state)
}
pub(super) fn graph_valid(
    dim: &str,
    device: u8,
    rail: IVec3,
    front: bool,
    point: Option<curve_point::CurvePoint>,
    state: &str,
) -> bool {
    if block_of(state) != ID {
        return false;
    }
    let allowed = match device {
        0 => station::target_error(dim, rail, shape(state), front, point).is_none(),
        1 | 2 => operations::valid_marker(dim, rail, front, point, state, device == 2),
        _ => false,
    };
    allowed
}
pub(super) fn adjacent_occupied(
    dim: &str,
    rail: IVec3,
    point: Option<curve_point::CurvePoint>,
) -> bool {
    point.is_some_and(|c| {
        adjacent(c.segment).any(|i| {
            let nearby = Some(curve_point::CurvePoint { segment: i, ..c });
            network::station_conflict(dim, rail, nearby)
                || operations::target_conflicts_station(dim, rail, nearby)
        })
    })
}

pub(crate) fn refresh(h: &mut dyn ServerHost, l: LevelRef, tick: u64) {
    if tick % REFRESH != 0 {
        return;
    }
    let Some(tok) = PACKET.get() else {
        return;
    };
    for p in crate::level_players(h, l) {
        let Some(st) = LivingRef::new(p.entity()).hand_item(h, Hand::Main) else {
            continue;
        };
        let Some(key) = Key::resolve(h, l, p, &st, false, || None) else {
            continue;
        };
        // Only share an answer for a selection in this holder's own nearby
        // rail yard. No other player's network is broadcast.
        let Some(at) = p.entity().position(h).map(DVec3::from_array) else {
            continue;
        };
        if !at.is_finite() || at.distance_squared(key.rail.xyz().as_dvec3() + 0.5) > 64. * 64. {
            continue;
        }
        let valid = valid(h, l, &key);
        let _ = tok.send(h, p, &Notice { key, valid });
    }
}

#[derive(Default)]
struct Cache {
    notice: Option<Notice>,
    age: u8,
    draw: Option<(u8, ModelInstance)>,
}
impl Cache {
    fn permits(&mut self, actual: Option<&Key>) -> bool {
        self.age = self.age.saturating_add(1);
        self.draw = None;
        if actual.is_none()
            || self.age > LEASE
            || !self.notice.as_ref().is_some_and(|n| Some(&n.key) == actual)
        {
            self.notice = None;
            return false;
        }
        self.notice.as_ref().is_some_and(|n| n.valid)
    }
}
static UI: LazyLock<Mutex<Cache>> = LazyLock::new(Default::default);
pub(crate) fn receive(n: Notice) {
    let mut c = UI.lock().unwrap();
    c.age = 0;
    c.notice = Some(n);
    c.draw = None;
}
pub(crate) fn clear() {
    *UI.lock().unwrap() = Cache::default();
}
#[derive(Default)]
struct Transform(DMat4);
impl BlockEntityDrawContext for Transform {
    fn translate(&mut self, v: [f32; 3]) {
        self.0 *= DMat4::from_translation(DVec3::from_array(v.map(f64::from)));
    }
    fn rotate_about(&mut self, a: [f32; 3], d: f32, p: [f32; 3]) {
        let p = DVec3::from_array(p.map(f64::from));
        self.0 *= DMat4::from_translation(p)
            * DMat4::from_axis_angle(
                DVec3::from_array(a.map(f64::from)),
                f64::from(d).to_radians(),
            )
            * DMat4::from_translation(-p);
    }
}
fn instance(origin: IVec3, pose: Transform, light: LightCoords) -> ModelInstance {
    let center = DVec3::new(0.5, 0., 0.5);
    let m = pose.0
        * DMat4::from_translation(center)
        * DMat4::from_scale(DVec3::splat(17. / 16.))
        * DMat4::from_translation(-center);
    let a = m.to_cols_array();
    ModelInstance::new(
        origin.as_dvec3().to_array(),
        [
            a[0], a[4], a[8], a[12], a[1], a[5], a[9], a[13], a[2], a[6], a[10], a[14],
        ]
        .map(|x| x as f32),
        0xffff_ffff,
        light,
        Overlay::NONE,
    )
}
pub(crate) fn tick(h: &dyn ClientHost) {
    let context = h
        .local_player()
        .and_then(|p| {
            Some((
                p,
                p.entity().level(h)?,
                LivingRef::new(p.entity()).hand_item(h, Hand::Main)?,
            ))
        })
        .and_then(|(p, l, s)| {
            Some((
                l,
                Key::resolve(h, l, p, &s, true, || curve_point::client_view(h, p))?,
            ))
        });
    if !UI
        .lock()
        .unwrap()
        .permits(context.as_ref().map(|(_, key)| key))
    {
        return;
    }
    let Some((l, key)) = context else {
        return;
    };
    let q = key.rail.xyz();
    if !l.is_loaded(h, q.to_array()) {
        return;
    }
    let s = state_at(h, l, q);
    if block_of(&s) != ID {
        return;
    }
    let mut pose = Transform(DMat4::IDENTITY);
    if let Some(curve) = key.point() {
        let Some(c) = curve_point::find(h, l, q, curve) else {
            return;
        };
        if !curve_point::apply_curve_marker(&mut pose, q, c, curve, key.front) {
            return;
        }
    } else {
        let [a] = axes(shape(&s)) else {
            return;
        };
        track_overlay::apply_linear(&mut pose, IVec3::ZERO, *a, key.front);
    }
    let Some(light) = l
        .brightness(h, mod_api::LightLayer::Block, q.to_array())
        .zip(l.brightness(h, mod_api::LightLayer::Sky, q.to_array()))
        .and_then(|(b, s)| LightCoords::new(b.try_into().ok()?, s.try_into().ok()?))
    else {
        return;
    };
    let mut cache = UI.lock().unwrap();
    if cache
        .notice
        .as_ref()
        .is_some_and(|n| n.valid && n.key == key)
    {
        cache.draw = Some((key.device, instance(q, pose, light)));
    }
}
pub(crate) fn draw(d: &mut dyn WorldDrawContext) {
    let Some((device, inst)) = UI.lock().unwrap().draw else {
        return;
    };
    if let Some(model) = MODELS
        .get(device as usize)
        .and_then(|id| create::model_ref(id))
    {
        let _ = d.draw_model_instances(model, &[inst]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn base() -> Key {
        Key {
            bound: true,
            dim: "minecraft:overworld".into(),
            device: 0,
            rail: IVec3::new(5, 4, 3).into(),
            front: false,
            turn: None,
        }
    }
    fn receipt() -> Cache {
        Cache {
            notice: Some(Notice {
                key: base(),
                valid: true,
            }),
            ..Cache::default()
        }
    }
    #[test]
    fn only_the_unchanged_authorized_main_hand_target_survives_until_receipt_expiry() {
        let exact = base();
        let mut c = receipt();
        for _ in 0..LEASE {
            assert!(c.permits(Some(&exact)));
        }
        assert!(!c.permits(Some(&exact)));
        assert!(c.notice.is_none());
        for changed in [
            Key {
                bound: false,
                ..base()
            },
            Key {
                dim: "minecraft:the_nether".into(),
                ..base()
            },
            Key {
                device: 1,
                ..base()
            },
            Key {
                front: true,
                ..base()
            },
            Key {
                rail: IVec3::X.into(),
                ..base()
            },
            Key {
                turn: Some(Turn {
                    other: IVec3::Z.into(),
                    segment: 0,
                }),
                ..base()
            },
        ] {
            let mut c = receipt();
            assert!(!c.permits(Some(&changed)));
            assert!(!c.permits(Some(&exact)));
        }
        let mut c = receipt();
        assert!(!c.permits(None));
        assert!(c.notice.is_none());
        let mut c = receipt();
        c.notice.as_mut().unwrap().valid = false;
        assert!(!c.permits(Some(&exact)));
    }
    #[test]
    fn real_stack_components_select_the_original_point_not_cursor_and_reject_a_malformed_turn() {
        let mut st = ItemStack::of(mod_api::__private::parts_installation::item_key(42));
        let q = IVec3::new(13, 7, -5);
        assert!(Key::read_components("a:b", 0, &st).is_none());
        package::set_component(
            &mut st,
            station::SELECT,
            Some(Tag::IntArray(q.to_array().to_vec())),
        );
        package::set_component(&mut st, station::DIRECTION, Some(Tag::Byte(1)));
        let data = Key::read_components("a:b", 2, &st).unwrap();
        assert!(data.front);
        assert_eq!(data.rail.xyz(), q);
        assert!(data.turn.is_none());
        let point = curve_point::CurvePoint {
            other: q + IVec3::new(7, 1, 9),
            segment: 5,
        };
        package::set_component(
            &mut st,
            curve_point::COMPONENT,
            Some(Tag::Compound(point.nbt(q))),
        );
        assert_eq!(
            Key::read_components("a:b", 1, &st).unwrap().point(),
            Some(point)
        );
        package::set_component(
            &mut st,
            curve_point::COMPONENT,
            Some(Tag::Compound(Compound::new())),
        );
        assert!(Key::read_components("a:b", 1, &st).is_none());
        for (i, id) in [station::ID, operations::SIGNAL, operations::OBSERVER]
            .into_iter()
            .enumerate()
        {
            assert_eq!(kind(id), Some(i as u8));
        }
        assert_eq!(kind(ID), None);
    }
    #[test]
    fn model_scale_is_anchored_at_bottom_centre_with_real_light_and_no_overlay() {
        let origin = IVec3::new(12000, 70, -15500);
        let l = LightCoords::new(5, 11).unwrap();
        let inst = instance(origin, Transform(DMat4::IDENTITY), l);
        assert_eq!(inst.origin, origin.as_dvec3().to_array());
        assert_eq!(inst.light, l);
        assert_eq!(inst.overlay, Overlay::NONE);
        let m = inst.transform;
        let at = |p: [f32; 3]| {
            std::array::from_fn::<_, 3, _>(|i| {
                m[i * 4] * p[0] + m[i * 4 + 1] * p[1] + m[i * 4 + 2] * p[2] + m[i * 4 + 3]
            })
        };
        assert_eq!(at([0.5, 0., 0.5]), [0.5, 0., 0.5]);
        assert_eq!(at([1., 1., 1.]), [1. + 1. / 32., 17. / 16., 1. + 1. / 32.]);
        for (name, json) in [
            (
                "station",
                include_str!("../../assets/physblock/models/block/target_hint/station.json"),
            ),
            (
                "signal",
                include_str!("../../assets/physblock/models/block/target_hint/signal.json"),
            ),
            (
                "observer",
                include_str!("../../assets/physblock/models/block/target_hint/observer.json"),
            ),
        ] {
            assert!(json.contains(&format!("create:block/track_overlay/{name}")));
            assert!(json.contains("minecraft:cutout_mipped"));
            let id = format!("physblock:block/target_hint/{name}");
            assert!(kinetics::EXTRA_MODELS.contains(&id.as_str()));
        }
    }
}
