//! `NameplateBlock`: plates of one colour in a row are one sign with one line.
//!
//! The leftmost plate (seen from the front) is the controller: it has `Width`, the others a copy of its
//! text. On a contraption it says the contraption's name (`names`), unless it is waxed.

use super::*;
use mod_api::{Text, text::TextStyle};

pub(super) const NAME: &str = "Name";
pub(super) const COLOR: &str = "TextColor";
const GLOW: &str = "Glow";
const WAXED: &str = "Waxed";
const WIDTH: &str = "Width";
const BLACK: i32 = 15;

/// `DyeColor.getTextColor`, by id.
const TEXT: [u32; 16] = [
    0xFF_FFFF, 0xFF_681F, 0xFF_00FF, 0x9A_C0CD, 0xFF_FF00, 0xBF_FF00, 0xFF_69B4, 0x80_8080, 0xD3_D3D3, 0x00_FFFF, 0xA0_20F0, 0x00_00FF, 0x8B_4513, 0x00_FF00, 0xFF_0000, 0x00_0000,
];

pub(crate) fn is_plate(block: &str) -> bool {
    block.starts_with("simulated:") && block.ends_with("_nameplate")
}

pub(super) fn blocks() -> Vec<String> {
    handles::COLORS.iter().map(|c| format!("simulated:{c}_nameplate")).collect()
}

fn flag(data: &Compound, key: &str) -> bool {
    matches!(data.get(&key.into()), Some(Tag::Byte(v)) if *v != 0)
}

pub(super) fn text(data: &Compound) -> String {
    match data.get(&NAME.into()) {
        Some(Tag::String(s)) => s.to_string_lossy(),
        _ => String::new(),
    }
}

/// `getDarkColor`.
pub(super) fn dark(data: &Compound) -> u32 {
    let c = TEXT[int(data, COLOR, BLACK).clamp(0, 15) as usize];
    if c == 0 && flag(data, GLOW) {
        return 0xF0_EBCC;
    }
    let part = |shift: u32| (f64::from(c >> shift & 255) * 0.4) as u32;
    part(16) << 16 | part(8) << 8 | part(0)
}

/// `DyeItem.getDyeColor().getTextColor()`.
pub(super) fn dye(item: &str) -> Option<u32> {
    let color = item.strip_prefix("minecraft:")?.strip_suffix("_dye")?;
    handles::COLORS.iter().position(|c| *c == color).map(|i| TEXT[i])
}

/// Towards the controller: clockwise of the front, seen from above.
fn left(s: &State<'_>) -> IVec3 {
    crate::hose::clockwise(vec(s.facing().unwrap_or(Direction::North)))
}

fn joins(a: &State<'_>, b: &str) -> bool {
    kinetics::block_of(b) == a.id() && State::new(b).facing() == a.facing()
}

/// The controller of the plate at `pos` and the width of its row.
pub(super) fn row(at: impl Fn(IVec3) -> Option<String>, pos: IVec3, s: &State<'_>) -> (IVec3, i32) {
    let step = left(s);
    let run = |from: IVec3, by: IVec3| (1..256).take_while(|i| at(from + by * *i).is_some_and(|b| joins(s, &b))).count() as i32;
    let first = pos + step * run(pos, step);
    (first, 1 + run(first, -step))
}

fn air(s: Option<String>) -> bool {
    s.is_some_and(|b| matches!(kinetics::block_of(&b), "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air"))
}

/// Text, colour and glow of a row.
fn copy(from: &Compound) -> Compound {
    let mut out = Compound::new();
    out.insert(NAME.into(), Tag::String(text(from).as_str().into()));
    out.insert(COLOR.into(), Tag::Int(int(from, COLOR, BLACK)));
    out.insert(GLOW.into(), Tag::Byte(i8::from(flag(from, GLOW))));
    out
}

pub(super) fn tick(t: &mut Ticked<'_>) {
    let s = State::new(t.state);
    let (first, width) = {
        let (host, level) = (&*t.host, t.level);
        row(|p| state_at(host, level, p), t.pos, &s)
    };
    // `hasSupport`: one plate of the row with something behind it holds them all.
    let back = vec(s.facing().unwrap_or(Direction::North));
    if (0..width).all(|i| air(state_at(&*t.host, t.level, first - left(&s) * i - back))) {
        let _ = t.level.destroy_block(t.host, t.pos.to_array(), true, None, false);
        return;
    }
    let position = match (first != t.pos, t.pos != first - left(&s) * (width - 1)) {
        (true, true) => "middle",
        (true, false) => "right",
        (false, true) => "left",
        _ => "single",
    };
    if s.get("position") != Some(position) {
        set_state(t.host, t.level, t.pos, &s.with("position", position), BlockUpdateFlags::CLIENTS);
    }
    let led = t.data.get(&WIDTH.into()).is_some();
    if first == t.pos {
        t.put(WIDTH, Tag::Int(width), true);
        return;
    }
    let Some(be) = t.host.block_entity(t.level, first.to_array()) else { return };
    if led {
        // `moveController`: it led until a plate came to its left, and takes its text along.
        t.data.remove(&WIDTH.into());
        t.data.remove(&WAXED.into());
        (t.changed, t.sync) = (true, true);
        let _ = be.merge_data(t.host, copy(t.data));
        t.host.block_entity_sync(first.to_array());
    } else if let Some(d) = be.data(&*t.host) {
        for (k, v) in &copy(&d) {
            t.put(&k.to_string_lossy(), v.clone(), true);
        }
    }
}

/// The controller's cell of a plate, if it can be written on.
pub(crate) fn target(host: &dyn Host, level: LevelRef, pos: IVec3) -> Option<IVec3> {
    let s = state_at(host, level, pos).filter(|s| is_plate(kinetics::block_of(s)))?;
    let (first, _) = row(|p| state_at(host, level, p), pos, &State::new(&s));
    let waxed = host.block_entity(level, first.to_array())?.data(host).is_some_and(|d| flag(&d, WAXED));
    (!waxed).then_some(first)
}

fn write(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, data: Compound) {
    if let Some(be) = host.block_entity(level, pos.to_array()) {
        let _ = be.merge_data(host, data);
        host.block_entity_sync(pos.to_array());
    }
}

/// `NameplateChangeNamePacket`.
pub(super) fn rename(host: &mut dyn ServerHost, level: LevelRef, player: mod_api::PlayerRef, pos: IVec3, name: &str) {
    let Some(first) = target(&*host, level, pos) else { return };
    let name: String = name.chars().filter(|c| !c.is_control() && *c != '§').take(128).collect();
    if crate::plot::in_area(first.x, first.z) && said(&*host, level, first) != name {
        awards::stat(host, player, "simulated_contraptions_named");
        awards::award(host, player, "i_declare_thee");
    }
    say(host, level, first, &name);
}

pub(super) fn said(host: &dyn Host, level: LevelRef, pos: IVec3) -> String {
    host.block_entity(level, pos.to_array()).and_then(|b| b.data(host)).map(|d| text(&d)).unwrap_or_default()
}

pub(super) fn say(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, name: &str) {
    let mut data = Compound::new();
    data.insert(NAME.into(), Tag::String(name.into()));
    write(host, level, pos, data);
}

/// `SignApplicator`s: what the item does to the text, and its sound; none if it does nothing.
fn apply(held: &str, d: &Compound) -> Option<(Compound, &'static str)> {
    let mut out = Compound::new();
    let written = !text(d).is_empty();
    let sound = match held {
        "minecraft:glow_ink_sac" if written && !flag(d, GLOW) => {
            out.insert(GLOW.into(), Tag::Byte(1));
            "minecraft:item.glow_ink_sac.use"
        }
        "minecraft:ink_sac" if written && flag(d, GLOW) => {
            out.insert(GLOW.into(), Tag::Byte(0));
            "minecraft:item.ink_sac.use"
        }
        "minecraft:honeycomb" => {
            out.insert(WAXED.into(), Tag::Byte(1));
            "minecraft:item.honeycomb.wax_on"
        }
        _ => {
            let color = held.strip_prefix("minecraft:")?.strip_suffix("_dye")?;
            let id = handles::COLORS.iter().position(|c| *c == color)? as i32;
            if !written || id == int(d, COLOR, BLACK) {
                return None;
            }
            out.insert(COLOR.into(), Tag::Int(id));
            "minecraft:item.dye.use"
        }
    };
    Some((out, sound))
}

fn applicator(held: &str) -> bool {
    matches!(held, "minecraft:glow_ink_sac" | "minecraft:ink_sac" | "minecraft:honeycomb") || held.starts_with("minecraft:") && held.ends_with("_dye")
}

/// `PlacementHelper`: the next plate goes to the free side nearer to where the row was clicked.
fn extend(host: &dyn Host, level: LevelRef, pos: IVec3, s: &State<'_>, at: DVec3) -> Option<IVec3> {
    beside(pos, s, at, |p| state_at(host, level, p).is_some_and(|b| crate::api::replaceable(kinetics::block_of(&b))))
}

/// `PlacementHelper.getOffset`: where the next plate goes.
pub(crate) fn beside(pos: IVec3, s: &State<'_>, at: DVec3, free: impl Fn(IVec3) -> bool) -> Option<IVec3> {
    let side = left(s);
    let first = if (at - (pos.as_dvec3() + 0.5)).dot(side.as_dvec3()) >= 0.0 { side } else { -side };
    [first, -first].into_iter().map(|d| pos + d).find(|p| free(*p))
}

pub(super) fn click(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, s: &str, held: &str, click: &mod_api::BlockClick<'_>) -> bool {
    if held == kinetics::block_of(s) {
        let Some(player) = host.player(click.player) else { return false };
        if player.may_build(&*host) != Some(true) {
            return false;
        }
        if let Some(to) = extend(&*host, level, pos, &State::new(s), DVec3::from_array(click.hit.point)) {
            if set_state(host, level, to, &State::new(s).with("position", "single"), BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS) {
                if player.is_creative(&*host) != Some(true) && let Some(stack) = click.stack {
                    let _ = mod_api::LivingRef::new(player.entity()).set_hand_item(host, click.hand, stack.clone().shrink(1));
                }
                let _ = level.play_sound(host, "minecraft:block.wood.place", (to.as_dvec3() + 0.5).to_array(), mod_api::SoundSource::Blocks, 1.0, 0.8);
            }
            return true;
        }
    }
    if applicator(held) && let Some(first) = target(&*host, level, pos) {
        let data = host.block_entity(level, first.to_array()).and_then(|b| b.data(&*host)).unwrap_or_default();
        if let Some((change, sound)) = apply(held, &data) {
            write(host, level, first, change);
            crate::sounds::play(host, level, sound, (pos.as_dvec3() + 0.5).to_array(), mod_api::SoundSource::Blocks, 1.0, 1.0);
        }
    }
    true
}

/// What the client does at a click: opens the window, unless the item does something of its own.
pub(super) fn client_click(host: &mut dyn ClientHost, pos: IVec3, s: &str, held: &str) {
    let Some(level) = host.local_player().and_then(|p| p.entity().level(&*host)) else { return };
    if applicator(held) || held == kinetics::block_of(s) && extend(&*host, level, pos, &State::new(s), pos.as_dvec3()).is_some() {
        return;
    }
    match target(&*host, level, pos) {
        Some(first) => ui::open(first),
        None => {
            let _ = host.play_local_sound(&mod_api::SoundPlay::ui("minecraft:block.sign.waxed_interact_fail"), 0);
        }
    }
}

/// `NameplateRenderer`.
pub(super) fn draw(host: &dyn ClientHost, draw: &mut dyn mod_api::BlockEntityDrawContext, pos: IVec3, s: &State<'_>, data: &Compound) {
    let name = text(data);
    if name.is_empty() || !matches!(s.get("position"), Some("left" | "single")) {
        return;
    }
    let glow = flag(data, GLOW);
    let tall = if glow { 5.0f32 } else { 6.0 };
    let space = ((int(data, WIDTH, 1).max(1) * 16 - 6) * 7) as f32 / tall + 1.0;
    let space = space.trunc();
    // `plainSubstrByWidth`.
    let mut line = name;
    let measure = |draw: &dyn mod_api::BlockEntityDrawContext, l: &str| draw.text_width(&plain(l)).unwrap_or(0.0);
    while !line.is_empty() && measure(draw, &line) > space {
        line.pop();
    }
    let width = measure(draw, &line);
    let color = TEXT[int(data, COLOR, BLACK).clamp(0, 15) as usize];
    let near = || host.local_player().and_then(|p| p.entity().eye_position(host)).is_some_and(|e| DVec3::from_array(e).distance_squared(seen_pose(pos).0) < 256.0);
    let ringed = glow && (color == 0 || near());
    draw.push();
    turn(draw, DVec3::Y, 180.0 - y_rot(s.facing().unwrap_or(Direction::North)));
    draw.translate([1.0 - 0.1875, 1.0 - (16.0 - tall) / 32.0, 1.0 - 0.253_125]);
    let k = tall / 16.0 / 7.0;
    draw.scale([k; 3]);
    draw.rotate_about([0.0, 0.0, 1.0], 180.0, [0.0; 3]);
    let x = (space - 1.0) / 2.0 - width / 2.0;
    let _ = draw.text(&plain(&line), [x, 0.0], if glow { color } else { dark(data) }, glow, ringed.then(|| dark(data)));
    draw.pop();
}

fn plain(l: &str) -> Text {
    Text::literal(l.to_owned()).with_style(TextStyle::default())
}

pub(super) fn bounds(s: &State<'_>, data: &Compound, out: &mut [f32; 6]) {
    let far = -left(s).as_vec3() * (int(data, WIDTH, 1).clamp(1, 256) - 1) as f32;
    for i in 0..3 {
        out[i] = out[i].min(far[i]);
        out[i + 3] = out[i + 3].max(1.0 + far[i]);
    }
}

/// The client keeps what it had for a key that is not sent.
pub(super) fn sent(out: &mut Compound) {
    for (k, none) in [(WIDTH, Tag::Int(1)), (WAXED, Tag::Byte(0)), (GLOW, Tag::Byte(0))] {
        if out.get(&k.into()).is_none() {
            out.insert(k.into(), none);
        }
    }
}

pub(super) const KEYS: &[&str] = &[NAME, COLOR, GLOW, WAXED, WIDTH];

pub(super) fn register() {
    crate::api::bodies::on_tick(names::bodies_tick);
    for b in blocks() {
        crate::api::clipboard::settings(&b, NAME, &[NAME, COLOR]);
        crate::api::display::target(
            &b,
            1,
            1,
            |host, level, pos| target(host, level, IVec3::from_array(pos)).map(|_| "simulated.nameplate.target.unwaxed"),
            |host, level, pos, _, lines| {
                let pos = IVec3::from_array(pos);
                let Some(s) = state_at(&*host, level, pos) else { return };
                let (first, _) = row(|p| state_at(&*host, level, p), pos, &State::new(&s));
                let mut data = Compound::new();
                data.insert(NAME.into(), Tag::String(lines.first().map_or("", |l| l.as_str()).into()));
                write(host, level, first, data);
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn row_starts_at_the_left() {
        // Facing north its left hand, seen from the front, is east.
        let s = "simulated:red_nameplate[facing=north,position=single]";
        let at = |p: IVec3| Some(if (0..3).contains(&p.x) { s.to_owned() } else { "minecraft:air".to_owned() });
        for x in 0..3 {
            assert_eq!(row(at, IVec3::new(x, 0, 0), &State::new(s)), (IVec3::new(2, 0, 0), 3));
        }
        let other = |p: IVec3| (p.x != 1).then(|| s.to_owned());
        assert_eq!(row(other, IVec3::ZERO, &State::new(s)).0, IVec3::ZERO);
    }

    #[test]
    fn dyes_need_a_text() {
        let mut d = Compound::new();
        assert!(apply("minecraft:red_dye", &d).is_none());
        d.insert(NAME.into(), Tag::String("Rust".into()));
        assert_eq!(int(&apply("minecraft:red_dye", &d).unwrap().0, COLOR, 0), 14);
        assert!(apply("minecraft:black_dye", &d).is_none() && apply("minecraft:ink_sac", &d).is_none());
        d.insert(COLOR.into(), Tag::Int(0));
        assert_eq!(dark(&d), 0x66_6666);
    }
}
