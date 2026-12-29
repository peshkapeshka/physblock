//! Паровой двигатель и силовой вал Create (MIT). SteamEngineBlock, SteamEngineBlockEntity,
//! SteamEngineValueBox, SteamEngineRenderer, SteamEngineVisual, PoweredShaftBlock,
//! PoweredShaftBlockEntity, GeneratingKineticBlockEntity, KineticBlockEntityRenderer,
//! SteamJetParticle, SteamJetParticleData, BoilerData, SoundPool, AllBlocks, AllPartialModels, AllShapes.

use super::*;
use crate::kinetics::{Kind, Node, axis_sign, block_of, prop};
use crate::transport::{facing_vec, horizontal_angle, state_at};
use mod_api::{BlockEntityPart, BlockPart, Compound, InteractionResult, Tag};

pub(crate) const ID: &str = "create:steam_engine";
pub(crate) const POWERED: &str = "create:powered_shaft";
const SHAFT: &str = "create:shaft";
pub(crate) const PISTON: &str = "create:block/steam_engine/piston";
pub(crate) const LINKAGE: &str = "create:block/steam_engine/linkage";
pub(crate) const CONNECTOR: &str = "create:block/steam_engine/shaft_connector";
const ENGINE: &str = "PbEngine";
const WARMUP: &str = "PbWarmup";
const POWER: &str = "PbEnginePower";
const DRIVEN: &str = "PbExternalSource";
const AXES: [&str; 3] = ["x", "y", "z"];
const DIRECTIONS: [IVec3; 6] = [IVec3::NEG_Y, IVec3::Y, IVec3::NEG_Z, IVec3::Z, IVec3::NEG_X, IVec3::X];

pub(crate) fn facing(state: &str) -> IVec3 {
    match prop(state,"face") {
        Some("floor") => IVec3::Y,
        Some("ceiling") => IVec3::NEG_Y,
        _ => facing_vec(state).unwrap_or(IVec3::NEG_Z),
    }
}

pub(crate) fn takes(state: &str, held: &str) -> bool {
    block_of(state) == ID && held == SHAFT
}

pub(crate) fn shaft_axis(state: &str, yaw: f32, pitch: f32) -> usize {
    let parallel = axis_sign(facing(state)).0;
    packager::ordered_by_nearest(yaw, pitch).into_iter()
        .map(|dir|axis_sign(dir).0).find(|&axis|axis != parallel).unwrap_or((parallel + 1) % 3)
}

fn shaft_state(id: &str, axis: usize, wet: bool) -> String {
    format!("{id}[axis={},waterlogged={wet}]", AXES[axis])
}

fn attach(host: &dyn Host, level: LevelRef, pos: IVec3, axis: usize, dir: IVec3) -> Option<String> {
    if dir[axis] != 0 {return None}
    let state = state_at(host, level, pos - dir * 2);
    (block_of(&state) == ID && facing(&state) == dir).then_some(state)
}

pub(crate) fn valid(host: &dyn Host, level: LevelRef, pos: IVec3, state: &str) -> bool {
    match block_of(state) {
        ID => fluids::boils(block_of(&state_at(host, level, pos - facing(state)))),
        POWERED => kinetics::parse(state).is_some_and(|n|
            DIRECTIONS.into_iter().any(|dir| attach(host,level,pos,n.axis,dir).is_some())),
        _ => true,
    }
}

// Второй двигатель в той же точке не забирает вал у первого, пока тот присоединён.
fn owner(nbt: &Compound) -> Option<IVec3> {
    let Some(Tag::Int(index)) = nbt.get(&ENGINE.into()) else {return None};
    DIRECTIONS.get(*index as usize).copied()
}

fn efficiency(nbt:&Compound) -> f32 {
    match nbt.get(&POWER.into()) { Some(Tag::Float(v)) => f32::from_bits(*v), _ => 0. }
}

fn direction(state: &str, axis: usize, efficiency: f32) -> i32 {
    let mut sign = if axis == 1 || efficiency == 0. {1} else {axis_sign(facing_vec(state).unwrap_or(IVec3::NEG_Z)).1};
    if axis == 2 {sign = -sign;}
    if prop(state,"mode") == Some("counter_clockwise") {sign = -sign;}
    sign
}

fn output(efficiency: f32, direction: i32) -> (i32, f64) {
    if efficiency <= 0. {return (0,0.)}
    let modifier = if efficiency >= 1. {4} else {1 + ((efficiency * 4.).floor() as i32).min(2)};
    (direction * 16 * modifier, f64::from(efficiency * 1024. / modifier as f32))
}

pub(crate) fn phase(axis: usize, at: IVec3) -> f32 {
    kinetics::phase(Kind::Shaft,axis,at) + if at[axis] % 2 == 0 {180.} else {0.}
}

pub(crate) fn shaft_tick(nbt: &mut Compound) -> bool {
    let ticks = match nbt.get(&WARMUP.into()) {Some(Tag::Int(n)) => *n, _ => 3};
    if ticks <= 0 {return false}
    nbt.insert(WARMUP.into(),Tag::Int(ticks-1));
    true
}

pub(crate) fn shaft_tag(nbt:&Compound) -> Option<Compound> {
    nbt.get(&ENGINE.into())?;
    let mut result=Compound::new();
    for k in [ENGINE,POWER,DRIVEN] {
        if let Some(v)=nbt.get(&k.into()) {result.insert(k.into(),v.clone());}
    }
    Some(result)
}

/// Удельная мощность меняется с долей котла. Готовим источники в начале расчёта сети,
/// когда доступны блок-сущности всех двигателей и баков, включая соседние чанки.
pub(crate) fn prepare(host:&mut dyn ServerHost, dim:&str, level:LevelRef, ticked:&HashMap<IVec3,String>, nodes:&mut HashMap<IVec3,Node>) -> HashMap<IVec3,f64> {
    let mut capacity=HashMap::new();
    for (&pos,state) in ticked {
        if block_of(state)!=POWERED {continue}
        let Some(node)=nodes.get_mut(&pos) else {continue};
        if block_of(&state_at(host,level,pos))!=POWERED {continue}
        let Some(be)=host.block_entity(level,pos.to_array()) else{continue};
        let Some(nbt)=be.data(host) else{continue};
        let source=owner(&nbt).into_iter().chain(DIRECTIONS).find_map(|dir| attach(host,level,pos,node.axis,dir).map(|s|(dir,s)));
        let Some((dir,engine))=source else {
            if DIRECTIONS.iter().filter(|d|d[node.axis]==0).all(|d|level.is_loaded(host,(pos-*d*2).to_array())) {
                create::set_state_pub(host,dim,pos.to_array(),&shaft_state(SHAFT,node.axis,prop(state,"waterlogged")==Some("true")));
            }
            continue
        };
        if !matches!(nbt.get(&WARMUP.into()),Some(Tag::Int(0))) {continue}
        let tank=pos-dir*3;
        let power=if !level.is_loaded(host,tank.to_array()) {efficiency(&nbt)} else if fluids::boils(block_of(&state_at(host,level,tank))) {
            crate::steam::efficiency(host,dim,level,tank).clamp(0.,1.)
        }else{0.};
        let sign=direction(&engine,node.axis,power);
        let (rpm,su)=output(power,sign);
        node.rpm=rpm;
        capacity.insert(pos,su);
        if power > 0. && level.is_loaded(host, tank.to_array()) {
            crate::advancements::machine_event(&*host, level, (pos - dir * 2).to_array(), crate::advancements::Builtin::SteamEngine);
        }
        if owner(&nbt)!=Some(dir) || power!=efficiency(&nbt) {
            let mut data=Compound::new();
            data.insert(ENGINE.into(),Tag::Int(DIRECTIONS.iter().position(|d|*d==dir).unwrap() as i32));
            data.insert(POWER.into(),Tag::Float(power.to_bits()));
            let _=be.merge_data(host,data);
            host.block_entity_sync(pos.to_array());
        }
    }
    capacity
}

/// Если вал ведёт более быстрый источник, поворот двигателя следует за его направлением.
pub(crate) fn align(host:&mut dyn ServerHost,dim:&str,level:LevelRef,pos:IVec3,driven:bool,rpm:f64,axis:usize){
    let Some(be)=host.block_entity(level,pos.to_array())else{return};
    let Some(data)=be.data(host)else{return};
    if matches!(data.get(&DRIVEN.into()),Some(Tag::Byte(1)))!=driven{
        let mut update=Compound::new();
        update.insert(DRIVEN.into(),Tag::Byte(driven as i8));
        let _=be.merge_data(host,update);
        host.block_entity_sync(pos.to_array());
    }
    if !driven||rpm==0. {return}
    let Some(dir)=owner(&data)else{return};
    let Some(state)=attach(host,level,pos,axis,dir)else{return};
    if (direction(&state,axis,efficiency(&data))>0)!=(rpm>0.){
        let mode=if prop(&state,"mode")==Some("clockwise"){"counter_clockwise"}else{"clockwise"};
        create::set_state_pub(host,dim,(pos-dir*2).to_array(),&plotsrv::with_prop(&state,"mode",mode));
    }
}

fn shaft_data(host:&dyn Host,level:LevelRef,pos:IVec3,state:&str)->Option<(IVec3,usize,Compound)>{
    let dir=facing(state);
    let shaft=pos+dir*2;
    let s=state_at(host,level,shaft);
    if block_of(&s)!=POWERED{return None}
    let axis=kinetics::parse(&s)?.axis;
    if let Some((frame,p))=crate::ponder::show::at(shaft.to_array()) {
        // Сцена Ponder: какой двигатель крутит вал, сказано в её файле.
        let _=(frame,p);
        return (dir[axis]==0).then(||(shaft,axis,Compound::new()));
    }
    let nbt=host.block_entity(level,shaft.to_array())?.data(host)?;
    (owner(&nbt)==Some(dir)&&dir[axis]==0).then_some((shaft,axis,nbt))
}

pub(crate) fn can_configure(host:&dyn Host,level:LevelRef,pos:IVec3,state:&str)->bool{
    !shaft_data(host,level,pos,state).is_some_and(|(_,_,c)|matches!(c.get(&DRIVEN.into()),Some(Tag::Byte(1))))
}

pub(crate) fn goggle_power(host:&dyn ClientHost,pos:IVec3,state:&str)->Option<f32>{
    let level=host.local_player()?.entity().level(host)?;
    let (_,_,nbt)=shaft_data(host,level,pos,state)?;
    let power=efficiency(&nbt);
    (power>0.).then_some(power*16384.)
}

pub(crate) fn value_box(state:&str,pos:IVec3,face:IVec3,point:[f64;3])->Option<(IVec3,[f64;3])>{
    let dir=facing(state);
    let horizontal=facing_vec(state)?;
    let axis=if horizontal.x==0 {IVec3::X}else{IVec3::Z};
    let center=pos.as_dvec3()+0.5+dir.as_dvec3()/16.;
    [axis,-axis].into_iter().filter(|side|*side==face).find_map(|side|{
        let c=center+side.as_dvec3()*(6.5/16.);
        crate::createui::near(DVec3::from_array(point).distance(c),0.25).then_some((side,c.to_array()))
    })
}

struct Engine;
#[mod_api::horizon_part]
impl BlockPart for Engine {
    fn state_for_placement(&self,l:&dyn mod_api::LevelHost,e:&mut mod_api::StateForPlacementEvent<'_>)->Option<Option<BlockState>>{
        let c=e.context;
        let pos=IVec3::new(c.pos.x,c.pos.y,c.pos.z);
        let Some(towards)=packager::nearest_looking(c.yaw,c.pitch,create::direction_vec(c.face),c.replace_clicked).into_iter().find(|dir|{
            l.block_state((pos+*dir).to_array()).and_then(|id|l.state_string(id)).is_some_and(|s|fluids::boils(block_of(&s)))
        })else{return Some(None)};
        let face=match towards.y{-1=>"floor",1=>"ceiling",_=>"wall"};
        let horizontal=if towards.y==0{-towards}else{packager::ordered_by_nearest(c.yaw,0.)[0]};
        let state=format!("{ID}[face={face},facing={},waterlogged={},mode=clockwise]",plotsrv::direction_name(horizontal),fluids::placed_in_water(l,pos));
        Some(l.block_state_id(&state))
    }

    fn use_item_on(&self,h:&mut dyn ServerHost,e:&mut mod_api::UseItemOnEvent<'_>)->Option<InteractionResult>{
        let c=e.click;
        let player=h.player(c.player)?;
        let l=player.entity().level(h)?;
        let pos=IVec3::from_array(c.pos);
        let state=state_at(h,l,pos);
        let held=c.stack?;
        if !takes(&state,&held.item().id(h)){return None}
        let shaft=pos+facing(&state)*2;
        let current=state_at(h,l,shaft);
        if !player.may_build(h).unwrap_or(false)||!machines::replaceable(&current){return Some(InteractionResult::Fail)}
        let [yaw,pitch]=player.entity().rotation(h)?;
        let axis=shaft_axis(&state,yaw,pitch);
        let dim=h.dimension().to_owned();
        let wet=block_of(&current)=="minecraft:water";
        if !create::set_state_pub(h,&dim,shaft.to_array(),&shaft_state(POWERED,axis,wet)){return Some(InteractionResult::Fail)}
        if !player.is_creative(h).unwrap_or(false) {
            let _=mod_api::LivingRef::new(player.entity()).set_hand_item(h,c.hand,held.clone().shrink(1));
        }
        let _=l.play_sound(h,"minecraft:block.stone.place",arr(shaft.as_dvec3()+0.5),mod_api::SoundSource::Blocks,1.,0.8);
        Some(InteractionResult::Success)
    }
}

#[mod_api::horizon_part]
impl BlockEntityPart for Engine {
    fn block_entity_ticks(&self,_:&dyn Host,e:&mut mod_api::BlockEntityTicksEvent<'_>){e.ticks=true}
    fn block_entity_tick(&self,h:&mut dyn ServerHost,e:&mut mod_api::BlockEntityTickEvent<'_>){
        *e.reply=mod_api::BlockEntityTickReply::Unchanged;
        let dim=h.dimension().to_owned();
        let Some(l)=level_of(h,&dim)else{return};
        let p=IVec3::from_array(e.pos);
        let state=state_at(h,l,p);
        let dir=facing(&state);
        let shaft=p+dir*2;
        let shaft_block=state_at(h,l,shaft);
        if block_of(&shaft_block)==SHAFT && let Some(node)=kinetics::parse(&shaft_block) && dir[node.axis]==0 {
            let wet=prop(&shaft_block,"waterlogged")==Some("true");
            create::set_state_pub(h,&dim,shaft.to_array(),&shaft_state(POWERED,node.axis,wet));
        }
    }
    fn block_entity_render_bounding_box(&self,_:&dyn ClientHost,e:&mut mod_api::BlockEntityRenderBoundingBoxEvent<'_>){
        *e.bounds=[-2.,-2.,-2.,3.,3.,3.];
    }
    fn block_entity_submit(&self,h:&dyn ClientHost,e:&mut mod_api::BlockEntitySubmitEvent<'_>){
        let Some(level)=h.local_player().and_then(|p|p.entity().level(h))else{return};
        let p=IVec3::from_array(e.pos);
        crate::createui::submit_box(&mut *e.draw,p);
        let Some(state)=h.block_state_string(e.state)else{return};
        let Some((shaft,axis,data))=shaft_data(h,level,p,&state)else{return};
        let dir=facing(&state);
        let speed=kinetics::world_speed(shaft);
        let draw=&mut *e.draw;
        let degrees=(draw.animation_time()*speed as f64*0.3+phase(axis,shaft) as f64)%360.;
        let angle=target_angle(degrees as f32,dir,axis);
        let _ = data;
        render(draw,dir,axis,angle);
    }

    fn block_entity_client_ticks(&self,_:&dyn ClientHost,e:&mut mod_api::BlockEntityClientTicksEvent<'_>){e.ticks=true}

    /// `SteamEngineBlockEntity.tick` на клиенте → `spawnParticles`.
    fn block_entity_client_tick(&self,h:&mut dyn ClientHost,e:&mut mod_api::BlockEntityClientTickEvent<'_>){
        spawn_particles(h,IVec3::from_array(e.pos));
    }
}

/// Прошлый угол поршня каждого двигателя (`prevAngle`).
static PREV: Mutex<Option<HashMap<IVec3,f32>>> = Mutex::new(None);
/// `BoilerData.pools`: очередь звуков пара по котлу и стороне (`SoundPool(4, 2)`).
static POOLS: Mutex<Option<HashMap<(IVec3,IVec3),(Vec<IVec3>,i32)>>> = Mutex::new(None);
static JET: std::sync::OnceLock<mod_api::ParticleKey> = std::sync::OnceLock::new();

pub(crate) fn clear_client(){
    *PREV.lock().unwrap_or_else(|e|e.into_inner())=None;
    *POOLS.lock().unwrap_or_else(|e|e.into_inner())=None;
}

/// `SteamEngineBlockEntity.spawnParticles`: на каждый ход поршня — струя пара и звук.
fn spawn_particles(h:&mut dyn ClientHost,p:IVec3){
    let Some(level)=h.local_player().and_then(|pl|pl.entity().level(&*h))else{return};
    let state=state_at(&*h,level,p);
    if block_of(&state)!=ID{return}
    let Some((shaft,axis,data))=shaft_data(&*h,level,p,&state)else{return};
    if efficiency(&data)==0.{return}
    let dir=facing(&state);
    let speed=kinetics::world_speed(shaft);
    if speed==0.{return}
    let time=level.game_time(&*h).unwrap_or(0) as f64;
    let degrees=(time*speed as f64*0.3+phase(axis,shaft) as f64)%360.;
    let mut angle=target_angle(degrees as f32,dir,axis).to_degrees();
    angle+=if angle<0.{-180.+75.}else{360.-75.};
    angle%=360.;
    let prev=PREV.lock().unwrap_or_else(|e|e.into_inner()).get_or_insert_with(HashMap::new).insert(p,angle).unwrap_or(angle);
    if angle>=0.&&!(prev>180.&&angle<180.){return}
    if angle<0.&&!(prev< -180.&&angle> -180.){return}
    // `controller.boiler.queueSoundOnSide(worldPosition, getFacing(state))`.
    if let Some((base,engines))=steam::client_boiler(&*h,p-dir){
        let mut g=POOLS.lock().unwrap_or_else(|e|e.into_inner());
        let pool=g.get_or_insert_with(HashMap::new).entry((base,dir)).or_insert((Vec::new(),engines));
        pool.1=engines;
        if pool.0.len()<4{pool.0.push(p)}
    }
    // Струя: смещение в плоскости грани, повёрнутое к стороне двигателя.
    let r=||crate::fx::rand()*2.-1.;
    let jitter=DVec3::new(r(),r(),0.).normalize_or_zero()*0.5;
    let local=DVec3::Z+jitter;
    let off=orient(local,dir);
    let v=p.as_dvec3()+0.5+off*0.5;
    let m=off-dir.as_dvec3()*0.75;
    steam_jet(h,v,m);
}

pub(crate) fn steam_jet(h:&mut dyn ClientHost,v:DVec3,m:DVec3){
    if let Some(k)=JET.get(){
        h.add_particle(&mod_api::ParticleOptions::simple(*k),v.to_array(),m.to_array());
    }
}

/// `VecHelper.rotate(v, verticalAngle(facing), X)` и `rotate(v, horizontalAngle(facing), Y)`.
fn orient(v:DVec3,dir:IVec3)->DVec3{
    let vertical:f64=match dir.y{1=>-90.,-1=>90.,_=>0.};
    let horizontal=if dir.y==0{horizontal_angle(dir) as f64}else{0.};
    let (s,c)=vertical.to_radians().sin_cos();
    let v=DVec3::new(v.x,v.y*c-v.z*s,v.y*s+v.z*c);
    let (s,c)=horizontal.to_radians().sin_cos();
    DVec3::new(v.x*c+v.z*s,v.y,-v.x*s+v.z*c)
}

/// `BoilerData.tick` (клиент): `SoundPool.play` каждый тик.
pub(crate) fn play_pools(h:&mut dyn ClientHost){
    let due:Vec<(IVec3,i32)>={
        let mut g=POOLS.lock().unwrap_or_else(|e|e.into_inner());
        let Some(m)=g.as_mut()else{return};
        let mut out=Vec::new();
        for (q,engines) in m.values_mut(){
            if q.is_empty(){continue}
            let i=((crate::fx::rand()*q.len() as f64) as usize).min(q.len()-1);
            out.push((q[i],*engines));
            q.clear();
        }
        out
    };
    for (pos,engines) in due{
        let c=pos.as_dvec3()+0.5;
        let volume=3./(2.max(engines/6)) as f32;
        let pitch=1.18-crate::fx::rand() as f32*0.25;
        let s=mod_api::SoundPlay::at("minecraft:block.candle.extinguish",mod_api::SoundSource::Blocks,c.to_array()).with_volume(volume).with_pitch(pitch);
        let _=h.play_local_sound(&s,0);
        let s=mod_api::SoundPlay::at("create:steam",mod_api::SoundSource::Neutral,c.to_array()).with_volume(volume/16.).with_pitch(0.8);
        let _=h.play_local_sound(&s,0);
    }
}

fn target_angle(mut degrees:f32,dir:IVec3,axis:usize)->f32{
    let (fa,sign)=axis_sign(dir);
    if axis!=1&&((fa==0)^(sign>0)){degrees= -degrees;}
    if axis==0&&dir==IVec3::NEG_Y{degrees= -degrees;}
    degrees.to_radians()
}

fn piston(angle:f32)->(f32,f32){
    let (sin,cos)=angle.sin_cos();
    let radius=6./16.;
    let length=14./16.;
    let reach=(length*length-(radius*cos).powi(2)).sqrt();
    (radius*sin-reach+20./16.,(reach/length).clamp(-1.,1.).acos()*cos.signum())
}

fn render(draw:&mut dyn mod_api::BlockEntityDrawContext,dir:IVec3,axis:usize,angle:f32){
    let roll=if dir.y==0{axis==1}else{axis==2};
    let (offset,tilt)=piston(angle);
    draw.still();
    draw.push();
    draw.rotate_about([0.,1.,0.],if dir.y==0{horizontal_angle(dir)}else{0.},[0.5;3]);
    draw.rotate_about([1.,0.,0.],90.-dir.y as f32*90.,[0.5;3]);
    if roll{draw.rotate_about([0.,1.,0.],-90.,[0.5;3]);}
    draw.push();
    draw.translate([0.,offset,0.]);
    create::draw_model(draw,PISTON,&[],None);
    draw.translate([0.,1.,0.]);
    draw.rotate_about([1.,0.,0.],tilt.to_degrees(),[0.,0.25,0.5]);
    create::draw_model(draw,LINKAGE,&[],None);
    draw.pop();
    draw.translate([0.,2.,0.]);
    draw.rotate_about([1.,0.,0.],-angle.to_degrees()-90.,[0.5;3]);
    create::draw_model(draw,CONNECTOR,&[],None);
    draw.pop();
}

pub(crate) fn register(r:&mut dyn Registrar){
    let _=JET.set(r.particle_key("create:steam_jet"));
    let ty=r.block_entity_type(ID).blocks(&[ID]).build();
    if let Err(e)=r.block_entity_part(&ty,Engine){eprintln!("physblock: {ID}: {e:?}");}
}
