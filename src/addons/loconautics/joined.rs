//! `GrateClient`, `BoltedCasingClient`: the connected textures, chosen face by face as Create's
//! `ConnectedTextureBehaviour`, `EncasedCTBehaviour` and `EncasedCogCTBehaviour` do.
//!
//! The game draws all block pictures at one size, so a sheet of 8 by 8 tiles is cut in four pictures
//! ([`super::sprites`]) and keeps its sharpness; and it takes 4096 made pictures from all mods together, too few for
//! a picture per tile.

use super::{COLORS, GRATES, WRAPS, bolted_name, color};
use mod_api::{BlockAndTintGetter, BlockState, FaceSpritePicker, PickedFace, SpritePick};
use rapier3d_f64::glamx::IVec3;
use std::sync::Arc;

pub(crate) fn register(event: &mut mod_api::RegisterFaceSpritePickersEvent<'_>) {
    let quarters = |sheet: String| (0..4).map(move |q| format!("physblock:loconautics/{sheet}/{q}"));
    for c in (0..COLORS).map(color) {
        for kind in GRATES {
            let mut sprites = vec![format!("loconautics:block/block/grate/{c}/{kind}")];
            sprites.extend(quarters(format!("grate/{c}/{kind}")));
            for wrap in WRAPS {
                sprites.push(format!("loconautics:block/block/grate/wrap/{wrap}"));
                sprites.extend(quarters(format!("grate/wrap/{wrap}")));
            }
            event.pickers.register(Arc::new(Grate), vec![format!("loconautics:{c}_{kind}_grate")], sprites);
        }
    }
    for i in 0..COLORS {
        let (name, art) = (bolted_name(i), format!("loconautics:block/block/boltedcasing/{}", color(i)));
        let mut sprites = vec![format!("{art}/casing")];
        sprites.extend(quarters(format!("bolted/{}/casing", color(i))));
        sprites.extend([format!("{art}/cogwheel_side"), format!("{art}/cogwheel_side_connected")]);
        let blocks = ["casing", "encased_shaft", "encased_cogwheel", "encased_large_cogwheel", "encased_fluid_pipe"].map(|b| format!("{name}_{b}"));
        event.pickers.register(Arc::new(Bolted { prefix: format!("{name}_") }), blocks.to_vec(), sprites);
    }
}

/// The tile `n` of an 8 by 8 sheet whose four pictures start at `first`.
pub(in crate::addons) fn tile(first: u32, n: usize) -> SpritePick {
    let (x, y) = (n % 8, n / 8);
    let (u, v) = ((x % 4) as f32 / 4.0, (y % 4) as f32 / 4.0);
    SpritePick::Sprite { sprite: first + (y / 4 * 2 + x / 4) as u32, uv: [u, v, u + 0.25, v + 0.25] }
}

/// `CTContext`
#[derive(Clone, Copy, Default)]
pub(in crate::addons) struct Context {
    pub up: bool,
    pub down: bool,
    pub left: bool,
    pub right: bool,
    pub tl: bool,
    pub tr: bool,
    pub bl: bool,
    pub br: bool,
}

/// `buildContext`: what `joins` says of the places around, by the ways right and up on the sheet.
pub(in crate::addons) fn context(side: IVec3, flip_h: bool, flip_v: bool, joins: impl Fn(IVec3) -> bool) -> Context {
    let mut v = if side.y == 0 { IVec3::Y } else { IVec3::NEG_Z };
    let mut h = if side.x != 0 { IVec3::Z } else { IVec3::NEG_X };
    if side.max_element() > 0 {
        h = -h;
    }
    if side.y < 0 {
        (h, v) = (-h, -v);
    }
    let h = if flip_h { -h } else { h };
    let v = if flip_v { -v } else { v };
    let [up, down, left, right] = [v, -v, -h, h].map(&joins);
    Context {
        up,
        down,
        left,
        right,
        tl: up && left && joins(v - h),
        tr: up && right && joins(v + h),
        bl: down && left && joins(-v - h),
        br: down && right && joins(h - v),
    }
}

/// `AllCTTypes.OMNIDIRECTIONAL`
pub(in crate::addons) fn omni(c: Context) -> usize {
    let n = |b: bool| i32::from(b);
    let (mut x, mut y) = (n(c.up) + 2 * n(c.down), n(c.left) + 2 * n(c.right));
    let borders = 4 - n(c.up) - n(c.down) - n(c.left) - n(c.right);
    match borders {
        0 => {
            x += n(c.tr) + 2 * n(c.tl);
            y += 2 * n(c.br) + n(c.bl);
        }
        1 if !c.right && (c.tl || c.bl) => (x, y) = (-1 + n(c.bl) + 2 * n(c.tl), 4),
        1 if !c.left && (c.tr || c.br) => (x, y) = (-1 + n(c.br) + 2 * n(c.tr), 5),
        1 if !c.down && (c.tl || c.tr) => (x, y) = (-1 + n(c.tl) + 2 * n(c.tr), 6),
        1 if !c.up && (c.bl || c.br) => (x, y) = (-1 + n(c.bl) + 2 * n(c.br), 7),
        2 if c.tl || c.tr || c.bl || c.br => x += 3,
        _ => {}
    }
    (x + 8 * y) as usize
}

struct Grate;

impl FaceSpritePicker for Grate {
    fn pick(&self, face: &PickedFace<'_>, level: &dyn BlockAndTintGetter) -> SpritePick {
        // Each picture is followed by the four of its sheet.
        if face.sprite % 5 != 0 {
            return SpritePick::Keep;
        }
        let (pos, side) = (IVec3::from_array(face.pos), crate::api::vec_of(face.side));
        // The same block in the same wrap: that is the same state, a grate has no other property.
        let same = |p: IVec3| level.block_state(p.to_array()) == *face.state;
        tile(face.sprite + 1, omni(context(side, false, false, |d| same(pos + d) && !same(pos + d + side))))
    }
}

/// A casing of one colour and what is encased in it.
struct Bolted {
    /// The start of the names of its blocks.
    prefix: String,
}

fn axis_name(side: IVec3) -> &'static str {
    if side.x != 0 { "x" } else if side.y != 0 { "y" } else { "z" }
}

impl Bolted {
    /// `CasingConnectivity.Entry.isSideValid`: whether this side of the block is the plain casing.
    fn plain(&self, name: &str, prop: &dyn Fn(&str) -> String, side: IVec3) -> bool {
        let Some(what) = name.strip_prefix(&self.prefix) else { return false };
        let along = || prop("axis") == axis_name(side);
        match what {
            "casing" => true,
            "encased_shaft" => !along(),
            "encased_cogwheel" | "encased_large_cogwheel" => along() && prop(if side.max_element() > 0 { "top_shaft" } else { "bottom_shaft" }) != "true",
            "encased_fluid_pipe" => prop(crate::fluids::dir_name(side)) != "true",
            _ => false,
        }
    }
}

/// `EncasedCogCTBehaviour`: how the sheet of a cogwheel's side is turned over.
fn cog_flips(axis: &str, side: IVec3) -> (bool, bool) {
    let back = axis != "y" && side.y == 0 && side.max_element() > 0;
    let flip_h = axis == "y" && side.y == 0 || axis == "z" && side == IVec3::NEG_Y || back;
    let flip_v = if axis == "x" && side.z != 0 { side != IVec3::Z } else { back };
    (flip_h, flip_v)
}

impl FaceSpritePicker for Bolted {
    fn pick(&self, face: &PickedFace<'_>, level: &dyn BlockAndTintGetter) -> SpritePick {
        let (pos, side) = (IVec3::from_array(face.pos), crate::api::vec_of(face.side));
        let name = |s: BlockState| face.metadata.name(s.block()).unwrap_or_default();
        let prop = |s: BlockState, p: &str| s.property(face.metadata, p).ok().flatten().unwrap_or_default().to_owned();
        let own = *face.state;
        let axis = prop(own, "axis");
        let cog = name(own).ends_with("cogwheel");
        match face.sprite {
            0 => {
                let plain = |p: IVec3| {
                    let s = level.block_state(p.to_array());
                    self.plain(name(s), &|k| prop(s, k), side)
                };
                let end = cog && axis == axis_name(side);
                if end && !plain(pos) {
                    return SpritePick::Keep;
                }
                let back = cog && axis != "y" && side.y == 0 && side.max_element() > 0;
                let whole = plain(pos);
                tile(1, omni(context(side, back, back, |d| whole && plain(pos + d) && !plain(pos + d + side))))
            }
            5 if cog && axis != axis_name(side) => {
                let (flip_h, flip_v) = cog_flips(&axis, side);
                let c = context(side, flip_h, flip_v, |d| {
                    let other = level.block_state((pos + d).to_array());
                    if other.block() == own.block() && prop(other, "axis") == axis {
                        return true;
                    }
                    let front = level.block_state((pos + d + side).to_array());
                    name(front).ends_with("large_cogwheel") && prop(front, "axis") == axis
                });
                let n = if axis == "x" || axis == "z" && side.x != 0 {
                    u8::from(c.up) + 2 * u8::from(c.down)
                } else {
                    u8::from(c.right) + 2 * u8::from(c.left)
                };
                let (u, v) = (f32::from(n % 2) / 2.0, f32::from(n / 2) / 2.0);
                SpritePick::Sprite { sprite: 6, uv: [u, v, u + 0.5, v + 0.5] }
            }
            _ => SpritePick::Keep,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiles_as_in_create() {
        let all = |b: bool| Context { up: b, down: b, left: b, right: b, tl: b, tr: b, bl: b, br: b };
        assert_eq!((omni(all(false)), omni(all(true))), (0, 54));
        // Seen from the south, a wall of two by one: the left one joins to its right.
        let c = context(IVec3::Z, false, false, |d| d == IVec3::X);
        assert!(c.right && !c.left && !c.up);
        assert_eq!(omni(c), 16);
        // From the north the east is on the left.
        assert!(context(IVec3::NEG_Z, false, false, |d| d == IVec3::X).left);
        let SpritePick::Sprite { sprite, uv } = tile(1, 54) else { panic!() };
        assert_eq!((sprite, uv), (4, [0.5, 0.5, 0.75, 0.75]));
    }

    #[test]
    fn sides_that_are_plain_casing() {
        let b = Bolted { prefix: "loconautics:red_bolted_".into() };
        let shaft = |k: &str| if k == "axis" { "x".to_owned() } else { "false".to_owned() };
        assert!(b.plain("loconautics:red_bolted_encased_shaft", &shaft, IVec3::Y));
        assert!(!b.plain("loconautics:red_bolted_encased_shaft", &shaft, IVec3::X));
        assert!(b.plain("loconautics:red_bolted_encased_cogwheel", &shaft, IVec3::X));
        assert!(!b.plain("loconautics:red_bolted_encased_cogwheel", &shaft, IVec3::Y));
        assert!(!b.plain("loconautics:blue_bolted_casing", &shaft, IVec3::Y));
    }
}
