//! Create 6.0.10 (MIT): ControllerRailBlock, ControllerRailGenerator.
//! The actual Horizon minecart drives over a vanilla straight/sloped rail
//! state. Inputs remain analogue and independent from the cart assembler.
use super::*;
use mod_api::{BlockKey, BlockPart, BlockState, RailShape};

pub(crate) const ID: &str = "create:controller_rail";
static KEY: OnceLock<BlockKey> = OnceLock::new();
static WATER: OnceLock<mod_api::FluidKey> = OnceLock::new();
fn state_at(level: &dyn mod_api::LevelHost, p: IVec3) -> Option<String> {
    level.state_string(level.block_state(p.to_array())?)
}
fn aim(shape: &str) -> Option<IVec3> {
    Some(match shape {
        "east_west" | "ascending_west" => IVec3::NEG_X,
        "ascending_east" => IVec3::X,
        "ascending_south" => IVec3::Z,
        "north_south" | "ascending_north" => IVec3::NEG_Z,
        _ => return None,
    })
}
fn direction(s: &str) -> Option<IVec3> {
    let shape = kinetics::prop(s, "shape")?;
    let flip = (kinetics::prop(s, "backwards") == Some("true"))
        ^ matches!(shape, "ascending_east" | "ascending_south");
    Some(aim(shape)? * if flip { -1 } else { 1 })
}
fn slope(s: &str) -> bool {
    kinetics::prop(s, "shape").is_some_and(|x| x.starts_with("ascending_"))
}
fn power(s: &str) -> i32 {
    kinetics::prop(s, "power")
        .and_then(|s| s.parse::<i32>().ok())
        .unwrap_or(0)
        .clamp(0, 15)
}
fn np(from: IVec3, rev: bool, get: &impl Fn(IVec3) -> Option<String>) -> Option<IVec3> {
    let current = get(from).filter(|s| kinetics::block_of(s) == ID)?;
    let forward = direction(&current)?;
    let at = from + forward * if rev { -1 } else { 1 };
    [IVec3::ZERO, IVec3::NEG_Y, IVec3::Y]
        .into_iter()
        .find_map(|dy| {
            if dy.y > 0 && !slope(&current) {
                return None;
            }
            let p = at + dy;
            let test = get(p).filter(|s| kinetics::block_of(s) == ID)?;
            (direction(&test) == Some(forward)).then_some(p)
        })
}
fn interp(forward: (i32, i32), backward: (i32, i32)) -> i32 {
    let (fd, fp) = forward;
    let (bd, bp) = backward;
    if fd > 8 && bd > 8 {
        0
    } else if bp == 0 && fd <= 8 {
        fp
    } else if fp == 0 && bd <= 8 {
        bp
    } else if bp != 0 && fp != 0 && fd + bd > 0 {
        (bp * fd + fp * bd + fd + bd - 1) / (fd + bd)
    } else {
        0
    }
}
fn sensor(p: IVec3, get: &impl Fn(IVec3) -> Option<String>, direct: &impl Fn(IVec3) -> i32) -> i32 {
    let mine = direct(p);
    if mine != 0 {
        return mine;
    }
    let scan = |rev| {
        let (mut n, mut strength) = (0, 0);
        let mut at = p;
        for _ in 0..15 {
            let Some(next) = np(at, rev, get) else { break };
            n += 1;
            at = next;
            strength = direct(at);
            if strength != 0 {
                break;
            }
        }
        (n, strength)
    };
    interp(scan(false), scan(true))
}
fn target(pos: IVec3, at: DVec3, v: DVec3, f: IVec3, max: f64, power: i32) -> (DVec3, bool) {
    let d = f.as_dvec3();
    if (v.dot(d) >= 0. || v.length_squared() < 0.0001) && power > 0 {
        (d * (max * f64::from(power) / 15.), true)
    } else {
        let correction = pos.as_dvec3() + 0.5 - at;
        (
            DVec3::new(correction.x / 16., 0., correction.z / 16.),
            false,
        )
    }
}

struct Rail;
#[mod_api::horizon_part]
impl BlockPart for Rail {
    fn state_for_placement(
        &self,
        h: &dyn mod_api::LevelHost,
        e: &mut mod_api::StateForPlacementEvent<'_>,
    ) -> Option<Option<BlockState>> {
        let f = crate::packager::ordered_by_nearest(e.context.yaw, 0.)[0];
        let st = h.state_with_property(
            e.state,
            "shape",
            if f.x == 0 { "north_south" } else { "east_west" },
        )?;
        let st = h.state_with_property(
            st,
            "backwards",
            if f.element_sum() > 0 { "true" } else { "false" },
        )?;
        Some(h.state_with_property(
            st,
            "waterlogged",
            if WATER.get() == Some(&e.fluid.fluid) {
                "true"
            } else {
                "false"
            },
        ))
    }
    fn rail_flexible(&self, _: &dyn mod_api::LevelHost, e: &mut mod_api::RailFlexibleEvent) {
        e.flexible = false;
    }
    fn rail_valid_shape(&self, _: &dyn mod_api::LevelHost, e: &mut mod_api::RailValidShapeEvent) {
        if !matches!(
            e.shape,
            RailShape::NorthSouth
                | RailShape::EastWest
                | RailShape::AscendingNorth
                | RailShape::AscendingSouth
                | RailShape::AscendingWest
                | RailShape::AscendingEast
        ) {
            e.valid = false;
        }
    }
    fn has_analog_output(&self, _: &dyn mod_api::LevelHost, e: &mut mod_api::HasAnalogOutputEvent) {
        e.output = true;
    }
    fn analog_output(&self, h: &dyn mod_api::LevelHost, e: &mut mod_api::AnalogOutputEvent) {
        e.output = h.state_string(e.state).map_or(0, |s| power(&s));
    }
    fn neighbor_changed(
        &self,
        level: &mut dyn mod_api::LevelTicksHost,
        e: &mut mod_api::NeighborChangedEvent,
    ) {
        if let Some(key) = KEY.get() {
            level.schedule_block_tick([e.pos.x, e.pos.y, e.pos.z], *key, 1);
        }
    }
    fn tick_block(
        &self,
        l: &mut dyn mod_api::LevelWriteHost,
        e: &mut mod_api::TickBlockEvent,
    ) -> Flow {
        let start = IVec3::new(e.pos.x, e.pos.y, e.pos.z);
        let mut affected = vec![start];
        for backwards in [false, true] {
            let mut a = start;
            for _ in 0..15 {
                let Some(b) = np(a, backwards, &|q| state_at(l, q)) else {
                    break;
                };
                affected.push(b);
                a = b;
            }
        }
        let mutations: Vec<_> = affected
            .into_iter()
            .filter_map(|p| {
                let old = l.block_state(p.to_array())?;
                let s = l.state_string(old)?;
                if kinetics::block_of(&s) != ID {
                    return None;
                }
                let power = sensor(p, &|q| state_at(l, q), &|q| {
                    l.best_neighbor_signal(q.to_array())
                });
                if power == self::power(&s) {
                    return None;
                }
                let next = l.state_with_property(old, "power", &power.to_string())?;
                Some((p, next))
            })
            .collect();
        for (p, st) in mutations {
            l.set_block(
                p.to_array(),
                st,
                BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS,
            );
        }
        Flow::Cancel
    }
    fn minecart_pass(&self, h: &mut dyn ServerHost, e: &mut mod_api::MinecartPassEvent) {
        let Some(c) = h.minecart(e.entity) else {
            return;
        };
        let Some(s) = h.block_state_string(e.state) else {
            return;
        };
        let Some(f) = direction(&s) else { return };
        let Some(max) = c.max_speed(h) else { return };
        let (Some(p), Some(v)) = (e.entity.position(h), e.entity.velocity(h)) else {
            return;
        };
        let (vel, forward) = target(
            IVec3::new(e.pos.x, e.pos.y, e.pos.z),
            v3(p),
            v3(v),
            f,
            max,
            power(&s),
        );
        if c.push(h).is_some() {
            let _ = c.set_push(h, if forward { arr(f.as_dvec3()) } else { [0.; 3] });
        }
        let _ = e.entity.set_velocity(h, arr(vel));
    }
}
fn shape_rotated(s: &str, q: i32) -> Option<&'static str> {
    let dir = aim(s)?;
    let d = (0..q).fold(dir, |d, _| IVec3::new(-d.z, 0, d.x));
    if !s.starts_with("ascending_") {
        return Some(if d.x == 0 { "north_south" } else { "east_west" });
    }
    Some(match d {
        IVec3::X => "ascending_east",
        IVec3::NEG_X => "ascending_west",
        IVec3::Z => "ascending_south",
        _ => "ascending_north",
    })
}
pub(crate) fn wrench(h: &mut dyn ServerHost, l: LevelRef, p: IVec3, s: &str) -> InteractionResult {
    let rigid = |q: IVec3| {
        l.block_face_sturdy(
            h,
            q.to_array(),
            mod_api::BlockFace::Up,
            mod_api::SupportType::Rigid,
        ) == Some(true)
    };
    let Some(shape) = kinetics::prop(s, "shape") else {
        return InteractionResult::Fail;
    };
    let back = kinetics::prop(s, "backwards") == Some("true");
    let stable = |sh: &str| {
        rigid(p - IVec3::Y)
            && (!sh.starts_with("ascending_") || aim(sh).is_some_and(|f| rigid(p + f)))
    };
    let choice = [1, 2, 3]
        .into_iter()
        .find_map(|q| {
            let sh = shape_rotated(shape, q)?;
            if !stable(sh) {
                return None;
            }
            let z = aim(sh)?.x == 0;
            Some((sh, back ^ (q == 2 || z == (q == 3))))
        })
        .or_else(|| stable(shape).then_some((shape, !back)));
    let Some((sh, b)) = choice else {
        return InteractionResult::Success;
    };
    let out = plotsrv::with_prop(
        &plotsrv::with_prop(s, "shape", sh),
        "backwards",
        if b { "true" } else { "false" },
    );
    let Some(new) = h.block_state_id(&out) else {
        return InteractionResult::Fail;
    };
    let _ = l.set_block(
        h,
        p.to_array(),
        new,
        BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS,
    );
    let mut notify = vec![p - IVec3::Y];
    if sh.starts_with("ascending_") {
        notify.push(p + IVec3::Y);
    }
    for p in notify {
        let _ = l.update_neighbors(h, p.to_array(), new, mod_api::NeighbourUpdate::Neighbours);
    }
    InteractionResult::Success
}
pub(super) fn register(r: &mut dyn Registrar) {
    let key = r.block_key(ID);
    let _ = KEY.set(key);
    let _ = WATER.set(r.fluid_key("minecraft:water"));
    r.block_part(key, Rail);
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn force_and_braking_scale_with_analogue_signal() {
        let cell = IVec3::ZERO;
        let at = DVec3::new(0.5, 0.0625, 0.75);
        assert_eq!(
            target(cell, at, DVec3::ZERO, IVec3::Z, 0.4, 15),
            (DVec3::Z * 0.4, true)
        );
        assert_eq!(
            target(cell, at, DVec3::NEG_Z, IVec3::Z, 0.4, 15),
            (DVec3::NEG_Z / 64., false)
        );
        assert_eq!(
            target(cell, at, DVec3::Z, IVec3::Z, 0.4, 0),
            (DVec3::NEG_Z / 64., false)
        );
    }
    #[test]
    fn interpolates_both_ends_but_never_jumps_incompatible_rails() {
        let get = |p: IVec3| {
            (p.y == 0 && p.x == 0 && (-20..=20).contains(&p.z)).then(|| {
                format!(
                    "{ID}[backwards={},power=0,shape=north_south,waterlogged=false]",
                    p.z == -8
                )
            })
        };
        let power = |p: IVec3| match p.z {
            -10 => 15,
            4 => 13,
            _ => 0,
        };
        assert_eq!(sensor(IVec3::ZERO, &get, &power), 13);
        assert_eq!(interp((4, 13), (10, 15)), 14);
        assert_eq!(interp((9, 12), (9, 11)), 0);
        assert_eq!(interp((8, 11), (0, 0)), 11);
        assert_eq!(
            direction(&format!("{ID}[backwards=false,shape=ascending_east]")),
            Some(IVec3::NEG_X)
        );
    }
}
