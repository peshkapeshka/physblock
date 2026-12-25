//! Щётка — рабочий блок построек: на поршне, подшипнике, вагонетке или поезде сметает перед
//! собой снег и траву и складывает добычу в хранилища постройки.

use mod_api::ServerHost;
use physblock::api::prelude::*;
use physblock::api::{contraptions, wrench};

const ID: &str = "gearworks:sweeper";

pub fn register() {
    contraptions::actor(ID, Sweeper);
    // Блок держится за то, что у него за спиной, даже без клея.
    BlockRules::new().attached_to(|state, side| state.facing().is_some_and(|f| physblock::api::opposite(f) == side)).register(ID);
    wrench::allow(ID);
}

struct Sweeper;

impl Actor for Sweeper {
    fn reach(&self, _state: &State<'_>) -> f64 {
        1.0
    }

    fn visit(&self, host: &mut dyn ServerHost, actor: &mut ActorContext<'_>, cell: [i32; 3]) {
        let Some(found) = actor.level.block_state(host, cell).and_then(|b| host.block_state_string(b)) else { return };
        let soft = matches!(State::new(&found).id(), "minecraft:snow" | "minecraft:short_grass" | "minecraft:tall_grass" | "minecraft:fern" | "minecraft:dead_bush");
        if soft {
            actor.break_block(host, cell, None);
        }
    }
}
