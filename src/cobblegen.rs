//! Бур у генератора булыжника (`CobbleGenOptimisation`, `DrillBlockEntity.optimiseCobbleGen` из
//! Create, MIT, см. THIRD_PARTY_NOTICES.md): если добытое сразу забирают снизу или сверху и лава
//! всё равно даст тот же блок — блок остаётся на месте, выпадает только добыча.
use mod_api::{Host, ItemStack, LevelRef, ServerHost};

use crate::{IVec3, chute, kinetics, transport, tunnel};

/// `Iterate.directions`.
const SIDES: [IVec3; 6] = [IVec3::NEG_Y, IVec3::Y, IVec3::NEG_Z, IVec3::Z, IVec3::NEG_X, IVec3::X];
/// `Iterate.horizontalDirections` (`Direction.Plane.HORIZONTAL`).
const AROUND: [IVec3; 4] = [IVec3::NEG_Z, IVec3::X, IVec3::Z, IVec3::NEG_X];

/// `determineOutput`: что даст лава у клетки. `fluid` — жидкость соседа, `block` — его блок
/// (ключ — смещение от клетки). Взаимодействия — ваниллы и Create (`registerFluidInteractions`).
fn output(fluid: &dyn Fn(IVec3) -> String, block: &dyn Fn(IVec3) -> String) -> Option<&'static str> {
    let is = |id: &str, name: &str| id == format!("minecraft:{name}") || id == format!("minecraft:flowing_{name}") || id == format!("create:{name}") || id == format!("create:flowing_{name}");
    // Лав несколько — считается последняя (`presentFluidTypes.put`).
    let lava = SIDES.into_iter().rev().find(|&d| is(&fluid(d), "lava"))?;
    for d in AROUND.into_iter().filter(|&d| d != lava) {
        let id = fluid(d);
        // Лава превращена в текучую (`convertToFlowing`): обсидиана не бывает.
        if is(&id, "water") {
            return Some("minecraft:cobblestone");
        }
        if block(IVec3::NEG_Y) == "minecraft:soul_soil" && block(d) == "minecraft:blue_ice" {
            return Some("minecraft:basalt");
        }
        if is(&id, "honey") {
            return Some("create:limestone");
        }
        if is(&id, "chocolate") {
            return Some("create:scoria");
        }
    }
    None
}

/// `optimiseCobbleGen`: добыча `at` ушла, а блок `state` остался.
pub(crate) fn keep(host: &mut dyn ServerHost, level: LevelRef, at: IVec3, state: &str) -> bool {
    let (below, above) = (at - IVec3::Y, at + IVec3::Y);
    let under = transport::state_at(&*host, level, below);
    let under = kinetics::block_of(&under);
    let direct = under == "create:belt" || tunnel::direct_input(under);
    let hopper = under == "minecraft:hopper";
    let lift = chute::lifts(&*host, level, above);
    if !direct && !hopper && !lift || SIDES.iter().any(|&d| !level.is_loaded(&*host, (at + d).to_array())) {
        return false;
    }
    {
        let h: &dyn Host = &*host;
        let fluid = |d: IVec3| level.fluid_state(h, (at + d).to_array()).filter(|f| !f.is_empty()).map(|f| f.fluid.id(h)).unwrap_or_default();
        let block = |d: IVec3| kinetics::block_of(&transport::state_at(h, level, at + d)).to_owned();
        let Some(out) = output(&fluid, &block) else { return false };
        // У базальта сравнивается и ось: лава даёт стоячий.
        if kinetics::block_of(state) != out || kinetics::prop(state, "axis").is_some_and(|a| a != "y") {
            return false;
        }
    }
    let drops: Vec<ItemStack> = level.block_drops(host, at.to_array(), None, None).ok().flatten().unwrap_or_default();
    for stack in drops {
        if direct && !chute::direct(&*host, level, below) {
            continue;
        }
        if direct || hopper {
            let _ = transport::insert_at(host, level, below, Some(mod_api::Direction::Up), stack);
        } else {
            chute::feed(host, level, above, &stack);
        }
    }
    crate::fx::destroyed(host, level, at, state);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(cells: &[(IVec3, &str)]) -> Option<&'static str> {
        let at = |d: IVec3| cells.iter().find(|c| c.0 == d).map(|c| c.1.to_owned()).unwrap_or_default();
        output(&at, &at)
    }

    #[test]
    fn generators_match_create() {
        let lava = (IVec3::X, "minecraft:flowing_lava");
        assert_eq!(run(&[lava, (IVec3::NEG_X, "minecraft:water")]), Some("minecraft:cobblestone"));
        // Вода сверху генератором не считается: смотрят только по сторонам.
        assert_eq!(run(&[lava, (IVec3::Y, "minecraft:water")]), None);
        assert_eq!(run(&[(IVec3::Y, "minecraft:lava"), (IVec3::Z, "minecraft:flowing_water")]), Some("minecraft:cobblestone"));
        assert_eq!(run(&[lava, (IVec3::NEG_Y, "minecraft:soul_soil"), (IVec3::Z, "minecraft:blue_ice")]), Some("minecraft:basalt"));
        assert_eq!(run(&[lava, (IVec3::Z, "create:flowing_chocolate")]), Some("create:scoria"));
        assert_eq!(run(&[(IVec3::Z, "minecraft:water")]), None);
    }
}
