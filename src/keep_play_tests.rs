//! Игра целиком: настоящий `tick_world`, игрок ходит и прыгает, а мир вокруг него грузится и
//! выгружается по чанкам. Так проверяется то, что раньше ловили прыжками в самой игре.
use super::*;

/// Постройка в мире: угол и что в ней лежит.
type Home = (IVec3, i32);

impl Sim {
    /// Мир вокруг игрока: ближние чанки грузятся первыми, не больше `rate` за тик, дальние уходят.
    fn stream(&mut self, rate: usize) {
        let Some((at, view)) = self.player else { return };
        let me = chunk_at(at);
        let far = |c: &[i32; 2]| (c[0] - me[0]).abs().max((c[1] - me[1]).abs());
        for c in self.chunks.clone() {
            if far(&c) > view + 1 && !plot::chunk_in_area(c[0], c[1]) {
                self.unload(c);
            }
        }
        let mut new: Vec<[i32; 2]> = (-view..=view).flat_map(|x| (-view..=view).map(move |z| [me[0] + x, me[1] + z])).filter(|c| !self.chunks.contains(c)).collect();
        new.sort_by_key(|c| (c[0] - me[0]).pow(2) + (c[1] - me[1]).pow(2));
        new.into_iter().take(rate).for_each(|c| self.load(c));
    }
}

impl Game {
    /// Плоский мир с игроком в `at`.
    fn live(name: &str, at: DVec3) -> Self {
        let mut g = Game::new(name);
        g.sim.shape = Some(LevelDimensionShape::new(-64, 384, 384, true, false));
        g.go(at.x, at.z);
        g
    }
    fn go(&mut self, x: f64, z: f64) {
        self.sim.player = Some((DVec3::new(x, -59.0, z), 6));
    }
    /// Тики игры при скорости загрузки мира `rate` чанков за тик.
    fn tick_at(&mut self, n: u64, rate: usize) {
        let level = self.sim.level();
        for _ in 0..n {
            self.sim.stream(rate);
            tick_world(&mut self.sim, &self.dim, level, &mut self.st);
        }
    }
    fn tick(&mut self, n: u64) {
        self.tick_at(n, 12);
    }
    /// Поставить дом блоками у `at` и собрать его, как физическим сборщиком.
    fn build(&mut self, at: IVec3, mark: i32) -> u64 {
        for (local, name) in house() {
            self.sim.blocks.insert((at + local).to_array(), state_of(name));
        }
        self.sim.data.insert((at + IVec3::X).to_array(), chest(mark));
        let cells: Vec<IVec3> = house().iter().map(|c| at + c.0).collect();
        let dim = self.dim.clone();
        assert_eq!(self.st.assemble_one(&mut self.sim, &dim, &cells), (1, 3), "дом у {at} собрался");
        let id = self.st.last_made[0];
        assert!(self.world().subs[&id].plot.is_some());
        id
    }
    fn bodies(&mut self) -> usize {
        self.world().subs.len()
    }
    fn at(&mut self, id: u64) -> DVec3 {
        self.world().scene.pose(id).unwrap().origin
    }
    /// Все постройки на месте: по одной у каждого дома, с блоками, видом, содержимым сундука и без
    /// лишних копий. Игрок обходит их сам.
    fn check(&mut self, homes: &[Home]) {
        for (at, mark) in homes {
            self.go(at.x as f64, at.z as f64);
            self.tick(150);
            let ids: Vec<u64> = self.world().subs.keys().copied().collect();
            let near: Vec<u64> = ids.into_iter().filter(|id| self.at(*id).distance(at.as_dvec3()) < 0.2).collect();
            assert_eq!(near.len(), 1, "постройка {mark} у {at}");
            assert_eq!(self.shown(near[0]), house(), "блоки постройки {mark}");
            let sub = &self.world().subs[&near[0]];
            let (base, ready) = (sub.plot.unwrap(), sub.plot_ready);
            assert!(ready && sub.visuals.iter().all(|v| v.display.is_some()));
            assert_eq!(self.on_plot(base), house(), "участок постройки {mark}");
            assert_eq!(self.sim.data.get(&(base + IVec3::X).to_array()), Some(&chest(*mark)), "сундук постройки {mark}");
        }
        assert_eq!(self.bodies(), homes.len(), "построек столько же");
        let uids = self.sim.uids();
        let once: std::collections::BTreeSet<u64> = uids.iter().copied().collect();
        assert_eq!((uids.len(), once.len()), (homes.len() * 3, homes.len() * 3), "каждая сущность одна");
    }
    /// Выйти и зайти на то же место.
    fn relog(self) -> Self {
        let (player, shape) = (self.sim.player, self.sim.shape);
        let mut g = self.reopen();
        (g.sim.player, g.sim.shape) = (player, shape);
        g
    }
}

/// Старая постройка далеко и выгружена, а игрок собирает новую: 410, 450 и 2000 блоков, по два раза.
#[test]
fn a_new_structure_far_away_keeps_the_old_one() {
    in_world!();
    for (i, gap) in [410, 410, 450, 450, 2000, 2000].into_iter().enumerate() {
        let mut g = Game::live(&format!("play-far-{i}"), DVec3::ZERO);
        g.tick(20);
        let mut homes = vec![(IVec3::new(4, -60, 4), 1)];
        g.build(homes[0].0, 1);
        g.tick(100);
        g.go(gap as f64, 0.0);
        g.tick(if i % 2 == 0 { 40 } else { 300 });
        homes.push((IVec3::new(gap + 4, -60, 4), 2));
        g.build(homes[1].0, 2);
        g.tick(400);
        g.check(&homes);
        let mut g = g.relog();
        g.tick(100);
        g.check(&homes);
    }
}

/// Семь старых построек в разных местах, загруженных и нет, и новая рядом с последней.
#[test]
fn seven_old_structures_survive_a_new_one() {
    in_world!();
    let mut g = Game::live("play-seven", DVec3::ZERO);
    let mut homes: Vec<Home> = Vec::new();
    for (n, x) in [0, 60, 200, 370, 800, 1500, 2300].into_iter().enumerate() {
        homes.push((IVec3::new(x + 4, -60, 4), n as i32 + 1));
        g.go(x as f64, 0.0);
        g.tick(60);
        g.build(homes[n].0, homes[n].1);
        g.tick(60);
    }
    g.go(2720.0, 0.0);
    g.tick(60);
    homes.push((IVec3::new(2724, -60, 4), 8));
    g.build(homes[7].0, 8);
    g.tick(300);
    g.check(&homes);
    let mut g = g.relog();
    g.check(&homes);
}

/// Прыжки из проверки в игре: +222, −1600 и обратно, пять кругов.
#[test]
fn jumping_there_and_back_keeps_the_structures() {
    in_world!();
    for rate in [2, 12] {
        let mut g = Game::live(&format!("play-jumps-{rate}"), DVec3::ZERO);
        let homes = [(IVec3::new(4, -60, 4), 1), (IVec3::new(226, -60, 4), 2)];
        g.tick(40);
        g.build(homes[0].0, 1);
        g.go(222.0, 0.0);
        g.tick(40);
        g.build(homes[1].0, 2);
        for _ in 0..5 {
            for (x, wait) in [(222.0, 44), (-1378.0, 40), (0.0, 120)] {
                g.go(x, 0.0);
                g.tick_at(wait, rate);
            }
        }
        g.check(&homes);
    }
}

/// Прыжок к постройке и выход через 0,1–1,2 секунды: загрузка обрывается на любом месте.
#[test]
fn a_jump_and_a_quick_exit_keep_the_structures() {
    in_world!();
    let homes = [(IVec3::new(4, -60, 4), 1), (IVec3::new(60, -60, 4), 2)];
    let mut g = Game::live("play-exit", DVec3::ZERO);
    g.tick(40);
    homes.iter().for_each(|(at, mark)| {
        g.build(*at, *mark);
    });
    g.tick(60);
    for wait in [2, 4, 6, 8, 10, 13, 16, 19, 22, 24, 40, 41] {
        for (x, rate) in [(1600.0, 12), (0.0, 1), (1600.0, 1), (0.0, 12)] {
            g.go(x, 0.0);
            g.tick_at(wait, rate);
            g = g.relog();
        }
    }
    g.check(&homes);
}

/// Настоящее падение за мир: постройка удаляется, как и должна.
#[test]
fn a_structure_that_really_falls_out_is_removed() {
    in_world!();
    let mut g = Game::live("play-fall", DVec3::ZERO);
    g.tick(40);
    let id = g.build(IVec3::new(4, -60, 4), 1);
    g.tick(40);
    g.world().scene.set_pose(id, DVec3::new(4.0, -80.0, 4.0), DQuat::IDENTITY);
    g.tick(200);
    assert_eq!((g.bodies(), g.sim.uids().len()), (0, 0));
    let mut g = g.relog();
    g.tick(200);
    assert_eq!((g.bodies(), g.sim.uids().len()), (0, 0));
}

/// Дальше — край загруженного мира: то же с механизмами, без которых `tick_world` не двигает
/// подшипники, вагонетки и верёвки.
impl Game {
    fn work(&mut self, n: u64) {
        let level = self.sim.level();
        for _ in 0..n {
            crate::bearing::server_tick(&mut self.sim, &mut self.st, &self.dim, level, &HashMap::new(), &HashMap::new());
            crate::cart::server_tick(&mut self.sim, &mut self.st, &self.dim, level);
            crate::rope::server_tick(&mut self.sim, self.st.worlds.get_mut(&self.dim).unwrap(), &self.dim, level, &HashMap::new());
            self.tick(1);
        }
    }
    fn speed(&mut self, id: u64) -> DVec3 {
        self.world().scene.linvel(id)
    }
    /// Постройка из дома, поднятая на `up`: на ней ничего не стоит и она никого не держит.
    fn aloft(&mut self, at: IVec3, up: i32) -> u64 {
        let id = self.build(at, 1);
        self.tick(5);
        self.world().scene.set_pose(id, (at + IVec3::Y * up).as_dvec3(), DQuat::IDENTITY);
        id
    }
}

/// Летящая постройка у края загруженного мира замирает и летит дальше, когда подходит игрок.
#[test]
fn a_flying_structure_waits_at_the_edge_and_flies_on() {
    in_world!();
    let mut g = Game::live("play-fly", DVec3::ZERO);
    g.tick(60);
    let id = g.aloft(IVec3::new(20, -60, 4), 200);
    g.world().scene.set_velocity(id, DVec3::X * 40.0, DVec3::ZERO);
    g.tick(100);
    let stop = g.at(id);
    assert!(stop.x > 90.0 && stop.y > 0.0, "дошла до края в воздухе: {stop}");
    g.tick(1200);
    assert_eq!(g.at(id), stop, "ждёт на краю");
    g.go(stop.x, stop.z);
    let mut fast: f64 = 0.0;
    for _ in 0..100 {
        g.tick(1);
        fast = fast.max(g.speed(id).x);
    }
    assert!(fast > 20.0, "полетела дальше: {fast}");
    assert!(g.at(id).x > stop.x + 20.0);
    g.tick(600);
    let end = g.at(id);
    assert!(end.y > -61.0, "лежит на земле: {end}");
    assert_eq!((g.bodies(), g.sim.uids().len()), (1, 3));
}

/// Плывущая постройка: игрок ушёл, вода выгрузилась, а постройка не утонула.
#[test]
fn a_floating_structure_does_not_sink_with_its_water_unloaded() {
    in_world!();
    let mut g = Game::live("play-swim", DVec3::ZERO);
    g.tick(60);
    // Плот из одних досок.
    let at: Vec<IVec3> = (0..3).map(|x| IVec3::new(4 + x, -60, 4)).collect();
    at.iter().for_each(|c| {
        g.sim.blocks.insert(c.to_array(), state_of("minecraft:oak_planks"));
    });
    let dim = g.dim.clone();
    g.st.assemble_one(&mut g.sim, &dim, &at);
    let id = g.st.last_made[0];
    g.tick(5);
    g.sim.sea = -40;
    g.world().scene.set_pose(id, DVec3::new(4.0, -42.0, 4.0), DQuat::IDENTITY);
    g.tick(600);
    let afloat = g.at(id);
    assert!(afloat.y > -45.0, "плавает: {afloat}");
    g.go(1500.0, 0.0);
    g.tick(1200);
    g.go(0.0, 0.0);
    g.tick(300);
    let now = g.at(id);
    assert!((now.y - afloat.y).abs() < 1.0, "было {afloat}, стало {now}");
    assert_eq!((g.bodies(), g.sim.uids().len()), (1, 3));
}

/// Мир закрыли, пока постройка летела: она летит дальше с того же места и той же скоростью.
#[test]
fn a_structure_saved_in_flight_flies_on_after_loading() {
    in_world!();
    for rate in [1, 12] {
        let mut g = Game::live(&format!("play-load-{rate}"), DVec3::ZERO);
        g.tick(60);
        let id = g.aloft(IVec3::new(4, -60, 4), 250);
        g.world().scene.set_velocity(id, DVec3::X * 15.0, DVec3::ZERO);
        g.tick(20);
        let (at, speed) = (g.at(id), g.speed(id));
        assert!(speed.x > 5.0 && speed.y < -5.0, "летит: {speed}");
        let mut g = g.relog();
        let mut now = None;
        for _ in 0..400 {
            g.tick_at(1, rate);
            let Some(id) = g.world().subs.keys().next().copied() else { continue };
            if g.speed(id).length() > 1.0 {
                now = Some((g.at(id), g.speed(id)));
                break;
            }
        }
        let (at2, speed2) = now.expect("полетела");
        // Поза пишется раз в секунду, поэтому возвращаться может секунда полёта, но не больше.
        assert!(at2.distance(at) < speed.length(), "то же место: {at} и {at2}");
        assert!((0.8..=1.0).contains(&(speed2.x / speed.x)) && speed2.y < -5.0, "та же скорость: {speed} и {speed2}");
        g.tick(600);
        let id = g.only();
        assert!(g.at(id).y > -61.0);
        assert_eq!((g.shown(id), g.sim.uids().len()), (house(), 3));
    }
}

/// Чанк подшипника выгрузился раньше постройки на нём: подшипник не сломан.
#[test]
fn a_bearing_out_of_sight_is_not_broken() {
    in_world!();
    crate::api::bearings::register_swivel("physblock:test_swivel", "physblock:test_plate", |_| crate::api::bearings::Grip::Free { friction: 0.0 });
    let bp = IVec3::new(4, -60, 4);
    for (n, block) in ["create:mechanical_bearing[facing=up]", "physblock:test_swivel[assembled=true,facing=up]"].into_iter().enumerate() {
        let mut g = Game::live(&format!("play-bearing-{n}"), DVec3::ZERO);
        g.tick(60);
        g.sim.blocks.insert(bp.to_array(), state_of(block));
        // Пластина следящего подшипника едет с постройкой и смотрит на её первый блок.
        let mut cells = vec![(bp + IVec3::Y, "minecraft:stone"), (bp + IVec3::Y * 2, "minecraft:oak_planks")];
        if n == 1 {
            cells.push((bp + IVec3::Y + IVec3::X, "minecraft:stone"));
        }
        cells.iter().for_each(|c| {
            g.sim.blocks.insert(c.0.to_array(), state_of(c.1));
        });
        let dim = g.dim.clone();
        let list: Vec<IVec3> = cells.iter().map(|c| c.0).collect();
        g.st.assemble_one(&mut g.sim, &dim, &list);
        let id = g.st.last_made[0];
        g.tick(5);
        let sub = g.world().subs.get_mut(&id).unwrap();
        sub.bearing = Some((bp, IVec3::ZERO));
        let base = sub.plot.unwrap();
        if n == 1 {
            // Пластина в сетке постройки — под первым блоком.
            sub.visuals[2].local = IVec3::NEG_Y;
            sub.visuals[2].state = state_of("physblock:test_plate[facing=up]");
            g.sim.blocks.insert((base + IVec3::X).to_array(), state_of("minecraft:air"));
            g.sim.blocks.insert((base - IVec3::Y).to_array(), state_of("physblock:test_plate[facing=up]"));
        }
        g.work(40);
        let held = |g: &mut Game| {
            let sub = &g.world().subs[&id];
            (sub.bearing, sub.visuals.len(), g.world().scene.hinge_alive(crate::bearing::hinge_key(bp)))
        };
        let before = held(&mut g);
        assert_eq!(before, (Some((bp, IVec3::ZERO)), cells.len(), true), "собран: {block}");
        let at = g.at(id);
        g.go(900.0, 0.0);
        g.work(400);
        assert_eq!(held(&mut g), before, "мир выгружен: {block}");
        g.go(0.0, 0.0);
        g.work(200);
        assert_eq!(held(&mut g), before, "мир вернулся: {block}");
        assert!(g.at(id).distance(at) < 0.1, "на том же месте");
        if n == 1 {
            assert_eq!(g.sim.block(base - IVec3::Y), "physblock:test_plate[facing=up]", "пластина цела");
        }
        // А сломанный подшипник по-прежнему отпускает постройку.
        g.sim.blocks.insert(bp.to_array(), state_of("minecraft:air"));
        g.work(5);
        assert!(g.world().subs.get(&id).is_none_or(|s| s.bearing.is_none()), "сломан: {block}");
    }
}

/// Постройка висит на верёвке, а блок, к которому она привязана, выгрузился: верёвка держит.
#[test]
fn a_rope_tied_to_an_unloaded_block_still_holds() {
    in_world!();
    let mut g = Game::live("play-rope", DVec3::ZERO);
    g.tick(60);
    let hook = IVec3::new(15, 20, 4);
    g.sim.blocks.insert(hook.to_array(), state_of("simulated:rope_connector[facing=down]"));
    let at = IVec3::new(4, -60, 4);
    g.sim.blocks.insert(at.to_array(), state_of("simulated:rope_connector[facing=down]"));
    let dim = g.dim.clone();
    g.st.assemble_one(&mut g.sim, &dim, &[at]);
    let id = g.st.last_made[0];
    g.tick(5);
    let base = g.world().subs[&id].plot.unwrap();
    g.world().scene.set_pose(id, DVec3::new(20.0, 10.0, 4.0), DQuat::IDENTITY);
    crate::rope::tie(&dim, hook, base, 18.0);
    g.work(1200);
    let hung = g.at(id);
    assert!((-2.0..18.0).contains(&hung.y), "висит: {hung}");
    // Ветер относит постройку в соседний чанк, а чанк крюка выгружен.
    let wind = |g: &mut Game, n: u32| {
        for _ in 0..n {
            let v = g.speed(id);
            g.world().scene.set_velocity(id, v * 0.97 + DVec3::X * 0.5, DVec3::ZERO);
            g.work(1);
        }
    };
    wind(&mut g, 200);
    assert!(g.at(id).x > 18.0);
    g.sim.player = None;
    g.sim.unload([0, 0]);
    wind(&mut g, 300);
    let away = g.at(id);
    assert!(away.x > 18.0 && away.y > -5.0, "крюка не видно, а постройка висит: {away}");
    assert!(g.world().waking.is_empty(), "она в загруженном мире");
    g.go(0.0, 0.0);
    g.work(1200);
    let now = g.at(id);
    assert!(now.distance(hung) < 1.5, "висит как раньше: {hung} и {now}");
}

/// Вагонетка уехала из загруженного мира вместе с постройкой: они не потеряли друг друга.
#[test]
fn a_cart_out_of_sight_keeps_its_structure() {
    in_world!();
    let mut g = Game::live("play-cart", DVec3::ZERO);
    g.tick(60);
    let at = IVec3::new(4, -60, 4);
    let id = g.build(at, 1);
    let cart = Ent { pos: DVec3::new(4.5, -60.0, 4.5), tags: Vec::new(), state: state_of("minecraft:air"), turn: Transformation::IDENTITY, cart: Some((77, DVec3::ZERO)) };
    g.sim.add(cart);
    let link = crate::cart::from_tags(&["pbcu4d".into(), cell_tag("pbca", IVec3::new(8, 0, 8)), "pbcm0_0_0".into()]).unwrap();
    g.world().subs.get_mut(&id).unwrap().cart = Some(link);
    g.work(60);
    let linked = |g: &mut Game| g.world().subs[&id].cart.as_ref().map(|c| (c.uuid, c.missing));
    assert_eq!(linked(&mut g), Some((77, 0)));
    let was = g.at(id);
    g.go(900.0, 0.0);
    g.work(1000);
    assert_eq!(linked(&mut g), Some((77, 0)), "без вагонетки в выгруженном мире");
    g.go(0.0, 0.0);
    g.work(200);
    assert_eq!(linked(&mut g), Some((77, 0)));
    assert!(g.at(id).distance(was) < 0.1);
    // Вагонетку сломали у всех на виду — постройка свободна.
    let cart = *g.sim.here.iter().find(|(_, e)| e.cart.is_some()).unwrap().0;
    g.sim.here.remove(&cart);
    g.work(260);
    assert_eq!(linked(&mut g), None);
}

/// Звук и крошки с участка слышны и видны у самой постройки, где бы она ни ехала, а у соседней — у
/// соседней.
#[test]
fn sounds_of_a_plot_follow_the_moving_structure() {
    in_world!();
    plot::clear_reach();
    let mut g = Game::live("play-sound", DVec3::ZERO);
    g.tick(60);
    let ids = [g.aloft(IVec3::new(4, -60, 4), 200), g.build(IVec3::new(24, -60, 4), 2)];
    g.world().scene.set_velocity(ids[0], DVec3::X * 12.0, DVec3::Y * 2.0);
    let (mut far, mut heard_at): (f64, usize) = (0.0, 0);
    for _ in 0..60 {
        g.tick(1);
        for id in ids {
            let world = g.world();
            let (base, pose) = (world.subs[&id].plot.unwrap(), world.scene.pose(id).unwrap());
            for (cell, _) in house() {
                let at = cell.as_dvec3() + 0.5;
                // Список поз один на процесс, соседний тест может его как раз чистить.
                let Some((heard, _)) = plot::shown_particles((base.as_dvec3() + at).to_array(), [0.0; 3], 1) else { continue };
                heard_at += 1;
                let miss = DVec3::from_array(heard).distance(pose.to_world(at));
                // Поза участка — с прошлого тика: отстать можно на один его ход.
                assert!(miss < 1.5, "клетка {cell} слышна в {miss} от себя");
            }
        }
        far = far.max(g.at(ids[0]).x);
    }
    assert!(far > 20.0 && heard_at > 300, "ехала: {far}, слышно: {heard_at} из 360");
    // Звук в самом мире остаётся на месте.
    assert!(plot::shown_particles([4.5, -59.5, 4.5], [0.0; 3], 1).is_none());
}

/// Компаратор, собранный вместе с полным сундуком, сразу показывает то же, что на земле.
#[test]
fn a_comparator_assembled_with_its_chest_keeps_the_signal() {
    in_world!();
    let mut g = Game::live("play-comparator", DVec3::ZERO);
    g.tick(60);
    let at = IVec3::new(4, -60, 4);
    let cells = [(IVec3::ZERO, "minecraft:stone"), (IVec3::Y, "minecraft:comparator"), (IVec3::Y + IVec3::X, "minecraft:chest"), (IVec3::X, "minecraft:stone")];
    for (c, name) in cells {
        g.sim.blocks.insert((at + c).to_array(), state_of(name));
    }
    g.sim.data.insert((at + IVec3::Y).to_array(), output(15));
    g.sim.data.insert((at + IVec3::Y + IVec3::X).to_array(), chest(9));
    let dim = g.dim.clone();
    let list: Vec<IVec3> = cells.iter().map(|c| at + c.0).collect();
    assert_eq!(g.st.assemble_one(&mut g.sim, &dim, &list), (1, 4));
    let id = g.st.last_made[0];
    g.tick(60);
    let base = g.world().subs[&id].plot.unwrap();
    let there = |g: &Game| (g.sim.block(base + IVec3::Y), g.sim.data.get(&(base + IVec3::Y).to_array()).cloned(), g.sim.data.get(&(base + IVec3::Y + IVec3::X).to_array()).cloned());
    let want = ("minecraft:comparator", Some(output(15)), Some(chest(9)));
    assert_eq!(there(&g), want);
    // И после входа в мир.
    let mut g = g.relog();
    g.tick(200);
    assert_eq!(there(&g), want);
}
