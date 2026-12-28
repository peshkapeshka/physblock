//! Create 6.0.10 (MIT): TrackTargetingBlockItem/Behaviour, SignalBlock/Entity,
//! SignalRenderer, SignalVisual, SignalBoundary, SignalEdgeGroup, TrackObserverBlock/Entity,
//! TrackObserverRenderer, FilterItemStack, Train. Sources are from 6.0.10-280.
use super::*;
use mod_api::{AttachmentCodec, AttachmentType, Holder};
use network::EdgePosition;
use curve_point::CurvePoint;
use sections::{Aspect, Cut, Edge, Graph, Nodes};
use train::Traversal;

mod sections;
mod intersections;
pub(crate) mod schedule;

pub(crate) const SIGNAL: &str = "create:track_signal";
pub(crate) const OBSERVER: &str = "create:track_observer";
const FILTER: &str = "Filter";
const OFFSET: &str = "TargetTrack";
const FRONT: &str = "TargetDirection";
const ASPECT: &str = "PbAspect";
const DUAL: &str = "PbOverlay";
const RELEASE: i64 = 4;
const MODEL_ON: &str = "create:block/track_signal/indicator_on";
const MODEL_OFF: &str = "create:block/track_signal/indicator_off";
const OVERLAY_SIGNAL: &str = "create:block/track_overlay/signal";
const OVERLAY_DUAL: &str = "create:block/track_overlay/signal_dual";
const OVERLAY_OBSERVER: &str = "create:block/track_overlay/observer";
const MAX_POINTS: usize = 16384;

fn vec(t: Option<&Tag>) -> Option<IVec3> {
    let Tag::IntArray(v) = t? else { return None };
    Some(IVec3::from_array(v.as_slice().try_into().ok()?))
}
fn flag(c: &Compound, k: &str) -> bool { matches!(c.get(&k.into()),Some(Tag::Byte(1))) }
fn pos_tag(p: IVec3) -> Tag { Tag::IntArray(p.to_array().to_vec()) }
fn tag_i(c: &Compound, k:&str) -> i32 { if let Some(Tag::Int(i))=c.get(&k.into()) { *i } else { 0 } }

#[derive(Clone, Copy, Debug, PartialEq)]
struct Target { rail: IVec3, front: bool, curve: Option<CurvePoint> }
impl Target {
    fn read(p: IVec3,c:&Compound)->Option<Self> {
        let offset=vec(c.get(&OFFSET.into()))?;
        let rail=p.checked_add(offset)?;
        let curve=if let Some(t)=c.get(&curve_point::NBT.into()){
            let Tag::Compound(t)=t else{return None;};
            Some(CurvePoint::read(t,rail)?)
        }else{None};
        (offset.as_dvec3().length_squared()<Self::range(curve).powi(2)).then_some(Self{rail,front:flag(c,FRONT),curve})
    }
    fn range(c:Option<CurvePoint>)->f64 {if c.is_some(){curve_point::range()}else{16.}}
    fn point(self)->(IVec3,Option<CurvePoint>){(self.rail,self.curve)}
    fn resolve(self,dim:&str)->Option<EdgePosition> {
        if let Some(point)=self.curve{network::curve_position(dim,self.rail,self.front,point)}
        else{network::edge_position(dim,self.rail,self.front)}
    }
    fn encode(self,p:IVec3)->Compound {
        let mut c=Compound::from_iter([(OFFSET.into(),pos_tag(self.rail-p)),(FRONT.into(),Tag::Byte(self.front as i8))]);
        if let Some(point)=self.curve {c.insert(curve_point::NBT.into(),Tag::Compound(point.nbt(self.rail)));}
        c
    }
    fn selected(st:&ItemStack)->Option<Self> {
        let rail=vec(package::own(st,station::SELECT).as_ref())?;
        Some(Self {rail,front:matches!(package::own(st,station::DIRECTION),Some(Tag::Byte(1))),
            curve:CurvePoint::from_component(st,rail)})
    }
    fn hand(self_:Option<Self>,h:&mut dyn ServerHost,p:PlayerRef,hand:Hand,id:&str)->bool {
        held_selection::device(h,p,hand,id,self_.map(|t|(t.rail,t.front,t.curve)))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Device { target: Target, observer: bool, cross: bool, forced: bool }
impl Device {
    fn read(pos:IVec3, s:&str, n:&Compound)->Option<Self> {
        let observer = block_of(s)==OBSERVER;
        if !observer && block_of(s)!=SIGNAL {return None;}
        Some(Self { target:Target::read(pos,n)?, observer,
            cross:prop(s,"type")==Some("cross_signal"), forced:!observer && prop(s,"powered")==Some("true") })
    }
    fn saved(self,p:IVec3)->Tag {
        let mut c=self.target.encode(p);
        c.insert("Pos".into(),pos_tag(p));
        c.insert("Observer".into(),Tag::Byte(self.observer as i8));
        c.insert("Cross".into(),Tag::Byte(self.cross as i8));
        c.insert("Forced".into(),Tag::Byte(self.forced as i8));
        Tag::Compound(c)
    }
}
#[derive(Default)]
struct World {
    points: HashMap<IVec3,Device>,
    dirty: HashSet<IVec3>,
    persistent_dirty: bool,
    sections: HashMap<u128,Graph>,
    crossings: intersections::Crossings,
    observer_edges: HashMap<u128,Vec<(IVec3,Nodes,f64)>>,
    pulses: HashMap<IVec3,(i64,u128)> ,
    release: HashMap<IVec3,i64>,
    now: i64,
    quarantine: bool,
}
#[derive(Default)]
struct Server { worlds: HashMap<String,World>, pending: HashMap<String,HashSet<IVec3>>, reds: HashSet<(String,IVec3)>, names: HashMap<(String,IVec3),String> }
static SERVER: LazyLock<Mutex<Server>>=LazyLock::new(Default::default);
fn server()->std::sync::MutexGuard<'static,Server>{ SERVER.lock().unwrap_or_else(|p|p.into_inner()) }
static ATTACHMENT: AttachmentType<Compound>=AttachmentType{
    namespace:"physblock",name:"railway_operations",default:Compound::new,
    codec:Some(AttachmentCodec{encode:|c|Ok(c.clone()),decode:|c|Ok(c.clone())}),copy_on_death:false,sync:false,
};

/// Value fed to Create's Display Link on an activated Track Observer.
pub(crate) fn observed_train(dim:&str,p:IVec3)->Option<String>{
    server().names.get(&(dim.to_owned(),p)).cloned()
}
pub(crate) fn is_device(id:&str)->bool { matches!(id,SIGNAL|OBSERVER) }
pub(crate) fn changed(dim: &str,p:IVec3){ server().pending.entry(dim.to_owned()).or_default().insert(p); }
pub(crate) fn unload(dim:&str) {
    let mut g=server(); g.worlds.remove(dim); g.pending.remove(dim); g.reds.retain(|(d,_)|d!=dim);g.names.retain(|(d,_),_|d!=dim);
    schedule::unload(dim);
    crate::frogport::mail::unload(dim);
}

fn load(h:&mut dyn ServerHost)->Option<World> {
    let mut w=World::default();
    let Some(c)=ATTACHMENT.get_existing(h,Holder::Level).ok()? else { return Some(w) };
    let Some(Tag::List(list))=c.get(&"Points".into()) else { w.quarantine=true; return Some(w) };
    if list.len()>MAX_POINTS {w.quarantine=true;return Some(w);}
    for n in list {
        let Tag::Compound(n)=n else {w.quarantine=true;break};
        let Some(p)=vec(n.get(&"Pos".into())) else {w.quarantine=true;break};
        let Some(target)=Target::read(p,n) else {w.quarantine=true;break};
        w.points.insert(p,Device{target,observer:flag(n,"Observer"),cross:flag(n,"Cross"),forced:flag(n,"Forced")});
        w.dirty.insert(p);
    }
    Some(w)
}
fn persist(h:&mut dyn ServerHost,w:&mut World){
    if !w.persistent_dirty {return;}
    // Never overwrite unreadable world data or save a truncated graph.
    if w.points.len()>MAX_POINTS {w.quarantine=true;return;}
    let mut v:Vec<_>=w.points.iter().collect(); v.sort_by_key(|(p,_)|p.to_array());
    let c=Compound::from_iter([("Points".into(),Tag::List(v.into_iter().map(|(&p,&d)|d.saved(p)).collect()))]);
    if ATTACHMENT.set(h,Holder::Level,c).is_ok(){w.persistent_dirty=false;}
}
fn target_error(dim:&str,t:Target,s:&str,id:&str)->Option<&'static str> {
    if block_of(s)!=super::ID {return Some("track_target.invalid");}
    if t.curve.is_none() && axes(shape(s)).len()>1 {return Some("track_target.no_junctions");}
    if t.resolve(dim).is_none(){return Some("track_target.invalid");}
    if network::station_conflict(dim,t.rail,t.curve)||device_hint::adjacent_occupied(dim,t.rail,t.curve){return Some("track_target.occupied");}
    if server().worlds.get(dim).is_some_and(|w| w.points.values().any(|p|
        p.target.point()==t.point() && (p.observer || id==OBSERVER)))
    { return Some("track_target.occupied"); }
    None
}
pub(super) fn valid_marker(dim:&str,rail:IVec3,front:bool,curve:Option<CurvePoint>,s:&str,observer:bool)->bool{
    target_error(dim,Target{rail,front,curve},s, if observer{OBSERVER}else{SIGNAL}).is_none()
}
fn msg(h:&mut dyn ServerHost,p:PlayerRef,key:&str){let _=p.action_bar(h,super::track_feedback(key));}
pub(crate) fn takes(s:&str,st:Option<&ItemStack>,held:&str,shift:bool)->bool {
    is_device(held) && (block_of(s)==super::ID || shift&&st.is_some_and(|st|Target::selected(st).is_some()))
        || block_of(s)==SIGNAL && held=="create:wrench"
}
pub(super) fn target_conflicts_station(dim:&str,p:IVec3,curve:Option<CurvePoint>)->bool {
    server().worlds.get(dim).is_some_and(|w|w.points.values().any(|pt|pt.target.point()==(p,curve)))
}
fn curve_relocation(h:&dyn Host,l:LevelRef,p:PlayerRef)->Option<EdgePosition> {
    let (rail,front,point)=curve_point::aim(h,l,p,false)?;
    network::curve_position(h.dimension(),rail,front,point)
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CurveUse { RejectRail, ClearDevice, BindDevice }

/// Original CurvedTrackInteraction uses the selected MAIN stack, independently
/// of vanilla's later main/offhand block use. A main-hand track only shows an
/// explanation; it must not spend a track or silently place one behind the bend.
fn curve_use_kind(hand: Hand, id: &str, shift: bool, selected: bool) -> Option<CurveUse> {
    if hand != Hand::Main { return None; }
    if id == super::ID { return Some(CurveUse::RejectRail); }
    (is_device(id) || id == station::ID).then_some(if shift && selected {
        CurveUse::ClearDevice
    } else {
        CurveUse::BindDevice
    })
}
fn reject_curve_start(h: &mut dyn ServerHost, p: PlayerRef) -> InteractionResult {
    let _ = p.action_bar(h,super::track_feedback("track.turn_start"));
    InteractionResult::Success // clicked hand swings once, without world/inventory writes
}
/// Resolve the physical pointed-at segment again on the authoritative side.
pub(super) fn use_on_visible_curve(
    host: HostSide, owner: u128, hand: Hand, stack: &ItemStack,
) -> Option<InteractionResult> {
    if hand != Hand::Main { return None; }
    match host {
        HostSide::Client(h) => {
            let id = stack.item().id(h);
            curve_use_kind(hand, &id, false, false)?;
            let p = h.local_player()?;
            if p.uuid() != owner { return None; }
            let l = p.entity().level(h)?;
            curve_point::binding_curve(h, l, p, true, curve_point::client_view(h,p))?;
            Some(InteractionResult::Success) // ordinary predicted main-hand swing
        }
        HostSide::Server(h) => {
            let id = stack.item().id(h);
            curve_use_kind(hand, &id, false, false)?;
            let p = h.player(owner)?;
            let held = LivingRef::new(p.entity()).hand_item(h, Hand::Main)?;
            if held != *stack { return None; }
            let l = p.entity().level(h)?;
            let (rail, front, point) = curve_point::binding_curve(h, l, p, false, None)?;
            let use_kind = curve_use_kind(hand, &id, p.entity().is_shift_key_down(h) == Some(true),
                package::own(&held,station::SELECT).is_some())?;
            if use_kind == CurveUse::RejectRail {
                return Some(reject_curve_start(h,p));
            }
            if p.may_build(h) != Some(true) { return Some(InteractionResult::Fail); }
            if use_kind == CurveUse::ClearDevice {
                if !Target::hand(None,h,p,hand,&id){return Some(InteractionResult::Fail);}
                msg(h,p,"track_target.clear");
                return Some(InteractionResult::Success);
            }
            let t = Target { rail, front, curve: Some(point) };
            let state = state_at(h, l, rail);
            let error = if id == station::ID {
                station::target_error(h.dimension(),rail,shape(&state),front,Some(point))
            } else {
                target_error(h.dimension(), t, &state, &id)
            };
            if let Some(err) = error {
                msg(h,p,err); noise(h,l,rail,"create:deny",0.5,1.);
                return Some(InteractionResult::Fail);
            }
            // Station and devices use the same original selected components.
            if !Target::hand(Some(t),h,p,hand,&id){return Some(InteractionResult::Fail);}
            msg(h,p,"track_target.set"); noise(h,l,rail,"create:controller_click",1.,1.);
            Some(InteractionResult::Success)
        }
    }
}
pub(crate) fn curve_use_before_block(host: HostSide, click:&mod_api::BlockClick<'_>) -> Option<InteractionResult> {
    use_on_visible_curve(host,click.player,click.hand,click.stack?)
}
struct DeviceItem(&'static str);
#[mod_api::horizon_part]
impl ItemPart for DeviceItem {
    fn use_item(&self,mut host:HostSide,e:&mut mod_api::UseItemEvent<'_>)->Option<InteractionResult>{
        if let Some(done)=use_on_visible_curve(host.reborrow(),e.player,e.hand,e.stack){return Some(done);}
        match host {
            HostSide::Client(h)=>{
                let p=h.local_player()?;
                if p.entity().is_shift_key_down(h)==Some(true) && Target::selected(e.stack).is_some(){return Some(InteractionResult::Success);}
                None
            }
            HostSide::Server(h)=>{
                let p=h.player(e.player)?;
                if p.may_build(h)!=Some(true){return None;}
                if p.entity().is_shift_key_down(h)==Some(true) && Target::selected(e.stack).is_some(){
                    if !Target::hand(None,h,p,e.hand,self.0){return Some(InteractionResult::Fail);}msg(h,p,"track_target.clear");return Some(InteractionResult::Success);
                }
                None
            }
        }
    }
    fn use_on(&self, host:HostSide,e:&mut mod_api::UseOnEvent<'_>)->Option<InteractionResult>{
        let q=IVec3::from_array(e.pos);
        let old=Target::selected(e.stack);
        let h=match host {
            HostSide::Client(h)=>{
                let p=h.local_player()?;
                let l=p.entity().level(h)?;
                let s=state_at(h,l,q);
                return if takes(&s,Some(e.stack),self.0,p.entity().is_shift_key_down(h)==Some(true)) {
                    Some(InteractionResult::Success)
                } else if old.is_none(){Some(InteractionResult::Fail)} else {None};
            }
            HostSide::Server(h)=>h,
        };
        let p=h.player(e.player)?;
        let l=p.entity().level(h)?;
        if p.may_build(h)!=Some(true){return Some(InteractionResult::Fail);}
        if old.is_some() && p.entity().is_shift_key_down(h)==Some(true){
            if !Target::hand(None,h,p,e.hand,self.0){return Some(InteractionResult::Fail);}
            msg(h,p,"track_target.clear");noise(h,l,q,"create:controller_click",1.,0.5);
            return Some(InteractionResult::Success);
        }
        let s=state_at(h,l,q);
        if block_of(&s)==super::ID {
            let Some(axis)=axes(shape(&s)).first() else{return Some(InteractionResult::Fail)};
            let front=v3(p.entity().view_vector(h)?).dot(axis.as_dvec3()* DVec3::new(1.,0.,1.))<0.;
            let t=Target{rail:q,front,curve:None};
            if let Some(err)=target_error(h.dimension(),t,&s,self.0) {
                msg(h,p,err);noise(h,l,q,"create:deny",0.5,1.);
                return Some(InteractionResult::Fail);
            }
            if !Target::hand(Some(t),h,p,e.hand,self.0){return Some(InteractionResult::Fail);}
            msg(h,p,"track_target.set");noise(h,l,q,"create:controller_click",1.,1.);
            return Some(InteractionResult::Success);
        }
        let Some(t)=old else {msg(h,p,"track_target.missing");return Some(InteractionResult::Fail)};
        let dest=if h.block_states().replaceable(l.block_state(h,e.pos)?)? {q}else {q+IVec3::from_array(e.face)};
        if (dest-t.rail).as_dvec3().length_squared()>=Target::range(t.curve).powi(2){
            msg(h,p,"track_target.too_far");return Some(InteractionResult::Fail);
        }
        if let Some(err)=target_error(h.dimension(),t,&state_at(h,l,t.rail),self.0){
            msg(h,p,err);return Some(InteractionResult::Fail);
        }
        None
    }
    fn on_block_placed_by(&self,h:&mut dyn ServerHost,e:&mut mod_api::OnBlockPlacedByEvent<'_>){
        let Some(t)=Target::selected(e.stack) else{return};
        let Some(p)=e.placer else{return};
        let Some(l)=p.entity().level(h) else{return};
        let q=IVec3::from_array(e.pos);
        let Some(be)=h.block_entity(l,e.pos) else{return};
        if !matches!(be.merge_data(h,t.encode(q)),Ok(true)){return;}
        let d=h.dimension().to_owned();
        let st=state_at(h,l,q);
        let cross=server().worlds.get(&d).into_iter().flat_map(|w|w.points.values()).any(|p|!p.observer && p.target==t && p.cross);
        let device=Device{target:t,observer:self.0==OBSERVER,cross,forced:self.0==SIGNAL&&l.has_neighbor_signal(h,e.pos)};
        if !device.observer {
            if device.forced { set(h,l,q,&st,"powered","true"); }
            if cross {let s=state_at(h,l,q);set(h,l,q,&s,"type","cross_signal");}
        }
        if let Some(w)=server().worlds.get_mut(&d){
            w.points.insert(q,device); w.persistent_dirty=true;
        }
        changed(&d,q);
        h.block_entity_sync(e.pos);
        for hand in [Hand::Main,Hand::Off] {
            if LivingRef::new(p.entity()).hand_item(h,hand)
                .is_some_and(|st|st.item().id(h)==self.0&&Target::selected(&st)==Some(t)) {
                Target::hand(None,h,p,hand,self.0);break;
            }
        }
        msg(h,p,"track_target.success");
        if !device.observer {crate::advancements::award(h,p,crate::advancements::Builtin::TrackSignal);}
    }
}
struct RailDevice;
fn set(h:&mut dyn ServerHost,l:LevelRef,p:IVec3,s:&str,k:&str,v:&str) {
    if prop(s,k)!=Some(v) && let Some(bs)=h.block_state_id(&with_prop(s,k,v)){
        let _=l.set_block(h,p.to_array(),bs,BlockUpdateFlags::CLIENTS|BlockUpdateFlags::NEIGHBORS);
    }
}
fn onoff(v:bool)->&'static str{if v {"true"}else{"false"}}
pub(crate) fn wrench(h:&mut dyn ServerHost,l:LevelRef,p:PlayerRef,q:IVec3,s:&str)->InteractionResult{
    if p.may_build(h)!=Some(true){return InteractionResult::Fail;}
    let Some(device)=h.block_entity(l,q.to_array()).and_then(|be|be.data(h)).and_then(|c|Device::read(q,s,&c))
        .filter(|d|d.target.resolve(h.dimension()).is_some()) else {
        msg(h,p,"track_signal.cannot_change_mode");return InteractionResult::Success;
    };
    let next=if device.cross {"entry_signal"}else{"cross_signal"};
    let d=h.dimension().to_owned();
    let peers=server().worlds.get(&d).map(|w| w.points.iter().filter_map(|(&p,dev)|
        (!dev.observer && dev.target==device.target).then_some(p)).collect::<Vec<_>>()).unwrap_or_default();
    for p in peers.into_iter().chain(std::iter::once(q)){
        let s=state_at(h,l,p);
        if block_of(&s)==SIGNAL{set(h,l,p,&s,"type",next);}
        changed(&d,p);
    }
    msg(h,p,&format!("track_signal.mode_change.{next}"));
    InteractionResult::Success
}
#[mod_api::horizon_part]
impl BlockPart for RailDevice {
    fn is_signal_source(&self,l:&dyn mod_api::LevelHost,e:&mut mod_api::IsSignalSourceEvent){
        e.source=l.state_block(e.state)==Some(OBSERVER);
    }
    fn block_signal(&self,l:&dyn mod_api::LevelHost,e:&mut mod_api::BlockSignalEvent){
        if !e.direct && l.state_string(e.state).is_some_and(|s|block_of(&s)==OBSERVER&&prop(&s,"powered")==Some("true")){
            e.signal=15;
        }
    }
    fn should_redstone_wire_connect_to(&self,l:&dyn mod_api::LevelHost,e:&mut mod_api::ShouldRedstoneWireConnectToEvent){
        if l.state_block(e.state)==Some(OBSERVER){e.connected=true;}
    }
    fn should_check_weak_power(&self,l:&dyn mod_api::LevelHost,e:&mut mod_api::ShouldCheckWeakPowerEvent){
        if l.state_block(e.state)==Some(SIGNAL){e.check=false;}
    }
    fn has_analog_output(&self,l:&dyn mod_api::LevelHost,e:&mut mod_api::HasAnalogOutputEvent){
        e.output=l.state_block(e.state)==Some(SIGNAL);
    }
    fn analog_output(&self,_:&dyn mod_api::LevelHost,e:&mut mod_api::AnalogOutputEvent){
        if server().reds.contains(&(e.dimension.key().id().to_owned(),IVec3::new(e.pos.x,e.pos.y,e.pos.z))) {
            e.output=15;
        }
    }
}
// SignalState.isRedLight and Catnip AnimationTickHolder.getRenderTime:
// unbound flashes are render-clock based, not tied to world time changes.
fn red_lamp(aspect:i32,time:f64)->bool {
    aspect==1 || aspect==0 && time.rem_euclid(40.)<3.
}

#[mod_api::horizon_part]
impl BlockEntityPart for RailDevice {
    fn block_entity_on_load(&self,h:HostSide,e:&mut mod_api::BlockEntityOnLoadEvent){
        if let HostSide::Server(h)=h && let Some(p)=e.entity.position(h){changed(h.dimension(),IVec3::from_array(p));}
    }
    fn block_entity_update_tag(&self,e:&mut mod_api::BlockEntityUpdateTagEvent<'_>)->Option<Compound>{Some(e.entity.nbt.clone())}
    fn block_entity_render_bounding_box(&self,_:&dyn ClientHost,e:&mut mod_api::BlockEntityRenderBoundingBoxEvent<'_>){
        if let Some(t)=Target::read(IVec3::from_array(e.pos),&e.entity.nbt) {
            let origin=IVec3::from_array(e.pos);
            let p=(t.rail-origin).as_vec3();
            let q=(t.curve.map_or(t.rail,|pt|pt.other)-origin).as_vec3();
            let margin=if t.curve.is_some(){12.}else{2.};
            let a=p.min(q).min(IVec3::ZERO.as_vec3())-margin;let b=p.max(q).max(IVec3::ZERO.as_vec3())+(margin+1.);
            *e.bounds=[a.x,a.y,a.z,b.x,b.y,b.z];
        }
    }
    fn block_entity_submit(&self,h:&dyn ClientHost,e:&mut mod_api::BlockEntitySubmitEvent<'_>){
        let Some(s)=h.block_state_string(e.state) else{return};
        let observer=block_of(&s)==OBSERVER;
        let c=&e.entity.nbt;
        let p=IVec3::from_array(e.pos);
        let d=&mut *e.draw;
        if observer && let Some(filter)=filters::slot_load(h,c,FILTER) && crate::createui::filter_near(h,e.pos){
            d.push();d.translate([0.5,15.5/16.,0.5]);
            d.rotate_about([1.,0.,0.],90.,[0.;3]);
            let held=filter.item().id(h);
            let is3=crate::beltinv::item_is_3d(h,&held,filter.item());
            d.scale([0.5 * ((if is3 {1.} else {0.5})+1./64.);3]);
            d.translate([0.,0.,if is3 {0.}else{-0.15}]);
            d.item(&filter,mod_api::ItemDisplayContext::Fixed,None,0);d.pop();
        }
        if !observer {
            let aspect=tag_i(c,ASPECT);
            let on=red_lamp(aspect,d.animation_time());
            let ambient=d.light();
            if on{d.set_light(0xF000);} // Create's LightTexture.FULL_BLOCK, in Horizon byte order.
            create::draw_model(d,if on {MODEL_ON} else {MODEL_OFF},&[],None);
            // Changing the light is not undone by popping a model pose.
            if on{d.set_light(ambient);}
        }
        let Some(t)=Target::read(p,c) else{return};
        let Some(l)=h.local_player().and_then(|p|p.entity().level(h)) else{return};
        if !observer && tag_i(c,DUAL)<0{return;}
        let model=if observer{OVERLAY_OBSERVER}else if tag_i(c,DUAL)==1{OVERLAY_DUAL}else{OVERLAY_SIGNAL};
        if let Some(point)=t.curve {
            curve_point::render(h,l,d,p,t.rail,t.front,point,model);
            return;
        }
        let ts=state_at(h,l,t.rail);
        if block_of(&ts)!=super::ID || !observer && tag_i(c,DUAL)<0{return;}
        let [axis]=axes(shape(&ts)) else{return};
        track_overlay::linear(h,l,d,p,t.rail,*axis,t.front,model);
    }
}
pub(crate) fn filter_box(s:&str,p:IVec3,point:[f64;3])->Option<[f64;3]>{
    let c=p.as_dvec3()+DVec3::new(0.5,15.5/16.,0.5);
    (block_of(s)==OBSERVER && v3(point).distance(c)<0.5/3.).then_some(c.to_array())
}
pub(crate) fn has_filter(h:&dyn Host,l:LevelRef,p:IVec3)->bool {
    h.block_entity(l,p.to_array()).and_then(|b|b.data(h)).is_some_and(|n|filters::slot_load(h,&n,FILTER).is_some())
}
pub(crate) fn filter_stack(h: &dyn Host, nbt: &Compound) -> Option<ItemStack> {
    filters::slot_load(h, nbt, FILTER)
}
pub(crate) fn put_filter(h: &mut dyn ServerHost, l: LevelRef, q: IVec3, f: Option<&ItemStack>) {
    let Some(be) = h.block_entity(l, q.to_array()) else { return };
    let mut c = Compound::new();
    filters::slot_save(h, &mut c, FILTER, f);
    let _ = be.merge_data(h, c);
    h.block_entity_sync(q.to_array());
}
pub(crate) fn filter(h:&mut dyn ServerHost,l:LevelRef,p:PlayerRef,q:IVec3){
    if block_of(&state_at(h,l,q))!=OBSERVER||p.may_build(h)!=Some(true)||p.entity().is_shift_key_down(h)==Some(true){return;}
    let Some(be)=h.block_entity(l,q.to_array())else{return};
    let st=LivingRef::new(p.entity()).hand_item(h,Hand::Main);
    if st.as_ref().is_some_and(|s|matches!(s.item().id(h).as_str(),"create:wrench"|"create:mechanical_arm")){return;}
    let mut c=Compound::new();filters::slot_save(h,&mut c,FILTER,st.as_ref());
    if be.merge_data(h,c).is_ok(){
        h.block_entity_sync(q.to_array());noise(h,l,q,"minecraft:entity.item_frame.add_item",0.25,0.1);
    }
}

pub(crate) fn can_enter(dim:&str,train:u128,from:EdgePosition,to:EdgePosition)->bool {
    route_gate(dim,train,from,to,&[],None,Traversal::Signalled)
}

/// Общая через порталы сеть видна из обоих измерений. Занятые секции и брони держит одно —
/// первое по имени; второе спрашивает его в его координатах.
fn keeper(dim:&str,graph:u128)->Option<&'static str>{
    let other=portal::linked(dim).filter(|o|*o<dim)?;
    if !network::spans_portal(dim,graph) || !server().worlds.contains_key(other){return None;}
    Some(other)
}
/// Signals and signal groups of one rail network.
pub(super) fn signals_on(dim:&str,graph:u128)->(usize,usize){
    server().worlds.get(dim).and_then(|w|w.sections.get(&graph)).map_or((0,0),sections::Graph::counts)
}
fn shifted(p:EdgePosition,from:&str,to:&str)->Option<EdgePosition>{network::convert_edge(p,from,to)}
fn shifted_route(route:&[Nodes],from:&str,to:&str)->Vec<Nodes>{
    route.iter().map(|n|n.map(|k|network::convert_node(k,from,to))).collect()
}

fn route_direction(dim:&str,from:EdgePosition,to:EdgePosition)->bool{
    if from.graph!=to.graph || from.nodes!=to.nodes{return false;}
    if let Some(k)=keeper(dim,from.graph) {
        let (Some(a),Some(b))=(shifted(from,dim,k),shifted(to,dim,k)) else{return false;};
        return route_direction(k,a,b);
    }
    let g=server();
    g.worlds.get(dim).is_none_or(|w|!w.quarantine&&w.sections.get(&from.graph).is_none_or(|graph|
        graph.permits_direction(from.nodes,from.distance,to.distance)))
}
fn route_gate(
    dim: &str, train: u128, from: EdgePosition, to: EdgePosition,
    route: &[Nodes], end: Option<EdgePosition>, traversal: Traversal,
) -> bool {
    if let Some(k)=keeper(dim,from.graph) {
        let (Some(a),Some(b))=(shifted(from,dim,k),shifted(to,dim,k)) else{return false;};
        let end=end.and_then(|p|shifted(p,dim,k));
        return route_gate(k,train,a,b,&shifted_route(route,dim,k),end,traversal);
    }
    server().worlds.get_mut(dim).is_some_and(|w| route_gate_in(w, train, from, to, route, end, traversal))
}
fn route_gate_in(
    w: &mut World, train: u128, from: EdgePosition, to: EdgePosition,
    route: &[Nodes], end: Option<EdgePosition>, traversal: Traversal,
) -> bool {
    if w.quarantine || from.nodes != to.nodes || from.graph != to.graph
        || !from.distance.is_finite() || !to.distance.is_finite()
    { return false; }
    if traversal == Traversal::DirectDriver {
        // Vanilla Create's travelling point still reports a manual crossing,
        // yet neither a red nor the absent opposite signal stops a driver.
        // Do not claim a group or weaken the scheduler's route/section gate.
        return w.sections.get(&from.graph).is_none_or(|g|
            g.direct_span(from.nodes, from.distance, to.distance));
    }
    let result=w.sections.get_mut(&from.graph).is_none_or(|s|s.permit(
        train,from.nodes,from.distance,to.distance,route,
        end.filter(|p|p.graph==from.graph).map(|p|(p.nodes,p.distance)),w.now));
    if result{w.crossings.synchronize(&mut w.sections);}
    result
}

fn scout(dim:&str,train:u128,head:EdgePosition,backwards:bool,route:&[Nodes],
         range:f64,end:Option<EdgePosition>)->Option<f64> {
    if let Some(k)=keeper(dim,head.graph) {
        let Some(head)=shifted(head,dim,k) else{return Some(0.);};
        return scout(k,train,head,backwards,&shifted_route(route,dim,k),range,end.and_then(|p|shifted(p,dim,k)));
    }
    let mut g=server();
    let Some(w)=g.worlds.get_mut(dim) else{return Some(0.);};
    if w.quarantine {return Some(0.);}
    let graph=w.sections.get_mut(&head.graph)?;
    let (dir,at)=if backwards {
        ([head.nodes[1],head.nodes[0]],graph.length(head.nodes)?-head.distance)
    }else{(head.nodes,head.distance)};
    let result=graph.scout(train,dir,at,route,range,end.filter(|p|p.graph==head.graph).map(|p|(p.nodes,p.distance)),w.now);
    w.crossings.synchronize(&mut w.sections);
    result
}
fn record_pass(dim: &str, train: u128, from: EdgePosition, to: EdgePosition, traversal: Traversal) -> bool {
    let own=server().worlds.get_mut(dim).is_some_and(|w| record_pass_in(w, train, from, to, traversal));
    // Та же ось проходит ту же границу и в виде второго измерения.
    let far=portal::linked(dim).filter(|_|network::spans_portal(dim,from.graph)).and_then(|o| {
        let (a,b)=(shifted(from,dim,o)?,shifted(to,dim,o)?);
        Some(server().worlds.get_mut(o).is_some_and(|w|record_pass_in(w,train,a,b,traversal)))
    });
    own||far.unwrap_or(false)
}
fn record_pass_in(w: &mut World, train: u128, from: EdgePosition, to: EdgePosition, traversal: Traversal) -> bool {
    if w.quarantine || from.nodes != to.nodes || from.graph != to.graph
        || !from.distance.is_finite() || !to.distance.is_finite()
    { return false; }
    let Some(graph) = w.sections.get(&from.graph) else { return false; };
    let occupied = traversal == Traversal::DirectDriver
        && graph.entering(from.nodes, from.distance, to.distance).any(|group|
            w.crossings.confirmed_occupied(&w.sections, (from.graph, group), train));
    let observers = w.observer_edges.get(&from.graph).map(Vec::as_slice).unwrap_or(&[]);
    w.sections.get_mut(&from.graph).unwrap().pass(train, from.nodes, from.distance, to.distance, observers);
    w.crossings.synchronize(&mut w.sections);
    occupied
}

/// Match against an extractable sample, just as Create asks the carriage
/// storage for a simulated single item. Train cargo only supplies native
/// mounted containers and transactional vault slots, never a custom actor's
/// non-journalled queue.
fn observer_items(h:&mut dyn ServerHost,l:LevelRef,p:IVec3,f:&ItemStack)->bool {
    use mod_api::HostTransaction;
    let Some(cap)=l.capability(h,&mod_api::ITEMS,p.to_array(),None)else{return false;};
    for i in 0..cap.size(h).min(crate::vault::max_cargo_slots()) {
        let Some(resource)=cap.resource(h,i)else{continue;};
        if cap.amount(h,i)==0 || !filters::test(h,l,Some(f),resource.as_stack()){continue;}
        // Err deliberately aborts the trial so cargo never leaves a slot.
        let moved=h.transaction(|h,tx|Err::<(),u32>(cap.extract(h,tx,i,&resource,1)));
        if moved==Err(1){return true;}
    }
    false
}
fn observer_fluids(h:&dyn Host,l:LevelRef,dim:&str,p:IVec3,f:&ItemStack)->bool {
    // The train's mounted liquid storage consists of tank controllers.
    if !fluids::is_tank(block_of(&state_at(h,l,p))){return false;}
    fluids::mounted_tank(h,l,dim,p).is_some_and(|(kind,n)|n>0&&filters::test_fluid_kind(h,Some(f),&kind))
}

fn collect_aspects(w:&World)->HashMap<IVec3,(Aspect,bool)> {
    w.sections.values().flat_map(Graph::aspects).map(|(p,a,d)|(p,(a,d))).collect()
}
pub(crate) fn tick(h:&mut dyn ServerHost,l:LevelRef) {
    let dim=h.dimension().to_owned();
    let now=l.game_time(h).unwrap_or_default();
    let loaded={let mut g=server();g.worlds.remove(&dim)};
    let Some(mut w)=loaded.or_else(||load(h)) else{return};
    if w.quarantine{server().worlds.insert(dim,w);return;}
    w.dirty.extend(server().pending.remove(&dim).unwrap_or_default());
    for p in std::mem::take(&mut w.dirty) {
        if !l.is_loaded(h,p.to_array()){continue;}
        let s=state_at(h,l,p);
        let dev=if is_device(block_of(&s)) {
            let Some(c)=h.block_entity(l,p.to_array()).and_then(|be|be.data(h)) else{w.dirty.insert(p);continue;};
            Device::read(p,&s,&c)
        }else{None};
        let old=if let Some(d)=dev {w.points.insert(p,d)} else {
            {let mut g=server();g.reds.remove(&(dim.clone(),p));g.names.remove(&(dim.clone(),p));}
            w.pulses.remove(&p);w.release.remove(&p);w.points.remove(&p)
        };
        w.persistent_dirty|=old!=dev;
    }
    let mut cuts=HashMap::<u128,Vec<Cut>>::new();
    let mut observer_edges=HashMap::<u128,Vec<_>>::new();
    for (&p,d) in &mut w.points {
        if !d.observer && l.is_loaded(h,p.to_array()){
            let power=l.has_neighbor_signal(h,p.to_array());
            if power {w.release.remove(&p);}
            let forced=if power || !d.forced {power}else{
                let stop=*w.release.entry(p).or_insert(now+RELEASE);now<stop
            };
            if d.forced!=forced {
                d.forced=forced;w.persistent_dirty=true;
                let s=state_at(h,l,p);
                set(h,l,p,&s,"powered",onoff(forced));
            }
        }
        let Some(loc)=d.target.resolve(&dim)else{continue};
        if d.observer {observer_edges.entry(loc.graph).or_default().push((p,loc.nodes,loc.distance));}
        else {cuts.entry(loc.graph).or_default().push(Cut{nodes:loc.nodes,at:loc.distance,cell:p,cross:d.cross,power:d.forced});}
    }
    // Светофоры второго измерения на общих путях.
    if let Some(other)=portal::linked(&dim) {
        let points:Vec<_>=server().worlds.get(other).into_iter().flat_map(|w|&w.points)
            .filter(|(_,d)|!d.observer).map(|(&p,&d)|(p,d)).collect();
        for (p,d) in points {
            if let Some(loc)=d.target.resolve(other).and_then(|e|shifted(e,other,&dim)) {
                cuts.entry(loc.graph).or_default().push(Cut{nodes:loc.nodes,at:loc.distance,
                    cell:network::convert_cell(p,other,&dim),cross:d.cross,power:d.forced});
            }
        }
    }
    // Movement callbacks on the preceding tick contain short crossings missed by
    // sampling wheels alone; union them with span occupancy for observer pulses.
    let mut crossing=HashMap::<IVec3,HashSet<u128>>::new();
    for obs in w.observer_edges.values() {
        for (p,..) in obs {
            let x=crossing.entry(*p).or_default();
            for g in w.sections.values(){x.extend(g.observers(*p));}
        }
    }
    // Other graphs can physically intersect a signalled curve at the same Y.
    // They share busy status, not navigability, and unfitted tracks still report axles.
    let mut ids:HashSet<_>=cuts.keys().chain(observer_edges.keys()).copied().collect();
    if !cuts.is_empty() {
        w.crossings.update(&dim);
        ids.extend(w.crossings.graph_ids());
    }
    let previous=std::mem::take(&mut w.sections);
    w.now=now;
    w.observer_edges=observer_edges;
    let trains=train::snapshots(&dim);
    let navigating=trains.iter().filter(|t|!t.route.is_empty()).map(|t|t.id).collect();
    for id in ids {
        let edges=network::graph_edges(&dim,id);
        let edges:Vec<_>=edges.iter().map(|e|Edge{nodes:e.nodes,len:e.length}).collect();
        let mut graph=Graph::build(&edges,cuts.get(&id).map(Vec::as_slice).unwrap_or_default());
        let obs=w.observer_edges.get(&id).map(Vec::as_slice).unwrap_or_default();
        for t in &trains {
            let wheels:Vec<_>=t.wheels.iter().filter(|p|p.graph==id).map(|p|(p.nodes,p.distance)).collect();
            graph.occupy(t.id,&wheels,&t.trail,&t.gaps,obs);
        }
        w.sections.insert(id,graph);
    }
    w.crossings.regroup(&w.sections);
    w.crossings.synchronize(&mut w.sections);
    let mut previous:Vec<_>=previous.into_iter().collect();
    previous.sort_by_key(|(id,_)|*id);
    for (id,old) in previous {
        if let Some(g)=w.sections.get_mut(&id) {
            g.inherit(old,&navigating,now);
            w.crossings.synchronize(&mut w.sections);
        }
    }
    let mut aspects=collect_aspects(&w);
    // На общих путях брони поездов знает хранитель.
    let mut kept=None;
    for (&p,d) in w.points.iter().filter(|(_,d)|!d.observer) {
        if let Some(k)=d.target.resolve(&dim).and_then(|e|keeper(&dim,e.graph)) {
            let kept=kept.get_or_insert_with(||server().worlds.get(k).map(collect_aspects).unwrap_or_default());
            if let Some(&a)=kept.get(&network::convert_cell(p,&dim,k)) {aspects.insert(p,a);}
        }
    }
    let mut overlays:HashMap<(IVec3,Option<CurvePoint>),IVec3>=HashMap::new();
    for (&p,d) in &w.points {
        if !d.observer {
            overlays.entry(d.target.point()).and_modify(|e| {
                if p.to_array()<e.to_array(){*e=p;}
            }).or_insert(p);
        }
    }
    for (&p,dev) in &w.points {
        if !l.is_loaded(h,p.to_array()) {continue;}
        let s=state_at(h,l,p);
        let Some(be)=h.block_entity(l,p.to_array())else{continue};
        let Some(n)=be.data(h)else{continue};
        if dev.observer {
            let f=filters::slot_load(h,&n,FILTER);
            for g in w.sections.values(){crossing.entry(p).or_default().extend(g.observers(p));}
            let active=crossing.get(&p).into_iter().flatten().filter(|id| {
                f.as_ref().is_none_or(|f|trains.iter().find(|t|t.id==**id).is_some_and(|t|
                    t.cargo.iter().any(|&q|observer_items(h,l,q,f)||observer_fluids(h,l,&dim,q,f))))
            }).min().copied();
            if let Some(id)=active {w.pulses.insert(p,(now+4,id));}
            let current=w.pulses.get(&p).filter(|&&(tick,_)|now<tick).map(|&(_,id)|id);
            let power=current.is_some();
            let key=(dim.clone(),p);
            if let Some(name)=current.and_then(|id|trains.iter().find(|t|t.id==id).map(|t|t.name.clone())){
                server().names.insert(key,name);
            }else{
                server().names.remove(&key);
            }
            let edge_changed=prop(&s,"powered")!=Some(onoff(power));
            set(h,l,p,&s,"powered",onoff(power));
            if edge_changed{displaylink::notify_gatherers(h,&dim,l,p);}
        } else {
            let (a,dual)=aspects.get(&p).copied().unwrap_or((Aspect::Invalid,false));
            let prev=tag_i(&n,ASPECT);
            let next=match a {Aspect::Invalid=>0,Aspect::Red=>1,Aspect::Yellow=>2,Aspect::Green=>3};
            let same_boundary=overlays.get(&dev.target.point())==Some(&p);
            let overlay=if !same_boundary{-1}else{dual as i32};
            let anim_key="PbAspectGrace";
            let grace=tag_i(&n,anim_key).saturating_sub(1).max(0);
            let next=if next==1 && grace>0 {prev}else{next};
            let grace=if next!=prev && next>=2 {15}else{grace};
            let changed_power=if next==1 {server().reds.insert((dim.clone(),p))}else{server().reds.remove(&(dim.clone(),p))};
            if changed_power && let Some(bs)=l.block_state(h,p.to_array()){
                let _=l.update_neighbors(h,p.to_array(),bs,mod_api::NeighbourUpdate::OutputSignal);
            }
            if next!=prev || overlay!=tag_i(&n,DUAL) || grace!=tag_i(&n,anim_key) {
                let new=Compound::from_iter([(ASPECT.into(),Tag::Int(next)),(DUAL.into(),Tag::Int(overlay)),(anim_key.into(),Tag::Int(grace))]);
                let _=be.merge_data(h,new);
                if next!=prev || overlay!=tag_i(&n,DUAL){h.block_entity_sync(p.to_array());}
            }
        }
    }
    persist(h,&mut w);
    server().worlds.insert(dim.clone(),w);
    let trains:Vec<_>=trains.into_iter().filter(|t|t.home).collect();
    crate::frogport::mail::tick(h,l,&dim,now,&trains);
    schedule::tick(h,l,&dim,now,trains);
}
pub(crate) fn register(r:&mut dyn Registrar){
    for id in [SIGNAL,OBSERVER]{
        let part=r.block_entity_type(id).blocks(&[id]).build();
        let _=r.block_entity_part(&part,RailDevice);
        let item=r.item_key(id);
        r.item_part(item,DeviceItem(id));
    }
    train::register_operations(can_enter,record_pass);
    train::register_signal_scout(scout);
    train::register_route_gate(route_gate);
    train::register_route_direction(route_direction);
    train::relocate::register_curve_relocation(curve_relocation);
    train::register_conductor_click(schedule::conductor_click);
    train::register_schedule_return(schedule::disassembled);
    schedule::register(r);
    schedule::register_station(r);
}

#[cfg(test)]
mod lamp_render_tests {
    use super::*;
    #[test]
    fn invalid_flashes_for_three_animation_ticks_in_each_forty_and_other_lights_are_not_red() {
        for t in [0.,2.999,40.,42.999] {assert!(red_lamp(0,t));}
        for t in [3.,39.99,43.,100.] {assert!(!red_lamp(0,t));}
        assert!(red_lamp(1,25.));
        assert!(!red_lamp(2,1.));
        assert!(!red_lamp(3,1.));
    }
}

#[cfg(test)]
mod signal_driving_tests {
    use super::*;
    const NODES: Nodes = [[0, 0, 0], [10, 0, 0]];
    fn at(distance: f64) -> EdgePosition { EdgePosition { graph: 42, nodes: NODES, distance } }
    fn fixture(power: bool) -> World {
        let graph = Graph::build(
            &[Edge { nodes: NODES, len: 10. }],
            &[Cut { nodes: NODES, at: 5., cell: IVec3::ZERO, cross: false, power }],
        );
        World { sections: HashMap::from([(42, graph)]), ..World::default() }
    }

    #[test]
    fn trains_of_both_dimensions_share_sections_behind_a_portal() {
        const OVER: &str = "minecraft:overworld";
        const NETHER: &str = "minecraft:the_nether";
        network::tests::install_linked_worlds();
        // Направление, в котором x растёт.
        let raw = |x: i32, f: bool| network::edge_position(OVER, IVec3::new(x, 0, 0), f).unwrap();
        let east = raw(4, true).distance < raw(6, true).distance && raw(4, true).nodes[0][0] < raw(4, true).nodes[1][0];
        let at = |x: i32| raw(x, east);
        let (a, b, signal) = (at(4), at(6), at(5));
        for dim in [OVER, NETHER] {
            let s = shifted(signal, OVER, dim).unwrap();
            let edges: Vec<_> = network::graph_edges(dim, s.graph).iter().map(|e| Edge { nodes: e.nodes, len: e.length }).collect();
            let graph = Graph::build(&edges, &[Cut { nodes: s.nodes, at: s.distance, cell: IVec3::ZERO, cross: false, power: false }]);
            server().worlds.insert(dim.into(), World { sections: HashMap::from([(s.graph, graph)]), ..World::default() });
        }
        assert_eq!(keeper(NETHER, shifted(a, OVER, NETHER).unwrap().graph), Some(OVER));
        assert_eq!(keeper(OVER, a.graph), None);
        let [from, to] = [a, b].map(|p| shifted(p, OVER, NETHER).unwrap());
        assert!(route_gate(NETHER, 1, from, to, &[from.nodes], None, Traversal::Signalled));
        assert!(!route_gate(OVER, 2, a, b, &[a.nodes], None, Traversal::Signalled));
        for dim in [OVER, NETHER] { server().worlds.remove(dim); }
    }
    #[test]
    fn original_driver_can_cross_occupied_group_but_auto_is_still_blocked() {
        let mut w = fixture(false);
        w.sections.get_mut(&42).unwrap().occupy(20, &[(NODES, 8.)], &[], &[], &[]);
        assert!(!route_gate_in(&mut w, 10, at(4.), at(6.), &[NODES], None, Traversal::Signalled));
        assert!(route_gate_in(&mut w, 10, at(4.), at(6.), &[], None, Traversal::DirectDriver));
        assert!(!record_pass_in(&mut w, 10, at(4.), at(5.), Traversal::DirectDriver));
        assert!(record_pass_in(&mut w, 10, at(5.), at(6.), Traversal::DirectDriver));
        let g = w.sections.get(&42).unwrap();
        let into = g.group_at(NODES, 6.).next().unwrap();
        assert!(g.confirmed_occupied(into, 20)); // the real driving train now protects the section too
        assert!(!route_gate_in(&mut w, 30, at(4.), at(6.), &[NODES], None, Traversal::Signalled));
    }

    #[test]
    fn override_never_awards_for_only_forced_red_or_unproven_occupancy() {
        let mut w = fixture(true);
        assert!(!route_gate_in(&mut w, 10, at(4.), at(6.), &[NODES], None, Traversal::Signalled));
        assert!(route_gate_in(&mut w, 10, at(4.), at(6.), &[], None, Traversal::DirectDriver));
        assert!(!record_pass_in(&mut w, 10, at(4.), at(6.), Traversal::DirectDriver));
        let mut w = fixture(false);
        w.sections.get_mut(&42).unwrap().occupy(20, &[([[4, 4, 4], [5, 5, 5]], 8.), (NODES, 1.)], &[], &[1.], &[]);
        assert!(!route_gate_in(&mut w, 10, at(4.), at(6.), &[NODES], None, Traversal::Signalled));
        assert!(route_gate_in(&mut w, 10, at(4.), at(6.), &[], None, Traversal::DirectDriver));
        assert!(!record_pass_in(&mut w, 10, at(4.), at(6.), Traversal::DirectDriver));
    }

    #[test]
    fn reverse_manual_crossing_without_a_facing_sign_does_not_unlock_the_route_planner() {
        let mut w = fixture(false);
        w.sections.get_mut(&42).unwrap().occupy(20, &[(NODES, 2.)], &[], &[], &[]);
        assert!(!route_gate_in(&mut w, 10, at(6.), at(4.), &[], None, Traversal::Signalled));
        assert!(route_gate_in(&mut w, 10, at(6.), at(4.), &[], None, Traversal::DirectDriver));
        assert!(record_pass_in(&mut w, 10, at(6.), at(4.), Traversal::DirectDriver));
        assert!(!route_gate_in(&mut w, 10, at(6.), at(-1.), &[], None, Traversal::DirectDriver));
        assert!(!route_gate_in(&mut w, 10, at(f64::NAN), at(4.), &[], None, Traversal::DirectDriver));
        w.quarantine = true;
        assert!(!route_gate_in(&mut w, 10, at(6.), at(4.), &[], None, Traversal::DirectDriver));
        assert!(!record_pass_in(&mut w, 10, at(6.), at(4.), Traversal::DirectDriver));
    }
}

#[cfg(test)]
mod curved_input_tests {
    use super::*;

    #[test]
    fn selected_curve_routes_only_the_actual_main_hand_and_shift_preserves_or_clears_the_original_target() {
        for shift in [false,true] {
            for selected in [false,true] {
                assert_eq!(curve_use_kind(Hand::Main, super::super::ID, shift, selected),Some(CurveUse::RejectRail));
                // Wrench, normal block/item and unrelated inventory stacks are not new interactions.
                for id in ["create:wrench","minecraft:stick","minecraft:stone","minecraft:air"] {
                    assert_eq!(curve_use_kind(Hand::Main,id,shift,selected),None);
                }
                for id in [super::super::ID,station::ID,SIGNAL,OBSERVER,"create:wrench"] {
                    assert_eq!(curve_use_kind(Hand::Off,id,shift,selected),None);
                }
                for id in [station::ID,SIGNAL,OBSERVER] {
                    assert_eq!(curve_use_kind(Hand::Main,id,shift,selected),Some(
                        if shift && selected {CurveUse::ClearDevice} else {CurveUse::BindDevice}
                    ));
                }
            }
        }
    }

    #[test]
    fn released_feedback_palette_distinguishes_failure_success_and_neutral_without_colouring_other_train_messages() {
        for key in ["track.junction_start","track.turn_start","track_target.invalid","track_target.occupied",
            "track_target.no_junctions","track_target.missing","track_target.too_far"] {
            assert_eq!(super::super::track_feedback(key).style.color.as_deref(),Some("red"));
        }
        assert_eq!(super::super::track_feedback("track_target.success").style.color.as_deref(),Some("green"));
        for key in ["track_target.clear","track_target.set","track.selection_cleared","train_assembly.bogey_created"] {
            assert!(super::super::track_feedback(key).style.color.is_none());
        }
    }

    #[test]
    fn visible_turn_refusal_sends_the_real_red_translatable_status_and_preserves_paid_stacks() {
        use mod_api::testing::FakeHost;
        use mod_api::prelude::PlayersHost;
        let mut h=FakeHost::new();
        h.registries.resolve_items([mod_api::Identifier::parse(super::super::ID).unwrap()]).unwrap();
        let rail=crate::sawing::stack_of(&h,super::super::ID,9).unwrap();
        let mut bound=rail.clone();
        crate::package::set_component(&mut bound,super::super::FROM,Some(super::super::encode(
            End::from(IVec3::new(-10,62,7),"xo",DVec3::X).unwrap()
        )));
        let l=h.level.level();h.players.join(777,13,l);
        let p=h.player(777).unwrap();
        for stack in [rail,bound] {
            let f=h.players.get_mut(777).unwrap();
            f.slots.insert(0,stack.clone());
            f.slots.insert(-106,stack.clone());
            let before=f.slots.clone();
            let seen=f.action_bar.len();
            assert_eq!(reject_curve_start(&mut h,p),InteractionResult::Success);
            let f=h.players.get(777).unwrap();
            assert_eq!(f.slots,before);
            assert_eq!(f.action_bar.len(),seen+1);
            let mut wanted=mod_api::Text::translate("create.track.turn_start",vec![]);
            wanted.style.color=Some("red".into());
            assert_eq!(f.action_bar.last(),Some(&wanted));
        }
    }
}
