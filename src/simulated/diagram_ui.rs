//! `DiagramScreen`, `DiagramButton`, `DiagramForceGroupToggle`, `DiagramStickyNote` and
//! `ForceClusterFinder`. What the sheet and the note show is drawn in diagram_draw.rs.

use super::diagram::{self, Arrow, Config, GROUPS, Sheet};
use super::diagram_draw::{Group, Ink, View, GRAY, OCHRE, orientation, picture};
use super::*;
use crate::createui::MOD_ID;
use mod_api::{DrawContext, Identifier, SoundPlay};

const SHEET: &str = "simulated:gui/diagram";
/// The two pictures.
const PICTURES: [&str; 2] = ["physblock:contraption_diagram_sheet", "physblock:contraption_diagram_note"];
const SIZE: [f32; 2] = [256.0, 192.0];
const NOTE: f32 = 112.0;
const VIEW: f32 = 88.0;
const PAPER: f32 = 96.0 + 3.0;
const LABEL: u32 = 0xFFC2_937D;
const WHITE: u32 = 0xFFFF_FFFF;
const HALO: u32 = 0xFFF9_F2DE;
const CARTOGRAPHER: &str = "minecraft:entity.villager.work_cartographer";
const PAGE: &str = "minecraft:item.book.page_turn";

type Line = Vec<(String, u32)>;

#[derive(Clone, Copy, PartialEq)]
enum Button {
    Forces,
    Center,
    Mass,
    Merge,
    Up,
    Down,
    Left,
    Right,
}

/// Each with its place on the sheet and in the texture.
const BUTTONS: [(Button, [f32; 2], [f32; 4]); 8] = [
    (Button::Forces, [9.0, 9.0], [0.0, 48.0, 16.0, 16.0]),
    (Button::Center, [9.0, 49.0], [32.0, 48.0, 16.0, 16.0]),
    (Button::Mass, [9.0, 69.0], [16.0, 48.0, 16.0, 16.0]),
    (Button::Merge, [9.0, 29.0], [32.0, 32.0, 16.0, 16.0]),
    (Button::Up, [236.0, 8.0], [224.0, 48.0, 7.0, 7.0]),
    (Button::Down, [236.0, 22.0], [208.0, 48.0, 7.0, 7.0]),
    (Button::Left, [228.0, 12.0], [192.0, 48.0, 8.0, 13.0]),
    (Button::Right, [243.0, 12.0], [240.0, 48.0, 8.0, 13.0]),
];

/// `simulated/greebles`: texture, its size, the scribbles on it, and how often it is taken.
const GREEBLES: [(&str, [f32; 2], &[[u8; 4]], f64); 3] = [
    (
        "simulated:gui/math_greeble_2",
        [64.0, 64.0],
        &[[0, 0, 16, 16], [16, 0, 16, 16], [32, 0, 16, 16], [48, 0, 16, 16], [0, 16, 16, 16], [16, 16, 16, 16], [32, 16, 16, 16], [48, 16, 16, 16]],
        100.0,
    ),
    (
        "simulated:gui/easter_egg_greeble",
        [64.0, 128.0],
        &[
            [0, 0, 32, 16],
            [32, 0, 32, 16],
            [0, 16, 32, 32],
            [32, 16, 32, 16],
            [32, 32, 32, 16],
            [0, 48, 32, 16],
            [32, 48, 32, 16],
            [0, 64, 32, 16],
            [32, 64, 16, 16],
            [48, 64, 16, 16],
            [0, 80, 32, 16],
            [32, 80, 16, 16],
            [48, 80, 16, 16],
            [0, 96, 16, 16],
            [48, 112, 16, 16],
        ],
        0.2,
    ),
    (
        "simulated:gui/math_greeble_1",
        [128.0, 128.0],
        &[
            [0, 0, 32, 16],
            [32, 0, 32, 16],
            [64, 0, 32, 16],
            [96, 0, 32, 16],
            [0, 16, 32, 16],
            [32, 16, 32, 16],
            [64, 16, 32, 16],
            [96, 16, 32, 16],
            [0, 32, 32, 16],
            [32, 32, 32, 16],
            [64, 32, 32, 16],
            [96, 32, 32, 16],
        ],
        100.0,
    ),
];

struct Screen {
    entity: u32,
    body: u64,
    config: Config,
    dirty: bool,
    waited: u32,
    mass: Option<f64>,
    name: String,
    forces: Vec<Arrow>,
    paper: bool,
    /// Before and after the last tick: the paper, its tabs, the note.
    slid: [(f32, f32); 3],
    greebles: Option<Vec<(usize, [f32; 4], [f32; 2])>>,
    /// Where the left button went down to draw a frame.
    center: Option<[f64; 2]>,
    views: Option<[View; 2]>,
    /// `viewportRadius`.
    radius: f64,
    ticks: u64,
    ticked: u64,
    /// What the pictures were drawn from.
    drawn: [Option<(View, Vec<(u64, u64, DVec3, DQuat)>)>; 2],
    window: [f32; 2],
}

#[derive(Default)]
struct Ui {
    screen: Option<Screen>,
    close: bool,
    /// Pictures the game holds for us.
    held: bool,
}

static UI: LazyLock<Mutex<Ui>> = LazyLock::new(Default::default);

fn state() -> std::sync::MutexGuard<'static, Ui> {
    UI.lock().unwrap_or_else(|e| e.into_inner())
}

pub(super) fn clear() {
    let mut u = state();
    u.screen = None;
    u.close = false;
}

pub(super) fn closing() {
    state().screen = None;
}

pub(super) fn is_open() -> bool {
    state().screen.is_some()
}

fn play(host: &dyn ClientHost, sound: &str) {
    let _ = host.play_local_sound(&SoundPlay::ui(sound), 0);
}

pub(super) fn receive(host: &mut dyn ClientHost, entity: u32, body: Option<u64>, sheet: Sheet) {
    if let Some(config) = sheet.open.into_iter().next() {
        let Some(body) = body else { return };
        if !host.mod_screen_open(MOD_ID) {
            return;
        }
        let note = if config.note { NOTE - 8.0 } else { 9.0 };
        state().screen = Some(Screen {
            entity,
            body,
            config,
            dirty: false,
            waited: 0,
            mass: None,
            name: String::new(),
            forces: Vec::new(),
            paper: false,
            slid: [(10.0, 10.0), (0.0, 0.0), (note, note)],
            greebles: None,
            center: None,
            views: None,
            radius: 0.0,
            ticks: 0,
            ticked: host.millis(),
            drawn: [None, None],
            window: [0.0; 2],
        });
        play(&*host, CARTOGRAPHER);
        return;
    }
    if let Some(s) = state().screen.as_mut().filter(|s| s.entity == entity) {
        s.mass = Some(sheet.mass);
        s.name = sheet.name;
        s.forces = sheet.forces;
    }
}

pub(super) fn tick(host: &mut dyn ClientHost) {
    let mut u = state();
    let ui = &mut *u;
    let Some(s) = ui.screen.as_mut() else {
        if std::mem::take(&mut ui.held) {
            for p in PICTURES {
                if let Ok(id) = Identifier::parse(p) {
                    let _ = host.free_dynamic_texture(&id);
                }
            }
        }
        return;
    };
    let gone = host.entity(s.entity).is_none() || crate::client::body_pose(s.body).is_none();
    if std::mem::take(&mut ui.close) || gone || host.mod_screen() != Some(MOD_ID) {
        if s.dirty {
            diagram::send(host, s.entity, Some(s.config.clone()));
        }
        ui.screen = None;
        drop(u);
        if host.mod_screen() == Some(MOD_ID) {
            host.mod_screen_close(MOD_ID);
        }
        return;
    }
    if std::mem::take(&mut s.dirty) {
        diagram::send(host, s.entity, Some(s.config.clone()));
    }
    s.waited += 1;
    if s.waited > 11 {
        s.waited = 0;
        diagram::send(host, s.entity, None);
    }
    s.ticked = host.millis();
    let goals = [
        (0.4, if s.paper { PAPER } else { 10.0 }),
        (if s.paper { 0.4 } else { 0.1 }, if s.paper { 1.0 } else { 0.0 }),
        (0.4, if s.config.note { NOTE - 8.0 } else { 9.0 }),
    ];
    for (slid, (speed, goal)) in s.slid.iter_mut().zip(goals) {
        *slid = (slid.1, slid.1 + (goal - slid.1) * speed);
    }
    if s.ticks % 2 == 0 {
        develop(host, s, &mut ui.held);
    }
    s.ticks += 1;
}

/// `renderContents` and `populateFBO`, twelve times a second there and ten here.
fn develop(host: &mut dyn ClientHost, s: &mut Screen, held: &mut bool) {
    let bodies = crate::client::draw_list(1.0);
    let Some(own) = bodies.iter().position(|b| b.body == s.body) else { return };
    // `getRenderedChain`: whatever touches it, and what touches that.
    let mut chain = vec![own];
    let mut next = 0;
    while let Some(&a) = chain.get(next) {
        next += 1;
        for (i, b) in bodies.iter().enumerate() {
            let a = &bodies[a];
            if !chain.contains(&i) && (0..3).all(|k| a.lo[k] < b.hi[k] && b.lo[k] < a.hi[k]) {
                chain.push(i);
            }
        }
    }
    let base = &bodies[own];
    let cells = || base.cells.iter().map(|c| IVec3::from_array(c.cell));
    let (Some(lo), Some(hi)) = (cells().reduce(IVec3::min), cells().reduce(IVec3::max)) else { return };
    let c = &s.config;
    let size = f64::from((hi - lo).max_element() + 1);
    s.radius = (size * 0.55).max(2.0);
    let middle = (lo + hi + 1).as_dvec3() / 2.0;
    let sheet = View::new(c.yaw, c.pitch, middle, s.radius, f64::from(SIZE[0] / SIZE[1]), s.radius);
    let (a, b) = (DVec3::from_slice(&c.scope[..3]), DVec3::from_slice(&c.scope[3..]));
    let (lo, hi) = (a.min(b).floor(), a.max(b).floor());
    let near = (((hi - lo).max_element() + 1.0) * 0.55).max(1.0);
    let note = View::new(c.note_yaw, c.note_pitch, (lo + hi + 1.0) / 2.0, near, 1.0, size);
    s.views = Some([sheet, note]);

    let turn = DQuat::from_array(base.rotation).inverse();
    let groups: Vec<Group> = chain
        .iter()
        .map(|&i| {
            let b = &bodies[i];
            Group {
                plot: kinetics::client_plot(b.body).unwrap_or_default(),
                turn: if i == own { DQuat::IDENTITY } else { turn * DQuat::from_array(b.rotation) },
                shift: if i == own { DVec3::ZERO } else { turn * (DVec3::from_array(b.origin) - DVec3::from_array(base.origin)) },
                cells: b.cells.iter().map(|c| (IVec3::from_array(c.cell), c.state.clone())).collect(),
            }
        })
        .collect();
    let from: Vec<(u64, u64, DVec3, DQuat)> = chain.iter().zip(&groups).map(|(&i, g)| (bodies[i].body, bodies[i].version, g.shift, g.turn)).collect();
    let inks = [
        Ink { line: 0x2E_3032, shadow: 0x69_6965, tones: GRAY, rim: 6.0 },
        Ink { line: 0x6E_684D, shadow: 0x59_543E, tones: OCHRE, rim: 5.0 },
    ];
    for (i, (view, ink)) in [sheet, note].into_iter().zip(inks).enumerate() {
        if i == 1 && !c.note || *held && s.drawn[i].as_ref().is_some_and(|d| d.0 == view && d.1 == from) {
            continue;
        }
        let [w, h] = if i == 0 { [256, 192] } else { [88, 88] };
        let rgba = picture(&*host, &groups, &view, [w, h], &ink);
        if i == 0 && s.greebles.is_none() {
            s.greebles = Some(scribble(&rgba));
        }
        let Ok(id) = Identifier::parse(PICTURES[i]) else { continue };
        if host.update_dynamic_texture(&id, w as u32, h as u32, &rgba).is_err() {
            let _ = host.create_dynamic_texture(&id, w as u32, h as u32, &rgba);
        }
        s.drawn[i] = Some((view, from.clone()));
    }
    *held = true;
}

/// `addGreebles`: up to eight scribbles beside the contraption.
fn scribble(rgba: &[u8]) -> Vec<(usize, [f32; 4], [f32; 2])> {
    let random = |n: usize| (crate::stocklink::random_uuid() as u64 % 1_000_003) as usize % n.max(1);
    let mut left: Vec<Vec<[u8; 4]>> = GREEBLES.iter().map(|g| g.2.to_vec()).collect();
    let mut placed = vec![[0, 0, 26, 66], [227, 8, 250, 28]];
    let mut out = Vec::new();
    for _ in 0..8 {
        let mut weight = random(1_000_000) as f64 / 1e6 * GREEBLES.iter().map(|g| g.3).sum::<f64>();
        let kind = GREEBLES.iter().position(|g| {
            weight -= g.3;
            weight <= 0.0
        });
        let Some(kind) = kind.filter(|k| !left[*k].is_empty()) else { continue };
        let i = random(left[kind].len());
        let slice = left[kind].swap_remove(i).map(usize::from);
        let [w, h] = [slice[2], slice[3]];
        let (x, y) = (10 + random(236 - w), 10 + random(172 - h));
        let free = placed.iter().all(|p| x >= p[2] || p[0] >= x + w || y >= p[3] || p[1] >= y + h)
            && (y..y + h).all(|y| (x..x + w).all(|x| rgba[(y * 256 + x) * 4 + 3] == 0));
        if free {
            placed.push([x, y, x + w, y + h]);
            out.push((kind, slice.map(|v| v as f32), [x as f32, y as f32]));
        }
    }
    out
}

// ───────────────────────── arrows ─────────────────────────

/// `ForceClusterFinder.Cluster`.
#[derive(Clone, Debug)]
struct Cluster {
    at: DVec3,
    force: DVec3,
    count: usize,
}

fn apart(forces: &[(DVec3, DVec3)]) -> Vec<Cluster> {
    forces.iter().map(|(at, force)| Cluster { at: *at, force: *force, count: 1 }).collect()
}

fn variance(a: DVec3, b: DVec3) -> f64 {
    2.0 * (1.0 - a.dot(b) / (a.length_squared() * b.length_squared()).sqrt())
}

/// `getMergedClusters`: forces that point the same way become one.
fn merged(forces: &[(DVec3, DVec3)]) -> Vec<Cluster> {
    let mut clusters: Vec<Cluster> = Vec::new();
    let mut of = vec![0usize; forces.len()];
    if forces.is_empty() {
        return clusters;
    }
    let gather = |clusters: &mut Vec<Cluster>, of: &mut Vec<usize>| {
        for c in clusters.iter_mut() {
            (c.force, c.count) = (DVec3::ZERO, 0);
        }
        for ((_, f), i) in forces.iter().zip(&*of) {
            clusters[*i].force += *f;
            clusters[*i].count += 1;
        }
        for k in (0..clusters.len()).rev().filter(|k| clusters[*k].count == 0).collect::<Vec<_>>() {
            clusters.remove(k);
            of.iter_mut().filter(|i| **i > k).for_each(|i| *i -= 1);
        }
    };
    // The original has no end to its rounds; it needs a handful.
    for _ in 0..64 {
        let start = if clusters.is_empty() {
            forces.iter().map(|(_, f)| f.abs()).sum::<DVec3>().normalize_or_zero()
        } else {
            let mut worst = (-1.0, DVec3::ZERO);
            for ((_, f), i) in forces.iter().zip(&of) {
                let d = variance(clusters[*i].force, *f);
                if d > worst.0 {
                    worst = (d, *f);
                }
            }
            if worst.0 <= 0.4 * 0.4 {
                break;
            }
            worst.1
        };
        clusters.push(Cluster { at: DVec3::ZERO, force: start, count: 0 });
        for _ in 0..64 {
            let old = of.clone();
            for ((_, f), i) in forces.iter().zip(of.iter_mut()) {
                let mut nearest = 100.0;
                for (k, c) in clusters.iter().enumerate() {
                    let d = variance(*f, c.force);
                    if d < nearest {
                        (nearest, *i) = (d, k);
                    }
                }
            }
            if old == of {
                break;
            }
            gather(&mut clusters, &mut of);
        }
    }
    gather(&mut clusters, &mut of);
    for ((at, f), i) in forces.iter().zip(&of) {
        let c = &mut clusters[*i];
        c.at += *at * (c.force.dot(*f) / c.force.length_squared());
    }
    clusters
}

fn inside(m: [f32; 2], at: [f32; 2], size: [f32; 2]) -> bool {
    m[0] >= at[0] && m[0] < at[0] + size[0] && m[1] >= at[1] && m[1] < at[1] + size[1]
}

fn icon(draw: &mut dyn DrawContext, src: [f32; 4], at: [f32; 2], tint: Option<u32>) {
    draw.sprite(SHEET, src, [at[0], at[1], src[2], src[3]], tint);
}

fn tr(host: &dyn ClientHost, key: &str) -> String {
    host.translate(key).unwrap_or_else(|| key.to_owned())
}

/// `ForceGroup.name`. The text belongs to Sable, so without it: the name in plain English.
fn group_name(host: &dyn ClientHost, name: &str) -> String {
    host.translate(&format!("force_group.sable.{name}")).unwrap_or_else(|| title(name))
}

fn title(name: &str) -> String {
    let words = name.split('_').map(|w| w[..1].to_uppercase() + &w[1..]);
    words.collect::<Vec<_>>().join(" ")
}

/// The centre of mass, which is where gravity pulls; the server always sends that one.
fn middle(s: &Screen) -> Option<DVec3> {
    s.forces.iter().find(|f| GROUPS[usize::from(f.group)].0 == crate::physics::ForceGroup::Gravity).map(|f| DVec3::new(f.x, f.y, f.z))
}

/// `%,.2f`.
fn number(v: f64) -> String {
    let text = format!("{v:.2}");
    let (whole, part) = text.split_once('.').unwrap_or((&text, "00"));
    let (sign, digits) = whole.strip_prefix('-').map_or(("", whole), |d| ("-", d));
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    format!("{sign}{out}.{part}")
}

/// A translation with its places filled by coloured parts.
fn filled(host: &dyn ClientHost, key: &str, parts: &[(String, u32)]) -> Line {
    let text = tr(host, &format!("simulated.contraption_diagram.{key}"));
    let mut out = Vec::new();
    for (i, piece) in text.split("%s").enumerate() {
        if i > 0 {
            out.extend(parts.get(i - 1).cloned());
        }
        if !piece.is_empty() {
            out.push((piece.to_owned(), LABEL));
        }
    }
    out
}

/// `drawLine`: Bresenham, a square for every step.
fn line(draw: &mut dyn DrawContext, o: [f32; 2], mut a: [i32; 2], b: [i32; 2], color: u32, wide: i32) {
    let d = [(b[0] - a[0]).abs(), (b[1] - a[1]).abs()];
    let s = [if a[0] < b[0] { 1 } else { -1 }, if a[1] < b[1] { 1 } else { -1 }];
    let mut err = d[0] - d[1];
    loop {
        square(draw, o, a, color, wide);
        if a == b {
            return;
        }
        let e = 2 * err;
        if e > -d[1] {
            err -= d[1];
            a[0] += s[0];
        }
        if e < d[0] {
            err += d[0];
            a[1] += s[1];
        }
    }
}

fn square(draw: &mut dyn DrawContext, o: [f32; 2], at: [i32; 2], color: u32, wide: i32) {
    let size = (1 + 2 * wide) as f32;
    draw.fill([o[0] + (at[0] - wide) as f32, o[1] + (at[1] - wide) as f32, size, size], color);
}

fn fits(p: [f64; 2], area: [f32; 2]) -> bool {
    let (x, y) = (p[0] as i32, p[1] as i32);
    x >= 8 && x < area[0] as i32 - 8 && y >= 8 && y < area[1] as i32 - 8
}

/// `renderArrows`.
fn arrows(host: &dyn ClientHost, draw: &mut dyn DrawContext, s: &Screen, o: [f32; 2], m: [f32; 2], view: &View, area: [f32; 2], tips: &mut Vec<Line>) {
    let groups: Vec<(u8, Vec<Cluster>)> = s
        .config
        .groups
        .iter()
        .map(|g| {
            let of: Vec<(DVec3, DVec3)> = s.forces.iter().filter(|f| f.group == *g).map(|f| (DVec3::new(f.x, f.y, f.z), DVec3::new(f.fx, f.fy, f.fz))).collect();
            (*g, if s.config.merge { merged(&of) } else { apart(&of) })
        })
        .collect();
    let longest = groups.iter().flat_map(|g| &g.1).map(|c| c.force.length()).fold(0.0, f64::max);
    for (g, clusters) in &groups {
        for c in clusters {
            arrow(host, draw, *g, c, longest, s.radius, o, m, view, area, tips);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn arrow(host: &dyn ClientHost, draw: &mut dyn DrawContext, group: u8, c: &Cluster, longest: f64, radius: f64, o: [f32; 2], m: [f32; 2], view: &View, area: [f32; 2], tips: &mut Vec<Line>) {
    let strength = c.force.length();
    if !(strength > 0.01) || radius == 0.0 {
        return;
    }
    let size = area.map(f64::from);
    let from = view.screen(c.at, size);
    if !fits(from, area) {
        return;
    }
    let (_, name, rgb, _) = GROUPS[group as usize];
    let color = 0xFF00_0000 | rgb;
    let mouse = [f64::from((m[0] - o[0]).trunc()), f64::from((m[1] - o[1]).trunc())];
    let tip = |tips: &mut Vec<Line>| {
        let name = (group_name(host, name), color);
        let size = filled(host, "force_arrow_magnitude", &[(number(strength), WHITE)]).into_iter().map(|p| p.0).collect::<String>();
        let size = (size, WHITE);
        tips.push(if c.count > 1 {
            filled(host, "merged_force_arrow", &[(c.count.to_string(), WHITE), name, size])
        } else {
            filled(host, "force_arrow", &[name, size])
        });
    };
    let dir = c.force / strength;
    // `OrientedBoundingBox3d.FORWARD` is +Z: towards the reader.
    let facing = (view.turn.inverse() * dir).z;
    if facing.abs() > 0.85 {
        if (mouse[0] - from[0]).hypot(mouse[1] - from[1]) < 8.0 {
            tip(tips);
        }
        let x = if facing < 0.0 { 0.0 } else { 16.0 };
        let at = [o[0] + (from[0].trunc() - 8.0) as f32, o[1] + (from[1].trunc() - 8.0) as f32];
        icon(draw, [x, 16.0, 16.0, 16.0], at, Some(HALO));
        icon(draw, [x, 32.0, 16.0, 16.0], at, Some(color));
        return;
    }
    let mut to = view.screen(c.at + dir * ((strength / longest).max(0.25) * radius * 0.5), size);
    let mut length = (to[0] - from[0]).hypot(to[1] - from[1]);
    let way = [(to[0] - from[0]) / length, (to[1] - from[1]) / length];
    while length > 0.0 && !fits(to, area) {
        to = [to[0] - way[0] * 3.0, to[1] - way[1] * 3.0];
        length -= 3.0;
    }
    let along = ((mouse[0] - from[0]) * way[0] + (mouse[1] - from[1]) * way[1]).clamp(0.0, length.max(0.0));
    if (from[0] + way[0] * along - mouse[0]).hypot(from[1] + way[1] * along - mouse[1]) < 5.0 {
        tip(tips);
    }
    let (a, b) = (from.map(|v| v as i32), to.map(|v| v as i32));
    let barb = |k: f64| {
        let x = f64::from(b[0]) - way[0] * 6.0 - way[1] * 4.0 * k;
        let y = f64::from(b[1]) - way[1] * 6.0 + way[0] * 4.0 * k;
        [x as i32, y as i32]
    };
    square(draw, o, a, HALO, 3);
    if (from[0] - to[0]).hypot(from[1] - to[1]) > 6.0 {
        for (color, wide) in [(HALO, 1), (color, 0)] {
            line(draw, o, b, barb(1.0), color, wide);
            line(draw, o, b, barb(-1.0), color, wide);
            line(draw, o, a, b, color, wide);
        }
    }
    square(draw, o, a, color, 2);
}

// ───────────────────────── the window ─────────────────────────

fn origin(window: [f32; 2]) -> [f32; 2] {
    [(window[0] / 2.0).trunc() - 128.0, (window[1] / 2.0).trunc() - 96.0]
}

/// Where the picture of the note is (`getSublevelRenderX`).
fn note_view(o: [f32; 2], slid: f32) -> [f32; 2] {
    [o[0] + SIZE[0] - NOTE + 9.0 + slid + 8.0, o[1] + 5.0 + 7.0]
}

fn toggle_at(o: [f32; 2], i: usize) -> [f32; 2] {
    [o[0] - PAPER - 6.0, o[1] + 11.0 * (i as f32 + 1.0) - 1.0]
}

fn shown(s: &Screen, b: Button) -> bool {
    match b {
        Button::Down => s.config.pitch < 45.0,
        Button::Up => s.config.pitch > -45.0,
        _ => true,
    }
}

fn within(p: [f64; 2], at: [f32; 2], size: [f32; 2]) -> bool {
    let (x, y) = (p[0] - f64::from(at[0]), p[1] - f64::from(at[1]));
    x > 0.0 && x < f64::from(size[0]) && y > 0.0 && y < f64::from(size[1])
}

/// `updateMagnificationBox`: a square about where the button went down.
fn frame(center: [f64; 2], m: [f32; 2]) -> ([f64; 2], [f64; 2], f64) {
    let half = (f64::from(m[0]) - center[0]).abs().max((f64::from(m[1]) - center[1]).abs());
    ([center[0] - half, center[1] - half], [center[0] + half, center[1] + half], half)
}

pub(super) fn render(host: &dyn ClientHost, draw: &mut dyn DrawContext, m: [f32; 2]) {
    let mut u = state();
    let Some(s) = u.screen.as_mut() else { return };
    s.window = draw.size();
    let o = origin(s.window);
    let partial = (host.millis().saturating_sub(s.ticked) as f32 / 50.0).min(1.0);
    let [paper, tabs, note] = s.slid.map(|(a, b)| a + (b - a) * partial);
    let mut tips: Vec<Line> = Vec::new();
    draw.fill([0.0, 0.0, s.window[0], s.window[1]], 0x4FFF_FFFF);
    let s = &*s;

    // The note comes out from behind the sheet.
    let n = [note_view(o, note)[0] - 8.0, o[1] + 5.0];
    icon(draw, [256.0, 128.0, NOTE, NOTE], n, None);
    if s.config.note {
        let at = [n[0] + 8.0, n[1] + 7.0];
        draw.sprite(PICTURES[1], [0.0, 0.0, VIEW, VIEW], [at[0], at[1], VIEW, VIEW], None);
        if let Some([_, view]) = &s.views {
            arrows(host, draw, s, at, m, view, [VIEW; 2], &mut tips);
            if s.config.center_of_mass && let Some(at_mass) = middle(s) {
                tiny_center(draw, at, view.screen(at_mass, [f64::from(VIEW); 2]));
            }
        }
    }

    let on = |i: usize| s.config.groups.contains(&(i as u8));
    for (i, g) in GROUPS.iter().enumerate() {
        let hidden = (1.0 - tabs) * 9.0;
        let (hidden, color) = if on(i) { (hidden, 0xFF00_0000 | g.2) } else { (hidden.max(3.0), 0xFFAA_AAAA) };
        let at = toggle_at(o, i);
        icon(draw, [240.0, 0.0, 11.0, 10.0], [at[0] - 1.0 + PAPER - paper + hidden, at[1]], Some(color));
    }
    icon(draw, [256.0, 0.0, 96.0, 128.0], [o[0] - paper, o[1]], None);
    for (i, g) in GROUPS.iter().enumerate() {
        let at = toggle_at(o, i);
        let at = [at[0] + PAPER - paper + 18.0, at[1] + 2.0];
        let name = group_name(host, g.1);
        let count = s.forces.iter().filter(|f| usize::from(f.group) == i).count();
        let count = if count > 0 { count.to_string() } else { String::new() };
        let right = [at[0] + (95.0 - draw.text_width(&count)) * 0.75, at[1]];
        for (text, at) in [(&name, at), (&count, right)] {
            if on(i) {
                draw.text_scaled(text, [at[0] + 0.75, at[1] + 0.75], 0xFFE2_D9C3, false, 0.75);
                draw.text_scaled(text, at, 0xFF00_0000 | g.2, false, 0.75);
            } else {
                draw.text_scaled(text, at, 0xAAAA_AAAA, false, 0.75);
            }
        }
        if !on(i) {
            draw.fill([at[0] - 0.75, at[1] + 3.5 * 0.75, draw.text_width(&name) * 0.75 + 0.75, 0.75], 0xAAAA_AAAA);
        }
    }

    icon(draw, [0.0, 64.0, SIZE[0], SIZE[1]], o, None);
    if s.drawn[0].is_some() {
        draw.sprite(PICTURES[0], [0.0, 0.0, SIZE[0], SIZE[1]], [o[0], o[1], SIZE[0], SIZE[1]], None);
    }
    if !s.name.is_empty() {
        let wide = draw.text_width(&s.name);
        draw.fill([o[0] + SIZE[0] - wide - 7.0, o[1] + SIZE[1] - 14.0, wide + 3.0, 11.0], 0xFFF7_F0DD);
        draw.text(&s.name, [o[0] + SIZE[0] - wide - 5.0, o[1] + SIZE[1] - 12.0], 0xFF4F_5257, false);
    }
    if let Some([view, _]) = &s.views {
        arrows(host, draw, s, o, m, view, SIZE, &mut tips);
        if s.config.center_of_mass && let Some(at_mass) = middle(s) {
            let [x, y] = view.screen(at_mass, SIZE.map(f64::from));
            icon(draw, [48.0, 48.0, 16.0, 16.0], [o[0] + x as f32 - 8.0, o[1] + y as f32 - 8.0], None);
        }
    }

    for (kind, src, at) in s.greebles.iter().flatten() {
        draw.sprite(GREEBLES[*kind].0, *src, [o[0] + at[0], o[1] + at[1], src[2], src[3]], None);
    }
    for (b, at, src) in BUTTONS.into_iter().filter(|b| shown(s, b.0)) {
        let at = [o[0] + at[0], o[1] + at[1]];
        let src = if b == Button::Merge && s.config.merge { [48.0, 32.0, 16.0, 16.0] } else { src };
        let over = inside(m, at, [src[2], src[3]]);
        icon(draw, src, [at[0] - 1.0, at[1] - 1.0], Some(if over { 0xFF6D_7177 } else { 0xFFB5_B1A8 }));
        if over {
            let key = |k: &str| tr(host, &format!("simulated.contraption_diagram.{k}"));
            let pair = |a: &str, b: String| vec![(key(a), LABEL), (b, WHITE)];
            tips.extend(match b {
                Button::Forces => Some(vec![(key("toggle_paper"), WHITE)]),
                Button::Merge => Some(pair("merge_forces", key(if s.config.merge { "merged" } else { "unmerged" }))),
                Button::Center => Some(pair("center_of_mass", key(if s.config.center_of_mass { "shown" } else { "hidden" }))),
                Button::Mass => Some(pair("total_mass", key("mass").replace("%s", &s.mass.map_or("---".into(), number)))),
                _ => None,
            });
        }
    }

    if let Some(c) = s.center {
        let (mut a, mut b, half) = frame(c, m);
        let (at, size) = place(s, o, c);
        if half * half * 2.0 >= 9.0 {
            let good = within(a, at, size) && within(b, at, size);
            let edge = if size == SIZE { 1.0 } else { 0.0 };
            for k in 0..2 {
                a[k] = a[k].max(f64::from(at[k]));
                b[k] = b[k].min(f64::from(at[k] + size[k] - edge));
            }
            let [x1, y1, x2, y2] = [a[0], a[1], b[0], b[1]].map(|v| v.trunc() as f32);
            let (fill, color) = if good { (0x40FF_FCFC, 0x90FF_FFFF) } else { (0x40AA_AAAA, 0x90FF_AAAA) };
            draw.fill([x1, y1, x2 - x1, y2 - y1], fill);
            draw.fill([x1, y1, x2 - x1 + 1.0, 1.0], color);
            draw.fill([x1, y2, x2 - x1 + 1.0, 1.0], color);
            draw.fill([x1, y1 + 1.0, 1.0, y2 - y1 - 1.0], color);
            draw.fill([x2, y1 + 1.0, 1.0, y2 - y1 - 1.0], color);
        }
    }
    tooltip(draw, m, &tips);
}

/// The picture a frame is drawn on: the note's, or the sheet's.
fn place(s: &Screen, o: [f32; 2], c: [f64; 2]) -> ([f32; 2], [f32; 2]) {
    let note = note_view(o, s.slid[2].1);
    if s.config.note && within(c, note, [VIEW; 2]) { (note, [VIEW; 2]) } else { (o, SIZE) }
}

/// `renderCustomCOM`: the mark, or an arrow at the edge towards it.
fn tiny_center(draw: &mut dyn DrawContext, at: [f32; 2], p: [f64; 2]) {
    let corner = [p[0] - 8.0, p[1] - 8.0];
    if corner.iter().all(|v| *v > 0.0 && *v < f64::from(VIEW)) {
        return icon(draw, [48.0, 0.0, 16.0, 16.0], [at[0] + corner[0] as f32, at[1] + corner[1] as f32], None);
    }
    let way = [p[0] - 44.0, p[1] - 44.0];
    let (sin, cos) = way[0].atan2(-way[1]).sin_cos();
    let corners = [[-8.0, -48.0], [-8.0, -32.0], [8.0, -32.0], [8.0, -48.0]]
        .map(|[x, y]: [f64; 2]| [at[0] + (44.0 + x * cos - y * sin) as f32, at[1] + (44.0 + x * sin + y * cos) as f32]);
    let uv = [[48.0, 16.0], [48.0, 32.0], [64.0, 32.0], [64.0, 16.0]].map(|[u, v]: [f32; 2]| [u / 512.0, v / 256.0]);
    draw.sprite_quad(SHEET, corners, uv, None);
}

/// `RemovedGuiUtils.drawHoveringText` in the diagram's browns.
fn tooltip(draw: &mut dyn DrawContext, m: [f32; 2], lines: &[Line]) {
    if lines.is_empty() {
        return;
    }
    const BACK: u32 = 0xFF3D_322A;
    const EDGE: u32 = 0xFF5D_483A;
    let [w, h] = draw.size();
    let wide = lines.iter().map(|l| l.iter().map(|p| draw.text_width(&p.0)).sum::<f32>()).fold(0.0, f32::max);
    let mut x = m[0].trunc() + 12.0;
    if x + wide + 4.0 > w {
        x = m[0].trunc() - 16.0 - wide;
    }
    let tall = 8.0 + if lines.len() > 1 { (lines.len() - 1) as f32 * 10.0 + 2.0 } else { 0.0 };
    let y = (m[1].trunc() - 12.0).min(h - tall - 4.0).max(4.0);
    for r in [
        [x - 3.0, y - 4.0, wide + 6.0, 1.0],
        [x - 3.0, y + tall + 3.0, wide + 6.0, 1.0],
        [x - 3.0, y - 3.0, wide + 6.0, tall + 6.0],
        [x - 4.0, y - 3.0, 1.0, tall + 6.0],
        [x + wide + 3.0, y - 3.0, 1.0, tall + 6.0],
    ] {
        draw.fill(r, BACK);
    }
    for r in [
        [x - 3.0, y - 2.0, 1.0, tall + 4.0],
        [x + wide + 2.0, y - 2.0, 1.0, tall + 4.0],
        [x - 3.0, y - 3.0, wide + 6.0, 1.0],
        [x - 3.0, y + tall + 2.0, wide + 6.0, 1.0],
    ] {
        draw.fill(r, EDGE);
    }
    let mut row = y;
    for (i, l) in lines.iter().enumerate() {
        let mut at = x;
        for (text, color) in l {
            draw.text(text, [at, row], *color, true);
            at += draw.text_width(text);
        }
        row += if i == 0 { 12.0 } else { 10.0 };
    }
}

fn press(host: &dyn ClientHost, s: &mut Screen, b: Button) {
    let turn = |s: &mut Screen, yaw: f64, pitch: f64| {
        let yaw = if s.config.pitch > 45.0 { -yaw } else { yaw };
        s.config.yaw += yaw * 90.0;
        s.config.pitch = (s.config.pitch + pitch * 90.0).clamp(-90.0, 90.0);
    };
    match b {
        Button::Forces => {
            s.paper = !s.paper;
            return play(host, PAGE);
        }
        Button::Merge => s.config.merge = !s.config.merge,
        Button::Center => s.config.center_of_mass = !s.config.center_of_mass,
        Button::Mass => return,
        Button::Up => turn(s, 0.0, -1.0),
        Button::Down => turn(s, 0.0, 1.0),
        Button::Left => turn(s, 1.0, 0.0),
        Button::Right => turn(s, -1.0, 0.0),
    }
    if matches!(b, Button::Up | Button::Down | Button::Left | Button::Right) {
        play(host, CARTOGRAPHER);
    }
    s.dirty = true;
}

/// Left button down or up; true while the window is open.
pub(super) fn mouse(host: &dyn ClientHost, m: [f32; 2], button: i32, pressed: bool) -> bool {
    let mut u = state();
    let Some(s) = u.screen.as_mut() else { return false };
    if button != 0 {
        return true;
    }
    let o = origin(s.window);
    if !pressed {
        if let Some(c) = s.center.take() {
            release(host, s, o, c, m);
        }
        return true;
    }
    let p = m.map(f64::from);
    let on_note = s.config.note && within(p, note_view(o, s.slid[2].1), [VIEW; 2]);
    if on_note {
        s.center = Some(p);
    }
    let hit = BUTTONS.into_iter().find(|(b, at, src)| *b != Button::Mass && shown(s, *b) && inside(m, [o[0] + at[0], o[1] + at[1]], [src[2], src[3]]));
    if let Some((b, ..)) = hit {
        play(host, "simulated:gui.contraption_diagram.tap");
        press(host, s, b);
    } else if let Some(i) = (0..GROUPS.len()).find(|i| s.paper && inside(m, toggle_at(o, *i), [90.0, 10.0])) {
        let i = i as u8;
        if let Some(at) = s.config.groups.iter().position(|g| *g == i) {
            s.config.groups.remove(at);
            play(host, "simulated:gui.contraption_diagram.erase");
        } else {
            s.config.groups.push(i);
            play(host, "simulated:gui.contraption_diagram.check");
        }
        s.dirty = true;
    } else {
        let at = note_view(o, s.slid[2].1);
        let note = s.config.note && inside(m, [at[0] - 8.0, at[1] - 7.0], [NOTE; 2]);
        if !on_note && !note && within(p, o, SIZE) {
            s.center = Some(p);
        }
    }
    true
}

/// `updateNote`: the frame that was drawn becomes the note's picture.
fn release(host: &dyn ClientHost, s: &mut Screen, o: [f32; 2], c: [f64; 2], m: [f32; 2]) {
    let (a, b, half) = frame(c, m);
    let (at, size) = place(s, o, c);
    let Some(views) = s.views else { return };
    if half * half * 2.0 < 9.0 || !within(a, at, size) || !within(b, at, size) {
        return;
    }
    let on_note = size != SIZE;
    let mut view = views[usize::from(on_note)];
    if !on_note {
        (s.config.note_yaw, s.config.note_pitch) = (s.config.yaw, s.config.pitch);
        view.turn = orientation(s.config.yaw, s.config.pitch);
        if !std::mem::replace(&mut s.config.note, true) {
            play(host, PAGE);
        }
    }
    let cell = |p: [f64; 2]| view.cell([p[0] - f64::from(at[0]), p[1] - f64::from(at[1])], size.map(f64::from));
    let (a, b) = (cell(a), cell(b));
    s.config.scope = a.min(b).to_array().into_iter().chain(a.max(b).to_array()).collect();
    s.dirty = true;
    play(host, CARTOGRAPHER);
}

pub(super) fn close() -> bool {
    let mut u = state();
    let open = u.screen.is_some();
    u.close |= open;
    open
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_have_commas() {
        assert_eq!((number(1234567.891).as_str(), number(-12.0).as_str(), number(999.999).as_str()), ("1,234,567.89", "-12.00", "1,000.00"));
    }

    #[test]
    fn forces_the_same_way_become_one() {
        let up = |x: f64, f: f64| (DVec3::new(x, 0.0, 0.0), DVec3::Y * f);
        let all = [up(0.0, 1.0), up(4.0, 3.0), (DVec3::ZERO, DVec3::X * 2.0)];
        let mut m = merged(&all);
        m.sort_by_key(|c| c.count);
        assert_eq!(m.iter().map(|c| c.count).collect::<Vec<_>>(), [1, 2]);
        assert!((m[1].at.x - 3.0).abs() < 1e-9 && (m[1].force.y - 4.0).abs() < 1e-9);
        assert_eq!(apart(&all).len(), 3);
        assert!(merged(&[]).is_empty());
    }

    #[test]
    fn scribbles_keep_off_the_picture() {
        let mut rgba = vec![0; 256 * 192 * 4];
        assert!(scribble(&rgba).len() > 1);
        rgba.fill(255);
        assert!(scribble(&rgba).is_empty());
    }
}
