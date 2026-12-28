//! `/create …` and its short form `/c …`: Create 6.0.10 `AllCommands` (`PassengerCommand`,
//! `CouplingCommand`, `CloneCommand`, `GlueCommand`, `HighlightCommand` and
//! `ReplaceInCommandBlocksCommand`). `overlay` is in `cfg/ui.rs`.

use super::*;
use create::GlueBox;
use mod_api::{ClipBlock, ClipFluid, CommandArgumentValue as Value, EntityRef, LivingRef, PayloadCodec, Tag};

/// Command and permission level.
const USAGES: &[(&str, u8)] = &[
    ("passenger <rider:entity> <vehicle:entity>", 2),
    ("coupling add <cart1:entity> <cart2:entity>", 2),
    ("coupling add <carts:entities>", 2),
    ("coupling remove <cart1:entity> <cart2:entity>", 2),
    ("coupling removeAll <cart:entity>", 2),
    ("clone", 2),
    ("clone <begin:block_pos> <end:block_pos> <destination:block_pos>", 2),
    ("clone <begin:block_pos> <end:block_pos> <destination:block_pos> skipBlocks", 2),
    ("glue <from:block_pos> <to:block_pos>", 2),
    ("highlight", 0),
    ("highlight <pos:block_pos>", 0),
    ("highlight <pos:block_pos> <players:players>", 0),
    ("util replaceInCommandBlocks <begin:block_pos> <end:block_pos> <toReplace:string> <replaceWith:string>", 2),
];

pub(crate) fn register(out: &mut Vec<mod_api::Command>) {
    // `SimCommand`; its `lock` needs the selectors of Sable and is left out.
    out.push(mod_api::Command::op("simulated glue <from:block_pos> <to:block_pos>", 2));
    for root in ["create", "c"] {
        for (usage, level) in USAGES {
            out.push(mod_api::Command::op(&format!("{root} {usage}"), *level));
            if let Some(u) = usage.strip_prefix("util ") {
                out.push(mod_api::Command::op(&format!("{root} u {u}"), *level));
            }
        }
    }
}

const CLIENT_USAGES: &[(&str, u8)] = &[
    ("dismissFabulousWarning", 0),
    ("util camera reset", 0),
    ("util camera <multiplier:number>", 0),
    ("util angle <players:players> yaw <degrees:number>", 2),
    ("util angle <players:players> pitch <degrees:number>", 2),
    ("util angle <players:players> mode <mode:word>", 2),
    ("util angle <players:players> mode <mode:word> <speed:number>", 2),
];

pub(crate) fn register_client(out: &mut Vec<mod_api::Command>) {
    for root in ["create", "c"] {
        for (usage, level) in CLIENT_USAGES {
            out.push(mod_api::Command::op(&format!("{root} {usage}"), *level));
            if let Some(u) = usage.strip_prefix("util ") {
                out.push(mod_api::Command::op(&format!("{root} u {u}"), *level));
            }
        }
    }
}

/// `CameraAngleAnimationService`: yaw and pitch on their way to a target.
struct Turning {
    /// Where the angle is, where it was a tick ago and where it goes.
    angles: [Option<[f32; 3]>; 2],
    exponential: bool,
    speed: f32,
}
static TURNING: Mutex<Turning> = Mutex::new(Turning { angles: [None; 2], exponential: false, speed: -1.0 });

/// Commands of the client: `CameraDistanceCommand`, `CameraAngleCommand`, `FabulousWarningCommand`.
pub(crate) fn run_client(host: &mut dyn ClientHost, input: &str) -> bool {
    let words: Vec<&str> = input.trim_start_matches('/').split_ascii_whitespace().collect();
    let Some(("create" | "c", rest)) = words.split_first().map(|(a, b)| (*a, b)) else { return false };
    let number = |s: &str| s.parse::<f32>().ok().filter(|v| v.is_finite());
    match rest {
        ["dismissFabulousWarning"] => {
            cfg::set_bool(cfg::IGNORE_FABULOUS_WARNING, true);
            let _ = host.chat_line(Text::literal("Disabled Fabulous graphics warning"));
            true
        }
        ["util" | "u", "camera", to] => {
            let to = if *to == "reset" { Some(1.0) } else { number(to).filter(|v| *v >= 1.0) };
            to.map(client::zoom_out).is_some()
        }
        ["util" | "u", "angle", .., what @ ("yaw" | "pitch"), degrees] => {
            let (Some(to), Some(now)) = (number(degrees), host.local_rotation()) else { return false };
            let i = usize::from(*what == "pitch");
            let now = wrap(now[i]);
            TURNING.lock().unwrap_or_else(|e| e.into_inner()).angles[i] = Some([now, now, now + wrap(to - now)]);
            true
        }
        ["util" | "u", "angle", .., "mode", mode] => set_mode(mode, None),
        ["util" | "u", "angle", .., "mode", mode, speed] => number(speed).is_some_and(|v| v >= 0.0 && set_mode(mode, Some(v))),
        _ => false,
    }
}

fn set_mode(mode: &str, speed: Option<f32>) -> bool {
    let exponential = match mode {
        "LINEAR" => false,
        "EXPONENTIAL" => true,
        _ => return false,
    };
    let mut t = TURNING.lock().unwrap_or_else(|e| e.into_inner());
    t.exponential = exponential;
    t.speed = speed.unwrap_or(t.speed);
    true
}

/// `Mth.wrapDegrees`.
fn wrap(a: f32) -> f32 {
    (a + 180.0).rem_euclid(360.0) - 180.0
}

pub(crate) fn client_tick(host: &mut dyn ClientHost) {
    let mut t = TURNING.lock().unwrap_or_else(|e| e.into_inner());
    if t.angles == [None; 2] {
        return;
    }
    let Some(mut look) = host.local_rotation() else {
        t.angles = [None; 2];
        return;
    };
    let speed = if t.speed > 0.0 { t.speed } else if t.exponential { 0.25 } else { 2.0 };
    let exponential = t.exponential;
    for (angle, look) in t.angles.iter_mut().zip(look.iter_mut()) {
        let Some([now, before, to]) = angle else { continue };
        *before = *now;
        let left = *to - *now;
        *now += if exponential { left * speed } else { left.clamp(-speed, speed) };
        *look = *now;
        if (*to - *now).abs() < 1e-5 && (*now - *before).abs() < 1e-5 {
            *angle = None;
        }
    }
    let _ = host.set_local_rotation(look[0], look[1]);
}

/// `HighlightPacket`.
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct Highlight {
    pub x: i32,
    pub y: i32,
    pub z: i32,
}
pub(crate) static TO_CLIENT: OnceLock<ToClient<Highlight>> = OnceLock::new();

pub(crate) fn on_highlight(m: Highlight) {
    let at = IVec3::new(m.x, m.y, m.z).as_dvec3();
    crate::create_outlines::flash_for(at, at + 1.0, 0xee_eeee, 200);
}

/// The success line, or the failure.
type Reply = Result<Vec<String>, String>;

/// True: it was ours.
pub(crate) fn run(host: &mut dyn ServerHost, event: &RunModCommandEvent<'_>) -> bool {
    let lits: Vec<&str> = event.command.literals.iter().map(String::as_str).collect();
    if lits == ["simulated", "glue"] {
        let at = |name: &str| match event.command.arguments.iter().find(|a| a.name == name).map(|a| &a.value) {
            Some(Value::BlockPos(p)) => Some(IVec3::from_array(*p)),
            _ => None,
        };
        // `SimCommand.glueArea`: honey glue over the whole area.
        if let (Some(dim), Some(from), Some(to)) = (event.command.dimension.id(&*host), at("from"), at("to")) {
            create::add_glue(host, &dim, GlueBox { honey: true, ..GlueBox::new(from, to) });
        }
        return true;
    }
    let Some(("create" | "c", rest)) = lits.split_first().map(|(a, b)| (*a, b)) else { return false };
    // Those are `railway::train::commands`.
    if matches!(rest.first(), Some(&("train" | "trains"))) {
        return false;
    }
    let Some(dim) = event.command.dimension.id(&*host) else { return true };
    let arg = |name: &str| event.command.arguments.iter().find(|a| a.name == name).map(|a| &a.value);
    let entity = |name: &str| match arg(name) {
        Some(Value::Entity(e)) => Ok(*e),
        _ => Err(String::new()),
    };
    let at = |name: &str| match arg(name) {
        Some(Value::BlockPos(p)) => Ok(IVec3::from_array(*p)),
        _ => Err(String::new()),
    };
    let text = |name: &str| match arg(name) {
        Some(Value::String(s)) => s.as_str(),
        _ => "",
    };
    let player = match event.source {
        CommandSource::Player { player, .. } => Some(*player),
        _ => None,
    };
    let reply: Reply = (|| match rest {
        ["passenger", ..] => {
            let (rider, vehicle) = (entity("rider")?, entity("vehicle")?);
            // `/ride` also seats what the call refuses, like an armor stand in a minecart.
            if rider != vehicle
                && !rider.start_riding(host, vehicle, true)
                && let (Some(a), Some(b)) = (rider.uuid(host), vehicle.uuid(host))
            {
                // A selector takes a UUID in its usual written form.
                let text = |u: u128| {
                    let h = format!("{u:032x}");
                    format!("{}-{}-{}-{}-{}", &h[..8], &h[8..12], &h[12..16], &h[16..20], &h[20..])
                };
                let _ = host.commands().run_command_with_output(&format!("ride {} mount {}", text(a), text(b)));
            }
            Ok(vec![])
        }
        ["coupling", what, ..] => {
            let (a, b) = match arg("carts") {
                Some(Value::Entities(all)) => match all[..] {
                    [a, b] => (a, Some(b)),
                    _ => return Err(format!("Your selector targeted {} entities. You can only couple 2 Minecarts at a time.", all.len())),
                },
                _ if *what == "removeAll" => (entity("cart")?, None),
                _ => (entity("cart1")?, Some(entity("cart2")?)),
            };
            coupling(host, what, a, b)
        }
        ["clone"] if arg("begin").is_none() => {
            Ok(vec!["Clones all blocks as well as super glue from the specified area to the target destination".into()])
        }
        ["clone", more @ ..] => clone(host, &dim, at("begin")?, at("end")?, at("destination")?, more.is_empty()),
        ["glue"] => {
            glue(host, &dim, GlueBox::new(at("from")?, at("to")?));
            Ok(vec![])
        }
        ["highlight"] => {
            let players = match arg("players") {
                Some(Value::Players(p)) => p.clone(),
                _ => player.into_iter().collect(),
            };
            let pos = match arg("pos") {
                Some(Value::BlockPos(p)) => IVec3::from_array(*p),
                _ => match player.map(|p| failed_block(&*host, p)) {
                    Some(Some(Some(p))) => p,
                    Some(Some(None)) => return Ok(vec!["Can't highlight a specific position for this issue".into()]),
                    _ => return Ok(vec!["Try looking at a Block that has failed to assemble a Contraption and try again.".into()]),
                },
            };
            if let Some(tx) = TO_CLIENT.get() {
                for p in players {
                    let _ = tx.send(host, p, &Highlight { x: pos.x, y: pos.y, z: pos.z });
                }
            }
            Ok(vec![])
        }
        ["util" | "u", "replaceInCommandBlocks"] => replace(host, &dim, at("begin")?, at("end")?, text("toReplace"), text("replaceWith")),
        _ => Ok(vec![]),
    })();
    match reply {
        Ok(lines) => {
            for line in lines {
                let _ = host.commands().feedback_broadcast(Text::literal(line));
            }
        }
        Err(line) => {
            let _ = host.commands().failure(Text::literal(line));
        }
    }
    true
}

fn coupling(host: &mut dyn ServerHost, what: &str, a: EntityRef, b: Option<EntityRef>) -> Reply {
    if [Some(a), b].into_iter().flatten().any(|e| host.minecart(e).is_none()) {
        return Err("Only Minecarts can be coupled".into());
    }
    let level = a.level(&*host);
    let (Some(l), Some(ua)) = (level, a.uuid(host)) else { return Err(String::new()) };
    let Some(dim) = l.dimension().id(&*host) else { return Err(String::new()) };
    if what == "add" && b.is_some_and(|b| b.level(&*host) != level) {
        return Err("Minecarts have to be in the same Dimension".into());
    }
    match (what, b.and_then(|b| b.uuid(host).map(|u| (b, u)))) {
        ("add", Some((b, ub))) => {
            crate::cart::coupling::couple(host, &dim, (a, ua), (b, ub));
            Ok(vec![])
        }
        ("remove", Some((_, ub))) => Ok(match crate::cart::coupling::couplings(host, &dim, ua) {
            0 => vec!["Minecart has no Couplings Attached".into()],
            _ if crate::cart::coupling::decouple(host, &dim, ua, Some(ub)) == 0 => vec!["The specified Carts are not coupled".into()],
            _ => vec![],
        }),
        ("removeAll", _) => Ok(vec![match crate::cart::coupling::decouple(host, &dim, ua, None) {
            0 => "Minecart has no Couplings Attached".into(),
            n => format!("Removed {n} couplings from the Minecart"),
        }]),
        _ => Err(String::new()),
    }
}

/// A new `SuperGlueEntity`, with its sound.
fn glue(host: &mut dyn ServerHost, dim: &str, area: GlueBox) {
    create::add_glue(host, dim, area);
    let Some(level) = level_of(&*host, dim) else { return };
    let at = (area.lo.as_dvec3() + area.hi.as_dvec3() + 1.0) * 0.5;
    let _ = level.play_sound(host, "minecraft:block.slime_block.place", arr(at), mod_api::SoundSource::Blocks, 0.75, 0.75);
}

fn clone(host: &mut dyn ServerHost, dim: &str, begin: IVec3, end: IVec3, to: IVec3, blocks: bool) -> Reply {
    let (lo, hi) = (begin.min(end), begin.max(end));
    let mut out = Vec::new();
    if blocks {
        // The game's own clone does the same as `cloneBlocks`: blocks, their data and their ticks.
        let p = |v: IVec3| format!("{} {} {}", v.x, v.y, v.z);
        let r = host.commands().run_command_with_output(&format!("execute in {dim} run clone {} {} {} replace force", p(lo), p(hi), p(to)));
        if !r.success {
            return Err(r.feedback.join(" "));
        }
        let size = hi - lo + 1;
        out.push(format!("Successfully cloned {} Blocks", size.x * size.y * size.z));
    }
    let area = GlueBox::new(lo, hi);
    let mut pasted = 0;
    for g in create::glue_boxes(&*host, dim).into_iter().filter(|g| !g.honey) {
        // `collectCropped`.
        let (a, b) = (g.lo.max(area.lo), g.hi.min(area.hi));
        if a.cmple(b).all() {
            create::add_glue(host, dim, GlueBox::new(a, b).shift(to - lo));
            pasted += 1;
        }
    }
    out.push(format!("Successfully applied glue {pasted} times"));
    Ok(out)
}

/// The block that kept the machine the player looks at from assembling: none looked at, none
/// known, or where it is.
fn failed_block(host: &dyn ServerHost, p: PlayerRef) -> Option<Option<IVec3>> {
    let e = p.entity();
    let level = e.level(host)?;
    let eye = DVec3::from_array(e.eye_position(host)?);
    let reach = LivingRef::new(e).attribute_value(host, "minecraft:block_interaction_range")?.clamp(0.0, 64.0);
    let end = eye + DVec3::from_array(e.view_vector(host)?) * reach;
    let hit = level.clip(host, arr(eye), arr(end), ClipBlock::Outline, ClipFluid::None)?;
    if hit.miss {
        return None;
    }
    crate::exception::position(&host.block_entity(level, hit.block)?.data(host)?)
}

fn replace(host: &mut dyn ServerHost, dim: &str, a: IVec3, b: IVec3, from: &str, to: &str) -> Reply {
    let Some(level) = level_of(&*host, dim) else { return Err(String::new()) };
    let (lo, hi) = (a.min(b), a.max(b));
    let mut found = 0;
    for x in lo.x..=hi.x {
        for y in lo.y..=hi.y {
            for z in lo.z..=hi.z {
                let p = [x, y, z];
                let s = crate::transport::state_at(&*host, level, IVec3::new(x, y, z));
                if !matches!(kinetics::block_of(&s), "minecraft:command_block" | "minecraft:chain_command_block" | "minecraft:repeating_command_block") {
                    continue;
                }
                let Some(be) = host.block_entity(level, p) else { continue };
                let Some(Tag::String(old)) = be.data(&*host).and_then(|c| c.get(&"Command".into()).cloned()) else { continue };
                let old = old.to_string_lossy();
                if from.is_empty() || !old.contains(from) {
                    continue;
                }
                found += 1;
                let mut c = mod_api::Compound::new();
                c.insert("Command".into(), Tag::String(old.replace(from, to).as_str().into()));
                let _ = be.merge_data(host, c);
                host.block_entity_sync(p);
            }
        }
    }
    Ok(vec![match found {
        0 => format!("Couldn't find \"{from}\" anywhere."),
        n => format!("Replaced occurrences in {n} blocks."),
    }])
}
