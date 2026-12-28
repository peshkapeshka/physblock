//! `BreakingBlockHandler.TreeBfs` and `MushroomBfs`: which blocks belong to a tree.

use rapier3d_f64::glamx::IVec3;
use std::collections::{HashMap, HashSet, VecDeque};

/// What a block is to a tree (the block tags `fallingtrees:*`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Cell {
    pub log: bool,
    pub leaf: bool,
    pub side_attach: bool,
    pub top_attach: bool,
    pub side_hang: bool,
    pub stem: bool,
    pub cap: bool,
    /// Breaks when the tree falls.
    pub breaks: bool,
    pub air: bool,
    pub persistent: bool,
    /// `distance` of leaves.
    pub distance: Option<u8>,
}

pub(super) trait Look {
    fn cell(&mut self, p: IVec3) -> Cell;
    /// Its collision shape is not empty.
    fn solid(&mut self, p: IVec3) -> bool;
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Rules {
    pub max: i32,
    pub destroy_leaves: bool,
    pub one_block_break: bool,
    pub corners: bool,
    pub diagonal_leaves: bool,
    pub corner_leaves: bool,
    pub count_leaves: bool,
    pub diagonal_stems: bool,
    pub corner_stems: bool,
    pub diagonal_caps: bool,
    pub corner_caps: bool,
}

#[derive(Debug, Default, PartialEq)]
pub(super) struct Found {
    pub blocks: Vec<IVec3>,
    /// These break instead of falling with it.
    pub breaking: Vec<IVec3>,
}

const SIDES: [IVec3; 6] = [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z];

/// The six sides, with the twelve edges and the eight corners if wanted.
fn around(edges: bool, corners: bool) -> Vec<IVec3> {
    let mut out = SIDES.to_vec();
    for want in [2, 3] {
        if (want == 2 && edges) || (want == 3 && corners) {
            let r = || -1..=1;
            out.extend(r().flat_map(|x| r().flat_map(move |y| r().map(move |z| IVec3::new(x, y, z)))).filter(|d| d.abs().element_sum() == want));
        }
    }
    out
}

/// A tree around `start`, or `None` when it has no leaves, still stands on something or is too large.
/// `gone` are the blocks that were just broken.
pub(super) fn tree(world: &mut dyn Look, start: IVec3, gone: &[IVec3], rules: Rules) -> Option<Found> {
    let by_log = around(true, rules.corners);
    let by_leaf = around(rules.diagonal_leaves, rules.corner_leaves);
    let (mut out, mut breaking) = (Vec::new(), Vec::new());
    let mut visited: HashSet<IVec3> = gone.iter().copied().chain([start]).collect();
    let mut queue = VecDeque::from([start]);
    let mut far: HashMap<IVec3, i32> = HashMap::new();
    let (mut count, mut has_leaves) = (1, false);
    while let Some(current) = queue.pop_front() {
        let last = world.cell(current);
        if last.leaf && rules.destroy_leaves { breaking.push(current) } else { out.push(current) }
        for &dir in if last.log { &by_log } else { &by_leaf } {
            let next = current + dir;
            // Only what is above the broken block falls.
            if rules.one_block_break && dir.y == -1 && last.log {
                continue;
            }
            let block = world.cell(next);
            let new = !visited.contains(&next);
            if new && block.side_hang {
                let mut p = next;
                while !visited.contains(&p) && world.cell(p).side_hang {
                    visited.insert(p);
                    if block.breaks || rules.destroy_leaves { breaking.push(p) } else { out.push(p) }
                    p.y -= 1;
                }
                continue;
            }
            if block.breaks {
                if visited.insert(next) {
                    breaking.push(next);
                }
                continue;
            }
            if dir == IVec3::Y && block.top_attach {
                if visited.insert(next) {
                    if rules.destroy_leaves { breaking.push(next) } else { out.push(next) }
                }
                continue;
            }
            if block.persistent {
                continue;
            }
            if last.log && dir == IVec3::NEG_Y && new && !block.leaf && !block.air && !block.log && world.solid(next) {
                return None;
            }
            if new && block.side_attach && last.log {
                // Cocoa only beside the log.
                if dir.y == 0 {
                    visited.insert(next);
                    out.push(next);
                }
                continue;
            }
            if !new || !(block.log || block.leaf) {
                continue;
            }
            if let Some(distance) = block.distance.filter(|_| !rules.count_leaves) {
                if distance > 6 || last.distance.is_some_and(|l| l >= distance) {
                    continue;
                }
                has_leaves = true;
            } else if block.leaf {
                let distance = match far.get(&current) {
                    Some(d) if d + 1 >= far.get(&next).copied().unwrap_or(6) => continue,
                    Some(d) => d + 1,
                    None => 1,
                };
                far.insert(next, distance);
                has_leaves = true;
            }
            if block.log && last.leaf && far.get(&current).is_some_and(|d| *d > 1) {
                other_tree(world, next, &mut far, &mut out, &mut queue, &by_leaf);
                continue;
            }
            visited.insert(next);
            queue.push_back(next);
            count += 1;
            if count >= rules.max {
                return None;
            }
        }
    }
    has_leaves.then_some(Found { blocks: out, breaking })
}

/// `handleOtherTreeLeafSpread`: leaves nearer to another tree's log stay with that one.
fn other_tree(world: &mut dyn Look, log: IVec3, far: &mut HashMap<IVec3, i32>, out: &mut Vec<IVec3>, queue: &mut VecDeque<IVec3>, by_leaf: &[IVec3]) {
    let mut visited = HashSet::from([log]);
    let mut ring = vec![log];
    for distance in 1..6 {
        let mut next_ring = Vec::new();
        for p in ring.iter().flat_map(|p| by_leaf.iter().map(move |d| *p + *d)) {
            if visited.insert(p) && world.cell(p).leaf && distance < far.get(&p).copied().unwrap_or(10) {
                far.insert(p, distance);
                out.retain(|q| *q != p);
                queue.retain(|q| *q != p);
                next_ring.push(p);
            }
        }
        ring = next_ring;
    }
}

/// A huge mushroom around `start`; without a cap it is none.
pub(super) fn mushroom(world: &mut dyn Look, start: IVec3, gone: &[IVec3], rules: Rules) -> Option<Found> {
    let by_stem = around(rules.diagonal_stems, rules.corner_stems);
    let by_cap = around(rules.diagonal_caps, rules.corner_caps);
    let mut out = Vec::new();
    let mut visited = HashSet::from([start]);
    let mut queue = VecDeque::from([start]);
    let (mut count, mut has_cap) = (1, false);
    while count < rules.max && let Some(current) = queue.pop_front() {
        let last = world.cell(current);
        if !gone.contains(&current) {
            out.push(current);
            count += 1;
        }
        for &dir in if last.stem { &by_stem } else { &by_cap } {
            let next = current + dir;
            if rules.one_block_break && dir.y == -1 && last.stem {
                continue;
            }
            let block = world.cell(next);
            let new = !visited.contains(&next);
            if last.stem && dir == IVec3::NEG_Y && new && !gone.contains(&next) && !block.cap && !block.air && !block.stem && world.solid(next) {
                return None;
            }
            if new && block.side_hang {
                let mut p = next;
                while !visited.contains(&p) && world.cell(p).side_hang {
                    visited.insert(p);
                    out.push(p);
                    p.y -= 1;
                }
                continue;
            }
            if dir == IVec3::Y && block.top_attach {
                if visited.insert(next) {
                    out.push(next);
                }
                continue;
            }
            if new && !gone.contains(&next) && (block.cap || block.stem) {
                has_cap |= block.cap;
                visited.insert(next);
                queue.push_back(next);
            }
        }
    }
    has_cap.then_some(Found { blocks: out, breaking: Vec::new() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Map(HashMap<IVec3, Cell>);
    impl Look for Map {
        fn cell(&mut self, p: IVec3) -> Cell {
            self.0.get(&p).copied().unwrap_or(Cell { air: true, ..Cell::default() })
        }
        fn solid(&mut self, p: IVec3) -> bool {
            self.0.contains_key(&p)
        }
    }
    const RULES: Rules = Rules {
        max: 650,
        destroy_leaves: false,
        one_block_break: false,
        corners: false,
        diagonal_leaves: false,
        corner_leaves: false,
        count_leaves: false,
        diagonal_stems: false,
        corner_stems: false,
        diagonal_caps: true,
        corner_caps: false,
    };
    const LOG: Cell = Cell { log: true, leaf: false, side_attach: false, top_attach: false, side_hang: false, stem: false, cap: false, breaks: false, air: false, persistent: false, distance: None };

    fn at(x: i32, y: i32, z: i32) -> IVec3 {
        IVec3::new(x, y, z)
    }
    fn leaf(d: u8) -> Cell {
        Cell { log: false, leaf: true, distance: Some(d), ..LOG }
    }

    /// A trunk of five on dirt with a cross of leaves around its top.
    fn oak(m: &mut Map, x: i32) {
        m.0.insert(at(x, 0, 0), Cell::default());
        for y in 1..6 {
            m.0.insert(at(x, y, 0), LOG);
        }
        m.0.insert(at(x, 6, 0), leaf(1));
        for y in 4..6 {
            for d in 1..3 {
                for (dx, dz) in [(d, 0), (-d, 0), (0, d), (0, -d)] {
                    m.0.insert(at(x + dx, y, dz), leaf(d as u8));
                }
            }
        }
    }

    #[test]
    fn only_a_tree_cut_through_falls() {
        let mut m = Map::default();
        oak(&mut m, 0);
        // The lowest log: everything above it.
        let f = tree(&mut m, at(0, 2, 0), &[at(0, 1, 0)], RULES).unwrap();
        assert_eq!((f.blocks.len(), f.breaking.len()), (4 + 1 + 16, 0));
        // Nothing broken: it stands on the dirt.
        assert_eq!(tree(&mut m, at(0, 2, 0), &[], RULES), None);
        assert_eq!(tree(&mut m, at(0, 2, 0), &[at(0, 1, 0)], Rules { max: 10, ..RULES }), None);
    }

    #[test]
    fn a_bare_pole_and_built_leaves_stay() {
        let mut m = Map::default();
        for y in 1..6 {
            m.0.insert(at(0, y, 0), LOG);
        }
        assert_eq!(tree(&mut m, at(0, 2, 0), &[at(0, 1, 0)], RULES), None);
        m.0.insert(at(0, 6, 0), Cell { persistent: true, ..leaf(1) });
        assert_eq!(tree(&mut m, at(0, 2, 0), &[at(0, 1, 0)], RULES), None);
    }

    #[test]
    fn vines_break_and_leaves_too_if_wanted() {
        let mut m = Map::default();
        oak(&mut m, 0);
        let vine = Cell { side_hang: true, breaks: true, ..Cell::default() };
        for y in 1..4 {
            m.0.insert(at(2, y, 0), vine);
        }
        let f = tree(&mut m, at(0, 2, 0), &[at(0, 1, 0)], RULES).unwrap();
        assert_eq!((f.blocks.len(), f.breaking.len()), (21, 3));
        let f = tree(&mut m, at(0, 2, 0), &[at(0, 1, 0)], Rules { destroy_leaves: true, ..RULES }).unwrap();
        assert_eq!((f.blocks.len(), f.breaking.len()), (4, 17 + 3));
    }

    /// Counted by hand, the leaves between two trees go to the nearer one.
    #[test]
    fn neighbours_keep_their_own_leaves() {
        let mut m = Map::default();
        oak(&mut m, 0);
        oak(&mut m, 5);
        let f = tree(&mut m, at(0, 2, 0), &[at(0, 1, 0)], RULES).unwrap();
        assert!(f.blocks.iter().all(|p| p.x <= 2), "{:?}", f.blocks);
        let f = tree(&mut m, at(0, 2, 0), &[at(0, 1, 0)], Rules { count_leaves: true, ..RULES }).unwrap();
        assert!(!f.blocks.contains(&at(5, 4, 0)) && !f.blocks.contains(&at(4, 4, 0)), "{:?}", f.blocks);
    }

    #[test]
    fn a_mushroom_needs_its_cap() {
        let mut m = Map::default();
        m.0.insert(at(0, 0, 0), Cell::default());
        let stem = Cell { stem: true, ..Cell::default() };
        for y in 1..5 {
            m.0.insert(at(0, y, 0), stem);
        }
        assert_eq!(mushroom(&mut m, at(0, 2, 0), &[at(0, 1, 0)], Rules { max: 200, ..RULES }), None);
        for x in -1..2 {
            for z in -1..2 {
                m.0.insert(at(x, 5, z), Cell { cap: true, ..Cell::default() });
            }
        }
        let f = mushroom(&mut m, at(0, 2, 0), &[at(0, 1, 0)], Rules { max: 200, ..RULES }).unwrap();
        assert_eq!(f.blocks.len(), 3 + 9);
        assert_eq!(mushroom(&mut m, at(0, 2, 0), &[], Rules { max: 200, ..RULES }), None);
    }
}
