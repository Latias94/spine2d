#![forbid(unsafe_code)]

mod asset_loader;
mod components;
mod materials;
mod runtime;
mod systems;

use bevy::asset::AssetId;
use bevy::prelude::*;
use spine2d::LoadLimits;

pub use asset_loader::*;
pub use components::*;
pub use materials::{DARK_COLOR_ATTRIBUTE, SpineMaterial, SpineMaterialKey, SpineSamplerKey};
pub use runtime::SpineRuntime;

/// Asset identities and revisions that define the lifetime of a [`SpineRuntime`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpineAssetGeneration {
    pub skeleton_asset_id: AssetId<SpineSkeletonAsset>,
    pub skeleton_generation: u64,
    pub atlas_asset_id: AssetId<SpineAtlasAsset>,
    pub atlas_generation: u64,
}

/// Registers Spine asset loaders, runtime systems and the single 2D material.
#[derive(Clone, Debug, Default)]
pub struct Spine2dPlugin {
    /// Also recognize `.json` as Spine JSON. Disabled by default to avoid collisions with
    /// unrelated JSON loaders. `.spine.json` is always registered.
    pub register_plain_json_extension: bool,
    pub load_limits: LoadLimits,
}

impl Plugin for Spine2dPlugin {
    fn build(&self, app: &mut App) {
        app.init_asset::<SpineSkeletonAsset>()
            .init_asset::<SpineAtlasAsset>()
            .register_asset_loader(JsonSkeletonLoader {
                limits: self.load_limits,
                register_plain_json_extension: self.register_plain_json_extension,
            })
            .register_asset_loader(BinarySkeletonLoader {
                limits: self.load_limits,
            })
            .register_asset_loader(AtlasLoader {
                limits: self.load_limits,
            });
        // The same runtime and mesh-generation systems can also run in a headless ECS app.
        if !app.world().contains_resource::<Assets<Mesh>>() {
            app.init_asset::<Mesh>();
        }
        if !app.world().contains_resource::<Assets<Image>>() {
            app.init_asset::<Image>();
        }
        app.add_message::<SpineLifecycleEvent>()
            .add_message::<SpineAnimationEvent>()
            .add_message::<SpineAnimationCommand>()
            .add_message::<SpineSkeletonCommand>()
            .add_plugins(materials::SpineMaterialPlugin);
        systems::install(app);
    }
}

const _: () = {
    const fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<SpineRuntime>();
    assert_send_sync::<SpineAtlasAsset>();
    assert_send_sync::<SpineSkeletonAsset>();
    assert_send_sync::<SpineMaterial>();
};
