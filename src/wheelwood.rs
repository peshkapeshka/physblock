//! The wood of water wheels: Create 6.0.10 `WaterWheelBlockEntity.applyMaterialIfValid`,
//! `WaterWheelStructuralBlock.useItemOn` and `WaterWheelRenderer.generateModel`.
//!
//! The retextured models are written by `tools/gen_wheels.py`. Planks of other mods
//! (`create:water_wheel_planks`) can be put in too, but show the default wood.

use super::*;
use mod_api::{Compound, Host, InteractionResult, LevelRef, ServerHost, Tag};

const KEY: &str = "Material";
const DEFAULT: &str = "minecraft:spruce_planks";

macro_rules! woods {
    ($($wood:literal)*) => {
        /// Wood, small wheel, large wheel, large wheel with another one behind it.
        const WOODS: &[(&str, [&str; 3])] = &[$((concat!("minecraft:", $wood, "_planks"), [
            concat!("physblock:block/water_wheel/", $wood, "_small"),
            concat!("physblock:block/water_wheel/", $wood, "_large"),
            concat!("physblock:block/water_wheel/", $wood, "_extension"),
        ])),*];
    };
}
woods!("spruce" "oak" "birch" "jungle" "acacia" "dark_oak" "mangrove" "cherry" "pale_oak" "bamboo" "crimson" "warped");

pub(crate) fn models() -> impl Iterator<Item = &'static str> {
    WOODS.iter().flat_map(|w| w.1)
}

fn material(nbt: Option<&Compound>) -> String {
    match nbt.and_then(|c| c.get(&KEY.into())).and_then(|m| m.get("Name")) {
        Some(Tag::String(s)) => s.to_string_lossy(),
        _ => DEFAULT.to_owned(),
    }
}

/// The model of a wheel with this data (none: the default wood).
pub(crate) fn model(nbt: Option<&Compound>, large: bool, extension: bool) -> &'static str {
    let wood = material(nbt);
    let models = WOODS.iter().find(|w| w.0 == wood).unwrap_or(&WOODS[0]).1;
    models[match (large, extension) {
        (false, _) => 0,
        (true, false) => 1,
        (true, true) => 2,
    }]
}

pub(crate) fn update_tag(nbt: &Compound) -> Option<Compound> {
    let mut c = Compound::new();
    c.insert(KEY.into(), nbt.get(&KEY.into())?.clone());
    Some(c)
}

/// The wheel a click on `p` goes to: itself, or the one its frame belongs to.
fn wheel(host: &dyn Host, level: LevelRef, p: IVec3, state: &str) -> Option<IVec3> {
    let (mut p, mut s) = (p, state.to_owned());
    for _ in 0..3 {
        match kinetics::block_of(&s) {
            "create:water_wheel" | "create:large_water_wheel" => return Some(p),
            "create:water_wheel_structure" => p += transport::facing_vec(&s)?,
            _ => return None,
        }
        s = transport::state_at(host, level, p);
    }
    None
}

/// `WaterWheelFluidSpreadMixin`: a fluid on top of a wheel leaves it only along the turning
/// direction, never to the wheel's sides.
pub(crate) fn holds_fluid(level: &dyn mod_api::LevelHost, from: IVec3, to: IVec3) -> bool {
    let d = to - from;
    if d.y != 0 {
        return false;
    }
    let state = |p: IVec3| level.block_state(p.to_array()).and_then(|b| level.state_string(b)).unwrap_or_default();
    let mut p = from - IVec3::Y;
    for _ in 0..3 {
        let s = state(p);
        match kinetics::block_of(&s) {
            "create:water_wheel" | "create:large_water_wheel" => {
                return kinetics::parse(&s).is_some_and(|n| d.to_array()[n.axis] != 0);
            }
            "create:water_wheel_structure" => {
                let Some(f) = transport::facing_vec(&s) else { return false };
                p += f;
            }
            _ => return false,
        }
    }
    false
}

/// The wheel that would take the held planks.
pub(crate) fn takes(host: &dyn Host, level: LevelRef, p: IVec3, state: &str, held: &str) -> Option<IVec3> {
    if !kinetics::block_of(state).contains("water_wheel") || held.is_empty() {
        return None;
    }
    let block = host.item_block(host.item_key(&mod_api::Identifier::parse(held).ok()?)?)?;
    if !host.block_in_tag(block, "create:water_wheel_planks").unwrap_or(false) {
        return None;
    }
    let p = wheel(host, level, p, state)?;
    let data = host.block_entity(level, p.to_array()).and_then(|be| be.data(host));
    (material(data.as_ref()) != block.id(host).as_str()).then_some(p)
}

pub(crate) fn click(host: &mut dyn ServerHost, click: &mod_api::BlockClick<'_>, state: &str) -> Option<InteractionResult> {
    let held = click.stack?.item().id(&*host).to_string();
    let level = level_of(&*host, click.dimension.key().id())?;
    let p = takes(&*host, level, IVec3::from_array(click.pos), state, &held)?;
    let block = host.item_block(click.stack?.item())?.id(&*host).to_string();
    let mut name = Compound::new();
    name.insert("Name".into(), Tag::String(block.as_str().into()));
    let mut c = Compound::new();
    c.insert(KEY.into(), Tag::Compound(name));
    host.block_entity(level, p.to_array())?.merge_data(host, c).ok()?;
    host.block_entity_sync(p.to_array());
    fx::destroyed(host, level, p, &block);
    Some(InteractionResult::Success)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wheel_is_spruce_until_it_gets_other_planks() {
        let with = |s: &str| {
            let mut name = Compound::new();
            name.insert("Name".into(), Tag::String(s.into()));
            let mut c = Compound::new();
            c.insert(KEY.into(), Tag::Compound(name));
            c
        };
        assert_eq!(model(None, false, false), "physblock:block/water_wheel/spruce_small");
        assert_eq!(model(Some(&with("minecraft:crimson_planks")), true, false), "physblock:block/water_wheel/crimson_large");
        assert_eq!(model(Some(&with("aether:skyroot_planks")), true, true), "physblock:block/water_wheel/spruce_extension");
    }
}
