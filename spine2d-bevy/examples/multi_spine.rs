//! Step independent Spine runtimes in parallel while they share one skeleton asset.
//!
//! Run with `cargo run --locked -p spine2d-bevy --example multi_spine`.
//! Space pauses or resumes every instance in place. Up or + adds an instance, and Down or −
//! removes the most recently added one. Each instance has its own playback rate and scale.

#[path = "support/app.rs"]
mod app;
#[path = "support/hud.rs"]
mod hud;

use bevy::prelude::*;
use spine2d_bevy::{Spine, SpineAnimation, SpineReady, SpineSystemSet};

const COLUMNS: usize = 4;
const MAX_INSTANCES: usize = COLUMNS * 3;

#[derive(Component)]
struct PlaybackRate(f32);

#[derive(Resource)]
struct Instances {
    template: Spine,
    entities: Vec<Entity>,
    paused: bool,
}

impl Instances {
    fn spawn(&mut self, commands: &mut Commands) {
        let index = self.entities.len();
        if index == MAX_INSTANCES {
            return;
        }
        let column = (index % COLUMNS) as f32;
        let row = (index / COLUMNS) as f32;
        let speed = 0.55 + 0.16 * index as f32;
        let scale = 0.28 + 0.04 * (index % 4) as f32;
        let entity = commands
            .spawn((
                // Cloned handles resolve to the same Arc<SkeletonData> for every runtime.
                self.template.clone(),
                SpineAnimation::new("spin").with_time_scale(if self.paused { 0.0 } else { speed }),
                Transform::from_xyz((column - 1.5) * 210.0, 140.0 - row * 174.0, 0.0)
                    .with_scale(Vec3::splat(scale)),
                PlaybackRate(speed),
            ))
            .id();
        self.entities.push(entity);
    }
}

fn main() {
    app::create(app::DEMO_ROOT, "Spine · Parallel playback", (1000, 680))
        .add_systems(Startup, setup)
        .add_systems(
            Update,
            (
                handle_input.before(SpineSystemSet::Spawn),
                update_hud.after(SpineSystemSet::Render),
            ),
        )
        .run();
}

fn setup(mut commands: Commands, assets: Res<AssetServer>) {
    commands.spawn(Camera2d);
    let mut instances = Instances {
        template: Spine::new(assets.load("demo.json"), assets.load("demo.atlas")),
        entities: Vec::new(),
        paused: false,
    };
    for _ in 0..8 {
        instances.spawn(&mut commands);
    }
    commands.insert_resource(instances);
    hud::spawn(
        &mut commands,
        "Parallel playback",
        "Loading shared skeleton and atlas...",
        "Space  Pause / resume all    Up / +  Add    Down / -  Remove",
    );
}

fn handle_input(
    keyboard: Res<ButtonInput<KeyCode>>,
    mut instances: ResMut<Instances>,
    mut commands: Commands,
    mut animations: Query<(&PlaybackRate, &mut SpineAnimation)>,
) {
    if keyboard.just_pressed(KeyCode::Space) {
        instances.paused = !instances.paused;
        for (rate, mut animation) in &mut animations {
            animation.set_time_scale(if instances.paused { 0.0 } else { rate.0 });
        }
    }

    if keyboard.any_just_pressed([KeyCode::ArrowUp, KeyCode::Equal, KeyCode::NumpadAdd]) {
        instances.spawn(&mut commands);
    } else if keyboard.any_just_pressed([
        KeyCode::ArrowDown,
        KeyCode::Minus,
        KeyCode::NumpadSubtract,
    ]) && let Some(entity) = instances.entities.pop()
    {
        commands.entity(entity).despawn();
    }
}

fn update_hud(
    instances: Res<Instances>,
    ready: Query<(), (With<PlaybackRate>, With<SpineReady>)>,
    mut status: Single<&mut Text, With<hud::Status>>,
) {
    let playback = if instances.paused {
        "Paused"
    } else {
        "Playing"
    };
    let count = instances.entities.len();
    status.set_if_neq(Text::new(format!(
        "{count}/{MAX_INSTANCES} instances  |  {} ready  |  {playback}\nOne shared skeleton, independent playback",
        ready.iter().len(),
    )));
}
