//! Inspect the animations, skins, events, and rig counts in a loaded [`SpineSkeletonAsset`].
//!
//! Run with `cargo run --locked -p spine2d-bevy --example metadata`.
//! The HUD fills in as soon as the skeleton loads. No keyboard input is needed.

#[path = "support/app.rs"]
mod app;
#[path = "support/hud.rs"]
mod hud;

use bevy::prelude::*;
use spine2d_bevy::{Spine, SpineSkeletonAsset};

fn main() {
    app::create(app::DEMO_ROOT, "Spine · Skeleton metadata", (800, 600))
        .add_systems(Startup, setup)
        .add_systems(Update, show_metadata)
        .run();
}

fn setup(mut commands: Commands, assets: Res<AssetServer>) {
    commands.spawn(Camera2d);
    commands.spawn((
        Spine::new(assets.load("demo.json"), assets.load("demo.atlas"))
            .with_animation_name("spin", true),
        Transform::from_xyz(64.0, -40.0, 0.0).with_scale(Vec3::splat(1.3)),
    ));
    hud::spawn(
        &mut commands,
        "Skeleton metadata",
        "Loading skeleton...",
        "Bundled demo.json",
    );
}

fn show_metadata(
    spine: Single<&Spine>,
    skeletons: Res<Assets<SpineSkeletonAsset>>,
    mut status: Single<&mut Text, With<hud::Status>>,
    mut shown: Local<bool>,
) {
    if *shown {
        return;
    }
    let Some(asset) = skeletons.get(spine.skeleton_handle()) else {
        return;
    };
    let data = asset.data();
    let names = asset.info();
    let summary = format!(
        "Bones {}  |  Slots {}  |  Constraints {}\nAnimations  {}\nSkins  {}\nEvents  {}",
        data.bones().len(),
        data.slots().len(),
        data.constraints().len(),
        labels(&names.animations),
        labels(&names.skins),
        labels(&names.events),
    );
    info!("Spine skeleton metadata\n{summary}");
    **status = Text::new(summary);
    *shown = true;
}

fn labels(names: &[&str]) -> String {
    if names.is_empty() {
        "None".into()
    } else {
        names.join(", ")
    }
}
