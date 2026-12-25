//! Create 6.0.10 (MIT): AllFluids, VirtualFluid and FluidHelper, for the original
//! honey/chocolate source families and tank-only builder's tea. Milk is the
//! fluid contained in vanilla milk_bucket (NeoForgeMod.enableMilkFluid analogue).
use super::*;

pub(crate) const HONEY:&str="create:honey";
pub(crate) const CHOCOLATE:&str="create:chocolate";
pub(crate) const TEA:&str="create:tea";
const MILK_FALLBACK:&str="create:milk";

pub(crate) fn register(r: &mut dyn Registrar) {
    // Sprite/registry JSON alone does not publish a FluidKey for a tank-only
    // fluid. Keep world source/bucket registration with honey and chocolate.
    for id in [MILK_FALLBACK, crate::material_potions::POTION, TEA] {
        let _ = r.declare_fluid(id);
    }
}
pub(crate) fn milk(host:&dyn Host)->&'static str {
    if host.fluid_key("minecraft:milk").is_some() {"minecraft:milk"}else{MILK_FALLBACK}
}
pub(crate) fn bucket(host:&dyn Host, fluid:&str)->Option<mod_api::ItemKey> {
    if fluid==milk(host) { return host.item_key(&mod_api::Identifier::parse("minecraft:milk_bucket").ok()?); }
    host.fluid_bucket(fluid)
}
pub(crate) fn is_placeable(fluid:&str)->bool {
    matches!(fluid,"minecraft:water"|"minecraft:lava"|HONEY|CHOCOLATE) || crate::api::fluids::placeable(fluid)
}
pub(crate) fn models(e:&mut mod_api::RegisterFluidModelsEvent<'_>) {
    for (fluid,name) in [(HONEY,"honey"),(CHOCOLATE,"chocolate")] {
        let mut m=mod_api::FluidModel::default();
        m.fluid=fluid.into();
        m.still=Some(format!("create:fluid/{name}_still"));
        m.flowing=Some(format!("create:fluid/{name}_flow"));
        e.models.push(m);
    }
}
pub(crate) fn sprite(id:&str)->Option<&'static str> {
    match id {
        HONEY => Some("create:fluid/honey_still"),
        CHOCOLATE => Some("create:fluid/chocolate_still"),
        TEA => Some("create:fluid/tea_still"),
        "minecraft:milk"|MILK_FALLBACK => Some("create:fluid/milk_still"),
        _ => crate::api::fluids::sprite(id),
    }
}

/// Native fluid_box supports water/lava only at the pinned engine revision.
/// For the mod's fluids use their original still sprite on the same bounds.
/// The sprite and the light are the block atlas's; the box is opaque as in
/// AllFluids.SolidRenderedPlaceableFluidType.
pub(crate) fn draw(host:&dyn ClientHost,d:&mut dyn mod_api::BlockEntityDrawContext,id:&str,amount:u32,b:[f32;6]) {
    if amount == 0 || b[4] <= b[1] { return }
    if let Some(tex)=sprite(id) {
        draw_sprite(d,tex,0xffffff,amount,b);
    } else if crate::ponder::show::frame().is_some() && matches!(id,"minecraft:water"|"minecraft:lava") {
        // В сцене Ponder `fluid_box` пишет координаты чужого атласа.
        let (tex,color)=if id=="minecraft:water" {("block/water_still",0x3f76e4)} else {("block/lava_still",0xffffff)};
        crate::ponder::water::fluid_box(d,b,tex,color);
    } else if let Some(k)=host.fluid_key(id) {
        let _=d.fluid_box(&mod_api::FluidStack::new(k,amount),b,mod_api::FluidBoxOptions::new(false,0.));
    }
}

/// Клетки, на которые целые границы блоков делят отрезок: спрайт повторяется в каждом блоке.
pub(crate) fn tiles(lo:f32,hi:f32)->Vec<(f32,f32)> {
    let mut out=vec![]; let mut a=lo;
    while a<hi-1e-4 && out.len()<64 { let b=((a+1e-4).floor()+1.).min(hi); out.push((a,b)); a=b; }
    out
}
pub(crate) fn draw_sprite(d:&mut dyn mod_api::BlockEntityDrawContext,tex:&str,color:u32,amount:u32,b:[f32;6]) {
    if amount==0 || b[4]<=b[1] { return }
    let [bx0,by0,bz0,bx1,by1,bz1]=b;
    for (x0,x1) in tiles(bx0,bx1) { for (y0,y1) in tiles(by0,by1) { for (z0,z1) in tiles(bz0,bz1) {
        // UV — место грани внутри своего блока; между соседними клетками граней нет.
        let (ox,oy,oz)=((x0+1e-4).floor(),(y0+1e-4).floor(),(z0+1e-4).floor());
        let f=|outer:bool,u0:f32,v0:f32,u1:f32,v1:f32|outer.then(||mod_api::CubeFace::new(tex).with_uv([u0,v0,u1,v1].map(|p|p*16.)));
        let (u0,u1,w0,w1,v0,v1)=(x0-ox,x1-ox,z0-oz,z1-oz,1.-(y1-oy),1.-(y0-oy));
        let faces=[None,f(y1>=by1,u0,w0,u1,w1),f(z0<=bz0,u0,v0,u1,v1),f(z1>=bz1,u0,v0,u1,v1),
            f(x0<=bx0,w0,v0,w1,v1),f(x1>=bx1,w0,v0,w1,v1)];
        if faces.iter().all(Option::is_none) { continue }
        let _=d.cube([x0,y0,z0].map(|p|p*16.),[x1,y1,z1].map(|p|p*16.),faces,color);
    }}}
}

/// Жидкость в клетке.
#[derive(Debug, PartialEq)]
pub(crate) struct Found { pub id: String, pub amount: u8, pub source: bool }

/// Текущая ванильная жидкость по состоянию блока: `level` 1..7 — убывающая, от 8 — падающая.
fn flowing(state:&str)->Option<Found> {
    let id=kinetics::block_of(state);
    let name=id.strip_prefix("minecraft:").filter(|n|matches!(*n,"water"|"lava"))?;
    let level:u8=kinetics::prop(state,"level")?.parse().ok()?;
    let source=level==0;
    Some(Found { id: if source {id.to_owned()} else {format!("minecraft:flowing_{name}")}, amount: if level>=8 {8} else {8-level}, source })
}

/// `fluid_state`, который видит и текущие воду с лавой: для них Horizon не отдаёт ключ жидкости
/// и отвечает None. Пустая клетка — тоже None.
pub(crate) fn at(host:&dyn Host,level:LevelRef,p:[i32;3])->Option<Found> {
    match level.fluid_state(host,p) {
        Some(f) => (!f.is_empty()).then(||Found { id: f.fluid.id(host), amount: f.amount, source: f.source }),
        None => flowing(&crate::transport::state_at(host,level,IVec3::from_array(p))),
    }
}

pub(crate) fn fog(host:&dyn ClientHost,e:&mut mod_api::RenderFogEvent<'_>) {
    let Some(level)=host.local_player().and_then(|p|p.level(host)) else { return };
    let cell = e.camera.map(|x|x.floor() as i32);
    let Some(f)=level.fluid_state(host,cell) else { return };
    let id=f.fluid.id(host);
    let (color,far)=match id.as_str() {
        HONEY|"create:flowing_honey" => ([234.0,174.0,47.0],96./(8.*cfg::HONEY.get())),
        CHOCOLATE|"create:flowing_chocolate" => ([98.0,32.0,32.0],96./(32.*cfg::CHOCOLATE.get())),
        other=>match crate::api::fluids::fog(other) { Some((c,far))=>(c.map(|x|x*255.),far), None=>return },
    };
    let Some(height)=level.fluid_height_for_camera(host,cell) else { return };
    if e.camera[1] >= f64::from(cell[1]) + f64::from(height) { return }
    for (out,c) in e.fog.color.iter_mut().take(3).zip(color) { *out=c/255.; }
    e.fog.environmental_start=-8.;
    e.fog.environmental_end=far;
}

pub(crate) fn lava_pair(id:&str)->Option<&'static str> {
    match id {
        HONEY|"create:flowing_honey"=>Some("create:limestone"),
        CHOCOLATE|"create:flowing_chocolate"=>Some("create:scoria"),
        _=>crate::api::fluids::rock(id),
    }
}
const NEAR:[IVec3;5]=[IVec3::Y,IVec3::X,IVec3::NEG_X,IVec3::Z,IVec3::NEG_Z];
type Pending=HashMap<String,HashSet<[i32;3]>>;
static REACTIONS:LazyLock<Mutex<Pending>>=LazyLock::new(Default::default);

/// LiquidBlock.POSSIBLE_FLOW_DIRECTIONS (opposite: horizontal neighbours and
/// above), with LavaInteraction's source vs flowing replacement. Enqueue
/// from block_changed because that Horizon hook cannot mutate the level.
pub(crate) fn changed(dim:&str,p:IVec3,old:&str,new:&str) {
    if old==new { return }
    let id=kinetics::block_of(new);
    if id=="minecraft:water" || !is_placeable(id) { return }
    let mut all=REACTIONS.lock().unwrap_or_else(|e|e.into_inner());
    let xs=all.entry(dim.into()).or_default();
    if xs.len()>65_536 { return }
    if id=="minecraft:lava" { xs.insert(p.to_array()); }
    else { xs.extend(NEAR.into_iter().map(|off|(p-off).to_array())); }
}
pub(crate) fn unload(dim:Option<&str>) {
    let mut all=REACTIONS.lock().unwrap_or_else(|e|e.into_inner());
    if let Some(d)=dim {all.remove(d);}else{all.clear();}
}
pub(crate) fn react(h:&mut dyn ServerHost,l:LevelRef,dim:&str) {
    let positions=REACTIONS.lock().unwrap_or_else(|e|e.into_inner()).remove(dim).unwrap_or_default();
    for at in positions {
        let Some(lava)=self::at(&*h,l,at) else { continue };
        if !matches!(lava.id.as_str(),"minecraft:lava"|"minecraft:flowing_lava") {continue}
        let p=IVec3::from_array(at);
        let Some(rock)=NEAR.iter().find_map(|&off|{
            lava_pair(&self::at(&*h,l,(p+off).to_array())?.id)
        }) else { continue };
        let out=if lava.source {"minecraft:obsidian"}else{rock};
        let Some(block)=h.block_state_id(out) else { continue };
        if l.set_block(h,at,block,BlockUpdateFlags::CLIENTS|BlockUpdateFlags::NEIGHBORS)==Ok(true) {
            let pos=p.as_dvec3()+0.5;
            let _=l.play_sound(h,"minecraft:block.lava.extinguish",pos.to_array(),mod_api::SoundSource::Blocks,0.5,2.6);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn flowing_vanilla_fluids_are_read_from_the_block() {
        let f=|s|flowing(s).map(|f|(f.id,f.amount,f.source));
        assert_eq!(f("minecraft:lava[level=2]"),Some(("minecraft:flowing_lava".to_owned(),6,false)));
        assert_eq!(f("minecraft:water[level=8]"),Some(("minecraft:flowing_water".to_owned(),8,false)));
        assert_eq!(f("minecraft:lava[level=0]"),Some(("minecraft:lava".to_owned(),8,true)));
        assert_eq!((f("minecraft:stone"),f("minecraft:composter[level=2]")),(None,None));
    }
    #[test]
    fn virtual_fluids_cannot_be_placed() {
        assert!(is_placeable(HONEY));
        assert!(is_placeable(CHOCOLATE));
        assert!(!is_placeable(TEA));
        assert!(!is_placeable(MILK_FALLBACK));
    }
}

#[cfg(test)]
mod tile_tests {
    #[test]
    fn long_box_is_cut_at_whole_blocks() {
        assert_eq!(super::tiles(0.25, 2.5), vec![(0.25, 1.0), (1.0, 2.0), (2.0, 2.5)]);
        assert_eq!(super::tiles(0.0, 1.0), vec![(0.0, 1.0)]);
        assert!(super::tiles(1.0, 1.0).is_empty());
    }
}
