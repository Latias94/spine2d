//! Runs a Spine export in a window or renders a deterministic offscreen screenshot.
//!
//! With no asset flags, the viewer searches for `spineboy/export` and falls back to the
//! bundled web demo. Pass `--help` for playback and screenshot options.

mod common;
#[path = "common/readback.rs"]
mod readback;

use std::fs::{self, File};
use std::io::{Cursor, ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use image::{ImageDecoder, RgbaImage};
use spine2d::{Atlas, LoadLimits, Physics, SkeletonData};
use spine2d_wgpu::{SpineRenderer, SpineTextureProvider, wgpu};

const HELP: &str = "Usage: spine_runtimes [--skeleton <file.json|file.skel> --atlas <file.atlas>]
    [--anim <name>] [--anim2 <name>] [--skin <name>] [--time <seconds>]
    [--physics <none|reset|update|pose>] [--width <pixels>] [--height <pixels>]
    [--screenshot <out.png>]

Asset search order: SPINE2D_UPSTREAM_EXAMPLES_DIR, repo-ref/spine-runtimes/examples,
                    assets/spine-runtimes/examples, then the bundled demo.
Defaults: time 0, physics update, width and height 1024.
Without --screenshot, opens a viewer window.";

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

    fn asset_paths(&self) -> Result<(PathBuf, PathBuf), String> {
        match (&self.skeleton, &self.atlas) {
            (Some(skeleton), Some(atlas)) => Ok((skeleton.clone(), atlas.clone())),
            (None, None) => Ok(default_asset_paths()),
            _ => Err("Pass --skeleton and --atlas together".into()),
        }
    }
}

fn default_asset_paths() -> (PathBuf, PathBuf) {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let workspace = manifest.join("..");
    let roots = std::env::var_os("SPINE2D_UPSTREAM_EXAMPLES_DIR")
        .filter(|root| !root.is_empty())
        .map(PathBuf::from)
        .into_iter()
        .chain([
            workspace.join("repo-ref/spine-runtimes/examples"),
            manifest.join("repo-ref/spine-runtimes/examples"),
            workspace.join("assets/spine-runtimes/examples"),
        ]);
    let limits = LoadLimits::default();
    for root in roots {
        let export = root.join("spineboy/export");
        let skeleton = export.join("spineboy-pro.json");
        let atlas = export.join("spineboy.atlas");
        if skeleton.is_file()
            && read_atlas(&atlas, &limits).is_ok_and(|atlas| {
                !atlas.pages().is_empty()
                    && atlas
                        .pages()
                        .iter()
                        .all(|page| export.join(&page.texture_path).is_file())
            })
        {
            return (skeleton, atlas);
        }
    }
    let demo = workspace.join("spine2d-web/assets");
    (demo.join("demo.json"), demo.join("demo.atlas"))
}

fn parse_size(flag: &str, value: &str) -> Result<u32, String> {
    value
        .parse()
        .ok()
        .filter(|&size| size != 0)
        .ok_or_else(|| format!("{flag} requires a positive pixel count"))
}

fn read_asset(path: &Path, limit: usize) -> Result<Vec<u8>, String> {
    let read_error = |error| format!("Read asset {path:?}: {error}");
    let file = File::open(path).map_err(read_error)?;
    let metadata = file.metadata().map_err(read_error)?;
    if !metadata.is_file() {
        return Err(format!("Asset {path:?} is not a regular file"));
    }
    let too_large = || format!("Asset {path:?} exceeds the input limit of {limit} bytes");
    if metadata.len() > limit as u64 {
        return Err(too_large());
    }
    let mut bytes = Vec::new();
    file.take((limit as u64).saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(read_error)?;
    if bytes.len() > limit {
        return Err(too_large());
    }
    Ok(bytes)
}

fn read_atlas(path: &Path, limits: &LoadLimits) -> Result<Atlas, String> {
    let text = String::from_utf8(read_asset(path, limits.max_input_bytes)?)
        .map_err(|e| format!("Decode atlas {path:?}: {e}"))?;
    Atlas::parse_with_limits(&text, limits).map_err(|e| format!("Parse atlas {path:?}: {e}"))
}

fn decode_page(bytes: &[u8], remaining: usize) -> Result<RgbaImage, String> {
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(remaining as u64);
    let mut decoder =
        image::codecs::png::PngDecoder::with_limits(Cursor::new(bytes), limits.clone())
            .map_err(|e| e.to_string())?;
    let (width, height) = decoder.dimensions();
    if u64::from(width) * u64::from(height) > (remaining / 4) as u64 {
        return Err(format!(
            "PNG dimensions {width} by {height} exceed the remaining decoded RGBA budget of {remaining} bytes"
        ));
    }
    limits
        .reserve(decoder.total_bytes())
        .map_err(|e| e.to_string())?;
    decoder.set_limits(limits).map_err(|e| e.to_string())?;
    Ok(image::DynamicImage::from_decoder(decoder)
        .map_err(|e| e.to_string())?
        .into_rgba8())
}

fn guard_screenshot_path<'a>(
    output: &Path,
    inputs: impl IntoIterator<Item = &'a Path>,
) -> Result<(), String> {
    let resolve_error = |path: &Path, error| format!("Resolve path {path:?}: {error}");
    let canonical_output = match fs::canonicalize(output) {
        Ok(path) => path,
        Err(error) if error.kind() == ErrorKind::NotFound => {
            let parent = output
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty())
                .unwrap_or_else(|| Path::new("."));
            let name = output
                .file_name()
                .ok_or("Screenshot path requires a file name")?;
            fs::canonicalize(parent)
                .map_err(|error| resolve_error(parent, error))?
                .join(name)
        }
        Err(error) => return Err(resolve_error(output, error)),
    };
    for input in inputs {
        if canonical_output
            == fs::canonicalize(input).map_err(|error| resolve_error(input, error))?
        {
            return Err(format!(
                "Screenshot {output:?} would overwrite input asset {input:?}"
            ));
        }
    }
    Ok(())
}

fn load_scene(skeleton: &Path, atlas: &Path, options: &Options) -> Result<common::Scene, String> {
    let limits = LoadLimits::default();
    let skeleton_bytes = read_asset(skeleton, limits.max_input_bytes)?;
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
    let parsed = read_atlas(atlas, &limits)?;
    let dir = atlas.parent().unwrap_or_else(|| Path::new(""));
    let page_paths: Vec<_> = parsed
        .pages()
        .iter()
        .map(|page| dir.join(&page.texture_path))
        .collect();
    if let Some(output) = &options.screenshot {
        guard_screenshot_path(
            output,
            [skeleton, atlas]
                .into_iter()
                .chain(page_paths.iter().map(PathBuf::as_path)),
        )?;
    }
    let mut remaining = limits.max_decoded_bytes;
    let mut images = Vec::with_capacity(page_paths.len());
    for path in page_paths {
        let bytes = read_asset(&path, limits.max_input_bytes)?;
        let image = decode_page(&bytes, remaining)
            .map_err(|e| format!("Decode atlas page {path:?}: {e}"))?;
        remaining -= image.as_raw().len();
        images.push(image);
    }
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
    let bounds = if scene.draw_list.draws.is_empty() {
        None
    } else {
        if let Some(draw) = scene
            .draw_list
            .draws
            .iter()
            .find(|draw| textures.bind_group_for(draw).is_none())
        {
            return Err(format!(
                "Atlas texture {:?} is missing or unbound for the selected pose",
                draw.texture_path
            ));
        }
        let bounds = scene
            .bounds()
            .ok_or("The selected pose has draws but no renderable bounds")?;
        renderer.update_globals_matrix(
            &queue,
            common::fit_matrix(bounds, extent.width, extent.height),
        );
        Some(bounds)
    };
    let camera = if bounds.is_some() {
        "fit-90pct"
    } else {
        "empty-pose"
    };
    renderer.begin_frame();
    let prepared = renderer
        .prepare(&device, &queue, &scene.draw_list)
        .map_err(|e| e.to_string())?;
    let mut encoder = device.create_command_encoder(&Default::default());
    let submitted_draws = common::draw_frame(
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
        "spine2d_screenshot asset={skeleton_path:?} atlas={atlas_path:?} animation={:?} animation2={:?} time={} backend={:?} adapter={:?} physics={} camera={camera} bounds={bounds:?} format={format:?} blend_space=encoded-srgb draws={submitted_draws} cpu_draws={} vertices={} output_path={output:?}",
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
    let (skeleton, atlas) = options.asset_paths()?;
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
