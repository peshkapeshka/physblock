fn physblock_plot_inside_range(x: i32, z: i32) -> std::ops::ControlFlow<bool> {
    if mod_physblock::plot::chunk_in_area(x, z) { std::ops::ControlFlow::Break(true) } else { std::ops::ControlFlow::Continue(()) }
}
