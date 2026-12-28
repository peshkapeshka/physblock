fn physblock_bodies(game: &Game<'_>, camera: glam::DVec3, partial: f64, out: &mut Vec<Vertex>) {
    // Тела physblock рисуются здесь, как block display, но по своим данным и в позе кадра.
    // Display-сущности тел невидимы (view_range 0) и для отрисовки не нужны.
    //
    // Неподвижные модели тела собраны в сетку в его координатах: пока блоки те же, кадру
    // остаётся повернуть её и осветить. Механизмы с настоящей блок-сущностью на участке
    // отдают свои модели видеокарте. По блоку за кадр рисуется только остальное.
    use mod_physblock::client as body;

    /// Клетка, в которой что-то рисуется каждый кадр.
    #[derive(Clone, Copy)]
    struct Live {
        index: usize,
        id: BlockStateId,
        /// Модель блока уже в сетке.
        meshed: bool,
    }
    struct Mesh {
        version: u64,
        generation: u64,
        /// Вершины в координатах тела; в `light` — собственный свет блока (0..15).
        vertices: Vec<Vertex>,
        /// The same for water and blocks with see-through faces. Drawn after everything else of the body:
        /// they hide what is drawn behind them later, such as the digits in a nixie tube.
        clear: Vec<Vertex>,
        live: Vec<Live>,
        /// Клетки, где может стоять блок-сущность, и была ли она, когда собирали сетку.
        present: Vec<(usize, bool)>,
    }
    /// Свет клеток мира в этом кадре; старые записи узнаются по номеру тела в кадре.
    struct Lights {
        epoch: u32,
        cells: Vec<(u32, [i32; 3], u8)>,
    }
    impl Lights {
        fn get(&mut self, game: &Game<'_>, p: [i32; 3]) -> u8 {
            let h = (p[0] as u32).wrapping_mul(73) ^ (p[1] as u32).wrapping_mul(1657) ^ (p[2] as u32).wrapping_mul(8353);
            let slot = &mut self.cells[(h & 0x3FFF) as usize];
            if slot.0 != self.epoch || slot.1 != p {
                *slot = (self.epoch, p, game.world.light(p[0], p[1], p[2]));
            }
            slot.2
        }
    }
    thread_local! {
        static MESHES: std::cell::RefCell<std::collections::HashMap<u64, Mesh>> = std::cell::RefCell::new(std::collections::HashMap::new());
        static LIGHTS: std::cell::RefCell<Lights> = const { std::cell::RefCell::new(Lights { epoch: 0, cells: Vec::new() }) };
    }

    fn state_id(game: &Game<'_>, state: &std::sync::Arc<str>) -> Option<BlockStateId> {
        if let Some(id) = body::cached_state_id(state) {
            return Some(BlockStateId(id));
        }
        let id = horizon_client::block_sprites::parse_state(game.pack.assets.registry, state)?;
        body::cache_state_id(state, id.0);
        Some(id)
    }

    fn plot_entity<'a>(game: &'a Game<'_>, plot: Option<[i32; 3]>, c: &body::DrawCell) -> Option<([i32; 3], &'a horizon_client::containers::ModBlockEntity)> {
        let base = plot.filter(|_| !c.own)?;
        let at: [i32; 3] = std::array::from_fn(|i| base[i] + c.cell[i]);
        match game.world.block_entities.get(&(at[0], at[1], at[2])) {
            Some(horizon_client::containers::BlockEntity::Mod(entity)) => Some((at, entity)),
            _ => None,
        }
    }

    /// The block's faces as the world draws them next to the body's own blocks: connected textures
    /// (`ConnectedTextureBehaviour`, here the game's `optifine/ctm` rules), and no faces between
    /// blocks that hide them (`skipRendering`: glass beside glass).
    fn join(game: &Game<'_>, id: BlockStateId, cell: [i32; 3], at: &std::collections::HashMap<[i32; 3], BlockStateId>, drawn: &mut Vec<Vertex>) {
        use horizon_client_render::connected::{Pick, TileLayer};
        use horizon_optifine::ctm::connect::{Axes, Face};
        let render = &game.pack.render;
        let sprite = |layer: u32| game.pack.layer_names.get(&layer).and_then(|name| game.gui.atlas.sprites.get(name)).copied();
        let Ok(models) = render.model_catalog.collect_seeded(id, 42) else { return };
        let faces: Vec<_> = models.iter().flat_map(|(_, m)| &m.faces).filter_map(|f| Some((f, sprite(f.layer)?))).collect();
        // `emit_model_faces` gives four vertices per face, in this order.
        if faces.len() * 4 != drawn.len() {
            return;
        }
        let beside = |d: [i32; 3]| at.get(&std::array::from_fn(|i| cell[i] + d[i])).copied();
        const STEPS: [[i32; 3]; 6] = [[0, -1, 0], [0, 1, 0], [0, 0, -1], [0, 0, 1], [-1, 0, 0], [1, 0, 0]];
        let mut kept = 0;
        for (i, (face, own)) in faces.iter().enumerate() {
            if let Some(side) = face.quad.cull
                && let Some(other) = beside(STEPS[side as usize])
                && game.pack.context.tables.visibility.skip_rendering(id, other, horizon_core::geometry::Direction::ALL[side as usize], true).unwrap_or(false)
            {
                continue;
            }
            let pick = if render.connected.is_empty() {
                Pick::Keep
            } else {
                render.connected.pick(
                    id.0,
                    face.layer as u16,
                    Face::ALL[face.quad.facing as usize],
                    cell,
                    |d| beside(d).map_or(0, |s| s.0),
                    || None,
                    || Axes::texture(&face.quad.positions, &face.quad.uv),
                    |_| {},
                )
            };
            let tile = match pick {
                Pick::Tile(TileLayer::Layer { layer, .. }) => sprite(u32::from(layer)),
                _ => None,
            };
            for k in 0..4 {
                let mut v = drawn[i * 4 + k];
                if let Some(t) = tile {
                    let part = |x: f32, from: f32, to: f32| if to == from { 0.0 } else { (x - from) / (to - from) };
                    v.uv = [
                        t.u0 + part(v.uv[0], own.u0, own.u1) * (t.u1 - t.u0),
                        t.v0 + part(v.uv[1], own.v0, own.v1) * (t.v1 - t.v0),
                    ];
                }
                drawn[kept] = v;
                kept += 1;
            }
        }
        drawn.truncate(kept);
    }

    /// The liquid of a state and its level: water, lava and everything waterlogged.
    fn liquid(state: &str) -> Option<(bool, u8)> {
        let level = || state.split_once("level=").and_then(|(_, l)| l.trim_end_matches(']').split(',').next()?.parse().ok()).unwrap_or(0);
        match state.split('[').next() {
            Some("minecraft:water") => Some((false, level())),
            Some("minecraft:lava") => Some((true, level())),
            _ => state.contains("waterlogged=true").then_some((false, 0)),
        }
    }

    /// `LiquidBlockRenderer.tesselate`: the surface slopes to the neighbours, and sides against the same
    /// liquid or a full block are left out.
    fn pour(
        game: &Game<'_>,
        cell: [i32; 3],
        (lava, level): (bool, u8),
        wet: &std::collections::HashMap<[i32; 3], (bool, u8)>,
        solid: &std::collections::HashSet<[i32; 3]>,
        out: &mut Vec<Vertex>,
    ) {
        let sprite = |name: &str| {
            let render = &game.pack.render;
            let layer = render.sprite_layers.get(name).or_else(|| render.sprite_layers.get(name.strip_prefix("minecraft:")?))?;
            game.pack.layer_names.get(layer).and_then(|n| game.gui.atlas.sprites.get(n)).map(|s| [s.u0, s.v0, s.u1, s.v1])
        };
        let (still, flow) = if lava { ("minecraft:block/lava_still", "minecraft:block/lava_flow") } else { ("minecraft:block/water_still", "minecraft:block/water_flow") };
        let Some(still) = sprite(still) else { return };
        let flow = sprite(flow).unwrap_or(still);
        let at = |d: [i32; 3]| -> [i32; 3] { std::array::from_fn(|i| cell[i] + d[i]) };
        let same = |p: [i32; 3]| wet.get(&p).is_some_and(|w| w.0 == lava);
        let tall = |level: u8| if level == 0 || level > 7 { 8.0 / 9.0 } else { f32::from(8 - level) / 9.0 };
        let height = |d: [i32; 3]| {
            let p = at(d);
            match wet.get(&p) {
                Some(w) if w.0 == lava => if same([p[0], p[1] + 1, p[2]]) { 1.0 } else { tall(w.1) },
                _ if solid.contains(&p) => -1.0,
                _ => 0.0,
            }
        };
        let own = if same(at([0, 1, 0])) { 1.0 } else { tall(level) };
        // `calculateAverageHeight`
        let corner = |x: i32, z: i32| -> f32 {
            let (a, b) = (height([x, 0, 0]), height([0, 0, z]));
            if own >= 1.0 || a >= 1.0 || b >= 1.0 {
                return 1.0;
            }
            let (mut sum, mut weight) = (0.0, 0.0);
            let mut add = |h: f32| {
                if h >= 0.8 {
                    sum += h * 10.0;
                    weight += 10.0;
                } else if h >= 0.0 {
                    sum += h;
                    weight += 1.0;
                }
            };
            if a > 0.0 || b > 0.0 {
                let c = height([x, 0, z]);
                if c >= 1.0 {
                    return 1.0;
                }
                add(c);
            }
            add(own);
            add(a);
            add(b);
            sum / weight
        };
        let (nw, ne, sw, se) = (corner(-1, -1), corner(1, -1), corner(-1, 1), corner(1, 1));
        let color = horizon_client::mobs::render::abgr(if lava { 0xFFFF_FFFF } else { 0xFF3F_76E4 });
        let light = if lava { 15 } else { 0 };
        let mut quad = |n: [i8; 3], [u0, v0, u1, v1]: [f32; 4], corners: [([f32; 3], [f32; 2]); 4], both: bool| {
            let mut put = |sign: i8, order: [usize; 4]| {
                for k in order {
                    let (pos, uv) = corners[k];
                    out.push(Vertex {
                        pos: std::array::from_fn(|i| pos[i] + cell[i] as f32),
                        uv: [u0 + uv[0] * (u1 - u0), v0 + uv[1] * (v1 - v0)],
                        layer: 0,
                        color,
                        light,
                        normal: horizon_client::mesher::cull_back([n[0] * sign, n[1] * sign, n[2] * sign, 127]),
                        glint_uv: [0.0, 0.0],
                    });
                }
            };
            put(1, [0, 1, 2, 3]);
            if both {
                put(-1, [3, 2, 1, 0]);
            }
        };
        if !same(at([0, 1, 0])) {
            quad([0, 127, 0], still, [([0.0, nw, 0.0], [0.0, 0.0]), ([0.0, sw, 1.0], [0.0, 1.0]), ([1.0, se, 1.0], [1.0, 1.0]), ([1.0, ne, 0.0], [1.0, 0.0])], true);
        }
        let shut = |d: [i32; 3]| same(at(d)) || solid.contains(&at(d));
        if !shut([0, -1, 0]) {
            quad([0, -127, 0], still, [([0.0, 0.001, 1.0], [0.0, 1.0]), ([0.0, 0.001, 0.0], [0.0, 0.0]), ([1.0, 0.001, 0.0], [1.0, 0.0]), ([1.0, 0.001, 1.0], [1.0, 1.0])], false);
        }
        // Left and right corner of each side, seen from outside.
        for (d, l, r) in [
            ([0, 0, -1], ([1.0, 0.001], ne), ([0.0, 0.001], nw)),
            ([0, 0, 1], ([0.0, 0.999], sw), ([1.0, 0.999], se)),
            ([-1, 0, 0], ([0.001, 0.0], nw), ([0.001, 1.0], sw)),
            ([1, 0, 0], ([0.999, 1.0], se), ([0.999, 0.0], ne)),
        ] {
            if shut(d) {
                continue;
            }
            let (([lx, lz], lh), ([rx, rz], rh)) = (l, r);
            quad(d.map(|v| v as i8 * 127), flow, [
                ([lx, lh, lz], [0.0, (1.0 - lh) * 0.5]),
                ([lx, 0.0, lz], [0.0, 0.5]),
                ([rx, 0.0, rz], [0.5, 0.5]),
                ([rx, rh, rz], [0.5, (1.0 - rh) * 0.5]),
            ], true);
        }
    }

    fn build(game: &Game<'_>, b: &body::DrawBody, plot: Option<[i32; 3]>, generation: u64) -> Mesh {
        let ids: Vec<Option<BlockStateId>> = b.cells.iter().map(|c| state_id(game, &c.state)).collect();
        let tables = &game.pack.context.tables;
        // Полные непрозрачные кубы: грань, прижатую к такому, не видно ниоткуда.
        let solid: std::collections::HashSet<[i32; 3]> = b.cells.iter().zip(&ids)
            .filter(|(c, id)| !c.sliding && id.is_some_and(|id| tables.opaque_cube(id)))
            .map(|(c, _)| c.cell)
            .collect();
        let at: std::collections::HashMap<[i32; 3], BlockStateId> = b.cells.iter().zip(&ids)
            .filter(|(c, _)| !c.sliding)
            .filter_map(|(c, id)| Some((c.cell, (*id)?)))
            .collect();
        let wet: std::collections::HashMap<[i32; 3], (bool, u8)> =
            b.cells.iter().filter(|c| !c.sliding).filter_map(|c| Some((c.cell, liquid(&c.state)?))).collect();
        let mut mesh = Mesh { version: b.version, generation, vertices: Vec::new(), clear: Vec::new(), live: Vec::new(), present: Vec::new() };
        let mut drawn: Vec<Vertex> = Vec::new();
        for (index, (c, id)) in b.cells.iter().zip(&ids).enumerate() {
            let real = plot_entity(game, plot, c).is_some();
            if !c.own {
                mesh.present.push((index, real));
            }
            if let Some(w) = wet.get(&c.cell) {
                pour(game, c.cell, *w, &wet, &solid, &mut mesh.clear);
            }
            let Some(id) = *id else { continue };
            let facts = game.res.facts().get(id);
            let special = facts.name.strip_prefix("minecraft:").is_some_and(has_special_model);
            let meshed = !c.sliding && (real || !c.moving);
            if real || special || !meshed {
                mesh.live.push(Live { index, id, meshed });
            }
            // Модель блока с блок-сущностью: не `Model` рисует она сама.
            if !meshed || (real && facts.render_shape != horizon_client::blocks::RenderShape::Model) {
                continue;
            }
            drawn.clear();
            // BlockModelResolver.update: seed модели 42 (как у block display).
            game.tinted_block_model_vertices(id, 42, glam::Mat4::IDENTITY, |_| 0, true, |i| game.default_block_tint(id, i), &mut drawn);
            if !c.sliding {
                join(game, id, c.cell, &at, &mut drawn);
            }
            let own = u32::from(facts.emission.min(15));
            let see_through = game.pack.render.model_catalog.collect_seeded(id, 42)
                .is_ok_and(|models| models.iter().any(|(_, model)| model.faces.iter().any(|f| f.translucent)));
            let list = if see_through { &mut mesh.clear } else { &mut mesh.vertices };
            for face in drawn.chunks(4) {
                let hidden = face.len() == 4 && (0..3).any(|axis| {
                    [(0.0f32, -1), (1.0, 1)].into_iter().any(|(plane, step)| {
                        let mut to = c.cell;
                        to[axis] += step;
                        i32::from(face[0].normal[axis]) * step > 100
                            && face.iter().all(|v| (v.pos[axis] - plane).abs() < 1e-4)
                            && solid.contains(&to)
                    })
                });
                if hidden {
                    continue;
                }
                list.extend(face.iter().map(|v| Vertex {
                    pos: std::array::from_fn(|i| v.pos[i] + c.cell[i] as f32),
                    light: own,
                    // Задние стороны граней не рисуются, как у блоков мира: иначе у пыли редстоуна
                    // нижняя, затенённая грань спорит с верхней.
                    normal: horizon_client::mesher::cull_back(v.normal),
                    ..*v
                }));
            }
        }
        mesh
    }

    fn floor(x: f64) -> i32 {
        let i = x as i32;
        i - i32::from(f64::from(i) > x)
    }

    fn turned(turn: glam::Mat3, n: [i8; 4]) -> [i8; 4] {
        if n[..3] == [0; 3] {
            return n;
        }
        let v = turn * glam::Vec3::new(f32::from(n[0]), f32::from(n[1]), f32::from(n[2]));
        // Без `round`: здесь это вызов функции, а вершин тысячи.
        let near = |x: f32| (x + 0.5f32.copysign(x)).clamp(-127.0, 127.0) as i8;
        [near(v.x), near(v.y), near(v.z), n[3]]
    }

    /// Сетка в позе кадра. Свет — плавный, как у ванильных блоков: каждая вершина берёт среднее
    /// света клеток мира вокруг точки в полублоке от грани (так же, как `kin_display`).
    fn place(game: &Game<'_>, vertices: &[Vertex], origin: glam::DVec3, camera: glam::DVec3, q: glam::Quat, lights: &mut Lights, out: &mut Vec<Vertex>) {
        let from = (origin - camera).as_vec3();
        let turn = glam::Mat3::from_quat(q);
        out.reserve(vertices.len());
        for v in vertices {
            let pos = turn * glam::Vec3::from_array(v.pos) + from;
            let normal = turned(turn, v.normal);
            let p: [f64; 3] = std::array::from_fn(|i| f64::from(pos[i]) + camera[i] + f64::from(normal[i]) / 127.0 * 0.5 - 0.5);
            let base = p.map(floor);
            let f: [f32; 3] = std::array::from_fn(|i| (p[i] - f64::from(base[i])) as f32);
            let (gx, gy, gz) = ([1.0 - f[0], f[0]], [1.0 - f[1], f[1]], [1.0 - f[2], f[2]]);
            let (mut sky, mut block, mut sum) = (0.0f32, 0.0f32, 0.0f32);
            for corner in 0..8 {
                let d = [corner & 1, (corner >> 1) & 1, (corner >> 2) & 1];
                let l = lights.get(game, std::array::from_fn(|i| base[i] + d[i]));
                // Клетки внутри твёрдых блоков мира (свет 0) не затемняют соседей.
                if l == 0 {
                    continue;
                }
                let w = gx[d[0] as usize] * gy[d[1] as usize] * gz[d[2] as usize];
                sky += w * f32::from(l >> 4);
                block += w * f32::from(l & 15);
                sum += w;
            }
            let (sky, block) = if sum > 1e-6 { (sky / sum, block / sum) } else { (0.0, 0.0) };
            let fixed = |x: f32| ((x * 16.0 + 0.5) as u32).min(240);
            out.push(Vertex { pos: pos.to_array(), normal, light: fixed(sky) | (fixed(block.max(v.light as f32)) << 8), ..*v });
        }
    }

    let bodies = body::draw_list(partial);
    if bodies.is_empty() {
        MESHES.with_borrow_mut(|m| m.clear());
        return;
    }
    let range = 128.0 * game.view_scale();
    let generation = game.standalone_geometry.generation();
    let prepared = crate::game::native_block_entity_draw::prepared_route(
        game.pack_ids.is_some(),
        !game.native_shaders.picked.is_empty(),
        game.renderer.as_ref().and_then(|r| r.prepared_generation()),
        generation,
    );
    let diffuse = horizon_client::block_entity_render::diffuse_lights(game.nether_lighting());
    let mut meshes = MESHES.take();
    let mut lights = LIGHTS.replace(Lights { epoch: 0, cells: Vec::new() });
    lights.cells.resize(0x4000, (0, [0; 3], 0));
    meshes.retain(|id, _| bodies.iter().any(|b| b.body == *id));
    game.mark_entity(out.len(), "minecraft:block_display");
    // Свет за кадр не меняется: записи общие для всех тел.
    lights.epoch = lights.epoch.wrapping_add(1);
    if lights.epoch == 0 {
        lights.cells.fill((0, [0; 3], 0));
        lights.epoch = 1;
    }
    for b in &bodies {
        let lo = glam::DVec3::from_array(b.lo);
        let hi = glam::DVec3::from_array(b.hi);
        // Дальность — до ближайшей точки границ тела, а не до его центра: большой корабль
        // не пропадает, когда его центр далеко.
        let near = camera.clamp(lo, hi);
        let Some(seen) = game.entity_sight(camera, near, range, lo, hi) else {
            continue;
        };
        let q = glam::Quat::from_xyzw(b.rotation[0] as f32, b.rotation[1] as f32, b.rotation[2] as f32, b.rotation[3] as f32);
        let origin = glam::DVec3::from_array(b.origin);
        if !q.is_finite() || !origin.is_finite() {
            continue;
        }
        let start = out.len();
        let plot = mod_physblock::kinetics::client_plot(b.body).map(|p| p.to_array());
        // Блок-сущности участка приходят и уходят со своими чанками.
        let stale = meshes.get(&b.body).is_none_or(|m| {
            m.version != b.version || m.generation != generation
                || m.present.iter().any(|&(i, was)| plot_entity(game, plot, &b.cells[i]).is_some() != was)
        });
        if stale {
            meshes.insert(b.body, build(game, b, plot, generation));
        }
        let mesh = &meshes[&b.body];
        place(game, &mesh.vertices, origin, camera, q, &mut lights, out);
        let inverse = q.inverse();
        for live in &mesh.live {
            let c = &b.cells[live.index];
            let id = live.id;
            let corner = glam::DVec3::from_array(b.corner(live.index));
            let matrix = glam::Mat4::from_translation((corner - camera).as_vec3()) * glam::Mat4::from_quat(q);
            let center = corner + (q * glam::Vec3::splat(0.5)).as_dvec3();
            let world_light = lights.get(game, [center.x.floor() as i32, center.y.floor() as i32, center.z.floor() as i32]);
            let light = horizon_client::block_entity_render::vertex_light(world_light);
            let facts = game.res.facts().get(id);
            let name = &*facts.name;
            body::set_drawing(b.body, c.cell, corner.to_array());
            if let Some((at, entity)) = plot_entity(game, plot, c) {
                // Настоящая блок-сущность стоит на участке у клиента: её рисует её мод, как в
                // мире, а здесь рисунок поворачивается вместе с телом.
                if !live.meshed && facts.render_shape == horizon_client::blocks::RenderShape::Model {
                    body::set_base_only(true);
                    game.block_model_vertices(id, 42, matrix, light, true, out);
                    body::set_base_only(false);
                }
                let far = game.view_distances().of(id.0);
                if center.distance_squared(camera) < far * far {
                    let eye = (inverse * (camera - corner).as_vec3()).as_dvec3()
                        + glam::DVec3::new(f64::from(at[0]), f64::from(at[1]), f64::from(at[2]));
                    let submit = |gpu: bool| {
                        let mut draw = crate::game::native_block_entity_draw::BlockEntityDraw::posed(
                            partial as f32, game.world.game_time, light, at, glam::Mat4::IDENTITY,
                            (inverse * diffuse.0, inverse * diffuse.1), Vec::new(),
                        ).animated(game.animation_time());
                        if gpu {
                            draw.prepared = true;
                        }
                        body::set_plot_camera(Some(eye.to_array()));
                        game.api_block_entity_submit(at, name, id, entity, &mut draw);
                        body::set_plot_camera(None);
                        let time = draw.animation();
                        let copies: Vec<_> = draw.records.drain(..).map(|r| horizon_client::gfx::PreparedModelDraw {
                            cpu_vertices: r.at as u32,
                            generation: r.generation,
                            slot: r.slot,
                            instance: crate::game::native_block_entity_draw::prepared_instance(
                                glam::Mat4::from_quat(q) * r.pose, corner, camera, r.tint, r.light,
                            ),
                        }).collect();
                        (draw.into_turning(), time, copies)
                    };
                    let gpu = prepared && seen.camera;
                    let mut drawn = submit(gpu);
                    let already = game.prepared_model_draws.borrow().len() as u64;
                    if !drawn.2.is_empty() && game.prepared_copy_room(already, drawn.2.len()).is_none_or(|room| room < drawn.2.len()) {
                        drawn = submit(false);
                    }
                    let ((vertices, spins), time, copies) = drawn;
                    let from = out.len();
                    if !copies.is_empty() {
                        game.prepared_model_draws.borrow_mut().extend(copies.into_iter().map(|mut copy| {
                            copy.cpu_vertices += from as u32;
                            copy
                        }));
                    }
                    if !vertices.is_empty() {
                        game.mark_block_entity(from, id.0);
                        crate::game::native_block_entity_draw::place_turning(&vertices, &spins, time, glam::Vec3::ZERO, out);
                        for v in &mut out[from..] {
                            v.pos = matrix.transform_point3(glam::Vec3::from_array(v.pos)).to_array();
                            if v.normal[3] != 0 {
                                v.normal = turned(glam::Mat3::from_quat(q), v.normal);
                            }
                        }
                        game.mark_entity(out.len(), "minecraft:block_display");
                    }
                }
                body::end_drawing();
                continue;
            }
            if !live.meshed {
                game.block_model_vertices(id, 42, matrix, light, true, out);
            }
            if name == "create:blaze_burner" || name == "createaddition:liquid_blaze_burner" {
                // Add its actor parts after static per-vertex lighting; only
                // the Blaze, not the cage or nearby cells, is full-bright.
                for (asset, local) in body::mounted_blaze_parts(&c.state, b.body, c.cell, partial, game.animation_time()) {
                    let Some(model) = game.pack.render.model_catalog.standalone(asset) else { continue };
                    let before = out.len();
                    game.baked_model_vertices(
                        [model], matrix * glam::Mat4::from_cols_array(&local),
                        |_| body::MOUNTED_BLAZE_LIGHT, true, |_| None, out,
                    );
                    for v in &mut out[before..] {
                        v.normal = horizon_client::mesher::cull_back(v.normal);
                    }
                }
            }
            if name.strip_prefix("minecraft:").is_some_and(has_special_model) {
                let packed = ((((light & 0xFF) / 16) << 4) | (((light >> 8) & 0xFF) / 16)) as u8;
                game.special_block_model(id, matrix, packed, out);
            }
            body::end_drawing();
        }
        place(game, &mesh.clear, origin, camera, q, &mut lights, out);
        if seen.camera {
            game.lit_entity(start..out.len());
        } else {
            game.ray_only(out, start);
        }
    }
    MESHES.set(meshes);
    LIGHTS.set(lights);
}
