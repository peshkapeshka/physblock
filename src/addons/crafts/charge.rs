//! Items that hold energy: the capacitor, and the amulet that charges what is in the other hand.

use crate::api::goggles::{AQUA, GRAY};
use crate::cfg;
use mod_api::{ActiveEffect, ClientHost, Host, HostTransaction, ItemPart, ItemPlace, ItemStack, LivingRef, Registrar, ServerHost, Tag, Text};

const CAPACITOR: &str = "createaddition:capacitor";
const AMULET: &str = "createaddition:electrum_amulet";
const CUSTOM: &str = "minecraft:custom_data";
const MOST: &str = "minecraft:max_stack_size";
const FE: &str = "energy";
/// `ElectrumAmuletItem.CHARGE_CHANCE`
const CHANCE: i32 = 300;

fn energy(s: &ItemStack) -> i32 {
    match crate::package::own(s, CUSTOM) {
        Some(Tag::Compound(c)) => super::power::num(&c, FE).unwrap_or(0),
        _ => 0,
    }
}

fn set_energy(s: &mut ItemStack, n: i32) {
    let mut c = match crate::package::own(s, CUSTOM) {
        Some(Tag::Compound(c)) => c,
        _ => mod_api::Compound::new(),
    };
    c.remove(&FE.into());
    if n > 0 {
        c.insert(FE.into(), Tag::Int(n));
    }
    crate::package::set_component(s, CUSTOM, (!c.is_empty()).then_some(Tag::Compound(c)));
    // `getMaxStackSize`: charged ones do not stack. A whole stack that was charged at once stays one, as the
    // game does not load a stack above its own limit.
    crate::package::set_component(s, MOST, (n > 0 && s.count() == 1).then_some(Tag::Int(1)));
}

/// `receiveEnergy`: what a capacitor with `held` takes of `n`.
fn takes(held: i32, n: i32, room: i32, pace: i32) -> i32 {
    n.min(pace).min(room - held).max(0)
}

/// `receiveEnergy` for any item: how much it takes.
pub(super) fn receive(host: &dyn Host, s: &ItemStack, n: i32) -> i32 {
    if s.item().id(host).as_str() != CAPACITOR {
        return 0;
    }
    takes(energy(s), n, cfg::CRAFTS_CAPACITOR_CAPACITY.get(), cfg::CRAFTS_CAPACITOR_RATE.get())
}

pub(super) fn add(s: &mut ItemStack, n: i32) {
    set_energy(s, energy(s) + n);
}

pub(super) fn register(r: &mut dyn Registrar) {
    let key = r.item_key(CAPACITOR);
    r.item_part(key, Capacitor);
    let key = r.item_key(AMULET);
    r.item_part(key, Amulet);
}

struct Capacitor;

#[mod_api::horizon_part]
impl ItemPart for Capacitor {
    fn item_bar(&self, _host: &dyn ClientHost, e: &mut mod_api::ItemBarEvent<'_>) {
        let n = energy(e.stack);
        if n > 0 {
            *e.bar = Some(((n as f32 / cfg::CRAFTS_CAPACITOR_CAPACITY.get().max(1) as f32 * 13.0).round() as i32, 0xff00_bfff));
        }
    }

    fn tooltip(&self, _host: &dyn ClientHost, e: &mut mod_api::TooltipEvent<'_>) {
        let part = |s: String, color: u32| Text::literal(s).with_style(crate::package::color(&format!("#{:06x}", color & 0xff_ffff)));
        let line = part(format!("{}⚡", super::short(energy(e.stack))), AQUA)
            .append(part(" / ".into(), GRAY))
            .append(part(format!("{}⚡", super::short(cfg::CRAFTS_CAPACITOR_CAPACITY.get())), AQUA));
        e.lines.push((line, AQUA));
    }
}

struct Amulet;

#[mod_api::horizon_part]
impl ItemPart for Amulet {
    fn inventory_tick(&self, host: &mut dyn ServerHost, e: &mut mod_api::InventoryTickEvent<'_>) {
        let hand = e.slot == -106;
        if !(hand || e.selected) || !super::ADDON.on() || !cfg::CRAFTS_AMULET_WORKS.get() {
            return;
        }
        let Some(player) = host.acting_player() else { return };
        let living = LivingRef::new(player.entity());
        let other = if hand { mod_api::Hand::Main } else { mod_api::Hand::Off };
        let Some(held) = living.hand_item(&*host, other) else { return };
        if receive(&*host, &held, 1) <= 0 || (crate::fx::rand() * f64::from(CHANCE)) as i32 != 0 {
            return;
        }
        let n = receive(&*host, &held, CHANCE * cfg::CRAFTS_AMULET_RATE.get());
        let place = ItemPlace::PlayerHand { player: player.uuid(), hand: other };
        let done = host.transaction::<_, ()>(|h, tx| place.edit(h, tx, |s| add(s, n)).then_some(()).ok_or(())).is_ok();
        if done && let Some(key) = host.effect_key("createaddition:shocking") {
            let _ = living.add_effect(host, &ActiveEffect::new(key, 40, 0, false, true, true));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_capacitor_takes_its_pace_until_full() {
        assert_eq!((takes(0, 5000, 5000, 500), takes(4800, 5000, 5000, 500), takes(5000, 1, 5000, 500)), (500, 200, 0));
    }
}
