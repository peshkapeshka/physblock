//! `AirshipReadyPreset`, `EndSeaPreset` (Create Simulated, MIT): what the two world types do beyond
//! their terrain.

use super::*;
use std::io::Read;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU8, Ordering::Relaxed};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Preset {
    AirshipReady,
    EndSea,
}

/// The world type is kept in the world's own settings; the id stands there as plain text.
fn named(settings: &[u8]) -> Option<Preset> {
    let key = b"horizon:world_preset";
    let at = settings.windows(key.len()).position(|w| w == key)? + key.len();
    let len = usize::from(u16::from_be_bytes([*settings.get(at)?, *settings.get(at + 1)?]));
    match settings.get(at + 2..at + 2 + len)? {
        b"simulated:airship_ready" => Some(Preset::AirshipReady),
        b"simulated:end_sea" => Some(Preset::EndSea),
        _ => None,
    }
}

fn read(dir: &std::path::Path) -> Option<Preset> {
    let file = std::fs::File::open(dir.join("data/minecraft/world_gen_settings.dat")).ok()?;
    let mut raw = Vec::new();
    flate2::read::GzDecoder::new(file).take(1 << 24).read_to_end(&mut raw).ok()?;
    named(&raw)
}

#[derive(Default)]
struct Joining {
    world: Option<(PathBuf, Option<Preset>)>,
    players: Vec<u128>,
    waited: u32,
}

/// How far the platform of a new End sea is.
static PLATFORM: AtomicU8 = AtomicU8::new(WAITING);
const WAITING: u8 = 0;
const LAID: u8 = 1;
const AFLOAT: u8 = 2;

/// Puts the platform that was laid at y 100 where the sea carries it.
fn bodies_tick(_: &mut dyn ServerHost, b: &mut Bodies<'_>) {
    if PLATFORM.load(Relaxed) != LAID || b.dimension != "minecraft:the_end" {
        return;
    }
    if b.lower_to(DVec3::new(0.0, 100.5, 0.0), -41.0) {
        PLATFORM.store(AFLOAT, Relaxed);
    }
}

pub(super) fn register(_r: &mut dyn Registrar) {
    bodies::on_tick(bodies_tick);
}

static JOINING: Mutex<Option<Joining>> = Mutex::new(None);

pub(super) fn clear_server() {
    *JOINING.lock().unwrap_or_else(|e| e.into_inner()) = None;
    PLATFORM.store(WAITING, Relaxed);
}

/// `onPlayerJoin`.
pub(crate) fn joined(player: u128) {
    JOINING.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default().players.push(player);
}

/// Once a tick, while nothing of ours is locked: the commands below come back to this mod.
pub(crate) fn tick(host: &mut dyn ServerHost, level: LevelRef) {
    let (preset, players) = {
        let mut all = JOINING.lock().unwrap_or_else(|e| e.into_inner());
        let Some(j) = all.as_mut().filter(|j| !j.players.is_empty()) else { return };
        let Some(dir) = host.world_dir() else { return };
        if j.world.as_ref().is_none_or(|w| w.0 != dir) {
            j.world = Some((dir.clone(), read(&dir)));
        }
        let Some(preset) = j.world.as_ref().and_then(|w| w.1) else { return j.players.clear() };
        j.waited += 1;
        (preset, j.players.clone())
    };
    let marker = host.world_dir().map(|d| d.join("physblock").join("world_type_ready"));
    let fresh = marker.as_ref().is_some_and(|m| !m.exists());
    let mut run = |c: &str| host.commands().run_command_with_output(c).success;
    if fresh {
        let ready = match preset {
            // `modifyGameRules`, by this version's names.
            Preset::AirshipReady => {
                for rule in ["spawn_mobs", "spawn_wandering_traders", "advance_weather", "advance_time"] {
                    run(&format!("gamerule {rule} false"));
                }
                true
            }
            // `onChunkLoad`: ten by ten blocks of stone, afloat. The End has no blocks as low as that, so
            // they are laid higher up and the contraption is put in its place.
            Preset::EndSea => match PLATFORM.load(Relaxed) {
                WAITING => {
                    run("execute in minecraft:the_end run forceload add -16 -16 15 15");
                    if run("execute in minecraft:the_end run fill -5 100 -5 4 100 4 minecraft:stone")
                        && run("execute in minecraft:the_end run physblock assemble -5 100 -5 4 100 4")
                    {
                        PLATFORM.store(LAID, Relaxed);
                    }
                    false
                }
                LAID => false,
                _ => {
                    run("execute in minecraft:the_end run forceload remove -16 -16 15 15");
                    PLATFORM.store(WAITING, Relaxed);
                    true
                }
            },
        };
        let tired = JOINING.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_none_or(|j| j.waited > 1200);
        if !ready && !tired {
            return;
        }
        if let Some(m) = marker {
            let _ = m.parent().map(std::fs::create_dir_all);
            let _ = std::fs::write(m, "");
        }
    }
    if preset == Preset::EndSea {
        for id in &players {
            let Some(p) = host.player(*id) else { continue };
            let there = p.level(&*host).and_then(|l| l.dimension().id(&*host)).is_some_and(|d| d.as_str() == "minecraft:the_end");
            if !there {
                let who = crate::create::uuid_text(p.uuid());
                // `spawnpoint` takes no id, so the player is made `@s` first.
                for c in ["tp", "spawnpoint"] {
                    let r = host.commands().run_command_with_output(&format!("execute as {who} in minecraft:the_end run {c} @s 0 -30 0"));
                    if !r.success {
                        eprintln!("physblock: End sea world: {c}: {}", r.feedback.join(" "));
                    }
                }
            }
        }
    }
    let _ = level;
    if let Some(j) = JOINING.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        (j.waited, j.players) = (0, Vec::new());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_world_type_is_found_in_the_settings() {
        let made = |id: &str| [b"\x08\x00\x14horizon:world_preset".as_slice(), &(id.len() as u16).to_be_bytes(), id.as_bytes(), b"\x0a"].concat();
        assert_eq!(named(&made("simulated:end_sea")), Some(Preset::EndSea));
        assert_eq!(named(&made("simulated:airship_ready")), Some(Preset::AirshipReady));
        assert_eq!(named(&made("minecraft:flat")), None);
        assert_eq!(named(b"nothing"), None);
    }
}
