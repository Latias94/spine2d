use bevy::{
    app::PluginsState,
    camera::RenderTarget,
    core_pipeline::core_2d::Transparent2d,
    prelude::*,
    render::{
        RenderApp, RenderPlugin,
        pipelined_rendering::PipelinedRenderingPlugin,
        render_phase::ViewSortedRenderPhases,
        render_resource::{CachedPipelineState, PipelineCache, TextureFormat, TextureUsages},
        renderer::RenderDevice,
        view::screenshot::{Screenshot, ScreenshotCaptured},
    },
    time::TimeUpdateStrategy,
    window::{ExitCondition, WindowPlugin},
    winit::WinitPlugin,
};
use std::{
    thread,
    time::{Duration, Instant},
};

pub(super) const TIMEOUT: Duration = Duration::from_secs(60);

pub(super) fn plugins() -> bevy::app::PluginGroupBuilder {
    DefaultPlugins
        .set(WindowPlugin {
            primary_window: None,
            exit_condition: ExitCondition::DontExit,
            ..default()
        })
        .set(RenderPlugin {
            synchronous_pipeline_compilation: true,
            ..default()
        })
        .disable::<WinitPlugin>()
        .disable::<PipelinedRenderingPlugin>()
        .disable::<bevy::audio::AudioPlugin>()
        .disable::<bevy::gilrs::GilrsPlugin>()
}

pub(super) fn finish(app: &mut App) -> Result<(), String> {
    let deadline = Instant::now() + TIMEOUT;
    while app.plugins_state() == PluginsState::Adding {
        if Instant::now() >= deadline {
            return Err("timed out initializing Bevy".into());
        }
        bevy::tasks::tick_global_task_pools_on_main_thread();
        thread::sleep(Duration::from_millis(1));
    }
    app.finish();
    app.cleanup();
    if !app.world().contains_resource::<RenderDevice>() {
        return Err("Bevy has no render device".into());
    }
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
    Ok(())
}

pub(super) fn render_target(
    app: &mut App,
    width: u32,
    height: u32,
) -> Result<Handle<Image>, String> {
    let max_size = app
        .world()
        .resource::<RenderDevice>()
        .limits()
        .max_texture_dimension_2d;
    if width == 0 || height == 0 || width > max_size || height > max_size {
        return Err(format!(
            "invalid screenshot size {width}x{height}; device limit is {max_size}"
        ));
    }
    let mut image = Image::new_target_texture(width, height, TextureFormat::Rgba8UnormSrgb, None);
    image.texture_descriptor.usage |= TextureUsages::COPY_SRC;
    Ok(app.world_mut().resource_mut::<Assets<Image>>().add(image))
}

pub(super) fn camera_target(image: &Handle<Image>) -> RenderTarget {
    RenderTarget::Image(image.clone().into())
}

/// Wait for the actual draw items and their pipelines before requesting a GPU screenshot.
/// This avoids capturing a clear frame while textures or WESL pipelines are still preparing.
pub(super) fn wait_for_draws(app: &mut App, draw_count: usize) -> Result<(), String> {
    let deadline = Instant::now() + TIMEOUT;
    loop {
        app.update();
        let render = app.sub_app(RenderApp).world();
        let cache = render.resource::<PipelineCache>();
        let phases = render.resource::<ViewSortedRenderPhases<Transparent2d>>();
        for phase in phases.values() {
            let mut ready = 0;
            for item in phase.items.values() {
                match cache.get_render_pipeline_state(item.pipeline) {
                    CachedPipelineState::Ok(_) => ready += 1,
                    CachedPipelineState::Err(error) => {
                        return Err(format!("render pipeline: {error}"));
                    }
                    _ => continue,
                }
            }
            if ready == draw_count && phase.items.len() == draw_count {
                return Ok(());
            }
        }
        if let Some(error) = cache
            .pipelines()
            .find_map(|pipeline| match &pipeline.state {
                CachedPipelineState::Err(error) => Some(error),
                _ => None,
            })
        {
            return Err(format!("render pipeline: {error}"));
        }
        if Instant::now() >= deadline {
            return Err(format!(
                "timed out waiting for {draw_count} Spine draw items"
            ));
        }
        thread::sleep(Duration::from_millis(1));
    }
}

#[derive(Resource, Default)]
struct CapturedFrame(Option<Image>);

pub(super) fn screenshot(app: &mut App, target: Handle<Image>) -> Result<Image, String> {
    app.insert_resource(CapturedFrame::default());
    app.world_mut().spawn(Screenshot::image(target)).observe(
        |event: On<ScreenshotCaptured>, mut frame: ResMut<CapturedFrame>| {
            frame.0 = Some(event.image.clone());
        },
    );
    let deadline = Instant::now() + TIMEOUT;
    loop {
        app.update();
        if let Some(image) = app.world_mut().resource_mut::<CapturedFrame>().0.take() {
            return Ok(image);
        }
        if Instant::now() >= deadline {
            return Err("timed out waiting for GPU screenshot readback".into());
        }
        thread::sleep(Duration::from_millis(1));
    }
}
