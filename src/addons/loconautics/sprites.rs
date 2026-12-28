//! `PaletteSwapSource`, `PaletteData`, `PaletteColors`: the blocks in every colour, made from the red pictures of
//! the original file when the textures load. The colours and what they look like come from there as well.

use super::palette::{self, Material, Ramp, STANDARD};
use super::{DYES, GRATES, PLAIN, WRAPS};
use crate::balloon::rgba;
use mod_api::serde_json::Value;
use mod_api::{Identifier, ResourceReader, SpriteSourceOutput};
use std::collections::HashMap;

/// The source in `assets/minecraft/atlases/blocks.json`.
pub(crate) const SOURCE: &str = "physblock:loconautics_colors";
const FROM: &str = "red";
/// A sheet of 8 by 8 tiles is cut in 2 by 2 pictures, see [`super::joined`].
const GRID: usize = 2;

type Files<'a> = &'a dyn ResourceReader;

/// All entries of `key` in the files of one of the original's `palette_swap` folders.
fn entries(files: Files<'_>, folder: &str, key: &str) -> Vec<(String, Value)> {
    let mut out = Vec::new();
    for id in files.list("palette_swap/", ".json").into_iter().filter(|id| id.path().starts_with(&format!("palette_swap/{folder}/"))) {
        for text in files.read_stack(&id) {
            let Ok(v) = mod_api::serde_json::from_slice::<Value>(&text) else { continue };
            out.extend(v.get(key).and_then(|v| v.as_object()).into_iter().flatten().map(|(k, v)| (k.clone(), v.clone())));
        }
    }
    out
}

fn ramps(files: Files<'_>, folder: &str) -> HashMap<String, Ramp> {
    let one = |v: &Value| -> Option<Ramp> {
        v.as_array()?.iter().map(|c| c.as_array().filter(|c| c.len() == 3).and_then(|c| Some([c[0].as_i64()? as i32, c[1].as_i64()? as i32, c[2].as_i64()? as i32]))).collect()
    };
    entries(files, folder, folder).into_iter().filter_map(|(k, v)| Some((k, one(&v).filter(|r| palette::valid(r))?))).collect()
}

struct Colors {
    ramps: HashMap<String, Ramp>,
    from: Ramp,
    looks: HashMap<String, Material>,
}

impl Colors {
    fn load(files: Files<'_>) -> Option<Self> {
        let ramps_ = ramps(files, "colors");
        let from = ramps(files, "templates").remove(FROM).or_else(|| ramps_.get(FROM).cloned())?;
        let sets: HashMap<String, Value> = entries(files, "sets", "sets").into_iter().collect();
        let materials: HashMap<String, Material> = entries(files, "materials", "materials").into_iter().map(|(k, v)| (k, Material::read(&v))).collect();
        let assigned = entries(files, "assign", "assign");
        let mut looks = HashMap::new();
        // A set first, then the colours named on their own.
        for of_set in [true, false] {
            for (name, material) in assigned.iter().filter(|(n, _)| n.starts_with('#') == of_set) {
                let Some(m) = material.as_str().and_then(|m| materials.get(m)) else { continue };
                for color in members(&sets, name, 0) {
                    looks.insert(color, m.clone());
                }
            }
        }
        Some(Self { ramps: ramps_, from, looks })
    }

    /// The picture in another colour; `None` when it stays as it is.
    fn paint(&self, picture: &[u8], color: &str) -> Option<Vec<u8>> {
        let to = self.ramps.get(color)?;
        let look = self.looks.get(color).unwrap_or(&STANDARD);
        if color == FROM && *to == self.from && *look == STANDARD {
            return None;
        }
        Some(palette::recolor(picture, &self.from, to, look))
    }
}

/// The colours a name stands for: `#set`, or itself.
fn members(sets: &HashMap<String, Value>, name: &str, deep: u32) -> Vec<String> {
    let Some(set) = name.strip_prefix('#') else { return vec![name.to_owned()] };
    let inner = sets.get(set).and_then(|v| v.as_array()).filter(|_| deep < 8);
    inner.into_iter().flatten().filter_map(|v| v.as_str()).flat_map(|n| members(sets, n, deep + 1)).collect()
}

fn id(text: &str) -> Option<Identifier> {
    Identifier::parse(text).ok()
}

pub(crate) fn answer(event: &mut mod_api::SpriteSourceReadEvent<'_>) {
    if &*event.source != SOURCE {
        return;
    }
    let files = event.resources;
    let file = |path: &str| {
        let bytes = files.read(&id(&format!("loconautics:textures/block/block/{path}.png"))?);
        bytes.and_then(|b| rgba(&b))
    };
    let Some(colors) = Colors::load(files) else {
        eprintln!("physblock: the colours of Loconautics are missing, is its original file there?");
        return;
    };
    let mut out = Vec::new();
    let mut paint = |red: &(usize, usize, Vec<u8>), color: &str, whole: Option<String>, sheet: Option<String>| {
        let (w, h, first) = red;
        let new = colors.paint(first, color);
        if let Some(sheet) = sheet {
            cut(&mut out, &format!("physblock:loconautics/{sheet}"), *w, *h, new.as_ref().unwrap_or(first));
        }
        if let (Some(rgba), Some(sprite)) = (new, whole.and_then(|w| id(&w))) {
            out.push(SpriteSourceOutput::Pixels { sprite, width: *w as u32, height: *h as u32, rgba });
        }
    };
    for kind in GRATES {
        let (one, sheet) = (file(&format!("grate/{FROM}/{kind}")), file(&format!("grate/{FROM}/{kind}_connected")));
        for color in DYES.into_iter().chain([PLAIN]) {
            if let Some(one) = &one {
                paint(one, color, Some(format!("loconautics:block/block/grate/{color}/{kind}")), None);
            }
            if let Some(sheet) = &sheet {
                paint(sheet, color, None, Some(format!("grate/{color}/{kind}")));
            }
        }
    }
    // The bolted casings; the plain metal has pictures of its own. The large cogwheel's model shows the connected
    // sheet of the side as it is.
    for name in ["casing", "cogwheel_side", "cogwheel_side_connected", "opening", "pipe"] {
        let Some(one) = file(&format!("boltedcasing/{FROM}/{name}")) else { continue };
        for color in DYES {
            paint(&one, color, Some(format!("loconautics:block/block/boltedcasing/{color}/{name}")), None);
        }
    }
    if let Some(sheet) = file(&format!("boltedcasing/{FROM}/casing_connected")) {
        for color in DYES {
            paint(&sheet, color, None, Some(format!("bolted/{color}/casing")));
        }
    }
    let wraps = WRAPS.map(|w| (format!("grate/wrap/{w}_connected"), format!("grate/wrap/{w}")));
    let plain = (format!("boltedcasing/{PLAIN}/casing_connected"), format!("bolted/{PLAIN}/casing"));
    for (from, to) in wraps.into_iter().chain([plain]) {
        if let Some((w, h, sheet)) = file(&from) {
            cut(&mut out, &format!("physblock:loconautics/{to}"), w, h, &sheet);
        }
    }
    event.output.extend(out);
}

/// The parts of a connected sheet as sprites `<name>/<number>`.
pub(in crate::addons) fn cut(out: &mut Vec<SpriteSourceOutput>, name: &str, w: usize, h: usize, sheet: &[u8]) {
    let (tw, th) = (w / GRID, h / GRID);
    for n in (0..GRID * GRID).filter(|_| tw > 0 && th > 0) {
        let (x, y) = (n % GRID * tw, n / GRID * th);
        let rgba: Vec<u8> = (y..y + th).flat_map(|row| sheet[(row * w + x) * 4..(row * w + x + tw) * 4].iter().copied()).collect();
        if let Some(sprite) = id(&format!("{name}/{n}")) {
            out.push(SpriteSourceOutput::Pixels { sprite, width: tw as u32, height: th as u32, rgba });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sheet_falls_into_parts() {
        let mut sheet = vec![0u8; 4 * 4 * 4];
        // The part at the lower left: two by two pixels.
        for (x, y) in [(0, 2), (1, 2), (0, 3), (1, 3)] {
            sheet[(y * 4 + x) * 4..][..4].copy_from_slice(&[1, 2, 3, 255]);
        }
        let mut out = vec![];
        cut(&mut out, "physblock:loconautics/grate/red/net", 4, 4, &sheet);
        assert_eq!(out.len(), 4);
        let SpriteSourceOutput::Pixels { sprite, width: 2, height: 2, rgba } = &out[2] else { panic!("{out:?}") };
        assert_eq!(sprite.to_string(), "physblock:loconautics/grate/red/net/2");
        assert_eq!(rgba[..], [1, 2, 3, 255].repeat(4));
    }

    #[test]
    fn sets_name_colours_and_other_sets() {
        let sets = HashMap::from([("dyes".to_owned(), mod_api::serde_json::json!(["red", "blue"])), ("all".to_owned(), mod_api::serde_json::json!(["#dyes", "zinc"]))]);
        assert_eq!(members(&sets, "#all", 0), ["red", "blue", "zinc"]);
        assert_eq!(members(&sets, "pink", 0), ["pink"]);
        assert!(members(&sets, "#none", 0).is_empty());
    }
}
