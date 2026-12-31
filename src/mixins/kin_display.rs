// Ответ — как у игры: есть ли у модели прозрачная грань. По нему игра уводит модель display-сущности
// целиком в прозрачный слой, поэтому «что-то нарисовано» здесь не годится.
fn physblock_block_model_vertices(game: &Game<'_>, state: BlockStateId, seed: i64, m: glam::Mat4, light: u32, diffuse: bool, out: &mut Vec<Vertex>) -> bool {
    // Блок тела освещается на клиенте каждый кадр, плавно, как ванильные блоки с мягким
    // освещением: каждая вершина — среднее света клеток мира вокруг точки в полублоке от
    // грани. Одна яркость на блок (с сервера или из клетки центра) скачет, когда тело
    // сдвигается или наклоняется, — блоки мигают и темнеют местами.
    let start = out.len();
    let c = m.transform_point3(glam::Vec3::splat(0.5));
    let (camera, partial) = mod_physblock::look::camera();
    let center = [c.x as f64 + camera[0], c.y as f64 + camera[1], c.z as f64 + camera[2]];
    // Блок тела — там, где тело в этом кадре по позе клиента (как и игрок на нём), а не где
    // его display довёл свою интерполяцию: иначе стоящему на теле кажется, что оно дёргается.
    // Модель, которую рисует блок-сущность, — в координатах блока: её место добавят потом.
    let framed = if mod_physblock::client::drawn_by_entity() {
        None
    } else {
        mod_physblock::client::body_block_frame(center, partial as f64)
    };
    let on_body = framed.is_some();
    let m = match framed {
        Some((nc, nq)) => {
            let (_, qd, _) = m.to_scale_rotation_translation();
            let nq = glam::Quat::from_xyzw(nq[0] as f32, nq[1] as f32, nq[2] as f32, nq[3] as f32);
            let to = glam::Vec3::new((nc[0] - camera[0]) as f32, (nc[1] - camera[1]) as f32, (nc[2] - camera[2]) as f32);
            glam::Mat4::from_translation(to) * glam::Mat4::from_quat(nq * qd.inverse()) * glam::Mat4::from_translation(-c) * m
        }
        None => m,
    };
    let translucent = physblock_draw(game, state, seed, m, light, diffuse, out);
    if !on_body {
        return translucent;
    }
    // Предметы поверх модели (фильтр активатора): на теле нет блок-сущности, что их рисует.
    if let Some(s) = game.pack.assets.registry.state(state)
        && s.name.starts_with("create:")
        && !mod_physblock::client::base_only()
    {
        for (id, local) in mod_physblock::kinetics::display_items(&s.name, |k| s.properties.get(k).cloned(), [c.x, c.y, c.z]) {
            let stack = horizon_client::items::ItemStack::new(&id, 1);
            let item = game.resolve_item(&stack, horizon_assets::item_model::DisplayContext::Fixed, None, 0);
            game.submit_item_world(&item, m * glam::Mat4::from_cols_array(&local), light, out);
        }
    }
    let own = f32::from(game.res.facts().get(state).emission.min(15));
    let mut cache: Vec<([i32; 3], u8)> = Vec::with_capacity(32);
    let mut cell = |p: [i32; 3]| -> u8 {
        if let Some(&(_, l)) = cache.iter().find(|(q, _)| *q == p) {
            return l;
        }
        let l = game.world.light(p[0], p[1], p[2]);
        cache.push((p, l));
        l
    };
    for v in &mut out[start..] {
        let n = [f64::from(v.normal[0]) / 127.0, f64::from(v.normal[1]) / 127.0, f64::from(v.normal[2]) / 127.0];
        // Точка в полублоке перед вершиной; соседние центры клеток — с весами по расстоянию.
        let q: [f64; 3] = std::array::from_fn(|i| f64::from(v.pos[i]) + camera[i] + n[i] * 0.5 - 0.5);
        let base: [i32; 3] = std::array::from_fn(|i| q[i].floor() as i32);
        let f: [f64; 3] = std::array::from_fn(|i| q[i] - q[i].floor());
        let (mut sky, mut blk, mut sum) = (0.0f64, 0.0f64, 0.0f64);
        for corner in 0..8 {
            let d = [corner & 1, (corner >> 1) & 1, (corner >> 2) & 1];
            let l = cell(std::array::from_fn(|i| base[i] + d[i]));
            // Клетки внутри твёрдых блоков мира (свет 0) не затемняют соседей.
            if l == 0 {
                continue;
            }
            let w: f64 = (0..3).map(|i| if d[i] == 1 { f[i] } else { 1.0 - f[i] }).product();
            sky += w * f64::from(l >> 4);
            blk += w * f64::from(l & 15);
            sum += w;
        }
        let (sky, blk) = if sum > 1e-6 { (sky / sum, blk / sum) } else { (0.0, 0.0) };
        let blk = (blk as f32).max(own);
        let fixed = |x: f32| ((x * 16.0).round() as u32).min(240);
        v.light = fixed(sky as f32) | (fixed(blk) << 8);
        // Задние стороны граней не рисуются, как у блоков мира: иначе у пыли редстоуна (и
        // любой модели с гранями вверх и вниз в одной плоскости) нижняя, затенённая грань
        // спорит с верхней — тёмные пятна, мигающие от движения камеры.
        v.normal = horizon_client::mesher::cull_back(v.normal);
    }

    return translucent;

    /// Модель блока display-сущности: как в игре, с ванильными оттенками; кинетический блок
    /// тела (вал, шестерня, мотор, пропеллер, ремень, машины Create) крутится — целиком или
    /// своими деталями.
    fn physblock_draw(game: &Game<'_>, state: BlockStateId, seed: i64, m: glam::Mat4, light: u32, diffuse: bool, out: &mut Vec<Vertex>) -> bool {
        let tint = |index: i32| game.default_block_tint(state, index);
        let spin = game.pack.assets.registry.state(state).and_then(|s| {
            let c = m.transform_point3(glam::Vec3::splat(0.5));
            mod_physblock::kinetics::model_spin(&s.name, |k| s.properties.get(k).cloned(), [c.x, c.y, c.z])
        });
        let Some(spin) = spin else {
            return game.tinted_block_model_vertices(state, seed, m, |_| light, diffuse, tint, out);
        };
        let c = glam::Vec3::splat(0.5);
        let turn = |axis_index: usize, angle: f32| {
            let mut axis = glam::Vec3::ZERO;
            axis[axis_index] = 1.0;
            glam::Mat4::from_translation(c) * glam::Mat4::from_axis_angle(axis, angle.to_radians()) * glam::Mat4::from_translation(-c)
        };
        let mut translucent = false;
        if !spin.hide_base {
            let base = spin.whole.map_or(glam::Mat4::IDENTITY, |(axis, angle)| turn(axis, angle));
            translucent |= game.tinted_block_model_vertices(state, seed, m * base, |_| light, diffuse, &tint, out);
        }
        for part in &spin.parts {
            let Some(model) = game.pack.render.model_catalog.standalone(part.model) else { continue };
            let o = part.orient;
            // Матрица по строкам → столбцы glam.
            let rot = glam::Mat3::from_cols(
                glam::Vec3::new(o[0][0], o[1][0], o[2][0]),
                glam::Vec3::new(o[0][1], o[1][1], o[2][1]),
                glam::Vec3::new(o[0][2], o[1][2], o[2][2]),
            );
            let orient = glam::Mat4::from_translation(c) * glam::Mat4::from_mat3(rot) * glam::Mat4::from_translation(-c);
            // Поворот детали в её собственных координатах (ручка сборщика).
            let local = part.local.map_or(glam::Mat4::IDENTITY, |(ax, deg, p)| {
                let mut a = glam::Vec3::ZERO;
                a[ax] = 1.0;
                let p = glam::Vec3::from(p);
                glam::Mat4::from_translation(p) * glam::Mat4::from_axis_angle(a, deg.to_radians()) * glam::Mat4::from_translation(-p)
            });
            let outer = part.outer.map_or(glam::Mat4::IDENTITY, |(ax, deg, p)| {
                let mut a = glam::Vec3::ZERO;
                a[ax] = 1.0;
                let p = glam::Vec3::from(p);
                glam::Mat4::from_translation(p) * glam::Mat4::from_axis_angle(a, deg.to_radians()) * glam::Mat4::from_translation(-p)
            });
            let shift = glam::Mat4::from_translation(glam::Vec3::from(part.shift));
            translucent |= game.baked_model_vertices([model], m * turn(part.axis, part.angle) * shift * outer * orient * local, |_| light, diffuse, &tint, out);
        }
        translucent
    }
}
