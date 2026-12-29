use bevy::{
    asset::{
        AssetLoadError, AssetMetaCheck, AssetPlugin, LoadState, RecursiveDependencyLoadState,
        io::{
            AssetSourceBuilder, AssetSourceId,
            memory::{Dir, MemoryAssetReader},
        },
    },
    image::{CompressedImageFormats, ImageLoader, ImagePlugin},
    prelude::*,
    render::render_resource::TextureFormat,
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

pub(super) fn await_asset<A: Asset>(
    app: &mut App,
    handle: &Handle<A>,
) -> Result<(), Arc<AssetLoadError>> {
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
    let page = app
        .world()
        .resource::<Assets<Image>>()
        .get(&atlas.page_images()[0])
        .unwrap();
    assert_eq!(page.width(), 4);
    assert_eq!(
        page.texture_descriptor.format,
        TextureFormat::Rgba8UnormSrgb
    );
    assert_eq!(&page.data.as_ref().unwrap()[..4], &[180, 100, 40, 255]);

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

#[test]
fn terminal_skeleton_atlas_and_image_failures_discard_commands_until_recovery() {
    let root = Dir::default();
    root.insert_asset_text(Path::new("missing-page.atlas"), super::fixtures::ATLAS);
    let mut app = loader_app(&root, Spine2dPlugin::default());
    let server = app.world().resource::<AssetServer>().clone();
    let missing_skeleton = server.load::<SpineSkeletonAsset>("missing.spine.json");
    let missing_atlas = server.load::<SpineAtlasAsset>("missing.atlas");
    let missing_page = server.load::<SpineAtlasAsset>("missing-page.atlas");
    let valid = super::fixtures::assets(&mut app, true);
    let entities = [
        Spine::new(missing_skeleton.clone(), valid.atlas.clone()),
        Spine::new(valid.skeleton.clone(), missing_atlas.clone()),
        Spine::new(valid.skeleton.clone(), missing_page.clone()),
    ]
    .map(|spine| {
        app.world_mut()
            .spawn(spine.with_animation_name("first", true))
            .id()
    });

    let send_commands = |app: &mut App| {
        for entity in entities {
            app.world_mut()
                .write_message(SpineAnimationCommand::set_animation(
                    entity, 0, "second", false,
                ));
            app.world_mut()
                .write_message(SpineSkeletonCommand::set_wind(entity, Vec2::ONE));
        }
    };
    send_commands(&mut app);
    await_asset(&mut app, &missing_skeleton).unwrap_err();
    await_asset(&mut app, &missing_atlas).unwrap_err();
    let deadline = Instant::now() + Duration::from_secs(10);
    while !matches!(
        server.recursive_dependency_load_state(missing_page.id()),
        RecursiveDependencyLoadState::Failed(_)
    ) {
        app.update();
        assert!(Instant::now() < deadline, "page image load did not fail");
        thread::sleep(Duration::from_millis(1));
    }
    for _ in 0..64 {
        send_commands(&mut app);
        app.update();
    }
    for entity in entities {
        assert!(app.world().get::<SpineReady>(entity).is_none());
        let mut spine = app.world_mut().get_mut::<Spine>(entity).unwrap();
        spine.set_skeleton_handle(valid.skeleton.clone());
        spine.set_atlas_handle(valid.atlas.clone());
    }
    app.update();
    for entity in entities {
        assert!(app.world().get::<SpineReady>(entity).is_some());
        let state = app.world().get::<SpineRuntimeState>(entity).unwrap();
        assert_eq!(state.tracks()[0].animation_name(), "first");
        assert_eq!(state.wind(), SpineSkeletonControl::default().wind());
    }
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

#[test]
fn bundled_demo_atlas_loads_single_page_and_reaches_ready() {
    let root = Dir::default();
    root.insert_asset_text(
        Path::new("demo.spine.json"),
        include_str!("../../assets/demo/demo.json"),
    );
    root.insert_asset_text(
        Path::new("demo.atlas"),
        include_str!("../../assets/demo/demo.atlas"),
    );
    root.insert_asset(
        Path::new("page.png"),
        include_bytes!("../../assets/demo/page.png").as_slice(),
    );
    let mut app = loader_app(&root, Spine2dPlugin::default());
    let server = app.world().resource::<AssetServer>().clone();
    let skeleton = server.load::<SpineSkeletonAsset>("demo.spine.json");
    let atlas = server.load::<SpineAtlasAsset>("demo.atlas");
    let entity = app
        .world_mut()
        .spawn(Spine::new(skeleton.clone(), atlas.clone()))
        .id();

    await_asset(&mut app, &skeleton).expect("demo skeleton should load");
    await_asset(&mut app, &atlas).expect("demo atlas + page.png should load");
    let atlas_asset = app
        .world()
        .resource::<Assets<SpineAtlasAsset>>()
        .get(&atlas)
        .expect("atlas asset present");
    assert_eq!(atlas_asset.atlas().pages().len(), 1);
    assert_eq!(atlas_asset.atlas().pages()[0].texture_path, "page.png");
    assert!(atlas_asset.atlas().find_region("mesh0").is_some());

    app.update();
    assert!(
        app.world().get::<SpineReady>(entity).is_some(),
        "bundled demo entity must reach SpineReady"
    );
}
