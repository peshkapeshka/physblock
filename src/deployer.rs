//! Create (MIT) — MountedStorageManager.attachExternal and MovementBehaviour.collectOrDropItem.
//! Create (MIT) — OrientedContraptionEntity.tickContraption (ROTATE_PAUSED).
//! Автономный активатор Create: цикл руки (`DeployerBlockEntity`), действия фейкового игрока
//! (`DeployerHandler`: ПКМ — «использовать», ЛКМ — «бить»), обработка на ремне и депо
//! (`BeltDeployerCallbacks`, рецепты `create:deploying` и `create:item_application`), фильтр,
//! «кулачок» двух активаторов, работа на постройке (`DeployerMovementBehaviour`) и отрисовка
//! (`DeployerRenderer`). Порт поведения Create (MIT, см. THIRD_PARTY_NOTICES.md); модели —
//! из jar-файла Create.

use super::*;
use kinetics::{Kind, Node};
use mod_api::{
    BlockEntityPart, BlockEntityRenderBoundingBoxEvent, BlockEntitySubmitEvent, BlockEntityTickEvent, BlockEntityTickReply,
    BlockEntityTicksEvent, BlockEntityUpdateTagEvent, BlockPart, ClientHost, Compound, Direction, Hand, Identifier,
    InteractionResult, ItemResource, ItemStack, ResourceHandler, Tag, Transaction, UseItemOnEvent, ITEMS,
};

pub const DEPLOYER: &str = "create:deployer";
pub const POLE: &str = "create:block/deployer/pole";
pub const HAND_POINTING: &str = "create:block/deployer/hand_pointing";
pub const HAND_PUNCHING: &str = "create:block/deployer/hand_punching";
pub const HAND_HOLDING: &str = "create:block/deployer/hand_holding";

/// Сохраняемое (предмет в руке, лишнее, режим, фильтр).
const SAVE_KEY: &str = "PbDeployer";
/// Что видят клиенты (фаза, таймер, вылет руки, предмет, фильтр).
const SHOW_KEY: &str = "PbDeployerShow";
/// Фейковый игрок активаторов (UUID активатора Create без владельца).
const FAKE: u128 = 0x9e2f_aded_cafe_4ec2_c314_dad1_29ae_971d;

const WAITING: u8 = 0;
const EXPANDING: u8 = 1;
const RETRACTING: u8 = 2;

/// `getTimerSpeed`.
pub fn timer_speed(speed: f64) -> i32 {
    if speed == 0.0 {
        return 0;
    }
    (speed * 2.0).abs().clamp(8.0, 512.0) as i32
}

#[derive(Clone, Default)]
struct Dep {
    loaded: bool,
    held: Option<ItemStack>,
    overflow: Vec<ItemStack>,
    punch: bool,
    filter: Option<ItemStack>,
    phase: u8,
    timer: i32,
    reach: f32,
    fist: bool,
    /// Ломаемый блок и накопленный прогресс.
    progress: Option<(IVec3, f32)>,
    /// Рука только что дошла до конца: ремень/депо под ней применяют рецепт.
    hit: bool,
    save: bool,
    sync: bool,
    seq: i32,
    /// На постройке: клетка, куда тянется рука, и счётчик остановки (`context.stall`).
    last_cell: Option<IVec3>,
    stall: Option<i32>,
    /// `DeployerFakePlayer.placedTracks`: последним действием поставлены рельсы.
    tracks: bool,
}

static DEPS: LazyLock<Mutex<HashMap<(String, IVec3), Dep>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

fn take(dim: &str, p: IVec3) -> Dep {
    DEPS.lock().unwrap_or_else(|e| e.into_inner()).remove(&(dim.to_owned(), p)).unwrap_or_default()
}

fn put(dim: &str, p: IVec3, d: Dep) {
    DEPS.lock().unwrap_or_else(|e| e.into_inner()).insert((dim.to_owned(), p), d);
}

fn with_dep<R>(dim: &str, p: IVec3, f: impl FnOnce(&mut Dep) -> R) -> Option<R> {
    let mut g = DEPS.lock().unwrap_or_else(|e| e.into_inner());
    g.get_mut(&(dim.to_owned(), p)).map(f)
}

pub(crate) fn clear_server() {
    DEPS.lock().unwrap_or_else(|e| e.into_inner()).clear();
    STALL.lock().unwrap_or_else(|e| e.into_inner()).clear();
}

fn state_at(host: &dyn Host, level: LevelRef, p: IVec3) -> String {
    level.block_state(host, p.to_array()).and_then(|b| host.block_state_string(b)).unwrap_or_default()
}

fn facing_vec(state: &str) -> Option<IVec3> {
    kinetics::prop(state, "facing").and_then(kinetics::facing_axis).map(|(a, s)| kinetics::unit(a) * s)
}

/// Где по длине активатора клик (0 — зад, 1 — рука).
fn along_of(state: &str, pos: IVec3, point: [f64; 3]) -> Option<f64> {
    let f = facing_vec(state)?;
    Some((DVec3::from_array(point) - pos.as_dvec3() - 0.5).dot(f.as_dvec3()) + 0.5)
}

/// Клик по руке активатора с предметом — обмен, клик забирает сервер. Общее правило сервера и
/// клиента (`clicks::client_takes_click`).
pub(crate) fn hand_hit(state: &str, pos: IVec3, point: [f64; 3]) -> bool {
    kinetics::block_of(state) == DEPLOYER && along_of(state, pos, point).is_some_and(|a| a >= 0.75)
}

fn id_of(host: &dyn Host, s: &ItemStack) -> String {
    s.item().id(host)
}

/// `FilteringBehaviour.test` (`FilterItemStack.test`: списки и атрибуты фильтров).
fn passes(host: &dyn ServerHost, level: LevelRef, filter: &Option<ItemStack>, s: &ItemStack) -> bool {
    crate::filters::test(host, level, filter.as_ref(), s)
}

fn look_angles(d: DVec3) -> (f32, f32) {
    let d = d.normalize_or_zero();
    let pitch = (-d.y).clamp(-1.0, 1.0).asin().to_degrees();
    let yaw = (-d.x).atan2(d.z).to_degrees();
    (yaw as f32, pitch as f32)
}

fn is_belt_or_depot(host: &dyn Host, level: LevelRef, p: IVec3) -> bool {
    let b = state_at(host, level, p);
    let b = kinetics::block_of(&b);
    b == "create:belt" || b == crate::logistics::DEPOT
}

/// Устойчивый отрицательный номер «ломающего» для трещин (`destroyBlockProgress`).
fn breaker_id(p: IVec3) -> i32 {
    -(((p.x.wrapping_mul(73_856_093)) ^ (p.y.wrapping_mul(19_349_663)) ^ (p.z.wrapping_mul(83_492_791))).abs() % 1_000_000 + 1000)
}

// ───────────────────────── сохранение ─────────────────────────

fn load(host: &dyn Host, nbt: &Compound, d: &mut Dep) {
    d.loaded = true;
    let Some(Tag::Compound(c)) = nbt.get(&SAVE_KEY.into()) else { return };
    d.held = match c.get(&"Held".into()) {
        Some(Tag::Compound(s)) => ItemStack::from_nbt(host, s),
        _ => None,
    };
    d.overflow = match c.get(&"Overflow".into()) {
        Some(Tag::List(l)) => l
            .iter()
            .filter_map(|t| match t {
                Tag::Compound(s) => ItemStack::from_nbt(host, s),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    };
    d.punch = matches!(c.get(&"Mode".into()), Some(Tag::Int(1)));
    d.filter = if c.get(&"FilterItem".into()).is_some() {
        crate::filters::slot_load(host, c, "FilterItem")
    } else {
        match c.get(&"Filter".into()) {
            Some(Tag::String(s)) if !s.to_string_lossy().is_empty() => Identifier::parse(&s.to_string_lossy()).ok().and_then(|i| host.item_key(&i)).and_then(|k| ItemStack::new(k, 1)),
            _ => None,
        }
    };
}

fn save(host: &dyn Host, d: &Dep) -> Compound {
    let mut c = Compound::new();
    if let Some(s) = d.held.as_ref().and_then(|s| s.to_nbt(host)) {
        c.insert("Held".into(), Tag::Compound(s));
    }
    c.insert("Overflow".into(), Tag::List(d.overflow.iter().filter_map(|s| s.to_nbt(host)).map(Tag::Compound).collect()));
    c.insert("Mode".into(), Tag::Int(d.punch as i32));
    c.insert("Filter".into(), Tag::String(d.filter.as_ref().map(|f| id_of(host, f)).unwrap_or_default().as_str().into()));
    crate::filters::slot_save(host, &mut c, "FilterItem", d.filter.as_ref());
    c
}

fn show(host: &dyn Host, d: &Dep) -> Compound {
    let mut c = Compound::new();
    c.insert("Phase".into(), Tag::Int(d.phase as i32));
    c.insert("Timer".into(), Tag::Int(d.timer));
    c.insert("Reach".into(), Tag::Float(d.reach.to_bits()));
    c.insert("Fist".into(), Tag::Int(d.fist as i32));
    c.insert("Mode".into(), Tag::Int(d.punch as i32));
    c.insert("Seq".into(), Tag::Int(d.seq));
    if let Some(s) = &d.held {
        c.insert("Held".into(), Tag::String(id_of(host, s).as_str().into()));
        c.insert("HeldCount".into(), Tag::Int(s.count() as i32));
    }
    c.insert("Overflow".into(), Tag::Int(!d.overflow.is_empty() as i32));
    if let Some(f) = &d.filter {
        c.insert("Filter".into(), Tag::String(id_of(host, f).as_str().into()));
    }
    c
}

/// Сведения для очков.
pub(crate) struct Info {
    pub punch: bool,
    pub held: Option<(String, i32)>,
    pub overflow: bool,
}

pub(crate) fn client_info(nbt: &Compound) -> Info {
    let show = nbt.get(&SHOW_KEY.into());
    let int = |k: &str| match show.and_then(|c| c.get(k)) {
        Some(Tag::Int(n)) => *n,
        _ => 0,
    };
    let held = match show.and_then(|c| c.get("Held")) {
        Some(Tag::String(s)) => Some((s.to_string_lossy(), int("HeldCount").max(1))),
        _ => None,
    };
    Info { punch: int("Mode") != 0, held, overflow: int("Overflow") != 0 }
}

// ───────────────────────── рецепты ─────────────────────────

/// A matching application does not roll outcomes. The transport may query
/// eligibility on several ticks without actually consuming either stack.
enum Application {
    Direct(ItemStack),
    Sequence(crate::materials::assembly::Stage),
    Processing(crate::processing::Rec, bool),
}

impl Application {
    fn keeps_held(&self) -> bool {
        matches!(self, Self::Processing(_, true))
    }

    fn apply(self, host: &dyn Host) -> Option<Vec<ItemStack>> {
        match self {
            Self::Direct(output) => Some(vec![output]),
            Self::Sequence(stage) => {
                Some(vec![crate::materials::assembly::apply_deploy(host, stage)?])
            }
            Self::Processing(recipe, _) => Some(crate::processing::roll(&recipe)),
        }
    }
}

/// `DeployerBlockEntity.getRecipe`: sandpaper first, then the priority-100
/// sequence resolver, then priority-50 deploying and item application.
fn recipe(host: &dyn ServerHost, input: &ItemStack, held: &ItemStack) -> Option<Application> {
    if crate::sandpaper::is_sandpaper(held.item().id(host).as_str())
        && let Some(out) = crate::sandpaper::polish_result_automated(host, input)
    {
        return Some(Application::Direct(out));
    }
    if let Some(stage) = crate::materials::assembly::deploy(host, input, held) {
        return Some(Application::Sequence(stage));
    }
    for kind in ["create:deploying", "create:item_application"] {
        for r in host.recipes_of_type(kind).iter() {
            if r.id.ends_with("_manual_only") {
                continue;
            }
            let j = &r.json;
            let Some(ings) = j.get("ingredients").and_then(|v| v.as_array()) else {
                continue;
            };
            if ings.len() < 2 {
                continue;
            }
            let ok = |i: usize, s: &ItemStack| {
                host.recipe_ingredient(&ings[i].to_string())
                    .ok()
                    .flatten()
                    .is_some_and(|ing| ing.test(host, s))
            };
            if !ok(0, input) || !ok(1, held) {
                continue;
            }
            // Resolve every result before changing the input. An invalid
            // result does not cause the Deployer to eat the input.
            let Some(results) = j.get("results").and_then(|v| v.as_array()) else {
                continue;
            };
            let Some(out) = results
                .iter()
                .map(|res| {
                    let chance = res.get("chance").and_then(|c| c.as_f64()).unwrap_or(1.0);
                    if !(0.0..=1.0).contains(&chance) {
                        return None;
                    }
                    Some((
                        host.recipe_result(&res.to_string()).ok().flatten()?,
                        chance as f32,
                    ))
                })
                .collect::<Option<Vec<_>>>()
            else {
                continue;
            };
            if results.is_empty() {
                continue;
            }
            let recipe = crate::processing::Rec {
                ings: Vec::new(),
                out,
                time: 0,
                heat: 0,
                fluids: Vec::new(),
                fluid_out: Vec::new(),
            };
            let keep = j
                .get("keep_held_item")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            return Some(Application::Processing(recipe, keep));
        }
    }
    strip(host, input, held).map(Application::Direct)
}

/// Топор по бревну на ленте/депо: обтёсанный вариант (`stripped_*`), как у игрока топором.
fn strip(host: &dyn ServerHost, input: &ItemStack, held: &ItemStack) -> Option<ItemStack> {
    let tool = held.item().id(host);
    if !tool.ends_with("_axe") {
        return None;
    }
    let id = input.item().id(host);
    let (ns, name) = id.split_once(':')?;
    if name.starts_with("stripped_") || host.item_block(input.item()).is_none() {
        return None;
    }
    let target = mod_api::Identifier::parse(&format!("{ns}:stripped_{name}")).ok()?;
    ItemStack::new(host.item_key(&target)?, 1)
}

/// Израсходовать инструмент в руке (`BeltDeployerCallbacks.activate`): прочность или штука.
fn use_up(host: &dyn ServerHost, held: ItemStack) -> Option<ItemStack> {
    let max = host.max_damage(held.item()).unwrap_or(0);
    if max > 0 {
        let mut h = held;
        let dmg = h.damage() + 1;
        if dmg >= max {
            return None;
        }
        h.set_damage(dmg);
        return Some(h);
    }
    held.shrink(1)
}

// ───────────────────────── действие (DeployerHandler) ─────────────────────────

/// `DeployerHandler.shouldActivate`.
fn should_activate(host: &dyn Host, level: LevelRef, held: Option<&ItemStack>, target: IVec3, f: Option<IVec3>) -> bool {
    let Some(held) = held else { return true };
    let t = state_at(host, level, target);
    let tb = kinetics::block_of(&t);
    if host.item_block(held.item()).map(|b| b.id(host)).is_some_and(|b| b == tb) {
        return false;
    }
    let id = id_of(host, held);
    if (id == "minecraft:water_bucket" && tb == "minecraft:water") || (id == "minecraft:lava_bucket" && tb == "minecraft:lava") {
        return false;
    }
    if f == Some(IVec3::NEG_Y) && is_belt_or_depot(host, level, target) {
        return false;
    }
    true
}

/// Одно действие руки: `center` — центр активатора в мире, `ext` — куда смотрит, `clicked` —
/// клетка перед рукой. Меняет предмет в руке и прогресс ломания; что ещё досталось — в ответ.
/// `IBaseRailBlockExtension` (любые рельсы вагонеток) или `ITrackBlock`.
fn is_track(host: &dyn Host, s: &ItemStack) -> bool {
    s.item().id(host) == crate::railway::ID
        || host.item_block(s.item()).is_some_and(|b| host.block_in_tag(b, "minecraft:rails") == Some(true))
}
fn handle(host: &mut dyn ServerHost, level: LevelRef, d: &mut Dep, center: DVec3, ext: DVec3, clicked: IVec3, crack_id: i32) -> Vec<ItemStack> {
    let mut extra = Vec::new();
    d.tracks = false;
    // Глаз — в клетке активатора: тело фейкового игрока (1.8 в высоту, глаз на 1.62) не должно
    // занимать клетку перед рукой, иначе блок «загорожен» и не ставится. Рукой вниз — чуть
    // выше центра, чтобы ноги не свисали в целевую клетку.
    let mut eye = center + ext * 0.25;
    if ext.y < -0.5 {
        // Ноги (глаз − 1.62) — над верхом целевой клетки.
        eye.y = eye.y.max(clicked.y as f64 + 1.0 + 1.62 + 0.02);
    }
    let (yaw, pitch) = look_angles(ext);
    let Some(fake) = host.fake_player(level, FAKE, "Deployer") else { return extra };
    // Для действий «в воздух» (ведро, лук) луч идёт от глаза — тот должен быть перед рукой.
    let far = center + ext * (1.5 + 1.0 / 64.0);
    let run_from = |host: &mut dyn ServerHost, d: &mut Dep, action: mod_api::PlayerAction, extra: &mut Vec<ItemStack>, eye: DVec3| -> Option<mod_api::backend::ActionOutcome> {
        let setup = mod_api::PlayerActionSetup::new(d.held.clone(), arr(eye), yaw, pitch, false);
        let r = fake.perform_action_scoped(host, action, setup).ok()?;
        d.held = r.held;
        extra.extend(r.other);
        Some(r.outcome)
    };
    let run = |host: &mut dyn ServerHost, d: &mut Dep, action: mod_api::PlayerAction, extra: &mut Vec<ItemStack>| run_from(host, d, action, extra, eye);
    // Существа в клетке перед рукой: одно наугад.
    let lo = clicked.as_dvec3();
    let mobs: Vec<mod_api::EntityRef> = level
        .entities_in(&*host, arr(lo), arr(lo + 1.0))
        .unwrap_or_default()
        .into_iter()
        .filter(|e| host.living(*e).is_some())
        .collect();
    if !mobs.is_empty() {
        let target = mobs[((fx::rand() * mobs.len() as f64) as usize).min(mobs.len() - 1)];
        if d.punch {
            let _ = run(host, d, mod_api::PlayerAction::Attack { target }, &mut extra);
            return extra;
        }
        let location = target.position(&*host).unwrap_or(arr(lo + 0.5));
        let out = run(host, d, mod_api::PlayerAction::InteractOn { hand: Hand::Main, target, location }, &mut extra);
        if matches!(out, Some(mod_api::backend::ActionOutcome::Consumed)) {
            return extra;
        }
    }
    let face = -mech::nearest_dir(ext);
    if d.punch {
        let boxes = mech::cell_boxes(&*host, level, clicked).unwrap_or_default();
        if boxes.is_empty() {
            d.progress = None;
            return extra;
        }
        let Some(held) = d.held.clone() else { return extra };
        let Some(bs) = level.block_state(&*host, clicked.to_array()) else { return extra };
        let hard = host.block_states().destroy_speed(bs).unwrap_or(-1.0);
        if hard < 0.0 {
            d.progress = None;
            return extra;
        }
        let speed = level.block_break_speed(&*host, clicked.to_array(), Some(&held)).unwrap_or(1.0);
        let correct = !host.block_states().requires_correct_tool(bs).unwrap_or(false) || host.block_states().is_correct_tool_for_drops(bs, &held).unwrap_or(false);
        let per = if hard == 0.0 { 1.0 } else { speed / hard / if correct { 30.0 } else { 100.0 } };
        let before = d.progress.filter(|p| p.0 == clicked).map_or(0.0, |p| p.1);
        let prog = before + per * 16.0;
        if let Some(s) = host.block_states().sound(bs) {
            let _ = level.play_sound(host, &s.hit, arr(clicked.as_dvec3() + 0.5), mod_api::SoundSource::Neutral, 0.25, 1.0);
        }
        if prog >= 1.0 {
            let _ = run(host, d, mod_api::PlayerAction::BreakBlock { pos: clicked.to_array() }, &mut extra);
            // Добыча — в активатор (`tryHarvestBlock` кладёт её фейковому игроку).
            for ent in level.entities_in(&*host, arr(lo - 0.25), arr(lo + 1.25)).unwrap_or_default() {
                if let Some(item) = host.item_entity(ent)
                    && let Some(s) = item.stack(&*host)
                {
                    extra.push(s);
                    let _ = ent.discard(host);
                }
            }
            let _ = level.set_break_progress(host, crack_id, clicked.to_array(), -1);
            d.progress = None;
            return extra;
        }
        if (before * 10.0).floor() != (prog * 10.0).floor() {
            let _ = level.set_break_progress(host, crack_id, clicked.to_array(), (prog * 10.0) as i32);
        }
        d.progress = Some((clicked, prog));
        return extra;
    }
    let point = clicked.as_dvec3() + 0.5 + face.as_dvec3() * 0.5;
    // Луч не упёрся ни во что в клетке: Create кликает «внутрь» неё (`BlockHitResult(.., true)`).
    let inside = mech::cell_boxes(&*host, level, clicked).is_none_or(|b| b.is_empty());
    let action = mod_api::PlayerAction::UseOn { hand: Hand::Main, pos: clicked.to_array(), hit: mod_api::BlockHit::new(arr(point), face.to_array(), inside) };
    let held_before = d.held.as_ref().map(|h| (h.item().id(&*host), h.count()));
    let rail = d.held.as_ref().is_some_and(|s| is_track(&*host, s));
    let out = run(host, d, action, &mut extra);
    d.tracks = rail && matches!(out, Some(mod_api::backend::ActionOutcome::Consumed));
    if !matches!(out, Some(mod_api::backend::ActionOutcome::Consumed)) {
    eprintln!(
        "physblock deployer: use_on {clicked} face {face} inside {inside} eye {eye:.2} held {held_before:?} -> {out:?}, now {:?}",
        d.held.as_ref().map(|h| (h.item().id(&*host), h.count()))
    );
    }
    if matches!(out, Some(mod_api::backend::ActionOutcome::Passed)) && d.held.is_some() {
        let _ = run_from(host, d, mod_api::PlayerAction::UseItem { hand: Hand::Main }, &mut extra, far);
    }
    extra
}

/// `start`: вылет руки — до первой преграды в клетке перед ней.
fn start(host: &dyn Host, level: LevelRef, p: IVec3, f: IVec3, d: &mut Dep) {
    let (a, s) = kinetics::axis_sign(f);
    let boxes = mech::cell_boxes(host, level, p + f * 2).unwrap_or_default();
    let dist = boxes.iter().map(|b| if s > 0 { b[a] } else { 1.0 - b[a + 3] }).fold(1.0f64, f64::min);
    d.reach = 0.5 + dist.min(0.75) as f32;
    d.phase = EXPANDING;
    d.timer = 1000;
    d.hit = false;
    d.sync = true;
}

// ───────────────────────── тик ─────────────────────────

/// Постройки, стоящие, пока их активатор доламывает блок (`context.stall`).
static STALL: LazyLock<Mutex<HashSet<(String, u64)>>> = LazyLock::new(|| Mutex::new(HashSet::new()));

pub(crate) fn stalled(dim: &str, body: u64) -> bool {
    STALL.lock().unwrap_or_else(|e| e.into_inner()).contains(&(dim.to_owned(), body))
}

/// Тик активаторов измерения (после расчёта сетей): в мире — цикл руки, на телах — как
/// устройство постройки.
pub(crate) fn server_tick(
    host: &mut dyn ServerHost,
    world: &LevelWorld,
    dim: &str,
    level: LevelRef,
    nodes: &HashMap<IVec3, Node>,
    speeds: &HashMap<IVec3, f64>,
    on_body: &HashMap<IVec3, (u64, IVec3)>,
) {
    flush_effects(host, dim, level);
    let mut stall = HashSet::new();
    let mut list: Vec<(IVec3, Node)> = nodes.iter().filter(|(_, n)| matches!(n.kind, Kind::Deployer { .. })).map(|(p, n)| (*p, *n)).collect();
    list.sort_by_key(|x| (x.0.x, x.0.y, x.0.z));
    for (p, n) in list {
        let Kind::Deployer { facing } = n.kind else { continue };
        let Some((fa, fd)) = kinetics::facing_axis(kinetics::FACINGS[facing as usize]) else { continue };
        let f = kinetics::unit(fa) * fd;
        let contraption = on_body.get(&p).is_some_and(|(id, _)| world.subs.get(id).is_some_and(crate::transport::is_contraption));
        if !contraption && on_body.contains_key(&p) {
            // На физическом теле (не постройке Create) активатор — обычный блок в сетке тела:
            // работает от вращения и ставит/ломает блоки самого тела (его участок).
            world_tick(host, dim, level, p, f, speeds.get(&p).copied().unwrap_or(0.0));
        } else if let Some(&(id, local)) = on_body.get(&p) {
            if world.subs.get(&id).is_some_and(crate::cart::actors_paused) {
                continue;
            }
            if world.subs.get(&id).and_then(|s| s.plot).is_some_and(|base| !crate::controls::actor_enabled(dim, base + local, "create:deployer")) {
                continue;
            }
            if actor_tick(host, world, dim, level, p, f, id, local) {
                stall.insert((dim.to_owned(), id));
            }
        } else if !plot::in_area(p.x, p.z) {
            world_tick(host, dim, level, p, f, speeds.get(&p).copied().unwrap_or(0.0));
        }
    }
    let mut g = STALL.lock().unwrap_or_else(|e| e.into_inner());
    g.retain(|(d, _)| d != dim);
    g.extend(stall);
}

fn world_tick(host: &mut dyn ServerHost, dim: &str, level: LevelRef, p: IVec3, f: IVec3, speed: f64) {
    let mut d = take(dim, p);
    if !d.loaded {
        put(dim, p, d);
        return;
    }
    let ts = timer_speed(speed);
    if ts == 0 {
        put(dim, p, d);
        return;
    }
    if let Some((bp, _)) = d.progress
        && mech::cell_boxes(&*host, level, bp).is_none_or(|b| b.is_empty())
    {
        let _ = level.set_break_progress(host, breaker_id(p), bp.to_array(), -1);
        d.progress = None;
    }
    if d.timer > 0 {
        d.timer -= ts;
        put(dim, p, d);
        return;
    }
    let center = p.as_dvec3() + 0.5;
    match d.phase {
        EXPANDING => {
            if d.fist {
                trigger_fist(host, dim, level, p, f, &mut d);
            }
            let clicked = p + f * 2;
            // Над ремнём/депо рука не действует: там рецепт (`BeltDeployerCallbacks`).
            if !(f == IVec3::NEG_Y && is_belt_or_depot(&*host, level, clicked)) {
                let before = d.held.clone();
                let extra = handle(host, level, &mut d, center, f.as_dvec3(), clicked, breaker_id(p));
                // Original DeployerBlockEntity.activate awards after the real world
                // handler, even if its target did not produce a drop or block change.
                use crate::advancements::{Builtin, machine_event};
                machine_event(host, level, p.to_array(), Builtin::Deployer);
                d.overflow.extend(extra);
                if d.held != before || !d.overflow.is_empty() {
                    d.save = true;
                }
            }
            // Чужое в руке (не по фильтру) — в лишнее.
            if let Some(h) = d.held.clone()
                && !passes(&*host, level, &d.filter, &h)
            {
                d.overflow.push(h);
                d.held = None;
                d.save = true;
            }
            d.phase = RETRACTING;
            d.timer = 1000;
            d.hit = true;
            d.sync = true;
        }
        RETRACTING => {
            d.phase = WAITING;
            d.timer = 500;
            d.hit = false;
            d.sync = true;
        }
        _ => {
            let target = p + f * 2;
            if !d.overflow.is_empty() {
                d.timer = ts * 10;
            } else if !d.punch && !should_activate(&*host, level, d.held.as_ref(), target, Some(f)) {
                d.timer = ts * 10;
            } else if d.punch && !d.fist && start_fist(host, dim, level, p, f, &mut d) {
            } else if level.has_neighbor_signal(&*host, p.to_array()) {
            } else {
                start(&*host, level, p, f, &mut d);
            }
        }
    }
    put(dim, p, d);
}

/// `startFistBump`: бьющий активатор напротив (2–4 клетки) — оба тянутся друг к другу.
fn start_fist(host: &mut dyn ServerHost, dim: &str, level: LevelRef, p: IVec3, f: IVec3, d: &mut Dep) -> bool {
    for i in 2..=4 {
        let q = p + f * i;
        if !level.is_loaded(&*host, q.to_array()) {
            return false;
        }
        let s = state_at(&*host, level, q);
        if kinetics::block_of(&s) != DEPLOYER {
            continue;
        }
        if facing_vec(&s) != Some(-f) || mech::speed_at(dim, q) == 0.0 {
            return false;
        }
        let ok = with_dep(dim, q, |o| {
            if !o.loaded || !o.punch {
                return false;
            }
            o.fist = true;
            o.reach = (i - 2) as f32 * 0.5;
            o.timer = 1000;
            o.phase = EXPANDING;
            o.sync = true;
            true
        })
        .unwrap_or(false);
        if ok {
            d.fist = true;
            d.reach = (i - 2) as f32 * 0.5;
            d.timer = 1000;
            d.phase = EXPANDING;
            d.sync = true;
        }
        return ok;
    }
    false
}

/// `triggerFistBump`: оба дотянулись — стук и назад.
fn trigger_fist(host: &mut dyn ServerHost, dim: &str, level: LevelRef, p: IVec3, f: IVec3, d: &mut Dep) {
    for i in 2..=4 {
        let q = p + f * i;
        if !level.is_loaded(&*host, q.to_array()) {
            return;
        }
        let state = state_at(&*host, level, q);
        if kinetics::block_of(&state) != DEPLOYER {
            continue;
        }
        if facing_vec(&state) != Some(-f) {
            return;
        }
        let hit = with_dep(dim, q, |o| {
            if !(o.fist && o.phase == EXPANDING && o.timer <= 0) {
                return false;
            }
            o.fist = false;
            o.phase = RETRACTING;
            o.timer = 1000;
            o.sync = true;
            true
        })
        .unwrap_or(false);
        if hit {
            d.fist = false;
            let mid = (p.as_dvec3() + q.as_dvec3()) * 0.5 + 0.5;
            let _ = level.play_sound(host, "minecraft:entity.player.attack.nodamage", arr(mid), mod_api::SoundSource::Blocks, 0.75, 0.75);
            use crate::advancements::{Builtin, machine_event};
            machine_event(host, level, p.to_array(), Builtin::FistBump);
        }
        // Upstream selects the first deployer, not whoever lies beyond it.
        return;
    }
}

/// На постройке (`DeployerMovementBehaviour`): рука тянется в клетку в двух блоках впереди;
/// новая клетка — действие с предметом из хранилищ постройки. Истина — постройка стоит.
#[allow(clippy::too_many_arguments)]
fn actor_tick(host: &mut dyn ServerHost, world: &LevelWorld, dim: &str, level: LevelRef, p: IVec3, f: IVec3, id: u64, local: IVec3) -> bool {
    let mut d = take(dim, p);
    if !d.loaded {
        if fx::rand() < 0.01 {
            eprintln!("physblock deployer: body {id} at {p}: not loaded");
        }
        put(dim, p, d);
        return false;
    }
    let Some(pose) = world.scene.pose(id) else {
        put(dim, p, d);
        return false;
    };
    let ext = (pose.rotation * f.as_dvec3()).normalize();
    let center = pose.to_world(local.as_dvec3() + 0.5);
    let cells = crate::transport::storage_cells(&*host, world, id);
    let carts=crate::cart::cargo_bearers(host,level,dim,world,id);
    let crack = breaker_id(p);
    // Ломает: каждые 20 тиков — новый удар по тому же блоку.
    if let Some(n) = d.stall {
        if n < 20 {
            d.stall = Some(n + 1);
        } else {
            let at = d.progress.map(|x| x.0);
            match at {
                Some(cell) => {
                    let extra = handle(host, level, &mut d, center, ext, cell, crack);
                    crate::transport::store_with_carts(host, level, &cells,&carts, center, extra);
                    d.save = true;
                    d.stall = d.progress.is_some().then_some(0);
                }
                None => d.stall = None,
            }
        }
        let st = d.stall.is_some();
        put(dim, p, d);
        return st;
    }
    let target = (center + ext * 2.0).floor().as_ivec3();
    if d.last_cell == Some(target) {
        put(dim, p, d);
        return false;
    }
    d.last_cell = Some(target);
    // Пустая рука — взять из хранилищ одну штуку по фильтру.
    if d.held.is_none() {
        let filter = d.filter.clone();
        for c in &cells {
            if let Some(s) = crate::transport::extract_at(host, level, *c, None, 1, &|h, s| passes(h, level, &filter, s)) {
                d.held = Some(s);
                d.save = true;
                break;
            }
        }
    }
    if d.held.is_none() {
        let filter=d.filter.clone();
        if let Some(item)=crate::transport::extract_cart_item(host,level,&carts,false,
            &|h,s|passes(h,level,&filter,s))
        {
            d.held=Some(item);
            d.save=true;
        }
    }
    if !d.punch && !should_activate(&*host, level, d.held.as_ref(), target, None) {
        eprintln!("physblock deployer: skip {target}: should_activate false (held {:?})", d.held.as_ref().map(|h| h.item().id(&*host)));
        put(dim, p, d);
        return false;
    }
    let before = d.held.clone();
    let mut extra = handle(host, level, &mut d, center, ext, target, crack);
    // `checkForTrackPlacementAdvancement`: только на вагонетке или поезде.
    if d.tracks
        && world.subs.get(&id).is_some_and(|s| s.cart.is_some() || s.train.is_some())
        && let Some(owner) = host.block_entity(level, p.to_array()).and_then(|b| b.data(&*host)).and_then(|n| crate::advancements::owner_uuid(&n))
        && let Some(player) = host.player(owner)
    {
        crate::advancements::award(host, player, crate::advancements::Builtin::SelfDeploying);
    }
    if let Some(h) = d.held.clone()
        && !passes(&*host, level, &d.filter, &h)
    {
        extra.push(h);
        d.held = None;
    }
    if d.held != before || !extra.is_empty() {
        d.save = true;
    }
    // Лишнее — в хранилища постройки (`tryDisposeOfExcess`).
    crate::transport::store_with_carts(host, level, &cells,&carts, center, extra);
    d.stall = d.progress.is_some().then_some(0);
    let st = d.stall.is_some();
    put(dim, p, d);
    st
}

// ───────────────────────── ремень и депо ─────────────────────────

/// Звуки и частицы рецептов под активаторами (ремень обрабатывается без изменяемого хоста):
/// измерение, точка, предмет, инструмент сломан.
static EFFECTS: Mutex<Vec<(String, DVec3, ItemStack, bool)>> = Mutex::new(Vec::new());

fn flush_effects(host: &mut dyn ServerHost, dim: &str, level: LevelRef) {
    let mine: Vec<_> = {
        let mut g = EFFECTS.lock().unwrap_or_else(|e| e.into_inner());
        let (mine, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut *g).into_iter().partition(|x| x.0 == dim);
        *g = rest;
        mine
    };
    for (_, at, stack, broke) in mine {
        if broke {
            let _ = level.play_sound(host, "minecraft:entity.item.break", arr(at), mod_api::SoundSource::Blocks, 0.25, 1.0);
        }
        let _ = level.play_sound(host, "minecraft:entity.item.pickup", arr(at), mod_api::SoundSource::Blocks, 0.25, 0.75);
        fx::item_burst(host, level, at, &stack);
    }
}

/// Что активатор над ремнём или депо делает с предметом под собой.
pub(crate) enum Below {
    Pass,
    Hold,
    /// Выход рецепта и остаток стопки.
    Convert(Vec<ItemStack>, Option<ItemStack>),
}

/// Активатор над клеткой `under` (в двух блоках, рукой вниз).
pub(crate) fn above(host: &dyn Host, level: LevelRef, under: IVec3) -> Option<IVec3> {
    let p = under + IVec3::Y * 2;
    let s = state_at(host, level, p);
    (kinetics::block_of(&s) == DEPLOYER && facing_vec(&s) == Some(IVec3::NEG_Y)).then_some(p)
}

/// `BeltDeployerCallbacks.onItemReceived` (`locked` = ложь) и `whenItemHeld` (истина).
pub(crate) fn below(host: &dyn ServerHost, dim: &str, level: LevelRef, p: IVec3, stack: &ItemStack, locked: bool) -> Below {
    let speed = mech::speed_at(dim, p);
    let Some(mut d) = with_dep(dim, p, |d| d.clone()) else { return Below::Pass };
    if speed == 0.0 {
        return Below::Pass;
    }
    if !locked {
        if d.punch {
            return Below::Pass;
        }
        if d.phase != WAITING {
            return Below::Hold;
        }
        if level.has_neighbor_signal(&*host, p.to_array()) {
            return Below::Pass;
        }
        let Some(held) = d.held.clone() else { return Below::Hold };
        if recipe(host, stack, &held).is_none() {
            return Below::Pass;
        }
        start(&*host, level, p, IVec3::NEG_Y, &mut d);
        let _ = with_dep(dim, p, |x| *x = d);
        return Below::Hold;
    }
    let Some(held) = d.held.clone() else { return Below::Hold };
    let Some(application) = recipe(host, stack, &held) else { return Below::Pass };
    if d.phase == RETRACTING && d.hit {
        let new_held = if application.keeps_held() { Some(held.clone()) } else { use_up(host, held.clone()) };
        let rest = stack.clone().shrink(1);
        let broke = new_held.is_none();
        let Some(out) = with_dep(dim, p, |x| {
            if !x.hit || x.phase != RETRACTING || x.held.as_ref() != Some(&held) {
                return None;
            }
            let out = application.apply(host)?;
            x.held = new_held;
            x.hit = false;
            x.save = true;
            x.sync = true;
            Some(out)
        }).flatten() else {
            return Below::Hold;
        };
        let at = p.as_dvec3() + DVec3::new(0.5, -1.0, 0.5);
        EFFECTS.lock().unwrap_or_else(|e| e.into_inner()).push((dim.to_owned(), at, stack.clone(), broke));
        // Below::Convert is the real belt/depot transition; lookups above are
        // previews only. Upstream checks the first output, or the surviving
        // original stack when all chance outputs miss.
        use crate::advancements::{Builtin, machine_event};
        machine_event(host, level, p.to_array(), Builtin::Deployer);
        if let Some(event) = out.first().or(rest.as_ref()).and_then(|stack| casing_event(&stack.item().id(host))) {
            machine_event(host, level, p.to_array(), event);
        }
        return Below::Convert(out, rest);
    }
    if d.phase == WAITING {
        if level.has_neighbor_signal(&*host, p.to_array()) {
            return Below::Pass;
        }
        start(&*host, level, p, IVec3::NEG_Y, &mut d);
        let _ = with_dep(dim, p, |x| *x = d);
    }
    Below::Hold
}

fn casing_event(id: &str) -> Option<crate::advancements::Builtin> {
    use crate::advancements::Builtin;
    match id {
        "create:andesite_casing" => Some(Builtin::AndesiteCasing),
        "create:brass_casing" => Some(Builtin::BrassCasing),
        "create:copper_casing" => Some(Builtin::CopperCasing),
        "create:railway_casing" => Some(Builtin::TrainCasing),
        _ => None,
    }
}

// ───────────────────────── хранилище (воронки, шлюзы) ─────────────────────────

/// Журнал отката хранилища (`txundo`): сверить, затем снять содержимое до изменения.
fn tx_settle(host: &mut dyn ServerHost, dim: &str, pos: IVec3) {
    crate::txundo::settle(host, dim, pos.to_array());
}

fn tx_record(host: &mut dyn ServerHost, dim: &str, pos: IVec3) {
    tx_settle(host, dim, pos);
    let d = dim.to_owned();
    crate::txundo::record(host, dim, pos.to_array(), || {
        let old: Dep = with_dep(&d, pos, |x| x.clone())?;
        Some(move || {
            with_dep(&d, pos, |x| {
                *x = old;
                x.save = true;
                x.sync = true;
            });
        })
    });
}

/// `DeployerItemHandler`: слоты лишнего (только забрать) и рука (положить по фильтру; по
/// фильтру лежащее не отдаётся).
struct Items {
    dim: String,
    pos: IVec3,
}

impl Items {
    fn get(&self) -> Option<Dep> {
        with_dep(&self.dim, self.pos, |d| d.clone())
    }
}

impl ResourceHandler<ItemResource> for Items {
    fn size(&self, host: &mut dyn ServerHost) -> usize {
        tx_settle(host, &self.dim, self.pos);
        self.get().map_or(1, |d| d.overflow.len() + 1)
    }
    fn resource(&self, host: &mut dyn ServerHost, index: usize) -> Option<ItemResource> {
        tx_settle(host, &self.dim, self.pos);
        let d = self.get()?;
        let s = if index < d.overflow.len() { Some(d.overflow[index].clone()) } else { d.held.clone() };
        s.map(|s| ItemResource::of(&s))
    }
    fn amount(&self, host: &mut dyn ServerHost, index: usize) -> u32 {
        tx_settle(host, &self.dim, self.pos);
        let Some(d) = self.get() else { return 0 };
        if index < d.overflow.len() { d.overflow[index].count() } else { d.held.as_ref().map_or(0, |s| s.count()) }
    }
    fn capacity(&self, host: &mut dyn ServerHost, _index: usize, resource: &ItemResource) -> u32 {
        host.max_stack_size(resource.item()).unwrap_or(64)
    }
    fn insert(&self, host: &mut dyn ServerHost, _tx: &Transaction, index: usize, resource: &ItemResource, amount: u32) -> u32 {
        tx_record(host, &self.dim, self.pos);
        let Some(d) = self.get() else { return 0 };
        let Some(level) = level_of(&*host, &self.dim) else { return 0 };
        if index != d.overflow.len() || !passes(&*host, level, &d.filter, resource.as_stack()) {
            return 0;
        }
        let max = host.max_stack_size(resource.item()).unwrap_or(64);
        let have = match &d.held {
            None => 0,
            Some(h) if h.item() == resource.item() && ItemResource::of(h) == *resource => h.count(),
            Some(_) => return 0,
        };
        let n = amount.min(max.saturating_sub(have));
        if n == 0 {
            return 0;
        }
        let mut s = resource.as_stack().clone();
        if s.set_count(have + n).is_err() {
            return 0;
        }
        let _ = with_dep(&self.dim, self.pos, |x| {
            x.held = Some(s);
            x.save = true;
            x.sync = true;
        });
        n
    }
    fn extract(&self, host: &mut dyn ServerHost, _tx: &Transaction, index: usize, resource: &ItemResource, amount: u32) -> u32 {
        tx_record(host, &self.dim, self.pos);
        let Some(d) = self.get() else { return 0 };
        let filtered = d.filter.is_some();
        let hold = host as &dyn Host;
        let _ = hold;
        with_dep(&self.dim, self.pos, |x| {
            let slot = if index < x.overflow.len() {
                &mut x.overflow[index]
            } else {
                if filtered {
                    return 0;
                }
                match x.held.as_mut() {
                    Some(h) => h,
                    None => return 0,
                }
            };
            if ItemResource::of(slot) != *resource {
                return 0;
            }
            let n = amount.min(slot.count());
            let left = slot.count() - n;
            if left == 0 {
                if index < x.overflow.len() {
                    x.overflow.remove(index);
                } else {
                    x.held = None;
                }
            } else {
                let _ = slot.set_count(left);
            }
            x.save = true;
            x.sync = true;
            n
        })
        .unwrap_or(0)
    }
}

// ───────────────────────── блок и блок-сущность ─────────────────────────

struct Deployer;

#[mod_api::horizon_part]
impl BlockEntityPart for Deployer {
    fn block_entity_ticks(&self, _host: &dyn Host, e: &mut BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut BlockEntityTickEvent<'_>) {
        *e.reply = BlockEntityTickReply::Unchanged;
        let dim = host.dimension().to_owned();
        let Some(level) = level_of(&*host, &dim) else { return };
        let pos = IVec3::from_array(e.pos);
        let s = state_at(&*host, level, pos);
        if kinetics::block_of(&s) != DEPLOYER {
            return;
        }
        tx_settle(host, &dim, pos);
        kinetics::record(&dim, pos, s);
        let mut d = take(&dim, pos);
        if !d.loaded {
            load(&*host, &e.entity.nbt, &mut d);
            d.sync = true;
        }
        if d.save {
            d.save = false;
            e.entity.nbt.insert(SAVE_KEY.into(), Tag::Compound(save(&*host, &d)));
            *e.reply = BlockEntityTickReply::Changed;
        }
        if d.sync {
            d.sync = false;
            d.seq = d.seq.wrapping_add(1);
            e.entity.nbt.insert(SHOW_KEY.into(), Tag::Compound(show(&*host, &d)));
            *e.reply = BlockEntityTickReply::Changed;
            host.block_entity_sync(e.pos);
        }
        put(&dim, pos, d);
    }

    fn block_entity_update_tag(&self, e: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let t = e.entity.nbt.get(&SHOW_KEY.into())?.clone();
        let mut c = Compound::new();
        c.insert(SHOW_KEY.into(), t);
        Some(c)
    }

    fn block_entity_render_bounding_box(&self, _host: &dyn ClientHost, e: &mut BlockEntityRenderBoundingBoxEvent<'_>) {
        *e.bounds = [-2.0, -2.0, -2.0, 3.0, 3.0, 3.0];
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut BlockEntitySubmitEvent<'_>) {
        #[cfg(feature = "jei")]
        if crate::jei_sequence_scene::submit(host, e) {
            return;
        }
        let Some(s) = host.block_state_string(e.state) else { return };
        let Some(node) = kinetics::parse(&s) else { return };
        let Kind::Deployer { facing } = node.kind else { return };
        let Some((fa, fd)) = kinetics::facing_axis(kinetics::FACINGS[facing as usize]) else { return };
        let f = kinetics::unit(fa) * fd;
        let pos = IVec3::from_array(e.pos);
        let preview = crate::ponder::deployer_offset(e.pos);
        // A preview BE never reads live kinetic state or the live animation
        // latch at these impersonal scene coordinates.
        let scene_angle = preview.and_then(|_| crate::ponder::kinetic_pose(e.pos).map(|(angle, _)| angle));
        let speed = if preview.is_some() { 0.0 } else { kinetics::world_speed(pos) };
        let c = match e.entity.nbt.get(&SHOW_KEY.into()) {
            Some(Tag::Compound(c)) => c.clone(),
            _ => Compound::new(),
        };
        let draw = &mut *e.draw;
        let in_scene = preview.is_some();
        let submit_part = |draw: &mut dyn mod_api::BlockEntityDrawContext, name: &str, turns: &[(usize, f32)]| {
            if in_scene {
                create::draw_scene_model(draw, name, turns);
            } else {
                create::draw_model(draw, name, turns, None);
            }
        };
        // Вал.
        let mut axis = [0.0f32; 3];
        axis[node.axis] = 1.0;
        crate::create::spin(draw, axis, [0.5; 3], speed * 0.3, kinetics::phase(Kind::Shaft, node.axis, pos) + scene_angle.unwrap_or(0.0));
        for sg in [1, -1] {
            submit_part(draw, "create:block/shaft_half", &kinetics::turn_steps(kinetics::facing_turns_south(node.axis, sg)));
        }
        draw.still();
        if let Some(offset) = preview {
            draw_arm(draw, f, fa, fd, node.reversed, HAND_POINTING, offset, submit_part);
            return;
        }
        let int = |k: &str| match c.get(&k.into()) {
            Some(Tag::Int(v)) => *v,
            _ => 0,
        };
        let text = |k: &str| match c.get(&k.into()) {
            Some(Tag::String(v)) => Some(v.to_string_lossy().to_string()),
            _ => None,
        };
        let reach = match c.get(&"Reach".into()) {
            Some(Tag::Float(b)) => f32::from_bits(*b),
            _ => 0.0,
        };
        let punch = int("Mode") == 1;
        let held = text("Held");
        let now = kinetics::clock(draw.partial());
        let start = since(pos, int("Seq"), now);
        let t = int("Timer") as f64 - timer_speed(speed as f64) as f64 * (now - start);
        let hand = if punch { HAND_PUNCHING } else if held.is_some() { HAND_HOLDING } else { HAND_POINTING };
        let off = crate::ponder::show::anim(e.pos, crate::ponder::script::Anim::Deployer).unwrap_or_else(|| hand_offset(int("Phase") as u8, t as f32, reach, int("Fist") != 0, hand));
        draw_arm(draw, f, fa, fd, node.reversed, hand, off, submit_part);
        // Предмет в руке.
        if let Some(id) = held
            && let Some(stack) = Identifier::parse(&id).ok().and_then(|i| host.item_key(&i)).and_then(|k| ItemStack::new(k, 1))
        {
            let at = DVec3::splat(0.5) + f.as_dvec3() * (off as f64 + 11.0 / 16.0 - if punch { 1.0 / 16.0 } else { 0.0 });
            draw.push();
            draw.translate([at.x as f32, at.y as f32, at.z as f32]);
            if fa == 1 {
                draw.rotate_about([1.0, 0.0, 0.0], 90.0, [0.0; 3]);
            } else if fa == 0 {
                draw.rotate_about([0.0, 1.0, 0.0], 90.0, [0.0; 3]);
            }
            let block = beltinv::item_is_3d(host, &id, stack.item());
            draw.scale([if punch { 0.75 } else if block { 0.75 - 1.0 / 64.0 } else { 0.5 }; 3]);
            draw.item(&stack, mod_api::ItemDisplayContext::Fixed, None, e.pos[0] ^ e.pos[2]);
            draw.pop();
        }
        // Фильтр — на двух боковых гранях (не по оси руки и не по оси вала).
        if let Some(id) = text("Filter")
            && let Some(stack) = Identifier::parse(&id).ok().and_then(|i| host.item_key(&i)).and_then(|k| ItemStack::new(k, 1))
            && crate::createui::filter_near(host, e.pos)
        {
            for side in filter_sides(fa, node.axis) {
                let at = DVec3::splat(0.5) + side.as_dvec3() * (0.5 + 0.5 / 16.0) - f.as_dvec3() * (2.0 / 16.0);
                draw.push();
                draw.translate([at.x as f32, at.y as f32, at.z as f32]);
                if side.x != 0 {
                    draw.rotate_about([0.0, 1.0, 0.0], 90.0, [0.0; 3]);
                } else if side.y != 0 {
                    draw.rotate_about([1.0, 0.0, 0.0], 90.0, [0.0; 3]);
                }
                draw.scale([0.25; 3]);
                draw.item(&stack, mod_api::ItemDisplayContext::Fixed, None, 0);
                draw.pop();
            }
        }
    }
}

/// Same original parts and pose path for the live and isolated scene arms.
fn draw_arm(
    draw: &mut dyn mod_api::BlockEntityDrawContext,
    facing: IVec3,
    axis: usize,
    sign: i32,
    along: bool,
    hand: &str,
    offset: f32,
    submit: impl Fn(&mut dyn mod_api::BlockEntityDrawContext, &str, &[(usize, f32)]),
) {
    let mut steps = kinetics::turn_steps(kinetics::facing_turns_south(axis, sign));
    draw.push();
    draw.translate((facing.as_vec3() * offset).to_array());
    submit(draw, hand, &steps);
    if pole_turned(along, axis) {
        steps.push((2, 90.0));
    }
    submit(draw, POLE, &steps);
    draw.pop();
}

#[cfg(test)]
#[test]
fn ponder_deployer_draws_real_arm_and_pole_with_the_same_source_translation() {
    #[derive(Default)]
    struct Pose {
        offset: [f32; 3],
        depth: i32,
    }
    impl mod_api::BlockEntityDrawContext for Pose {
        fn push(&mut self) {
            self.depth += 1;
        }
        fn translate(&mut self, by: [f32; 3]) {
            self.offset = by;
        }
        fn pop(&mut self) {
            self.depth -= 1;
        }
    }
    let mut pose = Pose::default();
    let assets = std::cell::RefCell::new(Vec::new());
    for (tick, distance) in [(287, 0.), (302, -0.5), (317, -1.), (348, 0.)] {
        let motion = crate::ponder_story::deployer_offset(
            &crate::ponder_story::DEPLOYER_REDSTONE, [3, 1, 3], tick,
        ).unwrap();
        assets.borrow_mut().clear();
        draw_arm(
            &mut pose, IVec3::NEG_X, 0, -1, false, HAND_POINTING, motion,
            |_, model, _| assets.borrow_mut().push(model.to_owned()),
        );
        assert_eq!(pose.offset, [distance, 0., 0.]);
        assert_eq!(pose.depth, 0);
        assert_eq!(*assets.borrow(), [HAND_POINTING, POLE]);
    }
}

/// Шток повёрнут на 90° вокруг своей оси (`DeployerRenderer.transform`: `alongFirst XOR Z`).
fn pole_turned(along: bool, facing_axis: usize) -> bool {
    along ^ (facing_axis == 2)
}

/// Грани с окошком фильтра (`DeployerFilterSlot`).
fn filter_sides(facing_axis: usize, shaft_axis: usize) -> Vec<IVec3> {
    let a = 3 - facing_axis - shaft_axis;
    if a > 2 || a == facing_axis || a == shaft_axis {
        return Vec::new();
    }
    vec![kinetics::unit(a), -kinetics::unit(a)]
}

/// `getHandOffset`: насколько выдвинута рука (в блоках).
fn hand_offset(phase: u8, timer: f32, reach: f32, fist: bool, hand: &str) -> f32 {
    let progress = match phase {
        EXPANDING => {
            let p = 1.0 - timer / 1000.0;
            if fist { p * p } else { p }
        }
        RETRACTING => timer / 1000.0,
        _ => 0.0,
    };
    let len = if hand == HAND_POINTING {
        0.0
    } else if hand == HAND_HOLDING {
        4.0 / 16.0
    } else {
        3.0 / 16.0
    };
    (progress.clamp(0.0, 1.0) * (reach + len)).min(21.0 / 16.0)
}

/// Клиент: с какого тика считать ход руки (по номеру отправки).
fn since(pos: IVec3, seq: i32, now: f64) -> f64 {
    static SEEN: LazyLock<Mutex<HashMap<IVec3, (i32, f64)>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
    let mut g = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if g.len() > 4096 {
        g.clear();
    }
    match g.get(&pos) {
        Some(&(s, t)) if s == seq => t,
        _ => {
            g.insert(pos, (seq, now));
            now
        }
    }
}

/// На теле (display-сущность): вал, шток и рука, выдвинутая по ходу постройки
/// (`DeployerRenderer.renderInContraption`: рука выходит, когда активатор проходит середину
/// клетки мира). `p` — центр активатора в мире.
pub(crate) fn body_parts(node: &Node, facing: u8, angle: f32, p: DVec3) -> Vec<kinetics::SpinPart> {
    let Some((fa, fd)) = kinetics::facing_axis(kinetics::FACINGS[facing as usize]) else { return Vec::new() };
    let fv = (kinetics::unit(fa) * fd).as_vec3();
    let d = (p - (p.floor() + 0.5)).length();
    let factor = (0.5 - d.clamp(0.0, 1.0)) as f32;
    let factor = factor.max(0.0);
    let t = kinetics::facing_turns_south(fa, fd);
    let mut parts: Vec<kinetics::SpinPart> = [1, -1].map(|sg| kinetics::spin_part("create:block/shaft_half", kinetics::facing_turns_south(node.axis, sg), node.axis, angle)).into();
    let mut hand = kinetics::spin_part(HAND_POINTING, t, 0, 0.0);
    hand.shift = (fv * factor).to_array();
    let mut pole = kinetics::spin_part(POLE, t, 0, 0.0);
    pole.shift = (fv * factor).to_array();
    if pole_turned(node.reversed, fa) {
        pole.local = Some((2, 90.0, [0.5; 3]));
    }
    parts.push(hand);
    parts.push(pole);
    parts
}

// ───────────────────────── клики ─────────────────────────

#[mod_api::horizon_part]
impl BlockPart for Deployer {
    /// `DeployerBlock.getStateForPlacement`: рукой от игрока (с Shift — к нему); вал — по
    /// соседним валам.
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<mod_api::BlockState>> {
        let c = &e.context;
        let pos = IVec3::new(c.pos.x, c.pos.y, c.pos.z);
        let look = mech::nearest_dir(mech::look_vec(c.yaw, c.pitch));
        let facing = if c.sneaking { look } else { -look };
        let mut hv = mech::look_vec(c.yaw, 0.0);
        hv.y = 0.0;
        let horizontal = mech::nearest_dir(hv);
        let shaft_toward = |d: IVec3| {
            level
                .block_state((pos + d).to_array())
                .and_then(|b| level.state_string(b))
                .and_then(|s| kinetics::parse(&s))
                .is_some_and(|n| kinetics::port(&n, -d))
        };
        let along = mech::axis_along_first_pub(facing, horizontal, &shaft_toward);
        let (a, s) = kinetics::axis_sign(facing);
        level.block_state_id(&format!("{DEPLOYER}[axis_along_first={along},facing={}]", mech::facing_name(a, s))).map(Some)
    }

    fn use_item_on(&self, host: &mut dyn ServerHost, e: &mut UseItemOnEvent<'_>) -> Option<InteractionResult> {
        click(host, e.click)
    }

    fn use_without_item(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        click(host, e.click)
    }

    /// Сломан игроком: предмет в руке и лишнее выпадают (`DeployerBlockEntity.discardPlayer`).
    fn on_destroyed_by_player(&self, host: &mut dyn ServerHost, e: &mut mod_api::OnDestroyedByPlayerEvent<'_>) -> Option<bool> {
        let player = host.player(e.player)?;
        let level = player.entity().level(&*host)?;
        let dim = level.dimension().id(&*host)?;
        on_removed(host, &dim, level, IVec3::from_array(e.pos));
        None
    }
}

/// Фильтр активатора в `p` (для показа на теле).
pub(crate) fn filter_of(host: &dyn Host, dim: &str, p: IVec3) -> Option<String> {
    with_dep(dim, p, |d| d.filter.clone()).flatten().map(|f| id_of(host, &f))
}

pub(crate) fn filter_stack(dim: &str, p: IVec3) -> Option<ItemStack> {
    with_dep(dim, p, |d| d.filter.clone()).flatten()
}

pub(crate) fn put_filter(dim: &str, p: IVec3, f: Option<ItemStack>) {
    let _ = with_dep(dim, p, |d| {
        d.filter = f;
        d.save = true;
        d.sync = true;
    });
}

/// Клик по активатору (`DeployerBlock.useItemOn`): по концу с рукой — обмен предметами с
/// игроком. Ключ — своим путём (режим или поворот), окошко фильтра — `valuesettings`.
fn click(host: &mut dyn ServerHost, click: &mod_api::BlockClick<'_>) -> Option<InteractionResult> {
    let dim = click.dimension.key().id().to_owned();
    let level = level_of(&*host, &dim)?;
    let pos = IVec3::from_array(click.pos);
    let s = state_at(&*host, level, pos);
    if kinetics::block_of(&s) != DEPLOYER {
        return None;
    }
    if click.stack.is_some_and(|st| id_of(&*host, st) == "create:wrench") {
        return None;
    }
    let f = facing_vec(&s)?;
    let along = along_of(&s, pos, click.hit.point)?;
    let _ = f;
    // Данные ещё не прочитаны — подождать тика.
    with_dep(&dim, pos, |_| ())?;
    // На постройке — по любому месту (`DeployerMovingInteraction`).
    if along >= 0.75 || crate::plot::rides(&dim, pos) {
        // Клик по постройке делает фейковый игрок: его сущность может не находиться по id.
        let ent = host.entity(click.player_entity_id as u32).or_else(|| host.player(click.player).map(|p| p.entity()))?;
        let living = mod_api::LivingRef::new(ent);
        let theirs = living.hand_item(&*host, click.hand);
        let mine = with_dep(&dim, pos, |d| d.held.clone()).flatten();
        if theirs.is_none() && mine.is_none() {
            return None;
        }
        let _ = living.set_hand_item(host, click.hand, mine);
        let _ = with_dep(&dim, pos, |d| {
            d.held = theirs;
            d.save = true;
            d.sync = true;
        });
        return Some(InteractionResult::Success);
    }
    None
}

/// Ключом по концу с рукой: «использовать» ↔ «бить» (`DeployerBlockEntity.changeMode`).
/// Истина — режим сменён (блок не поворачивать).
pub(crate) fn wrench_mode(dim: &str, pos: IVec3, state: &str, face: IVec3) -> bool {
    if kinetics::block_of(state) != DEPLOYER || (facing_vec(state) != Some(face) && !crate::plot::rides(dim, pos)) {
        return false;
    }
    with_dep(dim, pos, |d| {
        d.punch = !d.punch;
        d.save = true;
        d.sync = true;
    })
    .is_some()
}

/// Сломан: всё из руки и лишнее — выпадает (`discardPlayer`).
pub(crate) fn on_removed(host: &mut dyn ServerHost, dim: &str, level: LevelRef, pos: IVec3) {
    let d = take(dim, pos);
    if let Some((bp, _)) = d.progress {
        let _ = level.set_break_progress(host, breaker_id(pos), bp.to_array(), -1);
    }
    crate::valuesettings::drop_filter(host, level, pos, d.filter);
    let at = pos.as_dvec3() + 0.5;
    for s in d.held.into_iter().chain(d.overflow) {
        let _ = level.spawn_item(host, at.x, at.y, at.z, s, 10);
    }
}

/// Блоки активаторов, пропавшие из мира (сломаны не игроком или уехали в постройку — тогда их
/// данные едут в блок-сущности): забыть.
pub(crate) fn sweep(host: &mut dyn ServerHost, dim: &str, level: LevelRef) {
    let keys: Vec<IVec3> = DEPS.lock().unwrap_or_else(|e| e.into_inner()).keys().filter(|k| k.0 == dim).map(|k| k.1).collect();
    for p in keys {
        if !level.is_loaded(&*host, p.to_array()) {
            continue;
        }
        if kinetics::block_of(&state_at(&*host, level, p)) != DEPLOYER {
            let d = take(dim, p);
            if let Some((bp, _)) = d.progress {
                let _ = level.set_break_progress(host, breaker_id(p), bp.to_array(), -1);
            }
        }
    }
}

pub(crate) fn register(r: &mut dyn Registrar) {
    let ty = r.block_entity_type("create:deployer").blocks(&[DEPLOYER]).build();
    if let Err(e) = r.block_entity_part(&ty, Deployer) {
        eprintln!("physblock: активатор не подключён: {e:?}");
    }
    let key = r.block_key(DEPLOYER);
    r.block_capability(&ITEMS, &key, |host, side, _state, _be| {
        let dim = side.level.dimension().id(&*host)?;
        let pos = IVec3::from_array(side.pos);
        with_dep(&dim, pos, |_| ())?;
        Some(Box::new(Items { dim, pos }) as Box<dyn ResourceHandler<ItemResource>>)
    });
    // Рецепты активатора читаются из наборов данных (`create:deploying`, `create:item_application`).
    for t in ["create:deploying", "create:item_application"] {
        r.register_recipe_type(t);
        r.register_raw_recipe_serializer(t, t);
    }
    let _ = Direction::Up;
}

#[cfg(test)]
mod work_impact_tests {
    use super::*;
    use mod_api::prelude::{
        BlockEntitiesHost, BlockStatesHost, ItemsHost, KeysBackend, LevelsBackend, RecipesBackend,
        RecipesHost,
    };
    use mod_api::serde_json::{Value, json};
    use mod_api::testing::FakeHost;
    use mod_api::{
        Backend, BackendRef, BlockKey, BlockStateRecord, Ingredient, IngredientKeysError, ItemKey,
        Recipe, RecipeJsonError,
    };
    use std::sync::Arc;

    const DIM: &str = "test:deployer_impact";
    const POSITION: IVec3 = IVec3::new(100, 64, 100);
    const RPM: f64 = 64.0;
    const PRESS: IVec3 = IVec3::new(104, 64, 100);
    const TRACK: &str = include_str!("../data/create/recipe/sequenced_assembly/track.json");
    const POLISH: &str = include_str!("../data/create/recipe/sandpaper_polishing/rose_quartz.json");

    struct Fixture {
        fake: FakeHost,
        files: Vec<Recipe>,
    }
    impl Host for Fixture {
        fn backend(&self) -> Option<BackendRef<'_>> {
            Some(mod_api::__private::parts_installation::backend_ref(self))
        }
    }
    impl ServerHost for Fixture {}
    impl mod_api::prelude::LevelsClientBackend for Fixture {
        fn level_tick_rate(&self, _: mod_api::LevelRef) -> Result<Option<f32>, mod_api::LevelReadError> {
            unreachable!()
        }
    }
    impl Backend for Fixture {}
    mod_api::impl_host_areas!(
        Fixture,
        except(items, recipes, block_states, block_entities)
    );
    mod_api::impl_server_host_areas!(Fixture);
    mod_api::impl_backend_areas!(Fixture, except(keys, recipes, levels));
    impl ItemsHost for Fixture {
        fn item_key(&self, id: &Identifier) -> Option<ItemKey> {
            self.fake.item_key(id)
        }
        fn max_damage(&self, item: ItemKey) -> Option<u32> {
            (item.id(self) == "create:sand_paper").then_some(8)
        }
    }
    impl KeysBackend for Fixture {
        fn item_key_id(&self, key: ItemKey) -> String {
            key.id(&self.fake)
        }
    }
    fn depot_key() -> BlockKey {
        mod_api::__private::parts_installation::block_key(701)
    }
    fn press_key() -> BlockKey {
        mod_api::__private::parts_installation::block_key(702)
    }
    impl BlockStatesHost for Fixture {
        fn block_state_string(&self, state: BlockState) -> Option<String> {
            match state.block() {
                k if k == depot_key() => Some("create:depot".into()),
                k if k == press_key() => Some("create:mechanical_press".into()),
                _ => None,
            }
        }
        fn item_block(&self, _item: ItemKey) -> Option<BlockKey> { None }
    }
    impl BlockEntitiesHost for Fixture {
        fn block_entity(
            &self,
            _level: LevelRef,
            _pos: [i32; 3],
        ) -> Option<mod_api::BlockEntityRef> {
            None
        }
    }
    impl LevelsBackend for Fixture {
        fn level_collision_boxes(
            &self,
            _level: LevelRef,
            _aabb: [f64; 6],
        ) -> Option<Vec<[f64; 6]>> {
            Some(Vec::new())
        }
        fn level_has_neighbor_signal(&self, _level: LevelRef, _pos: [i32; 3]) -> bool {
            false
        }
        fn level_block_state(&self, _level: LevelRef, pos: [i32; 3]) -> Option<BlockState> {
            if pos == PRESS.to_array() {
                Some(BlockStateRecord::new(press_key(), 0).into())
            } else {
                (pos == (POSITION - IVec3::Y * 2).to_array())
                    .then(|| BlockStateRecord::new(depot_key(), 0).into())
            }
        }
    }
    impl RecipesHost for Fixture {
        fn recipes_of_type(&self, kind: &str) -> Arc<[Recipe]> {
            self.files
                .iter()
                .filter(|r| r.kind == kind)
                .cloned()
                .collect()
        }
        fn recipe_result(&self, value: &str) -> Result<Option<ItemStack>, RecipeJsonError> {
            let value: Value =
                mod_api::serde_json::from_str(value).map_err(|_| RecipeJsonError::InvalidJson)?;
            Ok(value["id"].as_str().and_then(|id| {
                crate::sawing::stack_of(self, id, value["count"].as_u64().unwrap_or(1) as u32)
            }))
        }
        fn recipe_ingredient(&self, value: &str) -> Result<Option<Ingredient>, RecipeJsonError> {
            let value: Value =
                mod_api::serde_json::from_str(value).map_err(|_| RecipeJsonError::InvalidJson)?;
            let values = value
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or(std::slice::from_ref(&value));
            let items = values
                .iter()
                .filter_map(Value::as_str)
                .map(|v| match v {
                    "#c:nuggets/iron" => "minecraft:iron_nugget",
                    "#c:nuggets/zinc" => "create:zinc_nugget",
                    "#create:sleepers" => "minecraft:stone_slab",
                    v => v,
                })
                .map(str::to_owned)
                .collect();
            Ok(Some(Ingredient::of(items)))
        }
    }
    impl RecipesBackend for Fixture {
        fn recipe_ingredient_item_keys(
            &self,
            i: &Ingredient,
        ) -> Result<Arc<[ItemKey]>, IngredientKeysError> {
            Ok(i.order
                .iter()
                .filter_map(|id| self.item_key(&Identifier::parse(id).unwrap()))
                .collect())
        }
        fn recipe_ingredient_test(&self, i: &Ingredient, stack: &ItemStack) -> bool {
            i.order.iter().any(|id| id == &stack.item().id(self))
        }
    }

    fn dep_start(host: &Fixture, stored: ItemStack, input: &ItemStack) {
        let level = host.fake.level.level();
        put(
            DIM,
            POSITION,
            Dep {
                loaded: true,
                held: Some(stored.clone()),
                ..Default::default()
            },
        );
        crate::mech::machine_fixture_speed(DIM, POSITION, RPM);
        assert!(matches!(
            below(host, DIM, level, POSITION, input, false),
            Below::Hold
        ));
        assert!(matches!(
            below(host, DIM, level, POSITION, input, true),
            Below::Hold
        ));
        assert_eq!(
            with_dep(DIM, POSITION, |d| d.held.clone()).flatten(),
            Some(stored)
        );
    }

    fn advance(host: &mut Fixture) {
        let level = host.fake.level.level();
        for _ in 0..9 {
            world_tick(host, DIM, level, POSITION, IVec3::NEG_Y, RPM);
        }
        assert_eq!(
            with_dep(DIM, POSITION, |d| (d.phase, d.hit)),
            Some((RETRACTING, true))
        );
    }

    fn impact(host: &Fixture, input: &ItemStack) -> (Vec<ItemStack>, Option<ItemStack>) {
        let level = host.fake.level.level();
        let Below::Convert(outputs, rest) = below(host, DIM, level, POSITION, input, true) else {
            panic!("real impact did not convert");
        };
        assert!(matches!(
            below(host, DIM, level, POSITION, input, true),
            Below::Hold
        ));
        (outputs, rest)
    }

    fn file(id: &str, kind: &str, json: Value) -> Recipe {
        Recipe::new(id, kind, Arc::new(json))
    }

    // Deliberately isolated same-input conflicts exercise priority. Their targets are
    // real existing item IDs, but none of these artificial recipe entries ships.
    fn override_file(name: &str, input: &str, held: &str, rolls: bool) -> Recipe {
        let result = if rolls {
            json!({"id":"minecraft:wheat_seeds", "count":2, "chance":0.25})
        } else {
            json!({"id":"minecraft:wheat_seeds"})
        };
        file(
            name,
            "create:deploying",
            json!({"ingredients":[input,held], "results":[result]}),
        )
    }
    fn s(h: &Fixture, id: &str, count: u32) -> ItemStack {
        crate::sawing::stack_of(h, id, count).unwrap()
    }

    #[test]
    fn track_press_admission_does_not_spend_the_paid_roll() {
        use crate::machines::{self, DepotPress};
        use mod_api::__private::{ModPhase, PhaseOwner};

        let _serial = crate::materials::assembly::fixture_sequence_serial();
        let _world = PhaseOwner::scope(ModPhase::World);
        let mut h = Fixture {
            fake: FakeHost::new(),
            files: vec![file(
                "create:sequenced_assembly/track",
                "create:sequenced_assembly",
                mod_api::serde_json::from_str(TRACK).unwrap(),
            )],
        };
        h.fake
            .registries
            .resolve_items(
                [
                    "minecraft:stone_slab",
                    "minecraft:iron_nugget",
                    "create:zinc_nugget",
                    "create:incomplete_track",
                    "create:track",
                ]
                .map(|id| Identifier::parse(id).unwrap()),
            )
            .unwrap();
        crate::materials::assembly::invalidate(false);
        let level = h.fake.level.level();
        let depot = PRESS - IVec3::Y * 2;
        crate::mech::machine_fixture_speed(DIM, PRESS, RPM);
        let advance = |input: &ItemStack, nugget: &ItemStack| {
            let stage = crate::materials::assembly::deploy(&h, input, nugget).unwrap();
            crate::materials::assembly::apply_deploy(&h, stage).unwrap()
        };
        let (early, ready, saved) = fx::with_fixture_rolls(&[], || {
            let early = advance(
                &s(&h, "minecraft:stone_slab", 1),
                &s(&h, "minecraft:iron_nugget", 1),
            );
            let ready = advance(&early, &s(&h, "create:zinc_nugget", 1));
            let saved = ready.to_nbt(&h).unwrap();
            (early, ItemStack::from_nbt(&h, &saved).unwrap(), saved)
        });
        let mut done = false;
        fx::with_fixture_rolls(&[], || {
            assert!(matches!(
                machines::depot_press(&h, DIM, level, depot, &early, false, &mut done),
                DepotPress::Pass
            ));
            assert!(matches!(
                machines::depot_press(&h, DIM, level, depot, &ready, false, &mut done),
                DepotPress::Hold
            ));
            let impact = machines::CYCLE / 2;
            for _ in 0..=(impact / machines::run_speed(RPM)) {
                if machines::fixture_advance_press(DIM, PRESS, RPM) == impact {
                    break;
                }
                assert!(matches!(
                    machines::depot_press(&h, DIM, level, depot, &ready, true, &mut done),
                    DepotPress::Hold
                ));
            }
            assert!(!done);
            assert_eq!(ready.to_nbt(&h).unwrap(), saved);
        });
        fx::with_fixture_rolls(&[0.78], || {
            let DepotPress::Convert(out, rest) =
                machines::depot_press(&h, DIM, level, depot, &ready, true, &mut done)
            else {
                panic!("original Track never received the paid press")
            };
            assert_eq!(out, [s(&h, "create:track", 1)]);
            assert!(rest.is_none());
        });
        fx::with_fixture_rolls(&[], || {
            assert!(matches!(
                machines::depot_press(&h, DIM, level, depot, &ready, true, &mut done),
                DepotPress::Hold
            ));
        });
        crate::materials::assembly::invalidate(false);
    }

    #[test]
    fn powered_actor_prefers_original_priority_and_only_rolls_at_one_committed_impact() {
        let _serial = crate::materials::assembly::fixture_sequence_serial();
        use mod_api::__private::{ModPhase, PhaseOwner};
        let _world = PhaseOwner::scope(ModPhase::World);
        let mut host = Fixture {
            fake: FakeHost::new(),
            files: vec![
                file(
                    "create:sequenced_assembly/track",
                    "create:sequenced_assembly",
                    mod_api::serde_json::from_str(TRACK).unwrap(),
                ),
                file(
                    "create:sandpaper_polishing/rose_quartz",
                    "create:sandpaper_polishing",
                    mod_api::serde_json::from_str(POLISH).unwrap(),
                ),
                override_file(
                    "test:ordinary_overlaps_track",
                    "minecraft:stone_slab",
                    "minecraft:iron_nugget",
                    true,
                ),
                override_file(
                    "test:ordinary_overlaps_polishing",
                    "create:rose_quartz",
                    "create:sand_paper",
                    true,
                ),
                override_file(
                    "test:private_chance_fixture",
                    "minecraft:wheat",
                    "minecraft:iron_nugget",
                    true,
                ),
                override_file(
                    "test:private_manual_only",
                    "minecraft:wheat",
                    "create:zinc_nugget",
                    false,
                ),
            ],
        };
        host.fake
            .registries
            .resolve_items(
                [
                    "minecraft:stone_slab",
                    "minecraft:iron_nugget",
                    "minecraft:wheat",
                    "minecraft:wheat_seeds",
                    "create:incomplete_track",
                    "create:track",
                    "create:zinc_nugget",
                    "create:rose_quartz",
                    "create:polished_rose_quartz",
                    "create:sand_paper",
                ]
                .map(|id| Identifier::parse(id).unwrap()),
            )
            .unwrap();
        crate::materials::assembly::invalidate(false);
        let slab = s(&host, "minecraft:stone_slab", 2);
        let iron = s(&host, "minecraft:iron_nugget", 2);
        fx::with_fixture_rolls(&[], || {
            dep_start(&host, iron.clone(), &slab);
            advance(&mut host);
            let (out, rest) = impact(&host, &slab);
            assert_eq!(
                (
                    out[0].item().id(&host).as_str(),
                    out[0].count(),
                    rest.unwrap().count()
                ),
                ("create:incomplete_track", 1, 1)
            );
            assert!(crate::package::own(&out[0], "create:sequenced_assembly").is_some());
            assert_eq!(
                with_dep(DIM, POSITION, |d| d.held.as_ref().map(ItemStack::count)).flatten(),
                Some(1)
            );
        });
        let quartz = s(&host, "create:rose_quartz", 1);
        let paper = s(&host, "create:sand_paper", 1);
        fx::with_fixture_rolls(&[], || {
            dep_start(&host, paper, &quartz);
            advance(&mut host);
            let (out, rest) = impact(&host, &quartz);
            assert!(rest.is_none());
            assert_eq!(out, [s(&host, "create:polished_rose_quartz", 1)]);
            assert_eq!(
                with_dep(DIM, POSITION, |d| d.held.as_ref().map(ItemStack::damage)).flatten(),
                Some(1)
            );
        });
        let wheat = s(&host, "minecraft:wheat", 2);
        fx::with_fixture_rolls(&[], || {
            dep_start(&host, iron, &wheat);
            advance(&mut host);
        });
        fx::with_fixture_rolls(&[0.25, 0.5], || {
            let (out, rest) = impact(&host, &wheat);
            assert_eq!(out, [s(&host, "minecraft:wheat_seeds", 1)]);
            assert_eq!(rest, Some(s(&host, "minecraft:wheat", 1)));
            assert_eq!(
                with_dep(DIM, POSITION, |d| d.held.as_ref().map(ItemStack::count)).flatten(),
                Some(1)
            );
        });
        // A full chance miss still consumes exactly the one item/tool for the
        // committed use, keeps the remainder, and does not reroll on polling.
        let iron = s(&host, "minecraft:iron_nugget", 2);
        fx::with_fixture_rolls(&[], || {
            dep_start(&host, iron, &wheat);
            advance(&mut host);
        });
        fx::with_fixture_rolls(&[0.9, 0.8], || {
            let (out, rest) = impact(&host, &wheat);
            assert!(out.is_empty());
            assert_eq!(rest, Some(s(&host, "minecraft:wheat", 1)));
            assert_eq!(
                with_dep(DIM, POSITION, |d| d.held.as_ref().map(ItemStack::count)).flatten(),
                Some(1)
            );
        });
        let zinc = s(&host, "create:zinc_nugget", 2);
        put(
            DIM,
            POSITION,
            Dep {
                loaded: true,
                held: Some(zinc.clone()),
                ..Default::default()
            },
        );
        fx::with_fixture_rolls(&[], || {
            assert!(matches!(
                below(&host, DIM, host.fake.level.level(), POSITION, &wheat, false),
                Below::Pass
            ));
            assert_eq!(
                with_dep(DIM, POSITION, |d| (d.phase, d.held.clone())),
                Some((WAITING, Some(zinc)))
            );
        });
        let _ = take(DIM, POSITION);
        crate::materials::assembly::invalidate(false);
    }
}

#[cfg(test)]
#[test]
fn aborted_transfer_restores_deployer() {
    use mod_api::__private::{ModPhase, PhaseOwner};
    use mod_api::prelude::ItemsHost;
    use mod_api::{HostTransaction, Identifier, testing::FakeHost};
    mod_api::__private::part_tests::game_thread();
    let _scope = PhaseOwner::scope(ModPhase::World);
    let mut h = FakeHost::new();
    let id = Identifier::parse("create:wheat_flour").unwrap();
    h.registries.resolve_items([id.clone()]).unwrap();
    let s = mod_api::ItemStack::new(h.item_key(&id).unwrap(), 4).unwrap();
    let res = ItemResource::of(&s);
    let dim = String::from("qa:txundo");
    let pos = IVec3::new(104, 0, 40);
    let mut v = Dep::default();
    v.loaded = true;
    v.held = Some(s.clone());
    DEPS.lock().unwrap().insert((dim.clone(), pos), v);
    let items = Items { dim, pos };
    let r: Result<(), ()> = h.transaction(|h, tx| {
        assert_eq!(items.extract(h, tx, 0, &res, 1), 1);
        Err(())
    });
    assert!(r.is_err());
    assert_eq!(items.amount(&mut h, 0), 4, "рука активатора после отмены");
}
