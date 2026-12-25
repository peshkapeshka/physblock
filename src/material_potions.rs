//! Create 6.0.10 (MIT): PotionFluid, PotionFluidHandler, GenericItemFilling / Emptying.
//! Persist and compare the actual fluid component patch, never a hash or recipe ID alias.
use mod_api::{Components, Compound, FluidResource, FluidStack, Host, ItemStack, Tag};
use std::sync::Arc;

#[path = "potion_palette.rs"]
mod palette;
const EMPTY_RGB: u32 = 0x385dc6;

pub(crate) const POTION: &str = "create:potion";
const CONTENT: &str = "minecraft:potion_contents";
pub(crate) const BOTTLE: &str = "create:potion_fluid_bottle_type";
pub(crate) const STILL: &str = "create:fluid/potion_still";
const LIMIT: usize = 256;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Kind {
    id: String,
    data: Option<Arc<Compound>>,
}

impl Kind {
    pub(crate) fn plain(id: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            data: None,
        }
    }
    pub(crate) fn id(&self) -> &str {
        &self.id
    }
    pub(crate) fn is_plain(&self) -> bool {
        self.data.is_none()
    }
    pub(crate) fn compatible(&self, host: &dyn Host, other: &Self) -> bool {
        self.data == other.data && (self.id == other.id || host.fluid_is_same(&self.id, &other.id))
    }
    pub(crate) fn matches_plain(&self, host: &dyn Host, id: &str) -> bool {
        self.is_plain() && (self.id() == id || host.fluid_is_same(self.id(), id))
    }
    pub(crate) fn resource(&self, h: &dyn Host) -> Option<FluidResource> {
        let mut s = FluidStack::new(h.fluid_key(self.id())?, 1);
        s.components = self
            .data
            .as_ref()
            .map(|c| Box::new(Components::from(c.as_ref().clone())));
        Some(FluidResource::of(&s))
    }
    pub(crate) fn from_resource(host: &dyn Host, source: &FluidResource) -> Option<Self> {
        let s = source.to_stack(1);
        let id = s.key()?.id(host);
        Some(Self {
            id,
            data: s
                .components
                .as_ref()
                .map(|c| c.as_nbt())
                .filter(|c| !c.is_empty())
                .map(|c| Arc::new(c.clone())),
        })
    }
    pub(crate) fn from_tag(id: String, data: Option<&Tag>) -> Option<Self> {
        mod_api::Identifier::parse_namespaced(&id)?;
        let data = match data {
            None => None,
            Some(Tag::Compound(c)) if c.len() <= LIMIT => {
                (!c.is_empty()).then(|| Arc::new(c.clone()))
            }
            _ => return None,
        };
        Some(Self { id, data })
    }
    pub(crate) fn tag(&self) -> Option<Tag> {
        Some(Tag::Compound(self.data.as_ref()?.as_ref().clone()))
    }
    fn get(&self, id: &str) -> Option<&Tag> {
        self.data.as_ref()?.get(&id.into())
    }
    pub(crate) fn matches_components(&self, expected: &mod_api::serde_json::Value) -> bool {
        expected.as_object().is_some_and(|o| {
            o.iter().all(|(k, v)| {
                let Some(got) = self.get(k) else { return false };
                if k == CONTENT
                    && let Tag::String(id) = got
                {
                    return v.as_object().is_some_and(|o| {
                        o.len() == 1
                            && o.get("potion").and_then(|c| c.as_str())
                                == Some(&id.to_string_lossy())
                    });
                }
                nbt_matches_json(got, v)
            })
        })
    }
}

pub(crate) fn from_item(host: &dyn Host, stack: &ItemStack) -> Option<Kind> {
    let bottle = match stack.item().id(host).as_str() {
        "minecraft:potion" => "regular",
        "minecraft:splash_potion" => "splash",
        "minecraft:lingering_potion" => "lingering",
        _ => return None,
    };
    let potion = crate::package::own(stack, CONTENT);
    if bottle == "regular" && is_plain_water(potion.as_ref()) {
        return Some(Kind::plain("minecraft:water"));
    }
    host.fluid_key(POTION)?;
    let mut data = Compound::new();
    data.insert(BOTTLE.into(), Tag::String(bottle.into()));
    if let Some(t) = potion {
        data.insert(CONTENT.into(), t);
    }
    Some(Kind {
        id: POTION.into(),
        data: Some(Arc::new(data)),
    })
}
fn nbt_matches_json(t: &Tag, v: &mod_api::serde_json::Value) -> bool {
    match t {
        Tag::String(s) => v.as_str() == Some(&s.to_string_lossy()),
        Tag::Compound(c) => v.as_object().is_some_and(|o| {
            c.len() == o.len()
                && o.iter().all(|(key, val)| {
                    c.get(&key.as_str().into())
                        .is_some_and(|t| nbt_matches_json(t, val))
                })
        }),
        Tag::Byte(n) => {
            v.as_i64() == Some(i64::from(*n)) || v.as_bool().is_some_and(|v| i8::from(v) == *n)
        }
        Tag::Short(n) => v.as_i64() == Some(i64::from(*n)),
        Tag::Int(n) => v.as_i64() == Some(i64::from(*n)),
        Tag::Long(n) => v.as_i64() == Some(*n),
        Tag::List(l) => v.as_array().is_some_and(|a| {
            a.len() == l.len() && a.iter().zip(l.iter()).all(|(v, t)| nbt_matches_json(t, v))
        }),
        _ => false,
    }
}

fn is_plain_water(value: Option<&Tag>) -> bool {
    if let Some(Tag::String(id)) = value {
        return id.to_string_lossy() == "minecraft:water";
    }
    let Some(Tag::Compound(c)) = value else {
        return false;
    };
    c.len() == 1
        && matches!(c.get(&"potion".into()),Some(Tag::String(s)) if s.to_string_lossy()=="minecraft:water")
}
pub(crate) fn bottle(host: &dyn Host, kind: &Kind) -> Option<ItemStack> {
    let mut output;
    if kind.matches_plain(host, "minecraft:water") {
        output = crate::sawing::stack_of(host, "minecraft:potion", 1)?;
        crate::package::set_component(
            &mut output,
            CONTENT,
            Some(Tag::compound([(
                "potion",
                Tag::String("minecraft:water".into()),
            )])),
        );
        return Some(output);
    }
    if kind.id() != POTION {
        return None;
    }
    let ty = match kind.get(BOTTLE) {
        Some(Tag::String(s)) => match s.to_string_lossy().as_str() {
            "regular" => "minecraft:potion",
            "splash" => "minecraft:splash_potion",
            "lingering" => "minecraft:lingering_potion",
            _ => return None,
        },
        None => "minecraft:potion",
        _ => return None,
    };
    output = crate::sawing::stack_of(host, ty, 1)?;
    if let Some(p) = kind.get(CONTENT).cloned() {
        crate::package::set_component(&mut output, CONTENT, Some(p.clone()));
        if crate::package::own(&output, CONTENT) != Some(p) {
            return None;
        }
    }
    Some(output)
}

/// `PotionContents.forEachEffect`: (эффект, тики, усиление, фоновый, частицы, значок).
pub(crate) fn effects(kind: &Kind) -> Vec<(String, i32, i32, bool, bool, bool)> {
    let mut out = Vec::new();
    let mut named = |id: &str| {
        for &(effect, ticks, amp) in palette::potion_effects(id).unwrap_or_default() {
            out.push((effect.to_owned(), ticks, amp, false, true, true));
        }
    };
    let custom = match kind.get(CONTENT) {
        Some(Tag::String(id)) => {
            named(&id.to_string_lossy());
            None
        }
        Some(Tag::Compound(c)) => {
            if let Some(Tag::String(id)) = c.get(&"potion".into()) {
                named(&id.to_string_lossy());
            }
            c.get(&"custom_effects".into())
        }
        _ => None,
    };
    if let Some(Tag::List(list)) = custom {
        for effect in list.iter().take(4096) {
            let Tag::Compound(c) = effect else { continue };
            let Some(Tag::String(id)) = c.get(&"id".into()) else { continue };
            let n = |k: &str| c.get(&k.into()).and_then(integer);
            let visible = n("show_particles") != Some(0);
            out.push((
                id.to_string_lossy().to_string(),
                n("duration").unwrap_or(0),
                n("amplifier").unwrap_or(0) & 255,
                n("ambient").unwrap_or(0) != 0,
                visible,
                n("show_icon").map_or(visible, |v| v != 0),
            ));
        }
    }
    out
}

pub(crate) fn color(kind: &Kind) -> u32 {
    kind.get(CONTENT)
        .and_then(contents_color)
        .unwrap_or(EMPTY_RGB)
}

fn integer(tag: &Tag) -> Option<i32> {
    match tag {
        Tag::Byte(n) => Some(i32::from(*n)),
        Tag::Short(n) => Some(i32::from(*n)),
        Tag::Int(n) => Some(*n),
        Tag::Long(n) => i32::try_from(*n).ok(),
        _ => None,
    }
}

fn contents_color(contents: &Tag) -> Option<u32> {
    // PotionContents.getColor in the original: explicit RGB first; otherwise
    // sum visible effect channels weighted by amplifier + 1, then truncate.
    let (named, custom) = match contents {
        Tag::String(name) => (Some(name), None),
        Tag::Compound(c) => {
            if let Some(color) = c.get(&"custom_color".into()).and_then(integer) {
                return Some(color as u32 & 0xff_ffff);
            }
            let named = match c.get(&"potion".into()) {
                Some(Tag::String(id)) => Some(id),
                None => None,
                _ => return None,
            };
            let custom = match c.get(&"custom_effects".into()) {
                Some(Tag::List(effects)) if effects.len() <= 4096 => Some(effects),
                None => None,
                _ => return None,
            };
            (named, custom)
        }
        _ => return None,
    };
    let (mut r, mut g, mut b, mut total) = (0, 0, 0, 0);
    let mut add = |rgb: u32, weight: u32| {
        r += ((rgb >> 16) & 255) * weight;
        g += ((rgb >> 8) & 255) * weight;
        b += (rgb & 255) * weight;
        total += weight;
    };
    if let Some(id) = named {
        for &(rgb, weight) in palette::potion_colors(&id.to_string_lossy())? {
            add(rgb, weight);
        }
    }
    if let Some(effects) = custom {
        for effect in effects.iter() {
            let Tag::Compound(c) = effect else {
                return None;
            };
            if c.get(&"show_particles".into()).and_then(integer) == Some(0) {
                continue;
            }
            let Tag::String(id) = c.get(&"id".into())? else {
                return None;
            };
            let amp = match c.get(&"amplifier".into()) {
                Some(n) => u8::try_from(integer(n)?).ok()?,
                None => 0,
            };
            add(
                palette::effect_rgb(&id.to_string_lossy())?,
                u32::from(amp) + 1,
            );
        }
    }
    if total == 0 {
        return Some(EMPTY_RGB);
    }
    Some(((r / total) << 16) | ((g / total) << 8) | (b / total))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_original_vanilla_single_multi_and_empty_colors_are_exact() {
        for (potion, rgb) in [
            ("minecraft:night_vision", 0xc2ff66),
            ("minecraft:long_night_vision", 0xc2ff66),
            ("minecraft:strength", 0xffc700),
            ("minecraft:turtle_master", 0x8d82e6),
            ("minecraft:strong_turtle_master", 0x8d85e6),
            ("minecraft:awkward", 0x385dc6),
        ] {
            assert_eq!(
                contents_color(&Tag::String(potion.into())),
                Some(rgb),
                "{potion}"
            );
        }
    }

    #[test]
    fn custom_visible_effects_mix_by_amplifier_and_explicit_rgb_wins() {
        let speed = Tag::compound([
            ("id", Tag::String("minecraft:speed".into())),
            ("amplifier", Tag::Int(1)),
        ]);
        let hidden = Tag::compound([
            ("id", Tag::String("minecraft:night_vision".into())),
            ("show_particles", Tag::Byte(0)),
            ("amplifier", Tag::Int(255)),
        ]);
        let mut contents = Compound::new();
        contents.insert("potion".into(), Tag::String("minecraft:strength".into()));
        contents.insert(
            "custom_effects".into(),
            Tag::List(vec![speed, hidden].into()),
        );
        assert_eq!(
            contents_color(&Tag::Compound(contents.clone())),
            Some(0x77dfaa)
        );
        contents.insert("custom_color".into(), Tag::Int(0x123456));
        assert_eq!(contents_color(&Tag::Compound(contents)), Some(0x123456));
    }

    #[test]
    fn named_water_does_not_collapse_after_adding_color_or_effects() {
        let mut raw = Compound::new();
        raw.insert("potion".into(), Tag::String("minecraft:water".into()));
        assert!(is_plain_water(Some(&Tag::Compound(raw.clone()))));
        raw.insert("custom_color".into(), Tag::Int(4));
        assert!(!is_plain_water(Some(&Tag::Compound(raw))));
    }
    #[test]
    fn spout_requires_regular_bottle_and_exact_potion_contents() {
        let base = Tag::compound([
            (BOTTLE, Tag::String("regular".into())),
            (
                CONTENT,
                Tag::compound([("potion", Tag::String("minecraft:night_vision".into()))]),
            ),
        ]);
        let kind = Kind::from_tag(POTION.into(), Some(&base)).unwrap();
        assert!(kind.matches_components(&mod_api::serde_json::json!({
            BOTTLE:"regular", CONTENT:{"potion":"minecraft:night_vision"}
        })));
        assert!(!kind.matches_components(&mod_api::serde_json::json!({
            BOTTLE:"splash", CONTENT:{"potion":"minecraft:night_vision"}
        })));
        assert!(!kind.matches_components(&mod_api::serde_json::json!({
            BOTTLE:"regular", CONTENT:{"potion":"minecraft:long_night_vision"}
        })));
    }

    #[test]
    fn all_components_survive_serialization_and_match_separately() {
        let one = Tag::compound([
            (BOTTLE, Tag::String("splash".into())),
            (
                CONTENT,
                Tag::compound([
                    ("potion", Tag::String("minecraft:healing".into())),
                    ("custom_color", Tag::Int(0x123456)),
                ]),
            ),
        ]);
        let two = Tag::compound([
            (BOTTLE, Tag::String("lingering".into())),
            (
                CONTENT,
                Tag::compound([
                    ("potion", Tag::String("minecraft:healing".into())),
                    ("custom_color", Tag::Int(0x123456)),
                ]),
            ),
        ]);
        let a = Kind::from_tag(POTION.into(), Some(&one)).unwrap();
        let b = Kind::from_tag(POTION.into(), Some(&two)).unwrap();
        assert_ne!(a, b);
        assert_ne!(a, Kind::plain(POTION));
        assert_eq!(a.tag(), Some(one));
        assert_eq!(b.tag(), Some(two));
        assert_eq!(color(&b), 0x123456);
    }

    #[test]
    fn effects_come_from_the_potion_and_the_custom_list() {
        let named = Kind::from_tag(POTION.into(), Some(&Tag::compound([(CONTENT, Tag::String("minecraft:strong_poison".into()))]))).unwrap();
        assert_eq!(effects(&named), vec![("minecraft:poison".to_owned(), 432, 1, false, true, true)]);
        let custom = Tag::compound([(
            CONTENT,
            Tag::compound([(
                "custom_effects",
                Tag::List(vec![Tag::compound([
                    ("id", Tag::String("minecraft:speed".into())),
                    ("duration", Tag::Int(40)),
                    ("amplifier", Tag::Byte(2)),
                    ("show_particles", Tag::Byte(0)),
                ])].into()),
            )]),
        )]);
        let kind = Kind::from_tag(POTION.into(), Some(&custom)).unwrap();
        assert_eq!(effects(&kind), vec![("minecraft:speed".to_owned(), 40, 2, false, false, false)]);
        assert!(effects(&Kind::plain("minecraft:water")).is_empty());
    }
}
