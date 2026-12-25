//! Create 6.0.10 TreeFertilizerItem / TreesDreamWorld / AllItems (MIT).
//! Horizon's native tree features run against a disposable virtual world.
//! Only background-collected block states cross back to the main level.
use mod_api::{
    BlockFace, BlockShapeKind, BlockState, ClientHost, Flow, Host, HostBlockStates, HostSide,
    HostTransaction, InteractionResult, ItemPart, ItemPlace, ItemResource, LevelRef,
    ParticleOptions, ServerHost, UseOnEvent,
};
use std::cell::RefCell;

const ID: &str = "create:tree_fertilizer";
const MIN_Y: i32 = 6;
const MAX_Y: i32 = 48;
const RADIUS: i32 = 16;
const MAX_WRITES: usize = 4096;
pub type Plan = Vec<([i32; 3], BlockState, bool)>;
pub type Writes = Vec<([i32; 3], BlockState, BlockState)>;
pub type RngState = (u64, Option<f64>);

/// Private synchronous communication with the pinned engine mixin. Nothing
/// here is decoded from a network payload or retained after the click returns.
pub enum Request {
    Plan,
    Stage(Writes, RngState, RngState),
    PublishDrops(Writes),
}
enum Reply {
    Plan(Plan, RngState, RngState),
    Done,
}

struct Job {
    level: LevelRef,
    pos: [i32; 3],
    request: Option<Request>,
    reply: Option<Reply>,
}

thread_local! {
    static JOB: RefCell<Option<Job>> = const { RefCell::new(None) };
}

pub fn take_request(level: LevelRef, pos: [i32; 3]) -> Option<Request> {
    JOB.with(|j| {
        j.borrow_mut()
            .as_mut()
            .filter(|j| j.level == level && j.pos == pos)?
            .request
            .take()
    })
}
fn reply(level: LevelRef, pos: [i32; 3], reply: Reply) -> bool {
    JOB.with(|j| {
        let mut j = j.borrow_mut();
        let Some(j) = j.as_mut().filter(|j| {
            j.level == level && j.pos == pos && j.request.is_none() && j.reply.is_none()
        }) else {
            return false;
        };
        j.reply = Some(reply);
        true
    })
}
pub fn complete(
    level: LevelRef,
    pos: [i32; 3],
    plan: Plan,
    before: RngState,
    after: RngState,
) -> bool {
    plan.len() <= MAX_WRITES && reply(level, pos, Reply::Plan(plan, before, after))
}
pub fn acknowledge(level: LevelRef, pos: [i32; 3]) -> bool {
    reply(level, pos, Reply::Done)
}

/// Coordinates of TreesDreamWorld, before offsetting the origin to the click.
pub fn bounded(pos: [i32; 3]) -> bool {
    (-RADIUS..=RADIUS).contains(&pos[0])
        && (MIN_Y..=MAX_Y).contains(&pos[1])
        && (-RADIUS..=RADIUS).contains(&pos[2])
}
pub fn maximum_writes() -> usize {
    MAX_WRITES
}

fn native(
    h: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
    request: Request,
) -> Option<Reply> {
    let started = JOB.with(|j| {
        let mut j = j.borrow_mut();
        if j.is_some() {
            return false;
        }
        *j = Some(Job {
            level,
            pos,
            request: Some(request),
            reply: None,
        });
        true
    });
    if !started {
        return None;
    }
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            JOB.with(|j| {
                j.borrow_mut().take();
            });
        }
    }
    let _reset = Reset;
    let _ = level.bone_meal(h, pos);
    JOB.with(|j| j.borrow_mut().take()?.reply)
}

pub(crate) fn fallback(e: &mut mod_api::BonemealEvent<'_>) -> Flow {
    let at = [e.pos.x, e.pos.y, e.pos.z];
    if JOB.with(|j| j.borrow().as_ref().is_some_and(|j| j.pos == at)) {
        // A vanilla growth path must never edit the real world if the native
        // sandbox is unavailable. There is no water-plant fallback on saplings.
        e.successful = false;
        Flow::Cancel
    } else {
        Flow::Continue
    }
}

/// Known bonemealable vanilla tree growers, gated by the live saplings tag.
fn sapling(state: &str) -> bool {
    matches!(
        crate::kinetics::block_of(state),
        "minecraft:oak_sapling"
            | "minecraft:spruce_sapling"
            | "minecraft:birch_sapling"
            | "minecraft:jungle_sapling"
            | "minecraft:acacia_sapling"
            | "minecraft:dark_oak_sapling"
            | "minecraft:cherry_sapling"
            | "minecraft:pale_oak_sapling"
            | "minecraft:poplar_sapling"
            | "minecraft:azalea"
            | "minecraft:flowering_azalea"
            | "minecraft:mangrove_propagule"
    ) && crate::kinetics::prop(state, "hanging") != Some("true")
}
pub(crate) fn takes(h: &dyn Host, state: &str, held: &str) -> bool {
    held == ID
        && sapling(state)
        && h.block_key(crate::kinetics::block_of(state))
            .and_then(|b| h.block_in_tag(b, "minecraft:saplings"))
            == Some(true)
}

static PARTICLE: std::sync::OnceLock<mod_api::ParticleKey> = std::sync::OnceLock::new();
pub(crate) fn register(r: &mut dyn mod_api::Registrar) {
    let item = r.item_key(ID);
    r.item_part(item, Fertilizer);
    let _ = PARTICLE.set(r.particle_key("minecraft:happy_villager"));
}

fn gaussian() -> f64 {
    let a = (1.0 - f64::from(crate::fx::rand())).max(f64::MIN_POSITIVE);
    let b = f64::from(crate::fx::rand());
    (-2.0 * a.ln()).sqrt() * (std::f64::consts::TAU * b).cos() * 0.02
}

pub(crate) fn spark(h: &mut dyn ClientHost, level: LevelRef, pos: [i32; 3], state: BlockState) {
    let Some(particle) = PARTICLE.get() else {
        return;
    };
    let shape = level.block_shape(&*h, state, pos, BlockShapeKind::Outline);
    // The pinned client host does not expose outlines. These are the exact
    // current vanilla outline tops from gameplay-facts (not collision tops).
    let height = shape
        .as_deref()
        .map(|s| s.iter().map(|a| a[4]).fold(0.0, f64::max))
        .unwrap_or_else(|| {
            let id = h.block_state_string(state).unwrap_or_default();
            if matches!(
                crate::kinetics::block_of(&id),
                "minecraft:mangrove_propagule" | "minecraft:azalea" | "minecraft:flowering_azalea"
            ) {
                1.0
            } else {
                0.75
            }
        });
    let opts = ParticleOptions::simple(*particle);
    for _ in 0..100 {
        let start = [
            f64::from(pos[0]) + f64::from(crate::fx::rand()),
            f64::from(pos[1]) + f64::from(crate::fx::rand()) * height,
            f64::from(pos[2]) + f64::from(crate::fx::rand()),
        ];
        h.add_particle(&opts, start, [gaussian(), gaussian(), gaussian()]);
    }
}

fn permitted(h: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool {
    if crate::plot::in_area(pos[0], pos[2])
        || !level.in_world_bounds(h, pos).unwrap_or(false)
        || !level.is_loaded(h, pos)
    {
        return false;
    }
    level.world_border(h).is_some_and(|[x0, z0, x1, z1]| {
        let [x, _, z] = pos.map(f64::from);
        x + 1.0 > x0 && z + 1.0 > z0 && x < x1 && z < z1
    })
}

struct Fertilizer;
#[mod_api::horizon_part]
impl ItemPart for Fertilizer {
    fn use_on(&self, host: HostSide, e: &mut UseOnEvent<'_>) -> Option<InteractionResult> {
        match host {
            HostSide::Client(h) => {
                let level = h.local_player()?.level(&*h)?;
                let at = level.block_state(&*h, e.pos)?;
                let state = h.block_state_string(at)?;
                if !takes(&*h, &state, ID) {
                    return None;
                }
                spark(h, level, e.pos, at);
                Some(InteractionResult::Success)
            }
            HostSide::Server(h) => {
                let player = h.player(e.player)?;
                let level = player.level(&*h)?;
                let at = level.block_state(&*h, e.pos)?;
                let state = h.block_state_string(at)?;
                if !takes(&*h, &state, ID) {
                    return None;
                }
                if player.may_build(&*h) != Some(true) || !permitted(&*h, level, e.pos) {
                    return Some(InteractionResult::Fail);
                }
                let Some(Reply::Plan(plan, before, after)) = native(h, level, e.pos, Request::Plan)
                else {
                    return Some(InteractionResult::Fail);
                };
                let mut writes = Vec::new();
                for (pos, new, conductive) in plan {
                    // Reject unavailable/invalid footprint before charging or
                    // making any edit. Never create or load a chunk here.
                    if !permitted(&*h, level, pos)
                        || player.may_use_item_at(&*h, pos, BlockFace::Up, e.stack) != Some(true)
                    {
                        return Some(InteractionResult::Fail);
                    }
                    let old = level.block_state(&*h, pos)?;
                    let hardness = h.block_states().destroy_speed(old)?;
                    if old == new
                        || hardness < 0.0
                        || (!conductive
                            && level
                                .block_shape(&*h, old, pos, BlockShapeKind::Collision)
                                .is_none_or(|shape| !shape.is_empty()))
                    {
                        continue;
                    }
                    writes.push((pos, old, new));
                }
                let infinite = player.has_infinite_materials(&*h).unwrap_or(false);
                let hand = ItemPlace::PlayerHand {
                    player: player.uuid(),
                    hand: e.hand,
                };
                let result: Result<(), ()> = h.transaction(|h, tx| {
                    if hand.stack(h).as_ref() != Some(e.stack)
                        || (!infinite && hand.extract(h, tx, &ItemResource::of(e.stack), 1) != 1)
                    {
                        return Err(());
                    }
                    match native(
                        h,
                        level,
                        e.pos,
                        Request::Stage(writes.clone(), before, after),
                    ) {
                        Some(Reply::Done) => Ok(()),
                        _ => Err(()),
                    }
                });
                if result.is_err() {
                    return Some(InteractionResult::Fail);
                }
                // No drop entity, XP or loot-table draw before the block
                // and inventory transaction is committed.
                let _ = native(h, level, e.pos, Request::PublishDrops(writes));
                Some(InteractionResult::SuccessServer)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_growing_saplings_and_non_hanging_propagules() {
        assert!(sapling("minecraft:oak_sapling[stage=0]"));
        assert!(sapling(
            "minecraft:mangrove_propagule[hanging=false,stage=0,waterlogged=false]"
        ));
        assert!(!sapling(
            "minecraft:mangrove_propagule[hanging=true,stage=0,waterlogged=false]"
        ));
        assert!(sapling("minecraft:flowering_azalea"));
        assert!(!sapling("minecraft:wheat[age=0]"));
    }
    #[test]
    fn bounded_dream_has_safe_footprint() {
        assert!(bounded([0, 10, 0]));
        assert!(bounded([16, 48, -16]));
        assert!(!bounded([i32::MIN, 10, 0]));
        assert!(!bounded([0, 49, 0]));
    }
    #[test]
    fn native_boundary_is_single_use_and_level_scoped() {
        use mod_api::testing::FakeLevel;
        let level = FakeLevel::default().level();
        let other = FakeLevel::new("minecraft:the_nether").level();
        let at = [1, 64, 1];
        assert!(take_request(level, at).is_none());
        JOB.with(|j| {
            *j.borrow_mut() = Some(Job {
                level,
                pos: at,
                request: Some(Request::Plan),
                reply: None,
            })
        });
        assert!(take_request(other, at).is_none());
        assert!(take_request(level, [2, 64, 1]).is_none());
        assert!(!acknowledge(level, at));
        assert!(matches!(take_request(level, at), Some(Request::Plan)));
        assert!(take_request(level, at).is_none());
        assert!(!acknowledge(other, at));
        assert!(complete(level, at, Vec::new(), (5, None), (7, None)));
        assert!(!acknowledge(level, at));
        let reply = JOB.with(|j| j.borrow_mut().take().unwrap().reply);
        assert!(matches!(reply, Some(Reply::Plan(p, (5, None), (7, None))) if p.is_empty()));
    }
}
