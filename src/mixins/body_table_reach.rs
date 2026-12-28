fn physblock_body_table_reach(game: &Game<'_>, g: &Guest, pos: [i32; 3]) -> std::ops::ControlFlow<bool> {
    // Верстак на участке тела: окно держится, пока игрок рядом с самим телом.
    match mod_physblock::plot::menu_in_reach(pos, g.eye()) {
        Some(near) => std::ops::ControlFlow::Break(near && &*game.res.facts().get(game.world.block(pos[0], pos[1], pos[2])).name == "minecraft:crafting_table"),
        None => std::ops::ControlFlow::Continue(()),
    }
}
