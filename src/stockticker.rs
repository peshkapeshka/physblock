//! Create (MIT) — PackageOrderRequestPacket, StockTickerInteractionHandler, StockCheckingBlockEntity, StockKeeperRequestScreen (включая stockticker_client.rs).
//! Складской тикер Create (`StockTickerBlock`, `StockTickerBlockEntity`,
//! `StockTickerInteractionHandler`, `StockKeeperRequestScreen`, `StockKeeperCategoryScreen`
//! и их пакеты), включая `StockTickerBlockEntity.isKeeperPresent` для сидений и горелки.
//! Порт из Create (MIT, см. THIRD_PARTY_NOTICES.md).
//!
//! Окна — свои экраны мода (`mod_screen_open`): у Horizon нет «неактивных» слотов меню,
//! поэтому окно категорий само рисует инвентарь игрока и шлёт клики серверу.

use super::*;
use crate::summary::{Big, Summary};
use mod_api::{ClientHost, Compound, DrawContext, HostTransaction, InteractionResult, ItemStack, PayloadCodec, Tag, Text};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

pub(crate) const TICKER: &str = "create:stock_ticker";
pub(crate) const BE_TYPE: &str = "create:stock_ticker";
/// `receivedPayments = new SmartInventory(27, this, 64, false)`.
pub(crate) const PAYMENTS: usize = 27;

// ───────────────────────── общее ─────────────────────────

fn level_by(host: &dyn Host, dim: &str) -> Option<LevelRef> {
    level_of(host, dim)
}

fn state_of(host: &dyn Host, level: LevelRef, p: IVec3) -> String {
    level.block_state(host, p.to_array()).and_then(|b| host.block_state_string(b)).unwrap_or_default()
}

fn is_ticker(host: &dyn Host, level: LevelRef, p: IVec3) -> bool {
    kinetics::block_of(&state_of(host, level, p)) == TICKER
}

fn get<'a>(c: &'a Compound, k: &str) -> Option<&'a Tag> {
    c.get(&k.into())
}

fn kind_of(host: &dyn Host, e: EntityRef) -> String {
    e.kind(host).map(|k| k.id(host).to_string()).unwrap_or_default()
}

const HORIZONTAL: [IVec3; 4] = [IVec3::new(0, 0, -1), IVec3::new(0, 0, 1), IVec3::new(-1, 0, 0), IVec3::new(1, 0, 0)];

/// `FilterItem` (фильтр списком и фильтр атрибутов).
fn is_filter(host: &dyn Host, s: &ItemStack) -> bool {
    crate::filters::is_filter_item(host, s)
}

/// `StockTickerBlockEntity.isKeeperPresent`: соседнее занятое сиденье или BlazeBurner BE.
pub(crate) fn is_keeper_present(host: &dyn Host, level: LevelRef, pos: IVec3) -> bool {
    for y in [0, 1] {
        for side in HORIZONTAL {
            let seat = pos - IVec3::new(0, y, 0) + side;
            if crate::seat::seats_at(host, level, seat).into_iter().any(|s| !s.passengers(host).unwrap_or_default().is_empty()) {
                return true;
            }
            if y == 0 && is_burner_keeper(host, level, pos + side) {
                return true;
            }
        }
    }
    false
}

/// `AllBlockEntityTypes.HEATER.is(level.getBlockEntity(pos))`.
pub(crate) fn is_burner_keeper(host: &dyn Host, level: LevelRef, pos: IVec3) -> bool {
    // В Create newBlockEntity возвращает null у пустой клетки. Horizon даёт
    // один тип сущности всем состояниям, поэтому проверяем наличие всполоха.
    let state = state_of(host, level, pos);
    crate::kinetics::block_of(&state) == crate::burner::BURNER && crate::burner::heat_of(&state) != 0
}

pub(crate) fn burner_keeper_at(host: &dyn Host, level: LevelRef, pos: IVec3) -> Option<IVec3> {
    HORIZONTAL.into_iter().map(|side| pos + side).find(|&at| is_burner_keeper(host, level, at))
}

/// Кладовщик тикера (`StockKeeperRequestScreen`: первый седок сиденья рядом).
pub(crate) fn keeper_of(host: &dyn Host, level: LevelRef, pos: IVec3, client: bool) -> Option<EntityRef> {
    let mut found = None;
    for y in [0, 1] {
        for side in HORIZONTAL {
            let seat = pos - IVec3::new(0, y, 0) + side;
            for s in crate::seat::seats_in(host, level, seat, client) {
                if let Some(first) = crate::seat::riders(host, s, client).first()
                    && (client || host.living(*first).is_some())
                {
                    found = Some(*first);
                }
            }
        }
    }
    found
}

/// `StockTickerInteractionHandler.getStockTickerPosition`.
fn ticker_of_keeper(host: &dyn Host, e: EntityRef, client: bool) -> Option<IVec3> {
    if !crate::seat::on_seat(host, e, client) || host.living(e).is_none() || kind_of(host, e) == crate::pkgentity::KIND {
        return None;
    }
    let level = e.level(host)?;
    let pos = IVec3::from_array(e.block_position(host)?);
    let mut stations = 0;
    let mut target = None;
    for d in HORIZONTAL {
        for y in [0, 1] {
            let p = pos + d + IVec3::new(0, y, 0);
            if !is_ticker(host, level, p) {
                continue;
            }
            target = Some(p);
            stations += 1;
        }
    }
    if stations != 1 {
        return None;
    }
    target
}

fn tr(host: &dyn ClientHost, key: &str) -> String {
    host.translate(key).unwrap_or_else(|| key.to_owned())
}

fn colored(t: Text, color: &str) -> Text {
    let mut st = mod_api::text::TextStyle::default();
    st.color = Some(color.into());
    t.with_style(st)
}

fn status(host: &mut dyn ServerHost, player: mod_api::PlayerRef, key: &str, color: Option<&str>) {
    let mut t = Text::translate(format!("create.{key}"), Vec::new());
    if let Some(c) = color {
        t = colored(t, c);
    }
    let _ = player.action_bar(host, t);
}

/// Данные тикера в блок-сущности (`write`/`read`).
#[derive(Clone, Default)]
struct Data {
    address: String,
    /// `categories`: фильтры (пустая категория — `None`).
    categories: Vec<Option<ItemStack>>,
    /// `hiddenCategoriesByPlayer`.
    hidden: Vec<(u128, Vec<i32>)>,
}

fn read_data(host: &dyn Host, nbt: &Compound) -> Data {
    let mut d = Data { address: match get(nbt, "PreviousAddress") {
        Some(Tag::String(s)) => s.to_string_lossy(),
        _ => String::new(),
    }, ..Default::default() };
    if let Some(Tag::List(l)) = get(nbt, "Categories") {
        for t in l.iter() {
            let s = match t {
                Tag::Compound(c) if !c.is_empty() => ItemStack::from_nbt(host, c),
                _ => None,
            };
            // `categories.removeIf(!isEmpty && !(FilterItem))`.
            if s.as_ref().is_some_and(|s| !is_filter(host, s)) {
                continue;
            }
            d.categories.push(s);
        }
    }
    if let Some(Tag::List(l)) = get(nbt, "HiddenCategories") {
        for t in l.iter() {
            let Tag::Compound(c) = t else { continue };
            let Some(id) = crate::stocklink::uuid_from(get(c, "Id")) else { continue };
            let idx = match get(c, "Indices") {
                Some(Tag::IntArray(a)) => a.to_vec(),
                _ => Vec::new(),
            };
            d.hidden.push((id, idx));
        }
    }
    d
}

fn write_data(host: &dyn Host, nbt: &mut Compound, d: &Data) {
    nbt.insert("PreviousAddress".into(), Tag::String(d.address.as_str().into()));
    let cats: Vec<Tag> = d.categories.iter().map(|s| Tag::Compound(s.as_ref().and_then(|s| s.to_nbt(host)).unwrap_or_default())).collect();
    nbt.insert("Categories".into(), Tag::List(cats.into()));
    let hidden: Vec<Tag> = d
        .hidden
        .iter()
        .map(|(id, idx)| {
            let mut c = Compound::new();
            c.insert("Id".into(), crate::stocklink::uuid_tag(*id));
            c.insert("Indices".into(), Tag::IntArray(idx.clone().into()));
            Tag::Compound(c)
        })
        .collect();
    nbt.insert("HiddenCategories".into(), Tag::List(hidden.into()));
}

fn data_at(host: &dyn ServerHost, level: LevelRef, pos: IVec3) -> Data {
    host.block_entity(level, pos.to_array()).and_then(|be| be.data(host)).map(|n| read_data(host, &n)).unwrap_or_default()
}

/// `notifyUpdate`: записать данные в блок-сущность.
fn store(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, d: &Data) {
    let Some(be) = host.block_entity(level, pos.to_array()) else { return };
    let mut c = Compound::new();
    write_data(&*host, &mut c, d);
    let _ = be.merge_data(host, c);
    server(|s| {
        if let Some(dim) = level.dimension().id(&*host) {
            s.cats.insert((dim, pos.to_array()), d.categories.clone());
        }
    });
    host.block_entity_sync(pos.to_array());
}

// ───────────────────────── сервер ─────────────────────────

#[derive(Default)]
struct Server {
    /// Тикеры и их фильтры категорий: для `destroy` (выпадают фильтры).
    cats: HashMap<(String, [i32; 3]), Vec<Option<ItemStack>>>,
    /// `activeLinks` по тикерам.
    active: HashMap<(String, [i32; 3]), i32>,
    /// Окно категорий игрока: тикер, слот-посредник, курсор.
    sessions: HashMap<u128, Session>,
    acts: Vec<(u128, TickerAct)>,
    opens: Vec<(u128, String, IVec3)>,
}

struct Session {
    dim: String,
    pos: IVec3,
    proxy: Option<ItemStack>,
    carried: Option<ItemStack>,
}

static SERVER: Mutex<Option<Server>> = Mutex::new(None);

fn server<R>(f: impl FnOnce(&mut Server) -> R) -> R {
    let mut g = SERVER.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Server::default))
}

pub(crate) fn clear_server() {
    *SERVER.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// Сервер → клиент.
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct TickerMsg {
    pub kind: u8,
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub flag_a: bool,
    pub flag_b: bool,
    pub text: String,
    pub ints: Vec<i32>,
    pub items: Vec<Vec<u8>>,
    pub counts: Vec<i32>,
    pub names: Vec<String>,
    pub value: i32,
    /// Фильтры категорий (имена считает клиент: `getHoverName`).
    pub extra: Vec<Vec<u8>>,
}

/// Открыть окно заказа: `flag_a` — админ, `flag_b` — сеть заперта, `text` — адрес,
/// `ints` — скрытые категории игрока.
const M_OPEN_REQUEST: u8 = 1;
/// `LogisticalStockResponsePacket`: часть запасов (`flag_a` — последняя), `ints` — категория
/// каждой записи, `names` — имена категорий, `value` — `activeLinks`.
const M_STOCK: u8 = 2;
/// Открыть окно категорий: `items` — фильтры категорий.
const M_OPEN_CATEGORIES: u8 = 3;
/// Окно категорий: инвентарь (36), курсор, слот-посредник.
const M_CAT_SYNC: u8 = 4;
/// Закрыть окно тикера (`stillValid` не выполнено).
const M_CLOSE: u8 = 5;

/// Клиент → сервер.
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct TickerAct {
    pub kind: u8,
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub a: i32,
    pub b: i32,
    pub flag: bool,
    pub text: String,
    pub ints: Vec<i32>,
    pub items: Vec<Vec<u8>>,
    pub counts: Vec<i32>,
    /// `A_ORDER`: раскладки верстака по девять клеток, сколько раз каждая — в `ints`.
    pub crafts: Vec<Vec<u8>>,
}

/// `LogisticalStockRequestPacket`.
const A_STOCK: u8 = 1;
/// `PackageOrderRequestPacket`: `items`/`counts` — заказ, `text` — адрес.
const A_ORDER: u8 = 2;
/// `StockKeeperLockPacket`.
const A_LOCK: u8 = 3;
/// `StockKeeperCategoryHidingPacket`.
const A_HIDE: u8 = 4;
/// `StockKeeperCategoryEditPacket`.
const A_CAT_EDIT: u8 = 5;
/// `StockKeeperCategoryRefundPacket`.
const A_REFUND: u8 = 6;
/// `GhostItemSubmitPacket` (слот-посредник окна категорий).
const A_GHOST: u8 = 7;
/// Клик в окне категорий: `a` — слот (0 — посредник, 1.. — инвентарь как в меню), `b` — кнопка,
/// `ints[0]` — вид клика.
const A_CLICK: u8 = 8;
/// Раскладка перетаскиванием: `a` — вид, `ints` — слоты.
const A_DRAG: u8 = 9;
/// Окно категорий закрыто.
const A_CAT_CLOSE: u8 = 10;

pub(crate) static TO_CLIENT: OnceLock<mod_api::ToClient<TickerMsg>> = OnceLock::new();
pub(crate) static TO_SERVER: OnceLock<mod_api::ToServer<TickerAct>> = OnceLock::new();

pub(crate) fn queue(player: u128, act: TickerAct) {
    server(|s| {
        if s.acts.len() < 256 {
            s.acts.push((player, act));
        }
    });
}

fn msg(kind: u8, pos: IVec3) -> TickerMsg {
    TickerMsg { kind, x: pos.x, y: pos.y, z: pos.z, flag_a: false, flag_b: false, text: String::new(), ints: Vec::new(), items: Vec::new(), counts: Vec::new(), names: Vec::new(), value: 0, extra: Vec::new() }
}

fn send(host: &mut dyn ServerHost, player: mod_api::PlayerRef, m: &TickerMsg) {
    if let Some(tok) = TO_CLIENT.get() {
        let _ = tok.send(host, player, m);
    }
}

fn freq_of(dim: &str, pos: IVec3) -> Option<u128> {
    crate::stocklink::freq_at(dim, pos)
}

/// `StockTickerBlockEntity.getRecentSummary` (и `activeLinks`).
pub(crate) fn recent_summary(host: &mut dyn ServerHost, dim: &str, pos: IVec3) -> Summary {
    let Some(freq) = freq_of(dim, pos) else { return Summary::default() };
    let s = crate::stocklink::summary_of_network(host, freq, false);
    server(|sv| sv.active.insert((dim.to_owned(), pos.to_array()), s.contributing_links));
    s
}

/// `InventorySummary.getStacksByCount`: по убыванию количества (сортировка устойчивая, как
/// `List.sort`).
pub(crate) fn by_count(s: &Summary) -> Vec<Big> {
    let mut v: Vec<Big> = s.items.iter().filter(|b| b.stack.is_some()).cloned().collect();
    v.sort_by(|a, b| b.count.cmp(&a.count));
    v
}

/// `InventorySummary.divideAndSendTo` + `StockTickerBlockEntity.receiveStockPacket`:
/// записи частями по 100; категории (первый подходящий фильтр) считаются здесь.
fn divide_and_send(host: &mut dyn ServerHost, player: mod_api::PlayerRef, dim: &str, level: LevelRef, pos: IVec3) {
    let summary = recent_summary(host, dim, pos);
    let stacks = by_count(&summary);
    let data = data_at(&*host, level, pos);
    let cats: Vec<Vec<u8>> = data.categories.iter().map(|c| crate::filters::encode(&*host, c.as_ref())).collect();
    let active = server(|s| s.active.get(&(dim.to_owned(), pos.to_array())).copied().unwrap_or(0));
    let mut cat_of: Vec<i32> = Vec::with_capacity(stacks.len());
    for b in &stacks {
        let st = b.stack.as_ref().expect("непустой");
        let mut idx = data.categories.len() as i32;
        for (i, f) in data.categories.iter().enumerate() {
            let Some(f) = f else { continue };
            if crate::filters::test(&*host, level, Some(f), st) {
                idx = i as i32;
                break;
            }
        }
        cat_of.push(idx);
    }
    let mut start = 0;
    loop {
        let end = (start + 100).min(stacks.len());
        let mut m = msg(M_STOCK, pos);
        m.flag_a = end == stacks.len();
        m.extra = cats.clone();
        m.value = active;
        for (i, b) in stacks[start..end].iter().enumerate() {
            m.items.push(crate::filters::encode(&*host, b.stack.as_ref()));
            m.counts.push(b.count);
            m.ints.push(cat_of[start + i]);
        }
        send(host, player, &m);
        if end >= stacks.len() {
            break;
        }
        start = end;
    }
}

/// `StockTickerInteractionHandler.interactWithLogisticsManagerAt` (без списка покупок).
fn open_request(host: &mut dyn ServerHost, player: mod_api::PlayerRef, dim: &str, level: LevelRef, pos: IVec3) {
    let Some(freq) = freq_of(dim, pos) else { return };
    let me = player.uuid();
    if let Some(item) = mod_api::LivingRef::new(player.entity()).hand_item(host, mod_api::Hand::Main)
        && item.item().id(host) == crate::shop::LIST {
        crate::shop::checkout(host, player, level, pos, freq, &item);
        return;
    }
    if !crate::stocklink::may_interact(freq, me) {
        status(host, player, "stock_keeper.locked", Some("red"));
        return;
    }
    let show_lock = crate::stocklink::may_administrate(freq, me) && crate::stocklink::is_lockable(freq);
    let locked = crate::stocklink::is_locked(freq);
    let data = data_at(&*host, level, pos);
    let mut m = msg(M_OPEN_REQUEST, pos);
    if let Some(item) = mod_api::LivingRef::new(player.entity()).hand_item(host,mod_api::Hand::Main)
        && crate::requester::programmable(&item.item().id(host)) {
        m.extra.push(crate::filters::encode(host,Some(&item)));
    }
    m.flag_a = show_lock;
    m.flag_b = locked;
    m.text = data.address.clone();
    m.ints = data.hidden.iter().find(|(u, _)| *u == me).map(|(_, v)| v.clone()).unwrap_or_default();
    send(host, player, &m);
    divide_and_send(host, player, dim, level, pos);
}

/// `canInteractWithBlock(pos, range)`: от глаз до блока не дальше досягаемости + `range`.
fn can_interact(host: &dyn ServerHost, player: mod_api::PlayerRef, pos: IVec3, range: f64) -> bool {
    let Some(eye) = player.entity().eye_position(host) else { return false };
    if crate::plot::in_area(pos.x, pos.z) {
        return crate::plot::seen_center(pos).distance(glam_d(eye)) < 5.0 + range;
    }
    let e = glam_d(eye);
    let lo = pos.as_dvec3();
    let hi = lo + 1.0;
    let c = e.clamp(lo, hi);
    c.distance(e) < 4.5 + range
}

fn glam_d(a: [f64; 3]) -> DVec3 {
    DVec3::new(a[0], a[1], a[2])
}

/// `BlockEntityConfigurationPacket.handle`: зритель и приключенец не настраивают; блок
/// загружен, рядом и это тикер.
fn config_ok(host: &dyn ServerHost, player: mod_api::PlayerRef, level: LevelRef, pos: IVec3, range: f64) -> bool {
    if player.is_spectator(host).unwrap_or(false) || !player.may_build(host).unwrap_or(true) {
        return false;
    }
    can_interact(host, player, pos, range) && is_ticker(host, level, pos)
}

fn decode_all(host: &dyn Host, items: &[Vec<u8>]) -> Vec<Option<ItemStack>> {
    items.iter().map(|b| crate::filters::decode(host, b)).collect()
}

/// Тик сервера: пакеты клиентов, открытия окон, проверки окон категорий, выпавшие тикеры.
/// Содержимое хранилищ игра отдаёт только в тике их измерения, поэтому каждое разбирает своё.
pub(crate) fn server_tick(host: &mut dyn ServerHost, here: LevelRef) {
    let dim_now = host.dimension();
    let at_home = |host: &dyn ServerHost, u: u128| host.player(u).and_then(|p| p.entity().level(host)).is_none_or(|l| l == here);
    let (acts, opens): (Vec<_>, Vec<_>) = server(|s| {
        (s.acts.extract_if(.., |(u, _)| at_home(&*host, *u)).collect(), s.opens.extract_if(.., |(_, d, _)| d == dim_now).collect())
    });
    for (player, dim, pos) in opens {
        let Some(p) = host.player(player) else { continue };
        let Some(level) = level_by(&*host, &dim) else { continue };
        open_request(host, p, &dim, level, pos);
    }
    for (player, a) in acts {
        let Some(p) = host.player(player) else { continue };
        let Some(level) = p.entity().level(&*host) else { continue };
        let Some(dim) = level.dimension().id(&*host) else { continue };
        let pos = IVec3::new(a.x, a.y, a.z);
        apply(host, p, &dim, level, pos, a);
    }
    // `StockKeeperCategoryMenu.stillValid`: тикер на месте и рядом (+4).
    let sess: Vec<(u128, String, IVec3)> = server(|s| s.sessions.iter().map(|(u, s)| (*u, s.dim.clone(), s.pos)).collect());
    for (u, dim, pos) in sess {
        let ok = host.player(u).is_some_and(|p| {
            level_by(&*host, &dim).is_some_and(|l| is_ticker(&*host, l, pos)) && can_interact(&*host, p, pos, 4.0) && p.entity().level(&*host).and_then(|l| l.dimension().id(&*host)).as_deref() == Some(&dim)
        });
        if !ok {
            if let Some(p) = host.player(u) {
                send(host, p, &msg(M_CLOSE, pos));
            }
            close_categories(host, u);
        }
    }
    // `destroy`: фильтры категорий выпадают на месте тикера.
    let gone: Vec<((String, [i32; 3]), Vec<Option<ItemStack>>)> = {
        let keys: Vec<(String, [i32; 3])> = server(|s| s.cats.keys().cloned().collect());
        let mut out = Vec::new();
        for k in keys.into_iter().filter(|k| k.0 == dim_now) {
            let Some(level) = level_by(&*host, &k.0) else { continue };
            let p = IVec3::from_array(k.1);
            if level.is_loaded(&*host, k.1) && !is_ticker(&*host, level, p) {
                if let Some(c) = server(|s| s.cats.remove(&k)) {
                    out.push((k, c));
                }
            }
        }
        out
    };
    for ((dim, p), cats) in gone {
        let Some(level) = level_by(&*host, &dim) else { continue };
        server(|s| s.active.remove(&(dim.clone(), p)));
        for f in cats.into_iter().flatten() {
            if !is_filter(&*host, &f) {
                continue;
            }
            // `Containers.dropItemStack(level, x, y, z, stack)`.
            let _ = level.spawn_item(host, p[0] as f64 + 0.5, p[1] as f64 + 0.5, p[2] as f64 + 0.5, f, 10);
        }
    }
}

fn apply(host: &mut dyn ServerHost, p: mod_api::PlayerRef, dim: &str, level: LevelRef, pos: IVec3, a: TickerAct) {
    match a.kind {
        A_STOCK => {
            // `maxRange` 4096.
            if !config_ok(&*host, p, level, pos, 4096.0) {
                return;
            }
            divide_and_send(host, p, dim, level, pos);
        }
        A_ORDER => {
            if !config_ok(&*host, p, level, pos, 20.0) {
                return;
            }
            let mut stacks = Vec::new();
            for (b, n) in a.items.iter().zip(a.counts.iter()) {
                if let Some(s) = crate::filters::decode(&*host, b)
                    && *n > 0
                {
                    stacks.push((s, *n));
                }
            }
            let address: String = a.text.chars().take(25).collect();
            if a.flag {
                if let Some(freq) = freq_of(dim,pos).filter(|&f| crate::stocklink::may_interact(f,p.uuid())) {
                    crate::requester::program(host,level,p,pos,dim,freq,stacks,address);
                }
                return;
            }
            if !stacks.is_empty() {
                crate::sounds::play(host, level, "create:stock_ticker_request", (pos.as_dvec3() + 0.5).to_array(), mod_api::SoundSource::Blocks, 1.0, 1.0);
                crate::stocklink::queue_effect(dim, pos);
                crate::advancements::award(host, p, crate::advancements::Builtin::StockTicker);
            }
            // `StockTickerBlockEntity.broadcastPackageRequest`: и адрес запомнить.
            if let Some(freq) = freq_of(dim, pos) {
                let order = with_crafts(&*host, order_of(&*host, &stacks), &a);
                crate::stocklink::broadcast_package_request(host, freq, crate::stocklink::RequestType::Player, &order, None, &address);
            }
            let mut d = data_at(&*host, level, pos);
            d.address = address;
            store(host, level, pos, &d);
        }
        A_LOCK => {
            if !config_ok(&*host, p, level, pos, 20.0) {
                return;
            }
            let Some(freq) = freq_of(dim, pos) else { return };
            if !crate::stocklink::may_administrate(freq, p.uuid()) {
                return;
            }
            crate::stocklink::set_locked(freq, a.flag);
        }
        A_HIDE => {
            if !config_ok(&*host, p, level, pos, 20.0) {
                return;
            }
            let mut d = data_at(&*host, level, pos);
            let me = p.uuid();
            d.hidden.retain(|(u, _)| *u != me);
            if !a.ints.is_empty() {
                d.hidden.push((me, a.ints.clone()));
            }
            store(host, level, pos, &d);
        }
        A_CAT_EDIT => {
            if !config_ok(&*host, p, level, pos, 20.0) {
                return;
            }
            let mut d = data_at(&*host, level, pos);
            d.categories = decode_all(&*host, &a.items);
            store(host, level, pos, &d);
        }
        A_REFUND => {
            if !config_ok(&*host, p, level, pos, 20.0) {
                return;
            }
            if let Some(f) = a.items.first().and_then(|b| crate::filters::decode(&*host, b))
                && is_filter(&*host, &f)
            {
                give_back(host, p, f);
            }
        }
        A_GHOST => {
            let item = a.items.first().and_then(|b| crate::filters::decode(&*host, b));
            if item.as_ref().is_some_and(|s| !is_filter(&*host, s)) {
                return;
            }
            let me = p.uuid();
            server(|s| {
                if let Some(ses) = s.sessions.get_mut(&me) {
                    ses.proxy = item;
                }
            });
            sync_categories(host, p);
        }
        A_CLICK => {
            let ty = a.ints.first().copied().unwrap_or(0);
            cat_click(host, p, a.a, a.b, ty);
            sync_categories(host, p);
        }
        A_DRAG => {
            cat_drag(host, p, a.a, &a.ints);
            sync_categories(host, p);
        }
        A_CAT_CLOSE => close_categories(host, p.uuid()),
        _ => {}
    }
}

/// `PackageOrderWithCrafts.simple(stacks)`.
pub(crate) fn order_of(host: &dyn Host, stacks: &[(ItemStack, i32)]) -> crate::stocklink::Order {
    let mut entries = Vec::new();
    for (s, n) in stacks {
        let mut c = Compound::new();
        c.insert("item_stack".into(), Tag::Compound(crate::summary::with_count(s, 1).to_nbt(host).unwrap_or_default()));
        c.insert("count".into(), Tag::Int(*n));
        entries.push(Tag::Compound(c));
    }
    let mut ordered = Compound::new();
    ordered.insert("entries".into(), Tag::List(entries.into()));
    let mut ctx = Compound::new();
    ctx.insert("ordered_stacks".into(), Tag::Compound(ordered));
    ctx.insert("ordered_crafts".into(), Tag::List(Vec::<Tag>::new().into()));
    crate::stocklink::Order { stacks: stacks.to_vec(), context: Tag::Compound(ctx) }
}

/// `PackageOrderWithCrafts(orderedStacks, craftList)`.
fn with_crafts(host: &dyn Host, mut order: crate::stocklink::Order, a: &TickerAct) -> crate::stocklink::Order {
    let crafts: Vec<Tag> = a
        .crafts
        .chunks_exact(9)
        .zip(&a.ints)
        .filter(|(_, n)| **n > 0)
        .map(|(cells, n)| {
            let entry = |b: &Vec<u8>| {
                let s = crate::filters::decode(host, b).and_then(|s| crate::summary::with_count(&s, 1).to_nbt(host));
                let mut c = Compound::new();
                c.insert("item_stack".into(), Tag::Compound(s.unwrap_or_default()));
                c.insert("count".into(), Tag::Int(1));
                Tag::Compound(c)
            };
            let mut pattern = Compound::new();
            pattern.insert("entries".into(), Tag::List(cells.iter().map(entry).collect::<Vec<_>>().into()));
            let mut craft = Compound::new();
            craft.insert("pattern".into(), Tag::Compound(pattern));
            craft.insert("count".into(), Tag::Int(*n));
            Tag::Compound(craft)
        })
        .collect();
    if let Tag::Compound(c) = &mut order.context {
        c.insert("ordered_crafts".into(), Tag::List(crafts.into()));
    }
    order
}

/// `Inventory.placeItemBackInInventory`: в инвентарь, что не влезло — под ноги.
pub(crate) fn give_back(host: &mut dyn ServerHost, p: mod_api::PlayerRef, s: ItemStack) {
    if p.give_stack(host, s.clone()).is_err() {
        let _ = p.drop_stack(host, s, false);
    }
}

// ───────────────────────── окно категорий: слоты ─────────────────────────

const CLICK_PICKUP: i32 = 0;
const CLICK_QUICK_MOVE: i32 = 1;
const CLICK_SWAP: i32 = 2;
const CLICK_CLONE: i32 = 3;
const CLICK_THROW: i32 = 4;
const CLICK_PICKUP_ALL: i32 = 6;
const SLOT_OUTSIDE: i32 = -999;

/// Слот меню (1..=36: `addPlayerSlots` — рюкзак, потом хотбар) → номер в `Inventory`.
fn menu_to_inv(slot: i32) -> Option<u32> {
    match slot - 1 {
        s @ 0..27 => Some(s as u32 + 9),
        s @ 27..36 => Some(s as u32 - 27),
        _ => None,
    }
}

fn inv_get(host: &dyn ServerHost, p: mod_api::PlayerRef, i: u32) -> Option<ItemStack> {
    p.inventory_slots(host).unwrap_or_default().into_iter().find(|(n, s)| *n == i && s.count() > 0).map(|(_, s)| s)
}

fn with_n(s: &ItemStack, n: u32) -> Option<ItemStack> {
    (n > 0).then(|| crate::summary::with_count(s, n))
}

fn slot_get(host: &dyn ServerHost, p: mod_api::PlayerRef, slot: i32) -> Option<ItemStack> {
    if slot == 0 {
        return server(|s| s.sessions.get(&p.uuid()).and_then(|x| x.proxy.clone()));
    }
    inv_get(host, p, menu_to_inv(slot)?)
}

fn slot_set(host: &mut dyn ServerHost, p: mod_api::PlayerRef, slot: i32, v: Option<ItemStack>) {
    let v = v.filter(|s| s.count() > 0);
    if slot == 0 {
        server(|s| {
            if let Some(x) = s.sessions.get_mut(&p.uuid()) {
                x.proxy = v;
            }
        });
        return;
    }
    if let Some(i) = menu_to_inv(slot) {
        let _ = p.set_inventory_slot(host, i, v);
    }
}

/// `InactiveItemHandlerSlot.mayPlace`: только фильтры.
fn may_place(host: &dyn Host, slot: i32, s: &ItemStack) -> bool {
    slot != 0 || is_filter(host, s)
}

/// `Slot.getMaxStackSize(stack)`: посредник — 64 (`ItemStackHandler`), инвентарь — 99.
fn slot_max(host: &dyn Host, slot: i32, s: &ItemStack) -> u32 {
    let m = crate::filters::max_stack(host, s);
    if slot == 0 { m.min(64) } else { m.min(99) }
}

fn carried(p: mod_api::PlayerRef) -> Option<ItemStack> {
    server(|s| s.sessions.get(&p.uuid()).and_then(|x| x.carried.clone()))
}

fn set_carried(p: mod_api::PlayerRef, c: Option<ItemStack>) {
    server(|s| {
        if let Some(x) = s.sessions.get_mut(&p.uuid()) {
            x.carried = c.filter(|c| c.count() > 0);
        }
    });
}

fn same(a: &ItemStack, b: &ItemStack) -> bool {
    crate::summary::same(a, b)
}

/// `AbstractContainerMenu.moveItemStackTo`.
fn move_to(host: &mut dyn ServerHost, p: mod_api::PlayerRef, mut st: ItemStack, slots: &[i32]) -> Option<ItemStack> {
    if crate::filters::max_stack(&*host, &st) > 1 {
        for &s in slots {
            if st.count() == 0 {
                break;
            }
            let Some(t) = slot_get(&*host, p, s) else { continue };
            if !same(&t, &st) {
                continue;
            }
            let max = slot_max(&*host, s, &t);
            if t.count() >= max {
                continue;
            }
            let add = (max - t.count()).min(st.count());
            slot_set(host, p, s, with_n(&t, t.count() + add));
            st = crate::summary::with_count(&st, st.count() - add);
        }
    }
    if st.count() > 0 {
        for &s in slots {
            if slot_get(&*host, p, s).is_some() || !may_place(&*host, s, &st) {
                continue;
            }
            let put = st.count().min(slot_max(&*host, s, &st));
            slot_set(host, p, s, with_n(&st, put));
            st = crate::summary::with_count(&st, st.count() - put);
            break;
        }
    }
    (st.count() > 0).then_some(st)
}

/// `AbstractContainerMenu.doClick` для `StockKeeperCategoryMenu`.
fn cat_click(host: &mut dyn ServerHost, p: mod_api::PlayerRef, slot: i32, button: i32, ty: i32) {
    if server(|s| !s.sessions.contains_key(&p.uuid())) {
        return;
    }
    let cur = carried(p);
    if slot == SLOT_OUTSIDE {
        if (ty == CLICK_PICKUP || ty == CLICK_QUICK_MOVE) && let Some(c) = cur {
            if button == 0 {
                set_carried(p, None);
                let _ = p.drop_stack(host, c, true);
            } else {
                set_carried(p, with_n(&c, c.count() - 1));
                let _ = p.drop_stack(host, crate::summary::with_count(&c, 1), true);
            }
        }
        return;
    }
    if !(0..=36).contains(&slot) {
        return;
    }
    let item = slot_get(&*host, p, slot);
    match ty {
        CLICK_PICKUP => {
            if button != 0 && button != 1 {
                return;
            }
            match (item, cur) {
                (None, None) => {}
                (None, Some(c)) => {
                    if !may_place(&*host, slot, &c) {
                        return;
                    }
                    let n = if button == 0 { c.count() } else { 1 };
                    let put = n.min(slot_max(&*host, slot, &c));
                    slot_set(host, p, slot, with_n(&c, put));
                    set_carried(p, with_n(&c, c.count() - put));
                }
                (Some(it), None) => {
                    let n = if button == 0 { it.count().min(crate::filters::max_stack(&*host, &it)) } else { it.count().div_ceil(2) };
                    set_carried(p, with_n(&it, n));
                    slot_set(host, p, slot, with_n(&it, it.count() - n));
                }
                (Some(it), Some(c)) => {
                    if !may_place(&*host, slot, &c) {
                        return;
                    }
                    if same(&it, &c) {
                        let n = if button == 0 { c.count() } else { 1 };
                        let put = n.min(slot_max(&*host, slot, &c).saturating_sub(it.count()));
                        if put > 0 {
                            slot_set(host, p, slot, with_n(&it, it.count() + put));
                            set_carried(p, with_n(&c, c.count() - put));
                        }
                    } else if c.count() <= slot_max(&*host, slot, &c) {
                        slot_set(host, p, slot, Some(c));
                        set_carried(p, Some(it));
                    }
                }
            }
        }
        CLICK_QUICK_MOVE => {
            // `StockKeeperCategoryMenu.quickMoveStack`.
            let Some(it) = item else { return };
            let left = if slot == 0 {
                let order: Vec<i32> = (1..=36).rev().collect();
                move_to(host, p, it, &order)
            } else {
                move_to(host, p, it, &[0])
            };
            slot_set(host, p, slot, left);
        }
        CLICK_SWAP => {
            let hot = button as u32;
            if !(hot < 9 || hot == 40) || cur.is_some() {
                return;
            }
            let src = inv_get(&*host, p, hot);
            match (src, item) {
                (None, None) => {}
                (None, Some(t)) => {
                    let _ = p.set_inventory_slot(host, hot, Some(t));
                    slot_set(host, p, slot, None);
                }
                (Some(s), None) => {
                    if !may_place(&*host, slot, &s) {
                        return;
                    }
                    let max = slot_max(&*host, slot, &s);
                    slot_set(host, p, slot, with_n(&s, s.count().min(max)));
                    let _ = p.set_inventory_slot(host, hot, with_n(&s, s.count().saturating_sub(max)));
                }
                (Some(s), Some(t)) => {
                    if !may_place(&*host, slot, &s) || s.count() > slot_max(&*host, slot, &s) {
                        return;
                    }
                    let _ = p.set_inventory_slot(host, hot, Some(t));
                    slot_set(host, p, slot, Some(s));
                }
            }
        }
        CLICK_CLONE => {
            if p.is_creative(&*host).unwrap_or(false) && cur.is_none() && let Some(it) = item {
                let max = crate::filters::max_stack(&*host, &it);
                set_carried(p, with_n(&it, max));
            }
        }
        CLICK_THROW => {
            if cur.is_some() {
                return;
            }
            let Some(it) = item else { return };
            let n = if button == 0 { 1 } else { it.count() };
            slot_set(host, p, slot, with_n(&it, it.count() - n));
            if let Some(d) = with_n(&it, n) {
                let _ = p.drop_stack(host, d, true);
            }
        }
        CLICK_PICKUP_ALL => {
            let Some(mut c) = cur else { return };
            if item.is_some() {
                return;
            }
            let max = crate::filters::max_stack(&*host, &c);
            let order: Vec<i32> = if button == 0 { (0..=36).collect() } else { (0..=36).rev().collect() };
            for pass in 0..2 {
                for &s in &order {
                    if c.count() >= max {
                        break;
                    }
                    let Some(t) = slot_get(&*host, p, s) else { continue };
                    if !same(&t, &c) || (pass == 0 && t.count() == crate::filters::max_stack(&*host, &t)) {
                        continue;
                    }
                    let take = t.count().min(max - c.count());
                    slot_set(host, p, s, with_n(&t, t.count() - take));
                    c = crate::summary::with_count(&c, c.count() + take);
                }
            }
            set_carried(p, Some(c));
        }
        _ => {}
    }
}

/// `QUICK_CRAFT`: раскладка с курсора.
fn cat_drag(host: &mut dyn ServerHost, p: mod_api::PlayerRef, ty: i32, slots: &[i32]) {
    let Some(c) = carried(p) else { return };
    if ty == 2 && !p.is_creative(&*host).unwrap_or(false) {
        return;
    }
    let mut targets: Vec<i32> = Vec::new();
    for &s in slots {
        if !(0..=36).contains(&s) || targets.contains(&s) || !may_place(&*host, s, &c) {
            continue;
        }
        if slot_get(&*host, p, s).as_ref().is_none_or(|t| same(t, &c)) {
            targets.push(s);
        }
    }
    if targets.is_empty() || (ty != 2 && targets.len() as u32 > c.count()) {
        return;
    }
    let n = targets.len() as u32;
    let mut left = c.count();
    for s in targets {
        let have = slot_get(&*host, p, s).map_or(0, |t| t.count());
        let place = match ty {
            0 => c.count() / n,
            1 => 1,
            _ => crate::filters::max_stack(&*host, &c),
        };
        let want = (have + place).min(slot_max(&*host, s, &c));
        let add = want.saturating_sub(have);
        let add = if ty == 2 { add } else { add.min(left) };
        if add == 0 {
            continue;
        }
        slot_set(host, p, s, with_n(&c, have + add));
        if ty != 2 {
            left -= add;
        }
    }
    set_carried(p, with_n(&c, left));
}

fn sync_categories(host: &mut dyn ServerHost, p: mod_api::PlayerRef) {
    let Some((pos, proxy, cur)) = server(|s| s.sessions.get(&p.uuid()).map(|x| (x.pos, x.proxy.clone(), x.carried.clone()))) else { return };
    let mut m = msg(M_CAT_SYNC, pos);
    let mut inv: Vec<Option<ItemStack>> = vec![None; 36];
    for (i, s) in p.inventory_slots(&*host).unwrap_or_default() {
        if (i as usize) < 36 && s.count() > 0 {
            inv[i as usize] = Some(s);
        }
    }
    m.items = inv.iter().map(|s| crate::filters::encode(&*host, s.as_ref())).collect();
    m.items.push(crate::filters::encode(&*host, cur.as_ref()));
    m.items.push(crate::filters::encode(&*host, proxy.as_ref()));
    send(host, p, &m);
}

/// Окно категорий закрыто: курсор — в инвентарь (`clearContainer`), посредник пропадает.
fn close_categories(host: &mut dyn ServerHost, player: u128) {
    let Some(ses) = server(|s| s.sessions.remove(&player)) else { return };
    if let (Some(c), Some(p)) = (ses.carried, host.player(player)) {
        give_back(host, p, c);
    }
}

fn open_categories(host: &mut dyn ServerHost, p: mod_api::PlayerRef, dim: &str, level: LevelRef, pos: IVec3) {
    close_categories(host, p.uuid());
    server(|s| s.sessions.insert(p.uuid(), Session { dim: dim.to_owned(), pos, proxy: None, carried: None }));
    let data = data_at(&*host, level, pos);
    let mut m = msg(M_OPEN_CATEGORIES, pos);
    m.items = data.categories.iter().map(|s| crate::filters::encode(&*host, s.as_ref())).collect();
    send(host, p, &m);
    sync_categories(host, p);
}

// ───────────────────────── блок ─────────────────────────

/// Клиент: клик по тикеру заберёт сервер (`useItemOn`; связанный предмет — `PASS`).
pub(crate) fn takes_click(state: &str, held: &str) -> bool {
    kinetics::block_of(state) == TICKER && !crate::stocklink::is_linked_block(held)
}

struct TickerBlock;

/// `StockTickerBlock.useItemOn`.
fn use_on(host: &mut dyn ServerHost, player: u128, dim: &str, pos: IVec3, held: &str) -> Option<InteractionResult> {
    if crate::stocklink::is_linked_block(held) {
        return None;
    }
    let p = host.player(player)?;
    let level = level_by(&*host, dim)?;
    let freq = freq_of(dim, pos);
    // `mayInteractMessage`.
    if let Some(f) = freq
        && !crate::stocklink::may_interact(f, player)
    {
        status(host, p, "logistically_linked.protected", Some("red"));
        return Some(InteractionResult::Success);
    }
    // Выручка — игроку.
    let be = host.block_entity(level, pos.to_array())?;
    let mut any = false;
    let mut got = Vec::new();
    for i in 0..PAYMENTS as u32 {
        if let Ok(Some(s)) = be.item_slot(&*host, i) {
            any = true;
            got.push((i, s));
        }
    }
    if any {
        let slots: Vec<u32> = got.iter().map(|(i, _)| *i).collect();
        // Не вынулось — ничего не выдавать (иначе предметы удвоятся).
        let taken = host.transaction(|h, tx| {
            for i in &slots {
                if !be.set_item_slot(h, tx, *i, None).map_err(|_| ())? {
                    return Err(());
                }
            }
            Ok::<(), ()>(())
        });
        if taken.is_err() {
            return Some(InteractionResult::Success);
        }
        for (_, s) in got {
            give_back(host, p, s);
        }
        let pitch = 1.0 + (crate::stocklink::random_uuid() as u32) as f32 / u32::MAX as f32;
        let at = p.entity().block_position(&*host).map(|b| [b[0] as f64 + 0.5, b[1] as f64 + 0.5, b[2] as f64 + 0.5]).unwrap_or([0.0; 3]);
        let _ = level.play_sound(host, "minecraft:entity.item.pickup", at, mod_api::SoundSource::Players, 0.2, pitch);
        return Some(InteractionResult::Success);
    }
    if is_keeper_present(&*host, level, pos) {
        open_categories(host, p, dim, level, pos);
    } else {
        status(host, p, "stock_ticker.keeper_missing", None);
    }
    Some(InteractionResult::Success)
}

#[mod_api::horizon_part]
impl mod_api::BlockPart for TickerBlock {
    /// `getStateForPlacement`: лицом к игроку, с Shift — от него.
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<mod_api::BlockState>> {
        let c = e.context;
        let pos = IVec3::new(c.pos.x, c.pos.y, c.pos.z);
        let y = c.yaw.to_radians();
        let (x, z) = (-y.sin(), y.cos());
        // `getHorizontalDirection().getOpposite()`.
        let look = if x.abs() > z.abs() { if x > 0.0 { "east" } else { "west" } } else if z > 0.0 { "south" } else { "north" };
        let opp = |d: &str| match d {
            "north" => "south",
            "south" => "north",
            "east" => "west",
            _ => "east",
        };
        let facing = if c.sneaking { look } else { opp(look) };
        let wet = crate::fluids::placed_in_water(level, pos);
        level.block_state_id(&format!("{TICKER}[facing={facing},waterlogged={wet}]")).map(Some)
    }

    fn use_item_on(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseItemOnEvent<'_>) -> Option<InteractionResult> {
        let held = e.click.stack.map(|s| s.item().id(&*host).to_string()).unwrap_or_default();
        let dim = e.click.dimension.key().id().to_owned();
        use_on(host, e.click.player, &dim, IVec3::from_array(e.click.pos), &held)
    }

    /// В Create у тикера нет `useWithoutItem`: пустая рука доходит до `useItemOn`. Horizon же
    /// зовёт этот хук и после пропуска `use_item_on` (связанный предмет в руке) — тогда здесь
    /// пропустить, чтобы предмет настроился (`LogisticallyLinkedBlockItem.useOn`).
    fn use_without_item(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        let p = host.player(e.click.player)?;
        let slot = if e.click.hand == mod_api::Hand::Off { 40 } else { p.selected_slot(&*host).unwrap_or(0) as u32 };
        if p.inventory_slots(&*host).unwrap_or_default().into_iter().any(|(i, s)| i == slot && s.count() > 0) {
            return None;
        }
        let dim = e.click.dimension.key().id().to_owned();
        use_on(host, e.click.player, &dim, IVec3::from_array(e.click.pos), "")
    }
}

#[mod_api::horizon_part]
impl mod_api::BlockEntityPart for TickerBlock {
    fn block_entity_ticks(&self, _host: &dyn Host, e: &mut mod_api::BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut mod_api::BlockEntityTickEvent<'_>) {
        *e.reply = mod_api::BlockEntityTickReply::Unchanged;
        let dim = host.dimension().to_owned();
        let Some(level) = level_by(&*host, &dim) else { return };
        let pos = IVec3::from_array(e.pos);
        let key = (dim.clone(), e.pos);
        if server(|s| !s.cats.contains_key(&key)) {
            let d = read_data(&*host, &e.entity.nbt);
            server(|s| s.cats.insert(key, d.categories));
        }
        if crate::stocklink::be_tick(host, &dim, level, pos, &mut e.entity.nbt) {
            *e.reply = mod_api::BlockEntityTickReply::Changed;
        }
        let show = payments_tag(&*host, &e.entity.items, freq_of(&dim, pos));
        if get(&e.entity.nbt, PAYMENTS_SHOW) != Some(&show) {
            e.entity.nbt.insert(PAYMENTS_SHOW.into(), show);
            *e.reply = mod_api::BlockEntityTickReply::Changed;
            host.block_entity_sync(e.pos);
        }
    }

    fn block_entity_update_tag(&self, e: &mut mod_api::BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let mut c = Compound::new();
        c.insert(PAYMENTS_SHOW.into(), get(&e.entity.nbt, PAYMENTS_SHOW)?.clone());
        Some(c)
    }
}

/// Выручка для подсказки: `Items` — id и число, `Owner` — кому её видно (нет — всем).
const PAYMENTS_SHOW: &str = "PbPayments";

fn payments_tag(host: &dyn Host, items: &[Option<ItemStack>], freq: Option<u128>) -> Tag {
    let mut sum: Vec<(String, i32)> = Vec::new();
    for s in items.iter().flatten() {
        let (id, n) = (s.item().id(host).to_string(), s.count() as i32);
        match sum.iter_mut().find(|(i, _)| *i == id) {
            Some((_, have)) => *have += n,
            None => sum.push((id, n)),
        }
    }
    // `InventorySummary.getStacksByCount`.
    sum.sort_by_key(|(_, n)| -n);
    let list = sum.into_iter().map(|(id, n)| Tag::compound(vec![("Id", Tag::String(id.as_str().into())), ("Count", Tag::Int(n))])).collect();
    let mut c = Compound::new();
    c.insert("Items".into(), Tag::List(list));
    if let Some(owner) = freq.and_then(crate::stocklink::owner_of) {
        c.insert("Owner".into(), Tag::String(format!("{owner:032x}").as_str().into()));
    }
    Tag::Compound(c)
}

/// Клиент: выручка, если она есть и игрок `me` вправе её забрать (`mayAdministrate`).
pub(crate) fn client_payments(nbt: &Compound, me: u128) -> Option<Vec<(String, i32)>> {
    let show = get(nbt, PAYMENTS_SHOW)?;
    if let Some(Tag::String(owner)) = show.get("Owner")
        && owner.to_string_lossy() != format!("{me:032x}")
    {
        return None;
    }
    let Some(Tag::List(list)) = show.get("Items") else { return None };
    let v: Vec<_> = list
        .iter()
        .filter_map(|t| match (t.get("Id"), t.get("Count")) {
            (Some(Tag::String(id)), Some(Tag::Int(n))) => Some((id.to_string_lossy(), *n)),
            _ => None,
        })
        .collect();
    (!v.is_empty()).then_some(v)
}

// ───────────────────────── кладовщик ─────────────────────────

/// `StockTickerInteractionHandler.interactWithLogisticsManager`: ПКМ по кладовщику.
/// `StockTickerInteractionHandler.interactWithLogisticsManagerAt`: открыть окно тикера (в тике уровня).
pub(crate) fn open_at(p: mod_api::PlayerRef, level: LevelRef, pos: IVec3, host: &dyn Host) {
    let Some(dim) = level.dimension().id(host) else { return };
    server(|s| s.opens.push((p.uuid(), dim, pos)));
}

pub(crate) fn keeper_interact(host: HostSide, e: &mut mod_api::EntityInteractEvent<'_>) -> Option<InteractionResult> {
    match host {
        HostSide::Client(h) => {
            let ent = h.entity(e.entity as u32)?;
            let me = h.local_player()?;
            if me.is_spectator(&*h).unwrap_or(false) {
                return None;
            }
            ticker_of_keeper(&*h, ent, true)?;
            Some(InteractionResult::Success)
        }
        HostSide::Server(h) => {
            let ent = h.entity(e.entity as u32)?;
            let p = h.players().acting_player()?;
            if p.is_spectator(&*h).unwrap_or(false) {
                return None;
            }
            let pos = ticker_of_keeper(&*h, ent, false)?;
            let level = ent.level(&*h)?;
            let dim = level.dimension().id(&*h)?;
            // Окно открывается в тике уровня: здесь игрок занят своим ходом.
            server(|s| s.opens.push((p.uuid(), dim, pos)));
            Some(InteractionResult::Success)
        }
    }
}

pub(crate) fn register(r: &mut dyn Registrar) {
    let ty = r.block_entity_type(BE_TYPE).blocks(&[TICKER]).build();
    if let Err(e) = r.block_entity_part(&ty, TickerBlock) {
        eprintln!("physblock: stock ticker not registered: {e:?}");
    }
    let key = r.block_key(TICKER);
    let all: Vec<usize> = (0..PAYMENTS).collect();
    r.block_container(
        &key,
        mod_api::ModContainer { slots: PAYMENTS, faces: std::array::from_fn(|_| all.clone()), inputs: all.clone(), outputs: all, menu: None },
    );
}

// ───────────────────────── клиент ─────────────────────────

include!("stockticker_client.rs");
