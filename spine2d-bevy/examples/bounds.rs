//! Draw the animated [`SpineBounds`] as a world-space AABB and test it against the cursor.
//!
//! Run with `cargo run --locked -p spine2d-bevy --example bounds`.
//! Move the cursor over the outline to highlight the hit area and see the live bounds in the HUD.

#[path = "support/app.rs"]
mod app;
#[path = "support/hud.rs"]
mod hud;

use bevy::{
    camera::CameraUpdateSystems, math::Isometry2d, prelude::*, transform::TransformSystems,
    window::PrimaryWindow,
};
use spine2d_bevy::{Spine, SpineBounds};

fn main() {
    app::create(app::DEMO_ROOT, "Spine · Live bounds", (800, 600))
        .add_systems(Startup, setup)
        .add_systems(
            PostUpdate,
            draw_bounds
                .after(TransformSystems::Propagate)
                .after(CameraUpdateSystems),
        )
        .run();
}

fn setup(mut commands: Commands, assets: Res<AssetServer>) {
    commands.spawn(Camera2d);
    commands.spawn((
        Spine::new(assets.load("demo.json"), assets.load("demo.atlas"))
            .with_animation_name("spin", true),
        Transform::from_xyz(64.0, -35.0, 0.0).with_scale(Vec3::new(1.2, 1.05, 1.0)),
    ));
    hud::spawn(
        &mut commands,
        "Live bounds",
        "Waiting for draw bounds...",
        "Move the cursor inside the outline to highlight it",
    );
}

fn draw_bounds(
    mut gizmos: Gizmos,
    spine: Single<(&GlobalTransform, &SpineBounds)>,
    camera: Single<(&Camera, &GlobalTransform)>,
    window: Single<&Window, With<PrimaryWindow>>,
    mut status: Single<&mut Text, With<hud::Status>>,
) {
    let (transform, bounds) = *spine;
    let (camera, camera_transform) = *camera;
    let aabb = world_bounds(bounds, transform);
    let cursor = window
        .cursor_position()
        .and_then(|cursor| camera.viewport_to_world_2d(camera_transform, cursor).ok());
    let inside = cursor.is_some_and(|cursor| aabb.contains(cursor));
    let (color, hit) = if inside {
        (Color::srgb(1.0, 0.76, 0.32), "Cursor inside")
    } else {
        (Color::srgb(0.34, 0.86, 0.74), "Cursor outside")
    };
    gizmos.rect_2d(
        Isometry2d::from_translation(aabb.center()),
        aabb.size(),
        color,
    );

    status.set_if_neq(Text::new(format!(
        "{:.0} x {:.0} world units  |  {hit}\nMin ({:.0}, {:.0})   Max ({:.0}, {:.0})",
        aabb.width(),
        aabb.height(),
        aabb.min.x,
        aabb.min.y,
        aabb.max.x,
        aabb.max.y,
    )));
}

fn world_bounds(bounds: &SpineBounds, transform: &GlobalTransform) -> Rect {
    let min = bounds.min();
    let max = bounds.max();
    let [bottom_left, bottom_right, top_left, top_right] =
        [min, Vec2::new(max.x, min.y), Vec2::new(min.x, max.y), max]
            .map(|point| transform.transform_point(point.extend(0.0)).truncate());
    Rect::from_corners(bottom_left, top_right).union(Rect::from_corners(bottom_right, top_left))
}
