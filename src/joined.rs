//! Соединяющиеся текстуры на постройке: геометрия граней.
//!
//! Постройку рисует `mixins/bodies.rs` из моделей блоков, поэтому и выбор соединённой текстуры
//! он делает сам, теми же правилами, что и сетка мира (`horizon-client-render/src/mesher.rs`).
//! Здесь — то, что от движка не зависит: куда ложатся углы грани на выбранной плитке и как
//! грань режется, когда у каждой её четверти своя плитка.

pub type Uv = [f32; 2];
/// Кусок общего атласа: `[u0, v0, u1, v1]`.
pub type Area = [f32; 4];

/// Точка `uv` спрайта (0..1) в куске атласа.
pub fn within([u, v]: Uv, [u0, v0, u1, v1]: Area) -> Uv {
    [u0 + u * (u1 - u0), v0 + v * (v1 - v0)]
}

/// UV, которые точке `p` блока даёт грань обычного куба. Стороны — в порядке `Direction`:
/// низ, верх, север, юг, запад, восток.
pub fn standard_uv(side: usize, [x, y, z]: [f32; 3]) -> Uv {
    match side {
        0 => [x, 1.0 - z],
        1 => [x, z],
        2 => [1.0 - x, 1.0 - y],
        3 => [x, 1.0 - y],
        4 => [z, 1.0 - y],
        _ => [1.0 - z, 1.0 - y],
    }
}

/// Плитка листа Fusion по имени её слоя (`fusion/мод/путь#7`): имя листа, каким его знает общий
/// атлас, и номер плитки. Самих плиток в атласе нет, там лежит только целый лист.
pub fn sheet_tile(layer: &str) -> Option<(String, u32)> {
    let (sheet, tile) = layer.strip_prefix("fusion/")?.rsplit_once('#')?;
    let (space, path) = sheet.split_once('/')?;
    let name = if space == "minecraft" { path.to_owned() } else { format!("{space}:{path}") };
    Some((name, tile.parse().ok()?))
}

/// Сетка листа Fusion (столбцы, строки): плитки квадратные, а соотношение сторон у каждой
/// раскладки своё.
pub fn sheet_grid((w, h): (u32, u32)) -> Option<(u32, u32)> {
    [(5, 1), (4, 4), (8, 6), (1, 4), (4, 1), (6, 3)]
        .into_iter()
        .find(|&(columns, rows)| w > 0 && h > 0 && u64::from(w) * u64::from(rows) == u64::from(h) * u64::from(columns))
}

/// Плитка `tile` листа `sheet`, нарезанного сеткой `(столбцы, строки)`; счёт по строкам.
pub fn sheet_area(sheet: Area, (columns, rows): (u32, u32), tile: u32) -> Option<Area> {
    if columns == 0 || tile >= columns * rows {
        return None;
    }
    let (x, y) = ((tile % columns) as f32, (tile / columns) as f32);
    let (w, h) = (columns as f32, rows as f32);
    let [u0, v0] = within([x / w, y / h], sheet);
    let [u1, v1] = within([(x + 1.0) / w, (y + 1.0) / h], sheet);
    Some([u0, v0, u1, v1])
}

/// Кусок грани: доли её четырёх углов в каждом углу куска.
pub type Piece = [[f32; 4]; 4];

/// Вся грань одним куском.
pub const WHOLE: Piece = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]];

/// Величина угла куска по величинам углов грани.
pub fn mix<const N: usize>(corners: &[[f32; N]; 4], shares: [f32; 4]) -> [f32; N] {
    std::array::from_fn(|k| (0..4).map(|i| shares[i] * corners[i][k]).sum())
}

/// Доли углов в точке `(s, t)`: `s` идёт от угла 0 к 1, `t` — от 0 к 3. Считаются внутри двух
/// треугольников грани, как их считает видеокарта.
fn shares(s: f32, t: f32) -> [f32; 4] {
    if s >= t { [1.0 - s, s - t, t, 0.0] } else { [1.0 - t, 0.0, s, t - s] }
}

/// Где ребро от угла 0 к углу `to` пересекает середину спрайта.
fn crossing(uv: &[Uv; 4], to: usize) -> Option<f32> {
    let (a, b) = (uv[0], uv[to]);
    let k = usize::from((b[1] - a[1]).abs() > (b[0] - a[0]).abs());
    let at = (0.5 - a[k]) / (b[k] - a[k]);
    (at > 0.0 && at < 1.0).then_some(at)
}

/// Грань, разрезанная по середине спрайта: куски и четверть, в которой каждый лежит
/// (слева вверху, справа вверху, слева внизу, справа внизу).
pub fn quarters(uv: &[Uv; 4]) -> Vec<(Piece, usize)> {
    let mut cuts = vec![0.0f32];
    let mut middle: Vec<f32> = [crossing(uv, 1), crossing(uv, 3)].into_iter().flatten().collect();
    middle.sort_by(f32::total_cmp);
    for at in middle.into_iter().chain([1.0]) {
        if cuts.last().is_some_and(|&last| last < at) {
            cuts.push(at);
        }
    }
    let mut out = Vec::with_capacity(4);
    for s in cuts.windows(2) {
        for t in cuts.windows(2) {
            let piece = [(s[0], t[0]), (s[1], t[0]), (s[1], t[1]), (s[0], t[1])].map(|(s, t)| shares(s, t));
            let centre: Uv = std::array::from_fn(|k| piece.iter().map(|w| mix(uv, *w)[k]).sum::<f32>() / 4.0);
            out.push((piece, usize::from(centre[1] >= 0.5) * 2 + usize::from(centre[0] >= 0.5)));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use rapier3d_f64::glamx::Vec3;

    const FULL: [Uv; 4] = [[0.0, 0.0], [0.0, 1.0], [1.0, 1.0], [1.0, 0.0]];

    fn near(a: Uv, b: Uv) -> bool {
        (a[0] - b[0]).abs() < 1e-5 && (a[1] - b[1]).abs() < 1e-5
    }

    #[test]
    fn a_tile_takes_the_face_corners_to_its_own_place() {
        let area = [0.25, 0.5, 0.5, 0.75];
        assert_eq!(FULL.map(|uv| within(uv, area)), [[0.25, 0.5], [0.25, 0.75], [0.5, 0.75], [0.5, 0.5]]);
        assert_eq!(within([0.5, 0.5], area), [0.375, 0.625]);
    }

    /// Соседние грани одной плоскости продолжают рисунок: у каждой стороны вправо растёт u,
    /// вниз растёт v, если смотреть на неё снаружи.
    #[test]
    fn standard_uv_reads_upright_from_outside() {
        let normals: [[f32; 3]; 6] = [[0., -1., 0.], [0., 1., 0.], [0., 0., -1.], [0., 0., 1.], [-1., 0., 0.], [1., 0., 0.]];
        for (side, n) in normals.into_iter().enumerate() {
            let n = Vec3::from_array(n);
            let at = |p: Vec3| standard_uv(side, p.to_array());
            let o = at(Vec3::ZERO);
            let axes = [Vec3::X, Vec3::Y, Vec3::Z];
            let toward = |k: usize| axes.iter().map(|a| *a * (at(*a)[k] - o[k])).sum::<Vec3>();
            let (right, down) = (toward(0), toward(1));
            assert_eq!(right.dot(n), 0.0);
            assert_eq!(down.dot(n), 0.0);
            assert_eq!(down.cross(right), n, "сторона {side} отражена");
            if n.y == 0.0 {
                assert_eq!(down, -Vec3::Y);
            }
        }
    }

    #[test]
    fn fusion_layers_name_their_sheet_and_tile() {
        assert_eq!(sheet_tile("fusion/minecraft/block/glass#12"), Some(("block/glass".into(), 12)));
        assert_eq!(sheet_tile("fusion/rechiseled/block/a/b#0"), Some(("rechiseled:block/a/b".into(), 0)));
        assert_eq!(sheet_tile("rechiseled:block/a"), None);
        assert_eq!(sheet_tile("fusion/block"), None);
    }

    #[test]
    fn a_sheet_is_cut_by_its_proportions() {
        for (size, grid) in [((80, 16), (5, 1)), ((64, 64), (4, 4)), ((128, 96), (8, 6)), ((16, 64), (1, 4)), ((64, 16), (4, 1)), ((96, 48), (6, 3))] {
            assert_eq!(sheet_grid(size), Some(grid), "{size:?}");
        }
        assert_eq!(sheet_grid((48, 16)), None);
        assert_eq!(sheet_grid((0, 0)), None);
        // Плитка 10 листа 8 x 6 — вторая строка, третий столбец.
        let area = sheet_area([0.0, 0.0, 0.8, 0.6], (8, 6), 10).unwrap();
        for (a, b) in area.into_iter().zip([0.2, 0.1, 0.3, 0.2]) {
            assert!((a - b).abs() < 1e-6);
        }
        assert_eq!(sheet_area([0.0, 0.0, 1.0, 1.0], (4, 1), 4), None);
    }

    #[test]
    fn a_whole_face_is_cut_into_four_quarters() {
        let cut = quarters(&FULL);
        let mut found: Vec<usize> = cut.iter().map(|c| c.1).collect();
        found.sort_unstable();
        assert_eq!(found, [0, 1, 2, 3]);
        let positions = [[0.0, 1.0, 0.0], [0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0]];
        let mut area = 0.0;
        for (piece, quarter) in &cut {
            let uv = piece.map(|w| mix(&FULL, w));
            let (left, top) = ([0.0, 0.5][quarter % 2], [0.0, 0.5][quarter / 2]);
            assert!(uv.iter().all(|c| c[0] >= left - 1e-5 && c[0] <= left + 0.5 + 1e-5 && c[1] >= top - 1e-5 && c[1] <= top + 0.5 + 1e-5));
            // Обход углов тот же, что у грани, иначе кусок смотрел бы внутрь блока.
            let p = piece.map(|w| Vec3::from_array(mix(&positions, w)));
            let turn = (p[1] - p[0]).cross(p[3] - p[0]);
            assert!(turn.z > 0.0);
            area += turn.z;
        }
        assert!((area - 1.0).abs() < 1e-5);
    }

    /// Бок плиты занимает нижнюю половину спрайта: куски только из нижних четвертей.
    #[test]
    fn a_half_face_stays_in_its_quarters() {
        let slab = [[0.0, 0.5], [0.0, 1.0], [1.0, 1.0], [1.0, 0.5]];
        let cut = quarters(&slab);
        assert!(cut.iter().all(|c| c.1 >= 2));
        assert!(cut.iter().any(|c| c.1 == 2) && cut.iter().any(|c| c.1 == 3));
        let corner = [[0.0, 0.0], [0.0, 0.25], [0.25, 0.25], [0.25, 0.0]];
        assert_eq!(quarters(&corner), [(WHOLE, 0)]);
    }

    #[test]
    fn a_piece_blends_the_corners() {
        assert_eq!(WHOLE.map(|w| mix(&FULL, w)), FULL);
        assert!(near(mix(&FULL, shares(0.5, 0.5)), [0.5, 0.5]));
        assert!(near(mix(&FULL, shares(1.0, 0.0)), FULL[1]));
    }
}
