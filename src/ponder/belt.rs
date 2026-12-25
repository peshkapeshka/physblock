//! Scene-local belts, using the GUI atlas for all uncased straight runs. Create 6.0.10-280 (MIT)
//! BeltRenderer, Cogwheel/kinetic rotation and Catnip's SpriteShift behave
//! as in the checked source. The exact model JSONs and texture are read out
//! of the pinned (passive) resource stack at scene load, never copied here.
//! Native Scene accepts GUI-atlas UVs only. Using terrain_model here would
//! put the texture in the wrong atlas as in the old Deployer preview.
use crate::kinetics::{self, Belt};
use mod_api::serde_json::Value;
use mod_api::{BlockEntityDrawContext, ClientHost, Identifier, PackType, SceneView};
use sha2::{Digest, Sha256};

pub(super) const ATLAS_SCROLL: &str = "physblock:ponder/vertical_belt_scroll";
const SOURCE: &str = "create:block/belt_scroll";
const SCROLL_PNG: &str = "create:textures/block/belt_scroll.png";
const SCROLL_HASH: &str = "bb3625a15e8d128c235a725e51f3a1147122ab656008d1c3afa19d07884d20d3";
type DigestSpec = (&'static str, &'static str);
const MODELS: [DigestSpec; 6] = [
    (
        "create:block/belt/start",
        "344e5fc29da67560127c956b2a506801ea87766866fe1b50cb1d473ef554ca22",
    ),
    (
        "create:block/belt/start_bottom",
        "5c548a608177e678bfb2a301084bfed619672d54ca3eb0fbdb0cfb21579b2658",
    ),
    (
        "create:block/belt/middle",
        "afcc5b7c4d980a30e3bacfe579640106af87ae4f29fe60654f02870b69ce28ba",
    ),
    (
        "create:block/belt/middle_bottom",
        "31dddc4d6de022455b7894754729bb54c7d43491d2642d78b8675394596a29e7",
    ),
    (
        "create:block/belt/end",
        "585c44d9ee53e349040fc22916a017b80aab6a1bc3b0e5c152040eeff53b5e4b",
    ),
    (
        "create:block/belt/end_bottom",
        "c0319d240a194c168e679eb116306224e3a355d3a825f569aea7f3288cef0756",
    ),
];

#[derive(Clone, Copy, Debug, PartialEq)]
struct Face {
    outward: [f32; 3],
    corners: [[f32; 3]; 4],
    uv: [f32; 4],
}
#[derive(Clone)]
pub(crate) struct Art {
    shapes: [Vec<Face>; 6],
}

fn original(bytes: &[u8], sha: &str) -> bool {
    bytes.len() <= 16_384 && format!("{:x}", Sha256::digest(bytes)) == sha
}

pub(crate) fn nums<const N: usize>(v: &Value, low: f32, high: f32) -> Option<[f32; N]> {
    let a = v.as_array()?;
    if a.len() != N {
        return None;
    }
    let mut out = [0.; N];
    for (i, n) in a.iter().enumerate() {
        let n = n.as_f64()? as f32;
        if !(low..=high).contains(&n) {
            return None;
        }
        out[i] = n;
    }
    Some(out)
}

// Vanilla FaceBakery's top-left, bottom-left, bottom-right, top-right outside
// order. Native quad uses that same UV order. A cyclic rotation preserves
// winding while implementing BlockFaceUV's clockwise quarter-turns.
pub(crate) fn face_geometry(side: &str, f: [f32; 3], t: [f32; 3]) -> Option<([f32; 3], [[f32; 3]; 4])> {
    let [x, y, z] = f;
    let [x1, y1, z1] = t;
    Some(match side {
        "down" => (
            [0., -1., 0.],
            [[x, y, z1], [x, y, z], [x1, y, z], [x1, y, z1]],
        ),
        "up" => (
            [0., 1., 0.],
            [[x, y1, z], [x, y1, z1], [x1, y1, z1], [x1, y1, z]],
        ),
        "north" => (
            [0., 0., -1.],
            [[x1, y1, z], [x1, y, z], [x, y, z], [x, y1, z]],
        ),
        "south" => (
            [0., 0., 1.],
            [[x, y1, z1], [x, y, z1], [x1, y, z1], [x1, y1, z1]],
        ),
        "west" => (
            [-1., 0., 0.],
            [[x, y1, z], [x, y, z], [x, y, z1], [x, y1, z1]],
        ),
        "east" => (
            [1., 0., 0.],
            [[x1, y1, z1], [x1, y, z1], [x1, y, z], [x1, y1, z]],
        ),
        _ => return None,
    })
}

fn decode(bytes: &[u8], bottom: bool) -> Option<Vec<Face>> {
    let json: Value = mod_api::serde_json::from_slice(bytes).ok()?;
    if json["parent"].as_str()? != "block/block" {
        return None;
    }
    let (slot, sprite) = if bottom {
        ("1", "create:block/belt_offset")
    } else {
        ("0", "create:block/belt")
    };
    if json["textures"].as_object()?.len() != 1 || json["textures"][slot].as_str()? != sprite {
        return None;
    }
    let elements = json["elements"].as_array()?;
    if !(1..=4).contains(&elements.len()) {
        return None;
    }
    let mut result = Vec::new();
    for elem in elements {
        let f = nums::<3>(&elem["from"], -1., 17.)?;
        let t = nums::<3>(&elem["to"], -1., 17.)?;
        if (0..3).any(|i| f[i] >= t[i]) {
            return None;
        }
        // A few original elements explicitly encode an identity rotation.
        // Anything else needs the real FaceBakery path and is not admitted.
        if let Some(rotation) = elem.get("rotation")
            && (rotation["angle"].as_f64()? != 0. || rotation.get("rescale").is_some())
        {
            return None;
        }
        for (name, face) in elem["faces"].as_object()? {
            if face
                .as_object()?
                .keys()
                .any(|k| !matches!(k.as_str(), "texture" | "uv" | "rotation"))
            {
                return None;
            }
            if face["texture"].as_str()?.strip_prefix('#')? != slot {
                return None;
            }
            let uv = nums::<4>(&face["uv"], 0., 16.)?;
            let turn = match face.get("rotation") {
                None => 0,
                Some(v) => match v.as_u64()? {
                    90 => 1,
                    180 => 2,
                    270 => 3,
                    0 => 0,
                    _ => return None,
                },
            };
            let (outward, mut corners) = face_geometry(name, f, t)?;
            corners.rotate_right(turn);
            result.push(Face {
                outward,
                corners: corners.map(|v| v.map(|c| c / 16.)),
                uv,
            });
        }
    }
    (!result.is_empty() && result.len() <= 24).then_some(result)
}

impl Art {
    pub(crate) fn create(h: &dyn ClientHost) -> Option<Self> {
        Self::read(|path| h.resource(PackType::ClientResources, &Identifier::parse(path).ok()?))
    }

    fn read(mut resource: impl FnMut(&str) -> Option<Vec<u8>>) -> Option<Self> {
        if !original(&resource(SCROLL_PNG)?, SCROLL_HASH) {
            return None;
        }
        let mut shapes = Vec::with_capacity(MODELS.len());
        for (i, (path, sha)) in MODELS.iter().enumerate() {
            let model = path.strip_prefix("create:")?;
            let bytes = resource(&format!("create:models/{model}.json"))?;
            if !original(&bytes, sha) {
                return None;
            }
            shapes.push(decode(&bytes, i % 2 == 1)?);
        }
        Some(Self {
            shapes: shapes.try_into().ok()?,
        })
    }
}

fn authored_uv(uv: [f32; 4], scroll: f32) -> [f32; 4] {
    // Catnip moves the original V distance in atlas units. A physical
    // 16×32 target converts this to original V/2, then adds the supplied
    // fractional scroll uniformly. No wrapping into adjacent GUI sprites.
    [
        uv[0],
        uv[1] * 0.5 + 16. * scroll,
        uv[2],
        uv[3] * 0.5 + 16. * scroll,
    ]
}

fn faces_camera(view: SceneView, normal: [f32; 3]) -> bool {
    let (sy, cy) = view.yaw.to_radians().sin_cos();
    let (sp, cp) = view.pitch.to_radians().sin_cos();
    normal[0] * cp * sy + normal[1] * sp - normal[2] * cp * cy > 0.0
}

pub(super) fn draw(
    out: &mut dyn BlockEntityDrawContext,
    art: &Art,
    belt: Belt,
    at: [i32; 3],
    view: SceneView,
    degrees: f32,
    slide: [f32; 3],
) -> bool {
    if belt.diagonal() || belt.casing {
        return false;
    }
    let mut ok = true;

    let m = kinetics::belt_orient(&belt);
    let turn = |v: [f32; 3]| m.map(|column| (0..3).map(|i| column[i] * v[i]).sum::<f32>());
    out.push();
    if slide != [0.; 3] {
        out.translate(slide);
    }
    // Native Scene's regular BE quad has no cull bit. Use the same
    // scene projection's depth basis and the original solid outward faces.
    for (model, _, bottom, (_, target)) in kinetics::belt_parts(&belt) {
        let Some(index) = MODELS.iter().position(|(id, _)| *id == model) else {
            ok = false;
            break;
        };
        if target != SOURCE {
            ok = false;
            break;
        }
        let shift = kinetics::belt_scroll(&belt, degrees / 0.3, 1., bottom);
        for face in &art.shapes[index] {
            if !faces_camera(view, turn(face.outward)) {
                continue;
            }
            let corners = face
                .corners
                .map(|p| turn(p.map(|v| v - 0.5)).map(|v| v + 0.5));
            ok &= out.quad(
                ATLAS_SCROLL,
                corners,
                authored_uv(face.uv, shift),
                0xff_ff_ff,
            );
        }
    }
    if belt.has_pulley() {
        ok &= pulley(out, belt, at, degrees);
    }
    out.pop();
    ok
}

fn pulley(out: &mut dyn BlockEntityDrawContext, belt: Belt, at: [i32; 3], degrees: f32) -> bool {
    let Some(key) = crate::create::model_ref(kinetics::BELT_PULLEY) else {
        return false;
    };
    let a = belt.rotation_axis();
    let mut unit = [0.; 3];
    unit[a] = 1.;
    let p = kinetics::phase(
        kinetics::Kind::Shaft,
        a,
        rapier3d_f64::glamx::IVec3::from_array(at),
    );
    out.push();
    out.rotate_about(unit, degrees + p, [0.5; 3]);
    for (i, turn) in kinetics::belt_pulley_steps(&belt) {
        let mut v = [0.; 3];
        v[i] = 1.;
        out.rotate_about(v, turn, [0.5; 3]);
    }
    let ok = out.model(key, u32::MAX).is_ok();
    out.pop();
    ok
}

// ───────────────────────── любые прокручиваемые модели ─────────────────────────

/// Грань модели: свой спрайт, углы в блоках, UV в шестнадцатых.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Side {
    sprite: String,
    corners: [[f32; 3]; 4],
    uv: [f32; 4],
}
type Shapes = Vec<(mod_api::ModelRef, Vec<Side>)>;
static SHAPES: std::sync::Mutex<Shapes> = std::sync::Mutex::new(Vec::new());

/// Модель со всеми родителями: текстуры и элементы (`BlockModel`).
fn flat(read: &mut dyn FnMut(&str) -> Option<Vec<u8>>, name: &str) -> Option<Vec<Side>> {
    let mut textures = std::collections::BTreeMap::new();
    let mut elements = None;
    let mut next = Some(name.to_owned());
    for _ in 0..16 {
        let Some(id) = next.take() else { break };
        let (ns, path) = id.split_once(':').unwrap_or(("minecraft", &id));
        let v: Value = mod_api::serde_json::from_slice(&read(&format!("{ns}:models/{path}.json"))?).ok()?;
        for (k, t) in v["textures"].as_object().into_iter().flatten() {
            if let Some(t) = t.as_str() {
                textures.entry(k.clone()).or_insert_with(|| t.to_owned());
            }
        }
        if elements.is_none() && v["elements"].is_array() {
            elements = Some(v["elements"].clone());
        }
        next = v["parent"].as_str().map(str::to_owned);
    }
    let sprite = |key: &str| {
        let mut k = key.to_owned();
        for _ in 0..8 {
            match k.strip_prefix('#') {
                Some(r) => k = textures.get(r)?.clone(),
                None => return Some(k),
            }
        }
        None
    };
    let mut out = Vec::new();
    for e in elements?.as_array()? {
        let (f, t) = (nums::<3>(&e["from"], -32., 48.)?, nums::<3>(&e["to"], -32., 48.)?);
        let turn = e.get("rotation").and_then(|r| {
            let o = nums::<3>(&r["origin"], -32., 48.)?;
            let axis = ["x", "y", "z"].iter().position(|a| r["axis"].as_str() == Some(a))?;
            Some((o, axis, (r["angle"].as_f64()? as f32).to_radians(), r["rescale"].as_bool() == Some(true)))
        });
        for (side, face) in e["faces"].as_object()? {
            let (_, mut corners) = face_geometry(side, f, t)?;
            corners.rotate_right((face["rotation"].as_u64().unwrap_or(0) / 90 % 4) as usize);
            if let Some((o, axis, angle, rescale)) = turn {
                let (j, k) = ((axis + 1) % 3, (axis + 2) % 3);
                let (sin, cos) = angle.sin_cos();
                let grow = if rescale { 1. / cos } else { 1. };
                for c in &mut corners {
                    let (a, b) = ((c[j] - o[j]) * grow, (c[k] - o[k]) * grow);
                    c[j] = o[j] + a * cos - b * sin;
                    c[k] = o[k] + a * sin + b * cos;
                }
            }
            // Без `uv` грань берёт свои координаты (`BlockElement.uvsByFace`).
            let uv = match nums::<4>(&face["uv"], -16., 32.) {
                Some(uv) => uv,
                None => match side.as_str() {
                    "down" => [f[0], 16. - t[2], t[0], 16. - f[2]],
                    "up" => [f[0], f[2], t[0], t[2]],
                    "north" => [16. - t[0], 16. - t[1], 16. - f[0], 16. - f[1]],
                    "south" => [f[0], 16. - t[1], t[0], 16. - f[1]],
                    "west" => [f[2], 16. - t[1], t[2], 16. - f[1]],
                    _ => [16. - t[2], 16. - t[1], 16. - f[2], 16. - f[1]],
                },
            };
            out.push(Side { sprite: sprite(face["texture"].as_str()?)?, corners: corners.map(|c| c.map(|v| v / 16.)), uv });
        }
    }
    Some(out)
}
/// Спрайты, которые рендеры мода прокручивают или подменяют.
fn moving(sprite: &str) -> bool {
    let s = sprite.strip_prefix("create:block/").unwrap_or("");
    matches!(s, "belt" | "belt_offset" | "belt_diagonal" | "crafter_thingies" | "blaze_burner_flame" | "belt/brass_belt_casing") || s.ends_with("_pulley_coil") || s.ends_with("_pulley_belt") || s.starts_with("bogey/belt")
}
pub(super) fn bake(h: &dyn ClientHost) {
    let mut read = |id: &str| h.resource(PackType::ClientResources, &Identifier::parse(id).ok()?);
    let mut out: Shapes = Vec::new();
    for name in kinetics::EXTRA_MODELS.iter().filter(|n| n.starts_with("create:")) {
        if let Some(m) = crate::create::model_ref(name)
            && let Some(s) = flat(&mut read, name)
            && s.iter().any(|f| moving(&f.sprite))
        {
            out.push((m, s));
        }
    }
    *SHAPES.lock().unwrap_or_else(|e| e.into_inner()) = out;
}
/// Имя прокручиваемого спрайта в атласе интерфейса (`assets/minecraft/atlases/blocks.json`).
fn atlas_name(target: &str) -> std::borrow::Cow<'_, str> {
    match target.strip_prefix("create:block/") {
        Some(s) if s.ends_with("scroll") => format!("physblock:ponder/scroll/{s}").into(),
        _ => target.into(),
    }
}
pub(super) fn scrolled(d: &mut dyn BlockEntityDrawContext, model: mod_api::ModelRef, s: &mod_api::TerrainUvShift<'_>) -> bool {
    let sides = {
        let g = SHAPES.lock().unwrap_or_else(|e| e.into_inner());
        match g.iter().find(|x| x.0 == model) {
            Some(x) => x.1.clone(),
            None => return false,
        }
    };
    let target = atlas_name(s.target_sprite);
    for f in &sides {
        let (sprite, uv) = if f.sprite == s.source_sprite {
            let [a, b] = s.scale;
            let [x, y] = s.offset;
            (&*target, [f.uv[0] * a + 16. * x, f.uv[1] * b + 16. * y, f.uv[2] * a + 16. * x, f.uv[3] * b + 16. * y])
        } else {
            (f.sprite.as_str(), f.uv)
        };
        d.quad(sprite, f.corners, uv, 0xff_ff_ff);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gui_uses_one_shifted_half_window_of_the_exact_whole_texture() {
        let raw = [0., 0., 16., 16.];
        assert_eq!(authored_uv(raw, 0.), [0., 0., 16., 8.]);
        assert_eq!(authored_uv(raw, 0.25), [0., 4., 16., 12.]);
        assert_eq!(authored_uv(raw, 0.5), [0., 8., 16., 16.]);
        let def: Value = mod_api::serde_json::from_str(include_str!(
            "../../assets/minecraft/atlases/blocks.json"
        ))
        .unwrap();
        let a = def["sources"]
            .as_array()
            .unwrap()
            .iter()
            .find(|node| node["resource"] == SOURCE)
            .unwrap();
        assert_eq!(a["type"], "minecraft:unstitch");
        assert_eq!(a["regions"][0]["sprite"], ATLAS_SCROLL);
        assert_eq!(a["regions"][0]["width"], a["divisor_x"]);
        assert_eq!(a["regions"][0]["height"], a["divisor_y"]);
    }

    #[test]
    fn rotated_face_preserves_winding_and_culling_is_in_native_view_coordinates() {
        let view = SceneView::new([3.5, 2., 3.5], 325., 35., 30.);
        assert!(faces_camera(view, [-1., 0., 0.]));
        assert!(!faces_camera(view, [1., 0., 0.]));
        assert!(faces_camera(view, [0., 1., 0.]));
        let (_, mut c) = face_geometry("up", [0.; 3], [16.; 3]).unwrap();
        c.rotate_right(1);
        assert_eq!(c[0], [16., 16., 0.]);
        assert_eq!(c[1], [0., 16., 0.]);
    }

    #[derive(Default)]
    struct Submit {
        quads: Vec<([[f32; 3]; 4], [f32; 4])>,
        depth: i32,
        has_sprite: bool,
    }
    impl BlockEntityDrawContext for Submit {
        fn push(&mut self) {
            self.depth += 1;
        }
        fn pop(&mut self) {
            self.depth -= 1;
        }
        fn quad(&mut self, id: &str, corners: [[f32; 3]; 4], uv: [f32; 4], tint: u32) -> bool {
            assert_eq!((id, tint), (ATLAS_SCROLL, 0xff_ff_ff));
            assert!(uv.into_iter().all(|u| (0. ..=16.).contains(&u)));
            assert_eq!(self.depth, 1);
            if self.has_sprite {
                self.quads.push((corners, uv));
            }
            self.has_sprite
        }
    }

    #[test]
    #[ignore = "requires exact original Create passive model art fixture"]
    fn middle_segment_submits_original_geometry_once_and_moves_uv_in_shared_scene() {
        let dir = std::path::PathBuf::from(std::env::var_os("PB_PONDER_BELT_FIXTURES").unwrap());
        let art =
            Art::read(|id| std::fs::read(dir.join(id.strip_prefix("create:")?)).ok()).unwrap();
        let middle = kinetics::parse_belt(
            "create:belt[casing=false,facing=east,part=middle,slope=vertical]",
        )
        .unwrap();
        let view = SceneView::new([3.5, 2., 3.5], 325., 35., 30.);
        let frame = |t, has_sprite| {
            let mut out = Submit {
                has_sprite,
                ..Submit::default()
            };
            let ok = draw(&mut out, &art, middle, [3, 1, 6], view, -32. * 0.3 * t as f32, [0.; 3]);
            assert_eq!(out.depth, 0);
            (out.quads, ok)
        };
        let (a, ok) = frame(0, true);
        assert!(ok && !a.is_empty());
        let (b, ok) = frame(5, true);
        assert!(ok);
        assert_eq!(a.len(), b.len());
        for ((p, u), (q, v)) in a.into_iter().zip(b) {
            assert_eq!(p, q);
            assert_eq!((u[0], u[2]), (v[0], v[2]));
            assert!((v[1] - u[1] - (32. * 5. / 504. * 8.)).abs() < 1e-6);
        }
        let horizontal = kinetics::parse_belt("create:belt[casing=false,facing=east,part=middle,slope=horizontal]").unwrap();
        let mut sample = Submit { has_sprite: true, ..Submit::default() };
        assert!(draw(&mut sample,&art,horizontal,[2,1,1],view,-32.*0.3*60.,[0.;3]));
        assert!(!sample.quads.is_empty());
        assert_eq!(sample.depth,0);
        let (none, ok) = frame(5, false);
        assert!(!ok && none.is_empty());
    }

    #[test]
    #[ignore = "requires exact original Create passive model art fixture"]
    fn pinned_six_partials_and_whole_sheet_are_used_and_bad_sources_are_refused() {
        let dir = std::path::PathBuf::from(std::env::var_os("PB_PONDER_BELT_FIXTURES").unwrap());
        let read = |id: &str| std::fs::read(dir.join(id.strip_prefix("create:")?)).ok();
        let art = Art::read(read).expect("original pinned six partials, original scroll pixels");
        assert_eq!(art.shapes.map(|faces| faces.len()), [17, 8, 7, 7, 17, 8]);
        assert!(
            Art::read(|id| {
                let mut bytes = read(id)?;
                if id == SCROLL_PNG {
                    bytes[25] ^= 1;
                }
                Some(bytes)
            })
            .is_none()
        );
        assert!(
            Art::read(|id| if id.ends_with("middle_bottom.json") {
                None
            } else {
                read(id)
            })
            .is_none()
        );
    }
}
