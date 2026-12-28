//! Длиннохват (`create:extendo_grip`). Перенос из Create 6.0.10 (MIT):
//! `content/equipment/extendoGrip/ExtendoGripItem.java` (дальность, прочность, отдача),
//! `ExtendoGripItemRenderer.java` (звенья, рука, шестерня),
//! `ExtendoGripRenderHandler.java` (вид от первого лица, анимация выдвижения).
//!
//! Отличия Horizon:
//! * `dontMissEntitiesWhenYouHaveHighReachDistance` и `ExtendoGripInteractionPacket` (удар и
//!   взаимодействие с сущностью на дальности блоков) заменены модификатором
//!   `minecraft:entity_interaction_range` той же величины, что даёт Create в выживании: у хоста
//!   нет ни подмены цели клиента, ни удара игроком по сущности на сервере.
//! * Штатный right_click_block включает действие блока с Shift, если обе руки пусты/с длиннохватом и хотя бы один длиннохват есть.
//! * Модель вне первого лица (`minecraft:special`) статична: шестерня не вращается, звенья
//!   сложены на 0.25, как у Create вне руки.
//! * Рука игрока в первом лице рисуется моделью `minecraft:player#main` со скином по умолчанию
//!   для UUID (`DefaultPlayerSkin`): скин аккаунта хосту недоступен.

use crate::cfg;
use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use mod_api::{
    AttributeModifier, AttributeOperation, BlockEntityDrawContext, ClientHost, EquipmentSlot, Flow, Hand, Identifier,
    ItemDisplayContext, ItemStack, LivingRef, ModifierLifetime, PlayerRef, ServerHost, SpecialModelPart, Tag,
};

pub(crate) const GRIP: &str = "create:extendo_grip";
// Create ExtendoGripItem.doesSneakBypassUse is always true. NeoForge's empty
// stack also bypasses; both hands must bypass. Do not guess for other items.
fn grip_hands(main: Option<&str>, off: Option<&str>) -> bool {
    [main, off].contains(&Some(GRIP))
        && [main, off].into_iter().all(|id| id.is_none() || id == Some(GRIP))
}

pub(crate) fn shift_use(host: &mod_api::HostSide<'_>, e: &mod_api::BlockClick<'_>) -> bool {
    let (h, p): (&dyn mod_api::Host, Option<PlayerRef>) = match host {
        mod_api::HostSide::Client(h) => (&**h, h.local_player()),
        mod_api::HostSide::Server(h) => (&**h, h.player(e.player)),
    };
    // Ordinary unmodified clicks should keep Horizon's default path. Preserve
    // other mods' hands and their block-use decisions; no fabricated block call.
    if e.stack.is_some_and(|s| s.item().id(h) != GRIP) {
        return false;
    }
    let Some(p) = p.filter(|p| p.uuid()==e.player
        && i32::try_from(p.entity().id())==Ok(e.player_entity_id)) else { return false };
    if p.is_spectator(h)!=Some(false) || p.entity().is_shift_key_down(h)!=Some(true) {
        return false;
    }
    let Some(living)=h.living(p.entity()) else { return false };
    let main=living.hand_item(h,Hand::Main).map(|s|s.item().id(h));
    let off=living.hand_item(h,Hand::Off).map(|s|s.item().id(h));
    let clicked=match e.hand {Hand::Main=>main.as_deref(),Hand::Off=>off.as_deref()};
    clicked==e.stack.map(|s|s.item().id(h)).as_deref() && grip_hands(main.as_deref(),off.as_deref())
}

#[cfg(test)]
#[test]
fn crouch_use_requires_neoforge_bypass_in_both_hands_without_claiming_foreign_items() {
    assert!(grip_hands(Some(GRIP), None));
    assert!(grip_hands(None, Some(GRIP)));
    assert!(grip_hands(Some(GRIP), Some(GRIP)));
    assert!(!grip_hands(Some(GRIP), Some("minecraft:stone")));
    assert!(!grip_hands(Some("minecraft:stone"), Some(GRIP)));
    assert!(!grip_hands(None, None));
    assert!(!grip_hands(Some("minecraft:stone"), None));
}

const SINGLE: &str = "create:single_range_attribute_modifier";
const DOUBLE: &str = "create:double_range_attribute_modifier";
const BLOCK_RANGE: &str = "minecraft:block_interaction_range";
const ENTITY_RANGE: &str = "minecraft:entity_interaction_range";

fn is_grip(host: &dyn mod_api::Host, stack: Option<&ItemStack>) -> bool {
    stack.is_some_and(|s| s.item().id(host).as_str() == GRIP)
}

// ───────────────────────── сервер ─────────────────────────

/// Сущности-игроки (для `instanceof Player` в хуках без хоста сервера).
static PLAYERS: Mutex<Option<HashSet<i32>>> = Mutex::new(None);
/// Игроки, нанёсшие урон (`bufferLivingAttackEvent`): прочность списывается в их тике.
static PENDING: Mutex<Vec<i32>> = Mutex::new(Vec::new());

fn is_player(id: i32) -> bool {
    PLAYERS.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|s| s.contains(&id))
}

fn modifier(id: &str, amount: f64) -> Option<AttributeModifier> {
    Some(AttributeModifier::new(Identifier::parse(id).ok()?, amount, AttributeOperation::AddValue))
}

fn has_modifier(host: &dyn mod_api::Host, living: LivingRef, attr: &str, id: &str) -> bool {
    living.attribute_modifiers(host, attr).is_some_and(|m| m.iter().any(|m| m.id.to_string() == id))
}

/// Used by Create's placement PoleHelper; two grips do not grant this bonus.
pub(crate) fn single_range(host: &dyn mod_api::Host, living: LivingRef) -> bool {
    has_modifier(host, living, BLOCK_RANGE, SINGLE)
}

/// `CEquipment.placementAssistRange` and Create's real single-grip attribute.
pub(crate) fn placement_assist_range(h: &dyn mod_api::Host, p: mod_api::PlayerRef) -> i32 {
    if single_range(h, LivingRef::new(p.entity())) { cfg::PLACEMENT_ASSIST_RANGE.get() + 4 } else { cfg::PLACEMENT_ASSIST_RANGE.get() }
}

/// Дальность блоков `+amount` (как в Create) и сущностей `+amount + 1`: Create бьёт сущности
/// лучом длины дальности блоков минус 0.5 (4.5 + amount − 0.5 = 3 + amount + 1).
fn set_range(host: &mut dyn ServerHost, living: LivingRef, id: &str, amount: f64, on: bool) {
    for (attr, value) in [(BLOCK_RANGE, amount), (ENTITY_RANGE, amount + 1.0)] {
        if on {
            if let Some(m) = modifier(id, value) {
                let _ = living.add_attribute_modifier(host, attr, m, ModifierLifetime::Transient);
            }
        } else if let Ok(i) = Identifier::parse(id) {
            let _ = living.remove_attribute_modifier(host, attr, &i);
        }
    }
}

/// `holdingExtendoGripIncreasesRange` (в Create — `EntityTickEvent.Pre` игрока; метка
/// `createExtendo` в `persistentData` здесь — наличие самого модификатора, поэтому после входа
/// он возвращается в первом же тике, как `addReachToJoiningPlayersHoldingExtendo`).
pub(crate) fn player_tick(host: &mut dyn ServerHost, p: PlayerRef) {
    let ent = p.entity();
    let id = ent.id() as i32;
    PLAYERS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashSet::new).insert(id);
    let hits = {
        let mut q = PENDING.lock().unwrap_or_else(|e| e.into_inner());
        let n = q.iter().filter(|&&x| x == id).count();
        q.retain(|&x| x != id);
        n
    };
    for _ in 0..hits {
        find_and_damage(host, p);
    }

    let living = LivingRef::new(ent);
    let in_off = is_grip(&*host, living.hand_item(&*host, Hand::Off).as_ref());
    let in_main = is_grip(&*host, living.hand_item(&*host, Hand::Main).as_ref());
    let dual = in_off && in_main;
    let single = (in_off ^ in_main) && !dual;
    let was_single = has_modifier(&*host, living, BLOCK_RANGE, SINGLE);
    let was_dual = has_modifier(&*host, living, BLOCK_RANGE, DOUBLE);
    if single != was_single {
        if single {
            crate::advancements::award(host, p, crate::advancements::Builtin::ExtendoGrip);
        }
        set_range(host, living, SINGLE, 3.0, single);
    }
    if dual != was_dual {
        if dual {
            crate::advancements::award(host, p, crate::advancements::Builtin::ExtendoGripDual);
        }
        set_range(host, living, DOUBLE, 5.0, dual);
    }
}

/// `findAndDamageExtendoGrip`.
pub(crate) fn find_and_damage(host: &mut dyn ServerHost, p: PlayerRef) {
    let living = LivingRef::new(p.entity());
    let slot = if is_grip(&*host, living.hand_item(&*host, Hand::Main).as_ref()) {
        EquipmentSlot::MainHand
    } else if is_grip(&*host, living.hand_item(&*host, Hand::Off).as_ref()) {
        EquipmentSlot::OffHand
    } else {
        return;
    };
    if !crate::backtank::can_absorb_damage(host, p, cfg::MAX_EXTENDO_GRIP_ACTIONS.get()) {
        let _ = living.hurt_and_break(host, slot, 1);
    }
}

/// `consumeDurabilityOnBlockBreak`.
pub(crate) fn block_broken(host: &mut dyn ServerHost) {
    if let Some(p) = host.players().acting_player() {
        find_and_damage(host, p);
    }
}

/// `consumeDurabilityOnPlace`.
pub(crate) fn placed(host: &mut dyn ServerHost, e: &mod_api::EntityPlaceEvent) {
    let Some(ent) = e.placer else { return };
    if !is_player(ent.id() as i32) {
        return;
    }
    let Some(p) = ent.uuid(host).and_then(|u| host.player(u)) else { return };
    find_and_damage(host, p);
}

/// Последний источник урона (`lastActiveDamageSource`): прямая сущность.
static LAST_DIRECT: Mutex<Option<i32>> = Mutex::new(None);

/// `bufferLivingAttackEvent`.
pub(crate) fn incoming_damage(e: &mod_api::LivingIncomingDamageEvent<'_>) {
    *LAST_DIRECT.lock().unwrap_or_else(|e| e.into_inner()) = Some(e.source.direct);
    if e.source.causing != 0 && is_player(e.source.causing) {
        PENDING.lock().unwrap_or_else(|e| e.into_inner()).push(e.source.causing);
    }
}

/// `attacksByExtendoGripHaveMoreKnockback`.
pub(crate) fn knockback(e: &mut mod_api::LivingKnockbackEvent<'_>) {
    let Some(direct) = LAST_DIRECT.lock().unwrap_or_else(|e| e.into_inner()).take() else { return };
    if direct == 0 || !is_player(direct) || direct != e.attacker {
        return;
    }
    if e.attacker_main.is_some_and(item_is_grip) || e.attacker_off.is_some_and(item_is_grip) {
        e.strength += 2.0;
    }
}

/// Без хоста: по ключу предмета.
fn item_is_grip(stack: &ItemStack) -> bool {
    GRIP_KEY.lock().unwrap_or_else(|e| e.into_inner()).is_some_and(|k| stack.item() == k)
}

static GRIP_KEY: Mutex<Option<mod_api::ItemKey>> = Mutex::new(None);

// ───────────────────────── клиент ─────────────────────────

struct Anim {
    main: f32,
    last: f32,
    holding: bool,
}

static ANIM: Mutex<Anim> = Mutex::new(Anim { main: 0.0, last: 0.0, holding: false });

/// `ExtendoGripRenderHandler.tick`.
pub(crate) fn client_tick(host: &dyn ClientHost) {
    let mut a = ANIM.lock().unwrap_or_else(|e| e.into_inner());
    a.last = a.main;
    a.main *= a.main.clamp(0.8, 0.99);
    a.holding = false;
    let Some(p) = host.local_player() else { return };
    let living = LivingRef::new(p.entity());
    if !is_grip(host, living.hand_item(host, Hand::Off).as_ref()) {
        return;
    }
    let Some(main) = living.hand_item(host, Hand::Main) else { return };
    // `BlockItem` с объёмной моделью в GUI: блок у предмета.
    a.holding = host.item_block(main.item()).is_some();
}

const X: [f32; 3] = [1.0, 0.0, 0.0];
const Y: [f32; 3] = [0.0, 1.0, 0.0];
const Z: [f32; 3] = [0.0, 0.0, 1.0];

trait Poser {
    fn push(&mut self);
    fn pop(&mut self);
    fn translate(&mut self, by: [f32; 3]);
    fn rotate(&mut self, axis: [f32; 3], deg: f32);
    fn scale(&mut self, by: [f32; 3]);
    /// `PartialItemModelRenderer.render`: модель со сдвигом на −0.5.
    fn part(&mut self, model: &'static str);
}

const ROTATION_OFFSET: [f32; 3] = [0.0, 0.5, 0.5];
const COG_ROTATION_OFFSET: [f32; 3] = [0.0, 1.0 / 16.0, 0.0];
const BACK: [f32; 3] = [0.0, -0.5, -0.5];
const ITEM: &str = "create:item/extendo_grip/item";
const COG: &str = "create:item/extendo_grip/cog";
const THIN_SHORT: &str = "create:item/extendo_grip/thin_short";
const WIDE_SHORT: &str = "create:item/extendo_grip/wide_short";
const THIN_LONG: &str = "create:item/extendo_grip/thin_long";
const WIDE_LONG: &str = "create:item/extendo_grip/wide_long";
const HAND_POINTING: &str = "create:block/deployer/hand_pointing";
const HAND_PUNCHING: &str = "create:block/deployer/hand_punching";
const HAND_HOLDING: &str = "create:block/deployer/hand_holding";

fn lerp(t: f32, a: f32, b: f32) -> f32 {
    a + (b - a) * t
}

/// `ExtendoGripItemRenderer.render` в пространстве с началом в центре модели.
fn render_grip(p: &mut dyn Poser, animation: f32, hand: &'static str, cog_angle: f32) {
    let animation = animation * animation * animation;
    let extension = lerp(animation, 24.0, 156.0);
    let half = extension / 2.0;
    let opposite = 180.0 - extension;

    p.part(ITEM);

    p.push();
    p.translate([0.0, 1.0 / 16.0, -7.0 / 16.0]);
    p.scale([1.0, 1.0, 1.0 + animation]);
    p.push();
    p.rotate(X, -half);
    p.translate(ROTATION_OFFSET);
    p.part(THIN_SHORT);
    p.translate(BACK);

    p.translate([0.0, 5.5 / 16.0, 0.0]);
    p.rotate(X, -opposite);
    p.translate(ROTATION_OFFSET);
    p.part(WIDE_LONG);
    p.translate(BACK);

    p.translate([0.0, 11.0 / 16.0, 0.0]);
    p.rotate(X, opposite);
    p.translate(ROTATION_OFFSET);
    p.translate([0.0, 0.5 / 16.0, 0.0]);
    p.part(THIN_SHORT);
    p.translate(BACK);

    p.pop();
    p.push();

    p.rotate(X, -180.0 + half);
    p.translate(ROTATION_OFFSET);
    p.part(WIDE_SHORT);
    p.translate(BACK);

    p.translate([0.0, 5.5 / 16.0, 0.0]);
    p.rotate(X, opposite);
    p.translate(ROTATION_OFFSET);
    p.part(THIN_LONG);
    p.translate(BACK);

    p.translate([0.0, 11.0 / 16.0, 0.0]);
    p.rotate(X, -opposite);
    p.translate(ROTATION_OFFSET);
    p.translate([0.0, 0.5 / 16.0, 0.0]);
    p.part(WIDE_SHORT);
    p.translate(BACK);

    // рука
    p.translate([0.0, 5.5 / 16.0, 0.0]);
    p.rotate(X, 180.0 - half);
    p.rotate(Y, 180.0);
    p.translate([0.0, 0.0, -4.0 / 16.0]);
    p.scale([1.0, 1.0, 1.0 / (1.0 + animation)]);
    p.part(hand);
    p.pop();

    p.pop();

    // шестерня
    p.push();
    p.translate(COG_ROTATION_OFFSET);
    p.rotate(Z, cog_angle);
    p.translate([-COG_ROTATION_OFFSET[0], -COG_ROTATION_OFFSET[1], -COG_ROTATION_OFFSET[2]]);
    p.part(COG);
    p.pop();
}

// ── статичная модель предмета (`minecraft:special`) ──

type Mat = [[f32; 4]; 4];
const IDENTITY: Mat = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]];

fn mul(a: &Mat, b: &Mat) -> Mat {
    let mut r = [[0.0; 4]; 4];
    for (i, row) in r.iter_mut().enumerate() {
        for (j, v) in row.iter_mut().enumerate() {
            *v = (0..4).map(|k| a[i][k] * b[k][j]).sum();
        }
    }
    r
}

fn translation(t: [f32; 3]) -> Mat {
    let mut m = IDENTITY;
    m[0][3] = t[0];
    m[1][3] = t[1];
    m[2][3] = t[2];
    m
}

fn rotation(axis: [f32; 3], deg: f32) -> Mat {
    let (s, c) = deg.to_radians().sin_cos();
    let [x, y, z] = axis;
    let t = 1.0 - c;
    [
        [t * x * x + c, t * x * y - s * z, t * x * z + s * y, 0.0],
        [t * x * y + s * z, t * y * y + c, t * y * z - s * x, 0.0],
        [t * x * z - s * y, t * y * z + s * x, t * z * z + c, 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ]
}

struct MatPoser {
    stack: Vec<Mat>,
    out: Vec<SpecialModelPart>,
}

impl MatPoser {
    fn top(&mut self) -> &mut Mat {
        self.stack.last_mut().expect("pose stack")
    }
    fn apply(&mut self, m: Mat) {
        let t = mul(self.top(), &m);
        *self.top() = t;
    }
}

impl Poser for MatPoser {
    fn push(&mut self) {
        let t = *self.top();
        self.stack.push(t);
    }
    fn pop(&mut self) {
        self.stack.pop();
    }
    fn translate(&mut self, by: [f32; 3]) {
        self.apply(translation(by));
    }
    fn rotate(&mut self, axis: [f32; 3], deg: f32) {
        self.apply(rotation(axis, deg));
    }
    fn scale(&mut self, by: [f32; 3]) {
        let mut m = IDENTITY;
        m[0][0] = by[0];
        m[1][1] = by[1];
        m[2][2] = by[2];
        self.apply(m);
    }
    fn part(&mut self, model: &'static str) {
        let m = mul(self.top(), &translation([-0.5; 3]));
        let t = [m[0][0], m[0][1], m[0][2], m[0][3], m[1][0], m[1][1], m[1][2], m[1][3], m[2][0], m[2][1], m[2][2], m[2][3]];
        self.out.push(SpecialModelPart::new(model).with_transform(t));
    }
}

/// Модель предмета вне первого лица: `animation = 0.25`, рука указывает
/// (`DEPLOYER_HAND_POINTING`), шестерня стоит.
pub(crate) struct GripModel;

impl mod_api::SpecialModelRenderer for GripModel {
    fn extract(&self, _host: &dyn ClientHost, _stack: &ItemStack, _config: &Tag) -> Result<Vec<SpecialModelPart>, String> {
        // `CustomRenderedItemModelRenderer`: начало — центр модели.
        let mut p = MatPoser { stack: vec![translation([0.5; 3])], out: Vec::new() };
        render_grip(&mut p, 0.25, HAND_POINTING, 0.0);
        Ok(p.out)
    }
}

pub(crate) fn register_renderer(e: &mut mod_api::RegisterSpecialModelRendererEvent<'_>) {
    e.renderers.register(GRIP.to_string(), Arc::new(GripModel));
}

// ── первое лицо ──

struct DrawPoser<'a> {
    draw: &'a mut dyn BlockEntityDrawContext,
}

impl Poser for DrawPoser<'_> {
    fn push(&mut self) {
        self.draw.push();
    }
    fn pop(&mut self) {
        self.draw.pop();
    }
    fn translate(&mut self, by: [f32; 3]) {
        self.draw.translate(by);
    }
    fn rotate(&mut self, axis: [f32; 3], deg: f32) {
        self.draw.rotate_about(axis, deg, [0.0; 3]);
    }
    fn scale(&mut self, by: [f32; 3]) {
        self.draw.scale(by);
    }
    fn part(&mut self, model: &'static str) {
        let Some(m) = crate::create::model_ref(model) else { return };
        self.draw.push();
        self.draw.translate([-0.5; 3]);
        // В проходе руки — `model`, не `terrain_model` (см. AGENTS.md).
        let _ = self.draw.model(m, 0xFFFF_FFFF);
        self.draw.pop();
    }
}

/// Руки модели игрока (широкая и тонкая), запечённые при запуске клиента.
static ARMS: Mutex<Option<(mod_api::ModelPart, mod_api::ModelPart)>> = Mutex::new(None);

pub(crate) fn client_setup(host: &dyn ClientHost) {
    let wide = host.bake_layer("minecraft:player#main");
    let slim = host.bake_layer("minecraft:player_slim#main");
    if let (Some(w), Some(s)) = (wide, slim) {
        *ARMS.lock().unwrap_or_else(|e| e.into_inner()) = Some((w, s));
    }
}

/// Тонкая ли модель у игрока (скин по умолчанию).
pub(crate) fn is_slim(uuid: u128) -> bool {
    default_skin(uuid).contains("/slim/")
}

/// `DefaultPlayerSkin.get(UUID)` (так Horizon выбирает скин игрока без своего).
fn default_skin(uuid: u128) -> &'static str {
    const SKINS: [&str; 18] = [
        "entity/player/slim/alex",
        "entity/player/slim/ari",
        "entity/player/slim/efe",
        "entity/player/slim/kai",
        "entity/player/slim/makena",
        "entity/player/slim/noor",
        "entity/player/slim/steve",
        "entity/player/slim/sunny",
        "entity/player/slim/zuri",
        "entity/player/wide/alex",
        "entity/player/wide/ari",
        "entity/player/wide/efe",
        "entity/player/wide/kai",
        "entity/player/wide/makena",
        "entity/player/wide/noor",
        "entity/player/wide/steve",
        "entity/player/wide/sunny",
        "entity/player/wide/zuri",
    ];
    let hilo = ((uuid >> 64) as u64) ^ (uuid as u64);
    let hash = ((hilo >> 32) as i32) ^ (hilo as i32);
    SKINS[hash.rem_euclid(SKINS.len() as i32) as usize]
}

/// `PlayerRenderer.renderRightHand` / `renderLeftHand`.
pub(crate) fn draw_arm(draw: &mut dyn BlockEntityDrawContext, uuid: u128, right: bool) {
    let skin = default_skin(uuid);
    let slim = skin.contains("/slim/");
    let arms = ARMS.lock().unwrap_or_else(|e| e.into_inner());
    let Some((wide, thin)) = arms.as_ref() else { return };
    let root = if slim { thin } else { wide };
    let Some(arm) = root.get_child(if right { "right_arm" } else { "left_arm" }) else { return };
    let mut arm = arm.clone();
    // `setupAnim(…, 0, 0, 0, 0, 0)`: `bobModelPart` при возрасте 0 даёт zRot ±0.1; xRot = 0.
    arm.x_rot = 0.0;
    arm.z_rot = if right { 0.1 } else { -0.1 };
    let _ = draw.model_part(&arm, skin, 0xFFFFFF);
}

/// `item.json` → `display.firstperson_*` (`ItemTransform.apply`).
fn first_person_transform(draw: &mut dyn BlockEntityDrawContext, left: bool) {
    let i = if left { -1.0 } else { 1.0 };
    draw.translate([i * 0.25 / 16.0, 2.25 / 16.0, 2.75 / 16.0]);
    draw.rotate_about(X, 11.0, [0.0; 3]);
    draw.rotate_about(Y, i * 11.0, [0.0; 3]);
    draw.scale([0.5; 3]);
}

/// `ExtendoGripRenderHandler.onRenderPlayerHand`.
pub(crate) fn render_hand(host: &dyn ClientHost, e: &mut mod_api::RenderHandEvent<'_, '_>) -> Flow {
    let render = &*e.render;
    let Some(player) = host.local_player() else { return Flow::Continue };
    let living = LivingRef::new(player.entity());
    let offhand = living.hand_item(host, Hand::Off);
    let not_in_offhand = !is_grip(host, offhand.as_ref());
    let held = render.stack;
    if not_in_offhand && !is_grip(host, held) {
        return Flow::Continue;
    }
    let right = (render.hand == Hand::Main) != host.gui_options().main_hand_left;
    let flip: f32 = if right { 1.0 } else { -1.0 };
    let swing = render.swing;
    let block_item = held.is_some_and(|s| host.item_block(s.item()).is_some());
    let equip = if block_item { 0.0 } else { render.equip / 4.0 };

    if render.hand == Hand::Main {
        let (animation, pose) = {
            let mut a = ANIM.lock().unwrap_or_else(|e| e.into_inner());
            if 1.0 - swing > a.main && swing > 0.0 {
                a.main = 0.95;
            }
            let v = lerp(render.partial, a.last, a.main);
            (v, if a.holding { HAND_HOLDING } else { HAND_PUNCHING })
        };
        let cubed = animation * animation * animation;
        let draw = &mut *e.draw;
        draw.push();
        draw.translate([flip * (0.640_000_05 - 0.1), -0.4 + equip * -0.6, -0.719_999_97 + 0.3]);

        draw.push();
        draw.rotate_about(Y, flip * 75.0, [0.0; 3]);
        draw.translate([flip * -1.0, 3.6, 3.5]);
        draw.rotate_about(Z, flip * 120.0, [0.0; 3]);
        draw.rotate_about(X, 200.0, [0.0; 3]);
        draw.rotate_about(Y, flip * -135.0, [0.0; 3]);
        draw.translate([flip * 5.6, 0.0, 0.0]);
        draw.rotate_about(Y, flip * 40.0, [0.0; 3]);
        draw.translate([flip * 0.05, -0.3, -0.3]);
        draw_arm(draw, render.player, right);
        draw.pop();

        // «пушка»
        draw.push();
        draw.translate([flip * -0.1, 0.0, -0.3]);
        draw.push();
        first_person_transform(draw, !right);
        let angle = (draw.animation_time() as f32 * -2.0 + 360.0 * cubed) % 360.0;
        render_grip(&mut DrawPoser { draw: &mut *draw }, animation, pose, angle);
        draw.pop();

        if !not_in_offhand {
            first_person_transform(draw, !right);
            draw.translate([flip * -0.05, 0.15, -1.2]);
            draw.translate([0.0, 0.0, -cubed * 2.25]);
            if block_item {
                draw.rotate_about(Y, flip * 45.0, [0.0; 3]);
                draw.translate([flip * 0.15, -0.15, -0.05]);
                draw.scale([1.25; 3]);
            }
            if let Some(held) = held {
                let ctx = if right { ItemDisplayContext::FirstPersonRightHand } else { ItemDisplayContext::FirstPersonLeftHand };
                draw.item(held, ctx, None, 0);
            }
        }
        draw.pop();
        draw.pop();
    }
    Flow::Cancel
}

/// `isBarVisible` / `getBarWidth` / `getBarColor`.
pub(crate) fn item_bar(host: &dyn ClientHost, e: &mut mod_api::ItemBarEvent<'_>) {
    let vanilla = *e.bar;
    *e.bar = crate::backtank::tool_bar(host, e.stack, cfg::MAX_EXTENDO_GRIP_ACTIONS.get(), vanilla);
}

pub(crate) struct GripPart;

#[mod_api::horizon_part]
impl mod_api::ItemPart for GripPart {
    fn item_bar(&self, host: &dyn ClientHost, e: &mut mod_api::ItemBarEvent<'_>) {
        item_bar(host, e);
    }
}

pub(crate) fn register(r: &mut dyn mod_api::Registrar) {
    let key = r.item_key(GRIP);
    *GRIP_KEY.lock().unwrap_or_else(|e| e.into_inner()) = Some(key);
    r.item_part(key, GripPart);
}
