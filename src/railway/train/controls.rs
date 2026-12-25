//! Create (MIT): ControlsBlock, ControlsInteractionBehaviour, ControlsHandler,
//! ControlsInputPacket, CarriageContraptionEntity.startControlling. Remapped
//! input comes from MovementInputEvent; the server resolves its driver,
//! carriage and control block on every tick.
use super::*;
use mod_api::BlockPart;
pub(crate) const ID: &str = "create:controls";

/// Create's real carriage renders the open non-virtual shell with a separate
/// ControlsRenderer. The virtual showcase model already bakes both handles
/// and the cover: it must not be combined with the moving overlay.
pub(crate) fn mounted_model_state(state:&str)->String {
    crate::plotsrv::with_prop(&crate::plotsrv::with_prop(state,"open","true"),"virtual","false")
}

pub const INPUT: u8 = crate::createui::UI_TRAIN_INPUT;
const FORWARD: u8 = 1;
pub(super) const BACK: u8 = 2;
pub(super) const LEFT: u8 = 4;
pub(super) const RIGHT: u8 = 8;
pub(super) const SPACE: u8 = 16;
const EXIT: u8 = 32;
pub(super) const HONK: u8 = 64;
const LIVE: u64 = 12;
// A fresh lease carries no traction until acknowledged. Allow initial chunk/
// body synchronization to finish before giving up on the client.
const WARMUP: u64 = 40;
const CLIENT_LIVE: u8 = 16;
#[derive(Default)]
struct Client {
    lease: Option<i64>,
    dismissed: bool,
    keys: u8,
    last: Option<u8>,
    age: u8,
    since_sync: u8,
}
impl Client {
    fn reconcile(&mut self, lease: Option<i64>) {
        if lease != self.lease {
            *self = Self {
                lease,
                ..Self::default()
            };
        } else {
            self.since_sync = 0;
        }
    }
    fn driving(&self) -> bool {
        self.lease.is_some() && !self.dismissed
    }
    fn packet(&mut self, exit: bool) -> Option<(i64, u8)> {
        let lease = self.lease?;
        self.since_sync = self.since_sync.saturating_add(1);
        if self.dismissed || self.since_sync > CLIENT_LIVE {
            self.dismissed = true;
            return None;
        }
        self.age = self.age.saturating_add(1);
        // Never put movement bits in the final packet.
        let keys = if exit || self.keys & EXIT != 0 {
            EXIT
        } else {
            self.keys
        };
        if self.last == Some(keys) && self.age < 3 {
            return None;
        }
        self.last = Some(keys);
        self.age = 0;
        self.dismissed = keys == EXIT;
        Some((lease, keys))
    }
}
static CLIENT: LazyLock<Mutex<Client>> = LazyLock::new(Default::default);
pub(crate) fn state(lease: Option<i64>) {
    CLIENT.lock().unwrap().reconcile(lease);
}
pub(crate) fn clear() {
    state(None)
}
pub(super) fn client_lease() -> Option<(i64, u8)> {
    let c = CLIENT.lock().unwrap();
    if c.driving() {
        Some((c.lease?, c.keys))
    } else {
        None
    }
}
pub(crate) fn input(h: &dyn ClientHost, e: &mut mod_api::MovementInputEvent) {
    let mut c = CLIENT.lock().unwrap();
    if !c.driving() {
        return;
    }
    c.keys = u8::from(e.forward_key) * FORWARD
        | u8::from(e.backward_key) * BACK
        | u8::from(e.left_key) * LEFT
        | u8::from(e.right_key) * RIGHT
        | u8::from(e.jump) * SPACE
        | u8::from(e.sneak) * EXIT
        | u8::from(e.sprint) * HONK;
    if h.is_key_down("key.keyboard.escape") {
        c.keys |= EXIT;
    }
    e.forward = 0.;
    e.strafe = 0.;
    e.sprint = false;
    e.sneak = false;
    e.jump = false;
    e.forward_key = false;
    e.backward_key = false;
    e.left_key = false;
    e.right_key = false;
}
pub(crate) fn client_tick(h: &mut dyn ClientHost) {
    let exit = h.is_key_down("key.keyboard.escape")
        || h.mod_screen().is_some()
        || h.observed_screen_id().is_some();
    let packet = CLIENT.lock().unwrap().packet(exit);
    if let Some((lease, keys)) = packet
        && let Some(s) = createui::TO_SERVER_UI.get()
    {
        let mut p = createui::UiMsg::at(INPUT, IVec3::ZERO);
        p.body = lease;
        p.value = i32::from(keys);
        let _ = s.send(h, &p);
    }
}
pub(super) fn peer(d: Driver, p: PlayerRef) -> bool {
    d.player == p.uuid() && d.entity == p.entity().id()
}
/// Поезд, который ведёт игрок, стоящий в `dim`, и его домашнее измерение.
pub(super) fn driven<'a>(all: &'a HashMap<String, LevelTrains>, dim: &str, p: PlayerRef) -> Option<(&'a str, &'a Train, Driver)> {
    all.iter().find_map(|(home, l)| {
        l.trains.values().find_map(|t| {
            let d = t.driver.filter(|d| peer(*d, p) && d.away == (home != dim))?;
            Some((home.as_str(), t, d))
        })
    })
}
/// Тело вагона с пультом там, где стоит машинист: настоящее или образ половины в портале.
pub(super) fn cabin(dim: &str, home: &str, t: &Train, d: Driver) -> Option<u64> {
    let c = t.cars.get(d.car)?;
    if c.away.is_some() == d.away {
        c.body_in(home == dim)
    } else {
        halves::ghost_id(dim, t.id, d.car)
    }
}
pub(crate) fn lease(dim: &str, p: PlayerRef) -> Option<i64> {
    let all = db();
    let (home, t, d) = driven(&all, dim, p)?;
    (!t.derailed && !journal::frozen(home, t.id)).then_some(d.lease)
}
fn apply_input(d: &mut Driver, lease: i64, value: i32) -> bool {
    if d.lease != lease || !(0..128).contains(&value) || d.input & EXIT != 0 {
        return false;
    }
    d.input = value as u8;
    d.age = 0;
    d.received = true;
    true
}
pub(crate) fn accept(p: PlayerRef, lease: i64, value: i32) {
    for t in db().values_mut().flat_map(|l| l.trains.values_mut()) {
        if let Some(d) = t.driver.as_mut().filter(|d| peer(**d, p))
            && apply_input(d, lease, value)
        {
            break;
        }
    }
}
fn inform(h: &mut dyn ServerHost, p: PlayerRef, active: bool, name: &str) {
    let text = if active {
        mod_api::Text::translate(
            "create.contraption.controls.start_controlling",
            vec![super::name_text(&name)],
        )
    } else {
        mod_api::Text::translate("create.contraption.controls.stop_controlling", vec![])
    };
    let _ = p.action_bar(h, text);
}
pub(super) fn notify_stop(h: &mut dyn ServerHost, d: Driver) {
    if let Some(p) = h.player(d.player) {
        inform(h, p, false, "");
    }
}
/// `ControlsInteractionBehaviour`: на `open` не смотрит. Пульт, поставленный на уже
/// собранный вагон, остаётся `open=false` и всё равно работает.
pub(crate) fn takes(state: &str, held: &str) -> bool {
    block_of(state) == ID && held != "create:wrench"
}
pub(super) fn click(
    h: &mut dyn ServerHost,
    l: LevelRef,
    dim: &str,
    w: &LevelWorld,
    body: u64,
    cell: IVec3,
    p: PlayerRef,
) -> bool {
    let Some(sub) = w.subs.get(&body) else {
        return false;
    };
    let Some(id) = sub.train else { return false };
    let Some(s) = plotsrv::cell_state(h, l, sub, cell).and_then(|s| h.block_state_string(s)) else {
        return false;
    };
    let held = LivingRef::new(p.entity())
        .hand_item(h, Hand::Main)
        .map(|s| s.item().id(h).to_string())
        .unwrap_or_default();
    if !takes(&s, &held) {
        return false;
    }
    let car = {
        let all = db();
        let Some((t, home)) = transfer::find(&all, dim, id) else { return false };
        t.cars.iter().position(|c| c.body_in(home) == Some(body))
    };
    car.is_some_and(|car| take(h, dim, id, car, cell, &s, p))
}
/// `CarriageContraptionEntity.startControlling`. Поезд уже записан в измерении игрока.
pub(super) fn take(h: &mut dyn ServerHost, dim: &str, id: u128, car: usize, cell: IVec3, s: &str, p: PlayerRef) -> bool {
    let mut table = db();
    // A single controlling interaction per player, even when two wagons
    // are within reach (their incoming input may already be queued).
    for (other_dim, other) in table.iter_mut() {
        for other_train in other.trains.values_mut() {
            if (other_dim != dim || other_train.id != id)
                && other_train.driver.is_some_and(|d| peer(d, p))
            {
                other_train.driver = None;
            }
        }
    }
    let Some(l) = table.get_mut(dim) else {
        return false;
    };
    let Some(t) = l.trains.get_mut(&id) else {
        return false;
    };
    if t.derailed || p.is_spectator(h).unwrap_or(true) {
        return true;
    }
    let f = prop(s, "facing")
        .and_then(plotsrv::direction_named)
        .unwrap_or(IVec3::ZERO);
    if f.dot(t.front) == 0 {
        return true;
    }
    let old = t.driver.take();
    let name = t.name.clone();
    let activate = old.is_none_or(|d| d.player != p.uuid());
    if activate {
        t.driver = Some(Driver {
            player: p.uuid(),
            lease: (crate::stocklink::random_uuid() as i64) | 1,
            received: false,
            entity: p.entity().id(),
            car,
            control: cell,
            away: false,
            reverse: f != t.front,
            input: 0,
            age: 0,
        });
        t.destination = None;
        t.progress = None;
        t.manual_dock = None;
        t.look_ahead = None;
        t.route.clear();
        l.saved_dirty = true;
    }
    drop(table);
    if activate {
        super::super::operations::schedule::manual_takeover(h, dim, id);
    }
    if let Some(old) = old
        && old.player != p.uuid()
        && let Some(p) = h.player(old.player)
    {
        inform(h, p, false, "")
    }
    inform(h, p, activate, &name);
    true
}
/// Начало тика измерения: машинисты, стоящие в нём, ещё у своего пульта
/// (`CarriageContraptionEntity.control`). Сам он может сидеть и на образе вагона в портале.
pub(super) fn check(h: &mut dyn ServerHost, l: LevelRef, dim: &str, w: &LevelWorld) {
    struct Post {
        home: String,
        id: u128,
        d: Driver,
        facing: IVec3,
        body: Option<u64>,
        real: bool,
    }
    let posts: Vec<_> = db()
        .iter()
        .flat_map(|(home, l)| l.trains.values().map(move |t| (home, t)))
        .filter_map(|(home, t)| {
            let d = t.driver.filter(|d| {
                d.away == (home != dim) && (home == dim || crate::railway::portal::linked(dim) == Some(home.as_str()))
            })?;
            Some(Post {
                home: home.clone(),
                id: t.id,
                d,
                facing: if d.reverse { -t.front } else { t.front },
                body: t.cars.get(d.car).and_then(|c| c.body_in(home == dim)),
                real: t.cars.get(d.car).is_some_and(|c| c.away.is_some() == d.away),
            })
        })
        .collect();
    for Post { home, id, d, facing, body, real } in posts {
        // Вагон с пультом в этом измерении: поза и блок. None — ещё переезжает.
        let seen = if real {
            body.and_then(|b| {
                let sub = w.subs.get(&b).filter(|s| s.train == Some(id) && s.plot_ready)?;
                Some((w.scene.pose(b)?, plotsrv::cell_state(h, l, sub, d.control)))
            })
        } else {
            halves::ghost_cell(dim, id, d.car, d.control)
        };
        let moving = real || halves::place(dim, id, d.car).is_some();
        let block = seen.as_ref().and_then(|s| s.1).and_then(|s| h.block_state_string(s));
        let valid = if seen.is_some() {
            block.is_some_and(|s| takes(&s, "") && prop(&s, "facing").and_then(plotsrv::direction_named) == Some(facing))
        } else {
            moving
        };
        let player = h.player(d.player);
        let online = player.is_some_and(|p| {
            peer(d, p)
                && p.entity().level(h) == Some(l)
                && p.is_spectator(h) == Some(false)
                && seen.as_ref().is_none_or(|(pose, _)| {
                    p.entity()
                        .position(h)
                        .is_some_and(|a| v3(a).distance_squared(pose.to_world(d.control.as_dvec3() + 0.5)) < 64.)
                })
        });
        if valid && online {
            continue;
        }
        let gone = db()
            .get_mut(&home)
            .and_then(|l| l.trains.get_mut(&id))
            .and_then(|t| t.driver.take_if(|x| x.lease == d.lease))
            .is_some();
        if gone && let Some(p) = player {
            inform(h, p, false, "");
        }
    }
}
/// Тик поезда дома: машинист на связи.
pub(super) fn active(h: &mut dyn ServerHost, t: &mut Train) -> Option<Driver> {
    let d = t.driver.as_mut()?;
    d.age += 1;
    let d = *d;
    if !t.derailed && d.input & EXIT == 0 && d.age <= if d.received { LIVE } else { WARMUP } {
        return Some(d);
    }
    t.driver = None;
    notify_stop(h, d);
    None
}
pub(super) fn drive(d: Driver) -> (f64, i8, bool) {
    let sign = if d.reverse { -1 } else { 1 };
    let target = (i8::from(d.input & FORWARD != 0) - i8::from(d.input & BACK != 0)) * sign;
    let steer = (i8::from(d.input & LEFT != 0) - i8::from(d.input & RIGHT != 0)) * sign;
    (f64::from(target), steer, d.reverse ^ (target < 0))
}
struct Control;
#[mod_api::horizon_part]
impl BlockPart for Control {
    fn state_for_placement(
        &self,
        h: &dyn mod_api::LevelHost,
        e: &mut mod_api::StateForPlacementEvent<'_>,
    ) -> Option<Option<BlockState>> {
        let mut f = packager::ordered_by_nearest(e.context.yaw, 0.)[0];
        if !e.context.sneaking {
            f = -f;
        }
        let s = h.state_with_property(e.state, "facing", plotsrv::direction_name(f))?;
        Some(h.state_with_property(
            s,
            "waterlogged",
            if WATER.get() == Some(&e.fluid.fluid) {
                "true"
            } else {
                "false"
            },
        ))
    }
}
pub(super) fn register(r: &mut dyn Registrar) {
    let key = r.block_key(ID);
    r.block_part(key, Control);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn controls_added_to_an_assembled_carriage_work_while_closed() {
        for open in ["true", "false"] {
            let s = format!("{ID}[facing=west,open={open},virtual=false,waterlogged=false]");
            assert!(takes(&s, "") && !takes(&s, "create:wrench"));
        }
    }
    #[test]
    fn lease_arrival_sends_immediately_and_renewal_does_not_reset_inputs() {
        let mut c = Client::default();
        assert_eq!(c.packet(false), None);
        c.reconcile(Some(18));
        assert!(c.driving());
        assert_eq!(c.packet(false), Some((18, 0)));
        c.keys = FORWARD;
        c.reconcile(Some(18));
        assert_eq!(c.packet(false), Some((18, FORWARD)));
        c.reconcile(Some(18));
        assert_eq!(c.packet(false), None);
        assert_eq!(c.packet(false), None);
        assert_eq!(c.packet(false), Some((18, FORWARD)));
        assert_eq!(c.packet(true), Some((18, EXIT)));
        c.reconcile(Some(18));
        assert!(!c.driving());
        assert_eq!(c.packet(false), None);
        c.reconcile(Some(19));
        assert!(c.driving());
        assert_eq!(c.packet(false), Some((19, 0)));
    }
    #[test]
    fn lease_rejects_an_old_session_and_cannot_restart_after_exit() {
        let mut d = Driver {
            player: 0,
            entity: 0,
            lease: 42,
            car: 0,
            control: IVec3::ZERO,
            away: false,
            reverse: false,
            input: 0,
            received: false,
            age: 9,
        };
        assert!(!apply_input(&mut d, 21, i32::from(FORWARD)));
        assert!(!d.received);
        assert!(apply_input(&mut d, 42, i32::from(FORWARD)));
        assert_eq!(drive(d).0, 1.);
        assert!(apply_input(&mut d, 42, i32::from(EXIT)));
        assert!(!apply_input(&mut d, 42, i32::from(FORWARD)));
        assert!(d.received);
        assert_eq!(d.age, 0);
    }
    #[test]
    fn driver_on_either_half_leads_the_cabin_he_sees() {
        let (_, mut t) = super::super::tests::fixtures();
        let mut d = Driver {
            player: 0, entity: 0, lease: 42, car: 0, control: IVec3::ZERO, away: false,
            reverse: false, input: 0, received: false, age: 0,
        };
        t.cars[0].body = Some(5);
        assert_eq!(cabin("a", "a", &t, d), Some(5));
        t.cars[0].body = None;
        t.cars[0].away = Some(transfer::Away { body: Some(7) });
        // Вагон уже за порталом, машинист ещё дома: он видит образ, здесь его нет.
        assert_eq!(cabin("a", "a", &t, d), None);
        d.away = true;
        assert_eq!(cabin("b", "a", &t, d), Some(7));
    }
    #[test]
    fn client_control_expires_if_server_has_not_renewed_lease() {
        let mut c = Client::default();
        c.reconcile(Some(18));
        for _ in 0..=CLIENT_LIVE {
            c.packet(false);
        }
        assert!(!c.driving());
        assert_eq!(c.packet(false), None);
    }
}

#[cfg(test)]
mod model_tests {
    use super::*;
    #[test]
    fn moving_controls_select_only_the_open_shell_without_baked_handles() {
        for dir in ["north","south","west","east"] {
            for old_virtual in ["false","true"] {
                let original=format!("{ID}[facing={dir},open=false,virtual={old_virtual},waterlogged=true]");
                let state=mounted_model_state(&original);
                assert_eq!(state,format!("{ID}[facing={dir},open=true,virtual=false,waterlogged=true]"));
                assert!(original.contains("open=false")); // stored/placed state has not changed
            }
        }
    }
}
