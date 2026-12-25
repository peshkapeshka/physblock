fn physblock_plot_in_range(x: i32, z: i32) -> std::ops::ControlFlow<bool> {
    // Чанки участков тел клиент принимает и держит, как бы далеко от них ни был игрок.
    if mod_physblock::plot::chunk_in_area(x, z) { std::ops::ControlFlow::Break(true) } else { std::ops::ControlFlow::Continue(()) }
}
