//! Connectors and wire spools (`AbstractConnectorBlock`, `IWireNode`, `WireSpool`, `WireNodeRenderer`).

use super::network;
use super::relay::{self, RELAY};
use crate::api::goggles::{AQUA, GRAY, Target, Tooltip, WHITE};
use crate::api::{State, opposite, vec_of};
use crate::cfg;
use crate::plotsrv::with_prop;
use glamx::{DVec3, IVec3};
use mod_api::{BlockEntityPart, BlockPart, BlockState, ClientHost, Compound, ENERGY, EnergyHandler, HostTransaction, InteractionResult, ItemStack, LevelRef, PlayerRef, Registrar, ServerHost, SoundSource, Tag, Transaction};
use rapier3d_f64::glamx;

const SMALL: &str = "createaddition:connector";
const LIGHT: &str = "createaddition:small_light_connector";
const LARGE: &str = "createaddition:large_connector";
const CONNECTORS: [&str; 3] = [SMALL, LIGHT, LARGE];
const SPOOL: &str = "createaddition:spool";
/// Data of a connector: its wires, what its network moved, and how long the lamp has had energy.
const NODES: &str = "nodes";
const USED: &str = "used";
/// The same for the side of a relay that gives.
const USED_OUT: &str = "used_out";
/// The mode for the block it was put on has been found.
const PLACED: &str = "placed";
const TIMER: &str = "tick_toggle_timer";

/// `WireType`: the spool it comes from, the wire it drops as, and its colour.
struct Kind {
    spool: &'static str,
    wire: &'static str,
    color: [f32; 3],
}

const KINDS: [Kind; 4] = [
    Kind { spool: "createaddition:copper_spool", wire: "createaddition:copper_wire", color: [78.0, 37.0, 30.0] },
    Kind { spool: "createaddition:gold_spool", wire: "createaddition:gold_wire", color: [98.0, 83.0, 29.0] },
    Kind { spool: "createaddition:electrum_spool", wire: "createaddition:electrum_wire", color: [88.0, 66.0, 37.0] },
    Kind { spool: "createaddition:festive_spool", wire: "createaddition:copper_wire", color: [26.0, 94.0, 12.0] },
];
const FESTIVE: i32 = 3;

fn kind(i: i32) -> &'static Kind {
    KINDS.get(i as usize).unwrap_or(&KINDS[0])
}

pub(super) fn is_node(block: &str) -> bool {
    CONNECTORS.contains(&block) || block == RELAY
}

fn slots(block: &str) -> i32 {
    match block {
        LARGE => 6,
        RELAY => 8,
        _ => 4,
    }
}

fn reach(block: &str) -> i32 {
    if block == LARGE { cfg::CRAFTS_LARGE_LENGTH } else { cfg::CRAFTS_SMALL_LENGTH }.get()
}

fn limits(block: &str) -> (i32, i32) {
    if block == LARGE { (cfg::CRAFTS_LARGE_IN.get(), cfg::CRAFTS_LARGE_OUT.get()) } else { (cfg::CRAFTS_SMALL_IN.get(), cfg::CRAFTS_SMALL_OUT.get()) }
}

/// Where a wire ends, from the middle of the block (`getNodeOffset`).
fn offset(state: &State<'_>, slot: i32) -> DVec3 {
    let out = match state.id() {
        RELAY => return relay::offset(state, slot > 3),
        SMALL => 3.0,
        LARGE => 1.0,
        _ => 5.5,
    };
    state.facing().map_or(DVec3::ZERO, |f| vec_of(f).as_dvec3() * (out / 16.0))
}

/// One end of a wire (`LocalNode`), saved as the original does: the other end relative to this block.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Wire {
    slot: i32,
    other: i32,
    kind: i32,
    to: IVec3,
}

fn num(c: &Compound, k: &str) -> Option<i32> {
    match c.get(&k.into()) {
        Some(Tag::Int(v)) => Some(*v),
        _ => None,
    }
}

fn wires(c: &Compound) -> Vec<Wire> {
    let Some(Tag::List(l)) = c.get(&NODES.into()) else { return Vec::new() };
    l.iter()
        .filter_map(|t| {
            let Tag::Compound(c) = t else { return None };
            Some(Wire { slot: num(c, "id")?, other: num(c, "other")?, kind: num(c, "type")?, to: IVec3::new(num(c, "x")?, num(c, "y")?, num(c, "z")?) })
        })
        .collect()
}

fn saved(wires: &[Wire]) -> Tag {
    let one = |w: &Wire| {
        let v = [("id", w.slot), ("other", w.other), ("type", w.kind), ("x", w.to.x), ("y", w.to.y), ("z", w.to.z)];
        Tag::Compound(v.into_iter().map(|(k, v)| (k.into(), Tag::Int(v))).collect())
    };
    Tag::List(wires.iter().map(one).collect())
}

/// What a network moved in the last tick, for the goggles.
pub(super) fn used(c: &Compound, out: bool) -> i32 {
    num(c, if out { USED_OUT } else { USED }).unwrap_or(0)
}

/// Tell the network about the wires of `pos`.
fn publish(dim: &str, pos: IVec3, state: &State<'_>, all: &[Wire]) {
    let to = |f: &dyn Fn(&&Wire) -> bool| all.iter().filter(f).map(|w| (pos + w.to, w.other)).collect();
    if state.id() == RELAY {
        network::put_relay(dim, pos, state.is("powered"), [to(&|w| w.slot < 4), to(&|w| w.slot > 3)]);
    } else {
        network::put(dim, pos, to(&|_| true));
    }
}

fn state_at(host: &dyn mod_api::Host, level: LevelRef, pos: IVec3) -> Option<String> {
    level.block_state(host, pos.to_array()).and_then(|b| host.block_state_string(b))
}

fn wires_at(host: &dyn ServerHost, level: LevelRef, pos: IVec3) -> Option<Vec<Wire>> {
    host.block_entity(level, pos.to_array())?.data(host).map(|c| wires(&c))
}

fn set_wires(host: &mut dyn ServerHost, level: LevelRef, dim: &str, pos: IVec3, all: &[Wire]) {
    let Some(be) = host.block_entity(level, pos.to_array()) else { return };
    let _ = be.merge_data(host, [(NODES.into(), saved(all))].into_iter().collect());
    host.block_entity_sync(pos.to_array());
    if let Some(s) = state_at(&*host, level, pos) {
        publish(dim, pos, &State::new(&s), all);
    }
}

fn stack(host: &dyn ServerHost, id: &str, count: u32) -> Option<ItemStack> {
    let key = mod_api::Identifier::parse(id).ok().and_then(|i| host.item_key(&i))?;
    ItemStack::new(key, count)
}

/// The dropped wire: four pieces for each one cut.
fn dropped(host: &dyn ServerHost, cut: &[Wire]) -> Vec<ItemStack> {
    cut.iter().filter_map(|w| stack(host, kind(w.kind).wire, 4)).collect()
}

fn drop_at(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, items: Vec<ItemStack>) {
    crate::processing::drop_all(host, level, pos, items);
}

fn snap(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3) {
    let pitch = 2.0 + crate::fx::rand() as f32 * 0.1;
    crate::sounds::play(host, level, "minecraft:block.chain.break", (pos.as_dvec3() + 0.5).to_array(), SoundSource::Blocks, 1.0, pitch);
}

/// Take off every wire of `pos`, both ends. Returns them.
fn cut_all(host: &mut dyn ServerHost, level: LevelRef, dim: &str, pos: IVec3) -> Vec<Wire> {
    let all = wires_at(&*host, level, pos).unwrap_or_default();
    for w in &all {
        let far = pos + w.to;
        if let Some(mut theirs) = wires_at(&*host, level, far) {
            theirs.retain(|t| far + t.to != pos);
            set_wires(host, level, dim, far, &theirs);
        }
    }
    if !all.is_empty() {
        set_wires(host, level, dim, pos, &[]);
    }
    all
}

/// The network as a block next to a connector sees it (`InterfaceEnergyHandler`).
struct Inlet {
    dim: String,
    pos: IVec3,
    mode: String,
    limits: (i32, i32),
}

impl Inlet {
    /// Remember the network before a change, should the transaction be called off.
    fn change(&self, host: &mut dyn ServerHost, f: impl FnOnce(&mut network::Net) -> i32) -> u32 {
        if !cfg::CRAFTS_PASSIVE_IO.get() {
            return 0;
        }
        crate::txundo::settle(host, &self.dim, self.pos.to_array());
        let (dim, pos) = (self.dim.clone(), self.pos);
        crate::txundo::record(host, &self.dim, pos.to_array(), || {
            let old = network::with(&dim, pos, |n| *n)?;
            Some(move || _ = network::with(&dim, pos, |n| *n = old))
        });
        network::with(&self.dim, self.pos, f).unwrap_or(0) as u32
    }
}

fn whole(v: u32) -> i32 {
    i32::try_from(v).unwrap_or(i32::MAX)
}

impl EnergyHandler for Inlet {
    fn amount(&self, host: &mut dyn ServerHost) -> u32 {
        crate::txundo::settle(host, &self.dim, self.pos.to_array());
        network::with(&self.dim, self.pos, |n| n.held).unwrap_or(0).min(self.limits.0.min(self.limits.1)).max(0) as u32
    }
    fn capacity(&self, _host: &mut dyn ServerHost) -> u32 {
        self.limits.0.min(self.limits.1).max(0) as u32
    }
    fn insert(&self, host: &mut dyn ServerHost, _tx: &Transaction, amount: u32) -> u32 {
        if self.mode != "pull" { 0 } else { self.change(host, |n| n.push(whole(amount).min(self.limits.0))) }
    }
    fn extract(&self, host: &mut dyn ServerHost, _tx: &Transaction, amount: u32) -> u32 {
        if self.mode != "push" { 0 } else { self.change(host, |n| n.pull(whole(amount).min(self.limits.1))) }
    }
}

pub(super) fn register(r: &mut dyn Registrar) {
    for id in CONNECTORS.into_iter().chain([RELAY]) {
        let ty = r.block_entity_type(id).blocks(&[id]).build();
        if let Err(e) = r.block_entity_part(&ty, Connector) {
            eprintln!("physblock: connector not registered: {e:?}");
        }
        crate::api::clicks::takes(id, |_, held| held == "minecraft:shears");
    }
    for id in CONNECTORS {
        let key = r.block_key(id);
        r.block_capability(&ENERGY, &key, |host, side, state, _be| {
            let dim = side.level.dimension().id(&*host)?.to_string();
            let s = host.block_state_string(state)?;
            let s = State::new(&s);
            // `ConnectorMode.isActive`: from any side; and only the side it sits on otherwise. The original
            // answers on every side, whatever the mode.
            Some(Box::new(Inlet { dim, pos: IVec3::from_array(side.pos), mode: s.get("mode").unwrap_or("none").to_owned(), limits: limits(s.id()) }) as Box<dyn EnergyHandler>)
        });
        // `onWrenched`: the next mode.
        crate::api::wrench::on_use(id, |host, u| {
            let next = match u.state.get("mode") {
                Some("none") => "pull",
                Some("pull") => "push",
                _ => "none",
            };
            let Some(s) = host.block_state_id(&with_prop(u.state.as_str(), "mode", next)) else { return false };
            let _ = u.level.set_block(host, u.pos, s, mod_api::BlockUpdateFlags::CLIENTS | mod_api::BlockUpdateFlags::NEIGHBORS);
            crate::sounds::play(host, u.level, "minecraft:block.bone_block.hit", (IVec3::from_array(u.pos).as_dvec3() + 0.5).to_array(), SoundSource::Blocks, 1.0, 1.0);
            true
        });
        crate::api::goggles::info(id, goggles);
    }
    for id in KINDS.iter().map(|k| k.spool).chain([SPOOL]) {
        let key = r.item_key(id);
        r.item_part(key, Spool);
    }
    crate::api::draw::load_model(SMALL_LIGHT);
}

fn goggles(host: &dyn ClientHost, t: &Target<'_>, tip: &mut Tooltip<'_>) {
    let tr = |k: &str| host.translate(&format!("createaddition.tooltip.{k}")).unwrap_or_default();
    tip.spans(0, vec![(tr("connector.info"), WHITE)]);
    tip.spans(0, vec![(tr("energy.mode"), GRAY)]);
    tip.spans(0, vec![(format!(" {}", tr(&format!("energy.{}", t.state.get("mode").unwrap_or("none")))), AQUA)]);
    tip.spans(0, vec![(tr("energy.usage"), GRAY)]);
    let used = t.data(host).and_then(|c| num(&c, USED)).unwrap_or(0);
    tip.spans(0, vec![(format!(" {}⚡/t", super::short(used)), AQUA)]);
}

struct Connector;

/// `ConnectorMode.test`: pull from what gives energy, push into what takes it.
fn first_mode(host: &mut dyn ServerHost, level: LevelRef, at: IVec3, side: mod_api::Direction) -> &'static str {
    match state_at(&*host, level, at).as_deref().map(crate::kinetics::block_of) {
        Some(super::power::ALTERNATOR | super::power::CREATIVE) => return "pull",
        Some(super::power::MOTOR) => return "push",
        Some(b) if is_node(b) => return "pull",
        _ => {}
    }
    let Some(cap) = level.capability(host, &ENERGY, at.to_array(), Some(side)).or_else(|| level.capability(host, &ENERGY, at.to_array(), None)) else { return "none" };
    // `canExtract` and `canReceive`: here only a try tells, and an empty store that takes none is one that gives.
    if super::trial(host, |h, tx| cap.extract(h, tx, 1)) > 0 {
        "pull"
    } else if super::trial(host, |h, tx| cap.insert(h, tx, 1)) > 0 || cap.amount(host) > 0 {
        "push"
    } else {
        "pull"
    }
}

/// `ConnectorVariant.test`
fn variant(on: &str, face: IVec3) -> &'static str {
    let s = State::new(on);
    let is = |p: &str| s.get(p) == Some("true");
    let flat = match s.id() {
        "create:metal_girder" => is("top") && face == IVec3::Y || is("bottom") && face == IVec3::NEG_Y || is("x") && face.x != 0 || is("z") && face.z != 0,
        "create:metal_girder_encased_shaft" => !(!is("top") && face == IVec3::Y || !is("bottom") && face == IVec3::NEG_Y),
        _ => true,
    };
    if flat { "default" } else { "girder" }
}

#[mod_api::horizon_part]
impl BlockPart for Connector {
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        if State::new(&level.state_string(e.state)?).id() == RELAY {
            return None;
        }
        let c = &e.context;
        let on = IVec3::new(c.pos.x, c.pos.y, c.pos.z) - vec_of(c.face);
        let on = level.block_state(on.to_array()).and_then(|b| level.state_string(b)).unwrap_or_default();
        let (axis, sign) = crate::kinetics::axis_sign(-vec_of(c.face));
        let s = with_prop(&level.state_string(e.state)?, "facing", crate::mech::facing_name(axis, sign));
        level.block_state_id(&with_prop(&s, "variant", variant(&on, vec_of(c.face)))).map(Some)
    }

    fn use_item_on(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseItemOnEvent<'_>) -> Option<InteractionResult> {
        if !e.click.stack.is_some_and(|s| s.item().id(&*host).to_string() == "minecraft:shears") {
            return None;
        }
        let player = host.player(e.click.player)?;
        let level = player.entity().level(&*host)?;
        let dim = level.dimension().id(&*host)?.to_string();
        let pos = IVec3::from_array(e.click.pos);
        let cut = cut_all(host, level, &dim, pos);
        if !cut.is_empty() {
            if !player.has_infinite_materials(&*host).unwrap_or(false) {
                let items = dropped(&*host, &cut);
                drop_at(host, level, pos, items);
            }
            snap(host, level, pos);
            let pitch = 1.0 + crate::fx::rand() as f32 * 0.1;
            crate::sounds::play(host, level, "minecraft:entity.sheep.shear", (pos.as_dvec3() + 0.5).to_array(), SoundSource::Blocks, 1.0, pitch);
        }
        Some(InteractionResult::Success)
    }

    fn on_destroyed_by_player(&self, host: &mut dyn ServerHost, e: &mut mod_api::OnDestroyedByPlayerEvent<'_>) -> Option<bool> {
        let player = host.player(e.player)?;
        let level = player.entity().level(&*host)?;
        let dim = level.dimension().id(&*host)?.to_string();
        let pos = IVec3::from_array(e.pos);
        let cut = cut_all(host, level, &dim, pos);
        if !cut.is_empty() {
            snap(host, level, pos);
            if !player.has_infinite_materials(&*host).unwrap_or(false) {
                let items = dropped(&*host, &cut);
                drop_at(host, level, pos, items);
            }
        }
        network::remove(&dim, pos);
        None
    }
}

#[mod_api::horizon_part]
impl BlockEntityPart for Connector {
    fn block_entity_ticks(&self, _host: &dyn mod_api::Host, e: &mut mod_api::BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut mod_api::BlockEntityTickEvent<'_>) {
        *e.reply = mod_api::BlockEntityTickReply::Unchanged;
        let dim = host.dimension().to_owned();
        let Some(level) = crate::level_of(&*host, &dim) else { return };
        let pos = IVec3::from_array(e.pos);
        let Some(text) = state_at(&*host, level, pos) else { return };
        let state = State::new(&text);
        if !is_node(state.id()) {
            return;
        }
        crate::txundo::settle(host, &dim, e.pos);
        if state.id() == RELAY && !relay::stays(host, level, &dim, pos, &text, !e.entity.nbt.contains_key(&PLACED.into())) {
            return;
        }
        let mut changed = false;
        if !e.entity.nbt.contains_key(&PLACED.into()) {
            e.entity.nbt.insert(PLACED.into(), Tag::Byte(1));
            changed = true;
            if let Some(f) = state.facing()
                && state.get("mode") == Some("none")
                && let mode @ ("push" | "pull") = first_mode(host, level, pos + vec_of(f), opposite(f))
                && let Some(s) = host.block_state_id(&with_prop(&text, "mode", mode))
            {
                let _ = level.set_block(host, e.pos, s, mod_api::BlockUpdateFlags::CLIENTS | mod_api::BlockUpdateFlags::NEIGHBORS);
            }
        }
        let mut all = wires(&e.entity.nbt);
        let turn = (level.game_time(&*host).unwrap_or(0) + i64::from(pos.x + pos.y + pos.z)).rem_euclid(10) == 0;
        if turn {
            // The other end is gone, or the two have moved too far apart (`SableUtil.breakWires`).
            let mut cut = Vec::new();
            let most = f64::from(reach(state.id()));
            all.retain(|w| {
                let far = pos + w.to;
                let Some(s) = state_at(&*host, level, far) else { return true };
                let theirs = is_node(crate::kinetics::block_of(&s)).then(|| wires_at(&*host, level, far)).flatten();
                let there = theirs.as_ref().is_some_and(|t| t.iter().any(|t| far + t.to == pos));
                let long = (crate::plot::in_area(pos.x, pos.z) || crate::plot::in_area(far.x, far.z)) && {
                    let most = most.min(f64::from(reach(crate::kinetics::block_of(&s))));
                    crate::plot::seen_center(pos).distance(crate::plot::seen_center(far)) > most + 1.0
                };
                if !is_node(crate::kinetics::block_of(&s)) {
                    network::remove(&dim, far);
                }
                if !there || long {
                    cut.push((*w, long && there));
                }
                there && !long
            });
            if !cut.is_empty() {
                changed = true;
                let lost: Vec<Wire> = cut.iter().map(|c| c.0).collect();
                let items = dropped(&*host, &lost);
                drop_at(host, level, pos, items);
                snap(host, level, pos);
                for (w, _) in cut.iter().filter(|c| c.1) {
                    let far = pos + w.to;
                    let mut theirs = wires_at(&*host, level, far).unwrap_or_default();
                    theirs.retain(|t| far + t.to != pos);
                    set_wires(host, level, &dim, far, &theirs);
                }
                e.entity.nbt.insert(NODES.into(), saved(&all));
            }
        }
        publish(&dim, pos, &state, &all);
        if state.id() == LIGHT {
            // Counted on the server only: nothing for the clients to know.
            if lamp(host, level, &dim, pos, &state, &mut e.entity.nbt) {
                *e.reply = mod_api::BlockEntityTickReply::Changed;
            }
        }
        if super::ADDON.on() {
            self.flow(host, level, &dim, pos, &state);
        }
        if turn {
            for (side, key) in [(0, USED), (1, USED_OUT)] {
                if let Some(used) = network::with_side(&dim, pos, side, |n| n.used)
                    && num(&e.entity.nbt, key) != Some(used)
                {
                    e.entity.nbt.insert(key.into(), Tag::Int(used));
                    changed = true;
                }
            }
        }
        if changed {
            host.block_entity_sync(e.pos);
            *e.reply = mod_api::BlockEntityTickReply::Changed;
        }
    }

    fn block_entity_update_tag(&self, e: &mut mod_api::BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        Some([NODES, USED, USED_OUT].into_iter().filter_map(|k| Some((k.into(), e.entity.nbt.get(&k.into())?.clone()))).collect())
    }

    fn block_entity_render_bounding_box(&self, host: &dyn ClientHost, e: &mut mod_api::BlockEntityRenderBoundingBoxEvent<'_>) {
        let _ = host;
        // Whatever hangs from it, seen from afar.
        for i in 0..3 {
            e.bounds[i] = e.bounds[i].min(-34.0);
            e.bounds[i + 3] = e.bounds[i + 3].max(35.0);
        }
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut mod_api::BlockEntitySubmitEvent<'_>) {
        let Some(text) = host.block_state_string(e.state) else { return };
        let pos = IVec3::from_array(e.pos);
        let Some(level) = host.local_player().and_then(|p| p.entity().level(host)) else { return };
        let state = State::new(&text);
        let from = |slot: i32| offset(&state, slot) + 0.5;
        for w in wires(&e.entity.nbt) {
            let far = pos + w.to;
            let there = state_at(host, level, far).filter(|s| is_node(crate::kinetics::block_of(s)));
            // Once for the two ends, unless the other one is not there to draw it.
            if there.is_some() && far.to_array() < pos.to_array() {
                continue;
            }
            let to = w.to.as_dvec3() + 0.5 + there.map_or(DVec3::ZERO, |s| offset(&State::new(&s), w.other));
            render(&mut *e.draw, from(w.slot), to, w.kind);
        }
        // The wire in the hand.
        let Some(p) = host.local_player() else { return };
        let Some((held, slot, kind)) = mod_api::LivingRef::new(p.entity()).hand_item(host, mod_api::Hand::Main).and_then(|s| marked(host, &s)) else { return };
        if held == pos
            && let Some(kind) = kind
            && let Some(at) = p.entity().position(host)
        {
            render(&mut *e.draw, from(slot), DVec3::from_array(at) - pos.as_dvec3() + 0.5, kind);
        }
    }
}

impl Connector {
    /// `networkTick`
    fn flow(&self, host: &mut dyn ServerHost, level: LevelRef, dim: &str, pos: IVec3, state: &State<'_>) {
        let (Some(mode @ ("push" | "pull")), Some(f)) = (state.get("mode"), state.facing()) else { return };
        let Some(cap) = level.capability(host, &ENERGY, (pos + vec_of(f)).to_array(), Some(opposite(f))) else { return };
        let (most_in, most_out) = limits(state.id());
        if mode == "push" {
            let want = super::trial(host, |h, tx| cap.insert(h, tx, most_out.max(0) as u32));
            let got = network::with(dim, pos, |n| {
                let want = n.demand(whole(want));
                n.pull(want)
            })
            .unwrap_or(0);
            super::commit(host, |h, tx| cap.insert(h, tx, got as u32));
        } else {
            let room = network::with(dim, pos, |n| n.takes(most_in)).unwrap_or(0);
            let got = super::commit(host, |h, tx| cap.extract(h, tx, room as u32));
            network::with(dim, pos, |n| n.push(whole(got)));
        }
    }
}

/// `SmallLightConnectorBlockEntity.specialTick`
fn lamp(host: &mut dyn ServerHost, level: LevelRef, dim: &str, pos: IVec3, state: &State<'_>, nbt: &mut Compound) -> bool {
    let wait = 10 + ((pos.x.wrapping_mul(31).wrapping_add(pos.y.wrapping_mul(45)).wrapping_add(pos.z.wrapping_mul(33))).wrapping_abs() % 7) * 3;
    let fed = network::with(dim, pos, |n| {
        n.demand(1);
        n.pull(cfg::CRAFTS_LIGHT_USE.get()) > 0
    })
    .unwrap_or(false);
    let old = num(nbt, TIMER).unwrap_or(0);
    let now = (old + if fed { 1 } else { -1 }).clamp(-wait, wait);
    let lit = state.is("powered");
    if (now == wait && !lit || now == -wait && lit)
        && let Some(s) = host.block_state_id(&with_prop(state.as_str(), "powered", if lit { "false" } else { "true" }))
    {
        let _ = level.set_block(host, pos.to_array(), s, mod_api::BlockUpdateFlags::CLIENTS | mod_api::BlockUpdateFlags::NEIGHBORS);
    }
    nbt.insert(TIMER.into(), Tag::Int(now));
    now != old
}

// ───────────────────────── spools ─────────────────────────

const CUSTOM: &str = "minecraft:custom_data";

/// The connector a spool was clicked on first, and the wire it would lay.
fn marked(host: &dyn mod_api::Host, s: &ItemStack) -> Option<(IVec3, i32, Option<i32>)> {
    let id = s.item().id(host).to_string();
    let kind = KINDS.iter().position(|k| k.spool == id).map(|i| i as i32);
    if kind.is_none() && id != SPOOL {
        return None;
    }
    let Some(Tag::Compound(c)) = crate::package::own(s, CUSTOM) else { return None };
    Some((IVec3::new(num(&c, "x")?, num(&c, "y")?, num(&c, "z")?), num(&c, "node")?, kind))
}

fn mark(s: &mut ItemStack, at: Option<(IVec3, i32)>) {
    match at {
        Some((p, slot)) => {
            let c: Compound = [("x", p.x), ("y", p.y), ("z", p.z), ("node", slot)].into_iter().map(|(k, v)| (k.into(), Tag::Int(v))).collect();
            let _ = s.apply_components(&[(CUSTOM.into(), Tag::Compound(c))].into_iter().collect());
        }
        None => {
            let fresh = ItemStack::new(s.item(), 1);
            if let Some(fresh) = fresh {
                s.copy_component_from(&fresh, CUSTOM);
            }
        }
    }
}

/// `WireConnectResult`: the end of its message, and whether that is red.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Answer(&'static str, bool);

const LINKED: Answer = Answer("linked", false);
const REMOVED: Answer = Answer("removed", false);
const CONNECT: Answer = Answer("connect", false);
const NONE: Answer = Answer("no_connection", true);

/// `IWireNode.connect`, before anything is changed.
fn may_link(a: (&str, IVec3, &[Wire], i32), b: (&str, IVec3, i32), distance: f64, kind: i32) -> Answer {
    if a.1 == b.1 {
        return Answer("invalid", true);
    }
    if a.3 < 0 || b.2 < 0 {
        return Answer("count", true);
    }
    if distance > f64::from(reach(a.0).min(reach(b.0))) {
        return Answer("long", true);
    }
    if a.2.iter().any(|w| a.1 + w.to == b.1) {
        return Answer("exists", true);
    }
    if a.0 == LARGE && b.0 == LARGE && matches!(kind, 0 | FESTIVE) {
        return Answer("requires_high_current", true);
    }
    LINKED
}

/// A free slot; a relay has four on each side, and the click chooses (`at`: in the block's own cell).
fn free(state: &State<'_>, all: &[Wire], at: DVec3) -> i32 {
    let mut of = 0..slots(state.id());
    if state.id() == RELAY {
        of = if relay::gives(state, at) { 4..8 } else { 0..4 };
    }
    of.into_iter().find(|i| all.iter().all(|w| w.slot != *i)).unwrap_or(-1)
}

struct Spool;

#[mod_api::horizon_part]
impl mod_api::ItemPart for Spool {
    fn use_on(&self, host: mod_api::HostSide, e: &mut mod_api::UseOnEvent<'_>) -> Option<InteractionResult> {
        let pos = IVec3::from_array(e.pos);
        match host {
            mod_api::HostSide::Server(h) => {
                let player = h.player(e.player)?;
                spool(h, player, e.hand, pos, DVec3::from_array(e.hit.point) - pos.as_dvec3())
            }
            mod_api::HostSide::Client(h) => {
                let level = h.local_player()?.entity().level(&*h)?;
                is_node(crate::kinetics::block_of(&state_at(&*h, level, pos)?)).then_some(InteractionResult::Consume)
            }
        }
    }
}

/// `WireSpool.useOn`
fn spool(host: &mut dyn ServerHost, player: PlayerRef, hand: mod_api::Hand, pos: IVec3, at: DVec3) -> Option<InteractionResult> {
    let level = player.entity().level(&*host)?;
    let text = state_at(&*host, level, pos)?;
    let block = crate::kinetics::block_of(&text);
    if !is_node(block) {
        return None;
    }
    let dim = level.dimension().id(&*host)?.to_string();
    let living = mod_api::LivingRef::new(player.entity());
    let mut held = living.hand_item(&*host, hand)?;
    let id = held.item().id(&*host).to_string();
    let laying = KINDS.iter().position(|k| k.spool == id).map(|i| i as i32);
    let here = wires_at(&*host, level, pos).unwrap_or_default();
    // `getLink`, `getConnect`: a relay also says which side it was.
    let side = if block != RELAY {
        ""
    } else if relay::gives(&State::new(&text), at) {
        "_out"
    } else {
        "_in"
    };
    let say = |host: &mut dyn ServerHost, a: Answer| {
        let side = if a == LINKED || a == CONNECT { side } else { "" };
        let mut style = mod_api::text::TextStyle::default();
        if a.1 {
            style.color = Some("red".into());
        }
        let _ = player.action_bar(host, mod_api::Text::translate(format!("statusbar.createaddition.wire.{}{side}", a.0), Vec::new()).with_style(style));
    };
    let ring = |host: &mut dyn ServerHost, id: &str, volume: f32, pitch: f32| crate::sounds::play(host, level, id, pos.as_dvec3().to_array(), SoundSource::Blocks, volume, pitch);
    const XYLOPHONE: &str = "minecraft:block.note_block.xylophone";
    const DIDGERIDOO: &str = "minecraft:block.note_block.didgeridoo";
    let Some((first, slot, _)) = marked(&*host, &held) else {
        if laying.is_none() && here.is_empty() {
            say(host, NONE);
            ring(host, DIDGERIDOO, 0.7, 1.0);
            return Some(InteractionResult::Consume);
        }
        let slot = free(&State::new(&text), &here, at);
        if slot < 0 {
            return None;
        }
        if laying.is_some() {
            say(host, CONNECT);
        }
        mark(&mut held, Some((pos, slot)));
        let _ = living.set_hand_item(host, hand, Some(held));
        return Some(InteractionResult::Consume);
    };
    let other = state_at(&*host, level, first).filter(|s| is_node(crate::kinetics::block_of(s)));
    let mut theirs = wires_at(&*host, level, first).unwrap_or_default();
    let mut ours = here;
    let cut = ours.iter().find(|w| pos + w.to == first).copied();
    let answer = match (&other, laying) {
        (None, _) => Answer("invalid", true),
        _ if first == pos => Answer("invalid", true),
        (Some(_), None) if cut.is_none() => NONE,
        (Some(_), None) => {
            ours.retain(|w| pos + w.to != first);
            theirs.retain(|w| first + w.to != pos);
            REMOVED
        }
        (Some(s), Some(kind)) => {
            let to = free(&State::new(&text), &ours, at);
            let distance = crate::plot::seen_center(first).distance(crate::plot::seen_center(pos));
            let a = may_link((crate::kinetics::block_of(s), first, &theirs, slot), (block, pos, to), distance, kind);
            if a == LINKED {
                theirs.retain(|w| w.slot != slot);
                theirs.push(Wire { slot, other: to, kind, to: pos - first });
                ours.push(Wire { slot: to, other: slot, kind, to: first - pos });
            }
            a
        }
    };
    if !answer.1 {
        set_wires(host, level, &dim, first, &theirs);
        set_wires(host, level, &dim, pos, &ours);
    }
    let (sound, pitch) = if answer == LINKED {
        (XYLOPHONE, 1.0)
    } else if answer == REMOVED {
        (XYLOPHONE, 0.5)
    } else {
        (DIDGERIDOO, 1.0)
    };
    ring(host, sound, 0.7, pitch);
    mark(&mut held, None);
    let mut give = None;
    if !answer.1 && !player.has_infinite_materials(&*host).unwrap_or(false) {
        give = stack(&*host, cut.filter(|_| answer == REMOVED).map_or(SPOOL, |w| kind(w.kind).spool), 1);
        let left = held.shrink(1);
        let _ = living.set_hand_item(host, hand, left);
    } else {
        let _ = living.set_hand_item(host, hand, Some(held));
    }
    if let Some(s) = give
        && player.give_stack(host, s.clone()).is_err()
    {
        drop_at(host, level, pos, vec![s]);
    }
    say(host, answer);
    Some(InteractionResult::Consume)
}

// ───────────────────────── what a wire looks like ─────────────────────────

const SMALL_LIGHT: &str = "createaddition:block/connector/small_light";
const STEPS: usize = 24;

/// Point `i` of a wire that goes by `d` over `length` blocks: it hangs like a lead, and sags in the middle.
fn hang(d: DVec3, length: f64, i: usize) -> DVec3 {
    let part = i as f64 / STEPS as f64;
    let curve = if d.y > 0.0 { d.y * part * part } else { d.y - d.y * (1.0 - part) * (1.0 - part) };
    let sag = (-part * std::f64::consts::PI).sin() * (0.5 * length / f64::from(cfg::CRAFTS_SMALL_LENGTH.get().max(1)));
    DVec3::new(d.x * part, curve + sag, d.z * part)
}

/// `WireNodeRenderer.wireRender`: two crossed strips, light and dark by turns. `near` and `far` are in the
/// block's own cell.
fn render(draw: &mut dyn mod_api::BlockEntityDrawContext, near: DVec3, far: DVec3, which: i32) {
    let d = near - far;
    let length = d.length();
    let flat = (d.x * d.x + d.z * d.z).sqrt();
    let side = if flat > 1e-6 { DVec3::new(d.z, 0.0, -d.x) / flat * 0.0125 } else { DVec3::X * 0.0125 };
    let upright = d.x.abs() + d.z.abs() < d.y.abs();
    // The two edges of a strip around a point.
    let strips: [(DVec3, DVec3); 2] = if upright {
        const C: f64 = 0.015;
        [(DVec3::new(-C, 0.0, -C), DVec3::new(C, 0.0, C)), (DVec3::new(-C, 0.0, C), DVec3::new(C, 0.0, -C))]
    } else {
        [(side, DVec3::Y * 0.025 - side), (side + DVec3::Y * 0.025, -side)]
    };
    let k = kind(which);
    for i in 0..STEPS {
        let (a, b) = (far + hang(d, length, i), far + hang(d, length, i + 1));
        let shade = if i % 2 == 0 { 0.7 } else { 1.0 };
        let c = k.color.map(|v| (v * shade) as u32);
        let tint = c[0] << 16 | c[1] << 8 | c[2];
        for (l, r) in strips {
            let at = |p: DVec3| [p.x as f32, p.y as f32, p.z as f32];
            let q = [at(a + l), at(a + r), at(b + r), at(b + l)];
            for q in [q, [q[3], q[2], q[1], q[0]]] {
                let _ = draw.quad("physblock:ponder/outline_white", q, [4.0, 4.0, 12.0, 12.0], tint);
            }
        }
    }
    if which == FESTIVE {
        for i in (3..STEPS).step_by(3) {
            let p = far + hang(d, length, i) - DVec3::Y * 0.03;
            draw.push();
            draw.translate([p.x as f32, p.y as f32, p.z as f32]);
            crate::api::draw::flat(draw, SMALL_LIGHT, [0xFFFF_0000, 0xFF00_FF00, 0xFF00_00FF][(i / 3) % 3]);
            draw.pop();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wires_are_saved_as_the_original_does() {
        let w = [Wire { slot: 0, other: 2, kind: 1, to: IVec3::new(3, -1, 0) }, Wire { slot: 3, other: 0, kind: 3, to: IVec3::NEG_Z }];
        let c: Compound = [(NODES.into(), saved(&w))].into_iter().collect();
        assert_eq!(wires(&c), w);
        let small = State::new(SMALL);
        assert_eq!(free(&small, &w, DVec3::ZERO), 1);
        let full: Vec<Wire> = (0..4).map(|slot| Wire { slot, ..w[0] }).collect();
        assert_eq!((free(&small, &full, DVec3::ZERO), free(&State::new(LARGE), &full, DVec3::ZERO)), (-1, 4));
    }

    #[test]
    fn a_wire_needs_reach_room_and_a_strong_enough_spool() {
        let (a, b) = (IVec3::ZERO, IVec3::X * 20);
        let link = |x: &str, y: &str, d: f64, kind: i32| may_link((x, a, &[], 0), (y, b, 0), d, kind).0;
        assert_eq!(link(SMALL, SMALL, 16.0, 0), "linked");
        assert_eq!(link(SMALL, LARGE, 20.0, 1), "long");
        assert_eq!(link(LARGE, LARGE, 20.0, 0), "requires_high_current");
        assert_eq!(link(LARGE, LARGE, 32.0, 2), "linked");
        assert_eq!(may_link((SMALL, a, &[], 0), (SMALL, b, -1), 1.0, 0).0, "count");
        let there = [Wire { slot: 0, other: 0, kind: 0, to: b }];
        assert_eq!(may_link((SMALL, a, &there, 1), (SMALL, b, 0), 1.0, 0).0, "exists");
    }

    #[test]
    fn a_wire_sags_between_its_ends() {
        let d = DVec3::new(16.0, 0.0, 0.0);
        assert_eq!(hang(d, 16.0, 0), DVec3::ZERO);
        assert!((hang(d, 16.0, STEPS) - d).length() < 1e-9);
        assert!((hang(d, 16.0, STEPS / 2).y + 0.5).abs() < 1e-9);
    }

    #[test]
    fn girders_have_flat_sides_for_connectors() {
        assert_eq!(variant("minecraft:stone", IVec3::Y), "default");
        assert_eq!(variant("create:metal_girder[bottom=false,top=false,x=true,z=false]", IVec3::X), "default");
        assert_eq!(variant("create:metal_girder[bottom=false,top=false,x=true,z=false]", IVec3::Z), "girder");
    }
}
