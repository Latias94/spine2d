//! Runs a Spine export in a window or renders a deterministic offscreen screenshot.

mod common;
#[path = "common/readback.rs"]
mod readback;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use spine2d::{Atlas, LoadLimits, Physics, SkeletonData};
use spine2d_wgpu::{SpineRenderer, wgpu};

const HELP: &str = "Usage: spine_runtimes [--skeleton <file.json|file.skel> --atlas <file.atlas>]
    [--anim <name>] [--anim2 <name>] [--skin <name>] [--time <seconds>]
    [--physics <none|reset|update|pose>] [--width <pixels>] [--height <pixels>]
    [--screenshot <out.png>]

Defaults: spineboy from SPINE2D_UPSTREAM_EXAMPLES_DIR, time 0, physics update,
          width and height 1024. Without --screenshot, opens a viewer window.";

struct Options {
    skeleton: Option<PathBuf>,
    atlas: Option<PathBuf>,
    animation: Option<String>,
    animation2: Option<String>,
    skin: Option<String>,
    time: f64,
    physics: Physics,
    width: u32,
    height: u32,
    screenshot: Option<PathBuf>,
}

impl Options {
    fn parse() -> Result<Option<Self>, String> {
        let mut options = Self {
            skeleton: None,
            atlas: None,
            animation: None,
            animation2: None,
            skin: None,
            time: 0.0,
            physics: Physics::Update,
            width: 1024,
            height: 1024,
            screenshot: None,
        };
        let mut args = std::env::args_os().skip(1);
        while let Some(arg) = args.next() {
            let flag = arg.to_str().ok_or("Expected a UTF-8 option name")?;
            if matches!(flag, "-h" | "--help") {
                println!("{HELP}");
                return Ok(None);
            }
            let value = args
                .next()
                .filter(|value| !value.to_string_lossy().starts_with("--"))
                .ok_or_else(|| format!("{flag} requires a value"))?;
            let text = || {
                value
                    .to_str()
                    .ok_or_else(|| format!("{flag} requires a UTF-8 value"))
            };
            match flag {
                "--skeleton" => options.skeleton = Some(value.into()),
                "--atlas" => options.atlas = Some(value.into()),
                "--screenshot" => options.screenshot = Some(value.into()),
                "--anim" => options.animation = Some(text()?.into()),
                "--anim2" => options.animation2 = Some(text()?.into()),
                "--skin" => options.skin = Some(text()?.into()),
                "--time" => {
                    options.time = text()?
                        .parse()
                        .map_err(|_| "--time requires non-negative finite seconds")?;
                    if !options.time.is_finite()
                        || options.time.is_sign_negative()
                        || options.time * 60.0 >= u64::MAX as f64
                    {
                        return Err(
                            "--time requires non-negative finite seconds within the tick range"
                                .into(),
                        );
                    }
                }
                "--physics" => {
                    options.physics = match text()? {
                        "none" => Physics::None,
                        "reset" => Physics::Reset,
                        "update" => Physics::Update,
                        "pose" => Physics::Pose,
                        _ => return Err("--physics requires none, reset, update, or pose".into()),
                    }
                }
                "--width" => options.width = parse_size(flag, text()?)?,
                "--height" => options.height = parse_size(flag, text()?)?,
                _ => {
                    return Err(format!(
                        "Unknown option {flag:?}. Run with --help for usage."
                    ));
                }
            }
        }
        Ok(Some(options))
    }

    fn asset_paths(&self) -> Result<Option<(PathBuf, PathBuf)>, String> {
        match (&self.skeleton, &self.atlas) {
            (Some(skeleton), Some(atlas)) => Ok(Some((skeleton.clone(), atlas.clone()))),
            (None, None) => {
                if let Some(root) = std::env::var_os("SPINE2D_UPSTREAM_EXAMPLES_DIR")
                    .filter(|root| !root.is_empty())
                {
                    let dir = PathBuf::from(root).join("spineboy/export");
                    return Ok(Some((
                        dir.join("spineboy-pro.json"),
                        dir.join("spineboy.atlas"),
                    )));
                }
                let message = "Set SPINE2D_UPSTREAM_EXAMPLES_DIR or supply --skeleton and --atlas.";
                if self.screenshot.is_some()
                    || self.animation.is_some()
                    || self.animation2.is_some()
                    || self.skin.is_some()
                {
                    return Err(message.into());
                }
                eprintln!("Skipping upstream viewer. {message}");
                Ok(None)
            }
            _ => Err("Pass --skeleton and --atlas together".into()),
        }
    }
}

fn parse_size(flag: &str, value: &str) -> Result<u32, String> {
    value
        .parse()
        .ok()
        .filter(|&size| size != 0)
        .ok_or_else(|| format!("{flag} requires a positive pixel count"))
}

fn load_scene(skeleton: &Path, atlas: &Path, options: &Options) -> Result<common::Scene, String> {
    let limits = LoadLimits::default();
    let skeleton_bytes =
        std::fs::read(skeleton).map_err(|e| format!("Read skeleton {skeleton:?}: {e}"))?;
    let data = match skeleton.extension().and_then(|ext| ext.to_str()) {
        Some(ext) if ext.eq_ignore_ascii_case("json") => {
            let json = std::str::from_utf8(&skeleton_bytes)
                .map_err(|e| format!("Decode JSON skeleton {skeleton:?}: {e}"))?;
            SkeletonData::from_json_str_with_limits(json, 1.0, limits)
        }
        Some(ext) if ext.eq_ignore_ascii_case("skel") => {
            SkeletonData::from_skel_bytes_with_limits(&skeleton_bytes, 1.0, limits)
        }
        _ => {
            return Err(format!(
                "Expected a .json or .skel skeleton, got {skeleton:?}"
            ));
        }
    }
    .map_err(|e| format!("Parse skeleton {skeleton:?}: {e}"))?;
    let atlas_text =
        std::fs::read_to_string(atlas).map_err(|e| format!("Read atlas {atlas:?}: {e}"))?;
    let parsed = Atlas::parse_with_limits(&atlas_text, &limits)
        .map_err(|e| format!("Parse atlas {atlas:?}: {e}"))?;
    let dir = atlas.parent().unwrap_or_else(|| Path::new(""));
    let images = parsed
        .pages()
        .iter()
        .map(|page| {
            let path = dir.join(&page.texture_path);
            image::open(&path)
                .map(image::DynamicImage::into_rgba8)
                .map_err(|e| format!("Load atlas page {path:?}: {e}"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    common::Scene::new(
        data,
        parsed,
        images,
        common::Playback {
            animation: options.animation.as_deref(),
            animation2: options.animation2.as_deref(),
            skin: options.skin.as_deref(),
            physics: options.physics,
        },
    )
    .map_err(|e| format!("Set up skeleton {skeleton:?}: {e}"))
}

async fn screenshot(
    scene: &mut common::Scene,
    options: &Options,
    skeleton_path: &Path,
    atlas_path: &Path,
    output: &Path,
) -> Result<(), String> {
    const TICKS_PER_SECOND: f64 = 60.0;
    let ticks = (options.time * TICKS_PER_SECOND).floor();
    for _ in 0..ticks as u64 {
        scene.advance((1.0 / TICKS_PER_SECOND) as f32);
    }
    let remainder = options.time - ticks / TICKS_PER_SECOND;
    if remainder > 0.0 {
        scene.advance(remainder as f32);
    }

    let bounds = scene
        .bounds()
        .ok_or("The selected pose has no renderable bounds")?;
    scene.build_draw_list();
    let instance =
        wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
    let adapter = instance
        .request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            ..Default::default()
        })
        .await
        .map_err(|e| format!("Request offscreen GPU adapter: {e}"))?;
    let info = adapter.get_info();
    let (device, queue) = adapter
        .request_device(&wgpu::DeviceDescriptor {
            required_limits: wgpu::Limits::default().using_resolution(adapter.limits()),
            ..Default::default()
        })
        .await
        .map_err(|e| format!("Request offscreen GPU device: {e}"))?;
    let extent = wgpu::Extent3d {
        width: options.width,
        height: options.height,
        depth_or_array_layers: 1,
    };
    let max_size = device.limits().max_texture_dimension_2d;
    if extent.width > max_size || extent.height > max_size {
        return Err(format!(
            "Screenshot size {} by {} exceeds the device limit of {max_size}",
            extent.width, extent.height
        ));
    }
    let readback = readback::Readback::new(&device, extent, 4)?;
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("Spine screenshot"),
        size: extent,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let mut renderer = SpineRenderer::new(&device, format);
    let textures = scene.textures(&device, &queue, &renderer)?;
    renderer.update_globals_matrix(
        &queue,
        common::fit_matrix(bounds, extent.width, extent.height),
    );
    renderer.begin_frame();
    let prepared = renderer.prepare(&device, &queue, &scene.draw_list);
    let mut encoder = device.create_command_encoder(&Default::default());
    common::draw_frame(
        &mut encoder,
        &target.create_view(&Default::default()),
        &renderer,
        &prepared,
        &textures,
        format,
    );
    readback.copy_from(&mut encoder, &target);
    let submission = queue.submit([encoder.finish()]);
    let pixels = readback.read(&device, submission)?;
    image::save_buffer_with_format(
        output,
        &pixels,
        extent.width,
        extent.height,
        image::ColorType::Rgba8,
        image::ImageFormat::Png,
    )
    .map_err(|e| format!("Write screenshot {output:?}: {e}"))?;
    println!(
        "spine2d_screenshot asset={skeleton_path:?} atlas={atlas_path:?} animation={:?} animation2={:?} time={} backend={:?} adapter={:?} physics={} draws={} vertices={} output_path={output:?}",
        scene.animation(),
        options.animation2,
        options.time,
        info.backend,
        info.name,
        common::physics_name(options.physics),
        scene.draw_list.draws.len(),
        scene.draw_list.vertices.len(),
    );
    Ok(())
}

fn run() -> Result<(), String> {
    let Some(options) = Options::parse()? else {
        return Ok(());
    };
    let Some((skeleton, atlas)) = options.asset_paths()? else {
        return Ok(());
    };
    let mut scene = load_scene(&skeleton, &atlas, &options)?;
    if let Some(path) = &options.screenshot {
        return pollster::block_on(screenshot(&mut scene, &options, &skeleton, &atlas, path));
    }
    common::run_window(scene, options.width, options.height)
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
