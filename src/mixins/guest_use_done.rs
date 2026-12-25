fn physblock_guest_use_done(game: &mut Game<'_>, conn: u32) {
    // Игра зовёт `guest_use_sounds` сразу после клика: игрок возвращается на своё место.
    let Some(host) = game.lan.as_mut() else { return };
    let Some(gi) = host.hub.guests.iter().position(|g| g.conn == conn) else { return };
    let now = host.hub.guests[gi].position;
    if let Some(s) = mod_physblock::native_use::end(gi, || Some(now)) {
        host.hub.guests.update(gi, |g| (g.position, g.yaw, g.pitch) = (s.position, s.yaw, s.pitch));
    }
}
