fn physblock_body_music(game: &mut Game<'_>) {
    // Песни проигрывателя и ноты нотного блока уходят игрокам в 64 блоках от блока, а участок тела
    // дальше: отдать их тем, у кого есть чанк участка.
    use horizon_protocol::packets::play::{BlockEvent, Clientbound, LevelEvent};
    let on_body = |p: &[i32; 3]| mod_physblock::plot::chunk_in_area(p[0] >> 4, p[2] >> 4);
    // Звуки блоков тоже: игра шлёт их тем, кто рядом с участком, не спрашивая модов.
    // Звук ломания игра слышит из события 2001 и отсеивает по клетке блока: он остаётся на месте.
    let mut broken: Vec<[f64; 3]> = game.lan.iter().flat_map(|h| h.broken.iter().map(|(p, _)| *p)).collect();
    broken.extend(game.lan_events.iter().filter(|e| e.kind == 2001).map(|e| e.pos.map(f64::from)));
    let breaks = |at: &[f64; 3]| broken.iter().any(|b| (0..3).all(|k| (b[k] + 0.5 - at[k]).abs() < 1e-6));
    for s in game.audio.capture.iter_mut().flatten().filter(|s| s.entity.is_none() && !breaks(&s.position)) {
        if let Some((at, _)) = mod_physblock::plot::shown_particles(s.position, [0.0; 3], 1) {
            s.position = at;
        }
    }
    let facts = game.res.facts();
    let note = |p: &[i32; 3], state: u32| on_body(p) && &*facts.get(horizon_world::registry::BlockStateId(state)).name == "minecraft:note_block";
    if !game.lan_songs.iter().any(|(p, _)| on_body(p)) && !game.lan_events.iter().any(|e| matches!(e.kind, 1010 | 1011) && on_body(&e.pos)) && !game.lan_block_events.iter().any(|(p, _, _, s)| note(p, *s)) {
        return;
    }
    let id = game.dim.id();
    let Some(host) = game.lan.as_mut() else { return };
    let event = |kind, pos, data| (pos, Clientbound::LevelEvent(LevelEvent { kind, pos, data, global: false }));
    let mut out: Vec<([i32; 3], Clientbound)> = Vec::new();
    game.lan_songs.retain(|(p, song)| {
        let ours = on_body(p);
        if ours {
            out.push(match song {
                Some(name) => event(1010, *p, host.hub.registry_id("minecraft:jukebox_song", name).unwrap_or(0)),
                None => event(1011, *p, 0),
            });
        }
        !ours
    });
    game.lan_events.retain(|e| {
        let ours = matches!(e.kind, 1010 | 1011) && on_body(&e.pos);
        if ours {
            out.push(event(e.kind, e.pos, e.data));
        }
        !ours
    });
    game.lan_block_events.retain(|&(p, b0, b1, state)| {
        let ours = note(&p, state);
        if ours {
            let block = host.hub.encoder.block_ids.get(state as usize).copied().unwrap_or(0);
            out.push((p, Clientbound::BlockEvent(BlockEvent { pos: p, b0: b0 as u8, b1: b1 as u8, block })));
        }
        !ours
    });
    for g in host.hub.guests.iter().filter(|g| g.placed && g.dimension == id) {
        for (pos, packet) in &out {
            if g.sent_chunks.contains(&(pos[0] >> 4, pos[2] >> 4)) {
                g.send(packet);
            }
        }
    }
}
