//! `RedstoneAccumulatorBlock` and `RedstoneInductorBlock` with their block entities and renderers.

use super::*;
use crate::api::values::Interval;

pub(super) const OUTPUT: &str = "OutputSignal";
const DELAY: &str = "DelayTicks";
const DIODE: &str = "simulated:block/redstone_accumulator/diode";
const INDICATOR: &str = "simulated:block/redstone_inductor/redstone_indicator";

/// Whether the block takes a click: the accumulator any, the inductor not with Shift or a wrench.
pub(super) fn takes(block: &str, held: &str, sneaking: bool) -> bool {
    match block {
        ACCUMULATOR => !sneaking || held.is_empty(),
        INDUCTOR => !sneaking && held != "create:wrench",
        _ => false,
    }
}

pub(super) fn toggle(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, s: &str) -> bool {
    let was = State::new(s).is("inverted");
    let mut new = State::new(s).with("inverted", if was { "false" } else { "true" });
    let front = pos - vec(State::new(s).facing().unwrap_or(Direction::North));
    if kinetics::block_of(s) == ACCUMULATOR {
        let out = host.block_entity(level, pos.to_array()).and_then(|b| b.data(&*host)).map_or(0, |d| int(&d, OUTPUT, 0));
        new = State::new(&new).with("powering", if (if was { out } else { 15 - out }) > 0 { "true" } else { "false" });
    }
    set_state(host, level, pos, &new, BlockUpdateFlags::CLIENTS);
    update(host, level, &new, &[pos, front]);
    if let Some(dim) = level.dimension().id(&*host).map(|d| d.as_str().to_owned()) {
        create::play_at_pub(host, &dim, "minecraft:block.lever.click", pos.as_dvec3() + 0.5, 0.3, if was { 0.5 } else { 0.6 });
    }
    true
}

/// `DiodeBlock.canSurvive`; false when the block fell.
fn supported(t: &mut Ticked<'_>) -> bool {
    let below = (t.pos - IVec3::Y).to_array();
    if t.level.block_face_sturdy(&*t.host, below, mod_api::BlockFace::Up, mod_api::SupportType::Rigid) != Some(false) {
        return true;
    }
    let _ = t.level.destroy_block(t.host, t.pos.to_array(), true, None, false);
    false
}

/// `RedstoneAccumulatorBlockEntity.tick`: the delay and the output after one tick.
fn step(back: bool, side: bool, delay: i32, value: i32, out: i32) -> (i32, i32) {
    match (back, side) {
        (true, true) => (delay, out),
        // Both off: `delayTicks` is cleared, then counts this tick.
        (false, false) => (1.min(value), out),
        _ if delay == value => (0, (out + if back { 1 } else { -1 }).clamp(0, 15)),
        _ => ((delay + 1).min(value), out),
    }
}

pub(super) fn accumulate(t: &mut Ticked<'_>) {
    if !supported(t) {
        return;
    }
    let s = State::new(t.state);
    let facing = s.facing().unwrap_or(Direction::North);
    // `getUpdatedBlockstate`: behind, and on both sides.
    let back = t.signal(facing) > 0;
    let side = SIDES.into_iter().any(|d| axis_of(d) != 1 && axis_of(d) != axis_of(facing) && t.signal(d) > 0);
    let out = int(t.data, OUTPUT, 0);
    let (delay, new) = step(back, side, int(t.data, DELAY, 0), int(t.data, VALUE, 10), out);
    t.put(DELAY, Tag::Int(delay), false);
    t.put(OUTPUT, Tag::Int(new), true);
    let shown = if s.is("inverted") { 15 - new } else { new };
    let flag = |v: bool| if v { "true" } else { "false" };
    let mut state = s.with("powered", flag(back));
    state = State::new(&state).with("side_powered", flag(side));
    state = State::new(&state).with("powering", flag(shown > 0));
    if state != t.state {
        set_state(t.host, t.level, t.pos, &state, BlockUpdateFlags::CLIENTS);
    }
    if give(t.dim, t.pos, [new; 6]) {
        t.update(&state, &[t.pos, t.pos - vec(facing)]);
    }
}

/// `RedstoneInductorBlockEntity.tick`.
fn follow(back: i32, powered: bool, delay: i32, value: i32, out: i32) -> (i32, i32) {
    let mut delay = if out == 0 && !powered { 0 } else { delay };
    let mut new = out;
    if value != 0 && delay >= value {
        delay = 0;
        new += (back - out).signum();
    } else if value == 0 && delay > 2 {
        delay = 0;
        new = back;
    }
    (delay + 1, new)
}

pub(super) fn induce(t: &mut Ticked<'_>) {
    if !supported(t) {
        return;
    }
    let s = State::new(t.state);
    let facing = s.facing().unwrap_or(Direction::North);
    let back = t.signal(facing);
    let out = int(t.data, OUTPUT, 0);
    let (delay, new) = follow(back, s.is("powered"), int(t.data, DELAY, 0), int(t.data, VALUE, 10), out);
    // Resting it counts to one and back: nothing to save.
    if new != 0 || out != 0 || s.is("powered") || back > 0 {
        t.put(DELAY, Tag::Int(delay), false);
    }
    t.put(OUTPUT, Tag::Int(new), true);
    let mut state = t.state.to_owned();
    if s.is("powered") != (back > 0) {
        state = s.with("powered", if back > 0 { "true" } else { "false" });
        set_state(t.host, t.level, t.pos, &state, BlockUpdateFlags::CLIENTS);
    }
    if give(t.dim, t.pos, [new; 6]) {
        t.update(&state, &[t.pos, t.pos - vec(facing)]);
    }
}

fn lit(draw: &mut dyn mod_api::BlockEntityDrawContext, pos: IVec3, data: &Compound) -> f32 {
    let partial = draw.partial();
    ease(pos, 0, int(data, OUTPUT, 0) as f32, 0.4, partial)
}

/// Both models stand around the origin: to the middle of the block and turned to `facing`.
fn seat(draw: &mut dyn mod_api::BlockEntityDrawContext, s: &State<'_>) {
    draw.translate([0.5, 0.0, 0.5]);
    draw.rotate_about([0.0, 1.0, 0.0], horizontal_angle(s.facing().unwrap_or(Direction::North)), [0.0; 3]);
}

/// `RedstoneAccumulatorRenderer`: its shader mixes the unlit left half of the texture with the lit right
/// half. Here the lit one is laid over the unlit one, as see-through as it is dim.
pub(super) fn draw_accumulator(draw: &mut dyn mod_api::BlockEntityDrawContext, pos: IVec3, s: &State<'_>, data: &Compound) {
    if s.is("powered") || int(data, OUTPUT, 0) > 0 {
        client(|c| {
            let seen = c.ticks;
            c.glows.insert(pos, ((pos.as_dvec3() + 0.5, 1.0), seen));
        });
    }
    let share = (lit(draw, pos, data) / 15.0).clamp(0.0, 1.0).powf(1.5);
    draw.push();
    seat(draw, s);
    create::draw_model(draw, DIODE, &[], None);
    if let Some(m) = create::model_ref(DIODE).filter(|_| share > 0.004) {
        draw.rotate_about([0.0, 1.0, 0.0], 0.0, [0.0; 3]);
        draw.translate([0.0, 0.0002, 0.0]);
        draw.scale([1.0005, 1.0, 1.0005]);
        let options = mod_api::TerrainModelOptions::default().with_uv_shift(mod_api::TerrainUvShift::new(DIODE, DIODE, [1.0, 1.0], [0.5, 0.0]));
        let _ = draw.terrain_model_colored(m, options, (share * 255.0) as u32 * 0x100_0000 | 0xFF_FFFF);
    }
    draw.pop();
}

/// `RedstoneInductorRenderer`.
pub(super) fn draw_inductor(draw: &mut dyn mod_api::BlockEntityDrawContext, pos: IVec3, s: &State<'_>, data: &Compound) {
    let color = redstone_color(lit(draw, pos, data) / 15.0);
    draw.push();
    seat(draw, s);
    crate::api::draw::tinted(draw, INDICATOR, color);
    draw.pop();
}

pub(super) fn register() {
    crate::api::draw::load_model(DIODE);
    crate::api::draw::load_model(INDICATOR);
    let interval = |title, min, ticks, zero, y| Interval { key: VALUE, title, min, max: 72_000, default: 10, ticks, zero, click: None, inverts: true, center: [0.5, y, 0.5] };
    interval("block.simulated.redstone_accumulator.input_delay", 2, 19, None, 0.4125).register(ACCUMULATOR);
    let word: fn(&State<'_>) -> &'static str = |s| {
        if s.is("inverted") { "block.simulated.redstone_inductor.invert" } else { "block.simulated.redstone_inductor.copy" }
    };
    interval("create.logistics.redstone_interval", 0, 60, Some(word), 0.34375).register(INDUCTOR);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accumulator_counts_up_behind_and_down_at_the_side() {
        let run = |back, side, ticks, start: i32| (0..ticks).fold((0, start), |(d, o), _| step(back, side, d, 2, o));
        assert_eq!(run(true, false, 3, 0), (0, 1));
        assert_eq!(run(true, false, 300, 0).1, 15);
        assert_eq!(run(false, true, 6, 5), (0, 3));
        assert_eq!(run(true, true, 50, 5), (0, 5));
        assert_eq!(run(false, false, 50, 5).1, 5);
    }

    #[test]
    fn inductor_follows_its_input() {
        let run = |back, value, ticks, start: i32| (0..ticks).fold((0, start), |(d, o), _| follow(back, back > 0, d, value, o));
        assert_eq!(run(15, 10, 11, 0).1, 1);
        assert_eq!(run(15, 10, 21, 0).1, 2);
        assert_eq!(run(7, 0, 4, 0).1, 7);
        assert_eq!(run(0, 2, 40, 9).1, 0);
    }
}
