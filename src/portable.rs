//! Create Simulated (MIT) — PortableEngineBlock, PortableEngineBlockEntity, PortableEngineInventory,
//! PortableEngineRenderer. Двигатель на печном топливе: 32 об/мин, с пирогом всполоха — вдвое быстрее.
use super::*;
use crate::api::kinetics::{KineticBlock, attach, set_generated_speed, speed};
use crate::api::values::Modes;
use crate::api::{State, vec_of};
use crate::kinetics as net;
use mod_api::{BlockEntityPart, BlockPart, Compound, HostTransaction, InteractionResult, ItemResource, ItemStack, ParticleKey, Registrar, ResourceHandler, Tag, Transaction};
use std::sync::{LazyLock, Mutex, OnceLock};

pub(crate) const COLORS: [&str; 16] = [
    "white", "orange", "magenta", "light_blue", "yellow", "lime", "pink", "gray", "light_gray", "cyan", "purple", "blue", "brown", "green", "red", "black",
];
const SUFFIX: &str = "_portable_engine";
const INFINITE: i32 = 51_840_000;
const RPM: f32 = 32.0;
const CAKE: &str = "create:creative_blaze_cake";
/// The cake in front is being bitten: a tick long.
const EATING: &str = "EatingCake";
/// `CakeBlock.MAX_BITES`.
const BITES: u32 = 6;
const PARTS: &str = "simulated:block/portable_engine/";
const BRIGHT: u32 = 15_728_880;

/// Цвет двигателя; None — это не он.
pub(crate) fn color(block: &str) -> Option<&str> {
    block.strip_prefix("simulated:")?.strip_suffix(SUFFIX).filter(|c| COLORS.contains(c))
}

fn id(color: &str) -> String {
    format!("simulated:{color}{SUFFIX}")
}

static PARTICLES: OnceLock<[ParticleKey; 3]> = OnceLock::new();

pub(crate) fn register(r: &mut dyn Registrar) {
    let _ = PARTICLES.set(["minecraft:flame", "minecraft:smoke", "minecraft:soul_fire_flame"].map(|p| r.particle_key(p)));
    for heat in ["", "heated/", "superheated/"] {
        for part in ["hatch_bottom", "hatch_top", "mouth", "exhaust_pipe_left", "exhaust_pipe_right", "exhaust_outlet_left", "exhaust_outlet_right"] {
            crate::api::draw::load_model(&format!("{PARTS}{heat}{part}"));
        }
    }
    let ids = COLORS.map(id);
    for id in &ids {
        KineticBlock::new(id).front_shaft().stress_capacity(64.0).define();
        Modes::icons("mode", "contraptions.windmill.rotation_direction")
            .mode("clockwise", "generic.clockwise", [3, 1])
            .mode("counter_clockwise", "generic.counter_clockwise", [4, 5])
            .register(id);
        crate::api::goggles::after(id, goggles);
        // `PortableEngineDisplaySource`.
        const SHOWN: &[&str] = &["simulated.display_source.portable_engine.current_burn", "simulated.display_source.portable_engine.total_burn"];
        crate::api::display::choice(id, "simulated.display_source.portable_engine.data", "PortableEngineSelection", SHOWN, |host, level, pos, i| {
            let be = host.block_entity(level, pos)?;
            let fire = Fire::read(&be.data(&*host)?);
            if fire.endless() {
                return Some(crate::displaylink::tr_json("simulated.portable_engine.infinite", &[]));
            }
            let slot = be.item_slot(&*host, 0).ok().flatten().filter(|s| s.count() > 0);
            let (count, each) = slot.map_or((0, 0), |s| (s.count(), fuel(&*host, &s).0));
            let ticks = if i == 0 { fire.burn } else { fire.total(count, each) };
            Some(crate::simulated::sensors::number(f64::from(ticks) / 20.0))
        });
        let key = r.block_key(id);
        r.block_container(&key, mod_api::ModContainer { slots: 1, faces: std::array::from_fn(|_| vec![0]), inputs: vec![0], outputs: vec![0], menu: None });
        r.block_capability_before_game(&mod_api::ITEMS, &key, |_, _, _, be| Some(Box::new(Slot(be?)) as Box<dyn ResourceHandler<ItemResource>>));
    }
    // Общий тип: перекраска не должна терять топливо.
    let blocks: Vec<&str> = ids.iter().map(String::as_str).collect();
    let ty = r.block_entity_type("simulated:portable_engine").blocks(&blocks).build();
    attach(r, &ty);
    if let Err(e) = r.block_entity_part(&ty, Engine) {
        eprintln!("physblock: portable engine not registered: {e:?}");
    }
}

/// Fuel, dye and the creative cake; `FAIL` for anything else lets the item do its own thing, a block is placed.
pub(crate) fn takes(host: &dyn mod_api::Host, state: &str, held: &str) -> bool {
    if held.is_empty() || held == "create:wrench" || color(net::block_of(state)).is_none() {
        return false;
    }
    held == CAKE
        || dye(held).is_some()
        || mod_api::Identifier::parse(held).ok().and_then(|id| host.item_key(&id)).and_then(|k| host.item_burn_time(k)).is_some_and(|t| t > 0)
}

fn dye(item: &str) -> Option<&str> {
    item.strip_prefix("minecraft:")?.strip_suffix("_dye").filter(|c| COLORS.contains(c))
}

/// `canOpenHatch`: would any of `held` go in beside `slot`?
fn fits(host: &dyn mod_api::Host, held: &ItemStack, slot: Option<&ItemStack>) -> bool {
    fuel(host, held).0 > 0
        && slot.is_none_or(|s| held.same_item(s) && held.same_components(s) && s.count() < host.max_stack_size(s.item()).unwrap_or(64))
}

/// The fuel in the slot as the clients know it.
fn shown(host: &dyn mod_api::Host, data: &Compound) -> Option<ItemStack> {
    match data.get(&"Shown".into()) {
        Some(Tag::Compound(c)) => ItemStack::from_nbt(host, c).filter(|s| s.count() > 0),
        _ => None,
    }
}

/// `PortableEngineInventory`: одна ячейка, только топливо.
struct Slot(mod_api::BlockEntityRef);

impl ResourceHandler<ItemResource> for Slot {
    fn size(&self, _: &mut dyn ServerHost) -> usize {
        1
    }
    fn resource(&self, host: &mut dyn ServerHost, _: usize) -> Option<ItemResource> {
        self.0.item_slot(&*host, 0).ok().flatten().filter(|s| s.count() > 0).map(|s| ItemResource::of(&s))
    }
    fn amount(&self, host: &mut dyn ServerHost, _: usize) -> u32 {
        self.0.item_slot(&*host, 0).ok().flatten().map_or(0, |s| s.count())
    }
    fn capacity(&self, host: &mut dyn ServerHost, _: usize, resource: &ItemResource) -> u32 {
        host.max_stack_size(resource.item()).unwrap_or(64).min(64)
    }
    fn insert(&self, host: &mut dyn ServerHost, tx: &Transaction, _: usize, resource: &ItemResource, amount: u32) -> u32 {
        if host.item_burn_time(resource.item()).is_none_or(|t| t <= 0) {
            return 0;
        }
        let have = self.0.item_slot(&*host, 0).ok().flatten().filter(|s| s.count() > 0);
        if have.as_ref().is_some_and(|s| !resource.matches(s)) {
            return 0;
        }
        let have = have.map_or(0, |s| s.count());
        let n = amount.min(host.max_stack_size(resource.item()).unwrap_or(64).min(64).saturating_sub(have));
        let mut stack = resource.as_stack().clone();
        if n == 0 || stack.set_count(have + n).is_err() {
            return 0;
        }
        if self.0.set_item_slot(host, tx, 0, Some(stack)) == Ok(true) { n } else { 0 }
    }
    fn extract(&self, host: &mut dyn ServerHost, tx: &Transaction, _: usize, resource: &ItemResource, amount: u32) -> u32 {
        let Some(have) = self.0.item_slot(&*host, 0).ok().flatten().filter(|s| resource.matches(s)) else { return 0 };
        let n = amount.min(have.count());
        if n > 0 && self.0.set_item_slot(host, tx, 0, have.shrink(n)) == Ok(true) { n } else { 0 }
    }
}

/// Что двигатель хранит, кроме топлива в ячейке.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Fire {
    burn: i32,
    hot: bool,
    /// `generatedSpeed`: 32, пока горит.
    speed: f32,
}

impl Fire {
    fn read(c: &Compound) -> Fire {
        let int = |k: &str| match c.get(&k.into()) {
            Some(Tag::Int(v)) => *v,
            Some(Tag::Byte(v)) => i32::from(*v),
            _ => 0,
        };
        let speed = match c.get(&"GeneratedSpeed".into()) {
            Some(Tag::Float(v)) => f32::from_bits(*v),
            _ => 0.0,
        };
        Fire { burn: int("BurnTime"), hot: int("SuperHeated") != 0, speed }
    }

    fn write(self, c: &mut Compound) {
        c.insert("BurnTime".into(), Tag::Int(self.burn));
        c.insert("SuperHeated".into(), Tag::Byte(self.hot as i8));
        c.insert("GeneratedSpeed".into(), Tag::Float(self.speed.to_bits()));
    }

    fn endless(self) -> bool {
        self.burn >= INFINITE
    }

    /// Горение за тик; `next` — время и жар следующего предмета. Взят ли он из ячейки.
    fn step(&mut self, next: Option<(i32, bool)>) -> bool {
        if self.burn > 0 && !self.endless() {
            self.burn -= 1;
        }
        let mut took = false;
        if self.burn <= 0
            && let Some((time, hot)) = next
        {
            self.burn = time;
            self.hot = hot;
            took = time > 0;
        }
        if self.burn <= 0 {
            self.hot = false;
        }
        took
    }

    /// `getTotalBurnTime`
    fn total(self, count: u32, each: i32) -> i32 {
        self.burn.saturating_add(each.saturating_mul(count as i32))
    }
}

/// `analogPower` и `getAnalogOutputSignal`
fn signal(fire: Fire, count: u32, each: i32) -> i32 {
    if fire.endless() || each >= INFINITE {
        return 15;
    }
    match fire.total(count, each) {
        ..=0 => 0,
        t => (t / 200).min(14) + 1,
    }
}

/// `getGeneratedSpeed`: в какую сторону крутится вал двигателя (`convertToDirection`).
fn direction(state: &State<'_>) -> f32 {
    let way = if state.get("mode") == Some("counter_clockwise") { -1.0 } else { 1.0 };
    way * state.facing().map_or(1, |f| vec_of(f).element_sum()) as f32
}

fn fuel(host: &dyn mod_api::Host, s: &ItemStack) -> (i32, bool) {
    (host.item_burn_time(s.item()).unwrap_or(0), crate::burner::superheats(host, s))
}

/// Сигнал компаратору: события блока данные двигателя не видят.
static SIGNALS: LazyLock<Mutex<HashMap<(String, IVec3), i32>>> = LazyLock::new(Default::default);

fn sound(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, id: &str, source: mod_api::SoundSource, volume: f32, pitch: f32) {
    crate::sounds::play(host, level, id, (pos.as_dvec3() + 0.5).to_array(), source, volume, pitch);
}

struct Engine;

fn eating(c: &Compound) -> bool {
    matches!(c.get(&EATING.into()), Some(Tag::Byte(b)) if *b != 0)
}

/// The cake after one more bite; None when that was the last.
fn bitten(cake: &str) -> Option<String> {
    let bites = net::prop(cake, "bites").and_then(|b| b.parse::<u32>().ok()).unwrap_or(0);
    (bites < BITES).then(|| format!("minecraft:cake[bites={}]", bites + 1))
}

/// Every three seconds the engine takes a bite of the cake in front of it.
fn bite(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, view: &State<'_>) -> bool {
    if level.game_time(&*host).is_none_or(|t| t % 60 != 0) {
        return false;
    }
    let Some(front) = view.facing().map(|f| pos - vec_of(f)) else { return false };
    let cake = transport::state_at(&*host, level, front);
    if net::block_of(&cake) != "minecraft:cake" {
        return false;
    }
    let next = bitten(&cake);
    let Some(id) = host.block_state_id(next.as_deref().unwrap_or("minecraft:air")) else { return false };
    let flags = if next.is_some() { BlockUpdateFlags::CLIENTS } else { BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS };
    let _ = level.set_block(host, front.to_array(), id, flags);
    if next.is_none() {
        for p in crate::simulated::awards::close(&*host, level, pos, 8.0) {
            crate::simulated::awards::stat(host, p, "portable_engines_fed");
        }
    }
    sound(host, level, pos, "minecraft:entity.generic.eat", mod_api::SoundSource::Blocks, 1.0, 1.0);
    true
}

#[mod_api::horizon_part]
impl BlockPart for Engine {
    /// `HorizontalKineticBlock.getPreferredHorizontalFacing`, как у горизонтальных машин Create.
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<mod_api::BlockState>> {
        let c = &e.context;
        let pos = IVec3::new(c.pos.x, c.pos.y, c.pos.z);
        let shaft = |d: IVec3| {
            let s = level.block_state((pos + d).to_array()).and_then(|b| level.state_string(b));
            s.and_then(|s| net::parse(&s)).is_some_and(|n| net::port(&n, -d))
        };
        let mut look = mech::look_vec(c.yaw, 0.0);
        look.y = 0.0;
        let facing = facing(preferred(&shaft), mech::nearest_dir(look), c.sneaking);
        let (axis, sign) = net::axis_sign(facing);
        level.block_state_id(&plotsrv::with_prop(&level.state_string(e.state)?, "facing", mech::facing_name(axis, sign))).map(Some)
    }

    fn use_item_on(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseItemOnEvent<'_>) -> Option<InteractionResult> {
        click(host, e.click)
    }

    fn use_without_item(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        if e.click.hand != mod_api::Hand::Main || e.click.stack.is_some_and(|s| s.count() > 0) {
            return None;
        }
        click(host, e.click)
    }

    fn has_analog_output(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::HasAnalogOutputEvent) {
        if level.state_string(e.state).is_some_and(|s| color(net::block_of(&s)).is_some()) {
            e.output = true;
        }
    }

    fn analog_output(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::AnalogOutputEvent) {
        if level.state_string(e.state).is_none_or(|s| color(net::block_of(&s)).is_none()) {
            return;
        }
        let key = (e.dimension.key().id().to_owned(), IVec3::new(e.pos.x, e.pos.y, e.pos.z));
        e.output = SIGNALS.lock().unwrap_or_else(|e| e.into_inner()).get(&key).copied().unwrap_or(0);
    }
}

pub(crate) fn preferred(shaft: &impl Fn(IVec3) -> bool) -> Option<IVec3> {
    let mut found: Option<IVec3> = None;
    for d in [IVec3::NEG_Z, IVec3::X, IVec3::Z, IVec3::NEG_X] {
        if shaft(d) {
            if found.is_some_and(|f| f.abs() != d.abs()) {
                return None;
            }
            found = Some(d);
        }
    }
    found
}

/// `PortableEngineBlock.getStateForPlacement`
fn facing(preferred: Option<IVec3>, look: IVec3, sneaking: bool) -> IVec3 {
    match preferred {
        Some(p) if !sneaking => p,
        _ if sneaking => -look,
        _ => look,
    }
}

/// `PortableEngineBlock.useItemOn`
fn click(host: &mut dyn ServerHost, click: &mod_api::BlockClick<'_>) -> Option<InteractionResult> {
    let dim = click.dimension.key().id().to_owned();
    let level = level_of(&*host, &dim)?;
    let pos = IVec3::from_array(click.pos);
    let state = transport::state_at(&*host, level, pos);
    let old_color = color(net::block_of(&state))?.to_owned();
    let player = host.player(click.player)?;
    let living = mod_api::LivingRef::new(player.entity());
    let held = living.hand_item(&*host, click.hand).filter(|s| s.count() > 0);
    let name = held.as_ref().map(|s| s.item().id(&*host).to_string()).unwrap_or_default();
    if name == "create:wrench" {
        return None;
    }
    let be = host.block_entity(level, click.pos)?;
    let slot = be.item_slot(&*host, 0).ok().flatten().filter(|s| s.count() > 0);
    if held.is_none() && slot.is_none() {
        return None;
    }
    if let Some(dye) = dye(&name) {
        sound(host, level, pos, "minecraft:item.dye.use", mod_api::SoundSource::Blocks, 1.0, 1.1 - crate::fx::rand() as f32 * 0.2);
        if dye != old_color {
            recolor(host, level, pos, &state, be, slot, dye);
        }
        return Some(InteractionResult::Success);
    }
    let mut fire = Fire::read(&be.data(&*host).unwrap_or_default());
    if name == CAKE {
        match (fire.endless(), fire.hot) {
            (true, true) => fire = Fire { burn: 0, hot: false, ..fire },
            (true, false) => fire.hot = true,
            _ => fire.burn = INFINITE,
        }
        let mut c = Compound::new();
        fire.write(&mut c);
        let _ = be.merge_data(host, c);
        host.block_entity_sync(click.pos);
        return Some(InteractionResult::Success);
    }
    if held.as_ref().is_some_and(|s| fuel(&*host, s).0 <= 0) {
        return None;
    }
    let put = |host: &mut dyn ServerHost, s: Option<ItemStack>| host.transaction(|h, tx| be.set_item_slot(h, tx, 0, s).map_err(|_| ())).unwrap_or(false);
    match (held, slot) {
        (Some(held), None) => {
            if put(host, Some(held)) {
                let _ = living.set_hand_item(host, click.hand, None);
                if fire.burn <= 0 {
                    crate::simulated::awards::stat(host, player, "portable_engines_fed");
                }
            }
        }
        (Some(held), Some(slot)) if held.same_item(&slot) && held.same_components(&slot) => {
            let most = host.max_stack_size(slot.item()).unwrap_or(64);
            let n = most.saturating_sub(slot.count()).min(held.count());
            let mut full = slot.clone();
            if n > 0 && full.set_count(slot.count() + n).is_ok() && put(host, Some(full)) {
                let _ = living.set_hand_item(host, click.hand, held.shrink(n));
            }
        }
        // Другое топливо в руке не вытесняет старое: клик его только забирает.
        (_, Some(slot)) => {
            if put(host, None) {
                crate::stockticker::give_back(host, player, slot);
                sound(host, level, pos, "minecraft:entity.item.pickup", mod_api::SoundSource::Players, 0.2, 1.0 + crate::fx::rand() as f32);
            }
        }
        (None, None) => {}
    }
    if let Some(s) = be.item_slot(&*host, 0).ok().flatten().filter(|s| s.count() > 0) {
        let each = fuel(&*host, &s).0;
        if fire.total(s.count(), each) >= 720_000 && !fire.endless() && each < INFINITE {
            crate::simulated::awards::award(host, player, "that_should_do_for_now");
        }
        crate::simulated::awards::award(host, player, "steamless_engine");
    }
    host.block_entity_sync(click.pos);
    Some(InteractionResult::Success)
}

/// Другой цвет — другой блок: топливо и огонь переходят в него.
fn recolor(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, state: &str, be: mod_api::BlockEntityRef, slot: Option<ItemStack>, dye: &str) {
    let next = state.replacen(net::block_of(state), &id(dye), 1);
    let Some(next) = host.block_state_id(&next) else { return };
    let fire = Fire::read(&be.data(&*host).unwrap_or_default());
    // Ячейка пустеет заранее: снятый блок выбросил бы топливо.
    if slot.is_some() && !host.transaction(|h, tx| be.set_item_slot(h, tx, 0, None).map_err(|_| ())).unwrap_or(false) {
        return;
    }
    let _ = level.set_block(host, pos.to_array(), next, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS);
    let Some(be) = host.block_entity(level, pos.to_array()) else {
        if let Some(s) = slot {
            let c = pos.as_dvec3() + 0.5;
            let _ = level.spawn_item(host, c.x, c.y, c.z, s, 10);
        }
        return;
    };
    let mut c = Compound::new();
    fire.write(&mut c);
    let _ = be.merge_data(host, c);
    if slot.is_some() {
        let _ = host.transaction(|h, tx| be.set_item_slot(h, tx, 0, slot).map_err(|_| ()));
    }
    host.block_entity_sync(pos.to_array());
}

#[mod_api::horizon_part]
impl BlockEntityPart for Engine {
    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut mod_api::BlockEntityTickEvent<'_>) {
        *e.reply = mod_api::BlockEntityTickReply::Unchanged;
        let dim = host.dimension().to_owned();
        let Some(level) = level_of(&*host, &dim) else { return };
        let pos = IVec3::from_array(e.pos);
        let state = transport::state_at(&*host, level, pos);
        if color(net::block_of(&state)).is_none() {
            return;
        }
        let old = Fire::read(&e.entity.nbt);
        let burning = old.burn > 0;
        let mut fire = old;
        let slot = e.entity.items.first().cloned().flatten().filter(|s| s.count() > 0);
        let next = slot.as_ref().map(|s| fuel(&*host, s));
        let took = fire.step(next);
        let mut left = slot.clone();
        if took && let Some(s) = &slot {
            let remainder = host.item_crafting_remainder(s).filter(|r| r.count() > 0);
            left = if s.count() == 1 { remainder } else { s.clone().shrink(1) };
            e.entity.items = vec![left.clone()];
        }
        // Сеть уже крутит другой источник: двигатель заводится в ту же сторону.
        let view = State::new(&state);
        let now = speed(&*host, e.pos);
        let mut new = state.clone();
        if old.speed == 0.0 && burning && now != 0.0 && direction(&view).signum() != now.signum() {
            new = plotsrv::with_prop(&new, "mode", if view.get("mode") == Some("counter_clockwise") { "clockwise" } else { "counter_clockwise" });
        }
        fire.speed = if burning { RPM } else { 0.0 };
        new = plotsrv::with_prop(&new, "lit", if burning { "true" } else { "false" });
        if new != state
            && let Some(id) = host.block_state_id(&new)
        {
            let _ = level.set_block(host, e.pos, id, BlockUpdateFlags::CLIENTS);
            if burning && !view.is("lit") {
                let (a, b) = (crate::fx::rand() as f32, crate::fx::rand() as f32);
                sound(host, level, pos, "simulated:block.portable_engine.activate", mod_api::SoundSource::Blocks, 0.125 + a * 0.125, 0.75 - b * 0.25);
            }
        }
        set_generated_speed(&*host, e.pos, fire.speed * direction(&State::new(&new)) * if fire.hot { 2.0 } else { 1.0 });
        let (count, each) = left.as_ref().map_or((0, 0), |s| (s.count(), fuel(&*host, s).0));
        let power = signal(fire, count, each);
        let before = SIGNALS.lock().unwrap_or_else(|e| e.into_inner()).insert((dim, pos), power);
        if before != Some(power)
            && let Some(id) = host.block_state_id(&new)
        {
            let _ = level.update_neighbors(host, e.pos, id, mod_api::NeighbourUpdate::OutputSignal);
        }
        // Клиент считает время сам; изредка — сверка.
        let shown = left.as_ref().and_then(|s| s.to_nbt(&*host)).map(Tag::Compound);
        let changed = e.entity.nbt.get(&"Shown".into()) != shown.as_ref();
        if changed {
            match shown {
                Some(t) => _ = e.entity.nbt.insert("Shown".into(), t),
                None => _ = e.entity.nbt.remove(&"Shown".into()),
            }
        }
        let was_eating = eating(&e.entity.nbt);
        let eats = bite(host, level, pos, &view);
        if eats {
            fire.burn = fire.burn.saturating_add(100);
        }
        if eats != was_eating {
            e.entity.nbt.insert(EATING.into(), Tag::Byte(eats as i8));
        }
        if fire == old && !took && !changed && eats == was_eating {
            return;
        }
        fire.write(&mut e.entity.nbt);
        *e.reply = mod_api::BlockEntityTickReply::Changed;
        if changed || took || eats != was_eating || fire.hot != old.hot || fire.speed != old.speed || (fire.burn > 0) != burning || (!fire.endless() && fire.burn % 40 == 0) {
            host.block_entity_sync(e.pos);
        }
    }

    fn block_entity_update_tag(&self, e: &mut mod_api::BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let mut c = Compound::new();
        Fire::read(&e.entity.nbt).write(&mut c);
        c.insert(EATING.into(), Tag::Byte(eating(&e.entity.nbt) as i8));
        // Клиент сливает данные со старыми: пустая ячейка — тоже данные.
        c.insert("Shown".into(), e.entity.nbt.get(&"Shown".into()).cloned().unwrap_or_else(|| Tag::Compound(Compound::new())));
        Some(c)
    }

    fn block_entity_client_ticks(&self, _: &dyn mod_api::ClientHost, e: &mut mod_api::BlockEntityClientTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_client_tick(&self, host: &mut dyn mod_api::ClientHost, e: &mut mod_api::BlockEntityClientTickEvent<'_>) {
        let Some(s) = host.block_state_string(e.state) else { return };
        client_tick(host, IVec3::from_array(e.pos), &State::new(&s), &e.entity.nbt);
    }

    fn block_entity_submit(&self, host: &dyn mod_api::ClientHost, e: &mut mod_api::BlockEntitySubmitEvent<'_>) {
        let Some(s) = host.block_state_string(e.state) else { return };
        let view = State::new(&s);
        let Some(facing) = view.facing().map(vec_of) else { return };
        let pt = e.draw.partial();
        let time = net::clock(pt);
        let look = LOOKS.lock().unwrap_or_else(|e| e.into_inner()).get(&IVec3::from_array(e.pos)).copied().unwrap_or_default();
        let look = match (crate::ponder::show::look(e.pos, 0), crate::ponder::show::look(e.pos, 1)) {
            (Some(a), Some(b)) => Look { strength: (a, a), hatch: (b, b), ..look },
            _ => look,
        };
        let strength = mix(look.strength, pt);
        let hatch = (mix(look.hatch, pt) / 10.0 * std::f32::consts::FRAC_PI_2).sin();
        let lit = view.is("lit");
        let draw = &mut *e.draw;
        draw_hatch(draw, "", facing, hatch, !lit, None);
        draw_pipes(draw, "", facing, time, strength, None);
        let heat = if Fire::read(&e.entity.nbt).hot { "superheated/" } else { "heated/" };
        if strength > 0.0 {
            draw_pipes(draw, heat, facing, time, strength, Some(strength));
        }
        if lit {
            draw_hatch(draw, if strength > 0.0 { heat } else { "" }, facing, hatch, true, Some(1.0 - hatch));
        }
    }
}

// ───────────────────────── клиент ─────────────────────────

/// Движение деталей: (прошлый тик, этот).
#[derive(Clone, Copy, Debug, Default)]
struct Look {
    speed: f32,
    strength: (f32, f32),
    hatch: (f32, f32),
    angle: f32,
    lit: bool,
}

static LOOKS: LazyLock<Mutex<HashMap<IVec3, Look>>> = LazyLock::new(Default::default);

fn mix((a, b): (f32, f32), t: f32) -> f32 {
    a + (b - a) * t
}

/// `VecHelper.offsetRandomly` поперёк `dir`.
fn across(radius: f64, dir: DVec3) -> DVec3 {
    let v = crate::potato::offset_randomly(DVec3::ZERO, radius);
    v - dir * v.dot(dir)
}

impl Look {
    /// Клиентская часть `tick`; громкость хлопка — прошёл ли вал очередную четверть.
    fn step(&mut self, target: f32, burning: bool, open: bool, eating: bool) -> bool {
        self.speed += (target - self.speed) * 0.125;
        let goal = if burning { 1.0 } else { 0.0 };
        let rate = if self.strength.1 > goal { 0.1 } else { 0.02 };
        let mut strength = self.strength.1 + (goal - self.strength.1) * rate;
        if (strength - goal).abs() < 1.0 / 256.0 {
            strength = goal;
        }
        self.strength = (self.strength.1, strength);
        let by = self.speed * 0.3;
        let past = (self.angle % 90.0).abs() - 45.0;
        self.angle = (self.angle + by) % 360.0;
        let way = if open { 1.35 } else { -1.35 } * if eating { -5.0 } else { 1.0 };
        self.hatch = (self.hatch.1, (self.hatch.1 + way).clamp(0.0, 10.0));
        past > 0.0 && past < by.abs()
    }
}

fn client_tick(host: &mut dyn mod_api::ClientHost, pos: IVec3, view: &State<'_>, data: &Compound) {
    let (fire, eating) = (Fire::read(data), eating(data));
    let Some(facing) = view.facing().map(vec_of) else { return };
    let burning = fire.burn > 0;
    let center = pos.as_dvec3() + 0.5;
    let slot = shown(&*host, data);
    let me = host.local_player();
    // On a flying craft the engine is somewhere else than its cell.
    let at = crate::client::seen_center(pos);
    let level = me.and_then(|p| p.level(&*host));
    let near = level.and_then(|l| l.entities_in(&*host, (at - 7.5).to_array(), (at + 7.5).to_array())).unwrap_or_default();
    let open = near.into_iter().any(|e| {
        let mine = me.filter(|p| p.entity().id() == e.id());
        if mine.is_none() && e.kind(&*host).is_none_or(|k| k.id(&*host) != "minecraft:player") {
            return false;
        }
        let reach = if mine.is_some_and(|p| p.is_creative(&*host) == Some(true)) { 5.0 } else { 4.5 } + 0.7;
        let held = mod_api::LivingRef::new(e).hand_item(&*host, mod_api::Hand::Main).filter(|s| s.count() > 0);
        e.eye_position(&*host).is_some_and(|eye| at.distance_squared(DVec3::from_array(eye)) < reach * reach) && held.is_some_and(|s| fits(&*host, &s, slot.as_ref()))
    });
    let mut look = LOOKS.lock().unwrap_or_else(|e| e.into_inner()).get(&pos).copied().unwrap_or(Look { lit: view.is("lit"), ..Look::default() });
    let target = fire.speed * direction(view) * if fire.hot { 2.0 } else { 1.0 };
    let puff = look.step(target, burning, open, eating);
    let lights = view.is("lit") && !look.lit;
    look.lit = view.is("lit");
    LOOKS.lock().unwrap_or_else(|e| e.into_inner()).insert(pos, look);
    if puff {
        let camera = host.camera().map(|c| DVec3::from_array(c.position));
        let volume = 1.0 - camera.map_or(99.0, |c| crate::client::seen_center(pos).distance(c)) / 8.0;
        let mut play = |name: &str, volume: f32| {
            let s = mod_api::SoundPlay::at(name, mod_api::SoundSource::Blocks, crate::client::seen_center(pos).to_array()).with_volume(volume).with_pitch(1.0);
            let _ = host.play_local_sound(&s, 0);
        };
        if volume > 0.0 {
            play("simulated:block.portable_engine.puff", volume as f32);
        }
        if crate::fx::rand() < 0.05 {
            play("simulated:block.portable_engine.ambient", 0.8);
        }
    }
    let Some(&[flame, smoke, soul]) = PARTICLES.get() else { return };
    let dir = facing.as_dvec3();
    let mut mouth = center - dir * 0.53 - DVec3::Y * 0.1;
    let mut spawn = |k: ParticleKey, at: DVec3, v: DVec3| _ = host.add_particle(&mod_api::ParticleOptions::simple(k), at.to_array(), v.to_array());
    if lights {
        let v = crate::potato::offset_randomly(DVec3::ZERO, 0.01) - dir * 0.03;
        let mut at = mouth;
        for _ in 0..2 {
            at += across(0.1, dir);
            spawn(flame, at, v);
        }
    }
    if !burning {
        return;
    }
    if crate::fx::rand() < 0.12 {
        mouth += across(0.15, dir);
    }
    // `dir.yRot(90°)`: выхлоп по бокам.
    let side = DVec3::new(dir.z, 0.0, -dir.x);
    for i in [-1.0, 1.0] {
        if crate::fx::rand() < 0.25 {
            let at = pos.as_dvec3() + DVec3::new(0.5, 0.6875, 0.5) + dir * 0.5 + side * (0.5 * i) + crate::potato::offset_randomly(DVec3::ZERO, 0.0625);
            spawn(smoke, at, crate::potato::offset_randomly(DVec3::ZERO, 0.01));
        }
    }
    if look.hatch.1 > 0.0 && crate::fx::rand() < 0.08 {
        spawn(if fire.hot { soul } else { flame }, mouth + across(0.1, dir), DVec3::ZERO);
    }
}

/// `AngleHelper.horizontalAngle`
fn yaw(facing: IVec3) -> f32 {
    match (facing.x, facing.z) {
        (1, _) => 90.0,
        (-1, _) => -90.0,
        (_, -1) => 180.0,
        _ => 0.0,
    }
}

/// Деталь: `glow` — раскалённая накладка с такой непрозрачностью, светится сама.
fn part(draw: &mut dyn mod_api::BlockEntityDrawContext, name: &str, glow: Option<f32>) {
    match glow {
        None => create::draw_model(draw, name, &[], None),
        Some(a) => {
            let alpha = (a.clamp(0.0, 1.0) * 255.0) as u32;
            if alpha == 0 {
                return;
            }
            let light = draw.light();
            draw.set_light(BRIGHT);
            crate::api::draw::flat(draw, name, alpha << 24 | 0xFF_FFFF);
            draw.set_light(light);
        }
    }
}

fn turned(draw: &mut dyn mod_api::BlockEntityDrawContext, facing: IVec3, f: impl FnOnce(&mut dyn mod_api::BlockEntityDrawContext)) {
    draw.push();
    draw.rotate_about([0.0, 1.0, 0.0], yaw(facing), [0.5; 3]);
    f(draw);
    draw.pop();
}

/// `renderHatch`: нижняя створка откидывается, верхняя стоит.
fn draw_hatch(draw: &mut dyn mod_api::BlockEntityDrawContext, heat: &str, facing: IVec3, open: f32, mouth: bool, glow: Option<f32>) {
    // У Create вся заслонка непрозрачна, прозрачен только жар топки.
    turned(draw, facing, |d| {
        d.push();
        d.rotate_about([1.0, 0.0, 0.0], -(open * 0.65).to_degrees(), [0.0, 0.30625, 0.23125]);
        part(d, &format!("{PARTS}{heat}hatch_bottom"), glow);
        d.pop();
        part(d, &format!("{PARTS}{heat}hatch_top"), glow);
    });
    if mouth {
        turned(draw, -facing, |d| part(d, &format!("{PARTS}{heat}mouth"), glow.map(|_| 1.0)));
    }
}

/// `renderPipes`: трубы вздрагивают с каждым выхлопом.
fn draw_pipes(draw: &mut dyn mod_api::BlockEntityDrawContext, heat: &str, facing: IVec3, time: f64, strength: f32, glow: Option<f32>) {
    let [pipe, outlet] = swell(time, strength);
    for (side, sign, root, tip) in [("right", -1.0, [14.0, 10.0, 8.0], [13.6, 10.2, 11.0]), ("left", 1.0, [2.0, 10.0, 8.0], [2.2, 10.2, 11.0])] {
        let root = root.map(|v: f32| v / 16.0);
        let scaled = |d: &mut dyn mod_api::BlockEntityDrawContext, k: f32| {
            d.translate(root);
            d.scale([k; 3]);
            d.translate(root.map(|v| -v));
        };
        turned(draw, facing, |d| {
            scaled(d, pipe);
            part(d, &format!("{PARTS}{heat}exhaust_pipe_{side}"), glow);
        });
        turned(draw, facing, |d| {
            scaled(d, outlet);
            d.rotate_about([0.0, 1.0, 0.0], 7.5 * sign, tip.map(|v: f32| v / 16.0));
            part(d, &format!("{PARTS}{heat}exhaust_outlet_{side}"), glow);
        });
    }
}

/// Размер трубы и выхлопа в этот миг.
fn swell(time: f64, strength: f32) -> [f32; 2] {
    let t = time / 20.0 * 7.0;
    let wave = |t: f64| ((t.sin() + 0.65).max(0.0) - 0.65) as f32;
    let k = 0.03 * strength;
    [1.0 + wave(t) * k * 1.1, 1.0 + wave(t - 1.15) * k]
}

/// `addToGoggleTooltip`: после мощности — топливо и сколько ещё гореть.
fn goggles(host: &dyn mod_api::ClientHost, t: &crate::api::goggles::Target<'_>, tip: &mut crate::api::goggles::Tooltip<'_>) {
    use crate::api::goggles::{AQUA, GOLD, GRAY, GREEN, RED, WHITE};
    const PURPLE: u32 = 0xFFFF_55FF;
    let Some(data) = t.data(host) else { return };
    let tr = |k: &str| host.translate(&format!("simulated.portable_engine.{k}")).unwrap_or_default();
    let line = |tip: &mut crate::api::goggles::Tooltip<'_>, key: &str, arg: (String, u32)| tip.spans(0, crate::goggles::fill(&tr(key), GRAY, &[arg]));
    let fire = Fire::read(&data);
    let slot = shown(host, &data);
    let (each, next_hot) = slot.as_ref().map_or((0, false), |s| fuel(host, s));
    tip.spans(0, vec![(format!("{}:", tr("tooltip_name")), WHITE)]);
    if !fire.endless() {
        let arg = slot.as_ref().map_or((tr("none"), RED), |s| (format!("{} x{}", host.hover_name(s), s.count()), GREEN));
        line(tip, if slot.is_some() && each == 0 { "byproduct" } else { "fuel" }, arg);
    }
    if fire.burn <= 0 {
        return;
    }
    let total = fire.total(slot.as_ref().map_or(0, |s| s.count()), each);
    let time = if fire.endless() || each >= INFINITE { (tr("infinite"), PURPLE) } else { (clock(total / 20), if fire.hot { GOLD } else { AQUA }) };
    line(tip, "time", time);
    if fire.hot {
        if fire.endless() {
            tip.spans(0, vec![(tr("superheated"), GOLD)]);
        } else {
            tip.spans(0, crate::goggles::fill(&tr("superheated_time"), GOLD, &[(clock(if next_hot { total } else { fire.burn } / 20), GOLD)]));
        }
    }
}

/// `getTime`: `1h 02m 03s`
fn clock(seconds: i32) -> String {
    let (h, m, s) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    match (h, m) {
        (0, 0) => format!("{s}s"),
        (0, _) => format!("{m}m {s:02}s"),
        // Ноль минут не заполняет секунды, как и у Create.
        (_, 0) => format!("{h}h 00m {s}s"),
        _ => format!("{h}h {m:02}m {s:02}s"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cake_lasts_seven_bites() {
        assert_eq!(bitten("minecraft:cake[bites=0]").as_deref(), Some("minecraft:cake[bites=1]"));
        assert_eq!(bitten("minecraft:cake[bites=6]"), None);
    }

    #[test]
    fn fuel_burns_down_and_the_next_item_follows() {
        let mut f = Fire::default();
        assert!(!f.step(None) && f.burn == 0);
        assert!(f.step(Some((3, false))) && f.burn == 3);
        assert!(!f.step(Some((5, true))) && f.burn == 2 && !f.hot);
        f.step(Some((5, true)));
        assert!(f.step(Some((5, true))) && f.burn == 5 && f.hot);
        for _ in 0..5 {
            f.step(None);
        }
        assert_eq!((f.burn, f.hot), (0, false));
        let mut endless = Fire { burn: INFINITE, ..f };
        endless.step(None);
        assert!(endless.endless());
    }

    #[test]
    fn comparator_counts_the_whole_stack() {
        let f = Fire { burn: 100, ..Fire::default() };
        assert_eq!([signal(Fire::default(), 0, 0), signal(f, 0, 0), signal(f, 1, 1600), signal(f, 64, 1600)], [0, 1, 9, 15]);
        assert_eq!(signal(Fire { burn: INFINITE, ..f }, 0, 0), 15);
    }

    #[test]
    fn direction_follows_facing_and_setting() {
        let d = |s: &str| direction(&State::new(s));
        assert_eq!([d("a:b[facing=south,mode=clockwise]"), d("a:b[facing=north,mode=clockwise]"), d("a:b[facing=north,mode=counter_clockwise]")], [1.0, -1.0, 1.0]);
        assert_eq!(facing(None, IVec3::X, false), IVec3::X);
        assert_eq!(facing(Some(IVec3::Z), IVec3::X, false), IVec3::Z);
        assert_eq!(facing(Some(IVec3::Z), IVec3::X, true), IVec3::NEG_X);
    }

    #[test]
    fn time_is_written_like_create() {
        assert_eq!([5, 65, 3723, 3605].map(clock), ["5s", "1m 05s", "1h 02m 03s", "1h 00m 5s"]);
        assert_eq!(color("simulated:light_blue_portable_engine"), Some("light_blue"));
        assert_eq!(color("simulated:portable_engine"), None);
    }

    #[test]
    fn engine_puffs_four_times_a_turn() {
        let mut l = Look { speed: 32.0, ..Look::default() };
        let puffs = (0..375).filter(|_| l.step(32.0, true, true, false)).count();
        assert_eq!(puffs, 40);
        assert!(l.strength.1 > 0.99 && l.hatch.1 == 10.0);
        assert_eq!(swell(3.0, 0.0), [1.0, 1.0]);
    }
}
