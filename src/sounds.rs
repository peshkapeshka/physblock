//! `AllSoundEvents`: a sound of Create made of the game's own sounds has a volume and a pitch for each
//! of them, which multiply what is asked for, and may be several events played at once.

use mod_api::{ClientHost, LevelRef, ServerHost, SoundPlay, SoundSource};

/// The sounds with shares of their own; the second is `<id>_compounded_1` and so on.
const SHARES: [(&str, &[(f32, f32)]); 27] = [
    ("create:blaze_munch", &[(0.5, 1.0)]),
    ("create:confirm", &[(0.5, 0.8)]),
    ("create:contraption_assemble", &[(0.5, 0.5), (0.045, 0.74)]),
    ("create:contraption_disassemble", &[(0.35, 0.75)]),
    ("create:controller_click", &[(0.35, 1.0)]),
    ("create:crafter_click", &[(0.25, 1.0), (0.125, 1.0)]),
    ("create:crafter_craft", &[(0.125, 0.75)]),
    ("create:cranking", &[(0.075, 0.5), (0.025, 0.5)]),
    ("create:deny", &[(1.0, 0.5)]),
    ("create:depot_plop", &[(0.25, 1.25)]),
    ("create:depot_slide", &[(0.125, 1.5)]),
    ("create:frogport_open", &[(1.0, 2.0)]),
    ("create:funnel_flap", &[(0.125, 1.5), (0.0425, 0.75)]),
    ("create:item_hatch", &[(0.25, 1.4), (0.75, 1.15)]),
    ("create:mechanical_press_activation", &[(0.125, 1.0), (0.5, 1.0)]),
    ("create:mechanical_press_activation_belt", &[(0.75, 1.0), (0.15, 0.75)]),
    ("create:mixing", &[(0.125, 0.5), (0.125, 0.5)]),
    ("create:package_pop", &[(0.75, 1.0), (0.25, 1.15)]),
    ("create:packager", &[(0.5, 0.75)]),
    ("create:potato_hit", &[(0.75, 0.75), (0.75, 1.25)]),
    ("create:saw_activate_stone", &[(0.125, 1.25)]),
    ("create:saw_activate_wood", &[(0.75, 1.5)]),
    ("create:schematicannon_finish", &[(1.0, 0.7)]),
    ("create:schematicannon_launch_block", &[(0.1, 1.1)]),
    ("create:scroll_value", &[(0.124, 1.0)]),
    ("create:wrench_remove", &[(0.25, 0.75), (0.25, 0.75)]),
    ("create:wrench_rotate", &[(0.25, 1.25)]),
];

/// What to play for `id`: event, volume and pitch. `create:wrench_rotate` is one of `SHARES`, the
/// sounds with files of their own are played as asked.
pub(crate) fn parts(id: &str, volume: f32, pitch: f32) -> Vec<(String, f32, f32)> {
    let Ok(at) = SHARES.binary_search_by(|(n, _)| (*n).cmp(id)) else { return vec![(id.to_owned(), volume, pitch)] };
    let name = |i| if i == 0 { id.to_owned() } else { format!("{id}_compounded_{i}") };
    SHARES[at].1.iter().enumerate().map(|(i, (v, p))| (name(i), v * volume, p * pitch)).collect()
}

/// `SoundEntry.playOnServer`.
pub(crate) fn play(host: &mut dyn ServerHost, level: LevelRef, id: &str, at: [f64; 3], source: SoundSource, volume: f32, pitch: f32) {
    for (event, volume, pitch) in parts(id, volume, pitch) {
        let _ = level.play_sound(host, &event, at, source, volume, pitch);
    }
}

/// `SoundEntry.playAt`: only for this player.
pub(crate) fn play_local(host: &dyn ClientHost, id: &str, at: [f64; 3], source: SoundSource, volume: f32, pitch: f32) {
    for (event, volume, pitch) in parts(id, volume, pitch) {
        let _ = host.play_local_sound(&SoundPlay::at(&event, source, at).with_volume(volume).with_pitch(pitch), 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shares_multiply_and_come_together() {
        assert!(SHARES.windows(2).all(|w| w[0].0 < w[1].0));
        let crank = parts("create:cranking", 4.0, 0.65);
        assert_eq!(crank.len(), 2);
        assert_eq!((crank[1].0.as_str(), crank[0].1, crank[0].2), ("create:cranking_compounded_1", 0.3, 0.325));
        assert_eq!(parts("create:spout", 0.5, 2.0), [("create:spout".to_owned(), 0.5, 2.0)]);
    }
}
