//! Create (MIT): ExperienceNuggetItem, SequencedAssemblyItem, AllDataComponents,
//! and TagDependentIngredientItem for the crushed ore creative entries.

use mod_api::{ClientHost, Compound, Hand, Host, HostSide, InteractionResult, Registrar, SoundPlay, SoundSource, Tag};
use rapier3d_f64::glamx::{DQuat, DVec3};

#[path = "material_assembly.rs"]
pub(crate) mod assembly;
#[path = "material_washing.rs"]
pub(crate) mod washing;
#[path = "material_experience.rs"]
pub(crate) mod experience;
#[path = "material_legacy.rs"]
pub(crate) mod legacy;

pub(crate) const TAB: &str = "physblock:kinetics";
pub(crate) const SEQUENCED_ASSEMBLY: &str = "create:sequenced_assembly";
const SOUND: &str = "minecraft:block.amethyst_block.break";
const COMPAT_METALS: &[&str] = &[
    "osmium", "platinum", "silver", "tin", "lead", "quicksilver", "aluminum", "uranium", "nickel",
];

/// HMOD recipes are under the server's passive pack, unlike the items and
/// tags listed in the window's resource root. Ask for each standard family
/// read by the crafting interface and recipe viewers. The engine sends the
/// final server generation, preserving other packs' overrides/conditions.
pub(crate) const STANDARD_RECIPE_TYPES: &[&str] = &[
    "minecraft:crafting",
    "minecraft:stonecutting",
    "minecraft:smithing",
    "minecraft:smelting",
    "minecraft:blasting",
    "minecraft:smoking",
    "minecraft:campfire_cooking",
];

pub(crate) fn register(r: &mut dyn Registrar) {
    r.register_recipe_type(SEQUENCED_ASSEMBLY);
    r.register_raw_recipe_serializer(SEQUENCED_ASSEMBLY, SEQUENCED_ASSEMBLY);
    experience::register(r);
    legacy::register(r);
    let key = r.item_key("create:experience_nugget");
    r.item_part(key, ExperienceNugget);
    for item in ["create:incomplete_precision_mechanism", "create:unprocessed_obsidian_sheet", "create:incomplete_track"] {
        let key = r.item_key(item);
        r.item_part(key, SequencedAssemblyItem);
    }
}

pub(crate) fn compat_visible(host: &dyn Host, item: &str) -> bool {
    let Some(metal) = item.strip_prefix("create:crushed_raw_") else { return false };
    if !COMPAT_METALS.contains(&metal) {
        return false;
    }
    let ore = mod_api::Identifier::parse(&format!("c:ores/{metal}")).expect("valid ore tag");
    let tags = host.tags();
    tags.key(&ore).and_then(|key| tags.items(key)).is_some_and(|items| !items.is_empty())
}

pub(crate) fn add_creative_items(host: &dyn ClientHost, event: &mut mod_api::BuildCreativeModeTabContentsEvent<'_>) {
    if event.tab != TAB {
        return;
    }
    let index = event.items.iter()
        .position(|stack| stack.item().id(host) == "create:crushed_raw_zinc")
        .map_or(event.items.len(), |index| index + 1);
    let compat = COMPAT_METALS.iter().filter_map(|metal| {
        let id = format!("create:crushed_raw_{metal}");
        if !compat_visible(host, &id) {
            return None;
        }
        crate::sawing::stack_of(host, &id, 1)
    });
    event.items.splice(index..index, compat);
}

struct ExperienceNugget;

/// `ExperienceNuggetItem.use`: one nugget with Shift, the whole stack otherwise.
/// The original partitions the experience into at most five moving orbs.
pub(crate) fn orb_values(amount: i32) -> impl Iterator<Item = i32> {
    let total = 3 * amount;
    let orbs = if amount == 1 { 1 } else { 5 };
    let value_per_orb = 1 + total / orbs;
    (0..orbs).map(move |i| value_per_orb.min(total - i * value_per_orb)).filter(|&value| value != 0)
}

#[mod_api::horizon_part]
impl mod_api::ItemPart for ExperienceNugget {
    fn use_item(&self, host: HostSide, e: &mut mod_api::UseItemEvent<'_>) -> Option<InteractionResult> {
        let host = match host {
            HostSide::Client(host) => {
                if let Some(at) = host.local_player().and_then(|p| p.entity().position(host)) {
                    let center = at.map(|axis| axis.floor() + 0.5);
                    let sound = SoundPlay::at(SOUND, SoundSource::Players, center).with_volume(0.5);
                    host.play_local_sound(&sound, 0);
                }
                return Some(InteractionResult::Consume);
            }
            HostSide::Server(host) => host,
        };
        let player = host.player(e.player)?;
        let entity = player.entity();
        let level = entity.level(host)?;
        let dimension = level.dimension().id(host)?;
        let eye = DVec3::from_array(entity.eye_position(host)?);
        let look = DVec3::from_array(entity.view_vector(host)?);
        let [yaw, _] = entity.rotation(host)?;
        let side = DQuat::from_rotation_y(-f64::from(yaw).to_radians()) * DVec3::new(-0.75, 0.0, 0.0);
        let at = (eye + look * 0.5 + look.cross(side)).to_array();
        let count = e.stack.count();
        let amount = if entity.is_shift_key_down(host).unwrap_or(false) { 1 } else { count };
        let slot = match e.hand {
            Hand::Main => player.selected_slot(host)? as u32,
            Hand::Off => 40,
        };
        let remainder = e.stack.clone().shrink(amount);
        if player.set_inventory_slot(host, slot, remainder).is_err() {
            return Some(InteractionResult::Fail);
        }

        for value in orb_values(amount as i32) {
            let offset = DVec3::from_array(std::array::from_fn(|_| crate::fx::rand() - 0.5)).normalize_or_zero();
            let motion = look * 0.2 + DVec3::Y * 0.2 + offset * 0.1;
            let mut nbt = Compound::new();
            nbt.insert("Value".into(), Tag::Short(value as i16));
            let velocity: Vec<_> = motion.to_array().into_iter()
                .map(|axis| Tag::Double(axis.to_bits()))
                .collect();
            nbt.insert("Motion".into(), Tag::List(velocity.into()));
            let _ = host.summon(&dimension, "minecraft:experience_orb", at, nbt);
        }
        Some(if amount < count { InteractionResult::Success } else { InteractionResult::Consume })
    }
}

struct SequencedAssemblyItem;

#[mod_api::horizon_part]
impl mod_api::ItemPart for SequencedAssemblyItem {
    fn tooltip(&self, host: &dyn ClientHost, e: &mut mod_api::TooltipEvent<'_>) {
        assembly::tooltip(host, e);
    }

    fn item_bar(&self, _host: &dyn ClientHost, e: &mut mod_api::ItemBarEvent<'_>) {
        let progress = match crate::package::own(e.stack, SEQUENCED_ASSEMBLY) {
            Some(Tag::Compound(data)) => match data.get(&"progress".into()) {
                Some(Tag::Float(bits)) => f32::from_bits(*bits),
                Some(Tag::Double(bits)) => f64::from_bits(*bits) as f32,
                _ => 0.0,
            },
            _ => 0.0,
        }.clamp(0.0, 1.0);
        let channel = |from: f32, to: f32| (from + (to - from) * progress) as u32;
        let color = (channel(255.0, 70.0) << 16) | (channel(192.0, 255.0) << 8) | channel(116.0, 224.0);
        *e.bar = Some(((progress * 13.0).round() as i32, color));
    }
}

#[cfg(test)]
mod tests {
    use super::orb_values;

    #[test]
    fn experience_nugget_uses_creates_orb_values() {
        assert_eq!(orb_values(1).collect::<Vec<_>>(), [3]);
        assert_eq!(orb_values(2).collect::<Vec<_>>(), [2, 2, 2, -2]);
        assert_eq!(orb_values(64).collect::<Vec<_>>(), [39, 39, 39, 39, 36]);
    }
}
