//! Create 6.0.10 (MIT): TrackTargetingBlockItem, TrackTargetingBehaviour,
//! GlobalStation, StationBlock/Entity, StandardBogeyBlock/Renderer.
//! Mounted bogeys and assembly mode only: this does not invent rolling stock.
use super::*;
use curve_point::CurvePoint;
pub(crate) mod ui;
pub(crate) const ID: &str = "create:track_station";
pub(super) const SMALL: &str = "create:small_bogey";
pub(super) const LARGE: &str = "create:large_bogey";
const CASING: &str = "create:railway_casing";
pub(crate) const SELECT: &str = "create:track_targeting_item_selected_pos";
pub(crate) const DIRECTION: &str = "create:track_targeting_item_selected_direction";
pub const EDIT: u8 = crate::createui::UI_TRAIN_STATION;
fn pos(t: Option<&Tag>) -> Option<IVec3> {
    let Tag::IntArray(v) = t? else { return None };
    Some(IVec3::from_array(v.as_slice().try_into().ok()?))
}
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Stop {
    pub(super) target: IVec3,
    pub(super) front: bool,
    pub(super) curve: Option<CurvePoint>,
    pub(super) id: u128,
    pub(super) name: String,
}
impl Stop {
    pub(super) fn read(p: IVec3, c: &Compound) -> Option<Self> {
        let off = pos(c.get(&"TargetTrack".into()))?;
        let target=p.checked_add(off)?;
        let curve=if let Some(t)=c.get(&curve_point::NBT.into()) {
            let Tag::Compound(t)=t else{return None;};
            Some(CurvePoint::read(t,target)?)
        } else {None};
        if off.as_dvec3().length_squared()>=range(curve).powi(2){return None;}
        let front = matches!(c.get(&"TargetDirection".into()), Some(Tag::Byte(1)));
        let id = crate::stocklink::uuid_from(c.get(&"StationId".into()))?;
        let name = match c.get(&"Name".into()) {
            Some(Tag::String(s)) => s.to_string_lossy().chars().take(25).collect(),
            _ => "Track Station".into(),
        };
        Some(Self {
            target,
            front,
            curve,
            id,
            name,
        })
    }
    pub(super) fn nbt(&self, p: IVec3) -> Compound {
        let mut c = Compound::new();
        c.insert(
            "TargetTrack".into(),
            Tag::IntArray((self.target - p).to_array().to_vec()),
        );
        c.insert("TargetDirection".into(), Tag::Byte(self.front as i8));
        if let Some(curve)=self.curve {c.insert(curve_point::NBT.into(),Tag::Compound(curve.nbt(self.target)));}
        c.insert("StationId".into(), crate::stocklink::uuid_tag(self.id));
        c.insert("Name".into(), Tag::String(self.name.as_str().into()));
        c
    }
}
pub(super) fn read_stop(h: &dyn Host, l: LevelRef, p: IVec3) -> Option<Stop> {
    Stop::read(p, &h.block_entity(l, p.to_array())?.data(h)?)
}
pub(crate) fn display_name(h: &dyn Host, l: LevelRef, p: IVec3) -> Option<String> {
    read_stop(h,l,p).map(|stop|stop.name)
}
pub(super) fn write(h: &mut dyn ServerHost, l: LevelRef, p: IVec3, st: &Stop) -> bool {
    if !h
        .block_entity(l, p.to_array())
        .is_some_and(|e| e.merge_data(h, st.nbt(p)).is_ok())
    {
        return false;
    }
    h.block_entity_sync(p.to_array());
    network::dirty(h.dimension(), p.to_array());
    true
}
fn msg(h: &mut dyn ServerHost, p: PlayerRef, s: &str) {
    let _ = p.action_bar(h, super::track_feedback(s));
}
fn range(point:Option<CurvePoint>)->f64 {if point.is_some(){curve_point::range()}else{16.}}
pub(super) fn select(st:&ItemStack)->Option<(IVec3,bool,Option<CurvePoint>)> {
    let rail=pos(package::own(st,SELECT).as_ref())?;
    Some((rail,matches!(package::own(st,DIRECTION),Some(Tag::Byte(1))),CurvePoint::from_component(st,rail)))
}
fn hand(h:&mut dyn ServerHost,p:PlayerRef,hand:Hand,data:Option<(IVec3,bool,Option<CurvePoint>)>)->bool {
    held_selection::device(h,p,hand,ID,data)
}
pub(super) fn target_error(dim:&str,p:IVec3,sh:&str,front:bool,point:Option<CurvePoint>)->Option<&'static str>{
    if point.is_none() && axes(sh).len()>1 {return Some("track_target.no_junctions");}
    if !point.map_or_else(||network::location(dim,p,front).is_some(),|c|network::curve_position(dim,p,front,c).is_some()) {
        return Some("track_target.invalid");
    }
    if super::operations::target_conflicts_station(dim,p,point) || network::station_conflict(dim,p,point) || device_hint::adjacent_occupied(dim,p,point) {
        return Some("track_target.occupied");
    }
    None
}
struct StationItem;
#[mod_api::horizon_part]
impl ItemPart for StationItem {
    fn use_item(&self,mut host:HostSide,e:&mut mod_api::UseItemEvent<'_>)->Option<InteractionResult>{
        if let Some(done)=operations::use_on_visible_curve(host.reborrow(),e.player,e.hand,e.stack){return Some(done);}
        match host {
            HostSide::Client(h)=>{
                let p=h.local_player()?;
                if p.entity().is_shift_key_down(h)==Some(true) && select(e.stack).is_some(){return Some(InteractionResult::Success);}
                None
            }
            HostSide::Server(h)=>{
                let p=h.player(e.player)?;
                if p.may_build(h)!=Some(true){return None;}
                if p.entity().is_shift_key_down(h)==Some(true) && select(e.stack).is_some(){
                    if !hand(h,p,e.hand,None){return Some(InteractionResult::Fail);}msg(h,p,"track_target.clear");return Some(InteractionResult::Success);
                }
                None
            }
        }
    }
    fn use_on(&self, host: HostSide, e: &mut mod_api::UseOnEvent<'_>) -> Option<InteractionResult> {
        let clicked = IVec3::from_array(e.pos);
        let h = match host {
            HostSide::Server(h) => h,
            HostSide::Client(h) => {
                let p = h.local_player()?;
                let l = p.entity().level(h)?;
                let st = state_at(h, l, clicked);
                if p.entity().is_shift_key_down(h) == Some(true) && select(e.stack).is_some()
                    || block_of(&st) == super::ID
                {
                    return Some(InteractionResult::Success);
                }
                let Some((a, _, curve)) = select(e.stack) else {
                    return Some(InteractionResult::Fail);
                };
                let replace = h.block_states().replaceable(l.block_state(h, e.pos)?)?;
                let dest = if replace {
                    clicked
                } else {
                    clicked + IVec3::from_array(e.face)
                };
                return (a.as_dvec3().distance_squared(dest.as_dvec3()) >= range(curve).powi(2))
                    .then_some(InteractionResult::Fail);
            }
        };
        let p = h.player(e.player)?;
        let l = p.entity().level(h)?;
        let dim = h.dimension();
        let slot = e.hand;
        let st = state_at(h, l, clicked);
        let old = select(e.stack);
        if p.entity().is_shift_key_down(h) == Some(true) && old.is_some() {
            if !hand(h,p,slot,None){return Some(InteractionResult::Fail);}
            msg(h, p, "track_target.clear");
            noise(h, l, clicked, "create:controller_click", 1., 0.5);
            return Some(InteractionResult::Success);
        }
        if block_of(&st) == super::ID {
            let sh = shape(&st);
            let axis = axes(sh).first()?.as_dvec3();
            let front = DVec3::from_array(p.entity().view_vector(h)?)
                .dot(DVec3::new(axis.x, 0., axis.z))
                < 0.;
            if let Some(err) = target_error(dim, clicked, sh, front, None) {
                msg(h, p, err);
                noise(h, l, clicked, "create:deny", 0.5, 1.);
                return Some(InteractionResult::Fail);
            }
            if !hand(h,p,slot,Some((clicked,front,None))){return Some(InteractionResult::Fail);}
            msg(h, p, "track_target.set");
            noise(h, l, clicked, "create:controller_click", 1., 1.);
            return Some(InteractionResult::Success);
        }
        let Some((a, front, curve)) = old else {
            msg(h, p, "track_target.missing");
            return Some(InteractionResult::Fail);
        };
        let replace = h.block_states().replaceable(l.block_state(h, e.pos)?)?;
        let dest = if replace {
            clicked
        } else {
            clicked + IVec3::from_array(e.face)
        };
        if a.as_dvec3().distance_squared(dest.as_dvec3()) >= range(curve).powi(2) {
            msg(h, p, "track_target.too_far");
            return Some(InteractionResult::Fail);
        }
        let rt = state_at(h, l, a);
        if let Some(err) = target_error(dim, a, shape(&rt), front, curve) {
            msg(h, p, err);
            return Some(InteractionResult::Fail);
        }
        None // let vanilla perform protection checks, waterlogging, inventory & placement
    }
    fn on_block_placed_by(
        &self,
        h: &mut dyn ServerHost,
        e: &mut mod_api::OnBlockPlacedByEvent<'_>,
    ) {
        let Some((a, front, curve)) = select(e.stack) else {
            return;
        };
        let Some(p) = e.placer else { return };
        let Some(l) = p.entity().level(h) else { return };
        let bp = IVec3::from_array(e.pos);
        let stop = Stop {
            target: a,
            front,
            curve,
            id: crate::stocklink::random_uuid(),
            name: "Track Station".into(),
        };
        if !write(h, l, bp, &stop) {
            return;
        }
        // Flush a placement before another player can select the very same edge point.
        network::tick(h, l);
        for slot in [Hand::Main, Hand::Off] {
            if LivingRef::new(p.entity())
                .hand_item(h, slot)
                .is_some_and(|i| i.item().id(h) == ID && select(&i) == Some((a, front, curve)))
            {
                hand(h, p, slot, None);
                break;
            }
        }
        msg(h, p, "track_target.success");
    }
}
pub(super) fn direction(sh: &str, front: bool) -> Option<IVec3> {
    let [a] = axes(sh) else { return None };
    (a.length_squared() == 1).then_some(*a * if front { 1 } else { -1 })
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub(super) enum AssemblyRail {
    Straight,
    Curve,
    NonOrthogonal,
    Unavailable,
}
pub(super) fn assembly_rail(track: &str, curve: bool) -> AssemblyRail {
    if block_of(track) != super::ID { return AssemblyRail::Unavailable }
    if curve { return AssemblyRail::Curve }
    if direction(shape(track),true).is_some() { AssemblyRail::Straight } else { AssemblyRail::NonOrthogonal }
}
pub(super) struct Area {
    pub(super) start: IVec3,
    pub(super) dir: IVec3,
    pub(super) len: i32,
    pub(super) bogeys: Vec<i32>,
}
impl Area {
    fn valid(&self, i: i32) -> bool {
        i >= 0
            && i < self.len
            && ((i >= 3 && !self.bogeys.is_empty()) || i == 0)
            && self.bogeys.iter().all(|&j| (i - j).abs() > 2)
    }
    fn index(&self, p: IVec3) -> Option<i32> {
        let d = p - self.start;
        let n = d.dot(self.dir);
        (n >= 0 && n < self.len && d == self.dir * n).then_some(n)
    }
}
pub(super) fn area(h: &dyn Host, l: LevelRef, stop: &Stop) -> Option<Area> {
    if stop.curve.is_some(){return None;}
    let st = state_at(h, l, stop.target);
    if block_of(&st) != super::ID {
        return None;
    }
    let dir = direction(shape(&st), stop.front)?;
    let wet = prop(&st, "waterlogged");
    let start = stop.target + dir;
    let mut bogeys = vec![];
    let most = cfg::MAX_ASSEMBLY_LENGTH.get() - 1;
    let mut len = most;
    for i in 0..most {
        let q = start + dir * i;
        let s = state_at(h, l, q);
        if block_of(&s) != super::ID || shape(&s) != shape(&st) || prop(&s, "waterlogged") != wet {
            len = (i - 1).max(0);
            break;
        }
        if bogeys.len() < cfg::MAX_BOGEY_COUNT.get() as usize && matches!(block_of(&state_at(h, l, q + IVec3::Y)), SMALL | LARGE) {
            bogeys.push(i);
        }
    }
    Some(Area {
        start,
        dir,
        len,
        bogeys,
    })
}
pub(crate) fn track_click(
    h: &mut dyn ServerHost,
    click: &mod_api::BlockClick<'_>,
) -> Option<InteractionResult> {
    let player = h.player(click.player)?;
    if player.may_build(h) != Some(true) {
        return None;
    }
    let l = player.entity().level(h)?;
    let p = IVec3::from_array(click.pos);
    for (bp, stop) in network::stops(h.dimension(), p, cfg::MAX_ASSEMBLY_LENGTH.get() + 16) {
        let d = p - stop.target;
        if d.y != 0 || (d.x != 0 && d.z != 0) || d.abs().max_element() > cfg::MAX_ASSEMBLY_LENGTH.get() {
            continue;
        }
        if !l.is_loaded(h, bp.to_array())
            || prop(&state_at(h, l, bp), "assembling") != Some("true")
            || network::location(h.dimension(), stop.target, stop.front).is_none()
        {
            continue;
        }
        let Some(a) = area(h, l, &stop) else { continue };
        let Some(i) = a.index(p) else { continue };
        if !a.valid(i) {
            for n in -1..=1 {
                let q = p + a.dir * n + IVec3::Y;
                let old = state_at(h, l, q);
                let next = match block_of(&old) {
                    SMALL => LARGE,
                    LARGE => SMALL,
                    _ => continue,
                };
                if prop_write(h, l, q, &old.replacen(block_of(&old), next, 1)) {
                    noise(h, l, q, "create:wrench_rotate", 1., 1.);
                    return Some(InteractionResult::Success);
                }
            }
            // Create's TrackBlock lets every overlapping assembly area try
            // the click until one acts. An ineligible offset here is only a
            // rejection by this station, not by the next station.
            continue;
        }
        let liv = LivingRef::new(player.entity());
        let stack = liv.hand_item(h, click.hand);
        let creative = player.is_creative(h) == Some(true);
        if !creative && stack.as_ref().is_none_or(|s| s.item().id(h) != CASING) {
            msg(h, player, "train_assembly.requires_casing");
            return None;
        }
        let q = p + IVec3::Y;
        let before = l.block_state(h, q.to_array())?;
        if h.block_states().destroy_speed(before)? < 0. {
            return None;
        }
        let water = l
            .fluid_state(h, p.to_array())
            .is_some_and(|f| WATER.get() == Some(&f.fluid));
        let shape = if a.dir.x != 0 { "x" } else { "z" };
        let state = format!("{SMALL}[axis={shape},waterlogged={water}]");
        // Refuse first if this build cannot resolve the requested bogey state or pay;
        // do not erase the block above the track in either case.
        h.block_state_id(&state)?;
        if !creative {
            let original = stack.clone()?;
            if player.may_use_item_at(h, q.to_array(), mod_api::BlockFace::Up, &original)
                != Some(true)
            {
                return Some(InteractionResult::Fail);
            }
            let mut s = original.clone();
            let rem = s.count() - 1;
            if rem > 0 {
                s.set_count(rem).ok()?
            }
            if liv.set_hand_item(h, click.hand, (rem > 0).then_some(s)) != Ok(true) {
                return Some(InteractionResult::Fail);
            }
        }
        if !is_air(&block_id(h, before))
            && !matches!(
                l.destroy_block(h, q.to_array(), true, None, false),
                Ok(Some(_))
            )
            || !prop_write(h, l, q, &state)
        {
            if !creative {
                let _ = liv.set_hand_item(h, click.hand, stack);
            }
            return Some(InteractionResult::Fail);
        }
        msg(h, player, "train_assembly.bogey_created");
        noise(h, l, p, "minecraft:block.netherite_block.place", 1., 0.8);
        return Some(InteractionResult::Success);
    }
    None
}
struct Station;
#[mod_api::horizon_part]
impl BlockPart for Station {
    fn has_analog_output(&self, _: &dyn mod_api::LevelHost, e: &mut mod_api::HasAnalogOutputEvent) {
        e.output = true;
    }
    fn analog_output(&self, _: &dyn mod_api::LevelHost, e: &mut mod_api::AnalogOutputEvent) {
        e.output = if super::train::station_present(
            e.dimension.key().id(),
            IVec3::new(e.pos.x, e.pos.y, e.pos.z),
        ) {
            15
        } else {
            0
        };
    }

    fn state_for_placement(
        &self,
        l: &dyn mod_api::LevelHost,
        e: &mut mod_api::StateForPlacementEvent<'_>,
    ) -> Option<Option<BlockState>> {
        Some(l.state_with_property(
            e.state,
            "waterlogged",
            if WATER.get() == Some(&e.fluid.fluid) {
                "true"
            } else {
                "false"
            },
        ))
    }
    fn use_item_on(
        &self,
        h: &mut dyn ServerHost,
        e: &mut mod_api::UseItemOnEvent<'_>,
    ) -> Option<InteractionResult> {
        if let Some(r)=super::operations::schedule::station_click(h,e.click){return Some(r);}
        let p = h.player(e.click.player)?;
        if p.entity().is_shift_key_down(h) == Some(true)
            || e.click
                .stack
                .is_some_and(|s| s.item().id(h) == "create:wrench")
        {
            return None;
        }
        super::station_map::click(h, e.click).or(Some(InteractionResult::Success))
    }
    fn use_without_item(
        &self,
        h: &mut dyn ServerHost,
        e: &mut mod_api::UseWithoutItemEvent<'_>,
    ) -> Option<InteractionResult> {
        super::operations::schedule::station_click(h,e.click).or(Some(InteractionResult::Success))
    }
}
#[mod_api::horizon_part]
impl BlockEntityPart for Station {
    fn block_entity_client_ticks(
        &self,
        _: &dyn ClientHost,
        e: &mut mod_api::BlockEntityClientTicksEvent<'_>,
    ) {
        e.ticks = true;
    }
    fn block_entity_client_tick(
        &self,
        h: &mut dyn ClientHost,
        e: &mut mod_api::BlockEntityClientTickEvent<'_>,
    ) {
        let Some(l) = h.local_player().and_then(|p| p.entity().level(h)) else {
            return;
        };
        let p = IVec3::from_array(e.pos);
        if let Some(t) = l.game_time(h) {
            ui::refresh(h, p, &e.entity.nbt, t, &state_at(h, l, p));
        }
    }
    fn block_entity_submit(&self, h: &dyn ClientHost, e: &mut mod_api::BlockEntitySubmitEvent<'_>) {
        let Some(st) = h.block_state_string(e.state) else {
            return;
        };
        if let Some(s)=super::operations::schedule::shown_item(h,&e.entity.nbt) {
// `DepotRenderer.renderItemsOf`.
            e.draw.push(); e.draw.translate([0.5,15./16.,0.5]);
            let block = crate::beltinv::item_is_3d(h, &s.item().id(h), s.item());
            let at = crate::client::drawn_center(IVec3::from_array(e.pos));
            crate::beltinv::draw_stack(h, &mut *e.draw, &s, block, s.count(), 0, at, crate::beltinv::Surface::Depot(crate::beltinv::JavaRandom::new(0)));
            e.draw.pop();
        }
        if let Some(stop) = Stop::read(IVec3::from_array(e.pos), &e.entity.nbt) {
            ui::overlay(h, e, &stop, prop(&st, "assembling") == Some("true"));
        }
    }
    fn block_entity_render_bounding_box(
        &self,
        _: &dyn ClientHost,
        e: &mut mod_api::BlockEntityRenderBoundingBoxEvent<'_>,
    ) {
        *e.bounds = [-145., -17., -145., 145., 17., 145.];
    }
    fn block_entity_view_distance(
        &self,
        _: &dyn ClientHost,
        e: &mut mod_api::BlockEntityViewDistanceEvent<'_>,
    ) {
        e.distance = 192.;
    }

    fn block_entity_on_load(&self, h: HostSide, e: &mut mod_api::BlockEntityOnLoadEvent) {
        if let HostSide::Server(h) = h
            && let Some(p) = e.entity.position(h)
        {
            network::dirty(h.dimension(), p)
        }
    }
    fn block_entity_update_tag(
        &self,
        e: &mut mod_api::BlockEntityUpdateTagEvent<'_>,
    ) -> Option<Compound> {
        Some(e.entity.nbt.clone())
    }
}
pub(crate) fn edit(
    h: &mut dyn ServerHost,
    l: LevelRef,
    player: PlayerRef,
    p: IVec3,
    m: &createui::UiMsg,
) {
    let st = state_at(h, l, p);
    if block_of(&st) != ID || player.may_build(h) != Some(true) {
        return;
    }
    let Some(mut stop) = read_stop(h, l, p) else {
        return;
    };
    // Cancellation of an existing assembly flag must remain possible after
    // the targeted rail is removed. Other edits still require the real graph.
    if m.value != 2 && network::station_position(h.dimension(),stop.id).is_none() {
        return;
    }
    match m.value {
        6 if (0..=5).contains(&m.a) => {
            let Some(be)=h.block_entity(l,p.to_array())else{return};
            let mut c=Compound::new();c.insert("PbDoorControl".into(),Tag::Byte(m.a as i8));
            if be.merge_data(h,c).is_ok(){h.block_entity_sync(p.to_array());}
        }
        5 if crate::addons::loconautics::train::parked(h.dimension(), stop.id) => crate::addons::loconautics::train::request(h.dimension(), player, p, true),
        4 if !cfg::LOCO_CREATE_TRAINS.get() && crate::addons::loconautics::ADDON.on() => {}
        4 | 5 => super::train::station_request(h.dimension(), player, p, m.value == 5),
        // `AssembleSableTrainPacket`
        9 => crate::addons::loconautics::train::request(h.dimension(), player, p, false),
        // `StationEditPacket.dropSchedule`.
        7 => {
            let dim = h.dimension().to_owned();
            super::operations::schedule::station_drop(h, l, &dim, stop.id, player, p);
        }
        // `TrainEditPacket`: UUID поезда и имя.
        8 => {
            let Some((id, name)) = m.state.split_once('\u{1f}') else { return };
            let name: String = name.chars().filter(|c| !c.is_control()).take(35).collect();
            if let Ok(id) = u128::from_str_radix(id, 16) && !name.trim().is_empty() {
                super::train::rename(stop.id, id, &name);
                crate::addons::loconautics::train::rename(id, &name);
            }
        }
        1 | 2 => {
            super::train::clear_station_fault(h, l, p);
            if m.value == 1 && assembly_rail(&state_at(h,l,stop.target),stop.curve.is_some()) != AssemblyRail::Straight
            {
                return;
            }
            prop_write(
                h,
                l,
                p,
                &with_prop(
                    &st,
                    "assembling",
                    if m.value == 1 { "true" } else { "false" },
                ),
            );
        }
        3 => {
            let name = m
                .state
                .trim()
                .chars()
                .filter(|c| !c.is_control())
                .take(25)
                .collect::<String>();
            if !name.is_empty() {
                stop.name = name;
                write(h, l, p, &stop);
            }
        }
        _ => {}
    }
}
struct Bogey;
#[mod_api::horizon_part]
impl BlockPart for Bogey {}
#[mod_api::horizon_part]
impl BlockEntityPart for Bogey {
    fn block_entity_render_bounding_box(
        &self,
        _: &dyn ClientHost,
        e: &mut mod_api::BlockEntityRenderBoundingBoxEvent<'_>,
    ) {
        *e.bounds = [-1., -1., -1., 2., 2., 2.]
    }
    fn block_entity_submit(&self, h: &dyn ClientHost, e: &mut mod_api::BlockEntitySubmitEvent<'_>) {
        let Some(st) = h.block_state_string(e.state) else {
            return;
        };
        let draw = &mut *e.draw;
        draw.push();
        draw.translate([0.5; 3]);
        if prop(&st, "axis") == Some("x") {
            draw.rotate_about([0., 1., 0.], 90., [0.; 3]);
        }
        // BogeyBlockEntityRenderer delegates to the same BogeyStyle.render
        // after the static model origin has been centered and rotated.
        draw.translate([0., -super::train::visual::BOGEY_MODEL_DROP as f32, 0.]);
        let mut part = |id: &str, at: [f32; 3], rot: [f32; 3], deg: f32, shrink: bool| {
            draw.push();
            draw.translate(at);
            if deg != 0. {
                draw.rotate_about(rot, deg, [0.5; 3]);
            }
            if shrink {
                draw.scale([511. / 512.; 3]);
            }
            create::draw_model(draw, id, &[], None);
            draw.pop();
        };
        for z in [0., -1.] {
            part(
                "create:block/shaft",
                [-0.5, 0.25, z],
                [1., 0., 0.],
                90.,
                false,
            );
        }
        if block_of(&st) == SMALL {
            part(
                "create:block/track/bogey/bogey_frame",
                [0.; 3],
                [0.; 3],
                0.,
                true,
            );
            for side in [1., -1.] {
                part(
                    "create:block/track/bogey/bogey_wheel",
                    [0., 0.75, side],
                    [0.; 3],
                    0.,
                    false,
                )
            }
        } else {
            for z in [0.5, -1.5] {
                part(
                    "create:block/shaft",
                    [-0.5, 0.25, z],
                    [0., 0., 1.],
                    90.,
                    false,
                );
            }
            for (name, at, shrink) in [
                ("bogey_drive", [0.; 3], true),
                ("bogey_drive_belt", [0.; 3], true),
                ("bogey_drive_piston", [0.; 3], false),
                ("bogey_drive_wheel", [0., 1., 0.], false),
                ("bogey_drive_wheel_pin", [0., 1.25, 0.], false),
            ] {
                part(
                    &format!("create:block/track/bogey/{name}"),
                    at,
                    [0.; 3],
                    0.,
                    shrink,
                );
            }
        }
        draw.pop();
    }
}
pub(super) fn register(r: &mut dyn Registrar) {
    let st = r.block_entity_type(ID).blocks(&[ID]).build();
    let _ = r.block_entity_part(&st, Station);
    let i = r.item_key(ID);
    r.item_part(i, StationItem);
    let b = r
        .block_entity_type("create:bogey")
        .blocks(&[SMALL, LARGE])
        .build();
    let _ = r.block_entity_part(&b, Bogey);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn assembly_spacing_range_and_resize_zone_match_create() {
        let mut a = Area {
            start: IVec3::new(3, 5, 9),
            dir: IVec3::NEG_X,
            len: 12,
            bogeys: vec![],
        };
        assert!(a.valid(0));
        for i in 1..12 {
            assert!(!a.valid(i));
        }
        assert_eq!(a.index(IVec3::new(-8, 5, 9)), Some(11));
        assert_eq!(a.index(IVec3::new(-9, 5, 9)), None);
        assert_eq!(a.index(IVec3::new(2, 5, 10)), None);
        a.bogeys = vec![0, 5];
        assert!((0..=7).all(|i| !a.valid(i)));
        assert!(a.valid(8));
        assert!(!a.valid(12));
        assert_eq!(direction("xo", true), Some(IVec3::X));
        assert_eq!(direction("zo", false), Some(IVec3::NEG_Z));
        assert_eq!(direction("an", true), None);
        assert_eq!(direction("pd", true), None);
        assert_eq!(direction("cr_o", true), None);
    }
    #[test]
    fn curve_station_retains_relative_bezier_target_beyond_straight_range() {
        let p=IVec3::new(203,44,-719);
        let rail=p+IVec3::X*27;
        let point=CurvePoint{other:rail+IVec3::new(8,0,8),segment:16};
        let stop=Stop{target:rail,front:true,curve:Some(point),id:12345,name:"Curve".into()};
        assert_eq!(Stop::read(p,&stop.nbt(p)),Some(stop));
    }
    #[test]
    fn stop_read_save_relative_target_identity_and_name() {
        let p = IVec3::new(203, 44, -719);
        let s = Stop {
            target: p + IVec3::new(0, -2, -7),
            front: false,
            curve: None,
            id: 1234,
            name: "Киев".into(),
        };
        let mut n = s.nbt(p);
        assert_eq!(Stop::read(p, &n), Some(s));
        n.insert("TargetTrack".into(), Tag::IntArray(vec![16, 0, 0]));
        assert!(Stop::read(p, &n).is_none());
    }
}
