//! Create Deco by talrey (CC0), commit 0863b77. Most of its blocks need no code: they are data files that
//! `tools/import_create_deco.py` writes from the original's Java.

use super::Addon;
use crate::api::vec_of;
use crate::plotsrv::with_prop;
use glamx::IVec3;
use mod_api::{BlockPart, BlockState, BlockUpdateFlags, InteractionResult, RandomSource, Registrar, ServerHost, SoundSource, SupportType};
use rapier3d_f64::glamx;

pub(crate) const ADDON: Addon = Addon { id: "createdeco", namespace: "createdeco" };
const METALS: [&str; 6] = ["andesite", "zinc", "copper", "brass", "iron", "industrial_iron"];

pub(crate) fn register(r: &mut dyn Registrar) {
    for metal in ["andesite", "zinc", "brass", "industrial_iron"] {
        for kind in ["door", "trapdoor"] {
            let key = r.block_key(&format!("createdeco:{metal}_{kind}"));
            r.block_part(key, Opens);
        }
    }
    for metal in METALS {
        let key = r.block_key(&format!("createdeco:{metal}_hull"));
        r.block_part(key, Hull);
        // `MeshFenceBlock.onWrenched`: the post
        crate::api::wrench::on_use(&format!("createdeco:{metal}_mesh_fence"), |host, u| {
            let up = u.state.get("up") != Some("true");
            let Some(b) = host.block_state_id(&with_prop(u.state.as_str(), "up", word(up))) else { return false };
            let _ = u.level.set_block(host, u.pos, b, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS);
            crate::sounds::play(host, u.level, "create:wrench_rotate", (IVec3::from_array(u.pos).as_dvec3() + 0.5).to_array(), SoundSource::Blocks, 1.0, crate::mech::jitter() + 0.5);
            true
        });
        for color in ["yellow", "red", "green", "blue"] {
            let id: &'static str = format!("createdeco:{color}_{metal}_lamp").leak();
            let key = r.block_key(id);
            r.block_part(key, Lamp);
            crate::api::wrench::allow(id);
        }
    }
}

/// Doors and trapdoors that a hand opens too, with the sounds of iron ones.
struct Opens;

#[mod_api::horizon_part]
impl BlockPart for Opens {
    fn use_without_item(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        let s = host.block_state_string(e.state)?;
        let level = crate::level_of(host, host.dimension())?;
        let open = !flag(&s, "open");
        // The other half of a door follows by itself.
        let b = host.block_state_id(&with_prop(&s, "open", word(open)))?;
        let _ = level.set_block(host, e.click.pos, b, BlockUpdateFlags::CLIENTS);
        let kind = if s.contains("_trapdoor") { "trapdoor" } else { "door" };
        let sound = format!("minecraft:block.iron_{kind}.{}", if open { "open" } else { "close" });
        let pitch = 0.9 + level.random(&*host).map(|mut r| r.next_float()).unwrap_or(0.5) * 0.1;
        let at = (IVec3::from_array(e.click.pos).as_dvec3() + 0.5).to_array();
        crate::sounds::play(host, level, &sound, at, SoundSource::Blocks, 1.0, pitch);
        Some(InteractionResult::Success)
    }
}

/// `HullBlock`: its front goes to the clicked block.
struct Hull;

#[mod_api::horizon_part]
impl BlockPart for Hull {
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        let s = with_prop(&level.state_string(e.state)?, "facing", crate::plotsrv::direction_name(-vec_of(e.context.face)));
        level.block_state_id(&s).map(Some)
    }
}

/// `CageLampBlock`: lit by the block it hangs on, the other way round after a click.
struct Lamp;

/// Where the lamp points: away from the block that holds it.
fn points(s: &str) -> IVec3 {
    crate::transport::facing_vec(s).unwrap_or(IVec3::Y)
}

fn flag(s: &str, key: &str) -> bool {
    crate::kinetics::prop(s, key) == Some("true")
}

fn word(on: bool) -> &'static str {
    if on { "true" } else { "false" }
}

#[mod_api::horizon_part]
impl BlockPart for Lamp {
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        let c = &e.context;
        let (pos, d) = (IVec3::new(c.pos.x, c.pos.y, c.pos.z), vec_of(c.face));
        if level.face_sturdy((pos - d).to_array(), crate::decor::block_face(d), SupportType::Center) == Some(false) {
            return Some(None);
        }
        let s = with_prop(&level.state_string(e.state)?, "facing", crate::plotsrv::direction_name(d));
        let s = with_prop(&s, "waterlogged", word(crate::fluids::placed_in_water(level, pos)));
        // The first look at the signal follows with `neighbor_changed`; the original asks the clicked face here.
        level.block_state_id(&s).map(Some)
    }

    fn can_survive(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::CanSurviveEvent) -> Option<bool> {
        let d = points(&level.state_string(e.state)?);
        let pos = IVec3::new(e.pos.x, e.pos.y, e.pos.z);
        Some(level.face_sturdy((pos - d).to_array(), crate::decor::block_face(d), SupportType::Center) != Some(false))
    }

    fn update_shape(&self, level: &mut dyn mod_api::LevelTicksHost, e: &mut mod_api::UpdateShapeEvent) -> Option<BlockState> {
        let d = points(&level.state_string(e.state)?);
        let pos = IVec3::new(e.pos.x, e.pos.y, e.pos.z);
        let held = level.face_sturdy((pos - d).to_array(), crate::decor::block_face(d), SupportType::Center) != Some(false);
        if held { None } else { level.block_state_id("minecraft:air") }
    }

    fn neighbor_changed(&self, level: &mut dyn mod_api::LevelTicksHost, e: &mut mod_api::NeighborChangedEvent) {
        let Some(s) = level.state_string(e.state) else { return };
        let (pos, back) = (IVec3::new(e.pos.x, e.pos.y, e.pos.z), -points(&s));
        let lit = flag(&s, "inverted") ^ (level.signal((pos + back).to_array(), crate::packager::direction(back)) > 0);
        if lit != flag(&s, "lit") {
            let _ = level.schedule_block_tick(pos.to_array(), e.state.block(), 0);
        }
    }

    fn tick_block(&self, level: &mut dyn mod_api::LevelWriteHost, e: &mut mod_api::TickBlockEvent) -> mod_api::Flow {
        let Some(s) = level.state_string(e.state) else { return mod_api::Flow::Continue };
        let (pos, back) = (IVec3::new(e.pos.x, e.pos.y, e.pos.z), -points(&s));
        let lit = flag(&s, "inverted") ^ (level.signal((pos + back).to_array(), crate::packager::direction(back)) > 0);
        if let Some(b) = level.block_state_id(&with_prop(&s, "lit", word(lit))) {
            let _ = level.set_block(pos.to_array(), b, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS);
        }
        mod_api::Flow::Cancel
    }

    fn use_without_item(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        let s = host.block_state_string(e.state)?;
        let level = crate::level_of(host, host.dimension())?;
        let (pos, back) = (IVec3::from_array(e.click.pos), -points(&s));
        let inverted = !flag(&s, "inverted");
        let powered = level.signal(&*host, (pos + back).to_array(), crate::packager::direction(back)).unwrap_or(0) > 0;
        let next = with_prop(&with_prop(&s, "inverted", word(inverted)), "lit", word(inverted ^ powered));
        if let Some(b) = host.block_state_id(&next) {
            let _ = level.set_block(host, pos.to_array(), b, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS);
        }
        let at = (pos.as_dvec3() + 0.5).to_array();
        crate::sounds::play(host, level, "minecraft:block.comparator.click", at, SoundSource::Blocks, 0.3, if inverted { 0.6 } else { 0.5 });
        Some(InteractionResult::Consume)
    }
}
