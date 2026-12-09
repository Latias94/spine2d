//! Drive a spring rig with queued animation and skeleton commands and persistent controls.
//!
//! Run with `cargo run --locked -p spine2d-bevy --example runtime_controls`.
//! Press 1 to spin, 2 to mix out, 3 to cycle physics modes, and 4 to restore the setup pose.
//! F flips the rendered mesh, Y changes the solver's Y axis, and M toggles the host orbit.
//! Toggle the orbit in `Update` physics mode to see the spring inherit host motion.

#[path = "support/app.rs"]
mod app;
#[path = "support/hud.rs"]
mod hud;

use bevy::prelude::*;
use spine2d::{MixInterpolation, Physics, SkeletonData};
use spine2d_bevy::{
    Spine, SpineAnimationCommand, SpineAnimationStateConfig, SpineFlipY, SpinePhysicsMovement,
    SpineRuntimeState, SpineSkeletonAsset, SpineSkeletonCommand, SpineSkeletonControl,
    SpineSystemSet, SpineTrackEntrySettings,
};

// Simple regions reuse the bundled demo atlas so the physics demo is self-contained.
const SPRING_RIG: &str = r#"{
    "skeleton": {"spine": "4.3.00"},
    "bones": [
        {"name": "root"},
        {"name": "arm", "parent": "root", "length": 104, "rotation": -90}
    ],
    "slots": [
        {"name": "arm", "bone": "arm", "attachment": "arm", "color": "9fb9d6ff"},
        {"name": "weight", "bone": "arm", "attachment": "weight", "color": "ffbd70ff"},
        {"name": "anchor", "bone": "root", "attachment": "anchor", "color": "80dfd3ff"}
    ],
    "skins": {"default": {
        "arm": {"arm": {"path": "mesh0", "x": 52, "width": 104, "height": 14}},
        "weight": {"weight": {"path": "mesh0", "x": 104, "width": 46, "height": 46}},
        "anchor": {"anchor": {"path": "mesh0", "width": 38, "height": 38}}
    }},
    "constraints": [{
        "type": "physics", "name": "spring", "bone": "arm", "x": 1, "y": 1,
        "rotate": 1, "inertia": 0.75, "strength": 50, "damping": 0.83, "limit": 120,
        "gravity": 0, "wind": 0
    }],
    "animations": {"spin": {"bones": {"arm": {"rotate": [
        {"time": 0, "value": 0}, {"time": 0.5, "value": 120},
        {"time": 1, "value": 240}, {"time": 1.5, "value": 360}
    ]}}}}
}"#;

const HOST_ORIGIN: Vec2 = Vec2::new(90.0, 0.0);

#[derive(Resource, Default)]
struct Orbit {
    active: bool,
    phase: f32,
}

fn main() {
    app::create(app::DEMO_ROOT, "Spine · Runtime controls", (860, 620))
        .init_resource::<Orbit>()
        .add_systems(Startup, setup)
        .add_systems(
            Update,
            (
                (handle_input, move_host)
                    .chain()
                    .in_set(SpineSystemSet::Config),
                update_hud.after(SpineSystemSet::Render),
            ),
        )
        .run();
}

fn setup(
    mut commands: Commands,
    assets: Res<AssetServer>,
    mut skeletons: ResMut<Assets<SpineSkeletonAsset>>,
) {
    commands.spawn(Camera2d);
    let rig = SkeletonData::from_json_str(SPRING_RIG).expect("valid built-in spring rig");
    commands.spawn((
        Spine::new(
            skeletons.add(SpineSkeletonAsset::new(rig)),
            assets.load("demo.atlas"),
        ),
        SpineAnimationStateConfig::new().with_default_mix(0.24),
        SpineSkeletonControl::new().with_physics(Physics::Update),
        SpineFlipY::default(),
        SpinePhysicsMovement {
            position_inheritance: Vec2::splat(0.9),
            rotation_inheritance: 0.8,
        },
        Transform::from_translation(HOST_ORIGIN.extend(0.0)).with_scale(Vec3::splat(1.3)),
    ));
    hud::spawn(
        &mut commands,
        "Runtime controls",
        "Loading spring rig...",
        "1  Spin    2  Mix out    3  Cycle physics    4  Setup pose\nF  Render flip    Y  Solver Y axis    M  Orbit",
    );
}

fn handle_input(
    keyboard: Res<ButtonInput<KeyCode>>,
    mut animations: MessageWriter<SpineAnimationCommand>,
    mut skeletons: MessageWriter<SpineSkeletonCommand>,
    mut orbit: ResMut<Orbit>,
    spine: Single<(Entity, &mut SpineSkeletonControl, &mut SpineFlipY)>,
) {
    let (entity, mut control, mut flip) = spine.into_inner();
    if keyboard.just_pressed(KeyCode::Digit1) {
        animations.write(
            SpineAnimationCommand::set_animation(entity, 0, "spin", true).with_entry_settings(
                SpineTrackEntrySettings::new()
                    .with_mix_duration(0.24)
                    .with_mix_interpolation(MixInterpolation::Smooth),
            ),
        );
    }
    if keyboard.just_pressed(KeyCode::Digit2) {
        animations.write(SpineAnimationCommand::set_empty_animation(entity, 0, 0.4));
    }
    if keyboard.just_pressed(KeyCode::Digit3) {
        let next = match control.physics() {
            Physics::Update => Physics::Pose,
            Physics::Pose => Physics::None,
            Physics::None => Physics::Reset,
            Physics::Reset => Physics::Update,
        };
        control.set_physics(next);
    }
    if keyboard.just_pressed(KeyCode::Digit4) {
        skeletons.write(SpineSkeletonCommand::setup_pose(entity));
        animations.write(SpineAnimationCommand::clear_tracks(entity));
    }
    if keyboard.just_pressed(KeyCode::KeyF) {
        *flip = SpineFlipY::new(!flip.flip_y());
    }
    if keyboard.just_pressed(KeyCode::KeyY) {
        let y_down = !control.y_down();
        control.set_y_down(y_down);
    }
    if keyboard.just_pressed(KeyCode::KeyM) {
        orbit.active = !orbit.active;
    }
}

fn move_host(
    time: Res<Time>,
    mut orbit: ResMut<Orbit>,
    mut host: Single<&mut Transform, With<Spine>>,
) {
    if !orbit.active {
        return;
    }
    orbit.phase = (orbit.phase + time.delta_secs() * 2.2) % std::f32::consts::TAU;
    let (sin, cos) = orbit.phase.sin_cos();
    let position = HOST_ORIGIN + Vec2::new(146.0 * sin, 42.0 * (1.0 - cos));
    host.translation = position.extend(0.0);
    host.rotation = Quat::from_rotation_z(0.42 * sin);
}

fn update_hud(
    spine: Single<(&SpineRuntimeState, &SpineSkeletonControl, &SpineFlipY)>,
    orbit: Res<Orbit>,
    mut status: Single<&mut Text, With<hud::Status>>,
) {
    let (state, control, flip) = *spine;
    let pose = match state.tracks().first() {
        Some(track) if track.animation_name() == "<empty>" => "Mixing out",
        Some(track) => track.animation_name(),
        None => "Setup pose",
    };
    let flip = if flip.flip_y() { "on" } else { "off" };
    let axis = if control.y_down() { "down" } else { "up" };
    let motion = if orbit.active { "on" } else { "off" };
    status.set_if_neq(Text::new(format!(
        "{pose}  |  Physics {:?}  |  Orbit {motion}\nRender flip {flip}  |  Solver Y {axis}",
        state.physics(),
    )));
}
