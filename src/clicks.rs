//! Create (MIT) — MechanicalCrafterBlock.useItemOn.
//! Create (MIT) — RollerBlock.useItemOn, RollerBlockItem.place.
//! Create (MIT) — SequencedGearshiftBlock.useItemOn.
//! Create (MIT) — WhistleBlock.useItemOn, WhistleExtenderBlock.useItemOn.
//! Create (MIT) — SteamEngineBlock.useItemOn.
//! Create (MIT) — TableClothBlock, ShoppingListItem, PlacardBlock, DeskBellBlock, ThresholdSwitchBlock, RedstoneRequesterBlock, ItemVaultItem.
//! Клики предметом по блоку, которые забирает сервер.
//!
//! ПРАВИЛО: если серверный `use_item_on` (или `use_item_on_block`) съедает клик, а в руке может
//! быть блок, клиент обязан знать об этом заранее — иначе он предскажет установку блока из руки,
//! и блок на мгновение появится в мире (а сервер его тут же уберёт). Поэтому каждое такое
//! условие — одна функция-предикат, которую зовут и сервер (решая, брать ли клик), и
//! [`client_takes_click`] ниже. Новый серверный клик с предметом — новая строка здесь.

use super::*;
use mod_api::ClientHost;

/// Клиент: этот клик заберёт сервер — не предсказывать установку блока из руки.
/// Клиент: клик по складскому люку забирает сервер (и с Shift, до предмета в руке).
pub(crate) fn hatch_takes(host: &dyn ClientHost, click: &mod_api::BlockClick<'_>) -> bool {
    let Some(player) = host.local_player() else { return false };
    let Some(level) = player.entity().level(host) else { return false };
    let Some(state) = level.block_state(host, click.pos).and_then(|b| host.block_state_string(b)) else { return false };
    let held = click.stack.map(|st| st.item().id(host).as_str().to_owned()).filter(|id| id != "minecraft:air" && !id.is_empty()).unwrap_or_default();
    let sneaking = player.entity().is_shift_key_down(host).unwrap_or(false);
    crate::hatch::client_takes(host, &state, IVec3::from_array(click.pos), &held, sneaking)
}

pub(crate) fn client_takes_click(host: &mut dyn ClientHost, click: &mod_api::BlockClick<'_>) -> bool {
    if hatch_takes(host, click) {
        return true;
    }
    if let Some(p)=host.local_player() && click.stack.is_some_and(|s|s.item().id(host)==crate::clipboard::ID) && p.entity().is_shift_key_down(host)!=Some(true) && p.is_spectator(host)!=Some(true) && let Some(l)=p.level(host) && let Some(st)=l.block_state(host,click.pos).and_then(|s|host.block_state_string(s)) && crate::clipboard::copies(&st){return true;}
    if crate::redlink::client_takes_click(host, click) || crate::processing::client_takes_click(host, click) {
        return true;
    }
    let Some(player) = host.local_player() else { return false };
    let Some(level) = player.entity().level(host) else { return false };
    let Some(state) = level.block_state(host, click.pos).and_then(|b| host.block_state_string(b)) else { return false };
    let held = click.stack.map(|st| st.item().id(host).as_str().to_owned()).filter(|id| id != "minecraft:air" && !id.is_empty()).unwrap_or_default();
    let sneaking = player.entity().is_shift_key_down(host).unwrap_or(false);
    if crate::tree_fertilizer::takes(&*host, &state, &held) {
        if let Some(at) = level.block_state(&*host, click.pos) {
            crate::tree_fertilizer::spark(host, level, click.pos, at);
        }
        return true;
    }
    if crate::schematics::takes(&state,sneaking){crate::schematic_ui::remember(click.pos);return true;}
    if crate::toolbox::client_click(&state,sneaking,click.pos) { return true; }
    if crate::clipboard::client_click(host, click, &state, &held, sneaking) { return true; }
    if crate::worldshaper::takes(&held, sneaking) { if let Some(s)=click.stack { crate::worldshaper_ui::open(s,click.hand); } return true; }
    if held == crate::symmetry::ID && sneaking { if let Some(s)=click.stack { crate::symmetry_ui::open(s,click.hand); } return true; }
    let pos = IVec3::from_array(click.pos);
    let block = kinetics::block_of(&state);
    if crate::arm::wears_goggles(block,&held) { return true; }
    let face = IVec3::from_array(click.hit.face);
    if crate::decor::takes(host, player, level, pos, &state, &held, sneaking) { return true; }
    if crate::scaffold::takes(&state, &held) { return true; }
    if crate::wheelwood::takes(&*host, level, pos, &state, &held).is_some() { return true; }
    if crate::chute::takes(host, level, &state, &held, sneaking, pos, face) { return true; }
    if crate::brackets::takes(&state, &held) { return true; }
    if crate::girders::takes(host, level, player, &state, &held, sneaking, click) { return true; }
    if crate::copycats::takes(host, player, level, &state, click) { return true; }
    if crate::railway::operations::takes(&state, click.stack, &held, sneaking) {return true;}
    if kinetics::block_of(&state)==crate::railway::station::ID && !sneaking
        && crate::railway::operations::schedule::has_auto(host,level,pos) && !matches!(held.as_str(),"create:wrench"|"minecraft:filled_map")
    {return true;}
    if crate::create_bells::takes(host,level,player,&state,click) { return true; }
    if !sneaking && crate::steering::takes(host, level, pos, &state, &held) { return true; }
    if crate::elevator::takes_click(&state,&held,sneaking) { crate::elevator_ui::open(pos); return true; }
    if crate::railway::station::ui::click(host,pos,&state,&held,sneaking){return true}
    if crate::railway::operations::schedule::item_takes(&held,sneaking,click.hand) && let Some(s)=click.stack {
        crate::railway::operations::schedule::ui::open(host,s);
        return true;
    }
    if crate::backtank::client_takes(host, &state, sneaking) {
        return true;
    }
    if crate::simulated::client_click(host, &state, &held, sneaking, pos) {
        return true;
    }
    if crate::sequencer::takes(&state, &held, face) {
        crate::sequencer_ui::open(pos);
        return true;
    }
    if crate::vault::end_click(&state, &held, sneaking, face)
        && player.may_build(host).unwrap_or(true)
        && let Some(stack) = click.stack
    {
        let available = if player.is_creative(host).unwrap_or(false) { u32::MAX } else { stack.count() };
        if crate::vault::placement_layer(host, level, pos, &state, face, available).is_some() {
            return true;
        }
    }
    // Передатчик информации: окно (`DisplayLinkBlock.useWithoutItem` → `displayScreen`).
    if crate::displaylink::takes_click(&state, sneaking) {
        crate::displaylink::client_click(host, pos);
        return true;
    }
    if crate::detector::takes_click(&state, &held, sneaking, pos, click.hit.point) {
        crate::threshold_ui::open(pos);
        return true;
    }
    // Депо и метатель: клик сверху с предметом — положить на плиту.
    (click.hit.face == [0, 1, 0] && !held.is_empty() && held != "create:wrench" && matches!(block, crate::logistics::DEPOT | crate::ejector::EJECTOR))
        // На постройке — любой гранью и любым местом.
        || (!held.is_empty() && held != "create:wrench" && matches!(block, crate::logistics::DEPOT | crate::deployer::DEPLOYER) && kinetics::client_rides(pos))
        || create::encases(&state, &held).is_some()
        || crate::api::encasing::of(&state, &held).is_some()
        || crate::api::clicks::taken(&state, &held)
        || crate::pipes::encase_takes(&state, &held)
        || crate::valve::handle_takes(&state, &held, sneaking)
        || mech::belt_takes(&state, &held, sneaking)
        || (crate::beltcase::takes(&state, &held, sneaking) && player.may_build(host).unwrap_or(true))
        || crate::cart::rail_takes(&state, &held)
        || (!held.is_empty() && held != "create:wrench" && crate::deployer::hand_hit(&state, pos, click.hit.point))
        || crate::transport::filter_hit(&state, pos, click.hit.point)
        || crate::chainconv::takes_click(&state, &held)
        || crate::packager::takes_click(&state, &held)
        || crate::frogport::takes_click(&state, &held, sneaking)
        || crate::seat::takes_click(&state, sneaking)
        || crate::engine::takes(&state, &held)
        || crate::portable::takes(host, &state, &held)
        || crate::auger::takes(&state, &held)
        || crate::whistle::takes(&state, &held, sneaking)
        || crate::placard::takes(&state, &held, sneaking)
        || crate::requester::takes_click(&state, &held, sneaking)
        || crate::shop::takes(&state, &held, sneaking, click.hit.face == [0, -1, 0])
        || (!sneaking && crate::stocklink::is_linked_block(block) && crate::stocklink::is_linked_item(&held))
        || crate::factory::takes_click(&state, &held)
        || crate::nixie::takes_click(&state, &held, sneaking)
        || crate::railway::takes(host, &state, click.stack, click.hand)
        || crate::sliding_doors::takes(&state, &held, sneaking)
        || crate::controls::takes_click(&state, &held, sneaking)
        || crate::roller::takes(&held)
        || crate::lectern::takes_click(&state)
        || crate::crafter::takes(&state, &held, sneaking, face)
        || crate::flapdisplay::takes_click(&state, &held, sneaking)
        || crate::burner::takes_click(host, &state, &held)
        || click.stack.is_some_and(|s| crate::balloon::takes_click(host, &state, s))
        || crate::stockticker::takes_click(&state, &held)
        || crate::fluids::bucket_takes(&state, &held)
        || (held != "create:wrench" && crate::fluids::drain_takes(host, &state, click.stack))
        || crate::wheel::takes_click(&state, IVec3::from_array(click.hit.face), &held)
        || (crate::redstone::takes_click(&state, &held, sneaking) && player.may_build(host).unwrap_or(true))
}

/// Клиент: ПКМ по клетке тела с блоком `state` заберёт сервер (а не поставит блок из руки).
/// `pos` и `point` — в сетке тела. Блоки Create и аддонов — всегда: у них свои клики.
pub(crate) fn body_takes(host: &dyn ClientHost, state: &str, held: &str, sneaking: bool, pos: IVec3, point: DVec3) -> bool {
    let block = kinetics::block_of(state);
    if crate::arm::wears_goggles(block,held) { return true; }
    let local = point - pos.as_dvec3() - DVec3::splat(0.5);
    let face = if local.x.abs() > local.z.abs() { IVec3::X * local.x.signum() as i32 } else { IVec3::Z * local.z.signum() as i32 };
    let _ = host;
    crate::tree_fertilizer::takes(host, state, held)
        || crate::schematics::takes(state,sneaking) || crate::clipboard::takes(state, held, sneaking, true)
        || crate::worldshaper::takes(held, sneaking)
        || crate::sliding_doors::takes(state, held, sneaking)
        || crate::controls::takes_click(state, held, sneaking)
        || crate::decor::trapdoor_click(state, held, sneaking)
        || crate::scaffold::takes(state, held)
        || crate::brackets::takes(state, held)
        || crate::copycats::is_copycat(state)
        || crate::girders::is_girder(state)
        || crate::api::known(state)
        || create::encases(state, held).is_some()
        || crate::api::encasing::of(state, held).is_some()
        || crate::api::clicks::taken(state, held)
        || crate::sequencer::takes(state, held, face)
        || crate::railway::operations::schedule::item_takes(held,sneaking,mod_api::Hand::Main)
        || crate::roller::takes(held)
        || crate::pipes::encase_takes(state, held)
        || crate::valve::handle_takes(state, held, sneaking)
        || mech::belt_takes(state, held, sneaking)
        || crate::beltcase::takes(state, held, sneaking)
        || crate::cart::rail_takes(state, held)
        || crate::vault::end_click(state, held, sneaking, face)
        || crate::deployer::hand_hit(state, pos, point.to_array())
        || crate::transport::filter_hit(state, pos, point.to_array())
        || crate::detector::takes_click(state, held, sneaking, pos, point.to_array())
        || crate::engine::takes(state, held)
        || crate::portable::takes(host, state, held)
        || crate::auger::takes(state, held)
        || crate::whistle::takes(state, held, sneaking)
        || crate::placard::takes(state, held, sneaking)
        || crate::requester::takes_click(state, held, sneaking)
        || crate::shop::takes(state, held, sneaking, (point.y - pos.y as f64 + 9.0 / 16.0).abs() < 1e-5)
        || (!sneaking && crate::stocklink::is_linked_block(block) && crate::stocklink::is_linked_item(held))
        || crate::factory::takes_click(state, held)
        || crate::nixie::takes_click(state, held, sneaking)
        || crate::lectern::takes_click(state)
        || crate::crafter::takes(state, held, sneaking, face)
        || crate::flapdisplay::takes_click(state, held, sneaking)
        || crate::burner::takes_click(host, state, held)
        || crate::fluids::bucket_takes(state, held)
}
