fn physblock_level_sections(game: &mut Game<'_>) {
    // Движок помнит для чанков, есть ли в них нажимные плиты, растяжки и крупный капелист, но
    // память одна на все измерения. Стоит загрузиться двум (поезд в портале), и каждый тик он
    // заново перебирает все чанки обоих. Здесь у каждой карты чанков своя память.
    use horizon_client::portal_sections::PortalSections;
    type Kept = Vec<(u64, PortalSections, PortalSections)>;
    thread_local! {
        /// Чья память сейчас в `tick_scratch` и память остальных карт.
        static KEPT: std::cell::RefCell<(u64, Kept)> = const { std::cell::RefCell::new((u64::MAX, Vec::new())) };
    }
    let map = game.world.chunks.touch_cursor().0;
    KEPT.with_borrow_mut(|(current, kept)| {
        if *current == map {
            return;
        }
        let (sensing, dripleaf) = match kept.iter().position(|k| k.0 == map) {
            Some(i) => {
                let k = kept.swap_remove(i);
                (k.1, k.2)
            }
            None => Default::default(),
        };
        let scratch = &mut game.tick_scratch;
        let sensing = std::mem::replace(&mut scratch.sensing_sections, sensing);
        let dripleaf = std::mem::replace(&mut scratch.dripleaf_sections, dripleaf);
        // Карты закрытых миров больше не встретятся.
        if kept.len() >= 8 {
            kept.remove(0);
        }
        kept.push((*current, sensing, dripleaf));
        *current = map;
    });
}
