use bevy::{camera::Projection, prelude::*, window::PrimaryWindow};
use bevy_egui::{EguiPlugin, egui};
use spine2d_bevy::{SpineBounds, SpineRuntimeState, SpineSystemSet};

use super::{app, assets};

#[derive(Resource)]
struct Model(assets::Example);

pub(super) fn launch(title: &str) -> App {
    let (root, model) = assets::catalogs()
        .find_map(|catalog| {
            let model = catalog
                .examples
                .into_iter()
                .find(|example| example.name == "spineboy" || example.name == assets::DEMO_NAME)?;
            Some((catalog.root, model))
        })
        .expect("asset discovery includes the bundled demo");

    let mut app = app::create(root.to_string_lossy(), title, (1060, 700));
    app.add_plugins(EguiPlugin::default())
        .insert_resource(Model(model))
        .add_systems(Startup, setup)
        .add_systems(Update, frame_preview.after(SpineSystemSet::Update));
    app
}

fn setup(mut commands: Commands, server: Res<AssetServer>, model: Res<Model>) {
    commands.spawn(Camera2d);
    commands.spawn(model.0.load(&server));
}

fn frame_preview(
    camera: Single<(&mut Transform, &mut Projection), With<Camera2d>>,
    bounds: Single<&SpineBounds>,
    window: Single<&Window, With<PrimaryWindow>>,
    mut first_pose: Local<Option<SpineBounds>>,
    mut last_viewport: Local<Vec2>,
) {
    let viewport = Vec2::new(window.width(), window.height());
    if viewport == *last_viewport
        || viewport.min_element() <= 0.0
        || bounds.size().min_element() <= 0.0
    {
        return;
    }

    // Keep the framing stable through a transition so pose and root motion stay visible.
    let framed = first_pose.get_or_insert(**bounds);
    let panel_width = 360.0_f32.min(viewport.x * 0.45);
    let preview = viewport - Vec2::new(panel_width, 0.0);
    let scale = ((framed.size() / preview).max_element() * 1.65).max(0.1);
    let center = framed.center() - Vec2::new(panel_width * scale * 0.5, 0.0);
    let (mut transform, mut projection) = camera.into_inner();
    transform.translation.x = center.x;
    transform.translation.y = center.y;
    if let Projection::Orthographic(orthographic) = &mut *projection {
        orthographic.scale = scale;
    }
    *last_viewport = viewport;
}

pub(super) fn playback_readout(ui: &mut egui::Ui, runtime: Option<&SpineRuntimeState>) {
    let Some(state) = runtime else {
        ui.label("Loading atlas and page images…");
        return;
    };
    let Some(track) = state.tracks().first() else {
        ui.label("Setup pose");
        return;
    };
    ui.label(format!(
        "{} · {:.2} s",
        track.animation_name(),
        track.track_time()
    ));
    let fraction = if track.mix_duration() > 0.0 {
        (track.mix_time() / track.mix_duration()).min(1.0)
    } else {
        1.0
    };
    ui.add(egui::ProgressBar::new(fraction).text(format!(
        "Mix {:.2} s · Alpha {:.2}",
        track.mix_duration(),
        track.alpha(),
    )));
}
