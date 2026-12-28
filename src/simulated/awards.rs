//! `SimAdvancements` and `SimStats`. The game takes no triggers of ours, so an advancement that is not
//! about items or placing waits for `minecraft:impossible` and is given here.

use super::*;
use mod_api::{Identifier, PlayerRef};

/// `awardTo`; `name` is the file in `data/simulated/advancement`, or an id of another namespace.
pub(crate) fn award(host: &mut dyn ServerHost, player: PlayerRef, name: &str) {
    if let Ok(id) = Identifier::parse(&if name.contains(':') { name.to_owned() } else { format!("simulated:{name}") }) {
        let _ = player.award_advancement(host, &id, Some("0"));
    }
}

/// `SimStats`, in the order of the original.
const STATS: [&str; 7] = [
    "interact_with_assembler",
    "interact_with_contraption_diagram",
    "interact_with_handle",
    "interact_with_steering_wheel",
    "portable_engines_fed",
    "simulated_contraptions_named",
    "typewriter_key_presses",
];

pub(super) fn register(r: &mut dyn mod_api::Registrar) {
    for s in STATS {
        if let Err(e) = r.register_custom_stat(&format!("simulated:{s}")) {
            eprintln!("physblock: statistic {s}: {e}");
        }
    }
}

/// `SimStats.Stat.awardTo`.
pub(crate) fn stat(host: &mut dyn ServerHost, player: PlayerRef, name: &str) {
    let _ = player.award_stat(host, mod_api::StatType::Custom, &format!("simulated:{name}"), 1);
}

/// `awardToNearby`: everyone whose box touches the block's, grown by `range`.
pub(crate) fn nearby(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, name: &str, range: f64) {
    for p in close(&*host, level, pos, range) {
        award(host, p, name);
    }
}

pub(crate) fn close(host: &dyn ServerHost, level: LevelRef, pos: IVec3, range: f64) -> Vec<PlayerRef> {
    let at = crate::plot::seen_center(pos);
    host
        .players()
        .server_players()
        .into_iter()
        .filter(|p| {
            p.entity().level(host) == Some(level)
                && p.entity().position(host).is_some_and(|q| touches(at, DVec3::from_array(q), range))
        })
        .collect()
}

fn touches(block: DVec3, feet: DVec3, range: f64) -> bool {
    let d = feet - block;
    d.x.abs() < range + 0.8 && d.z.abs() < range + 0.8 && d.y < range + 0.5 && d.y > -range - 2.3
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_player_beside_the_box_counts() {
        let b = DVec3::splat(0.5);
        assert!(touches(b, DVec3::new(11.2, 0.0, 0.5), 10.0) && !touches(b, DVec3::new(11.4, 0.0, 0.5), 10.0));
        assert!(touches(b, DVec3::new(0.5, -11.7, 0.5), 10.0) && !touches(b, DVec3::new(0.5, 11.1, 0.5), 10.0));
    }

    /// Whatever the code gives must be there, and wait for it.
    #[test]
    fn given_ones_wait_for_us() {
        for name in ["big_beam", "my_eye", "opposite_attract", "get_a_grip", "got_a_grip", "far_from_home", "can_we_get_much_higher", "i_paid_for_the_whole_typewriter", "a_calculated_connection", "that_should_do_for_now", "steamless_engine", "you_spin_me_right_round", "rewind_time", "learning_the_ropes", "not_gonna_sugarcoat_it", "unpowered_steering", "must_come_up", "i_declare_thee"] {
            let text = std::fs::read_to_string(format!("data/simulated/advancement/{name}.json")).expect(name);
            assert!(text.contains("minecraft:impossible"), "{name}");
        }
    }
}
