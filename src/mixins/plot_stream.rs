fn physblock_plot_stream(game: &mut Game<'_>) {
    // Перед тиком сети: игрокам рядом с телами — чанки их участков, ушедшим — забыть их.
    // На время тика уже отправленные чанки участков спрятаны: он забирает у клиента всё,
    // что вышло из обзора.
    use horizon_protocol::packets::play::{Clientbound, ForgetLevelChunk};
    let id = game.dim.id();
    let Some(host) = game.lan.as_mut() else { return };
    let dim = host.hub.config.dimension.to_string();
    let mut hidden = Vec::new();
    for i in 0..host.hub.guests.len() {
        let g = &host.hub.guests[i];
        if !g.placed || g.dimension != id {
            continue;
        }
        let mut has: Vec<(i32, i32)> = g.sent_chunks.iter().copied().filter(|&(x, z)| mod_physblock::plot::chunk_in_area(x, z)).collect();
        let (add, drop) = mod_physblock::plot::stream_chunks(&dim, g.position, g.view_distance, &has);
        if has.is_empty() && add.is_empty() {
            continue;
        }
        has.retain(|k| !drop.contains(k));
        let conn = g.conn;
        host.hub.guests.update(i, |g| {
            for k in &drop {
                g.watched.remove(k);
                g.send(&Clientbound::ForgetLevelChunk(ForgetLevelChunk { pos: [k.0, k.1] }));
            }
            g.sent_chunks.retain(|&(x, z)| !mod_physblock::plot::chunk_in_area(x, z));
            for k in add {
                if !g.chunk_queue.contains(&k) {
                    // Первыми: иначе при загрузке мира постройка ждала бы всех чанков обзора.
                    g.chunk_queue.insert(0, k);
                }
            }
        });
        hidden.push((conn, has));
    }
    mod_physblock::plot::hide_chunks(hidden);
}
