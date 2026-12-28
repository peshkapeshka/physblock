//! Liquid Blaze Burner of Create Crafts & Additions: a blaze burner with a straw, that also burns what is in its tank.

use super::*;
use crate::addons::crafts::{ADDON, LIQUID_BURNER};
use crate::cfg;

/// What it drinks at once, in mB.
const SIP: i32 = 100;

fn most() -> i32 {
    cfg::CRAFTS_LIQUID_BURNER_HEAT.get()
}

fn room() -> i32 {
    cfg::CRAFTS_LIQUID_BURNER_TANK.get()
}

/// `getHeatLevelFromFuelType`
fn heat(f: &Fuel, most: i32) -> u8 {
    match f.fuel {
        FUEL_SPECIAL => SEETHING,
        FUEL_NORMAL if f64::from(f.burn) / f64::from(most) < 0.0125 => FADING,
        FUEL_NORMAL => KINDLED,
        _ => SMOULDERING,
    }
}

/// The liquid in the tank; the game keeps it in this form.
fn tank(c: &Compound) -> Option<(String, i32)> {
    let Some(Tag::List(list)) = c.get(&"fluids".into()) else { return None };
    let Some(Tag::Compound(t)) = list.iter().next() else { return None };
    match (t.get(&"Fluid".into()), t.get(&"Amount".into())) {
        (Some(Tag::String(id)), Some(Tag::Int(n))) if *n > 0 => Some((id.to_string_lossy(), *n)),
        _ => None,
    }
}

fn set_tank(c: &mut Compound, id: &str, n: i32) {
    let mut t = Compound::new();
    t.insert("Fluid".into(), Tag::String(if n > 0 { id } else { "minecraft:empty" }.into()));
    t.insert("Amount".into(), Tag::Int(n));
    c.insert("fluids".into(), Tag::List([Tag::Compound(t)].into_iter().collect()));
}

/// `burningTick`: the fuel after a sip of something that burns for `time` a bucket.
fn sip(f: &Fuel, time: i32, superheated: bool) -> Fuel {
    let fuel = if superheated { FUEL_SPECIAL } else { FUEL_NORMAL };
    let burn = if f.fuel == fuel { f.burn.saturating_add(time / 10) } else { time / 10 };
    Fuel { fuel, burn, ..f.clone() }
}

/// The rest of `tick`: one tick less, and what comes after the last.
fn burn_down(f: &mut Fuel, most: i32) -> bool {
    f.burn = (f.burn - 1).max(0);
    if f.burn > 0 {
        return false;
    }
    (f.fuel, f.burn) = if f.fuel == FUEL_SPECIAL { (FUEL_NORMAL, most / 2) } else { (FUEL_NONE, 0) };
    true
}

/// `tryUpdateFuel`
pub(super) fn merge(f: &Fuel, (fuel, burn): (i32, i32), force_overflow: bool, most: i32) -> Option<(i32, i32)> {
    if fuel < f.fuel || f.fuel == FUEL_SPECIAL && f.burn > 20 {
        return None;
    }
    if fuel != f.fuel {
        return Some((fuel, burn));
    }
    let sum = f.burn.saturating_add(burn);
    (sum <= most || force_overflow).then_some((fuel, sum.clamp(0, most)))
}

pub(super) fn merged(f: &Fuel, new: (i32, i32), force_overflow: bool) -> Option<(i32, i32)> {
    merge(f, new, force_overflow, most())
}

pub(super) fn heat_now(f: &Fuel) -> u8 {
    heat(f, most())
}

pub(super) fn tick(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, state: &str, e: &mut BlockEntityTickEvent<'_>) {
    let mut f = Fuel::read(&e.entity.nbt);
    let before = (f.fuel, f.burn);
    if ADDON.on()
        && f.burn <= most()
        && let Some((id, n)) = tank(&e.entity.nbt).filter(|(_, n)| *n >= SIP)
        && let Some((time, superheated)) = crate::processing::burning(&*host, &id)
    {
        f = sip(&f, time, superheated);
        set_tank(&mut e.entity.nbt, &id, n - SIP);
        *e.reply = BlockEntityTickReply::Changed;
        shoot_sound(host, level, pos);
        let now = heat_now(&f);
        if now != heat_of(state) {
            set_state(host, level, pos, &with_heat(state, now));
            ambient_sound(host, level, pos);
            effects(host, level, pos, Effect::Burst(superheated));
        }
    }
    if !f.creative && burn_down(&mut f, most()) {
        let s = transport::state_at(&*host, level, pos);
        let now = heat_now(&f);
        if now != heat_of(&s) {
            set_state(host, level, pos, &with_heat(&s, now));
        }
    }
    if (f.fuel, f.burn) != before {
        f.write(&mut e.entity.nbt);
        *e.reply = BlockEntityTickReply::Changed;
    }
    // For the time and the tank that goggles show.
    if matches!(e.reply, BlockEntityTickReply::Changed) && level.game_time(&*host).is_some_and(|t| t % 20 == 0) {
        host.block_entity_sync(e.pos);
    }
}

/// `tryEmptyFluidContainer`: a bucket of something that burns, if all of it fits.
pub(super) fn pour(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, f: &Fuel, item: &str) -> bool {
    let Some(id) = crate::processing::bucket_fluid(&*host, item) else { return false };
    if f.creative || crate::processing::burning(&*host, id).is_none() {
        return false;
    }
    let Some(be) = host.block_entity(level, pos.to_array()) else { return false };
    let have = be.data(&*host).and_then(|d| tank(&d));
    let n = match &have {
        Some((other, _)) if other != id => return false,
        Some((_, n)) => *n,
        None => 0,
    };
    if n + 1000 > room() {
        return false;
    }
    let mut c = Compound::new();
    set_tank(&mut c, id, n + 1000);
    if be.merge_data(host, c).is_err() {
        return false;
    }
    host.block_entity_sync(pos.to_array());
    let (r, r2) = (crate::fx::rand() as f32, crate::fx::rand() as f32);
    sound(host, level, pos, "minecraft:item.bucket.empty", 0.125 + r * 0.125, 0.75 - r2 * 0.25);
    true
}

/// `Util.formatTime`
fn time(ticks: i32) -> String {
    match ticks {
        1201.. => format!("{}m", ticks / 1200),
        21.. => format!("{}s", ticks / 20),
        _ => format!("{ticks}t"),
    }
}

pub(super) fn copy_tank(from: &Compound, to: &mut Compound) {
    if let Some(t) = from.get(&"fluids".into()) {
        to.insert("fluids".into(), t.clone());
    }
}

/// `GameEvents.interact`: a straw makes a liquid burner of a blaze burner.
pub(super) fn straw(state: &str) -> String {
    format!("{LIQUID_BURNER}[blaze=smouldering,facing={},waterlogged=false]", kinetics::prop(state, "facing").unwrap_or("north"))
}

pub(super) fn register(r: &mut dyn Registrar) {
    let ty = r.block_entity_type(LIQUID_BURNER).blocks(&[LIQUID_BURNER]).build();
    if let Err(e) = r.block_entity_part(&ty, Heater) {
        eprintln!("physblock: liquid blaze burner not registered: {e:?}");
    }
    let key = r.block_key(LIQUID_BURNER);
    let mut tanks = mod_api::ModFluidTanks::default();
    tanks.tanks = vec![room()];
    tanks.faces = std::array::from_fn(|_| vec![0]);
    tanks.inputs = vec![0];
    tanks.outputs = vec![0];
    r.block_fluids(&key, tanks);
    crate::api::wrench::allow(LIQUID_BURNER);
    crate::api::goggles::info(LIQUID_BURNER, |host, t, tip| {
        let Some(data) = t.data(host) else { return };
        let held = tank(&data).map(|(id, n)| (crate::material_potions::Kind::plain(&id), n as u32));
        crate::goggles::contained_fluid(host, tip.0, held, room() as u32);
        let f = Fuel::read(&data);
        if f.burn > 20 {
            use crate::api::goggles::{AQUA, GRAY};
            let label = host.translate("createaddition.tooltip.liquid_burning.time_remaining").unwrap_or_default();
            tip.spans(0, vec![(format!(" {label}"), GRAY), (format!(" {}", time(f.burn)), AQUA)]);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_drinks_as_the_original() {
        let f = sip(&Fuel::default(), 24000, true);
        assert_eq!((f.fuel, f.burn, heat(&f, 10000)), (FUEL_SPECIAL, 2400, SEETHING));
        // More of the same adds up, another kind starts anew.
        assert_eq!(sip(&f, 24000, true).burn, 4800);
        assert_eq!((sip(&f, 4800, false).fuel, sip(&f, 4800, false).burn), (FUEL_NORMAL, 480));
    }

    #[test]
    fn after_a_superheated_fuel_it_stays_warm() {
        let mut f = Fuel { fuel: FUEL_SPECIAL, burn: 1, ..Fuel::default() };
        assert!(burn_down(&mut f, 10000));
        assert_eq!((f.fuel, f.burn), (FUEL_NORMAL, 5000));
        let mut f = Fuel { fuel: FUEL_NORMAL, burn: 1, ..Fuel::default() };
        assert!(burn_down(&mut f, 10000));
        assert_eq!((f.fuel, heat(&f, 10000)), (FUEL_NONE, SMOULDERING));
    }

    #[test]
    fn solid_fuel_by_hand_and_by_arm() {
        let f = Fuel { fuel: FUEL_NORMAL, burn: 9000, ..Fuel::default() };
        assert_eq!(merge(&f, (FUEL_NORMAL, 1600), true, 10000), Some((FUEL_NORMAL, 10000)));
        assert_eq!(merge(&f, (FUEL_NORMAL, 1600), false, 10000), None);
        assert_eq!(merge(&f, (FUEL_SPECIAL, 3200), false, 10000), Some((FUEL_SPECIAL, 3200)));
        let f = Fuel { fuel: FUEL_SPECIAL, burn: 21, ..Fuel::default() };
        assert_eq!(merge(&f, (FUEL_SPECIAL, 3200), true, 10000), None);
    }

    #[test]
    fn the_tank_is_read_as_the_game_writes_it() {
        let mut c = Compound::new();
        set_tank(&mut c, "minecraft:lava", 300);
        assert_eq!(tank(&c), Some(("minecraft:lava".into(), 300)));
        set_tank(&mut c, "minecraft:lava", 0);
        assert_eq!(tank(&c), None);
    }
}
