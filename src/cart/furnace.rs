//! Create 6.0.10 (MIT): CartAssemblerBlockEntity furnace-cart push changes and
//! OrientedContraptionEntity.powerFurnaceCartWithFuelFromStorage.
use super::*;
use mod_api::ITEMS;

const REFUEL_BELOW: i32 = 5;
const COAL_TICKS: i32 = 3_600;

fn resume_push(velocity: [f64; 3]) -> [f64; 3] {
    // Port the original NBT mapping (PushZ <- x, PushX <- z).
    [velocity[2], 0., velocity[0]]
}
fn coal(id: &str) -> bool {
    matches!(id, "minecraft:coal" | "minecraft:charcoal")
}
fn next_fuel(n: i32) -> Option<i32> {
    (n < REFUEL_BELOW).then(|| n + COAL_TICKS)
}
pub(super) fn assembled(h: &mut dyn ServerHost, e: EntityRef) {
    if let Some(c) = h.minecart(e).filter(|c| c.push(h).is_some()) {
        let _ = c.set_push(h, [0.; 3]);
    }
}
pub(super) fn disassembled(h: &mut dyn ServerHost, e: EntityRef) {
    if let Some(c) = h.minecart(e).filter(|c| c.push(h).is_some())
        && let Some(v) = e.velocity(h)
    {
        let _ = c.set_push(h, resume_push(v));
    }
}
pub(super) fn advance(
    h: &mut dyn ServerHost,
    l: LevelRef,
    w: &LevelWorld,
    body: u64,
    e: EntityRef,
) {
    let Some((cart, fuel)) = h.minecart(e).and_then(|c| Some((c, c.fuel(h)?))) else {
        return;
    };
    if e.level(h) != Some(l) {
        return;
    }
    if fuel > 1
        && let (Some(p), Some(vel)) = (e.position(h), e.velocity(h))
    {
        let pos = v3(p).floor().as_ivec3();
        let on_rail = [pos - IVec3::Y, pos]
            .into_iter()
            .any(|p| rail_vector(&transport::state_at(h, l, p)).is_some());
        if on_rail {
            let _ = e.set_velocity(h, v3(vel).normalize_or_zero().to_array());
        }
    }
    let Some(next) = next_fuel(fuel) else {
        return;
    };
    for p in transport::storage_cells(h, w, body) {
        // Original mounted storage fuel blacklist is the vault; internal
        // dispensers are not exposed here either.
        if kinetics::block_of(&transport::state_at(h, l, p)) == "create:item_vault" {
            continue;
        }
        let Some(cap) = l.capability(h, &ITEMS, p.to_array(), None) else {
            continue;
        };
        for slot in 0..cap.size(h) {
            let Some(resource) = cap.resource(h, slot) else {
                continue;
            };
            if cap.amount(h, slot) == 0 || !coal(&resource.item().id(h)) {
                continue;
            }
            // Fuel is the final synchronous write. An unavailable/wrong
            // native cart aborts the inventory transaction without consuming.
            if h.transaction(|h, tx| {
                if cap.extract_any(h, tx, &resource, 1) == 1 && cart.set_fuel(h, next) {
                    Ok(())
                } else {
                    Err(())
                }
            })
            .is_ok()
            {
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_coal_boundary_and_cart_push_axes() {
        assert!(coal("minecraft:coal") && coal("minecraft:charcoal"));
        assert!(!coal("minecraft:coal_block") && !coal("minecraft:oak_planks"));
        assert_eq!(next_fuel(5), None);
        assert_eq!(next_fuel(4), Some(3_604));
        assert_eq!(next_fuel(0), Some(3_600));
        assert_eq!(resume_push([-0.3, 0.2, 0.05]), [0.05, 0., -0.3]);
    }
}
