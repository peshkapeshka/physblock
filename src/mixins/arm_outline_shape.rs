// Create passes CollisionContext.empty() to getShape for saved arm points.
// This is the same pinned engine outline the world renderer uses, not collision.
fn physblock_arm_outline_shape(game: &Game<'_>) {
    mod_physblock::create_outlines::refresh_arm(game, |pos| {
        game.outline_boxes_in_context(&game.world, &game.be_anims, pos, false)
    });
}
