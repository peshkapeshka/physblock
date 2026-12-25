//! Create (MIT): AirCurrent.findAffectedHandlers/tickAffectedHandlers,
//! FanProcessing.applyProcessing(TransportedItemStack), TransportedItemStack.
//! Stationary/world fans wash, haunt, smoke or smelt stacks traveling on belts or resting on depots.
use crate::{kinetics, mech::{self, Proc}, processing, transport, *};
use mod_api::{ItemKey, ItemStack, Tag};

type Segments = HashMap<IVec3, Vec<(Proc, IVec3)>>;
static WINDS: LazyLock<Mutex<HashMap<String, Segments>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
pub(crate) fn publish(dim: &str, map: Segments) {
    let mut winds = WINDS.lock().unwrap_or_else(|e| e.into_inner());
    if map.is_empty() { winds.remove(dim); } else { winds.insert(dim.to_owned(), map); }
}
pub(crate) fn clear() {
    WINDS.lock().unwrap_or_else(|e| e.into_inner()).clear();
}

/// Rebuild and sample the same inclusive segment ends as AirCurrent.getTypeAt.
fn segment(cells: &[Option<Proc>], pushing: bool, offset: i32) -> Option<Proc> {
    let mut current = None;
    for step in 0..cells.len() {
        let index = if pushing { step } else { cells.len() - 1 - step };
        let next = cells[index].or(current);
        if step > 0 && next != current {
            let end = index as i32 + if pushing { 0 } else { 1 };
            if (pushing && offset <= end) || (!pushing && offset >= end) { return current }
        }
        current = next;
    }
    current
}

pub(crate) fn collect(host: &dyn Host, level: LevelRef, start: IVec3, dir: IVec3, length: f64, pushing: bool,
                      cells: &[Option<Proc>], map: &mut Segments) {
    // FanProcessingType at the holder itself wins. On horizontal air currents
    // also inspect the block below; a vertical air current considers one row.
    for i in 1..=length.ceil() as i32 {
        let cell = start + dir * i;
        let segment = segment(cells, pushing, i - 1);
        for offset in 0..=i32::from(dir.y == 0) {
            let p = cell - IVec3::Y * offset;
            let state = transport::state_at(host, level, p);
            if !matches!(kinetics::block_of(&state), "create:depot" | "create:belt") { continue }
            let fluid = level.fluid_state(host, p.to_array()).map(|f| f.fluid.id(host));
            if let Some(proc) = mech::proc_of(&state, fluid.as_deref()).or(segment) {
                map.entry(p).or_default().push((proc, start));
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Timer { item: Option<ItemKey>, kind: Option<Proc>, left: i32 }
fn fan_kind(value: Option<&Tag>) -> Option<Proc> {
    match value {
        None | Some(Tag::Byte(1)) => Some(Proc::Splashing), // v1 had no kind
        Some(Tag::Byte(2)) => Some(Proc::Haunting),
        Some(Tag::Byte(3)) => Some(Proc::Blasting),
        Some(Tag::Byte(4)) => Some(Proc::Smoking),
        _ => None,
    }
}
impl Timer {
    pub(crate) fn load(value: Option<&Tag>, host: &dyn Host, stack: &ItemStack) -> Self {
        let Some(Tag::Compound(c)) = value else { return Self::default() };
        let Some(Tag::String(id)) = c.get(&"Item".into()) else { return Self::default() };
        if id.to_string_lossy() != stack.item().id(host) { return Self::default() }
        let Some(Tag::Int(left)) = c.get(&"Time".into()) else { return Self::default() };
        Self { item: Some(stack.item()), kind: fan_kind(c.get(&"Kind".into())), left: (*left).max(-1) }
    }
    pub(crate) fn save(self, host: &dyn Host) -> Option<Tag> {
        let kind = match self.kind? { Proc::Splashing => 1, Proc::Haunting => 2, Proc::Blasting => 3, Proc::Smoking => 4 };
        Some(Tag::compound([("Item", Tag::String(self.item?.id(host).as_str().into())),
            ("Time", Tag::Int(self.left)), ("Kind", Tag::Byte(kind))]))
    }

    /// The initial visit only sets the timer; subsequent visits decrement
    /// with post-decrement and finish when the previous time was zero.
    fn visit(&mut self, host: &dyn ServerHost, level: LevelRef, stack: &ItemStack, proc: Proc) -> Option<Vec<ItemStack>> {
        let recipe = match proc {
            Proc::Splashing => Some(processing::splashing(host, stack)),
            Proc::Haunting => Some(processing::haunting(host, stack)),
            Proc::Blasting | Proc::Smoking => None,
        };
        // `canProcess`; an empty smelting result means the stack burns up.
        let can = |cooked: &dyn Fn() -> bool| recipe.as_ref().map_or_else(cooked, Option::is_some);
        if self.item != Some(stack.item()) || self.kind != Some(proc) {
            self.item = Some(stack.item());
            self.kind = Some(proc);
            self.left = if can(&|| mech::process_result(host, level, proc, stack).is_some()) { mech::processing_time(stack.count()) } else { -1 };
            return None;
        }
        if self.left == -1 { return None }
        let previous = self.left;
        self.left -= 1;
        if previous > 0 { return None }
        match recipe {
            Some(rec) => Some(processing::roll_fan(host, &rec?, stack.count())),
            None => mech::process_result(host, level, proc, stack),
        }
    }

    pub(crate) fn process(&mut self, host: &dyn ServerHost, dim: &str, pos: IVec3, stack: &ItemStack) -> Option<(Vec<ItemStack>, IVec3)> {
        let level = level_of(host, dim)?;
        let winds = WINDS.lock().unwrap_or_else(|e| e.into_inner());
        for &(kind, fan) in winds.get(dim)?.get(&pos)? {
            if let Some(outputs) = self.visit(host, level, stack, kind) { return Some((outputs, fan)) }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn haunting_timer_cannot_be_reinterpreted_as_washing() {
        assert_eq!(fan_kind(None), Some(Proc::Splashing));
        assert_eq!(fan_kind(Some(&Tag::Byte(2))), Some(Proc::Haunting));
        assert_eq!(fan_kind(Some(&Tag::Byte(3))), Some(Proc::Blasting));
        assert_eq!(fan_kind(Some(&Tag::Byte(4))), Some(Proc::Smoking));
        assert_eq!(fan_kind(Some(&Tag::Byte(5))), None);
    }
    #[test]
    fn washing_includes_the_source_cell_or_respects_the_previous_segment_boundary() {
        use Proc::{Smoking as Fire, Splashing as Water};
        assert_eq!(segment(&[Some(Water), None], true, 0), Some(Water));
        assert_eq!(segment(&[None, Some(Water), None], true, 1), None);
        assert_eq!(segment(&[None, Some(Water), None], true, 2), Some(Water));
        assert_eq!(segment(&[Some(Fire), None, Some(Water)], false, 1), Some(Water));
        assert_eq!(segment(&[Some(Fire), None, Some(Water)], false, 0), Some(Fire));
    }
}
