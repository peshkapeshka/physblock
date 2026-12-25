fn physblock_plot_slot_insert(pos: (i32, i32)) -> std::ops::ControlFlow<Vec<(i32, i32)>> {
    // Клиент хранит чанки кольцом: место — остаток координат. Чанки участков лежат вне кольца,
    // иначе они и чанки мира вытесняли бы друг друга.
    if mod_physblock::plot::chunk_in_area(pos.0, pos.1) { std::ops::ControlFlow::Break(Vec::new()) } else { std::ops::ControlFlow::Continue(()) }
}
