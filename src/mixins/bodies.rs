fn physblock_bodies(game: &Game<'_>, camera: glam::DVec3, partial: f64, out: &mut Vec<Vertex>) {
    // Тела physblock рисуются здесь, как block display, но по своим данным и в позе кадра.
    // Display-сущности тел невидимы (view_range 0) и для отрисовки не нужны.
    //
    // Неподвижные модели тела собраны в сетку в его координатах: пока блоки те же, кадру
    // остаётся повернуть её и осветить. Механизмы с настоящей блок-сущностью на участке
    // отдают свои модели видеокарте. По блоку за кадр рисуется только остальное.
    use mod_physblock::{client as body, joined};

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
        let id = horizon_client::block_sprites::parse_state(&game.pack.assets.registry, state)?;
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

    /// Блоки тела вокруг грани — для модов, которые сами выбирают её спрайт. Вокруг тела пусто и
    /// светло: сетка собирается один раз, а мир вокруг летящей постройки всё время другой.
    struct Around<'a> {
        cells: &'a std::collections::HashMap<[i32; 3], BlockStateId>,
        air: mod_api::BlockState,
    }
    impl mod_api::BlockAndTintGetter for Around<'_> {
        fn block_state(&self, pos: [i32; 3]) -> mod_api::BlockState {
            self.cells.get(&pos).and_then(|&id| api_state(id)).unwrap_or(self.air)
        }
        fn fluid_state(&self, _: [i32; 3]) -> Option<mod_api::FluidState> {
            None
        }
        fn brightness(&self, layer: mod_api::LightLayer, _: [i32; 3]) -> i32 {
            if matches!(layer, mod_api::LightLayer::Sky) { 15 } else { 0 }
        }
        fn raw_brightness(&self, _: [i32; 3], sky_darken: i32) -> i32 {
            (15 - sky_darken).max(0)
        }
        fn can_see_sky(&self, _: [i32; 3]) -> bool {
            true
        }
        fn shade(&self, face: mod_api::Direction) -> f32 {
            match face {
                mod_api::Direction::Down => 0.5,
                mod_api::Direction::Up => 1.0,
                mod_api::Direction::North | mod_api::Direction::South => 0.8,
                _ => 0.6,
            }
        }
        fn block_tint(&self, _: [i32; 3], _: mod_api::ColorResolver) -> u32 {
            u32::MAX
        }
        fn min_y(&self) -> i32 {
            -4096
        }
        fn height(&self) -> i32 {
            8192
        }
    }
    fn api_state(id: BlockStateId) -> Option<mod_api::BlockState> {
        horizon_gameplay::api_values::block_state::current().ok()?.to_api(id).ok()
    }

    type Picker = &'static mod_api::__private::render_registrations::RegisteredPicker;

    /// Кто выбирает спрайты граней блока: из модов, назвавших его, — последний, как в сетке мира.
    fn picker_of(name: &str) -> Option<Picker> {
        mod_api::__private::render_registrations::face_sprite_pickers()?
            .iter()
            .rev()
            .find(|p| p.blocks.iter().any(|b| b == name))
    }

    /// Слой и часть его спрайта, которые мод выбрал для грани.
    fn picked(game: &Game<'_>, picker: Picker, id: BlockStateId, face: &horizon_client::models::catalog::BakedFace, at: [i32; 3], cells: &std::collections::HashMap<[i32; 3], BlockStateId>) -> Option<(u32, joined::Area)> {
        let layers = &game.pack.render.sprite_layers;
        let own = picker.sprites.iter().position(|s| layers.get(s) == Some(&face.layer))?;
        if picker.failed() {
            return None;
        }
        let state = api_state(id)?;
        let around = Around { cells, air: api_state(BlockStateId(0))? };
        let metadata = horizon_gameplay::api_values::block_metadata_table().ok()?;
        let side = [
            mod_api::Direction::Down, mod_api::Direction::Up, mod_api::Direction::North,
            mod_api::Direction::South, mod_api::Direction::West, mod_api::Direction::East,
        ][face.quad.facing as usize];
        let asked = mod_api::PickedFace::new(&state, metadata.as_ref(), at, side, own as u32);
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| picker.callback().pick(&asked, &around))) {
            Ok(mod_api::SpritePick::Sprite { sprite, uv }) if uv.iter().all(|c| (0.0..=1.0).contains(c)) => {
                Some((*layers.get(picker.sprites.get(sprite as usize)?)?, uv))
            }
            Ok(_) => None,
            Err(_) => {
                picker.mark_failed();
                None
            }
        }
    }

    /// Место слоя атласа блоков в общем атласе, которым рисуется тело. `None` — его там нет
    /// (плитки OptiFine вне `textures/`): грань остаётся со своим спрайтом.
    fn area(game: &Game<'_>, layer: u32) -> Option<joined::Area> {
        let atlas = &game.gui.atlas;
        let name = game.pack.layer_names.get(&layer)?;
        if let Some(r) = atlas.sprites.get(name) {
            return Some([r.u0, r.v0, r.u1, r.v1]);
        }
        let (sheet, tile) = joined::sheet_tile(name)?;
        let r = atlas.sprites.get(&sheet)?;
        let grid = joined::sheet_grid(r.texels((atlas.width, atlas.height)))?;
        joined::sheet_area([r.u0, r.v0, r.u1, r.v1], grid, tile)
    }

    /// Грань `drawn` блока `id` в клетке `at` с соединёнными текстурами — тем же порядком, что
    /// сетка мира: мод блока, Fusion, OptiFine; потом накладки поверх.
    fn join(game: &Game<'_>, id: BlockStateId, pane: bool, picker: Option<Picker>, at: [i32; 3], cells: &std::collections::HashMap<[i32; 3], BlockStateId>, face: &horizon_client::models::catalog::BakedFace, drawn: &[Vertex], out: &mut Vec<Vertex>) {
        use horizon_client_render::connected::{Pick, TileLayer};
        use horizon_optifine::ctm::connect::{Axes, Face};
        let q = &face.quad;
        let render = &game.pack.render;
        let tables = &game.pack.context.tables;
        let side = Face::ALL[q.facing as usize];
        let neighbour = |d: [i32; 3]| cells.get(&std::array::from_fn(|i| at[i] + d[i])).map_or(0, |id| id.0);
        let quad = |piece: &joined::Piece, uv: &[joined::Uv; 4], area: joined::Area, color: u32, out: &mut Vec<Vertex>| {
            let pos: [[f32; 3]; 4] = std::array::from_fn(|k| drawn[k].pos);
            out.extend(piece.map(|w| Vertex { pos: joined::mix(&pos, w), uv: joined::within(joined::mix(uv, w), area), color, ..drawn[0] }));
        };
        if let Some((layer, rect)) = picker.and_then(|p| picked(game, p, id, face, at, cells)) {
            match area(game, layer) {
                Some(area) => quad(&joined::WHOLE, &q.uv.map(|uv| joined::within(uv, rect)), area, drawn[0].color, out),
                None => out.extend_from_slice(drawn),
            }
            return;
        }
        let mut overlays = Vec::new();
        let mut push = |overlay| {
            if overlays.len() < 8 {
                overlays.push(overlay);
            }
        };
        let fused = face.fusion.and_then(|rule| {
            render.fusion.pick(rule, id.0, side, q.tint_index, neighbour, |s| tables.opaque_cube(BlockStateId(s)), &mut push)
        });
        let pick = match fused {
            Some(pick) => pick,
            None if render.connected.is_empty() => Pick::Keep,
            None => render.connected.pick(
                id.0,
                face.layer as u16,
                side,
                at,
                neighbour,
                || None::<&str>,
                || if pane { Some(Axes::cube(side)) } else { Axes::texture(&q.positions, &q.uv) },
                &mut push,
            ),
        };
        let standard = q.positions.map(|p| joined::standard_uv(q.facing as usize, p));
        // У панелей модель зеркалит часть граней, а плитки ложатся как на обычном кубе.
        let uv = if pane { standard } else { q.uv };
        let tile = |tile: TileLayer| match tile {
            TileLayer::Layer { layer, .. } => area(game, u32::from(layer)),
            TileLayer::Skip | TileLayer::Default => area(game, face.layer),
        };
        let mut pieces = vec![(joined::WHOLE, 0)];
        match pick {
            Pick::Keep => out.extend_from_slice(drawn),
            Pick::Tile(t) => match tile(t) {
                Some(area) => quad(&joined::WHOLE, &uv, area, drawn[0].color, out),
                None => out.extend_from_slice(drawn),
            },
            Pick::Quarters(tiles) => {
                let found = tiles.map(tile);
                if found.iter().all(Option::is_some) {
                    pieces = joined::quarters(&uv);
                    for (piece, quarter) in &pieces {
                        if let Some(area) = found[*quarter] {
                            quad(piece, &uv, area, drawn[0].color, out);
                        }
                    }
                } else {
                    out.extend_from_slice(drawn);
                }
            }
            Pick::Nothing => {}
        }
        for overlay in overlays {
            let Some(area) = area(game, u32::from(overlay.layer)) else { continue };
            let color = overlay.tint
                .and_then(|(index, block)| game.default_block_tint(block.map_or(id, BlockStateId), index))
                .map_or(u32::MAX, horizon_client::mobs::render::abgr);
            for (piece, _) in &pieces {
                quad(piece, &standard, area, color, out);
            }
        }
    }

    /// Грань между двумя одинаковыми прозрачными блоками (стекло к стеклу) в мире не рисуется;
    /// у панелей с соединёнными текстурами — и торцы между стоящими друг на друге.
    fn inner<M>(game: &Game<'_>, id: BlockStateId, pane: bool, at: [i32; 3], cells: &std::collections::HashMap<[i32; 3], BlockStateId>, q: &horizon_assets::bake::ModelQuad<M>) -> bool {
        use horizon_core::geometry::Direction;
        let beside = |d: Direction| {
            let n = d.normal();
            cells.get(&std::array::from_fn(|i| at[i] + n[i])).copied()
        };
        if let Some(d) = q.cull.map(|d| Direction::ALL[d as usize])
            && let Some(other) = beside(d)
            && game.pack.context.tables.visibility.skip_rendering(id, other, d, true).unwrap_or(false)
        {
            return true;
        }
        let connected = &game.pack.render.connected;
        let plane = [0.0f32, 1.0].get(q.facing as usize).copied();
        pane && !connected.is_empty()
            && plane.is_some_and(|plane| q.positions.iter().all(|p| (p[1] - plane).abs() < 1e-4))
            && beside(Direction::ALL[q.facing as usize]).is_some_and(|other| {
                let centre = [0, 2].map(|k| q.positions.iter().map(|p| p[k]).sum::<f32>() / 4.0);
                connected.stacked_pane_hides(id.0, other.0, centre)
            })
    }

    fn build(game: &Game<'_>, b: &body::DrawBody, plot: Option<[i32; 3]>, generation: u64) -> Mesh {
        let ids: Vec<Option<BlockStateId>> = b.cells.iter().map(|c| state_id(game, &c.state)).collect();
        let tables = &game.pack.context.tables;
        // Полные непрозрачные кубы: грань, прижатую к такому, не видно ниоткуда.
        let solid: std::collections::HashSet<[i32; 3]> = b.cells.iter().zip(&ids)
            .filter(|(c, id)| !c.sliding && id.is_some_and(|id| tables.opaque_cube(id)))
            .map(|(c, _)| c.cell)
            .collect();
        // Соседи для соединяющихся текстур: блоки, которые стоят в своих клетках.
        let cells: std::collections::HashMap<[i32; 3], BlockStateId> = b.cells.iter().zip(&ids)
            .filter(|(c, _)| !c.sliding)
            .filter_map(|(c, id)| Some((c.cell, (*id)?)))
            .collect();
        let mut pickers: std::collections::HashMap<BlockStateId, Option<Picker>> = std::collections::HashMap::new();
        let mut joined: Vec<Vertex> = Vec::new();
        let mut mesh = Mesh { version: b.version, generation, vertices: Vec::new(), live: Vec::new(), present: Vec::new() };
        let mut drawn: Vec<Vertex> = Vec::new();
        for (index, (c, id)) in b.cells.iter().zip(&ids).enumerate() {
            let real = plot_entity(game, plot, c).is_some();
            if !c.own {
                mesh.present.push((index, real));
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
            let own = u32::from(facts.emission.min(15));
            // Те же грани, из которых получены вершины, — в том же порядке.
            let mut faces: Vec<Option<&horizon_client::models::catalog::BakedFace>> = game.pack.render.model_catalog.collect_seeded(id, 42)
                .into_iter()
                .flatten()
                .flat_map(|(_, model)| &model.faces)
                .filter(|f| game.pack.layer_names.get(&f.layer).is_some_and(|n| game.gui.atlas.sprites.contains_key(n)))
                .map(Some)
                .collect();
            if faces.len() * 4 != drawn.len() {
                faces = vec![None; drawn.len().div_ceil(4)];
            }
            let pane = facts.has_class("IronBarsBlock");
            let picker = *pickers.entry(id).or_insert_with(|| picker_of(&facts.name));
            for (face, baked) in drawn.chunks(4).zip(faces) {
                let hidden = face.len() == 4 && (0..3).any(|axis| {
                    [(0.0f32, -1), (1.0, 1)].into_iter().any(|(plane, step)| {
                        let mut to = c.cell;
                        to[axis] += step;
                        i32::from(face[0].normal[axis]) * step > 100
                            && face.iter().all(|v| (v.pos[axis] - plane).abs() < 1e-4)
                            && solid.contains(&to)
                    })
                });
                if hidden || baked.is_some_and(|f| inner(game, id, pane, c.cell, &cells, &f.quad)) {
                    continue;
                }
                joined.clear();
                match baked {
                    Some(baked) if face.len() == 4 => join(game, id, pane, picker, c.cell, &cells, baked, face, &mut joined),
                    _ => joined.extend_from_slice(face),
                }
                mesh.vertices.extend(joined.iter().map(|v| Vertex {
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
    fn place(game: &Game<'_>, mesh: &Mesh, origin: glam::DVec3, camera: glam::DVec3, q: glam::Quat, lights: &mut Lights, out: &mut Vec<Vertex>) {
        let from = (origin - camera).as_vec3();
        let turn = glam::Mat3::from_quat(q);
        out.reserve(mesh.vertices.len());
        for v in &mesh.vertices {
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
        place(game, mesh, origin, camera, q, &mut lights, out);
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
            if name == "create:blaze_burner" {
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
        if seen.camera {
            game.lit_entity(start..out.len());
        } else {
            game.ray_only(out, start);
        }
    }
    MESHES.set(meshes);
    LIGHTS.set(lights);
}
