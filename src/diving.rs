//! CardboardArmorItem / BaseArmorItem (Create MIT): shared synchronized armor layers.
//! Водолазное снаряжение Create 6.0.10 (MIT). Перенесено:
//! * `DivingHelmetItem`: дыхание из баллонов (`breatheUnderwater`), подводная добыча
//!   (`getEnchantmentLevel`, `getAllEnchantments`);
//! * `DivingBootsItem`: быстрое погружение, прыжок и шаг по дну (`accelerateDescentUnderwater`,
//!   `affects`), множитель движения в лаве (`getMovementMultiplier`);
//! * `HeavyBootsOnPlayerMixin` (нельзя плыть в ботинках) и `LavaSwimmingMixin`;
//! * `NetheriteDivingHandler`: полный незеритовый комплект защищает от огня;
//! * `RemainingAirOverlay`: остаток воздуха на экране;
//! * туман под водой и в лаве (`ClientEvents.getFogDensity`);
//! * отрисовка костюма: `BaseArmorItem`/`LayeredArmorItem` (текстуры слоёв), `BacktankArmorLayer`
//!   (баллон на спине), `NetheriteBacktankFirstPersonRenderer` (рукав от первого лица).
//!
//! Модели и текстуры брони — из jar Create, здесь не копируются.

use std::collections::{HashMap, HashSet};
use std::sync::{LazyLock, Mutex, OnceLock};

use mod_api::{ClientHost, EquipmentSlot, Host, Identifier, ItemKey, ItemStack, LivingRef, PlayerRef, ServerHost};

use crate::{advancements::Builtin, backtank};

pub(crate) const COPPER_HELMET: &str = "create:copper_diving_helmet";
pub(crate) const NETHERITE_HELMET: &str = "create:netherite_diving_helmet";
pub(crate) const COPPER_BOOTS: &str = "create:copper_diving_boots";
pub(crate) const NETHERITE_BOOTS: &str = "create:netherite_diving_boots";
const AQUA_AFFINITY: &str = "minecraft:aqua_affinity";

fn id_of(host: &dyn Host, s: &ItemStack) -> String {
    s.item().id(host)
}

pub(crate) fn is_helmet(id: &str) -> bool {
    id == COPPER_HELMET || id == NETHERITE_HELMET
}

pub(crate) fn is_boots(id: &str) -> bool {
    id == COPPER_BOOTS || id == NETHERITE_BOOTS
}

/// `stack.has(DataComponents.FIRE_RESISTANT)` (в 26.x — `damage_resistant`).
pub(crate) fn fire_resistant(host: &dyn Host, stack: &ItemStack) -> bool {
    if let Some(c) = stack.components() {
        for (k, _) in c.as_nbt().iter() {
            match k.to_string_lossy().as_ref() {
                "minecraft:damage_resistant" => return true,
                "!minecraft:damage_resistant" => return false,
                _ => {}
            }
        }
    }
    host.item_default_component(stack.item(), "minecraft:damage_resistant").is_some()
}

/// `stack.getItem() instanceof ArmorItem`: предмет надевается в слот брони.
fn is_armor(host: &dyn Host, stack: &ItemStack) -> bool {
    let own = stack.components().is_some_and(|c| c.as_nbt().iter().any(|(k, _)| k.to_string_lossy() == "minecraft:equippable"));
    own || host.item_default_component(stack.item(), "minecraft:equippable").is_some()
}

/// `NetheriteDivingHandler.isNetheriteArmor`.
fn netherite_armor(host: &dyn Host, stack: &ItemStack) -> bool {
    is_armor(host, stack) && fire_resistant(host, stack)
}

// --- Сервер -------------------------------------------------------------------------------

/// Что `breatheUnderwater` узнаёт о существе. Считается в начале его тика: в
/// `living_breathe` хоста нет.
#[derive(Clone, Copy, Default)]
struct Prep {
    helmet_fire: bool,
    lava: bool,
    tanks: bool,
    tank_fire: bool,
    time: i64,
}

#[derive(Default)]
struct Server {
    prep: HashMap<u32, Prep>,
    consume: HashSet<u32>,
    triggered: HashMap<u32, Builtin>,
    fire_immune: HashSet<u32>,
    /// Последний отправленный клиентам код костюма (`suit_code`).
    suits: HashMap<u32, i32>,
}

static SERVER: LazyLock<Mutex<Server>> = LazyLock::new(|| Mutex::new(Server::default()));

fn server<R>(f: impl FnOnce(&mut Server) -> R) -> R {
    f(&mut SERVER.lock().unwrap_or_else(|e| e.into_inner()))
}

pub(crate) fn clear_server() {
    server(|s| *s = Server::default());
}

/// Начало тика существа (игрока или моба).
fn prepare(host: &dyn Host, living: LivingRef) {
    let id = living.id();
    let head = living.equipment(host, EquipmentSlot::Head).filter(|s| is_helmet(&id_of(host, s)));
    let Some(head) = head else {
        server(|s| {
            s.prep.remove(&id);
            s.fire_immune.remove(&id);
        });
        return;
    };
    let ent = living.entity();
    let tanks = backtank::all_with_air(host, living);
    let helmet_fire = fire_resistant(host, &head);
    let prep = Prep {
        helmet_fire,
        lava: ent.is_in_lava(host).unwrap_or(false),
        tanks: !tanks.is_empty(),
        tank_fire: tanks.iter().any(|(_, s)| fire_resistant(host, s)),
        time: ent.level(host).and_then(|l| l.game_time(host)).unwrap_or(0),
    };
    // `NetheriteDivingHandler`: шлем, баллон с воздухом, поножи и ботинки — огнестойкие.
    let full = helmet_fire && {
        let chest = living.equipment(host, EquipmentSlot::Chest);
        let legs = living.equipment(host, EquipmentSlot::Legs);
        let feet = living.equipment(host, EquipmentSlot::Feet);
        chest.is_some_and(|c| backtank::in_sources(host, &c) && netherite_armor(host, &c) && backtank::get_air(&c) > 0)
            && legs.is_some_and(|l| netherite_armor(host, &l))
            && feet.is_some_and(|f| netherite_armor(host, &f))
    };
    server(|s| {
        s.prep.insert(id, prep);
        if full {
            s.fire_immune.insert(id);
        } else {
            s.fire_immune.remove(&id);
        }
    });
}

/// Конец тика существа: списать воздух (`BacktankUtil.consumeAir`) и погасить огонь
/// огнестойкого.
fn finish(host: &mut dyn ServerHost, living: LivingRef, player: Option<PlayerRef>) {
    let id = living.id();
    if sync_suit(host, living) && let Some(p) = player {
        // This is the transition into the same effective box disguise as the
        // entity-size handler, not collecting or just wearing the armor.
        crate::advancements::award(host, p, Builtin::CardboardArmor);
    }
    let (consume, immune, triggered) =
        server(|s| (s.consume.remove(&id), s.fire_immune.contains(&id), s.triggered.remove(&id)));
    if let (Some(p), Some(event)) = (player, triggered) {
        crate::advancements::award(host, p, event);
    }
    if consume {
        let mut tanks = backtank::all_with_air(&*host, living);
        if !tanks.is_empty() {
            let (slot, stack) = tanks.remove(0);
            backtank::consume_air(host, player, living, slot, stack, 1);
        }
    }
    if immune {
        let _ = living.entity().set_remaining_fire_ticks(host, 0);
    }
}

pub(crate) fn player_tick_pre(host: &dyn Host, player: PlayerRef) {
    prepare(host, LivingRef::new(player.entity()));
}

pub(crate) fn player_tick_post(host: &mut dyn ServerHost, player: PlayerRef) {
    finish(host, LivingRef::new(player.entity()), Some(player));
}

/// Тик моба: шлем и баллоны, ботинки (`accelerateDescentUnderwater`).
pub(crate) fn mob_tick_pre(host: &mut dyn ServerHost, id: u32) {
    let Some(ent) = host.entity(id) else { return };
    let living = LivingRef::new(ent);
    prepare(&*host, living);
    // `DivingBootsItem.affects`: обут, в воде, не плывёт.
    let boots = living.equipment(&*host, EquipmentSlot::Feet).is_some_and(|s| is_boots(&id_of(&*host, &s)));
    if !boots || ent.is_in_water(&*host) != Some(true) || ent.pose(&*host) == Some("swimming") {
        return;
    }
    let Some(v) = ent.velocity(&*host) else { return };
    let jumping = living.is_jumping(&*host).unwrap_or(false);
    let on_ground = ent.on_ground(&*host).unwrap_or(false);
    let v = if jumping && on_ground { [v[0], v[1] + 0.5, v[2]] } else { [v[0], v[1] - 0.05, v[2]] };
    // Множитель шага (×1.3) смотрит на ввод `zza`/`xxa`; у мобов хост его не даёт.
    let _ = ent.set_velocity(host, v);
}

pub(crate) fn mob_tick_post(host: &mut dyn ServerHost, id: u32) {
    let Some(ent) = host.entity(id) else { return };
    finish(host, LivingRef::new(ent), None);
}

/// `DivingHelmetItem.breatheUnderwater` (без достижений: их в порте нет).
fn dive_criterion(prep: Prep, can_breathe: bool) -> Option<Builtin> {
    if !prep.tanks || (prep.lava && !prep.helmet_fire) || (!prep.lava && can_breathe) {
        return None;
    }
    Some(if prep.lava { Builtin::DivingSuitLava } else { Builtin::DivingSuit })
}

pub(crate) fn breathe(host: &dyn ServerHost, e: &mut mod_api::LivingBreatheEvent) {
    let id = e.entity.id();
    let Some(p) = server(|s| s.prep.get(&id).copied()) else { return };
    let Some(event) = dive_criterion(p, e.can_breathe) else { return };
    let kind = e.entity.entity().kind(host).map(|k| k.id(host).to_string()).unwrap_or_default();
    // Forward the authoritative
    // event to this player's post tick; lava qualifies before tank resistance.
    if kind == "minecraft:player" {
        server(|s| s.triggered.insert(id, event));
    }
    if p.lava && !p.tank_fire {
        return;
    }
    if p.time % 20 == 0 {
        server(|s| s.consume.insert(id));
    }
    if p.lava {
        return;
    }
    e.can_breathe = true;
    // `entity.getMaxAirSupply()`.
    e.refill = if kind == "minecraft:dolphin" { 4800 } else { 300 };
}

/// `isFireImmune` полного комплекта: урон из `#minecraft:is_fire` не проходит.
pub(crate) fn invulnerability(e: &mut mod_api::EntityInvulnerabilityCheckEvent<'_>) {
    if e.entity < 0 || !server(|s| s.fire_immune.contains(&(e.entity as u32))) {
        return;
    }
    let ty = e.source.damage_type.strip_prefix("minecraft:").unwrap_or(e.source.damage_type);
    if matches!(ty, "in_fire" | "campfire" | "on_fire" | "lava" | "hot_floor" | "fireball" | "unattributed_fireball") {
        e.invulnerable = true;
    }
}

// --- Обе стороны --------------------------------------------------------------------------

static HELMETS: OnceLock<[ItemKey; 2]> = OnceLock::new();

/// `DivingHelmetItem.getEnchantmentLevel` / `getAllEnchantments`: подводная добыча I всегда.
pub(crate) fn enchantment_level(e: &mut mod_api::GetEnchantmentLevelEvent<'_>) {
    let Some(keys) = HELMETS.get() else { return };
    if !keys.contains(&e.stack.item()) {
        return;
    }
    let Ok(aqua) = Identifier::parse(AQUA_AFFINITY) else { return };
    if e.target.is_some_and(|t| *t != aqua) {
        return;
    }
    e.enchantments.set(aqua, 1);
}

pub(crate) fn register(r: &mut dyn mod_api::Registrar) {
    let _ = HELMETS.set([r.item_key(COPPER_HELMET), r.item_key(NETHERITE_HELMET)]);
}

// --- Клиент -------------------------------------------------------------------------------

#[derive(Default)]
struct Client {
    /// Метка `HeavyBoots`: на локальном игроке водолазные ботинки.
    heavy: bool,
    netherite_boots: bool,
    /// Шлем на голове; незеритовый ли.
    helmet: Option<bool>,
    /// `VisualBacktankAir`.
    visual_air: Option<i32>,
    /// Что видит тик движения игрока (миксин `carry`).
    eye_in_water: bool,
    in_lava: bool,
    in_water: bool,
    /// Полный незеритовый комплект (`CreateFireImmune`).
    fire_immune: bool,
}

static CLIENT: LazyLock<Mutex<Client>> = LazyLock::new(|| Mutex::new(Client::default()));

fn client<R>(f: impl FnOnce(&mut Client) -> R) -> R {
    f(&mut CLIENT.lock().unwrap_or_else(|e| e.into_inner()))
}

pub(crate) fn clear_client() {
    client(|c| *c = Client::default());
}

/// `HeavyBootsOnPlayerMixin`: в ботинках клиент не считает себя под водой (не плывёт).
pub fn heavy_boots() -> bool {
    client(|c| c.heavy)
}

fn has_water_breathing(host: &dyn Host, living: LivingRef) -> bool {
    living.effects(host).is_some_and(|all| {
        all.iter().any(|e| matches!(e.id.id(host).as_str(), "minecraft:water_breathing" | "minecraft:conduit_power"))
    })
}

fn bubble_at_eye(host: &dyn ClientHost, player: PlayerRef) -> bool {
    let ent = player.entity();
    let (Some(level), Some(eye)) = (ent.level(host), ent.eye_position(host)) else { return false };
    let p = crate::DVec3::from_array(eye).floor().as_ivec3();
    crate::kinetics::block_of(&crate::transport::state_at(host, level, p)) == "minecraft:bubble_column"
}

/// Клиентский тик: метка ботинок и `VisualBacktankAir` (клиентская половина
/// `breatheUnderwater`).
pub(crate) fn client_tick(host: &dyn ClientHost) {
    let Some(player) = host.local_player() else {
        client(|c| *c = Client::default());
        return;
    };
    let living = LivingRef::new(player.entity());
    let feet = living.equipment(host, EquipmentSlot::Feet).map(|s| id_of(host, &s)).unwrap_or_default();
    let head = living.equipment(host, EquipmentSlot::Head).filter(|s| is_helmet(&id_of(host, s)));
    let (eye_in_water, lava) = client(|c| (c.eye_in_water, c.in_lava));
    let visual = head.as_ref().and_then(|h| {
        let helmet_fire = fire_resistant(host, h);
        if !helmet_fire && lava {
            return None;
        }
        // `LivingEntity.baseTick`: дышит, если глаза не в воде, есть пузырьки, дыхание
        // или неуязвимость.
        let can_breathe = !eye_in_water
            || bubble_at_eye(host, player)
            || has_water_breathing(host, living)
            || player.abilities(host).is_some_and(|a| a.invulnerable);
        if can_breathe && !lava {
            return None;
        }
        let tanks = backtank::all_with_air(host, living);
        if tanks.is_empty() || (lava && !tanks.iter().any(|(_, s)| fire_resistant(host, s))) {
            return None;
        }
        Some(tanks.iter().map(|(_, s)| backtank::get_air(s)).sum::<i32>())
    });
    let fire_immune = head.as_ref().is_some_and(|h| fire_resistant(host, h)) && {
        let chest = living.equipment(host, EquipmentSlot::Chest);
        let legs = living.equipment(host, EquipmentSlot::Legs);
        let feet = living.equipment(host, EquipmentSlot::Feet);
        chest.is_some_and(|c| backtank::in_sources(host, &c) && netherite_armor(host, &c) && backtank::get_air(&c) > 0)
            && legs.is_some_and(|l| netherite_armor(host, &l))
            && feet.is_some_and(|f| netherite_armor(host, &f))
    };
    client(|c| {
        c.fire_immune = fire_immune;
        c.heavy = is_boots(&feet);
        c.netherite_boots = feet == NETHERITE_BOOTS;
        c.helmet = head.as_ref().map(|h| fire_resistant(host, h));
        c.visual_air = visual;
    });
}

/// Клиентская половина `breatheUnderwater`: в Create событие дыхания приходит и на клиент, и
/// пузырьки не убывают. Horizon спрашивает моды только о серверной копии игрока, а клиент
/// предсказывает воздух сам — миксин `after_move` возвращает ему полный запас.
pub fn client_breathes() -> bool {
    client(|c| c.visual_air.is_some() && !c.in_lava)
}

/// `isFireImmune` локального игрока: клиент сам поджигает игрока в лаве (предсказание),
/// огнестойкого — нет.
pub fn client_fire_immune() -> bool {
    client(|c| c.fire_immune)
}

/// Обут в водолазные ботинки и стоит в воде: бег гаснет, как на мелководье.
pub(crate) fn movement_input(e: &mut mod_api::MovementInputEvent) {
    if client(|c| c.heavy && c.in_water) {
        e.sprint = false;
    }
}

/// Что передаёт миксин `carry` в начале тика локального игрока.
pub struct PlayerPre {
    pub velocity: [f64; 3],
    pub on_ground: bool,
    pub vertical_collision: bool,
    pub jumping: bool,
    pub in_water: bool,
    pub eye_in_water: bool,
    pub in_lava: bool,
    pub swimming: bool,
    pub flying: bool,
    /// `xxa`, `zza`.
    pub input: [f32; 2],
    pub shift: bool,
}

/// `DivingBootsItem.accelerateDescentUnderwater` для локального игрока: новая скорость и
/// «на земле».
pub fn player_pre(p: &PlayerPre) -> Option<([f64; 3], bool)> {
    let heavy = client(|c| {
        c.eye_in_water = p.eye_in_water;
        c.in_lava = p.in_lava;
        c.in_water = p.in_water;
        c.heavy
    });
    if !heavy || !p.in_water || p.swimming || p.flying {
        return None;
    }
    let mut v = p.velocity;
    let mut on_ground = p.on_ground || p.vertical_collision;
    if p.jumping && on_ground {
        v[1] += 0.5f32 as f64;
        on_ground = false;
    } else {
        v[1] += -0.05f32 as f64;
    }
    let multiplier = 1.3f32 as f64;
    if (v[0] * v[0] + v[2] * v[2]).sqrt() < 0.145f32 as f64 && (p.input[1] > 0.0 || p.input[0] != 0.0) && !p.shift {
        v[0] *= multiplier;
        v[2] *= multiplier;
    }
    Some((v, on_ground))
}

static LAVA_GROUNDED: Mutex<bool> = Mutex::new(false);

/// `LavaSwimmingMixin` + `DivingBootsItem.getMovementMultiplier`: множитель хода в лаве
/// незеритовых ботинок. `y_motion` — вертикальная скорость сразу после `move`.
pub fn lava_multiplier(y_motion: f64, on_ground: bool, jumping: bool, eye_in_lava: bool, sprinting: bool) -> Option<[f64; 3]> {
    if !client(|c| c.netherite_boots) {
        return None;
    }
    let mut grounded = LAVA_GROUNDED.lock().unwrap_or_else(|e| e.into_inner());
    let mut v = if y_motion < 0.0 { (2.5 - y_motion.abs() * 2.0).max(0.0) } else { 1.0 };
    if !on_ground {
        if jumping && *grounded {
            v = if y_motion == 0.0 { 0.0 } else { (if eye_in_lava { 1.0 } else { 0.5 }) / y_motion };
        } else if y_motion > 0.0 {
            v = 1.3;
        }
        *grounded = false;
        return Some([1.75, v, 1.75]);
    }
    *grounded = true;
    let h = if sprinting { 1.85 } else { 1.75 };
    Some([h, v, h])
}

/// `ClientEvents.getFogDensity`: шлем видит дальше под водой, незеритовый — в лаве.
pub(crate) fn fog(host: &dyn ClientHost, e: &mut mod_api::RenderFogEvent<'_>) {
    let Some(player) = host.local_player() else { return };
    if player.is_spectator(host) == Some(true) {
        return;
    }
    let Some(netherite) = client(|c| c.helmet) else { return };
    match e.fog_type {
        mod_api::client::fog::FogType::Water => {
            e.fog.environmental_end *= 6.25;
        }
        mod_api::client::fog::FogType::Lava if netherite => {
            e.fog.environmental_start = -4.0;
            e.fog.environmental_end = 20.0;
        }
        _ => {}
    }
}

pub(crate) const AIR_LAYER: &str = "create:remaining_air";

pub(crate) fn register_layers(layers: &mut Vec<mod_api::GuiLayer>) {
    // `registerAbove(VanillaGuiLayers.AIR_LEVEL, ...)`: у Horizon пузырьки воздуха — часть
    // слоя `minecraft:player_health`, отдельного `air_level` нет.
    layers.push(mod_api::GuiLayer { id: AIR_LAYER.into(), placement: mod_api::GuiLayerPlacement::Above("minecraft:player_health".into()) });
}

/// `Color.mixColors`.
fn mix(a: u32, b: u32, w: f32) -> u32 {
    let mut out = 0;
    for sh in [24, 16, 8, 0] {
        let x = ((a >> sh) & 0xFF) as f32;
        let y = ((b >> sh) & 0xFF) as f32;
        out |= ((x + (y - x) * w) as u32 & 0xFF) << sh;
    }
    out
}

/// `RemainingAirOverlay.render`.
pub(crate) fn draw_layer(host: &dyn ClientHost, layer: &str, draw: &mut dyn mod_api::DrawContext) {
    if layer != AIR_LAYER {
        return;
    }
    let Some(player) = host.local_player() else { return };
    if player.is_spectator(host) == Some(true) || player.is_creative(host) == Some(true) {
        return;
    }
    let Some(time_left) = client(|c| c.visual_air) else { return };
    let living = LivingRef::new(player.entity());
    let (eye_in_water, lava) = client(|c| (c.eye_in_water, c.in_lava));
    let is_air = !eye_in_water && !lava || bubble_at_eye(host, player);
    // Лава не топит (`canDrownInFluidType`), но в ней оверлей всё равно виден.
    let can_breathe = !eye_in_water || has_water_breathing(host, living) || player.abilities(host).is_some_and(|a| a.invulnerable);
    if (is_air || can_breathe) && !lava {
        return;
    }
    // `getDisplayedBacktank`.
    let backtank = backtank::all_with_air(host, living).into_iter().next().map(|(_, s)| s).or_else(|| {
        let key = host.item_key(&Identifier::parse(backtank::COPPER).ok()?)?;
        ItemStack::new(key, 1)
    });
    let Some(backtank) = backtank else { return };
    let [w, h] = draw.size();
    let x = (w as i32 / 2 + 90) as f32;
    let y = (h as i32 - 53 + if fire_resistant(host, &backtank) { 9 } else { 0 }) as f32;
    // `StringUtil.formatTickDuration(max(0, t - 1) * 20, 20)`.
    let secs = (time_left - 1).max(0);
    let (m, s) = (secs / 60, secs % 60);
    let text = if m >= 60 { format!("{:02}:{:02}:{:02}", m / 60, m % 60, s) } else { format!("{m:02}:{s:02}") };
    // `GuiGameElement.of(stack)`: только модель предмета, без полосы и счётчика.
    draw.item(backtank.item(), [x, y], 16.0);
    let mut color = 0xFF_FF_FF_FF;
    if time_left < 60 && time_left % 2 == 0 {
        color = mix(0xFF_FF_00_00, color, (time_left as f32 / 60.0).max(0.25));
    }
    draw.text(&text, [x + 16.0, y + 5.0], color, true);
}

// --- Отрисовка костюма (`BaseArmorItem`, `LayeredArmorItem`, `BacktankArmorLayer`,
// `NetheriteBacktankFirstPersonRenderer`) ---------------------------------------------------

/// Что надето на сущности (металл каждой части: незерит ли).
#[derive(Clone, Copy, Default, PartialEq)]
struct Suit {
    head: Option<bool>,
    chest: Option<bool>,
    feet: Option<bool>,
    cardboard: u8,
    disguised: bool,
    /// Шлем аддона (`api::armor`), 0 — нет.
    extra: u8,
}

static SUITS: LazyLock<Mutex<HashMap<u32, Suit>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// Ванильные модели брони игрока: шлем, нагрудник, поножи (внутренняя), ботинки; широкая и
/// тонкая модели, и рукава для руки от первого лица.
struct ArmorModels {
    helmet: mod_api::ModelPart,
    chestplate: mod_api::ModelPart,
    leggings: mod_api::ModelPart,
    boots: mod_api::ModelPart,
    wide: mod_api::ModelPart,
    slim: mod_api::ModelPart,
}

static MODELS: Mutex<Option<ArmorModels>> = Mutex::new(None);

pub(crate) fn client_setup(host: &dyn ClientHost) {
    let models = (|| {
        Some(ArmorModels {
            helmet: host.bake_layer("minecraft:player#helmet")?,
            chestplate: host.bake_layer("minecraft:player#chestplate")?,
            leggings: host.bake_layer("minecraft:player#leggings")?,
            boots: host.bake_layer("minecraft:player#boots")?,
            wide: host.bake_layer("minecraft:player#main")?,
            slim: host.bake_layer("minecraft:player_slim#main")?,
        })
    })();
    *MODELS.lock().unwrap_or_else(|e| e.into_inner()) = models;
}

fn metal(id: &str) -> Option<bool> {
    if id.starts_with("create:netherite_") {
        Some(true)
    } else if id.starts_with("create:copper_") {
        Some(false)
    } else {
        None
    }
}

/// Состав костюма для клиентов: вложение сущности, синхронизируемое с отслеживающими.
static SUIT: mod_api::AttachmentType<mod_api::Compound> = mod_api::AttachmentType {
    namespace: "physblock",
    name: "diving_suit",
    default: mod_api::Compound::new,
    codec: Some(mod_api::AttachmentCodec { encode: |c| Ok(c.clone()), decode: |c: &mod_api::Compound| Ok(c.clone()) }),
    copy_on_death: false,
    sync: true,
};

fn suit_of(host: &dyn Host, living: LivingRef) -> Suit {
    let ids = crate::cardboard::PIECES.map(|(_,slot)| living.equipment(host, slot).map_or_else(String::new, |s| id_of(host,&s)));
    let cardboard = crate::cardboard::mask([&ids[0], &ids[1], &ids[2], &ids[3]]);
    Suit {
        head: is_helmet(&ids[0]).then(||metal(&ids[0])).flatten(),
        chest: backtank::is_tank_item(&ids[1]).then(||metal(&ids[1])).flatten(),
        feet: is_boots(&ids[3]).then(||metal(&ids[3])).flatten(),
        cardboard,
        disguised: crate::cardboard::hiding(host, living.entity(), cardboard),
        extra: crate::api::armor::number(&ids[0]),
    }
}

/// 0 — нет, 1 — медь, 2 — незерит; голова + 3·грудь + 9·ноги.
fn suit_code(s: Suit) -> i32 {
    let c = |m: Option<bool>| match m {
        None => 0,
        Some(false) => 1,
        Some(true) => 2,
    };
    c(s.head) + 3 * c(s.chest) + 9 * c(s.feet) + 27 * (s.cardboard as i32 + 16 * i32::from(s.disguised) + 32 * i32::from(s.extra))
}

fn decode_suit(v: i32) -> Suit {
    let d = |n: i32| match n % 3 {
        1 => Some(false),
        2 => Some(true),
        _ => None,
    };
    Suit { head: d(v), chest: d(v / 3), feet: d(v / 9), cardboard: ((v/27)%16) as u8, disguised: (v / 27 / 16) % 2 == 1, extra: (v / 27 / 32) as u8 }
}

fn sync_suit(host: &mut dyn ServerHost, living: LivingRef) -> bool {
    let id = living.id();
    let suit = suit_of(&*host, living);
    let code = suit_code(suit);
    let previous = server(|s| s.suits.get(&id).copied().unwrap_or(0));
    if previous == code {
        return false;
    }
    let mut c = mod_api::Compound::new();
    c.insert("Suit".into(), mod_api::Tag::Int(code));
    if SUIT.set(host, mod_api::Holder::Entity(id), c).is_ok() {
        server(|s| s.suits.insert(id, code));
        return suit.disguised && !decode_suit(previous).disguised;
    }
    false
}

/// Клиентский тик: что надето на сущностях вокруг (слой отрисовки хоста не видит).
pub(crate) fn track_suits(host: &mut dyn ClientHost) {
    let mut out = HashMap::new();
    if let Some(player) = host.local_player() {
        let ent = player.entity();
        if let (Some(level), Some(p)) = (ent.level(&*host), ent.position(&*host)) {
            let r = 96.0;
            let all = level.entities_in(&*host, [p[0] - r, p[1] - r, p[2] - r], [p[0] + r, p[1] + r, p[2] + r]).unwrap_or_default();
            for e in all {
                let suit = if e.id() == ent.id() {
                    suit_of(&*host, LivingRef::new(e))
                } else {
                    // Снаряжение чужих существ клиентский хост не читает — код приходит с сервера.
                    let code = SUIT.get_existing(host, mod_api::Holder::Entity(e.id())).ok().flatten();
                    match code.as_ref().and_then(|c| c.iter().find(|(k, _)| k.to_string_lossy() == "Suit").map(|(_, v)| v)) {
                        Some(mod_api::Tag::Int(v)) => decode_suit(*v),
                        _ => Suit::default(),
                    }
                };
                if suit.disguised {
                    if let Some(pos) = e.position(&*host) { crate::cardboard::keep_box(e.id(), pos); }
                }
                if suit != Suit::default() {
                    out.insert(e.id(), suit);
                }
            }
        }
    }
    *SUITS.lock().unwrap_or_else(|e| e.into_inner()) = out;
}

pub(crate) fn disguised(id:u32) -> bool {
    SUITS.lock().unwrap_or_else(|e| e.into_inner()).get(&id).is_some_and(|s| s.disguised)
}

/// Слой костюма на гуманоидах (`HumanoidArmorLayer` для брони Create и `BacktankArmorLayer`).
struct SuitLayer;

const DEG: f32 = 180.0 / std::f32::consts::PI;

/// `ModelPart.translateAndRotate`.
fn translate_and_rotate(draw: &mut dyn mod_api::BlockEntityDrawContext, p: &mod_api::PartPose) {
    draw.translate([p.x / 16.0, p.y / 16.0, p.z / 16.0]);
    if p.z_rot != 0.0 {
        draw.rotate_about([0.0, 0.0, 1.0], p.z_rot * DEG, [0.0; 3]);
    }
    if p.y_rot != 0.0 {
        draw.rotate_about([0.0, 1.0, 0.0], p.y_rot * DEG, [0.0; 3]);
    }
    if p.x_rot != 0.0 {
        draw.rotate_about([1.0, 0.0, 0.0], p.x_rot * DEG, [0.0; 3]);
    }
    if (p.x_scale, p.y_scale, p.z_scale) != (1.0, 1.0, 1.0) {
        draw.scale([p.x_scale, p.y_scale, p.z_scale]);
    }
}

/// Модель брони, позы частей — с модели сущности (`copyPropertiesTo`).
fn draw_armor(draw: &mut dyn mod_api::BlockEntityDrawContext, model: &mod_api::ModelPart, parts: &mod_api::PosedParts, sprite: &str) {
    let mut m = model.clone();
    for posed in parts.iter() {
        if let Some(child) = m.get_child_mut(posed.part.model_name()) {
            let p = posed.pose;
            (child.x, child.y, child.z) = (p.x, p.y, p.z);
            (child.x_rot, child.y_rot, child.z_rot) = (p.x_rot, p.y_rot, p.z_rot);
            (child.x_scale, child.y_scale, child.z_scale) = (p.x_scale, p.y_scale, p.z_scale);
            child.visible = posed.visible;
        }
    }
    let _ = draw.model_part(&m, sprite, 0xFFFFFF);
}

impl mod_api::EntityRenderLayer for SuitLayer {
    fn submit(&self, entity: &mod_api::EntityRenderState, parts: Option<&mod_api::PosedParts>, draw: &mut dyn mod_api::BlockEntityDrawContext) -> Result<(), String> {
        let Some(parts) = parts else { return Ok(()) };
        let Some(suit) = SUITS.lock().unwrap_or_else(|e| e.into_inner()).get(&entity.id).copied() else { return Ok(()) };
        let models = MODELS.lock().unwrap_or_else(|e| e.into_inner());
        let Some(models) = models.as_ref() else { return Ok(()) };
        let tex = |netherite: bool, layer: u8| format!("create:models/armor/{}_diving_layer_{layer}", if netherite { "netherite" } else { "copper" });
        draw.push();
        // Кадр модели: +y вниз, лицом к −z, ноги на 24 текселя ниже (`LivingEntityRenderer`).
        draw.scale([1.0, -1.0, -1.0]);
        draw.translate([0.0, -1.501, 0.0]);
        // `HumanoidArmorLayer`: грудь, ноги, ступни, голова.
        if let Some(n) = suit.chest {
            if n {
                // `LayeredArmorItem`: внутренняя модель со вторым слоем текстуры.
                draw_armor(draw, &models.leggings, parts, &tex(true, 2));
            }
            draw_armor(draw, &models.chestplate, parts, &tex(n, 1));
        }
        if let Some(n) = suit.feet {
            draw_armor(draw, &models.boots, parts, &tex(n, 1));
        }
        if let Some(n) = suit.head {
            draw_armor(draw, &models.helmet, parts, &tex(n, 1));
        }
        if let Some(t) = crate::api::armor::texture(suit.extra) {
            draw_armor(draw, &models.helmet, parts, &t);
        }
        for (bit, model, layer) in [(1, &models.helmet, 1), (2, &models.chestplate, 1),
            (4, &models.leggings, 2), (8, &models.boots, 1)] {
            if suit.cardboard & bit != 0 { draw_armor(draw, model, parts, if layer == 2 {
                "create:models/armor/cardboard_layer_2"
            } else { "create:models/armor/cardboard_layer_1" }); }
        }
        // `BacktankArmorLayer`: баллон на спине, кроме спящих.
        let sleeping = entity.living.as_ref().is_some_and(|l| l.pose == mod_api::Pose::Sleeping);
        if let (Some(n), false, Some(body)) = (suit.chest, sleeping, parts.get(mod_api::HumanoidPart::Body)) {
            let name = if n { "netherite_backtank" } else { "copper_backtank" };
            draw.push();
            translate_and_rotate(draw, &body.pose);
            draw.translate([-0.5, 10.0 / 16.0, 1.0]);
            draw.scale([1.0, -1.0, -1.0]);
            // Блок с `facing=south` (поворот blockstate на 180°).
            crate::create::draw_model(draw, &format!("create:block/{name}/block"), &[(1, 180.0)], None);
            draw.push();
            draw.translate([0.0, -3.0 / 16.0, 0.0]);
            crate::create::draw_model(draw, &format!("create:block/{name}/block_shaft_input"), &[], None);
            draw.pop();
            let t = draw.game_time() as f32 + draw.partial();
            draw.push();
            draw.rotate_about([0.0, 1.0, 0.0], 180.0, [0.5; 3]);
            draw.rotate_about([1.0, 0.0, 0.0], (2.0 * t) % 360.0, [0.0, 6.5 / 16.0, 11.0 / 16.0]);
            crate::create::draw_model(draw, &format!("create:block/{name}/block_cogs"), &[], None);
            draw.pop();
            draw.pop();
        }
        draw.pop();
        Ok(())
    }
}

pub(crate) fn register_entity_layers(e: &mut mod_api::RegisterEntityLayersEvent<'_>) {
    let layer: std::sync::Arc<dyn mod_api::EntityRenderLayer> = std::sync::Arc::new(SuitLayer);
    // `BacktankArmorLayer.registerOnAll`: обе модели игрока и все живые с моделью гуманоида
    // (у остальных `parts` нет — слой ничего не рисует).
    for m in e.layers.player_models() {
        let _ = e.layers.add(mod_api::LayerTarget::Player(m), layer.clone());
    }
    for ty in e.layers.entity_types() {
        if e.layers.is_living(&ty) {
            let _ = e.layers.add(mod_api::LayerTarget::Entity(ty), layer.clone());
        }
    }
}

/// `NetheriteBacktankFirstPersonRenderer`: рука в незеритовом баллоне.
pub(crate) fn render_arm(host: &dyn ClientHost, e: &mut mod_api::RenderArmEvent<'_>) -> mod_api::Flow {
    let Some(player) = host.local_player() else { return mod_api::Flow::Continue };
    let chest = LivingRef::new(player.entity()).equipment(host, EquipmentSlot::Chest).map(|s| id_of(host, &s));
    if chest.as_deref() != Some(backtank::NETHERITE) {
        return mod_api::Flow::Continue;
    }
    let models = MODELS.lock().unwrap_or_else(|e| e.into_inner());
    let Some(models) = models.as_ref() else { return mod_api::Flow::Continue };
    let slim = crate::extendo::is_slim(e.player);
    let root = if slim { &models.slim } else { &models.wide };
    let (arm_name, sleeve_name) = if e.left { ("left_arm", "left_sleeve") } else { ("right_arm", "right_sleeve") };
    let Some(arm) = root.get_child(arm_name) else { return mod_api::Flow::Continue };
    // `setupAnim(…, 0, 0, 0, 0, 0)`, `armPart.xRot = 0`: рукав в позе руки.
    let mut part = arm.clone();
    part.x_rot = 0.0;
    part.z_rot = if e.left { -0.1 } else { 0.1 };
    let nested = part.get_child(sleeve_name).is_some();
    if nested {
        // Рукав — дочерняя часть руки: рисуется только он.
        part.skip_draw = true;
        for (name, child) in part.children_mut() {
            child.visible = name == sleeve_name;
        }
    } else if let Some(sleeve) = root.get_child(sleeve_name) {
        part.polygons = sleeve.polygons.clone();
    }
    // `LightTexture.FULL_BRIGHT`.
    e.draw.set_light(0xF0F0);
    let _ = e.draw.model_part(&part, "create:models/armor/netherite_diving_arm", 0xFFFFFF);
    e.cancelled = true;
    mod_api::Flow::Cancel
}

#[cfg(test)]
mod armor_sync_tests {
    use super::*;
    #[test]
    fn original_diving_awards_require_actual_breathing_event() {
        let suit = Prep { tanks: true, ..Default::default() };
        assert_eq!(dive_criterion(suit, false), Some(Builtin::DivingSuit));
        assert_eq!(dive_criterion(suit, true), None);
        let lava = Prep { lava: true, ..suit };
        assert_eq!(dive_criterion(lava, false), None);
        // Upstream grants before looking for a fire-resistant tank, though
        // the helmet still has to be fire-resistant and a tank must have air.
        let lava = Prep { helmet_fire: true, ..lava };
        assert_eq!(dive_criterion(lava, true), Some(Builtin::DivingSuitLava));
        assert_eq!(dive_criterion(Prep { tanks: false, ..lava }, false), None);
    }

    #[test]
    fn armor_mask_roundtrip_and_legacy_diving_codes() {
        for old in 0..27 { for mask in 0..16 { for disguised in [true,false] {
            let mut s=decode_suit(old);
            assert_eq!(s.cardboard,0);
            assert!(!s.disguised);
            s.cardboard=mask; s.disguised=disguised;
            assert!(decode_suit(suit_code(s))==s);
        }}}
    }
}
