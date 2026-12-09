use bevy::{
    asset::{
        AssetLoadError, AssetMetaCheck, AssetPlugin, LoadState,
        io::{
            AssetSourceBuilder, AssetSourceId,
            memory::{Dir, MemoryAssetReader},
        },
    },
    image::{CompressedImageFormats, ImageLoader, ImagePlugin},
    prelude::*,
};
use spine2d::{Error, LoadLimits};
use spine2d_bevy::*;
use std::{
    io::Cursor,
    path::Path,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

fn loader_app(root: &Dir, plugin: Spine2dPlugin) -> App {
    let mut app = App::new();
    let root = root.clone();
    app.register_asset_source(
        AssetSourceId::Default,
        AssetSourceBuilder::new(move || Box::new(MemoryAssetReader { root: root.clone() })),
    );
    app.add_plugins((
        MinimalPlugins,
        TransformPlugin,
        AssetPlugin {
            meta_check: AssetMetaCheck::Never,
            ..default()
        },
        ImagePlugin::default(),
        plugin,
    ));
    app.register_asset_loader(ImageLoader::new(CompressedImageFormats::NONE));
    app.finish();
    app.cleanup();
    app
}

fn await_asset<A: Asset>(app: &mut App, handle: &Handle<A>) -> Result<(), Arc<AssetLoadError>> {
    let server = app.world().resource::<AssetServer>().clone();
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        app.update();
        match server.load_state(handle.id()) {
            LoadState::Failed(error) => return Err(error),
            LoadState::Loaded if server.is_loaded_with_dependencies(handle) => return Ok(()),
            _ => {}
        }
        assert!(
            Instant::now() < deadline,
            "asset load timed out: {handle:?}"
        );
        thread::sleep(Duration::from_millis(1));
    }
}

/// Minimal Spine 4.3 binary skeleton with a single root bone and empty remaining tables.
fn binary_skeleton() -> Vec<u8> {
    let mut bytes = vec![0; 8]; // hash
    bytes.push(7); // string length + 1
    bytes.extend(b"4.3.00");
    for value in [0.0_f32, 0.0, 0.0, 0.0, 100.0] {
        bytes.extend(value.to_be_bytes());
    }
    bytes.extend([0, 0, 1, 5]); // nonessential, string table, bone count, name length
    bytes.extend(b"root");
    for value in [0.0_f32, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0] {
        bytes.extend(value.to_be_bytes());
    }
    bytes.push(0); // inherit
    bytes.extend(0.0_f32.to_be_bytes()); // length
    bytes.extend([0, 0, 0, 0, 0, 0, 0]); // skin required, slots, constraints, default skin, skins, events, animations
    bytes
}

#[test]
fn json_extension_is_opt_in_and_binary_and_atlas_dependencies_load() {
    let root = Dir::default();
    root.insert_asset_text(Path::new("fixture.spine.json"), super::fixtures::SKELETON);
    root.insert_asset_text(Path::new("fixture.json"), super::fixtures::SKELETON);
    root.insert_asset(Path::new("fixture.skel"), binary_skeleton());
    root.insert_asset_text(Path::new("sub/page.atlas"), super::fixtures::ATLAS);
    let mut png = Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(4, 4, image::Rgba([180, 100, 40, 255]))
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    root.insert_asset(Path::new("sub/sheet.png"), png.into_inner());

    let mut app = loader_app(&root, Spine2dPlugin::default());
    let server = app.world().resource::<AssetServer>().clone();
    assert!(bevy::tasks::block_on(server.get_asset_loader_with_extension("spine.json")).is_ok());
    assert!(bevy::tasks::block_on(server.get_asset_loader_with_extension("json")).is_err());
    let json: Handle<SpineSkeletonAsset> = server.load("fixture.spine.json");
    let binary: Handle<SpineSkeletonAsset> = server.load("fixture.skel");
    let atlas: Handle<SpineAtlasAsset> = server.load("sub/page.atlas");
    await_asset(&mut app, &json).unwrap();
    await_asset(&mut app, &binary).unwrap();
    await_asset(&mut app, &atlas).unwrap();
    let skeletons = app.world().resource::<Assets<SpineSkeletonAsset>>();
    assert!(skeletons.get(&json).unwrap().has_animation("first"));
    assert_eq!(
        skeletons.get(&binary).unwrap().data().bones()[0].name(),
        "root"
    );
    let atlas = app
        .world()
        .resource::<Assets<SpineAtlasAsset>>()
        .get(&atlas)
        .unwrap();
    assert_eq!(atlas.page_images().len(), 2);
    assert_eq!(atlas.page_images()[0], atlas.page_images()[1]);
    assert_eq!(
        atlas.page_images()[0].path().unwrap().path(),
        Path::new("sub/sheet.png")
    );
    assert_eq!(
        app.world()
            .resource::<Assets<Image>>()
            .get(&atlas.page_images()[0])
            .unwrap()
            .width(),
        4
    );

    let mut app = loader_app(
        &root,
        Spine2dPlugin {
            register_plain_json_extension: true,
            ..default()
        },
    );
    let server = app.world().resource::<AssetServer>().clone();
    assert!(bevy::tasks::block_on(server.get_asset_loader_with_extension("json")).is_ok());
    let plain: Handle<SpineSkeletonAsset> = server.load("fixture.json");
    await_asset(&mut app, &plain).unwrap();
    assert!(
        app.world()
            .resource::<Assets<SpineSkeletonAsset>>()
            .contains(&plain)
    );
}

fn assert_limit(error: Arc<AssetLoadError>, expected: &str) {
    let AssetLoadError::AssetLoaderError(error) = error.as_ref() else {
        panic!("expected loader error, received {error}");
    };
    let error = error.error().downcast_ref::<SpineAssetError>();
    assert!(
        matches!(error, Some(SpineAssetError::Spine(Error::LimitExceeded { limit, .. })) if *limit == expected),
        "{error:?}"
    );
}

#[test]
fn raw_input_limits_are_enforced_in_all_three_loaders() {
    let root = Dir::default();
    for path in ["large.spine.json", "large.skel", "large.atlas"] {
        root.insert_asset(Path::new(path), vec![0_u8; 8193]);
    }
    let mut app = loader_app(
        &root,
        Spine2dPlugin {
            load_limits: LoadLimits {
                max_input_bytes: 8192,
                ..default()
            },
            ..default()
        },
    );
    let server = app.world().resource::<AssetServer>().clone();
    let json = server.load::<SpineSkeletonAsset>("large.spine.json");
    let binary = server.load::<SpineSkeletonAsset>("large.skel");
    let atlas = server.load::<SpineAtlasAsset>("large.atlas");
    assert_limit(await_asset(&mut app, &json).unwrap_err(), "max_input_bytes");
    assert_limit(
        await_asset(&mut app, &binary).unwrap_err(),
        "max_input_bytes",
    );
    assert_limit(
        await_asset(&mut app, &atlas).unwrap_err(),
        "max_input_bytes",
    );
}

#[test]
fn decoded_count_limits_are_forwarded_to_core_loaders() {
    let root = Dir::default();
    root.insert_asset_text(Path::new("fixture.spine.json"), super::fixtures::SKELETON);
    root.insert_asset(Path::new("fixture.skel"), binary_skeleton());
    root.insert_asset_text(Path::new("fixture.atlas"), super::fixtures::ATLAS);
    let mut app = loader_app(
        &root,
        Spine2dPlugin {
            load_limits: LoadLimits {
                max_bones: 0,
                max_atlas_pages: 0,
                ..default()
            },
            ..default()
        },
    );
    let server = app.world().resource::<AssetServer>().clone();
    let json = server.load::<SpineSkeletonAsset>("fixture.spine.json");
    let binary = server.load::<SpineSkeletonAsset>("fixture.skel");
    let atlas = server.load::<SpineAtlasAsset>("fixture.atlas");
    assert_limit(await_asset(&mut app, &json).unwrap_err(), "max_bones");
    assert_limit(await_asset(&mut app, &binary).unwrap_err(), "max_bones");
    assert_limit(
        await_asset(&mut app, &atlas).unwrap_err(),
        "max_atlas_pages",
    );
}
