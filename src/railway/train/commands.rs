//! Create 6.0.10 (MIT): `DumpRailwaysCommand` (`/create trains`) and `TrainCommand`
//! (`/create train remove|tp <id>`).
use super::*;
use mod_api::{CommandArgumentValue as Value, CommandSource, RunModCommandEvent, Text};
use mod_api::text::{TextClick, TextHover, TextStyle};

const WHITE: &str = "#FFFFFF";
const BLUE: &str = "#AAC8E0";
const DARK_BLUE: &str = "#88A5B7";
const DARKER_BLUE: &str = "#6B8694";
const BRIGHT: &str = "#FFEFEF";
const ORANGE: &str = "#FFAD60";

pub(crate) fn register(out: &mut Vec<mod_api::Command>) {
    for root in ["create", "c"] {
        for usage in ["trains", "train remove <train:word>", "train tp <train:word>"] {
            out.push(mod_api::Command::op(&format!("{root} {usage}"), 2));
        }
    }
}

pub(crate) fn run(h: &mut dyn ServerHost, event: &RunModCommandEvent<'_>) -> bool {
    let words: Vec<&str> = event.command.literals.iter().map(String::as_str).collect();
    let player = match event.source {
        CommandSource::Player { player, .. } => Some(*player),
        _ => None,
    };
    let id = || match event.command.arguments.iter().find(|a| a.name == "train").map(|a| &a.value) {
        Some(Value::String(s)) => parse_id(s).ok_or("Invalid UUID".to_owned()),
        _ => Err("Invalid UUID".to_owned()),
    };
    let done = match words[..] {
        ["create" | "c", "trains"] => {
            let dim = event.command.dimension.id(&*h).unwrap_or_else(|| "minecraft:overworld".into());
            let at = player.and_then(|p| p.entity().position(&*h)).map_or(DVec3::ZERO, DVec3::from_array);
            for line in report(&*h, &dim, at) {
                say(h, player, line);
            }
            return true;
        }
        ["create" | "c", "train", "remove"] => id().and_then(|id| remove(h, id)),
        ["create" | "c", "train", "tp"] => id().and_then(|id| teleport(h, player, id)),
        _ => return false,
    };
    match done {
        Ok(text) => say(h, player, text),
        Err(text) => say(h, player, paint(text, "red"))
    }
    true
}

/// Command feedback never reaches the chat of a player in this version, a direct message does.
fn say(h: &mut dyn ServerHost, player: Option<mod_api::PlayerRef>, text: Text) {
    let _ = match player {
        Some(p) => p.tell(h, text).map(|_| ()).map_err(|e| format!("{e:?}")),
        None => h.commands().feedback(text).map(|_| ()).map_err(|e| format!("{e:?}")),
    };
}

fn parse_id(s: &str) -> Option<u128> {
    let parts: Vec<&str> = s.split('-').collect();
    let sizes = [8, 4, 4, 4, 12];
    if parts.len() != 5 || !parts.iter().zip(sizes).all(|(p, n)| p.len() == n && p.bytes().all(|b| b.is_ascii_hexdigit())) {
        return None;
    }
    u128::from_str_radix(&parts.concat(), 16).ok()
}
fn short(id: u128) -> String {
    create::uuid_text(id)[..5].to_owned()
}
fn missing(id: u128) -> String {
    format!("No Train with id {}[...] was found", short(id))
}
fn paint(s: impl Into<String>, color: &str) -> Text {
    Text::literal(s).with_style(style(color))
}
fn style(color: &str) -> TextStyle {
    let mut t = TextStyle::default();
    t.color = Some(color.to_owned());
    t
}

/// `Train.getPresentDimensions` with `getPositionInDimension`: the first carriage's leading bogey in each.
fn places(home: &str, t: &Train) -> Vec<(String, IVec3)> {
    let mut out: Vec<(String, IVec3)> = vec![];
    for c in &t.cars {
        let contacts = |dim: &str| {
            let here: Vec<DVec3> = c.axles.iter().map(|a| network::convert(a.contact, home, dim))
                .filter(|&p| network::home_at(p)).take(2).collect();
            (!here.is_empty()).then(|| here.iter().sum::<DVec3>() / here.len() as f64)
        };
        for dim in [Some(home), super::super::portal::linked(home)].into_iter().flatten() {
            if !out.iter().any(|(d, _)| d == dim) && let Some(p) = contacts(dim) {
                out.push((dim.to_owned(), p.floor().as_ivec3()));
            }
        }
    }
    out
}

fn report(h: &dyn ServerHost, dim: &str, at: DVec3) -> Vec<Text> {
    let mut out = vec![];
    let mut say = |s: String, color: &str| out.push(paint(s, color));
    let mut graphs = network::summaries(dim, at);
    graphs.sort_by(|a, b| a.distance.total_cmp(&b.distance));
    let mut trains: Vec<(String, Train)> = db().iter()
        .flat_map(|(d, l)| l.trains.values().map(|t| (d.clone(), t.clone()))).collect();
    let far = |(home, t): &(String, Train)| places(home, t).into_iter().filter(|(d, _)| d == dim)
        .map(|(_, p)| p.as_dvec3().distance_squared(at)).fold(f64::MAX, f64::min);
    trains.sort_by(|a, b| far(a).total_cmp(&far(b)).then(a.1.id.cmp(&b.1.id)));

    say(String::new(), WHITE);
    say("-+------<< Train Summary: >>------+-".into(), WHITE);
    say(format!("Track Networks: {}", graphs.len()), BLUE);
    say(format!("Signal Groups: {}", graphs.iter().map(|g| operations::signals_on(&g.dim, g.id).1).sum::<usize>()), BLUE);
    say(format!("Trains: {}", trains.len()), BLUE);
    say(String::new(), WHITE);
    if !graphs.is_empty() {
        say("Nearest Graphs: ".into(), ORANGE);
        say(String::new(), WHITE);
        for g in graphs.iter().take(5) {
            say(format!("{} with {} Nodes", short(g.id), g.nodes), WHITE);
            let signals = operations::signals_on(&g.dim, g.id).0;
            if signals > 0 {
                say(format!(" -> {signals} Signals"), BLUE);
            }
            if g.stations > 0 {
                say(format!(" -> {} Stations", g.stations), BLUE);
            }
        }
        say(String::new(), WHITE);
        if graphs.len() > 5 {
            say("[...]".into(), WHITE);
            say(String::new(), WHITE);
        }
    }
    if !trains.is_empty() {
        say("Nearest Trains: ".into(), ORANGE);
        say(String::new(), WHITE);
        for (home, t) in trains.iter().take(5) {
            out.push(paint(format!("┬{}: ", short(t.id)), BRIGHT).append(name_text(&t.name))
                .append(Text::literal(format!(", {} Wagons", t.cars.len()))));
            let mut say = |s: String, color: &str| out.push(paint(s, color));
            if t.derailed {
                say("├─Derailed".into(), ORANGE);
            } else if let Some(a) = t.cars.first().and_then(|c| c.axles.first()) {
                say(format!("├─On Track: {}", short(a.pos.graph)), BLUE);
            }
            if let Some(name) = h.entity_by_uuid(mod_api::EntityUuid(t.owner)).and_then(|e| e.name(h)) {
                say(format!("├─Owned by {name}"), BLUE);
            }
            let stop = |id: u128| [Some(home.as_str()), super::super::portal::linked(home)].into_iter().flatten()
                .flat_map(network::station_targets).find(|s| s.id == id).map(|s| s.name);
            if let Some(name) = t.station.and_then(stop) {
                say(format!("├─Waiting at: {name}"), BLUE);
            } else if let Some(name) = t.destination.and_then(stop) {
                let left = projected_travel(t).map_or(0., |p| p.distance.remaining);
                say(format!("├─Travelling to {name} ({}m away)", left.floor()), DARK_BLUE);
            }
            match operations::schedule::entry(t.id) {
                Some((entry, "Paused")) => say(format!("├─Schedule, Entry {entry}, Paused"), DARK_BLUE),
                Some((entry, state)) => say(format!("├─Schedule, Entry {entry}, {state}"), BLUE),
                None => say("├─Idle, No Schedule".into(), DARK_BLUE),
            }
            let places = places(home, t);
            if places.len() > 1 {
                say("├─Travelling between Dimensions:".into(), DARKER_BLUE);
            }
            for (dim, p) in places {
                say(format!("├─In {dim} near [{}, {}, {}]", p.x, p.y, p.z), DARKER_BLUE);
            }
            out.push(button("├─", "Teleport", DARK_BLUE, "tp", "Click to teleport to ", t));
            out.push(button("└─", "Remove", BLUE, "remove", "Click to remove ", t));
            out.push(paint("", WHITE));
        }
        if trains.len() > 5 {
            out.push(paint("[...]", WHITE));
            out.push(paint("", WHITE));
        }
    }
    out.push(paint("-+--------------------------------+-", WHITE));
    out
}

fn button(branch: &str, label: &str, color: &str, verb: &str, hint: &str, t: &Train) -> Text {
    let mut s = style(color);
    s.click = Some(TextClick::RunCommand(format!("/c train {verb} {}", create::uuid_text(t.id))));
    s.hover = Some(TextHover::Text(Box::new(Text::literal(hint).append(name_text(&t.name)))));
    paint(branch, color).append(Text::literal("[").with_style(s).append(paint(label, ORANGE)).append(Text::literal("]")))
}

fn lookup(id: u128) -> Option<(String, Train)> {
    db().iter().find_map(|(d, l)| Some((d.clone(), l.trains.get(&id)?.clone())))
}

fn teleport(h: &mut dyn ServerHost, player: Option<PlayerRef>, id: u128) -> Result<Text, String> {
    let p = player.ok_or("A player is required to run this command here")?;
    if p.is_creative(&*h) != Some(true) && p.is_spectator(&*h) != Some(true) {
        return Err("Can only teleport to train when in Creative or Spectator Mode!".into());
    }
    let (home, t) = lookup(id).ok_or_else(|| missing(id))?;
    let nowhere = "Unable to teleport to Train. No valid location found";
    let (dim, at) = places(&home, &t).into_iter().next().ok_or(nowhere)?;
    let line = format!("execute in {dim} run tp {} {} {} {}", create::uuid_text(p.uuid()), at.x, at.y + 5, at.z);
    if !h.commands().run_command_with_output(&line).success {
        return Err(nowhere.into());
    }
    Ok(Text::literal("Teleported to Train '").append(name_text(&t.name)).append(Text::literal("' successfully")))
}

/// Carriages of removed trains, by the dimension they stand in, until their hidden blocks are cleared.
static REMOVED: Mutex<Vec<(String, Carriage)>> = Mutex::new(vec![]);

/// `Train.invalid`: the train and everything on it are gone.
fn remove(h: &mut dyn ServerHost, id: u128) -> Result<Text, String> {
    let (home, t) = lookup(id).ok_or_else(|| missing(id))?;
    if journal::busy(&home) {
        return Err("Trains are being saved right now, try again".into());
    }
    let other = super::super::portal::linked(&home);
    let mut levels = vec![];
    for (dim, l) in db().iter_mut() {
        // A copy left in `handed` would bring the train back after loading.
        if l.trains.remove(&id).is_some() | l.handed.remove(&id).is_some() | l.recovered.remove(&id).is_some() {
            l.saved_dirty = true;
            levels.push(dim.clone());
        }
    }
    operations::schedule::forget(id);
    for dim in [Some(home.as_str()), other].into_iter().flatten() {
        riders::dismount(h, dim, &t);
    }
    let mut gone = REMOVED.lock().unwrap_or_else(|e| e.into_inner());
    for c in t.cars {
        if let Some(dim) = if c.away.is_some() { other } else { Some(home.as_str()) } {
            gone.push((dim.to_owned(), c));
        }
    }
    Ok(Text::literal("Train '").append(name_text(&t.name)).append(Text::literal("' removed successfully")))
}

/// The hidden blocks and bodies of removed trains standing in `dim`. Waits for their chunks.
pub(super) fn clear_removed(h: &mut dyn ServerHost, l: LevelRef, dim: &str, w: &mut LevelWorld) {
    let mine: Vec<Carriage> = {
        let mut gone = REMOVED.lock().unwrap_or_else(|e| e.into_inner());
        if gone.is_empty() {
            return;
        }
        let (mine, rest) = std::mem::take(&mut *gone).into_iter().partition(|(d, _)| d == dim);
        *gone = rest;
        let mine: Vec<(String, Carriage)> = mine;
        mine.into_iter().map(|(_, c)| c).collect()
    };
    let Some(air) = h.block_state_id("minecraft:air") else { return };
    for c in mine {
        let home = c.away.is_none();
        if let Some(body) = c.body_in(home) {
            w.subs.remove(&body);
            w.scene.remove_body(body);
        }
        // Blocks still on their way through a portal exist only in the train's own data.
        let placed = c.transit.as_ref().is_none_or(|t| t.installed);
        if placed && !assemble::clear(h, l, &c, air) {
            assemble::wake(h, dim, &c);
            let mut c = c;
            c.body = None;
            if let Some(a) = &mut c.away {
                a.body = None;
            }
            REMOVED.lock().unwrap_or_else(|e| e.into_inner()).push((dim.to_owned(), c));
            continue;
        }
        assemble::release(h, dim, &c);
    }
}
pub(super) fn unload(dim: &str) {
    REMOVED.lock().unwrap_or_else(|e| e.into_inner()).retain(|(d, _)| d != dim);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ids_are_read_back_as_they_are_shown() {
        let id = 0x0123_4567_89ab_cdef_0011_2233_4455_6677;
        assert_eq!(parse_id(&create::uuid_text(id)), Some(id));
        assert_eq!(short(id), "01234");
        for bad in ["", "01234", "g1234567-89ab-cdef-0011-223344556677", "+1234567-89ab-cdef-0011-223344556677"] {
            assert_eq!(parse_id(bad), None, "{bad}");
        }
    }
}
