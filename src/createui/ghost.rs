//! Translucent placement hints. Instance tint does not affect untinted faces.
//! Resolve the active resource pack once, at setup/reload, without copying assets.
use super::{DVec3, IVec3, kinetics, to_world};
use mod_api::{ClientHost, Identifier, PackType, PipelineBlend, PipelineQuad, PipelineTexture, RenderPipeline, RenderPipelineRef, WorldDepth, WorldDrawContext, serde_json::Value};
use std::sync::Mutex;

const CREATE_MODELS: &[&str] = &[
    "shaft", "shaft_half", "cogwheel", "large_cogwheel", "creative_motor/block",
    "creative_motor/block_vertical", "piston_extension_pole", "gantry_shaft/block_middle",
    "mechanical_roller/block", "white_sail", "sail_frame",
];
const AERONAUTICS_MODELS: &[&str] = &[
    "wooden_propeller/block", "wooden_propeller/propeller", "wooden_propeller/propeller_reversed",
    "andesite_propeller/block", "andesite_propeller/propeller", "andesite_propeller/propeller_reversed",
];

fn model_keys() -> impl Iterator<Item = (&'static str, String)> {
    CREATE_MODELS.iter().map(|path| ("create", (*path).to_owned()))
        .chain(AERONAUTICS_MODELS.iter().map(|path| ("aeronautics", (*path).to_owned())))
        .chain([("simulated", "symmetric_sail/block".to_owned())])
        .chain(crate::portable::COLORS.iter().map(|c| ("simulated", format!("{c}_nameplate_single"))))
        .chain(["side", "corner"].into_iter().flat_map(|t| ["", "_r90", "_r180", "_r270"].map(|r| ("createaddition", format!("stator/block_{t}{r}")))))
}

const SPRITES: &[&str] = &[
    "create:block/axis", "create:block/axis_top", "create:block/cogwheel_axis",
    "create:block/cogwheel", "create:block/large_cogwheel", "create:block/creative_casing",
    "create:block/creative_motor", "create:block/flap_display_front", "minecraft:block/piston_side",
    "create:block/pole_end", "create:block/gantry_shaft", "create:block/roller_casing",
    "create:block/sail/canvas_white", "create:block/sail/frame",
    "aeronautics:block/propeller_wood", "aeronautics:block/propeller",
    "simulated:block/symmetric_sail/side_white",
    "simulated:block/nameplate/white_nameplate",
    "simulated:block/nameplate/orange_nameplate",
    "simulated:block/nameplate/magenta_nameplate",
    "simulated:block/nameplate/light_blue_nameplate",
    "simulated:block/nameplate/yellow_nameplate",
    "simulated:block/nameplate/lime_nameplate",
    "simulated:block/nameplate/pink_nameplate",
    "simulated:block/nameplate/gray_nameplate",
    "simulated:block/nameplate/light_gray_nameplate",
    "simulated:block/nameplate/cyan_nameplate",
    "simulated:block/nameplate/purple_nameplate",
    "simulated:block/nameplate/blue_nameplate",
    "simulated:block/nameplate/brown_nameplate",
    "simulated:block/nameplate/green_nameplate",
    "simulated:block/nameplate/red_nameplate",
    "simulated:block/nameplate/black_nameplate",
    "createaddition:block/stator/block",
];
fn pipeline(i: usize) -> Identifier {
    Identifier::parse(&format!("physblock:placement_preview_{i}")).unwrap()
}
pub(crate) fn register(e: &mut mod_api::RegisterRenderPipelinesEvent<'_>) {
    for (i, sprite) in SPRITES.iter().enumerate() {
        e.pipelines.push(RenderPipeline::new(pipeline(i), Identifier::parse("physblock:placement_preview").unwrap(),
            PipelineBlend::Translucent, WorldDepth::Tested)
            .textured(PipelineTexture::Sprite(Identifier::parse(sprite).unwrap())).optional());
    }
}

struct Face {
    corners: [[f32;3];4],
    normal: [f32;3],
    uv: [[f32;2];4],
    sprite: usize,
}
struct Resources {
    models: Vec<(String, Vec<Face>)>,
    pipes: Vec<Option<RenderPipelineRef>>,
}
static CACHE: Mutex<Option<Resources>> = Mutex::new(None);

fn read(bytes: &[u8]) -> Option<Value> {
    if bytes.len()>131072 { return None; }
    mod_api::serde_json::from_slice(bytes).ok()
}

/// A model that only gives its parent other textures.
fn inherit(mut model: Value, parent: impl Fn(&str) -> Option<Value>) -> Option<Value> {
    if model.get("elements").is_some() { return Some(model); }
    model["elements"] = parent(model["parent"].as_str()?)?["elements"].take();
    Some(model)
}

fn parse(model: &Value) -> Option<Vec<Face>> {
    let elems = model["elements"].as_array()?;
    if elems.is_empty() || elems.len() > 96 { return None; }
    let mut faces = vec![];
    use crate::ponder::belt::{face_geometry,nums};
    for e in elems {
        let from = nums(&e["from"], -16., 32.)?;
        let to = nums(&e["to"], -16., 32.)?;
        let (pivot,m) = if let Some(r) = e.get("rotation") {
            if r["rescale"].as_bool() == Some(true) { return None; }
            let axis = ["x","y","z"].iter().position(|v| r["axis"].as_str() == Some(*v))?;
            (nums::<3>(&r["origin"],-16.,32.)?, kinetics::rot(axis,r["angle"].as_f64()? as f32))
        } else { ([0.;3],kinetics::rot(0,0.)) };
        let turn = |p: [f32;3]| m.map(|row| row[0]*p[0]+row[1]*p[1]+row[2]*p[2]);
        for (side,f) in e["faces"].as_object()? {
            let (normal,mut corners) = face_geometry(side,from,to)?;
            let [u,v,s,t] = nums::<4>(&f["uv"], -32., 48.)?.map(|x| x/16.);
            let key = f["texture"].as_str()?.strip_prefix('#')?;
            let tex = model["textures"][key].as_str()?;
            let sprite = SPRITES.iter().position(|id| *id==tex || id.strip_prefix("minecraft:")==Some(tex))?;
            let rotation = f["rotation"].as_u64().unwrap_or(0);
            if !matches!(rotation,0|90|180|270) { return None; }
            corners.rotate_right((rotation/90) as usize);
            let corners = corners.map(|p| {
                let d = turn(std::array::from_fn(|i| p[i]-pivot[i]));
                std::array::from_fn(|i| (d[i]+pivot[i])/16.-0.5)
            });
            faces.push(Face { normal:turn(normal),corners,uv:[[u,v],[u,t],[s,t],[s,v]],sprite });
        }
    }
    (!faces.is_empty()).then_some(faces)
}

pub(crate) fn resolve(h:&dyn ClientHost) {
    let pipes = (0..SPRITES.len()).map(|i|h.render_assets().render_pipeline(&pipeline(i)).ok()).collect();
    let models = model_keys().filter_map(|(ns, name)| {
        let load = |key: &str| {
            let (ns, path) = key.split_once(':')?;
            read(&h.resource(PackType::ClientResources, &Identifier::parse(&format!("{ns}:models/{path}.json")).ok()?)?)
        };
        let key = format!("{ns}:block/{name}");
        let faces = parse(&inherit(load(&key)?, load)?)?;
        Some((key, faces))
    }).collect();
    *CACHE.lock().unwrap_or_else(|e|e.into_inner()) = Some(Resources { models,pipes });
}

// Same breathing amplitude as the original preview; let a little more of
// the surface behind it show through. Only the placement pipeline sees this.
/// `TransparentGhostBlockRenderer`: призрак чуть меньше блока.
pub(super) const SCALE: f32 = 0.85;

/// `GhostBlocks.getBreathingAlpha` × 0.75 в момент `ms`: белый с прозрачностью.
pub(super) fn breathing(ms: u128) -> u32 {
    let at = (ms % 2500) as f64 / 2500.0 * std::f64::consts::TAU;
    let alpha = (0.55 - 0.2 * at.cos()) * 0.75;
    ((alpha * 255.0) as u32) << 24 | 0x00ff_ffff
}

pub(super) fn now() -> u32 {
    breathing(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis()))
}

pub(super) fn draw(out:&mut dyn WorldDrawContext,name:&str,frame:&(DVec3,[DVec3;3]),pos:IVec3,
                   x:i32,y:i32,camera:DVec3) -> bool {
    let guard=CACHE.lock().unwrap_or_else(|e|e.into_inner());
    let Some(resources)=guard.as_ref() else {return false};
    let Some((_,faces))=resources.models.iter().find(|(path,_)|path==name) else {return false};
    if faces.iter().any(|f| resources.pipes[f.sprite].is_none()) {return false;}
    let matrix=kinetics::turn_matrix(x,y);
    let center=to_world(frame,pos.as_dvec3()+0.5);
    let rotate=|v:[f32;3]| {
        let r=matrix.map(|row| (row[0]*v[0]+row[1]*v[1]+row[2]*v[2]) as f64);
        frame.1[0]*r[0]+frame.1[1]*r[1]+frame.1[2]*r[2]
    };
    let mut batch=Vec::with_capacity(faces.len());
    let color = now();
    for face in faces {
        let points=face.corners.map(|v|center+rotate(v.map(|x| x*SCALE)));
        let n=rotate(face.normal);
        if n.dot(camera-points[0])<=0. { continue; }
        let depth=points.iter().map(|p|p.distance_squared(camera)).sum::<f64>();
        let quad=PipelineQuad::new(points.map(|p|p.to_array()),face.uv,color);
        batch.push((depth,face.sprite,quad));
    }
    let u=out.usage();
    if batch.len()>u.quad_capacity.saturating_sub(u.quads) as usize {return false;}
    batch.sort_by(|a,b| b.0.total_cmp(&a.0));
    let mut submitted=false;
    for (_,i,quad) in batch {
        if out.pipeline_quads(resources.pipes[i].unwrap(),&[quad]).is_err() { return submitted; }
        submitted=true;
    }
    submitted
}

#[cfg(test)]
#[test]
#[ignore = "requires original model fixtures"]
fn placement_preview_resolves_original_faces() {
    let root = std::path::PathBuf::from(std::env::var_os("PB_PONDER_BELT_FIXTURES").unwrap());
    for name in CREATE_MODELS {
        let path=root.join(format!("models/block/{name}.json"));
        if !path.exists() { continue; }
        let mesh=read(&std::fs::read(path).unwrap()).and_then(|m| parse(&m)).unwrap_or_else(||panic!("preview {name}"));
        assert!(mesh.iter().all(|f|f.corners.iter().flatten().all(|n|n.is_finite())));
    }
}

#[cfg(test)]
#[test]
fn ghost_breathes_like_catnip() {
    assert_eq!(breathing(0) >> 24, 66);
    assert_eq!(breathing(1250) >> 24, 143);
    assert_eq!(breathing(2500), breathing(0));
}
