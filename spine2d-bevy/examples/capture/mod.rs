mod gpu;

use bevy::{
    asset::{
        AssetMetaCheck, AssetPath, AssetPlugin,
        io::{AssetSourceBuilder, file::FileAssetReader},
    },
    camera::{OrthographicProjection, Projection},
    prelude::*,
    render::renderer::RenderAdapterInfo,
    time::TimeUpdateStrategy,
};
use spine2d::Physics;
use spine2d_bevy::{
    Spine, Spine2dPlugin, SpineAnimationCommand, SpineAtlasAsset, SpineBounds, SpineRuntime,
    SpineSkeletonAsset, SpineSkeletonControl, SpineSystemSet,
};
use std::{
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

pub(super) const USAGE: &str = "Usage: viewer [--skeleton <path.json|path.skel> --atlas <path.atlas> \
--anim <name> --screenshot <out.png> [--anim2 <name>] [--skin <name>] [--time <seconds>] \
[--physics <none|reset|update|pose>] [--width <pixels>] [--height <pixels>]]\n\
With no arguments, open the interactive manifest viewer. Capture defaults: time 0, physics update, 1024x1024.";

#[derive(Debug)]
pub(super) struct Options {
    skeleton: PathBuf,
    atlas: PathBuf,
    animation: String,
    animation2: Option<String>,
    skin: Option<String>,
    time: f64,
    physics: Physics,
    width: u32,
    height: u32,
    output: PathBuf,
}

impl Options {
    pub(super) fn parse(arguments: Vec<OsString>) -> Result<Self, String> {
        let mut skeleton = None;
        let mut atlas = None;
        let mut animation = None;
        let mut output = None;
        let mut animation2 = None;
        let mut skin = None;
        let mut time = 0.0;
        let mut physics = Physics::Update;
        let mut width = 1024;
        let mut height = 1024;
        let mut arguments = arguments.into_iter();
        while let Some(flag) = arguments.next() {
            let flag = flag.to_str().ok_or("invalid argument encoding")?;
            let value = arguments
                .next()
                .ok_or_else(|| format!("missing value for {flag}"))?;
            let text = || {
                value
                    .to_str()
                    .ok_or_else(|| format!("invalid value for {flag}"))
            };
            match flag {
                "--skeleton" => skeleton = Some(PathBuf::from(value)),
                "--atlas" => atlas = Some(PathBuf::from(value)),
                "--screenshot" => output = Some(PathBuf::from(value)),
                "--anim" => animation = Some(text()?.to_owned()),
                "--anim2" => animation2 = Some(text()?.to_owned()),
                "--skin" => skin = Some(text()?.to_owned()),
                "--time" => time = text()?.parse::<f64>().map_err(|_| "invalid --time")?,
                "--width" => width = text()?.parse::<u32>().map_err(|_| "invalid --width")?,
                "--height" => height = text()?.parse::<u32>().map_err(|_| "invalid --height")?,
                "--physics" => {
                    physics = match text()? {
                        "none" => Physics::None,
                        "reset" => Physics::Reset,
                        "update" => Physics::Update,
                        "pose" => Physics::Pose,
                        _ => return Err("--physics must be none, reset, update, or pose".into()),
                    }
                }
                _ => return Err(format!("unknown argument {flag}\n{USAGE}")),
            }
        }
        if !time.is_finite() || time < 0.0 || time * 60.0 >= u64::MAX as f64 {
            return Err("--time must be a finite, non-negative number of seconds".into());
        }
        if width == 0 || height == 0 {
            return Err("--width and --height must be positive".into());
        }
        Ok(Self {
            skeleton: skeleton.ok_or("missing --skeleton")?,
            atlas: atlas.ok_or("missing --atlas")?,
            animation: animation.ok_or("missing --anim")?,
            animation2,
            skin,
            time,
            physics,
            width,
            height,
            output: output.ok_or("missing --screenshot")?,
        })
    }
}

#[derive(Resource, Default)]
struct FrozenPose(bool);

pub(super) fn run(options: Options) -> Result<(), String> {
    let mut app = App::new();
    // Register each requested file's directory as an asset source. Atlas page dependencies
    // remain relative to the atlas even when its skeleton lives in another directory.
    let skeleton_path = file_source(&mut app, "capture_skeleton", &options.skeleton)?;
    let atlas_path = file_source(&mut app, "capture_atlas", &options.atlas)?;
    app.add_plugins(gpu::plugins().set(AssetPlugin {
        meta_check: AssetMetaCheck::Never,
        watch_for_changes_override: Some(false),
        ..default()
    }))
    .add_plugins(Spine2dPlugin {
        register_plain_json_extension: true,
        ..default()
    })
    .insert_resource(ClearColor(Color::srgb(0.1, 0.1, 0.1)))
    .init_resource::<FrozenPose>()
    .configure_sets(
        Update,
        SpineSystemSet::Update.run_if(|pose: Res<FrozenPose>| !pose.0),
    );
    gpu::finish(&mut app)?;
    let server = app.world().resource::<AssetServer>().clone();
    let skeleton: Handle<SpineSkeletonAsset> = server.load(skeleton_path);
    let atlas: Handle<SpineAtlasAsset> = server.load(atlas_path);
    let deadline = Instant::now() + gpu::TIMEOUT;
    loop {
        app.update();
        if let Some(error) =
            super::asset_failure(&server, skeleton.id().untyped(), options.skeleton.display())
                .or_else(|| {
                    super::asset_failure(&server, atlas.id().untyped(), options.atlas.display())
                })
        {
            return Err(error);
        }
        if server.is_loaded_with_dependencies(&skeleton)
            && server.is_loaded_with_dependencies(&atlas)
        {
            break;
        }
        if Instant::now() >= deadline {
            return Err("timed out loading skeleton, atlas, or atlas images".into());
        }
        thread::sleep(Duration::from_millis(1));
    }

    let asset = app
        .world()
        .resource::<Assets<SpineSkeletonAsset>>()
        .get(&skeleton)
        .ok_or("skeleton asset is unavailable")?;
    for animation in
        std::iter::once(options.animation.as_str()).chain(options.animation2.as_deref())
    {
        if !asset.has_animation(animation) {
            return Err(format!(
                "unknown animation {animation:?} in {}",
                options.skeleton.display()
            ));
        }
    }
    if let Some(skin) = &options.skin
        && !asset.has_skin(skin)
    {
        return Err(format!(
            "unknown skin {skin:?} in {}",
            options.skeleton.display()
        ));
    }

    let mut spine = Spine::new(skeleton, atlas).with_animation_name(&options.animation, true);
    spine.set_skin_name(options.skin.clone());
    let entity = app
        .world_mut()
        .spawn((
            spine,
            SpineSkeletonControl::new().with_physics(options.physics),
        ))
        .id();
    if let Some(animation) = &options.animation2 {
        app.world_mut()
            .write_message(SpineAnimationCommand::set_animation(
                entity, 1, animation, true,
            ));
    }
    // Establish the pose at t=0, then advance full 60 Hz steps and the final fractional step.
    // No camera is active during simulation, and subsequent render-only frames freeze the pose.
    app.update();
    if app.world().get::<SpineRuntime>(entity).is_none() {
        return Err("Spine runtime could not be initialized".into());
    }
    let steps = (options.time * 60.0).floor() as u64;
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(
        1.0 / 60.0,
    )));
    for _ in 0..steps {
        app.update();
    }
    let remainder = options.time - steps as f64 / 60.0;
    if remainder > 0.0 {
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(
            remainder,
        )));
        app.update();
    }
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
    app.world_mut().resource_mut::<FrozenPose>().0 = true;

    let runtime = app
        .world()
        .get::<SpineRuntime>(entity)
        .ok_or("Spine runtime was released")?;
    let list = runtime.draw_list();
    let (draws, vertices) = (list.draws.len(), list.vertices.len());
    if draws == 0 || vertices == 0 {
        return Err("requested pose has no renderable geometry".into());
    }
    if let Some(draw) = list
        .draws
        .iter()
        .find(|draw| draw.page_index.is_none() || draw.atlas_id.is_none())
    {
        return Err(format!(
            "atlas has no page for attachment {:?}",
            draw.texture_path
        ));
    }
    let bounds = *app
        .world()
        .get::<SpineBounds>(entity)
        .ok_or("Spine bounds are unavailable")?;
    let size = bounds.size();
    let center = bounds.center();
    let scale =
        (size.x / options.width as f32).max(size.y / options.height as f32) * super::FIT_MARGIN;
    if !center.is_finite() || !scale.is_finite() || scale <= 0.0 {
        return Err("requested pose has invalid render bounds".into());
    }
    let target = gpu::render_target(&mut app, options.width, options.height)?;
    app.world_mut().spawn((
        Camera2d,
        gpu::camera_target(&target),
        Projection::Orthographic(OrthographicProjection {
            scale,
            ..OrthographicProjection::default_2d()
        }),
        Transform::from_xyz(center.x, center.y, 0.0),
    ));
    gpu::wait_for_draws(&mut app, draws)?;
    let image = gpu::screenshot(&mut app, target)?
        .try_into_dynamic()
        .map_err(|error| error.to_string())?;
    image
        .to_rgb8()
        .save_with_format(&options.output, image::ImageFormat::Png)
        .map_err(|error| format!("write {}: {error}", options.output.display()))?;

    let adapter = app.world().resource::<RenderAdapterInfo>();
    println!(
        "{}",
        serde_json::json!({
            "asset": options.skeleton,
            "animation": options.animation,
            "animation2": options.animation2,
            "time": options.time,
            "backend": "bevy",
            "gpu_backend": format!("{:?}", adapter.backend),
            "physics": format!("{:?}", options.physics).to_lowercase(),
            "draws": draws,
            "vertices": vertices,
            "output_path": options.output,
        })
    );
    Ok(())
}

fn file_source(
    app: &mut App,
    source: &'static str,
    path: &Path,
) -> Result<AssetPath<'static>, String> {
    let absolute = std::path::absolute(path)
        .map_err(|error| format!("resolve {}: {error}", path.display()))?;
    let metadata =
        fs::metadata(&absolute).map_err(|error| format!("read {}: {error}", path.display()))?;
    if !metadata.is_file() {
        return Err(format!("{} is not a file", path.display()));
    }
    let directory = absolute
        .parent()
        .ok_or("asset has no parent directory")?
        .to_owned();
    let filename = absolute
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or("invalid asset filename")?;
    app.register_asset_source(
        source,
        AssetSourceBuilder::new(move || Box::new(FileAssetReader::new(&directory))),
    );
    Ok(AssetPath::from_path_buf(PathBuf::from(filename)).with_source(source))
}
