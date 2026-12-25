//! Никси-трубки Create (`create:nixie_tube` и 15 крашеных). Порт (Create, MIT):
//! `DoubleFaceAttachedBlock` (установка: пол, стена, стена наоборот, потолок), `NixieTubeBlock`
//! (бирка и краситель на ряд трубок, пустая рука снимает текст, сигнал редстоуна, обход ряда
//! `walkNixies`, `withColor`, `areNixieBlocksEqual`), `NixieTubeBlockEntity` (сила сигнала,
//! свой текст по две буквы на трубку), `NixieTubeRenderer` (буквы с мерцанием и тенью),
//! `DyeHelper` (цвета красителей), `AllShapes.NIXIE_TUBE*` (формы — в
//! `data/create/horizon/block/*nixie_tube.json`).

use super::*;
use crate::{kinetics, plotsrv, transport};
use mod_api::{BlockEntityPart, BlockEntitySubmitEvent, BlockEntityTickEvent, BlockEntityTickReply, BlockEntityTicksEvent, BlockPart, Compound, InteractionResult, ItemStack, Tag, Text};

/// Цвета в порядке `DyeColor`: (цвет, яркий, тёмный) — `DyeHelper`.
pub(crate) const DYES: [(&str, u32, u32); 16] = [
    ("white", 0xEDEAE5, 0xBBB6B0),
    ("orange", 0xEE9246, 0xD94927),
    ("magenta", 0xF062B0, 0xC04488),
    ("light_blue", 0x69CED2, 0x508AA5),
    ("yellow", 0xE6D756, 0xE9AC29),
    ("lime", 0xA3DF55, 0x4FB16F),
    ("pink", 0xD5A8CB, 0xB86B95),
    ("gray", 0x5D666F, 0x313538),
    ("light_gray", 0x95969B, 0x707070),
    ("cyan", 0x3EABB4, 0x3C7872),
    ("purple", 0x9F54AE, 0x63366C),
    ("blue", 0x5391E1, 0x504B90),
    ("brown", 0xAC855C, 0x68533E),
    ("green", 0x208A46, 0x1D6045),
    ("red", 0xB13937, 0x632737),
    ("black", 0x45403B, 0x21201F),
];

/// Блок трубки цвета `c` (оранжевая — `create:nixie_tube`).
fn block_of_color(c: &str) -> String {
    if c == "orange" { "create:nixie_tube".into() } else { format!("create:{c}_nixie_tube") }
}

/// Цвет трубки или None — не трубка.
fn color_of(block: &str) -> Option<usize> {
    if block == "create:nixie_tube" {
        return Some(1);
    }
    let c = block.strip_prefix("create:")?.strip_suffix("_nixie_tube")?;
    DYES.iter().position(|d| d.0 == c && c != "orange")
}

pub(crate) fn is_nixie(block: &str) -> bool {
    color_of(block).is_some()
}

pub(crate) fn blocks() -> Vec<String> {
    DYES.iter().map(|d| block_of_color(d.0)).collect()
}

fn dir_named(n: &str) -> IVec3 {
    match n {
        "north" => IVec3::NEG_Z,
        "south" => IVec3::Z,
        "west" => IVec3::NEG_X,
        "east" => IVec3::X,
        "up" => IVec3::Y,
        _ => IVec3::NEG_Y,
    }
}

fn facing(state: &str) -> IVec3 {
    dir_named(kinetics::prop(state, "facing").unwrap_or("north"))
}

fn face(state: &str) -> &str {
    kinetics::prop(state, "double_face").unwrap_or("floor")
}

/// `getLeftNixieDirection`.
fn left(state: &str) -> IVec3 {
    match face(state) {
        "wall" => IVec3::Y,
        "wall_reversed" => IVec3::NEG_Y,
        _ => -facing(state),
    }
}

/// `areNixieBlocksEqual`: обе трубки, одинаково стоят (цвет не важен).
fn same_row(a: &str, b: &str) -> bool {
    is_nixie(kinetics::block_of(a)) && is_nixie(kinetics::block_of(b)) && ["double_face", "facing", "waterlogged"].iter().all(|p| kinetics::prop(a, p) == kinetics::prop(b, p))
}

/// `walkNixies`: ряд трубок от левой к правой, (клетка, номер в ряду).
fn walk(host: &dyn Host, level: LevelRef, start: IVec3) -> Vec<(IVec3, usize)> {
    let state = transport::state_at(host, level, start);
    if !is_nixie(kinetics::block_of(&state)) {
        return Vec::new();
    }
    let l = left(&state);
    let mut cur = start;
    for _ in 0..256 {
        if !same_row(&transport::state_at(host, level, cur + l), &state) {
            break;
        }
        cur += l;
    }
    let mut out = Vec::new();
    for i in 0..256 {
        out.push((cur, i));
        if !same_row(&transport::state_at(host, level, cur - l), &state) {
            break;
        }
        cur -= l;
    }
    out
}

/// Число трубок в ряду (`DisplayTargetStats` трубки: 2 × это).
pub(crate) fn row_len(host: &dyn Host, level: LevelRef, pos: IVec3) -> usize {
    walk(host, level, pos).len().max(1)
}

/// `NixieTubeBlockEntity.getFullText`: свой текст или сила сигнала.
pub(crate) fn full_text(host: &dyn Host, level: LevelRef, pos: IVec3) -> String {
    match tube_at(host, level, pos) {
        Some(Tube { text: Some((t, _)), .. }) => t,
        Some(t) => t.strength.to_string(),
        None => String::new(),
    }
}

/// `NixieTubeDisplayTarget.acceptLine`: `displayCustomText` на каждую трубку ряда.
pub(crate) fn display_row_text(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, text: &str) {
    for (p, i) in walk(&*host, level, pos) {
        let mut t = tube_at(&*host, level, p).unwrap_or_default();
        if t.text.as_ref().is_some_and(|(s, _)| s == text) {
            continue;
        }
        t.text = Some((text.to_owned(), i));
        save(host, level, p, &t);
        notify(&*host, level, p);
    }
}

/// `DisplayLinkBlock.notifyGatherers`.
fn notify(host: &dyn Host, level: LevelRef, pos: IVec3) {
    if let Some(dim) = level.dimension().id(host) {
        crate::displaylink::notify_gatherers(host, &dim, level, pos);
    }
}

// ───────────────────────── данные ─────────────────────────

/// Данные трубки: свой текст (и номер в ряду) или сила сигнала.
#[derive(Clone, Default, PartialEq)]
struct Tube {
    text: Option<(String, usize)>,
    strength: i32,
}

impl Tube {
    fn read(c: &Compound) -> Self {
        let int = |k: &str| match c.get(&k.into()) {
            Some(Tag::Int(v)) => *v,
            _ => 0,
        };
        // Индекс −1 — текста нет (`merge_data` не удаляет ключи).
        let text = match c.get(&"CustomText".into()) {
            Some(Tag::String(s)) if int("CustomTextIndex") >= 0 => Some((s.to_string_lossy(), int("CustomTextIndex") as usize)),
            _ => None,
        };
        Tube { strength: if text.is_some() { 0 } else { int("RedstoneStrength") }, text }
    }

    fn write(&self, c: &mut Compound) {
        c.remove(&"CustomText".into());
        c.remove(&"CustomTextIndex".into());
        c.remove(&"RedstoneStrength".into());
        match &self.text {
            Some((t, i)) => {
                c.insert("CustomText".into(), Tag::String(t.as_str().into()));
                c.insert("CustomTextIndex".into(), Tag::Int(*i as i32));
            }
            None => {
                c.insert("CustomText".into(), Tag::String("".into()));
                c.insert("CustomTextIndex".into(), Tag::Int(-1));
                c.insert("RedstoneStrength".into(), Tag::Int(self.strength));
            }
        }
    }

    /// `updateDisplayedStrings`: две буквы трубки.
    fn strings(&self) -> (String, String) {
        match &self.text {
            Some((t, i)) => {
                let ch = |n: usize| t.chars().nth(n).map(String::from).unwrap_or_else(|| " ".into());
                (ch(i * 2), ch(i * 2 + 1))
            }
            None => ((if self.strength < 10 { "0" } else { "1" }).into(), (self.strength % 10).to_string()),
        }
    }
}

fn tube_at(host: &dyn Host, level: LevelRef, pos: IVec3) -> Option<Tube> {
    host.block_entity(level, pos.to_array()).and_then(|be| be.data(host)).map(|d| Tube::read(&d))
}

fn save(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, t: &Tube) {
    let Some(be) = host.block_entity(level, pos.to_array()) else { return };
    let mut c = Compound::new();
    t.write(&mut c);
    let _ = be.merge_data(host, c);
    host.block_entity_sync(pos.to_array());
}

/// Текст компонента имени (`Component.getString()` на сервере): строка, `text` и `extra`,
/// у перевода — его запасной текст или ключ.
pub(crate) fn plain(tag: &Tag) -> String {
    match tag {
        Tag::String(s) => s.to_string_lossy(),
        Tag::List(l) => l.iter().map(plain).collect(),
        Tag::Compound(c) => {
            let get = |k: &str| c.get(&k.into());
            let mut s = match (get("text"), get("translate")) {
                (Some(t), _) => plain(t),
                (None, Some(Tag::String(k))) => match get("fallback") {
                    Some(f) => plain(f),
                    None => k.to_string_lossy(),
                },
                _ => get("").map(plain).unwrap_or_default(),
            };
            if let Some(e) = get("extra") {
                s.push_str(&plain(e));
            }
            s
        }
        _ => String::new(),
    }
}

/// `DyeColor.getColor`: краситель в руке.
pub(crate) fn dye_of(item: &str) -> Option<usize> {
    let c = item.strip_prefix("minecraft:")?.strip_suffix("_dye")?;
    DYES.iter().position(|d| d.0 == c)
}

/// Предмет клика забирает трубка (`useItemOn`): бирка с именем или краситель, без Shift.
pub(crate) fn takes_click(state: &str, held: &str, sneaking: bool) -> bool {
    is_nixie(kinetics::block_of(state)) && !sneaking && (held == "minecraft:name_tag" || dye_of(held).is_some())
}

/// `withColor`.
fn with_color(state: &str, c: usize) -> String {
    let props: Vec<String> = ["double_face", "facing", "waterlogged"].iter().filter_map(|p| kinetics::prop(state, p).map(|v| format!("{p}={v}"))).collect();
    format!("{}[{}]", block_of_color(DYES[c].0), props.join(","))
}

/// `NixieTubeBlock.useItemOn`.
fn use_item(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, stack: &ItemStack, sneaking: bool) -> Option<InteractionResult> {
    if sneaking {
        return None;
    }
    let state = transport::state_at(&*host, level, pos);
    if !is_nixie(kinetics::block_of(&state)) {
        return None;
    }
    tube_at(&*host, level, pos)?;
    let id = stack.item().id(&*host).to_string();
    let name = crate::package::own(stack, "minecraft:custom_name");
    let display = id == "minecraft:name_tag" && name.is_some();
    let dye = dye_of(&id);
    if !display && dye.is_none() {
        return None;
    }
    let text = name.as_ref().map(plain).unwrap_or_default();
    for (p, i) in walk(&*host, level, pos) {
        let mut t = tube_at(&*host, level, p).unwrap_or_default();
        if let Some(c) = dye {
            // Другой блок — другая блок-сущность: данные переносятся.
            let s = transport::state_at(&*host, level, p);
            let new = with_color(&s, c);
            if new != s
                && let Some(b) = host.block_state_id(&new)
            {
                let _ = level.set_block(host, p.to_array(), b, mod_api::BlockUpdateFlags::CLIENTS | mod_api::BlockUpdateFlags::NEIGHBORS);
            }
        }
        if display {
            // `displayCustomText`: тот же текст — без изменений.
            if t.text.as_ref().is_some_and(|(s, _)| *s == text) && dye.is_none() {
                continue;
            }
            t.text = Some((text.clone(), i));
        }
        save(host, level, p, &t);
        if display {
            notify(&*host, level, p);
        }
    }
    Some(InteractionResult::Success)
}

struct Nixie;

#[mod_api::horizon_part]
impl BlockEntityPart for Nixie {
    fn block_entity_ticks(&self, _host: &dyn Host, e: &mut BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }

    /// `neighborChanged` → `updateDisplayedRedstoneValue`: пока своего текста нет, трубка
    /// показывает силу сигнала соседей.
    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut BlockEntityTickEvent<'_>) {
        *e.reply = BlockEntityTickReply::Unchanged;
        let mut t = Tube::read(&e.entity.nbt);
        if t.text.is_some() {
            return;
        }
        let dim = host.dimension().to_owned();
        let Some(level) = crate::level_of(&*host, &dim) else { return };
        let signal = level.best_neighbor_signal(&*host, e.pos).unwrap_or(0);
        let fresh = !e.entity.nbt.contains_key(&"RedstoneStrength".into());
        if signal == t.strength && !fresh {
            return;
        }
        t.strength = signal;
        t.write(&mut e.entity.nbt);
        crate::displaylink::notify_gatherers(&*host, &dim, level, IVec3::from_array(e.pos));
        *e.reply = BlockEntityTickReply::Changed;
        host.block_entity_sync(e.pos);
    }

    fn block_entity_update_tag(&self, e: &mut mod_api::BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let mut c = Compound::new();
        Tube::read(&e.entity.nbt).write(&mut c);
        Some(c)
    }

    /// `NixieTubeRenderer.renderSafe`.
    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut BlockEntitySubmitEvent<'_>) {
        let Some(level) = host.local_player().and_then(|p| p.entity().level(host)) else { return };
        let state = transport::state_at(host, level, IVec3::from_array(e.pos));
        let Some(color) = color_of(kinetics::block_of(&state)) else { return };
        let mut tube = Tube::read(&e.entity.nbt);
        // Текст передатчика может быть компонентом (JSON): `getString()` на клиенте.
        if let Some((t, _)) = tube.text.as_mut()
            && crate::displaylink::is_json(t)
        {
            *t = crate::flapdisplay::resolve_text(host, t);
        }
        let (a, b) = tube.strings();
        let draw = &mut *e.draw;
        let f = face(&state);
        let y_rot = transport::horizontal_angle(facing(&state)) - 90.0 + if f == "wall_reversed" { 180.0 } else { 0.0 };
        let x_rot = match f {
            "wall" => -90.0,
            "wall_reversed" => 90.0,
            _ => 0.0,
        };
        // Текст в Horizon виден с обеих сторон: из двух копий Create (лицевая и зеркальная
        // для обратной стороны) рисуется та, что обращена к камере, — как с отсечением граней.
        let normal = DVec3::new((y_rot as f64).to_radians().sin(), 0.0, (y_rot as f64).to_radians().cos());
        let center = IVec3::from_array(e.pos).as_dvec3() + 0.5;
        let front = match crate::ponder::show::frame() {
            Some(f) => DVec3::from_array(f.toward()).dot(normal) >= 0.0,
            None => host.camera().is_none_or(|c| (DVec3::from_array(c.position) - center).dot(normal) >= 0.0),
        };
        draw.push();
        draw.rotate_about([0.0, 1.0, 0.0], y_rot, [0.5; 3]);
        draw.rotate_about([0.0, 0.0, 1.0], x_rot, [0.5; 3]);
        draw.translate([0.5; 3]);
        let height = if f == "ceiling" { 5.0 } else { 3.0 };
        let scale = 1.0 / 20.0;
        let seed = (e.pos[0] as u32).wrapping_mul(73856093) ^ (e.pos[1] as u32).wrapping_mul(19349663) ^ (e.pos[2] as u32).wrapping_mul(83492791);
        for (i, (s, x)) in [(a, -4.0 / 16.0), (b, 4.0 / 16.0)].into_iter().enumerate() {
            draw.push();
            draw.translate([x, 0.0, 0.0]);
            draw.scale([scale, -scale, scale]);
            draw_tube(draw, &s, height, DYES[color].1, DYES[color].2, flicker(seed.wrapping_add(i as u32)), front);
            draw.pop();
        }
        draw.pop();
    }
}

/// `DyeHelper.getDyeColors`.
pub(crate) fn dye_colors(name: &str) -> (u32, u32) {
    DYES.iter().find(|d| d.0 == name).map_or((DYES[0].1, DYES[0].2), |d| (d.1, d.2))
}

/// `random.nextFloat()` на каждый кадр.
pub(crate) fn flicker(seed: u32) -> f32 {
    use std::sync::atomic::{AtomicU32, Ordering};
    static FRAME: AtomicU32 = AtomicU32::new(0x9E37_79B9);
    let mut x = FRAME.fetch_add(0x6D2B_79F5, Ordering::Relaxed) ^ seed;
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    x = x.wrapping_mul(0x297A_2D39);
    x ^= x >> 15;
    (x >> 8) as f32 / (1u32 << 24) as f32
}

/// `Color.mixColors`.
pub(crate) fn mix(a: u32, b: u32, t: f32) -> u32 {
    let ch = |s: u32| {
        let (x, y) = (((a >> s) & 0xFF) as f32, ((b >> s) & 0xFF) as f32);
        ((x + (y - x) * t) as u32).min(255) << s
    };
    ch(16) | ch(8) | ch(0)
}

/// `NixieTubeRenderer.drawTube`.
fn draw_tube(draw: &mut dyn mod_api::BlockEntityDrawContext, c: &str, height: f32, bright: u32, dark: u32, flicker: f32, front: bool) {
    // `Font.drawInBatch` без стиля: прямые обычные буквы.
    let mut style = mod_api::text::TextStyle::default();
    style.italic = Some(false);
    style.bold = Some(false);
    let text = Text::literal(c).with_style(style);
    let w = draw.text_width(&text).unwrap_or(0.0);
    let shadow = 0.5;
    let lit = mix(bright, dark, flicker / 4.0);
    let put = |draw: &mut dyn mod_api::BlockEntityDrawContext, color: u32| {
        let _ = draw.text(&text, [0.0, 0.0], color, true, None);
    };
    if front {
        draw.push();
        draw.translate([(w - shadow) / -2.0, -height, 0.0]);
        put(draw, lit);
        draw.push();
        draw.translate([shadow, shadow, -1.0 / 16.0]);
        put(draw, dark);
        draw.pop();
        draw.pop();
        return;
    }
    draw.push();
    draw.scale([-1.0, 1.0, 1.0]);
    draw.translate([(w - shadow) / -2.0, -height, 0.0]);
    put(draw, dark);
    draw.push();
    draw.translate([-shadow, shadow, -1.0 / 16.0]);
    put(draw, mix(dark, 0, 0.35));
    draw.pop();
    draw.pop();
}

/// `Direction.fromYRot`.
pub(crate) fn horizontal_of(yaw: f32) -> IVec3 {
    match ((yaw / 90.0 + 0.5).floor() as i32).rem_euclid(4) {
        0 => IVec3::Z,
        1 => IVec3::NEG_X,
        2 => IVec3::NEG_Z,
        _ => IVec3::X,
    }
}

pub(crate) fn name_of(d: IVec3) -> &'static str {
    match (d.x, d.y, d.z) {
        (0, 0, -1) => "north",
        (0, 0, 1) => "south",
        (-1, 0, 0) => "west",
        (1, 0, 0) => "east",
        (0, 1, 0) => "up",
        _ => "down",
    }
}

/// `Direction.getClockWise` (вокруг вертикали).
fn clockwise(d: IVec3) -> IVec3 {
    IVec3::new(-d.z, 0, d.x)
}

#[mod_api::horizon_part]
impl BlockPart for Nixie {
    /// `DoubleFaceAttachedBlock.getStateForPlacement` и поворот `NixieTubeBlock`.
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<mod_api::BlockState>> {
        let s = level.state_string(e.state)?;
        if !is_nixie(kinetics::block_of(&s)) {
            return None;
        }
        let c = e.context;
        let dir = crate::packager::nearest_looking(c.yaw, c.pitch, IVec3::ZERO, true)[0];
        let (face, mut facing) = if dir.y != 0 {
            (if dir.y > 0 { "ceiling" } else { "floor" }, horizontal_of(c.yaw))
        } else {
            let n = clockwise(dir).as_dvec3();
            let (yaw, pitch) = (c.yaw.to_radians() as f64, c.pitch.to_radians() as f64);
            let look = DVec3::new(-yaw.sin() * pitch.cos(), -pitch.sin(), yaw.cos() * pitch.cos());
            (if look.dot(n) < 0.0 { "wall_reversed" } else { "wall" }, -dir)
        };
        if face != "wall" && face != "wall_reversed" {
            facing = clockwise(facing);
        }
        let mut new = plotsrv::with_prop(&s, "double_face", face);
        new = plotsrv::with_prop(&new, "facing", name_of(facing));
        new = plotsrv::with_prop(&new, "waterlogged", if crate::fluids::placed_in_water(level, IVec3::from_array([c.pos.x, c.pos.y, c.pos.z])) { "true" } else { "false" });
        Some(level.block_state_id(&new))
    }

    fn use_item_on(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseItemOnEvent<'_>) -> Option<InteractionResult> {
        let click = e.click;
        let stack = click.stack?;
        if stack.count() == 0 {
            return None;
        }
        let level = host.player(click.player)?.entity().level(&*host)?;
        let sneaking = crate::create::sneaking(&*host, click.player_entity_id);
        use_item(host, level, IVec3::from_array(click.pos), stack, sneaking)
    }

    /// Пустая рука: свой текст снимается, трубка снова показывает сигнал.
    fn use_without_item(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        let click = e.click;
        if click.stack.is_some_and(|s| s.count() > 0) || click.hand != mod_api::Hand::Main {
            return None;
        }
        if crate::create::sneaking(&*host, click.player_entity_id) {
            return None;
        }
        let level = host.player(click.player)?.entity().level(&*host)?;
        let pos = IVec3::from_array(click.pos);
        if !is_nixie(kinetics::block_of(&transport::state_at(&*host, level, pos))) {
            return None;
        }
        let t = tube_at(&*host, level, pos)?;
        t.text.as_ref()?;
        let strength = level.best_neighbor_signal(&*host, click.pos).unwrap_or(0);
        save(host, level, pos, &Tube { text: None, strength });
        Some(InteractionResult::Success)
    }
}

pub(crate) fn register(r: &mut dyn Registrar) {
    let all = blocks();
    let refs: Vec<&str> = all.iter().map(String::as_str).collect();
    let ty = r.block_entity_type("create:nixie_tube").blocks(&refs).build();
    if let Err(e) = r.block_entity_part(&ty, Nixie) {
        eprintln!("physblock: никси-трубки не подключены: {e:?}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strings_and_colors() {
        assert_eq!(Tube { text: None, strength: 12 }.strings(), ("1".into(), "2".into()));
        assert_eq!(Tube { text: Some(("Привет".into(), 1)), strength: 0 }.strings(), ("и".into(), "в".into()));
        assert_eq!(Tube { text: Some(("abc".into(), 1)), strength: 0 }.strings(), ("c".into(), " ".into()));
        assert_eq!(color_of("create:nixie_tube"), Some(1));
        assert_eq!(color_of("create:light_blue_nixie_tube"), Some(3));
        assert_eq!(color_of("create:orange_nixie_tube"), None);
        assert_eq!(blocks().len(), 16);
        let s = "create:nixie_tube[double_face=wall,facing=east,waterlogged=false]";
        assert_eq!(with_color(s, 14), "create:red_nixie_tube[double_face=wall,facing=east,waterlogged=false]");
    }
}
