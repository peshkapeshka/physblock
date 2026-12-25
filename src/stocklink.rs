//! Create (MIT) — LogisticallyLinkedBlockItem, RedstoneRequesterBlockItem, AutoRequestData.
//! Связь упаковщика Create (`create:stock_link`) и логистическая сеть: `PackagerLinkBlock`,
//! `PackagerLinkBlockEntity`, `LogisticallyLinkedBehaviour`, `LogisticallyLinkedBlockItem`,
//! `LogisticallyLinkedClientHandler`, `GlobalLogisticsManager`, `LogisticsNetwork`,
//! `LogisticsNetworkSavedData`, `LogisticsManager`, `WiFiEffectPacket`, `WiFiParticle`.
//! Порт из Create (MIT, см. THIRD_PARTY_NOTICES.md). Модели, звуки и спрайты — из jar Create.
//!
//! Связь ставится на грань упаковщика и делает его инвентарь частью сети с частотой `Freq`
//! (UUID). Предмет связи настраивается кликом по другой связи; ненастроенный ставит новую сеть.
//! Сеть (владелец, все связи) сохраняется в `physblock/logistics.txt` в папке мира, как Create
//! хранит её в `create_logistics` (`SavedData`).

use super::*;
use crate::summary::Summary;
use mod_api::{ClientHost, Compound, InteractionResult, ItemStack, PayloadCodec, Tag, Text};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

pub(crate) const LINK: &str = "create:stock_link";
/// `AllBlockEntityTypes.PACKAGER_LINK`.
const BE_TYPE: &str = "create:packager_link";
const BE_DATA: &str = "minecraft:block_entity_data";
const GLINT: &str = "minecraft:enchantment_glint_override";

type Key = (String, IVec3);
/// Место связи в сохраняемой сети (упорядочиваемое).
type NetKey = (String, [i32; 3]);

fn nk(k: &Key) -> NetKey {
    (k.0.clone(), k.1.to_array())
}

fn get<'a>(c: &'a Compound, k: &str) -> Option<&'a Tag> {
    c.iter().find(|(key, _)| key.to_string_lossy() == k).map(|(_, v)| v)
}

fn int(c: &Compound, k: &str) -> i32 {
    match get(c, k) {
        Some(Tag::Int(v)) => *v,
        Some(Tag::Byte(v)) => *v as i32,
        _ => 0,
    }
}

fn state_at(host: &dyn Host, level: LevelRef, pos: IVec3) -> String {
    level.block_state(host, pos.to_array()).and_then(|s| host.block_state_string(s)).unwrap_or_default()
}

// ───────────────────────── UUID ─────────────────────────

/// `UUID.randomUUID`.
pub(crate) fn random_uuid() -> u128 {
    let r = |_| (crate::fx::rand() * 4_294_967_296.0) as u32 as u128;
    let mut u = (r(0) << 96) | (r(1) << 64) | (r(2) << 32) | r(3);
    u = (u & !(0xF << 76)) | (0x4 << 76);
    u = (u & !(0x3 << 62)) | (0x2 << 62);
    u
}

/// `NbtUtils.createUUID`: четыре int, старшие биты первыми.
pub(crate) fn uuid_tag(u: u128) -> Tag {
    Tag::IntArray(vec![(u >> 96) as u32 as i32, (u >> 64) as u32 as i32, (u >> 32) as u32 as i32, u as u32 as i32])
}

pub(crate) fn uuid_from(t: Option<&Tag>) -> Option<u128> {
    let Some(Tag::IntArray(v)) = t else { return None };
    if v.len() != 4 {
        return None;
    }
    Some(v.iter().fold(0u128, |a, x| (a << 32) | (*x as u32 as u128)))
}

// ───────────────────────── форма блока ─────────────────────────

/// `FaceAttachedHorizontalDirectionalBlock.getConnectedDirection`: куда смотрит связь (от опоры).
pub(crate) fn connected(state: &str) -> IVec3 {
    match kinetics::prop(state, "face") {
        Some("ceiling") => IVec3::NEG_Y,
        Some("floor") => IVec3::Y,
        _ => match kinetics::prop(state, "facing") {
            Some("north") => IVec3::NEG_Z,
            Some("south") => IVec3::Z,
            Some("west") => IVec3::NEG_X,
            _ => IVec3::X,
        },
    }
}

/// `AllShapes.STOCK_LINK` (`shape(1, 0, 1, 15, 5, 15).forDirectional()`), в блоках.
pub(crate) fn shape(state: &str) -> (DVec3, DVec3) {
    let d = connected(state);
    let px = |v: f64| v / 16.0;
    let (lo, hi) = match (d.x, d.y, d.z) {
        (0, 1, 0) => ([1.0, 0.0, 1.0], [15.0, 5.0, 15.0]),
        (0, -1, 0) => ([1.0, 11.0, 1.0], [15.0, 16.0, 15.0]),
        (0, 0, -1) => ([1.0, 1.0, 11.0], [15.0, 15.0, 16.0]),
        (0, 0, 1) => ([1.0, 1.0, 0.0], [15.0, 15.0, 5.0]),
        (-1, 0, 0) => ([11.0, 1.0, 1.0], [16.0, 15.0, 15.0]),
        _ => ([0.0, 1.0, 1.0], [5.0, 15.0, 15.0]),
    };
    (DVec3::from_array(lo.map(px)), DVec3::from_array(hi.map(px)))
}

/// `PackagerLinkBlock.getPower`: сильнейший сигнал со всех сторон, кроме опоры.
fn power(host: &dyn Host, level: LevelRef, pos: IVec3, state: &str) -> i32 {
    let mut p = 0;
    for (d, _) in crate::packager::DIRS {
        if -d == connected(state) {
            continue;
        }
        p = p.max(level.signal(host, (pos + d).to_array(), crate::packager::direction(d)).unwrap_or(0));
    }
    p
}

// ───────────────────────── сеть (GlobalLogisticsManager) ─────────────────────────

#[derive(Default)]
struct Network {
    total: BTreeSet<NetKey>,
    loaded: BTreeSet<NetKey>,
    owner: Option<u128>,
    locked: bool,
    /// `panelPromises` (фабричные контроллеры).
    promises: crate::factory::Promises,
}

#[derive(Default)]
struct Nets {
    file: Option<std::path::PathBuf>,
    bound: bool,
    map: BTreeMap<u128, Network>,
    /// Обещания изменились — записать `promises.txt` в тике.
    promises_dirty: bool,
}

static NETS: Mutex<Option<Nets>> = Mutex::new(None);

fn nets<R>(f: impl FnOnce(&mut Nets) -> R) -> R {
    let mut g = NETS.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Nets::default))
}

/// `levelLoaded` → `loadLogisticsData`: прочитать сети мира, если ещё не прочитаны.
fn bind(host: &dyn ServerHost) {
    let file = host.world_dir().map(|d| d.join("physblock").join("logistics.txt"));
    nets(|n| {
        if n.bound && n.file == file {
            return;
        }
        n.bound = true;
        n.map = file.as_ref().and_then(|f| std::fs::read_to_string(f).ok()).map(|t| parse(&t)).unwrap_or_default();
        // Обещания (`LogisticsNetwork.panelPromises`): `promise <сеть> <тики> <число> <предмет hex>`.
        let pf = file.as_ref().map(|f| f.with_file_name("promises.txt"));
        if let Some(text) = pf.and_then(|f| std::fs::read_to_string(f).ok()) {
            for line in text.lines() {
                let v: Vec<&str> = line.split_whitespace().collect();
                if v.len() != 5 || v[0] != "promise" {
                    continue;
                }
                let (Ok(id), Ok(t), Ok(c)) = (u128::from_str_radix(v[1], 16), v[2].parse::<i32>(), v[3].parse::<i32>()) else { continue };
                let bytes: Vec<u8> = (0..v[4].len() / 2).filter_map(|i| u8::from_str_radix(&v[4][i * 2..i * 2 + 2], 16).ok()).collect();
                let Some(stack) = crate::filters::decode(host, &bytes) else { continue };
                if let Some(net) = n.map.get_mut(&id) {
                    net.promises.list.push((stack, c, t));
                }
            }
        }
        n.file = file;
    });
}

/// Обещания сети `freq` (`LogisticsNetwork.panelPromises`); `f` возвращает (ответ, изменились ли).
pub(crate) fn with_promises<R>(freq: u128, f: impl FnOnce(&mut crate::factory::Promises) -> (R, bool)) -> Option<R> {
    nets(|n| {
        let net = n.map.get_mut(&freq)?;
        let (r, changed) = f(&mut net.promises);
        if changed {
            n.promises_dirty = true;
        }
        Some(r)
    })
}

/// `GlobalLogisticsManager.tick`: обещаниям прибавляется возраст; запись при изменениях.
fn tick_promises(host: &dyn ServerHost) {
    let (file, text) = nets(|n| {
        let mut any = false;
        for net in n.map.values_mut() {
            if !net.promises.is_empty() {
                net.promises.tick();
                any = true;
            }
        }
        // Возраст пишется раз в 10 секунд, остальное — сразу.
        if !(n.promises_dirty || any && crate::fx::rand() < 0.005) {
            return (None, String::new());
        }
        n.promises_dirty = false;
        let mut text = String::new();
        for (id, net) in &n.map {
            for (s, c, t) in &net.promises.list {
                let hex: String = crate::filters::encode(host, Some(s)).iter().map(|b| format!("{b:02x}")).collect();
                text.push_str(&format!("promise {id:032x} {t} {c} {hex}\n"));
            }
        }
        (n.file.as_ref().map(|f| f.with_file_name("promises.txt")), text)
    });
    if let Some(f) = file {
        if let Some(dir) = f.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(f, text);
    }
}

/// `LogisticsManager.SUMMARIES.invalidate(freq)`.
pub(crate) fn invalidate_summary(freq: u128) {
    server(|s| {
        s.summaries.remove(&freq);
    });
}

fn parse(text: &str) -> BTreeMap<u128, Network> {
    let mut map = BTreeMap::new();
    let mut cur: Option<u128> = None;
    for line in text.lines() {
        let mut it = line.split_whitespace();
        match it.next() {
            Some("net") => {
                let Some(id) = it.next().and_then(|v| u128::from_str_radix(v, 16).ok()) else { continue };
                let owner = it.next().and_then(|v| u128::from_str_radix(v, 16).ok());
                let locked = it.next() == Some("1");
                map.insert(id, Network { owner, locked, ..Default::default() });
                cur = Some(id);
            }
            Some("link") => {
                let (Some(id), Some(dim)) = (cur, it.next()) else { continue };
                let v: Vec<i32> = it.filter_map(|x| x.parse().ok()).collect();
                if v.len() == 3
                    && let Some(n) = map.get_mut(&id)
                {
                    n.total.insert((dim.to_owned(), [v[0], v[1], v[2]]));
                }
            }
            _ => {}
        }
    }
    map
}

/// `markDirty` → `LogisticsNetworkSavedData.save`.
fn save(n: &Nets) {
    let Some(file) = &n.file else { return };
    let mut text = String::new();
    for (id, net) in &n.map {
        let owner = net.owner.map_or("-".to_owned(), |o| format!("{o:032x}"));
        text.push_str(&format!("net {id:032x} {owner} {}\n", net.locked as u8));
        for (dim, p) in &net.total {
            text.push_str(&format!("link {dim} {} {} {}\n", p[0], p[1], p[2]));
        }
    }
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let tmp = file.with_extension("tmp");
    if std::fs::write(&tmp, text).is_ok() {
        let _ = std::fs::rename(&tmp, file);
    }
}

/// `GlobalLogisticsManager.mayInteract`.
pub(crate) fn may_interact(freq: u128, player: u128) -> bool {
    nets(|n| n.map.get(&freq).is_none_or(|net| net.owner.is_none() || !net.locked || net.owner == Some(player)))
}

/// `GlobalLogisticsManager.isLockable`.
pub(crate) fn is_lockable(freq: u128) -> bool {
    nets(|n| n.map.contains_key(&freq))
}

/// Владелец сети: только он вправе ею распоряжаться (`mayAdministrate`).
pub(crate) fn owner_of(freq: u128) -> Option<u128> {
    nets(|n| n.map.get(&freq).and_then(|net| net.owner))
}

/// `GlobalLogisticsManager.isLocked`.
pub(crate) fn is_locked(freq: u128) -> bool {
    nets(|n| n.map.get(&freq).is_some_and(|net| net.locked))
}

/// `StockKeeperLockPacket`: `network.locked = lock; markDirty()`.
pub(crate) fn set_locked(freq: u128, lock: bool) {
    nets(|n| {
        if let Some(net) = n.map.get_mut(&freq) {
            net.locked = lock;
            save(n);
        }
    });
}

/// `GlobalLogisticsManager.mayAdministrate`.
pub(crate) fn may_administrate(freq: u128, player: u128) -> bool {
    nets(|n| n.map.get(&freq).is_none_or(|net| net.owner.is_none() || net.owner == Some(player)))
}

fn link_added(freq: u128, key: Key, owned_by: Option<u128>) {
    nets(|n| {
        let net = n.map.entry(freq).or_default();
        net.total.insert(nk(&key));
        if owned_by.is_some() && net.owner.is_none() {
            net.owner = owned_by;
        }
        save(n);
    });
}

fn link_loaded(freq: u128, key: Key) {
    nets(|n| {
        n.map.entry(freq).or_default().loaded.insert(nk(&key));
    });
}

fn link_removed(freq: u128, key: &Key) {
    nets(|n| {
        let Some(net) = n.map.get_mut(&freq) else { return };
        net.total.remove(&nk(key));
        net.loaded.remove(&nk(key));
        if net.total.is_empty() {
            n.map.remove(&freq);
        }
        save(n);
    });
}

fn link_invalidated(freq: u128, key: &Key) {
    nets(|n| {
        if let Some(net) = n.map.get_mut(&freq) {
            net.loaded.remove(&nk(key));
        }
    });
}

/// `getUnloadedLinkCount`.
pub(crate) fn unloaded_link_count(freq: u128) -> usize {
    nets(|n| n.map.get(&freq).map_or(0, |net| net.total.len().saturating_sub(net.loaded.len())))
}

// ───────────────────────── связи (LogisticallyLinkedBehaviour) ─────────────────────────

/// Блок-сущность связи.
#[derive(Clone, Default)]
struct Link {
    link_id: u32,
    freq: u128,
    power: i32,
    placed_by: Option<u128>,
    added: bool,
    loaded_globally: bool,
    lazy: i32,
    save: bool,
}

/// Связи, присутствующие в мире (`LINKS`: `TickBasedCache(400)` по частоте): последний тик
/// `keepAlive`.
#[derive(Default)]
struct Server {
    tick: u64,
    /// Тик, в котором последний раз старели обещания.
    aged: u64,
    next_id: u32,
    links: HashMap<Key, Link>,
    present: HashMap<Key, u64>,
    /// Частота и владелец из предмета, пока блок-сущность не прочитала их сама.
    placed: HashMap<Key, (Option<u128>, Option<u128>)>,
    /// `LogisticsManager.SUMMARIES` (20 тиков) и `ACCURATE_SUMMARIES` (1 тик).
    summaries: HashMap<u128, (u64, Summary)>,
    accurate: HashMap<u128, (u64, Summary)>,
    /// Последняя посланная игроку частота предмета в руке.
    held: HashMap<u128, Option<u128>>,
    /// Запасы звеньев сетей, растянутых на несколько измерений: игра отдаёт содержимое
    /// хранилищ только в тике их измерения, остальные видят этот снимок.
    far: HashMap<Key, (u64, Summary)>,
    /// Заказы упаковщикам других измерений.
    far_requests: Vec<(Key, Vec<Request>)>,
}

static SERVER: Mutex<Option<Server>> = Mutex::new(None);

fn server<R>(f: impl FnOnce(&mut Server) -> R) -> R {
    let mut g = SERVER.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Server::default))
}

pub(crate) fn clear_server() {
    *SERVER.lock().unwrap_or_else(|e| e.into_inner()) = None;
    *NETS.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// `keepAlive`.
fn keep_alive(s: &mut Server, key: &Key) {
    let Some(l) = s.links.get(key) else { return };
    if l.power == 15 {
        return;
    }
    s.present.insert(key.clone(), s.tick);
}

/// `redstonePowerChanged`.
fn redstone_power_changed(s: &mut Server, key: &Key, power: i32) {
    let Some(l) = s.links.get_mut(key) else { return };
    if l.power == power {
        return;
    }
    l.power = power;
    l.save = true;
    if power == 15 {
        s.present.remove(key);
    } else {
        keep_alive(s, key);
    }
}

/// Присутствующая связь сети: место и её упаковщик.
#[derive(Clone)]
pub(crate) struct Present {
    pub key: Key,
    pub power: i32,
}

/// `getAllPresent`: связи частоты в мире, по возрастанию силы сигнала, если `sort`.
pub(crate) fn all_present(freq: u128, sort: bool) -> Vec<Present> {
    server(|s| {
        let now = s.tick;
        let mut v: Vec<(u32, Present)> = s
            .present
            .iter()
            .filter(|(_, t)| now <= **t + 400)
            .filter_map(|(k, _)| s.links.get(k).filter(|l| l.freq == freq).map(|l| (l.link_id, Present { key: k.clone(), power: l.power })))
            .collect();
        v.sort_by_key(|(id, _)| *id);
        if sort {
            v.sort_by_key(|(_, p)| p.power);
        }
        v.into_iter().map(|(_, p)| p).collect()
    })
}

/// Частота логистического блока в клетке (`BlockEntityBehaviour.get(..., LogisticallyLinkedBehaviour.TYPE)`).
pub(crate) fn freq_at(dim: &str, pos: IVec3) -> Option<u128> {
    server(|s| s.links.get(&(dim.to_owned(), pos)).map(|l| l.freq))
}

/// `PackagerLinkBlockEntity.getPackager`: упаковщик (не переупаковщик), на котором стоит связь.
pub(crate) fn packager_of(host: &dyn Host, level: LevelRef, key: &Key) -> Option<IVec3> {
    let power = server(|s| s.links.get(key).map(|l| l.power))?;
    if power == 15 {
        return None;
    }
    let s = state_at(host, level, key.1);
    if kinetics::block_of(&s) != LINK {
        return None;
    }
    let source = key.1 - connected(&s);
    (kinetics::block_of(&state_at(host, level, source)) == crate::packager::PACKAGER).then_some(source)
}

/// `LogisticallyLinkedBehaviour` в тике блок-сущности: связь (`global`) или тикер.
pub(crate) fn be_tick(host: &mut dyn ServerHost, dim: &str, level: LevelRef, pos: IVec3, nbt: &mut Compound) -> bool {
    let s = state_at(&*host, level, pos);
    let block = kinetics::block_of(&s);
    if !is_linked_block(block) {
        return false;
    }
    let global = block == LINK;
    bind(&*host);
    let key: Key = (dim.to_owned(), pos);
    let fresh = server(|sv| !sv.links.contains_key(&key));
    if fresh {
        // `read` + `initialize`.
        let placed = server(|sv| sv.placed.remove(&key));
        let freq = uuid_from(get(nbt, "Freq")).or(placed.and_then(|p| p.0)).unwrap_or_else(random_uuid);
        let placed_by = uuid_from(get(nbt, "PlacedBy")).or(placed.and_then(|p| p.1));
        let l = server(|sv| {
            sv.next_id += 1;
            Link { link_id: sv.next_id, freq, power: int(nbt, "Power"), placed_by, added: int(nbt, "Added") != 0, save: true, ..Default::default() }
        });
        let (added, loaded) = (l.added, l.loaded_globally);
        server(|sv| {
            sv.links.insert(key.clone(), l);
        });
        if global {
            let p = power(&*host, level, pos, &s);
            server(|sv| redstone_power_changed(sv, &key, p));
        }
        if !loaded && global {
            link_loaded(freq, key.clone());
            server(|sv| {
                if let Some(l) = sv.links.get_mut(&key) {
                    l.loaded_globally = true;
                }
                keep_alive(sv, &key);
            });
        }
        if !added && global {
            server(|sv| {
                if let Some(l) = sv.links.get_mut(&key) {
                    l.added = true;
                    l.save = true;
                }
            });
            link_added(freq, key.clone(), placed_by);
        }
        if let Some(pk) = packager_of(&*host, level, &key) {
            crate::packager::recheck_links(host, level, pk);
        }
    }

    // `neighborChanged` (`PackagerLinkBlock`).
    if global {
        let p = power(&*host, level, pos, &s);
        let was = kinetics::prop(&s, "powered") == Some("true");
        if was != (p > 0)
            && let Some(id) = host.block_state_id(&crate::plotsrv::with_prop(&s, "powered", if p > 0 { "true" } else { "false" }))
        {
            let _ = level.set_block(host, pos.to_array(), id, mod_api::BlockUpdateFlags::CLIENTS);
        }
        server(|sv| redstone_power_changed(sv, &key, p));
    }

    // `lazyTick` (10 тиков).
    server(|sv| {
        if let Some(l) = sv.links.get_mut(&key) {
            l.lazy += 1;
            if l.lazy >= 10 {
                l.lazy = 0;
                keep_alive(sv, &key);
            }
        }
    });

    let Some(l) = server(|sv| {
        let l = sv.links.get_mut(&key)?;
        let out = l.save.then(|| l.clone());
        l.save = false;
        out
    }) else {
        return false;
    };
    nbt.insert("Freq".into(), uuid_tag(l.freq));
    nbt.insert("Power".into(), Tag::Int(l.power));
    nbt.insert("Added".into(), Tag::Byte(l.added as i8));
    match l.placed_by {
        Some(u) => {
            nbt.insert("PlacedBy".into(), uuid_tag(u));
        }
        None => {
            nbt.remove(&"PlacedBy".into());
        }
    }
    host.block_entity_sync(pos.to_array());
    true
}

/// Часы: раз за тик сервера (`server_tick` зовут в тике каждого измерения).
pub(crate) fn advance() {
    server(|s| s.tick += 1);
}

/// Как часто обновлять снимок запасов для других измерений.
const FAR_REFRESH: u64 = 10;

/// Сети, чьи звенья стоят не только в `dim`: какие звенья `dim` пора пересчитать.
fn far_due(s: &Server, dim: &str) -> Vec<Key> {
    let wide: HashSet<u128> = s.links.iter().filter(|(k, _)| k.0 != dim).map(|(_, l)| l.freq).collect();
    s.links
        .iter()
        .filter(|(k, l)| k.0 == dim && wide.contains(&l.freq) && s.far.get(*k).is_none_or(|(t, _)| s.tick >= *t + FAR_REFRESH))
        .map(|(k, _)| k.clone())
        .collect()
}

/// Межмировая часть сети: выполнить заказы, пришедшие в это измерение, и обновить снимки.
fn serve_far(host: &mut dyn ServerHost) {
    let dim = host.dimension();
    let (orders, due) = server(|s| {
        let links = &s.links;
        s.far.retain(|k, _| links.contains_key(k));
        (s.far_requests.extract_if(.., |(k, _)| k.0 == dim).collect::<Vec<_>>(), far_due(s, dim))
    });
    perform_package_requests(host, orders);
    for key in due {
        let sum = link_summary(host, &key, None).unwrap_or_default();
        server(|s| {
            let now = s.tick;
            s.far.insert(key, (now, sum))
        });
    }
}

/// Тик сервера: связи, которых больше нет (`destroy` → `linkRemoved`), и выгруженные
/// (`unload` → `linkInvalidated`).
pub(crate) fn server_tick(host: &mut dyn ServerHost) {
    serve_far(host);
    let keys: Vec<(Key, u128, bool)> = server(|s| {
        let now = s.tick;
        s.summaries.retain(|_, (t, _)| now < *t + 20);
        s.accurate.retain(|_, (t, _)| now < *t + 1);
        s.links.iter().map(|(k, l)| (k.clone(), l.freq, l.added)).collect()
    });
    for (key, freq, added) in keys {
        let Some(level) = level_of(&*host, &key.0) else { continue };
        let loaded = level.is_loaded(&*host, key.1.to_array());
        if loaded && is_linked_block(kinetics::block_of(&state_at(&*host, level, key.1))) {
            continue;
        }
        server(|s| {
            s.links.remove(&key);
            s.present.remove(&key);
        });
        if !loaded {
            link_invalidated(freq, &key);
        } else if added {
            link_removed(freq, &key);
        }
    }
    let q: Vec<_> = std::mem::take(&mut *EFFECTS.lock().unwrap_or_else(|e| e.into_inner()));
    for (dim, pos) in q {
        send_effect(host, &dim, pos);
    }
    bind(&*host);
    // Обещания стареют раз за тик сервера, в каком бы измерении он ни начался.
    if server(|s| std::mem::replace(&mut s.aged, s.tick) != s.tick) {
        tick_promises(&*host);
        sync_held(host);
    }
}

/// Horizon не передаёт клиенту `minecraft:block_entity_data` предмета, а подсветке сети
/// (`LogisticallyLinkedClientHandler`) нужна частота предмета в главной руке — сервер шлёт её сам.
fn sync_held(host: &mut dyn ServerHost) {
    let Some(tok) = HELD_TO_CLIENT.get() else { return };
    let mut seen = Vec::new();
    for p in host.players().server_players() {
        let id = p.uuid();
        seen.push(id);
        let freq = mod_api::LivingRef::new(p.entity())
            .hand_item(&*host, mod_api::Hand::Main)
            .filter(|st| is_linked_item(&st.item().id(&*host)))
            .and_then(|st| network_from_stack(&st));
        if server(|s| s.held.get(&id) == Some(&freq)) {
            continue;
        }
        let f = freq.unwrap_or(0);
        let msg = HeldFreq { tuned: freq.is_some(), hi: (f >> 64) as u64 as i64, lo: f as u64 as i64 };
        if tok.send(host, p, &msg).is_ok() {
            server(|s| s.held.insert(id, freq));
        }
    }
    server(|s| s.held.retain(|k, _| seen.contains(k)));
}

// ───────────────────────── LogisticsManager ─────────────────────────

/// `MutableBoolean finalLink`: общий у запросов одного звена.
#[derive(Clone, Default)]
pub(crate) struct FinalLink(Arc<AtomicBool>);

impl FinalLink {
    pub(crate) fn get(&self) -> bool {
        self.0.load(Relaxed)
    }
    fn set(&self, v: bool) {
        self.0.store(v, Relaxed);
    }
}

/// Запрос упаковщику (`PackagingRequest`). `final_link` у запросов одного звена общий.
#[derive(Clone)]
pub(crate) struct Request {
    pub item: ItemStack,
    pub count: i32,
    pub address: String,
    pub link_index: i32,
    pub final_link: FinalLink,
    pub package_counter: i32,
    pub order_id: i32,
    pub context: Option<Tag>,
}

/// `LogisticallyLinkedBehaviour.RequestType`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum RequestType {
    Restock,
    Redstone,
    Player,
}

/// Заказ (`PackageOrderWithCrafts`): предметы со счётом и сам контекст в виде NBT.
pub(crate) struct Order {
    pub stacks: Vec<(ItemStack, i32)>,
    pub context: Tag,
}

/// `getInventoryIdentifierFromLink`.
fn inventory_of(host: &mut dyn ServerHost, level: LevelRef, key: &Key) -> Option<crate::packager::InvId> {
    let pk = packager_of(&*host, level, key)?;
    crate::packager::inventory_id(host, &key.0, level, pk)
}

/// `PackagerLinkBlockEntity.fetchSummaryFromPackager`.
fn link_summary(host: &mut dyn ServerHost, key: &Key, ignored: Option<&crate::packager::InvId>) -> Option<Summary> {
    let level = level_of(&*host, &key.0)?;
    let pk = packager_of(&*host, level, key)?;
    if crate::packager::targets_inventory(host, &key.0, level, pk, ignored) {
        return None;
    }
    Some(items_at(host, key, level, pk))
}

/// `getAvailableItems` упаковщика звена; в чужом измерении — последний снимок.
fn items_at(host: &mut dyn ServerHost, key: &Key, level: LevelRef, pk: IVec3) -> Summary {
    if host.dimension() == key.0 {
        return crate::packager::available_items(host, level, pk);
    }
    server(|s| s.far.get(key).map(|(_, v)| v.clone())).unwrap_or_default()
}

/// `LogisticsManager.getSummaryOfNetwork`.
pub(crate) fn summary_of_network(host: &mut dyn ServerHost, freq: u128, accurate: bool) -> Summary {
    let cached = server(|s| if accurate { s.accurate.get(&freq) } else { s.summaries.get(&freq) }.map(|(_, v)| v.clone()));
    if let Some(v) = cached {
        return v;
    }
    let mut out = Summary::default();
    let mut seen: Vec<crate::packager::InvId> = Vec::new();
    for link in all_present(freq, false) {
        let Some(level) = level_of(&*host, &link.key.0) else { continue };
        if let Some(id) = inventory_of(host, level, &link.key) {
            if seen.contains(&id) {
                continue;
            }
            seen.push(id);
        }
        if let Some(sum) = link_summary(host, &link.key, None) {
            out.contributing_links += 1;
            out.add_summary(&*host, &sum);
        }
    }
    server(|s| {
        let now = s.tick;
        if accurate { s.accurate.insert(freq, (now, out.clone())) } else { s.summaries.insert(freq, (now, out.clone())) };
    });
    out
}

/// `LogisticsManager.getStockOf`.
pub(crate) fn stock_of(host: &mut dyn ServerHost, freq: u128, stack: &ItemStack, ignored: Option<&crate::packager::InvId>) -> i32 {
    let mut sum = 0;
    for link in all_present(freq, false) {
        if let Some(s) = link_summary(host, &link.key, ignored) {
            sum += s.count_of(stack);
        }
    }
    sum
}

/// `LogisticallyLinkedBehaviour.deductFromAccurateSummary`.
pub(crate) fn deduct_from_accurate_summary(host: &dyn Host, freq: u128, contents: &[Option<ItemStack>]) {
    server(|s| {
        let Some((_, sum)) = s.accurate.get_mut(&freq) else { return };
        for st in contents.iter().flatten() {
            let n = sum.count_of(st).min(st.count() as i32);
            sum.add(host, st, -n);
        }
    });
}

/// `LogisticsManager.broadcastPackageRequest`.
pub(crate) fn broadcast_package_request(
    host: &mut dyn ServerHost,
    freq: u128,
    ty: RequestType,
    order: &Order,
    ignored: Option<&crate::packager::InvId>,
    address: &str,
) -> bool {
    if order.stacks.is_empty() {
        return false;
    }
    let requests = find_packagers_for_request(host, freq, order, ignored, address);
    for ((dim, pk), _) in &requests {
        if crate::packager::is_too_busy_for(dim, *pk, ty) {
            return false;
        }
    }
    perform_package_requests(host, requests);
    true
}

/// `LogisticsManager.findPackagersForRequest`: запросы по упаковщикам, в порядке появления.
pub(crate) fn find_packagers_for_request(
    host: &mut dyn ServerHost,
    freq: u128,
    order: &Order,
    ignored: Option<&crate::packager::InvId>,
    address: &str,
) -> Vec<(Key, Vec<Request>)> {
    let stacks: Vec<&(ItemStack, i32)> = order.stacks.iter().filter(|(_, n)| *n > 0).collect();
    let mut requests: Vec<(Key, Vec<Request>)> = Vec::new();

    // По связи на инвентарь, случайную из стоящих на одном.
    let mut by_inv: Vec<(crate::packager::InvId, Vec<Key>)> = Vec::new();
    let mut available: Vec<Key> = Vec::new();
    for link in all_present(freq, true) {
        let Some(level) = level_of(&*host, &link.key.0) else { continue };
        match inventory_of(host, level, &link.key) {
            Some(id) => match by_inv.iter_mut().find(|(i, _)| *i == id) {
                Some((_, v)) => v.push(link.key),
                None => by_inv.push((id, vec![link.key])),
            },
            None => available.push(link.key),
        }
    }
    for (_, group) in by_inv {
        let i = ((crate::fx::rand() * group.len() as f64) as usize).min(group.len() - 1);
        available.push(group[i].clone());
    }

    let mut used: Vec<Key> = Vec::new();
    let mut final_tracker = FinalLink::default();
    let mut context = Some(order.context.clone());
    let order_id = (crate::fx::rand() * 4_294_967_296.0) as u32 as i32;

    for (i, (item, count)) in stacks.iter().enumerate() {
        let mut remaining = *count;
        let final_entry = i == stacks.len() - 1;
        for link in &available {
            let used_index = used.iter().position(|k| k == link);
            let link_index = used_index.unwrap_or(used.len());
            let is_final_link = if used.len() >= 1 && link_index == used.len() - 1 { final_tracker.clone() } else { FinalLink::default() };
            // `PackagerLinkBlockEntity.processRequest`.
            let Some(level) = level_of(&*host, &link.0) else { continue };
            let Some(pk) = packager_of(&*host, level, link) else { continue };
            if crate::packager::targets_inventory(host, &link.0, level, pk, ignored) {
                continue;
            }
            let available_count = items_at(host, link, level, pk).count_of(item);
            if available_count == 0 {
                continue;
            }
            let to_withdraw = remaining.min(available_count);
            let req = Request {
                item: item.clone(),
                count: to_withdraw,
                address: address.to_owned(),
                link_index: link_index as i32,
                final_link: is_final_link.clone(),
                package_counter: 0,
                order_id,
                context: context.clone(),
            };
            let pkey: Key = (link.0.clone(), pk);
            match requests.iter_mut().find(|(k, _)| *k == pkey) {
                Some((_, v)) => v.push(req),
                None => requests.push((pkey, vec![req])),
            }
            if to_withdraw > 0 && used_index.is_none() {
                context = None;
                used.push(link.clone());
                final_tracker = is_final_link;
            }
            remaining -= to_withdraw;
            if remaining > 0 {
                continue;
            }
            if final_entry {
                final_tracker.set(true);
            }
            break;
        }
    }
    requests
}

/// `LogisticsManager.performPackageRequests`.
pub(crate) fn perform_package_requests(host: &mut dyn ServerHost, requests: Vec<(Key, Vec<Request>)>) {
    for ((dim, pk), list) in requests {
        if host.dimension() != dim {
            server(|s| s.far_requests.push(((dim, pk), list)));
            continue;
        }
        let Some(level) = level_of(&*host, &dim) else { continue };
        let mut queue: std::collections::VecDeque<Request> = list.into();
        if !queue.is_empty() {
            crate::packager::flash_link(&*host, &dim, level, pk);
        }
        crate::packager::send_requests(host, &dim, level, pk, &mut queue);
    }
}

// ───────────────────────── эффект (WiFiEffectPacket) ─────────────────────────

/// Сервер → клиент: `WiFiEffectPacket`.
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct LinkEffect {
    pub x: i32,
    pub y: i32,
    pub z: i32,
}

pub(crate) static TO_CLIENT: OnceLock<mod_api::ToClient<LinkEffect>> = OnceLock::new();

/// Сервер → клиент: частота связанного предмета в главной руке (см. `sync_held`).
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct HeldFreq {
    pub tuned: bool,
    pub hi: i64,
    pub lo: i64,
}

pub(crate) static HELD_TO_CLIENT: OnceLock<mod_api::ToClient<HeldFreq>> = OnceLock::new();

pub(crate) fn on_held(m: HeldFreq) {
    let f = ((m.hi as u64 as u128) << 64) | m.lo as u64 as u128;
    client(|c| c.held = m.tuned.then_some(f));
}
static EFFECTS: Mutex<Vec<(String, IVec3)>> = Mutex::new(Vec::new());

/// `WiFiEffectPacket.send` (игрокам ближе 32 блоков), в тике сервера.
pub(crate) fn queue_effect(dim: &str, pos: IVec3) {
    EFFECTS.lock().unwrap_or_else(|e| e.into_inner()).push((dim.to_owned(), pos));
}

fn send_effect(host: &mut dyn ServerHost, dim: &str, pos: IVec3) {
    let Some(tok) = TO_CLIENT.get() else { return };
    let at = pos.as_dvec3() + 0.5;
    for p in host.players().server_players() {
        let Some(level) = p.entity().level(&*host) else { continue };
        if level.dimension().id(&*host).as_deref() != Some(dim) {
            continue;
        }
        let Some(pp) = p.entity().position(&*host) else { continue };
        if DVec3::from_array(pp).distance(at) > 32.0 {
            continue;
        }
        let _ = tok.send(host, p, &LinkEffect { x: pos.x, y: pos.y, z: pos.z });
    }
}

// ───────────────────────── предмет (LogisticallyLinkedBlockItem) ─────────────────────────

/// `LogisticallyLinkedBlockItem.networkFromStack`.
pub(crate) fn network_from_stack(stack: &ItemStack) -> Option<u128> {
    let Some(Tag::Compound(c)) = crate::package::own(stack, BE_DATA) else { return None };
    uuid_from(get(&c, "Freq"))
}

/// `isTuned`.
pub(crate) fn is_tuned(stack: &ItemStack) -> bool {
    crate::package::own(stack, BE_DATA).is_some()
}

pub(crate) fn status(host: &mut dyn ServerHost, player: u128, key: &str, color: Option<&str>) {
    let Some(p) = host.player(player) else { return };
    let mut t = Text::translate(format!("create.{key}"), Vec::new());
    if let Some(c) = color {
        let mut st = mod_api::text::TextStyle::default();
        st.color = Some(c.into());
        t = t.with_style(st);
    }
    let _ = p.action_bar(host, t);
}

/// Положить `stack` в руку `hand` игрока.
fn set_hand(host: &mut dyn ServerHost, player: u128, hand: mod_api::Hand, stack: ItemStack) {
    let Some(p) = host.player(player) else { return };
    let slot = match hand {
        mod_api::Hand::Main => p.selected_slot(&*host).unwrap_or(0) as u32,
        mod_api::Hand::Off => 40,
    };
    let _ = p.set_inventory_slot(host, slot, Some(stack));
}

/// `assignFrequency`.
pub(crate) fn assign_frequency(host: &mut dyn ServerHost, player: u128, hand: mod_api::Hand, stack: &ItemStack, freq: u128) {
    let mut tag = match crate::package::own(stack, BE_DATA) {
        Some(Tag::Compound(c)) => c,
        _ => Compound::new(),
    };
    tag.insert("Freq".into(), uuid_tag(freq));
    status(host, player, "logistically_linked.tuned", None);
    tag.insert("id".into(), Tag::String(be_type_of(&stack.item().id(&*host)).into()));
    let mut s = stack.clone();
    crate::package::set_component(&mut s, BE_DATA, Some(Tag::Compound(tag)));
    // `isFoil`: настроенный предмет блестит.
    crate::package::set_component(&mut s, GLINT, Some(Tag::Byte(1)));
    set_hand(host, player, hand, s);
}

/// Логистический блок: щелчок настроит по нему предмет.
pub(crate) fn is_linked_block(block: &str) -> bool {
    matches!(block, LINK | crate::stockticker::TICKER | crate::requester::ID)
}

/// Предмет `LogisticallyLinkedBlockItem` (контроллер — `FactoryPanelBlockItem`, его наследник).
pub(crate) fn is_linked_item(item: &str) -> bool {
    is_linked_block(item) || item == crate::factory::GAUGE
}

/// Тип блок-сущности блока предмета (`BlockEntity.addEntityType`).
fn be_type_of(item: &str) -> &'static str {
    if item == crate::requester::ID {
        crate::requester::ID
    } else if item == crate::stockticker::TICKER {
        crate::stockticker::BE_TYPE
    } else if item == crate::factory::GAUGE {
        "create:factory_panel"
    } else {
        BE_TYPE
    }
}

struct LinkItem;

#[mod_api::horizon_part]
impl mod_api::ItemPart for LinkItem {
    /// `LogisticallyLinkedBlockItem.use`: настроенный предмет в воздух — сбросить частоту.
    fn use_item(&self, host: HostSide, e: &mut mod_api::UseItemEvent<'_>) -> Option<InteractionResult> {
        if !is_tuned(e.stack) {
            return None;
        }
        match host {
            HostSide::Client(h) => {
                if let Some(at) = h.local_player().and_then(|p| p.entity().position(&*h)) {
                    let s = mod_api::SoundPlay::at("minecraft:entity.item_frame.remove_item", mod_api::SoundSource::Blocks, at).with_volume(0.75).with_pitch(1.0);
                    let _ = h.play_local_sound(&s, 0);
                }
            }
            HostSide::Server(h) => {
                status(h, e.player, "logistically_linked.cleared", None);
                let mut s = e.stack.clone();
                crate::package::set_component(&mut s, BE_DATA, None);
                crate::package::set_component(&mut s, GLINT, None);
                set_hand(h, e.player, e.hand, s);
            }
        }
        Some(InteractionResult::Success)
    }

    /// `LogisticallyLinkedBlockItem.useOn`: по логистическому блоку — взять его частоту.
    fn use_on(&self, host: HostSide, e: &mut mod_api::UseOnEvent<'_>) -> Option<InteractionResult> {
        let pos = IVec3::from_array(e.pos);
        let gauge_item = match &host {
            HostSide::Client(h) => e.stack.item().id(&**h) == crate::factory::GAUGE,
            HostSide::Server(h) => e.stack.item().id(&**h) == crate::factory::GAUGE,
        };
        let mut host = host;
        if gauge_item && let Some(r) = crate::factory::replace_click(host.reborrow(), e) {
            return Some(r);
        }
        match host {
            HostSide::Client(h) => {
                let sneaking = h.local_player().and_then(|p| p.entity().is_shift_key_down(&*h)).unwrap_or(false);
                let s = h.local_player().and_then(|p| p.entity().level(&*h)).and_then(|l| l.block_state(&*h, e.pos)).and_then(|b| h.block_state_string(b)).unwrap_or_default();
                if !sneaking && is_linked_block(kinetics::block_of(&s)) {
                    return Some(InteractionResult::Success);
                }
                // `FactoryPanelBlockItem.place`: ненастроенный контроллер не ставится (на клиенте
                // частоты нет — настроенный предмет узнаётся по блеску).
                let gauge = e.stack.item().id(&*h) == crate::factory::GAUGE;
                (gauge && !is_tuned(e.stack) && crate::package::own(e.stack, GLINT).is_none()).then_some(InteractionResult::Fail)
            }
            HostSide::Server(h) => {
                let level = h.player(e.player)?.entity().level(&*h)?;
                let dim = level.dimension().id(&*h)?;
                let linked = is_linked_block(kinetics::block_of(&state_at(&*h, level, pos)));
                if crate::create::sneaking(&*h, e.player_entity_id) || !linked {
                    if e.stack.item().id(&*h) == crate::factory::GAUGE && !is_tuned(e.stack) {
                        crate::factory::deny_untuned(h, e.player, level, pos);
                        return Some(InteractionResult::Fail);
                    }
                    return None;
                }
                let freq = freq_at(&dim, pos)?;
                if !may_interact(freq, e.player) {
                    status(h, e.player, "logistically_linked.protected", Some("red"));
                    return Some(InteractionResult::Success);
                }
                assign_frequency(h, e.player, e.hand, e.stack, freq);
                Some(InteractionResult::Success)
            }
        }
    }

    /// `PackagerLinkBlock.setPlacedBy` и сообщение `useOn` после установки.
    fn on_block_placed_by(&self, host: &mut dyn ServerHost, e: &mut mod_api::OnBlockPlacedByEvent<'_>) {
        let Some(placer) = e.placer else { return };
        let Some(level) = placer.entity().level(&*host) else { return };
        let Some(dim) = level.dimension().id(&*host) else { return };
        let pos = IVec3::from_array(e.pos);
        if kinetics::block_of(&state_at(&*host, level, pos)) == crate::factory::GAUGE {
            crate::factory::placed(host, e);
            return;
        }
        let freq = network_from_stack(e.stack);
        let owner = Some(placer.uuid());
        server(|s| {
            s.placed.insert((dim.clone(), pos), (freq, owner));
        });
        // `getStateForPlacement`: под потолком смотрит наоборот; сразу — сигнал.
        let st = state_at(&*host, level, pos);
        let mut name = st.clone();
        let is_link = kinetics::block_of(&st) == LINK;
        if kinetics::block_of(&st) == crate::requester::ID {
            crate::requester::placed(host, level, pos, &dim, placer, e.stack);
            name = crate::plotsrv::with_prop(&name, "powered", if level.has_neighbor_signal(host,e.pos) { "true" } else { "false" });
        }
        if is_link && kinetics::prop(&st, "face") == Some("ceiling") {
            let f = match kinetics::prop(&st, "facing") {
                Some("north") => "south",
                Some("south") => "north",
                Some("west") => "east",
                _ => "west",
            };
            name = crate::plotsrv::with_prop(&name, "facing", f);
        }
        if is_link {
            let p = power(&*host, level, pos, &name);
            name = crate::plotsrv::with_prop(&name, "powered", if p > 0 { "true" } else { "false" });
        }
        if name != st
            && let Some(id) = host.block_state_id(&name)
        {
            let _ = level.set_block(host, pos.to_array(), id, mod_api::BlockUpdateFlags::CLIENTS);
        }
        let key = if freq.is_some() { "logistically_linked.connected" } else { "logistically_linked.new_network_started" };
        if let Some(pl) = owner {
            status(host, pl, key, None);
        }
    }

    /// `LogisticallyLinkedBlockItem.appendHoverText`.
    fn tooltip(&self, _host: &dyn ClientHost, e: &mut mod_api::TooltipEvent<'_>) {
        // `networkFromStack != null`; на клиенте Horizon нет `block_entity_data`, а блеск
        // ставится и снимается вместе с частотой.
        if network_from_stack(e.stack).is_none() && crate::package::own(e.stack, GLINT).is_none() {
            return;
        }
        let style = |c: &str| {
            let mut s = mod_api::text::TextStyle::default();
            s.color = Some(c.into());
            s
        };
        e.lines.push((Text::translate("create.logistically_linked.tooltip", Vec::new()).with_style(style("gold")), 0));
        if let Some(Tag::Compound(data)) = crate::package::own(e.stack, crate::requester::AUTO) {
            for (s, n) in crate::requester::Config::read(_host, &data).stacks {
                e.lines.push((Text::literal(format!("{} x{n}", _host.hover_name(&s))).with_style(style("gray")), 0));
            }
        }
        e.lines.push((Text::translate("create.logistically_linked.tooltip_clear", Vec::new()).with_style(style("gray")), 0));
    }
}

// ───────────────────────── блок ─────────────────────────

struct LinkBlock;

#[mod_api::horizon_part]
impl mod_api::BlockPart for LinkBlock {
    /// `FaceAttachedHorizontalDirectionalBlock.getStateForPlacement` (`canSurvive` всегда true:
    /// берётся первое направление взгляда) и `withWater`.
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<mod_api::BlockState>> {
        let c = e.context;
        let pos = IVec3::new(c.pos.x, c.pos.y, c.pos.z);
        let look = crate::packager::nearest_looking(c.yaw, c.pitch, mech::face_vec(c.face), c.replace_clicked)[0];
        let horiz = {
            let y = c.yaw.to_radians();
            let (x, z) = (-y.sin(), y.cos());
            if x.abs() > z.abs() { if x > 0.0 { "east" } else { "west" } } else if z > 0.0 { "south" } else { "north" }
        };
        let (face, facing) = match (look.x, look.y, look.z) {
            (0, 1, 0) => ("ceiling", horiz),
            (0, -1, 0) => ("floor", horiz),
            (0, 0, -1) => ("wall", "south"),
            (0, 0, 1) => ("wall", "north"),
            (-1, 0, 0) => ("wall", "east"),
            _ => ("wall", "west"),
        };
        let wet = crate::fluids::placed_in_water(level, pos);
        level.block_state_id(&format!("{LINK}[face={face},facing={facing},powered=false,waterlogged={wet}]")).map(Some)
    }

    fn on_destroyed_by_player(&self, _host: &mut dyn ServerHost, _e: &mut mod_api::OnDestroyedByPlayerEvent<'_>) -> Option<bool> {
        None
    }
}

#[mod_api::horizon_part]
impl mod_api::BlockEntityPart for LinkBlock {
    fn block_entity_ticks(&self, _host: &dyn Host, e: &mut mod_api::BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut mod_api::BlockEntityTickEvent<'_>) {
        *e.reply = mod_api::BlockEntityTickReply::Unchanged;
        let dim = host.dimension().to_owned();
        let Some(level) = level_of(&*host, &dim) else { return };
        if be_tick(host, &dim, level, IVec3::from_array(e.pos), &mut e.entity.nbt) {
            *e.reply = mod_api::BlockEntityTickReply::Changed;
        }
    }

    fn block_entity_update_tag(&self, e: &mut mod_api::BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let mut c = Compound::new();
        if let Some(f) = get(&e.entity.nbt, "Freq") {
            c.insert("Freq".into(), f.clone());
        }
        c.insert("Power".into(), Tag::Int(int(&e.entity.nbt, "Power")));
        Some(c)
    }

    /// Клиентские связи (`CLIENT_LINKS`) — по тем, что рисуются; лампочка (`LinkBulbRenderer`).
    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut mod_api::BlockEntitySubmitEvent<'_>) {
        let Some(s) = host.block_state_string(e.state) else { return };
        let Some(freq) = uuid_from(get(&e.entity.nbt, "Freq")) else { return };
        let power = int(&e.entity.nbt, "Power");
        let pos = IVec3::from_array(e.pos);
        if crate::ponder::show::frame().is_some() {
            render_bulb(&mut *e.draw, &s, pos);
            return;
        }
        client(|c| {
            let t = c.tick;
            if power == 15 {
                c.links.remove(&pos);
            } else {
                c.links.insert(pos, (freq, s.clone(), t));
            }
        });
        render_bulb(&mut *e.draw, &s, pos);
    }
}

pub(crate) fn register(r: &mut dyn Registrar) {
    let ty = r.block_entity_type(BE_TYPE).blocks(&[LINK]).build();
    if let Err(e) = r.block_entity_part(&ty, LinkBlock) {
        eprintln!("physblock: связь упаковщика не подключена: {e:?}");
    }
    for id in [LINK, crate::stockticker::TICKER, crate::requester::ID, crate::factory::GAUGE] {
        let item = r.item_key(id);
        r.item_part(item, LinkItem);
    }
    let _ = WIFI.set(r.particle_key("create:wifi"));
}

static WIFI: OnceLock<mod_api::ParticleKey> = OnceLock::new();

// ───────────────────────── клиент ─────────────────────────

#[derive(Default)]
struct Client {
    tick: u64,
    /// Связи, которые рисуются: частота, состояние, тик.
    links: HashMap<IVec3, (u128, String, u64)>,
    /// Лампочки: `glow` (`LerpedFloat`, догоняет 0 со скоростью 0.5 EXP) — прежнее и текущее.
    glow: HashMap<IVec3, (f32, f32)>,
    effects: Vec<IVec3>,
    lines: Vec<(DVec3, DVec3, u32)>,
    /// Частота предмета в руке от сервера (`HeldFreq`).
    held: Option<u128>,
}

static CLIENT: Mutex<Option<Client>> = Mutex::new(None);

fn client<R>(f: impl FnOnce(&mut Client) -> R) -> R {
    let mut g = CLIENT.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Client::default))
}

pub(crate) fn client_clear() {
    *CLIENT.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

pub(crate) fn on_effect(m: LinkEffect) {
    client(|c| c.effects.push(IVec3::new(m.x, m.y, m.z)));
}

/// `PackagerLinkBlockEntity.playEffect`.
fn play_effect(host: &mut dyn ClientHost, pos: IVec3, state: &str) {
    let at = pos.as_dvec3() + 0.5;
    // `StockTickerBlockEntity.playEffect`: звук и WiFi над серединой блока.
    if matches!(kinetics::block_of(state), crate::stockticker::TICKER | crate::requester::ID) {
        let s = mod_api::SoundPlay::at("create:stock_link", mod_api::SoundSource::Blocks, at.to_array()).with_volume(1.0).with_pitch(1.0);
        let _ = host.play_local_sound(&s, 0);
        if let Some(&k) = WIFI.get() {
            let _ = host.add_particle(&mod_api::ParticleOptions::simple(k), [at.x, at.y + 1.0, at.z], [0.0, 0.0, 0.0]);
        }
        return;
    }
    let s = mod_api::SoundPlay::at("create:stock_link", mod_api::SoundSource::Blocks, at.to_array()).with_volume(0.75).with_pitch(1.25);
    let _ = host.play_local_sound(&s, 0);
    let face = kinetics::prop(state, "face").unwrap_or("floor");
    let f = if face != "floor" { -1.0 } else { 1.0 };
    let mut v = at;
    if face == "wall" {
        v.y += 0.25;
    }
    let facing = match kinetics::prop(state, "facing") {
        Some("north") => DVec3::NEG_Z,
        Some("east") => DVec3::X,
        Some("west") => DVec3::NEG_X,
        _ => DVec3::Z,
    };
    v += facing * f * 0.125;
    client(|c| {
        let g = c.glow.entry(pos).or_insert((0.0, 0.0));
        *g = (2.0, 2.0);
    });
    // `WiFiParticle`: на блок выше (под потолком — ниже) точки.
    let vy = if face == "ceiling" { -1.0 } else { 1.0 };
    if let Some(&k) = WIFI.get() {
        let _ = host.add_particle(&mod_api::ParticleOptions::simple(k), [v.x, v.y + vy, v.z], [0.0, 0.0, 0.0]);
    }
}

/// `WiFiParticle`: 16 тиков, по кадру на тик, на месте, половина блока.
struct Wifi;

impl mod_api::ParticleProvider for Wifi {
    fn tick(&self, p: &mut mod_api::ModParticle) {
        p.lifetime = 16;
        p.size = 0.5;
        p.position = p.previous;
        p.velocity = [0.0; 3];
        p.frame = (p.age.max(0) as u32).min(15);
    }
}

pub(crate) fn register_particles(e: &mut mod_api::RegisterParticleProvidersEvent<'_>) {
    e.providers.register("create:wifi".into(), std::sync::Arc::new(Wifi));
}

/// Тик клиента: эффекты, лампочки и подсветка связей сети настроенного предмета
/// (`LogisticallyLinkedClientHandler.tick`).
/// Частота настроенного предмета в главной руке (`previouslyHeldFrequency`).
pub(crate) fn held_network(host: &dyn ClientHost) -> Option<u128> {
    let stack = crate::chainconv::held(host, mod_api::Hand::Main)?;
    if !is_linked_item(&stack.item().id(host)) {
        return None;
    }
    client(|c| c.held)
}

pub(crate) fn client_tick(host: &mut dyn ClientHost) {
    let (tick, effects) = client(|c| {
        c.tick += 1;
        c.lines.clear();
        let t = c.tick;
        c.links.retain(|_, l| t <= l.2 + 20);
        for g in c.glow.values_mut() {
            g.0 = g.1;
            g.1 += (0.0 - g.1) * 0.5;
        }
        c.glow.retain(|_, g| g.0 > 0.001);
        (t, std::mem::take(&mut c.effects))
    });
    let level = host.local_player().and_then(|p| p.entity().level(&*host));
    for pos in effects {
        let s = level.and_then(|l| l.block_state(&*host, pos.to_array())).and_then(|b| host.block_state_string(b)).unwrap_or_default();
        if kinetics::block_of(&s) == LINK {
            play_effect(host, pos, &s);
        }
    }
    let Some(stack) = crate::chainconv::held(host, mod_api::Hand::Main) else { return };
    if !is_linked_item(&stack.item().id(&*host)) {
        return;
    }
    let Some(freq) = client(|c| c.held) else { return };
    let me = host.local_player().and_then(|p| p.entity().eye_position(&*host)).map(DVec3::from_array).unwrap_or(DVec3::ZERO);
    let color = if tick % 16 < 8 { 0x708DAD } else { 0x90ADCD };
    client(|c| {
        let mut lines = Vec::new();
        for (pos, (f, s, _)) in &c.links {
            if *f != freq {
                continue;
            }
            let (lo, hi) = shape(s);
            let lo = pos.as_dvec3() + lo + 1.0 / 128.0;
            let hi = pos.as_dvec3() + hi - 1.0 / 128.0;
            // `canInteractWithBlock(pos, 64)`.
            if me.distance(me.clamp(lo, hi)) > 64.0 {
                continue;
            }
            for (a, b) in crate::chainconv::box_edges(lo, hi) {
                lines.push((a, b, color));
            }
        }
        c.lines = lines;
    });
}

pub(crate) fn draw_world(out: &mut Vec<mod_api::WorldLine>) {
    for (a, b, color) in client(|c| c.lines.clone()) {
        out.push(mod_api::WorldLine::new(a.to_array(), b.to_array(), 0xFF00_0000 | color, 1.0, mod_api::WorldDepth::Tested));
    }
}

/// `LinkBulbRenderer`: пока `glow` ≥ 0.125 — колба, светящаяся по `glow`.
fn render_bulb(draw: &mut dyn mod_api::BlockEntityDrawContext, state: &str, pos: IVec3) {
    let partial = draw.partial();
    let glow = match crate::ponder::show::flash_of(pos.to_array()) {
        Some(g) => g,
        None => {
            let Some(g) = client(|c| c.glow.get(&pos).copied()) else { return };
            g.0 + (g.1 - g.0) * partial
        }
    };
    if glow < 0.125 {
        return;
    }
    let glow = (1.0 - 2.0 * (glow - 0.75).powi(2)).clamp(-1.0, 1.0);
    let c = (200.0 * glow).max(0.0) as u32;
    let tint = (c << 16) | (c << 8) | c;
    // `getBulbOffset`: (5, 6, 11) или на стене (11, 6, 5) пикселей, повёрнуто по `facing`.
    let face = kinetics::prop(state, "face").unwrap_or("floor");
    let facing = kinetics::prop(state, "facing").unwrap_or("south");
    let fd = match facing {
        "north" => IVec3::NEG_Z,
        "east" => IVec3::X,
        "west" => IVec3::NEG_X,
        _ => IVec3::Z,
    };
    let mut angle = crate::packager::horizontal_angle(fd);
    if face == "ceiling" {
        angle = -angle;
    }
    if face == "wall" {
        angle = 0.0;
    }
    let off = if face == "wall" { [11.0, 6.0, 5.0] } else { [5.0, 6.0, 11.0] };
    let bulb = connected(state);
    draw.push();
    draw.rotate_about([0.0, 1.0, 0.0], crate::packager::horizontal_angle(bulb) + 180.0, [0.5; 3]);
    draw.rotate_about([1.0, 0.0, 0.0], -vertical_angle(bulb) - 90.0, [0.5; 3]);
    draw.rotate_about([0.0, 1.0, 0.0], angle, [0.5; 3]);
    draw.translate(off.map(|v| v / 16.0));
    for (model, scale) in [(TUBE, 0xFFFFFF), (GLOW, tint)] {
        if let Some(m) = crate::create::model_ref(model) {
            let _ = crate::create::terrain(draw, m,
                mod_api::TerrainModelOptions::default().with_material(mod_api::TerrainMaterial::Cutout).with_tint(scale),
            );
        }
    }
    draw.pop();
}

/// `AngleHelper.verticalAngle`.
fn vertical_angle(d: IVec3) -> f32 {
    match d.y {
        1 => -90.0,
        -1 => 90.0,
        _ => 0.0,
    }
}

/// `AllPartialModels.DISPLAY_LINK_TUBE` / `DISPLAY_LINK_GLOW`.
const TUBE: &str = "create:block/display_link/tube";
const GLOW: &str = "create:block/display_link/glow";
pub(crate) const MODELS: [&str; 2] = [TUBE, GLOW];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uuid_roundtrip() {
        let u = random_uuid();
        assert_eq!(uuid_from(Some(&uuid_tag(u))), Some(u));
        assert_eq!((u >> 76) & 0xF, 4);
    }

    #[test]
    fn network_file_roundtrip() {
        let mut n = Nets::default();
        let mut net = Network { owner: Some(7), locked: true, ..Default::default() };
        net.total.insert(("minecraft:overworld".into(), [1, -2, 3]));
        n.map.insert(42, net);
        let mut text = String::new();
        for (id, net) in &n.map {
            text.push_str(&format!("net {id:032x} {:032x} {}\n", net.owner.unwrap_or(0), net.locked as u8));
            for (d, p) in &net.total {
                text.push_str(&format!("link {d} {} {} {}\n", p[0], p[1], p[2]));
            }
        }
        let back = parse(&text);
        let b = &back[&42];
        assert_eq!(b.owner, Some(7));
        assert!(b.locked);
        assert!(b.total.contains(&("minecraft:overworld".into(), [1, -2, 3])));
    }
}


#[cfg(test)]
mod far_tests {
    use super::*;

    const CLOCK: &str = "minecraft:overworld";

    fn link(s: &mut Server, dim: &str, x: i32, freq: u128) -> Key {
        let key: Key = (dim.into(), IVec3::new(x, 0, 0));
        s.links.insert(key.clone(), Link { freq, ..Default::default() });
        key
    }

    /// Снимок нужен только сетям, у которых есть звенья в другом измерении.
    #[test]
    fn only_wide_networks_are_mirrored() {
        let mut s = Server::default();
        let near = link(&mut s, CLOCK, 1, 7);
        link(&mut s, CLOCK, 2, 8);
        assert!(far_due(&s, CLOCK).is_empty());
        let far = link(&mut s, "minecraft:the_nether", 3, 7);
        assert_eq!(far_due(&s, CLOCK), vec![near.clone()]);
        assert_eq!(far_due(&s, "minecraft:the_nether"), vec![far]);
        s.far.insert(near, (0, Summary::default()));
        assert!(far_due(&s, CLOCK).is_empty());
        s.tick = FAR_REFRESH;
        assert_eq!(far_due(&s, CLOCK).len(), 1);
    }
}
