//! Create 6.0.10 (MIT): TrackBlockOutline, TrackTargetingBlockItem,
//! TrackGraphHelper.getBezierGraphLocationAt, TrackBlock.prepareTrackOverlay.
use super::*;

mod free_hover;
pub(crate) use free_hover::free_track_lines;
pub(super) use free_hover::hovered;

/// Самая длинная кривая, какую допускают настройки: сохранённые концы не дальше.
const LONGEST: f64 = 128. + 16.;
/// `maxTrackPlacementLength` + 16.
pub(super) fn range() -> f64 {
    f64::from(cfg::MAX_TRACK_PLACEMENT_LENGTH.get()) + 16.
}
pub(super) const NBT: &str = "Bezier";
pub(crate) const COMPONENT: &str = "create:track_targeting_item_bezier";

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub(super) struct CurvePoint {
    pub other: IVec3,
    pub segment: u16,
}
impl CurvePoint {
    pub fn read(c: &Compound, primary: IVec3) -> Option<Self> {
        let Tag::Int(segment) = c.get(&"Segment".into())? else {
            return None;
        };
        let Tag::IntArray(key) = c.get(&"Key".into())? else {
            return None;
        };
        let offset = IVec3::from_array(key.as_slice().try_into().ok()?);
        if offset == IVec3::ZERO || offset.as_dvec3().length_squared() > LONGEST * LONGEST {
            return None;
        }
        Some(Self {
            other: primary.checked_add(offset)?,
            segment: u16::try_from(*segment).ok()?,
        })
    }
    pub fn nbt(self, primary: IVec3) -> Compound {
        Compound::from_iter([
            ("Segment".into(), Tag::Int(i32::from(self.segment))),
            (
                "Key".into(),
                Tag::IntArray((self.other - primary).to_array().to_vec()),
            ),
        ])
    }
    pub fn from_component(st: &ItemStack, primary: IVec3) -> Option<Self> {
        let Tag::Compound(c) = package::own(st, COMPONENT)? else {
            return None;
        };
        Self::read(&c, primary)
    }
    pub fn is_well_formed(self, c: Curve) -> bool {
        usize::from(self.segment) + 2 <= c.count()
    }
}
/// Different level generations never share render-derived values. This index
/// merely helps find candidates; at use time the current loaded BE is reread.
static CURVE_CLIENT: LazyLock<Mutex<HashSet<(LevelRef, IVec3)>>> = LazyLock::new(Default::default);
pub(super) fn seen(h: &dyn ClientHost, pos: IVec3, curves: &[(Curve, bool)]) {
    if !curves.iter().any(|(_, primary)| *primary) {
        return;
    }
    let Some(l) = h.local_player().and_then(|p| p.entity().level(h)) else {
        return;
    };
    let mut index = CURVE_CLIENT.lock().unwrap_or_else(|e| e.into_inner());
    if index.len() >= 16384 || index.iter().next().is_some_and(|(level, _)| *level != l) {
        index.retain(|(level, q)| *level == l && l.is_loaded(h, q.to_array()));
    }
    if index.len() < 16384 {
        index.insert((l, pos));
    }
}

fn intersect(o: DVec3, d: DVec3, ext: DVec3, limit: f64) -> Option<f64> {
    let (mut lo, mut hi) = (0_f64, limit);
    for i in 0..3 {
        if d[i].abs() < 1e-9 {
            if o[i].abs() > ext[i] {
                return None;
            }
        } else {
            let mut a = (-ext[i] - o[i]) / d[i];
            let mut b = (ext[i] - o[i]) / d[i];
            if a > b {
                std::mem::swap(&mut a, &mut b);
            }
            lo = lo.max(a);
            hi = hi.min(b);
            if lo > hi {
                return None;
            }
        }
    }
    Some(lo)
}
fn pick(
    curves: impl IntoIterator<Item = Curve>,
    origin: DVec3,
    look: DVec3,
    limit: f64,
) -> Option<(IVec3, bool, CurvePoint)> {
    let mut best: Option<(f64, f64, IVec3, bool, CurvePoint)> = None;
    for c in curves {
        // The cubic lies in its control-point hull. A cheap broad ray reject
        // before arc sampling keeps the hover outline inexpensive on rail yards.
        let control_a = c.a.point + c.a.axis.as_dvec3().normalize_or_zero() * c.h;
        let control_b = c.b.point + c.b.axis.as_dvec3().normalize_or_zero() * c.h;
        let low = c.a.point.min(c.b.point).min(control_a).min(control_b) - DVec3::splat(1.25);
        let high = c.a.point.max(c.b.point).max(control_a).max(control_b) + DVec3::splat(1.25);
        if intersect(origin - (low + high) * 0.5, look, (high - low) * 0.5, limit).is_none() {
            continue;
        }
        let points = c.segment_ts();
        for (i, t) in points.windows(3).enumerate() {
            let p = c.sample(t[0]).0;
            let q = c.sample(t[2]).0;
            let dir = (q - p).normalize_or_zero();
            let side = up(c, t[1]).cross(dir).normalize_or_zero();
            if side == DVec3::ZERO {
                continue;
            }
            let normal = dir.cross(side);
            let anchor = (p + q) * 0.5 + normal * 0.11;
            let local = |v: DVec3| DVec3::new(v.dot(side), v.dot(normal), v.dot(dir));
            let o = local(origin - anchor);
            let d = local(look);
            let Some(hit) = intersect(o, d, DVec3::new(1.09, 0.145, (q - p).length() / 2.), limit)
            else {
                continue;
            };
            let score = (o + d * hit).with_y(0.).length_squared();
            let key = CurvePoint {
                other: c.b.pos,
                segment: i as u16,
            };
            let candidate = (hit, score, c.a.pos, look.dot(dir) < 0., key);
            if best.is_none_or(|(a, b, rail, _, prior)| {
                hit.total_cmp(&a)
                    .then_with(|| score.total_cmp(&b))
                    .then_with(|| {
                        (c.a.pos.to_array(), key.other.to_array(), key.segment).cmp(&(
                            rail.to_array(),
                            prior.other.to_array(),
                            prior.segment,
                        ))
                    })
                    .is_lt()
            }) {
                best = Some(candidate);
            }
        }
    }
    best.map(|(_, _, p, front, point)| (p, front, point))
}
pub(super) fn aim(
    h: &dyn Host,
    l: LevelRef,
    p: PlayerRef,
    client: bool,
) -> Option<(IVec3, bool, CurvePoint)> {
    let (eye,look,reach,hit,limit)=ray(h,l,p,None)?;
    // Legacy train relocation path is independent of held device binding.
    pick(curves_near(h,l,eye,reach,client),eye,look,limit+if hit.miss{0.}else{0.001})
}
#[derive(Clone,Copy)]
pub(super) struct DeviceView {eye:DVec3, pub(super) look:DVec3, entity_cap:Option<f64>}
fn ray(h:&dyn Host,l:LevelRef,p:PlayerRef,view:Option<DeviceView>)->Option<(DVec3,DVec3,f64,mod_api::ClipHit,f64)>{
    let (eye,look)=if let Some(v)=view{(v.eye,v.look.normalize_or_zero())}else{
        (DVec3::from_array(p.entity().eye_position(h)?), DVec3::from_array(p.entity().view_vector(h)?).normalize_or_zero())
    };
    if !eye.is_finite() || !look.is_finite() || look == DVec3::ZERO {
        return None;
    }
    let reach = LivingRef::new(p.entity())
        .attribute_value(h, "minecraft:block_interaction_range")
        .unwrap_or(4.5)
        .clamp(0., 64.);
    let hit = l.clip(
        h,
        eye.to_array(),
        (eye + look * reach).to_array(),
        mod_api::ClipBlock::Outline,
        mod_api::ClipFluid::None,
    )?;
    let limit = if hit.miss {
        reach
    } else {
        eye.distance(DVec3::from_array(hit.location)).min(reach)
    };
    Some((eye,look,reach,hit,limit))
}
fn curves_near(h:&dyn Host,l:LevelRef,eye:DVec3,reach:f64,client:bool)->Vec<Curve>{
    if client {
        let positions: Vec<_> = CURVE_CLIENT
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .filter(|(level, q)| {
                *level == l && q.as_dvec3().distance_squared(eye) < (range() + reach).powi(2)
            })
            .map(|&(_, q)| q)
            .collect();
        positions
            .into_iter()
            .filter(|q| l.is_loaded(h, q.to_array()))
            .flat_map(|q| saved(h, l, q))
            .filter(|(_, primary)| *primary)
            .map(|(c, _)| c)
            .collect()
    } else {
        network::nearby_curves(
            h.dimension(),
            eye.floor().as_ivec3(),
            (range() + reach).ceil() as i32,
        )
    }
 }
pub(super) fn client_view(h:&dyn ClientHost,p:PlayerRef)->Option<DeviceView>{
    let ent=p.entity();
    if h.camera_entity().is_some_and(|current|current!=ent){return None;}
    let cam=h.camera().filter(|_|h.camera_type().is_first_person());
    let eye=DVec3::from_array(ent.eye_position(h).or_else(||cam.as_ref().map(|c|c.position))?);
    let look=ent.view_vector(h).map(DVec3::from_array)
        .or_else(||ent.rotation(h).map(|r|mech::look_vec(r[0],r[1])))
        .or_else(||cam.as_ref().map(|c|mech::look_vec(c.yaw,c.pitch)))?;
    let entity_cap=if let Some(mod_api::CrosshairTarget::Entity{point,..})=h.crosshair_target(){
        let d=eye.distance(DVec3::from_array(point)); if !d.is_finite(){return None;} Some(d)
    }else{None};
    Some(DeviceView{eye,look,entity_cap})
}
pub(super) fn device_aim(h:&dyn Host,l:LevelRef,p:PlayerRef,client:bool,view:Option<DeviceView>)->Option<(IVec3,bool,Option<CurvePoint>)>{
    if client && view.is_none(){return None;}
    let entity_cap=view.and_then(|v|v.entity_cap);
    let (eye,look,reach,hit,limit)=ray(h,l,p,view)?;
    let limit=entity_cap.map_or(limit,|cap|cap.min(limit));
    if let Some((rail,front,curve))=free_hover::binding_selection(curves_near(h,l,eye,reach,client),eye,look,limit){
        // A persisted index can outlive a chunk or rail; never authorize that
        // candidate or fetch its chunk solely to form a hover/click.
        return (l.is_loaded(h,rail.to_array()) && block_of(&state_at(h,l,rail))==ID && find(h,l,rail,curve).is_some())
            .then_some((rail,front,Some(curve)));
    }
    if hit.miss || hit.world_border || entity_cap.is_some() || !l.is_loaded(h,hit.block){return None;}
    let rail=IVec3::from_array(hit.block);
    let state=state_at(h,l,rail);
    if block_of(&state)!=ID{return None;}
    let [axis]=axes(shape(&state)) else{return None;};
    Some((rail,look.dot(axis.as_dvec3()*DVec3::new(1.,0.,1.))<0.,None))
}
pub(super) fn binding_curve(h:&dyn Host,l:LevelRef,p:PlayerRef,client:bool,view:Option<DeviceView>)->Option<(IVec3,bool,CurvePoint)>{
    let (rail,front,point)=device_aim(h,l,p,client,view)?;
    Some((rail,front,point?))
}
pub(super) fn find(h: &dyn Host, l: LevelRef, rail: IVec3, point: CurvePoint) -> Option<Curve> {
    saved(h, l, rail).into_iter().find_map(|(c, primary)| {
        (primary && c.b.pos == point.other && point.is_well_formed(c)).then_some(c)
    })
}
pub(super) fn render(
    h: &dyn Host,
    l: LevelRef,
    draw: &mut dyn mod_api::BlockEntityDrawContext,
    origin: IVec3,
    rail: IVec3,
    front: bool,
    point: CurvePoint,
    model: &str,
) {
    let Some(c) = find(h, l, rail, point) else {
        return;
    };
    let ambient=draw.light();
    draw.push();
    draw.set_light(super::track_overlay::target_light(h,l,rail,ambient));
    if apply_curve_marker(draw, origin, c, point, front) {
        create::draw_model(draw, model, &[], None);
    }
    draw.set_light(ambient);
    draw.pop();
}

pub(super) fn apply_curve_marker(draw: &mut dyn mod_api::BlockEntityDrawContext, origin: IVec3, c: Curve, point: CurvePoint, front: bool) -> bool {
    if point.other != c.b.pos || !point.is_well_formed(c) { return false; }
    let i=usize::from(point.segment)+1;
    let n=c.count() as f64;
    // prepareTrackOverlay evaluates getPosition at uniform parametric fractions,
    // explicitly NOT at the length-adjusted samples used to tessellate the track.
    // BezierConnection.getPosition passes its parameter to VecHelper as a float.
    let sample=|j:usize| c.sample(f64::from((j as f64/n) as f32));
    let (q,derivative)=sample(i);
    let dir=(sample(i+1).0-sample(i-1).0).normalize_or_zero();
    let t=i as f64/n;
    let sided=up(c,t).cross(derivative).normalize_or_zero();
    if dir==DVec3::ZERO || sided==DVec3::ZERO {return false;}
    let normal=derivative.cross(sided);
    let rot=angles(normal,dir);
    draw.translate((q-origin.as_dvec3()-DVec3::new(0.5,0.25,0.5)).as_vec3().to_array());
    draw.rotate_about([0.,1.,0.], rot[0], [0.5;3]);
    draw.rotate_about([1.,0.,0.], rot[1], [0.5;3]);
    draw.translate([0.,0.25,0.]);
    if !front { draw.rotate_about([0.,1.,0.],180.,[0.5;3]); }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn curve_middle_hit_is_not_an_endpoint_ray_and_honors_occluder_distance() {
        let a = End::from(IVec3::ZERO, "xo", DVec3::X).unwrap();
        let b = End::from(IVec3::new(9, 0, 9), "zo", DVec3::NEG_Z).unwrap();
        let c = Curve::new(a, b);
        let index = c.count() / 2;
        let center = c.sample(c.segment_ts()[index]).0;
        let eye = center + DVec3::Y * 4.;
        let (p, _, point) = pick([c], eye, DVec3::NEG_Y, 4.5).unwrap();
        assert_eq!(p, a.pos);
        assert_eq!(point.other, b.pos);
        assert_ne!(point.segment, 0);
        assert!((i32::from(point.segment) + 1 - index as i32).abs() <= 1);
        assert!(pick([c], eye, DVec3::NEG_Y, 2.).is_none());
        assert_eq!(CurvePoint::read(&point.nbt(a.pos), a.pos), Some(point));
    }
}


#[cfg(test)]
mod original_curve_marker_tests {
    use super::*;
    use rapier3d_f64::glamx::DMat4;
    #[derive(Default)] struct Recorder(DMat4);
    impl mod_api::BlockEntityDrawContext for Recorder {
        fn translate(&mut self, value:[f32;3]) {
            self.0 *= DMat4::from_translation(DVec3::from_array(value.map(f64::from)));
        }
        fn rotate_about(&mut self, axis:[f32;3], deg:f32, center:[f32;3]) {
            let pivot=DVec3::from_array(center.map(f64::from));
            self.0 *= DMat4::from_translation(pivot) * DMat4::from_axis_angle(DVec3::from_array(axis.map(f64::from)),f64::from(deg).to_radians()) * DMat4::from_translation(-pivot);
        }
    }
    fn curve(rise:i32)->Curve {
        let a=End::from(IVec3::new(-30,84,12), "xo", DVec3::X).unwrap();
        let b=End::from(IVec3::new(-14,84+rise,28), "zo", DVec3::NEG_Z).unwrap();
        Plan::solve(a,b,false).unwrap().curve().unwrap()
    }
    // Source coordinate oracle, independent of the pose recorder and angles():
    // the marker's symmetric centre and local Z advance on the surface plane.
    fn check(c:Curve,index:usize) {
        let n=c.count(); let i=index+1;
        let sample=|k:usize| c.sample(f64::from((k as f64/n as f64) as f32)).0;
        let q=sample(i); let v=(sample(i+1)-sample(i-1)).normalize();
        let side=DVec3::Y.cross(v).normalize();
        let normal=v.cross(side);
        // Model transform centres on (.5,.5,.5). After the two opposite quarter
        // translations the model's centre sits -Y/4 before rotation and +local Y/4 after.
        let center=q+DVec3::Y*0.25+normal*0.25;
        let origin=c.a.pos;
        for front in [true,false] {
            let mut r=Recorder(DMat4::IDENTITY);
            assert!(apply_curve_marker(&mut r,origin,c,CurvePoint{other:c.b.pos,segment:index as u16},front));
            let actual=r.0.transform_point3(DVec3::splat(0.5))+origin.as_dvec3();
            let delta=actual.distance(center);
            assert!(delta<3e-6,"index {index}/{n}, front={front}: marker centre error {delta:.9} blocks");
            let z=r.0.transform_vector3(DVec3::Z);
            assert!(z.distance(if front {v} else {-v})<3e-6,"forward");
            assert!(r.0.transform_vector3(DVec3::Y).distance(normal)<3e-6,"surface");
        }
    }
    #[test] fn authored_flat_bend_marker_uses_source_fraction_not_track_tessellation() {
        let c=curve(0); for i in [0, c.count()/5, c.count()/2, c.count()-2] {check(c,i);}
    }
    #[test] fn graded_bend_marker_uses_original_pivot_pair_in_both_directions() {
        let c=curve(3); for i in [0,c.count()/5,c.count()/2,c.count()-2] {check(c,i);}
    }
    #[test] fn stale_or_out_of_range_segments_do_not_transform_draw_context() {
        let c=curve(3); let mut r=Recorder(DMat4::IDENTITY);
        for point in [CurvePoint{other:c.a.pos,segment:0},CurvePoint{other:c.b.pos,segment:u16::MAX}] {
            assert!(!apply_curve_marker(&mut r,c.a.pos,c,point,true)); assert_eq!(r.0,DMat4::IDENTITY);
        }
    }
}

#[cfg(test)]
mod device_aim_host_tests {
    use super::*;
    use mod_api::prelude::*;
    struct Scene {level:LevelRef, hit:mod_api::ClipHit, loaded:bool, state:&'static str}
    impl Host for Scene {fn backend(&self)->Option<mod_api::BackendRef<'_>>{Some(mod_api::__private::parts_installation::backend_ref(self))}}
    impl mod_api::prelude::LevelsClientBackend for Scene {
        fn level_tick_rate(&self, _: mod_api::LevelRef) -> Result<Option<f32>, mod_api::LevelReadError> {
            unreachable!()
        }
    }
    impl mod_api::Backend for Scene {}
    mod_api::impl_host_areas!(Scene,except(block_states));
    mod_api::impl_backend_areas!(Scene,except(levels,living));
    impl BlockStatesHost for Scene {fn block_state_string(&self,_:mod_api::BlockState)->Option<String>{Some(self.state.into())}}
    impl LivingClientBackend for Scene {}
    impl LivingBackend for Scene {
        fn living_attribute_value(&self,_:LivingRef,id:&str)->Option<f64>{
            assert_eq!(id,"minecraft:block_interaction_range");Some(4.5)
        }
    }
    impl LevelsBackend for Scene {
        fn level_is_loaded(&self,l:LevelRef,pos:[i32;3])->bool{l==self.level&&self.loaded&&pos==self.hit.block}
        fn level_clip(&self,l:LevelRef,from:[f64;3],to:[f64;3],blocks:mod_api::ClipBlock,fluid:mod_api::ClipFluid)->Option<mod_api::ClipHit>{
            assert_eq!(l,self.level);assert_eq!(blocks,mod_api::ClipBlock::Outline);assert_eq!(fluid,mod_api::ClipFluid::None);
            assert!((DVec3::from_array(from).distance(DVec3::from_array(to))-4.5).abs()<1e-10);Some(self.hit)
        }
        fn level_block_state(&self,l:LevelRef,pos:[i32;3])->Option<mod_api::BlockState>{
            (self.loaded&&l==self.level&&pos==self.hit.block).then(||mod_api::BlockStateRecord::new(mod_api::__private::parts_installation::block_key(12),0).into())
        }
    }
    #[test]
    fn actual_sdk_outline_clip_supplies_a_visible_straight_marker_not_air_entity_crossing_or_unloaded() {
        let mut f=mod_api::testing::FakeHost::new(); let l=f.level.level(); f.players.join(42,12,l);
        let p=f.player(42).unwrap();
        let rail=IVec3::new(21,17,27);
        let hit=mod_api::ClipHit{miss:false,block:rail.to_array(),face:mod_api::BlockFace::Up,location:(rail.as_dvec3()+DVec3::new(0.5,0.125,0.5)).to_array(),inside:false,world_border:false};
        let mut scene=Scene{level:l,loaded:true,state:"create:track[shape=xo]",hit};
        let test=|s:&Scene,dx:f64,entity_cap:Option<f64>| {
            let look=DVec3::new(dx,-1.,0.).normalize();
            let eye=DVec3::from_array(s.hit.location)-look*3.;
            device_aim(s,l,p,true,Some(DeviceView{eye,look,entity_cap}))
        };
        assert_eq!(test(&scene,-0.4,None),Some((rail,true,None)));
        assert_eq!(test(&scene,0.4,None),Some((rail,false,None)));
        assert!(test(&scene,-0.4,Some(1.5)).is_none());
        scene.hit.miss=true;assert!(test(&scene,-0.4,None).is_none());scene.hit.miss=false;
        scene.hit.world_border=true;assert!(test(&scene,-0.4,None).is_none());scene.hit.world_border=false;
        scene.loaded=false;assert!(test(&scene,-0.4,None).is_none());scene.loaded=true;
        scene.state="minecraft:stone";assert!(test(&scene,-0.4,None).is_none());
        scene.state="create:track[shape=cr_o]";assert!(test(&scene,-0.4,None).is_none());
        assert!(device_aim(&scene,l,p,true,None).is_none());
    }
}
