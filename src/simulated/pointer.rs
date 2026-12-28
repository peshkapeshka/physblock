//! `LaserPointerBlock`, `LaserSensorBlock`, their block entities and `LaserSensorInteractorBehaviour`.

use super::*;
use crate::api::filters::{self, Slot};
use crate::api::values::{self, Amount};

pub(super) const COLOR: &str = "LaserColor";
pub(super) const RAINBOW: &str = "Rainbow";
pub(super) const POWER: &str = "BestPower";
const CURRENT: &str = "CurrentPower";
const COOLDOWN: &str = "UpdateCooldown";
/// `laserPointerRange`.
/// `SimColors.MEDIA_OURPLE`.
pub(super) const PURPLE: i32 = 0xBC76FF;
const LENS_TAG: &str = "simulated:laser_point_lens";
const RAINBOW_TAG: &str = "simulated:laser_point_rainbow";
const LENS_ON: &str = "simulated:block/laser_pointer/lens_on";
const LENS_OFF: &str = "simulated:block/laser_pointer/lens_off";

fn flag(data: &Compound, key: &str) -> bool {
    matches!(data.get(&key.into()), Some(Tag::Byte(v)) if *v != 0)
}

/// `getPower`.
fn power(s: &State<'_>, best: i32) -> i32 {
    if s.is("inverted") { 15 - best } else { best }
}

fn length(data: &Compound) -> f64 {
    f64::from(int(data, VALUE, i32::MAX).clamp(1, crate::cfg::SIM_LASER_POINTER_RANGE.get().max(1)))
}

/// What a click with this item sets: a colour, and whether the beam is a rainbow now.
fn paint(host: &dyn Host, item: &mod_api::ItemStack, rainbow: bool) -> (Option<i32>, bool) {
    let id = item.item().id(host).as_str().to_owned();
    if let Some(c) = nameplate::dye(&id) {
        (Some(c as i32), rainbow)
    } else if filters::in_tag(host, item, LENS_TAG) {
        (Some(PURPLE), false)
    } else {
        (None, rainbow || filters::in_tag(host, item, RAINBOW_TAG))
    }
}

/// The colour and the rainbow after the click, if it changes anything.
fn repaint(host: &dyn Host, item: &mod_api::ItemStack, data: &Compound) -> Option<(i32, bool)> {
    let old = (int(data, COLOR, PURPLE), flag(data, RAINBOW));
    let (color, rainbow) = paint(host, item, old.1);
    let new = (color.unwrap_or(old.0), rainbow);
    (new != old).then_some(new)
}

pub(super) fn click(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, held: Option<&mod_api::ItemStack>) -> bool {
    let (Some(item), Some(be)) = (held, host.block_entity(level, pos.to_array())) else { return false };
    let data = be.data(&*host).unwrap_or_default();
    let Some((color, rainbow)) = repaint(&*host, item, &data) else { return false };
    let mut data = Compound::new();
    data.insert(COLOR.into(), Tag::Int(color));
    data.insert(RAINBOW.into(), Tag::Byte(i8::from(rainbow)));
    let _ = be.merge_data(host, data);
    host.block_entity_sync(pos.to_array());
    if let Some(dim) = level.dimension().id(&*host).map(|d| d.as_str().to_owned()) {
        create::play_at_pub(host, &dim, "minecraft:item.dye.use", pos.as_dvec3() + 0.5, 0.3, 1.0);
    }
    true
}

/// `filterColor`.
fn lets_pass(host: &dyn Host, filter: Option<&mod_api::ItemStack>, color: i32, rainbow: bool) -> bool {
    let Some(item) = filter else { return true };
    if filters::in_tag(host, item, RAINBOW_TAG) != rainbow {
        return false;
    }
    rainbow || paint(host, item, false).0 == Some(color)
}

/// Where a sensor looks.
fn eye(s: &State<'_>) -> Direction {
    match s.get("target") {
        Some("ceiling") => Direction::Up,
        Some("floor") => Direction::Down,
        _ => s.facing().unwrap_or(Direction::North),
    }
}

/// What reaches a sensor: collected, and what the tick before collected.
#[derive(Clone, Copy)]
struct Light {
    power: i32,
    distance: f64,
    next: i32,
    closest: f64,
}

impl Default for Light {
    fn default() -> Self {
        Light { power: 0, distance: f64::MAX, next: 0, closest: f64::MAX }
    }
}

static LIGHT: LazyLock<Mutex<HashMap<Cell, Light>>> = LazyLock::new(Default::default);

fn light<R>(f: impl FnOnce(&mut HashMap<Cell, Light>) -> R) -> R {
    f(&mut LIGHT.lock().unwrap_or_else(|e| e.into_inner()))
}

pub(super) fn clear_server() {
    light(HashMap::clear);
}

pub(super) fn tick(t: &mut Ticked<'_>) {
    let s = State::new(t.state);
    let best = t.level.best_neighbor_signal(&*t.host, t.pos.to_array()).unwrap_or(0).clamp(0, 15);
    t.put(POWER, Tag::Int(best), true);
    if s.is("powered") != (best > 0) {
        set_state(t.host, t.level, t.pos, &s.with("powered", if best > 0 { "true" } else { "false" }), BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS);
    }
    if s.is("powered") != (best > 0) && best > 0 {
        awards::nearby(t.host, t.level, t.pos, "big_beam", 10.0);
    }
    let power = power(&s, best);
    if power == 0 {
        return;
    }
    let dir = vec(s.facing().unwrap_or(Direction::North));
    let Some(got) = probe(t.dim, t.pos, Want::Beam(dir, length(t.data))) else { return };
    let Some(hit) = got.hit.filter(|h| got.entity.is_none_or(|e| e >= h.distance)) else { return };
    let cell = IVec3::from_array(hit.block);
    let Some(there) = state_at(&*t.host, t.level, cell).filter(|b| kinetics::block_of(b) == SENSOR) else { return };
    if vec(eye(&State::new(&there))).to_array() != hit.face {
        return;
    }
    let filter = t.host.block_entity(t.level, hit.block).and_then(|b| b.data(&*t.host)).and_then(|d| filters::item(&*t.host, &d));
    if !lets_pass(&*t.host, filter.as_ref(), int(t.data, COLOR, PURPLE), flag(t.data, RAINBOW)) {
        return;
    }
    light(|m| {
        let l = m.entry((t.dim.to_owned(), cell)).or_default();
        l.power = l.power.max(power);
        l.distance = l.distance.min(hit.distance);
    });
}

/// The sensor's tick: on or off at once, other strengths at most every three ticks.
fn follow(current: i32, next: i32, cooldown: i32) -> (i32, i32) {
    let (mut now, mut wait) = (current, cooldown);
    if current != next {
        if (current == 0) == (next == 0) {
            now = next;
        } else if wait <= 0 {
            (now, wait) = (next, 3);
        }
    }
    (now, (wait - 1).max(0))
}

pub(super) fn sense(t: &mut Ticked<'_>) {
    let next = light(|m| m.get(&(t.dim.to_owned(), t.pos)).map_or(0, |l| l.next));
    let (current, wait) = follow(int(t.data, CURRENT, 0), next, int(t.data, COOLDOWN, 0).clamp(0, 3));
    t.put(CURRENT, Tag::Int(current), false);
    t.put(COOLDOWN, Tag::Int(wait), false);
    light(|m| {
        let l = m.entry((t.dim.to_owned(), t.pos)).or_default();
        *l = Light { next: l.power, closest: l.distance, ..Light::default() };
    });
    let state = State::new(t.state).with("powered", if current > 0 { "true" } else { "false" });
    let flipped = state != t.state;
    if flipped {
        set_state(t.host, t.level, t.pos, &state, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS);
        if current > 0 {
            awards::nearby(t.host, t.level, t.pos, "my_eye", 10.0);
        }
    }
    if give(t.dim, t.pos, [current.clamp(0, 15); 6]) || flipped {
        t.update(&state, &[t.pos]);
    }
}

// ───────────────────────── client ─────────────────────────

/// `LaserPointerRenderer.getColors`: the rainbow goes round in five seconds, from the beam's own hue.
fn shown_color(color: i32, rainbow: bool, ticks: f32) -> u32 {
    let color = color as u32 & 0xFF_FFFF;
    if !rainbow {
        return color;
    }
    let c = [16, 8, 0].map(|s| (color >> s & 255) as f32);
    let cone = |k: [f32; 3]| f64::from((k[0] * c[0] + k[1] * c[1] + k[2] * c[2]) / 255.0).cbrt();
    let l = cone([0.412_221_46, 0.536_332_55, 0.051_445_995]);
    let m = cone([0.211_903_5, 0.680_699_5, 0.107_396_96]);
    let s = cone([0.088_302_46, 0.281_718_85, 0.629_978_7]);
    let a = 1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s;
    let b = 0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s;
    // `LabToLCh` takes the two the other way round.
    let hue = f64::from(ticks) * std::f64::consts::TAU / 100.0 + a.atan2(b);
    let (a, b) = (0.3 * hue.cos() as f32, 0.3 * hue.sin() as f32);
    let cube = |v: f32| v * v * v;
    let l = cube(0.8 + 0.396_337_78 * a + 0.215_803_76 * b);
    let m = cube(0.8 - 0.105_561_346 * a - 0.063_854_17 * b);
    let s = cube(0.8 - 0.089_484_18 * a - 1.291_485_5 * b);
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
    byte(4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s) << 16
        | byte(-1.268_438 * l + 2.609_757_4 * m - 0.341_319_38 * s) << 8
        | byte(-0.004_196_086_4 * l - 0.703_418_6 * m + 1.707_614_7 * s)
}

/// `LaserPointerRenderer`: the lens, and what the beam is drawn from.
pub(super) fn draw(host: &dyn ClientHost, draw: &mut dyn mod_api::BlockEntityDrawContext, pos: IVec3, s: &State<'_>, data: &Compound) {
    let power = power(s, int(data, POWER, 0));
    let facing = s.facing().unwrap_or(Direction::North);
    let time = host.local_player().and_then(|p| p.entity().level(host)).and_then(|l| l.game_time(host)).unwrap_or(0).rem_euclid(100);
    let rgb = shown_color(int(data, COLOR, PURPLE), flag(data, RAINBOW), time as f32 + draw.partial());
    let lit = power != 0;
    draw.push();
    turn(draw, DVec3::Y, horizontal_angle(facing));
    turn(draw, DVec3::X, match facing {
        Direction::Up => -90.0,
        Direction::Down => 90.0,
        _ => 0.0,
    });
    if lit && rgb != 0 {
        crate::api::draw::flat(draw, LENS_ON, 0xFF00_0000 | rgb);
    } else {
        crate::api::draw::tinted(draw, LENS_OFF, 0xFF00_0000 | rgb);
    }
    draw.pop();
    if lit && rgb != 0 {
        optical::beam(draw, pos, vec(facing), length(data), rgb, power as f32 / 60.0);
    }
}

pub(super) fn bounds(s: &State<'_>, data: &Compound, out: &mut [f32; 6]) {
    let d = vec(s.facing().unwrap_or(Direction::North)).as_vec3() * length(data) as f32;
    for i in 0..3 {
        out[i] = out[i].min(d[i]);
        out[i + 3] = out[i + 3].max(1.0 + d[i]);
    }
}

pub(super) fn takes(held: &str) -> bool {
    nameplate::dye(held).is_some() || matches!(held, "minecraft:amethyst_shard" | "minecraft:nether_star")
}

pub(super) fn register() {
    use crate::api::display;
    for m in [LENS_ON, LENS_OFF] {
        crate::api::draw::load_model(m);
    }
    Slot {
        places: optical::places,
        accepts: |host, item| paint(host, item, false) != (None, false),
    }
    .register(SENSOR);
    Amount {
        key: VALUE,
        side_key: None,
        title: "simulated.laser_pointer.max_length",
        row: "simulated.unit.length_blocks",
        above: None,
        format: "%s",
        min: 1,
        max: values::Limit::Set(crate::cfg::SIM_LASER_POINTER_RANGE),
        step: 1,
        default: i32::MAX,
        clipboard: "Settings",
        slot: |s, face, _| {
            let f = IVec3::from_array(face);
            (f == -vec(s.facing()?)).then(|| (face, (DVec3::splat(0.5) + f.as_dvec3() * (7.5 / 16.0)).to_array()))
        },
    }
    .register(POINTER);
    crate::api::clipboard::settings(POINTER, "LaserPointer", &[COLOR, RAINBOW]);
    crate::api::wrench::on_use(POINTER, |host, u| {
        let Some(facing) = u.state.facing() else { return false };
        if axis_of(u.face) != axis_of(facing) {
            return false;
        }
        let new = u.state.with("inverted", if u.state.is("inverted") { "false" } else { "true" });
        set_state(host, u.level, IVec3::from_array(u.pos), &new, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS);
        true
    });
    display::choice(
        SENSOR,
        "simulated.display_source.laser_sensor.data",
        "LaserSensorSelection",
        &["simulated.display_source.laser_sensor.laser_distance"],
        |host, level, pos, _| {
            let dim = level.dimension().id(&*host)?.as_str().to_owned();
            let d = light(|m| m.get(&(dim, IVec3::from_array(pos))).map(|l| l.closest)).filter(|d| *d < f64::MAX);
            Some(d.map_or(String::new(), |d| format!("{} block{}", sensors::number(d), if d == 1.0 { "" } else { "s" })))
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sensor_steps_at_its_own_pace() {
        // Between two strengths at once, on and off with a pause of three ticks.
        assert_eq!(follow(5, 9, 2), (9, 1));
        assert_eq!(follow(0, 9, 0), (9, 2));
        assert_eq!(follow(9, 0, 2), (9, 1));
        assert_eq!(follow(9, 0, 0), (0, 2));
        assert_eq!(follow(4, 4, 0), (4, 0));
    }

    #[test]
    fn rainbow_goes_round() {
        assert_eq!(shown_color(PURPLE, false, 30.0), PURPLE as u32);
        assert_eq!(shown_color(PURPLE, true, 0.0), shown_color(PURPLE, true, 100.0));
        assert_ne!(shown_color(PURPLE, true, 0.0), shown_color(PURPLE, true, 50.0));
    }
}
