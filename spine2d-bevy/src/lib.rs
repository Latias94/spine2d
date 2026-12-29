//! Spine animation and 2D rendering for Bevy 0.20.
//!
//! [`Spine2dPlugin`] loads `.spine.json` and `.skel` skeletons and `.atlas` texture atlases.
//! Enable [`Spine2dPlugin::register_plain_json_extension`] for exports named `.json`.
//! The plugin's [`Spine2dPlugin::load_limits`] applies [`LoadLimits`] to file reads and parsing.
//!
//! Each [`Spine`] entity gets a native `Send + Sync` [`SpineRuntime`] once its assets and atlas
//! page images are ready. Runtimes share immutable skeleton data and advance their own poses,
//! animation tracks, and physics in parallel through Bevy ECS.
//!
//! # Quickstart
//!
//! Place the exported skeleton, atlas, and page images under your app's `assets` directory.
//!
//! ```no_run
//! use bevy::prelude::*;
//! use spine2d_bevy::{Spine, Spine2dPlugin};
//!
//! fn main() {
//!     App::new()
//!         .add_plugins((DefaultPlugins, Spine2dPlugin::default()))
//!         .add_systems(Startup, setup)
//!         .run();
//! }
//!
//! fn setup(mut commands: Commands, assets: Res<AssetServer>) {
//!     commands.spawn(Camera2d);
//!     commands.spawn(
//!         Spine::new(assets.load("hero.spine.json"), assets.load("hero.atlas"))
//!             .with_animation_name("idle", true),
//!     );
//! }
//! ```
//!
//! # Schedule and control
//!
//! In Bevy's `Update` schedule, [`SpineSystemSet`] runs `Cleanup`, `Spawn`, `Config`, `Commands`,
//! `Update`, and `Render` in sequence. Put control writers in `Config` and read the frame's bounds,
//! lifecycle messages ([`SpineLifecycleEvent`]), or animation messages ([`SpineAnimationEvent`])
//! after `Render`.
//!
//! Use [`SpineAnimation`], [`SpineSkin`], [`SpineAnimationStateConfig`], and
//! [`SpineSkeletonControl`] for declarative settings. Send [`SpineAnimationCommand`] or
//! [`SpineSkeletonCommand`] for one-shot operations such as queuing a track or resetting a pose.
//! While loading, each entity buffers up to 256 commands by default. Use
//! [`Spine::with_pending_command_limit`] to adjust the limit. Each step applies configuration, then queued
//! skeleton commands, then queued animation commands.
//!
//! [`SpinePhysicsMovement`] couples changes in the host transform to Spine physics constraints
//! when the solver uses [`spine2d::Physics::Update`]. [`SpineMaterial`] uses Spine's encoded-sRGB
//! two-color tint and the atlas page's sampling and premultiplied alpha settings.
//!
//! # Inspecting a skeleton asset
//!
//! Asset metadata is available as soon as the skeleton is parsed, independent of its atlas.
//!
//! ```
//! use spine2d::SkeletonData;
//! use spine2d_bevy::SpineSkeletonAsset;
//!
//! let data = SkeletonData::from_json_str(r#"{
//!     "skeleton": {"spine": "4.3.00"},
//!     "bones": [{"name": "root"}],
//!     "animations": {
//!         "walk": {"bones": {"root": {"translate": [{}, {"time": 1, "x": 10}]}}},
//!         "idle": {}
//!     }
//! }"#)?;
//! let asset = SpineSkeletonAsset::new(data);
//! assert_eq!(asset.info().animations, ["idle", "walk"]);
//! assert!(asset.has_animation("walk"));
//! # Ok::<(), spine2d::Error>(())
//! ```

#![forbid(unsafe_code)]
#![warn(missing_docs)]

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
    /// Handle identity of the skeleton asset.
    pub skeleton_asset_id: AssetId<SpineSkeletonAsset>,
    /// Revision of the skeleton data resolved from that handle.
    pub skeleton_generation: u64,
    /// Handle identity of the atlas asset.
    pub atlas_asset_id: AssetId<SpineAtlasAsset>,
    /// Revision of the resolved atlas, including any deferred page dimensions.
    pub atlas_generation: u64,
}

/// Registers Spine asset loaders, runtime systems and the single 2D material.
#[derive(Clone, Debug, Default)]
pub struct Spine2dPlugin {
    /// Also recognize `.json` as Spine JSON. Disabled by default to avoid collisions with
    /// unrelated JSON loaders. `.spine.json` is always registered.
    pub register_plain_json_extension: bool,
    /// Input and parsing budgets shared by the skeleton and atlas loaders.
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
