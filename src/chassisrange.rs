//! Область действия шасси (Create 6.0.10, MIT): ChassisRangeDisplay,
//! ChassisBlockEntity.collectChassisGroup, BulkScrollValueBehaviour; рамка — Catnip
//! BlockClusterOutline. Текстура `highlighted_checkerboard` остаётся в jar.
use super::*;
use crate::create_outlines::{Prism, draw_prisms, opacity};
use mod_api::{ClientHost, Identifier, LivingRef, PipelineBlend, PipelineQuad, PipelineTexture, RenderPipeline, RenderPipelineRef, WorldDepth, WorldDrawContext};

/// Текстуры граней рамок (`AllSpecialTextures`): имя конвейера и спрайт.
const TEXTURES: [(&str, &str); 11] = [
    ("physblock:chassis_range", "create:special/highlighted_checkerboard"),
    ("physblock:glue_faces", "create:special/glue"),
    ("physblock:honey_faces", "simulated:special/honey_glue"),
    ("physblock:staff_faces", "create:special/checkerboard"),
    ("physblock:staff_lock", "simulated:gui/lock"),
    ("physblock:end_sea", "minecraft:entity/end_portal/end_portal"),
    ("physblock:hot_air_side", "aeronautics:special/heat_overlay"),
    ("physblock:hot_air_top", "aeronautics:special/lava_still"),
    ("physblock:gust_0", "aeronautics:particle/gust_0"),
    ("physblock:gust_1", "aeronautics:particle/gust_1"),
    ("physblock:gust_2", "aeronautics:particle/gust_2"),
];
pub(crate) const CHECKER: usize = 0;
pub(crate) const GLUE: usize = 1;
pub(crate) const HONEY: usize = 2;
pub(crate) const PLAIN_CHECKER: usize = 3;
const LOCK: usize = 4;
const SEA: usize = 5;
const HOT_AIR: usize = 6;
const GUST: usize = 8;
const DISPLAY_TIME: i32 = 200;
static PIPELINES: Mutex<[Option<RenderPipelineRef>; 11]> = Mutex::new([None; 11]);

pub(crate) fn register(event: &mut mod_api::RegisterRenderPipelinesEvent<'_>) {
    for (i, (id, texture)) in TEXTURES.into_iter().enumerate() {
        // The lock shows through everything.
        let depth = if i == LOCK { WorldDepth::ThroughWalls } else { WorldDepth::Tested };
        let id = Identifier::parse(id).unwrap();
        event.pipelines.push(
            RenderPipeline::new(id.clone(), id, if i == SEA { PipelineBlend::Additive } else { PipelineBlend::Translucent }, depth)
                .textured(PipelineTexture::Sprite(Identifier::parse(texture).unwrap()))
                .optional(),
        );
    }
}

pub(crate) fn resolve(host: &dyn ClientHost) {
    *PIPELINES.lock().unwrap_or_else(|e| e.into_inner()) =
        TEXTURES.map(|(id, _)| host.render_assets().render_pipeline(&Identifier::parse(id).unwrap()).ok());
}

/// The walls and the ceiling of a balloon.
pub(crate) fn hot_air(draw: &mut dyn WorldDrawContext, quads: &[Vec<PipelineQuad>; 2]) {
    let pipelines = *PIPELINES.lock().unwrap_or_else(|e| e.into_inner());
    for (i, quads) in quads.iter().enumerate().filter(|(_, q)| !q.is_empty()) {
        if let Some(pipeline) = pipelines[HOT_AIR + i]
            && let Err(e) = draw.pipeline_quads(pipeline, quads)
        {
            static TOLD: std::sync::Once = std::sync::Once::new();
            TOLD.call_once(|| eprintln!("physblock: hot air not drawn: {e:?}"));
        }
    }
}

/// The sheets of air at a torn balloon, by picture.
pub(crate) fn gusts(draw: &mut dyn WorldDrawContext, quads: &[Vec<PipelineQuad>; 3]) {
    let pipelines = *PIPELINES.lock().unwrap_or_else(|e| e.into_inner());
    for (i, quads) in quads.iter().enumerate().filter(|(_, q)| !q.is_empty()) {
        if let Some(pipeline) = pipelines[GUST + i]
            && let Err(e) = draw.pipeline_quads(pipeline, quads)
        {
            static TOLD: std::sync::Once = std::sync::Once::new();
            TOLD.call_once(|| eprintln!("physblock: gust not drawn: {e:?}"));
        }
    }
}

/// The layers of the End sea.
pub(crate) fn sea(draw: &mut dyn WorldDrawContext, quads: &[PipelineQuad]) {
    if let Some(pipeline) = PIPELINES.lock().unwrap_or_else(|e| e.into_inner())[SEA].filter(|_| !quads.is_empty())
        && let Err(e) = draw.pipeline_quads(pipeline, quads)
    {
        static TOLD: std::sync::Once = std::sync::Once::new();
        TOLD.call_once(|| eprintln!("physblock: end sea not drawn: {e:?}"));
    }
}

/// `renderAllLocks`: the sign of a lock, a block wide, facing the camera.
pub(crate) fn locks(draw: &mut dyn WorldDrawContext, at: &[DVec3], right: DVec3, up: DVec3) {
    let Some(pipeline) = PIPELINES.lock().unwrap_or_else(|e| e.into_inner())[LOCK] else { return };
    let corner = |p: DVec3, x: f64, y: f64| (p + right * x + up * y).to_array();
    let list: Vec<_> = at.iter().map(|&p| PipelineQuad::spanning([corner(p, -0.5, 0.5), corner(p, -0.5, -0.5), corner(p, 0.5, -0.5), corner(p, 0.5, 0.5)], 0xFFFF_FFFF)).collect();
    if !list.is_empty() {
        let _ = draw.pipeline_quads(pipeline, &list);
    }
}

/// Грани клеток, у которых соседа нет (`shown`), одной текстурой; `inside` — вид изнутри рамки.
pub(crate) fn tiles(
    draw: &mut dyn WorldDrawContext,
    camera: DVec3,
    texture: usize,
    argb: u32,
    cells: impl Iterator<Item = IVec3>,
    joined: &dyn Fn(IVec3) -> bool,
    inside: bool,
) {
    let Some(pipeline) = PIPELINES.lock().unwrap_or_else(|e| e.into_inner())[texture] else { return };
    let faces: Vec<PipelineQuad> = cells
        .flat_map(|at| {
            railway::ground_hints::NEIGHBORS.into_iter().filter_map(move |(side, face)| {
                if joined(at + side) {
                    return None;
                }
                let n = side.as_dvec3();
                let base = at.as_dvec3() + n * if inside { -1.0 } else { 1.0 } / 128.0;
                let mut corners = face.map(|p| base + DVec3::from_array(p));
                if inside {
                    corners.reverse();
                }
                ((n.dot(camera - corners[0]) > 0.0) != inside)
                    .then(|| PipelineQuad::spanning(corners.map(|p| p.to_array()), argb))
            })
        })
        .collect();
    let usage = draw.usage();
    if !faces.is_empty() && faces.len() <= usage.quad_capacity.saturating_sub(usage.quads) as usize {
        let _ = draw.pipeline_quads(pipeline, &faces);
    }
}

/// Грани коробки `[lo, hi]` в сетке `pose` (`AABBOutline.renderBoxFaces`): текстура — по клетке
/// на блок, грань `hot` вдвое плотнее. Изнутри видны внутренние стороны.
pub(crate) fn box_faces(draw: &mut dyn WorldDrawContext, camera: DVec3, texture: usize, rgb: u32, [lo, hi]: [DVec3; 2], hot: IVec3, pose: Option<&physics::BodyPose>) {
    let Some(pipeline) = PIPELINES.lock().unwrap_or_else(|e| e.into_inner())[texture] else { return };
    let cam = pose.map_or(camera, |p| p.to_local(camera));
    let inside = cam.cmpge(lo).all() && cam.cmple(hi).all();
    let mut faces = Vec::new();
    for (side, face) in railway::ground_hints::NEIGHBORS {
        let n = side.as_dvec3();
        let axis = (0..3).find(|a| side[*a] != 0).unwrap_or(0);
        let plane = if side[axis] > 0 { hi[axis] } else { lo[axis] };
        let shift = if inside { -1.0 } else { 1.0 } / 128.0;
        if ((cam[axis] - plane) * n[axis] > 0.0) == inside {
            continue;
        }
        let argb = if side == hot { 0xFF00_0000 } else { 0x8000_0000 } | rgb;
        let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
        let steps = |k: usize| ((hi[k] - lo[k]).ceil() as i32).max(1);
        for i in 0..steps(u) {
            for j in 0..steps(v) {
                let corner = |p: [f64; 3]| {
                    let mut q = DVec3::ZERO;
                    q[axis] = plane + n[axis] * shift;
                    q[u] = (lo[u] + i as f64 + p[u]).min(hi[u]);
                    q[v] = (lo[v] + j as f64 + p[v]).min(hi[v]);
                    pose.map_or(q, |f| f.to_world(q)).to_array()
                };
                let mut corners = face.map(corner);
                if inside {
                    corners.reverse();
                }
                faces.push(PipelineQuad::spanning(corners, argb));
            }
        }
    }
    let usage = draw.usage();
    if !faces.is_empty() && faces.len() <= usage.quad_capacity.saturating_sub(usage.quads) as usize {
        let _ = draw.pipeline_quads(pipeline, &faces);
    }
}

/// Рёбра набора клеток толщиной `width` (`BlockClusterOutline`).
pub(crate) fn wires(draw: &mut dyn WorldDrawContext, camera: DVec3, edges: &[(IVec3, usize)], width: f64, rgb: u32) {
    draw_prisms(
        draw,
        camera,
        edges.iter().map(|&(p, axis)| Prism { a: p.as_dvec3(), b: (p + kinetics::unit(axis)).as_dvec3(), width, rgb }),
    );
}

/// Одно шасси или вся группа под Ctrl.
struct Entry {
    level: LevelRef,
    /// Шасси, чья область показана.
    chassis: Vec<IVec3>,
    group: bool,
    cells: HashSet<IVec3>,
    edges: Vec<(IVec3, usize)>,
    timer: i32,
    /// Тики после снятия: рамка гаснет, как в `Outliner`.
    ttl: i32,
}

#[derive(Default)]
struct View {
    shown: Option<Entry>,
    fading: Vec<Entry>,
    /// Последнее значение на открытой доске (`newSettingHovered`).
    hovered: Option<(IVec3, i32, bool)>,
}

static VIEW: LazyLock<Mutex<View>> = LazyLock::new(Default::default);

fn view() -> std::sync::MutexGuard<'static, View> {
    VIEW.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn clear() {
    *view() = View::default();
}

/// Рёбра `BlockClusterOutline`: ребро, общее для двух клеток набора, пропадает.
pub(crate) fn cluster_edges(cells: &HashSet<IVec3>) -> Vec<(IVec3, usize)> {
    let mut out: HashSet<(IVec3, usize)> = HashSet::new();
    for &c in cells {
        for axis in 0..3 {
            for (a, b) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
                let mut p = c;
                p[(axis + 1) % 3] += a;
                p[(axis + 2) % 3] += b;
                if !out.remove(&(p, axis)) {
                    out.insert((p, axis));
                }
            }
        }
    }
    out.into_iter().collect()
}

/// `collectChassisGroup`.
pub(crate) fn group(host: &dyn Host, level: LevelRef, pos: IVec3) -> Vec<IVec3> {
    let search = contraption::Search { host, level, glue: &[], running: &|_| false, loose: false, steady: crate::stabil::NONE };
    let mut out = Vec::new();
    let mut seen = HashSet::from([pos]);
    let mut frontier = std::collections::VecDeque::from([pos]);
    while let Some(p) = frontier.pop_front() {
        let s = search.state(p);
        if !contraption::is_chassis(kinetics::block_of(&s)) {
            continue;
        }
        out.push(p);
        for q in search.chassis_group_step(p, &s) {
            if seen.insert(q) {
                frontier.push_back(q);
            }
        }
    }
    out
}

/// `ChassisRangeDisplay.display`: `range` — выбранный на доске радиус.
fn display(host: &dyn ClientHost, level: LevelRef, pos: IVec3, ctrl: bool, range: Option<i32>) -> Entry {
    let chassis = if ctrl { group(host, level, pos) } else { vec![pos] };
    let search = contraption::Search { host, level, glue: &[], running: &|_| false, loose: false, steady: crate::stabil::NONE };
    let mut cells = HashSet::new();
    for &p in &chassis {
        let mut s = search.state(p);
        if let Some(r) = range {
            s = plotsrv::with_prop(&s, "range", &r.to_string());
        }
        cells.extend(search.chassis_cells(p, &s, None));
    }
    let edges = cluster_edges(&cells);
    Entry { level, chassis, group: ctrl, cells, edges, timer: DISPLAY_TIME, ttl: 1 }
}

pub(crate) fn tick(host: &dyn ClientHost) {
    let Some(p) = host.local_player() else { return clear() };
    let Some(level) = p.level(host) else { return clear() };
    let wrench = LivingRef::new(p.entity()).hand_item(host, Hand::Main).is_some_and(|s| s.item().id(host) == "create:wrench");
    let chassis = |q: IVec3| contraption::is_chassis(kinetics::block_of(&transport::state_at(host, level, q)));
    let mut guard = view();
    let v = &mut *guard;
    v.fading.retain_mut(|e| {
        e.ttl -= 1;
        e.ttl >= -8 && e.level == level
    });
    if let Some(e) = v.shown.as_mut() {
        let gone = e.level != level || !e.chassis.first().is_some_and(|q| chassis(*q));
        if !wrench && e.timer > 20 {
            e.timer = 20;
        } else {
            e.timer -= 1;
        }
        if gone || e.timer <= 0 {
            v.fading.extend(v.shown.take());
        }
    }
    if !wrench {
        v.hovered = None;
        return;
    }
    let board = createui::chassis_board();
    let ctrl = host.modifiers().bits & 2 != 0;
    if let Some((pos, value)) = board {
        let now = Some((pos, value, ctrl));
        if v.hovered != now && chassis(pos) {
            v.shown = Some(display(host, level, pos, ctrl, Some(value)));
        }
        v.hovered = now;
        return;
    }
    v.hovered = None;
    let Some(pos) = createui::aimed_world_cell().filter(|q| chassis(*q)) else { return };
    if let Some(e) = v.shown.as_mut().filter(|e| e.group == ctrl && e.chassis.contains(&pos)) {
        e.timer = DISPLAY_TIME;
        return;
    }
    v.shown = Some(display(host, level, pos, ctrl, None));
}

pub(crate) fn draw(draw: &mut dyn WorldDrawContext, camera: DVec3, partial: f32) {
    let v = view();
    for e in v.shown.iter().chain(&v.fading) {
        let alpha = opacity(e.ttl, partial);
        if alpha == 0.0 {
            continue;
        }
        let argb = ((alpha * 255.0) as u32) << 24 | 0xFF_FFFF;
        tiles(draw, camera, CHECKER, argb, e.cells.iter().copied(), &|q| e.cells.contains(&q), false);
        wires(draw, camera, &e.edges, alpha / 16.0, 0xFF_FFFF);
    }
}

/// `BulkScrollValueBehaviour.setValueSettings` с Ctrl: радиус всей группе.
pub(crate) fn apply_group(host: &mut dyn ServerHost, dim: &str, level: LevelRef, pos: IVec3, value: i32) -> bool {
    let state = transport::state_at(&*host, level, pos);
    if !contraption::is_chassis(kinetics::block_of(&state)) {
        return false;
    }
    let range = (value.max(0) + 1).min(16);
    let changed = contraption::range_of(&state) != range;
    for q in group(&*host, level, pos) {
        let s = transport::state_at(&*host, level, q);
        let new = plotsrv::with_prop(&s, "range", &range.to_string());
        if new != s {
            create::set_state_pub(host, dim, q.to_array(), &new);
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Without its shader the game refuses a pipeline, and nothing is drawn.
    #[test]
    fn every_texture_has_its_shader() {
        for (id, _) in TEXTURES {
            let file = format!("{}/assets/physblock/shaders/pipeline/{}.wgsl", env!("CARGO_MANIFEST_DIR"), id.trim_start_matches("physblock:"));
            assert!(std::path::Path::new(&file).is_file(), "{file}");
        }
    }

    #[test]
    fn shared_edges_disappear_like_in_the_cluster_outline() {
        let one = HashSet::from([IVec3::ZERO]);
        assert_eq!(cluster_edges(&one).len(), 12);
        // Два блока рядом: у общей грани рёбер нет, вдоль — по два.
        let two = HashSet::from([IVec3::ZERO, IVec3::X]);
        assert_eq!(cluster_edges(&two).len(), 16);
    }
}
