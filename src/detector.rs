//! Create 6.0.10 (MIT). SmartObserverBlock, SmartObserverBlockEntity, ThresholdSwitchBlock,
//! ThresholdSwitchBlockEntity, ThresholdSwitchObservable, DirectedDirectionalBlock,
//! FilteredDetectorFilterSlot, ValueBoxTransform.Sided, ConfigureThresholdSwitchPacket,
//! FilteringBehaviour и ValueBoxRenderer. Экран настроек находится в threshold_ui.rs.

use super::*;
use crate::{
    kinetics::{block_of, prop},
    transport::{facing_vec, horizontal_angle, state_at},
};
use mod_api::{
    BlockEntityPart, BlockEntityTickReply, BlockPart, Compound, FLUIDS, FluidResource, FluidStack, HostTransaction, ITEMS,
    InteractionResult, ItemResource, ItemStack, Tag,
};

pub(crate) const OBS: &str = "create:content_observer";
pub(crate) const SWITCH: &str = "create:stockpile_switch";
pub(crate) const FILTER: &str = "PbDetectorFilter";
const KEY: &str = "PbDetector";
const SIDES: [IVec3; 6] = [IVec3::Y, IVec3::NEG_Y, IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z];
pub(crate) fn target(s: &str) -> IVec3 {
    match prop(s, "target") {
        Some("floor") => IVec3::NEG_Y,
        Some("ceiling") => IVec3::Y,
        _ => facing_vec(s).unwrap_or(IVec3::NEG_Z),
    }
}

fn oriented(s: &str, d: IVec3, horizontal: IVec3) -> String {
    let s = plotsrv::with_prop(
        s,
        "target",
        match d.y {
            1 => "ceiling",
            -1 => "floor",
            _ => "wall",
        },
    );
    plotsrv::with_prop(&s, "facing", plotsrv::direction_name(if d.y == 0 { d } else { horizontal }))
}

pub(crate) fn rotate(s: &str, face: IVec3) -> String {
    let f = facing_vec(s).unwrap_or(IVec3::NEG_Z);
    if face.y != 0 {
        return plotsrv::with_prop(s, "facing", plotsrv::direction_name(f.cross(IVec3::Y)));
    }
    let d = target(s);
    let next = if d.dot(face) != 0 { d * face.element_sum() } else { d.cross(face) };
    oriented(s, next, f)
}

fn active(s: &str, side: IVec3) -> bool {
    let d = target(s);
    let bottom = block_of(s) == SWITCH;
    if side == d {
        return false;
    }
    if side == -d {
        return true;
    }
    if d.y == 0 {
        return side.y == 1 || bottom && side.y == -1;
    }
    let f = facing_vec(s).unwrap_or(IVec3::NEG_Z);
    if bottom { side.dot(f) == 0 } else { side == -d.y * f }
}
fn offset(side: IVec3) -> DVec3 {
    DVec3::splat(0.5) + side.as_dvec3() * (7.5 / 16.)
}

pub(crate) fn filter_box(s: &str, pos: IVec3, point: [f64; 3]) -> Option<(IVec3, [f64; 3])> {
    SIDES.into_iter().filter(|&d| active(s, d)).find_map(|d| {
        let at = pos.as_dvec3() + offset(d);
        (at.distance(DVec3::from_array(point)) < 0.25).then_some((d, at.to_array()))
    })
}

pub(crate) fn takes_click(s: &str, held: &str, shift: bool, pos: IVec3, point: [f64; 3]) -> bool {
    block_of(s) == SWITCH && held != "create:wrench" && (shift || filter_box(s, pos, point).is_none())
}

fn stack(host: &dyn Host, id: &str) -> Option<ItemStack> {
    ItemStack::new(host.item_key(&mod_api::Identifier::parse(id).ok()?)?, 1)
}

fn filtered(host: &dyn Host, nbt: &Compound) -> Option<ItemStack> {
    hatch::filter_in(host, nbt, FILTER)
}

/// Фильтр умного наблюдателя в `pos` (`FilteringBehaviour`).
pub(crate) fn observer_filter(host: &dyn Host, l: LevelRef, pos: IVec3) -> Option<ItemStack> {
    host.block_entity(l, pos.to_array()).and_then(|be| be.data(host)).and_then(|d| filtered(host, &d))
}

pub(crate) fn has_filter(host: &dyn ClientHost, pos: IVec3) -> bool {
    let Some(l) = host.local_player().and_then(|p| p.entity().level(host)) else { return false };
    host.block_entity(l, pos.to_array()).and_then(|be| be.data(host)).and_then(|d| filtered(host, &d)).is_some()
}

fn power(host: &mut dyn ServerHost, l: LevelRef, pos: IVec3, s: &str, on: bool) {
    if (prop(s, "powered") == Some("true")) == on {
        return;
    }
    let next = plotsrv::with_prop(s, "powered", if on { "true" } else { "false" });
    if let Some(id) = host.block_state_id(&next) {
        let _ = l.set_block(host, pos.to_array(), id, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS);
    }
}

/// Только завершённый перенос через шлюз вызывает импульс. Проверки вместимости сюда не попадают.
pub(crate) fn funnel_transfer(host: &mut dyn ServerHost, l: LevelRef, pos: IVec3, item: &ItemStack) {
    // Insertion via a different ticking block has already committed when
    // this notification runs. The funnel's own tick supplies its NBT itself.
    if crate::transport::is_funnel(block_of(&state_at(host, l, pos))) {
        crate::advancements::machine_event(&*host, l, pos.to_array(), crate::advancements::Builtin::Funnel);
    }
    for d in SIDES {
        let p = pos + d;
        let s = state_at(host, l, p);
        if block_of(&s) != OBS || target(&s) != -d {
            continue;
        }
        let Some(be) = host.block_entity(l, p.to_array()) else { continue };
        let filter = be.data(host).and_then(|c| filtered(host, &c));
        if !filters::test(host, l, filter.as_ref(), item) {
            continue;
        }
        let mut data = Compound::new();
        data.insert("PbTurnOff".into(), Tag::Int(4));
        let _ = be.merge_data(host, data);
        power(host, l, p, &s, true);
    }
}

fn observe(host: &mut dyn ServerHost, l: LevelRef, dim: &str, p: IVec3, filter: Option<&ItemStack>) -> i32 {
    let s = state_at(host, l, p);
    let b = block_of(&s);
    let matches = |h: &dyn ServerHost, x: &ItemStack| filters::test(h, l, filter, x);
    if filter.is_some() && b != "minecraft:air" && stack(host, b).is_some_and(|x| matches(host, &x)) {
        return 3;
    }
    let any = match b {
        "create:belt" => beltinv::centered(host, dim, l, p).iter().any(|x| matches(host, x)),
        logistics::DEPOT => logistics::depot_held(host, l, p).is_some_and(|x| matches(host, &x)),
        fluids::DRAIN => fluids::drain_item(dim, p).is_some_and(|x| matches(host, &x)),
        fluids::PIPE | fluids::PUMP => fluids::observed_flow(dim, p).iter().any(|f| filters::test_fluid(host, filter, f)),
        "create:chain_conveyor" => chainpkg::looping_items(dim, p).iter().any(|x| matches(host, x)),
        _ => {
            if let Some(cap) = l.capability(host, &ITEMS, p.to_array(), None) {
                let size = if b == ejector::EJECTOR { 1 } else { cap.size(host) };
                for i in 0..size {
                    let Some(r) = cap.resource(host, i) else { continue };
                    if cap.amount(host, i) == 0 || !matches(host, r.as_stack()) {
                        continue;
                    }
                    // Собственные обработчики могут хранить предметы вне транзакционных слотов.
                    if b.starts_with("create:") {
                        return 6;
                    }
                    let mut extracted = false;
                    let _ = host.transaction(|h, tx| {
                        extracted = cap.extract(h, tx, i, &r, 1) > 0;
                        Err::<(), ()>(())
                    });
                    if extracted {
                        return 6;
                    }
                }
            }
            tanks(host, l, dim, p, b).iter().any(|(x, _)| x.as_ref().is_some_and(|(id, n)| *n > 0 && filters::test_fluid(host, filter, id)))
        }
    };
    if any { 6 } else { 0 }
}

pub(crate) fn tanks(host: &mut dyn ServerHost, l: LevelRef, dim: &str, p: IVec3, b: &str) -> Vec<(Option<(String, u32)>, u32)> {
    let mut v = fluids::observed_tanks(host, l, dim, p, b);
    if !v.is_empty() {
        return v;
    }
    if let Some(cap) = l.capability(host, &FLUIDS, p.to_array(), None) {
        let probe = host.fluid_key("minecraft:water").map(|k| FluidResource::of(&FluidStack::new(k, 1)));
        for i in 0..cap.size(host) {
            let res = cap.resource(host, i);
            let size = res.as_ref().or(probe.as_ref()).map_or(0, |r| cap.capacity(host, i, r));
            let item = res.and_then(|r| r.fluid().key().map(|k| (k.id(host), cap.amount(host, i))));
            v.push((item, size));
        }
    }
    v
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub(crate) enum Kind {
    #[default]
    Unsupported,
    Items,
    Fluid,
    Pulley,
    /// `RopeWinchBlockEntity`: how much rope is out.
    Rope,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Reading {
    pub kind: Kind,
    pub min: i32,
    pub count: i32,
    pub max: i32,
}

impl Default for Reading {
    fn default() -> Self {
        Self { kind: Kind::Unsupported, min: -1, count: -1, max: -1 }
    }
}
fn measure(host: &mut dyn ServerHost, l: LevelRef, dim: &str, p: IVec3, filter: Option<&ItemStack>) -> Reading {
    let s = state_at(host, l, p);
    let b = block_of(&s);
    if matches!(b, bearing::PULLEY | bearing::ELEVATOR_PULLEY) {
        let min = l.height(host).map_or(-64, |v| v.0);
        let y = bearing::pulley_y(host, l, dim, p);
        return Reading { kind: Kind::Pulley, min, count: y, max: p.y };
    }
    if b == crate::rope::WINCH {
        return Reading { kind: Kind::Rope, min: 0, count: crate::rope::length_at(dim, p) as i32, max: crate::rope::max_range() as i32 };
    }
    let mut kind = Kind::Unsupported;
    let (mut count, mut max) = (0u32, 0u32);
    if !matches!(b, "create:stock_ticker" | "create:millstone" | "create:crushing_wheel_controller" | "create:mechanical_saw")
        && let Some(cap) = l.capability(host, &ITEMS, p.to_array(), None)
    {
        kind = Kind::Items;
        let probe = stack(host, "minecraft:stone").as_ref().map(ItemResource::of);
        for i in 0..cap.size(host) {
            let r = cap.resource(host, i);
            let limit = r.as_ref().map_or(64, |x| filters::max_stack(host, x.as_stack()));
            let size = r.as_ref().or(probe.as_ref()).map_or(limit, |x| cap.capacity(host, i, x).min(limit));
            if size == 0 {
                continue;
            }
            max = max.saturating_add(size);
            if r.as_ref().is_some_and(|x| filters::test(host, l, filter, x.as_stack())) {
                count = count.saturating_add(cap.amount(host, i));
            }
        }
    }
    for (tank, size) in tanks(host, l, dim, p, b) {
        if kind == Kind::Unsupported {
            kind = Kind::Fluid
        }
        max = max.saturating_add(size);
        if let Some((id, n)) = tank
            && size > 0
            && filters::test_fluid(host, filter, &id)
        {
            count = count.saturating_add(n)
        }
    }
    if kind == Kind::Unsupported {
        return Reading::default();
    }
    let max = max.min(i32::MAX as u32);
    Reading { kind, min: 0, count: count.min(max) as i32, max: max as i32 }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Switch {
    pub low: i32,
    pub high: i32,
    pub inverted: bool,
    pub stacks: bool,
    pub powered: bool,
    pub reading: Reading,
    latch: bool,
    delay: i32,
    refresh: i32,
}

fn int(c: &Compound, k: &str, d: i32) -> i32 {
    match c.get(&k.into()) {
        Some(Tag::Int(n)) => *n,
        _ => d,
    }
}

impl Switch {
    pub fn read(nbt: &Compound) -> Self {
        let empty = Compound::new();
        let c = match nbt.get(&KEY.into()) {
            Some(Tag::Compound(c)) => c,
            _ => &empty,
        };
        let kind = match int(c, "Type", 0) {
            1 => Kind::Items,
            2 => Kind::Fluid,
            3 => Kind::Pulley,
            4 => Kind::Rope,
            _ => Kind::Unsupported,
        };
        Self {
            low: int(c, "OffBelowAmount", 64),
            high: int(c, "OnAboveAmount", 128),
            inverted: int(c, "Inverted", 0) != 0,
            stacks: int(c, "InStacks", 0) != 0,
            powered: int(c, "PoweredAfterDelay", 0) != 0,
            latch: int(c, "Powered", 0) != 0,
            delay: int(c, "Delay", 0),
            refresh: int(c, "Refresh", 0),
            reading: Reading {
                kind,
                count: int(c, "CurrentAmount", -1),
                min: int(c, "CurrentMinAmount", -1),
                max: int(c, "CurrentMaxAmount", -1),
            },
        }
    }
    fn tag(self) -> Tag {
        let mut c = Compound::new();
        for (k, v) in [
            ("OffBelowAmount", self.low),
            ("OnAboveAmount", self.high),
            ("Inverted", self.inverted as i32),
            ("InStacks", self.stacks as i32),
            ("PoweredAfterDelay", self.powered as i32),
            ("Powered", self.latch as i32),
            ("Delay", self.delay),
            ("Refresh", self.refresh),
            ("Type", self.reading.kind as i32),
            ("CurrentAmount", self.reading.count),
            ("CurrentMinAmount", self.reading.min),
            ("CurrentMaxAmount", self.reading.max),
        ] {
            c.insert(k.into(), Tag::Int(v));
        }
        Tag::Compound(c)
    }
    fn sample(&mut self, r: Reading) {
        let old = self.latch;
        let lost = r.kind == Kind::Unsupported && self.reading.kind != Kind::Unsupported;
        self.reading = r;
        self.latch = if r.kind == Kind::Unsupported {
            false
        } else if old {
            r.count > self.low
        } else {
            r.count >= self.high
        };
        if (old != self.latch || lost) && self.delay == 0 {
            self.delay = 2
        }
        self.refresh = 10;
    }
    fn advance(&mut self) {
        if self.delay > 0 {
            self.delay -= 1;
            if self.delay == 0 {
                self.powered = self.inverted != self.latch
            }
        }
        self.refresh -= 1;
    }
    fn display(&self) -> i32 {
        let r = self.reading;
        if r.count <= 0 || r.max <= r.min { 0 } else { 1 + (((r.count - r.min) as f32 / (r.max - r.min) as f32) * 4.) as i32 }
    }
}

// LevelHost не даёт читать NBT при расчёте редстоуна. Кэшируем только включённые выходы.
static OUTPUT: LazyLock<Mutex<HashSet<(String, IVec3)>>> = LazyLock::new(|| Mutex::new(HashSet::new()));
pub(crate) fn clear_server() {
    OUTPUT.lock().unwrap_or_else(|e| e.into_inner()).clear()
}

fn publish(host: &mut dyn ServerHost, l: LevelRef, dim: &str, pos: IVec3, on: bool) {
    let key = (dim.to_owned(), pos);
    let changed = {
        let mut set = OUTPUT.lock().unwrap_or_else(|e| e.into_inner());
        if on { set.insert(key) } else { set.remove(&key) }
    };
    if changed && let Some(id) = l.block_state(host, pos.to_array()) {
        let _ = l.update_neighbors(host, pos.to_array(), id, mod_api::NeighbourUpdate::Neighbours);
    }
}

pub(crate) fn configure(host: &mut dyn ServerHost, l: LevelRef, dim: &str, pos: IVec3, m: &createui::UiMsg) {
    if block_of(&state_at(host, l, pos)) != SWITCH {
        return;
    }
    let Some(be) = host.block_entity(l, pos.to_array()) else { return };
    let Some(mut data) = be.data(host) else { return };
    let mut st = Switch::read(&data);
    if st.reading.kind != Kind::Unsupported && m.a >= st.reading.min && m.b <= st.reading.max && m.a < m.b {
        st.low = m.a;
        st.high = m.b;
        st.stacks = m.c != 0;
    }
    if st.inverted != (m.value != 0) {
        st.inverted = m.value != 0;
        st.powered = st.inverted != st.latch;
        publish(host, l, dim, pos, st.powered);
    }
    data.insert(KEY.into(), st.tag());
    let _ = be.merge_data(host, data);
    host.block_entity_sync(pos.to_array());
}

fn switch_tick(host: &mut dyn ServerHost, l: LevelRef, dim: &str, p: IVec3, s: &str, nbt: &mut Compound) -> bool {
    let mut st = Switch::read(nbt);
    let before = st;
    st.advance();
    if st.refresh <= 0 || nbt.remove(&"PbRescan".into()).is_some() {
        nbt.remove(&"PbRescan".into());
        let filter = filtered(host, nbt);
        st.sample(measure(host, l, dim, p + target(s), filter.as_ref()));
        let level = st.display().to_string();
        if prop(s, "level") != Some(&level) {
            create::set_state_pub(host, dim, p.to_array(), &plotsrv::with_prop(s, "level", &level));
        }
    }
    publish(host, l, dim, p, st.powered);
    // `updateCurrentLevel`: уровень или сигнал изменились — `DisplayLinkBlock.notifyGatherers`.
    if before.reading != st.reading || before.powered != st.powered {
        crate::displaylink::notify_gatherers(&*host, dim, l, p);
    }
    if before.reading != st.reading || before.powered != st.powered || !nbt.contains_key(&KEY.into()) {
        host.block_entity_sync(p.to_array());
    }
    nbt.insert(KEY.into(), st.tag());
    true
}

struct Detector;

#[mod_api::horizon_part]
impl BlockEntityPart for Detector {
    fn block_entity_ticks(&self, _: &dyn Host, e: &mut mod_api::BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }
    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut mod_api::BlockEntityTickEvent<'_>) {
        *e.reply = BlockEntityTickReply::Unchanged;
        let dim = host.dimension().to_owned();
        let Some(l) = level_of(host, &dim) else { return };
        let p = IVec3::from_array(e.pos);
        let s = state_at(host, l, p);
        let nbt = &mut e.entity.nbt;
        if block_of(&s) == SWITCH {
            if switch_tick(host, l, &dim, p, &s, nbt) {
                *e.reply = BlockEntityTickReply::Changed;
            }
        } else if block_of(&s) == OBS {
            let old = int(nbt, "PbTurnOff", 0);
            if old == 0 {
                power(host, l, p, &s, false)
            }
            let filter = filtered(host, nbt);
            let pulse = observe(host, l, &dim, p + target(&s), filter.as_ref());
            let next = if pulse > 0 {
                power(host, l, p, &s, true);
                pulse
            } else {
                (old - 1).max(0)
            };
            if next != old {
                nbt.insert("PbTurnOff".into(), Tag::Int(next));
                *e.reply = BlockEntityTickReply::Changed;
            }
        }
    }
    fn block_entity_update_tag(&self, e: &mut mod_api::BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let mut c = Compound::new();
        for k in [KEY, FILTER] {
            if let Some(v) = e.entity.nbt.get(&k.into()) {
                c.insert(k.into(), v.clone());
            }
        }
        Some(c)
    }
    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut mod_api::BlockEntitySubmitEvent<'_>) {
        let Some(s) = host.block_state_string(e.state) else { return };
        let Some(item) = filtered(host, &e.entity.nbt).filter(|_| crate::createui::filter_near(host, e.pos)) else { return };
        let id = item.item().id(host);
        let block = beltinv::item_is_3d(host, &id, item.item());
        let draw = &mut *e.draw;
        draw.still();
        for side in SIDES.into_iter().filter(|&d| active(&s, d)) {
            draw.push();
            draw.translate(offset(side).as_vec3().to_array());
            draw.rotate_about([0., 1., 0.], horizontal_angle(side) + 180., [0.; 3]);
            if side.y != 0 {
                draw.rotate_about([1., 0., 0.], 90. * side.y as f32, [0.; 3]);
            }
            if side.y == 1 {
                draw.rotate_about([0., 0., 1.], 180. - horizontal_angle(facing_vec(&s).unwrap_or_default()), [0.; 3]);
            }
            draw.scale([0.5 * ((if block { 1. } else { 0.5 }) + 1. / 64.); 3]);
            draw.translate([0., 0., (if block { 0. } else { -0.15 }) + transport::custom_z_offset(&id)]);
            draw.item(&item, mod_api::ItemDisplayContext::Fixed, None, 0);
            draw.pop();
        }
    }
}

fn clicked(host: &dyn ServerHost, c: &mod_api::BlockClick<'_>) -> Option<InteractionResult> {
    let p = IVec3::from_array(c.pos);
    let s = state_at(host, level_of(host, host.dimension())?, p);
    let id = c.stack.map(|x| x.item().id(host)).unwrap_or_default();
    takes_click(&s, &id, create::sneaking(host, c.player_entity_id), p, c.hit.point).then_some(InteractionResult::Success)
}

#[mod_api::horizon_part]
impl BlockPart for Detector {
    fn state_for_placement(&self, l: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        let c = e.context;
        let s = l.state_string(e.state)?;
        let look = packager::ordered_by_nearest(c.yaw, c.pitch)[0];
        let h = packager::ordered_by_nearest(c.yaw, 0.)[0];
        Some(l.block_state_id(&oriented(&s, if c.sneaking { look } else { -look }, h)))
    }
    fn is_signal_source(&self, l: &dyn mod_api::LevelHost, e: &mut mod_api::IsSignalSourceEvent) {
        if let Some(s) = l.state_string(e.state) {
            e.source = block_of(&s) == SWITCH || prop(&s, "powered") == Some("true");
        }
    }
    fn block_signal(&self, l: &dyn mod_api::LevelHost, e: &mut mod_api::BlockSignalEvent) {
        let Some(s) = l.state_string(e.state) else { return };
        e.signal = 0;
        if e.direct || create::direction_vec(e.face) == -target(&s) {
            return;
        }
        let on = if block_of(&s) == SWITCH {
            let key = (e.dimension.key().id().to_owned(), IVec3::new(e.pos.x, e.pos.y, e.pos.z));
            OUTPUT.lock().unwrap_or_else(|e| e.into_inner()).contains(&key)
        } else {
            prop(&s, "powered") == Some("true")
        };
        if on {
            e.signal = 15
        }
    }
    fn use_item_on(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseItemOnEvent<'_>) -> Option<InteractionResult> {
        clicked(host, e.click)
    }
    fn use_without_item(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        clicked(host, e.click)
    }
    fn on_destroyed_by_player(&self, host: &mut dyn ServerHost, e: &mut mod_api::OnDestroyedByPlayerEvent<'_>) -> Option<bool> {
        let l = host.player(e.player)?.entity().level(host)?;
        let p = IVec3::from_array(e.pos);
        OUTPUT.lock().unwrap_or_else(|e| e.into_inner()).remove(&(host.dimension().to_owned(), p));
        let f = filtered(host, &host.block_entity(l, e.pos)?.data(host)?)?;
        if filters::is_filter_item(host, &f) {
            let c = p.as_dvec3() + 0.5;
            let _ = l.spawn_item(host, c.x, c.y, c.z, f, 10);
        }
        None
    }
}

struct DetectorItem;
#[mod_api::horizon_part]
impl mod_api::ItemPart for DetectorItem {
    fn on_block_placed_by(&self, host: &mut dyn ServerHost, e: &mut mod_api::OnBlockPlacedByEvent<'_>) {
        let Some(player) = e.placer else { return };
        let Some([yaw, pitch]) = player.entity().rotation(host) else { return };
        let dim = host.dimension().to_owned();
        let Some(l) = level_of(host, &dim) else { return };
        let pos = IVec3::from_array(e.pos);
        let s = state_at(host, l, pos);
        let obs = block_of(&s) == OBS;
        let face = match e.face {
            mod_api::BlockFace::Up => IVec3::Y,
            mod_api::BlockFace::Down => IVec3::NEG_Y,
            mod_api::BlockFace::North => IVec3::NEG_Z,
            mod_api::BlockFace::South => IVec3::Z,
            mod_api::BlockFace::West => IVec3::NEG_X,
            _ => IVec3::X,
        };
        let rel = DVec3::from_array(e.click) - pos.as_dvec3();
        let replace = rel.min_element() > 0. && rel.max_element() < 1.;
        for d in packager::nearest_looking(yaw, pitch, face, replace) {
            let p = pos + d;
            let ns = state_at(host, l, p);
            let b = block_of(&ns);
            if obs
                && (matches!(b, "create:belt" | fluids::PIPE | fluids::PUMP | logistics::DEPOT | ejector::EJECTOR)
                    || fluids::is_pump_block(b)
                    || transport::is_funnel(b))
                || matches!(b, fluids::TANK | fluids::DRAIN | fluids::SPOUT | processing::BASIN)
                || l.capability(host, &ITEMS, p.to_array(), None).is_some()
                || l.capability(host, &FLUIDS, p.to_array(), None).is_some()
            {
                let next = oriented(&s, d, packager::ordered_by_nearest(yaw, 0.)[0]);
                if next != s {
                    create::set_state_pub(host, &dim, e.pos, &next);
                }
                break;
            }
        }
    }
}
pub(crate) fn register(r: &mut dyn Registrar) {
    for id in [OBS, SWITCH] {
        let ty = r.block_entity_type(id).blocks(&[id]).build();
        if let Err(err) = r.block_entity_part(&ty, Detector) {
            eprintln!("physblock: {id}: {err:?}");
        }
        let key = r.item_key(id);
        r.item_part(key, DetectorItem);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hysteresis() {
        let mut st = Switch::read(&Compound::new());
        let reading = |count| Reading { kind: Kind::Items, min: 0, max: 256, count };
        st.sample(reading(128));
        assert_eq!(st.display(), 3);
        assert!(!st.powered);
        st.advance();
        assert!(!st.powered);
        st.advance();
        assert!(st.powered);
        st.sample(reading(65));
        assert!(st.latch);
        st.sample(reading(64));
        assert!(!st.latch);
        assert!(st.powered);
        let mut saved = Compound::new();
        saved.insert(KEY.into(), st.tag());
        assert_eq!(Switch::read(&saved), st);
        st.advance();
        st.advance();
        assert!(!st.powered);
        st.sample(reading(256));
        assert_eq!(st.display(), 5);
        st.sample(Reading::default());
        assert_eq!(st.display(), 0);
        assert!(!st.latch);
    }
    #[test]
    fn slots_and_rotation() {
        for b in [OBS, SWITCH] {
            let s = format!("{b}[facing=north,target=wall]");
            for d in SIDES {
                let oriented = oriented(&s, d, IVec3::X);
                assert_eq!(target(&oriented), d);
                assert!(!active(&oriented, d));
                assert!(active(&oriented, -d));
                assert_eq!(SIDES.iter().filter(|&&v| active(&oriented, v)).count(), if b == OBS { 2 } else { 3 });
            }
            assert_eq!(target(&rotate(&s, IVec3::X)), IVec3::NEG_Y);
            assert_eq!(target(&rotate(&s, IVec3::NEG_X)), IVec3::Y);
        }
    }
}
