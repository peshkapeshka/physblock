//! Сборщик вагонеток (`CartAssemblerBlock`, `CartAssemblerBlockEntity`, `CartAssemblerBlockItem`,
//! `CartAssembleRailType`, `ControllerRailBlock`, `MountedContraption`, `MinecartContraptionItem`, `OrientedContraptionEntity`,
//! `MinecartSim2020`, `Contraption.expandBoundsAroundAxis` из Create, MIT, см. THIRD_PARTY_NOTICES.md).
//!
//! Сборщик — рельс. Вагонетка, проезжая его, забирает постройку над ним (или оставляет её
//! на нём) — смотря по типу рельса сборщика и сигналу редстоуна. Постройка становится
//! физическим телом, которое каждый тик подтягивается к вагонетке: едет за ней и
//! поворачивается по ходу (режим в окошке значения сборщика).

use super::*;
use create::GlueBox;
use mod_api::{HostTransaction, InteractionResult, ItemStack};

mod cargo;
pub(crate) mod controller;
pub(crate) mod coupling;
mod furnace;
pub(crate) mod visual;

pub(crate) const ASSEMBLER: &str = "create:cart_assembler";
/// Не чаще, чем раз в столько тиков на сборщик (`assemblyCooldown`).
const COOLDOWN: u64 = 8;
/// Наибольшая скорость вагонетки на рельсе (блоков за тик, `getRailMaxSpeed`).
const MAX_SPEED: f64 = 0.4;

#[derive(Clone,Debug)]
struct Secondary {
    uuid:u128,
    local:DVec3,
    axis:usize,
}
impl Secondary {
    fn tag(&self)->String {
       format!("pbcs{:032x}:{}:{}",&self.uuid,cell_tag("",(self.local*16.).round().as_ivec3()),self.axis)
    }
    fn read(s:&str)->Option<Self> {
       let mut i=s.strip_prefix("pbcs")?.split(':');
       let uuid=u128::from_str_radix(i.next()?,16).ok()?;
       let local=parse_cell_tag("",i.next()?)?.as_dvec3()/16.;
       let axis=i.next()?.parse::<usize>().ok().filter(|n|matches!(n,0|2))?;
       Some(Self{uuid,local,axis})
    }
}
/// Тело на вагонетке.
#[derive(Clone, Debug)]
pub(crate) struct CartLink {
    pub uuid: u128,
    /// Точка тела, которая стоит на вагонетке (локальные координаты тела).
    pub anchor: DVec3,
    secondary: Option<Secondary>,
    /// 0 — поворачивать по ходу, 1 — при этом приостанавливать устройства, 2 — не поворачивать.
    pub mode: u8,
    /// Ось рельса при сборке (0 — X, 2 — Z).
    pub rail_axis: usize,
    /// Последняя позиция и скорость до остановки интерфейсом принадлежат именно этой вагонетке.
    last_pos: Option<DVec3>,
    stalled_velocity: Option<DVec3>,
    /// Перёд постройки в её осях (`InitialOrientation`): направление сборщика.
    pub front: IVec3,
    /// Поворот вокруг вертикали от сборки (рад); NaN — взять из позы тела.
    pub yaw: f64,
    target_yaw: Option<f64>,
    width: Option<f64>,
    paused: bool,
    pub entity: Option<u32>,
    pub missing: u32,
    pub tagged: bool,
}

pub(crate) fn from_tags(tags: &[String]) -> Option<CartLink> {
    let uuid = tags.iter().find_map(|t| u128::from_str_radix(t.strip_prefix("pbcu")?, 16).ok())?;
    let a = tags.iter().find_map(|t| parse_cell_tag("pbca", t))?;
    let (mode, axis, front) = tags.iter().find_map(|t| {
        let mut it = t.strip_prefix("pbcm")?.split('_');
        let m: u8 = it.next()?.parse().ok()?;
        let a = it.next()?.parse::<usize>().ok().filter(|a| matches!(a, 0 | 2))?;
        let f = it.next().and_then(|f| f.parse::<usize>().ok()).map_or(kinetics::unit(a), front_of_code);
        Some((m, a, f))
    })?;
    Some(CartLink { uuid, secondary:tags.iter().find_map(|t|Secondary::read(t)), anchor: a.as_dvec3() / 16.0, mode, rail_axis: axis, front, last_pos: None, stalled_velocity: None, target_yaw: None, width: None, paused: false, yaw: f64::NAN, entity: None, missing: 0, tagged: true })
}

pub(crate) const ANCHOR: &str = "create:minecart_anchor";

/// The original uses a non-colliding temporary cell for the mounted anchor;
/// neither the source assembler nor its destination rail is replaced by it.
/// This uses the very same local anchor as physics and restart persistence,
/// on the render path only (never invent a cargo/settling cell).
pub(crate) fn anchor_visuals(h: &dyn Host, sub: &SubLevel) -> Vec<(IVec3, BlockState)> {
    let Some(c)=sub.cart.as_ref() else {return vec![];};
    std::iter::once((c.anchor,c.rail_axis))
        .chain(c.secondary.as_ref().map(|a|(a.local,a.axis)))
        .filter_map(|(p,axis)| {
            let a = if axis==2 {"z"} else {"x"};
            Some((p.floor().as_ivec3(),h.block_state_id(&format!("{ANCHOR}[axis={a}]"))?))
        }).collect()
}
impl CartLink {
    pub(super) fn supports(&self,id:u128)->bool {
       self.uuid==id || self.secondary.as_ref().is_some_and(|s|s.uuid==id)
    }
}
/// Горизонтальные стороны: восток, юг, запад, север.
const SIDES: [IVec3; 4] = [IVec3::X, IVec3::Z, IVec3::NEG_X, IVec3::NEG_Z];

fn front_of_code(c: usize) -> IVec3 {
    SIDES[c % 4]
}

fn code_of_front(f: IVec3) -> usize {
    SIDES.iter().position(|s| *s == f).unwrap_or(0)
}

/// Ближайшая сторона вдоль оси рельса `axis` к горизонтальному направлению `d`.
fn along_rail(axis: usize, d: DVec3) -> IVec3 {
    let u = kinetics::unit(axis);
    if u.as_dvec3().dot(d) < 0.0 { -u } else { u }
}

fn tags_of(l: &CartLink) -> Vec<String> {
    let mut tags = vec![
        format!("pbcu{:x}", l.uuid),
        cell_tag("pbca", (l.anchor * 16.0).round().as_ivec3()),
        format!("pbcm{}_{}_{}", l.mode, l.rail_axis, code_of_front(l.front)),
    ];
    tags.extend(l.secondary.as_ref().map(Secondary::tag));
    tags
}

/// Что сборщик делает с вагонеткой (`CartAssemblerBlock.getActionForCart`).
#[derive(Clone, Copy, PartialEq, Debug)]
enum Action {
    Assemble,
    Disassemble,
    AssembleAccelerate,
    AssembleAccelerateDirectional,
    DisassembleBrake,
    Pass,
}

fn action(state: &str, occupied: bool) -> Action {
    let powered = kinetics::prop(state, "powered") == Some("true");
    match kinetics::prop(state, "rail_type").unwrap_or("powered_rail") {
        "activator_rail" if powered => Action::Disassemble,
        "activator_rail" => Action::Pass,
        "controller_rail" if powered => Action::AssembleAccelerateDirectional,
        "powered_rail" if powered => Action::AssembleAccelerate,
        "controller_rail" | "powered_rail" => Action::DisassembleBrake,
        "detector_rail" if occupied => Action::Disassemble,
        "detector_rail" => Action::AssembleAccelerate,
        _ if powered => Action::Assemble,
        _ => Action::Disassemble,
    }
}

fn assembler_axis(state: &str) -> usize {
    if kinetics::prop(state, "shape") == Some("east_west") { 0 } else { 2 }
}

/// `CartAssemblerBlock.getHorizontalDirection` and `ControllerRailBlock.getAccelerationVector`.
fn assembler_facing(state: &str) -> IVec3 {
    let forward = kinetics::unit(assembler_axis(state));
    if kinetics::prop(state, "backwards") == Some("true") { forward } else { -forward }
}

#[derive(Default)]
struct Carts {
    /// Проезды вагонеток по сборщикам: (измерение, сборщик, вагонетка).
    passes: Vec<(String, IVec3, u32)>,
    /// Когда сборщик последний раз работал.
    last: HashMap<(String, IVec3), u64>,
    broken: HashMap<(String, u128), DVec3>,
}

static CARTS: Mutex<Option<Carts>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut Carts) -> R) -> R {
    let mut g = CARTS.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Carts::default))
}

pub(crate) fn clear() {
    *CARTS.lock().unwrap_or_else(|e| e.into_inner()) = None;
    coupling::clear();
}

/// Угол вектора вокруг вертикали (как у `DQuat::from_rotation_y`: X → (cos, 0, −sin)).
fn yaw_of(v: DVec3) -> f64 {
    (-v.z).atan2(v.x)
}

fn wrap(a: f64) -> f64 {
    let t = std::f64::consts::TAU;
    (a + std::f64::consts::PI).rem_euclid(t) - std::f64::consts::PI
}

fn can_carry(host: &dyn ServerHost, e: EntityRef) -> bool {
    e.kind(host).is_some_and(|k| matches!(k.id(host).as_str(), "minecraft:minecart" | "minecraft:furnace_minecart" | "minecraft:chest_minecart"))
}

/// Тик: проезды по сборщикам, тела на вагонетках.
pub(crate) fn server_tick(host: &mut dyn ServerHost, st: &mut State, dim: &str, level: LevelRef) {
    let tick = st.world(dim).tick;
    let passes: Vec<(IVec3, u32)> = with(|c| {
        let (mine, rest): (Vec<_>, Vec<_>) = c.passes.drain(..).partition(|p| p.0 == dim);
        c.passes = rest;
        mine.into_iter().map(|p| (p.1, p.2)).collect()
    });
    for (pos, eid) in passes {
        let key = (dim.to_owned(), pos);
        if with(|c| c.last.get(&key).is_some_and(|t| tick < t + COOLDOWN)) {
            continue;
        }
        let Some(cart) = host.entity(eid) else { continue };
        if !can_carry(&*host, cart) {
            continue;
        }
        let s = level.block_state(&*host, arr_i(pos)).and_then(|b| host.block_state_string(b)).unwrap_or_default();
        if kinetics::block_of(&s) != ASSEMBLER {
            continue;
        }
        with(|c| c.last.insert(key, tick));
        let Some(uuid) = cart.uuid(host) else { continue };
        let carrying=st.world(dim).subs.iter().find_map(|(&id,sub)|sub.cart.as_ref().filter(|l|l.supports(uuid)).map(|l|(id,l.uuid)));
        // Both supports see the native rail hook. Only the primary triggers
        // the existing contraption's transfer; the secondary stays linked.
        if carrying.is_some_and(|(_,main)|main!=uuid){continue;}
        let carried=carrying.map(|(id,_)|id);
        let occupied = cart.passengers(&*host).is_some_and(|passengers| !passengers.is_empty());
        let act = action(&s, occupied || carried.is_some());
        match (act, carried) {
            (Action::Assemble | Action::AssembleAccelerate | Action::AssembleAccelerateDirectional, None) if !occupied => {
                // В Create разгон независим от того, удалось ли собрать постройку.
                let r = assemble(host, st, dim, level, pos, &s, cart, uuid);
                crate::exception::record(host, level, pos, &r);
            }
            (Action::Disassemble | Action::DisassembleBrake, Some(id)) => {
                if disassemble(host, st.world(dim), dim, id, pos, Some(assembler_facing(&s))) {
                    furnace::disassembled(host,cart);
                }
            }
            _ => {}
        }
        let (Some(p), Some(v)) = (cart.position(&*host), cart.velocity(&*host)) else { continue };
        let (p, v) = (v3(p), v3(v));
        match act {
            Action::AssembleAccelerate if v.length() > 1.0 / 128.0 => {
                let axis = assembler_axis(&s);
                let rail = kinetics::unit(axis);
                let mut facing = along_rail(axis, v);
                for end in [-rail, rail] {
                    if level.is_redstone_conductor(&*host, arr_i(pos + end)) == Some(true) {
                        facing = -end;
                    }
                }
                let _ = cart.set_velocity(host, arr(facing.as_dvec3() * MAX_SPEED));
            }
            Action::AssembleAccelerateDirectional => {
                let _ = cart.set_velocity(host, arr(assembler_facing(&s).as_dvec3() * MAX_SPEED));
            }
            Action::DisassembleBrake => {
                let diff = pos.as_dvec3() + 0.5 - p;
                let _ = cart.set_velocity(host, [diff.x / 16.0, 0.0, diff.z / 16.0]);
            }
            _ => {}
        }
    }
    handle_broken(host, st.world(dim), dim);
    coupling::tick(host,dim,level,st.world(dim));
    follow(host, st, dim, level, tick);
    if tick % 6 == 0 {
        let loads = loads(&*host, st.world(dim));
        coupling::sync_visuals(host, level, dim, &loads);
    }
}

/// Постройки на вагонетках со всеми телами на их шарнирах — чтобы клиент поставил их точно.
fn loads(host: &dyn ServerHost, world: &LevelWorld) -> Vec<(DVec3, visual::Load)> {
    let carts: Vec<_> = world.subs.iter().filter_map(|(id, s)| Some((*id, s.cart.as_ref()?))).collect();
    if carts.is_empty() {
        return Vec::new();
    }
    let parents: HashMap<u64, u64> = world
        .subs
        .iter()
        .filter_map(|(id, s)| Some((*id, crate::bearing::parent_of(world, s.bearing?.0, *id)?.0)))
        .collect();
    let root = |mut id: u64| {
        for _ in 0..8 {
            match parents.get(&id) {
                Some(p) => id = *p,
                None => break,
            }
        }
        id
    };
    carts
        .into_iter()
        .filter_map(|(id, link)| {
            let entity = link.entity?;
            let at = v3(host.entity(entity)?.position(host)?);
            let parts = parents.keys().copied().filter(|p| root(*p) == id);
            let bodies = std::iter::once(id).chain(parts).map(|b| b as i64).collect();
            let a = link.anchor;
            Some((at, visual::Load { bodies, entity: entity as i32, x: a.x, y: a.y, z: a.z }))
        })
        .collect()
}

/// Собрать постройку над сборщиком на вагонетку (`CartAssemblerBlockEntity.assemble`).
#[allow(clippy::too_many_arguments)]
fn assemble(host: &mut dyn ServerHost, st: &mut State, dim: &str, level: LevelRef, pos: IVec3, state: &str, cart: EntityRef, uuid: u128) -> Result<(), String> {
    if plot::in_area(pos.x, pos.z) {
        return Err("Сборщик на теле не работает".into());
    }
    let glue = create::glue_boxes(&*host, dim);
    let running: HashSet<IVec3> = st.world(dim).subs.values().filter_map(|s| s.bearing.map(|b| b.0)).collect();
    let is_running = |p: IVec3| running.contains(&p);
    let mut seen = HashSet::from([pos]);
    // `MountedContraption.canBeStabilized`: на вагонетке ровно держит любой подшипник.
    let steady = |_: IVec3, _: IVec3| true;
    let (mut cells, used) = contraption::Search { host: &*host, level, glue: &glue, running: &is_running, loose: false, steady: &steady }.collect(&[pos + IVec3::Y], &mut seen, None)?;
    if cells.is_empty() {
        return Ok(());
    }
    let cart_y = cart.position(&*host).map_or(pos.y as f64, |p| p[1]);
    let rail_axis = assembler_axis(state);
    let mode = match kinetics::prop(state, "mode") {
        Some("rotate_paused") => 1,
        Some("rotation_locked") => 2,
        _ => 0,
    };
    let at = DVec3::new(pos.x as f64 + 0.5, cart_y, pos.z as f64 + 0.5);
    let front = assembler_facing(state);
    let endpoints:Vec<IVec3>=cells.iter().copied()
        .filter(|&p| kinetics::block_of(&transport::state_at(host,level,p))==ASSEMBLER).collect();
    // MountedContraption leaves the real assemblers alone. The second
    // anchor may only bind another cart under a captured, axis-aligned support.
    let mut secondary=None;
    match endpoints.as_slice() {
       []=>{}
       [p]=>{
          let diff=*p-pos;
          let extent=diff.abs().max_element();
          if diff.y!=0 || (diff.x!=0 && diff.z!=0) || !(2..=coupling::MAX_LENGTH as i32).contains(&extent) {
              return Err("Вторая опора должна быть на одной оси".into());
          }
          let v=p.as_dvec3();
          let candidates:Vec<_>=level.entities_in(host,arr(v),arr(v+1.)).unwrap_or_default()
             .into_iter().filter(|&e|e!=cart && can_carry(host,e)
               && e.passengers(host).is_some_and(|p|p.is_empty())).collect();
          let [other]=candidates.as_slice() else {return Err("Под второй опорой нужна одна свободная вагонетка".into());};
          let id=other.uuid(host).ok_or("Вторая вагонетка не загружена")?;
          if st.world(dim).subs.values().any(|s|s.cart.as_ref().is_some_and(|l|l.supports(id))) {
             return Err("У второй вагонетки уже есть постройка".into());
          }
          let mut point=v+DVec3::new(0.5,cart_y-pos.y as f64,0.5);
          point.y=cart_y;
          if !coupling::couple_intrinsic(host,dim,uuid,id,extent as u32) {
             return Err("Две опоры не удалось сцепить".into());
          }
          secondary=Some((id,point,assembler_axis(&transport::state_at(host,level,*p))));
          cells.retain(|q|q!=p);
       }
       _=>return Err("На постройке может быть не более двух опор".into()),
    }
    let glue_rest: Vec<GlueBox> = glue.iter().filter(|b| !used.contains(b)).copied().collect();
    let parts = crate::stabil::find(&*host, level, &glue_rest, &is_running, &cells, &mut seen, &steady);
    let id=match attach(host, st, dim, &cells, &used, cart, uuid, at, rail_axis, mode, front) {
        Ok(id)=>id,
        Err(err)=>{
            if let Some((id,_,_))=secondary {coupling::decouple_intrinsic(host,dim,uuid,id);}
            return Err(err);
        }
    };
    if let Some((uuid,other,axis))=secondary
        && let Some(pose)=st.world(dim).scene.pose(id)
        && let Some(link)=st.world(dim).subs.get_mut(&id).and_then(|s|s.cart.as_mut()) {
        link.secondary=Some(Secondary{uuid,local:pose.to_local(other),axis});
    }
    for area in used {
        create::remove_glue(host, dim, area);
    }
    if let Some(min) = st.world(dim).scene.pose(id).map(|p| p.origin.round().as_ivec3()) {
        crate::stabil::attach(host, st, dim, id, min, parts, None);
    }
    furnace::assembled(host,cart);
    create::play_at_pub(host, dim, "create:contraption_assemble", pos.as_dvec3() + 0.5, 1.0, 1.0);
    Ok(())
}

/// Блоки `cells` мира — телом на вагонетку `cart`, опорная точка — `at`.
#[allow(clippy::too_many_arguments)]
fn attach(
    host: &mut dyn ServerHost,
    st: &mut State,
    dim: &str,
    cells: &[IVec3],
    used: &[GlueBox],
    cart: EntityRef,
    uuid: u128,
    at: DVec3,
    rail_axis: usize,
    mode: u8,
    front: IVec3,
) -> Result<u64, String> {
    let Some(level) = level_of(&*host, dim) else { return Err("Мир недоступен".into()) };
    // assemble_as пропускает нечитаемые клетки. Вся постройка должна уехать целиком.
    for &p in cells {
        let Some(state) = level.block_state(host, arr_i(p)).filter(|s| movable(host, *s)) else {
            return Err("Постройку не сдвинуть".into());
        };
        if host.block_state_string(state).is_none_or(|s| kinetics::block_of(&s) == ASSEMBLER) {
            return Err("Постройку не сдвинуть".into());
        }
    }
    let v = cart.velocity(&*host).map_or(DVec3::ZERO, v3) * 20.0;
    let (made, _) = st.assemble_as(host, dim, cells, move |_| v, |_| DVec3::ZERO, true, true, None);
    let child = st.last_made.first().copied().filter(|_| made > 0).ok_or("Постройку не сдвинуть")?;
    for c in cells {
        if plot::in_area(c.x, c.z) {
            plot::push_change(*c);
        }
    }
    let world = st.world(dim);
    let pose = world.scene.pose(child).ok_or("Тело пропало")?;
    let min = pose.origin.round().as_ivec3();
    let anchor = pose.to_local(at);
    world.scene.set_carried(child, true);
    if let Some(sub) = world.subs.get_mut(&child) {
        sub.cart = Some(CartLink { uuid, anchor, secondary:None, mode, rail_axis, front, last_pos: None, stalled_velocity: None, target_yaw: None, width: None, paused: false, yaw: 0.0, entity: Some(cart.id()), missing: 0, tagged: false });
        sub.bearing_glue = used.iter().map(|b| b.shift(-min)).collect();
    }
    Ok(child)
}

fn coupled_rotation(local:DVec3,world:DVec3)->Option<DQuat> {
    let basis=|v:DVec3| {
        let f=v.normalize_or_zero();
        let right=DVec3::Y.cross(f).normalize_or_zero();
        if right.length_squared()<0.99 {return None;}
        Some(rapier3d_f64::glamx::DMat3::from_cols(right,f.cross(right),f))
    };
    Some((DQuat::from_mat3(&basis(world)?) * DQuat::from_mat3(&basis(local)?).inverse()).normalize())
}
/// Поставить постройку с вагонетки блоками (`disassembleCart`).
fn disassemble(host: &mut dyn ServerHost, world: &mut LevelWorld, dim: &str, id: u64, pos: IVec3, facing: Option<IVec3>) -> bool {
    let Some(pose) = world.scene.pose(id) else { return false };
    let Some(sub) = world.subs.get(&id).filter(|s| s.plot_ready) else { return false };
    let Some(link) = &sub.cart else { return false };
    let linked=link.secondary.as_ref().map(|s|(link.uuid,s.uuid));
    if let (Some(f),Some(s))=(facing,link.secondary.as_ref()) {
        let Some(l)=level_of(host,dim) else {return false;};
        let Some(other)=host.entity_by_uuid(mod_api::EntityUuid(s.uuid))
            .filter(|e|e.level(host)==Some(l)).and_then(|e|e.position(host)).map(v3) else {return false;};
        let q=other.floor().as_ivec3();
        let block=transport::state_at(host,l,q);
        let (o,r)=disassembly_pose(pos,link,Some(f),pose.rotation);
        let expected=(o+r*s.local).floor().as_ivec3();
        if expected!=q || kinetics::block_of(&block)!=ASSEMBLER ||
           !matches!(action(&block,true),Action::Disassemble|Action::DisassembleBrake){return false;}
    }
    // Сборщик задаёт конечный поворот даже в режиме блокировки. При поломке
    // вагонетки остаётся ближайший к текущей позе поворот.
    let (origin, q) = disassembly_pose(pos, link, facing, pose.rotation);
    if !world.scene.set_pose(id, origin, q) {
        return false;
    }
    let parts = crate::stabil::plan(world, id);
    if !settle_body(host, dim, world, id, Settle::Create) {
        world.scene.set_pose(id, pose.origin, pose.rotation);
        return false;
    }
    if let Some(level) = level_of(&*host, dim) {
        crate::stabil::release(host, dim, world, level, parts, None);
    }
    transport::revoke_cart_cargo(dim,id);
    if let Some((a,b))=linked {coupling::decouple_intrinsic(host,dim,a,b);}
    create::play_at_pub(host, dim, "create:contraption_disassemble", pos.as_dvec3() + 0.5, 1.0, 1.0);
    true
}

fn disassembly_pose(pos: IVec3, link: &CartLink, facing: Option<IVec3>, rotation: DQuat) -> (DVec3, DQuat) {
    let q = match facing {
        Some(dir) => DQuat::from_rotation_y(yaw_of(dir.as_dvec3()) - yaw_of(link.front.as_dvec3())),
        None => Scene::snapped_rotation(rotation).0,
    };
    let origin = (pos.as_dvec3() + DVec3::new(0.5, 0., 0.5) - q * link.anchor).round();
    (origin, q)
}

fn linked_cart(host: &mut dyn ServerHost, link: &CartLink) -> Option<EntityRef> {
    link.entity.and_then(|id| host.entity(id))
        .filter(|e| e.uuid(host) == Some(link.uuid))
        .or_else(|| host.entity_by_uuid(mod_api::EntityUuid(link.uuid)))
}

/// `OrientedContraptionEntity.tickContraption`: поворот не останавливает вагонетку.
pub(crate) fn actors_paused(sub: &SubLevel) -> bool {
    sub.cart.as_ref().is_some_and(|c| c.paused)
}

/// `Contraption.expandBoundsAroundAxis(Y)` использует расстояния клеток от якоря.
fn rotation_width(anchor: DVec3, blocks: &[IVec3]) -> f64 {
    let radius_sq = blocks.iter().fold(0.0_f64, |r, local| {
        let d = local.as_dvec3() + 0.5 - anchor;
        r.max(d.x * d.x + d.z * d.z)
    });
    2.0 * radius_sq.sqrt().ceil() + 3.0
}

fn update_orientation(link: &mut CartLink, motion: DVec3, width: f64) {
    link.paused = false;
    if link.mode == 2 || link.stalled_velocity.is_some() {
        return;
    }
    if motion.x != 0.0 || motion.z != 0.0 {
        link.target_yaw = Some(wrap(yaw_of(motion) - yaw_of(link.front.as_dvec3())));
    }
    let Some(target) = link.target_yaw else { return };
    let limit = 12_f64.to_radians() * motion.length() / (width / 6.0).max(1.0);
    let delta = wrap(target - link.yaw);
    link.yaw = wrap(link.yaw + delta.clamp(-limit, limit));
    if wrap(target - link.yaw).abs() < 1_f64.to_radians() {
        link.yaw = target;
    } else {
        link.paused = link.mode == 1;
    }
}

/// Загружены ли все чанки, где ищут вагонетку у точки `at`.
fn loaded_around(host: &dyn ServerHost, level: LevelRef, at: DVec3) -> bool {
    [-6.0, 6.0].iter().all(|x| [-6.0, 6.0].iter().all(|z| host.chunk(level, [((at.x + x) / 16.0).floor() as i32, ((at.z + z) / 16.0).floor() as i32]).is_some()))
}

fn follow(host: &mut dyn ServerHost, st: &mut State, dim: &str, level: LevelRef, tick: u64) {
    let world = st.world(dim);
    let ids: Vec<u64> = world.subs.iter().filter(|(_, s)| s.cart.is_some()).map(|(id, _)| *id).collect();
    for id in ids {
        let Some(mut link) = world.subs.get(&id).and_then(|s| s.cart.clone()) else { continue };
        let Some(pose) = world.scene.pose(id) else { continue };
        // Вагонетка: по запомненному номеру, иначе — поиском рядом с телом.
        let mut cart = linked_cart(host, &link);
        if cart.is_none() && tick % 10 == 0 {
            let c = pose.to_world(link.anchor);
            if let Some(found) = level.entities_in(&*host, arr(c - 6.0), arr(c + 6.0)) {
                cart = found.into_iter().find(|e| e.uuid(host) == Some(link.uuid));
            }
        }
        let Some(cart) = cart else {
            // Место выгружено вместе с вагонеткой: она вернётся с ним.
            let at = pose.to_world(link.anchor);
            if !loaded_around(&*host, level, at) {
                continue;
            }
            link.missing += 1;
            if link.missing > 200 {
                // Вагонетки нет: постройка остаётся свободным телом.
                if let Some(sub) = world.subs.get_mut(&id) {
                    let tags = tags_of(&link);
                    for v in &sub.visuals {
                        if let Some(d) = v.display {
                            for t in &tags {
                                let _ = d.entity().remove_tag(host, t);
                            }
                        }
                    }
                    sub.cart = None;
                }
                transport::revoke_cart_cargo(dim,id);
                world.scene.set_carried(id, false);
            } else if let Some(sub) = world.subs.get_mut(&id) {
                sub.cart = Some(link);
            }
            continue;
        };
        link.entity = Some(cart.id());
        link.missing = 0;
        let (Some(cp), Some(cv)) = (cart.position(&*host), cart.velocity(&*host)) else { continue };
        let (cp, mut cv) = (v3(cp), v3(cv));
        // Интерфейс хранилища переносит предметы — вагонетка стоит, потом едет дальше.
        {
            if crate::transport::stalled(dim, id) {
                link.stalled_velocity.get_or_insert(cv);
                let _ = cart.set_velocity(host, [0.0; 3]);
                cv = DVec3::ZERO;
            } else if let Some(v) = link.stalled_velocity.take() {
                let _ = cart.set_velocity(host, arr(v));
                cv = v;
            }
        }
        let r0 = link.front.as_dvec3();
        if link.yaw.is_nan() {
            link.yaw = wrap(yaw_of(pose.rotation * r0) - yaw_of(r0));
        }
        // OrientedContraptionEntity.updateOrientation: перед постройки задаётся
        // сборщиком, при смене хода разворачивается и сама постройка.
        let motion = if link.mode == 2 || cv == DVec3::ZERO {
            DVec3::ZERO
        } else {
            let rail = cp.floor().as_ivec3();
            [rail - IVec3::Y, rail].into_iter().find_map(|p| {
                let axis = rail_vector(&transport::state_at(host, level, p))?;
                Some(axis * axis.dot(cv.normalize_or_zero()))
            }).unwrap_or_else(|| cv.normalize_or_zero())
        };
        let width = *link.width.get_or_insert_with(|| world.scene.body(id).map_or(3.0, |b| rotation_width(link.anchor, &b.blocks)));
        update_orientation(&mut link, motion, width);
        let mut target_rot = DQuat::from_rotation_y(link.yaw);
        let mut second_motor = None;
        if let Some(s)=link.secondary.as_ref() {
            if coupling::intrinsic(host,dim,link.uuid,s.uuid) {
                let other=host.entity_by_uuid(mod_api::EntityUuid(s.uuid)).filter(|e|e.level(host)==Some(level));
                let Some(cp2)=other.and_then(|e|e.position(host)).map(v3) else {
                    let _=cart.set_velocity(host,[0.;3]);
                    world.scene.set_velocity(id,DVec3::ZERO,DVec3::ZERO);
                    continue;
                };
                second_motor=other;
                if crate::transport::stalled(dim,id)
                    && let Some(other)=other
                {let _=other.set_velocity(host,[0.;3]);}
                if let Some(rot)=coupled_rotation(s.local - link.anchor,cp2-cp) {
                    target_rot=rot;
                    link.paused=false;
                }
            } else {
                // The secondary was destroyed or intentionally uncoupled.
                // Keep the primary and its whole load, retire only this tag.
                let tag=s.tag();
                for v in &world.subs[&id].visuals {
                    if let Some(d)=v.display {let _=d.entity().remove_tag(host,&tag);}
                }
                link.secondary=None;
                transport::revoke_cart_cargo(dim,id);
            }
        }
        if !crate::transport::stalled(dim,id) {
            furnace::advance(host,level,world,id,cart);
            if let Some(other)=second_motor { furnace::advance(host,level,world,id,other); }
        }
        // Тело едет сквозь мир и без тяжести (в Create постройка — пассажир вагонетки).
        world.scene.set_carried(id, true);
        // Опорная точка за тик приходит туда, где вагонетка будет после своего хода.
        let aw = pose.to_world(link.anchor);
        // Ход вагонетки за тик — по её настоящему сдвигу, а не по скорости: у печной вагонетки
        // скорость (с толчком топлива) больше хода, который ей даёт рельс, и тело убегало вперёд.
        let step = {
            let step = match link.last_pos.replace(cp) {
                Some(prev) if (cp - prev).length() < 2.0 => cp - prev,
                _ => cv,
            };
            if cv == DVec3::ZERO { DVec3::ZERO } else { step }
        };
        let err = (cp + step - aw).clamp_length_max(2.0);
        let v_anchor = err / DT;
        let mut qe = target_rot * pose.rotation.inverse();
        if qe.w < 0.0 {
            qe = -qe;
        }
        let (axis, angle) = qe.to_axis_angle();
        let w = if angle.is_finite() && angle > 1e-6 { axis * angle / DT } else { DVec3::ZERO };
        let pivot = link.anchor - pose.com_local;
        let v_com = v_anchor + (pose.rotation * pivot - target_rot * pivot) / DT;
        world.scene.set_velocity(id, v_com, w);
        let Some(sub) = world.subs.get_mut(&id) else { continue };
        if !link.tagged && sub.visuals.iter().all(|v| v.display.is_some()) {
            for v in &sub.visuals {
                if let Some(d) = v.display {
                    for t in tags_of(&link) {
                        let _ = d.entity().add_tag(host, &t);
                    }
                }
            }
            link.tagged = true;
        }
        sub.cart = Some(link);
    }
}

// ───────────────────────── блок ─────────────────────────

pub(crate) struct Assembler;

#[mod_api::horizon_part]
impl mod_api::BlockEntityPart for Assembler {
    fn block_entity_submit(&self, _: &dyn mod_api::ClientHost, e: &mut mod_api::BlockEntitySubmitEvent<'_>) {
        crate::createui::submit_box(&mut *e.draw, IVec3::from_array(e.pos));
    }
    fn block_entity_update_tag(&self, e: &mut mod_api::BlockEntityUpdateTagEvent<'_>) -> Option<mod_api::Compound> {
        crate::exception::update_tag(&e.entity.nbt)
    }
}

#[mod_api::horizon_part]
impl mod_api::BlockPart for Assembler {
    // При обычной добыче оба предмета выдаёт таблица добычи. Сохранить
    // рельс в мире нужно только при снятии гаечным ключом.
    fn neighbor_changed(&self, level: &mut dyn mod_api::LevelTicksHost, e: &mut mod_api::NeighborChangedEvent) {
        if let Some(key) = ASSEMBLER_KEY.get() {
            level.schedule_block_tick([e.pos.x, e.pos.y, e.pos.z], *key, 1);
        }
    }

    fn tick_block(&self, level: &mut dyn mod_api::LevelWriteHost, e: &mut mod_api::TickBlockEvent) -> Flow {
        let Some(s) = level.state_string(e.state) else { return Flow::Continue };
        let pos = [e.pos.x, e.pos.y, e.pos.z];
        let powered = level.has_neighbor_signal(pos);
        if powered != (kinetics::prop(&s, "powered") == Some("true")) {
            let new = plotsrv::with_prop(&s, "powered", if powered { "true" } else { "false" });
            if let Some(state) = level.block_state_id(&new) {
                level.set_block(pos, state, BlockUpdateFlags::CLIENTS);
            }
        }
        Flow::Cancel
    }

    fn minecart_pass(&self, host: &mut dyn ServerHost, e: &mut mod_api::MinecartPassEvent) {
        let Some(dim) = e.entity.level(&*host).and_then(|l| l.dimension().id(&*host)) else { return };
        with(|c| {
            if c.passes.len() < 256 {
                c.passes.push((dim, IVec3::new(e.pos.x, e.pos.y, e.pos.z), e.entity.id()));
            }
        });
    }

    fn rail_can_make_slopes(&self, _: &dyn mod_api::LevelHost, e: &mut mod_api::RailCanMakeSlopesEvent) {
        e.can = false;
    }

    fn rail_flexible(&self, _: &dyn mod_api::LevelHost, e: &mut mod_api::RailFlexibleEvent) {
        e.flexible = false;
    }

    fn rail_valid_shape(&self, _: &dyn mod_api::LevelHost, e: &mut mod_api::RailValidShapeEvent) {
        if !matches!(e.shape, mod_api::RailShape::NorthSouth | mod_api::RailShape::EastWest) {
            e.valid = false;
        }
    }

    fn use_item_on(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseItemOnEvent<'_>) -> Option<mod_api::InteractionResult> {
        let held = e.click.stack.map(|st| st.item().id(&*host))?;
        // Любая вагонетка ставится на сборщик, как на рельс (`MinecartItem.useOn`).
        if MINECARTS.contains(&held.as_str()) {
            return place_cart(host, e.click, &held);
        }
        // Рельс в руке — сменить тип рельса сборщика.
        let s = host.block_state_string(e.state)?;
        if !rail_takes(&s, &held) {
            return None;
        }
        let player = host.player(e.click.player)?;
        let level = player.entity().level(host)?;
        let old = rail_item(&s)?;
        let updated = plotsrv::with_prop(&s, "rail_type", rail_type_of(&held)?);
        if !replace_rail(host, player, level, e.click.pos, &updated, Some(e.click.hand), Some(old)) {
            return Some(InteractionResult::Fail);
        }
        let dim = e.click.dimension.key().id().to_owned();
        create::play_at_pub(host, &dim, "minecraft:entity.item.pickup", IVec3::from_array(e.click.pos).as_dvec3() + 0.5, 1.0, 1.0);
        Some(InteractionResult::Success)
    }
}

static ASSEMBLER_KEY: OnceLock<mod_api::BlockKey> = OnceLock::new();

fn consume_one(host: &mut dyn ServerHost, player: PlayerRef, hand: Hand) -> Result<(), ()> {
    if creative(host, Some(player)) {
        return Ok(());
    }
    let slot = if hand == Hand::Main { player.selected_slot(host).ok_or(())? as u32 } else { 40 };
    let held = mod_api::LivingRef::new(player.entity()).hand_item(host, hand).ok_or(())?;
    player.set_inventory_slot(host, slot, held.shrink(1)).map_err(|_| ())
}

/// Смена рельса, установка и снятие сборщика: при отказе записи вернуть инвентарь.
fn replace_rail(host: &mut dyn ServerHost, player: PlayerRef, level: LevelRef, pos: [i32; 3], new: &str, take: Option<Hand>, give: Option<&str>) -> bool {
    let Some(state) = host.block_state_id(new) else { return false };
    host.transaction(|h, _| {
        if let Some(hand) = take {
            consume_one(h, player, hand)?;
        }
        if let Some(id) = give.filter(|_| !creative(h, Some(player))) {
            let key = h.item_key(&mod_api::Identifier::parse(id).map_err(|_| ())?).ok_or(())?;
            player.give_stack(h, ItemStack::of(key)).map_err(|_| ())?;
        }
        let changed = level.set_block(h, pos, state, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS);
        (changed == Ok(true)).then_some(()).ok_or(())
    }).is_ok()
}

fn rotate_assembler(s: &str) -> String {
    let ns = assembler_axis(s) == 2;
    let backwards = (kinetics::prop(s, "backwards") == Some("true")) ^ ns;
    let s = plotsrv::with_prop(s, "shape", if ns { "east_west" } else { "north_south" });
    plotsrv::with_prop(&s, "backwards", if backwards { "true" } else { "false" })
}

fn rail_block(s: &str) -> Option<String> {
    let rail = rail_item(s)?;
    let shape = kinetics::prop(s, "shape")?;
    let wet = kinetics::prop(s, "waterlogged").unwrap_or("false");
    Some(match rail {
        "minecraft:rail" => format!("{rail}[shape={shape},waterlogged={wet}]"),
        "create:controller_rail" => {
            let backwards = kinetics::prop(s, "backwards")?;
            format!("{rail}[backwards={backwards},power=0,shape={shape},waterlogged={wet}]")
        }
        _ => format!("{rail}[powered=false,shape={shape},waterlogged={wet}]"),
    })
}

pub(crate) fn wrenched(host: &mut dyn ServerHost, player: PlayerRef, level: LevelRef, pos: IVec3, s: &str, sneak: bool) -> InteractionResult {
    let new = if sneak {
        let Some(rail) = rail_block(s) else { return InteractionResult::Fail };
        rail
    } else {
        rotate_assembler(s)
    };
    if !replace_rail(host, player, level, arr_i(pos), &new, None, sneak.then_some(ASSEMBLER)) {
        return InteractionResult::Fail;
    }
    if let Some(state) = host.block_state_id(s) {
        let _ = level.update_neighbors(host, arr_i(pos - IVec3::Y), state, mod_api::NeighbourUpdate::Neighbours);
    }
    InteractionResult::Success
}

pub(crate) const MINECARTS: [&str; 6] = [
    "minecraft:minecart",
    "minecraft:chest_minecart",
    "minecraft:furnace_minecart",
    "minecraft:hopper_minecart",
    "minecraft:tnt_minecart",
    "minecraft:command_block_minecart",
];

/// Рельс другого типа в руке по сборщику вагонеток — клик забирает сервер. Общее правило
/// сервера и клиента (`clicks::client_takes_click`).
pub(crate) fn rail_takes(state: &str, held: &str) -> bool {
    kinetics::block_of(state) == ASSEMBLER && rail_type_of(held).is_some_and(|ty| kinetics::prop(state, "rail_type") != Some(ty))
}

const RAILS: [(&str, &str); 5] = [
    ("minecraft:rail", "regular"),
    ("minecraft:powered_rail", "powered_rail"),
    ("minecraft:detector_rail", "detector_rail"),
    ("minecraft:activator_rail", "activator_rail"),
    ("create:controller_rail", "controller_rail"),
];

pub(crate) fn rail_type_of(id: &str) -> Option<&'static str> {
    RAILS.iter().find(|(i, _)| *i == id).map(|(_, ty)| *ty)
}

fn rail_item(s: &str) -> Option<&'static str> {
    let ty = kinetics::prop(s, "rail_type")?;
    RAILS.iter().find(|(_, t)| *t == ty).map(|(i, _)| *i)
}

/// Клик предметом по сборщику вагонеток: вагонетка в руке — поставить её (Some — клик наш).
/// Зовётся из общего хука клика (`use_item_on_block`), до блока и предмета.
pub(crate) fn click_with_item(host: mod_api::HostSide<'_>, click: &mod_api::BlockClick<'_>) -> Option<mod_api::InteractionResult> {
    match host {
        mod_api::HostSide::Client(c) => {
            let held = click.stack.map(|st| st.item().id(&*c))?;
            if !MINECARTS.contains(&held.as_str()) {
                return None;
            }
            let s = c
                .local_player()
                .and_then(|p| p.entity().level(&*c))
                .and_then(|l| l.block_state(&*c, click.pos))
                .and_then(|b| c.block_state_string(b))?;
            (kinetics::block_of(&s) == ASSEMBLER).then_some(mod_api::InteractionResult::Success)
        }
        mod_api::HostSide::Server(host) => {
            let held = click.stack.map(|st| st.item().id(&*host))?;
            if !MINECARTS.contains(&held.as_str()) {
                return None;
            }
            let dim = click.dimension.key().id().to_owned();
            let level = level_of(&*host, &dim)?;
            let s = level.block_state(&*host, click.pos).and_then(|b| host.block_state_string(b))?;
            if kinetics::block_of(&s) != ASSEMBLER {
                return None;
            }
            Some(place_cart(host, click, &held).unwrap_or(mod_api::InteractionResult::Fail))
        }
    }
}

fn place_cart(host: &mut dyn ServerHost, click: &mod_api::BlockClick<'_>, kind: &str) -> Option<mod_api::InteractionResult> {
    let dim = click.dimension.key().id().to_owned();
    let pos = IVec3::from_array(click.pos);
    let player = host.player(click.player)?;
    let at = pos.as_dvec3() + DVec3::new(0.5, 0.0625, 0.5);
    let Some(id) = host.summon(&dim, kind, arr(at), Default::default()) else {
        return Some(InteractionResult::Fail);
    };
    if consume_one(host, player, click.hand).is_err() {
        if let Some(cart) = host.entity(id) {
            let _ = cart.discard(host);
        }
        return Some(InteractionResult::Fail);
    }
    Some(InteractionResult::Success)
}

fn player_facing(host: &dyn Host, player: PlayerRef) -> IVec3 {
    let [yaw, _] = player.entity().rotation(host).unwrap_or_default();
    mech::nearest_dir(mech::look_vec(yaw, 0.0))
}

/// Предмет сборщика ставится только на прямой рельс и заменяет его
/// (`CartAssemblerBlockItem.tryPlace`): тип рельса — от заменённого.
pub(crate) struct AssemblerItem;

#[mod_api::horizon_part]
impl mod_api::ItemPart for AssemblerItem {
    fn use_on(&self, host: mod_api::HostSide, e: &mut mod_api::UseOnEvent<'_>) -> Option<mod_api::InteractionResult> {
        let ok = |s: &str| rail_type_of(kinetics::block_of(s)).is_some() && matches!(kinetics::prop(s, "shape"), Some("north_south" | "east_west"));
        let mod_api::HostSide::Server(host) = host else {
            let mod_api::HostSide::Client(c) = host else { return None };
            let s = c
                .local_player()
                .and_then(|p| p.entity().level(&*c))
                .and_then(|l| l.block_state(&*c, e.pos))
                .and_then(|b| c.block_state_string(b))?;
            return Some(if ok(&s) { mod_api::InteractionResult::Success } else { mod_api::InteractionResult::Fail });
        };
        let player = host.player(e.player)?;
        let level = player.entity().level(&*host)?;
        let dim = level.dimension().id(&*host)?;
        let s = level.block_state(&*host, e.pos).and_then(|b| host.block_state_string(b))?;
        if !ok(&s) {
            if rail_type_of(kinetics::block_of(&s)).is_none() && kinetics::block_of(&s) != ASSEMBLER {
                create::status(host, e.player, "block.cart_assembler.invalid", vec![], None);
            }
            return Some(InteractionResult::Fail);
        }
        let ty = rail_type_of(kinetics::block_of(&s))?;
        let shape = kinetics::prop(&s, "shape")?;
        let powered = level.has_neighbor_signal(host, e.pos);
        let wet = kinetics::prop(&s, "waterlogged").unwrap_or("false");
        let facing = player_facing(host, player);
        let backwards = kinetics::prop(&s, "backwards").map_or(facing.x + facing.z > 0, |value| value == "true");
        let new = format!("{ASSEMBLER}[backwards={backwards},mode=rotate,powered={powered},rail_type={ty},shape={shape},waterlogged={wet}]");
        if !replace_rail(host, player, level, e.pos, &new, Some(e.hand), None) {
            return Some(InteractionResult::Fail);
        }
        create::play_at_pub(host, &dim, "minecraft:block.stone.place", IVec3::from_array(e.pos).as_dvec3() + 0.5, 1.0, 1.0);
        Some(mod_api::InteractionResult::Success)
    }
}

pub(crate) fn register(r: &mut dyn Registrar) {
    controller::register(r);
    coupling::register(r);
    let key = r.block_key(ASSEMBLER);
    let _ = ASSEMBLER_KEY.set(key);
    // `CartAssemblerBlockEntity`: помнит ошибку сборки. Часть блока цепляется вместе с ней.
    let ty = r.block_entity_type(ASSEMBLER).blocks(&[ASSEMBLER]).build();
    if let Err(e) = r.block_entity_part(&ty, Assembler) {
        eprintln!("physblock: сборщик вагонеток не подключён: {e:?}");
    }
    let item = r.item_key(ASSEMBLER);
    r.item_part(item, AssemblerItem);
    for (id, _) in CART_ITEMS {
        let item = r.item_key(id);
        r.item_part(item, CartItem);
    }
}

// ───────────────────── постройка на вагонетке предметом ─────────────────────

/// Предметы с постройкой (`MinecartContraptionItem`): по виду вагонетки.
pub(crate) const CART_ITEMS: [(&str, &str); 3] = [
    ("create:minecart_contraption", "minecraft:minecart"),
    ("create:chest_minecart_contraption", "minecraft:chest_minecart"),
    ("create:furnace_minecart_contraption", "minecraft:furnace_minecart"),
];

const DATA_KEY: &str = "PbCart";

fn dbl(v: f64) -> mod_api::Tag {
    mod_api::Tag::Double(v.to_bits())
}

fn get<'a>(c: &'a mod_api::Compound, k: &str) -> Option<&'a mod_api::Tag> {
    c.iter().find(|(key, _)| key.to_string_lossy() == k).map(|(_, v)| v)
}

/// Поворот на `turns` четвертьоборотов вокруг вертикали, как `rotate_state_string`
/// (север → запад).
fn turn(v: DVec3, turns: u8) -> DVec3 {
    let mut v = v;
    for _ in 0..turns % 4 {
        v = DVec3::new(v.z, v.y, -v.x);
    }
    v
}

/// Тело на вагонетке, по которому щёлкнули ключом: вместе с вагонеткой — в
/// инвентарь предметом (`MinecartContraptionItem.wrenchCanBeUsedToPickUpMinecartContraptions`).
pub(crate) fn prevent_mount(h:&mut dyn ServerHost, e:&mod_api::EntityMountEvent<'_>)->bool {
    if !e.mounting || !MINECARTS.contains(&e.vehicle_kind){return false;}
    let Some(id)=h.entity(e.vehicle).and_then(|e|e.uuid(h))else{return false;};
    if coupling::occupied(h,e.dimension,id){return true;}
    STATE.try_lock().ok().and_then(|s|s.worlds.get(e.dimension).map(|w|
        w.subs.values().any(|s|s.cart.as_ref().is_some_and(|c|c.supports(id))))).unwrap_or(false)
}
pub(crate) fn pickup(host: &mut dyn ServerHost, st: &mut State, dim: &str, id: u64, player: PlayerRef) -> bool {
    let Some(at) = into_item(host, st, dim, id, player) else { return false };
    create::play_at_pub(host, dim, "create:wrench_remove", at, 1.0, 1.0);
    true
}

/// Horizon даёт только вид и координаты, но вызывает хук до удаления сущности.
/// Запоминаем UUID в этом измерении. При совпадении координат две вагонетки
/// различит последующая проверка, какая из них действительно исчезла.
pub(crate) fn on_vehicle_destroy(host: &mut dyn ServerHost, kind: &str, pos: [f64; 3]) {
    if !MINECARTS.contains(&kind) {
        return;
    }
    let dim = host.dimension();
    let Some(level) = level_of(&*host, dim) else { return };
    let p = v3(pos);
    for e in level.entities_in(&*host, arr(p - 0.1), arr(p + 0.1)).unwrap_or_default() {
        if e.position(host) == Some(pos) && e.kind(host).is_some_and(|k| k.id(host) == kind)
            && let Some(uuid) = e.uuid(host)
        {
            with(|c| c.broken.insert((dim.to_owned(), uuid), p));
        }
    }
}

/// `OrientedContraptionEntity.stopRiding`: вернуть постройку блоками.
/// Дроп самой вагонетки (в том числе в творческом режиме) решает игра.
fn handle_broken(host: &mut dyn ServerHost, world: &mut LevelWorld, dim: &str) {
    let list: Vec<_> = with(|c| c.broken.extract_if(|(d, _), _| d == dim).collect());
    for ((d, uuid), pos) in list {
        if host.entity_by_uuid(mod_api::EntityUuid(uuid)).is_some() {
            continue;
        }
        coupling::destroyed(host,dim,uuid);
        let Some((&id, sub)) = world.subs.iter().find(|(_, sub)| sub.cart.as_ref().is_some_and(|l| l.uuid == uuid)) else { continue };
        if !sub.plot_ready {
            with(|c| c.broken.insert((d, uuid), pos));
            continue;
        }
        let cell = (pos + DVec3::Y * 0.5).floor().as_ivec3();
        disassemble(host, world, dim, id, cell, None);
    }
}

/// `ContraptionPickupLimiting.LIMIT`: предел пакета игры без запаса на остальное.
const PICKUP_LIMIT: usize = 2_097_152 - 20_000;

/// Размер данных, как его считает `NbtAccounter` при чтении клиентом.
fn nbt_size(t: &mod_api::Tag) -> usize {
    use mod_api::Tag::*;
    match t {
        Byte(_) => 9,
        Short(_) => 10,
        Int(_) | Float(_) => 12,
        Long(_) | Double(_) => 16,
        String(s) => 36 + 2 * s.to_string_lossy().encode_utf16().count(),
        ByteArray(v) => 24 + v.len(),
        IntArray(v) => 24 + 4 * v.len(),
        LongArray(v) => 24 + 8 * v.len(),
        List(v) => 37 + 4 * v.len() + v.iter().map(nbt_size).sum::<usize>(),
        Compound(c) => 48 + c.iter().map(|(k, v)| 64 + 2 * k.to_string_lossy().encode_utf16().count() + nbt_size(v)).sum::<usize>(),
        #[allow(unreachable_patterns)]
        _ => 8,
    }
}

/// Подготовить предмет до удаления вагонетки и тела.
fn into_item(host: &mut dyn ServerHost, st: &mut State, dim: &str, id: u64, player: PlayerRef) -> Option<DVec3> {
    use mod_api::{Compound, Tag};
    if !cfg::SURVIVAL_CONTRAPTION_PICKUP.get() && player.is_creative(&*host) != Some(true) {
        return None;
    }
    let level = level_of(&*host, dim)?;
    let world = st.world(dim);
    let sub = world.subs.get(&id)?;
    let link = sub.cart.clone()?;
    if !sub.plot_ready || sub.visuals.is_empty() {
        return None;
    }
    // `ContraptionMovementSetting.isNoPickup`: спавнер и растущий аметист.
    let no_pickup = sub.visuals.iter().any(|v| host.block_state_string(v.state).is_some_and(|s| contraption::movement_setting(kinetics::block_of(&s)) == Some("NO_PICKUP")));
    if no_pickup {
        create::status(host, player.uuid(), "contraption.minecart_contraption_illegal_pickup", vec![], Some("red"));
        return None;
    }
    let cart = linked_cart(host, &link)?;
    if link.secondary.is_some() || coupling::coupled(host,dim,link.uuid) || cart.passengers(host).is_none_or(|p|!p.is_empty()) {return None;}
    let kind = cart.kind(host)?.id(host);
    let item_id = CART_ITEMS.iter().find(|(_, k)| *k == kind)?.0;
    let cart_data = cargo::source(host,cart,&kind)?;
    let mut blocks = Vec::new();
    for v in &sub.visuals {
        let state = plotsrv::cell_state(&*host, level, sub, v.local).filter(|s| !is_air(&block_id(&*host, *s))).unwrap_or(v.state);
        let ss = host.block_state_string(state)?;
        let mut c = Compound::new();
        c.insert("p".into(), Tag::IntArray(vec![v.local.x, v.local.y, v.local.z]));
        c.insert("s".into(), Tag::String(ss.as_str().into()));
        if let Some(d) = plotsrv::cell_data(&*host, level, sub, v.local) {
            c.insert("d".into(), Tag::Compound(d));
        }
        blocks.push(Tag::Compound(c));
    }
    let glue: Vec<Tag> = create::body_glue(&*host, dim, sub).iter().map(|g| Tag::IntArray(vec![g.lo.x, g.lo.y, g.lo.z, g.hi.x, g.hi.y, g.hi.z, g.honey as i32])).collect();
    let mut data = Compound::new();
    // The original threshold applies to the successful serialized pickup,
    // not collecting a cart item, and is strictly more than 200 blocks.
    let large_pickup = blocks.len() > 200;
    data.insert("blocks".into(), Tag::List(blocks));
    data.insert("NativeCart".into(), Tag::Compound(cart_data));
    data.insert("glue".into(), Tag::List(glue));
    data.insert("anchor".into(), Tag::List(vec![dbl(link.anchor.x), dbl(link.anchor.y), dbl(link.anchor.z)]));
    data.insert("axis".into(), Tag::Int(link.rail_axis as i32));
    data.insert("mode".into(), Tag::Int(link.mode as i32));
    data.insert("front".into(), Tag::Int(code_of_front(link.front) as i32));
    let key = mod_api::Identifier::parse(item_id).ok().and_then(|i| host.item_key(&i))?;
    let mut stack = mod_api::ItemStack::new(key, 1)?;
    let mut patch = Compound::new();
    let mut custom = Compound::new();
    custom.insert(DATA_KEY.into(), Tag::Compound(data));
    let custom = Tag::Compound(custom);
    if nbt_size(&custom) > PICKUP_LIMIT {
        create::status(host, player.uuid(), "contraption.minecart_contraption_too_big", vec![], Some("red"));
        return None;
    }
    patch.insert("minecraft:custom_data".into(), custom);
    if stack.apply_components(&patch).is_err() {
        return None;
    }
    let at = world.scene.pose(id).map_or(DVec3::ZERO, |p| p.to_world(link.anchor));
    // Отказ инвентаря оставляет постройку в мире. Если сущность уже
    // недоступна, транзакция откатывает выдачу, в том числе дроп переполнения.
    host.transaction(|h, _| {
        player.give_stack(h, stack).map_err(|_| ())?;
        cart.discard(h).then_some(()).ok_or(())
    }).ok()?;
    transport::revoke_cart_cargo(dim,id);
    // `OrientedContraptionEntity.stopRiding`: части на подшипниках встают блоками.
    let parts = crate::stabil::plan(world, id);
    remove_visuals(host, dim, world, id);
    world.scene.remove_body(id);
    crate::stabil::release(host, dim, world, level, parts, None);
    if large_pickup {
        crate::advancements::award(host, player, crate::advancements::Builtin::CartPickup);
    }
    Some(at)
}

/// True external inventories attached by MountedContraption: use the exact
/// primary cart and the still-intrinsic second support, never nearby carts.
pub(crate) fn cargo_bearers(host: &mut dyn ServerHost, level: LevelRef, dim: &str, w: &LevelWorld, body:u64)->Vec<u128> {
    let Some(link)=w.subs.get(&body).filter(|s|s.plot_ready).and_then(|s|s.cart.as_ref()) else{return vec![];};
    let secondary=link.secondary.as_ref()
        .filter(|s|coupling::intrinsic(host,dim,link.uuid,s.uuid)).map(|s|s.uuid);
    std::iter::once(link.uuid).chain(secondary)
        .filter(|id|cargo_cart(host,level,*id).is_some()).collect()
}
pub(crate) fn cargo_cart(host: &mut dyn ServerHost, level:LevelRef, id:u128)->Option<EntityRef> {
    let e=host.entity_by_uuid(mod_api::EntityUuid(id))?;
    (e.uuid(host)==Some(id) && e.level(host)==Some(level)
        && e.kind(host)?.id(host)=="minecraft:chest_minecart").then_some(e)
}

/// Вагонетка с телом по номеру сущности.
pub(crate) fn body_of_cart(st: &mut State, dim: &str, entity: u32) -> Option<u64> {
    st.world(dim).subs.iter().find(|(_, s)| s.cart.as_ref().is_some_and(|l| l.entity == Some(entity))).map(|(id, _)| *id)
}

/// Направление прямой, наклонной или изогнутой рельсы (`MinecartSim2020.getRailVec`).
fn rail_vector(s: &str) -> Option<DVec3> {
    let id = kinetics::block_of(s);
    if rail_type_of(id).is_none() && id != ASSEMBLER && id != controller::ID {
        return None;
    }
    match kinetics::prop(s, "shape")? {
        "north_south" | "ascending_north" | "ascending_south" => Some(DVec3::Z),
        "east_west" | "ascending_east" | "ascending_west" => Some(DVec3::X),
        "north_east" | "south_west" => Some((DVec3::X + DVec3::Z).normalize()),
        "north_west" | "south_east" => Some((DVec3::X - DVec3::Z).normalize()),
        _ => None,
    }
}

/// Предмет с постройкой ставится на рельс: вагонетка и постройка над ней.
pub(crate) struct CartItem;

#[mod_api::horizon_part]
impl mod_api::ItemPart for CartItem {
    /// `canFitInsideContainerItems` (`minecartContraptionInContainers`).
    fn can_fit_inside_container_items(&self, _: &dyn mod_api::LoopContext, e: &mut mod_api::CanFitInsideContainerItemsEvent<'_>) {
        e.fits = cfg::MINECART_CONTRAPTION_IN_CONTAINERS.get();
    }
    fn use_on(&self, host: mod_api::HostSide, e: &mut mod_api::UseOnEvent<'_>) -> Option<mod_api::InteractionResult> {
        let mod_api::HostSide::Server(host) = host else {
            let mod_api::HostSide::Client(c) = host else { return None };
            let s = c
                .local_player()
                .and_then(|p| p.entity().level(&*c))
                .and_then(|l| l.block_state(&*c, e.pos))
                .and_then(|b| c.block_state_string(b))?;
            return Some(if rail_vector(&s).is_some() { mod_api::InteractionResult::Success } else { mod_api::InteractionResult::Fail });
        };
        let player = host.player(e.player)?;
        let level = player.entity().level(&*host)?;
        let dim = level.dimension().id(&*host)?;
        let s = level.block_state(&*host, e.pos).and_then(|b| host.block_state_string(b))?;
        let Some(rail) = rail_vector(&s) else { return Some(InteractionResult::Fail) };
        let axis = if rail.x == 0.0 { 2 } else { 0 };
        let facing = player_facing(host, player);
        let rise = if kinetics::prop(&s, "shape").is_some_and(|shape| shape.starts_with("ascending_")) { 0.5 } else { 0.0 };
        match place(host, &dim, level, IVec3::from_array(e.pos), axis, facing, rise, e.stack, player, e.hand) {
            Ok(()) => Some(InteractionResult::Success),
            Err(why) => {
                create::tell_pub(host, e.player, &why);
                Some(mod_api::InteractionResult::Fail)
            }
        }
    }
}

/// merge_data() пропускает координаты и тип. Если данные уже те же,
/// Horizon возвращает Ok(false), в частности для пустых контейнеров.
fn same_block_data(actual: &mod_api::Compound, expected: &mod_api::Compound) -> bool {
    expected.iter().all(|(k, v)| matches!(k.to_string_lossy().as_ref(), "x" | "y" | "z" | "id") || actual.get(k) == Some(v))
}

/// Поставить постройку из предмета на рельс `pos` с осью `axis`.
/// `facing` — куда смотрит игрок, даже поперёк рельса: туда встанет перёд постройки
/// (`MinecartContraptionItem.addContraptionToMinecart`).
#[allow(clippy::too_many_arguments)]
fn place(host: &mut dyn ServerHost, dim: &str, level: LevelRef, pos: IVec3, axis: usize, facing: IVec3, rise: f64, stack: &mod_api::ItemStack, player: PlayerRef, hand: Hand) -> Result<(), String> {
    use mod_api::Tag;
    let kind = CART_ITEMS.iter().find(|(i, _)| *i == stack.item().id(&*host)).map_or("minecraft:minecart", |(_, k)| *k);
    let custom = stack.components().map(|c| c.as_nbt()).and_then(|n| match get(n, "minecraft:custom_data") {
        Some(Tag::Compound(c)) => Some(c.clone()),
        _ => None,
    });
    let Some(Tag::Compound(data)) = custom.as_ref().and_then(|c| get(c, DATA_KEY)).cloned() else {
        return Err("В предмете нет постройки".into());
    };
    let int = |k: &str| match get(&data, k) {
        Some(Tag::Int(v)) => *v,
        _ => 0,
    };
    let anchor = match get(&data, "anchor") {
        Some(Tag::List(l)) if l.len() == 3 => {
            let f = |t: &Tag| if let Tag::Double(b) = t { f64::from_bits(*b) } else { f64::NAN };
            let anchor = DVec3::new(f(&l[0]), f(&l[1]), f(&l[2]));
            if !anchor.is_finite() || anchor.abs().max_element() > MAX_ASSEMBLE as f64 {
                return Err("Повреждённый предмет".into());
            }
            anchor
        }
        _ => return Err("Повреждённый предмет".into()),
    };
    // Перёд постройки в её осях: из предмета, у старых предметов — плюс оси рельса сборки.
    let front = match get(&data, "front") {
        Some(Tag::Int(c)) => front_of_code(*c as usize),
        _ => kinetics::unit(if int("axis") == 2 { 2 } else { 0 }),
    };
    // Четверть-обороты, которые ставят перёд туда, куда смотрит игрок.
    let turns: u8 = (0..4u8).find(|t| turn(front.as_dvec3(), *t).round().as_ivec3() == facing).unwrap_or(0);
    // На склоне поднимается вагонетка, но не локальная точка крепления.
    // Иначе каждая повторная установка на склон добавляет блок высоты.
    let base = pos.as_dvec3() + DVec3::new(0.5, 0.0625, 0.5);
    let at = base + DVec3::Y * rise;
    let cell_of = |local: IVec3| (turn(local.as_dvec3() + 0.5 - anchor, turns) + base - 0.5).round().as_ivec3();
    let mut plan: Vec<(IVec3, BlockState, Option<mod_api::Compound>)> = Vec::new();
    let mut taken = HashSet::new();
    if let Some(Tag::List(list)) = get(&data, "blocks") {
        if list.len() > MAX_ASSEMBLE { return Err("Слишком большая постройка".into()) }
        for t in list {
            let Tag::Compound(c) = t else { return Err("Повреждённый предмет".into()) };
            let (Some(Tag::IntArray(p)), Some(Tag::String(s))) = (get(c, "p"), get(c, "s")) else { return Err("Повреждённый предмет".into()) };
            if p.len() != 3 || p.iter().any(|v| v.unsigned_abs() > MAX_ASSEMBLE as u32) {
                return Err("Повреждённый предмет".into());
            }
            let s = rotate_state_string(&s.to_string_lossy(), turns);
            let Some(state) = host.block_state_id(&s).filter(|state| movable(&*host, *state)) else {
                return Err("Блок из постройки недоступен".into());
            };
            let d = match get(c, "d") {
                Some(Tag::Compound(d)) => Some(d.clone()),
                _ => None,
            };
            let cell = cell_of(IVec3::new(p[0], p[1], p[2]));
            if !taken.insert(cell) {
                return Err("В постройке повторяется клетка".into());
            }
            plan.push((cell, state, d));
        }
    }
    if plan.is_empty() {
        return Err("В предмете нет постройки".into());
    }
    // Состояние мода может быть занято внутри тика. Проверяем до первого изменения мира.
    let Ok(mut st) = STATE.try_lock() else { return Err("Не вышло, попробуй ещё раз".into()) };
    if st.total_bodies() >= MAX_BODIES {
        return Err("Достигнут предел числа физических тел".into());
    }

    plan.sort_by_key(|(c, s, _)| (contraption::brittle_state(&*host, *s), c.y));
    let mut previous = Vec::with_capacity(plan.len());
    for (cell, _, _) in &plan {
        let Some(state) = level.block_state(&*host, arr_i(*cell)) else { return Err("Постройке не хватает места".into()) };
        if host.block_states().has_block_entity(state) == Some(true)
            || (!is_air(&block_id(&*host, state)) && !host.block_states().replaceable(state).unwrap_or(false)) {
            return Err("Постройке не хватает места".into());
        }
        previous.push((*cell, state));
    }
    let mut used = Vec::new();
    if let Some(Tag::List(list)) = get(&data, "glue") {
        for t in list {
            let Tag::IntArray(g) = t else { continue };
            if !matches!(g.len(), 6 | 7) || g.iter().any(|v| v.unsigned_abs() > MAX_ASSEMBLE as u32) {
                return Err("Повреждённый предмет".into());
            }
            let a = cell_of(IVec3::new(g[0], g[1], g[2]));
            let b = cell_of(IVec3::new(g[3], g[4], g[5]));
            used.push(GlueBox { honey: g.get(6) == Some(&1), ..GlueBox::new(a, b) });
        }
    }
    let native_cart=cargo::plan(&data,kind)?;
    let Some(eid) = host.summon(dim,kind,arr(at),native_cart.clone()) else {return Err("Вагонетка не появилась".into());};
    let Some(cart) = host.entity(eid) else {return Err("Вагонетка не появилась".into());};
    if !cargo::check(host,cart,kind,&native_cart) {
        let _=cart.discard(host);
        return Err("Груз вагонетки не принят игрой; предмет оставлен в руке".into());
    }
    let Some(uuid) = cart.uuid(host) else {
        let _ = cart.discard(host);
        return Err("Вагонетка не появилась".into());
    };
    let cells: Vec<IVec3> = plan.iter().map(|p| p.0).collect();
    let mode = int("mode").clamp(0, 2) as u8;
    let mut written = 0;
    let result = (|| {
        for (cell, state, _) in &plan {
            if level.set_block(host, arr_i(*cell), *state, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::KNOWN_SHAPE) != Ok(true) {
                return Err("Не удалось поставить блок постройки".into());
            }
            written += 1;
        }
        for (cell, _, data) in &plan {
            if let Some(data) = data {
                let Some(be) = host.block_entity(level, arr_i(*cell)) else { return Err("Не удалось восстановить блок-сущность постройки".into()) };
                match be.merge_data(host, data.clone()) {
                    Ok(true) => {}
                    Ok(false) if be.data(host).is_some_and(|actual| same_block_data(&actual, data)) => {}
                    _ => return Err("Не удалось восстановить данные постройки".into()),
                }
            }
        }
        consume_one(host, player, hand).map_err(|_| "Не удалось взять вагонетку из руки".to_owned())?;
        let result = attach(host, &mut st, dim, &cells, &used, cart, uuid, base, axis, mode, facing);
        if result.is_err() && !creative(host, Some(player)) {
            let _ = mod_api::LivingRef::new(player.entity()).set_hand_item(host, hand, Some(stack.clone()));
        }
        result
    })();
    if let Err(error) = result {
        let flags = BlockUpdateFlags::CLIENTS | BlockUpdateFlags::SUPPRESS_DROPS | BlockUpdateFlags::SKIP_BLOCK_ENTITY_SIDE_EFFECTS;
        for (cell, state) in previous.into_iter().take(written).rev() {
            let _ = level.set_block(host, arr_i(cell), state, flags);
        }
        let _ = cart.discard(host);
        return Err(error);
    }
    create::play_at_pub(host, dim, "create:contraption_assemble", at, 1.0, 1.0);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn second_support_tag_preserves_identity_axis_and_signed_local_point() {
        let s=Secondary{uuid:0xabc,local:DVec3::new(-2.5,-1.,0.5),axis:2};
        let t=Secondary::read(&s.tag()).unwrap();
        assert_eq!(s.uuid,t.uuid);
        assert_eq!(s.local,t.local);
        assert_eq!(s.axis,t.axis);
    }
    #[test]
    fn coupling_rotation_connects_both_mount_points_without_roll() {
        let local=DVec3::X*4.;
        let track=DVec3::new(0.,1.,3.8);
        let q=coupled_rotation(local,track).unwrap();
        assert!((q*local.normalize()).dot(track.normalize())>0.99999);
        assert!((q*DVec3::Y).y>0.9);
        assert!(coupled_rotation(local,DVec3::ZERO).is_none());
    }
    #[test]
    fn detector_rail_disassembles_occupied_carts() {
        let rail = "create:cart_assembler[rail_type=detector_rail,powered=false]";
        assert_eq!(action(rail, false), Action::AssembleAccelerate);
        assert_eq!(action(rail, true), Action::Disassemble);
    }

    #[test]
    fn controller_rail_respects_its_orientation() {
        let west = "create:cart_assembler[rail_type=controller_rail,powered=true,shape=east_west,backwards=false]";
        let south = "create:cart_assembler[rail_type=controller_rail,powered=true,shape=north_south,backwards=true]";
        assert_eq!(action(west, false), Action::AssembleAccelerateDirectional);
        assert_eq!(assembler_facing(west), IVec3::NEG_X);
        assert_eq!(assembler_facing(south), IVec3::Z);
        assert_eq!(action(&south.replace("powered=true", "powered=false"), true), Action::DisassembleBrake);
    }

    #[test]
    fn assembler_actions_follow_rail_and_signal() {
        for (rail, off, on) in [
            ("regular", Action::Disassemble, Action::Assemble),
            ("powered_rail", Action::DisassembleBrake, Action::AssembleAccelerate),
            ("activator_rail", Action::Pass, Action::Disassemble),
            ("controller_rail", Action::DisassembleBrake, Action::AssembleAccelerateDirectional),
        ] {
            for occupied in [false, true] {
                assert_eq!(action(&format!("{ASSEMBLER}[rail_type={rail},powered=false]"), occupied), off);
                assert_eq!(action(&format!("{ASSEMBLER}[rail_type={rail},powered=true]"), occupied), on);
            }
        }
    }

    #[test]
    fn wrench_rotates_clockwise_and_keeps_rail_and_mode() {
        let original = format!("{ASSEMBLER}[backwards=false,mode=rotation_locked,powered=true,rail_type=detector_rail,shape=north_south,waterlogged=true]");
        let mut state = original.clone();
        for facing in [IVec3::X, IVec3::Z, IVec3::NEG_X, IVec3::NEG_Z] {
            state = rotate_assembler(&state);
            assert_eq!(assembler_facing(&state), facing);
            assert_eq!(rail_item(&state), Some("minecraft:detector_rail"));
            assert!(!rail_takes(&state, "minecraft:detector_rail"));
            assert!(rail_takes(&state, "minecraft:rail"));
        }
        assert_eq!(state, original);
        assert_eq!(rail_block(&state).unwrap(), "minecraft:detector_rail[powered=false,shape=north_south,waterlogged=true]");
    }

    #[test]
    fn curved_and_sloping_tracks_accept_contraptions() {
        assert_eq!(rail_vector("minecraft:rail[shape=north_east]"), Some((DVec3::X + DVec3::Z).normalize()));
        assert_eq!(rail_vector("minecraft:rail[shape=south_east]"), Some((DVec3::X - DVec3::Z).normalize()));
        assert_eq!(rail_vector("minecraft:powered_rail[shape=ascending_north]"), Some(DVec3::Z));
        assert_eq!(rail_vector("minecraft:oak_stairs[shape=straight]"), None);
    }

    #[test]
    fn disassembly_aligns_to_assembler_around_cart_even_with_offset_load() {
        // Платформа с центром вращения над вторым блоком.
        let link = from_tags(&["pbcu10".into(), "pbca24_-15_8".into(), "pbcm2_0_0".into()]).unwrap();
        let tags = tags_of(&link);
        let link = from_tags(&tags).unwrap();
        assert_eq!(link.uuid, 16);
        assert_eq!(link.front, IVec3::X);
        assert_eq!(link.mode, 2);
        let pos = IVec3::new(-320, 80, 7);
        let mut scene = Scene::new();
        let blocks = [IVec3::ZERO, IVec3::X, IVec3::X * 2].map(|local| BlockSpec::full(local, Material::DEFAULT));
        let id = scene.add_body(&blocks, DVec3::ZERO, DQuat::IDENTITY, DVec3::ZERO, DVec3::ZERO).unwrap();
        for facing in SIDES {
            let (origin, q) = disassembly_pose(pos, &link, Some(facing), DQuat::from_rotation_y(0.77));
            assert!(scene.set_pose(id, origin, q));
            for (local, target, _) in scene.settle_targets(id).unwrap() {
                assert_eq!(target, pos + IVec3::Y + facing * (local.x - 1));
            }
        }
        // При разрушении вагонетки остаётся ближайшее направление к текущей позе.
        let (_, q) = disassembly_pose(pos, &link, None, DQuat::from_rotation_y(-1.4));
        assert_eq!((q * DVec3::X).round(), DVec3::Z);
    }

    #[test]
    fn unchanged_container_data_ignores_position_but_checks_contents() {
        use mod_api::{Compound, Tag};
        let mut data = Compound::new();
        data.insert("x".into(), Tag::Int(123));
        data.insert("Items".into(), Tag::List(vec![]));
        let mut other = data.clone();
        other.insert("x".into(), Tag::Int(321));
        assert!(same_block_data(&other, &data));
        other.insert("Items".into(), Tag::List(vec![Tag::Compound(Compound::new())]));
        assert!(!same_block_data(&other, &data));
    }

    #[test]
    fn only_rotate_paused_suspends_actors_during_turns() {
        let mut link = from_tags(&["pbcu10".into(), "pbca8_-15_8".into(), "pbcm1_0_0".into()]).unwrap();
        let width = rotation_width(link.anchor, &[IVec3::ZERO, IVec3::X * 3]);
        assert_eq!(width, 9.0);
        link.yaw = 0.0;
        update_orientation(&mut link, DVec3::NEG_Z, width);
        assert!((link.yaw.to_degrees() - 8.0).abs() < 1e-8);
        assert!(link.paused);
        link.yaw = 81.5_f64.to_radians();
        update_orientation(&mut link, DVec3::NEG_Z, width);
        assert!(!link.paused);
        assert!((link.yaw.to_degrees() - 90.0).abs() < 1e-8);
        link.mode = 0;
        update_orientation(&mut link, DVec3::X, width);
        assert!(!link.paused);
        let yaw = link.yaw;
        link.mode = 2;
        update_orientation(&mut link, DVec3::X, width);
        assert_eq!(link.yaw, yaw);
        assert!(!link.paused);
    }
}
