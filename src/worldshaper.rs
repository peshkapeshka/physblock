//! Creative Worldshaper, Create 6.0.10 (MIT): WorldshaperItem, ZapperItem, ZapperInteractionHandler,
//! CuboidBrush, SphereBrush, CylinderBrush, DynamicBrush, TerrainTools, PlacementPatterns, FlattenTool.
//! Configuration is stored on the actual tool. Coordinates and edits are computed server-side.
use super::*;
use mod_api::{
    BlockFace, BlockUpdateFlags, ClipBlock, ClipFluid, InteractionResult, ItemStack, LivingRef, Tag,
};
use std::collections::{HashMap, HashSet, VecDeque};

pub const ID: &str = "create:handheld_worldshaper";
pub const BRUSHES: [&str; 5] = ["cuboid", "sphere", "cylinder", "surface", "cluster"];
pub const TOOLS: [&str; 6] = ["fill", "place", "replace", "clear", "overlay", "flatten"];
pub const PATTERNS: [&str; 6] = [
    "solid",
    "checkered",
    "inversecheckered",
    "chance25",
    "chance50",
    "chance75",
];
pub const OPTS: [&str; 3] = ["merged", "attached", "inserted"];
pub const COMPONENTS: [&str; 7] = [
    "create:shaper_brush",
    "create:shaper_tool",
    "create:placement_pattern",
    "create:shaper_placement_options",
    "create:shaper_brush_params",
    "create:shaper_block_used",
    "create:shaper_block_data",
];
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Config {
    pub b: usize,
    pub t: usize,
    pub pattern: usize,
    pub placement: usize,
    pub param: [i32; 3],
}
impl Default for Config {
    fn default() -> Self {
        Self {
            b: 0,
            t: 0,
            pattern: 0,
            placement: 0,
            param: [1; 3],
        }
    }
}
impl Config {
    pub fn count(self) -> usize {
        [3, 1, 2, 1, 1][self.b]
    }
    pub fn range(self, i: usize) -> (i32, i32) {
        match (self.b, i) {
            (0, _) => (1, 32),
            (1, 0) => (0, 10),
            (2, 0) => (0, 8),
            (2, 1) => (1, 8),
            (3 | 4, 0) => (1, 10),
            (3 | 4, _) => (0, 1),
            _ => (0, 32),
        }
    }
    pub fn tools(self) -> &'static [usize] {
        match self.b {
            3 => &[4, 2, 3],
            4 => &[2, 3],
            _ => &[0, 1, 2, 3, 4, 5],
        }
    }
    pub fn normalize(&mut self) {
        self.b = self.b.min(4);
        self.pattern = self.pattern.min(5);
        self.placement = self.placement.min(2);
        if !self.tools().contains(&self.t) {
            self.t = self.tools()[0]
        }
        for i in 0..3 {
            let (a, b) = self.range(i);
            self.param[i] = self.param[i].clamp(a, b)
        }
    }
    fn validate(self) -> bool {
        let mut c = self;
        c.normalize();
        c == self
    }
    pub fn read(stack: &ItemStack) -> Self {
        let sel = |k: usize, opts: &[&str]| {
            crate::package::own(stack, COMPONENTS[k])
                .and_then(|v| {
                    if let Tag::String(s) = v {
                        opts.iter().position(|x| *x == s.to_string_lossy())
                    } else {
                        None
                    }
                })
                .unwrap_or(0)
        };
        let param = match crate::package::own(stack, COMPONENTS[4]) {
            Some(Tag::IntArray(v)) if v.len() == 3 => [v[0], v[1], v[2]],
            _ => [1; 3],
        };
        let mut c = Self {
            b: sel(0, &BRUSHES),
            t: sel(1, &TOOLS),
            pattern: sel(2, &PATTERNS),
            placement: sel(3, &OPTS),
            param,
        };
        c.normalize();
        c
    }
    pub fn send(self, hand: Hand) -> crate::createui::UiMsg {
        let mut m =
            crate::createui::UiMsg::at(crate::createui::UI_SHAPER, IVec3::from_array(self.param));
        m.a = self.b as i32;
        m.b = self.t as i32;
        m.c = self.pattern as i32;
        m.value = self.placement as i32 + if hand == Hand::Off { 3 } else { 0 };
        m
    }
}
pub fn configure(host: &mut dyn ServerHost, p: PlayerRef, m: &crate::createui::UiMsg) {
    if !(0..6).contains(&m.value) {
        return;
    }
    let hand = if m.value >= 3 { Hand::Off } else { Hand::Main };
    let c = Config {
        b: m.a as usize,
        t: m.b as usize,
        pattern: m.c as usize,
        placement: (m.value % 3) as usize,
        param: [m.x, m.y, m.z],
    };
    if !c.validate() {
        return;
    }
    let living = LivingRef::new(p.entity());
    let Some(mut s) = living
        .hand_item(host, hand)
        .filter(|s| s.item().id(host) == ID)
    else {
        return;
    };
    for (i, v) in [
        BRUSHES[c.b],
        TOOLS[c.t],
        PATTERNS[c.pattern],
        OPTS[c.placement],
    ]
    .into_iter()
    .enumerate()
    {
        crate::package::set_component(&mut s, COMPONENTS[i], Some(Tag::String(v.into())))
    }
    crate::package::set_component(
        &mut s,
        COMPONENTS[4],
        Some(Tag::IntArray(c.param.to_vec().into())),
    );
    let _ = living.set_hand_item(host, hand, Some(s));
}
pub(crate) fn dir(f: BlockFace) -> IVec3 {
    match f {
        BlockFace::Up => IVec3::Y,
        BlockFace::Down => -IVec3::Y,
        BlockFace::East => IVec3::X,
        BlockFace::West => -IVec3::X,
        BlockFace::South => IVec3::Z,
        BlockFace::North => -IVec3::Z,
        _ => IVec3::ZERO,
    }
}
fn cast(h: &dyn Host, l: LevelRef, p: PlayerRef) -> Option<mod_api::ClipHit> {
    let e = p.entity();
    let from = DVec3::from_array(e.eye_position(h)?);
    let to = from + DVec3::from_array(e.view_vector(h)?) * 128.;
    l.clip(
        h,
        from.to_array(),
        to.to_array(),
        ClipBlock::Outline,
        ClipFluid::None,
    )
    .filter(|h| !h.miss && !h.world_border)
}
pub fn selected(stack: &ItemStack) -> Option<String> {
    match crate::package::own(stack, COMPONENTS[5])? {
        Tag::String(v) => Some(v.to_string_lossy()),
        _ => None,
    }
}
pub fn select(h: &mut dyn ServerHost) -> bool {
    let Some(p) = h.players().acting_player() else {
        return false;
    };
    let living = LivingRef::new(p.entity());
    let Some(mut stack) = living
        .hand_item(h, Hand::Main)
        .filter(|s| s.item().id(h) == ID)
    else {
        return false;
    };
    if p.entity().is_shift_key_down(h) == Some(true) {
        return true;
    }
    let Some(l) = p.entity().level(h) else {
        return true;
    };
    let Some(hit) = cast(h, l, p) else {
        return true;
    };
    let Some(state) = l.block_state(h, hit.block) else {
        return true;
    };
    let Some(mut name) = h.block_state_string(state) else {
        return true;
    };
    if h.block_item(state.block()).is_none()
        || h.block_entity(l, hit.block).is_some()
        || matches!(kinetics::prop(&name, "half"), Some("lower" | "upper"))
        || ["part", "attached", "hanging"]
            .iter()
            .any(|k| kinetics::prop(&name, k).is_some())
    {
        return true;
    }
    for (k, v) in [
        ("shape", "straight"),
        ("persistent", "true"),
        ("waterlogged", "false"),
    ] {
        if kinetics::prop(&name, k).is_some()
            && (k != "shape" || kinetics::block_of(&name).ends_with("_stairs"))
        {
            name = crate::plotsrv::with_prop(&name, k, v)
        }
    }
    if selected(&stack).as_ref() == Some(&name) {
        return true;
    }
    crate::package::set_component(
        &mut stack,
        COMPONENTS[5],
        Some(Tag::String(name.as_str().into())),
    );
    crate::package::set_component(&mut stack, COMPONENTS[6], None);
    let _ = living.set_hand_item(h, Hand::Main, Some(stack));
    let at = p.entity().position(h).unwrap_or(hit.location);
    crate::sounds::play(h, l, "create:confirm", at, mod_api::SoundSource::Players, 1., 1.);
    true
}

fn shape(c: Config, p: IVec3, d: IVec3) -> Vec<IVec3> {
    let [a, b, k] = c.param;
    let pos = d.x + d.y + d.z > 0;
    let attached = c.placement == 1;
    let size = d.abs().dot(IVec3::new(a, b, k));
    let dist = match (c.b, c.placement) {
        (_, 0) => 0,
        (0, 1) => (size + if pos { 1 } else { 2 }) / 2,
        (0, _) => -size / 2,
        (1 | 2, _) if c.b == 1 || d.y == 0 => {
            if attached {
                a + 1
            } else {
                -a
            }
        }
        (2, 1) => (b + if pos { 2 } else { 1 }) / 2,
        (2, _) => -(b - if pos { 1 } else { 0 }) / 2,
        _ => 0,
    };
    let p = p + d * dist;
    let mut out = Vec::new();
    match c.b {
        0 => {
            for z in -((k - 1) / 2)..=k / 2 {
                for y in -((b - 1) / 2)..=b / 2 {
                    for x in -((a - 1) / 2)..=a / 2 {
                        out.push(p + IVec3::new(x, y, z))
                    }
                }
            }
        }
        1 => {
            for z in -a..=a {
                for y in -a..=a {
                    for x in -a..=a {
                        if ((x * x + y * y + z * z) as f32) < (a as f32 + 0.5).powi(2) {
                            out.push(p + IVec3::new(x, y, z))
                        }
                    }
                }
            }
        }
        2 => {
            for layer in 0..b {
                for z in -a..=a {
                    for x in -a..=a {
                        if ((x * x + z * z) as f32) < (a as f32 + 0.42).powi(2) {
                            out.push(p + IVec3::new(x, layer - b / 2, z))
                        }
                    }
                }
            }
        }
        _ => {}
    }
    out
}
fn dynamic(c: Config, base: IVec3, d: IVec3, mut valid: impl FnMut(IVec3) -> bool) -> Vec<IVec3> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let mut fringe = VecDeque::from([base]);
    seen.insert(base);
    let mut dirs = Vec::new();
    for x in -1i32..=1 {
        for y in -1i32..=1 {
            for z in -1i32..=1 {
                let v = IVec3::new(x, y, z);
                if v != IVec3::ZERO
                    && (c.param[1] == 0 || x.abs() + y.abs() + z.abs() == 1)
                    && (c.b == 4 || d.dot(v) == 0)
                {
                    dirs.push(v)
                }
            }
        }
    }
    while let Some(p) = fringe.pop_front() {
        if (p - base).length_squared() >= c.param[0] * c.param[0] || !valid(p) {
            continue;
        }
        out.push(p);
        for v in &dirs {
            let q = p + *v;
            if seen.insert(q) {
                fringe.push_back(q)
            }
        }
    }
    out
}
fn rep(h: &dyn Host, l: LevelRef, p: IVec3) -> bool {
    l.block_state(h, p.to_array())
        .and_then(|s| h.block_states().replaceable(s))
        .unwrap_or(false)
}
fn write(h: &mut dyn ServerHost, l: LevelRef, p: IVec3, state: BlockState) {
    if l.block_state(h, p.to_array()).is_some() {
        let _ = l.set_block(
            h,
            p.to_array(),
            state,
            BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS,
        );
    }
}
fn keep(pattern: usize, p: IVec3) -> bool {
    let odd = (p.x + p.y + p.z) % 2 != 0;
    match pattern {
        1 => odd,
        2 => !odd,
        3 => fx::rand() < 0.25,
        4 => fx::rand() < 0.5,
        5 => fx::rand() < 0.75,
        _ => true,
    }
}
fn positions(h: &dyn Host, l: LevelRef, c: Config, hit: &mod_api::ClipHit) -> Vec<IVec3> {
    let p = IVec3::from_array(hit.block);
    let d = dir(hit.face);
    if c.b < 3 {
        shape(c, p, d)
    } else {
        let Some(seed) = l.block_state(h, hit.block) else {
            return Vec::new();
        };
        let overlay = c.t == 4;
        let basis = if overlay { p + d } else { p };
        dynamic(c, basis, d, |q| {
            let support = if overlay { q - d } else { q };
            let Some(s) = l.block_state(h, support.to_array()) else {
                return false;
            };
            if rep(h, l, support) || (c.param[2] != 0 && s.block() != seed.block()) {
                return false;
            }
            if overlay {
                return rep(h, l, q);
            }
            h.block_states().destroy_speed(s) != Some(-1.)
                && (c.b == 4
                    || l.block_face_sturdy(
                        h,
                        (q + d).to_array(),
                        match hit.face {
                            BlockFace::Up => BlockFace::Down,
                            BlockFace::Down => BlockFace::Up,
                            BlockFace::East => BlockFace::West,
                            BlockFace::West => BlockFace::East,
                            BlockFace::South => BlockFace::North,
                            BlockFace::North => BlockFace::South,
                            _ => return false,
                        },
                        mod_api::SupportType::Full,
                    ) != Some(true))
        })
    }
}
fn apply(h: &mut dyn ServerHost, l: LevelRef, c: Config, hit: mod_api::ClipHit, paint: BlockState) {
    let d = dir(hit.face);
    let mut cells = positions(h, l, c, &hit);
    cells.retain(|p| keep(c.pattern, *p));
    if c.t == 5 {
        flatten(h, l, &cells, d);
        return;
    }
    let Some(air) = h.block_state_id("minecraft:air") else {
        return;
    };
    for q in cells {
        match c.t {
            0 if rep(h, l, q) => write(h, l, q, paint),
            1 => write(h, l, q, paint),
            2 if !rep(h, l, q) => write(h, l, q, paint),
            3 => write(h, l, q, air),
            4 if c.b >= 3 => write(h, l, q, paint),
            4 if !rep(h, l, q)
                && l.block_state(h, q.to_array()) != Some(paint)
                && rep(h, l, q + IVec3::Y) =>
            {
                write(h, l, q + IVec3::Y, paint)
            }
            _ => {}
        }
    }
}
// Gaussian smoothing in the clicked face's plane, including off-brush and solid column sentinels.
fn flatten(h: &mut dyn ServerHost, l: LevelRef, cells: &[IVec3], d: IVec3) {
    const K: [[f32; 5]; 5] = [
        [0.003765, 0.015019, 0.023792, 0.015019, 0.003765],
        [0.015019, 0.059912, 0.094907, 0.059912, 0.015019],
        [0.023792, 0.094907, 0.150342, 0.094907, 0.023792],
        [0.015019, 0.059912, 0.094907, 0.059912, 0.015019],
        [0.003765, 0.015019, 0.023792, 0.015019, 0.003765],
    ];
    let coords = |p: IVec3| {
        if d.x != 0 {
            (p.z, p.y)
        } else if d.y != 0 {
            (p.x, p.z)
        } else {
            (p.x, p.y)
        }
    };
    let sign = d.element_sum();
    let mut heights = HashMap::new();
    let mut surfaces = Vec::new();
    let (mut min, mut max) = (i32::MAX, i32::MIN);
    for &p in cells {
        let key = coords(p);
        let v = heights.entry(key).or_insert(i32::MIN);
        if rep(h, l, p) {
            continue;
        }
        let q = p + d;
        if !rep(h, l, q) {
            if *v == i32::MIN {
                *v = i32::MAX
            }
            continue;
        }
        surfaces.push(q);
        let y = q.dot(d.abs());
        if *v == i32::MIN || *v == i32::MAX || *v * sign < y * sign {
            *v = y;
            min = min.min(y);
            max = max.max(y)
        }
    }
    if surfaces.is_empty() {
        return;
    }
    for v in heights.values_mut() {
        if *v == i32::MAX {
            *v = if sign > 0 { max + 2 } else { min - 2 }
        } else if *v == i32::MIN {
            *v = if sign > 0 { min - 2 } else { max + 2 }
        }
    }
    let Some(air) = h.block_state_id("minecraft:air") else {
        return;
    };
    for mut p in surfaces {
        let (a, b) = coords(p);
        let mut y = p.dot(d);
        let avg: f32 = K
            .iter()
            .enumerate()
            .flat_map(|(i, row)| row.iter().enumerate().map(move |(j, w)| (i, j, w)))
            .map(|(i, j, w)| {
                w * (*heights
                    .get(&(a + i as i32 - 2, b + j as i32 - 2))
                    .unwrap_or(&heights[&(a, b)])) as f32
            })
            .sum();
        let dst = (avg + 0.5).floor() as i32 * sign;
        let Some(state) = l.block_state(h, p.to_array()) else {
            continue;
        };
        let name = h.block_state_string(state).unwrap_or_default();
        let liquid = matches!(
            kinetics::block_of(&name),
            "minecraft:water" | "minecraft:lava"
        );
        let fluid = if liquid {
            state
        } else if kinetics::prop(&name, "waterlogged") == Some("true") {
            h.block_state_id("minecraft:water").unwrap_or(air)
        } else {
            air
        };
        for _ in 0..1001 {
            if y == dst {
                break;
            }
            if y > dst {
                write(h, l, p - d, state);
                write(h, l, p, fluid);
                p -= d;
                y -= 1
            } else {
                if !liquid {
                    write(h, l, p + d, state)
                }
                if let Some(s) = l.block_state(h, (p - d).to_array()) {
                    write(h, l, p, s)
                }
                p += d;
                y += 1
            }
        }
    }
}
pub fn takes(id: &str, shift: bool) -> bool {
    id == ID && shift
}
struct Part;
#[mod_api::horizon_part]
impl mod_api::ItemPart for Part {
    /// `ZapperItem.appendHoverText`.
    fn tooltip(&self, host: &dyn ClientHost, e: &mut mod_api::TooltipEvent<'_>) {
        let Some(used) = selected(e.stack) else { return };
        let block = kinetics::block_of(&used);
        let name = host.translate(&crate::displaylink::block_name_key(host, block)).unwrap_or_else(|| block.to_owned());
        let name = mod_api::Text::literal(name).with_style(crate::package::color("gray"));
        let line = mod_api::Text::translate("create.terrainzapper.usingBlock", vec![name]).with_style(crate::package::color("dark_gray"));
        e.lines.push((line, 0));
    }
    fn use_item(
        &self,
        host: HostSide,
        e: &mut mod_api::UseItemEvent<'_>,
    ) -> Option<InteractionResult> {
        match host {
            HostSide::Client(h) => {
                if h.local_player()?.entity().is_shift_key_down(h) == Some(true) {
                    crate::worldshaper_ui::open(e.stack, e.hand)
                }
                crate::zapper::hold(&*h, e.hand);
                Some(InteractionResult::Success)
            }
            HostSide::Server(h) => {
                let p = h.player(e.player)?;
                let l = p.level(h)?;
                let group = h.item_cooldown_group(e.stack);
                if p.entity().is_shift_key_down(h) == Some(true) {
                    let _ = p.set_item_cooldown(h, &group, 10);
                    return Some(InteractionResult::Success);
                }
                if p.may_build(h) != Some(true) || p.is_spectator(h) == Some(true) {
                    return Some(InteractionResult::Fail);
                }
                if crate::potato::should_swap(h, p, e.hand, e.stack, ID) {
                    return Some(InteractionResult::Fail);
                }
                let c = Config::read(e.stack);
                let unconfigured = crate::package::own(e.stack, COMPONENTS[4]).is_none();
                let painted = selected(e.stack);
                if unconfigured || (c.t != 3 && c.t != 5 && painted.is_none()) {
                    let key = if unconfigured {
                        "create.terrainzapper.shiftRightClickToSet"
                    } else {
                        "create.terrainzapper.leftClickToSet"
                    };
                    let _ = p.action_bar(h, mod_api::Text::translate(key, vec![]));
                    if let Some(at) = p.entity().position(h) {
                        crate::sounds::play(h, l, "create:deny", at, mod_api::SoundSource::Players, 1., 1.);
                    }
                    return Some(InteractionResult::Fail);
                }
                let mut name = painted.unwrap_or_else(|| "minecraft:air".into());
                if kinetics::prop(&name, "age").is_some() {
                    name = crate::plotsrv::with_prop(&name, "age", "0")
                }
                if let Some(hit) = cast(h, l, p) {
                    let paint = h.block_state_id(&name)?;
                    let end = DVec3::from_array(hit.location);
                    apply(h, l, c, hit, paint);
                    crate::zapper::shot(h, l, p, e.hand, end);
                }
                let _ = p.set_item_cooldown(h, &group, 2);
                Some(InteractionResult::Success)
            }
        }
    }
    /// `onEntitySwing`: the arm does not swing.
    fn on_entity_swing(&self, _host: HostSide, _e: &mut mod_api::OnEntitySwingEvent<'_>) -> Flow {
        Flow::Cancel
    }
    /// `shouldCauseReequipAnimation`: only for another slot or another item.
    fn should_cause_reequip_animation(&self, host: &dyn ClientHost, e: &mut mod_api::ShouldCauseReequipAnimationEvent<'_>) {
        let same = e.old.is_some_and(|o| o.item().id(host) == e.stack.item().id(host));
        e.reequip = e.slot_changed || !same;
    }
    fn use_on(&self, host: HostSide, e: &mut mod_api::UseOnEvent<'_>) -> Option<InteractionResult> {
        match host {
            HostSide::Client(h) => {
                let shift = h.local_player()?.entity().is_shift_key_down(h) == Some(true);
                if !takes(ID, shift) {
                    return None;
                }
                crate::worldshaper_ui::open(e.stack, e.hand);
                Some(InteractionResult::Success)
            }
            HostSide::Server(h) => {
                let p = h.player(e.player)?;
                takes(ID, p.entity().is_shift_key_down(h) == Some(true))
                    .then_some(InteractionResult::Success)
            }
        }
    }
}
pub fn register(r: &mut dyn mod_api::Registrar) {
    let key = r.item_key(ID);
    r.item_part(key, Part);
    crate::zapper::register(r);
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cuboid_attachment_on_both_faces() {
        let c = Config {
            param: [4, 2, 3],
            placement: 1,
            ..Config::default()
        };
        for d in [IVec3::X, -IVec3::X, IVec3::Y, -IVec3::Y] {
            let cells = shape(c, IVec3::ZERO, d);
            assert_eq!(cells.len(), 24);
            assert_eq!(cells.iter().map(|q| q.dot(d)).min(), Some(1))
        }
    }
    #[test]
    fn shaped_brushes_and_patterns() {
        let mut c = Config {
            b: 1,
            param: [1, 1, 1],
            ..Config::default()
        };
        assert_eq!(shape(c, IVec3::ZERO, IVec3::Y).len(), 19);
        c.b = 2;
        c.param = [1, 3, 1];
        assert_eq!(shape(c, IVec3::ZERO, IVec3::Y).len(), 27);
        assert!(!keep(1, IVec3::ZERO));
        assert!(keep(1, -IVec3::X));
        assert!(keep(2, IVec3::ZERO))
    }
    #[test]
    fn no_unbounded_params_and_dynamic_surface() {
        let mut c = Config {
            b: 3,
            t: 2,
            param: [2, 1, 1],
            ..Config::default()
        };
        let p = dynamic(c, IVec3::ZERO, IVec3::Y, |_| true);
        assert_eq!(p.len(), 9);
        assert!(p.iter().all(|p| p.y == 0));
        c.param[0] = i32::MAX;
        assert!(!c.validate());
        c.b = usize::MAX;
        assert!(!c.validate())
    }
}

// WorldshaperRenderHandler.gatherSelectedBlocks / WorldshaperRenderHandler.createBrushOutline.
// Use the shared cell selection (before applying the placement pattern) for the local preview.
type Edge = ([i32; 3], usize);
fn edges(cells: &[IVec3]) -> HashSet<Edge> {
    let set: HashSet<_> = cells.iter().copied().collect();
    let axes = [IVec3::X, IVec3::Y, IVec3::Z];
    let mut edges = HashSet::new();
    for &q in cells {
        for i in 0..3 {
            for sign in [-1, 1] {
                let n = axes[i] * sign;
                if set.contains(&(q + n)) {
                    continue;
                }
                let anchor = q + if sign > 0 { axes[i] } else { IVec3::ZERO };
                for j in 0..3 {
                    if j == i {
                        continue;
                    }
                    for sj in [-1, 1] {
                        let across = q + axes[j] * sj;
                        if set.contains(&across) && !set.contains(&(across + n)) {
                            continue;
                        }
                        edges.insert((
                            (anchor + if sj > 0 { axes[j] } else { IVec3::ZERO }).to_array(),
                            3 - i - j,
                        ));
                    }
                }
            }
        }
    }
    edges
}
#[derive(Default)]
struct Preview {
    key: Option<(u64, IVec3, IVec3, Config)>,
    lines: Vec<mod_api::WorldLine>,
}
static PREVIEW: LazyLock<Mutex<Preview>> = LazyLock::new(Default::default);
pub fn preview_tick(host: &dyn ClientHost) {
    let mut view = PREVIEW.lock().unwrap_or_else(|e| e.into_inner());
    let choice = (|| {
        let p = host.local_player()?;
        let e = p.entity();
        let l = p.level(host)?;
        let living = LivingRef::new(e);
        let main = living
            .hand_item(host, Hand::Main)
            .filter(|s| s.item().id(host) == ID);
        let off = living
            .hand_item(host, Hand::Off)
            .filter(|s| s.item().id(host) == ID);
        let selected = main
            .filter(|s| {
                off.is_none() || crate::package::own(s, crate::potato::SHAPER_SWAP).is_none()
            })
            .or(off)?;
        crate::package::own(&selected, COMPONENTS[4])?;
        let hit = cast(host, l, p)?;
        Some((l, Config::read(&selected), hit))
    })();
    let Some((l, c, hit)) = choice else {
        view.key = None;
        view.lines.clear();
        return;
    };
    let key = (0, IVec3::from_array(hit.block), dir(hit.face), c);
    if c.b < 3 && view.key == Some(key) {
        return;
    }
    view.key = Some(key);
    let cells = positions(host, l, c, &hit);
    view.lines = edges(&cells)
        .into_iter()
        .map(|(o, i)| {
            let o = IVec3::from_array(o);
            let end = o + [IVec3::X, IVec3::Y, IVec3::Z][i];
            mod_api::WorldLine::new(
                o.as_dvec3().to_array(),
                end.as_dvec3().to_array(),
                0xffbfbfbf,
                1.5,
                mod_api::WorldDepth::Tested,
            )
        })
        .collect();
}
pub fn draw_preview(d: &mut dyn mod_api::WorldDrawContext) {
    let v = PREVIEW.lock().unwrap_or_else(|e| e.into_inner());
    for chunk in v.lines.chunks(2048) {
        let _ = d.lines(chunk);
    }
}
#[cfg(test)]
mod preview_tests {
    use super::*;
    #[test]
    fn cluster_omits_coincident_coplanar_edges() {
        let set = edges(&[IVec3::ZERO, IVec3::X]);
        assert_eq!(set.len(), 16);
        assert!(!set.contains(&([1, 0, 0], 1)));
        assert!(!set.contains(&([1, 0, 0], 2)));
    }
}
