//! Обычные винты Aeronautics: плавный разгон, тяга, поток воздуха и строки очков
//! (`BasePropellerBlockEntity`, `PropellerActorBehaviour`, MIT).

use super::*;
use crate::api::airflow::{self, Flow, Look};
use mod_api::{Compound, Tag};
use kinetics::{Kind, Node};
use std::collections::BTreeMap;

/// Насколько винт за тик догоняет вал.
const SPIN_UP: f64 = 0.15;
/// Ниже этой скорости (об/мин) винт стоит.
const STILL: f64 = 0.01 / 0.3;

const SAVED: &str = "RotationSpeed";

type Key = (u64, [i32; 3]);

static SERVER: Mutex<BTreeMap<String, BTreeMap<[i32; 3], f64>>> = Mutex::new(BTreeMap::new());
static CLIENT: Mutex<BTreeMap<Key, (f64, String)>> = Mutex::new(BTreeMap::new());

fn ease(now: f64, target: f64) -> f64 {
    let v = now + (target - now) * SPIN_UP;
    if (target - v).abs() < 0.01 { target } else { v }
}

pub(crate) fn clear() {
    SERVER.lock().unwrap_or_else(|e| e.into_inner()).clear();
    CLIENT.lock().unwrap_or_else(|e| e.into_inner()).clear();
}

/// `RotationSpeed`: the block keeps its speed over a reload and over assembly. A propeller the server
/// has just met stands in the list as NaN until its block has told it.
pub(crate) fn be_tick(dim: &str, pos: IVec3, nbt: &mut Compound) -> bool {
    let mut all = SERVER.lock().unwrap_or_else(|e| e.into_inner());
    let Some(rpm) = all.get_mut(dim).and_then(|m| m.get_mut(&pos.to_array())) else { return false };
    let saved = match nbt.get(&SAVED.into()) {
        Some(Tag::Float(v)) => f64::from(f32::from_bits(*v)),
        _ => 0.0,
    };
    if rpm.is_nan() {
        *rpm = saved;
    }
    if (*rpm - saved).abs() < 0.005 {
        return false;
    }
    nbt.insert(SAVED.into(), Tag::Float((*rpm as f32).to_bits()));
    true
}

/// Скорость воздуха вдоль `facing`, м/с.
fn airflow(n: &Node, rpm: f64) -> f64 {
    kinetics::propeller_airflow(matches!(n.kind, Kind::Propeller { andesite: true })) * rpm * n.dir as f64 * if n.reversed { -1.0 } else { 1.0 }
}

fn wind<'a>(n: &Node, pos: IVec3, rpm: f64, layers: &'a [airflow::Layer]) -> Flow<'a> {
    Flow { pos: pos.to_array(), direction: (kinetics::unit(n.axis) * n.dir).as_dvec3().to_array(), airflow: airflow(n, rpm), layers }
}

/// Тяга винтов на телах и ветер за всеми винтами.
pub(crate) fn server_tick(host: &mut dyn ServerHost, world: &mut LevelWorld, dim: &str, level: LevelRef, nodes: &HashMap<IVec3, Node>, speeds: &HashMap<IVec3, f64>, on_body: &HashMap<IVec3, (u64, IVec3)>) {
    let mut started = Vec::new();
    let list: Vec<(IVec3, f64)> = {
        let mut all = SERVER.lock().unwrap_or_else(|e| e.into_inner());
        let old = all.remove(dim).unwrap_or_default();
        let now: BTreeMap<[i32; 3], f64> = nodes
            .iter()
            .filter(|(_, n)| matches!(n.kind, Kind::Propeller { .. }))
            .map(|(p, _)| (p.to_array(), old.get(&p.to_array()).map_or(f64::NAN, |v| ease(*v, speeds.get(p).copied().unwrap_or(0.0)))))
            .collect();
        // `onSpeedChanged` of a propeller at rest.
        started.extend(now.iter().filter(|(p, v)| v.abs() >= 0.005 && old.get(*p).is_some_and(|o| o.abs() < 0.005)).map(|(p, _)| IVec3::from_array(*p)));
        let list = now.iter().filter(|(_, v)| !v.is_nan()).map(|(p, v)| (IVec3::from_array(*p), *v)).collect();
        all.insert(dim.to_owned(), now);
        list
    };
    for p in started {
        crate::simulated::awards::nearby(host, level, p, "aeronautics:for_every_action", 10.0);
    }
    for (p, rpm) in list {
        if rpm.abs() <= STILL {
            continue;
        }
        let node = nodes[&p];
        let Kind::Propeller { andesite } = node.kind else { continue };
        if let Some(&(id, local)) = on_body.get(&p)
            && let Some(pose) = world.scene.pose(id)
        {
            let dir = pose.rotation * (kinetics::unit(node.axis) * node.dir).as_dvec3();
            let point = pose.to_world(local.as_dvec3() + 0.5);
            let air = world.scene.point_velocity(id, point).dot(dir);
            // Тяга × давление воздуха на высоте винта (Sable: getCurrentAirPressure): у потолка
            // мира винт не тянет.
            let f = kinetics::thrust(&node, rpm, air) * air_pressure(point.y, world.top_y) * physics::SABLE_MASS;
            if f != 0.0 {
                world.scene.apply_named_impulse(physics::ForceGroup::Propulsion, id, dir * f * DT, point, DT);
            }
        } else if plot::in_area(p.x, p.z) {
            continue;
        }
        let layer = [airflow::simple(andesite)];
        airflow::push(host, &crate::api::bodies::Bodies::new(world, dim, level), &wind(&node, p, rpm, &layer));
    }
}

/// Частицы и ветер для самого игрока.
pub(crate) fn client_tick(host: &mut dyn ClientHost, found: Vec<(u64, IVec3, String, f32)>) {
    let list: Vec<(Key, f64, String)> = {
        let mut all = CLIENT.lock().unwrap_or_else(|e| e.into_inner());
        let mut old = std::mem::take(&mut *all);
        for (body, cell, state, rpm) in found {
            let key = (body, cell.to_array());
            let now = old.remove(&key).map_or(0.0, |v| v.0);
            all.insert(key, (ease(now, rpm as f64), state));
        }
        // Вал встал или пропал: винт докручивается.
        for (key, (rpm, state)) in old {
            let rpm = ease(rpm, 0.0);
            let there = kinetics::client_state(host, key.0, IVec3::from_array(key.1));
            if rpm.abs() > STILL && there.as_deref() == Some(state.as_str()) {
                all.insert(key, (rpm, state));
            }
        }
        all.iter().map(|(k, v)| (*k, v.0, v.1.clone())).collect()
    };
    for ((body, cell), rpm, state) in list {
        let Some(n) = kinetics::parse(&state) else { continue };
        let Kind::Propeller { andesite } = n.kind else { continue };
        let base = if body == 0 { Some(IVec3::ZERO) } else { kinetics::client_plot(body) };
        let (Some(base), true) = (base, rpm.abs() > STILL) else { continue };
        let layer = [airflow::simple(andesite)];
        let flow = wind(&n, base + IVec3::from_array(cell), rpm, &layer);
        let look: Look = airflow::simple_look(rpm);
        airflow::show(host, &flow, look, &mut || airflow::ring(&layer[0], flow.direction));
    }
}

/// Строки очков: тяга и скорость воздуха (`PropellerActorBehaviour.addToGoggleTooltip`).
pub(crate) fn tooltip(host: &dyn ClientHost, body: u64, cell: IVec3, state: &str, tip: &mut crate::goggles::Tip) {
    let Some(n) = kinetics::parse(state).filter(|n| matches!(n.kind, Kind::Propeller { .. })) else { return };
    let rpm = CLIENT.lock().unwrap_or_else(|e| e.into_inner()).get(&(body, cell.to_array())).map_or(0.0, |v| v.0);
    if rpm.abs() <= STILL {
        return;
    }
    let at = cell.as_dvec3() + 0.5;
    let (at, along) = match (body, client::body_pose(body)) {
        (0, _) => (at, 0.0),
        (_, Some(pose)) => (pose.to_world(at), 0.0),
        _ => return,
    };
    let top = host.local_player().and_then(|p| p.entity().level(host)).map_or(320.0, |l| airflow::world_top(host, l));
    let force = kinetics::thrust(&n, rpm, along) * air_pressure(at.y, top);
    crate::api::airflow::lines(host, &mut crate::api::goggles::Tooltip(tip), &kinetics::block_of(state).replacen(':', ".", 1), force, airflow(&n, rpm));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn propellers_spin_up_smoothly() {
        let mut v = 0.0;
        v = ease(v, 100.0);
        assert_eq!(v, 15.0);
        for _ in 0..80 {
            v = ease(v, 100.0);
        }
        assert_eq!(v, 100.0);
        let n = kinetics::parse("aeronautics:andesite_propeller[facing=down,reversed=false]").unwrap();
        assert!((airflow(&n, 100.0) + 10.0).abs() < 1e-4);
    }
}
