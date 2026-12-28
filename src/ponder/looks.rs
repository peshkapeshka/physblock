//! Moving parts of the flying mods' blocks inside a Ponder scene. In the world a client tick eases them;
//! here the scene does, tick by tick, so that rewinding shows the same picture again.
use super::script::{Anim, P};
use super::stage::{Cell, Pair, Stage, number};
use crate::kinetics::prop;
use mod_api::serde_json::Value;

/// Up to four eased values of one block; what they are stands at `tick`.
pub type Looks = [Pair<f32>; 4];

fn num(c: &Cell, k: &str) -> f32 {
    match c.data.get(k) {
        Some(Value::Bool(b)) => f32::from(u8::from(*b)),
        Some(v) => v.as_f64().unwrap_or(0.0) as f32,
        None => c.nbt.get(&k.into()).and_then(number).unwrap_or(0.0),
    }
}
fn exp(p: &mut Pair<f32>, goal: f32, k: f32) {
    p.1 += (goal - p.1) * k;
    if (goal - p.1).abs() < 1.0 / 512.0 {
        p.1 = goal;
    }
}
fn linear(p: &mut Pair<f32>, goal: f32, step: f32) {
    p.1 += (goal - p.1).clamp(-step, step);
}

/// Speed of the drill a rock cutting wheel belongs to: its bearing and whether it stands still.
pub fn drill(st: &Stage) -> Option<(P, &Cell)> {
    st.cells.iter().find(|(_, c)| c.block() == "offroad:borehead_bearing").map(|(p, c)| (*p, c))
}

pub fn tick(st: &mut Stage) {
    let (time, turning) = (st.time, st.drilling());
    let drill = drill(st).map(|(_, c)| (c.looks[2].1, c.rpm.abs() > 0.1 && num(c, "Stalled") == 0.0));
    for c in st.cells.values_mut().filter(|c| c.state.starts_with("simulated:") || c.state.starts_with("aeronautics:") || c.state.starts_with("offroad:")) {
        for p in &mut c.looks {
            p.0 = p.1;
        }
        let block = c.block().to_owned();
        let mut l = c.looks;
        match block.as_str() {
            // `GasEmitterRenderHandler`: flame, its clock, height and strength of the jet.
            "aeronautics:adjustable_burner" | "aeronautics:steam_vent" => {
                let signal = num(c, "SignalStrength") / 15.0;
                exp(&mut l[0], signal, 0.1);
                l[1].1 += 0.05 * (1.0 + l[0].1 * l[0].1 * 1.8);
                exp(&mut l[2], signal, 0.2);
                let shown = signal > 0.0 || l[2].1 > 0.5;
                exp(&mut l[3], f32::from(u8::from(shown)), 0.2);
            }
            // `PortableEngineBlockEntity`: strength of the fire, hatch.
            b if b.ends_with("portable_engine") => {
                let goal = f32::from(u8::from(num(c, "BurnTime") > 0.0));
                let k = if l[0].1 > goal { 0.1 } else { 0.02 };
                exp(&mut l[0], goal, k);
                linear(&mut l[1], if num(c, "HatchOverride") != 0.0 { 10.0 } else { 0.0 }, 1.35);
            }
            // `DockingConnectorBlockEntity`: pistons, feet.
            "simulated:docking_connector" => {
                let on = num(c, "IsPowered") != 0.0 || prop(&c.state, "powered") == Some("true");
                linear(&mut l[0], f32::from(u8::from(on)), 0.1);
                let locked = c.machine("dock_lock").is_some_and(|(_, a)| a.get("on") == Some(&Value::Bool(true)));
                linear(&mut l[1], f32::from(u8::from(locked)), 0.15);
            }
            // `MountedPotatoCannonBlockEntity`: barrel timer, charge, cog, item timer.
            "aeronautics:mounted_potato_cannon" => {
                let set = |k: &str| c.data.contains_key(k).then(|| num(c, k)).filter(|_| {
                    c.calls.iter().rev().any(|(t, x)| *t + 1 == time && matches!(x, super::stage::Call::Data(m) if m.contains_key(k)))
                });
                if time <= 1 {
                    (l[0], l[3]) = (Pair::still(100.0), Pair::still(20.0));
                }
                l[0].1 = set("BarrelTimer").map_or((l[0].1 + 1.0).min(100.0), |v| v + 1.0);
                l[3].1 = set("ItemTimer").map_or((l[3].1 + 1.0).min(20.0), |v| (v + 1.0).min(20.0));
                let ammo = c.data.get("Item").and_then(Value::as_str).filter(|i| !i.is_empty()).and_then(crate::potato::ammo_of);
                let step = ammo.map_or(0.0, |a| c.rpm.abs() / (64 * a.reload_ticks.max(1)) as f32);
                l[1].1 = set("ChargeTimer").map_or(l[1].1 + step, |v| v).min(1.0);
                if l[0].1 <= 2.0 {
                    l[2].1 += l[0].1 * 75.0;
                } else {
                    if l[0].0 <= 2.0 {
                        l[1].1 = 0.0;
                    }
                    l[2].1 += (1.0 - (-c.rpm.abs() / 32.0).exp()) * 32.0 * 0.3;
                }
            }
            "aeronautics:smart_propeller" => l[0].1 += c.rpm * 0.3,
            // `PhysicsAssemblerBlockEntity.visualAngle`, from 0 to 1.
            "simulated:physics_assembler" => {
                let pull = c.machine("lever").map(|(t, a)| (t, a.get("on") == Some(&Value::Bool(true)), a.get("jerk") == Some(&Value::Bool(true))));
                let goal = f32::from(u8::from(pull.is_some_and(|p| p.1)));
                exp(&mut l[0], goal, 0.75);
                let jerk = pull.is_some_and(|p| p.2 && p.0 + 1 >= time) || c.machine("jerk").is_some_and(|(t, _)| t + 1 >= time);
                if jerk {
                    l[0] = Pair::still(goal);
                }
            }
            // The angles are given for every tick.
            "simulated:gimbal_sensor" => {
                l[0].1 = num(c, "Angle1");
                l[1].1 = num(c, "Angle2");
            }
            // `RockCuttingWheelMovementBehaviour`: `chase(value + rotationSpeed * 8, 0.3, EXP)`.
            "offroad:rockcutting_wheel" => {
                if let Some((speed, true)) = drill.filter(|_| turning) {
                    l[0].1 += speed * 2.4;
                    l[1].1 += (speed * 2.4).abs();
                }
            }
            _ => {}
        }
        c.looks = l;
    }
}

/// One tick of `BoreheadBearingBlockEntity.updateSpeed`; the speed of the drill now.
pub fn borehead(st: &mut Stage, at: P) -> f32 {
    let wheels = st.cells.values().filter(|c| c.block() == "offroad:rockcutting_wheel").count();
    let Some(c) = st.cells.get_mut(&at) else { return 0.0 };
    let speed = crate::borehead::spin_up(c.looks[2].1, c.rpm, wheels, num(c, "Stalled") != 0.0);
    c.looks[2].1 = speed;
    c.anim.entry(Anim::Bearing).or_default().1 += speed;
    speed
}
