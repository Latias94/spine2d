use bevy::{asset::AssetPlugin, prelude::*, window::WindowPlugin};
use spine2d_bevy::Spine2dPlugin;

pub(super) const DEMO_ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../spine2d-web/assets");

pub(super) fn create(asset_root: impl Into<String>, title: &str, size: (u32, u32)) -> App {
    let mut app = App::new();
    app.add_plugins(
        DefaultPlugins
            .set(AssetPlugin {
                file_path: asset_root.into(),
                ..default()
            })
            .set(WindowPlugin {
                primary_window: Some(Window {
                    title: title.into(),
                    resolution: size.into(),
                    ..default()
                }),
                ..default()
            }),
    )
    .add_plugins(Spine2dPlugin {
        register_plain_json_extension: true,
        ..default()
    })
    .insert_resource(ClearColor(Color::srgb(0.14, 0.16, 0.19)));
    app
}
