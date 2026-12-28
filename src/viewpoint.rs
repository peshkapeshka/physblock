//! The two contraption cameras. On an assembled structure F5 goes on after the front view: "Contraption
//! Camera" circles the structure and leans with it, "Unlocked Contraption Camera" circles it upright and lets
//! it turn underneath. The wheel moves the camera nearer and farther. Written for this mod from what a player
//! sees; the original camera is part of Sable, whose code is not used here.
use crate::client;
use glam::{DQuat, DVec3};
use mod_api::{CameraType, ClientHost, Text};
use rapier3d_f64::glamx as glam;
use std::sync::Mutex;

#[derive(Clone, Copy, Debug, PartialEq)]
struct View {
    body: u64,
    /// The camera leans and turns with the structure.
    locked: bool,
    /// Where it looks, degrees: in the structure's own axes when locked, in the world's otherwise.
    yaw: f64,
    pitch: f64,
    /// How far away, last tick and this one, and where the wheel wants it, in structure sizes.
    far: [f64; 2],
    zoom: f64,
    /// Ticks since the player was last on the structure.
    off: u32,
}

static VIEW: Mutex<Option<View>> = Mutex::new(None);

fn view() -> Option<View> {
    *VIEW.lock().unwrap_or_else(|e| e.into_inner())
}

fn set(v: Option<View>) {
    *VIEW.lock().unwrap_or_else(|e| e.into_inner()) = v;
}

/// A jump or a step off the edge does not end the view at once.
const GRACE: u32 = 30;

fn forward(yaw: f64, pitch: f64) -> DVec3 {
    let (y, p) = (yaw.to_radians(), pitch.to_radians());
    DVec3::new(-y.sin() * p.cos(), -p.sin(), y.cos() * p.cos())
}

fn up(yaw: f64, pitch: f64) -> DVec3 {
    let (y, p) = (yaw.to_radians(), pitch.to_radians());
    DVec3::new(-y.sin() * p.sin(), p.cos(), y.cos() * p.sin())
}

fn angles(f: DVec3) -> (f64, f64) {
    ((-f.x).atan2(f.z).to_degrees(), (-f.y.clamp(-1.0, 1.0)).asin().to_degrees())
}

/// Yaw, pitch and roll of the camera that looks along `yaw`, `pitch` in the axes `q`.
fn turned(q: DQuat, yaw: f64, pitch: f64) -> [f64; 3] {
    let (f, u) = (q * forward(yaw, pitch), q * up(yaw, pitch));
    let (y, p) = angles(f);
    let level = up(y, p);
    // At +90 the level camera's up is at the left of the screen.
    let roll = (-level.dot(f.cross(u))).atan2(level.dot(u)).to_degrees();
    [y, p, roll]
}

/// F5: the view after the front one, on a structure.
pub(crate) fn cycle(host: &mut dyn ClientHost, from: CameraType, next: &mut CameraType) {
    let v = match view() {
        None if from == CameraType::ThirdPersonFront => {
            let Some(body) = client::standing_or_seated_on() else { return };
            let Some([yaw, pitch]) = host.local_player().and_then(|p| p.entity().rotation(host)) else { return };
            let Some(pose) = client::frame_pose(body, 1.0) else { return };
            let (yaw, pitch) = angles(pose.rotation.inverse() * forward(f64::from(yaw), f64::from(pitch)));
            Some(View { body, locked: true, yaw, pitch, far: [0.4; 2], zoom: 1.0, off: 0 })
        }
        None => return,
        Some(v) if v.locked => client::frame_pose(v.body, 1.0).map(|pose| {
            let [yaw, pitch, _] = turned(pose.rotation, v.yaw, v.pitch);
            View { locked: false, yaw, pitch, ..v }
        }),
        Some(_) => None,
    };
    set(v);
    *next = if v.is_some() { CameraType::ThirdPersonBack } else { CameraType::FirstPerson };
    if let Some(v) = v {
        let _ = host.show_action_bar(Text::literal(if v.locked { "Contraption Camera" } else { "Unlocked Contraption Camera" }));
    }
}

pub(crate) fn tick(host: &dyn ClientHost) {
    let Some(mut v) = view() else { return };
    if host.camera_type() != CameraType::ThirdPersonBack {
        return set(None);
    }
    v.off = if client::standing_or_seated_on() == Some(v.body) { 0 } else { v.off + 1 };
    if v.off > GRACE || client::frame_pose(v.body, 1.0).is_none() {
        return set(None);
    }
    v.far = [v.far[1], v.far[1] + (v.zoom - v.far[1]) * 0.35];
    set(Some(v));
}

/// The mouse moved: the camera goes around, as the player's own view does.
pub(crate) fn turn(xo: f64, yo: f64) {
    if let Some(v) = VIEW.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        v.yaw = (v.yaw + xo * 0.15) % 360.0;
        v.pitch = (v.pitch + yo * 0.15).clamp(-90.0, 90.0);
    }
}

pub(crate) fn scroll(dy: f64) -> bool {
    let mut g = VIEW.lock().unwrap_or_else(|e| e.into_inner());
    let Some(v) = g.as_mut() else { return false };
    v.zoom = (v.zoom * 0.88f64.powf(dy.clamp(-4.0, 4.0))).clamp(0.3, 4.0);
    true
}

/// How far the camera can go from `from` towards `dir` before the world is in the way.
fn clear_way(host: &dyn ClientHost, from: DVec3, dir: DVec3, far: f64) -> f64 {
    const STEP: f64 = 0.2;
    let mut at = 0.0;
    while at < far {
        let p = from + dir * (at + STEP);
        let cell = p.floor();
        let l = (p - cell).to_array();
        let hit = host.block_collision(cell.as_ivec3().to_array()).iter().any(|b| (0..3).all(|i| l[i] >= b[i] - 0.1 && l[i] <= b[i + 3] + 0.1));
        if hit {
            return at.max(0.5);
        }
        at += STEP;
    }
    far
}

/// Where the camera is in this frame, with its yaw, pitch and roll.
fn placed(host: &dyn ClientHost, partial: f64) -> Option<(DVec3, [f64; 3])> {
    let v = view()?;
    let pose = client::frame_pose(v.body, partial)?;
    let (middle, size) = client::body_middle(v.body)?;
    let look = turned(if v.locked { pose.rotation } else { DQuat::IDENTITY }, v.yaw, v.pitch);
    let center = pose.to_world(middle);
    let far = (size * 1.7).max(4.0) * (v.far[0] + (v.far[1] - v.far[0]) * partial.clamp(0.0, 1.0));
    let back = -forward(look[0], look[1]);
    Some((center + back * clear_way(host, center, back, far), look))
}

pub(crate) fn pose(host: &dyn ClientHost, partial: f64, position: &mut [f64; 3], yaw: &mut f32, pitch: &mut f32) {
    if let Some((at, look)) = placed(host, partial) {
        *position = at.to_array();
        (*yaw, *pitch) = (look[0] as f32, look[1] as f32);
    }
}

pub(crate) fn roll(partial: f64) -> Option<f32> {
    let v = view().filter(|v| v.locked)?;
    Some(turned(client::frame_pose(v.body, partial)?.rotation, v.yaw, v.pitch)[2] as f32)
}

pub(crate) fn clear() {
    set(None);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_level_structure_leaves_the_look_alone() {
        for (yaw, pitch) in [(0.0, 0.0), (120.0, 30.0), (-75.0, -60.0)] {
            let [y, p, r] = turned(DQuat::IDENTITY, yaw, pitch);
            assert!((y - yaw).abs() < 1e-6 && (p - pitch).abs() < 1e-6 && r.abs() < 1e-6, "{y} {p} {r}");
        }
    }

    /// Looking south along the axis a structure rolls about: only the roll changes. Its up goes over to
    /// the west, the right of the screen, so the world's up is at the left.
    #[test]
    fn the_camera_rolls_with_the_structure() {
        let [y, p, r] = turned(DQuat::from_rotation_z(30f64.to_radians()), 0.0, 0.0);
        assert!(y.abs() < 1e-6 && p.abs() < 1e-6 && (r - 30.0).abs() < 1e-6, "{y} {p} {r}");
        let [y, _, r] = turned(DQuat::from_rotation_y(90f64.to_radians()), 0.0, 0.0);
        assert!((y + 90.0).abs() < 1e-6 && r.abs() < 1e-6, "{y} {r}");
    }
}
