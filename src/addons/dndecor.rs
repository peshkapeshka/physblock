//! Create: Design n' Decor by BBB (DrMangoTea, LopyLuna, Pepa; code MIT), commit f022793. The plain blocks are data
//! that `tools/import_design_n_decor.py` writes; here are their connected textures. Pictures, models and texts are
//! All Rights Reserved and come from the original file.

use super::Addon;
use super::loconautics::joined::{Context, context, omni, tile};
use crate::balloon::rgba;
use mod_api::{BlockAndTintGetter, FaceSpritePicker, Identifier, PickedFace, SpritePick};
use rapier3d_f64::glamx::IVec3;
use std::sync::Arc;

pub(crate) const ADDON: Addon = Addon { id: "dndecor", namespace: "dndecor" };
/// The source in `assets/minecraft/atlases/blocks.json`: the big sheets cut in four.
pub(crate) const SOURCE: &str = "physblock:dndecor_sheets";

const DYES: [&str; 16] = [
    "white", "orange", "magenta", "light_blue", "yellow", "lime", "pink", "gray", "light_gray", "cyan", "purple", "blue", "brown", "green", "red", "black",
];
/// `DnDecorStoneTypes`
const STONES: [&str; 9] = ["stone", "packed_mud", "amethyst", "netherrack", "basalt", "blackstone", "weathered_limestone", "gabbro", "dolomite"];

/// Blocks with one picture on all sides that joins on all sides (`EncasedCTBehaviour`): the block, the picture.
fn plain() -> Vec<(String, String)> {
    let mut all: Vec<(String, String)> = ["zinc_checker_tiles", "dark_metal_plating", "stone_metal", "small_deepslate_tiles"].map(|n| (n.to_owned(), n.to_owned())).into();
    for c in DYES {
        all.push((format!("{c}_dark_metal_plating"), format!("dark_metal/{c}")));
        all.extend(["stone_metal", "small_deepslate_tiles"].map(|n| (format!("{c}_{n}"), format!("{n}/{c}"))));
    }
    all
}

fn stone(stone: &str, what: &str) -> String {
    format!("palettes/stone_types/{what}/{stone}_cut_{what}")
}

/// The pictures whose `_connected` sheet has 8 by 8 tiles.
fn big() -> Vec<String> {
    let mut all: Vec<String> = plain().into_iter().map(|(_, art)| art).collect();
    all.extend(["industrial_plating_block".to_owned(), "industrial_plating_block_side".to_owned()]);
    all.extend(STONES.map(|s| stone(s, "cap")));
    all
}

pub(crate) fn answer(event: &mut mod_api::SpriteSourceReadEvent<'_>) {
    if &*event.source != SOURCE {
        return;
    }
    let mut out = vec![];
    for art in big() {
        let sheet = Identifier::parse(&format!("dndecor:textures/block/{art}_connected.png")).ok().and_then(|id| event.resources.read(&id)).and_then(|b| rgba(&b));
        if let Some((w, h, sheet)) = sheet {
            super::loconautics::sprites::cut(&mut out, &format!("physblock:dndecor/{art}"), w, h, &sheet);
        }
    }
    event.output.extend(out);
}

pub(crate) fn register(r: &mut dyn mod_api::Registrar) {
    for s in STONES {
        crate::decor::register_pillar(r, &format!("dndecor:{s}_pillar"));
    }
}

pub(crate) fn register_pickers(event: &mut mod_api::RegisterFaceSpritePickersEvent<'_>) {
    let face = |art: &str| format!("dndecor:block/{art}");
    // The picture and the four parts of its sheet.
    let whole = |art: &str| std::iter::once(face(art)).chain((0..4).map(|q| format!("physblock:dndecor/{art}/{q}"))).collect::<Vec<_>>();
    let mut add = |how: Joined, block: &str, sprites: Vec<String>| event.pickers.register(Arc::new(how), vec![format!("dndecor:{block}")], sprites);
    for (block, art) in plain() {
        add(Joined::Whole, &block, whole(&art));
    }
    let plating = [whole("industrial_plating_block"), whole("industrial_plating_block_side")].concat();
    add(Joined::Whole, "industrial_plating_block", plating);
    for s in STONES {
        let with = |side: String| [whole(&stone(s, "cap")), vec![face(&side), face(&format!("{side}_connected"))]].concat();
        add(Joined::Layered, &format!("layered_{s}"), with(stone(s, "layered")));
        add(Joined::Pillar, &format!("{s}_pillar"), with(stone(s, "pillar")));
    }
}

/// Which of Create's behaviours a block has. Sprites 0 and 5 are pictures with a big sheet in the four after them;
/// for the stones 5 is the side and 6 its small sheet.
#[derive(Clone, Copy, PartialEq)]
enum Joined {
    /// `EncasedCTBehaviour`, or `HorizontalCTBehaviour` with a big sheet for top and side
    Whole,
    /// `HorizontalCTBehaviour`, the side `HORIZONTAL_KRYPPERS`
    Layered,
    /// `RotatedPillarCTBehaviour`, the side `RECTANGLE`
    Pillar,
}

fn part(sprite: u32, n: usize, grid: usize) -> SpritePick {
    let size = 1.0 / grid as f32;
    let (u, v) = ((n % grid) as f32 * size, (n / grid) as f32 * size);
    SpritePick::Sprite { sprite, uv: [u, v, u + size, v + size] }
}

/// `AllCTTypes.HORIZONTAL_KRYPPERS`
fn kryppers(c: Context) -> usize {
    match (c.left, c.right) {
        (false, false) => 0,
        (true, true) => 1,
        (false, true) => 2,
        (true, false) => 3,
    }
}

/// `AllCTTypes.RECTANGLE`
fn rectangle(c: Context) -> usize {
    let x = [[0, 1], [3, 2]][usize::from(c.left)][usize::from(c.right)];
    let y = [[3, 0], [2, 1]][usize::from(c.up)][usize::from(c.down)];
    x + 4 * y
}

/// `Direction.getClockWise`
fn clockwise(v: IVec3) -> IVec3 {
    IVec3::new(-v.z, v.y, v.x)
}

/// `RotatedPillarCTBehaviour` with `buildContext`: `joins(across, up)` says whether the block that far away belongs
/// to the pillar.
fn pillar(axis: IVec3, side: IVec3, joins: impl Fn(IVec3, IVec3) -> bool) -> Context {
    let positive = side.max_element() > 0;
    let mut v = if side.y == 0 { IVec3::Y } else { IVec3::NEG_Z };
    let mut h = if side.x != 0 { IVec3::Z } else { IVec3::NEG_X };
    let along = side.dot(axis) != 0;
    if axis.y == 0 && !along {
        if side.y == 0 {
            v = if axis.x != 0 { IVec3::X } else { IVec3::NEG_Z };
            h = if positive { IVec3::Y } else { IVec3::NEG_Y };
        } else if axis.x != 0 {
            (h, v) = (clockwise(h), clockwise(v));
        }
    }
    if positive {
        h = -h;
    }
    if side.y < 0 {
        (h, v) = (-h, -v);
    }
    let turned = !positive && (axis.x != 0 && side.x == 0 || axis.z != 0 && side.z == 0);
    let upright = axis.x != 0 && side == IVec3::NEG_Z || axis.z != 0 && side == IVec3::NEG_X;
    let h = if turned { -h } else { h };
    let v = if turned && !upright { -v } else { v };
    let o = IVec3::ZERO;
    let (up, down, left, right) = (joins(o, v), joins(o, -v), joins(-h, o), joins(h, o));
    Context { up, down, left, right, tl: up && left && joins(-h, v), tr: up && right && joins(h, v), bl: down && left && joins(-h, -v), br: down && right && joins(h, -v) }
}

impl FaceSpritePicker for Joined {
    fn pick(&self, face: &PickedFace<'_>, level: &dyn BlockAndTintGetter) -> SpritePick {
        if face.sprite != 0 && face.sprite != 5 {
            return SpritePick::Keep;
        }
        let (pos, side) = (IVec3::from_array(face.pos), crate::api::vec_of(face.side));
        let at = |p: IVec3| level.block_state(p.to_array());
        let same = |p: IVec3| at(p).block() == face.state.block();
        if *self == Self::Pillar {
            let text = |p: IVec3, key: &str| at(p).property(face.metadata, key).ok().flatten().unwrap_or_default().to_owned();
            let axis_name = text(pos, "axis");
            let axis = match &*axis_name {
                "x" => IVec3::X,
                "z" => IVec3::Z,
                _ => IVec3::Y,
            };
            let end = side.dot(axis) != 0;
            // `ConnectedPillarBlock.getConnection`
            let open = |p: IVec3, to: IVec3| crate::decor::conn(&axis_name, to).is_none_or(|key| text(p, key) == "true");
            let c = pillar(axis, side, |h, v| {
                let there = pos + h + v;
                same(there)
                    && text(there, "axis") == axis_name
                    && !(end && same(there + side))
                    && (h == IVec3::ZERO || open(pos, h))
                    && (v == IVec3::ZERO || open(pos, v) && open(there, -v))
            });
            return if end { tile(1, omni(c)) } else { part(6, rectangle(c), 4) };
        }
        let c = context(side, false, false, |d| same(pos + d) && !same(pos + d + side));
        if *self == Self::Layered && face.sprite == 5 { part(6, kryppers(c), 2) } else { tile(face.sprite + 1, omni(c)) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_block_with_a_sheet_exists() {
        let data = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("data/dndecor/horizon/block");
        let stones = STONES.iter().flat_map(|s| [format!("{s}_pillar"), format!("layered_{s}")]);
        for name in plain().into_iter().map(|(block, _)| block).chain(stones) {
            assert!(data.join(format!("{name}.json")).exists(), "{name}");
        }
    }

    #[test]
    fn tiles_of_the_small_sheets() {
        let none = Context::default();
        assert_eq!((kryppers(none), rectangle(none)), (0, 12));
        // The middle of a wall.
        assert_eq!(rectangle(Context { up: true, down: true, left: true, right: true, ..none }), 6);
        // The foot of a lone pillar, and its top.
        assert_eq!((rectangle(Context { up: true, ..none }), rectangle(Context { down: true, ..none })), (8, 0));
        assert_eq!((kryppers(Context { right: true, ..none }), kryppers(Context { left: true, ..none })), (2, 3));
    }

    #[test]
    fn a_pillar_joins_along_its_axis_on_every_side() {
        for axis in [IVec3::X, IVec3::Y, IVec3::Z] {
            for side in [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z].into_iter().filter(|s| s.dot(axis) == 0) {
                let c = pillar(axis, side, |h, v| (h + v).abs() == axis);
                assert!(c.up && c.down && !c.left && !c.right, "{axis} {side}");
            }
        }
    }
}
