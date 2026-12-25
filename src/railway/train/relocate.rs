//! Create 6.0.10 (MIT): TrainRelocator and TrainRelocationPacket. Walk the
//! persisted wheel gaps from the selected trailing point in reverse order;
//! publish nothing until all axle contacts and every carriage pose are valid.
use super::*;
use crate::create_outlines::{Prism, draw_prisms, opacity};
use mod_api::{BlockClick, PayloadCodec, ToClient, WorldDrawContext};

const MAX_SELECTIONS: usize = 128;
#[derive(Clone)]
struct Selection {
    dim: String,
    id: u128,
    /// `relocatingOrigin`: дальше 24 блоков от досягаемости поезд не переносят.
    origin: DVec3,
    target: bool,
}
static SELECTIONS: LazyLock<Mutex<HashMap<u128, Selection>>> = LazyLock::new(Default::default);
type CurveAim = fn(&dyn Host, LevelRef, PlayerRef) -> Option<EdgePosition>;
static CURVE_AIM: OnceLock<CurveAim> = OnceLock::new();
pub(crate) fn register_curve_relocation(f: CurveAim) {
    let _ = CURVE_AIM.set(f);
}
fn telling(h: &mut dyn ServerHost, p: PlayerRef, key: &str, args: Vec<mod_api::Text>) {
    let color = match key {
        "relocate" => None,
        "relocate.valid" | "relocate.success" => Some("green"),
        _ => Some("red"),
    };
    let mut text = mod_api::Text::translate(&format!("create.train.{key}"), args);
    if let Some(color) = color {
        let mut style = mod_api::text::TextStyle::default();
        style.color = Some(color.into());
        text = text.with_style(style);
    }
    let _ = p.action_bar(h, text);
}
fn wrench(h: &dyn Host, p: PlayerRef) -> bool {
    LivingRef::new(p.entity())
        .hand_item(h, Hand::Main)
        .is_some_and(|s| s.item().id(h) == "create:wrench")
}
fn mounted(h: &dyn Host, p: PlayerRef) -> bool {
    p.entity().root_vehicle(h).is_some_and(|v| v != p.entity())
}
pub(super) fn arm(h: &mut dyn ServerHost, dim: &str, w: &LevelWorld, b: u64, cell: IVec3, p: PlayerRef) -> bool {
    if !wrench(h, p) {
        return false;
    }
    let Some(id) = w.subs.get(&b).and_then(|s| s.train) else {
        return false;
    };
    if p.may_build(h) != Some(true) || mounted(h, p) {
        return true;
    }
    let info = db()
        .get(dim)
        .and_then(|l| l.trains.get(&id))
        .map(|t| (t.speed, t.name.clone()));
    let Some((speed, name)) = info else {
        return true;
    };
    if speed.abs() > STOP {
        telling(h, p, "cannot_relocate_moving", vec![]);
        return true;
    }
    if p.entity().is_shift_key_down(h).unwrap_or(false) {
        SELECTIONS.lock().unwrap().remove(&p.uuid());
        telling(h, p, "relocate.abort", vec![]);
        return true;
    }
    let Some(origin) = w.scene.pose(b).map(|pose| pose.to_world(cell.as_dvec3() + 0.5)) else {
        return true;
    };
    {
        let mut pending = SELECTIONS.lock().unwrap();
        if pending.len() >= MAX_SELECTIONS {
            return true;
        }
        pending.insert(
            p.uuid(),
            Selection {
                dim: dim.into(),
                id,
                origin,
                target: false,
            },
        );
    }
    telling(h, p, "relocate", vec![super::name_text(&name)]);
    true
}
pub(crate) fn queue(h: &mut dyn ServerHost, click: &BlockClick<'_>) -> bool {
    if click.hand != Hand::Main {
        return false;
    }
    let Some(p) = h.player(click.player) else {
        return false;
    };
    if !wrench(h, p) {
        return false;
    }
    let dim = click.dimension.key().id();
    let level = p.entity().level(h);
    let at = IVec3::from_array(click.pos);
    let rail = level.is_some_and(|l| block_of(&state_at(h, l, at)) == super::super::ID);
    let abort = p.entity().is_shift_key_down(h).unwrap_or(false);
    let curve = !rail
        && selected(p, dim)
        && level.is_some_and(|l| CURVE_AIM.get().and_then(|aim| aim(h, l, p)).is_some());
    {
        let mut map = SELECTIONS.lock().unwrap();
        let Some(s) = map.get_mut(&p.uuid()).filter(|s| s.dim == dim) else {
            return false;
        };
        if abort {
            map.remove(&p.uuid());
        } else if rail || curve {
            s.target = true;
        } else {
            return false;
        }
    }
    if abort {
        telling(h, p, "relocate.abort", vec![]);
    }
    true
}
fn selected(p: PlayerRef, dim: &str) -> bool {
    SELECTIONS
        .lock()
        .unwrap()
        .get(&p.uuid())
        .is_some_and(|s| s.dim == dim)
}
pub(crate) fn queue_air(h: &mut dyn ServerHost, p: PlayerRef) -> bool {
    let Some(l) = p.level(h) else {
        return false;
    };
    let Some(dim) = l.dimension().id(h) else {
        return false;
    };
    if !wrench(h, p) || !selected(p, &dim) {
        return false;
    }
    if p.entity().is_shift_key_down(h) == Some(true) {
        SELECTIONS.lock().unwrap().remove(&p.uuid());
        telling(h, p, "relocate.abort", vec![]);
        return true;
    }
    if CURVE_AIM.get().and_then(|aim| aim(h, l, p)).is_none() {
        return false;
    }
    let mut map = SELECTIONS.lock().unwrap();
    if let Some(s) = map.get_mut(&p.uuid()).filter(|s| s.dim == dim) {
        s.target = true;
        true
    } else {
        false
    }
}
pub(super) fn unload(dim: &str) {
    SELECTIONS.lock().unwrap().retain(|_, s| s.dim != dim);
}
/// World positions before movement are used only at initial assembly of a
/// straight consist. In particular do not infer a curved consist's inter-axle
/// spacing from chords after reload.
pub(super) fn infer_gaps(cars: &[Carriage]) -> Option<Vec<f64>> {
    let ax: Vec<_> = cars.iter().flat_map(|c| &c.axles).collect();
    let tangent = ax.first()?.tangent;
    ax.windows(2)
        .map(|p| {
            let v = p[0].contact - p[1].contact;
            let d = v.dot(tangent);
            ((0.00001..=128.).contains(&d)
                && (v - tangent * d).length_squared() < 1e-7
                && p[1].tangent.dot(tangent) > 0.999999)
                .then_some(d)
        })
        .collect()
}
/// `TrainRelocator.relocate`: точки всех осей от хвоста к голове и путь под ними. `false` — рельсы
/// кончились или впереди портал; последняя точка тогда — где поезд упёрся.
fn probe(g: &Network, gaps: &[f64], rear: EdgePosition) -> Option<(Vec<Axle>, Vec<[[i32; 3]; 2]>, bool)> {
    let mut path = vec![rear.nodes];
    let mut axles = vec![axle(g, rear)?];
    let mut last = rear;
    for &dist in gaps.iter().rev() {
        let m = travel::walk(g, last, dist, 0, &[])?;
        path.extend_from_slice(&m.branches);
        last = m.end;
        let hit = axle(g, last)?;
        let portal = m.branches.iter().any(|&n| travel::edge(g, n).is_some_and(|e| e.portal));
        let blocked = (m.moved - dist).abs() > STOP || portal || !network::home_at(hit.contact);
        axles.push(hit);
        if blocked {
            return Some((axles, path, false));
        }
    }
    Some((axles, path, true))
}
/// Preserve axle contact order and actual travelled length. A missing
/// connection, or a partially traversed final wheel, invalidates the whole plan.
fn plan(g: &Network, t: &mut Train, rear: EdgePosition) -> Option<()> {
    let count = t.cars.iter().map(|c| c.axles.len()).sum::<usize>();
    if t.gaps.len() + 1 != count || !network::home_at(axle(g, rear)?.contact) {
        return None;
    }
    let (axles, path, true) = probe(g, &t.gaps, rear)? else { return None };
    for (a, hit) in t
        .cars
        .iter_mut()
        .flat_map(|c| &mut c.axles)
        .zip(axles.into_iter().rev())
    {
        *a = hit;
    }
    for c in &mut t.cars {
        (c.origin, c.rotation) = origin(g, c, t.front)?;
    }
    t.trail = path;
    Some(())
}
/// Куда смотрит игрок: `None` — не на рельсы, `Some(None)` — на рельсы вне сети.
fn target(h: &dyn Host, l: LevelRef, dim: &str, p: PlayerRef) -> Option<Option<EdgePosition>> {
    if let Some(result) = CURVE_AIM.get().and_then(|aim| aim(h, l, p)) {
        return Some(Some(result));
    }
    let eye = v3(p.entity().eye_position(h)?);
    let look = v3(p.entity().view_vector(h)?);
    let reach = LivingRef::new(p.entity())
        .attribute_value(h, "minecraft:block_interaction_range")
        .unwrap_or(4.5)
        .clamp(0., 64.);
    let ray = l.clip(
        h,
        eye.to_array(),
        (eye + look * reach).to_array(),
        mod_api::ClipBlock::Outline,
        mod_api::ClipFluid::None,
    )?;
    let at = IVec3::from_array(ray.block);
    if ray.miss || block_of(&state_at(h, l, at)) != super::super::ID {
        return None;
    }
    Some([true, false]
        .into_iter()
        .filter_map(|dir| {
            let pos = network::edge_position(dim, at, dir)?;
            let g = network::graph(dim, pos.graph)?;
            let (_, tangent, _) = travel::sample(&g, pos)?;
            Some((pos, tangent.dot(look)))
        })
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map(|p| p.0))
}
/// `Player.canInteractWithBlock(relocatingOrigin, 24)`.
fn near(h: &dyn Host, p: PlayerRef, origin: DVec3) -> bool {
    let Some(eye) = p.entity().eye_position(h).map(v3) else { return false };
    let reach = LivingRef::new(p.entity()).attribute_value(h, "minecraft:block_interaction_range").unwrap_or(4.5);
    let cell = origin.floor();
    eye.distance_squared(eye.clamp(cell, cell + 1.)) < (reach + 24.).powi(2)
}
/// Линии будущего положения поезда.
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub(crate) struct Lines {
    points: Vec<Point>,
    valid: bool,
}
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
struct Point {
    x: f64,
    y: f64,
    z: f64,
}
pub(crate) static PACKET: OnceLock<ToClient<Lines>> = OnceLock::new();
/// `TrainRelocator.clientTick`: пока поезд выбран, строка над хотбаром и линии на рельсах.
fn hover(h: &mut dyn ServerHost, l: LevelRef, dim: &str) {
    let all: Vec<(u128, Selection)> = SELECTIONS.lock().unwrap().iter().filter(|(_, s)| s.dim == dim).map(|(&u, s)| (u, s.clone())).collect();
    for (uuid, s) in all {
        let drop = || {
            SELECTIONS.lock().unwrap().remove(&uuid);
        };
        let Some(p) = h.player(uuid).filter(|p| p.level(h) == Some(l)) else {
            drop();
            continue;
        };
        if mounted(h, p) {
            continue;
        }
        let Some(t) = db().get(dim).and_then(|l| l.trains.get(&s.id)).cloned() else {
            drop();
            continue;
        };
        if t.speed.abs() > STOP {
            telling(h, p, "cannot_relocate_moving", vec![]);
            drop();
            continue;
        }
        if !wrench(h, p) {
            telling(h, p, "relocate.abort", vec![]);
            drop();
            continue;
        }
        if !near(h, p, s.origin) {
            telling(h, p, "relocate.too_far", vec![]);
            continue;
        }
        let Some(to) = target(h, l, dim, p) else {
            telling(h, p, "relocate", vec![super::name_text(&t.name)]);
            continue;
        };
        let mut lines = Lines { points: vec![], valid: false };
        if let Some((g, to)) = to.and_then(|to| Some((network::graph(dim, to.graph)?, to)))
            && let Some((axles, _, whole)) = probe(&g, &t.gaps, to)
        {
            let table = db();
            let far = transfer::mirrored(&table, dim);
            let others: Vec<&Train> = table.get(dim).into_iter().flat_map(|l| l.trains.values()).chain(far.iter().map(|x| &x.1)).filter(|b| b.id != t.id).collect();
            let at: Vec<DVec3> = axles.iter().map(|a| a.contact).collect();
            lines.points.push(Point { x: at[0].x, y: at[0].y, z: at[0].z });
            lines.valid = whole;
            for e in at.windows(2) {
                lines.points.push(Point { x: e[1].x, y: e[1].y, z: e[1].z });
                if whole && others.iter().any(|b| crash::segment_hits([e[0], e[1]], to.graph, b)) {
                    lines.valid = false;
                    break;
                }
            }
        }
        telling(h, p, if lines.valid { "relocate.valid" } else { "relocate.invalid" }, vec![]);
        if let Some(tok) = PACKET.get() {
            let _ = tok.send(h, p, &lines);
        }
    }
}

struct Drawn {
    prism: Prism,
    ttl: i32,
}
static DRAWN: Mutex<Vec<Drawn>> = Mutex::new(Vec::new());
pub(crate) fn clear() {
    DRAWN.lock().unwrap_or_else(|e| e.into_inner()).clear();
}
pub(crate) fn receive(m: Lines) {
    let n = m.points.len().min(128);
    // Точка поезда в Create — на блок выше основания рельса; линия — на 0.925 ниже неё.
    let at = |i: usize| DVec3::new(m.points[i].x, m.points[i].y + 0.075, m.points[i].z);
    let mut out = DRAWN.lock().unwrap_or_else(|e| e.into_inner());
    out.clear();
    out.extend((1..n).map(|i| Drawn {
        prism: Prism {
            a: at(i - 1),
            b: at(i),
            width: if i % 2 == 0 { 1. / 6. } else { 1. / 4. },
            rgb: if m.valid || i + 1 != n { 0x95_CD41 } else { 0xEA_5C2B },
        },
        ttl: 3,
    }));
}
pub(crate) fn client_tick() {
    DRAWN.lock().unwrap_or_else(|e| e.into_inner()).retain_mut(|d| {
        d.ttl -= 1;
        d.ttl >= -8
    });
}
pub(crate) fn draw(d: &mut dyn WorldDrawContext, camera: DVec3, partial: f32) {
    let list: Vec<Prism> = DRAWN
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .map(|x| Prism { width: x.prism.width * opacity(x.ttl, partial), ..x.prism })
        .collect();
    if !list.is_empty() {
        draw_prisms(d, camera, list);
    }
}
pub(super) fn tick(h: &mut dyn ServerHost, l: LevelRef, dim: &str, w: &mut LevelWorld) {
    let work: Vec<_> = {
        let mut map = SELECTIONS.lock().unwrap();
        map.iter_mut()
            .filter(|(_, s)| s.dim == dim)
            .filter_map(|(&uuid, s)| std::mem::take(&mut s.target).then(|| (uuid, s.clone())))
            .collect()
    };
    if w.tick % 2 == 0 {
        hover(h, l, dim);
    }
    for (uuid, s) in work {
        let Some(p) = h.player(uuid) else {
            continue;
        };
        if mounted(h, p) || p.may_build(h) != Some(true) {
            continue;
        }
        if p.level(h) != Some(l) || !wrench(h, p) || p.entity().is_shift_key_down(h) != Some(false) || !near(h, p, s.origin) {
            SELECTIONS.lock().unwrap().remove(&uuid);
            telling(h, p, "relocate.abort", vec![]);
            continue;
        }
        let Some(to) = target(h, l, dim, p).flatten() else {
            telling(h, p, "relocate.invalid", vec![]);
            continue;
        };
        let Some(g) = network::graph(dim, to.graph) else {
            continue;
        };
        let moved = {
            let mut table = db();
            let far = transfer::mirrored(&table, dim);
            let Some(level) = table.get_mut(dim) else {
                continue;
            };
            let Some(mut t) = level
                .trains
                .get(&s.id)
                .filter(|t| t.speed.abs() <= STOP)
                .cloned()
            else {
                continue;
            };
            if journal::frozen(dim, t.id)
                || t.cars
                    .iter()
                    .any(|c| c.body.is_none_or(|b| !w.subs.contains_key(&b)))
            {
                continue;
            }
            t.derailed = false;
            t.crashed = false;
            if plan(&g, &mut t, to).is_none()
                || level.trains.values().chain(far.iter().map(|x| &x.1)).any(|b| crash::blocked(&t, b))
            {
                None
            } else {
                t.station = None;
                t.destination = None;
                t.speed = 0.;
                t.route.clear();
                t.backwards = false;
                let d = t.driver.take();
                for c in &t.cars {
                    if let Some(id) = c.body {
                        w.scene.set_pose(id, c.origin, c.rotation);
                    }
                }
                status::successful_migration(t.id);
                level.trains.insert(s.id, t);
                level.saved_dirty = true;
                Some(d)
            }
        };
        if let Some(driver) = moved {
            if let Some(d) = driver {
                controls::notify_stop(h, d)
            }
            telling(h, p, "relocate.success", vec![]);
            SELECTIONS.lock().unwrap().remove(&uuid);
        } else {
            telling(h, p, "relocate.invalid", vec![]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn relocation_places_all_wheels_at_their_actual_spacing() {
        let (g, mut t) = super::super::tests::fixtures();
        t.gaps = infer_gaps(&t.cars).unwrap();
        let mut rear = t.cars[0].axles[1].pos;
        rear.distance = 9.;
        plan(&g, &mut t, rear).unwrap();
        let wheels = &t.cars[0].axles;
        assert!((wheels[0].contact.distance(wheels[1].contact) - 2.).abs() < 1e-7);
        assert_eq!(t.trail.len(), 2);
        rear.nodes = t.trail[1];
        rear.distance = 9.;
        assert!(plan(&g, &mut t, rear).is_none());
    }
}
