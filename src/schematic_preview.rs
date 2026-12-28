//! Bounded, read-only subset of Create 6.0.10 SchematicHandler/SchematicRenderer
//! (MIT). The pinned Horizon's standalones draw only opaque/cutout models;
//! no synthetic replacement models, fluid faces or block entities are rendered.

use crate::schematic_io::Template;
use crate::schematics::{self, Placement};
use mod_api::{
    ClientHost, Identifier, LegacyRandom, ModelInstance, ModelRef, RandomSource,
    StandaloneModelForm, StandaloneModelsEvent, WorldDrawContext, WorldLine,
};
use std::sync::{Arc, LazyLock, Mutex};

type Choice = (u16, i32);
type Selector = (&'static [(&'static str, &'static str)], &'static [Choice]);
type BlockModels = (&'static str, &'static [Selector]);
#[path = "schematic_preview_models.rs"]
#[rustfmt::skip]
mod generated;
use generated::{BLOCKS, MODELS};

pub(super) const MAX_SCANNED_CELLS: usize = 8192;
pub(super) const MAX_MODEL_CELLS: usize = 2048;
pub(super) const MAX_FALLBACK_CELLS: usize = 192;
const OUTLINE: u32 = 0x4faccfff;

#[derive(Default)]
struct Registry {
    generation: u64,
    refs: Arc<[Option<ModelRef>]>,
}
static REGISTRY: LazyLock<Mutex<Registry>> = LazyLock::new(Default::default);

fn id(index: usize) -> String {
    format!("physblock:schematic_preview/{index}")
}

pub(super) fn register(e: &mut StandaloneModelsEvent<'_>) {
    for (i, (model, turns, uvlock)) in MODELS.iter().enumerate() {
        e.forms.push(StandaloneModelForm::Rotated {
            id: id(i),
            model: (*model).into(),
            turns: *turns,
            uvlock: *uvlock,
        });
    }
}

pub(super) fn resolve(h: &dyn ClientHost) {
    let refs = MODELS
        .iter()
        .enumerate()
        .map(|(i, _)| {
            h.render_assets()
                .model(&Identifier::parse(&id(i)).ok()?)
                .ok()
        })
        .collect::<Arc<[_]>>();
    let mut r = REGISTRY.lock().unwrap_or_else(|e| e.into_inner());
    r.generation = r.generation.wrapping_add(1);
    r.refs = refs;
}

pub(super) fn generation() -> u64 {
    REGISTRY
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .generation
}

fn split_state(s: &str) -> (&str, &str) {
    s.split_once('[')
        .map_or((s, ""), |(id, kv)| (id, kv.trim_end_matches(']')))
}

fn choices(state: &str) -> Option<&'static [Choice]> {
    let (id, properties) = split_state(state);
    let idx = BLOCKS.binary_search_by_key(&id, |(name, _)| *name).ok()?;
    let props = properties.split(',').filter_map(|p| p.split_once('='));
    if props
        .clone()
        .any(|(k, v)| k == "waterlogged" && v == "true")
    {
        return None;
    }
    let (_, variants) = BLOCKS[idx];
    // The generator rejects overlapping selections instead of guessing
    // order/recovery. Unnamed properties such as dry-waterlogged are ignored.
    variants
        .iter()
        .find(|(pairs, _)| {
            pairs
                .iter()
                .all(|p| props.clone().any(|actual| actual == *p))
        })
        .map(|(_, choices)| *choices)
}

fn variant(pos: [i32; 3], choices: &[Choice]) -> Option<usize> {
    if let [only] = choices {
        return Some(usize::from(only.0));
    }
    // Same signed Mth.getSeed and LegacyRandom.nextInt(total) as the pinned
    // terrain's models_at for a variant block, not a per-frame random choice.
    let [x, y, z] = pos;
    let mixed = x.wrapping_mul(3_129_871) as i64 ^ (z as i64).wrapping_mul(116_129_781) ^ y as i64;
    let seed = mixed
        .wrapping_mul(mixed)
        .wrapping_mul(42_317_861)
        .wrapping_add(mixed.wrapping_mul(11))
        >> 16;
    let total = choices.iter().map(|(_, weight)| *weight).sum::<i32>();
    let mut n = LegacyRandom::new(seed).next_int_bound(total).ok()?;
    choices.iter().find_map(|(i, w)| {
        let selected = n < *w;
        n -= *w;
        selected.then_some(usize::from(*i))
    })
}

#[derive(Default, Debug)]
struct PlanCells {
    models: Vec<(usize, [i32; 3])>,
    outlines: Vec<[i32; 3]>,
}

fn plan_cells(
    t: &Template,
    p: Placement,
    mut select: impl FnMut(&str) -> Option<&'static [Choice]>,
    mut resolved: impl FnMut(usize) -> bool,
) -> PlanCells {
    let mut out = PlanCells::default();
    let mut seen = vec![None; t.palette.len()];
    if !p.deployed {
        return out;
    }
    for (cell, i) in t.blocks.iter().take(MAX_SCANNED_CELLS) {
        let Some(src) = t.palette.get(*i) else {
            continue;
        };
        if schematics::air(src) {
            continue;
        }
        let Some(pos) = schematics::transform(p, *cell) else {
            continue;
        };
        let options = *seen[*i].get_or_insert_with(|| select(src));
        if out.models.len() < MAX_MODEL_CELLS
            && let Some(idx) = options.and_then(|o| variant(pos, o))
            && resolved(idx)
        {
            out.models.push((idx, pos));
        } else if out.outlines.len() < MAX_FALLBACK_CELLS {
            out.outlines.push(pos);
        }
        if out.models.len() >= MAX_MODEL_CELLS && out.outlines.len() >= MAX_FALLBACK_CELLS {
            break;
        }
    }
    out
}

#[derive(Default)]
pub(super) struct Plan {
    batches: Vec<(ModelRef, Vec<ModelInstance>)>,
    outlines: Vec<WorldLine>,
}

pub(super) fn build(h: &dyn ClientHost, t: &Template, p: Placement) -> Plan {
    let refs = REGISTRY
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .refs
        .clone();
    let cells = plan_cells(
        t,
        p,
        |src| {
            let state = schematics::model_state(h, src, p)?;
            let text = h.block_state_string(state)?;
            choices(&text)
        },
        |i| refs.get(i).is_some_and(Option::is_some),
    );
    let mut slots = vec![Vec::new(); refs.len()];
    for (idx, pos) in cells.models {
        slots[idx].push(ModelInstance::at(pos.map(f64::from), 0xffff_ffff));
    }
    let batches = slots
        .into_iter()
        .zip(refs.iter())
        .filter_map(|(batch, model)| {
            if batch.is_empty() {
                None
            } else {
                model.map(|m| (m, batch))
            }
        })
        .collect();
    let mut outlines = Vec::with_capacity(cells.outlines.len() * 12);
    for p in cells.outlines {
        append_outline(&mut outlines, p);
    }
    Plan { batches, outlines }
}

fn append_outline(lines: &mut Vec<WorldLine>, pos: [i32; 3]) {
    let [x, y, z] = pos;
    let (Some(x1), Some(y1), Some(z1)) = (x.checked_add(1), y.checked_add(1), z.checked_add(1))
    else {
        return;
    };
    crate::schematic_ui::boxlines(lines, pos, [x1, y1, z1], OUTLINE);
}

fn submit_lines(draw: &mut dyn WorldDrawContext, lines: &[WorldLine]) {
    let usage = draw.usage();
    let free = usage.line_capacity.saturating_sub(usage.lines) as usize;
    if !lines.is_empty() && free >= 12 {
        let limit = (free / 12) * 12; // do not submit a clipped arbitrary partial box.
        let _ = draw.lines(&lines[..lines.len().min(limit)]);
    }
}

impl Plan {
    pub(super) fn submit(&self, draw: &mut dyn WorldDrawContext, bounds: &[WorldLine]) {
        // No retained group lives into another frame or resource generation.
        // World depth and material routing remain entirely with the engine.
        submit_lines(draw, bounds);
        submit_lines(draw, &self.outlines);
        let remaining_outline = MAX_FALLBACK_CELLS.saturating_sub(self.outlines.len() / 12);
        let mut rejected = Vec::new();
        for (model, batch) in &self.batches {
            let usage = draw.usage();
            let free = usage
                .instances_capacity
                .saturating_sub(usage.instances_used) as usize;
            let (want, excess) = batch.split_at(batch.len().min(free));
            let rejected_batch = if want.is_empty() {
                excess
            } else if draw.draw_model_instances(*model, want).is_err() {
                batch
            } else {
                excess
            };
            for copy in rejected_batch
                .iter()
                .take(remaining_outline.saturating_sub(rejected.len() / 12))
            {
                append_outline(&mut rejected, copy.origin.map(|n| n as i32));
            }
        }
        submit_lines(draw, &rejected);
    }
}
pub(super) fn submit_bounds(draw: &mut dyn WorldDrawContext, bounds: &[WorldLine]) {
    submit_lines(draw, bounds)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn placed(rot: u8, mirror: u8) -> Placement {
        Placement {
            anchor: [4, 54, -7],
            rot,
            mirror,
            deployed: true,
        }
    }
    #[test]
    fn original_state_variants_have_their_own_geometry_and_uvlock() {
        let state = |s: &str| MODELS[usize::from(choices(s).unwrap()[0].0)];
        let top = state("minecraft:oak_slab[type=top,waterlogged=false]");
        let bottom = state("minecraft:oak_slab[waterlogged=false,type=bottom]");
        assert_ne!(top, bottom);
        assert_eq!(
            state("minecraft:oak_stairs[half=bottom,shape=straight,facing=east,waterlogged=false]"),
            ("minecraft:block/oak_stairs", [0, 0, 0], false)
        );
        assert_ne!(
            state("minecraft:oak_stairs[half=bottom,shape=straight,facing=north]"),
            state("minecraft:oak_stairs[half=bottom,shape=straight,facing=east]")
        );
        assert!(state("minecraft:oak_stairs[half=bottom,shape=inner_left,facing=east]").2);
        assert_eq!(
            state("create:brass_block"),
            ("create:block/brass_block", [0, 0, 0], false)
        );
        assert!(choices("minecraft:oak_slab[type=bottom,waterlogged=true]").is_none());
        assert!(choices("create:copycat_panel[facing=up,waterlogged=false]").is_none());
    }

    #[test]
    fn weights_use_the_destination_seed_and_dont_change_between_frames() {
        let stone = choices("minecraft:stone").unwrap();
        assert!(stone.len() > 1);
        let a = (0..32)
            .map(|x| variant([x, 64, -21], stone))
            .collect::<Vec<_>>();
        let b = (0..32)
            .map(|x| variant([x, 64, -21], stone))
            .collect::<Vec<_>>();
        assert_eq!(a, b);
        assert!(a.windows(2).any(|p| p[0] != p[1]));
        assert!(
            a.iter()
                .all(|m| m.is_some_and(|m| stone.iter().any(|(i, _)| usize::from(*i) == m)))
        );
    }

    #[test]
    fn huge_or_unsupported_schematics_never_exceed_budgets_and_never_render_air() {
        let t = Template {
            size: [256, 1, 64],
            palette: vec![
                "minecraft:air".into(),
                "minecraft:oak_planks".into(),
                "create:copycat_panel".into(),
            ],
            blocks: (0..16_384)
                .map(|i| ([i % 256, 0, i / 256], i as usize % 3))
                .collect(),
            version: 3955,
            data: Default::default(),
            glue: vec![],
        };
        let c = plan_cells(&t, placed(1, 2), choices, |_| true);
        assert_eq!(c.models.len(), MAX_MODEL_CELLS);
        assert_eq!(c.outlines.len(), MAX_FALLBACK_CELLS);
        assert_eq!(
            c.models[0].1,
            schematics::transform(placed(1, 2), [1, 0, 0]).unwrap()
        );
        assert_eq!(
            c.outlines[0],
            schematics::transform(placed(1, 2), [2, 0, 0]).unwrap()
        );
        let off = plan_cells(
            &t,
            Placement {
                deployed: false,
                ..placed(1, 2)
            },
            choices,
            |_| true,
        );
        assert!(off.models.is_empty() && off.outlines.is_empty());
    }
    #[test]
    fn shared_view_budget_and_rejected_models_keep_only_a_complete_outline() {
        struct Capture {
            lines: u32,
            tried: usize,
        }
        impl WorldDrawContext for Capture {
            fn usage(&self) -> mod_api::WorldDrawUsage {
                mod_api::WorldDrawUsage::new(self.lines, 24, 0, 0, 0, 1)
            }
            fn lines(&mut self, lines: &[WorldLine]) -> Result<(), mod_api::DrawError> {
                assert_eq!(lines.len() % 12, 0);
                self.lines += lines.len() as u32;
                assert!(self.lines <= 24);
                Ok(())
            }
            fn draw_model_instances(
                &mut self,
                _: ModelRef,
                batch: &[ModelInstance],
            ) -> Result<(), mod_api::InstanceError> {
                assert_eq!(batch.len(), 1);
                self.tried += batch.len();
                Err(mod_api::InstanceError::TerrainRefused)
            }
        }
        let model = mod_api::__private::built::model_ref(1, 2);
        let copies = (0..8)
            .map(|x| ModelInstance::at([f64::from(x), 5., 1.], 0xffff_ffff))
            .collect();
        let p = Plan {
            batches: vec![(model, copies)],
            outlines: vec![],
        };
        let mut box_edges = vec![];
        append_outline(&mut box_edges, [0, 4, 0]);
        let mut target = Capture { lines: 0, tried: 0 };
        p.submit(&mut target, &box_edges);
        assert_eq!(target.tried, 1);
        assert_eq!(target.lines, 24);
    }
}
