//! Create (MIT) — FilteredDetectorFilterSlot, FilteringBehaviour.
//! Складской люк Create (`create:item_hatch`). Порт `ItemHatchBlock`, `ItemHatchBlockEntity`,
//! `ItemHatchHandler` и `HatchFilterSlot` (Create, MIT): ПКМ кладёт предмет из руки в
//! хранилище, на котором люк висит, а с Shift — весь инвентарь, кроме панели быстрого доступа;
//! фильтр (`FilteringBehaviour`) ограничивает, что пройдёт. Короткий клик по окошку фильтра
//! (`FilteringBehaviour.onShortInteract`) — общий с творческим ящиком (`creative.rs`).

use super::*;
use mod_api::{
    BlockEntityPart, BlockEntitySubmitEvent, BlockEntityTickEvent, BlockEntityTickReply, BlockEntityTicksEvent, BlockPart, Compound, HostTransaction, InteractionResult, ItemResource,
    ItemStack, Tag, ITEMS,
};

use crate::{create, kinetics, transport};

pub(crate) const HATCH: &str = "create:item_hatch";
/// Фильтр люка в данных блок-сущности.
pub(crate) const KEY: &str = "PbItemHatch";
/// Через сколько тиков люк закрывается (`level.scheduleTick(pos, this, 10)`).
const CLOSE_DELAY: i64 = 10;

/// Когда закрыть открытый люк: (измерение, клетка) → время игры. Первая запланированная
/// проверка выигрывает, как повторный `scheduleTick` той же клетки.
static CLOSE_AT: LazyLock<Mutex<HashMap<(String, IVec3), i64>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

fn facing(state: &str) -> IVec3 {
    transport::facing_vec(state).unwrap_or(IVec3::NEG_Z)
}

/// `HatchFilterSlot.angle`: `AngleHelper.horizontalAngle(FACING)`.
fn angle(state: &str) -> f32 {
    transport::horizontal_angle(facing(state))
}

/// `HatchFilterSlot.getLocalOffset`: (8, 5.15, 9.5) / 16, повёрнуто по Y.
fn slot_offset(state: &str) -> DVec3 {
    let p = transport::rotate_centered_y(transport::voxel(8.0, 5.15, 9.5), angle(state));
    DVec3::new(p[0] as f64, p[1] as f64, p[2] as f64)
}

/// `HatchFilterSlot.getScale`: `0.5 · 0.965`.
const SLOT_SCALE: f64 = 0.5 * 0.965;

/// Направление `d` в системе слота, повёрнутое как блок (только по Y).
fn turn(d: DVec3, state: &str) -> DVec3 {
    let c = transport::rotate_centered_y([0.5, 0.5, 0.5], angle(state));
    let p = transport::rotate_centered_y([0.5 + d.x as f32, 0.5 + d.y as f32, 0.5 + d.z as f32], angle(state));
    DVec3::new((p[0] - c[0]) as f64, (p[1] - c[1]) as f64, (p[2] - c[2]) as f64)
}

/// Клиент: окошко фильтра под точкой `point` (клетка `pos`): середина окошка и две его
/// полуоси в мире (`HatchFilterSlot.rotate`: по Y на угол, затем по X на −45°).
pub(crate) fn filter_box(state: &str, pos: IVec3, point: [f64; 3]) -> Option<([f64; 3], [[f64; 3]; 2])> {
    if kinetics::block_of(state) != HATCH {
        return None;
    }
    let local = DVec3::from_array(point) - pos.as_dvec3();
    let offset = slot_offset(state);
    // `testHit`: ближе `scale / 2` к точке на 2 пикселя ниже середины.
    if local.distance(offset - DVec3::new(0.0, 0.125, 0.0)) >= SLOT_SCALE / 2.0 {
        return None;
    }
    let s = 45f64.to_radians();
    let half = SLOT_SCALE / 2.0;
    let u = turn(DVec3::X * half, state);
    let v = turn(DVec3::new(0.0, s.cos(), -s.sin()) * half, state);
    Some(((pos.as_dvec3() + offset).to_array(), [u.to_array(), v.to_array()]))
}

/// Фильтр люка (`FilteringBehaviour.filter`) из данных блок-сущности.
fn filter_of(host: &dyn Host, nbt: &Compound) -> Option<ItemStack> {
    filter_in(host, nbt, KEY)
}

/// Фильтр-окошко (`FilteringBehaviour.filter`) под ключом `key` данных блок-сущности.
pub(crate) fn filter_in(host: &dyn Host, nbt: &Compound, key: &str) -> Option<ItemStack> {
    let Some(Tag::Compound(c)) = nbt.get(&key.into()) else { return None };
    crate::filters::slot_load(host, c, "Filter")
}

/// Клиент: есть ли у люка `pos` фильтр.
pub(crate) fn client_has_filter(host: &dyn ClientHost, pos: IVec3) -> bool {
    let Some(level) = host.local_player().and_then(|p| p.entity().level(host)) else { return false };
    host.block_entity(level, pos.to_array()).and_then(|be| be.data(host)).is_some_and(|d| filter_of(host, &d).is_some())
}

pub(crate) fn save(host: &mut dyn ServerHost, be: mod_api::BlockEntityRef, pos: IVec3, key: &str, filter: Option<&ItemStack>) {
    let mut c = Compound::new();
    crate::filters::slot_save(&*host, &mut c, "Filter", filter);
    let mut data = Compound::new();
    data.insert(key.into(), Tag::Compound(c));
    if key == crate::detector::FILTER { data.insert("PbRescan".into(),Tag::Byte(1)); }
    let _ = be.merge_data(host, data);
    host.block_entity_sync(pos.to_array());
}

/// `FilteringBehaviour.onShortInteract`: фильтр — копия предмета из руки (предмет-фильтр
/// забирается из руки, прежний предмет-фильтр возвращается в инвентарь).
/// Для люка и творческого ящика (у каждого — свой ключ данных).
pub(crate) fn short_interact(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, player: mod_api::PlayerRef, side: IVec3) {
    let state = transport::state_at(&*host, level, pos);
    let block = kinetics::block_of(&state);
    let Some(key) = crate::valuesettings::key_at(&state, side) else { return };
    // `ValueSettingsInputHandler.canInteract`: не с Shift и не в приключении.
    if player.entity().is_shift_key_down(&*host).unwrap_or(false)
        || !player.may_build(&*host).unwrap_or(true)
    {
        return;
    }
    let Some(be) = host.block_entity(level, pos.to_array()) else { return };
    let old = be.data(&*host).and_then(|d| filter_in(&*host, &d, key));
    let living = mod_api::LivingRef::new(player.entity());
    let in_hand = living.hand_item(&*host, mod_api::Hand::Main).filter(|s| s.count() > 0 && s.item().id(&*host) != "minecraft:air");
    let held_id = in_hand.as_ref().map(|s| s.item().id(&*host).to_string()).unwrap_or_default();
    // `canShortInteract`.
    if held_id == "create:wrench" || held_id == "create:mechanical_arm" {
        return;
    }
    if in_hand.as_ref().is_some_and(|s| !crate::api::filters::accepts(&*host, block, s)) {
        let _ = player.action_bar(host, mod_api::Text::translate("create.logistics.filter.invalid_item", Vec::new()));
        crate::valuesettings::deny(host, level, player);
        return;
    }
    let creative = player.is_creative(&*host).unwrap_or(false);
    if let Some(old) = old.filter(|o| crate::filters::is_filter_item(&*host, o)) {
        let has = creative && player.inventory_slots(&*host).unwrap_or_default().iter().any(|(_, s)| s.same_item(&old) && s.same_components(&old));
        if !has && player.give_stack(host, old.clone()).is_err() {
            let _ = player.drop_stack(host, old, false);
        }
    }
    let apply_filter_item = in_hand.as_ref().is_some_and(|s| crate::filters::is_filter_item(&*host, s));
    let filter = in_hand.as_ref().and_then(|s| {
        let mut c = s.clone();
        if apply_filter_item {
            c.set_count(1).ok()?;
        }
        Some(c)
    });
    save(host, be, pos, key, filter.as_ref());
    if !creative && apply_filter_item && let Some(h) = in_hand {
        let rest = if h.count() <= 1 { None } else { h.shrink(1) };
        let _ = living.set_hand_item(host, mod_api::Hand::Main, rest);
    }
    let _ = level.play_sound(host, "minecraft:entity.item_frame.add_item", arr(pos.as_dvec3() + 0.5), mod_api::SoundSource::Blocks, 0.25, 0.1);
}

/// `Item.canFitInsideContainerItems`: ящики шалкера — нет.
fn fits_in_containers(id: &str) -> bool {
    !id.ends_with("shulker_box")
}

/// `ItemHandlerHelper.insertItemStacked`: сперва в слоты с тем же предметом, потом куда
/// войдёт. Сколько вошло.
fn insert_stacked(host: &mut dyn ServerHost, level: LevelRef, target: IVec3, stack: &ItemStack, simulate: bool) -> u32 {
    let Some(cap) = level.capability(host, &ITEMS, target.to_array(), None) else { return 0 };
    let res = ItemResource::of(stack);
    let want = stack.count();
    let stackable = host.max_stack_size(stack.item()).unwrap_or(64) > 1;
    let mut went = 0;
    let _ = host.transaction(|h, tx| {
        if stackable {
            for i in 0..cap.size(h) {
                if went >= want {
                    break;
                }
                let same = cap.amount(h, i) > 0 && cap.resource(h, i).is_some_and(|r| r.as_stack().same_item(stack) && r.as_stack().same_components(stack));
                if same {
                    went += cap.insert(h, tx, i, &res, want - went);
                }
            }
        }
        if went < want {
            went += cap.insert_any(h, tx, &res, want - went);
        }
        if simulate { Err::<(), ()>(()) } else { Ok(()) }
    });
    went
}

/// Клиент и сервер: заберёт ли люк этот клик (`ItemHatchBlock.useItemOn` + `ItemHatchHandler`:
/// и с Shift тоже), — при хранилище за люком; с Shift и ключом — нет (ключ снимает люк).
pub(crate) fn takes(state: &str, held: &str, sneaking: bool, has_target: bool) -> bool {
    kinetics::block_of(state) == HATCH && has_target && !(sneaking && held == "create:wrench")
}

/// Клиент: заберёт ли сервер клик по люку `pos` (за ним — блок-сущность).
pub(crate) fn client_takes(host: &dyn ClientHost, state: &str, pos: IVec3, held: &str, sneaking: bool) -> bool {
    if kinetics::block_of(state) != HATCH {
        return false;
    }
    let Some(level) = host.local_player().and_then(|p| p.entity().level(host)) else { return false };
    takes(state, held, sneaking, host.block_entity(level, (pos + facing(state)).to_array()).is_some())
}

/// `ItemHatchBlock.useItemOn` (основная рука). `None` — люк клик не берёт (нет хранилища
/// за ним или Shift с ключом), дальше идёт предмет.
pub(crate) fn click(host: &mut dyn ServerHost, click: &mod_api::BlockClick<'_>) -> Option<InteractionResult> {
    let dim = click.dimension.key().id().to_owned();
    let level = level_of(&*host, &dim)?;
    let pos = IVec3::from_array(click.pos);
    let state = transport::state_at(&*host, level, pos);
    if kinetics::block_of(&state) != HATCH {
        return None;
    }
    let player = host.player(click.player)?;
    let sneaking = player.entity().is_shift_key_down(&*host).unwrap_or(false);
    let held = click.stack.filter(|s| s.count() > 0).map(|s| s.item().id(&*host).to_string()).unwrap_or_default();
    let target = pos + facing(&state);
    let has_target = host.block_entity(level, target.to_array()).is_some() && level.capability(host, &ITEMS, target.to_array(), None).is_some();
    if !takes(&state, &held, sneaking, has_target) {
        return None;
    }
    let filter = host.block_entity(level, pos.to_array()).and_then(|be| be.data(&*host)).and_then(|d| filter_of(&*host, &d));
    let deposit_in_hand = !sneaking;
    let selected = player.selected_slot(&*host).unwrap_or(0) as u32;
    let slots = player.inventory_slots(&*host).unwrap_or_default();
    let mut failed = Vec::new();
    let mut any = false;
    for (i, item) in slots {
        if i >= 36 {
            continue;
        }
        if (i < 9) != deposit_in_hand {
            continue;
        }
        if deposit_in_hand && i != selected {
            continue;
        }
        if item.count() == 0 {
            continue;
        }
        let id = item.item().id(&*host).to_string();
        if id == "minecraft:air" || (!fits_in_containers(&id) && !crate::package::is_package(&*host, &item)) {
            continue;
        }
        if filter.is_some() && !crate::filters::test(&*host, level, filter.as_ref(), &item) {
            continue;
        }
        let fits = insert_stacked(host, level, target, &item, true);
        if fits == 0 {
            continue;
        }
        // `inventory.removeItem(i, n)`, затем настоящая вставка; что не вошло — обратно.
        let rest = if fits >= item.count() { None } else { item.clone().shrink(fits) };
        let _ = player.set_inventory_slot(host, i, rest);
        let mut extracted = item.clone();
        if extracted.set_count(fits).is_err() {
            continue;
        }
        let went = insert_stacked(host, level, target, &extracted, false);
        any = true;
        if went < fits
            && let Some(back) = extracted.shrink(went)
        {
            failed.push(back);
        }
    }
    for st in failed {
        if player.give_stack(host, st.clone()).is_err() {
            let _ = player.drop_stack(host, st, false);
        }
    }
    if !any {
        return Some(InteractionResult::Success);
    }
    // `AllSoundEvents.ITEM_HATCH`: открытие бочки и установка незерита.
    let c = arr(pos.as_dvec3() + 0.5);
    let _ = level.play_sound(host, "minecraft:block.barrel.open", c, mod_api::SoundSource::Blocks, 0.25, 1.4);
    let _ = level.play_sound(host, "minecraft:block.netherite_block.place", c, mod_api::SoundSource::Blocks, 0.75, 1.15);
    create::set_state_pub(host, &dim, pos.to_array(), &plotsrv::with_prop(&state, "open", "true"));
    if let Some(t) = level.game_time(&*host) {
        CLOSE_AT.lock().unwrap_or_else(|e| e.into_inner()).entry((dim.clone(), pos)).or_insert(t + CLOSE_DELAY);
    }
    let key = if deposit_in_hand { "create.item_hatch.deposit_item" } else { "create.item_hatch.deposit_inventory" };
    let _ = player.action_bar(host, mod_api::Text::translate(key, Vec::new()));
    Some(InteractionResult::Success)
}

struct Hatch;

#[mod_api::horizon_part]
impl BlockEntityPart for Hatch {
    fn block_entity_ticks(&self, _host: &dyn Host, e: &mut BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }

    /// `ItemHatchBlock.tick`: запланированная проверка — открытый люк закрывается.
    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut BlockEntityTickEvent<'_>) {
        *e.reply = BlockEntityTickReply::Unchanged;
        let dim = host.dimension().to_owned();
        let pos = IVec3::from_array(e.pos);
        let due = {
            let g = CLOSE_AT.lock().unwrap_or_else(|e| e.into_inner());
            g.get(&(dim.clone(), pos)).copied()
        };
        let Some(due) = due else { return };
        let Some(level) = level_of(&*host, &dim) else { return };
        if level.game_time(&*host).is_none_or(|t| t < due) {
            return;
        }
        CLOSE_AT.lock().unwrap_or_else(|e| e.into_inner()).remove(&(dim.clone(), pos));
        let state = transport::state_at(&*host, level, pos);
        if kinetics::block_of(&state) == HATCH && kinetics::prop(&state, "open") == Some("true") {
            create::set_state_pub(host, &dim, e.pos, &plotsrv::with_prop(&state, "open", "false"));
        }
    }

    fn block_entity_update_tag(&self, e: &mut mod_api::BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let t = e.entity.nbt.get(&KEY.into())?.clone();
        let mut c = Compound::new();
        c.insert(KEY.into(), t);
        Some(c)
    }

    /// `FilteringRenderer` с `HatchFilterSlot`: предмет фильтра на наклонной грани.
    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut BlockEntitySubmitEvent<'_>) {
        let Some(stack) = filter_of(host, &e.entity.nbt) else { return };
        let Some(level) = host.local_player().and_then(|p| p.entity().level(host)) else { return };
        let state = level.block_state(host, e.pos).and_then(|b| host.block_state_string(b)).unwrap_or_default();
        if kinetics::block_of(&state) != HATCH || !crate::createui::filter_near(host, e.pos) {
            return;
        }
        let id = stack.item().id(host).to_string();
        let block3d = crate::beltinv::item_is_3d(host, &id, stack.item());
        let draw = &mut *e.draw;
        draw.still();
        draw.push();
        draw.translate(slot_offset(&state).as_vec3().to_array());
        draw.rotate_about([0.0, 1.0, 0.0], angle(&state), [0.0; 3]);
        draw.rotate_about([1.0, 0.0, 0.0], -45.0, [0.0; 3]);
        // `ValueBoxRenderer.renderItemIntoValueBox`.
        let k = SLOT_SCALE as f32 * (if block3d { 1.0 } else { 0.5 } + 1.0 / 64.0);
        draw.scale([k; 3]);
        let z = (if block3d { 0.0 } else { -0.15 }) + transport::custom_z_offset(&id);
        draw.translate([0.0, 0.0, z]);
        draw.item(&stack, mod_api::ItemDisplayContext::Fixed, None, 0);
        draw.pop();
    }
}

#[mod_api::horizon_part]
impl BlockPart for Hatch {
    /// `getStateForPlacement`: только на боковую грань, лицом от неё; закрыт.
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<mod_api::BlockState>> {
        let s = level.state_string(e.state)?;
        if kinetics::block_of(&s) != HATCH {
            return None;
        }
        let face = create::direction_vec(e.context.face);
        if face.y != 0 {
            return Some(None);
        }
        let s = plotsrv::with_prop(&s, "facing", plotsrv::direction_name(-face));
        Some(level.block_state_id(&plotsrv::with_prop(&s, "open", "false")))
    }

    fn use_item_on(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseItemOnEvent<'_>) -> Option<InteractionResult> {
        if e.click.hand != mod_api::Hand::Main {
            return None;
        }
        click(host, e.click)
    }

    fn use_without_item(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        if e.click.hand != mod_api::Hand::Main {
            return None;
        }
        click(host, e.click)
    }

    /// `FilteringBehaviour.destroy`: предмет-фильтр выпадает.
    fn on_destroyed_by_player(&self, host: &mut dyn ServerHost, e: &mut mod_api::OnDestroyedByPlayerEvent<'_>) -> Option<bool> {
        let level = host.player(e.player)?.entity().level(&*host)?;
        let pos = IVec3::from_array(e.pos);
        let filter = host.block_entity(level, e.pos).and_then(|be| be.data(&*host)).and_then(|d| filter_of(&*host, &d));
        if let Some(f) = filter.filter(|f| crate::filters::is_filter_item(&*host, f)) {
            let c = pos.as_dvec3() + 0.5;
            let _ = level.spawn_item(host, c.x, c.y, c.z, f, 10);
        }
        None
    }
}

pub(crate) fn register(r: &mut dyn Registrar) {
    let ty = r.block_entity_type(HATCH).blocks(&[HATCH]).build();
    if let Err(e) = r.block_entity_part(&ty, Hatch) {
        eprintln!("physblock: складской люк не подключён: {e:?}");
    }
}
