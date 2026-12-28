//! Лягушачий порт и почтовые ящики Create: `PackagePortBlockEntity`, `FrogportBlockEntity`,
//! `PostboxBlockEntity`, `FrogportBlock`, `PostboxBlock`, `PackagePortItem`,
//! `PackagePortTarget.ChainConveyorFrogportTarget`, `PackagePortAutomationInventoryWrapper`,
//! `PackagePortMenu`, `PackagePortScreen`, `PackagePortConfigurationPacket`,
//! `PackagePortPlacementPacket`, `PackagePortTargetSelectionHandler`, `FrogportSounds`,
//! `FrogportRenderer`, `PostboxRenderer` и `SmartBlockEntityRenderer.renderNameplateOnHover`.
//! Порт из Create (MIT, см. THIRD_PARTY_NOTICES.md). Модели, звуки и текстуры — из jar-файла Create.
//!
//! Почтовый ящик привязывается к UUID поездной станции. Передача с остановившимся
//! составом идёт через транзакции реальных слотов, отдельно от лягушки и конвейера.

use crate::cfg;
use super::*;
pub(crate) mod mail;
use crate::package;
use mod_api::{ClientHost, Compound, Direction, DrawContext, InteractionResult, ItemResource, ItemStack, PayloadCodec, ResourceHandler, Tag, Text, Transaction, ITEMS};

pub(crate) const FROGPORT: &str = "create:package_frogport";
pub(crate) const MENU: &str = "create:package_port";
const KEY: &str = "PbPort";
const SLOTS: usize = 18;

pub(crate) const BODY: &str = "create:block/package_frogport/body";
pub(crate) const HEAD: &str = "create:block/package_frogport/head";
pub(crate) const HEAD_GOGGLES: &str = "create:block/package_frogport/head_goggles";
pub(crate) const TONGUE: &str = "create:block/package_frogport/tongue";
pub(crate) const FLAG: &str = "create:block/package_postbox/flag";
pub(crate) const MODELS: [&str; 5] = [BODY, HEAD, HEAD_GOGGLES, TONGUE, FLAG];

/// Цвета ящиков (`DyeColor`, по порядку).
pub(crate) const COLORS: [&str; 16] = [
    "white", "orange", "magenta", "light_blue", "yellow", "lime", "pink", "gray", "light_gray", "cyan", "purple", "blue", "brown", "green", "red", "black",
];

pub(crate) fn is_postbox(block: &str) -> bool {
    block.strip_prefix("create:").and_then(|b| b.strip_suffix("_postbox")).is_some_and(|c| COLORS.contains(&c))
}

pub(crate) fn is_port(block: &str) -> bool {
    block == FROGPORT || is_postbox(block)
}

fn postbox_ids() -> Vec<String> {
    COLORS.iter().map(|c| format!("create:{c}_postbox")).collect()
}

fn state_at(host: &dyn Host, level: LevelRef, p: IVec3) -> String {
    level.block_state(host, p.to_array()).and_then(|b| host.block_state_string(b)).unwrap_or_default()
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

fn float(c: &Compound, k: &str) -> f32 {
    match get(c, k) {
        Some(Tag::Float(v)) => f32::from_bits(*v),
        _ => 0.0,
    }
}

fn string(c: &Compound, k: &str) -> String {
    match get(c, k) {
        Some(Tag::String(s)) => s.to_string_lossy(),
        _ => String::new(),
    }
}

fn ivec(c: &Compound, k: &str) -> Option<IVec3> {
    match get(c, k) {
        Some(Tag::IntArray(a)) if a.len() == 3 => Some(IVec3::new(a[0], a[1], a[2])),
        _ => None,
    }
}

fn ivec_tag(v: IVec3) -> Tag {
    Tag::IntArray(vec![v.x, v.y, v.z].into())
}

fn stack_from(host: &dyn Host, t: Option<&Tag>) -> Option<ItemStack> {
    match t {
        Some(Tag::Compound(c)) if !c.is_empty() => ItemStack::from_nbt(host, c),
        _ => None,
    }
}

// ───────────────────────── цель на цепи ─────────────────────────

/// `ChainConveyorFrogportTarget`: `rel` — от порта к конвейеру (`relativePos`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Target {
    pub rel: IVec3,
    pub chain_pos: f32,
    pub conn: Option<IVec3>,
    pub flipped: bool,
}

impl Target {
    fn read(c: &Compound) -> Option<Target> {
        Some(Target { rel: ivec(c, "RelativePos")?, chain_pos: float(c, "ChainPos"), conn: ivec(c, "Connection"), flipped: int(c, "Flipped") != 0 })
    }

    fn write(&self) -> Tag {
        let mut c = Compound::new();
        c.insert("RelativePos".into(), ivec_tag(self.rel));
        c.insert("ChainPos".into(), Tag::Float(self.chain_pos.to_bits()));
        if let Some(conn) = self.conn {
            c.insert("Connection".into(), ivec_tag(conn));
        }
        c.insert("Flipped".into(), Tag::Byte(self.flipped as i8));
        Tag::Compound(c)
    }

    /// `getExactTargetLocation`.
    fn location(&self, port: IVec3, reversed: bool) -> DVec3 {
        crate::chainpkg::package_position(port + self.rel, self.chain_pos, self.conn, reversed)
    }
}

// ───────────────────────── сервер ─────────────────────────

#[derive(Default)]
struct Port {
    loaded: bool,
    advancement_owner: Option<u128>,
    target: Option<Target>,
    address: String,
    accepts: bool,
    yaw: f32,
    goggles: bool,
    failed: bool,
    /// `animationProgress`: идёт (`getChaseTarget() == 1`) и значение.
    animating: bool,
    progress: f32,
    depositing: bool,
    animated: Option<ItemStack>,
    lazy: i32,
    seq: i32,
    ant_seq: i32,
    /// Свободных ячеек (для `isBackedUp` и `sendAnticipate` из тика конвейера).
    free: usize,
    filled: usize,
    openers: i32,
    save: bool,
    sync: bool,
}

impl Port {
    /// `getFilterString`.
    fn filter(&self) -> Option<String> {
        self.accepts.then(|| self.address.clone())
    }
}

static PORTS: Mutex<Option<HashMap<(String, IVec3), Port>>> = Mutex::new(None);

fn with<R>(dim: &str, pos: IVec3, f: impl FnOnce(&mut Port) -> R) -> R {
    let mut g = PORTS.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(HashMap::new).entry((dim.to_owned(), pos)).or_insert_with(|| Port { accepts: true, ..Port::default() }))
}

fn peek<R>(dim: &str, pos: IVec3, f: impl FnOnce(&Port) -> R) -> Option<R> {
    PORTS.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|m| m.get(&(dim.to_owned(), pos))).map(f)
}

pub(crate) fn clear_server() {
    mail::clear();
    *PORTS.lock().unwrap_or_else(|e| e.into_inner()) = None;
    PENDING_OPEN.lock().unwrap_or_else(|e| e.into_inner()).clear();
}

fn load(host: &dyn Host, dim: &str, pos: IVec3, nbt: &Compound) {
    with(dim, pos, |p| {
        if p.loaded {
            return;
        }
        p.loaded = true;
        p.advancement_owner = crate::advancements::owner_uuid(nbt);
        let Some(Tag::Compound(c)) = get(nbt, KEY) else { return };
        p.target = match get(c, "Target") {
            Some(Tag::Compound(t)) => Target::read(t),
            _ => None,
        };
        p.address = string(c, "AddressFilter");
        p.accepts = int(c, "AcceptsPackages") != 0;
        p.yaw = float(c, "PlacedYaw");
        p.goggles = int(c, "Goggles") != 0;
        p.failed = int(c, "FailedLastExport") != 0;
        p.seq = int(c, "Seq");
        p.ant_seq = int(c, "AntSeq");
        // `read`: незаконченная анимация начинается заново (`deferAnimationStart`).
        if let Some(b) = stack_from(host, get(c, "AnimatedPackage")) {
            p.animated = Some(b);
            p.depositing = int(c, "Deposit") != 0;
            p.animating = true;
            p.progress = 0.0;
            p.seq += 1;
        }
    });
}

/// Клиент: `failedLastExport`.
pub(crate) fn client_failed(nbt: &Compound) -> bool {
    matches!(get(nbt, KEY), Some(Tag::Compound(c)) if int(c, "FailedLastExport") != 0)
}

fn save(host: &dyn Host, p: &Port, nbt: &mut Compound) {
    let mut c = Compound::new();
    if let Some(t) = &p.target {
        c.insert("Target".into(), t.write());
    }
    c.insert("AddressFilter".into(), Tag::String(p.address.as_str().into()));
    c.insert("AcceptsPackages".into(), Tag::Byte(p.accepts as i8));
    c.insert("PlacedYaw".into(), Tag::Float(p.yaw.to_bits()));
    if p.animating
        && let Some(b) = p.animated.as_ref().and_then(|b| b.to_nbt(host))
    {
        c.insert("AnimatedPackage".into(), Tag::Compound(b));
        c.insert("Deposit".into(), Tag::Byte(p.depositing as i8));
        c.insert("Progress".into(), Tag::Float(p.progress.to_bits()));
    }
    c.insert("FailedLastExport".into(), Tag::Byte(p.failed as i8));
    c.insert("Goggles".into(), Tag::Byte(p.goggles as i8));
    c.insert("Seq".into(), Tag::Int(p.seq));
    c.insert("AntSeq".into(), Tag::Int(p.ant_seq));
    c.insert("Open".into(), Tag::Int(p.openers));
    c.insert("Empty".into(), Tag::Byte((p.filled == 0) as i8));
    nbt.insert(KEY.into(), Tag::Compound(c));
}

fn conveyor_speed(dim: &str, lift: IVec3) -> f64 {
    crate::mech::speed_at(dim, lift)
}

fn is_conveyor(host: &dyn Host, level: LevelRef, p: IVec3) -> bool {
    kinetics::block_of(&state_at(host, level, p)) == crate::chainconv::CONVEYOR
}

/// `ChainConveyorFrogportTarget.export`.
fn export(host: &dyn ServerHost, dim: &str, level: LevelRef, port: IVec3, t: &Target, b: &ItemStack, simulate: bool) -> bool {
    let lift = port + t.rel;
    if !is_conveyor(host, level, lift) {
        return false;
    }
    let conns = crate::chainconv::conns_at(host, level, lift);
    if let Some(c) = t.conn
        && !conns.contains(&c)
    {
        return false;
    }
    if simulate {
        return conveyor_speed(dim, lift) != 0.0 && crate::chainpkg::can_accept_for(host, level, dim, lift, t.conn);
    }
    let mut one = b.clone();
    let _ = one.set_count(1);
    crate::chainpkg::add(host, level, dim, lift, t.conn, crate::chainpkg::Pkg::new(t.chain_pos, one), &conns)
}

/// `ChainConveyorFrogportTarget.register`: прыжок на встречную цепь, если ход сменился.
fn register_target(host: &dyn ServerHost, dim: &str, level: LevelRef, port: IVec3, p: &mut Port) {
    let Some(mut t) = p.target else { return };
    let lift = port + t.rel;
    if !is_conveyor(host, level, lift) {
        return;
    }
    let mut actual = lift;
    if let Some(conn) = t.conn
        && (conveyor_speed(dim, lift) < 0.0) != t.flipped
    {
        deregister(host, dim, level, port, p);
        actual = lift + conn;
        if !is_conveyor(host, level, actual) {
            return;
        }
        let reversed = conveyor_speed(dim, lift) < 0.0;
        t.chain_pos = crate::chainconv::stats(lift, conn, reversed).length - t.chain_pos;
        t.conn = Some(-conn);
        t.flipped = !t.flipped;
        t.rel = actual - port;
        p.target = Some(t);
        p.save = true;
        p.sync = true;
    }
    if let Some(c) = t.conn
        && !crate::chainconv::conns_at(host, level, actual).contains(&c)
    {
        return;
    }
    let Some(filter) = p.filter() else { return };
    crate::chainpkg::register_port(host, level, dim, actual, port - actual, crate::chainpkg::Port { pos: t.chain_pos, conn: t.conn, filter });
}

/// `ChainConveyorFrogportTarget.deregister`.
fn deregister(host: &dyn ServerHost, dim: &str, level: LevelRef, port: IVec3, p: &Port) {
    let Some(t) = p.target else { return };
    let lift = port + t.rel;
    let _ = dim;
    crate::chainpkg::deregister_port(host, level, dim, lift, port - lift, p.filter().as_deref());
}

/// `startAnimation`.
fn start_animation(host: &dyn ServerHost, dim: &str, level: LevelRef, port: IVec3, p: &mut Port, b: ItemStack, deposit: bool) {
    if !package::is_package(host, &b) {
        return;
    }
    if deposit && p.target.is_none() {
        return;
    }
    let _ = dim;
    p.progress = 0.0;
    p.animating = true;
    p.animated = Some(b);
    p.depositing = deposit;
    p.seq += 1;
    p.save = true;
    p.sync = true;
    if !deposit && !crate::plot::in_area(port.x, port.z) {
        crate::advancements::event_for_owner(host, level, p.advancement_owner, crate::advancements::Builtin::Frogport);
    }
}

fn drop_at(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, b: ItemStack) {
    // `Block.popResource`: в случайной точке у центра.
    let at = pos.as_dvec3() + 0.5 + DVec3::new(crate::fx::rand() * 0.5 - 0.25, crate::fx::rand() * 0.5 - 0.25 - 0.125, crate::fx::rand() * 0.5 - 0.25);
    let _ = level.spawn_item(host, at.x, at.y, at.z, b, 10);
}

/// `PackageItem.matchAddress(box, filter)`.
fn matches(b: &ItemStack, filter: &str) -> bool {
    package::match_address(&package::address(b), filter)
}

/// Тик блок-сущности (`tick` и `lazyTick` порта): изменилась ли она.
fn be_tick(host: &mut dyn ServerHost, dim: &str, level: LevelRef, pos: IVec3, block: &str, nbt: &mut Compound, items: &mut Vec<Option<ItemStack>>) -> bool {
    load(&*host, dim, pos, nbt);
    if items.len() < SLOTS {
        items.resize(SLOTS, None);
    }
    let frog = block == FROGPORT;
    if !frog && is_postbox(block) {mail::observe(dim,pos,nbt);}
    let mut changed = false;
    let filled = items.iter().take(SLOTS).filter(|s| s.is_some()).count();
    if !frog && is_postbox(block) && level.game_time(&*host).is_some_and(|t| (t + i64::from(pos.x + pos.z)) % 10 == 0) {
        let address = peek(dim, pos, |p| p.address.clone()).unwrap_or_default();
        mail::note(dim, pos, &address, items, &*host);
    }
    with(dim, pos, |p| {
        if p.filled != filled {
            p.sync = true;
            p.save = true;
        }
        p.filled = filled;
        p.free = SLOTS - filled;
    });

    // lazyTick (раз в 10 тиков).
    let lazy = with(dim, pos, |p| {
        p.lazy -= 1;
        if p.lazy <= 0 {
            p.lazy = 10;
            true
        } else {
            false
        }
    });
    if lazy {
        let mut p = with(dim, pos, std::mem::take);
        register_target(&*host, dim, level, pos, &mut p);
        if frog && !p.animating {
            let prev = p.failed;
            if push_down(host, level, pos, &mut p, items) {
                changed = true;
            }
            pull(host, dim, level, pos, &mut p, items);
            if p.failed != prev {
                p.sync = true;
                p.save = true;
            }
        }
        with(dim, pos, |q| *q = p);
    }

    // tick: анимация лягушки.
    if frog {
        let mut p = with(dim, pos, std::mem::take);
        if p.animating {
            p.progress = (p.progress + 0.1).min(1.0);
            if p.progress > 0.9999 {
                p.progress = 1.0;
            }
            if p.depositing && p.progress > 0.5 && p.animated.is_some() {
                let b = p.animated.take().unwrap_or_else(|| unreachable!());
                let ok = p.target.is_some_and(|t| export(&*host, dim, level, pos, &t, &b, false));
                if !ok {
                    drop_at(host, level, pos, b);
                }
                p.save = true;
            }
            if p.progress >= 1.0 {
                p.animating = false;
                p.progress = 0.0;
                if !p.depositing
                    && let Some(b) = p.animated.take()
                {
                    // `ItemHandlerHelper.insertItem` в свою ячейку.
                    match items.iter_mut().take(SLOTS).find(|s| s.is_none()) {
                        Some(slot) => {
                            *slot = Some(b);
                            changed = true;
                        }
                        None => drop_at(host, level, pos, b),
                    }
                }
                p.animated = None;
                p.save = true;
                p.sync = true;
            }
        }
        with(dim, pos, |q| *q = p);
    }

    let (save_now, sync_now) = with(dim, pos, |p| (std::mem::take(&mut p.save), std::mem::take(&mut p.sync)));
    if save_now || changed {
        let filled = items.iter().take(SLOTS).filter(|s| s.is_some()).count();
        if let Some(c) = peek(dim, pos, |p| {
            let mut n = Compound::new();
            let mut q = Port { filled, ..Port::default() };
            q.target = p.target;
            q.address = p.address.clone();
            q.accepts = p.accepts;
            q.yaw = p.yaw;
            q.goggles = p.goggles;
            q.failed = p.failed;
            q.animating = p.animating;
            q.progress = p.progress;
            q.depositing = p.depositing;
            q.animated = p.animated.clone();
            q.seq = p.seq;
            q.ant_seq = p.ant_seq;
            q.openers = p.openers;
            save(&*host, &q, &mut n);
            n
        }) {
            for (k, v) in c.iter() {
                nbt.insert(k.clone(), v.clone());
            }
        }
        changed = true;
    }
    if sync_now {
        host.block_entity_sync(pos.to_array());
    }
    changed
}

/// `tryPushingToAdjacentInventories`: свои посылки (по адресу) — в хранилище снизу.
fn push_down(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, p: &mut Port, items: &mut [Option<ItemStack>]) -> bool {
    p.failed = false;
    let mut moved = false;
    if items.iter().take(SLOTS).all(|s| s.is_none()) {
        return false;
    }
    let below = pos - IVec3::Y;
    if host.block_entity(level, below.to_array()).is_none() || kinetics::block_of(&state_at(&*host, level, below)) == FROGPORT {
        return false;
    }
    if level.capability(host, &ITEMS, below.to_array(), Some(Direction::Up)).is_none() {
        return false;
    }
    let filter = p.filter();
    for slot in items.iter_mut().take(SLOTS) {
        let Some(s) = slot.clone() else { continue };
        // Обёртка автоматики отдаёт только посылки своего адреса.
        if !package::is_package(&*host, &s) || !filter.as_ref().is_some_and(|f| matches(&s, f)) {
            continue;
        }
        let mut one = s.clone();
        let _ = one.set_count(1);
        match crate::transport::insert_at(host, level, below, Some(Direction::Up), one) {
            None => {
                moved = true;
                let left = s.count() - 1;
                *slot = if left == 0 {
                    None
                } else {
                    let mut r = s;
                    let _ = r.set_count(left);
                    Some(r)
                };
            }
            Some(_) => p.failed = true,
        }
    }
    moved
}

/// `tryPullingFromOwnAndAdjacentInventories`: чужие посылки — на цепь.
fn pull(host: &mut dyn ServerHost, dim: &str, level: LevelRef, pos: IVec3, p: &mut Port, items: &mut [Option<ItemStack>]) {
    if p.animating {
        return;
    }
    let Some(t) = p.target else { return };
    let Some(probe) = package::random_box(&*host) else { return };
    if !export(&*host, dim, level, pos, &t, &probe, true) {
        return;
    }
    let filter = p.filter();
    // Своя ячейка: посылки не своего адреса.
    for slot in items.iter_mut().take(SLOTS) {
        let Some(s) = slot.clone() else { continue };
        if !package::is_package(&*host, &s) || filter.as_ref().is_some_and(|f| matches(&s, f)) {
            continue;
        }
        *slot = None;
        start_animation(&*host, dim, level, pos, p, s, true);
        return;
    }
    // Снизу (не другой порт): от упаковщика — любые, из прочих — не своего адреса.
    let below = pos - IVec3::Y;
    if host.block_entity(level, below.to_array()).is_none() {
        return;
    }
    let below_block = kinetics::block_of(&state_at(&*host, level, below)).to_owned();
    if below_block == FROGPORT {
        return;
    }
    let packager = crate::packager::is_packager(&below_block);
    let f = filter.clone();
    let pred = move |h: &dyn ServerHost, s: &ItemStack| package::is_package(h, s) && (f.is_none() || packager || !f.as_ref().is_some_and(|f| matches(s, f)));
    if let Some(s) = crate::transport::extract_at(host, level, below, Some(Direction::Up), 64, &pred) {
        start_animation(&*host, dim, level, pos, p, s, true);
    }
}

/// `ChainConveyorBlockEntity.exportToPort`: поймать посылку с цепи. false — порт занят.
pub(crate) fn catch(host: &mut dyn ServerHost, level: LevelRef, dim: &str, pos: IVec3, item: ItemStack) -> bool {
    if kinetics::block_of(&state_at(&*host, level, pos)) != FROGPORT {
        return false;
    }
    let Some((animating, free)) = peek(dim, pos, |p| (p.animating, p.free)).filter(|_| peek(dim, pos, |p| p.loaded).unwrap_or(false)) else { return false };
    if animating || free == 0 {
        return false;
    }
    let mut p = with(dim, pos, std::mem::take);
    start_animation(&*host, dim, level, pos, &mut p, item, false);
    with(dim, pos, |q| *q = p);
    true
}

/// `sendAnticipate`: посылка скоро подъедет.
pub(crate) fn anticipate(host: &mut dyn ServerHost, level: LevelRef, dim: &str, pos: IVec3) {
    let _ = (host, level);
    with(dim, pos, |p| {
        if p.animating || p.free == 0 {
            return;
        }
        p.ant_seq += 1;
        p.sync = true;
        p.save = true;
    });
}

/// `PackagePortConfigurationPacket.applySettings` + `filterChanged`.
fn configure(host: &mut dyn ServerHost, player: PlayerRef, msg: &PortConfig) {
    let Some(level) = player.entity().level(&*host) else { return };
    let Some(dim) = level.dimension().id(&*host) else { return };
    let pos = IVec3::new(msg.x, msg.y, msg.z);
    if !is_port(kinetics::block_of(&state_at(&*host, level, pos))) {
        return;
    }
    // `BlockEntityConfigurationPacket`: рядом с блоком (20 блоков).
    let Some(eye) = player.entity().position(&*host) else { return };
    if DVec3::from_array(eye).distance(crate::plot::seen_center(pos)) > 20.0 {
        return;
    }
    let address: String = msg.address.chars().take(25).collect();
    let mut p = with(&dim, pos, std::mem::take);
    if p.address == address && p.accepts == msg.accepts {
        with(&dim, pos, |q| *q = p);
        return;
    }
    deregister(&*host, &dim, level, pos, &p);
    p.address = address;
    p.accepts = msg.accepts;
    register_target(&*host, &dim, level, pos, &mut p);
    p.save = true;
    p.sync = true;
    with(&dim, pos, |q| *q = p);
}

/// `PackagePortPlacementPacket.handle`.
fn place_target(host: &mut dyn ServerHost, player: PlayerRef, msg: &PortPlace) {
    let Some(level) = player.entity().level(&*host) else { return };
    let Some(dim) = level.dimension().id(&*host) else { return };
    let pos = IVec3::new(msg.x, msg.y, msg.z);
    // `canSupport`: цепь — только у лягушки.
    if kinetics::block_of(&state_at(&*host, level, pos)) != FROGPORT {
        return;
    }
    let mut t = Target { rel: IVec3::new(msg.rx, msg.ry, msg.rz), chain_pos: msg.chain_pos, conn: msg.has_conn.then(|| IVec3::new(msg.cx, msg.cy, msg.cz)), flipped: false };
    let lift = pos + t.rel;
    if !is_conveyor(&*host, level, lift) {
        return;
    }
    let reversed = conveyor_speed(&dim, lift) < 0.0;
    let at = t.location(pos, reversed);
    if at.distance(pos.as_dvec3() + DVec3::new(0.5, 0.0, 0.5)) >= (cfg::PACKAGE_PORT_RANGE.get() as f64) + 2.0 {
        return;
    }
    // `setup`.
    t.flipped = reversed;
    let mut p = with(&dim, pos, std::mem::take);
    deregister(&*host, &dim, level, pos, &p);
    p.target = Some(t);
    p.save = true;
    p.sync = true;
    p.lazy = 0;
    with(&dim, pos, |q| *q = p);
    // `ppbe.use(player)`: меню — в тике игрока (из обработчика пакета игра его не откроет).
    PENDING_OPEN.lock().unwrap_or_else(|e| e.into_inner()).push((player.uuid(), dim, pos));
}

static PENDING_OPEN: Mutex<Vec<(u128, String, IVec3)>> = Mutex::new(Vec::new());

/// Тик игрока на сервере: открыть меню порта после установки цели.
pub(crate) fn player_tick(host: &mut dyn ServerHost, player: PlayerRef) {
    let mine: Vec<(String, IVec3)> = {
        let mut q = PENDING_OPEN.lock().unwrap_or_else(|e| e.into_inner());
        if q.is_empty() {
            return;
        }
        let uuid = player.uuid();
        let (mine, rest): (Vec<_>, Vec<_>) = q.drain(..).partition(|(u, _, _)| *u == uuid);
        *q = rest;
        mine.into_iter().map(|(_, d, p)| (d, p)).collect()
    };
    for (dim, pos) in mine {
        let Some(level) = level_of(&*host, &dim) else { continue };
        if let Some(be) = host.block_entity(level, pos.to_array()) {
            let _ = player.open_menu(host, be);
        }
    }
}

/// Игрок открыл или закрыл меню блока (`AnimatedContainerBehaviour`): лягушка приоткрывает
/// рот, ящик — дверцу (`PostboxBlockEntity.onOpenChange`).
pub(crate) fn opened(host: &mut dyn ServerHost, dim: &str, pos: IVec3, open: bool) {
    let Some(level) = level_of(&*host, dim) else { return };
    let s = state_at(&*host, level, pos);
    let block = kinetics::block_of(&s).to_owned();
    if !is_port(&block) {
        return;
    }
    let count = with(dim, pos, |p| {
        p.openers = (p.openers + if open { 1 } else { -1 }).max(0);
        p.sync = true;
        p.save = true;
        p.openers
    });
    if is_postbox(&block) {
        let want = count > 0;
        if (kinetics::prop(&s, "open") == Some("true")) != want {
            let next = s.replace(if want { "open=false" } else { "open=true" }, if want { "open=true" } else { "open=false" });
            crate::create::set_state_pub(host, dim, pos.to_array(), &next);
            crate::sounds::play(host, level, if want { "minecraft:block.barrel.open" } else { "minecraft:block.barrel.close" }, (pos.as_dvec3() + 0.5).to_array(), mod_api::SoundSource::Blocks, 1.0, 1.0);
        }
    }
}

/// `PackagePortBlockEntity.use`: с Shift — мимо, иначе меню.
fn open_by(host: &mut dyn ServerHost, player: Option<PlayerRef>, level: LevelRef, pos: IVec3) -> Option<InteractionResult> {
    let player = player?;
    if player.entity().is_shift_key_down(&*host).unwrap_or(false) {
        return None;
    }
    if let Some(held) = mod_api::LivingRef::new(player.entity()).hand_item(&*host, Hand::Main).filter(|s| s.item().id(&*host) == crate::clipboard::ID) {
        let dim = level.dimension().id(&*host)?;
        let address = peek(&dim, pos, |p| p.address.clone()).unwrap_or_default();
        note_address(host, player, &held, &address);
        return Some(InteractionResult::Success);
    }
    let be = host.block_entity(level, pos.to_array())?;
    let _ = player.open_menu(host, be);
    Some(InteractionResult::Success)
}

/// Адрес порта для клиента (`getFrogAddress`): непустой, только у лягушачьего.
pub(crate) fn client_address(host: &dyn ClientHost, level: LevelRef, pos: IVec3) -> Option<String> {
    if kinetics::block_of(&state_at(host, level, pos)) != FROGPORT {
        return None;
    }
    let nbt = host.block_entity(level, pos.to_array())?.data(host)?;
    let Some(Tag::Compound(c)) = get(&nbt, KEY) else { return None };
    Some(string(c, "AddressFilter")).filter(|a| !a.trim().is_empty())
}

/// `addAddressToClipboard`: «#адрес» в первую страницу, где до 11 записей.
fn note_address(host: &mut dyn ServerHost, player: PlayerRef, held: &ItemStack, address: &str) {
    use crate::clipboard::{CONTENT, Entry, read, write};
    if address.trim().is_empty() {
        return;
    }
    let old = package::own(held, CONTENT);
    let mut book = read(old.as_ref());
    let line = format!("#{address}");
    if book.pages.iter().flatten().any(|e| e.text == line || e.text == format!("# {address}")) {
        return;
    }
    let entry = Entry { text: line, ..Default::default() };
    match book.pages.iter_mut().find(|p| p.len() <= 11) {
        Some(p) => p.push(entry),
        None => book.pages.push(vec![entry]),
    }
    let mut next = held.clone();
    package::set_component(&mut next, CONTENT, write(&book, old.as_ref(), false));
    if mod_api::LivingRef::new(player.entity()).set_hand_item(host, Hand::Main, Some(next)).is_ok() {
        let _ = player.action_bar(host, Text::translate("create.clipboard.address_added", vec![Text::literal(address)]));
    }
}

/// Клиент: клик по порту заберёт сервер (меню), а не поставит блок из руки.
pub(crate) fn takes_click(state: &str, held: &str, sneaking: bool) -> bool {
    let block = kinetics::block_of(state);
    (block == FROGPORT && (!sneaking || held == "create:goggles")) || (is_postbox(block) && !sneaking)
}

/// Блок сломан (`destroy`): снять порт с цепи.
fn on_removed(host: &mut dyn ServerHost, dim: &str, level: LevelRef, pos: IVec3) {
    mail::remove(dim,pos);
    let p = PORTS.lock().unwrap_or_else(|e| e.into_inner()).as_mut().and_then(|m| m.remove(&(dim.to_owned(), pos)));
    let Some(p) = p else { return };
    deregister(&*host, dim, level, pos, &p);
}

/// `PackagePortAutomationInventoryWrapper`: снаружи кладут чужие посылки, забирают свои.
struct Items {
    dim: String,
    level: LevelRef,
    pos: IVec3,
}

impl Items {
    fn slot(&self, host: &dyn ServerHost, i: usize) -> Option<ItemStack> {
        host.block_entity(self.level, self.pos.to_array())?.item_slot(host, i as u32).ok().flatten()
    }

    fn filter(&self) -> Option<String> {
        peek(&self.dim, self.pos, |p| p.filter()).unwrap_or(Some(String::new()))
    }
}

impl ResourceHandler<ItemResource> for Items {
    fn size(&self, _host: &mut dyn ServerHost) -> usize {
        SLOTS
    }
    fn resource(&self, host: &mut dyn ServerHost, index: usize) -> Option<ItemResource> {
        self.slot(&*host, index).map(|s| ItemResource::of(&s))
    }
    fn amount(&self, host: &mut dyn ServerHost, index: usize) -> u32 {
        self.slot(&*host, index).map_or(0, |s| s.count())
    }
    fn capacity(&self, host: &mut dyn ServerHost, _index: usize, resource: &ItemResource) -> u32 {
        host.max_stack_size(resource.item()).unwrap_or(1)
    }
    fn is_valid(&self, host: &mut dyn ServerHost, _index: usize, resource: &ItemResource) -> bool {
        package::is_package(&*host, resource.as_stack())
    }
    fn insert(&self, host: &mut dyn ServerHost, tx: &Transaction, index: usize, resource: &ItemResource, amount: u32) -> u32 {
        let b = resource.as_stack();
        if amount == 0 || index >= SLOTS || !package::is_package(&*host, b) {
            return 0;
        }
        if self.filter().is_some_and(|f| matches(b, &f)) {
            return 0;
        }
        let max = host.max_stack_size(resource.item()).unwrap_or(1);
        let have = match self.slot(&*host, index) {
            None => 0,
            Some(s) if ItemResource::of(&s) == *resource => s.count(),
            Some(_) => return 0,
        };
        let n = amount.min(max.saturating_sub(have));
        if n == 0 {
            return 0;
        }
        let mut s = b.clone();
        if s.set_count(have + n).is_err() {
            return 0;
        }
        let Some(be) = host.block_entity(self.level, self.pos.to_array()) else { return 0 };
        match be.set_item_slot(host, tx, index as u32, Some(s)) {
            Ok(true) => n,
            _ => 0,
        }
    }
    fn extract(&self, host: &mut dyn ServerHost, tx: &Transaction, index: usize, resource: &ItemResource, amount: u32) -> u32 {
        let Some(s) = self.slot(&*host, index) else { return 0 };
        if amount == 0 || ItemResource::of(&s) != *resource || !package::is_package(&*host, &s) {
            return 0;
        }
        if !self.filter().is_some_and(|f| matches(&s, &f)) {
            return 0;
        }
        let n = amount.min(s.count());
        let left = s.count() - n;
        let next = if left == 0 {
            None
        } else {
            let mut r = s;
            let _ = r.set_count(left);
            Some(r)
        };
        let Some(be) = host.block_entity(self.level, self.pos.to_array()) else { return 0 };
        match be.set_item_slot(host, tx, index as u32, next) {
            Ok(true) => n,
            _ => 0,
        }
    }
}

// ───────────────────────── пакеты ─────────────────────────

/// Сервер → клиент: `PackagePortPlacementPacket.ClientBoundRequest`.
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct PortRequest {
    pub x: i32,
    pub y: i32,
    pub z: i32,
}

/// Клиент → сервер: `PackagePortPlacementPacket` (цель на цепи).
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct PortPlace {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub rx: i32,
    pub ry: i32,
    pub rz: i32,
    pub chain_pos: f32,
    pub has_conn: bool,
    pub cx: i32,
    pub cy: i32,
    pub cz: i32,
}

/// Клиент → сервер: `PackagePortConfigurationPacket`.
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct PortConfig {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub address: String,
    pub accepts: bool,
}

pub(crate) static TO_CLIENT: OnceLock<mod_api::ToClient<PortRequest>> = OnceLock::new();
pub(crate) static TO_SERVER_PLACE: OnceLock<mod_api::ToServer<PortPlace>> = OnceLock::new();
pub(crate) static TO_SERVER_CONFIG: OnceLock<mod_api::ToServer<PortConfig>> = OnceLock::new();

static SERVER_QUEUE: Mutex<Vec<(PlayerRef, Result<PortPlace, PortConfig>)>> = Mutex::new(Vec::new());

pub(crate) fn queue_place(p: PlayerRef, m: PortPlace) {
    SERVER_QUEUE.lock().unwrap_or_else(|e| e.into_inner()).push((p, Ok(m)));
}

pub(crate) fn queue_config(p: PlayerRef, m: PortConfig) {
    SERVER_QUEUE.lock().unwrap_or_else(|e| e.into_inner()).push((p, Err(m)));
}

/// Пакеты клиентов — в тике уровня.
pub(crate) fn server_tick(host: &mut dyn ServerHost, here: LevelRef) {
    // Блоки доступны только в тике своего измерения; ушедших игроков забыть.
    let q: Vec<_> = SERVER_QUEUE.lock().unwrap_or_else(|e| e.into_inner()).extract_if(.., |(p, _)| p.level(&*host).is_none_or(|l| l == here)).collect();
    for (p, m) in q {
        match m {
            Ok(m) => place_target(host, p, &m),
            Err(m) => configure(host, p, &m),
        }
    }
}

// ───────────────────────── блок, предмет, меню ─────────────────────────

struct PortBlock;

fn dim_level(host: &dyn ServerHost) -> Option<(String, LevelRef)> {
    let dim = host.dimension().to_owned();
    let level = level_of(host, &dim)?;
    Some((dim, level))
}

#[mod_api::horizon_part]
impl mod_api::BlockPart for PortBlock {
    /// `FrogportBlockEntity.use`: очки на голову лягушке. Остальное (меню) — игра:
    /// `ModContainer.menu`; с Shift меню не открывается (`isCrouching` → PASS).
    fn use_item_on(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseItemOnEvent<'_>) -> Option<InteractionResult> {
        let held = e.click.stack.map(|s| s.item().id(&*host)).unwrap_or_default();
        let level = level_of(&*host, e.click.dimension.key().id())?;
        let dim = e.click.dimension.key().id().to_owned();
        let pos = IVec3::from_array(e.click.pos);
        let block = kinetics::block_of(&state_at(&*host, level, pos)).to_owned();
        if block == FROGPORT && held == "create:goggles" && !peek(&dim, pos, |p| p.goggles).unwrap_or(false) {
            with(&dim, pos, |p| {
                p.goggles = true;
                p.save = true;
                p.sync = true;
            });
            let _ = level.play_sound(host, "minecraft:item.armor.equip_gold", (pos.as_dvec3() + 0.5).to_array(), mod_api::SoundSource::Blocks, 0.5, 1.0);
            return Some(InteractionResult::Success);
        }
        // `PostboxBlock` открывается только пустой рукой (`useWithoutItem`).
        if block != FROGPORT && !held.is_empty() && held != "minecraft:air" {
            return None;
        }
        let player = host.player(e.click.player);
        open_by(host, player, level, pos)
    }

    fn use_without_item(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        let level = level_of(&*host, e.click.dimension.key().id())?;
        let player = host.player(e.click.player);
        open_by(host, player, level, IVec3::from_array(e.click.pos))
    }

    fn on_destroyed_by_player(&self, host: &mut dyn ServerHost, e: &mut mod_api::OnDestroyedByPlayerEvent<'_>) -> Option<bool> {
        let level = host.player(e.player)?.entity().level(&*host)?;
        let dim = level.dimension().id(&*host)?;
        on_removed(host, &dim, level, IVec3::from_array(e.pos));
        None
    }

    fn has_analog_output(&self, _level: &dyn mod_api::LevelHost, e: &mut mod_api::HasAnalogOutputEvent) {
        e.output = true;
    }

    /// `ItemHandlerHelper.calcRedstoneFromInventory` (посылки — по одной в ячейке).
    fn analog_output(&self, _level: &dyn mod_api::LevelHost, e: &mut mod_api::AnalogOutputEvent) {
        let dim = e.dimension.key().id().to_owned();
        let p = IVec3::new(e.pos.x, e.pos.y, e.pos.z);
        let filled = peek(&dim, p, |p| p.filled).unwrap_or(0);
        e.output = if filled == 0 { 0 } else { (filled as f32 / SLOTS as f32 * 14.0).floor() as i32 + 1 };
    }
}

#[mod_api::horizon_part]
impl mod_api::BlockEntityPart for PortBlock {
    fn block_entity_on_load(&self,host:HostSide,e:&mut mod_api::BlockEntityOnLoadEvent) {
        if let HostSide::Server(h)=host && let Some(pos)=e.entity.position(h)
            && let Some(n)=e.entity.data(h) {
            mail::observe(h.dimension(),IVec3::from_array(pos),&n);
        }
    }

    fn block_entity_ticks(&self, _host: &dyn Host, e: &mut mod_api::BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut mod_api::BlockEntityTickEvent<'_>) {
        *e.reply = mod_api::BlockEntityTickReply::Unchanged;
        let Some((dim, level)) = dim_level(&*host) else { return };
        let pos = IVec3::from_array(e.pos);
        let block = kinetics::block_of(&state_at(&*host, level, pos)).to_owned();
        let ent = &mut *e.entity;
        if be_tick(host, &dim, level, pos, &block, &mut ent.nbt, &mut ent.items) {
            *e.reply = mod_api::BlockEntityTickReply::Changed;
        }
    }

    fn block_entity_update_tag(&self, e: &mut mod_api::BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let mut c = Compound::new();
        if let Some(t)=get(&e.entity.nbt,KEY){c.insert(KEY.into(),t.clone());}
        if let Some(t)=get(&e.entity.nbt,mail::KEY){c.insert(mail::KEY.into(),t.clone());}
        (!c.is_empty()).then_some(c)
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut mod_api::BlockEntitySubmitEvent<'_>) {
        let Some(s) = host.block_state_string(e.state) else { return };
        render(host, &mut *e.draw, &e.entity.nbt, &s, IVec3::from_array(e.pos));
    }

    /// `PackagePortMenu.addSlots` и `PackagePortScreen.init`: окно 220×82 и инвентарь игрока
    /// (`addPlayerSlots(38, 108)`).
    fn screen(&self, _host: &dyn Host, _e: &mut mod_api::ScreenEvent<'_>) -> Option<mod_api::Screen> {
        let mut slots = Vec::new();
        for row in 0..2 {
            for col in 0..9 {
                slots.push(Some([27.0 + col as f32 * 18.0, 9.0 + row as f32 * 18.0]));
            }
        }
        Some(mod_api::Screen {
            width: BG[2],
            height: BG[3] + INV_H,
            slots,
            inventory_y: 108.0,
            inventory_x: 38.0,
            own_labels: true,
            own_background: true,
            recipe_book: None,
            recipe_book_toggle: None,
        })
    }

    fn screen_draw(&self, host: &dyn ClientHost, e: &mut mod_api::ScreenDrawEvent<'_>) {
        screen_draw(host, &mut *e.draw, e.origin, e.block);
    }
}

/// Только посылки в ячейках порта (`SmartInventory(18, be, isPackage)`).
struct PortMenu;

#[mod_api::horizon_part]
impl mod_api::MenuPart for PortMenu {
    fn menu_slot_rules(&self, host: &dyn Host, e: &mut mod_api::MenuSlotRulesEvent<'_>) {
        if e.container == mod_api::item::menu::MenuContainer::Main && !package::is_package(host, e.stack) {
            e.may_place = false;
        }
    }
}

/// `PackagePortItem.updateCustomBlockEntityTag` и `FrogportBlock.setPlacedBy`.
struct PortItem;

#[mod_api::horizon_part]
impl mod_api::ItemPart for PortItem {
    fn on_item_use_first(&self, host:&mut dyn ServerHost,e:&mut mod_api::OnItemUseFirstEvent<'_>)->Option<InteractionResult>{
        mail::select(host,e)
    }
    fn use_on(&self,host:HostSide,e:&mut mod_api::UseOnEvent<'_>)->Option<InteractionResult>{
        mail::predict_or_validate(host,e)
    }
    fn on_block_placed_by(&self, host: &mut dyn ServerHost, e: &mut mod_api::OnBlockPlacedByEvent<'_>) {
        let Some(placer) = e.placer else { return };
        let Some((dim, level)) = dim_level(&*host) else { return };
        let pos = IVec3::from_array(e.pos);
        let block = kinetics::block_of(&state_at(&*host, level, pos)).to_owned();
        if block == FROGPORT
            && let Some(at) = placer.entity().position(&*host)
        {
            let diff = pos.as_dvec3() + 0.5 - DVec3::from_array(at);
            let yaw = (diff.x.atan2(diff.z).to_degrees() as f32 / 11.25).round() * 11.25;
            let owner = if !crate::plot::in_area(pos.x, pos.z)
                && let Some(be) = host.block_entity(level, e.pos)
            {
                let mut data = Compound::new();
                crate::advancements::set_owner(&mut data, placer);
                be.merge_data(host, data).ok().map(|_| placer.uuid())
            } else {
                None
            };
            with(&dim, pos, |p| {
                p.loaded = true;
                p.advancement_owner = owner;
                p.yaw = yaw;
                p.save = true;
                p.sync = true;
            });
        }
        if is_postbox(&block) {
            if mail::placed(host,level,placer,pos,e.stack) {
                PENDING_OPEN.lock().unwrap_or_else(|e|e.into_inner()).push((placer.uuid(),dim,pos));
            }else{
                // `flushSettings`: цель не выбрана.
                mail::notice(host,placer,"gui.package_port.not_targeting_anything");
            }
        }else if let Some(tok)=TO_CLIENT.get() {
            let _=tok.send(host,placer,&PortRequest{x:pos.x,y:pos.y,z:pos.z});
        }
    }
}

pub(crate) fn register(r: &mut dyn Registrar) {
    let posts = postbox_ids();
    let post_refs: Vec<&str> = posts.iter().map(|s| s.as_str()).collect();
    let frog_ty = r.block_entity_type(FROGPORT).blocks(&[FROGPORT]).build();
    if let Err(e) = r.block_entity_part(&frog_ty, PortBlock) {
        eprintln!("physblock: frogport not registered: {e:?}");
    }
    let post_ty = r.block_entity_type("create:package_postbox").blocks(&post_refs).build();
    if let Err(e) = r.block_entity_part(&post_ty, PortBlock) {
        eprintln!("physblock: postbox not registered: {e:?}");
    }
    r.menu_part(MENU, PortMenu);
    for id in std::iter::once(FROGPORT).chain(post_refs.iter().copied()) {
        let key = r.block_key(id);
        r.block_container(
            &key,
            mod_api::ModContainer { slots: SLOTS, faces: std::array::from_fn(|_| Vec::new()), inputs: Vec::new(), outputs: Vec::new(), menu: Some(MENU.into()) },
        );
        r.block_capability_before_game(&ITEMS, &key, |host, side, _state, _be| {
            let dim = side.level.dimension().id(&*host)?;
            Some(Box::new(Items { dim, level: side.level, pos: IVec3::from_array(side.pos) }) as Box<dyn ResourceHandler<ItemResource>>)
        });
        let item = r.item_key(id);
        r.item_part(item, PortItem);
    }
    let _ = PARTICLE_DUST.set(r.particle_key("minecraft:dust"));
    let _ = PARTICLE_BLOCK.set(r.particle_key("minecraft:block"));
}

static PARTICLE_DUST: OnceLock<mod_api::ParticleKey> = OnceLock::new();
static PARTICLE_BLOCK: OnceLock<mod_api::ParticleKey> = OnceLock::new();

// ───────────────────────── клиент: выбор цели ─────────────────────────

#[derive(Clone, Copy)]
struct Active {
    lift: IVec3,
    chain_pos: f32,
    conn: Option<IVec3>,
    exact: DVec3,
}

/// Порт на клиенте (`LerpedFloat`ы рендера).
#[derive(Default)]
struct CPort {
    seen: bool,
    last_seen: u64,
    frog: bool,
    seq: i32,
    ant_seq: i32,
    anim: Option<(f32, f32)>,
    deposit: bool,
    item: Option<ItemStack>,
    ant: (f32, f32),
    ant_on: bool,
    open: (f32, f32),
    open_target: f32,
    flag: (f32, f32),
    flag_target: f32,
    flag_settled: bool,
    empty: bool,
    target_at: Option<DVec3>,
}

#[derive(Default)]
struct Client {
    tick: u64,
    active: Option<Active>,
    ports: HashMap<IVec3, CPort>,
    sounds: Vec<(String, DVec3, f32, f32)>,
    particles: Vec<(bool, DVec3)>,
    lines: Vec<(DVec3, DVec3, u32)>,
    flush: Vec<IVec3>,
    ui: Option<Ui>,
    mouse: [f32; 2],
    close: bool,
    config: Option<PortConfig>,
}

/// Окно `PackagePortScreen` на клиенте.
#[derive(Clone)]
struct Ui {
    pos: IVec3,
    frog: bool,
    address: String,
    focused: bool,
    accepts: bool,
    has_target: bool,
    origin: [f32; 2],
}

static CLIENT: Mutex<Option<Client>> = Mutex::new(None);

fn client<R>(f: impl FnOnce(&mut Client) -> R) -> R {
    let mut g = CLIENT.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Client::default))
}

pub(crate) fn client_clear() {
    *CLIENT.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// `ChainConveyorInteractionHandler.onUse` с лягушкой в руке: место на цепи для установки.
pub(crate) fn select_chain_target(lift: IVec3, position: f32, conn: Option<IVec3>, exact: DVec3) {
    client(|c| c.active = Some(Active { lift, chain_pos: position, conn, exact }));
}

/// `PackagePortTargetSelectionHandler.validateDiff`.
fn validate_diff(target: DVec3, placed: IVec3, postbox: bool) -> Option<&'static str> {
    let source = placed.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
    let diff = target - source;
    if diff.y < 0.0 && !postbox {
        return Some("package_port.cannot_reach_down");
    }
    if diff.length() > (cfg::PACKAGE_PORT_RANGE.get() as f64) {
        return Some("package_port.too_far");
    }
    None
}

/// `ClientBoundRequest.handle` → `flushSettings`.
pub(crate) fn on_request(msg: PortRequest) {
    client(|c| c.flush.push(IVec3::new(msg.x, msg.y, msg.z)));
}

fn flush(c: &mut Client, pos: IVec3) -> Option<PortPlace> {
    let Some(a) = c.active.take() else {
        crate::chainconv::status("gui.package_port.not_targeting_anything", "");
        return None;
    };
    if validate_diff(a.exact, pos, false).is_some() {
        return None;
    }
    let rel = a.lift - pos;
    let conn = a.conn.unwrap_or(IVec3::ZERO);
    Some(PortPlace { x: pos.x, y: pos.y, z: pos.z, rx: rel.x, ry: rel.y, rz: rel.z, chain_pos: a.chain_pos, has_conn: a.conn.is_some(), cx: conn.x, cy: conn.y, cz: conn.z })
}

fn main_id(host: &dyn ClientHost) -> String {
    crate::chainconv::held_id(host, mod_api::Hand::Main)
}

fn dust(host: &mut dyn ClientHost, at: DVec3, color: u32) {
    let Some(k) = PARTICLE_DUST.get() else { return };
    let rgb = [((color >> 16) & 0xFF) as f32 / 255.0, ((color >> 8) & 0xFF) as f32 / 255.0, (color & 0xFF) as f32 / 255.0];
    host.add_particle(&mod_api::ParticleOptions::dust(k.clone(), rgb, 1.0), at.to_array(), [0.0; 3]);
}

/// `animateConnection`: точки бегут от порта к цели.
fn animate_connection(host: &mut dyn ClientHost, tick: u64, partial: f64, source: DVec3, target: DVec3, color: u32) {
    let total = 10.0;
    let segments = (total as i32 / 3) + 1;
    let offset = total / segments as f64;
    let render_time = tick as f64 + partial;
    for i in 0..segments {
        let ticks = ((render_time / 3.0) % offset) + i as f64 * offset;
        dust(host, source.lerp(target, ticks / total), color);
    }
}

fn point_box(p: DVec3, color: u32, out: &mut Vec<(DVec3, DVec3, u32)>) {
    // `chaseAABB(AABB(p, p))` с толщиной 1/5: маленький кубик.
    let d = 1.0 / 10.0;
    for (a, b) in crate::chainconv::box_edges(p - DVec3::splat(d), p + DVec3::splat(d)) {
        out.push((a, b, color));
    }
}

/// Клиентский тик: выбор цели (`PackagePortTargetSelectionHandler.tick`), анимации портов,
/// звуки и частицы.
pub(crate) fn client_tick(host: &mut dyn ClientHost) {
    let tick = client(|c| {
        c.tick += 1;
        c.lines.clear();
        c.tick
    });
    // Запросы сервера после установки.
    let flushes: Vec<IVec3> = client(|c| std::mem::take(&mut c.flush));
    for pos in flushes {
        let send = client(|c| flush(c, pos));
        if let (Some(m), Some(tok)) = (send, TO_SERVER_PLACE.get()) {
            let _ = tok.send(host, &m);
        }
    }
    if let (Some(m), Some(tok)) = (client(|c| c.config.take()), TO_SERVER_CONFIG.get()) {
        let _ = tok.send(host, &m);
    }
    if client(|c| std::mem::take(&mut c.close)) {
        let _ = host.close_screen();
    }
    selection_tick(host, tick);
    ports_tick(host, tick);
    // Звуки и частицы, заказанные рендером.
    let (sounds, parts) = client(|c| (std::mem::take(&mut c.sounds), std::mem::take(&mut c.particles)));
    let me = host.local_player().and_then(|p| p.entity().position(&*host)).map(DVec3::from_array).unwrap_or(DVec3::ZERO);
    for (id, at, vol, pitch) in sounds {
        let at = crate::client::shown_point(at.to_array(), [0.0; 3]).map_or(at, |(p, _)| DVec3::from_array(p));
        if at.distance(me) > 20.0 && id != "create:frogport_open" {
            continue;
        }
        crate::sounds::play_local(host, &id, at.to_array(), mod_api::SoundSource::Blocks, vol, pitch);
    }
    if let Some(k) = PARTICLE_BLOCK.get() {
        for (_, at) in parts {
            let y = at.y - crate::fx::rand() * 0.25;
            host.add_particle(&mod_api::ParticleOptions::block(k.clone(), "create:block/rope".into(), 0xFFFFFF), [at.x, y, at.z], [0.0; 3]);
        }
    }
}

fn selection_tick(host: &mut dyn ClientHost, tick: u64) {
    let main = main_id(&*host);
    let wrench=main=="create:wrench";
    if is_postbox(&main) {
        if let Some(p)=host.local_player() && let Some(l)=p.entity().level(&*host)
            && let Some(item)=mod_api::LivingRef::new(p.entity()).hand_item(&*host,mod_api::Hand::Main)
            && let Some(target)=mail::selection_location(&*host,l,&item)
        {
            let mut source=None;
            if let Some(mod_api::CrosshairTarget::Block{pos,hit,state,..})=host.crosshair_target() {
                let pos=IVec3::new(pos.x,pos.y,pos.z);
                source=Some(if host.block_states().replaceable(state)==Some(true){pos}else{pos+IVec3::from_array(hit.face)});
            }
            let error=source.and_then(|q|validate_diff(target,q,true));
            let color=if error.is_none(){0x9EDE73}else{0xFF7171};
            client(|c|point_box(target,color,&mut c.lines));
            if let Some(q)=source {
                crate::chainconv::status(error.unwrap_or("package_port.valid"), &format!("#{color:06X}"));
                let free = l.block_state(&*host, q.to_array()).is_some_and(|b| host.block_states().replaceable(b).unwrap_or(false));
                if !free {
                    return;
                }
                place_box(q, color);
                animate_connection(host,tick,0.0,q.as_dvec3()+DVec3::new(0.5,0.,0.5),target,color);
            }
        }
        return;
    }
    let active=client(|c|c.active);
    if !wrench && (active.is_none() || main != FROGPORT) {
        return;
    }
    let Some(mod_api::CrosshairTarget::Block { pos, hit, .. }) = host.crosshair_target() else {
        if let Some(a) = active.filter(|_| !wrench) {
            client(|c| point_box(a.exact, 0x9EDE73, &mut c.lines));
        }
        return;
    };
    let pos = IVec3::new(pos.x, pos.y, pos.z);
    let Some(level) = host.local_player().and_then(|p| p.entity().level(&*host)) else { return };
    if wrench {
        // Ключом по порту — показать его цель.
        let s = level.block_state(&*host, pos.to_array()).and_then(|b| host.block_state_string(b)).unwrap_or_default();
        if !is_port(kinetics::block_of(&s)) {
            return;
        }
        if is_postbox(kinetics::block_of(&s)) {
            if let Some(target)=mail::attachment_location(&*host,level,pos) {
                animate_connection(host,tick,0.,pos.as_dvec3()+DVec3::new(0.5,0.,0.5),target,0x9EDE73);
                client(|c|point_box(target,0x9EDE73,&mut c.lines));
            }
            return;
        }
        let Some(t) = host.block_entity(level, pos.to_array()).and_then(|be| be.data(&*host)).and_then(|d| match get(&d, KEY) {
            Some(Tag::Compound(c)) => match get(c, "Target") {
                Some(Tag::Compound(t)) => Target::read(t),
                _ => None,
            },
            _ => None,
        }) else {
            return;
        };
        let reversed = kinetics::world_speed(pos + t.rel) < 0.0;
        let target = t.location(pos, reversed);
        let source = pos.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
        animate_connection(host, tick, 0.0, source, target, 0x9EDE73);
        client(|c| point_box(target, 0x9EDE73, &mut c.lines));
        return;
    }
    let Some(a) = active else { return };
    let replaceable = level.block_state(&*host, pos.to_array()).is_some_and(|b| host.block_states().replaceable(b).unwrap_or(false));
    let placed = if replaceable { pos } else { pos + IVec3::from_array(hit.face) };
    let diff = validate_diff(a.exact, placed, false);
    let color = if diff.is_none() { 0x9EDE73 } else { 0xFF7171 };
    crate::chainconv::status(diff.unwrap_or("package_port.valid"), &format!("#{color:06X}"));
    client(|c| point_box(a.exact, color, &mut c.lines));
    let placed_ok = level.block_state(&*host, placed.to_array()).is_some_and(|b| host.block_states().replaceable(b).unwrap_or(false));
    if !placed_ok {
        return;
    }
    place_box(placed, color);
    animate_connection(host, tick, 0.0, placed.as_dvec3() + DVec3::new(0.5, 0.0, 0.5), a.exact, color);
}

/// `TargetedFrogPos`: плоский квадрат на полу клетки.
fn place_box(at: IVec3, color: u32) {
    let lo = at.as_dvec3() + DVec3::new(0.125, 0.0, 0.125);
    let hi = at.as_dvec3() + DVec3::new(0.875, 0.0, 0.875);
    client(|c| {
        for (a, b) in crate::chainconv::box_edges(lo, hi) {
            c.lines.push((a, b, color));
        }
    });
}

/// Контуры выбора для `submit_custom_geometry`.
pub(crate) fn draw_world(out: &mut Vec<mod_api::WorldLine>) {
    let lines = client(|c| c.lines.clone());
    for (a, b, color) in lines {
        out.push(mod_api::WorldLine::new(a.to_array(), b.to_array(), 0xFF00_0000 | color, 2.0, mod_api::WorldDepth::Tested));
    }
}

/// `LerpedFloat.chase(target, speed, LINEAR)` за один тик: (прежнее, новое).
fn chase(v: (f32, f32), target: f32, speed: f32) -> (f32, f32) {
    let cur = v.1;
    let next = if (target - cur).abs() <= speed { target } else { cur + speed * (target - cur).signum() };
    (cur, next)
}

fn ports_tick(host: &mut dyn ClientHost, tick: u64) {
    let mut sounds = Vec::new();
    client(|c| {
        c.ports.retain(|_, p| tick.saturating_sub(p.last_seen) < 100);
        for (pos, p) in c.ports.iter_mut() {
            let center = pos.as_dvec3() + 0.5;
            if p.frog {
                // anticipationProgress: дошла до 1 — снова 0.
                if p.ant.1 >= 1.0 {
                    p.ant = (0.0, 0.0);
                    p.ant_on = false;
                }
                // manualOpenAnimationProgress.
                let was_open = p.open.1 > 0.0;
                p.open = chase(p.open, p.open_target, 0.35);
                p.ant = if p.ant_on { chase(p.ant, 1.0, 0.1) } else { (p.ant.1, p.ant.1) };
                if was_open && p.open.1 == 0.0 {
                    sounds.push(("create:frogport_close".to_owned(), center, 1.0, 1.25 + crate::fx::rand() as f32 * 0.25));
                }
                if let Some((_, v)) = p.anim {
                    let next = (v + 0.1).min(1.0);
                    if p.deposit {
                        if next > 0.7 {
                            p.item = None;
                        }
                        if v < 0.2 && next > 0.2
                            && let Some(t) = p.target_at
                        {
                            sounds.push(("minecraft:block.chain.step".to_owned(), t, 0.25, 1.2));
                        }
                    }
                    if next >= 0.9999 {
                        p.anim = None;
                        p.item = None;
                        p.ant = (0.0, 0.0);
                        p.ant_on = false;
                    } else {
                        p.anim = Some((v, next));
                    }
                }
            } else {
                // `PostboxBlockEntity.tick` (клиент): флажок.
                let current = p.flag_target;
                if current == 0.0 || p.flag_settled {
                    let target = if p.empty { 0.0 } else { 1.0 };
                    if target != current {
                        p.flag_target = target;
                        p.flag_settled = false;
                        if target == 1.0 {
                            sounds.push(("create:contraption_assemble".to_owned(), center, 1.0, 2.0));
                        }
                    }
                }
                let settled_before = p.flag.1 > 0.15;
                p.flag = chase(p.flag, p.flag_target, 0.1);
                p.flag_settled = p.flag.1 == p.flag_target;
                if current == 0.0 && settled_before != (p.flag.1 > 0.15) {
                    sounds.push(("create:contraption_disassemble".to_owned(), center, 0.75, 1.5));
                }
            }
        }
    });
    let me = host.local_player().and_then(|p| p.entity().position(&*host)).map(DVec3::from_array).unwrap_or(DVec3::ZERO);
    for (id, at, vol, pitch) in sounds {
        let at = crate::client::shown_point(at.to_array(), [0.0; 3]).map_or(at, |(p, _)| DVec3::from_array(p));
        if at.distance(me) > 20.0 {
            continue;
        }
        crate::sounds::play_local(host, &id, at.to_array(), mod_api::SoundSource::Blocks, vol, pitch);
    }
}

// ───────────────────────── отрисовка ─────────────────────────

fn lerp(v: (f32, f32), t: f32) -> f32 {
    v.0 + (v.1 - v.0) * t
}

/// Прочитать данные порта на клиенте и заметить новые анимации.
/// Цель порта в сцене Ponder.
pub(crate) fn target_nbt(rel: IVec3, conn: Option<IVec3>, chain_pos: f32, flipped: bool) -> Tag {
    Target { rel, chain_pos, conn: conn.filter(|c| *c != IVec3::ZERO), flipped }.write()
}
fn observe(host: &dyn ClientHost, pos: IVec3, frog: bool, c: &Compound, tick: u64) {
    let seq = int(c, "Seq");
    let ant_seq = int(c, "AntSeq");
    let target = match get(c, "Target") {
        Some(Tag::Compound(t)) => Target::read(t),
        _ => None,
    };
    let target_at = target.map(|t| t.location(pos, kinetics::world_speed(pos + t.rel) < 0.0));
    let animated = stack_from(host, get(c, "AnimatedPackage"));
    let deposit = int(c, "Deposit") != 0;
    let progress = float(c, "Progress");
    let open = int(c, "Open") > 0;
    let empty = int(c, "Empty") != 0;
    let scene = crate::ponder::show::frame().is_some();
    client(|cl| {
        let p = cl.ports.entry(pos).or_default();
        p.last_seen = tick;
        p.frog = frog;
        p.target_at = target_at;
        p.open_target = if open { 1.0 } else { 0.0 };
        p.empty = empty;
        if scene {
            // В сцене порт целиком следует её данным: прошлого у него нет.
            p.anim = animated.is_some().then_some((progress, progress + 0.1));
            p.item = animated;
            p.deposit = deposit;
            p.ant = (0.0, 0.0);
            p.open = (p.open_target, p.open_target);
            p.flag = if empty { (0.0, 0.0) } else { (1.0, 1.0) };
            p.flag_target = p.flag.1;
            p.flag_settled = true;
            return;
        }
        if !p.seen {
            p.seen = true;
            p.seq = seq;
            p.ant_seq = ant_seq;
            if let Some(b) = animated.clone() {
                p.anim = Some((progress, progress));
                p.item = Some(b);
                p.deposit = deposit;
            }
            if !p.empty {
                p.flag = (1.0, 1.0);
                p.flag_target = 1.0;
                p.flag_settled = true;
            }
            return;
        }
        if seq != p.seq {
            p.seq = seq;
            if let Some(b) = animated.clone() {
                // `startAnimation` на клиенте: звуки и верёвочные частицы.
                p.anim = Some((0.0, 0.0));
                p.item = Some(b);
                p.deposit = deposit;
                let center = pos.as_dvec3() + 0.5;
                cl.sounds.push(("create:frogport_open".to_owned(), center, 0.5, 1.0));
                if deposit {
                    cl.sounds.push(("create:frogport_deposit".to_owned(), center, 1.0, 1.0));
                } else {
                    cl.sounds.push(("create:frogport_catch".to_owned(), center, 1.0, 1.0));
                    if let Some(t) = target_at {
                        for _ in 0..5 {
                            cl.particles.push((true, t));
                        }
                    }
                }
            }
        }
        if ant_seq != p.ant_seq {
            p.ant_seq = ant_seq;
            if p.anim.is_none() {
                p.ant_on = true;
            }
        }
    });
}

fn render(host: &dyn ClientHost, draw: &mut dyn mod_api::BlockEntityDrawContext, nbt: &Compound, s: &str, pos: IVec3) {
    let block = kinetics::block_of(s);
    let frog = block == FROGPORT;
    let empty = Compound::new();
    let c = match get(nbt, KEY) {
        Some(Tag::Compound(c)) => c,
        _ => &empty,
    };
    let tick = client(|c| c.tick);
    observe(host, pos, frog, c, tick);
    let pt = draw.partial();
    let address = string(c, "AddressFilter");
    if !address.trim().is_empty() && crate::ponder::show::frame().is_none() {
        nameplate(host, draw, pos, &address);
    }
    if frog {
        render_frog(host, draw, c, pos, pt);
    } else {
        render_flag(draw, s, pos, pt);
    }
}

/// `renderNameplateOnHover`: адрес над блоком, когда на него смотрят.
fn nameplate(host: &dyn ClientHost, draw: &mut dyn mod_api::BlockEntityDrawContext, pos: IVec3, text: &str) {
    let Some(mod_api::CrosshairTarget::Block { pos: at, .. }) = host.crosshair_target() else { return };
    if IVec3::new(at.x, at.y, at.z) != pos {
        return;
    }
    let Some(cam) = host.camera() else { return };
    if DVec3::from_array(cam.position).distance_squared(pos.as_dvec3() + 0.5) > 4096.0 {
        return;
    }
    let t = Text::literal(text.to_owned());
    let w = draw.text_width(&t).unwrap_or(0.0);
    draw.push();
    draw.translate([0.5, 1.25, 0.5]);
    // `cameraOrientation()`: поворот камеры (Y, затем X).
    draw.rotate_about([0.0, 1.0, 0.0], 180.0 - cam.yaw, [0.0; 3]);
    draw.rotate_about([1.0, 0.0, 0.0], -cam.pitch, [0.0; 3]);
    draw.scale([0.025, -0.025, 0.025]);
    let _ = draw.text(&t, [-w / 2.0, 0.0], 0xFFFFFF, false, None);
    draw.pop();
}

fn render_frog(host: &dyn ClientHost, draw: &mut dyn mod_api::BlockEntityDrawContext, c: &Compound, pos: IVec3, pt: f32) {
    let (anim, deposit, item, ant, open, target_at) = client(|cl| {
        let p = cl.ports.get(&pos);
        (p.and_then(|p| p.anim), p.is_some_and(|p| p.deposit), p.and_then(|p| p.item.clone()), p.map_or((0.0, 0.0), |p| p.ant), p.map_or((0.0, 0.0), |p| p.open), p.and_then(|p| p.target_at))
    });
    // `getYaw`.
    let yaw = match target_at {
        Some(t) => {
            let d = t - (pos.as_dvec3() + 0.5);
            (d.x.atan2(d.z).to_degrees() as f32) + 180.0
        }
        None => float(c, "PlacedYaw"),
    };
    let mut head_pitch = 80.0f32;
    let mut tongue_pitch = 0.0f32;
    let mut tongue_length = 0.0f32;
    let head_mod: f32;
    let animating = anim.is_some();
    let mut diff = DVec3::ZERO;
    if let Some(t) = target_at {
        diff = t - DVec3::new(0.0, if animating && deposit { 0.0 } else { 0.75 }, 0.0) - (pos.as_dvec3() + 0.5);
        tongue_pitch = (diff.y.atan2(DVec3::new(diff.x, 0.0, diff.z).length() + 3.0 / 16.0).to_degrees()) as f32;
        tongue_length = (diff.length() as f32).max(1.0);
        head_pitch = (tongue_pitch * 2.0).clamp(60.0, 100.0);
    }
    if let Some(v) = anim {
        let progress = lerp(v, pt);
        let scale;
        let item_distance;
        if deposit {
            let modifier = (1.0 - ((progress - 0.25) * 4.0 - 1.0).powi(4)).max(0.0);
            item_distance = (tongue_length * (1.0f32).min((progress - 0.25) * 3.0)).max(tongue_length * modifier);
            tongue_length *= (1.0 - ((progress * 1.25 - 0.25) * 4.0 - 1.0).powi(4)).max(0.0);
            head_mod = (1.0 - ((progress * 1.25) * 2.0 - 1.0).powi(4)).max(0.0);
            scale = 0.25 + progress * 3.0 / 4.0;
        } else {
            tongue_length *= (1.0 - progress * 1.25).max(0.0).powi(5);
            head_mod = 1.0 - ((progress * 1.5).powi(2) - 0.5).mul_add(2.0, 0.0).clamp(0.0, 1.0);
            scale = (1.0 - progress * 1.25).max(0.5);
            item_distance = tongue_length;
        }
        if let Some(b) = &item {
            render_package(host, draw, b, diff, scale, item_distance, deposit);
        }
    } else {
        tongue_length = 0.0;
        let a = lerp(ant, pt);
        head_mod = if a > 0.0 { (1.0 - ((a * 1.25) * 2.0 - 1.0).powi(4)).max(0.0) } else { 0.0 };
    }
    head_pitch *= head_mod;
    let manual = lerp(open, pt);
    head_pitch = head_pitch.max(manual * 60.0);
    tongue_length = tongue_length.max(manual * 0.25);

    let cutout = || mod_api::TerrainModelOptions::default().with_material(mod_api::TerrainMaterial::CutoutMipped);
    let pivot = [8.0 / 16.0, 10.0 / 16.0, 11.0 / 16.0];
    if let Some(m) = crate::create::model_ref(BODY) {
        draw.push();
        draw.rotate_about([0.0, 1.0, 0.0], yaw, [0.5; 3]);
        let _ = crate::create::terrain(draw, m, cutout());
        draw.pop();
    }
    let head = if int(c, "Goggles") != 0 { HEAD_GOGGLES } else { HEAD };
    if let Some(m) = crate::create::model_ref(head) {
        draw.push();
        draw.rotate_about([0.0, 1.0, 0.0], yaw, [0.5; 3]);
        draw.rotate_about([1.0, 0.0, 0.0], head_pitch, pivot);
        let _ = crate::create::terrain(draw, m, cutout());
        draw.pop();
    }
    if let Some(m) = crate::create::model_ref(TONGUE) {
        draw.push();
        draw.rotate_about([0.0, 1.0, 0.0], yaw, [0.5; 3]);
        draw.translate(pivot);
        draw.rotate_about([1.0, 0.0, 0.0], tongue_pitch, [0.0; 3]);
        draw.scale([1.0, 1.0, tongue_length / (7.0 / 16.0)]);
        draw.translate([-pivot[0], -pivot[1], -pivot[2]]);
        let _ = crate::create::terrain(draw, m, cutout());
        draw.pop();
    }
}

/// `FrogportRenderer.renderPackage`.
fn render_package(host: &dyn ClientHost, draw: &mut dyn mod_api::BlockEntityDrawContext, b: &ItemStack, diff: DVec3, scale: f32, distance: f32, deposit: bool) {
    if scale < 0.45 {
        return;
    }
    let id = crate::filters::id_of(host, b);
    let Some(style) = package::style_of(&id) else { return };
    let models = [format!("create:item/{}", id.trim_start_matches("create:")), style.rigging_model()];
    let dir = diff.normalize_or_zero() * distance as f64 - DVec3::new(0.0, if deposit { 0.75 } else { 0.0 }, 0.0);
    for (i, model) in models.iter().enumerate() {
        if i == 1 && !deposit {
            break;
        }
        let Some(m) = crate::create::model_ref(model) else { continue };
        draw.push();
        draw.translate([0.0, 3.0 / 16.0, 0.0]);
        draw.translate(dir.as_vec3().to_array());
        draw.translate([0.5; 3]);
        draw.scale([scale; 3]);
        draw.translate([-0.5; 3]);
        let _ = crate::create::terrain(draw, m, mod_api::TerrainModelOptions::default().with_material(mod_api::TerrainMaterial::Cutout));
        draw.pop();
    }
}

/// `PostboxRenderer`: флажок.
fn render_flag(draw: &mut dyn mod_api::BlockEntityDrawContext, s: &str, pos: IVec3, pt: f32) {
    let Some(m) = crate::create::model_ref(FLAG) else { return };
    let (flag, target, settled) = client(|c| c.ports.get(&pos).map_or(((0.0, 0.0), 0.0, true), |p| (p.flag, p.flag_target, p.flag_settled)));
    let value = lerp(flag, pt);
    let mut progress = (value * 5.0).min(1.0).powi(2);
    if target > 0.0 && !settled && progress == 1.0 {
        let wiggle = (value - 0.2) / 0.8;
        progress += ((wiggle * 2.0 * std::f32::consts::PI * 4.0).sin() / 8.0) / (8.0 * wiggle).max(1.0);
    }
    // `toYRot`: S 0, W 90, N 180, E 270.
    let y_rot = match kinetics::prop(s, "facing") {
        Some("south") => 0.0,
        Some("west") => 90.0,
        Some("north") => 180.0,
        _ => 270.0,
    };
    draw.push();
    draw.rotate_about([0.0, 1.0, 0.0], 180.0 - y_rot, [0.5; 3]);
    draw.rotate_about([1.0, 0.0, 0.0], -progress * 90.0, [0.0, 10.0 / 16.0, 2.0 / 16.0]);
    let _ = crate::create::terrain(draw, m, mod_api::TerrainModelOptions::default().with_material(mod_api::TerrainMaterial::Cutout));
    draw.pop();
}

// ───────────────────────── экран ─────────────────────────

/// `AllGuiTextures` из `create:gui/frogport_and_mailbox` (x, y, w, h).
const BG: [f32; 4] = [0.0, 47.0, 220.0, 82.0];
const FROG_HEADER: [f32; 4] = [0.0, 0.0, 214.0, 17.0];
const POST_HEADER: [f32; 4] = [0.0, 23.0, 214.0, 24.0];
const SLOT: [f32; 4] = [26.0, 55.0, 18.0, 18.0];
const EDIT: [f32; 4] = [230.0, 3.0, 13.0, 13.0];
const INV_W: f32 = 176.0;
const INV_H: f32 = 108.0;
const TEX: &str = "create:gui/frogport_and_mailbox";
/// `AllIcons`.
const I_CONFIRM: [f32; 2] = [0.0, 16.0];
const I_SEND_ONLY: [f32; 2] = [0.0, 192.0];
const I_SEND_AND_RECEIVE: [f32; 2] = [16.0, 192.0];
const TEXT_COLOR: u32 = 0xFF3D3C48;

fn tr(host: &dyn ClientHost, key: &str) -> String {
    host.translate(key).unwrap_or_else(|| key.to_owned())
}

/// Открывшееся окно: порт под прицелом (меню открывается кликом по нему).
fn ensure_ui(host: &dyn ClientHost, block: &str) -> Option<Ui> {
    if let Some(u) = client(|c| c.ui.clone()) {
        return Some(u);
    }
    let Some(mod_api::CrosshairTarget::Block { pos, .. }) = host.crosshair_target() else { return None };
    let pos = IVec3::new(pos.x, pos.y, pos.z);
    let level = host.local_player().and_then(|p| p.entity().level(host))?;
    let data = host.block_entity(level, pos.to_array()).and_then(|be| be.data(&*host)).unwrap_or_default();
    let c = match get(&data, KEY) {
        Some(Tag::Compound(c)) => c.clone(),
        _ => Compound::new(),
    };
    let ui = Ui {
        pos,
        frog: block == FROGPORT,
        address: string(&c, "AddressFilter"),
        focused: false,
        accepts: get(&c, "AcceptsPackages").is_none() || int(&c, "AcceptsPackages") != 0,
        has_target: get(&c, "Target").is_some() || mail::attachment_location(host,level,pos).is_some(),
        origin: [0.0; 2],
    };
    client(|cl| {
        // `onOpenedManually`: звук открытия — тому, кто открыл.
        if ui.frog {
            cl.sounds.push(("create:frogport_open".to_owned(), pos.as_dvec3() + 0.5, 0.5, 1.0));
        }
        cl.ui = Some(ui.clone());
    });
    Some(ui)
}

fn name_box_x(draw: &dyn DrawContext, origin: [f32; 2], s: &str) -> f32 {
    origin[0] + BG[2] / 2.0 - ((draw.text_width(s).min(BG[2] - 20.0)) + 10.0) / 2.0
}

fn icon_button(draw: &mut dyn DrawContext, at: [f32; 2], icon: [f32; 2], green: bool, mouse: [f32; 2]) {
    let hov = mouse[0] >= at[0] && mouse[1] >= at[1] && mouse[0] < at[0] + 18.0 && mouse[1] < at[1] + 18.0;
    let src = if hov {
        18.0
    } else if green {
        72.0
    } else {
        0.0
    };
    draw.sprite("create:gui/widgets", [src, 0.0, 18.0, 18.0], [at[0], at[1], 18.0, 18.0], None);
    draw.sprite("create:gui/icons", [icon[0], icon[1], 16.0, 16.0], [at[0] + 1.0, at[1] + 1.0, 16.0, 16.0], None);
}

fn buttons(origin: [f32; 2]) -> ([f32; 2], [f32; 2], [f32; 2]) {
    let y = origin[1] + BG[3] - 24.0;
    ([origin[0] + 37.0, y], [origin[0] + 55.0, y], [origin[0] + BG[2] - 33.0, y])
}

/// `PackagePortScreen.renderBg` (+ виджеты).
fn screen_draw(host: &dyn ClientHost, draw: &mut dyn DrawContext, origin: [f32; 2], block: &str) {
    let Some(mut ui) = ensure_ui(host, block) else { return };
    ui.origin = origin;
    // Цель могла прийти уже после открытия окна (меню открывается сразу после установки).
    ui.has_target = host
        .local_player()
        .and_then(|p| p.entity().level(host))
        .and_then(|l| host.block_entity(l, ui.pos.to_array()))
        .and_then(|be| be.data(host))
        .is_some_and(|d| matches!(get(&d, KEY), Some(Tag::Compound(c)) if get(c, "Target").is_some()));
    client(|c| {
        if let Some(u) = c.ui.as_mut() {
            u.origin = origin;
            u.has_target = ui.has_target;
        }
    });
    let mouse = client(|c| c.mouse);
    let (x, y) = (origin[0], origin[1]);
    let header = if ui.frog { FROG_HEADER } else { POST_HEADER };
    draw.sprite(TEX, header, [x, y - header[3], header[2], header[3]], None);
    draw.sprite(TEX, BG, [x, y, BG[2], BG[3]], None);
    // Адрес: пусто — имя блока; рядом карандаш, пока поле не в фокусе.
    let shown = if ui.address.is_empty() && !ui.focused { tr(host, &format!("block.create.{}", block.trim_start_matches("create:"))) } else { ui.address.clone() };
    let tx = name_box_x(draw, origin, &shown);
    let line = if ui.focused && (client(|c| c.tick) / 6) % 2 == 0 { format!("{shown}_") } else { shown.clone() };
    draw.text(&line, [tx, y - 11.0], TEXT_COLOR, false);
    if !ui.focused {
        draw.sprite(TEX, EDIT, [tx + draw.text_width(&shown) + 5.0, y - 14.0, EDIT[2], EDIT[3]], None);
    }
    // Большая иконка блока справа.
    if let Some(key) = mod_api::Identifier::parse(block).ok().and_then(|i| host.item_key(&i)) {
        draw.item(key, [x + BG[2] + 6.0, y + BG[3] - 56.0], 64.0);
    }
    // Инвентарь игрока (`renderPlayerInventory`).
    let inv_x = x + 30.0;
    let inv_y = y + 8.0 + BG[3] + INV_H - INV_H;
    draw.sprite("create:gui/player_inventory", [0.0, 0.0, INV_W, INV_H], [inv_x, inv_y, INV_W, INV_H], None);
    draw.text(&tr(host, "container.inventory"), [inv_x + 8.0, inv_y + 6.0], 0xFF404040, false);
    let (accept, dont, confirm) = buttons(origin);
    icon_button(draw, confirm, I_CONFIRM, false, mouse);
    if !ui.has_target {
        return;
    }
    draw.sprite(TEX, SLOT, [x + 13.0, y + 58.0, SLOT[2], SLOT[3]], None);
    if let Some(key) = mod_api::Identifier::parse(crate::chainconv::CONVEYOR).ok().and_then(|i| host.item_key(&i)) {
        draw.item(key, [x + 14.0, y + 59.0], 16.0);
    }
    icon_button(draw, accept, I_SEND_AND_RECEIVE, ui.accepts, mouse);
    icon_button(draw, dont, I_SEND_ONLY, !ui.accepts, mouse);
}

fn ours(screen: &mod_api::ScreenView<'_>) -> bool {
    screen.menu == Some(MENU)
}

fn inside(at: [f32; 2], m: [f32; 2], w: f32, h: f32) -> bool {
    m[0] >= at[0] && m[1] >= at[1] && m[0] < at[0] + w && m[1] < at[1] + h
}

/// Подсказки поверх окна (`renderBg`: подсказка поля адреса, `IconButton.setToolTip`).
pub(crate) fn screen_render(host: &dyn ClientHost, draw: &mut dyn DrawContext, screen: &mod_api::ScreenView<'_>) {
    if !ours(screen) {
        return;
    }
    client(|c| c.mouse = screen.mouse);
    let Some(ui) = client(|c| c.ui.clone()) else { return };
    let m = screen.mouse;
    let (x, y) = (ui.origin[0], ui.origin[1]);
    let (accept, dont, _) = buttons(ui.origin);
    let colored = |s: String, c: &str| {
        let mut st = mod_api::text::TextStyle::default();
        st.color = Some(c.to_owned());
        Text::literal(s).with_style(st)
    };
    let header = |s: String| colored(s, "#5391E1");
    let gray = |s: String| colored(s, "gray");
    if inside([x + 23.0, y - 11.0], m, BG[2] - 20.0, 10.0) && ui.has_target {
        let lines = vec![header(tr(host, "create.gui.package_port.catch_packages")), gray(tr(host, "create.gui.package_port.catch_packages_empty")), gray(tr(host, "create.gui.package_port.catch_packages_wildcard"))];
        let _ = draw.gui_tooltip(&lines, m);
    } else if ui.has_target && inside(accept, m, 18.0, 18.0) {
        let _ = draw.gui_tooltip(&[Text::literal(tr(host, "create.gui.package_port.send_and_receive"))], m);
    } else if ui.has_target && inside(dont, m, 18.0, 18.0) {
        let _ = draw.gui_tooltip(&[Text::literal(tr(host, "create.gui.package_port.send_only"))], m);
    }
}

/// Нажатие мыши в окне: поле адреса и кнопки. true — нажатие взято.
pub(crate) fn mouse_pressed(host: &dyn ClientHost, screen: &mod_api::ScreenView<'_>, button: i32) -> bool {
    if !ours(screen) || button != 0 {
        return false;
    }
    let m = screen.mouse;
    let Some(ui) = client(|c| c.ui.clone()) else { return false };
    let (x, y) = (ui.origin[0], ui.origin[1]);
    let (accept, dont, confirm) = buttons(ui.origin);
    let click = |h: &dyn ClientHost| {
        let s = mod_api::SoundPlay::ui("minecraft:ui.button.click").with_volume(0.25);
        let _ = h.play_local_sound(&s, 0);
    };
    let on_box = inside([x + 10.0, y - 14.0], m, BG[2] - 20.0, 14.0);
    client(|c| {
        if let Some(u) = c.ui.as_mut() {
            u.focused = on_box;
        }
    });
    if on_box {
        return true;
    }
    if inside(confirm, m, 18.0, 18.0) {
        click(host);
        client(|c| c.close = true);
        return true;
    }
    if ui.has_target && inside(accept, m, 18.0, 18.0) {
        click(host);
        client(|c| c.ui.as_mut().map(|u| u.accepts = true));
        return true;
    }
    if ui.has_target && inside(dont, m, 18.0, 18.0) {
        click(host);
        client(|c| c.ui.as_mut().map(|u| u.accepts = false));
        return true;
    }
    false
}

/// Клавиша в окне: правка адреса (`EditBox`, 25 знаков). true — взята.
pub(crate) fn key_pressed(screen: &mod_api::ScreenView<'_>, key: &str) -> bool {
    if !ours(screen) {
        return false;
    }
    client(|c| {
        let Some(u) = c.ui.as_mut() else { return false };
        if !u.focused {
            return false;
        }
        match key {
            "key.keyboard.escape" => false,
            "key.keyboard.enter" | "key.keyboard.keypad.enter" => {
                u.focused = false;
                true
            }
            "key.keyboard.backspace" => {
                u.address.pop();
                true
            }
            _ => true,
        }
    })
}

/// `PackagePortScreen.getExtraAreas`: the picture of the block beside the window.
pub(crate) fn extra_areas(screen: &mod_api::ScreenView<'_>) -> Option<[f32; 4]> {
    let [x, y, _, _] = screen.rect;
    ours(screen).then_some([x + BG[2], y + BG[3] - 50.0, 70.0, 60.0])
}

/// Набранный знак — в поле адреса.
pub(crate) fn char_typed(screen: &mod_api::ScreenView<'_>, ch: char) -> bool {
    if !ours(screen) {
        return false;
    }
    client(|c| {
        let Some(u) = c.ui.as_mut() else { return false };
        if !u.focused {
            return false;
        }
        if !ch.is_control() && u.address.chars().count() < 25 && ch != '§' {
            u.address.push(ch);
        }
        true
    })
}

/// Окно закрывается (`PackagePortScreen.removed`): настройки — серверу.
pub(crate) fn screen_closing(_host: &dyn ClientHost) {
    client(|c| {
        if let Some(ui) = c.ui.take() {
            c.config = Some(PortConfig { x: ui.pos.x, y: ui.pos.y, z: ui.pos.z, address: ui.address, accepts: ui.accepts });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn postbox_names() {
        assert!(is_postbox("create:light_blue_postbox"));
        assert!(!is_postbox("create:postbox"));
        assert!(is_port(FROGPORT));
    }

    #[test]
    fn reach_rules() {
        let at = IVec3::new(0, 0, 0);
        assert_eq!(validate_diff(DVec3::new(0.5, -0.5, 0.5), at, false), Some("package_port.cannot_reach_down"));
        assert_eq!(validate_diff(DVec3::new(0.5, 6.0, 0.5), at, false), Some("package_port.too_far"));
        assert_eq!(validate_diff(DVec3::new(0.5, 2.0, 2.5), at, false), None);
    }
}
