//! Create 6.0.10 (MIT): ExperienceBlock.animateTick, SharedProperties.softMetal,
//! AllBlocks.EXPERIENCE_BLOCK. The original block model, texture and animation stay in the jar.
use mod_api::{ClientHost, LoopContext, ParticleKey, ParticleOptions, Registrar, SoundTypeEvent};

const BLOCK: &str = "create:experience_block";
static END_ROD: std::sync::OnceLock<ParticleKey> = std::sync::OnceLock::new();

pub(crate) fn register(r: &mut dyn Registrar) {
    let key = r.block_key(BLOCK);
    r.block_part(key, ExperienceBlock);
    let _ = END_ROD.set(r.particle_key("minecraft:end_rod"));
}

struct ExperienceBlock;
#[mod_api::horizon_part]
impl mod_api::BlockPart for ExperienceBlock {
    fn sound_type(&self, _cx: &dyn LoopContext, e: &mut SoundTypeEvent<'_>) {
        e.sound.pitch = 0.5;
    }
}

fn randint(n: i32) -> i32 {
    (crate::fx::rand() * f64::from(n)) as i32
}

fn offset(n: i32) -> i32 {
    randint(n) - randint(n)
}

pub(crate) fn gaussian() -> f64 {
    let radius = (-2.0 * (1.0 - crate::fx::rand()).ln()).sqrt();
    radius * (crate::fx::rand() * std::f64::consts::TAU).cos()
}

/// Same two triangular sample shells as ClientLevel.animateTick, with
/// ExperienceBlock's 1/5 check moved before the block read. No extra BE or
/// server scans are necessary, and the mod submits at most 1334 candidates.
pub(crate) fn client_tick(host: &mut dyn ClientHost) {
    if !host.playing() {
        return;
    }
    let Some(entity) = host.camera_entity().or_else(|| host.local_player().map(|p| p.entity())) else { return };
    let Some(key) = END_ROD.get() else { return };
    let (Some(level), Some(pos), Some(block)) = (
        entity.level(host),
        entity.position(host),
        host.block_key(BLOCK),
    ) else { return };
    let center = pos.map(|a| a.floor() as i32);
    let particle = ParticleOptions::simple(*key);
    for _ in 0..667 {
        for radius in [16, 32] {
            if randint(5) != 0 {
                continue;
            }
            let check = center.map(|c| c + offset(radius));
            if level.block(host, check) != Some(block) {
                continue;
            }
            let at = check.map(|c| f64::from(c) + 0.5 + ((crate::fx::rand() * 2.0 - 1.0) * 0.75).clamp(-0.55, 0.55));
            let velocity = std::array::from_fn(|_| gaussian() * 0.005);
            let _ = host.add_particle(&particle, at, velocity);
        }
    }
}
