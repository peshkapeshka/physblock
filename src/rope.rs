//! Верёвка, лебёдка и крепление верёвки Create Simulated (`simulated:rope_coupling`,
//! `simulated:rope_winch`, `simulated:rope_connector`). Логика — по коду Simulated (MIT,
//! THIRD_PARTY_NOTICES.md): `RopeStrandHolderBehavior`, `RopeWinchBlockEntity`,
//! `SimBlockConfigs`; модели и текстуры — из его jar.
//!
//! - Моток (`RopeItem`): правый клик по лебёдке или креплению запоминает первый конец в самом
//!   предмете, по второму — связывает (один моток на верёвку; с Shift — сбросить). Две лебёдки не связываются, у
//!   держателя — одна верёвка, концы ближе `MAX_RANGE`. Хозяин верёвки — лебёдка (если она
//!   одна), иначе первый конец; верёвка хранится в его блок-сущности.
//! - Физика: расстояние между точками крепления не больше длины, ближе — провисает
//!   (`Scene::add_rope`); между телами или телом и миром.
//! - Лебёдка: скорость вращения → длина (`speed / 512` блока за тик, не больше 0.49); при
//!   растяжении больше чем на четверть выбирать не даёт и скрипит.
//! - Ножницы или ключ по держателю — снять верёвку (сцепка игроку); пропал держатель —
//!   верёвка рвётся, сцепка выпадает посередине.
//! - Съезд по верёвке, срезание в воздухе и подсветка концов — на клиенте, src/zipline.rs.

use super::*;
use mod_api::{
    BlockEntityPart, BlockEntityRenderBoundingBoxEvent, BlockEntitySubmitEvent, BlockEntityTickEvent, BlockEntityTickReply, BlockEntityTicksEvent,
    BlockEntityUpdateTagEvent, BlockPart, ClientHost, Compound, InteractionResult, ItemStack, PayloadCodec, Tag, WorldDrawContext,
};

pub(crate) const WINCH: &str = "simulated:rope_winch";
pub(crate) const CONNECTOR: &str = "simulated:rope_connector";
pub(crate) const COUPLING: &str = "simulated:rope_coupling";
/// `max_rope_range`.
pub(crate) fn max_range() -> f64 {
    crate::cfg::SIM_MAX_ROPE_RANGE.wide()
}
/// `max_rope_winch_stretch_allowed` (доля).
/// Предел скорости лебёдки, блоков за тик (`RopeWinchBlockEntity.getMovementSpeed`).
const MAX_SPEED: f64 = 0.49;
/// Короче лебёдка не выбирает (последний отрезок верёвки).
const MIN_LEN: f64 = 1.0;
const SAVE_KEY: &str = "PbRope";
/// `SimDataComponents.ROPE_FIRST_CONNECTION`.
pub(crate) const FIRST: &str = "simulated:rope_first_connection";

pub(crate) fn is_holder(block: &str) -> bool {
    matches!(block, WINCH | CONNECTOR)
}

// ───────────────────────── сервер ─────────────────────────

#[derive(Clone, Debug)]
struct Rope {
    other: IVec3,
    length: f64,
    stretched: bool,
    next_sound: u64,
    save: bool,
    /// Тиков подождать держатель, который только что переехал (участок тела пишется не сразу).
    grace: u32,
}

/// Сколько тиков ждать держатель после переезда блоков.
const GRACE: u32 = 200;

/// Запрос связать (выполняет тик: нужны позы тел).
struct Link {
    player: PlayerRef,
    hand: Hand,
    first: IVec3,
    second: IVec3,
}

#[derive(Default)]
struct Server {
    ropes: HashMap<(String, IVec3), Rope>,
    loaded: HashSet<(String, IVec3)>,
    links: HashMap<String, Vec<Link>>,
    /// Ключи верёвок сцены по измерениям.
    keys: HashMap<String, HashSet<u64>>,
    dirty: HashSet<String>,
    /// Снятые верёвки, чьи звук и крошки ещё не показаны: измерение, ключ, запасная точка.
    gone: Vec<(String, u64, DVec3)>,
}

static SERVER: Mutex<Option<Server>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut Server) -> R) -> R {
    let mut g = SERVER.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Server::default))
}

pub(crate) fn clear_server() {
    *SERVER.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// `getCurrentExtension` of the rope this winch holds.
pub(crate) fn length_at(dim: &str, owner: IVec3) -> f64 {
    with(|s| s.ropes.get(&(dim.to_owned(), owner)).map_or(0.0, |r| r.length))
}

fn rope_key(dim: &str, owner: IVec3) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    ("pbrope", dim, owner.x, owner.y, owner.z).hash(&mut h);
    h.finish()
}

/// Есть ли у держателя `p` верёвка (он хозяин или второй конец).
fn has_rope(s: &Server, dim: &str, p: IVec3) -> bool {
    s.ropes.contains_key(&(dim.to_owned(), p)) || s.ropes.iter().any(|((d, _), r)| d == dim && r.other == p)
}

/// Хозяин верёвки, к которой привязан держатель `p`.
fn owner_of(s: &Server, dim: &str, p: IVec3) -> Option<IVec3> {
    if s.ropes.contains_key(&(dim.to_owned(), p)) {
        return Some(p);
    }
    s.ropes.iter().find(|((d, _), r)| d == dim && r.other == p).map(|((_, o), _)| *o)
}

/// Хозяин верёвки держателя `p` (клетка мира или участка).
pub(crate) fn owner_cell(dim: &str, p: IVec3) -> Option<IVec3> {
    with(|s| owner_of(s, dim, p))
}

/// Блоки переехали (`старая клетка → новая`): тело собрано из блоков мира или встало блоками.
/// Концы верёвок едут с держателями: в Simulated блок-сущность держателя переезжает в
/// под-уровень вместе со своей верёвкой.
pub(crate) fn moved(dim: &str, map: &HashMap<IVec3, IVec3>) {
    if map.is_empty() {
        return;
    }
    crate::api::bodies::moved(dim, map);
    with(|s| {
        let keys: Vec<(String, IVec3)> = s.ropes.keys().filter(|(d, o)| d == dim && (map.contains_key(o) || s.ropes[&(d.clone(), *o)].other != *o)).cloned().collect();
        let mut changed = false;
        for k in keys {
            let new_owner = map.get(&k.1).copied();
            let new_other = map.get(&s.ropes[&k].other).copied();
            if new_owner.is_none() && new_other.is_none() {
                continue;
            }
            let Some(mut r) = s.ropes.remove(&k) else { continue };
            if let Some(o) = new_other {
                r.other = o;
            }
            r.save = true;
            r.grace = GRACE;
            let owner = new_owner.unwrap_or(k.1);
            if let Some(no) = new_owner {
                s.loaded.insert((dim.to_owned(), no));
            }
            s.ropes.insert((dim.to_owned(), owner), r);
            changed = true;
        }
        if changed {
            s.dirty.insert(dim.to_owned());
        }
    });
}

/// Блок-сущность держателя: поднять сохранённую верёвку и записать изменения. true — NBT
/// изменился.
pub(crate) fn be_tick(dim: &str, pos: IVec3, nbt: &mut Compound) -> bool {
    with(|s| {
        let key = (dim.to_owned(), pos);
        if s.loaded.insert(key.clone())
            && let Some(Tag::Compound(c)) = nbt.get(&SAVE_KEY.into())
        {
            let int = |k: &str| match c.get(&k.into()) {
                Some(Tag::Int(v)) => Some(*v),
                _ => None,
            };
            let len = match c.get(&"Len".into()) {
                Some(Tag::Double(v)) => Some(f64::from_bits(*v)),
                _ => None,
            };
            if let (Some(x), Some(y), Some(z), Some(length)) = (int("X"), int("Y"), int("Z"), len) {
                s.ropes.entry(key.clone()).or_insert(Rope { other: IVec3::new(x, y, z), length, stretched: false, next_sound: 0, save: false, grace: GRACE });
                s.dirty.insert(dim.to_owned());
            }
        }
        match s.ropes.get_mut(&key) {
            Some(r) if r.save => {
                r.save = false;
                let mut c = Compound::new();
                c.insert("X".into(), Tag::Int(r.other.x));
                c.insert("Y".into(), Tag::Int(r.other.y));
                c.insert("Z".into(), Tag::Int(r.other.z));
                c.insert("Len".into(), Tag::Double(r.length.to_bits()));
                nbt.insert(SAVE_KEY.into(), Tag::Compound(c));
                true
            }
            None if nbt.get(&SAVE_KEY.into()).is_some() => {
                nbt.remove(&SAVE_KEY.into());
                true
            }
            _ => false,
        }
    })
}

fn state_at(host: &dyn Host, level: LevelRef, p: IVec3) -> Option<String> {
    level.block_state(host, p.to_array()).and_then(|b| host.block_state_string(b))
}

/// Куда смотрит держатель.
fn facing_of(state: &str) -> IVec3 {
    kinetics::prop(state, "facing").and_then(kinetics::facing_axis).map_or(IVec3::Y, |(a, s)| kinetics::unit(a) * s)
}

/// Точка крепления в клетке (`RopeConnectorBlockEntity`: на 3/16 назад от `facing`; у
/// лебёдки — середина). `visual` — где верёвку видно (у крепления 4/16).
/// У физики — точка чуть снаружи корпуса (оттуда выходит цепочка звеньев, чтобы первое не
/// застряло в самом держателе).
fn anchor(state: &str, visual: bool) -> DVec3 {
    let f = facing_of(state).as_dvec3();
    match (kinetics::block_of(state) == CONNECTOR, visual) {
        (true, true) => DVec3::splat(0.5) - f * (4.0 / 16.0),
        (true, false) => DVec3::splat(0.5) - f * (3.0 / 16.0) + f * (1.0 / 16.0 + 0.1),
        (false, true) => DVec3::splat(0.5),
        (false, false) => DVec3::splat(0.5) + f * 0.47,
    }
}

/// Конец верёвки: тело (None — мир), точка в сетке тела (или мировая) и мировая точка.
#[derive(Clone, Copy, Debug)]
struct End {
    body: Option<u64>,
    local: DVec3,
    world: DVec3,
}

fn end_of(world: &LevelWorld, pos: IVec3, state: &str, visual: bool) -> Option<End> {
    let off = anchor(state, visual);
    if plot::in_area(pos.x, pos.z) {
        let (id, base) = bearing::parent_of(world, pos, 0)?;
        let pose = world.scene.pose(id)?;
        let local = (pos - base).as_dvec3() + off;
        return Some(End { body: Some(id), local, world: pose.to_world(local) });
    }
    let p = pos.as_dvec3() + off;
    Some(End { body: None, local: p, world: p })
}

fn play(host: &mut dyn ServerHost, level: LevelRef, sound: &str, at: DVec3, volume: f32, pitch: f32) {
    crate::sounds::play(host, level, sound, at.to_array(), mod_api::SoundSource::Blocks, volume, pitch);
}

fn coupling(host: &dyn Host) -> Option<ItemStack> {
    crate::sawing::stack_of(host, COUPLING, 1)
}

/// Ножницами по держателю `pos` (`RopeHolderBlock.shearRope`). None — клик не наш.
pub(crate) fn holder_click(host: &mut dyn ServerHost, click: &mod_api::BlockClick<'_>) -> Option<InteractionResult> {
    let held = click.stack.map(|s| s.item().id(&*host))?;
    let dim = click.dimension.key().id().to_owned();
    let level = level_of(&*host, &dim)?;
    let player = host.player(click.player)?;
    (held == "minecraft:shears" && cut_at(host, &dim, level, IVec3::from_array(click.pos), Some(player))).then_some(InteractionResult::Success)
}

/// Первый конец, запомненный в мотке.
pub(crate) fn first_of(stack: &ItemStack) -> Option<IVec3> {
    match package::own(stack, FIRST)? {
        Tag::IntArray(v) => v.as_slice().try_into().ok().map(IVec3::from_array),
        _ => None,
    }
}

fn remember(host: &mut dyn ServerHost, player: PlayerRef, hand: Hand, first: Option<IVec3>) {
    railway::held_selection::edit(host, player, hand, COUPLING, |_| true, |st| {
        package::set_component(st, FIRST, first.map(|p| Tag::IntArray(p.to_array().to_vec())));
    });
}

/// `RopeItem.useOn` по клетке `pos` (на теле — клетка участка). false — клик не наш.
pub(crate) fn coupling_click(host: &mut dyn ServerHost, player: PlayerRef, hand: Hand, dim: &str, pos: IVec3, sneaking: bool) -> bool {
    if sneaking {
        remember(host, player, hand, None);
        return true;
    }
    let holder = level_of(&*host, dim).and_then(|l| state_at(&*host, l, pos)).is_some_and(|s| is_holder(kinetics::block_of(&s)));
    if !holder || with(|s| owner_of(s, dim, pos)).is_some() {
        return false;
    }
    let first = mod_api::LivingRef::new(player.entity()).hand_item(&*host, hand).and_then(|s| first_of(&s));
    remember(host, player, hand, if first.is_none() { Some(pos) } else { None });
    if let Some(first) = first {
        with(|s| s.links.entry(dim.to_owned()).or_default().push(Link { player, hand, first, second: pos }));
    }
    true
}

/// `RopeItem`.
struct Coupling;

#[mod_api::horizon_part]
impl mod_api::ItemPart for Coupling {
    fn use_on(&self, host: mod_api::HostSide, e: &mut mod_api::UseOnEvent<'_>) -> Option<InteractionResult> {
        let pos = IVec3::from_array(e.pos);
        let ours = match host {
            mod_api::HostSide::Server(h) => {
                let player = h.player(e.player)?;
                let dim = h.dimension().to_owned();
                let sneaking = player.entity().is_shift_key_down(&*h) == Some(true);
                coupling_click(h, player, e.hand, &dim, pos, sneaking)
            }
            mod_api::HostSide::Client(h) => {
                let entity = h.local_player()?.entity();
                let state = entity.level(&*h).and_then(|l| l.block_state(&*h, e.pos)).and_then(|s| h.block_state_string(s)).unwrap_or_default();
                entity.is_shift_key_down(&*h) == Some(true) || is_holder(kinetics::block_of(&state)) && !client_has_rope(pos)
            }
        };
        ours.then_some(InteractionResult::Success)
    }
}

/// Снять верёвку держателя `pos` (`destroyRope`): моток — игроку. true — была верёвка.
pub(crate) fn cut_at(host: &mut dyn ServerHost, dim: &str, level: LevelRef, pos: IVec3, player: Option<PlayerRef>) -> bool {
    let Some(owner) = with(|s| owner_of(s, dim, pos)) else { return false };
    let at = pos.as_dvec3() + 0.5;
    with(|s| {
        s.dirty.insert(dim.to_owned());
        s.ropes.remove(&(dim.to_owned(), owner));
        s.gone.push((dim.to_owned(), rope_key(dim, owner), at));
    });
    if player.and_then(|p| p.is_creative(&*host)) != Some(true)
        && let Some(item) = coupling(&*host)
        && !player.is_some_and(|p| p.give_stack(host, item.clone()).is_ok())
    {
        let _ = level.spawn_item_with_motion(host, at.x, at.y, at.z, item, [0.0, 0.1, 0.0], 10);
    }
    true
}

/// Звук и крошки верёвки в каждой её точке.
fn burst(host: &mut dyn ServerHost, level: LevelRef, points: &[DVec3]) {
    for p in points {
        play(host, level, "minecraft:block.wool.break", *p, 0.5, 1.0);
        fx::block_dust(host, level, *p, "create:rope", 0.1, 0.1, 10);
    }
}

/// `RopeItem.attachRope`: связать держатели; false — нельзя (сообщений у Create Simulated нет).
fn link(host: &mut dyn ServerHost, world: &LevelWorld, dim: &str, level: LevelRef, l: &Link) -> bool {
    link_ends(host, world, dim, level, l).is_some()
}

fn link_ends(host: &mut dyn ServerHost, world: &LevelWorld, dim: &str, level: LevelRef, l: &Link) -> Option<()> {
    let sa = state_at(&*host, level, l.first)?;
    let sb = state_at(&*host, level, l.second)?;
    let (ba, bb) = (kinetics::block_of(&sa), kinetics::block_of(&sb));
    if l.first == l.second || !is_holder(ba) || !is_holder(bb) || ba == WINCH && bb == WINCH {
        return None;
    }
    if with(|s| has_rope(s, dim, l.first) || has_rope(s, dim, l.second)) {
        return None;
    }
    let ea = end_of(world, l.first, &sa, false)?;
    let eb = end_of(world, l.second, &sb, false)?;
    let d = ea.world.distance(eb.world);
    if d >= max_range() {
        return None;
    }
    // Хозяин — лебёдка, если она одна, иначе первый конец.
    let (owner, other) = if bb == WINCH { (l.second, l.first) } else { (l.first, l.second) };
    // Моток тратится (кроме творчества).
    if l.player.is_creative(&*host) != Some(true) {
        let living = mod_api::LivingRef::new(l.player.entity());
        let held = living.hand_item(&*host, l.hand).filter(|s| s.item().id(&*host) == COUPLING)?;
        let _ = living.set_hand_item(host, l.hand, held.shrink(1));
    }
    with(|s| {
        s.ropes.insert((dim.to_owned(), owner), Rope { other, length: d.max(0.1), stretched: false, next_sound: 0, save: true, grace: 0 });
        s.dirty.insert(dim.to_owned());
    });
    crate::simulated::awards::award(host, l.player, "learning_the_ropes");
    play(host, level, "minecraft:block.wool.place", ea.world, 0.5, 1.0);
    play(host, level, "minecraft:block.wool.place", eb.world, 0.5, 1.0);
    Some(())
}

/// Тик верёвок измерения: связать запрошенные, проверить концы, лебёдки, физика, клиенты.
pub(crate) fn server_tick(host: &mut dyn ServerHost, world: &mut LevelWorld, dim: &str, level: LevelRef, speeds: &HashMap<IVec3, f64>) {
    let gone: Vec<_> = with(|s| s.gone.extract_if(.., |g| g.0 == dim).collect());
    for (_, key, at) in gone {
        burst(host, level, &world.scene.rope_points(key).unwrap_or_else(|| vec![at]));
    }
    let links = with(|s| s.links.remove(dim)).unwrap_or_default();
    for l in links {
        link(host, world, dim, level, &l);
    }
    let tick = world.tick;
    let ropes: Vec<(IVec3, Rope)> = with(|s| s.ropes.iter().filter(|((d, _), _)| d == dim).map(|((_, o), r)| (*o, r.clone())).collect());
    let mut alive = HashSet::new();
    for (owner, mut r) in ropes {
        let (Some(so), Some(sb)) = (state_at(&*host, level, owner), state_at(&*host, level, r.other)) else {
            // Чанк не загружен — ждать.
            continue;
        };
        let ends = (end_of(world, owner, &so, false), end_of(world, r.other, &sb, false));
        if (!is_holder(kinetics::block_of(&so)) || !is_holder(kinetics::block_of(&sb))) && r.grace > 0 {
            // Держатель только что переехал: его клетку на участке ещё не записали.
            with(|s| {
                if let Some(x) = s.ropes.get_mut(&(dim.to_owned(), owner)) {
                    x.grace = x.grace.saturating_sub(1);
                }
            });
            continue;
        }
        if !is_holder(kinetics::block_of(&so)) || !is_holder(kinetics::block_of(&sb)) {
            // Держатель пропал — верёвка рвётся, моток выпадает у него
            // (`destroyRopeIfAttachmentBroken`).
            let lost = if is_holder(kinetics::block_of(&so)) { ends.1.or(ends.0) } else { ends.0.or(ends.1) };
            let at = lost.map_or(owner.as_dvec3() + 0.5, |e| e.world);
            with(|s| {
                s.ropes.remove(&(dim.to_owned(), owner));
                s.dirty.insert(dim.to_owned());
            });
            burst(host, level, &world.scene.rope_points(rope_key(dim, owner)).unwrap_or_else(|| vec![at]));
            if fx::rule(&*host, level, "block_drops")
                && let Some(item) = coupling(&*host)
            {
                let _ = level.spawn_item_with_motion(host, at.x, at.y, at.z, item, [0.0, 0.1, 0.0], 10);
            }
            continue;
        }
        let (Some(ea), Some(eb)) = ends else { continue };
        // Растяжение — по пути верёвки (огибая блоки), а не по прямой.
        let key0 = rope_key(dim, owner);
        let dist = world.scene.rope_points(key0).map_or_else(|| ea.world.distance(eb.world), |p| path_len(&p));
        let before = r.length;
        // Лебёдка: скорость → длина.
        if kinetics::block_of(&so) == WINCH {
            let speed = speeds.get(&owner).copied().unwrap_or(0.0);
            let dl = (speed / 512.0).clamp(-MAX_SPEED, MAX_SPEED);
            let stretched = dist > r.length * (1.0 + crate::cfg::SIM_MAX_ROPE_STRETCH_ALLOWED.wide() / 100.0);
            if stretched && !r.stretched {
                r.next_sound = tick;
            }
            r.stretched = stretched;
            if stretched && tick >= r.next_sound {
                play(host, level, "simulated:block.rope_winch.stretch", ea.world, 0.1, 0.8 + 0.2 * fx::rand() as f32);
                r.next_sound = tick + 100 + (fx::rand() * 200.0) as u64;
            }
            let can = if dl < 0.0 { !stretched } else { r.length < max_range() };
            if can && dl != 0.0 {
                r.length = (r.length + dl).clamp(MIN_LEN.min(before), max_range().max(before));
            }
        }
        // Физика: цепочка звеньев между концами (тела, мир).
        let key = rope_key(dim, owner);
        if !world.scene.rope_alive(key, ea.body, eb.body) {
            world.scene.add_rope(key, ea.body, ea.local, eb.body, eb.local, r.length);
        } else if r.length != before {
            world.scene.set_rope_length(key, r.length);
        }
        alive.insert(key);
        let changed = r.length != before;
        with(|s| {
            if let Some(x) = s.ropes.get_mut(&(dim.to_owned(), owner)) {
                x.length = r.length;
                x.stretched = r.stretched;
                x.next_sound = r.next_sound;
                x.grace = 0;
                if changed {
                    x.save = true;
                    s.dirty.insert(dim.to_owned());
                }
            }
        });
    }
    // Верёвки сцены, которых больше нет.
    let old = with(|s| std::mem::replace(s.keys.entry(dim.to_owned()).or_default(), alive.clone()));
    for k in old.difference(&alive) {
        world.scene.remove_rope(*k);
    }
    broadcast(host, world, dim, level, tick);
}

/// Длина ломаной.
fn path_len(p: &[DVec3]) -> f64 {
    p.windows(2).map(|w| w[0].distance(w[1])).sum()
}

/// Сообщение съезжающего (`RopeRidingPacket`, `RopeBreakPacket`): `cell` — хозяин верёвки.
pub(crate) fn from_player(host: &mut dyn ServerHost, world: &LevelWorld, dim: &str, level: LevelRef, player: PlayerRef, cell: IVec3, what: i32) {
    if what == zipline::SWING {
        let _ = mod_api::LivingRef::new(player.entity()).swing(host, Hand::Main, true);
        return;
    }
    if what != zipline::BREAK {
        let _ = player.entity().reset_fall_distance(host);
        if what == zipline::RIDE
            && let Some(mut a) = player.abilities(&*host).filter(|a| a.flying)
        {
            a.flying = false;
            player.set_abilities(host, a);
        }
        chainconv::hang(host, player, what == zipline::STOP);
        return;
    }
    let Some(owner) = owner_cell(dim, cell) else { return };
    let Some(eye) = player.entity().eye_position(&*host).map(DVec3::from_array) else { return };
    // Срезать можно только верёвку рядом с игроком.
    let near = world.scene.rope_points(rope_key(dim, owner)).is_some_and(|p| {
        p.windows(2).any(|w| {
            let d = w[1] - w[0];
            let t = ((eye - w[0]).dot(d) / d.length_squared().max(1e-9)).clamp(0.0, 1.0);
            (w[0] + d * t).distance(eye) < 12.0
        })
    });
    if near {
        cut_at(host, dim, level, owner, Some(player));
    }
}

// ───────────────────────── сеть ─────────────────────────

#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct NetEnd {
    /// Тело (0 — мир) и точка в его сетке (у мира — мировая).
    pub body: i64,
    pub x: f64,
    pub y: f64,
    pub z: f64,
    /// Клетка держателя (у тела — на участке).
    pub bx: i32,
    pub by: i32,
    pub bz: i32,
}

#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct NetRope {
    pub a: NetEnd,
    pub b: NetEnd,
    pub length: f64,
    /// Хозяин: лебёдка (свой рисунок мотка).
    pub winch: bool,
    /// Звенья физики между концами: мировая точка первого и смещения остальных (x, y, z…).
    pub ox: f64,
    pub oy: f64,
    pub oz: f64,
    pub pts: Vec<f32>,
}

/// Верёвки измерения (сервер → клиент).
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct RopeMsg {
    pub dim: String,
    pub ropes: Vec<NetRope>,
}

pub(crate) static TO_CLIENT: OnceLock<mod_api::ToClient<RopeMsg>> = OnceLock::new();

fn net_end(e: End, cell: IVec3) -> NetEnd {
    NetEnd { body: e.body.unwrap_or(0) as i64, x: e.local.x, y: e.local.y, z: e.local.z, bx: cell.x, by: cell.y, bz: cell.z }
}

fn broadcast(host: &mut dyn ServerHost, world: &LevelWorld, dim: &str, level: LevelRef, tick: u64) {
    let keys: Vec<u64> = with(|s| s.ropes.keys().filter(|(d, _)| d == dim).map(|(_, o)| rope_key(dim, *o)).collect());
    let moving = keys.iter().any(|k| world.scene.rope_moving(*k));
    let dirty = with(|s| s.dirty.remove(dim));
    if !dirty && !moving && tick % 20 != 0 {
        return;
    }
    let Some(tok) = TO_CLIENT.get() else { return };
    let list: Vec<(IVec3, Rope)> = with(|s| s.ropes.iter().filter(|((d, _), _)| d == dim).map(|((_, o), r)| (*o, r.clone())).collect());
    let mut ropes = Vec::new();
    for (owner, r) in list {
        let (Some(so), Some(sb)) = (state_at(&*host, level, owner), state_at(&*host, level, r.other)) else { continue };
        let (Some(a), Some(b)) = (end_of(world, owner, &so, true), end_of(world, r.other, &sb, true)) else { continue };
        let phys = world.scene.rope_points(rope_key(dim, owner)).unwrap_or_default();
        let inner = if phys.len() > 2 { &phys[1..phys.len() - 1] } else { &[][..] };
        let o = inner.first().copied().unwrap_or(DVec3::ZERO);
        let pts = inner.iter().flat_map(|p| { let d = *p - o; [d.x as f32, d.y as f32, d.z as f32] }).collect();
        ropes.push(NetRope { a: net_end(a, owner), b: net_end(b, r.other), length: r.length, winch: kinetics::block_of(&so) == WINCH, ox: o.x, oy: o.y, oz: o.z, pts });
    }
    for p in level_players(&*host, level) {
        let msg = RopeMsg { dim: dim.to_owned(), ropes: ropes.clone() };
        let _ = tok.send(host, p, &msg);
    }
}

// ───────────────────────── клиент ─────────────────────────

#[derive(Default)]
struct Client {
    ropes: Vec<NetRope>,
    /// Точки физики каждой верёвки (по индексу в `ropes`) в прошлом сообщении — от них к
    /// новым верёвка рисуется плавно по доле тика, а не скачком 20 раз в секунду.
    prev: Vec<Vec<DVec3>>,
    holders: HashSet<IVec3>,
}

/// Ключ верёвки у клиента: клетка хозяина и его тело.
fn net_key(r: &NetRope) -> (i64, i32, i32, i32) {
    (r.a.body, r.a.bx, r.a.by, r.a.bz)
}

/// Мировые точки физики верёвки из сообщения.
fn net_points(r: &NetRope) -> Vec<DVec3> {
    let o = DVec3::new(r.ox, r.oy, r.oz);
    r.pts.chunks(3).map(|c| o + DVec3::new(c[0] as f64, c[1] as f64, c[2] as f64)).collect()
}

static CLIENT: Mutex<Option<Client>> = Mutex::new(None);

fn with_client<R>(f: impl FnOnce(&mut Client) -> R) -> R {
    let mut g = CLIENT.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Client::default))
}

pub fn client_clear() {
    *CLIENT.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

pub fn on_msg(msg: RopeMsg) {
    with_client(|c| {
        c.holders = msg.ropes.iter().flat_map(|r| [IVec3::new(r.a.bx, r.a.by, r.a.bz), IVec3::new(r.b.bx, r.b.by, r.b.bz)]).collect();
        // Прошлые точки — у той же верёвки (по хозяину); точки лебёдка прибавляет и убирает у
        // конца `a`, поэтому старые и новые точки сопоставляются от конца `b`.
        let old: HashMap<_, Vec<DVec3>> = c.ropes.iter().map(|r| (net_key(r), net_points(r))).collect();
        c.prev = msg
            .ropes
            .iter()
            .map(|r| {
                let now = net_points(r);
                let Some(before) = old.get(&net_key(r)) else { return now };
                let (n, m) = (now.len(), before.len());
                (0..n).map(|i| if i + m >= n { before[i + m - n] } else { now[i] }).collect()
            })
            .collect();
        c.ropes = msg.ropes;
    });
}

/// Привязана ли к держателю `pos` верёвка (моток лебёдки, узел крепления).
pub fn client_has_rope(pos: IVec3) -> bool {
    if let Some((f, p)) = crate::ponder::show::at(pos.to_array()) {
        return f.stage.cells.get(&p).is_some_and(|c| c.data.get("Attached") == Some(&mod_api::serde_json::Value::Bool(true)));
    }
    with_client(|c| c.holders.contains(&pos))
}

/// Конец верёвки в кадре: в позе тела, в которой оно сейчас нарисовано.
fn end_frame(e: &NetEnd, partial: f64) -> Option<DVec3> {
    let p = DVec3::new(e.x, e.y, e.z);
    if e.body == 0 {
        return Some(p);
    }
    let pose = crate::client::frame_pose(e.body as u64, partial).or_else(|| crate::client::body_pose(e.body as u64))?;
    Some(pose.to_world(p))
}

/// Линия верёвки в кадре: концы в позах тел, точки физики — между прошлым и новым
/// сообщением по доле тика. Как в Simulated, звенья прямые. Без точек физики — парабола провиса.
fn rope_line(r: &NetRope, prev: Option<&Vec<DVec3>>, partial: f64) -> Option<Vec<DVec3>> {
    let (a, b) = (end_frame(&r.a, partial)?, end_frame(&r.b, partial)?);
    if (a.distance(b) - r.length).abs() > 200.0 {
        return None;
    }
    let now = net_points(r);
    if now.is_empty() {
        let n = (r.length.max(a.distance(b)).ceil() as usize).clamp(1, 128);
        return Some((0..=n).map(|i| sag_point(a, b, r.length, i as f64 / n as f64)).collect());
    }
    let t = partial.clamp(0.0, 1.0);
    let mut ctrl = Vec::with_capacity(now.len() + 2);
    ctrl.push(a);
    ctrl.extend(now.iter().enumerate().map(|(i, p)| prev.and_then(|v| v.get(i)).map_or(*p, |q| q.lerp(*p, t))));
    ctrl.push(b);
    // Только что выпущенное звено ещё не видно.
    while ctrl.len() > 2 && ctrl[0].distance_squared(ctrl[1]) < 1e-3 {
        ctrl.remove(0);
    }
    Some(ctrl)
}

/// Точка верёвки длиной `len` между `a` и `b` в доле `t`: провис параболой вниз
/// (длина дуги ≈ хорда + 8s²/3d).
fn sag_point(a: DVec3, b: DVec3, len: f64, t: f64) -> DVec3 {
    let d = a.distance(b);
    let sag = if d > 0.01 && len > d { (3.0 * d * (len - d) / 8.0).sqrt().min(len * 0.5) } else { 0.0 };
    a.lerp(b, t) - DVec3::Y * (4.0 * sag * t * (1.0 - t))
}

pub(crate) fn light_at(host: &dyn ClientHost, p: DVec3) -> mod_api::LightCoords {
    let Some(level) = host.local_player().and_then(|pl| pl.entity().level(host)) else { return mod_api::LightCoords::FULL_BRIGHT };
    let q = p.floor().as_ivec3().to_array();
    let block = level.brightness(host, mod_api::LightLayer::Block, q).unwrap_or(15).clamp(0, 15) as u8;
    let sky = level.brightness(host, mod_api::LightLayer::Sky, q).unwrap_or(15).clamp(0, 15) as u8;
    mod_api::LightCoords::new(block, sky).unwrap_or(mod_api::LightCoords::FULL_BRIGHT)
}

/// Поворот звена, идущего вдоль `d`: от вертикали кратчайшей дугой; у звена вниз — от низа,
/// чтобы у отвесной верёвки грани не крутились.
pub(crate) fn turn(d: DVec3) -> DQuat {
    if d.y < -0.15 {
        DQuat::from_rotation_arc(DVec3::NEG_Y, d) * DQuat::from_rotation_z(std::f64::consts::PI)
    } else {
        DQuat::from_rotation_arc(DVec3::Y, d)
    }
}

/// Модель в точке `at`: повёрнута на `q`, растянута вдоль на `len`, её точка `pivot` — в `at`.
fn placed(host: &dyn ClientHost, at: DVec3, q: DQuat, len: f64, pivot: DVec3) -> mod_api::ModelInstance {
    let axes = [q * DVec3::X, q * DVec3::Y * len, q * DVec3::Z];
    let mut tr = [0.0f32; 12];
    for i in 0..3 {
        for (k, a) in axes.iter().enumerate() {
            tr[i * 4 + k] = a[i] as f32;
        }
    }
    let corner = at - axes[0] * pivot.x - axes[1] * pivot.y - axes[2] * pivot.z;
    mod_api::ModelInstance::new(corner.to_array(), tr, 0xFFFF_FFFF, light_at(host, at), mod_api::Overlay::NONE)
}

/// Мировой проход: верёвки. Звено — модель `rope/rope` с одной полной текстурой на звено, на
/// стыках звеньев — `rope/knot` (вид `RopeStrandRenderer` Simulated).
pub fn draw_world(host: &dyn ClientHost, draw: &mut dyn WorldDrawContext, partial: f32) {
    let (Some(link), Some(knot)) = (crate::create::model_ref("simulated:block/rope/rope"), crate::create::model_ref("simulated:block/rope/knot")) else { return };
    let (ropes, prev) = with_client(|c| (c.ropes.clone(), c.prev.clone()));
    let (mut links, mut knots) = (Vec::new(), Vec::new());
    for (i, r) in ropes.iter().enumerate() {
        let Some(line) = rope_line(r, prev.get(i), partial as f64) else { continue };
        for (k, w) in line.windows(2).enumerate() {
            let len = w[0].distance(w[1]);
            if len < 1e-3 {
                continue;
            }
            let q = turn((w[1] - w[0]) / len);
            links.push(placed(host, w[0], q, len, DVec3::new(0.5, 0.0, 0.5)));
            if k > 0 {
                knots.push(placed(host, w[0], q, 1.0, DVec3::splat(0.5)));
            }
        }
    }
    for (model, list) in [(link, links), (knot, knots)] {
        if !list.is_empty() {
            let _ = draw.draw_model_instances(model, &list[..list.len().min(16_000)]);
        }
    }
}

/// Линии верёвок клиента: тело и клетка хозяина, точки в мире.
pub(crate) fn lines() -> Vec<((i64, IVec3), Vec<DVec3>)> {
    let ropes = with_client(|c| c.ropes.clone());
    ropes.iter().filter_map(|r| Some(((r.a.body, IVec3::new(r.a.bx, r.a.by, r.a.bz)), rope_line(r, None, 1.0)?))).collect()
}

// ───────────────────────── крепление ─────────────────────────

/// Крепление верёвки: блок-сущность хранит верёвку (если он хозяин), рисует узел.
pub(crate) struct Connector;

/// Повороты моделей держателя по `facing` и `axis_along_first` — как в его файле состояний.
fn holder_turns(state: &str) -> (i32, i32) {
    let along = kinetics::prop(state, "axis_along_first") == Some("true");
    match (kinetics::prop(state, "facing").unwrap_or("up"), along) {
        ("down", false) => (270, 90),
        ("down", true) => (270, 0),
        ("up", false) => (90, 90),
        ("up", true) => (90, 0),
        ("east", _) => (0, 270),
        ("west", _) => (0, 90),
        ("north", _) => (0, 180),
        _ => (0, 0),
    }
}

#[mod_api::horizon_part]
impl BlockEntityPart for Connector {
    fn block_entity_ticks(&self, _host: &dyn Host, e: &mut BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut BlockEntityTickEvent<'_>) {
        *e.reply = BlockEntityTickReply::Unchanged;
        let dim = host.dimension().to_owned();
        if be_tick(&dim, IVec3::from_array(e.pos), &mut e.entity.nbt) {
            *e.reply = BlockEntityTickReply::Changed;
        }
    }

    fn block_entity_update_tag(&self, _e: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        Some(Compound::new())
    }

    fn block_entity_render_bounding_box(&self, _host: &dyn ClientHost, e: &mut BlockEntityRenderBoundingBoxEvent<'_>) {
        *e.bounds = [-1.0, -1.0, -1.0, 2.0, 2.0, 2.0];
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut BlockEntitySubmitEvent<'_>) {
        // RopeConnectorRenderer: узел — когда привязана верёвка.
        if !client_has_rope(IVec3::from_array(e.pos)) {
            return;
        }
        let Some(s) = host.block_state_string(e.state) else { return };
        crate::create::draw_model(&mut *e.draw, "simulated:block/rope_connector/knot", &kinetics::turn_steps(holder_turns(&s)), None);
    }
}

#[mod_api::horizon_part]
impl BlockPart for Connector {
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<mod_api::BlockState>> {
        let name = level.state_string(e.state)?;
        level.block_state_id(&mech::rope_holder_state(&name, e.context)).map(Some)
    }

    fn use_item_on(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseItemOnEvent<'_>) -> Option<InteractionResult> {
        holder_click(host, e.click)
    }
}

pub(crate) fn register(r: &mut dyn mod_api::Registrar) {
    let ty = r.block_entity_type(CONNECTOR).blocks(&[CONNECTOR]).build();
    // Часть блок-сущности сама цепляется и к блоку.
    if let Err(e) = r.block_entity_part(&ty, Connector) {
        eprintln!("physblock: rope attachment not registered: {e:?}");
    }
    let item = r.item_key(COUPLING);
    r.item_part(item, Coupling);
    // `RopeConnectorBlock`, `RopeWinchBlock`: held by the block behind.
    for id in [CONNECTOR, "simulated:rope_winch"] {
        crate::api::contraptions::BlockRules::new().attached_to(|s, d| s.facing() == Some(crate::api::opposite(d))).takes_support().register(id);
    }
    zipline::register(r);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sag_keeps_ends_and_hangs_with_slack() {
        let (a, b) = (DVec3::new(0.0, 10.0, 0.0), DVec3::new(10.0, 10.0, 0.0));
        assert_eq!(sag_point(a, b, 10.0, 0.0), a);
        assert_eq!(sag_point(a, b, 10.0, 1.0), b);
        // Натянута — прямая; с запасом 1 блок — середина ниже на ~1.94.
        assert!((sag_point(a, b, 10.0, 0.5).y - 10.0).abs() < 1e-9);
        let mid = sag_point(a, b, 11.0, 0.5);
        assert!((mid.y - (10.0 - (30.0f64 / 8.0).sqrt())).abs() < 1e-9, "{mid:?}");
    }

    #[test]
    fn links_turn_along_the_rope() {
        for d in [DVec3::Y, DVec3::NEG_Y, DVec3::X, DVec3::NEG_Z, DVec3::new(0.3, -0.9, 0.1).normalize(), DVec3::new(-0.6, 0.5, 0.2).normalize()] {
            assert!((turn(d) * DVec3::Y).distance(d) < 1e-9, "{d}");
        }
    }

    #[test]
    fn connector_anchor_sits_back_from_facing() {
        let s = "simulated:rope_connector[axis_along_first=false,facing=up]";
        assert_eq!(anchor(s, true), DVec3::new(0.5, 0.5 - 4.0 / 16.0, 0.5));
        assert_eq!(anchor("simulated:rope_winch[axis_along_first=false,facing=up]", true), DVec3::splat(0.5));
        // Физика начинается снаружи корпуса (крепление до 6/16 высоты).
        assert!(anchor(s, false).y > 6.0 / 16.0 + 0.09);
    }
}
