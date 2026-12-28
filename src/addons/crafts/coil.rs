//! Tesla Coil (`TeslaCoilBlockEntity`): charges what lies on a belt or depot below it, and strikes with a signal.

use crate::api::goggles::{AQUA, GRAY, WHITE};
use crate::api::{State, opposite, vec_of};
use crate::cfg;
use crate::plotsrv::with_prop;
use glamx::{DVec3, IVec3};
use mod_api::{ActiveEffect, BlockEntityPart, BlockPart, BlockState, BlockUpdateFlags, Compound, EquipmentSlot, ItemResource, ItemStack, LevelRef, ModEnergyBuffer, Registrar, ServerHost, Tag};
use rapier3d_f64::glamx;
use std::collections::HashMap;
use std::sync::Mutex;

pub(crate) const COIL: &str = "createaddition:tesla_coil";
const ENERGY: &str = "energy";
/// Ticks until the charge is done, for the goggles: -1 without energy.
const LEFT: &str = "left";
const SHOWN: i32 = 10;

/// A `createaddition:charging` recipe.
#[derive(Clone)]
pub(crate) struct Charging {
    pub energy: i32,
    pub rate: i32,
    pub result: ItemStack,
}

/// Belts and depots ask while they run, the energy is taken off in the next tick of the coil.
#[derive(Default)]
struct Coil {
    energy: i32,
    spent: i32,
    item: Option<ItemResource>,
    recipe: Option<Charging>,
    charge: Charge,
    /// `poweredTimer`
    lit: i32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Charge {
    gathered: i32,
    rates: [i32; 20],
    at: usize,
    samples: i32,
}

impl Charge {
    /// One tick with `have` energy: what it takes, and whether the item is done.
    fn step(&mut self, have: i32, most: i32, need: i32, rate: i32) -> (i32, bool) {
        let took = most.min(need - self.gathered).min(rate).min(have).max(0);
        self.rates[self.at] = took;
        self.at = (self.at + 1) % self.rates.len();
        self.samples = (self.samples + 1).min(self.rates.len() as i32);
        self.gathered += took;
        let done = self.gathered >= need;
        if done {
            self.gathered = 0;
        }
        (took, done)
    }

    /// `onObserved`: ticks left at the pace of the last second.
    fn left(&self, need: i32) -> i32 {
        if self.samples == 0 {
            return 0;
        }
        match self.rates.iter().sum::<i32>() / self.samples {
            0 => -1,
            pace => (need - self.gathered) / pace,
        }
    }
}

type Key = (String, IVec3);
static COILS: Mutex<Option<HashMap<Key, Coil>>> = Mutex::new(None);

fn coils<R>(f: impl FnOnce(&mut HashMap<Key, Coil>) -> R) -> R {
    f(COILS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new))
}

pub(super) fn clear() {
    coils(HashMap::clear);
}

pub(crate) enum Below {
    Pass,
    Hold,
    /// It holds more energy now, and stays.
    Charged(ItemStack),
    /// One of the stack is done.
    Done(ItemStack),
}

/// The coil two blocks above a belt or depot.
pub(crate) fn above(host: &dyn ServerHost, level: LevelRef, under: IVec3) -> Option<IVec3> {
    let p = under + IVec3::Y * 2;
    let s = level.block_state(host, p.to_array()).and_then(|b| host.block_state_string(b))?;
    let s = State::new(&s);
    (s.id() == COIL && super::ADDON.on()).then_some(p)
}

/// `TeslaCoilBeltCallbacks`: an item arrives (`held` = false), or waits below.
pub(crate) fn below(host: &dyn ServerHost, dim: &str, level: LevelRef, p: IVec3, stack: &ItemStack, held: bool) -> Below {
    if !held {
        // Only a coil that hangs down stops what comes along.
        let s = level.block_state(host, p.to_array()).and_then(|b| host.block_state_string(b)).unwrap_or_default();
        return if State::new(&s).facing() == Some(mod_api::Direction::Up) { Below::Hold } else { Below::Pass };
    }
    // `chargeStack`
    if super::charge::receive(host, stack, 1) == 1 {
        let took = coils(|c| {
            let c = c.entry((dim.to_owned(), p)).or_default();
            if c.energy < stack.count() as i32 {
                return 0;
            }
            let n = super::charge::receive(host, stack, cfg::CRAFTS_COIL_RATE.get().min(c.energy));
            c.energy -= n;
            c.spent += n;
            c.lit = SHOWN;
            n
        });
        if took > 0 {
            let mut stack = stack.clone();
            super::charge::add(&mut stack, took);
            return Below::Charged(stack);
        }
    }
    let kind = ItemResource::of(stack);
    let known = coils(|c| c.get(&(dim.to_owned(), p)).is_some_and(|c| c.item.as_ref() == Some(&kind)));
    let fresh = if known { None } else { Some(crate::processing::charging(host, stack)) };
    coils(|c| {
        let c = c.entry((dim.to_owned(), p)).or_default();
        if let Some(recipe) = fresh {
            (c.item, c.recipe, c.charge) = (Some(kind), recipe, Charge::default());
        }
        let Some(r) = c.recipe.clone() else { return Below::Pass };
        let (took, done) = c.charge.step(c.energy, cfg::CRAFTS_COIL_RECIPE_RATE.get(), r.energy, r.rate);
        c.energy -= took;
        c.spent += took;
        if took > 0 {
            c.lit = SHOWN;
        }
        if done { Below::Done(r.result) } else { Below::Hold }
    })
}

pub(super) fn register(r: &mut dyn Registrar) {
    let ty = r.block_entity_type(COIL).blocks(&[COIL]).build();
    if let Err(e) = r.block_entity_part(&ty, Part) {
        eprintln!("physblock: tesla coil not registered: {e:?}");
    }
    let key = r.block_key(COIL);
    let room = cfg::CRAFTS_COIL_CAPACITY.get().max(cfg::CRAFTS_COIL_RATE.get()).max(cfg::CRAFTS_COIL_RECIPE_RATE.get());
    r.block_energy(&key, ModEnergyBuffer { capacity: room, max_insert: cfg::CRAFTS_COIL_IN.get(), max_extract: 0, insert_faces: [true; 6], extract_faces: [false; 6] });
    crate::api::wrench::allow(COIL);
    crate::api::goggles::info(COIL, |host, t, tip| {
        let left = t.data(host).and_then(|c| num(&c, LEFT)).unwrap_or(0);
        if (0..=20).contains(&left) {
            return;
        }
        let tr = |k: &str| host.translate(&format!("createaddition.tooltip.charging.{k}")).unwrap_or_default();
        tip.spans(0, vec![(tr("info"), WHITE)]);
        tip.spans(0, vec![(format!(" {}", tr("time_remaining")), GRAY), (format!(" {}", time(left)), AQUA)]);
    });
}

/// `Util.formatTime`
pub(crate) fn time(ticks: i32) -> String {
    match ticks {
        ..0 => "∞".to_owned(),
        1201.. => format!("{}m", ticks / 1200),
        21.. => format!("{}s", ticks / 20),
        _ => format!("{ticks}t"),
    }
}

fn num(c: &Compound, k: &str) -> Option<i32> {
    match c.get(&k.into()) {
        Some(Tag::Int(v)) => Some(*v),
        _ => None,
    }
}

/// `doDmg`: everyone near the tip, but not who wears chainmail from head to foot.
fn strike(host: &mut dyn ServerHost, level: LevelRef, tip: IVec3) {
    let range = f64::from(cfg::CRAFTS_COIL_RANGE.get());
    let c = if crate::plot::in_area(tip.x, tip.z) { crate::plot::seen_center(tip) } else { tip.as_dvec3() + 0.5 };
    let half = DVec3::splat(0.5 + range);
    const CHAIN: [(EquipmentSlot, &str); 4] = [
        (EquipmentSlot::Feet, "minecraft:chainmail_boots"),
        (EquipmentSlot::Legs, "minecraft:chainmail_leggings"),
        (EquipmentSlot::Chest, "minecraft:chainmail_chestplate"),
        (EquipmentSlot::Head, "minecraft:chainmail_helmet"),
    ];
    for e in level.entities_in(&*host, (c - half).to_array(), (c + half).to_array()).unwrap_or_default() {
        let Some(living) = host.living(e) else { continue };
        if CHAIN.iter().all(|(slot, id)| living.equipment(&*host, *slot).is_some_and(|s| s.item().id(&*host).as_str() == *id)) {
            continue;
        }
        let (hurt, ticks) = if e.kind(&*host).is_some_and(|k| k.id(&*host).as_str() == "minecraft:player") {
            (cfg::CRAFTS_COIL_HURT_PLAYER.get(), cfg::CRAFTS_COIL_SHOCK_PLAYER.get())
        } else {
            (cfg::CRAFTS_COIL_HURT_MOB.get(), cfg::CRAFTS_COIL_SHOCK_MOB.get())
        };
        if hurt > 0 {
            let _ = crate::fx::hurt_typed(host, e, "createaddition:tesla_coil", "minecraft:generic", hurt as f32, None, None);
        }
        if ticks > 0 && let Some(key) = host.effect_key("createaddition:shocking") {
            let _ = living.add_effect(host, &ActiveEffect::new(key, ticks, 0, false, true, true));
        }
    }
}

struct Part;

#[mod_api::horizon_part]
impl BlockPart for Part {
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        let c = &e.context;
        let f = if c.sneaking { c.face } else { opposite(c.face) };
        let (axis, sign) = crate::kinetics::axis_sign(vec_of(f));
        level.block_state_id(&with_prop(&level.state_string(e.state)?, "facing", crate::mech::facing_name(axis, sign))).map(Some)
    }

    fn should_redstone_wire_connect_to(&self, _level: &dyn mod_api::LevelHost, e: &mut mod_api::ShouldRedstoneWireConnectToEvent) {
        e.connected = true;
    }
}

#[mod_api::horizon_part]
impl BlockEntityPart for Part {
    fn block_entity_ticks(&self, _host: &dyn mod_api::Host, e: &mut mod_api::BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_update_tag(&self, e: &mut mod_api::BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        Some([LEFT].into_iter().filter_map(|k| Some((k.into(), e.entity.nbt.get(&k.into())?.clone()))).collect())
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut mod_api::BlockEntityTickEvent<'_>) {
        *e.reply = mod_api::BlockEntityTickReply::Unchanged;
        let dim = host.dimension().to_owned();
        let Some(level) = crate::level_of(&*host, &dim) else { return };
        let pos = IVec3::from_array(e.pos);
        let Some(text) = level.block_state(&*host, e.pos).and_then(|b| host.block_state_string(b)) else { return };
        let state = State::new(&text);
        if state.id() != COIL {
            return;
        }
        let was = num(&e.entity.nbt, ENERGY).unwrap_or(0);
        let now = level.game_time(&*host).unwrap_or(0);
        let cost = cfg::CRAFTS_COIL_HURT_ENERGY.get();
        let (mut energy, mut lit, left) = coils(|c| {
            let c = c.entry((dim.clone(), pos)).or_default();
            (was - std::mem::take(&mut c.spent), c.lit, c.recipe.as_ref().map_or(0, |r| c.charge.left(r.energy)))
        });
        energy = energy.max(0);
        let signal = level.has_neighbor_signal(&*host, e.pos) && super::ADDON.on();
        if signal && energy >= cost {
            lit = SHOWN;
            if (now + i64::from(pos.x + pos.y + pos.z)).rem_euclid(i64::from(cfg::CRAFTS_COIL_COOLDOWN.get().max(1))) == 0 {
                energy -= cost;
                strike(host, level, pos - state.facing().map_or(IVec3::Y, vec_of));
            }
        }
        if (lit > 0) != state.is("powered")
            && let Some(b) = host.block_state_id(&with_prop(&text, "powered", if lit > 0 { "true" } else { "false" }))
        {
            let _ = level.set_block(host, e.pos, b, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS);
        }
        coils(|c| {
            let c = c.entry((dim, pos)).or_default();
            (c.energy, c.lit) = (energy, (lit - 1).max(0));
        });
        if energy != was {
            e.entity.nbt.insert(ENERGY.into(), Tag::Int(energy));
            *e.reply = mod_api::BlockEntityTickReply::Changed;
        }
        if now % 10 == 0 && num(&e.entity.nbt, LEFT).unwrap_or(0) != left {
            e.entity.nbt.insert(LEFT.into(), Tag::Int(left));
            *e.reply = mod_api::BlockEntityTickReply::Changed;
            host.block_entity_sync(e.pos);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_charge_takes_what_recipe_coil_and_store_allow() {
        let mut c = Charge::default();
        // Gold rod: 18000 at 360 a tick is 50 ticks.
        for i in 0..49 {
            assert_eq!(c.step(40_000, 2000, 18_000, 360), (360, false), "tick {i}");
        }
        assert_eq!(c.left(18_000), 1);
        assert_eq!(c.step(40_000, 2000, 18_000, 360), (360, true));
        assert_eq!(c.gathered, 0);
        assert_eq!(c.step(100, 2000, 18_000, 360), (100, false));
    }

    #[test]
    fn without_energy_the_time_is_endless() {
        let mut c = Charge::default();
        assert_eq!(c.left(100), 0);
        c.step(0, 2000, 100, 10);
        assert_eq!((c.left(100), time(-1), time(45), time(2400)), (-1, "∞".into(), "2s".into(), "2m".into()));
    }
}
