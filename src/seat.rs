//! Сиденья Create (`SeatBlock`, `SeatEntity`): 16 цветов, моб или игрок садится на
//! невидимую сущность-сиденье. Порт из Create (MIT, см. THIRD_PARTY_NOTICES.md).

use super::*;
use mod_api::{InteractionResult,Compound,Tag};
use std::sync::Mutex;

/// Сущность-сиденье. Своя сущность мода (`AllEntityTypes.SEAT`) в Horizon возить седока не
/// может: садить разрешено только на мобов, лодки, вагонетки и «общие сиденья» игры (стойка
/// для брони, маркер, дисплей). Поэтому сиденье — невидимая стойка-маркер с меткой.
pub(crate) const KIND: &str = "minecraft:armor_stand";
const MARK: &str = "create.seat";

/// Сущность — сиденье Create. Сервер узнаёт стойку по метке. Метки клиенту не приходят,
/// поэтому клиент (`client`) узнаёт её по месту: стойка в клетке сиденья на высоте
/// `sit_down` (выше 0.35 и ниже верха клетки).
fn is_seat_entity(host: &dyn Host, e: EntityRef, client: bool) -> bool {
    if kind_of(host, e) != KIND {
        return false;
    }
    if !client {
        return e.tags(host).is_some_and(|t| t.iter().any(|s| s == MARK));
    }
    let (Some(p), Some(level)) = (e.position(host), e.level(host)) else { return false };
    let cell = IVec3::new(p[0].floor() as i32, p[1].floor() as i32, p[2].floor() as i32);
    let frac = p[1] - cell.y as f64;
    frac > SEAT_HEIGHT && is_seat(kinetics::block_of(&state_at(host, level, cell)))
}

/// `DyeColor` в порядке Create.
pub(crate) const COLORS: [&str; 16] = [
    "white", "orange", "magenta", "light_blue", "yellow", "lime", "pink", "gray", "light_gray", "cyan", "purple", "blue", "brown", "green", "red", "black",
];

pub(crate) fn is_seat(block: &str) -> bool {
    block.strip_prefix("create:").and_then(|b| b.strip_suffix("_seat")).is_some_and(|c| COLORS.contains(&c))
}

fn state_at(host: &dyn Host, level: LevelRef, p: IVec3) -> String {
    level.block_state(host, p.to_array()).and_then(|b| host.block_state_string(b)).unwrap_or_default()
}

fn kind_of(host: &dyn Host, e: EntityRef) -> String {
    e.kind(host).map(|k| k.id(host).to_string()).unwrap_or_default()
}

/// Сиденья (сущности) в клетке `pos` (`getEntitiesOfClass(SeatEntity, new AABB(pos))`).
pub(crate) fn seats_at(host: &dyn Host, level: LevelRef, pos: IVec3) -> Vec<EntityRef> {
    seats_in(host, level, pos, false)
}

/// `seats_at` на стороне `client`.
pub(crate) fn seats_in(host: &dyn Host, level: LevelRef, pos: IVec3, client: bool) -> Vec<EntityRef> {
    let min = pos.as_dvec3().to_array();
    let max = (pos.as_dvec3() + 1.0).to_array();
    level.entities_in(host, min, max).unwrap_or_default().into_iter().filter(|e| is_seat_entity(host, *e, client)).collect()
}

/// `SeatBlock.isSeatOccupied`.
pub(crate) fn is_seat_occupied(host: &dyn Host, level: LevelRef, pos: IVec3) -> bool {
    !seats_at(host, level, pos).is_empty()
}

/// `SeatEntity.getCustomEntitySeatOffset` (по классу сущности).
pub(crate) fn custom_offset(kind: &str) -> f64 {
    match kind {
        "minecraft:slime" | "minecraft:magma_cube" => 0.0,
        "minecraft:parrot" => 1.0 / 12.0,
        "minecraft:skeleton" => 1.0 / 8.0,
        "minecraft:cat" => 1.0 / 12.0,
        "minecraft:wolf" => 1.0 / 16.0,
        "minecraft:frog" => 1.5 / 16.0,
        "minecraft:spider" | "minecraft:cave_spider" => 1.0 / 8.0,
        crate::pkgentity::KIND => 3.0 / 32.0,
        "minecraft:cod" => 1.0 / 8.0,
        "minecraft:tropical_fish" => 1.0 / 16.0,
        "minecraft:pufferfish" => 1.0 / 16.0,
        "minecraft:salmon" => 1.0 / 24.0,
        _ => 0.0,
    }
}

/// `SeatBlock.canBePickedUp` (враждебных — если разрешает `seatHostileMobs`).
fn can_be_picked_up(host: &dyn Host, e: EntityRef) -> bool {
    let kind = kind_of(host, e);
    if kind == "minecraft:shulker" || kind == "minecraft:player" {
        return false;
    }
    if host.entity_type_in_tag(&kind, "create:ignore_seat") {
        return false;
    }
    if !cfg::SEAT_HOSTILE_MOBS.get() && e.classification(host) == Some(mod_api::MobCategory::Monster) {
        return false;
    }
    host.living(e).is_some()
}

/// Высота `SeatEntity` (`sized(0.25f, 0.35f)`): точка седока у неё на этой высоте.
const SEAT_HEIGHT: f64 = 0.35;

/// `SeatBlock.sitDown`. `SeatEntity.positionRider` сажает седока на высоту сиденья плюс 1/16
/// (и поправку по виду). У стойки-маркера высота нулевая, поэтому выше на столько стоит она сама.
pub(crate) fn sit_down(host: &mut dyn ServerHost, dim: &str, pos: IVec3, entity: EntityRef) {
    let lift = SEAT_HEIGHT + 1.0 / 16.0 + custom_offset(&kind_of(&*host, entity));
    let at = [pos.x as f64 + 0.5, pos.y as f64 + lift, pos.z as f64 + 0.5];
    let mut nbt = mod_api::Compound::new();
    for key in ["Invisible", "Invulnerable", "NoGravity", "Marker", "Silent"] {
        nbt.insert(key.into(), mod_api::Tag::Byte(1));
    }
    nbt.insert("Tags".into(), mod_api::Tag::List(vec![mod_api::Tag::String(MARK.into())].into()));
    let Some(id) = host.summon(dim, KIND, at, nbt) else { return };
    let Some(seat) = host.entity(id) else { return };
    if !entity.start_riding(host, seat, true) {
        let _ = seat.discard(host);
        return;
    }
    remember(host.dimension(), id);
}

/// `SeatBlock.getLeashed`: моб на поводке игрока в 10 блоках, которого можно усадить.
pub(crate) fn leashed(host: &dyn ServerHost, player: mod_api::PlayerRef) -> Option<EntityRef> {
    let level = player.entity().level(host)?;
    let [[x0, y0, z0], [x1, y1, z1]] = player.entity().bounding_box(host)?;
    let me = player.entity().id();
    level.entities_in(host, [x0 - 10.0, y0 - 10.0, z0 - 10.0], [x1 + 10.0, y1 + 10.0, z1 + 10.0])?.into_iter().find(|e| {
        host.mob(*e).is_some() && matches!(e.leash_holder(host), Some(mod_api::LeashHolder::Entity(h)) if h.id() == me) && can_be_picked_up(host, *e)
    })
}

/// Красителем можно перекрасить сиденье: блок другого цвета.
fn dyed(state: &str, held: &str) -> Option<String> {
    let color = held.strip_prefix("minecraft:")?.strip_suffix("_dye")?;
    if !COLORS.contains(&color) || kinetics::block_of(state) == format!("create:{color}_seat") {
        return None;
    }
    let wet = state.contains("waterlogged=true");
    Some(format!("create:{color}_seat[waterlogged={wet}]"))
}

/// Клиент: клик по сиденью заберёт сервер (`SeatBlock.useItemOn` без Shift).
pub(crate) fn takes_click(state: &str, sneaking: bool) -> bool {
    is_seat(kinetics::block_of(state)) && !sneaking
}

/// `SeatBlock.useItemOn`.
fn use_on(host: &mut dyn ServerHost, player: u128, dim: &str, pos: IVec3, held: &str) -> Option<InteractionResult> {
    let p = host.player(player)?;
    if p.entity().is_shift_key_down(&*host).unwrap_or(false) {
        return None;
    }
    let level = level_of(&*host, dim)?;
    let state = state_at(&*host, level, pos);
    if !is_seat(kinetics::block_of(&state)) {
        return None;
    }
    if let Some(name) = dyed(&state, held) {
        if let Some(id) = host.block_state_id(&name) {
            let _ = level.set_block(host, pos.to_array(), id, mod_api::BlockUpdateFlags::CLIENTS | mod_api::BlockUpdateFlags::NEIGHBORS);
        }
        return Some(InteractionResult::Success);
    }
    if let Some(seat) = seats_at(&*host, level, pos).first().copied() {
        let passengers = seat.passengers(&*host).unwrap_or_default();
        if passengers.first().is_some_and(|e| kind_of(&*host, *e) == "minecraft:player") {
            return None;
        }
        let _ = seat.eject_passengers(host);
        let _ = p.entity().start_riding(host, seat, false);
        return Some(InteractionResult::Success);
    }
    let who = leashed(&*host, p).unwrap_or(p.entity());
    sit_down(host, dim, pos, who);
    Some(InteractionResult::Success)
}

struct SeatBlock;

#[mod_api::horizon_part]
impl mod_api::BlockPart for SeatBlock {
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<mod_api::BlockState>> {
        let c = e.context;
        let pos = IVec3::new(c.pos.x, c.pos.y, c.pos.z);
        let name = level.state_string(e.state)?;
        let wet = crate::fluids::placed_in_water(level, pos);
        level.block_state_id(&crate::plotsrv::with_prop(&name, "waterlogged", if wet { "true" } else { "false" })).map(Some)
    }

    fn use_item_on(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseItemOnEvent<'_>) -> Option<InteractionResult> {
        let held = e.click.stack.map(|s| s.item().id(&*host).to_string()).unwrap_or_default();
        let dim = e.click.dimension.key().id().to_owned();
        use_on(host, e.click.player, &dim, IVec3::from_array(e.click.pos), &held)
    }

    fn use_without_item(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        let dim = e.click.dimension.key().id().to_owned();
        use_on(host, e.click.player, &dim, IVec3::from_array(e.click.pos), "")
    }

    /// `SeatBlock.fallOn`: падение на сиденье считается вдвое короче.
    fn fall_on(&self, _level: &mut dyn mod_api::LevelRandomHost, e: &mut mod_api::FallOnEvent<'_>) {
        if e.damage > 0.0 {
            e.damage = (e.damage - (e.distance * 0.5) as f32).ceil().max(0.0);
        }
    }
}

/// Известные сиденья (стойки): своих тиков у стоек мод не слышит, поэтому `SeatEntity.tick`
/// каждый тик сервера идёт по этому списку. Новые попадают сюда при посадке, сохранённые в
/// мире — при обходе вокруг игроков.
/// Вместе с измерением: `host.entity` видит только то, что тикает сейчас.
static KNOWN: Mutex<Vec<(&'static str, u32)>> = Mutex::new(Vec::new());

fn remember(dim: &'static str, id: u32) {
    let mut k = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    if !k.contains(&(dim, id)) {
        k.push((dim, id));
    }
}

/// Обход: сиденья в пределах `SCAN` блоков от игроков, раз в 20 тиков.
const SCAN: f64 = 128.0;

fn discover(host: &dyn ServerHost, here: LevelRef) {
    if here.game_time(host).unwrap_or(0) % 20 != 0 {
        return;
    }
    for p in host.players().server_players() {
        let (Some(level), Some(at)) = (p.level(host), p.entity().position(host)) else { continue };
        if level != here {
            continue;
        }
        let min = [at[0] - SCAN, at[1] - SCAN, at[2] - SCAN];
        let max = [at[0] + SCAN, at[1] + SCAN, at[2] + SCAN];
        for e in level.entities_in(host, min, max).unwrap_or_default() {
            if is_seat_entity(host, e, false) {
                remember(host.dimension(), e.id());
            } else if let Some(uid)=marker_uid(host,e) && let Some(dim)=level.dimension().id(host) {
                remember_moving(&dim,uid,e.id());
            }
        }
    }
}

/// `SeatEntity.tick`: без седока или без блока сиденья — исчезнуть.
fn tick(host: &dyn Host, id: u32) {
    let Some(seat) = host.entity(id) else {
        KNOWN.lock().unwrap_or_else(|e| e.into_inner()).retain(|k| k.1 != id);
        return;
    };
    if !is_seat_entity(host, seat, false) {
        KNOWN.lock().unwrap_or_else(|e| e.into_inner()).retain(|k| k.1 != id);
        return;
    }
    {
        let Some(level) = seat.level(host) else { return };
        let Some(p) = seat.block_position(host) else { return };
        let present = is_seat(kinetics::block_of(&state_at(host, level, IVec3::from_array(p))));
        let vehicle = !seat.passengers(host).unwrap_or_default().is_empty();
        if vehicle && present {
            return;
        }
        PENDING.lock().unwrap_or_else(|e| e.into_inner()).push((host.dimension(), seat.id()));
    }
}

/// Сиденья, которые надо убрать после тика сущностей.
static PENDING: Mutex<Vec<(&'static str, u32)>> = Mutex::new(Vec::new());

/// Шаги по сиденьям (`updateEntityAfterFallOn`): кого усадить.
static STEPS: Mutex<Vec<(String, i32, [i32; 3])>> = Mutex::new(Vec::new());

/// Состояния блоков-сидений (хук шага глобальный: отсеять по состоянию без хоста).
static SEAT_STATES: Mutex<Vec<mod_api::BlockState>> = Mutex::new(Vec::new());

pub(crate) fn step_on(e: &mod_api::BlockStepOnEvent<'_>) {
    if e.kind == "minecraft:player" || e.kind == "minecraft:item" {
        return;
    }
    if !SEAT_STATES.lock().unwrap_or_else(|e| e.into_inner()).contains(&e.state) {
        return;
    }
    STEPS.lock().unwrap_or_else(|e| e.into_inner()).push((e.dimension.to_owned(), e.entity, e.position));
}

/// Тик сервера: убрать пустые сиденья, усадить мобов, ступивших на сиденье.
pub(crate) fn server_tick(host: &mut dyn ServerHost, here: LevelRef) {
    let dim_now = host.dimension();
    {
        let mut st = SEAT_STATES.lock().unwrap_or_else(|e| e.into_inner());
        if st.is_empty() {
            for c in COLORS {
                for w in ["false", "true"] {
                    if let Some(id) = host.block_state_id(&format!("create:{c}_seat[waterlogged={w}]")) {
                        st.push(id);
                    }
                }
            }
        }
    }
    discover(&*host, here);
    let known: Vec<u32> = KNOWN.lock().unwrap_or_else(|e| e.into_inner()).iter().filter(|k| k.0 == dim_now).map(|k| k.1).collect();
    for id in known {
        tick(&*host, id);
    }
    let gone: Vec<_> = PENDING.lock().unwrap_or_else(|e| e.into_inner()).extract_if(.., |g| g.0 == dim_now).collect();
    for (_, id) in gone {
        if let Some(e) = host.entity(id)
            && is_seat_entity(&*host, e, false)
        {
            let _ = e.discard(host);
        }
        KNOWN.lock().unwrap_or_else(|e| e.into_inner()).retain(|k| k.1 != id);
    }
    let steps: Vec<_> = STEPS.lock().unwrap_or_else(|e| e.into_inner()).extract_if(.., |s| s.0 == dim_now).collect();
    for (dim, id, at) in steps {
        let Some(e) = host.entity(id as u32) else { continue };
        let Some(level) = level_of(&*host, &dim) else { continue };
        let pos = IVec3::from_array(e.block_position(&*host).unwrap_or(at));
        if e.root_vehicle(&*host).is_some_and(|v| v.id() != e.id()) {
            continue;
        }
        if !can_be_picked_up(&*host, e) || is_seat_occupied(&*host, level, pos) {
            continue;
        }
        if !is_seat(kinetics::block_of(&state_at(&*host, level, pos))) {
            continue;
        }
        sit_down(host, &dim, pos, e);
    }
}

/// Сущность сидит на сиденье. Клиенту Horizon не сообщает, кто на ком едет (седоки и
/// транспорт там пусты), поэтому клиент ищет стойку-сиденье в той же точке, что и сущность.
pub(crate) fn on_seat(host: &dyn Host, e: EntityRef, client: bool) -> bool {
    if !client {
        return e.root_vehicle(host).is_some_and(|v| v.id() != e.id() && is_seat_entity(host, v, false));
    }
    if kind_of(host, e) == KIND {
        return false;
    }
    let (Some(p), Some(level)) = (e.position(host), e.level(host)) else { return false };
    let cell = IVec3::new(p[0].floor() as i32, p[1].floor() as i32, p[2].floor() as i32);
    seats_in(host, level, cell, true).into_iter().any(|s| same_spot(host, s, p))
}

/// Седок стоит ровно в точке сиденья (`positionRider` ставит его на `getX`/`getZ`).
fn same_spot(host: &dyn Host, seat: EntityRef, p: [f64; 3]) -> bool {
    seat.position(host).is_some_and(|q| (q[0] - p[0]).abs() < 0.05 && (q[2] - p[2]).abs() < 0.05)
}

/// Седоки сиденья. На клиенте — живые сущности в точке сиденья (см. `on_seat`).
pub(crate) fn riders(host: &dyn Host, seat: EntityRef, client: bool) -> Vec<EntityRef> {
    if !client {
        return seat.passengers(host).unwrap_or_default();
    }
    let (Some(p), Some(level)) = (seat.position(host), seat.level(host)) else { return Vec::new() };
    let min = [p[0] - 0.5, p[1] - 0.5, p[2] - 0.5];
    let max = [p[0] + 0.5, p[1] + 2.5, p[2] + 0.5];
    level
        .entities_in(host, min, max)
        .unwrap_or_default()
        .into_iter()
        .filter(|e| e.id() != seat.id() && !matches!(kind_of(host, *e).as_str(), KIND | "minecraft:item" | "minecraft:experience_orb"))
        .filter(|e| e.position(host).is_some_and(|q| same_spot(host, seat, q) && (q[1] - p[1]).abs() < 0.3))
        .collect()
}

pub(crate) fn register(r: &mut dyn mod_api::Registrar) {
    for c in COLORS {
        let key = r.block_key(&format!("create:{c}_seat"));
        r.block_part(key, SeatBlock);
    }
}


/// Мир закрыт: номера сущностей больше не действуют.
pub(crate) fn clear_server() {
    MOVING.lock().unwrap_or_else(|e|e.into_inner()).clear();
    KNOWN.lock().unwrap_or_else(|e| e.into_inner()).clear();
    PENDING.lock().unwrap_or_else(|e| e.into_inner()).clear();
    STEPS.lock().unwrap_or_else(|e| e.into_inner()).clear();
}

// Moving contraptions keep their real blocks in remote plots. A marker at
// the plot would seat the actor in the wrong place. Follow the visual UID
// (stable across body splits) and release riders when the seat disappears.
static MOVING: std::sync::LazyLock<Mutex<HashMap<(String,u64),u32>>> =
    std::sync::LazyLock::new(Default::default);

fn marker_uid(h:&dyn Host,e:EntityRef)->Option<u64> {
    if kind_of(h,e)!=KIND {return None;}
    e.tags(h)?.iter().find_map(|tag|tag.strip_prefix("pbseat_")?.parse().ok())
}

fn remember_moving(dim:&str,uid:u64,id:u32) {
    MOVING.lock().unwrap_or_else(|e|e.into_inner()).insert((dim.to_owned(),uid),id);
}

pub(super) fn body_click(h:&mut dyn ServerHost,dim:&str,w:&LevelWorld,body:u64,cell:IVec3,p:PlayerRef)->bool {
    let Some(sub)=w.subs.get(&body).filter(|s|s.train.is_none()) else{return false};
    let Some(v)=sub.visuals.iter().find(|v|v.local==cell) else{return false};
    if !is_seat(&block_id(h,v.state)) || p.entity().is_shift_key_down(h)!=Some(false) {return false;}
    let Some(pose)=w.scene.pose(body) else{return true};
    let key=(dim.to_owned(),v.uid);
    let old=MOVING.lock().unwrap_or_else(|e|e.into_inner()).get(&key).copied();
    if let Some(anchor)=old.and_then(|id|h.entity(id)).filter(|&a|marker_uid(h,a)==Some(v.uid)) {
        if !anchor.passengers(h).is_some_and(|v|v.is_empty()) {return true;}
        let _=anchor.discard(h);
    }
    let who=leashed(h,p).unwrap_or(p.entity());
    sit_moving(h,dim,v.uid,pose.to_world(cell.as_dvec3()+DVec3::new(0.5,0.,0.5)),who);
    true
}

/// Усадить `who` на сиденье `uid` движущейся постройки; `floor` — середина низа его клетки.
fn sit_moving(h:&mut dyn ServerHost,dim:&str,uid:u64,floor:DVec3,who:EntityRef) {
    let at=floor+DVec3::Y*(SEAT_HEIGHT+1./16.+custom_offset(&kind_of(h,who)));
    let mut data=Compound::new();
    for key in ["Invisible","Invulnerable","NoGravity","Marker","Silent"] {
        data.insert(key.into(),Tag::Byte(1));
    }
    data.insert("Tags".into(),Tag::List(vec![Tag::String(format!("pbseat_{uid}").as_str().into())]));
    if let Some(id)=h.summon(dim,KIND,at.to_array(),data)
        && let Some(anchor)=h.entity(id) {
        if who.start_riding(h,anchor,true) { remember_moving(dim,uid,id); }
        else { let _=anchor.discard(h); }
    }
}

/// Постройка собрана: седок сиденья из клетки `cell` мира едет с ней
/// (`Contraption.addPassengersToContraption`).
pub(super) fn board(h:&mut dyn ServerHost,dim:&str,level:LevelRef,uid:u64,cell:IVec3) {
    for old in seats_at(h,level,cell) {
        if let Some(who)=old.passengers(h).and_then(|p|p.first().copied()) {
            sit_moving(h,dim,uid,cell.as_dvec3()+DVec3::new(0.5,0.,0.5),who);
        }
        let _=old.discard(h);
    }
}

/// Постройка встала блоками: седок сиденья `uid` пересаживается на сиденье в клетке `cell`
/// (`Contraption.addPassengersToWorld`).
pub(super) fn leave(h:&mut dyn ServerHost,dim:&str,uid:u64,cell:IVec3) {
    let Some(id)=MOVING.lock().unwrap_or_else(|e|e.into_inner()).remove(&(dim.to_owned(),uid)) else {return};
    let Some(anchor)=h.entity(id).filter(|&a|marker_uid(h,a)==Some(uid)) else {return};
    if let Some(level)=level_of(h,dim)
        && is_seat(kinetics::block_of(&state_at(h,level,cell))) && !is_seat_occupied(h,level,cell)
        && let Some(who)=anchor.passengers(h).and_then(|p|p.first().copied()) {
        sit_down(h,dim,cell,who);
    }
    let _=anchor.discard(h);
}

/// Высота верха блока, с которым сиденью не ужиться: нижняя плита — половина, сплошной — 1.5
/// (`VecHelper.getCenterOf(pos).add(0, slab ? .5 : 1, 0)`).
fn blocked(h:&dyn Host,level:LevelRef,p:IVec3)->Option<f64> {
    let b=level.block_state(h,p.to_array())?;
    let s=h.block_state_string(b)?;
    if kinetics::block_of(&s).ends_with("_slab") && kinetics::prop(&s,"type")==Some("bottom") {return Some(1.0);}
    h.block_states().is_solid_render(b).unwrap_or(false).then_some(1.5)
}

pub(super) fn follow_bodies(h:&mut dyn ServerHost,dim:&str,level:LevelRef,w:&LevelWorld)->HashMap<u32,client::SeatMsg> {
    let mut bindings=HashMap::new();
    let anchors: Vec<_>=MOVING.lock().unwrap_or_else(|e|e.into_inner()).iter()
        .filter(|((d,_),_)|d==dim).map(|((_,uid),id)|(*uid,*id)).collect();
    for (uid,id) in anchors {
        let anchor=h.entity(id).filter(|&a|a.level(h)==Some(level)&&marker_uid(h,a)==Some(uid));
        if let Some(a)=anchor {
            let Some(passengers)=a.passengers(h) else{continue};
            if let Some(&who)=passengers.first()
                && let Some((body,v))=w.subs.iter().filter(|(_,s)|s.train.is_none()).find_map(|(&b,s)|
                    s.visuals.iter().find(|v|v.uid==uid&&is_seat(&block_id(h,v.state))).map(|v|(b,v)))
                && let Some(pose)=w.scene.pose(body) {
                let cell=v.local;
                // `SeatMovementBehaviour.visitNewPosition`: сиденье въехало в сплошной блок —
                // седок оказывается на нём.
                let here=pose.to_world(cell.as_dvec3()+0.5).floor().as_ivec3();
                if let Some(up)=blocked(h,level,here) {
                    let _=a.eject_passengers(h);
                    let _=a.discard(h);
                    let _=who.teleport_to(h,(here.as_dvec3()+DVec3::new(0.5,up,0.5)).to_array(),None);
                    MOVING.lock().unwrap_or_else(|e|e.into_inner()).remove(&(dim.to_owned(),uid));
                    continue;
                }
                let at=pose.to_world(cell.as_dvec3()+DVec3::new(0.5,SEAT_HEIGHT+1./16.+custom_offset(&kind_of(h,who)),0.5));
                if a.position(h).is_some_and(|p| DVec3::from_array(p).distance_squared(at)>1e-14) {
                    let _=a.teleport_to(h,at.to_array(),None);
                }
                bindings.insert(who.id(),client::SeatMsg {anchor:id as i64,body:body as i64,x:cell.x,y:cell.y,z:cell.z});
                continue;
            }
            let _=a.eject_passengers(h);
            let _=a.discard(h);
        }
        MOVING.lock().unwrap_or_else(|e|e.into_inner()).remove(&(dim.to_owned(),uid));
    }
    bindings
}
