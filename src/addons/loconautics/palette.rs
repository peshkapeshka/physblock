//! `PaletteMath`, `PaletteMaterial`: the mod draws its blocks in red only and makes the other colours when the
//! textures load. The shades of red in a picture are found by hue and put on the ramp of the new colour.

use std::collections::{HashMap, HashSet};

pub(super) type Rgb = [i32; 3];
/// Shades of one colour from dark to light.
pub(super) type Ramp = Vec<Rgb>;

const HUE_TOLERANCE: f64 = 20.0;
const MIN_SATURATION: f64 = 0.15;

/// How a colour looks: like paint, like metal...
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Material {
    pub keep: f64,
    pub sat: f64,
    pub gamma: f64,
    pub contrast: f64,
    pub shine: f64,
    pub shine_start: f64,
    pub shine_desat: f64,
    pub shade_hue: f64,
    pub light_hue: f64,
    pub levels: i32,
    pub light: f64,
    pub shadow: f64,
    pub light_curve: f64,
    pub shadow_sat: f64,
    pub light_sat: f64,
    pub top_keep: f64,
}

pub(super) const STANDARD: Material = Material {
    keep: 0.8,
    sat: 1.0,
    gamma: 1.0,
    contrast: 1.0,
    shine: 0.0,
    shine_start: 0.75,
    shine_desat: 0.0,
    shade_hue: 0.0,
    light_hue: 0.0,
    levels: 0,
    light: 0.0,
    shadow: 0.35,
    light_curve: 1.0,
    shadow_sat: 1.0,
    light_sat: 1.0,
    top_keep: 1.0,
};

impl Material {
    pub fn read(v: &mod_api::serde_json::Value) -> Self {
        let n = |key: &str, or: f64| v.get(key).and_then(|n| n.as_f64()).unwrap_or(or);
        let s = STANDARD;
        Self {
            keep: n("keep", s.keep),
            sat: n("sat", s.sat),
            gamma: n("gamma", s.gamma),
            contrast: n("contrast", s.contrast),
            shine: n("shine", s.shine),
            shine_start: n("shine_start", s.shine_start),
            shine_desat: n("shine_desat", s.shine_desat),
            shade_hue: n("shade_hue", s.shade_hue),
            light_hue: n("light_hue", s.light_hue),
            levels: n("levels", 0.0) as i32,
            light: n("light", s.light),
            shadow: n("shadow", s.shadow),
            light_curve: n("light_curve", s.light_curve),
            shadow_sat: n("shadow_sat", s.shadow_sat),
            light_sat: n("light_sat", s.light_sat),
            top_keep: n("top_keep", s.top_keep),
        }
    }
}

pub(super) fn valid(ramp: &[Rgb]) -> bool {
    ramp.len() >= 2 && ramp.windows(2).all(|w| brightness(w[1]) >= brightness(w[0]))
}

/// The picture (RGBA bytes) with every shade of `from` put on `to`.
pub(super) fn recolor(rgba: &[u8], from: &[Rgb], to: &[Rgb], m: &Material) -> Vec<u8> {
    let hues: Vec<f64> = from.iter().map(|c| hsv(*c)).filter(|c| c[1] >= MIN_SATURATION).map(|c| c[0] * 360.0).collect();
    let rgb = |p: &[u8]| [p[0], p[1], p[2]].map(i32::from);
    let mut counts: HashMap<Rgb, u64> = HashMap::new();
    for p in rgba.chunks_exact(4).filter(|p| p[3] != 0) {
        *counts.entry(rgb(p)).or_default() += 1;
    }
    let found: HashSet<Rgb> = counts.keys().copied().filter(|c| belongs(*c, &hues)).collect();
    let mut shades: Vec<Rgb> = found.into_iter().collect();
    shades.sort_by(|a, b| brightness(*a).total_cmp(&brightness(*b)).then(a.cmp(b)));
    let mut new = if m.light > 0.0 { by_body(&shades, to, m, &counts) } else { by_ramp(&shades, to, m) };
    // The brightest shade (rivets, lit edges) keeps only a part of its distance above the one below it.
    if let [.., mid, top] = &mut new[..]
        && m.top_keep < 1.0
    {
        *top = [0, 1, 2].map(|c| round(f64::from(mid[c]) + f64::from(top[c] - mid[c]) * m.top_keep));
    }
    let map: HashMap<Rgb, Rgb> = shades.into_iter().zip(new).collect();
    let mut out = rgba.to_vec();
    for p in out.chunks_exact_mut(4) {
        if let Some(c) = map.get(&rgb(p)) {
            for k in 0..3 {
                p[k] = c[k].clamp(0, 255) as u8;
            }
        }
    }
    out
}

/// `bodyMap`: the shade most of the picture has becomes the middle of the ramp.
fn by_body(shades: &[Rgb], ramp: &[Rgb], m: &Material, counts: &HashMap<Rgb, u64>) -> Vec<Rgb> {
    let at = positions(shades);
    let count = |c: &Rgb| counts.get(c).copied().unwrap_or(0);
    let total: u64 = shades.iter().map(count).sum();
    let mut seen = 0;
    let body = shades
        .iter()
        .zip(&at)
        .find(|(c, _)| {
            seen += count(c);
            seen * 2 >= total
        })
        .map_or(0.5, |(_, x)| x.clamp(0.05, 0.95));
    let base = hsv(sample(ramp, 0.5));
    at.iter()
        .map(|&x| {
            let (value, saturation, turn) = if x <= body {
                let t = 1.0 - x / body;
                (base[2] * (1.0 + (m.shadow - 1.0) * t), base[1] * (1.0 + (m.shadow_sat - 1.0) * t), -m.shade_hue * t)
            } else {
                let t = ((x - body) / (1.0 - body)).powf(m.light_curve);
                (base[2] * (1.0 + (m.light - 1.0) * t), base[1] * (1.0 + (m.light_sat - 1.0) * t), m.light_hue * t)
            };
            let hue = if base[1] >= MIN_SATURATION && turn != 0.0 { toward_yellow(base[0], turn) } else { base[0] };
            place(hue, (saturation * m.sat).min(1.0), value, m.levels)
        })
        .collect()
}

/// `rampMap`
fn by_ramp(shades: &[Rgb], ramp: &[Rgb], m: &Material) -> Vec<Rgb> {
    let own: Vec<f64> = shades.iter().map(|c| hsv(*c)[2]).collect();
    let (low, high) = own.iter().fold((f64::MAX, f64::MIN), |(l, h), v| (l.min(*v), h.max(*v)));
    let center = (hsv(ramp[0])[2] + hsv(ramp[ramp.len() - 1])[2]) / 2.0;
    let scale = if high - low <= 0.0 { 1.0 } else { (center.min(1.0 - center) * 2.0 / (high - low)).min(1.0) };
    positions(shades)
        .into_iter()
        .zip(own)
        .map(|(x, own)| {
            let q = x.powf(m.gamma);
            let [mut hue, mut saturation, target] = hsv(sample(ramp, q));
            let kept = center + (own - (low + high) / 2.0) * scale;
            let mut value = (target + (kept - target) * m.keep).clamp(0.0, 1.0);
            if m.contrast != 1.0 {
                value = center + (value - center) * m.contrast;
            }
            if m.shine > 0.0 && m.shine_start < 1.0 && q > m.shine_start {
                let t = (q - m.shine_start) / (1.0 - m.shine_start);
                let t = t * t * (3.0 - 2.0 * t);
                value += (1.0 - value) * m.shine * t;
                saturation *= 1.0 - m.shine_desat * t;
            }
            if m.shade_hue != 0.0 || m.light_hue != 0.0 {
                hue = toward_yellow(hue, m.light_hue * q - m.shade_hue * (1.0 - q));
            }
            place(hue, (saturation * m.sat).min(1.0), value, m.levels)
        })
        .collect()
}

/// Turns a hue (0 to 1) toward 60 degrees, never past it; a negative turn goes away from it.
fn toward_yellow(h: f64, turn: f64) -> f64 {
    let gap = (h * 360.0 - 60.0 + 180.0).rem_euclid(360.0) - 180.0;
    let turn = if turn >= 0.0 { turn.min(gap.abs()) } else { turn };
    (h * 360.0 + if gap > 0.0 { -turn } else { turn }).rem_euclid(360.0) / 360.0
}

fn place(hue: f64, saturation: f64, value: f64, levels: i32) -> Rgb {
    let steps = f64::from(levels - 1);
    let v = if levels > 1 { (value * steps).round_ties_even() / steps } else { value };
    rgb_of(hue, saturation, v.clamp(0.0, 1.0)).map(|c| round(c * 255.0))
}

/// Where each shade lies between the darkest and the lightest.
fn positions(shades: &[Rgb]) -> Vec<f64> {
    let [first, .., last] = shades else { return vec![0.5; shades.len()] };
    let (low, high) = (brightness(*first), brightness(*last));
    let n = (shades.len() - 1) as f64;
    shades.iter().enumerate().map(|(i, c)| if high - low < 1.0 { i as f64 / n } else { (brightness(*c) - low) / (high - low) }).collect()
}

fn sample(ramp: &[Rgb], position: f64) -> Rgb {
    let spot = position * (ramp.len() - 1) as f64;
    let low = spot as usize;
    let (a, b) = (ramp[low], ramp[(low + 1).min(ramp.len() - 1)]);
    [0, 1, 2].map(|c| round(f64::from(a[c]) + f64::from(b[c] - a[c]) * (spot - low as f64)))
}

fn belongs(c: Rgb, hues: &[f64]) -> bool {
    let c = hsv(c);
    if hues.is_empty() || c[1] < MIN_SATURATION {
        return hues.is_empty() && c[1] < MIN_SATURATION;
    }
    hues.iter().any(|h| {
        let gap = (c[0] * 360.0 - h).abs() % 360.0;
        gap.min(360.0 - gap) <= HUE_TOLERANCE
    })
}

/// `Math.rint`
fn round(v: f64) -> i32 {
    v.round_ties_even() as i32
}

fn brightness(c: Rgb) -> f64 {
    f64::from(c[0]) * 0.299 + f64::from(c[1]) * 0.587 + f64::from(c[2]) * 0.114
}

fn hsv(c: Rgb) -> [f64; 3] {
    let [r, g, b] = c.map(|v| f64::from(v) / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let span = max - min;
    if span == 0.0 {
        return [0.0, 0.0, max];
    }
    let [rc, gc, bc] = [r, g, b].map(|v| (max - v) / span);
    let hue = if r == max {
        bc - gc
    } else if g == max {
        2.0 + rc - bc
    } else {
        4.0 + gc - rc
    };
    [(hue / 6.0).rem_euclid(1.0), span / max, max]
}

fn rgb_of(h: f64, s: f64, v: f64) -> [f64; 3] {
    if s == 0.0 {
        return [v; 3];
    }
    let i = (h * 6.0) as i32;
    let f = h * 6.0 - f64::from(i);
    let (p, q, t) = (v * (1.0 - s), v * (1.0 - s * f), v * (1.0 - s * (1.0 - f)));
    match i % 6 {
        0 => [v, t, p],
        1 => [q, v, p],
        2 => [p, v, t],
        3 => [p, q, v],
        4 => [t, p, v],
        _ => [v, p, q],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: [Rgb; 3] = [[70, 10, 10], [150, 30, 30], [220, 80, 80]];
    const BLUE: [Rgb; 3] = [[10, 10, 70], [30, 30, 150], [80, 80, 220]];

    fn picture() -> Vec<u8> {
        [[70, 10, 10, 255], [150, 30, 30, 255], [220, 80, 80, 255], [90, 90, 90, 255], [40, 160, 40, 255], [150, 30, 30, 0]].concat()
    }

    #[test]
    fn only_the_shades_of_the_ramp_change() {
        for m in [STANDARD, Material { light: 1.4, ..STANDARD }] {
            let out = recolor(&picture(), &RED, &BLUE, &m);
            for p in out.chunks_exact(4).take(3) {
                assert!(p[2] > p[0] && p[2] > p[1], "{p:?}");
            }
            assert_eq!(out[12..20], picture()[12..20]);
            assert_eq!(out[23], 0);
        }
    }

    #[test]
    fn dark_stays_darker_than_light() {
        let out = recolor(&picture(), &RED, &BLUE, &STANDARD);
        let b: Vec<f64> = out.chunks_exact(4).take(3).map(|p| brightness([p[0], p[1], p[2]].map(i32::from))).collect();
        assert!(b[0] < b[1] && b[1] < b[2], "{b:?}");
    }

    #[test]
    fn hue_there_and_back() {
        for c in [[12, 200, 33], [255, 0, 0], [7, 7, 7], [90, 20, 180], [0, 128, 255]] {
            let [h, s, v] = hsv(c);
            assert_eq!(rgb_of(h, s, v).map(|c| round(c * 255.0)), c);
        }
        assert!(valid(&RED) && !valid(&[RED[1], RED[0]]) && !valid(&RED[..1]));
        assert!((toward_yellow(0.0, 90.0) * 360.0 - 60.0).abs() < 1e-9 && (toward_yellow(0.5, 30.0) * 360.0 - 150.0).abs() < 1e-9);
    }
}
