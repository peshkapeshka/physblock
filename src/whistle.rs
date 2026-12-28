//! Паровой свисток Create 6.0.10 (MIT). WhistleBlock, WhistleExtenderBlock,
//! WhistleBlockEntity, WhistleRenderer, WhistleSoundInstance, IWrenchable,
//! WhistleGenerator, AllShapes, AllBlocks, AllBlockEntityTypes, AllPartialModels,
//! AllSoundEvents, FluidTankBlock, BoilerData, SteamJetParticleData.
use super::*;
use crate::{
    kinetics::{block_of, prop},
    transport::{facing_vec, horizontal_angle, state_at},
};
use mod_api::{BlockEntityPart, BlockPart, Compound, InteractionResult, SoundPlay, SoundRef, SoundSource, Tag};

pub(crate) const ID: &str = "create:steam_whistle";
pub(crate) const EXT: &str = "create:steam_whistle_extension";
const KEY: &str = "PbWhistle";
const SIZE: [&str; 3] = ["small", "medium", "large"];
const SOUND: [&str; 3] = ["create:whistle_high", "create:whistle", "create:whistle_low"];
pub(crate) const MOUTHS: [&str; 3] =
    ["create:block/steam_whistle/small_mouth", "create:block/steam_whistle/medium_mouth", "create:block/steam_whistle/large_mouth"];

fn octave(state: &str) -> usize {
    match prop(state, "size") {
        Some("small") => 0,
        Some("large") => 2,
        _ => 1,
    }
}

pub(crate) fn attached(state: &str) -> IVec3 {
    if prop(state, "wall") == Some("true") { facing_vec(state).unwrap_or(IVec3::NEG_Z) } else { IVec3::NEG_Y }
}

pub(crate) fn takes(state: &str, held: &str, sneaking: bool) -> bool {
    !sneaking && held == ID && matches!(block_of(state), ID | EXT)
}

fn root(host: &dyn Host, level: LevelRef, mut pos: IVec3) -> Option<(IVec3, String)> {
    loop {
        let state = state_at(host, level, pos);
        match block_of(&state) {
            ID => return Some((pos, state)),
            EXT => pos -= IVec3::Y,
            _ => return None,
        }
    }
}

fn frequency(pitch: i32) -> f32 {
    2f64.powf(-(pitch as f64) / 12.) as f32
}

/// WhistleBlock.incrementSize. Удлинение не расходует второй свисток.
fn grow(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, base: &str) {
    for i in 1..=6 {
        let p = pos + IVec3::Y * i;
        let state = state_at(host, level, p);
        let (new, pitch) = if block_of(&state) == EXT {
            if prop(&state, "shape") != Some("single") {
                continue;
            }
            (plotsrv::with_prop(&state, "shape", "double"), 2 * i)
        } else {
            if !machines::replaceable(&state) {
                return;
            }
            (format!("{EXT}[size={},shape=single]", SIZE[octave(base)]), 2 * i - 1)
        };
        let dim = host.dimension().to_owned();
        if create::set_state_pub(host, &dim, p.to_array(), &new) {
            for (id, volume) in [("minecraft:block.note_block.xylophone", 0.25), ("minecraft:block.copper.hit", 1.)] {
                crate::sounds::play(host, level, id, (p.as_dvec3() + 0.5).to_array(), SoundSource::Blocks, volume, frequency(pitch));
            }
        }
        return;
    }
}

pub(crate) fn wrenched(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: IVec3,
    state: &str,
    sneaking: bool,
    hit_y: f64,
) -> Option<InteractionResult> {
    if !matches!(block_of(state), ID | EXT) {
        return None;
    }
    let (p, new, sound, pitch) = if sneaking {
        // Остальное снимает обычный IWrenchable.onSneakWrenched.
        if block_of(state) != EXT || hit_y < pos.y as f64 + 0.5 || prop(state, "shape") == Some("single") {
            return None;
        }
        (pos, plotsrv::with_prop(state, "shape", "single"), "create:wrench_remove", fx::rand() * 0.5 + 0.5)
    } else {
        let (p, base) = root(host, level, pos)?;
        let size = SIZE[(octave(&base) + 1) % SIZE.len()];
        (p, plotsrv::with_prop(&base, "size", size), "create:wrench_rotate", fx::rand() + 0.5)
    };
    let dim = host.dimension().to_owned();
    if create::set_state_pub(host, &dim, p.to_array(), &new) {
        crate::sounds::play(host, level, sound, (p.as_dvec3() + 0.5).to_array(), SoundSource::Blocks, 1., pitch as f32);
    }
    Some(InteractionResult::SuccessServer)
}

fn neighbour(state: &str, dir: IVec3, other: &str) -> Option<String> {
    if block_of(state) == ID {
        return (dir == attached(state) && !fluids::is_tank(block_of(other))).then(|| "minecraft:air".into());
    }
    if dir == IVec3::Y {
        let connected = prop(state, "shape") == Some("double_connected");
        let above = block_of(other) == EXT;
        if connected != above {
            return Some(plotsrv::with_prop(state, "shape", if above { "double_connected" } else { "double" }));
        }
    } else if dir == IVec3::NEG_Y {
        if !(block_of(other) == ID || block_of(other) == EXT && prop(other, "shape") != Some("single")) {
            return Some("minecraft:air".into());
        }
        if octave(other) != octave(state) {
            return Some(plotsrv::with_prop(state, "size", SIZE[octave(other)]));
        }
    }
    None
}

struct Whistle;
#[mod_api::horizon_part]
impl BlockPart for Whistle {
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        let c = e.context;
        let pos = IVec3::new(c.pos.x, c.pos.y, c.pos.z);
        let face = create::direction_vec(c.face);
        let wall = face.y == 0;
        let dir = if wall { -face } else { packager::ordered_by_nearest(c.yaw, 0.)[0] };
        let tank = pos + if wall { dir } else { IVec3::NEG_Y };
        if !level.block_state(tank.to_array()).and_then(|b| level.state_string(b)).is_some_and(|s| fluids::is_tank(block_of(&s))) {
            return Some(None);
        }
        let facing = plotsrv::direction_name(dir);
        Some(level.block_state_id(&format!("{ID}[wall={wall},facing={facing},size=medium,powered=false]")))
    }

    fn clone_item_stack(&self, host: &dyn Host, _: &mut mod_api::CloneItemStackEvent<'_>) -> Option<mod_api::ItemStack> {
        sawing::stack_of(host, ID, 1)
    }

    fn update_shape(&self, level: &mut dyn mod_api::LevelTicksHost, e: &mut mod_api::UpdateShapeEvent) -> Option<BlockState> {
        let state = level.state_string(e.state)?;
        let other = level.state_string(e.neighbour)?;
        level.block_state_id(&neighbour(&state, create::direction_vec(e.direction), &other)?)
    }

    fn use_item_on(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseItemOnEvent<'_>) -> Option<InteractionResult> {
        let c = e.click;
        let player = host.player(c.player)?.entity();
        let level = player.level(host)?;
        let p = IVec3::from_array(c.pos);
        let state = state_at(host, level, p);
        if !takes(&state, &c.stack?.item().id(host), player.is_shift_key_down(host).unwrap_or(false)) {
            return None;
        }
        let (pos, base) = root(host, level, p)?;
        grow(host, level, pos, &base);
        Some(InteractionResult::Success)
    }
}

/// WhistleBlockEntity.updatePitch. У поставленных командой труб счёт идёт до 26.
fn count_pitch(mut read: impl FnMut(i32) -> String) -> i32 {
    for i in 1..=13 {
        let state = read(i);
        if block_of(&state) != EXT {
            return (i - 1) * 2;
        }
        if prop(&state, "shape") == Some("single") {
            return i * 2 - 1;
        }
    }
    26
}

pub(crate) fn pitch_id(state: &str, pitch: i32) -> i32 {
    pitch + 100 * match prop(state, "size") {
        Some("small") => 0,
        Some("large") => 2,
        _ => 1,
    }
}

pub(crate) fn pitch(nbt: &Compound) -> i32 {
    match nbt.get(&KEY.into()) {
        Some(Tag::Compound(c)) => match c.get(&"Pitch".into()) {
            Some(Tag::Int(n)) => (*n).clamp(0, 26),
            _ => 0,
        },
        _ => 0,
    }
}

pub(crate) fn client_pitch(host: &dyn ClientHost, p: IVec3) -> Option<usize> {
    let level = host.local_player()?.entity().level(host)?;
    let data = host.block_entity(level, p.to_array())?.data(host)?;
    Some(pitch(&data) as usize)
}

#[mod_api::horizon_part]
impl BlockEntityPart for Whistle {
    fn block_entity_ticks(&self, _: &dyn Host, e: &mut mod_api::BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut mod_api::BlockEntityTickEvent<'_>) {
        *e.reply = mod_api::BlockEntityTickReply::Unchanged;
        let Some(level) = level_of(host, host.dimension()) else { return };
        let p = IVec3::from_array(e.pos);
        let state = state_at(host, level, p);
        let powered = level.has_neighbor_signal(host, e.pos);
        if powered != (prop(&state, "powered") == Some("true")) {
            let new = plotsrv::with_prop(&state, "powered", if powered { "true" } else { "false" });
            if let Some(id) = host.block_state_id(&new) {
                let _ = level.set_block(host, e.pos, id, BlockUpdateFlags::CLIENTS);
            }
        }
        if powered && !plot::in_area(p.x, p.z) {
            // The upstream award checks the powered property, not the
            // client-side heat condition used for whistle sound.
            crate::advancements::owned_event(&*host, level, &e.entity.nbt, crate::advancements::Builtin::SteamWhistle);
        }
        let n = count_pitch(|i| state_at(host, level, p + IVec3::Y * i));
        let before = pitch(&e.entity.nbt);
        if n != before {
            crate::steam::pitch_changed(&*host, level, p, &state, n);
        }
        if !e.entity.nbt.contains_key(&KEY.into()) || before != n {
            let mut data = Compound::new();
            data.insert("Pitch".into(), Tag::Int(n));
            e.entity.nbt.insert(KEY.into(), Tag::Compound(data));
            *e.reply = mod_api::BlockEntityTickReply::Changed;
            host.block_entity_sync(e.pos);
        }
    }

    fn block_entity_update_tag(&self, e: &mut mod_api::BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let mut tag = Compound::new();
        tag.insert(KEY.into(), e.entity.nbt.get(&KEY.into())?.clone());
        Some(tag)
    }

    fn block_entity_client_ticks(&self, _: &dyn ClientHost, e: &mut mod_api::BlockEntityClientTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_client_tick(&self, host: &mut dyn ClientHost, e: &mut mod_api::BlockEntityClientTickEvent<'_>) {
        let Some(level) = host.local_player().and_then(|p| p.entity().level(host)) else { return };
        let Some(state) = host.block_state_string(e.state) else { return };
        let pos = IVec3::from_array(e.pos);
        let powered = prop(&state, "powered") == Some("true") && steam::can_whistle(host, level, pos + attached(&state));
        let now = level.game_time(host).unwrap_or_default();
        let size = octave(&state);
        let start = {
            let mut all = voices();
            let v = all.entry(pos).or_default();
            v.last = now;
            v.animate(powered);
            v.play(host, powered, pos.as_dvec3() + 0.5, size, pitch(&e.entity.nbt))
        };
        if powered && (start || now % 8 == 0) {
            let facing = facing_vec(&state).unwrap_or(IVec3::Z).as_dvec3();
            let offset = DVec3::Y - facing * 0.75;
            let v = pos.as_dvec3() + 0.5 + offset * 0.45 - DVec3::Y * 0.4 - facing * (size as f64 / 16.);
            engine::steam_jet(host, v, offset - facing * 0.75);
        }
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut mod_api::BlockEntitySubmitEvent<'_>) {
        let Some(state) = host.block_state_string(e.state) else { return };
        let size = octave(&state);
        let draw = &mut *e.draw;
        let pos = IVec3::from_array(e.pos);
        let offset = voices().get(&pos).map_or(0., |v| v.offset(crate::create::game_time(&*draw), draw.partial(), size));
        draw.push();
        draw.rotate_about([0., 1., 0.], horizontal_angle(facing_vec(&state).unwrap_or(IVec3::Z)), [0.5; 3]);
        draw.translate([0., offset * 0.25, 0.]);
        create::draw_model(draw, MOUTHS[size], &[], None);
        draw.pop();
    }
}

#[derive(Default)]
struct Voice {
    last: i64,
    prev: f32,
    current: f32,
    powered: bool,
    sound: Option<SoundRef>,
    size: usize,
    pitch: i32,
    volume: f32,
}
impl Voice {
    fn animate(&mut self, powered: bool) {
        self.prev = self.current;
        self.powered = powered;
        self.current = if powered { self.current + (1. - self.current) * 0.5 } else { (self.current - 0.4).max(0.) };
    }

    fn offset(&self, now: i64, partial: f32, size: usize) -> f32 {
        let mut offset = self.prev + (self.current - self.prev) * partial;
        if self.powered && self.current > 0.5 {
            let phase = (now.rem_euclid(8) as f32 + partial) / 8.;
            offset -= (phase * std::f32::consts::TAU * (4 - size) as f32).sin() / 16.;
        }
        offset
    }

    fn fade_out(&mut self, host: &dyn ClientHost) {
        if let Some(sound) = self.sound.take() {
            sound.fade(host, 0., (self.volume * 4.).ceil() as u32);
        }
    }

    fn play(&mut self, host: &dyn ClientHost, powered: bool, at: DVec3, size: usize, pitch: i32) -> bool {
        if !powered {
            self.fade_out(host);
            return false;
        }
        let start = self.size != size || self.sound.is_none_or(|s| s.state(host) == Some(mod_api::SoundState::Stopped));
        let f = frequency(pitch);
        if start {
            self.fade_out(host);
            self.volume = 0.05;
            let eye = host.local_player().and_then(|p| p.entity().eye_position(host)).map(DVec3::from_array).unwrap_or(at);
            let volume = (1. - eye.distance(at) / 64.).clamp(0., 1.) as f32 * 0.175;
            let chiff = SoundPlay::at("create:chiff", SoundSource::Records, at.to_array()).with_volume(volume).with_pitch(if size == 0 {
                f + 0.75
            } else {
                f
            });
            let _ = host.play_local_sound(&chiff, 0);
        } else {
            self.volume = (self.volume + 0.25).min(1.);
        }
        if start {
            if let Some(old) = self.sound.take() {
                old.stop(host);
            }
            let sound = SoundPlay::at(SOUND[size], SoundSource::Records, at.to_array()).with_volume(self.volume).with_pitch(f).looping(0);
            self.sound = host.play_local_sound(&sound, 0);
            self.size = size;
            self.pitch = pitch;
        } else if pitch != self.pitch {
            // `WhistleSoundInstance.setPitch`: нота меняется на ходу.
            if let Some(sound) = self.sound {
                sound.set_pitch(host, f);
            }
            self.pitch = pitch;
        }
        if self.volume < 1.
            && let Some(handle) = self.sound
        {
            handle.fade(host, (self.volume + 0.25).min(1.), 1);
        }
        start
    }
}

type Voices = HashMap<IVec3, Voice>;
static VOICES: LazyLock<Mutex<Voices>> = LazyLock::new(|| Mutex::new(HashMap::new()));

fn voices() -> std::sync::MutexGuard<'static, Voices> {
    VOICES.lock().unwrap_or_else(|e| e.into_inner())
}

/// WhistleSoundInstance.keepAlive. При выгрузке чанка клиентские тики прекращаются.
pub(crate) fn client_tick(host: &dyn ClientHost) {
    let mut all = voices();
    if all.is_empty() {
        return;
    }
    let Some(now) = host.local_player().and_then(|p| p.entity().level(host)).and_then(|l| l.game_time(host)) else { return };
    all.retain(|_, v| {
        if (now - v.last).abs() < 2 {
            return true;
        }
        v.fade_out(host);
        false
    });
}

pub(crate) fn clear_client(host: &dyn ClientHost) {
    for (_, mut v) in voices().drain() {
        v.fade_out(host);
    }
}

pub(crate) fn register(r: &mut dyn Registrar) {
    let ty = r.block_entity_type(ID).blocks(&[ID]).build();
    if let Err(e) = r.block_entity_part(&ty, Whistle) {
        eprintln!("physblock: {ID}: {e:?}");
    }
    let key = r.block_key(EXT);
    r.block_part(key, Whistle);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn half_steps_through_a_full_octave() {
        for n in 0..=12 {
            let result = count_pitch(|i| match (n + 1) / 2 - i {
                0 if n % 2 == 1 => format!("{EXT}[shape=single]"),
                0 => format!("{EXT}[shape=double]"),
                diff if diff > 0 => format!("{EXT}[shape=double_connected]"),
                _ => "minecraft:air".to_owned(),
            });
            assert_eq!(result, n);
        }
        assert_eq!(frequency(0), 1.);
        assert_eq!(frequency(12), 0.5);
    }

    #[test]
    fn wall_and_floor_support_and_extension_updates() {
        let base = format!("{ID}[wall=true,facing=east,size=large]");
        assert_eq!(attached(&base), IVec3::X);
        assert_eq!(attached(&format!("{ID}[wall=false,facing=east]")), IVec3::NEG_Y);
        assert_eq!(neighbour(&base, IVec3::X, "minecraft:stone").as_deref(), Some("minecraft:air"));
        assert!(neighbour(&base, IVec3::X, fluids::TANK).is_none());
        let top = format!("{EXT}[size=small,shape=single]");
        let mid = format!("{EXT}[size=small,shape=double]");
        let connected = neighbour(&mid, IVec3::Y, &top).unwrap();
        assert_eq!(prop(&connected, "shape"), Some("double_connected"));
        assert_eq!(prop(&neighbour(&connected, IVec3::Y, "minecraft:air").unwrap(), "shape"), Some("double"));
        assert_eq!(neighbour(&top, IVec3::NEG_Y, &top).as_deref(), Some("minecraft:air"));
        assert_eq!(octave(&neighbour(&mid, IVec3::NEG_Y, &base).unwrap()), 2);
    }

    #[test]
    fn mouth_chases_and_releases() {
        let mut v = Voice::default();
        v.animate(true);
        assert_eq!(v.current, 0.5);
        v.animate(true);
        assert_eq!(v.current, 0.75);
        v.animate(false);
        assert!((v.current - 0.35).abs() < 1e-6);
        v.animate(false);
        assert_eq!(v.current, 0.);
    }
}
