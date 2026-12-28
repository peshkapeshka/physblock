//! `SubLevel.getName`: a contraption is called what its nameplates say.
//!
//! The name stays when the plates are gone: it is kept as a tag on the contraption's first display entity.

use super::*;
use crate::{LevelWorld, api::bodies::Bodies};
use std::sync::{LazyLock, Mutex};

const TAG: &str = "pbn";
/// `NameplateBlockEntity.lazyTick`.
const LAZY: u64 = 10;

/// The name of one contraption.
#[derive(Default)]
pub(crate) struct Named {
    name: Option<String>,
    /// What is written on which entity.
    tag: Option<(mod_api::EntityRef, String)>,
}

impl Named {
    pub(crate) fn found(tags: impl Iterator<Item = String>) -> Named {
        Named { name: tags.filter_map(|t| read(&t)).next(), tag: None }
    }
}

fn tag(name: &str) -> String {
    TAG.chars().chain(name.bytes().flat_map(|b| format!("{b:02x}").into_bytes().into_iter().map(char::from))).collect()
}

pub(crate) fn read(tag: &str) -> Option<String> {
    let hex = tag.strip_prefix(TAG)?;
    let bytes: Option<Vec<u8>> = (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok()).collect();
    String::from_utf8(bytes?).ok().filter(|n| !n.is_empty())
}

/// Plates of a contraption by the state of its shape.
#[derive(Default)]
struct Known {
    rev: u64,
    plates: Vec<IVec3>,
}

#[derive(Default)]
struct Server {
    ticks: HashMap<String, u64>,
    known: HashMap<(String, u64), Known>,
    /// What a plate said when it was last looked at.
    said: HashMap<(String, IVec3), String>,
    /// By plot, for whoever asks with a cell.
    names: Vec<(LevelRef, IVec3, String)>,
}

static SERVER: LazyLock<Mutex<Server>> = LazyLock::new(Default::default);

fn server<R>(f: impl FnOnce(&mut Server) -> R) -> R {
    f(&mut SERVER.lock().unwrap_or_else(|e| e.into_inner()))
}

pub(super) fn clear_server() {
    server(|s| *s = Server::default());
}

/// The name of the contraption whose plot has this cell.
pub(crate) fn at(level: LevelRef, cell: IVec3) -> Option<String> {
    let slot = plot_of(cell)?;
    server(|s| s.names.iter().find(|n| n.0 == level && n.1 == slot).map(|n| n.2.clone()))
}

fn plot_of(cell: IVec3) -> Option<IVec3> {
    crate::plot::in_area(cell.x, cell.z).then(|| {
        let s = crate::plot::slot_of(cell);
        IVec3::new(s.0 as i32, 0, s.1 as i32)
    })
}

pub(super) fn of(b: &Bodies<'_>, body: u64) -> String {
    b.world.subs.get(&body).and_then(|s| s.named.name.clone()).unwrap_or_default()
}

/// Which name wins: a plate written on since the last look, else the contraption's, else a plate's that joined it.
fn settle(own: Option<&str>, plates: &[(String, Option<String>)]) -> Option<String> {
    let new = plates.iter().find(|(now, before)| before.as_ref().is_some_and(|b| b != now));
    new.map(|p| p.0.clone()).or_else(|| own.map(str::to_owned)).or_else(|| plates.iter().map(|p| &p.0).find(|n| !n.is_empty()).cloned())
}

pub(super) fn bodies_tick(host: &mut dyn ServerHost, b: &mut Bodies<'_>) {
    let dim = b.dimension.to_owned();
    let tick = server(|s| {
        let t = s.ticks.entry(dim.clone()).or_default();
        *t += 1;
        *t
    });
    if tick % LAZY != 0 {
        return;
    }
    let level = b.level;
    let ids: Vec<u64> = b.world.subs.keys().copied().collect();
    let mut names = Vec::new();
    for id in &ids {
        let Some(sub) = b.world.subs.get(id) else { continue };
        let Some(base) = sub.plot.filter(|_| sub.plot_ready) else { continue };
        let known = server(|s| s.known.get(&(dim.clone(), *id)).filter(|k| k.rev == sub.rev).map(|k| k.plates.clone()));
        let cells = known.unwrap_or_else(|| {
            let is = |v: &&crate::Visual| host.block_state_string(v.state).is_some_and(|s| nameplate::is_plate(kinetics::block_of(&s)));
            let plates: Vec<IVec3> = sub.visuals.iter().filter(is).map(|v| v.local).collect();
            server(|s| s.known.insert((dim.clone(), *id), Known { rev: sub.rev, plates: plates.clone() }));
            plates
        });
        let own = sub.named.name.clone();
        // Of a row only its controller, and only while it is not waxed.
        let plates: Vec<IVec3> = cells.iter().map(|c| base + *c).filter(|p| nameplate::target(&*host, level, *p) == Some(*p)).collect();
        let said: Vec<(String, Option<String>)> = plates
            .iter()
            .map(|p| (nameplate::said(&*host, level, *p), server(|s| s.said.get(&(dim.clone(), *p)).cloned())))
            .collect();
        let name = settle(own.as_deref(), &said);
        for (p, (now, _)) in plates.iter().zip(&said) {
            let name = name.clone().unwrap_or_default();
            if *now != name {
                nameplate::say(host, level, *p, &name);
            }
            server(|s| s.said.insert((dim.clone(), *p), name));
        }
        if let (Some(n), Some(slot)) = (&name, plot_of(base)) {
            names.push((level, slot, n.clone()));
        }
        keep(host, b.world, *id, name);
    }
    server(|s| {
        s.known.retain(|(d, id), _| *d != dim || ids.contains(id));
        s.names.retain(|n| n.0 != level);
        s.names.extend(names);
    });
}

/// Writes the name down where the world saves it.
fn keep(host: &mut dyn ServerHost, world: &mut LevelWorld, id: u64, name: Option<String>) {
    let Some(sub) = world.subs.get_mut(&id) else { return };
    sub.named.name = name;
    let Some(display) = sub.visuals.iter().find_map(|v| v.display) else { return };
    let want = sub.named.name.as_deref().filter(|n| !n.is_empty()).map(|n| (display.entity(), tag(n)));
    if sub.named.tag != want {
        if let Some((e, old)) = sub.named.tag.take() {
            let _ = e.remove_tag(host, &old);
        }
        if let Some((e, new)) = &want {
            let _ = e.add_tag(host, new);
        }
        sub.named.tag = want;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn any_name_fits_a_tag() {
        for n in ["Flying Dutchman", "Ёж 🦔", "a_b:c"] {
            assert_eq!(read(&tag(n)).as_deref(), Some(n));
        }
        assert!(read("pbn").is_none() && read("pbn4").is_none() && read("pbm1_2").is_none());
    }

    #[test]
    fn a_plate_written_on_names_the_contraption() {
        let p = |now: &str, before: Option<&str>| (now.to_owned(), before.map(str::to_owned));
        // Joined with a text, joined empty, changed, brought to a named one.
        assert_eq!(settle(None, &[p("", None), p("Boat", None)]).as_deref(), Some("Boat"));
        assert_eq!(settle(None, &[p("", None)]), None);
        assert_eq!(settle(Some("Boat"), &[p("Boat", Some("Boat")), p("Ship", Some("Boat"))]).as_deref(), Some("Ship"));
        assert_eq!(settle(Some("Boat"), &[p("Raft", None)]).as_deref(), Some("Boat"));
        assert_eq!(settle(Some("Boat"), &[]).as_deref(), Some("Boat"));
    }
}
