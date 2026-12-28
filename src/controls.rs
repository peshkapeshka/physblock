//! Create (MIT) — ElevatorContraption.syncControlDisplays.
//! Контроллер штуковины Create 6.0.10 (MIT): ContraptionControlsBlock,
//! ElevatorControlsHandler, ElevatorTargetFloorPacket и ElevatorContactBlock.callToContactAndUpdate,
//! ContraptionControlsBlockEntity (ControlsSlot), ContraptionControlsMovement,
//! ContraptionControlsMovingInteraction, ContraptionDisableActorPacket,
//! ContraptionControlsRenderer, ControlsBlock (установка, формы AllShapes),
//! Contraption.startMoving/disableActorOnStart/isActorTypeDisabled/setActorsActive,
//! MovementBehaviour.canBeDisabledVia, FilteringBehaviour.onShortInteract,
//! AllItemTags.CONTRAPTION_CONTROLLED, AllPartialModels (кнопка, индикатор).
//!
//! В мире клик переключает `Disabled`, сигнал редстоуна выключает. На постройке (участок
//! тела) у каждой постройки — список выключенных типов компонентов (`disabledActors`):
//! пустой фильтр — все. Компоненты на теле спрашивают `actor_enabled`.
use super::*;
use crate::kinetics::{block_of, prop};
use mod_api::{BlockEntityPart, BlockPart, Compound, InteractionResult, ItemStack, Tag, Text};

pub(crate) const ID: &str = "create:contraption_controls";
pub(crate) const KEY: &str = "PbControls";
pub(crate) const BUTTON: &str = "create:block/contraption_controls/button";
pub(crate) const INDICATORS: [&str; 8] = [
    "create:block/contraption_controls/indicator_0",
    "create:block/contraption_controls/indicator_1",
    "create:block/contraption_controls/indicator_2",
    "create:block/contraption_controls/indicator_3",
    "create:block/contraption_controls/indicator_4",
    "create:block/contraption_controls/indicator_5",
    "create:block/contraption_controls/indicator_6",
    "create:block/contraption_controls/indicator_7",
];
/// `ControlsSlot.getScale`.
const SLOT_SCALE: f64 = 0.508;

fn facing(state: &str) -> IVec3 {
    transport::facing_vec(state).unwrap_or(IVec3::NEG_Z)
}

fn yrot(state: &str) -> f32 {
    transport::horizontal_angle(facing(state))
}

/// `ControlsSlot.getLocalOffset`: (8, 14, 5.5)/16, повёрнуто по Y на угол `FACING`.
fn slot_offset(state: &str) -> DVec3 {
    let p = transport::rotate_centered_y(transport::voxel(8.0, 14.0, 5.5), yrot(state));
    DVec3::new(p[0] as f64, p[1] as f64, p[2] as f64)
}

/// Вектор в системе окошка (`rotateYDegrees(yRot + 180)`, затем `rotateXDegrees(67.5)`).
fn slot_dir(state: &str, d: DVec3) -> DVec3 {
    let a = 67.5f64.to_radians();
    let (s, c) = a.sin_cos();
    let v = DVec3::new(d.x, d.y * c - d.z * s, d.y * s + d.z * c);
    let r = ((yrot(state) + 180.0) as f64).to_radians();
    let (s, c) = r.sin_cos();
    DVec3::new(v.x * c + v.z * s, v.y, v.z * c - v.x * s)
}

/// `buttonMovementAxis`: (0, 1, −0.325), повёрнутый на угол `FACING.getOpposite()`.
fn button_axis(state: &str) -> DVec3 {
    let p = transport::rotate_centered_y([0.5, 1.5, 0.5 - 0.325], transport::horizontal_angle(-facing(state)));
    DVec3::new(p[0] as f64 - 0.5, p[1] as f64 - 0.5, p[2] as f64 - 0.5)
}

/// Клиент: окошко фильтра под точкой `point`: середина и полуоси.
pub(crate) fn filter_box(state: &str, pos: IVec3, point: [f64; 3]) -> Option<([f64; 3], [[f64; 3]; 2], IVec3)> {
    if block_of(state) != ID {
        return None;
    }
    let local = DVec3::from_array(point) - pos.as_dvec3();
    let offset = slot_offset(state);
    if local.distance(offset) >= SLOT_SCALE / 2.0 {
        return None;
    }
    let half = SLOT_SCALE / 2.0;
    let u = slot_dir(state, DVec3::X * half);
    let v = slot_dir(state, DVec3::Y * half);
    Some(((pos.as_dvec3() + offset).to_array(), [u.to_array(), v.to_array()], IVec3::Y))
}

pub(crate) fn filter_of(host: &dyn Host, nbt: &Compound) -> Option<ItemStack> {
    let Some(Tag::Compound(c)) = nbt.get(&KEY.into()) else { return None };
    crate::filters::slot_load(host, c, "Filter")
}

fn flag(nbt: &Compound, key: &str) -> bool {
    matches!(nbt.get(&KEY.into()), Some(Tag::Compound(c)) if matches!(c.get(&key.into()), Some(Tag::Byte(1))))
}

fn press_count(nbt: &Compound) -> i32 {
    match nbt.get(&KEY.into()) {
        Some(Tag::Compound(c)) => match c.get(&"Press".into()) {
            Some(Tag::Int(v)) => *v,
            _ => 0,
        },
        _ => 0,
    }
}

/// Клиент: есть ли фильтр.
pub(crate) fn client_has_filter(host: &dyn ClientHost, pos: IVec3) -> bool {
    let Some(level) = host.local_player().and_then(|p| p.entity().level(host)) else {
        return false;
    };
    host.block_entity(level, pos.to_array())
        .and_then(|be| be.data(host))
        .is_some_and(|d| filter_of(host, &d).is_some())
}

/// Записать поля `PbControls` (остальные сохраняются: `merge_data` сливает compound).
fn write(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, f: impl FnOnce(&mut Compound)) {
    let Some(be) = host.block_entity(level, pos.to_array()) else { return };
    let mut c = Compound::new();
    f(&mut c);
    let mut data = Compound::new();
    data.insert(KEY.into(), Tag::Compound(c));
    let _ = be.merge_data(host, data);
    host.block_entity_sync(pos.to_array());
}

/// Состояние `disabled` блока (по нему рисуется индикатор, и на теле тоже).
fn set_disabled_state(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, disabled: bool) {
    let state = transport::state_at(&*host, level, pos);
    if block_of(&state) != ID {
        return;
    }
    let new = plotsrv::with_prop(&state, "disabled", if disabled { "true" } else { "false" });
    if new != state
        && let Some(id) = host.block_state_id(&new)
    {
        let _ = level.set_block(host, pos.to_array(), id, BlockUpdateFlags::CLIENTS);
    }
}

/// `sendStatus`: «Все компоненты: Вкл/Выкл» или «Компоненты «…» Вкл/Выкл» над хотбаром.
fn send_status(host: &mut dyn ServerHost, player: mod_api::PlayerRef, filter: Option<&ItemStack>, enabled: bool) {
    let mut st = mod_api::text::TextStyle::default();
    st.color = Some(if enabled { "#A3DF55" } else { "#EE9246" }.into());
    let state = Text::translate(
        format!("create.contraption.controls.actor_toggle.{}", if enabled { "on" } else { "off" }),
        Vec::new(),
    )
    .with_style(st);
    let t = match filter {
        None => Text::translate("create.contraption.controls.all_actor_toggle", vec![state]),
        Some(f) => {
            let custom = mod_api::ComponentId::new("minecraft:custom_name")
                .and_then(|key| mod_api::ItemResource::of(f).value(host, &key))
                .map(|tag| filters::plain_text(&tag))
                .filter(|name| !name.is_empty());
            let name = custom.map(Text::literal).unwrap_or_else(|| {
                let id = f.item().id(host);
                let (ns, path) = id.split_once(':').unwrap_or(("minecraft", &id));
                let kind = if host.item_block(f.item()).is_some() { "block" } else { "item" };
                Text::translate(format!("{kind}.{ns}.{path}"), Vec::new())
            });
            Text::translate("create.contraption.controls.specific_actor_toggle", vec![name, state])
        }
    };
    let _ = player.action_bar(host, t);
}

/// `AllSoundEvents.CONTROLLER_CLICK` (рамка 0.35 × громкость 1, высота × `pitch`).
fn click_sound(host: &mut dyn ServerHost, level: LevelRef, at: DVec3, pitch: f32) {
    let _ = level.play_sound(
        host,
        "minecraft:entity.item_frame.add_item",
        at.to_array(),
        mod_api::SoundSource::Blocks,
        0.35,
        pitch,
    );
}

// ───────────────────────── постройки ─────────────────────────

/// Постройка (участок тела): измерение и слот участка.
type Slot = (String, i32, i32);

/// MovementBehaviour.canBeDisabledVia returns the plain actor item. A panel
/// can carry a renamed/component-patched copy; like Create, keep that filter
/// distinct for its indicator, without disabling the plain actor.
#[derive(Clone, PartialEq, Eq)]
enum Target {
    All,
    Item(String),
    Decorated(mod_api::ItemResource),
}
impl Target {
    fn of(host: &dyn Host, filter: Option<&ItemStack>) -> Self {
        let Some(f) = filter else { return Self::All };
        if ItemStack::new(f.item(), 1).is_some_and(|base| base.same_components(f)) {
            Self::Item(f.item().id(host).to_owned())
        } else {
            Self::Decorated(mod_api::ItemResource::of(f))
        }
    }
}

#[derive(Default)]
struct Contraption {
    /// `disabledActors`, compared with isSameItemSameComponents.
    disabled: Vec<Target>,
    /// Контроллеры участка, уже учтённые при сборке (`disableActorOnStart`).
    started: HashSet<IVec3>,
    /// Типы компонентов на постройке (`canBeDisabledVia`), как их видят их тики.
    actors: HashSet<String>,
    lift: Option<Lift>,
    press: Option<(IVec3, i32)>,
}

static CONTRAPTIONS: LazyLock<Mutex<HashMap<Slot, Contraption>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

fn contraptions() -> std::sync::MutexGuard<'static, HashMap<Slot, Contraption>> {
    CONTRAPTIONS.lock().unwrap_or_else(|e| e.into_inner())
}

fn slot_key(dim: &str, plot_pos: IVec3) -> Slot {
    let (x, z) = plot::slot_of(plot_pos);
    (dim.to_owned(), x, z)
}

/// Участок освободился: постройки больше нет.
pub(crate) fn forget(dim: &str, base: IVec3) {
    contraptions().remove(&slot_key(dim, base));
}

pub(crate) fn clear() {
    contraptions().clear();
}

/// `isActorTypeDisabled`.
fn type_disabled(c: &Contraption, filter: &Target) -> bool {
    c.disabled.iter().any(|d| d == filter)
}

/// Работает ли компонент `item` (его `canBeDisabledVia`) на постройке с клеткой `plot_pos`
/// (`MovementContext.disabled` после `setActorsActive`).
pub(crate) fn actor_enabled(dim: &str, plot_pos: IVec3, item: &str) -> bool {
    if !plot::in_area(plot_pos.x, plot_pos.z) {
        return true;
    }
    let mut all = contraptions();
    let c = all.entry(slot_key(dim, plot_pos)).or_default();
    c.actors.insert(item.to_owned());
    !c.disabled.iter().any(|f| matches!(f, Target::All) || matches!(f, Target::Item(id) if id == item))
}

fn toggle_actor(c: &mut Contraption, fid: &Target) -> bool {
    let mut disable = true;
    let mut invert = false;
    let mut i = 0;
    while i < c.disabled.len() {
        let present = c.disabled[i].clone();
        let same = &present == fid;
        if present == Target::All {
            c.disabled.remove(i);
            disable = false;
            if !same {
                invert = true;
            }
            continue;
        }
        if !same {
            i += 1;
            continue;
        }
        c.disabled.remove(i);
        disable = false;
        break;
    }
    if invert {
        let mut types: Vec<String> = c.actors.iter().cloned().collect();
        types.sort();
        for id in types {
            let t = Target::Item(id);
            if &t == fid || type_disabled(c, &t) {
                continue;
            }
            c.disabled.push(t);
        }
    }
    if *fid == Target::All {
        c.disabled.clear();
    }
    if disable {
        c.disabled.push(fid.to_owned());
    }
    disable
}

/// `ContraptionControlsMovingInteraction.handlePlayerInteraction` (не лифт).
fn moving_interaction(host: &mut dyn ServerHost, level: LevelRef, dim: &str, pos: IVec3, player: mod_api::PlayerRef, filter: Option<ItemStack>) {
    let fid = Target::of(host, filter.as_ref());
    let disable = toggle_actor(contraptions().entry(slot_key(dim, pos)).or_default(), &fid);
    send_status(host, player, filter.as_ref(), !disable);
    let at = plot::plot_to_world((pos.as_dvec3() + 0.5).to_array()).map_or(pos.as_dvec3() + 0.5, |(_, w)| w);
    click_sound(host, level, at, if disable { 0.8 } else { 1.5 });
}

// ───────────────────────── блок ─────────────────────────

struct Controls;

fn toggle(host: &mut dyn ServerHost, level: LevelRef, dim: &str, pos: IVec3, player: mod_api::PlayerRef) {
    let data = host.block_entity(level, pos.to_array()).and_then(|b| b.data(&*host)).unwrap_or_default();
    let filter = filter_of(&*host, &data);
    let press = press_count(&data).wrapping_add(1);
    if plot::in_area(pos.x, pos.z) {
        write(host, level, pos, |c| {
            c.insert("Press".into(), Tag::Int(press));
        });
        contraptions().entry(slot_key(dim, pos)).or_default().press = Some((pos, press));
        moving_interaction(host, level, dim, pos, player, filter);
        return;
    }
    // `useWithoutItem`: `disabled = !disabled`.
    let disabled = !flag(&data, "Disabled");
    write(host, level, pos, |c| {
        c.insert("Disabled".into(), Tag::Byte(disabled as i8));
        c.insert("Press".into(), Tag::Int(press));
    });
    set_disabled_state(host, level, pos, disabled);
    send_status(host, player, filter.as_ref(), !disabled);
    click_sound(host, level, pos.as_dvec3() + 0.5, if disabled { 0.8 } else { 1.5 });
}

/// Клик по контроллеру забирает сервер (кнопка), кроме Shift с предметом в руке.
pub(crate) fn takes_click(state: &str, held: &str, sneaking: bool) -> bool {
    block_of(state) == ID && held != "create:wrench" && (!sneaking || held.is_empty() || held == "minecraft:air")
}

#[mod_api::horizon_part]
impl BlockPart for Controls {
    /// `ControlsBlock.getStateForPlacement`: против направления игрока, с Shift — по нему.
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<mod_api::BlockState>> {
        let s = level.state_string(e.state)?;
        if block_of(&s) != ID {
            return None;
        }
        let c = e.context;
        let look = mech::look_vec(c.yaw, 0.0);
        let dir = if look.x.abs() > look.z.abs() {
            IVec3::X * look.x.signum() as i32
        } else {
            IVec3::Z * look.z.signum() as i32
        };
        let f = if c.sneaking { dir } else { -dir };
        let new = plotsrv::with_prop(&s, "facing", nixie::name_of(f));
        Some(level.block_state_id(&new))
    }

    fn use_without_item(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        // На теле кликает фейк-игрок участка: `host.player` его не знает — берём настоящего.
        let p = host.player(plotsrv::real_player(e.click.player)).or_else(|| host.player(e.click.player))?;
        let dim = e.click.dimension.key().id().to_owned();
        let level = level_of(host, &dim)?;
        let pos = IVec3::from_array(e.click.pos);
        let state = transport::state_at(&*host, level, pos);
        if block_of(&state) != ID {
            return None;
        }
        let sneaking = p.entity().is_shift_key_down(&*host).unwrap_or(false);
        let held = mod_api::LivingRef::new(p.entity())
            .hand_item(&*host, mod_api::Hand::Main)
            .filter(|s| s.count() > 0)
            .map(|s| s.item().id(&*host).to_string())
            .unwrap_or_default();
        if !takes_click(&state, &held, sneaking) {
            return None;
        }
        toggle(host, level, &dim, pos, p);
        Some(InteractionResult::Success)
    }

    /// Клик предметом вне окошка — как без предмета (`PASS_TO_DEFAULT_BLOCK_INTERACTION`).
    fn use_item_on(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseItemOnEvent<'_>) -> Option<InteractionResult> {
        let p = host.player(plotsrv::real_player(e.click.player)).or_else(|| host.player(e.click.player))?;
        let sneaking = p.entity().is_shift_key_down(&*host).unwrap_or(false);
        let held = e.click.stack.map(|s| s.item().id(&*host).to_string()).unwrap_or_default();
        let level = level_of(host, e.click.dimension.key().id())?;
        let pos = IVec3::from_array(e.click.pos);
        let state = transport::state_at(&*host, level, pos);
        if !takes_click(&state, &held, sneaking) {
            return None;
        }
        // Окошко фильтра забирает клиентское окошко (`UI_SHORT`).
        if filter_box(&state, pos, e.click.hit.point).is_some() && !plot::in_area(pos.x, pos.z) {
            return Some(InteractionResult::Success);
        }
        let dim = e.click.dimension.key().id().to_owned();
        toggle(host, level, &dim, pos, p);
        Some(InteractionResult::Success)
    }
}

/// `FilteringBehaviour.onShortInteract` с предикатом `#create:contraption_controlled`.
pub(crate) fn put_filter(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, f: Option<ItemStack>) -> bool {
    if f.as_ref().is_some_and(|s| !filters::in_tag(host, s, "create:contraption_controlled")) {
        return false;
    }
    let mut c = Compound::new();
    crate::filters::slot_save(&*host, &mut c, "Filter", f.as_ref());
    write(host, level, pos, |fields| fields.extend(c));
    true
}

pub(crate) fn short_interact(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, player: mod_api::PlayerRef) {
    if block_of(&transport::state_at(&*host, level, pos)) != ID {
        return;
    }
    if player.entity().is_shift_key_down(&*host).unwrap_or(false) || !player.may_build(&*host).unwrap_or(true) {
        return;
    }
    let living = mod_api::LivingRef::new(player.entity());
    let in_hand = living
        .hand_item(&*host, mod_api::Hand::Main)
        .filter(|s| s.count() > 0 && s.item().id(&*host) != "minecraft:air");
    let held_id = in_hand.as_ref().map(|s| s.item().id(&*host).to_string()).unwrap_or_default();
    if held_id == "create:wrench" || held_id == "create:mechanical_arm" {
        return;
    }
    // Панель принимает только блоки из contraption_controlled. Предмет в окне — образец.
    let filter = in_hand.and_then(|mut item| {
        item.set_count(1).ok()?;
        Some(item)
    });
    if filter.as_ref().is_some_and(|s| !filters::in_tag(host, s, "create:contraption_controlled")) {
        let _ = player.action_bar(host, Text::translate("create.logistics.filter.invalid_item", Vec::new()));
        let at = player.entity().position(&*host).unwrap_or(pos.as_dvec3().to_array());
        crate::sounds::play(host, level, "create:deny", at, mod_api::SoundSource::Blocks, 1.0, 1.0);
        return;
    }
    let mut c = Compound::new();
    crate::filters::slot_save(&*host, &mut c, "Filter", filter.as_ref());
    write(host, level, pos, |fields| fields.extend(c));
    let _ = level.play_sound(
        host,
        "minecraft:entity.item_frame.add_item",
        (pos.as_dvec3() + 0.5).to_array(),
        mod_api::SoundSource::Blocks,
        0.25,
        0.1,
    );
}

#[mod_api::horizon_part]
impl BlockEntityPart for Controls {
    fn block_entity_ticks(&self, _: &dyn Host, e: &mut mod_api::BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut mod_api::BlockEntityTickEvent<'_>) {
        *e.reply = mod_api::BlockEntityTickReply::Unchanged;
        let p = IVec3::from_array(e.pos);
        let dim = host.dimension().to_owned();
        let Some(level) = level_of(host, &dim) else { return };
        let disabled_now = flag(&e.entity.nbt, "Disabled");
        let mut c = match e.entity.nbt.get(&KEY.into()) {
            Some(Tag::Compound(c)) => c.clone(),
            _ => Compound::new(),
        };
        let mut filter = Target::of(host, filter_of(host, &e.entity.nbt).as_ref());
        let mut changed = !c.contains_key(&"Powered".into());
        let disabled = if plot::in_area(p.x, p.z) {
            // `startMoving` → `disableActorOnStart`; дальше `Disabled` — как `stopMoving`
            // запишет при разборке.
            let mut all = contraptions();
            let con = all.entry(slot_key(&dim, p)).or_default();
            if con.lift.is_some() && filter != Target::All {
                filter = Target::All;
                c.remove(&"Filter".into());
                changed = true;
            }
            if con.started.insert(p) && disabled_now && !type_disabled(con, &filter) {
                con.disabled.push(filter.clone());
            }
            type_disabled(con, &filter) || type_disabled(con, &Target::All)
        } else {
            // `updatePoweredState`.
            let powered = level.has_neighbor_signal(host, e.pos);
            if powered != flag(&e.entity.nbt, "Powered") {
                c.insert("Powered".into(), Tag::Byte(powered as i8));
                changed = true;
                powered
            } else {
                disabled_now
            }
        };
        if disabled != disabled_now || changed {
            c.insert("Disabled".into(), Tag::Byte(disabled as i8));
            if !c.contains_key(&"Powered".into()) {
                c.insert("Powered".into(), Tag::Byte(0));
            }
            e.entity.nbt.insert(KEY.into(), Tag::Compound(c));
            *e.reply = mod_api::BlockEntityTickReply::Changed;
            host.block_entity_sync(e.pos);
        }
        let state = transport::state_at(&*host, level, p);
        if (prop(&state, "disabled") == Some("true")) != disabled {
            set_disabled_state(host, level, p, disabled);
        }
    }

    fn block_entity_update_tag(&self, e: &mut mod_api::BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let mut tag = Compound::new();
        tag.insert(KEY.into(), e.entity.nbt.get(&KEY.into())?.clone());
        Some(tag)
    }

    fn block_entity_client_ticks(&self, _: &dyn ClientHost, e: &mut mod_api::BlockEntityClientTicksEvent<'_>) {
        e.ticks = true;
    }

    /// `tickAnimations`: кнопка после нажатия возвращается (`Chaser.EXP`, 0.125).
    fn block_entity_client_tick(&self, host: &mut dyn ClientHost, e: &mut mod_api::BlockEntityClientTickEvent<'_>) {
        let Some(now) = host.local_player().and_then(|p| p.entity().level(host)).and_then(|l| l.game_time(host)) else {
            return;
        };
        let press = press_count(&e.entity.nbt);
        let mut all = buttons();
        let b = all.entry(IVec3::from_array(e.pos)).or_insert(Button {
            prev: 0.0,
            value: 0.0,
            press,
            last: now,
        });
        b.last = now;
        b.prev = b.value;
        b.value -= b.value * 0.125;
        if b.value < 1e-3 {
            b.value = 0.0;
        }
        if press != b.press {
            b.press = press;
            b.value = 1.0;
            b.prev = 1.0;
        }
    }

    /// `ContraptionControlsRenderer.renderSafe`.
    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut mod_api::BlockEntitySubmitEvent<'_>) {
        let Some(state) = host.block_state_string(e.state) else { return };
        if block_of(&state) != ID {
            return;
        }
        let draw = &mut *e.draw;
        let pos = IVec3::from_array(e.pos);
        let axis = button_axis(&state);
        let steps = kinetics::turn_steps((0, blockstate_y(&state)));
        let disabled = prop(&state, "disabled") == Some("true");
        let mut stage = if disabled { 4 } else { 0 };
        let mut b = buttons().get(&pos).map_or(0.0, |b| b.prev + (b.value - b.prev) * draw.partial());
        let (body, cell) = kinetics::client_key(pos);
        if body != 0 {
            let (pressed, indicator, floor) = moving(host, body, cell, draw.partial());
            b = pressed;
            if let Some(i) = indicator {
                stage = i;
            }
            if let Some(f) = floor {
                draw.push();
                draw.translate([0.0, -b / 24.0, 0.0]);
                create::draw_model(draw, BUTTON, &steps, None);
                draw.pop();
                create::draw_model(draw, INDICATORS[stage], &steps, None);
                draw_floor(host, draw, pos, &state, b, &f);
                return;
            }
        }
        draw.push();
        draw.translate((axis * (-1.0 / 24.0 * b as f64)).as_vec3().to_array());
        create::draw_model(draw, BUTTON, &steps, None);
        draw.pop();
        create::draw_model(draw, INDICATORS[stage], &steps, None);
        // Предмет фильтра в окошке (сдвинут с кнопкой: `buttonMovement`).
        if let Some(stack) = filter_of(host, &e.entity.nbt).filter(|_| createui::filter_near(host, e.pos)) {
            let id = stack.item().id(host).to_string();
            let block3d = crate::beltinv::item_is_3d(host, &id, stack.item());
            let shift = axis * (-0.07 - b as f64 / 24.0);
            draw.still();
            draw.push();
            draw.translate((slot_offset(&state) + shift).as_vec3().to_array());
            draw.rotate_about([0.0, 1.0, 0.0], yrot(&state) + 180.0, [0.0; 3]);
            draw.rotate_about([1.0, 0.0, 0.0], 67.5, [0.0; 3]);
            let k = SLOT_SCALE as f32 * (if block3d { 1.0 } else { 0.5 } + 1.0 / 64.0);
            draw.scale([k; 3]);
            let z = (if block3d { 0.0 } else { -0.15 }) + transport::custom_z_offset(&id);
            draw.translate([0.0, 0.0, z]);
            draw.item(&stack, mod_api::ItemDisplayContext::Fixed, None, 0);
            draw.pop();
        }
    }
}

/// Поворот `y` из blockstate (`horizontalBlock`: север — 0).
pub(crate) fn blockstate_y(state: &str) -> i32 {
    match prop(state, "facing") {
        Some("east") => 90,
        Some("south") => 180,
        Some("west") => 270,
        _ => 0,
    }
}

struct Button {
    prev: f32,
    value: f32,
    press: i32,
    last: i64,
}

static BUTTONS: LazyLock<Mutex<HashMap<IVec3, Button>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

fn buttons() -> std::sync::MutexGuard<'static, HashMap<IVec3, Button>> {
    BUTTONS.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn client_tick(host: &dyn ClientHost) {
    {
        let mut p = panels();
        let Panels { bodies, indicators, .. } = &mut *p;
        for (&id, m) in bodies {
            let v = indicators.entry(id).or_default();
            *v = indicator_step(*v, m.direction);
        }
    }
    panels().animation.retain(|_, v| {
        *v *= 0.875;
        *v > 0.001
    });
    let mut all = buttons();
    if all.is_empty() {
        return;
    }
    let Some(now) = host.local_player().and_then(|p| p.entity().level(host)).and_then(|l| l.game_time(host)) else {
        return;
    };
    all.retain(|_, b| (now - b.last).abs() < 2);
}

pub(crate) fn register(r: &mut dyn Registrar) {
    let ty = r.block_entity_type(ID).blocks(&[ID]).build();
    if let Err(e) = r.block_entity_part(&ty, Controls) {
        eprintln!("physblock: {ID}: {e:?}");
    }
}

#[derive(Clone)]
struct Lift {
    column: elevator::ColumnKey,
    bottom: i32,
    top: i32,
    /// `ElevatorColumn.compileNamesList`.
    names: Vec<(i32, String, String)>,
    target: i32,
    direction: i32,
}

/// Этаж, у которого двери кабины слушают контакт: лифт прибыл или стоит (`still`).
pub(crate) fn elevator_floor(dim: &str, base: IVec3, still: bool) -> Option<(elevator::ColumnKey, i32)> {
    let all = contraptions();
    let l = all.get(&slot_key(dim, base))?.lift.as_ref()?;
    ((l.direction == 0 || still) && (l.bottom..=l.top).contains(&l.target)).then(|| (l.column.clone(), l.target))
}

pub(crate) fn lift(
    host: &dyn Host,
    level: LevelRef,
    dim: &str,
    base: IVec3,
    info: Option<(&elevator::ColumnKey, std::ops::RangeInclusive<i32>)>,
    offset: i32,
    goal: i32,
    refresh: bool,
) {
    let key = slot_key(dim, base);
    let Some((column, bounds)) = info else {
        if let Some(c) = contraptions().get_mut(&key) {
            c.lift = None;
        }
        return;
    };
    let (bottom, top) = bounds.into_inner();
    let direction = (goal - offset).signum();
    let target = top - goal;
    if !refresh
        && let Some(l) = contraptions().get_mut(&key).and_then(|c| c.lift.as_mut())
        && l.column == *column
        && l.top == top
        && l.bottom == bottom
    {
        l.target = target;
        l.direction = direction;
        return;
    }
    let names = elevator::names_list(host, level, column);
    contraptions().entry(key).or_default().lift = Some(Lift {
        column: column.clone(),
        bottom,
        top,
        names,
        target,
        direction,
    });
}

pub(crate) fn body_click(host: &mut dyn ServerHost, level: LevelRef, dim: &str, pos: IVec3, player: PlayerRef, floor: Option<i32>) {
    if block_of(&transport::state_at(&*host, level, pos)) != ID {
        return;
    }
    let key = slot_key(dim, pos);
    let lift = contraptions().get(&key).and_then(|c| c.lift.clone());
    let Some(lift) = lift else {
        toggle(host, level, dim, pos, player);
        return;
    };
    if let Some((_, at)) = plot::plot_to_world((pos.as_dvec3() + 0.5).to_array()) {
        create::play_at_pub(host, dim, "create:contraption_assemble", at, 0.75, 0.8);
        click_sound(host, level, at, 1.5);
    }
    let Some(y) = floor.filter(|y| (lift.bottom..=lift.top).contains(y) && lift.names.iter().any(|n| n.0 == *y)) else {
        return;
    };
    if y == lift.target || !elevator::call(host, level, &lift.column, y) {
        return;
    }
    let mut all = contraptions();
    let c = all.entry(key).or_default();
    c.press = Some((pos, c.press.map_or(1, |(_, n)| n.wrapping_add(1))));
}

#[derive(Clone, Debug, PartialEq, mod_api::PayloadCodec)]
pub(crate) struct PanelMsg {
    body: i64,
    target: i32,
    direction: i32,
    floors: Vec<i32>,
    /// Короткие и длинные имена этажей (`ElevatorFloorListPacket`).
    short: Vec<String>,
    long: Vec<String>,
    bottom: i32,
    top: i32,
    x: i32,
    y: i32,
    z: i32,
    press: i32,
}

pub(crate) static PANELS: OnceLock<ToClient<PanelMsg>> = OnceLock::new();

pub(crate) fn sync(host: &mut dyn ServerHost, p: PlayerRef, dim: &str, id: u64, sub: &SubLevel, seen: &mut HashMap<u64, PanelMsg>) {
    let (Some(base), Some(tok)) = (sub.plot, PANELS.get()) else { return };
    let all = contraptions();
    let Some(c) = all.get(&slot_key(dim, base)) else { return };
    let lift = c.lift.as_ref();
    if c.press.is_none() && lift.is_none() && !seen.contains_key(&id) {
        return;
    }
    let (at, press) = c.press.unwrap_or((base, 0));
    let IVec3 { x, y, z } = at - base;
    let msg = PanelMsg {
        body: id as i64,
        target: lift.map_or(0, |l| l.target),
        direction: lift.map_or(0, |l| l.direction),
        x,
        y,
        z,
        press,
        floors: lift.map_or_else(Vec::new, |l| l.names.iter().map(|n| n.0).collect()),
        short: lift.map_or_else(Vec::new, |l| l.names.iter().map(|n| n.1.clone()).collect()),
        long: lift.map_or_else(Vec::new, |l| l.names.iter().map(|n| n.2.clone()).collect()),
        bottom: lift.map_or(1, |l| l.bottom),
        top: lift.map_or(0, |l| l.top),
    };
    drop(all);
    if seen.get(&id) != Some(&msg) && tok.send(host, p, &msg).is_ok() {
        seen.insert(id, msg);
    }
}

#[derive(Default)]
struct Panels {
    bodies: HashMap<u64, PanelMsg>,
    selected: HashMap<(u64, IVec3), usize>,
    indicators: HashMap<u64, f32>,
    animation: HashMap<(u64, IVec3), f32>,
}

fn panels() -> std::sync::MutexGuard<'static, Panels> {
    static STATE: LazyLock<Mutex<Panels>> = LazyLock::new(|| Mutex::new(Panels::default()));
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn client_clear() {
    buttons().clear();
    *panels() = Panels::default();
}

pub(crate) fn remove_body(id: u64) {
    let mut p = panels();
    p.bodies.remove(&id);
    p.indicators.remove(&id);
    p.selected.retain(|k, _| k.0 != id);
    p.animation.retain(|k, _| k.0 != id);
}

pub(crate) fn receive(msg: PanelMsg) {
    let mut p = panels();
    let id = msg.body as u64;
    if msg.press != 0 && p.bodies.get(&id).is_none_or(|m| (m.x, m.y, m.z, m.press) != (msg.x, msg.y, msg.z, msg.press)) {
        p.animation.insert((id, IVec3::new(msg.x, msg.y, msg.z)), 1.0);
    }
    // ElevatorContraption.syncControlDisplays — при смене цели синхронизировать все кнопки.
    if p.bodies.get(&id).is_none_or(|old| old.target != msg.target || old.floors != msg.floors) {
        p.selected.retain(|k, _| k.0 != id);
    }
    p.bodies.insert(id, msg);
}

pub(crate) fn movement(id: u64, cell: IVec3, state: &str, partial: f32) -> ([f32; 3], Option<usize>) {
    let p = panels();
    let b = p.animation.get(&(id, cell)).copied().unwrap_or_default() * (1.0 - partial * 0.125);
    let shift = button_axis(state) * (-b as f64 / 24.0);
    let stage = p
        .bodies
        .get(&id)
        .filter(|m| m.bottom <= m.top)
        .map(|_| (p.indicators.get(&id).copied().unwrap_or_default().rem_euclid(360.0) / 45.0) as usize % 8);
    (shift.as_vec3().to_array(), stage)
}

fn selected_index(p: &Panels, m: &PanelMsg, cell: IVec3) -> Option<usize> {
    let last = m.floors.len().checked_sub(1)?;
    let index = p
        .selected
        .get(&(m.body as u64, cell))
        .copied()
        .unwrap_or_else(|| m.floors.binary_search(&m.target).unwrap_or_default());
    Some(index.min(last))
}

pub(crate) fn selection(id: u64, cell: IVec3) -> Option<(usize, i32)> {
    let p = panels();
    let m = p.bodies.get(&id)?;
    let idx = selected_index(&p, m, cell)?;
    Some((idx, m.floors[idx]))
}

fn aimed() -> Option<client::AimHit> {
    let hit = client::aimed()?;
    let state = client::cell_state(hit.body, hit.cell)?;
    (block_of(&state) == ID && (hit.local - hit.cell.as_dvec3()).distance(slot_offset(&state)) < SLOT_SCALE * 0.85).then_some(hit)
}

fn next_floor(idx: usize, n: usize, dy: f64) -> usize {
    (idx as f64 + dy.abs().ceil().copysign(dy)).clamp(0.0, n.saturating_sub(1) as f64) as usize
}

pub(crate) fn scroll(host: &dyn ClientHost, dy: f64) -> bool {
    let Some(hit) = aimed() else { return false };
    let Some((index, _)) = selection(hit.body, hit.cell) else { return false };
    let mut p = panels();
    let Some(n) = p.bodies.get(&hit.body).map(|m| m.floors.len()).filter(|n| *n > 0) else {
        return false;
    };
    let next = next_floor(index, n, dy);
    if next == index {
        return true;
    }
    p.selected.insert((hit.body, hit.cell), next);
    drop(p);
    createui::play(host, "create:scroll_value", hit.point, 1.0, 1.0 + 0.5 * next as f32 / n as f32);
    true
}

/// ContraptionControlsMovement.tick — плавный проход восьми положений стрелки.
fn indicator_step(angle: f32, direction: i32) -> f32 {
    if angle == 0.0 && direction != 0 {
        return 181.0 * direction.signum() as f32;
    }
    let below = if direction == 0 { angle > 0.0 } else { direction > 0 };
    let stage = (angle.rem_euclid(360.0) / 45.0) as usize;
    if direction == 0 && stage == 0 {
        return 0.0;
    }
    let delta = if stage == if below { 4 } else { 3 } { 2.25 } else { 33.75 };
    if below { angle + delta } else { angle - delta }
}

pub(crate) fn filter_id(host: &dyn Host, level: LevelRef, pos: IVec3) -> Option<String> {
    let data = host.block_entity(level, pos.to_array())?.data(host)?;
    Some(filter_of(host, &data)?.item().id(host).to_string())
}

pub(crate) fn filter_matrix((id, cell): (u64, IVec3), state: &str) -> Option<[f32; 16]> {
    use rapier3d_f64::glamx::{Mat4, Vec3};
    let (shift, stage) = movement(id, cell, state, crate::look::camera().1);
    if stage.is_some() {
        return None;
    }
    let origin = (slot_offset(state) - button_axis(state) * 0.07).as_vec3() + Vec3::from_array(shift);
    let m = Mat4::from_translation(origin)
        * Mat4::from_rotation_y((yrot(state) + 180.0).to_radians())
        * Mat4::from_rotation_x(67.5_f32.to_radians())
        * Mat4::from_scale(Vec3::splat(SLOT_SCALE as f32 * (1.0 + 1.0 / 64.0)));
    Some(m.to_cols_array())
}

/// `ElevatorFloorSelection`: что написано на кнопке пульта лифта.
struct FloorSign {
    short: String,
    long: String,
    /// Выбран этаж, куда едет кабина (`targetYEqualsSelection`).
    current: bool,
}

/// Пульт на теле: нажатие, стрелка и надпись этажа (`ContraptionControlsMovement.tickFloorSelection`).
fn moving(host: &dyn ClientHost, body: u64, cell: IVec3, partial: f32) -> (f32, Option<usize>, Option<FloorSign>) {
    let p = panels();
    let b = p.animation.get(&(body, cell)).copied().unwrap_or_default() * (1.0 - partial * 0.125);
    let Some(m) = p.bodies.get(&body).filter(|m| m.bottom <= m.top) else { return (b, None, None) };
    let stage = (p.indicators.get(&body).copied().unwrap_or_default().rem_euclid(360.0) / 45.0) as usize % 8;
    let sign = match selected_index(&p, m, cell) {
        None => FloorSign { short: "X".into(), long: "No Floors".into(), current: true },
        Some(i) => {
            let y = m.floors[i];
            let long = if (m.bottom..=m.top).contains(&y) {
                m.long.get(i).cloned().unwrap_or_default()
            } else {
                host.translate("create.contraption.controls.floor_unreachable").unwrap_or_default()
            };
            FloorSign { short: m.short.get(i).cloned().unwrap_or_default(), long, current: y == m.target }
        }
    };
    (b, Some(stage), Some(sign))
}

/// `ContraptionControlsRenderer.renderInContraption`: имя этажа и описание на кнопке.
fn draw_floor(host: &dyn ClientHost, draw: &mut dyn mod_api::BlockEntityDrawContext, pos: IVec3, state: &str, pressed: f32, f: &FloorSign) {
    let Some(camera) = host.camera() else { return };
    let near = DVec3::from_array(camera.position).distance_squared(pos.as_dvec3() + 0.5);
    // `DyeHelper.getDyeColors`: белый и оранжевый.
    let (bright, dark) = crate::nixie::dye_colors(if f.current { "white" } else { "orange" });
    let flicker = crate::nixie::flicker(pos.x as u32 ^ (pos.z as u32) << 16);
    let lit = crate::nixie::mix(bright, dark, flicker / 4.0);
    let depth = -pressed / 24.0;
    let plain = |s: &str| {
        let mut style = mod_api::text::TextStyle::default();
        style.italic = Some(false);
        style.bold = Some(false);
        Text::literal(s).with_style(style)
    };
    draw.push();
    draw.rotate_about([0.0, 1.0, 0.0], yrot(state), [0.5; 3]);
    draw.translate([0.275 + 0.125, 1.0 + 2.0 / 16.0, 0.5]);
    // `Direction.WEST`: вокруг −X.
    draw.rotate_about([-1.0, 0.0, 0.0], 67.5, [0.0; 3]);
    if !f.short.trim().is_empty() && near < 100.0 {
        let text = plain(&f.short);
        let actual = draw.text_width(&text).unwrap_or(0.0);
        let width = actual.max(12.0);
        let scale = 1.0 / (5.0 * (width - 0.5));
        draw.push();
        draw.translate([0.0, 0.15, depth - 0.25]);
        draw.scale([scale, -scale, scale]);
        draw.translate([((width - actual).max(0.0) / 2.0).floor(), (width - 8.0) / 2.0, 0.0]);
        let _ = draw.text(&text, [0.0, 0.0], lit, true, None);
        draw.translate([0.5, 0.5, -1.0 / 16.0]);
        let _ = draw.text(&text, [0.0, 0.0], crate::nixie::mix(dark, 0, 0.35), true, None);
        draw.pop();
    }
    if !f.long.trim().is_empty() && near < 20.0 {
        let text = plain(&f.long);
        let actual = draw.text_width(&text).unwrap_or(0.0);
        let width = actual.max(55.0);
        let scale = 1.0 / (3.0 * (width - 0.5));
        draw.push();
        draw.translate([-0.0635, 0.06, depth - 0.25]);
        draw.scale([scale, -scale, scale]);
        draw.translate([((width - actual).max(0.0) / 2.0).floor(), (width - 8.0) / 2.0, 0.0]);
        let _ = draw.text(&text, [0.0, 0.0], lit, true, None);
        draw.pop();
    }
    draw.pop();
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn enable_one_after_disabling_all() {
        let mut c = Contraption::default();
        c.actors.extend(["create:mechanical_drill".to_string(), "create:mechanical_roller".to_string()]);
        assert!(toggle_actor(&mut c, &Target::All));
        assert!(!toggle_actor(&mut c, &Target::Item("create:mechanical_drill".into())));
        assert!(c.disabled == [Target::Item("create:mechanical_roller".into())]);
        assert!(!toggle_actor(&mut c, &Target::Item("create:mechanical_roller".into())));
        assert!(c.disabled.is_empty());
        assert!(toggle_actor(&mut c, &Target::Item("create:mechanical_drill".into())));
        assert!(toggle_actor(&mut c, &Target::All));
        assert!(c.disabled == [Target::All]);
        assert!(!toggle_actor(&mut c, &Target::All));
        assert!(c.disabled.is_empty());
    }

    #[test]
    fn wheel_rounds_away_and_stays_in_column() {
        assert_eq!(next_floor(0, 3, 0.2), 1);
        assert_eq!(next_floor(2, 3, -0.2), 1);
        assert_eq!(next_floor(1, 3, 3.0), 2);
        assert_eq!(next_floor(1, 3, -1.1), 0);
        assert_eq!(next_floor(0, 0, 1.0), 0);
    }
    #[test]
    fn arrow_returns_to_zero_after_either_direction() {
        for d in [-1, 1] {
            let mut angle = indicator_step(0.0, d);
            assert_eq!(angle, 181.0 * d as f32);
            for _ in 0..32 {
                angle = indicator_step(angle, d);
            }
            for _ in 0..48 {
                angle = indicator_step(angle, 0);
            }
            assert_eq!(angle, 0.0);
        }
    }
}
