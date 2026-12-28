//! Настройки блоков (Create 6.0.10, MIT): ValueSettingsBehaviour, FilteringBehaviour,
//! SidedFilteringBehaviour, ScrollValueBehaviour, ScrollOptionBehaviour,
//! KineticScrollValueBehaviour, BrassDiodeScrollValueBehaviour (`writeToClipboard`,
//! `readFromClipboard`, `onShortInteract`), BrassDiodeBlockEntity (`Inverted`),
//! DeployerFilterSlot, SawFilterSlot, BasinValueBox. Буфер обмена — в `clipboard.rs`.
use super::*;
use mod_api::{Compound, ItemStack, LivingRef, Tag};

/// Копируемая настройка блока.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum What {
    /// `FilteringBehaviour`.
    Filter,
    /// `KineticScrollValueBehaviour`.
    Speed,
    /// `BrassDiodeScrollValueBehaviour`.
    Timings,
    /// `BrassDiodeBlockEntity`.
    Inverted,
    /// `ChassisScrollValueBehaviour`.
    Chassis,
    /// `ScrollOptionBehaviour`: имя перечисления Java.
    Mode(&'static str),
    /// `ScrollValueBehaviour`: размер стопки, жёсткость, угол ручки.
    Value,
    /// `LinkBehaviour`.
    Link,
    /// Число блока аддона (`api::values::Amount`).
    Amount(&'static str),
    /// Данные блока аддона (`api::clipboard`).
    Addon(&'static str),
}

impl What {
    /// `getClipboardKey`.
    pub(crate) fn key(self) -> &'static str {
        match self {
            What::Filter => "Filtering",
            What::Speed => "Speed",
            What::Timings => "Timings",
            What::Inverted => "Block",
            What::Chassis => "Chassis",
            What::Mode(k) => k,
            What::Value => "Settings",
            What::Link => "Frequencies",
            What::Amount(name) => name,
            What::Addon(name) => name,
        }
    }
}

/// Что у блока копируется; None — ничего похожего у него нет, клик идёт дальше.
pub(crate) fn of(state: &str) -> Option<&'static [What]> {
    use What::*;
    let block = kinetics::block_of(state);
    Some(match block {
        crate::redlink::LINK => &[Link],
        // `FactoryPanelBehaviour`: клик забирает, но не копируется.
        crate::factory::GAUGE => &[],
        "create:creative_motor" | crate::kinetic_milestones::CONTROLLER => &[Speed],
        crate::transport::SMART_CHUTE
        | crate::hatch::HATCH
        | crate::creative::CRATE
        | crate::detector::OBS
        | crate::detector::SWITCH
        | crate::fluids::SMART
        | crate::controls::ID
        | crate::railway::operations::OBSERVER
        | crate::deployer::DEPLOYER
        | crate::sawing::SAW
        | crate::processing::BASIN => &[Filter],
        crate::tunnel::BRASS => &[Filter, Mode("SelectionMode")],
        crate::arm::ARM => &[Mode("SelectionMode")],
        crate::roller::ID => &[Filter, Mode("RollingMode")],
        bearing::MECHANICAL => &[Mode("RotationMode")],
        bearing::WINDMILL | crate::engine::ID => &[Mode("RotationDirection")],
        bearing::CLOCKWORK => &[Mode("ClockHands")],
        bearing::PISTON | bearing::STICKY_PISTON | bearing::PULLEY => &[Mode("MovementMode")],
        crate::cart::ASSEMBLER => &[Mode("CartMovementMode")],
        crate::ejector::EJECTOR | crate::wheel::MOUNT => &[Value],
        _ if crate::valve::is_handle(block) => &[Value],
        _ if crate::contraption::is_chassis(block) => &[Chassis],
        _ if crate::redstone::is_brass(block) => &[Timings, Inverted],
        _ if crate::transport::is_brass(block) || crate::shop::cloth(block) => &[Filter],
        _ => return addon(block),
    })
}

/// Настройки блока аддона; список на имя собирается один раз.
fn addon(block: &str) -> Option<&'static [What]> {
    static SETS: std::sync::Mutex<Vec<&'static [What]>> = std::sync::Mutex::new(Vec::new());
    if crate::api::values::set(block).is_some() {
        return Some(&[What::Mode("Settings")]);
    }
    let what: Vec<What> = [
        crate::api::filters::has(block).then_some(What::Filter),
        crate::api::links::of(block).is_some().then_some(What::Link),
        crate::api::clipboard::name(block).map(What::Addon),
        // Общее имя с `api::clipboard`: числа уже перенёс он.
        crate::api::values::amount(block).filter(|a| crate::api::clipboard::name(block) != Some(a.clipboard)).map(|a| What::Amount(a.clipboard)),
        crate::api::values::amount(block).and_then(|a| a.time.as_ref()).filter(|t| t.inverts).map(|_| What::Inverted),
    ]
    .into_iter()
    .flatten()
    .collect();
    if what.is_empty() {
        return None;
    }
    let mut sets = SETS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(set) = sets.iter().find(|s| **s == what) {
        return Some(set);
    }
    let set: &'static [What] = Box::leak(what.into_boxed_slice());
    sets.push(set);
    Some(set)
}

/// `readFromClipboard(..., simulate = true)`: подойдёт ли скопированное.
pub(crate) fn fits(what: What, tag: Option<&Tag>) -> bool {
    let Some(tag) = tag else { return false };
    let has = |k: &str| tag.get(k).is_some();
    match what {
        What::Filter => has("Filter"),
        What::Inverted => has("Inverted"),
        What::Link => has("First") && has("Last"),
        What::Addon(_) => true,
        _ => has("Value") && has("Row"),
    }
}

fn int(tag: &Tag, k: &str) -> Option<i32> {
    match tag.get(k) {
        Some(Tag::Int(v)) => Some(*v),
        Some(Tag::Byte(v)) => Some(*v as i32),
        _ => None,
    }
}

/// Знаковое число ↔ ряд и значение (`KineticScrollValueBehaviour`, ручка вентиля).
fn signed_row(v: i32) -> (i32, i32) {
    (if v < 0 { 0 } else { 1 }, v.abs())
}

fn from_row(row: i32, value: i32) -> i32 {
    if row == 0 { -value.max(1) } else { value.max(1) }
}

/// Ключ данных фильтра у блоков, где он лежит отдельным полем `Filter`.
pub(crate) fn plain_key(block: &str) -> Option<&'static str> {
    Some(match block {
        crate::hatch::HATCH => crate::hatch::KEY,
        crate::creative::CRATE => crate::creative::KEY,
        crate::detector::OBS | crate::detector::SWITCH => crate::detector::FILTER,
        crate::fluids::SMART => crate::pipes::FILTER,
        _ if crate::api::filters::has(block) => crate::api::filters::KEY,
        _ => return None,
    })
}

/// `FilteringBehaviour.getFilter(side)`.
fn filter_of(host: &dyn Host, level: LevelRef, dim: &str, pos: IVec3, state: &str, side: IVec3) -> Option<ItemStack> {
    let block = kinetics::block_of(state);
    match block {
        crate::deployer::DEPLOYER => return crate::deployer::filter_stack(dim, pos),
        crate::sawing::SAW => return crate::sawing::filter_stack(dim, pos),
        crate::processing::BASIN => return crate::processing::filter_stack(dim, pos),
        crate::tunnel::BRASS => return crate::tunnel::filter_stack(dim, pos, side),
        crate::roller::ID => return crate::roller::settings(host, level, pos)?.filter,
        _ => {}
    }
    let nbt = host.block_entity(level, pos.to_array())?.data(host)?;
    if let Some(key) = plain_key(block) {
        return crate::hatch::filter_in(host, &nbt, key);
    }
    match block {
        crate::controls::ID => crate::controls::filter_of(host, &nbt),
        crate::railway::operations::OBSERVER => crate::railway::operations::filter_stack(host, &nbt),
        _ if crate::shop::cloth(block) => crate::shop::price_stack(host, &nbt),
        _ => crate::transport::smart_stack(host, block, &nbt),
    }
}

/// `FilteringBehaviour.setFilter`; false — предмет не подходит.
fn put_filter(host: &mut dyn ServerHost, level: LevelRef, dim: &str, pos: IVec3, state: &str, side: IVec3, f: Option<ItemStack>) -> bool {
    let block = kinetics::block_of(state);
    match block {
        crate::deployer::DEPLOYER => crate::deployer::put_filter(dim, pos, f),
        crate::sawing::SAW => crate::sawing::put_filter(dim, pos, f),
        crate::processing::BASIN => crate::processing::put_filter(dim, pos, f),
        crate::tunnel::BRASS => crate::tunnel::put_filter(dim, pos, side, f),
        crate::roller::ID => return crate::roller::put_filter(host, level, pos, f),
        crate::controls::ID => return crate::controls::put_filter(host, level, pos, f),
        crate::railway::operations::OBSERVER => crate::railway::operations::put_filter(host, level, pos, f.as_ref()),
        _ => {
            if let Some(key) = plain_key(block) {
                if f.as_ref().is_some_and(|f| !crate::api::filters::accepts(&*host, block, f)) {
                    return false;
                }
                if let Some(be) = host.block_entity(level, pos.to_array()) {
                    crate::hatch::save(host, be, pos, key, f.as_ref());
                }
            } else if crate::shop::cloth(block) {
                crate::shop::put_price(host, level, pos, f.as_ref());
            } else {
                crate::transport::put_smart(host, level, pos, block, f);
            }
        }
    }
    true
}

/// Короткий клик по окошку времени аддона.
pub(crate) fn addon_click(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, player: PlayerRef) {
    let state = crate::transport::state_at(&*host, level, pos);
    let time = crate::api::values::amount(kinetics::block_of(&state)).and_then(|a| a.time.as_ref());
    let Some(click) = time.and_then(|t| t.click) else { return };
    if player.may_build(&*host) == Some(true) && player.is_spectator(&*host) == Some(false) {
        click(host, level, pos.to_array(), player);
    }
}

/// `writeToClipboard` каждой настройки блока.
pub(crate) fn copy(host: &dyn Host, level: LevelRef, dim: &str, pos: IVec3, state: &str, side: IVec3) -> Compound {
    let mut out = Compound::new();
    for &w in of(state).unwrap_or_default() {
        let mut c = Compound::new();
        let row = match w {
            What::Filter => {
                let f = filter_of(host, level, dim, pos, state, side).and_then(|s| s.to_nbt(host)).unwrap_or_default();
                c.insert("Filter".into(), Tag::Compound(f));
                if crate::shop::cloth(kinetics::block_of(state)) {
                    crate::shop::price_amount(host, level, pos).map(|n| (0, n))
                } else {
                    crate::transport::smart_amount(host, level, pos, state)
                }
            }
            What::Speed => kinetics::parse(state).map(|n| signed_row(n.rpm)),
            What::Timings => crate::redstone::interval(dim, pos).map(crate::redstone::value_settings),
            What::Inverted => {
                c.insert("Inverted".into(), Tag::Byte((kinetics::prop(state, "inverted") == Some("true")) as i8));
                None
            }
            What::Chassis => bearing::mode_of(state).map(|(_, i)| (0, i as i32 + 1)),
            What::Mode("RollingMode") => crate::roller::settings(host, level, pos).map(|s| (0, s.mode as i32)),
            What::Mode(_) => bearing::mode_of(state).map(|(_, i)| (0, i as i32)),
            What::Value => match kinetics::block_of(state) {
                crate::ejector::EJECTOR => crate::ejector::batch_of(dim, pos).map(|v| (0, v)),
                crate::wheel::MOUNT => crate::wheel::strength_of(dim, pos).map(|v| (0, v)),
                _ => crate::valve::angle_of(dim, pos).map(signed_row),
            },
            What::Amount(_) => (|| {
                let set = crate::api::values::amount(kinetics::block_of(state))?;
                let v = crate::api::values::stored(&host.block_entity(level, pos.to_array())?.data(host)?, set, set.key_at(state, side.to_array()));
                Some(if set.time.is_some() { set.cell(v) } else { (i32::from(set.above.is_some() && v >= 0), v.abs()) })
            })(),
            What::Addon(name) => {
                let be = host.block_entity(level, pos.to_array());
                if let Some(t) = be.and_then(|be| crate::api::clipboard::copy(host, kinetics::block_of(state), be)) {
                    out.insert(name.into(), t);
                }
                continue;
            }
            What::Link => {
                if let Some(t) = crate::redlink::clipboard_copy(host, level, pos.to_array()) {
                    out.insert(w.key().into(), t);
                }
                continue;
            }
        };
        if let Some((row, value)) = row {
            c.insert("Value".into(), Tag::Int(value));
            c.insert("Row".into(), Tag::Int(row));
        }
        if !c.is_empty() {
            out.insert(w.key().into(), Tag::Compound(c));
        }
    }
    out
}

/// `readFromClipboard` каждой настройки блока; true — хоть одна подошла.
pub(crate) fn paste(host: &mut dyn ServerHost, level: LevelRef, player: PlayerRef, pos: IVec3, side: IVec3, copied: &Tag) -> bool {
    let Some(dim) = level.dimension().id(&*host) else { return false };
    let mut any = false;
    let start = crate::transport::state_at(&*host, level, pos);
    for &w in of(&start).unwrap_or_default() {
        let Some(tag) = copied.get(w.key()) else { continue };
        let state = crate::transport::state_at(&*host, level, pos);
        let pair = int(tag, "Row").zip(int(tag, "Value"));
        let set = |host: &mut dyn ServerHost, kind: u8, value: i32| {
            create::apply_value(host, &dim, level, player, pos, plot::seen_center(pos), kind, value);
        };
        match (w, pair) {
            (What::Addon(_), _) => {
                // A nameplate's text belongs to the first of its row.
                let at = if crate::simulated::nameplate::is_plate(kinetics::block_of(&state)) {
                    let Some(first) = crate::simulated::nameplate::target(&*host, level, pos) else { continue };
                    first
                } else {
                    pos
                };
                let Some(be) = host.block_entity(level, at.to_array()) else { continue };
                any |= crate::api::clipboard::paste(host, kinetics::block_of(&state), be, tag);
            }
            (What::Amount(_), Some((row, v))) => {
                let set = crate::api::values::amount(kinetics::block_of(&state));
                let v = if let Some(set) = set.filter(|a| a.time.is_some()) { set.value((row, v)) } else { v };
                let signed = set.is_some_and(|a| a.above.is_some() && row == 0);
                create::apply_amount(host, &dim, level, player, pos, plot::seen_center(pos), side, if signed { -v } else { v });
                any = true;
            }
            (What::Link, _) => any |= crate::redlink::clipboard_paste(host, level, pos.to_array(), tag),
            (What::Inverted, _) => {
                let Some(v) = int(tag, "Inverted") else { continue };
                let new = plotsrv::with_prop(&state, "inverted", if v != 0 { "true" } else { "false" });
                if new != state {
                    create::set_state_pub(host, &dim, pos.to_array(), &new);
                }
                any = true;
            }
            (What::Filter, _) => any |= paste_filter(host, level, &dim, player, pos, &state, side, tag, pair),
            (_, None) => {}
            (What::Speed, Some((row, v))) => {
                set(host, createui::UI_RPM, from_row(row, v));
                any = true;
            }
            (What::Timings, Some((row, v))) => {
                set(host, createui::UI_DIODE, row.clamp(0, 2) * 100 + v.clamp(0, 99));
                any = true;
            }
            (What::Chassis, Some((_, v))) => {
                set(host, createui::UI_MODE, v.clamp(1, 16) - 1);
                any = true;
            }
            (What::Mode(_), Some((_, v))) => {
                // `ScrollValueBehaviour.setValue`: в границах перечисления.
                let max = if kinetics::block_of(&state) == crate::roller::ID {
                    crate::roller::MODES.values.len()
                } else {
                    bearing::mode_of(&state).map_or(1, |(s, _)| s.values.len())
                };
                set(host, createui::UI_MODE, v.clamp(0, max as i32 - 1));
                any = true;
            }
            (What::Value, Some((row, v))) => {
                match kinetics::block_of(&state) {
                    crate::ejector::EJECTOR => set(host, createui::UI_BATCH, v.clamp(0, createui::BATCH_MAX)),
                    crate::wheel::MOUNT => set(host, createui::UI_STRENGTH, v),
                    _ => set(host, createui::UI_RPM, from_row(row, v)),
                }
                any = true;
            }
        }
    }
    any
}

/// Предмет-фильтр в инвентаре (`readFromClipboard`: сперва без своих данных).
fn take_filter_item(host: &mut dyn ServerHost, player: PlayerRef, id: &str) -> bool {
    let slots = player.inventory_slots(&*host).unwrap_or_default();
    let found = [true, false].into_iter().find_map(|plain| {
        slots.iter().find(|(_, s)| s.item().id(&*host) == id && is_plain(&*host, s) == plain).cloned()
    });
    let Some((slot, s)) = found else { return false };
    let rest = if s.count() <= 1 { None } else { s.shrink(1) };
    player.set_inventory_slot(host, slot, rest).is_ok()
}

/// `isComponentsPatchEmpty`.
fn is_plain(host: &dyn Host, s: &ItemStack) -> bool {
    ItemStack::new(s.item(), s.count()).is_some_and(|p| p.same_components(s)) || !crate::filters::is_filter_item(host, s)
}

fn give(host: &mut dyn ServerHost, player: PlayerRef, s: ItemStack) {
    if player.give_stack(host, s.clone()).is_err() {
        let _ = player.drop_stack(host, s, false);
    }
}

pub(crate) fn deny(host: &mut dyn ServerHost, level: LevelRef, player: PlayerRef) {
    let at = player.entity().position(&*host).unwrap_or_default();
    crate::sounds::play(host, level, "create:deny", at, mod_api::SoundSource::Players, 1.0, 1.0);
}

#[allow(clippy::too_many_arguments)]
fn paste_filter(host: &mut dyn ServerHost, level: LevelRef, dim: &str, player: PlayerRef, pos: IVec3, state: &str, side: IVec3, tag: &Tag, pair: Option<(i32, i32)>) -> bool {
    let cloth = crate::shop::cloth(kinetics::block_of(state));
    // `TableClothFilteringBehaviour.mayInteract`: только хозяин.
    if cloth && !crate::shop::owns(&*host, level, pos, player) {
        return false;
    }
    let mut upstream = false;
    if let Some((row, value)) = pair {
        if cloth && crate::shop::price_amount(&*host, level, pos).is_some() {
            crate::shop::set_price(host, level, pos, player, Some(value));
            upstream = true;
        } else if crate::transport::smart_amount(&*host, level, pos, state).is_some() {
            crate::transport::smart_set_amount(host, level, pos, player, row, value);
            upstream = true;
        }
    }
    let Some(Tag::Compound(saved)) = tag.get("Filter") else { return upstream };
    let copied = ItemStack::from_nbt(&*host, saved).filter(|s| s.count() > 0 && s.item().id(&*host) != "minecraft:air");
    let creative = player.is_creative(&*host).unwrap_or(false);
    let old = filter_of(&*host, level, dim, pos, state, side);
    let refund = old.filter(|o| !creative && crate::filters::is_filter_item(&*host, o));
    if let Some(c) = copied.as_ref().filter(|c| !creative && crate::filters::is_filter_item(&*host, c)) {
        let id = c.item().id(&*host);
        let same = refund.as_ref().is_some_and(|r| r.item().id(&*host) == id);
        if !same && !take_filter_item(host, player, &id) {
            let mut white = mod_api::text::TextStyle::default();
            white.color = Some("white".into());
            let mut red = mod_api::text::TextStyle::default();
            red.color = Some("red".into());
            let name = mod_api::Text::translate(format!("item.{}", id.replace(':', ".")), vec![]).with_style(white);
            let _ = player.action_bar(host, mod_api::Text::translate("create.logistics.filter.requires_item_in_inventory", vec![name]).with_style(red));
            deny(host, level, player);
            return false;
        }
        if let Some(r) = refund.filter(|_| !same) {
            give(host, player, r);
        }
        put_filter(host, level, dim, pos, state, side, copied);
        return true;
    }
    if let Some(r) = refund {
        give(host, player, r);
    }
    put_filter(host, level, dim, pos, state, side, copied)
}

/// `FilteringBehaviour.onShortInteract` активатора, пилы и чаши.
pub(crate) fn short_interact(host: &mut dyn ServerHost, level: LevelRef, dim: &str, pos: IVec3, player: PlayerRef) {
    let state = crate::transport::state_at(&*host, level, pos);
    if !boxed(kinetics::block_of(&state)) || player.entity().is_shift_key_down(&*host).unwrap_or(false) || !player.may_build(&*host).unwrap_or(true) {
        return;
    }
    let living = LivingRef::new(player.entity());
    let held = living.hand_item(&*host, Hand::Main).filter(|s| s.count() > 0 && s.item().id(&*host) != "minecraft:air");
    if held.as_ref().is_some_and(|s| matches!(s.item().id(&*host).as_str(), "create:wrench" | "create:mechanical_arm")) {
        return;
    }
    let creative = player.is_creative(&*host).unwrap_or(false);
    if let Some(old) = filter_of(&*host, level, dim, pos, &state, IVec3::ZERO).filter(|o| crate::filters::is_filter_item(&*host, o)) {
        let has = creative && player.inventory_slots(&*host).unwrap_or_default().iter().any(|(_, s)| s.same_item(&old) && s.same_components(&old));
        if !has {
            give(host, player, old);
        }
    }
    let item = held.as_ref().is_some_and(|s| crate::filters::is_filter_item(&*host, s));
    let filter = held.as_ref().and_then(|s| {
        let mut c = s.clone();
        c.set_count(1).ok()?;
        Some(c)
    });
    put_filter(host, level, dim, pos, &state, IVec3::ZERO, filter);
    if !creative && item && let Some(h) = held {
        // Рука могла измениться: прежний фильтр вернулся в инвентарь.
        let rest = if h.count() <= 1 { None } else { h.shrink(1) };
        let _ = living.set_hand_item(host, Hand::Main, rest);
    }
    let _ = level.play_sound(host, "minecraft:entity.item_frame.add_item", (pos.as_dvec3() + 0.5).to_array(), mod_api::SoundSource::Blocks, 0.25, 0.1);
}

/// `FilteringBehaviour.destroy`: предмет-фильтр выпадает.
pub(crate) fn drop_filter(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, filter: Option<ItemStack>) {
    if let Some(f) = filter.filter(|f| crate::filters::is_filter_item(&*host, f)) {
        let c = pos.as_dvec3() + 0.5;
        let _ = level.spawn_item(host, c.x, c.y, c.z, f, 10);
    }
}

/// Блоки, чьё окошко фильтра описано здесь.
pub(crate) fn boxed(block: &str) -> bool {
    matches!(block, crate::deployer::DEPLOYER | crate::sawing::SAW | crate::processing::BASIN)
}

/// Окошко фильтра активатора, пилы или чаши под прицелом: грань и середина в клетке.
pub(crate) fn filter_slot(state: &str, face: IVec3) -> Option<(IVec3, DVec3)> {
    let mid = DVec3::splat(0.5);
    match kinetics::block_of(state) {
        // `BasinValueBox`: voxelSpace(8, 12, 16.05) на боках.
        crate::processing::BASIN => (face.y == 0).then(|| (face, mid + DVec3::Y * 0.25 + face.as_dvec3() * (8.05 / 16.0))),
        crate::sawing::SAW => crate::sawing::filter_spot(state).map(|at| (IVec3::Y, at)),
        // `DeployerFilterSlot`: не по оси руки и не по оси вала, на 2/16 назад от руки.
        crate::deployer::DEPLOYER => {
            let facing = crate::machines::facing_vec(kinetics::prop(state, "facing")?)?;
            let axis = kinetics::parse(state)?.axis;
            let d = (0..3).find(|&i| face[i] != 0)?;
            (facing[d] == 0 && d != axis).then(|| (face, mid + face.as_dvec3() * (7.5 / 16.0) - facing.as_dvec3() / 8.0))
        }
        _ => None,
    }
}

/// Клиент: есть ли у блока фильтр.
pub(crate) fn client_has_filter(host: &dyn ClientHost, level: LevelRef, pos: IVec3) -> bool {
    let Some(nbt) = host.block_entity(level, pos.to_array()).and_then(|b| b.data(host)) else { return false };
    ["PbDeployerShow", "PbSawShow", "PbBasinShow"]
        .iter()
        .any(|k| matches!(nbt.get(&(*k).into()).and_then(|t| t.get("Filter")), Some(Tag::String(s)) if !s.to_string_lossy().is_empty()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_block_uses_original_clipboard_keys() {
        let keys = |s: &str| of(s).map(|v| v.iter().map(|w| w.key()).collect::<Vec<_>>());
        assert_eq!(keys("create:creative_motor[facing=north]"), Some(vec!["Speed"]));
        assert_eq!(keys("create:brass_tunnel[axis=x]"), Some(vec!["Filtering", "SelectionMode"]));
        assert_eq!(keys("create:mechanical_arm[ceiling=false]"), Some(vec!["SelectionMode"]));
        assert_eq!(keys("create:pulse_repeater[facing=north]"), Some(vec!["Timings", "Block"]));
        assert_eq!(keys("create:factory_gauge"), Some(vec![]));
        assert_eq!(keys("create:shaft[axis=x]"), None);
        assert_eq!(keys("minecraft:chest"), None);
    }

    #[test]
    fn simulated_paste_checks_the_same_fields() {
        let c = |v: Vec<(&'static str, Tag)>| Tag::compound(v);
        assert!(fits(What::Speed, Some(&c(vec![("Value", Tag::Int(4)), ("Row", Tag::Int(0))]))));
        assert!(!fits(What::Speed, Some(&c(vec![("Value", Tag::Int(4))]))));
        assert!(fits(What::Filter, Some(&c(vec![("Filter", Tag::Compound(Compound::new()))]))));
        assert!(!fits(What::Link, Some(&c(vec![("First", Tag::Int(1))]))));
        assert!(!fits(What::Value, None));
    }

    #[test]
    fn signed_values_survive_the_two_rows() {
        for v in [-256, -1, 1, 45, 256] {
            let (row, value) = signed_row(v);
            assert_eq!(from_row(row, value), v);
        }
    }

    #[test]
    fn deployer_box_skips_hand_and_shaft() {
        let s = "create:deployer[axis_along_first=false,facing=up]";
        let sides = [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z]
            .into_iter()
            .filter(|&f| filter_slot(s, f).is_some())
            .count();
        assert_eq!(sides, 2);
        let (_, at) = filter_slot("create:basin[facing=down]", IVec3::Z).unwrap();
        assert!((at - DVec3::new(0.5, 0.75, 0.5 + 8.05 / 16.0)).length() < 1e-9);
    }
}
