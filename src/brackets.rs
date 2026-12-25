//! Create 6.0.10 (MIT): BracketBlock.getSuitableBracket, BracketBlockItem.useOn,
//! BracketedBlockEntityBehaviour, BracketedKineticBlockModel, PipeAttachmentModel,
//! IWrenchableWithBracket.tryRemoveBracket. Use the actual jar blockstate model,
//! drawn on the host block entity, not a placed block in the adjacent cell.
use super::*;
use mod_api::{Compound, HostSide, InteractionResult, ItemKey, ItemPart, ItemStack, Tag};
use std::sync::OnceLock;

pub(crate) const KEY: &str = "PbBracket";
const ITEMS: [&str; 2] = ["create:wooden_bracket", "create:metal_bracket"];
static KEYS: OnceLock<[ItemKey; 2]> = OnceLock::new();
struct Bracket;
pub(crate) fn register(r: &mut dyn mod_api::Registrar) {
    let keys = ITEMS.map(|id| r.item_key(id));
    let _ = KEYS.set(keys);
    for key in keys {
        r.item_part(key, Bracket);
    }
}
fn kind(s: &str) -> Option<&'static str> {
    Some(match kinetics::block_of(s) {
        "create:shaft" => "shaft",
        "create:cogwheel" | "create:large_cogwheel" => "cog",
        "create:glass_fluid_pipe" => "pipe",
        crate::fluids::PIPE if crate::pipes::straight_regular(s).is_some() => "pipe",
        _ => return None,
    })
}
pub(crate) fn takes(s: &str, item: &str) -> bool {
    ITEMS.contains(&item) && kind(s).is_some()
}
// Encode the actual BlockState of the attachment by registry name, never its runtime index.
fn suitable(item: &str, s: &str, d: IVec3) -> Option<String> {
    let ty = kind(s)?;
    let t = if kinetics::block_of(s) == crate::fluids::PIPE {
        ["x", "y", "z"][crate::pipes::straight_regular(s)?]
    } else {
        kinetics::prop(s, "axis")?
    };
    let a = if d.x != 0 {
        "x"
    } else if d.y != 0 {
        "y"
    } else {
        "z"
    };
    if a == t {
        return None;
    }
    let along = if a != "z" { t != "z" } else { t != "y" };
    Some(format!(
        "{item}[axis_along_first={along},facing={},type={ty}]",
        plotsrv::direction_name(d)
    ))
}
fn saved(c: &Compound) -> Option<String> {
    let Tag::String(v) = c.get(&KEY.into())? else {
        return None;
    };
    let s = v.to_string_lossy();
    ITEMS.contains(&kinetics::block_of(&s)).then_some(s)
}
static DISLODGED: std::sync::LazyLock<
    Mutex<HashMap<String, std::collections::BTreeSet<[i32; 3]>>>,
> = std::sync::LazyLock::new(|| Mutex::new(HashMap::new()));
pub(crate) fn pipe_changed(dim: &str, p: IVec3, old: &str, new: &str) {
    if kinetics::block_of(old) == crate::fluids::PIPE
        && kinetics::block_of(new) == crate::fluids::PIPE
        && (kinetics::prop(old, "waterlogged") != kinetics::prop(new, "waterlogged")
            || crate::pipes::straight_regular(old) != crate::pipes::straight_regular(new))
    {
        DISLODGED
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .entry(dim.to_owned())
            .or_default()
            .insert(p.to_array());
    }
}
pub(crate) fn flush_pipes(h: &mut dyn ServerHost, l: LevelRef) {
    let Some(dim) = l.dimension().id(&*h) else {
        return;
    };
    let work = DISLODGED
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(&dim)
        .unwrap_or_default();
    for p in work {
        let Some(s) = l
            .block_state(&*h, p)
            .and_then(|st| h.block_state_string(st))
        else {
            continue;
        };
        if kinetics::block_of(&s) != crate::fluids::PIPE {
            continue;
        }
        let Some(bracket) = h
            .block_entity(l, p)
            .and_then(|be| be.data(&*h))
            .and_then(|c| saved(&c))
        else {
            continue;
        };
        if write(h, l, p, "")
            && let Some(it) = crate::sawing::stack_of(&*h, kinetics::block_of(&bracket), 1)
        {
            let _ = l.pop_resource(h, p, it);
        }
    }
}
pub(crate) fn pipe_lock(h: &dyn Host, l: LevelRef, p: IVec3, s: &str) -> Option<usize> {
    let axis = crate::pipes::straight_regular(s)?;
    let data = h.block_entity(l, p.to_array())?.data(h)?;
    saved(&data).map(|_| axis)
}
fn write(h: &mut dyn ServerHost, l: LevelRef, pos: [i32; 3], s: &str) -> bool {
    let Some(be) = h.block_entity(l, pos) else {
        return false;
    };
    let mut c = Compound::new();
    c.insert(KEY.into(), Tag::String(s.into()));
    if be.merge_data(h, c).is_err() {
        return false;
    }
    h.block_entity_sync(pos);
    crate::girders::bracket_changed(&*h, l, pos);
    if l.block_state(&*h, pos)
        .and_then(|st| h.block_state_string(st))
        .is_some_and(|s| kinetics::block_of(&s) == crate::fluids::PIPE)
    {
        crate::pipes::refresh_local_regular(h, l, IVec3::from_array(pos));
    }
    if let Some(st) = l.block_state(&*h, pos) {
        let _ = l.update_neighbors(h, pos, st, mod_api::NeighbourUpdate::Neighbours);
    }
    true
}
#[mod_api::horizon_part]
impl ItemPart for Bracket {
    fn use_on(&self, host: HostSide, e: &mut mod_api::UseOnEvent<'_>) -> Option<InteractionResult> {
        let HostSide::Server(h) = host else {
            let HostSide::Client(c) = host else {
                return None;
            };
            let p = c.local_player()?;
            let l = p.entity().level(&*c)?;
            let s = c.block_state_string(l.block_state(&*c, e.pos)?)?;
            return Some(if takes(&s, e.stack.item().id(&*c).as_str()) {
                InteractionResult::Success
            } else {
                InteractionResult::Fail
            });
        };
        let p = h.player(e.player)?;
        let l = p.entity().level(&*h)?;
        let s = h.block_state_string(l.block_state(&*h, e.pos)?)?;
        let held = e.stack.item().id(&*h).to_string();
        if !takes(&s, &held) {
            return Some(InteractionResult::Fail);
        }
        let orient = suitable(&held, &s, IVec3::from_array(e.face)).or_else(|| {
            let [yaw, pitch] = p.entity().rotation(&*h)?;
            suitable(
                &held,
                &s,
                -crate::packager::ordered_by_nearest(yaw, pitch)[0],
            )
        });
        let Some(orient) = orient else {
            return Some(InteractionResult::SuccessServer);
        };
        let old = h.block_entity(l, e.pos)?.data(&*h).and_then(|c| saved(&c));
        if old.as_deref() == Some(orient.as_str()) {
            return Some(InteractionResult::SuccessServer);
        }
        if !write(h, l, e.pos, &orient) {
            return Some(InteractionResult::Fail);
        }
        let at = (IVec3::from_array(e.pos).as_dvec3() + 0.5).to_array();
        let _ = l.play_sound(
            h,
            if held == ITEMS[0] {
                "minecraft:block.scaffolding.place"
            } else {
                "minecraft:block.netherite_block.place"
            },
            at,
            mod_api::SoundSource::Blocks,
            0.75,
            1.,
        );
        if !p.is_creative(&*h).unwrap_or(false) {
            let _ = mod_api::LivingRef::new(p.entity()).set_hand_item(
                h,
                e.hand,
                e.stack.clone().shrink(1),
            );
            if let Some(v) =
                old.and_then(|s| crate::sawing::stack_of(&*h, kinetics::block_of(&s), 1))
            {
                let _ = p.give_stack(h, v);
            }
        }
        Some(InteractionResult::SuccessServer)
    }
}
pub(crate) fn sync_tag(nbt: &Compound) -> Option<Compound> {
    let mut c = Compound::new();
    c.insert(KEY.into(), nbt.get(&KEY.into())?.clone());
    Some(c)
}
pub(crate) fn render(
    h: &dyn mod_api::ClientHost,
    draw: &mut dyn mod_api::BlockEntityDrawContext,
    nbt: &Compound,
) {
    let Some(s) = saved(nbt) else { return };
    let Some(key) = h.block_key(kinetics::block_of(&s)) else {
        return;
    };
    let (Some(a), Some(d), Some(t)) = (
        kinetics::prop(&s, "axis_along_first"),
        kinetics::prop(&s, "facing"),
        kinetics::prop(&s, "type"),
    ) else {
        return;
    };
    draw.still();
    draw.block(key, &[("axis_along_first", a), ("facing", d), ("type", t)]);
}
pub(crate) fn remove(
    h: &mut dyn ServerHost,
    p: PlayerRef,
    l: LevelRef,
    pos: [i32; 3],
    state: &str,
) -> bool {
    if kind(state).is_none() {
        return false;
    }
    let Some(s) = h
        .block_entity(l, pos)
        .and_then(|be| be.data(&*h))
        .and_then(|nbt| saved(&nbt))
    else {
        return false;
    };
    if !write(h, l, pos, "") {
        return false;
    }
    if !p.is_creative(&*h).unwrap_or(false)
        && let Some(st) = crate::sawing::stack_of(&*h, kinetics::block_of(&s), 1)
    {
        let _ = p.give_stack(h, st);
    }
    true
}
pub(crate) fn drops(e: &mut mod_api::PreRemoveSideEffectsEvent<'_>) {
    if let Some(s) = saved(&e.entity.nbt)
        && let Some(i) = ITEMS.iter().position(|&v| v == kinetics::block_of(&s))
        && let Some(st) = KEYS.get().and_then(|keys| ItemStack::new(keys[i], 1))
    {
        e.drops.push(st);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bracket_fit() {
        for item in ITEMS {
            for b in [
                "create:shaft",
                "create:cogwheel",
                "create:large_cogwheel",
                "create:glass_fluid_pipe",
            ] {
                for a in ["x", "y", "z"] {
                    let state = format!("{b}[axis={a}]");
                    let dirs = [
                        IVec3::X,
                        IVec3::NEG_X,
                        IVec3::Y,
                        IVec3::NEG_Y,
                        IVec3::Z,
                        IVec3::NEG_Z,
                    ];
                    assert_eq!(
                        dirs.iter()
                            .filter(|&&d| suitable(item, &state, d).is_some())
                            .count(),
                        4
                    );
                }
            }
        }
        assert_eq!(
            suitable(ITEMS[0], "create:shaft[axis=x]", IVec3::NEG_Y).as_deref(),
            Some("create:wooden_bracket[axis_along_first=true,facing=down,type=shaft]")
        );
        assert!(suitable(ITEMS[0], "minecraft:stone", IVec3::Y).is_none());
        assert!(takes("create:fluid_pipe[east=drain,west=rim]", ITEMS[0]));
        assert!(!takes("create:fluid_pipe[east=drain,south=rim]", ITEMS[0]));
        assert_eq!(
            suitable(ITEMS[0], "create:fluid_pipe[east=drain,west=rim]", IVec3::Y).as_deref(),
            Some("create:wooden_bracket[axis_along_first=true,facing=up,type=pipe]")
        );
    }
}
