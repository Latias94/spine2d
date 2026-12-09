//! Load the bundled skeleton, play a loop, and count the mixer's animation messages.
//!
//! Run with `cargo run --locked -p spine2d-bevy --example basic`.
//! Press Space to ease playback into or out of a pause, or R to restart with a short crossfade.

#[path = "support/app.rs"]
mod app;
#[path = "support/hud.rs"]
mod hud;

use bevy::prelude::*;
use spine2d::MixInterpolation;
use spine2d_bevy::{
    Spine, SpineAnimation, SpineAnimationCommand, SpineAnimationEvent, SpineLifecycleEvent,
    SpineReady, SpineSystemSet, SpineTrackEntrySettings,
};

const ANIMATION: &str = "spin";
const TRANSITION_SECONDS: f32 = 0.2;

#[derive(Resource)]
struct Playback {
    paused: bool,
    rate_progress: f32,
}

impl Default for Playback {
    fn default() -> Self {
        Self {
            paused: false,
            rate_progress: 1.0,
        }
    }
}

fn main() {
    app::create(app::DEMO_ROOT, "Spine · Basic playback", (800, 600))
        .init_resource::<Playback>()
        .add_systems(Startup, setup)
        .add_systems(
            Update,
            (
                handle_input.in_set(SpineSystemSet::Config),
                update_hud.after(SpineSystemSet::Render),
            ),
        )
        .run();
}

fn setup(mut commands: Commands, assets: Res<AssetServer>) {
    commands.spawn(Camera2d);
    commands.spawn((
        Spine::new(assets.load("demo.json"), assets.load("demo.atlas")),
        SpineAnimation::new(ANIMATION),
        Transform::from_xyz(0.0, -24.0, 0.0).with_scale(Vec3::splat(1.35)),
    ));
    hud::spawn(
        &mut commands,
        "Basic playback",
        "Loading skeleton and atlas...",
        "Space  Pause / resume    R  Restart",
    );
}

fn handle_input(
    keyboard: Res<ButtonInput<KeyCode>>,
    time: Res<Time>,
    mut playback: ResMut<Playback>,
    mut animation_commands: MessageWriter<SpineAnimationCommand>,
    spine: Single<(Entity, &mut SpineAnimation)>,
) {
    let (entity, mut animation) = spine.into_inner();
    if keyboard.just_pressed(KeyCode::Space) {
        playback.paused = !playback.paused;
    }

    let direction = if playback.paused { -1.0 } else { 1.0 };
    let progress = (playback.rate_progress + direction * time.delta_secs() / TRANSITION_SECONDS)
        .clamp(0.0, 1.0);
    if progress != playback.rate_progress {
        playback.rate_progress = progress;
        // Smoothstep eases the playback rate at both ends of the transition.
        animation.set_time_scale(progress * progress * (3.0 - 2.0 * progress));
    }

    if keyboard.just_pressed(KeyCode::KeyR) {
        // A paused mixer can apply the new first frame immediately with a zero-duration mix.
        let duration = if playback.paused {
            0.0
        } else {
            TRANSITION_SECONDS
        };
        animation_commands.write(
            SpineAnimationCommand::set_animation(entity, 0, ANIMATION, true).with_entry_settings(
                SpineTrackEntrySettings::new()
                    .with_mix_duration(duration)
                    .with_mix_interpolation(MixInterpolation::Smooth),
            ),
        );
    }
}

fn update_hud(
    spine: Single<(&SpineAnimation, Has<SpineReady>)>,
    mut lifecycle: MessageReader<SpineLifecycleEvent>,
    mut animation: MessageReader<SpineAnimationEvent>,
    mut event_count: Local<usize>,
    mut status: Single<&mut Text, With<hud::Status>>,
) {
    for event in lifecycle.read() {
        info!("Spine {:?}: {:?}", event.entity, event.kind);
    }
    *event_count += animation.read().count();
    let (animation, ready) = *spine;
    let state = match (ready, animation.time_scale() == 0.0) {
        (false, _) => "Loading",
        (true, true) => "Ready  |  Paused",
        (true, false) => "Ready  |  Playing",
    };
    status.set_if_neq(Text::new(format!(
        "{state}  |  {} animation events",
        *event_count
    )));
}
