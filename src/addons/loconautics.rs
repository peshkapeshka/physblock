//! Create: Loconautics by Lycoris (code and data MIT, pictures and models All Rights Reserved: the game reads
//! them from the original file), after version 0.1.6BETA, commit 2335037. So far the grates,
//! the bolted casings, the transmission and carriages that roll on the rails (no drive yet).

pub(crate) mod joined;
mod palette;
pub(crate) mod sprites;
pub(crate) mod picker;
pub(crate) mod train;
pub(crate) mod transmission;

use mod_api::{BlockPart, InteractionResult, Registrar, ServerHost, SoundSource};
use rapier3d_f64::glamx::IVec3;

pub(crate) const ADDON: super::Addon = super::Addon { id: "loconautics", namespace: "loconautics" };

/// `ColorOrder.ORDER`
const DYES: [&str; 16] = [
    "white", "light_gray", "gray", "black", "brown", "red", "orange", "yellow", "lime", "green", "cyan", "light_blue", "blue", "purple", "magenta", "pink",
];
/// The colour of what is not dyed.
const PLAIN: &str = "industrial";
/// `Grates.TYPES`
const GRATES: [&str; 8] = ["plain", "brace", "net", "mesh", "frame", "scaffold", "lattice", "grille"];

/// `GrateWrap`
const WRAPS: [&str; 8] = ["amethyst", "copper", "diamond", "emerald", "gold", "obsidian", "redstone", "zinc"];
const COLORS: usize = DYES.len() + 1;

fn color(i: usize) -> &'static str {
    DYES.get(i).copied().unwrap_or(PLAIN)
}

/// Which colour the casing `loconautics:<colour>_bolted` is of.
pub(crate) fn bolted(name: &str) -> Option<usize> {
    let name = name.strip_prefix("loconautics:")?.strip_suffix("_bolted")?;
    (0..COLORS).find(|i| color(*i) == name)
}

pub(crate) fn bolted_name(i: usize) -> String {
    format!("loconautics:{}_bolted", color(i))
}

/// A pipe in a bolted casing.
pub(crate) fn pipe(block: &str) -> bool {
    block.strip_suffix("_encased_fluid_pipe").is_some_and(|name| bolted(name).is_some())
}

/// `BoltedCasings.addToCreateBlockEntities`: shafts and cogwheels in bolted casings.
pub(crate) fn kinetic_blocks() -> Vec<String> {
    (0..COLORS).flat_map(|i| ["shaft", "cogwheel", "large_cogwheel"].map(|what| format!("{}_encased_{what}", bolted_name(i)))).collect()
}

pub(crate) fn pipe_blocks() -> Vec<String> {
    (0..COLORS).map(|i| format!("{}_encased_fluid_pipe", bolted_name(i))).collect()
}

fn is_dye(held: &str) -> bool {
    held.starts_with("minecraft:") && held.ends_with("_dye")
}

/// `BoltedCasingBlock.encasedFor`: what the casing becomes with this item in it, for a player who looks along `axis`.
fn filled(casing: &str, held: &str, axis: usize) -> Option<String> {
    let name = casing.strip_suffix("_casing").filter(|n| bolted(n).is_some())?;
    let a = ["x", "y", "z"][axis];
    Some(match held {
        "create:shaft" => format!("{name}_encased_shaft[axis={a}]"),
        "create:cogwheel" | "create:large_cogwheel" => format!("{name}_encased_{}[axis={a},bottom_shaft=false,top_shaft=false]", &held["create:".len()..]),
        "create:fluid_pipe" => {
            let open = |i: usize| i == axis;
            format!("{name}_encased_fluid_pipe[down={y},east={x},north={z},south={z},up={y},west={x}]", x = open(0), y = open(1), z = open(2))
        }
        _ => return None,
    })
}

pub(super) fn register(r: &mut dyn Registrar) {
    transmission::register(r);
    train::register();
    picker::register(r);
    for i in 0..COLORS {
        let id = format!("{}_casing", bolted_name(i));
        let key = r.block_key(&id);
        r.block_part(key, Dyed);
        crate::api::wrench::allow(&id);
        let block = id.clone();
        crate::api::clicks::takes(&id, move |_, held| ADDON.on() && (is_dye(held) || filled(&block, held, 0).is_some()));
    }
    for color in DYES.into_iter().chain([PLAIN]) {
        for kind in GRATES {
            let id = format!("loconautics:{color}_{kind}_grate");
            let key = r.block_key(&id);
            r.block_part(key, Dyed);
            // The hand swings at once.
            crate::api::clicks::takes(&id, |_, held| is_dye(held) && ADDON.on());
        }
    }
}

/// `DyedBlock.paintedState`: the same block in another colour, with its other properties.
fn painted(state: &str, dye: &str) -> Option<String> {
    let rest = state.strip_prefix("loconautics:")?;
    // `light_gray` and `light_blue` first, or `gray` and `blue` would never see them.
    let old = DYES.into_iter().chain([PLAIN]).filter(|c| rest.strip_prefix(c).is_some_and(|r| r.starts_with('_'))).max_by_key(|c| c.len())?;
    (old != dye && DYES.contains(&dye)).then(|| format!("loconautics:{dye}{}", &rest[old.len()..]))
}

struct Dyed;

#[mod_api::horizon_part]
impl BlockPart for Dyed {
    /// `DyedBlock.paint`
    fn use_item_on(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseItemOnEvent<'_>) -> Option<InteractionResult> {
        let c = e.click;
        let id = c.stack?.item().id(&*host).to_string();
        if !ADDON.on() {
            return None;
        }
        let state = host.block_state_string(e.state)?;
        let dye = id.strip_prefix("minecraft:").and_then(|d| d.strip_suffix("_dye"));
        let [yaw, pitch] = host.player(c.player)?.entity().rotation(&*host)?;
        let look = crate::kinetics::axis_sign(crate::mech::nearest_dir(crate::mech::look_vec(yaw, pitch))).0;
        // `paint` first, then `encasedFor`.
        let (new, sound) = match dye {
            Some(dye) => (painted(&state, dye)?, None),
            None => (filled(crate::kinetics::block_of(&state), &id, look)?, Some("minecraft:block.netherite_block.place")),
        };
        let player = host.player(c.player)?;
        if player.may_build(&*host) != Some(true) {
            return Some(InteractionResult::Fail);
        }
        let level = player.entity().level(&*host)?;
        let pos = IVec3::from_array(c.pos);
        crate::balloon::set(host, level, pos, &new);
        if !player.has_infinite_materials(&*host).unwrap_or(false) {
            let living = mod_api::LivingRef::new(player.entity());
            let left = living.hand_item(&*host, c.hand).and_then(|s| s.shrink(1));
            let _ = living.set_hand_item(host, c.hand, left);
        }
        let pitch = if sound.is_some() { 0.8 } else { 1.0 };
        let _ = level.play_sound(host, sound.unwrap_or("minecraft:item.dye.use"), (pos.as_dvec3() + 0.5).to_array(), SoundSource::Blocks, 1.0, pitch);
        Some(InteractionResult::Success)
    }
}

#[cfg(test)]
fn kinds_for_the_picker() -> Vec<String> {
    let grates = (0..COLORS).flat_map(|c| GRATES.map(|k| format!("loconautics:{}_{k}_grate", color(c))));
    grates.chain((0..COLORS).map(|c| format!("{}_casing", bolted_name(c)))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_casing_takes_what_it_can_hold() {
        let casing = "loconautics:light_blue_bolted_casing";
        assert_eq!(filled(casing, "create:shaft", 0).as_deref(), Some("loconautics:light_blue_bolted_encased_shaft[axis=x]"));
        assert_eq!(filled(casing, "create:fluid_pipe", 2).as_deref(), Some("loconautics:light_blue_bolted_encased_fluid_pipe[down=false,east=false,north=true,south=true,up=false,west=false]"));
        assert_eq!(filled("loconautics:red_mesh_grate", "create:shaft", 0), None);
        for block in kinetic_blocks() {
            let state = format!("{block}[axis=z{}]", if block.ends_with("shaft") { "" } else { ",bottom_shaft=true,top_shaft=false" });
            let node = crate::kinetics::parse(&state).expect("a kinetic block");
            assert_eq!(crate::kinetics::state_string(&node), state);
        }
        assert_eq!(crate::kinetics::casing_of_item("loconautics:pink_bolted_casing").map(crate::kinetics::casing_name).as_deref(), Some("loconautics:pink_bolted"));
        assert!(pipe_blocks().iter().all(|b| pipe(b) && crate::fluids::pipe_block(b) == crate::fluids::ENCASED));
        assert_eq!(crate::kinetics::casing_of_item("create:copper_casing"), None);
    }

    #[test]
    fn a_dye_keeps_the_wrap() {
        assert_eq!(painted("loconautics:light_gray_net_grate[wrap=gold]", "gray").as_deref(), Some("loconautics:gray_net_grate[wrap=gold]"));
        assert_eq!(painted("loconautics:industrial_plain_grate[wrap=none]", "light_blue").as_deref(), Some("loconautics:light_blue_plain_grate[wrap=none]"));
        assert_eq!(painted("loconautics:red_mesh_grate[wrap=none]", "red"), None);
        assert_eq!(painted("loconautics:red_mesh_grate[wrap=none]", "industrial"), None);
        assert_eq!(painted("minecraft:red_wool", "blue"), None);
    }
}
