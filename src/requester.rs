//! Create (MIT): RedstoneRequesterBlock, RedstoneRequesterBlockEntity, RedstoneRequesterBlockItem,
//! AutoRequestData, StockCheckingBlockEntity, RedstoneRequesterConfigurationPacket,
//! RedstoneRequesterEffectPacket, PackageOrderRequestPacket и RedstoneRequesterMenu.
use super::*;
use crate::{
    kinetics::{block_of, prop},
    transport::state_at,
};
use mod_api::{BlockEntityPart, BlockEntityTickReply, BlockPart, Compound, Hand, InteractionResult, ItemStack, PlayerRef, Tag};
pub(crate) const ID: &str = "create:redstone_requester";
pub(crate) const AUTO: &str = "create:auto_request_data";
const KEY: &str = "PbRequester";
#[derive(Clone, Default)]
pub(crate) struct Config {
    pub stacks: Vec<(ItemStack, i32)>,
    pub address: String,
    pub partial: bool,
}
impl Config {
    pub fn read(host: &dyn Host, data: &Compound) -> Self {
        let Some(Tag::Compound(d)) = data.get(&KEY.into()) else { return Self::default() };
        let address = match d.get(&"EncodedAddress".into()) {
            Some(Tag::String(s)) => s.to_string_lossy(),
            _ => String::new(),
        };
        let stacks = match d.get(&"EncodedRequest".into()) {
            Some(Tag::Compound(order)) => repackager::order_from(host, order.get(&"ordered_stacks".into()))
                .into_iter()
                .take(9)
                .filter_map(|b| Some((b.stack?, b.count.max(1))))
                .collect(),
            _ => vec![],
        };
        Self { stacks, address, partial: matches!(d.get(&"AllowPartial".into()), Some(Tag::Byte(1))) }
    }
    fn tag(&self, host: &dyn Host) -> Compound {
        let mut c = Compound::new();
        c.insert("EncodedRequest".into(), stockticker::order_of(host, &self.stacks).context);
        c.insert("EncodedAddress".into(), Tag::String(self.address.as_str().into()));
        c.insert("AllowPartial".into(), Tag::Byte(self.partial as i8));
        c
    }
    pub fn save(&self, host: &mut dyn ServerHost, l: LevelRef, p: IVec3) {
        let Some(be) = host.block_entity(l, p.to_array()) else { return };
        let mut nbt = Compound::new();
        nbt.insert(KEY.into(), Tag::Compound(self.tag(host)));
        let _ = be.merge_data(host, nbt);
        host.block_entity_sync(p.to_array());
    }
}
pub(crate) fn programmable(id: &str) -> bool {
    id == ID || shop::cloth(id)
}

pub(crate) fn program(
    host: &mut dyn ServerHost,
    l: LevelRef,
    player: PlayerRef,
    p: IVec3,
    dim: &str,
    freq: u128,
    stacks: Vec<(ItemStack, i32)>,
    address: String,
) {
    let living = mod_api::LivingRef::new(player.entity());
    let Some(mut item) = living.hand_item(host, Hand::Main).filter(|it| programmable(&it.item().id(host))) else { return };
    if stacks.len() > 9 {
        return;
    }
    let cfg = Config { stacks, address, partial: false };
    let mut tag = Compound::new();
    tag.insert(KEY.into(), Tag::Compound(cfg.tag(host)));
    tag.insert("Dim".into(), Tag::String(dim.into()));
    for (k, v) in [("X", p.x), ("Y", p.y), ("Z", p.z)] {
        tag.insert(k.into(), Tag::Int(v));
    }
    package::set_component(&mut item, AUTO, Some(Tag::Compound(tag)));
    if item.item().id(host) == ID {
        let mut data = Compound::new();
        data.insert("id".into(), Tag::String(ID.into()));
        data.insert("Freq".into(), stocklink::uuid_tag(freq));
        package::set_component(&mut item, "minecraft:block_entity_data", Some(Tag::Compound(data)));
    }
    package::set_component(&mut item, "minecraft:enchantment_glint_override", Some(Tag::Byte(1)));
    let _ = living.set_hand_item(host, Hand::Main, Some(item));
    if !cfg.stacks.is_empty() {
        let _ = l.play_sound(host, "create:confirm", arr(p.as_dvec3() + 0.5), mod_api::SoundSource::Players, 1., 1.);
    }
}

pub(crate) fn placed(host: &mut dyn ServerHost, l: LevelRef, p: IVec3, dim: &str, player: PlayerRef, item: &ItemStack) {
    let Some(Tag::Compound(c)) = package::own(item, AUTO) else { return };
    let target = IVec3::from_array(["X", "Y", "Z"].map(|k| match c.get(&k.into()) {
        Some(Tag::Int(i)) => *i,
        _ => 0,
    }));
    let valid =
        matches!(c.get(&"Dim".into()),Some(Tag::String(s)) if s.to_string_lossy()==dim) && target.as_dvec3().distance(p.as_dvec3()) < 128.;
    stocklink::status(
        host,
        player.uuid(),
        if valid { "redstone_requester.keeper_connected" } else { "redstone_requester.keeper_too_far_away" },
        if valid { None } else { Some("red") },
    );
    Config::read(host, &c).save(host, l, p);
}

pub(crate) fn takes_click(s: &str, id: &str, shift: bool) -> bool {
    !shift && block_of(s) == ID && id != "create:wrench" && !stocklink::is_linked_block(id)
}
pub(crate) fn allowed(host: &dyn ServerHost, player: PlayerRef, dim: &str, p: IVec3) -> Option<LevelRef> {
    let l = player.entity().level(host)?;
    if l.dimension().id(host)? != dim
        || block_of(&state_at(host, l, p)) != ID
        || !stocklink::may_interact(stocklink::freq_at(dim, p)?, player.uuid())
        || DVec3::from_array(player.entity().position(host)?).distance(crate::plot::seen_center(p)) > 8.
    {
        return None;
    }
    Some(l)
}
fn click(host: &mut dyn ServerHost, c: &mod_api::BlockClick<'_>) -> Option<InteractionResult> {
    let player = host.player(c.player)?;
    let dim = host.dimension().to_owned();
    let l = player.entity().level(host)?;
    let pos = IVec3::from_array(c.pos);
    let id = c.stack.map(|s| s.item().id(host)).unwrap_or_default();
    if !takes_click(&state_at(host, l, pos), &id, create::sneaking(host, c.player_entity_id)) {
        return None;
    }
    if allowed(host, player, &dim, pos).is_some() {
        let nbt = host.block_entity(l, c.pos)?.data(host)?;
        let config = Config::read(host, &nbt);
        filters::open_requester(host, player, dim, pos, config);
    } else {
        stocklink::status(host, c.player, "logistically_linked.protected", Some("red"));
    }
    Some(InteractionResult::Success)
}

// Достаточно ли товара для каждой суммарной позиции. Цвет эффекта в Create зависит
// от наличия хотя бы одной полной позиции, а компаратор — от факта отправки.
fn decision(full: impl Iterator<Item = bool>, partial: bool) -> (bool, bool) {
    let mut any = false;
    for ok in full {
        if !ok && !partial {
            return (false, false);
        }
        any |= ok;
    }
    (true, any)
}
fn trigger(host: &mut dyn ServerHost, l: LevelRef, p: IVec3, dim: &str, c: Config) -> bool {
    if c.stacks.is_empty() {
        return false;
    }
    let Some(freq) = stocklink::freq_at(dim, p) else { return false };
    let mut order = summary::Summary::default();
    for (s, n) in &c.stacks {
        order.add(host, s, *n)
    }
    let available = stocklink::summary_of_network(host, freq, true);
    let (send, success) = decision(order.items.iter().filter_map(|b| Some(available.count_of(b.stack.as_ref()?) >= b.count)), c.partial);
    if send {
        let request = stockticker::order_of(host, &c.stacks);
        stocklink::broadcast_package_request(host, freq, stocklink::RequestType::Redstone, &request, None, &c.address);
    }
    let at = p.as_dvec3() + 0.5;
    let _ = l.play_sound(
        host,
        if success { "create:confirm" } else { "create:deny" },
        arr(at),
        mod_api::SoundSource::Players,
        0.5,
        if success { 1.5 } else { 1. },
    );
    if success {
        stocklink::queue_effect(dim, p)
    } else if let Some(&k) = HIT.get() {
        let _ = l.send_particles(host, &mod_api::ParticleOptions::simple(k), None, arr(at + IVec3::Y.as_dvec3()), [0.; 3], 0., 1);
    }
    send
}
static HIT: std::sync::OnceLock<mod_api::ParticleKey> = std::sync::OnceLock::new();
static SUCCESS: LazyLock<Mutex<HashSet<(String, IVec3)>>> = LazyLock::new(|| Mutex::new(HashSet::new()));
pub(crate) fn clear() {
    SUCCESS.lock().unwrap_or_else(|e| e.into_inner()).clear();
}
struct Requester;
#[mod_api::horizon_part]
impl BlockEntityPart for Requester {
    fn block_entity_ticks(&self, _: &dyn Host, e: &mut mod_api::BlockEntityTicksEvent<'_>) {
        e.ticks = true
    }
    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut mod_api::BlockEntityTickEvent<'_>) {
        let dim = host.dimension().to_owned();
        let Some(l) = level_of(host, &dim) else { return };
        let p = IVec3::from_array(e.pos);
        let nbt = &mut e.entity.nbt;
        let mut dirty = stocklink::be_tick(host, &dim, l, p, nbt);
        let state = state_at(host, l, p);
        let on = l.has_neighbor_signal(host, e.pos);
        let prev = matches!(nbt.get(&"PbRequesterPowered".into()), Some(Tag::Byte(1)));
        let mut success = matches!(nbt.get(&"PbRequesterSuccess".into()), Some(Tag::Byte(1)));
        if on != prev {
            let cfg = Config::read(host, nbt);
            success = on && trigger(host, l, p, &dim, cfg);
            nbt.insert("PbRequesterPowered".into(), Tag::Byte(on as i8));
            nbt.insert("PbRequesterSuccess".into(), Tag::Byte(success as i8));
            dirty = true;
        }
        let key = (dim.clone(), p);
        let change = {
            let mut m = SUCCESS.lock().unwrap_or_else(|e| e.into_inner());
            if success { m.insert(key) } else { m.remove(&key) }
        };
        if on != (prop(&state, "powered") == Some("true")) {
            create::set_state_pub(host, &dim, e.pos, &plotsrv::with_prop(&state, "powered", if on { "true" } else { "false" }));
        } else if change && let Some(id) = l.block_state(host, e.pos) {
            let _ = l.update_neighbors(host, e.pos, id, mod_api::NeighbourUpdate::Neighbours);
        }
        if dirty {
            host.block_entity_sync(e.pos);
        }
        *e.reply = if dirty { BlockEntityTickReply::Changed } else { BlockEntityTickReply::Unchanged };
    }
    fn block_entity_update_tag(&self, e: &mut mod_api::BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        Some(e.entity.nbt.clone())
    }
}
#[mod_api::horizon_part]
impl BlockPart for Requester {
    fn state_for_placement(&self, l: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        let d = packager::ordered_by_nearest(e.context.yaw, 0.)[0];
        Some(l.block_state_id(&plotsrv::with_prop(&l.state_string(e.state)?, "axis", if d.x == 0 { "z" } else { "x" })))
    }
    fn use_item_on(&self, h: &mut dyn ServerHost, e: &mut mod_api::UseItemOnEvent<'_>) -> Option<InteractionResult> {
        click(h, e.click)
    }
    fn use_without_item(&self, h: &mut dyn ServerHost, e: &mut mod_api::UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        click(h, e.click)
    }
    fn has_analog_output(&self, _: &dyn mod_api::LevelHost, e: &mut mod_api::HasAnalogOutputEvent) {
        e.output = true
    }
    fn analog_output(&self, _: &dyn mod_api::LevelHost, e: &mut mod_api::AnalogOutputEvent) {
        let key = (e.dimension.key().id().to_owned(), IVec3::new(e.pos.x, e.pos.y, e.pos.z));
        e.output = if SUCCESS.lock().unwrap_or_else(|e| e.into_inner()).contains(&key) { 15 } else { 0 };
    }
}
pub(crate) fn register(r: &mut dyn Registrar) {
    let ty = r.block_entity_type(ID).blocks(&[ID]).build();
    if let Err(err) = r.block_entity_part(&ty, Requester) {
        eprintln!("physblock: {id}: {err:?}", id = ID);
    }
    let _ = HIT.set(r.particle_key("minecraft:enchanted_hit"));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn partial_orders() {
        for (stock, partial, result) in [
            ([true, true], false, (true, true)),
            ([true, false], false, (false, false)),
            ([true, false], true, (true, true)),
            ([false, false], true, (true, false)),
        ] {
            assert_eq!(decision(stock.into_iter(), partial), result);
        }
    }
}

/// Заказ сцены Ponder: только товар.
pub(crate) fn scene_order(host: &dyn Host, goods: &[ItemStack]) -> Compound {
    let entries: Vec<Tag> = goods
        .iter()
        .map(|s| {
            let mut c = Compound::new();
            c.insert("item_stack".into(), Tag::Compound(s.to_nbt(host).unwrap_or_default()));
            c.insert("count".into(), Tag::Int(s.count() as i32));
            Tag::Compound(c)
        })
        .collect();
    let mut order = Compound::new();
    order.insert("entries".into(), Tag::List(entries));
    let mut request = Compound::new();
    request.insert("ordered_stacks".into(), Tag::Compound(order));
    let mut d = Compound::new();
    d.insert("EncodedRequest".into(), Tag::Compound(request));
    let mut c = Compound::new();
    c.insert(KEY.into(), Tag::Compound(d));
    c
}
