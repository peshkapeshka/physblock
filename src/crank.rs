//! Create (MIT) — HandCrankBlock.useItemOn, HandCrankBlockEntity.tick, getIndependentAngle.
//! Ручка рукоятки: свой угол на клиенте, а не общий угол сети.
//!
//! Угол вала — часы × скорость: у стоящего вала он 0, а у пошедшего сразу такой, как у всей
//! сети. Для вала это незаметно, а ручка от этого прыгала в начале и в конце вращения. У Create
//! ручка копит угол сама (`independentAngle`) и догоняет скорость сети плавно, на четверть
//! разницы за тик (`chasingAngularVelocity`).

use crate::kinetics::{self, Kind};
use rapier3d_f64::glamx::IVec3;
use std::collections::HashMap;
use std::sync::Mutex;

/// Заберёт ли рукоятка клик предметом `held` (пустая рука — ""): всё, кроме ключа с Shift —
/// он снимает рукоятку. Ключ без Shift её крутит, как любой предмет. Одно правило для сервера и клиента (`clicks::client_takes_click`):
/// без него клиент не машет рукой и может предсказать установку блока.
pub(crate) fn takes(state: &str, held: &str, sneaking: bool) -> bool {
    !(held == "create:wrench" && sneaking)
        && (kinetics::block_of(state) == "create:hand_crank"
            || matches!(kinetics::parse(state), Some(kinetics::Node { kind: Kind::Addon(a), .. }) if a.cranked()))
}

/// Доля разницы скоростей, остающаяся после тика.
const KEEP: f64 = 0.75;
/// Сколько тиков помнить угол ручки, которую не рисуют.
const FORGET: u64 = 1200;

/// Ручка одной рукоятки: угол (градусы вокруг положительного конца оси) и его прирост за
/// последний тик.
#[derive(Clone, Copy, Debug)]
struct Handle {
    facing: (usize, i32),
    tick: u64,
    angle: f64,
    velocity: f64,
}

impl Handle {
    /// `n` тиков при `target` градусов за тик — сумма шагов `HandCrankBlockEntity.tick`.
    fn advance(&mut self, n: u64, target: f64) {
        if n == 0 {
            return;
        }
        let left = KEEP.powi(n.min(10_000) as i32);
        let lag = self.velocity - target;
        self.angle = (self.angle + n as f64 * target + lag * KEEP * (1.0 - left) / (1.0 - KEEP)).rem_euclid(360.0);
        self.velocity = target + lag * left;
    }

    /// Угол в кадре: между прошлым тиком и этим. Create продлевает последний тик вперёд и на
    /// каждой смене скорости чуть дёргается; здесь то же движение на тик позже, но слитно.
    fn at(&self, partial: f32) -> f32 {
        (self.angle - self.velocity * (1.0 - f64::from(partial))).rem_euclid(360.0) as f32
    }
}

type Key = (u64, IVec3);

#[derive(Default)]
struct Handles(HashMap<Key, Handle>);

impl Handles {
    fn angle(&mut self, key: Key, facing: (usize, i32), tick: u64, partial: f32, rpm: f32) -> f32 {
        let fresh = Handle { facing, tick, angle: 0.0, velocity: 0.0 };
        if !self.0.contains_key(&key) {
            self.0.retain(|_, h| h.tick + FORGET >= tick);
        }
        let h = self.0.entry(key).or_insert(fresh);
        if h.facing != facing || tick < h.tick {
            *h = fresh;
        }
        // `KineticBlockEntity.convertToAngular`: 0.3 градуса за тик на оборот в минуту.
        h.advance(tick - h.tick, f64::from(rpm) * 0.3);
        h.tick = tick;
        h.at(partial)
    }
}

static HANDLES: Mutex<Option<Handles>> = Mutex::new(None);

/// Клиент: угол ручки рукоятки в этом кадре. `key` — тело и клетка (тело 0 — мир), `rpm` —
/// скорость её сети сейчас.
pub(crate) fn angle(key: Key, facing: (usize, i32), partial: f32, rpm: f32) -> f32 {
    let tick = kinetics::client_ticks();
    HANDLES.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default().angle(key, facing, tick, partial, rpm)
}

/// Клиент вышел из мира или сменил измерение.
pub(crate) fn clear() {
    HANDLES.lock().unwrap_or_else(|e| e.into_inner()).take();
}

#[cfg(test)]
mod tests {
    use super::*;
    use mod_api::prelude::*;
    use mod_api::{BlockState, BlockStateRecord, ClientHost, EntityRef, Hand, Host, Identifier, ItemKey, ItemStack, LevelRef, LivingRef, PlayerRef};

    const NORTH: (usize, i32) = (2, -1);
    const HERE: Key = (0, IVec3::new(4, 70, -3));
    /// Оборот за тик на 32 об/мин.
    const FULL: f32 = 9.6;

    fn moved(from: f32, to: f32) -> f32 {
        (to - from + 540.0).rem_euclid(360.0) - 180.0
    }

    #[test]
    fn many_ticks_at_once_equal_the_steps_of_the_original() {
        for (velocity, rpm, n) in [(0.0f64, 32.0f64, 1u64), (0.0, 32.0, 7), (9.6, 0.0, 12), (9.6, -32.0, 25), (-3.0, 256.0, 90)] {
            let (mut angle, mut v) = (100.0f64, velocity);
            for _ in 0..n {
                v += (rpm * 0.3 - v) / 4.0;
                angle += v;
            }
            let mut h = Handle { facing: NORTH, tick: 0, angle: 100.0, velocity };
            h.advance(n, rpm * 0.3);
            assert!((h.velocity - v).abs() < 1e-9 && moved(angle.rem_euclid(360.0) as f32, h.angle as f32).abs() < 1e-3, "{n} тиков на {rpm}");
        }
    }

    /// Пошла, встала, пошла с Shift обратно: между соседними кадрами ручка не проходит больше,
    /// чем на полном ходу, и меняет ход плавно.
    #[test]
    fn handle_never_jumps_when_the_crank_starts_stops_or_reverses() {
        const FRAMES: u32 = 8;
        let mut all = Handles::default();
        // Часы клиента давно идут: общий угол сети в момент пуска не ноль.
        let (mut last, mut step) = (all.angle(HERE, NORTH, 5000, 0.0, 0.0), 0.0f32);
        assert_eq!(last, 0.0);
        for frame in 1..200 * FRAMES {
            let (tick, partial) = (frame / FRAMES, (frame % FRAMES) as f32 / FRAMES as f32);
            let rpm = match tick {
                10..=59 => 32.0,
                100..=149 => -32.0,
                _ => 0.0,
            };
            let now = all.angle(HERE, NORTH, 5000 + u64::from(tick), partial, rpm);
            let d = moved(last, now);
            assert!(d.abs() <= FULL / FRAMES as f32 + 1e-3, "рывок на {d} в тике {tick}");
            assert!((d - step).abs() <= FULL / 4.0 / FRAMES as f32 + 1e-3, "ход сменился с {step} на {d} в тике {tick}");
            (last, step) = (now, d);
            match tick {
                40..=59 => assert!(d > 1.0, "крутится вперёд"),
                130..=149 => assert!(d < -1.0, "крутится обратно"),
                90..=99 => assert!(d.abs() < 1e-2, "стоит"),
                _ => {}
            }
        }
    }

    #[test]
    fn stopped_handle_keeps_its_angle_and_a_new_crank_starts_at_zero() {
        let mut all = Handles::default();
        all.angle(HERE, NORTH, 10, 0.0, 32.0);
        all.angle(HERE, NORTH, 25, 0.0, 32.0);
        let stopped = all.angle(HERE, NORTH, 100, 1.0, 0.0);
        assert!(stopped > 1.0);
        for tick in [101, 150, 900] {
            assert!(moved(stopped, all.angle(HERE, NORTH, tick, 0.5, 0.0)).abs() < 1e-3);
        }
        // Другая сторона — уже другая рукоятка на том же месте.
        assert_eq!(all.angle(HERE, (1, 1), 901, 0.5, 0.0), 0.0);
        // Забытые ручки не копятся.
        all.angle((7, IVec3::ZERO), NORTH, 901 + FORGET + 1, 0.0, 0.0);
        assert_eq!(all.0.len(), 1);
    }

    /// Рукоятка на постройке: ручку рисует `display_spin` и берёт её свой угол.
    #[test]
    fn handle_on_a_build_starts_from_where_it_stopped() {
        const BODY: u64 = 0xc7a2;
        const CELL: IVec3 = IVec3::new(1, 2, 3);
        let turn = |rpm: f32| {
            kinetics::set_client_cell(BODY, CELL, "create:hand_crank[facing=north,waterlogged=false]", rpm);
            crate::client::set_drawing(BODY, CELL.to_array(), [0.0; 3]);
            let got = kinetics::display_spin("create:hand_crank", |k| (k == "facing").then(|| "north".to_owned()), [0.0; 3]);
            crate::client::end_drawing();
            got.unwrap().parts[0].angle
        };
        // Общий угол сети к пуску далеко от нуля.
        while (kinetics::client_ticks() as f32 * FULL).rem_euclid(360.0) < 90.0 || (kinetics::client_ticks() as f32 * FULL).rem_euclid(360.0) > 180.0 {
            kinetics::client_tick();
        }
        let mut last = turn(0.0);
        for tick in 0..60 {
            kinetics::client_tick();
            let now = turn(if tick < 30 { 32.0 } else { 0.0 });
            assert!(moved(last, now).abs() <= FULL + 1e-3, "рывок на {} в тике {tick}", moved(last, now));
            last = now;
        }
        assert!(moved(0.0, last).abs() > 1.0, "ручка осталась там, где встала");
    }

    #[test]
    fn crank_takes_everything_but_the_wrench_with_shift() {
        let crank = "create:hand_crank[facing=up,waterlogged=false]";
        for held in ["", "minecraft:stone", "create:shaft", "create:extendo_grip"] {
            assert!(takes(crank, held, false) && takes(crank, held, true));
        }
        // `HandCrankBlock.useItemOn` ключ не отличает; с Shift — `onSneakWrenched`.
        assert!(takes(crank, "create:wrench", false) && !takes(crank, "create:wrench", true));
        assert!(!takes("create:shaft[axis=y]", "", false) && !takes("minecraft:stone", "", false));
    }

    struct Scene {
        f: mod_api::testing::FakeHost,
        l: LevelRef,
        p: PlayerRef,
        state: &'static str,
        sneaking: bool,
        spectator: bool,
    }
    impl Host for Scene {
        fn backend(&self) -> Option<mod_api::BackendRef<'_>> {
            Some(mod_api::__private::parts_installation::backend_ref(self))
        }
    }
    impl mod_api::prelude::LevelsClientBackend for Scene {}
    impl mod_api::Backend for Scene {}
    mod_api::impl_host_areas!(Scene, except(block_states));
    mod_api::impl_backend_areas!(Scene, except(keys, entities, levels, living, players));
    impl ClientHost for Scene {}
    mod_api::impl_client_host_areas!(Scene, except(menus));
    impl MenusClientHost for Scene {
        fn local_player(&self) -> Option<PlayerRef> {
            Some(self.p)
        }
    }
    impl KeysBackend for Scene {
        fn item_key_id(&self, key: ItemKey) -> String {
            key.id(&self.f)
        }
    }
    impl EntitiesBackend for Scene {
        fn entity_level(&self, _: EntityRef) -> Option<LevelRef> {
            Some(self.l)
        }
        fn entity_is_shift_key_down(&self, _: EntityRef) -> Option<bool> {
            Some(self.sneaking)
        }
    }
    impl PlayersClientBackend for Scene {}
    impl PlayersBackend for Scene {
        fn player_is_spectator(&self, _: PlayerRef) -> Option<bool> {
            Some(self.spectator)
        }
        fn player_may_build(&self, _: PlayerRef) -> Option<bool> {
            Some(true)
        }
    }
    impl LivingClientBackend for Scene {}
    impl LivingBackend for Scene {
        fn living_hand_item(&self, _: LivingRef, _: Hand) -> Option<ItemStack> {
            None
        }
        fn living_equipment(&self, _: LivingRef, _: mod_api::EquipmentSlot) -> Option<ItemStack> {
            None
        }
    }
    impl LevelsBackend for Scene {
        fn level_block_state(&self, _: LevelRef, _: [i32; 3]) -> Option<BlockState> {
            Some(BlockStateRecord::new(mod_api::__private::parts_installation::block_key(1), 0).into())
        }
    }
    impl BlockStatesHost for Scene {
        fn block_state_string(&self, _: BlockState) -> Option<String> {
            Some(self.state.to_owned())
        }
    }

    /// Рукой игрок машет, только если клиент сам отвечает, что рукоятка взяла клик.
    #[test]
    fn client_knows_the_crank_takes_the_click_and_swings() {
        let mut f = mod_api::testing::FakeHost::new();
        f.registries.resolve_items(["create:wrench", "minecraft:stone"].map(|id| Identifier::parse(id).unwrap())).unwrap();
        let l = f.level.level();
        f.players.join(0xc7a2, 7, l);
        let p = f.player(0xc7a2).unwrap();
        let [wrench, stone] = ["create:wrench", "minecraft:stone"].map(|id| crate::sawing::stack_of(&f, id, 1).unwrap());
        let mut w = Scene { f, l, p, state: "create:hand_crank[facing=up,waterlogged=false]", sneaking: false, spectator: false };
        let click = |w: &mut Scene, stack: Option<&ItemStack>| {
            let hit = mod_api::BlockHit::new([0.5, 64.5, 0.5], [0, 1, 0], false);
            let click = mod_api::BlockClick::from(mod_api::__private::built::BlockClick {
                side: mod_api::LogicalSide::Client, dimension: mod_api::LevelDimension::Overworld, pos: [0, 64, 0], hit, hand: Hand::Main, stack, player: 0xc7a2, player_entity_id: 7,
            });
            crate::clicks::client_takes_click(w, &click)
        };
        assert!(click(&mut w, None) && click(&mut w, Some(&stone)) && click(&mut w, Some(&wrench)));
        w.sneaking = true;
        assert!(!click(&mut w, Some(&wrench)), "ключ с Shift снимает рукоятку");
        assert!(click(&mut w, None), "с Shift — в обратную сторону, рука тоже машет");
        w.sneaking = false;
        w.spectator = true;
        assert!(!click(&mut w, None));
        (w.spectator, w.state) = (false, "minecraft:stone");
        assert!(!click(&mut w, None));
    }
}
