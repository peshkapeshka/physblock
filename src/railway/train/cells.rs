//! Horizon-only train membership. Create's carriage structure is the source
//! of body membership; Horizon stores the real blocks and container data in
//! its plot chunks, so the train attachment must track accepted plot edits.
use super::*;

pub(super) const EXTENT: i32 = 128;

pub(crate) fn safe_local(p: IVec3) -> bool {
    p.min_element() >= -EXTENT && p.max_element() <= EXTENT
}

pub(super) fn bounds(cells: &[IVec3]) -> (IVec3, IVec3) {
    cells
        .iter()
        .copied()
        .fold((IVec3::MAX, IVec3::MIN), |(lo, hi), p| {
            (lo.min(p), hi.max(p))
        })
}

fn contains((lo, hi): (IVec3, IVec3), p: IVec3) -> bool {
    lo.cmple(p).all() && p.cmple(hi).all()
}

fn valid_bounds((lo, hi): (IVec3, IVec3)) -> bool {
    safe_local(lo) && safe_local(hi) && lo.cmple(hi).all() && (hi - lo).max_element() <= EXTENT
}

pub(super) fn valid(
    cells: &[IVec3],
    added: &[IVec3],
    bogeys: &[IVec3],
    leased: Option<(IVec3, IVec3)>,
) -> bool {
    let owned = cells.iter().copied().collect::<HashSet<_>>();
    let extra = added.iter().copied().collect::<HashSet<_>>();
    !cells.is_empty()
        && cells.len() <= MAX_TRAIN_BLOCKS
        && owned.len() == cells.len()
        && extra.len() == added.len()
        && extra.is_subset(&owned)
        && !bogeys.iter().any(|p| extra.contains(p))
        && bogeys.iter().all(|p| owned.contains(p))
        && cells
            .iter()
            .all(|&p| safe_local(p) && (extra.contains(&p) || p.min_element() >= 0))
        && valid_bounds(leased.unwrap_or_else(|| bounds(cells)))
        && leased.is_none_or(|b| cells.iter().all(|&p| contains(b, p)))
}

impl Carriage {
    pub(super) fn extent(&self) -> (IVec3, IVec3) {
        self.leased.unwrap_or_else(|| bounds(&self.cells))
    }

    fn can_add(&self, local: IVec3) -> bool {
        if self.cells.contains(&local) {
            return true;
        }
        let (lo, hi) = self.extent();
        self.cells.len() < MAX_TRAIN_BLOCKS
            && safe_local(local)
            && valid_bounds((lo.min(local), hi.max(local)))
    }

    fn append(&mut self, local: IVec3) -> bool {
        if self.cells.contains(&local) || !self.can_add(local) {
            return false;
        }
        let (lo, hi) = self.extent();
        self.leased = Some((lo.min(local), hi.max(local)));
        self.cells.push(local);
        self.added.push(local);
        true
    }

    /// A chassis or another Create capture rule can legitimately mount ordinary
    /// blocks without an explicit glue box. Their ownership is the canonical
    /// carriage manifest, not their assembly history; membership never infers a
    /// nearby world or plot cell. Native block kind, permission, ray and plot
    /// readback still gate every edit. Never remove a wheel or the final cell.
    fn editable_member(&self, local: IVec3) -> bool {
        self.cells.len() > 1 && self.cells.contains(&local) && !self.bogeys.contains(&local)
    }

    /// Only reinstall glue that still bonds a face pair in this carriage. Retain
    /// the complete original box for surviving bonds and keep the mounted copy
    /// unchanged: a newly empty position must not revoke edits of other members.
    pub(super) fn surviving_glue(&self) -> Vec<[IVec3; 2]> {
        let occupied: HashSet<_> = self.cells.iter().copied().collect();
        self.glue.iter().copied().filter(|&[lo, hi]| {
            self.cells.iter().copied().filter(|&p| contains((lo, hi), p)).any(|p| {
                [IVec3::X, IVec3::Y, IVec3::Z].into_iter()
                    .filter_map(|axis| p.checked_add(axis))
                    .any(|q| contains((lo, hi), q) && occupied.contains(&q))
            })
        }).collect()
    }

    fn remove_editable(&mut self, local: IVec3) -> bool {
        if !self.editable_member(local) {
            return false;
        }
        // Release must still cover every chunk leased by growth, even after a
        // player removes the only new block in the outside chunk.
        self.leased = Some(self.extent());
        self.added.retain(|&p| p != local);
        self.cells.retain(|&p| p != local);
        true
    }
}

fn with_carriage<T>(
    dim: &str,
    train: u128,
    body: Option<u64>,
    plot: IVec3,
    f: impl FnOnce(&Carriage) -> T,
) -> Option<T> {
    let all = db();
    let (t, home) = transfer::find(&all, dim, train)?;
    let c = t
        .cars
        .iter()
        .find(|c| c.away.is_none() == home && c.body_in(home) == body && c.plot == plot)?;
    Some(f(c))
}

pub(crate) fn can_place(
    dim: &str,
    train: u128,
    body: u64,
    plot: IVec3,
    local: IVec3,
    room: usize,
) -> bool {
    !journal::frozen(dim, train)
        && with_carriage(dim, train, Some(body), plot, |c| {
            c.cells.contains(&local)
                || c.can_add(local) && c.cells.len().saturating_add(room) <= MAX_TRAIN_BLOCKS
        })
        .unwrap_or(false)
}

/// One manifest lookup per shape, never one lock per block. This is a visual
/// hint only. Server mining checks the current manifest again at commit.
pub(crate) fn removable_snapshot(dim: &str, train: u128, body: u64, plot: IVec3) -> HashSet<IVec3> {
    if journal::frozen(dim, train) {
        return HashSet::new();
    }
    with_carriage(dim, train, Some(body), plot, |c| {
        if c.cells.len() <= 1 {
            return HashSet::new();
        }
        c.cells.iter().copied().filter(|p| !c.bogeys.contains(p)).collect()
    }).unwrap_or_default()
}

pub(crate) fn can_remove_editable(
    dim: &str,
    train: u128,
    body: u64,
    plot: IVec3,
    local: IVec3,
) -> bool {
    !journal::frozen(dim, train)
        && with_carriage(dim, train, Some(body), plot, |c| c.editable_member(local))
        .unwrap_or(false)
}

fn edit(
    dim: &str,
    train: u128,
    body: Option<u64>,
    plot: IVec3,
    f: impl FnOnce(&mut Carriage) -> bool,
) -> Option<((IVec3, IVec3), (IVec3, IVec3))> {
    let mut all = db();
    let owner = transfer::home_of(&all, dim, train)?;
    let home = owner == dim;
    if journal::frozen(&owner, train) {
        return None;
    }
    let level = all.get_mut(&owner)?;
    let c = level
        .trains
        .get_mut(&train)?
        .cars
        .iter_mut()
        .find(|c| c.away.is_none() == home && c.body_in(home) == body && c.plot == plot)?;
    let before = c.extent();
    if !f(c) {
        return None;
    }
    let after = c.extent();
    level.saved_dirty = true;
    Some((before, after))
}

fn chunk_bounds(base: IVec3, (lo, hi): (IVec3, IVec3)) -> [i32; 4] {
    let (a, b) = plotsrv::area(base, lo, hi);
    [
        a.x.div_euclid(16),
        a.z.div_euclid(16),
        b.x.div_euclid(16),
        b.z.div_euclid(16),
    ]
}

/// Call only after reading an actual installed block in this exact carriage's
/// plot; no native block, container or inventory is copied by this operation.
pub(crate) fn remember_added(
    h: &mut dyn ServerHost,
    dim: &str,
    train: u128,
    body: Option<u64>,
    plot: IVec3,
    local: IVec3,
) -> bool {
    let Some((before, (lo, hi))) = edit(dim, train, body, plot, |c| c.append(local)) else {
        return false;
    };
    if chunk_bounds(plot, before) != chunk_bounds(plot, (lo, hi)) {
        let (a, b) = plotsrv::area(plot, lo, hi);
        plotsrv::forceload(h, dim, a, b, true);
    }
    // Horizon's level-save hook fires *after* it snapshots attachments. Write
    // the live attachment now, not on that hook or on an arbitrary 20th tick.
    if !persist::store(h, dim) {
        eprintln!("physblock: could not update saved train membership {train:032x}; will retry");
    }
    true
}

/// The mining/plot-removal entry verifies native air before invoking this.
pub(crate) fn forget_editable(
    h: &mut dyn ServerHost,
    dim: &str,
    train: u128,
    body: u64,
    plot: IVec3,
    local: IVec3,
) -> bool {
    if edit(dim, train, Some(body), plot, |c| c.remove_editable(local)).is_none() {
        return false;
    }
    if !persist::store(h, dim) {
        eprintln!("physblock: could not update saved train membership {train:032x}; will retry");
    }
    true
}

pub(crate) fn load_claims(h: &mut dyn ServerHost, dim: &str) -> bool {
    persist::load(h, dim)
}

pub(crate) fn plot_owner(
    dim: &str,
    plot: IVec3,
    local: Option<IVec3>,
) -> Option<(u128, Option<u64>, bool)> {
    let all = db();
    transfer::cars_in(&all, dim)
        .find(|(_, c, _)| c.plot == plot)
        .map(|(t, c, home)| (t.id, c.body_in(home), local.is_some_and(|p| c.cells.contains(&p))))
}

pub(crate) fn legacy_allowed(
    dim: &str,
    train: u128,
    body: Option<u64>,
    plot: IVec3,
    local: IVec3,
) -> bool {
    !journal::busy(dim)
        && !journal::frozen(dim, train)
        && with_carriage(dim, train, body, plot, |c| {
            // A matching saved display is evidence only for its exact local
            // block. A contiguous neighbour bounds acceptance; don't scan
            // or claim arbitrary cells in the plot or infer ownership by pose.
            c.can_add(local)
                && crate::physics::neighbors26().any(|d| c.cells.contains(&(local + d)))
        })
        .unwrap_or(false)
}

/// Migration considers only a unique display per exact plot/local cell;
/// any further candidate invalidates the group for this pass, not just one.
pub(crate) struct LegacyClaims<T>(HashMap<(IVec3, IVec3), Option<T>>);
impl<T> LegacyClaims<T> {
    pub(crate) fn new() -> Self {
        Self(HashMap::new())
    }
    pub(crate) fn add(&mut self, plot: IVec3, local: IVec3, record: T) {
        self.0
            .entry((plot, local))
            .and_modify(|candidate| *candidate = None)
            .or_insert(Some(record));
    }
    pub(crate) fn unique(self) -> impl Iterator<Item = ((IVec3, IVec3), T)> {
        self.0
            .into_iter()
            .filter_map(|(key, record)| Some((key, record?)))
    }
}

/// The obsolete display can be retired only after the canonical manifest is
/// present in the level attachment. Never move or replace the original block.
pub(crate) fn flush_legacy(h: &mut dyn ServerHost, dim: &str) -> bool {
    persist::store(h, dim)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mod_api::{BlockStateRecord, testing::FakeHost};

    fn state(slot: u32) -> BlockState {
        BlockStateRecord::new(mod_api::__private::parts_installation::block_key(slot), 0).into()
    }

    #[test]
    fn edited_moving_carriage_immediately_round_trips_attachment_restores_and_disassembles_once() {
        mod_api::__private::part_tests::game_thread();
        let _phase = mod_api::__private::PhaseOwner::scope(mod_api::__private::ModPhase::World);
        const DIM: &str = "c27_qa_412_train_plot_add";
        let mut h = FakeHost::new();
        let (_, mut t) = super::super::tests::fixtures();
        let prior_pose = (t.cars[0].origin, t.cars[0].rotation);
        let train = t.id;
        let base = t.cars[0].plot;
        let old = t.cars[0].cells.clone();
        let body = t.cars[0].body.unwrap();
        t.speed = 0.3; // no stopped-train / twentieth-tick save shortcut
        db().insert(
            DIM.to_owned(),
            LevelTrains {
                trains: BTreeMap::from([(train, t)]),
                loaded: true,
                ..Default::default()
            },
        );
        assert!(persist::store(&mut h, DIM));
        let deck = IVec3::Z + IVec3::Y;
        let cargo = IVec3::NEG_X + IVec3::Y;
        let outsider = base + IVec3::X * 37; // not read, rehomed or swept by geometry
        let marker = state(703);
        let mut plot = HashMap::from([
            (base, state(700)),
            (base + IVec3::Y, state(701)),
            (base + deck, state(702)),
            (base + cargo, marker),
            (outsider, state(704)),
        ]);
        h.registries
            .resolve_items([mod_api::Identifier::parse("minecraft:amethyst_shard").unwrap()])
            .unwrap();
        let item = crate::sawing::stack_of(&h, "minecraft:amethyst_shard", 7).unwrap();
        h.level
            .block_entity((base + cargo).to_array())
            .with_items(3)
            .items
            .as_mut()
            .unwrap()
            .slots[1] = Some(item.clone());
        assert!(!remember_added(
            &mut h,
            DIM,
            train,
            Some(body + 1),
            base,
            deck
        ));
        assert!(!remember_added(
            &mut h,
            DIM,
            train,
            Some(body),
            base + IVec3::X,
            deck
        ));
        assert!(remember_added(&mut h, DIM, train, Some(body), base, deck));
        assert!(remember_added(&mut h, DIM, train, Some(body), base, cargo));
        assert_eq!(
            plot_owner(DIM, base, Some(cargo)),
            Some((train, Some(body), true))
        );
        assert!(!remember_added(&mut h, DIM, train, Some(body), base, cargo));
        assert!(!can_remove_editable(DIM, train, body, base, old[0]));
        assert!(can_remove_editable(DIM, train, body, base, cargo));
        assert_eq!(removable_snapshot(DIM, train, body, base), HashSet::from([old[1], deck, cargo]));
        assert!(removable_snapshot(DIM, train, body, base + IVec3::X).is_empty());

        // Round-trip bytes and the real SDK attachment. Discard the train
        // table as soon as the accepted click returns, without any later tick.
        let saved = persist::SAVED
            .get_existing(&mut h as &mut dyn ServerHost, Holder::Level)
            .unwrap()
            .unwrap();
        let bytes = Tag::Compound(saved).to_network_bytes().unwrap();
        let (Tag::Compound(decoded), used) = Tag::from_network_bytes(&bytes, None).unwrap() else {
            panic!()
        };
        assert_eq!(bytes.len(), used);
        assert!(persist::decode(&decoded).is_some());
        db().remove(DIM);
        assert!(persist::load(&mut h, DIM));
        let mut restored = db()[DIM].trains[&train].clone();
        let c = &mut restored.cars[0];
        assert_eq!(c.body, None);
        assert_eq!(c.cells, [old[0], old[1], deck, cargo]);
        assert_eq!(c.added, [deck, cargo]);
        assert_eq!(c.extent().0, IVec3::NEG_X);
        assert_eq!((c.origin, c.rotation), prior_pose);
        let mut w = LevelWorld::new();
        let mut read = vec![];
        let id = assemble::restore_body(&mut w, train, c, |local| {
            let at = base + local;
            read.push(at);
            Some((
                BlockSpec {
                    local,
                    boxes: vec![[0., 0., 0., 1., 1., 1.]],
                    material: material_for("minecraft:stone"),
                },
                *plot.get(&at)?,
            ))
        })
        .unwrap();
        assert_eq!(w.scene.body_count(), 1);
        assert_eq!(w.scene.body(id).unwrap().specs.len(), 4);
        assert_eq!(read.len(), 4);
        assert!(!read.contains(&outsider));
        let sub = &w.subs[&id];
        assert_eq!(sub.train, Some(train));
        assert_eq!(sub.plot, Some(base));
        assert!(
            sub.visuals
                .iter()
                .all(|v| v.uid == 0 && v.display.is_none())
        );
        assert_eq!(
            sub.visuals.iter().find(|v| v.local == cargo).unwrap().state,
            marker
        );
        assert_eq!(
            h.level
                .block_entity_at((base + cargo).to_array())
                .unwrap()
                .items
                .as_ref()
                .unwrap()
                .slots[1],
            Some(item)
        );

        w.scene.step(0.05, 4); // track-driven, not a separate falling display.
        let pose = w.scene.pose(id).unwrap();
        assert!(pose.origin.distance(prior_pose.0) < 1e-7);
        let mapping = assemble::disassembly_positions(c, &pose).collect::<HashMap<_, _>>();
        assert_eq!(mapping.len(), 4);
        assert_eq!(mapping.values().collect::<HashSet<_>>().len(), 4);
        assert_eq!(mapping[&(base + cargo)], IVec3::new(6, 2, 0));
        // Nothing in the attachment duplicates container contents; native
        // disassembly takes its source from exactly this backing position.
        assert_eq!(plot.remove(&(base + cargo)), Some(marker));
        assert_eq!(plot[&outsider], state(704));
        assert!(
            !bytes
                .windows("minecraft:amethyst_shard".len())
                .any(|row| row == b"minecraft:amethyst_shard")
        );
        db().remove(DIM);
    }

    #[test]
    fn recovered_saved_shape_refuses_unknown_and_leased_extent_survives_removal() {
        let (_, mut t) = super::super::tests::fixtures();
        let c = &mut t.cars[0];
        let left = IVec3::NEG_X;
        assert!(c.append(left));
        assert!(!c.append(IVec3::new(-129, 0, 0)));
        assert!(valid(&c.cells, &c.added, &c.bogeys, c.leased));
        assert!(!valid(&c.cells, &[], &c.bogeys, c.leased)); // no guessing old negative coordinates
        assert!(!valid(&c.cells, &[left, left], &c.bogeys, c.leased));
        assert!(!valid(&c.cells, &[IVec3::ZERO], &c.bogeys, c.leased));
        let mut w = LevelWorld::new();
        let body = assemble::restore_body(&mut w, t.id, c, |local| {
            (local != left).then_some((
                BlockSpec {
                    local,
                    boxes: vec![],
                    material: material_for("minecraft:stone"),
                },
                state(701),
            ))
        });
        assert!(body.is_none());
        assert_eq!(w.scene.body_count(), 0);
        assert!(!c.remove_editable(IVec3::ZERO));
        assert!(c.remove_editable(left));
        assert_eq!(c.extent().0, left);
        assert!(valid(&c.cells, &c.added, &c.bogeys, c.leased));
    }
    #[test]
    fn legacy_only_exact_unique_identity_can_provide_migration_evidence() {
        let base = IVec3::new(20_000_256, 300, 20_000_256);
        let elsewhere = base + IVec3::X * 512;
        let mut old = LegacyClaims::new();
        old.add(base, IVec3::X, 12);
        old.add(base, IVec3::X, 18);
        old.add(base, IVec3::X, 12); // a third copy cannot make it unique again
        old.add(elsewhere, IVec3::X, 19);
        assert_eq!(
            old.unique().collect::<Vec<_>>(),
            [((elsewhere, IVec3::X), 19)]
        );
        let exact = crate::unique_saved_cell(&[crate::cell_tag("pbl", IVec3::NEG_X)], "pbl");
        assert_eq!(exact, Ok(Some(IVec3::NEG_X)));
        assert!(crate::unique_saved_cell(&["pbq1_2_3".into(), "pbq7_8_9".into()], "pbq").is_err());
        assert!(crate::unique_saved_cell(&["pblnot_a_coord".into()], "pbl").is_err());
        assert!(!safe_local(IVec3::new(i32::MIN, 0, 0)));
    }
}
