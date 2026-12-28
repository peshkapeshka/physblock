//! Create (MIT): TableClothBlock, TableClothBlockEntity, TableClothBlockItem,
//! TableClothRenderer, TableClothFilteringBehaviour, TableClothFilterSlot,
//! FilteringRenderer.renderOnBlockEntity, ValueBoxRenderer.renderItemIntoValueBox,
//! AutoRequestData, ShoppingListItem, StockTickerInteractionHandler, StockTickerBlockEntity.isKeeperPresent,
//! AllDataComponents, AllPartialModels, AllBlocks, AllShapes, AllItems, AllCreativeModeTabs.
use super::*;
use crate::{
    kinetics::{block_of, prop},
    summary::{Summary, with_count},
    transport::{horizontal_angle, rotate_centered_y, state_at, voxel},
};
use mod_api::{
    BlockEntityPart, BlockPart, Compound, Hand, HostTransaction, InteractionResult, ItemStack, LivingRef, PlayerRef, SoundSource, Tag, Text,
};
pub(crate) const LIST: &str = "create:shopping_list";
pub(crate) const ADDRESS: &str = "create:shopping_list_address";
pub(crate) const PRICE_TOP: &str = "create:block/table_cloth/price_tag_top";
pub(crate) const PRICE_SIDE: &str = "create:block/table_cloth/price_tag_side";
const COLORS: [&str; 19] = [
    "white",
    "orange",
    "magenta",
    "light_blue",
    "yellow",
    "lime",
    "pink",
    "gray",
    "light_gray",
    "cyan",
    "purple",
    "blue",
    "brown",
    "green",
    "red",
    "black",
    "andesite",
    "brass",
    "copper",
];
const FACES: [IVec3; 4] = [IVec3::Z, IVec3::NEG_X, IVec3::NEG_Z, IVec3::X];
const PRICE: &str = "PbPrice";
const AUTO: &str = "PbShop";
const DISPLAY: [&str; 4] = ["PbDisplay0", "PbDisplay1", "PbDisplay2", "PbDisplay3"];
pub(crate) fn cloth(id: &str) -> bool {
    id.strip_prefix("create:").and_then(|s| s.strip_suffix("_table_cloth")).is_some_and(|c| COLORS.contains(&c))
}
pub(crate) fn takes(s: &str, id: &str, shift: bool, bottom: bool) -> bool {
    if shift && id == LIST {
        return true;
    }
    cloth(block_of(s)) && !bottom && if cloth(id) { !shift } else { (!shift && !id.is_empty()) || prop(s, "entity") == Some("true") }
}
fn int(c: &Compound, key: &str) -> i32 {
    match c.get(&key.into()) {
        Some(Tag::Int(i)) => *i,
        _ => 0,
    }
}
fn pos(c: &Compound) -> IVec3 {
    IVec3::new(int(c, "X"), int(c, "Y"), int(c, "Z"))
}
fn set_pos(c: &mut Compound, p: IVec3) {
    for (k, v) in ["X", "Y", "Z"].into_iter().zip(p.to_array()) {
        c.insert(k.into(), Tag::Int(v));
    }
}
fn facing(c: &Compound) -> IVec3 {
    FACES[int(c, "Facing").rem_euclid(4) as usize]
}
/// Сторона, с которой накрыли стол.
pub(crate) fn facing_nbt(c: &mut Compound, d: IVec3) {
    c.insert("Facing".into(), Tag::Int(FACES.iter().position(|&f| d == f).unwrap_or(0) as i32));
}
/// Магазин сцены Ponder: товар и цена без склада.
pub(crate) fn scene_offer(h: &dyn Host, n: &mut Compound, goods: &[ItemStack], price: Option<&ItemStack>, amount: i32) {
    n.insert(AUTO.into(), Tag::Compound(requester::scene_order(h, goods)));
    n.insert("OwnerUUID".into(), stocklink::uuid_tag(1));
    filters::slot_save(h, n, PRICE, price);
    n.insert("PriceAmount".into(), Tag::Int(amount));
}
fn orient(host: &dyn Host, p: PlayerRef, c: &mut Compound) {
    let d = -packager::ordered_by_nearest(p.entity().rotation(host).unwrap_or_default()[0], 0.)[0];
    c.insert("Facing".into(), Tag::Int(FACES.iter().position(|&f| d == f).unwrap_or(0) as i32));
}
fn place(host: &mut dyn ServerHost, l: LevelRef, p: IVec3, player: PlayerRef, s: &ItemStack) {
    let Some(Tag::Compound(mut data)) = package::own(s, requester::AUTO) else { return };
    let dim = host.dimension().to_owned();
    let target = pos(&data);
    let valid = matches!(data.get(&"Dim".into()),Some(Tag::String(d)) if d.to_string_lossy()==dim)
        && target.as_dvec3().distance(p.as_dvec3()) < 128.;
    stocklink::status(
        host,
        player.uuid(),
        if valid { "redstone_requester.keeper_connected" } else { "redstone_requester.keeper_too_far_away" },
        if valid { None } else { Some("red") },
    );
    set_pos(&mut data, target - p);
    data.insert("Valid".into(), Tag::Byte(valid as i8));
    let state = state_at(host, l, p);
    create::set_state_pub(host, &dim, p.to_array(), &plotsrv::with_prop(&state, "entity", "true"));
    let Some(be) = host.block_entity(l, p.to_array()) else { return };
    let mut n = Compound::new();
    n.insert(AUTO.into(), Tag::Compound(data));
    n.insert("OwnerUUID".into(), stocklink::uuid_tag(player.uuid()));
    orient(host, player, &mut n);
    if be.merge_data(host, n).is_err() {
        return;
    }
    host.block_entity_sync(p.to_array());
    crate::advancements::award(host, player, crate::advancements::Builtin::TableClothShop);
}

pub(crate) fn loot(host: &mut dyn ServerHost, e: &mut mod_api::LootDropsEvent<'_>) {
    let Some((at, state)) = e.context.block else { return };
    if !host.block_state_string(state).is_some_and(|s| cloth(block_of(&s))) {
        return;
    }
    let Some(data) = crate::dropped_data(host, e.context.dimension, at) else { return };
    let Some(Tag::Compound(mut c)) = data.get(&AUTO.into()).cloned() else { return };
    if requester::Config::read(host, &c).stacks.is_empty() {
        return;
    }
    let target = pos(&c) + IVec3::from_array(at);
    set_pos(&mut c, target);
    for item in e.drops.iter_mut().filter(|s| cloth(&s.item().id(host))) {
        package::set_component(item, requester::AUTO, Some(Tag::Compound(c.clone())));
        package::set_component(item, "minecraft:enchantment_glint_override", Some(Tag::Byte(1)));
    }
}

struct Offer {
    owner: u128,
    target: IVec3,
    config: requester::Config,
    price: Option<ItemStack>,
    amount: i32,
}
impl Offer {
    fn read(h: &dyn Host, p: IVec3, n: &Compound) -> Option<Self> {
        let Some(Tag::Compound(c)) = n.get(&AUTO.into()) else { return None };
        let config = requester::Config::read(h, c);
        if config.stacks.is_empty() {
            return None;
        }
        Some(Self {
            owner: stocklink::uuid_from(n.get(&"OwnerUUID".into()))?,
            target: p + pos(c),
            config,
            price: filters::slot_load(h, n, PRICE),
            amount: int(n, "PriceAmount").clamp(1, 100),
        })
    }
    fn at(h: &dyn Host, l: LevelRef, p: IVec3) -> Option<Self> {
        if !cloth(block_of(&state_at(h, l, p))) {
            return None;
        }
        Self::read(h, p, &h.block_entity(l, p.to_array())?.data(h)?)
    }
    fn stock(&self, stock: &Summary, other: &Summary) -> i32 {
        self.config.stacks.iter().map(|(s, n)| (stock.count_of(s) - other.count_of(s)).max(0) / n.max(&1)).min().unwrap_or(0)
    }
}

#[derive(Debug, PartialEq)]
struct List {
    owner: u128,
    network: u128,
    entries: Vec<(IVec3, i32)>,
}
impl List {
    fn decode(c: &Compound) -> Option<Self> {
        let owner = stocklink::uuid_from(c.get(&"shop_owner".into()))?;
        let network = stocklink::uuid_from(c.get(&"shop_network".into()))?;
        let Some(Tag::List(entries)) = c.get(&"purchases".into()) else { return None };
        let entries = entries
            .iter()
            .map(|t| {
                let Tag::Compound(v) = t else { return None };
                let n = int(v, "Count");
                (n > 0).then_some((pos(v), n))
            })
            .collect::<Option<Vec<_>>>()?;
        Some(Self { owner, network, entries })
    }
    fn read(item: &ItemStack) -> Option<Self> {
        let Some(Tag::Compound(c)) = package::own(item, LIST) else { return None };
        Self::decode(&c)
    }
    fn encode(&self) -> Compound {
        let mut c = Compound::new();
        c.insert("shop_owner".into(), stocklink::uuid_tag(self.owner));
        c.insert("shop_network".into(), stocklink::uuid_tag(self.network));
        c.insert(
            "purchases".into(),
            Tag::List(
                self.entries
                    .iter()
                    .map(|(p, n)| {
                        let mut t = Compound::new();
                        set_pos(&mut t, *p);
                        t.insert("Count".into(), Tag::Int(*n));
                        Tag::Compound(t)
                    })
                    .collect(),
            ),
        );
        c
    }
    fn add(&mut self, p: IVec3, max: i32) -> bool {
        if let Some((_, n)) = self.entries.iter_mut().find(|(q, _)| *q == p) {
            if *n >= max {
                *n = max;
                return false;
            }
            *n += 1;
        } else {
            self.entries.push((p, 1));
        }
        true
    }
    // Накладная хранит координаты, а не доверенные копии товаров и цен.
    fn bake(&self, h: &dyn Host, l: LevelRef, skip: Option<IVec3>, dim: Option<&str>) -> Option<(Summary, Summary)> {
        let (mut order, mut payment) = (Summary::default(), Summary::default());
        for &(p, n) in &self.entries {
            if Some(p) == skip {
                continue;
            }
            let Some(shop) = Offer::at(h, l, p) else { continue };
            if shop.owner != self.owner || dim.is_some_and(|d| stocklink::freq_at(d, shop.target) != Some(self.network)) {
                return None;
            }
            let price = shop.price?;
            payment.add(h, &price, shop.amount.checked_mul(n)?.min(summary::INF));
            for (s, k) in shop.config.stacks {
                order.add(h, &s, k.checked_mul(n)?.min(summary::INF));
            }
        }
        Some((order, payment))
    }
}
fn sound(h: &mut dyn ServerHost, l: LevelRef, p: IVec3, id: &str, volume: f32, pitch: f32) {
    crate::sounds::play(h, l, id, arr(p.as_dvec3() + 0.5), SoundSource::Blocks, volume, pitch);
}
fn deny(h: &mut dyn ServerHost, l: LevelRef, p: IVec3, user: PlayerRef, key: &str) {
    stocklink::status(
        h,
        user.uuid(),
        key,
        if matches!(key, "stock_keeper.no_price_set" | "stock_keeper.shopping_list_empty_hand") { None } else { Some("red") },
    );
    sound(h, l, p, "create:deny", 0.5, 1.);
}

fn purchase(h: &mut dyn ServerHost, l: LevelRef, p: IVec3, user: PlayerRef, shop: Offer) {
    let living = LivingRef::new(user.entity());
    let held = living.hand_item(h, Hand::Main);
    let mut lists =
        user.inventory_slots(h).unwrap_or_default().into_iter().filter(|(i, s)| *i < 9 && s.item().id(h) == LIST).collect::<Vec<_>>();
    lists.sort_by_key(|x| x.0);
    let prev = held.as_ref().filter(|s| s.item().id(h) == LIST).or_else(|| lists.last().map(|x| &x.1));
    if held.is_some() && prev.is_none() {
        return deny(h, l, p, user, "stock_keeper.shopping_list_empty_hand");
    }
    if shop.price.is_none() {
        return deny(h, l, p, user, "stock_keeper.no_price_set");
    }
    let dim = h.dimension().to_owned();
    let Some(network) = stocklink::freq_at(&dim, shop.target).filter(|_| {
        block_of(&state_at(h, l, shop.target)) == stockticker::TICKER && stockticker::is_keeper_present(h, l, shop.target)
    }) else {
        return deny(h, l, p, user, "stock_keeper.keeper_missing");
    };
    let existing = prev.and_then(List::read).filter(|b| b.owner == shop.owner && b.network == network);
    let new = existing.is_none();
    let mut list = existing.unwrap_or_else(|| List { owner: shop.owner, network, entries: vec![] });
    let other = list.bake(h, l, Some(p), None).unwrap_or_default().0;
    let stock = stockticker::recent_summary(h, &dim, shop.target);
    let max = shop.stock(&stock, &other);
    if max == 0 {
        return deny(h, l, p, user, "stock_keeper.out_of_stock");
    }
    let increased = list.add(p, max);
    let Some(mut item) = mod_api::Identifier::parse(LIST).ok().and_then(|id| h.item_key(&id)).and_then(|k| ItemStack::new(k, 1)) else {
        return;
    };
    package::set_component(&mut item, LIST, Some(Tag::Compound(list.encode())));
    package::set_component(&mut item, ADDRESS, Some(Tag::String(shop.config.address.as_str().into())));
    for (i, _) in lists {
        let _ = user.set_inventory_slot(h, i, None);
    }
    if living.hand_item(h, Hand::Main).is_none() {
        let _ = living.set_hand_item(h, Hand::Main, Some(item));
    } else {
        stockticker::give_back(h, user, item)
    }
    if !increased {
        stocklink::status(h, user.uuid(), "stock_keeper.limited_stock", Some("red"));
        return;
    }
    sound(h, l, p, "create:confirm_2", 0.5, 1.);
    if new {
        stocklink::status(h, user.uuid(), "stock_keeper.use_list_to_add_purchases", None);
        sound(h, l, p, "minecraft:item.book.page_turn", 1., 1.5);
    }
}

pub(crate) fn checkout(h: &mut dyn ServerHost, user: PlayerRef, l: LevelRef, p: IVec3, freq: u128, item: &ItemStack) {
    let Some(list) = List::read(item) else { return };
    let Some((order, mut tally)) = list.bake(h, l, None, Some(h.dimension())).filter(|_| list.network == freq) else {
        return deny(h, l, p, user, "stock_keeper.wrong_network");
    };
    let stock = stocklink::summary_of_network(h, freq, true);
    let stacks: Vec<_> = stockticker::by_count(&order).into_iter().filter_map(|b| Some((b.stack?, b.count))).collect();
    if stacks.is_empty() || stacks.iter().any(|(s, n)| stock.count_of(s) < *n) {
        return deny(h, l, p, user, "stock_keeper.stock_level_too_low");
    }
    let Some(be) = h.block_entity(l, p.to_array()) else { return };
    let mut slots = Vec::new();
    for i in 0..stockticker::PAYMENTS as u32 {
        let Ok(s) = be.item_slot(h, i) else { return };
        slots.push(s);
    }
    let mut free = slots.iter().filter(|s| s.is_none()).count() as u32;
    for b in &tally.items {
        let Some(s) = b.stack.as_ref() else { return };
        let cost = (b.count as u32).div_ceil(filters::max_stack(h, s).max(1));
        if cost > free {
            return deny(h, l, p, user, "stock_keeper.cash_register_full");
        }
        free -= cost;
    }
    let mut inventory = user.inventory_slots(h).unwrap_or_default();
    inventory.sort_by_key(|e| e.0);
    let mut changes = Vec::new();
    let mut touched = vec![false; slots.len()];
    for (i, s) in inventory {
        if i >= 36 {
            continue;
        }
        let take = tally.count_of(&s).max(0).min(s.count() as i32);
        if take == 0 {
            continue;
        }
        tally.add(h, &s, -take);
        let mut left = take as u32;
        let max = filters::max_stack(h, &s).max(1);
        for empty in [false, true] {
            for (index, slot) in slots.iter_mut().enumerate() {
                if left == 0 {
                    break;
                }
                if slot.is_none() != empty || slot.as_ref().is_some_and(|x| !summary::same(x, &s)) {
                    continue;
                }
                let n = slot.as_ref().map_or(0, ItemStack::count);
                let put = left.min(max.saturating_sub(n));
                if put > 0 {
                    *slot = Some(with_count(&s, n + put));
                    left -= put;
                    touched[index] = true;
                }
            }
        }
        if left > 0 {
            return deny(h, l, p, user, "stock_keeper.cash_register_full");
        }
        changes.push((i, s, take as u32));
    }
    if tally.total != 0 {
        return deny(h, l, p, user, "stock_keeper.too_broke");
    }
    // У Horizon транзакция откатывает только слоты кассы. Для инвентаря игрока сохраняем исходные стопки.
    let mut written = 0;
    let living = LivingRef::new(user.entity());
    let ok = h.transaction(|host, tx| {
        for (i, s) in slots.into_iter().enumerate() {
            if touched[i] && !be.set_item_slot(host, tx, i as u32, s).map_err(|_| ())? {
                return Err(());
            }
        }
        for (i, s, n) in &changes {
            user.set_inventory_slot(host, *i, s.clone().shrink(*n)).map_err(|_| ())?;
            written += 1;
        }
        living.set_hand_item(host, Hand::Main, None).map_err(|_| ())?;
        Ok(())
    });
    if ok.is_err() {
        for (i, s, _) in changes.into_iter().take(written) {
            let _ = user.set_inventory_slot(h, i, Some(s));
        }
        return;
    }
    let address = match package::own(item, ADDRESS) {
        Some(Tag::String(s)) => s.to_string_lossy(),
        _ => String::new(),
    };
    let request = stockticker::order_of(h, &stacks);
    stocklink::broadcast_package_request(h, freq, stocklink::RequestType::Player, &request, None, &address);
    sound(h, l, p, "create:stock_ticker_trade", 1., 1.);
}

fn price_slot(h: &dyn Host, l: LevelRef, p: IVec3, f: IVec3) -> (bool, [f32; 3]) {
    let q = p + f;
    let top = cloth(block_of(&state_at(h, l, q))) || mech::cell_boxes(h, l, q - IVec3::Y).is_some_and(|b| beltinv::face_solid(&b, -f));
    let at = if top { voxel(8., 0.75, 15.25) } else { voxel(12., -2.75, 16.75) };
    (top, rotate_centered_y(at, horizontal_angle(f)))
}
// TableClothFilterSlot inherits ValueBoxTransform's 0.5 outer scale. The filter
// renderer then independently scales/translates the actual fixed item model.
fn price_icon_transform(gui_3d: bool, uses_recess: bool) -> (f32, f32) {
    let scale = 0.5 * (if gui_3d { 1. } else { 0.5 } + 1. / 64.);
    let recess = if gui_3d { 0. } else { -0.15 } + if uses_recess { -0.1 } else { 0. };
    (scale, recess)
}

fn price_icon_recess(h: &dyn Host, s: &ItemStack) -> bool {
    let Some(block) = h.item_block(s.item()) else { return false };
    let id = block.id(h);
    // The three source AbstractSimpleShaftBlock registrations; encased and
    // powered shafts extend a different base. Vanilla FenceBlock has no tag
    // of its own distinct from data-pack-defined fences, so use its native IDs.
    const VANILLA_FENCES: &[&str] = &[
        "oak_fence", "spruce_fence", "birch_fence", "jungle_fence", "acacia_fence",
        "dark_oak_fence", "mangrove_fence", "cherry_fence", "bamboo_fence",
        "pale_oak_fence", "crimson_fence", "warped_fence", "nether_brick_fence",
    ];
    matches!(id.as_str(), "create:shaft" | "create:cogwheel" | "create:large_cogwheel" | "minecraft:end_rod")
        || id.strip_prefix("minecraft:").is_some_and(|v| VANILLA_FENCES.contains(&v))
        || h.block_in_tag(block, "minecraft:buttons") == Some(true)
}
fn price_icon_in_view(h: &dyn ClientHost, l: LevelRef, center: DVec3) -> bool {
    // TableClothFilteringBehaviour.getRenderDistance: 32 blocks from the
    // camera entity's feet, separately from the tag geometry and products.
    h.camera_entity()
        .filter(|entity| entity.level(h) == Some(l))
        .and_then(|entity| entity.position(h))
        .is_none_or(|point| {
            let center = crate::client::shown_point(center.to_array(), [0.0; 3]).map_or(center, |(p, _)| DVec3::from_array(p));
            DVec3::from_array(point).distance_squared(center) <= 32. * 32.
        })
}
pub(crate) fn price_box(h: &dyn ClientHost, p: IVec3, hit: [f64; 3]) -> Option<(IVec3, [f64; 3], bool, i32)> {
    let player = h.local_player()?;
    let l = player.entity().level(h)?;
    let c = h.block_entity(l, p.to_array())?.data(h)?;
    let shop = Offer::read(h, p, &c)?;
    if shop.owner != player.uuid() || !player.may_build(h).unwrap_or(true) {
        return None;
    }
    let f = facing(&c);
    let (top, at) = price_slot(h, l, p, f);
    let center = p.as_dvec3() + DVec3::from_array(at.map(f64::from));
    (center.distance(DVec3::from_array(hit)) < 0.25).then_some((
        if top { IVec3::Y } else { f },
        center.to_array(),
        shop.price.is_some(),
        shop.amount,
    ))
}
pub(crate) fn price_stack(h: &dyn Host, nbt: &Compound) -> Option<ItemStack> {
    filters::slot_load(h, nbt, PRICE)
}
/// Цена видна, пока стоит предмет цены (`acceptsValueSettings`).
pub(crate) fn price_amount(h: &dyn Host, l: LevelRef, p: IVec3) -> Option<i32> {
    Offer::at(h, l, p).filter(|s| s.price.is_some()).map(|s| s.amount)
}
pub(crate) fn owns(h: &dyn Host, l: LevelRef, p: IVec3, user: PlayerRef) -> bool {
    Offer::at(h, l, p).is_some_and(|s| s.owner == user.uuid())
}
pub(crate) fn put_price(h: &mut dyn ServerHost, l: LevelRef, p: IVec3, f: Option<&ItemStack>) {
    let Some(be) = h.block_entity(l, p.to_array()) else { return };
    let mut c = Compound::new();
    filters::slot_save(h, &mut c, PRICE, f);
    let _ = be.merge_data(h, c);
    h.block_entity_sync(p.to_array());
}
pub(crate) fn set_price(h: &mut dyn ServerHost, l: LevelRef, p: IVec3, user: PlayerRef, amount: Option<i32>) {
    if !cloth(block_of(&state_at(h, l, p))) || !user.may_build(h).unwrap_or(false) || user.entity().is_shift_key_down(h).unwrap_or(false) {
        return;
    }
    let Some(shop) = Offer::at(h, l, p).filter(|s| s.owner == user.uuid()) else { return };
    let Some(be) = h.block_entity(l, p.to_array()) else { return };
    let mut c = Compound::new();
    if let Some(n) = amount {
        if shop.price.is_none() || n == shop.amount {
            return;
        }
        c.insert("PriceAmount".into(), Tag::Int(n.clamp(1, 100)));
        // `ValueSettingsBehaviour.playFeedbackSound`.
        sound(h, l, p, "minecraft:entity.item_frame.add_item", 0.25, 2.0);
        sound(h, l, p, "minecraft:block.note_block.iron_xylophone", 0.03, 1.125);
    } else {
        let hand = LivingRef::new(user.entity()).hand_item(h, Hand::Main);
        if hand.as_ref().is_some_and(|s| {
            filters::is_filter_item(h, s) || matches!(s.item().id(h).as_str(), LIST | "create:mechanical_arm" | "create:wrench")
        }) {
            return;
        }
        filters::slot_save(h, &mut c, PRICE, hand.as_ref());
        sound(h, l, p, "minecraft:entity.item_frame.add_item", 0.25, 0.1);
    }
    let _ = be.merge_data(h, c);
    h.block_entity_sync(p.to_array());
}
fn click(h: &mut dyn ServerHost, c: &mod_api::BlockClick<'_>) -> Option<InteractionResult> {
    let player = h.player(c.player)?;
    let dim = h.dimension().to_owned();
    let l = player.entity().level(h)?;
    let p = IVec3::from_array(c.pos);
    let state = state_at(h, l, p);
    let id = c.stack.map(|s| s.item().id(h)).filter(|s| s != "minecraft:air").unwrap_or_default();
    let shift = create::sneaking(h, c.player_entity_id);
    if !takes(&state, &id, shift, c.hit.face == [0, -1, 0]) || !player.may_build(h).unwrap_or(false) || shift && id == LIST {
        return None;
    }
    let living = LivingRef::new(player.entity());
    if cloth(&id) {
        let held = living.hand_item(h, c.hand)?;
        let hit = DVec3::from_array(c.hit.point);
        let q = FACES
            .map(|d| p + d)
            .into_iter()
            .filter(|q| machines::replaceable(&state_at(h, l, *q)))
            .min_by(|a, b| (a.as_dvec3() + 0.5).distance(hit).total_cmp(&(b.as_dvec3() + 0.5).distance(hit)));
        if let Some(q) = q
            && create::set_state_pub(h, &dim, q.to_array(), &format!("{id}[entity=false]"))
        {
            place(h, l, q, player, &held);
            if !player.is_creative(h).unwrap_or(false) {
                let _ = living.set_hand_item(h, c.hand, held.shrink(1));
            }
        }
        return Some(InteractionResult::Success);
    }
    if let Some(shop) = Offer::at(h, l, p) {
        purchase(h, l, p, player, shop);
        return Some(InteractionResult::Success);
    }
    let be = h.block_entity(l, c.pos)?;
    let mut len = 0;
    while len < 4 && be.item_slot(h, len).ok()?.is_some() {
        len += 1
    }
    let hand = living.hand_item(h, Hand::Main);
    let adding = hand.is_some();
    if adding && len == 4 || !adding && len == 0 {
        return Some(InteractionResult::Success);
    }
    let i = if adding { len } else { len - 1 };
    let next = hand.as_ref().map(|s| with_count(s, 1));
    let returned = if let Some(s) = hand { s.shrink(1) } else { be.item_slot(h, i).ok()? };
    let mut n = Compound::new();
    filters::slot_save(h, &mut n, DISPLAY[i as usize], next.as_ref());
    if adding {
        orient(h, player, &mut n);
    }
    let ok = h.transaction(|host, tx| {
        if !be.set_item_slot(host, tx, i, next).map_err(|_| ())? {
            return Err(());
        }
        be.merge_data(host, n).map_err(|_| ())?;
        living.set_hand_item(host, Hand::Main, returned).map_err(|_| ())?;
        Ok(())
    });
    if ok.is_err() {
        return Some(InteractionResult::Fail);
    }
    let entity = if !adding && len == 1 { "false" } else { "true" };
    if prop(&state, "entity") != Some(entity) {
        create::set_state_pub(h, &dim, c.pos, &plotsrv::with_prop(&state, "entity", entity));
    }
    h.block_entity_sync(c.pos);
    sound(h, l, p, if adding { "minecraft:entity.item_frame.add_item" } else { "minecraft:entity.item_frame.remove_item" }, 0.5, 1.);
    Some(InteractionResult::Success)
}

struct Cloth;
#[mod_api::horizon_part]
impl BlockPart for Cloth {
    fn use_item_on(&self, h: &mut dyn ServerHost, e: &mut mod_api::UseItemOnEvent<'_>) -> Option<InteractionResult> {
        click(h, e.click)
    }
    fn use_without_item(&self, h: &mut dyn ServerHost, e: &mut mod_api::UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        click(h, e.click)
    }
}
#[mod_api::horizon_part]
impl BlockEntityPart for Cloth {
    fn block_entity_update_tag(&self, e: &mut mod_api::BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        Some(e.entity.nbt.clone())
    }
    fn block_entity_submit(&self, h: &dyn ClientHost, e: &mut mod_api::BlockEntitySubmitEvent<'_>) {
        let n = &e.entity.nbt;
        let p = IVec3::from_array(e.pos);
        let f = facing(n);
        let angle = horizontal_angle(f);
        let draw = &mut *e.draw;
        let items: Vec<ItemStack> = if let Some(shop) = Offer::read(h, p, n) {
            let Some(l) = h.local_player().and_then(|u| u.entity().level(h)) else { return };
            let (top, at) = price_slot(h, l, p, f);
            draw.push();
            draw.rotate_about([0., 1., 0.], angle + 180., [0.5; 3]);
            if let Some(model) = create::model_ref(if top { PRICE_TOP } else { PRICE_SIDE }) {
                let _ = crate::create::terrain(draw, model, mod_api::TerrainModelOptions::default()
                    .with_material(mod_api::TerrainMaterial::Cutout));
            }
            draw.pop();
            if let Some(s) = shop.price
                && (crate::ponder::show::frame().is_some() || price_icon_in_view(h, l, p.as_dvec3() + 0.5))
            {
                let gui_3d = beltinv::item_is_3d(h, &s.item().id(h), s.item());
                let (scale, recess) = price_icon_transform(gui_3d, price_icon_recess(h, &s));
                draw.push();
                draw.translate(at);
                draw.rotate_about([0., 1., 0.], angle + 180., [0.; 3]);
                if top {
                    draw.rotate_about([1., 0., 0.], 90., [0.; 3]);
                }
                draw.scale([scale; 3]);
                draw.translate([0., 0., recess]);
                draw.item(&s, mod_api::ItemDisplayContext::Fixed, None, 0);
                draw.pop();
            }
            shop.config.stacks.into_iter().take(4).map(|e| e.0).collect()
        } else {
            DISPLAY.iter().filter_map(|k| filters::slot_load(h, n, k)).collect()
        };
        if items.is_empty() {
            return;
        }
        draw.push();
        draw.rotate_about([0., 1., 0.], 180. + angle, [0.5; 3]);
        for (i, s) in items.iter().enumerate() {
            draw.push();
            draw.translate([0.5, 3. / 16., 0.5]);
            if items.len() > 1 {
                let a = i as f32 * 360. / items.len() as f32 + 45.;
                draw.rotate_about([0., 1., 0.], a, [0.; 3]);
                draw.translate([0., if i % 2 == 0 { -0.005 } else { 0. }, 5. / 16.]);
                draw.rotate_about([0., 1., 0.], -a, [0.; 3]);
            }
            let block = beltinv::item_is_3d(h, &s.item().id(h), s.item());
            if !block {
                draw.rotate_about([0., 1., 0.], -angle, [0.; 3]);
            }
            beltinv::draw_stack(h, draw, s, block, 1, 0, crate::client::drawn_center(p), beltinv::Surface::Shown);
            draw.pop();
        }
        draw.pop();
    }
}

fn discard(host: HostSide, id: u128, entity: i32, hand: Hand) -> Option<InteractionResult> {
    if hand != Hand::Main || !package::sneaking(&host, entity) {
        return None;
    }
    if let HostSide::Server(h) = host {
        let player = h.player(id)?;
        let l = player.entity().level(h)?;
        let pos = player.entity().block_position(h)?;
        let _ = LivingRef::new(player.entity()).set_hand_item(h, hand, None);
        stocklink::status(h, id, "table_cloth.shopping_list_discarded", None);
        sound(h, l, IVec3::from_array(pos), "minecraft:item.book.page_turn", 1., 1.);
    }
    Some(InteractionResult::Success)
}
struct ListItem;
fn line(key: &str, color: &str) -> (Text, u32) {
    (Text::translate(format!("create.table_cloth.{key}"), vec![]).with_style(package::color(color)), 0)
}
#[mod_api::horizon_part]
impl mod_api::ItemPart for ListItem {
    fn use_item(&self, h: HostSide, e: &mut mod_api::UseItemEvent<'_>) -> Option<InteractionResult> {
        discard(h, e.player, e.player_entity_id, e.hand)
    }
    fn use_on(&self, h: HostSide, e: &mut mod_api::UseOnEvent<'_>) -> Option<InteractionResult> {
        discard(h, e.player, e.player_entity_id, e.hand)
    }
    fn tooltip(&self, h: &dyn ClientHost, e: &mut mod_api::TooltipEvent<'_>) {
        if let Some(list) = List::read(e.stack)
            && let Some(l) = h.local_player().and_then(|p| p.entity().level(h))
            && let Some((order, cost)) = list.bake(h, l, None, None)
        {
            for (s, color) in [(&order, "gray"), (&cost, "yellow")] {
                if color == "yellow" {
                    e.lines.push((Text::literal(""), 0));
                    e.lines.push(line("total_cost", "gold"));
                }
                for b in stockticker::by_count(s) {
                    if let Some(item) = b.stack {
                        e.lines.push((Text::literal(format!("{} x{}", h.hover_name(&item), b.count)).with_style(package::color(color)), 0));
                    }
                }
            }
        }
        e.lines.push(line("hand_to_shop_keeper", "gray"));
        e.lines.push(line("sneak_click_discard", "dark_gray"));
    }
}
struct ClothItem;
#[mod_api::horizon_part]
impl mod_api::ItemPart for ClothItem {
    fn on_block_placed_by(&self, h: &mut dyn ServerHost, e: &mut mod_api::OnBlockPlacedByEvent<'_>) {
        if let Some(user) = e.placer
            && let Some(l) = user.entity().level(h)
        {
            place(h, l, IVec3::from_array(e.pos), user, e.stack)
        }
    }
    fn tooltip(&self, h: &dyn ClientHost, e: &mut mod_api::TooltipEvent<'_>) {
        if let Some(Tag::Compound(c)) = package::own(e.stack, requester::AUTO) {
            e.lines.push(line("shop_configured", "gold"));
            for (s, n) in requester::Config::read(h, &c).stacks {
                e.lines.push((Text::literal(format!("{} x{n}", h.hover_name(&s))).with_style(package::color("gray")), 0));
            }
        }
    }
}
pub(crate) fn register(r: &mut dyn Registrar) {
    let ids = COLORS.map(|c| format!("create:{c}_table_cloth"));
    let refs = ids.each_ref().map(String::as_str);
    let ty = r.block_entity_type("create:table_cloth").blocks(&refs).build();
    if let Err(e) = r.block_entity_part(&ty, Cloth) {
        eprintln!("physblock: table cloths: {e:?}");
    }
    for id in refs {
        let key = r.block_key(id);
        r.block_container(
            &key,
            mod_api::ModContainer { slots: 4, faces: std::array::from_fn(|_| vec![]), inputs: vec![], outputs: vec![], menu: None },
        );
        let item = r.item_key(id);
        r.item_part(item, ClothItem);
    }
    let item = r.item_key(LIST);
    r.item_part(item, ListItem);
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn original_price_filter_size_and_depth_are_not_product_display_pose() {
        assert_eq!(price_icon_transform(true, false), (0.5078125, 0.));
        assert_eq!(price_icon_transform(false, false), (0.2578125, -0.15));
        assert_eq!(price_icon_transform(true, true), (0.5078125, -0.1));
        assert_eq!(price_icon_transform(false, true), (0.2578125, -0.25));
    }
    #[test]
    fn shopping_list() {
        let p = IVec3::new(31, -12, -314);
        let mut list = List { owner: 1, network: u128::MAX - 6, entries: vec![] };
        assert!(list.add(p, 2));
        assert!(list.add(p, 2));
        assert!(!list.add(p, 2));
        assert!(list.add(p + IVec3::X, 1));
        assert!(!list.add(p, 1));
        assert_eq!(list.entries, vec![(p, 1), (p + IVec3::X, 1)]);
        assert_eq!(List::decode(&list.encode()), Some(list));
    }
    #[test]
    fn cloth_clicks() {
        let s = "create:white_table_cloth[entity=false]";
        assert!(!takes(s, "", false, false));
        assert!(takes(s, "minecraft:iron_ingot", false, false));
        assert!(!takes(s, "create:black_table_cloth", true, false));
        assert!(!takes(s, "minecraft:stone", false, true));
    }
}
