//! Блок-липучка Create 6.0.10 (MIT): StickerBlock, StickerBlockEntity, StickerRenderer,
//! SuperGlueItem.spawnParticles, SuperGlueEntity.isValidFace, AllSoundEvents.SLIME_ADDED,
//! AllPartialModels.STICKER_HEAD. Сборка постройки с липучкой — в `contraption.rs`
//! (`Contraption.moveBlock`, `BlockMovementChecks`).
//!
//! Редстоун-сигнал (передний фронт) переключает `extended`: выдвинутая липучка держит блок
//! перед собой, и он едет с постройкой.
use super::*;
use crate::kinetics::{block_of, prop};
use mod_api::{BlockEntityPart, BlockPart, Compound, SoundPlay, SoundSource, Tag};

pub(crate) const ID: &str = "create:sticker";
pub(crate) const HEAD: &str = "create:block/sticker/head";
/// Флаг: начальное питание при установке уже учтено.
const KEY: &str = "PbSticker";

pub(crate) fn facing(state: &str) -> IVec3 {
    prop(state, "facing").and_then(contraption::dir_of).unwrap_or(IVec3::Y)
}

pub(crate) fn extended(state: &str) -> bool {
    block_of(state) == ID && prop(state, "extended") == Some("true")
}

/// `SuperGlueEntity.isValidFace(level, pos + facing, -facing)`: блок перед липучкой можно
/// держать (`isBlockAttachedTowards`, иначе нужен сдвиг и опора с этой стороны).
fn holds(host: &dyn Host, level: LevelRef, pos: IVec3, front: &str, toward: IVec3) -> bool {
    if contraption::attached_towards(front, toward) {
        return true;
    }
    let search = contraption::Search { host, level, glue: &[], running: &|_| false, loose: false, steady: crate::stabil::NONE };
    search.necessary(pos, front) && !contraption::not_supportive(front, toward)
}

/// The neighbour hook can read the signal but cannot write the block. Fold
/// *each* observed edge until the block entity can publish its two properties.
/// A short high-low pulse must not disappear between two entity ticks.
#[derive(Clone, Copy)]
struct Edges { high: bool, toggle: bool }
impl Edges {
    fn new(high: bool) -> Self { Self { high, toggle: false } }
    fn observe(&mut self, high: bool) {
        self.toggle ^= !self.high && high;
        self.high = high;
    }
}
type SignalCell = (String, IVec3);
static EDGES: LazyLock<Mutex<HashMap<SignalCell, Edges>>> = LazyLock::new(Default::default);
fn pending() -> std::sync::MutexGuard<'static, HashMap<SignalCell, Edges>> {
    EDGES.lock().unwrap_or_else(|e| e.into_inner())
}
pub(crate) fn forget(dim: &str, pos: IVec3) {
    pending().remove(&(dim.to_owned(), pos));
}
pub(crate) fn clear_server() {
    pending().clear();
}

struct Sticker;

#[mod_api::horizon_part]
impl BlockPart for Sticker {
    /// `getStateForPlacement`: против взгляда, с Shift — по взгляду. `POWERED` выставит первый
    /// доступный серверный хук установки (для блоков без предмета — первый тик).
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<mod_api::BlockState>> {
        let s = level.state_string(e.state)?;
        if block_of(&s) != ID {
            return None;
        }
        let c = e.context;
        let look = mech::nearest_dir(mech::look_vec(c.yaw, c.pitch));
        let f = if c.sneaking { look } else { -look };
        let new = plotsrv::with_prop(&s, "facing", nixie::name_of(f));
        Some(level.block_state_id(&new))
    }

    fn neighbor_changed(&self, level: &mut dyn mod_api::LevelTicksHost, e: &mut mod_api::NeighborChangedEvent) {
        let pos = IVec3::new(e.pos.x, e.pos.y, e.pos.z);
        if plot::in_area(pos.x, pos.z) { return; }
        let Some(state) = level.state_string(e.state) else { return };
        if block_of(&state) != ID { return; }
        let high = level.has_neighbor_signal(pos.to_array());
        let was = prop(&state, "powered") == Some("true");
        let key = (e.dimension.key().id().to_owned(), pos);
        let mut all = pending();
        if let Some(edges) = all.get_mut(&key) {
            edges.observe(high);
        } else if was != high {
            let mut edges = Edges::new(was);
            edges.observe(high);
            all.insert(key, edges);
        }
    }

    fn should_check_weak_power(&self, _: &dyn mod_api::LevelHost, e: &mut mod_api::ShouldCheckWeakPowerEvent) {
        e.check = false;
    }

    /// Стоящая вверх липучка пружинит, как слизь (`updateEntityAfterFallOn` → `bounceUp`).
    fn bounce_restitution(&self, level: mod_api::LevelSide, e: &mut mod_api::BounceRestitutionEvent<'_>) {
        let s = match &level {
            mod_api::LevelSide::Server(l) => l.state_string(e.state),
            mod_api::LevelSide::Client(l) => l.state_string(e.state),
        };
        if s.is_some_and(|s| facing(&s) == IVec3::Y) {
            e.factor = 1.0;
        }
    }

    /// `stepOn`: на стоящей вверх липучке шаг вязнет (0.4, как слизь).
    fn block_speed_factor(&self, _: &dyn mod_api::LoopContext, e: &mut mod_api::BlockSpeedFactorEvent) {
        if STATES_UP.get().is_some_and(|up| up.contains(&e.state)) {
            e.factor = 0.4;
        }
    }
}

/// Состояния липучки, смотрящей вверх (`block_speed_factor` не получает хоста).
static STATES_UP: std::sync::OnceLock<Vec<mod_api::BlockState>> = std::sync::OnceLock::new();

#[mod_api::horizon_part]
impl BlockEntityPart for Sticker {
    fn block_entity_ticks(&self, _: &dyn Host, e: &mut mod_api::BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }

    /// `neighborChanged`: сигнал изменился — `POWERED`, и на переднем фронте — `EXTENDED`.
    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut mod_api::BlockEntityTickEvent<'_>) {
        *e.reply = mod_api::BlockEntityTickReply::Unchanged;
        let p = IVec3::from_array(e.pos);
        // На участке тела соседей из мира нет: постройка липучку не переключает.
        if plot::in_area(p.x, p.z) {
            return;
        }
        let Some(level) = level_of(host, host.dimension()) else { return };
        let state = transport::state_at(host, level, p);
        if block_of(&state) != ID {
            return;
        }
        let first = !e.entity.nbt.contains_key(&KEY.into());
        let signal = level.has_neighbor_signal(host, e.pos);
        let was = prop(&state, "powered") == Some("true");
        let mut edges = pending().remove(&(host.dimension().to_owned(), p)).unwrap_or(Edges::new(was));
        edges.observe(signal);
        let toggle = !first && edges.toggle;
        if signal != was || toggle {
            let mut new = plotsrv::with_prop(&state, "powered", if signal { "true" } else { "false" });
            if toggle {
                new = plotsrv::with_prop(&new, "extended", if extended(&state) { "false" } else { "true" });
            }
            if let Some(id) = host.block_state_id(&new) {
                let _ = level.set_block(host, e.pos, id, BlockUpdateFlags::CLIENTS);
            }
        }
        if first {
            e.entity.nbt.insert(KEY.into(), Tag::Byte(1));
            *e.reply = mod_api::BlockEntityTickReply::Changed;
        }
    }

    fn block_entity_update_tag(&self, _: &mut mod_api::BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        None
    }

    fn block_entity_client_ticks(&self, _: &dyn ClientHost, e: &mut mod_api::BlockEntityClientTicksEvent<'_>) {
        e.ticks = true;
    }

    /// `StickerBlockEntity.tick` (клиент): головка догоняет `EXTENDED` по 0.4 за тик; дошла до
    /// блока — слизь и звук, отошла от него — звук.
    fn block_entity_client_tick(&self, host: &mut dyn ClientHost, e: &mut mod_api::BlockEntityClientTickEvent<'_>) {
        let Some(state) = host.block_state_string(e.state) else { return };
        let Some(level) = host.local_player().and_then(|p| p.entity().level(host)) else { return };
        let pos = IVec3::from_array(e.pos);
        let f = facing(&state);
        let target = if extended(&state) { 1.0 } else { 0.0 };
        let now = level.game_time(host).unwrap_or_default();
        let (attach, detach) = {
            let mut all = heads();
            let h = all.entry(pos).or_insert(Head { prev: target, value: target, target, last: now });
            h.last = now;
            h.prev = h.value;
            // `LerpedFloat.tickChaser` с `Chaser.LINEAR` и скоростью 0.4.
            h.value = if h.value < h.target { (h.value + 0.4).min(h.target) } else { (h.value - 0.4).max(h.target) };
            let attach = h.prev != h.value && h.value == 1.0;
            let detach = h.target != target && target == 0.0 && h.target == 1.0;
            h.target = target;
            (attach, detach)
        };
        if !attach && !detach {
            return;
        }
        let front = transport::state_at(host, level, pos + f);
        if !holds(host, level, pos + f, &front, -f) {
            return;
        }
        let at = (pos.as_dvec3() + 0.5).to_array();
        let sound = SoundPlay::at("create:slime_added", SoundSource::Blocks, at).with_volume(0.35).with_pitch(if attach { 0.75 } else { 0.2 });
        let _ = host.play_local_sound(&sound, 0);
        if attach {
            glue_particles(host, pos, f);
        }
    }

    /// `StickerRenderer`: головка выдвигается на `offset² · 4/16` в сторону `FACING`.
    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut mod_api::BlockEntitySubmitEvent<'_>) {
        let Some(state) = host.block_state_string(e.state) else { return };
        let draw = &mut *e.draw;
        let pos = IVec3::from_array(e.pos);
        let offset = heads().get(&pos).map_or(if extended(&state) { 1.0 } else { 0.0 }, |h| h.prev + (h.value - h.prev) * draw.partial());
        let f = facing(&state);
        let (axis, sign) = kinetics::axis_sign(f);
        let shift = f.as_vec3() * offset * offset * 4.0 / 16.0;
        draw.push();
        draw.translate(shift.to_array());
        create::draw_model(draw, HEAD, &kinetics::turn_steps(kinetics::facing_turns_up(axis, sign)), None);
        draw.pop();
    }
}

/// `SuperGlueItem.spawnParticles(level, pos, direction, true)`: 40 частиц слизи по грани.
pub(crate) fn glue_particles(host: &mut dyn ClientHost, pos: IVec3, dir: IVec3) {
    let Some(stack) = host.item_key(&mod_api::Identifier::parse("minecraft:slime_ball").unwrap()).and_then(|k| mod_api::ItemStack::new(k, 1)) else {
        return;
    };
    let Some(opts) = host.item_particle_options(&stack) else { return };
    let v = dir.as_dvec3();
    let face = pos.as_dvec3() + 0.5 + v * 0.5;
    // `VecHelper.axisAlingedPlaneOf`: единичные оси грани.
    let plane = DVec3::ONE - v.abs();
    for _ in 0..40 {
        let a = std::f64::consts::TAU * fx::rand();
        let (s, c) = a.sin_cos();
        // `VecHelper.rotate(plane, angle, axis)`.
        let o = match kinetics::axis_sign(dir).0 {
            0 => DVec3::new(plane.x, plane.y * c - plane.z * s, plane.y * s + plane.z * c),
            1 => DVec3::new(plane.x * c + plane.z * s, plane.y, -plane.x * s + plane.z * c),
            _ => DVec3::new(plane.x * c - plane.y * s, plane.x * s + plane.y * c, plane.z),
        };
        let motion = o.normalize_or_zero() / 16.0;
        let o = o.clamp(DVec3::splat(-0.5), DVec3::splat(0.5));
        host.add_particle(&opts, (face + o).to_array(), motion.to_array());
    }
}

struct Head {
    prev: f32,
    value: f32,
    target: f32,
    last: i64,
}

static HEADS: LazyLock<Mutex<HashMap<IVec3, Head>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

fn heads() -> std::sync::MutexGuard<'static, HashMap<IVec3, Head>> {
    HEADS.lock().unwrap_or_else(|e| e.into_inner())
}

/// Головки выгруженных липучек (клиентских тиков больше нет) забываются.
pub(crate) fn client_tick(host: &dyn ClientHost) {
    let mut all = heads();
    if all.is_empty() {
        return;
    }
    let Some(now) = host.local_player().and_then(|p| p.entity().level(host)).and_then(|l| l.game_time(host)) else { return };
    all.retain(|_, h| (now - h.last).abs() < 2);
}

pub(crate) fn register(r: &mut dyn Registrar) {
    let item = r.item_key(ID);
    r.item_part(item, StickerPlacement);
    let ty = r.block_entity_type(ID).blocks(&[ID]).build();
    if let Err(e) = r.block_entity_part(&ty, Sticker) {
        eprintln!("physblock: {ID}: {e:?}");
    }
}

/// Состояния «вверх» известны после загрузки блоков.
pub(crate) fn resolve_states(host: &dyn Host) {
    if STATES_UP.get().is_some() {
        return;
    }
    let mut v = Vec::new();
    for powered in ["false", "true"] {
        for ext in ["false", "true"] {
            if let Some(id) = host.block_state_id(&format!("{ID}[extended={ext},facing=up,powered={powered}]")) {
                v.push(id);
            }
        }
    }
    if v.len() == 4 {
        let _ = STATES_UP.set(v);
    }
}

/// The placement hook has the live signal that the read-only placement-state hook
/// lacks. Latch it now, not at the first tick: a subsequent rising edge is real.
struct StickerPlacement;

#[mod_api::horizon_part]
impl mod_api::ItemPart for StickerPlacement {
    fn on_block_placed_by(&self, host: &mut dyn ServerHost, e: &mut mod_api::OnBlockPlacedByEvent<'_>) {
        let Some(level) = level_of(host, host.dimension()) else { return };
        let pos = IVec3::from_array(e.pos);
        let s = transport::state_at(host, level, pos);
        if block_of(&s) != ID || plot::in_area(pos.x, pos.z) {
            return;
        }
        forget(host.dimension(), pos);
        let new = plotsrv::with_prop(&s, "powered", if level.has_neighbor_signal(host, e.pos) { "true" } else { "false" });
        if new != s && let Some(bs) = host.block_state_id(&new) {
            let _ = level.set_block(host, e.pos, bs, BlockUpdateFlags::CLIENTS);
        }
        if let Some(be) = host.block_entity(level, e.pos) {
            let mut tag = Compound::new();
            tag.insert(KEY.into(), Tag::Byte(1));
            let _ = be.merge_data(host, tag);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Edges;

    #[test]
    fn sticker_counts_rising_edges_even_between_entity_ticks() {
        let mut edge = Edges::new(false);
        for signal in [true, true, false, false] { edge.observe(signal); }
        assert!(edge.toggle && !edge.high);
        for signal in [true, false] { edge.observe(signal); }
        assert!(!edge.toggle && !edge.high);
    }

    #[test]
    fn already_powered_placement_is_not_an_extension_pulse() {
        let mut edge = Edges::new(true);
        edge.observe(true);
        edge.observe(false);
        assert!(!edge.toggle);
        edge.observe(true);
        assert!(edge.toggle);
    }
}
