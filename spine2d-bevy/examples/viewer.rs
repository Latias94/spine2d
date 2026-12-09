//! Browse Spine models, animations, and skins, or render a deterministic screenshot.
//!
//! Run with `cargo run --locked -p spine2d-bevy --example viewer` for the interactive viewer.
//! Use Left/Right to switch models, A/D to switch animations, and S to cycle skins.
//! Space pauses or resumes playback, −/+ sets the speed, R restarts, and F refits the camera.
//!
//! The viewer looks for the imported web manifest, then exports under
//! `SPINE2D_UPSTREAM_EXAMPLES_DIR` or `repo-ref/spine-runtimes/examples`, then the bundled demo.
//! Run `cargo run --locked -p spine2d-bevy --example viewer -- --help` for the capture CLI.

#[path = "support/app.rs"]
mod app;
#[path = "support/assets.rs"]
mod assets;
mod capture;
#[path = "support/hud.rs"]
mod hud;

use bevy::{
    app::AppExit,
    asset::{LoadState, RecursiveDependencyLoadState, UntypedAssetId},
    camera::Projection,
    prelude::*,
    window::PrimaryWindow,
};
use spine2d_bevy::{
    Spine, SpineAnimation, SpineAnimationCommand, SpineBounds, SpineReady, SpineSkeletonAsset,
    SpineSkeletonInfo, SpineSkin, SpineSystemSet,
};
use std::fmt::Display;

const FIT_MARGIN: f32 = 1.25;
const INTERACTIVE_FIT_MARGIN: f32 = 1.45;

#[derive(Component)]
struct ViewerSpine(usize);

#[derive(Resource)]
struct ViewerState {
    examples: Vec<assets::Example>,
    model: usize,
    animation: usize,
    skin: usize,
    playing: bool,
    speed_tenths: u8,
    fit_pending: bool,
}

impl ViewerState {
    fn example(&self) -> &assets::Example {
        &self.examples[self.model]
    }

    fn speed(&self) -> f32 {
        f32::from(self.speed_tenths) / 10.0
    }

    fn animation_name<'a>(&self, names: &'a SpineSkeletonInfo<'a>) -> Option<&'a str> {
        if self.animation == 0 {
            [
                "dance",
                "flying",
                "animation",
                "run",
                "walk",
                "idle",
                "spin",
            ]
            .into_iter()
            .find(|name| names.animations.contains(name))
            .or_else(|| names.animations.first().copied())
        } else {
            names.animations.get(self.animation - 1).copied()
        }
    }

    fn skin_name<'a>(
        &self,
        names: &'a SpineSkeletonInfo<'a>,
        asset: &'a SpineSkeletonAsset,
    ) -> Option<&'a str> {
        match self.skin {
            0 => auto_skin(&self.example().name, asset),
            1 => None,
            index => names.skins.get(index - 2).copied(),
        }
    }
}

fn main() -> AppExit {
    match run() {
        Ok(exit) => exit,
        Err(error) => {
            eprintln!("Spine viewer: {error}");
            AppExit::error()
        }
    }
}

fn run() -> Result<AppExit, String> {
    let arguments = std::env::args_os().skip(1).collect::<Vec<_>>();
    match arguments.as_slice() {
        [] => run_interactive(),
        [help] if help == "--help" || help == "-h" => {
            println!("{}", capture::USAGE);
            Ok(AppExit::Success)
        }
        _ => capture::run(capture::Options::parse(arguments)?).map(|()| AppExit::Success),
    }
}

fn run_interactive() -> Result<AppExit, String> {
    let catalog = assets::catalogs()
        .next()
        .ok_or("no Spine assets discovered")?;
    Ok(app::create(
        catalog.root.to_string_lossy(),
        "Spine · Viewer",
        (1100, 760),
    )
    .insert_resource(ViewerState {
        examples: catalog.examples,
        model: 0,
        animation: 0,
        skin: 0,
        playing: true,
        speed_tenths: 10,
        fit_pending: true,
    })
    .add_systems(Startup, setup)
    .add_systems(
        Update,
        (handle_keyboard, sync_selection)
            .chain()
            .before(SpineSystemSet::Spawn),
    )
    .add_systems(
        Update,
        (fit_camera, update_hud)
            .chain()
            .after(SpineSystemSet::Render),
    )
    .run())
}

fn setup(mut commands: Commands, assets: Res<AssetServer>, state: Res<ViewerState>) {
    commands.spawn(Camera2d);
    commands.spawn((
        state.example().load(&assets),
        ViewerSpine(state.model),
        SpineAnimation::default(),
        SpineSkin::default(),
    ));
    hud::spawn(
        &mut commands,
        "Spine viewer",
        "Loading model...",
        "Left / Right  Model    A / D  Animation    S  Next skin\nSpace  Play / pause    - / +  Speed    R  Restart    F  Refit",
    );
}

fn asset_failure(server: &AssetServer, id: UntypedAssetId, path: impl Display) -> Option<String> {
    if let LoadState::Failed(error) = server.load_state(id) {
        return Some(format!("load {path}: {error}"));
    }
    if let RecursiveDependencyLoadState::Failed(error) = server.recursive_dependency_load_state(id)
    {
        return Some(format!("load a dependency of {path}: {error}"));
    }
    None
}

fn handle_keyboard(
    keyboard: Res<ButtonInput<KeyCode>>,
    mut state: ResMut<ViewerState>,
    skeletons: Res<Assets<SpineSkeletonAsset>>,
    spine: Single<(Entity, &Spine)>,
    mut commands: MessageWriter<SpineAnimationCommand>,
) {
    if keyboard.just_pressed(KeyCode::Space) {
        state.playing = !state.playing;
    }
    if keyboard.just_pressed(KeyCode::KeyF) {
        state.fit_pending = true;
    }
    if keyboard.any_just_pressed([KeyCode::Equal, KeyCode::NumpadAdd]) {
        state.speed_tenths = (state.speed_tenths + 1).min(30);
    }
    if keyboard.any_just_pressed([KeyCode::Minus, KeyCode::NumpadSubtract]) {
        state.speed_tenths = state.speed_tenths.saturating_sub(1);
    }

    if let Some(index) = cycle(
        &keyboard,
        state.model,
        state.examples.len(),
        [KeyCode::ArrowLeft, KeyCode::KeyQ],
        [KeyCode::ArrowRight, KeyCode::KeyE],
    ) && index != state.model
    {
        state.model = index;
        state.animation = 0;
        state.skin = 0;
        state.fit_pending = true;
        return;
    }

    if !keyboard.any_just_pressed([
        KeyCode::KeyA,
        KeyCode::KeyD,
        KeyCode::KeyZ,
        KeyCode::KeyS,
        KeyCode::KeyX,
        KeyCode::KeyR,
    ]) {
        return;
    }
    let (entity, spine) = *spine;
    let Some(asset) = skeletons.get(spine.skeleton_handle()) else {
        return;
    };
    let names = asset.info();
    if let Some(index) = cycle(
        &keyboard,
        state.animation,
        names.animations.len() + 1,
        [KeyCode::KeyA, KeyCode::KeyZ],
        [KeyCode::KeyD],
    ) {
        state.animation = index;
    }
    if let Some(index) = cycle(
        &keyboard,
        state.skin,
        names.skins.len() + 2,
        [KeyCode::KeyX],
        [KeyCode::KeyS],
    ) {
        state.skin = index;
        state.fit_pending = true;
    }
    if keyboard.just_pressed(KeyCode::KeyR)
        && let Some(animation) = state.animation_name(&names)
    {
        commands.write(SpineAnimationCommand::set_animation(
            entity, 0, animation, true,
        ));
    }
}

fn cycle(
    keyboard: &ButtonInput<KeyCode>,
    index: usize,
    count: usize,
    previous: impl IntoIterator<Item = KeyCode>,
    next: impl IntoIterator<Item = KeyCode>,
) -> Option<usize> {
    if keyboard.any_just_pressed(previous) {
        Some((index + count - 1) % count)
    } else if keyboard.any_just_pressed(next) {
        Some((index + 1) % count)
    } else {
        None
    }
}

fn sync_selection(
    state: Res<ViewerState>,
    server: Res<AssetServer>,
    skeletons: Res<Assets<SpineSkeletonAsset>>,
    spine: Single<(
        &mut ViewerSpine,
        &mut Spine,
        &mut SpineAnimation,
        &mut SpineSkin,
    )>,
) {
    if !state.is_changed() && !skeletons.is_changed() {
        return;
    }
    let (mut loaded_model, mut spine, mut animation, mut skin) = spine.into_inner();
    if loaded_model.0 != state.model {
        loaded_model.0 = state.model;
        *spine = state.example().load(&server);
    }
    let Some(asset) = skeletons.get(spine.skeleton_handle()) else {
        return;
    };
    let names = asset.info();
    let speed = if state.playing { state.speed() } else { 0.0 };
    let mut selected_animation = SpineAnimation::default().with_time_scale(speed);
    selected_animation.set_name(state.animation_name(&names));
    animation.set_if_neq(selected_animation);
    let mut selected_skin = SpineSkin::default();
    selected_skin.set_name(state.skin_name(&names, asset));
    skin.set_if_neq(selected_skin);
}

fn fit_camera(
    mut state: ResMut<ViewerState>,
    camera: Single<(&mut Transform, &mut Projection), With<Camera2d>>,
    bounds: Single<&SpineBounds, With<ViewerSpine>>,
    window: Single<&Window, With<PrimaryWindow>>,
    mut fitted_viewport: Local<Vec2>,
) {
    let viewport = Vec2::new(window.width(), window.height());
    if !state.fit_pending && viewport == *fitted_viewport {
        return;
    }
    let size = bounds.size();
    if size.min_element() <= 0.0 || viewport.min_element() <= 0.0 {
        return;
    }
    let top_margin = 125.0_f32.min(viewport.y * 0.28);
    let preview = viewport - Vec2::new(0.0, top_margin);
    let scale = ((size / preview).max_element() * INTERACTIVE_FIT_MARGIN).max(0.1);
    let center = bounds.center() + Vec2::new(0.0, top_margin * scale * 0.5);
    let (mut transform, mut projection) = camera.into_inner();
    transform.translation.x = center.x;
    transform.translation.y = center.y;
    if let Projection::Orthographic(orthographic) = &mut *projection {
        orthographic.scale = scale;
    }
    *fitted_viewport = viewport;
    state.fit_pending = false;
}

fn update_hud(
    state: Res<ViewerState>,
    server: Res<AssetServer>,
    skeletons: Res<Assets<SpineSkeletonAsset>>,
    spine: Single<(&Spine, Has<SpineReady>)>,
    mut status: Single<&mut Text, With<hud::Status>>,
    mut was_ready: Local<bool>,
) {
    let (spine, ready) = *spine;
    let readiness_changed = ready != *was_ready;
    *was_ready = ready;
    if ready && !readiness_changed && !state.is_changed() && !skeletons.is_changed() {
        return;
    }
    let example = state.example();
    let model = format!(
        "{}  |  Model {}/{}",
        example.name,
        state.model + 1,
        state.examples.len()
    );
    let detail = if ready && let Some(asset) = skeletons.get(spine.skeleton_handle()) {
        let names = asset.info();
        let animation = state.animation_name(&names).unwrap_or("Setup pose");
        let skin = state.skin_name(&names, asset).unwrap_or("Default");
        let playback = if state.playing && state.speed_tenths > 0 {
            "Playing"
        } else {
            "Paused"
        };
        format!(
            "Animation  {animation}    Skin  {skin}\n{playback}  |  {:.1}x",
            state.speed()
        )
    } else {
        asset_failure(
            &server,
            spine.skeleton_handle().id().untyped(),
            example.skeleton.display(),
        )
        .or_else(|| {
            asset_failure(
                &server,
                spine.atlas_handle().id().untyped(),
                example.atlas.display(),
            )
        })
        .unwrap_or_else(|| "Loading skeleton and atlas...".to_owned())
    };
    status.set_if_neq(Text::new(format!("{model}\n{detail}")));
}

fn auto_skin<'a>(model: &str, asset: &'a SpineSkeletonAsset) -> Option<&'a str> {
    let data = asset.data();
    let recommended = match model {
        "goblins" => "goblin",
        "mix-and-match" => "full-skins/girl-blue-cape",
        "chibi-stickers" => "spineboy",
        _ => "default",
    };
    data.find_skin(recommended)
        .or_else(|| data.find_skin("default"))
        .or_else(|| {
            data.skins()
                .iter()
                .max_by_key(|skin| skin.attachments().count())
        })
        .map(|skin| skin.name())
}
