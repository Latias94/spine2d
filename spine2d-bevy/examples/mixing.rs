//! Demonstrate locomotion crossfades, a queued one-shot, and a fade to the setup pose.
//!
//! Run with `cargo run --locked -p spine2d-bevy --example mixing`.
//! Select a preset in the panel or press 1–7. Press Space to toggle autoplay.
//! Uses spineboy from the imported manifest, `SPINE2D_UPSTREAM_EXAMPLES_DIR`, or
//! `repo-ref/spine-runtimes/examples`. The bundled demo works without an upstream checkout.

#[path = "support/app.rs"]
mod app;
#[path = "support/assets.rs"]
mod assets;
#[path = "support/mixer.rs"]
mod mixer;

use std::time::Duration;

use bevy::prelude::*;
use bevy_egui::{EguiContexts, EguiPrimaryContextPass, egui};
use spine2d::MixInterpolation;
use spine2d_bevy::{
    Spine, SpineAnimation, SpineAnimationCommand, SpineAnimationStateConfig, SpineReady,
    SpineRuntimeState, SpineSkeletonAsset, SpineSystemSet, SpineTrackEntrySettings,
};

#[derive(Resource)]
struct Clips {
    idle: String,
    walk: String,
    run: String,
    action: String,
}

#[derive(Resource)]
struct PresetDemo {
    selected: usize,
    pending: Option<usize>,
    autoplay: bool,
    timer: Timer,
}

impl Default for PresetDemo {
    fn default() -> Self {
        Self {
            selected: 0,
            pending: Some(0),
            autoplay: true,
            timer: Timer::from_seconds(PRESETS[0].hold, TimerMode::Once),
        }
    }
}

struct Preset {
    label: &'static str,
    description: &'static str,
    hold: f32,
    action: PresetAction,
}

#[derive(Clone, Copy)]
enum PresetAction {
    Idle,
    Walk,
    Run,
    Stop(f32),
    ActionThenRun,
    Fade,
}

const PRESETS: [Preset; 7] = [
    Preset {
        label: "Idle",
        description: "Settle into a steady loop.",
        hold: 1.8,
        action: PresetAction::Idle,
    },
    Preset {
        label: "Start walking",
        description: "Crossfade into the walk cycle.",
        hold: 2.8,
        action: PresetAction::Walk,
    },
    Preset {
        label: "Accelerate",
        description: "Blend into the faster run cycle.",
        hold: 2.6,
        action: PresetAction::Run,
    },
    Preset {
        label: "Soft stop",
        description: "Run briefly, then blend to idle over 0.45 s.",
        hold: 2.8,
        action: PresetAction::Stop(0.45),
    },
    Preset {
        label: "Hard stop",
        description: "Run briefly, then cut to idle in 0.03 s.",
        hold: 2.0,
        action: PresetAction::Stop(0.03),
    },
    Preset {
        label: "Action then run",
        description: "Play a one-shot action and queue the run.",
        hold: 3.8,
        action: PresetAction::ActionThenRun,
    },
    Preset {
        label: "Fade out",
        description: "Mix the active tracks back to the setup pose.",
        hold: 2.2,
        action: PresetAction::Fade,
    },
];

fn main() {
    mixer::launch("Spine · Mixing presets")
        .init_resource::<PresetDemo>()
        .add_systems(
            Update,
            (configure_mixes, handle_keyboard, run_presets)
                .chain()
                .in_set(SpineSystemSet::Config),
        )
        .add_systems(EguiPrimaryContextPass, preset_panel)
        .run();
}

fn configure_mixes(
    spine: Single<(Entity, &Spine), Without<SpineAnimationStateConfig>>,
    skeletons: Res<Assets<SpineSkeletonAsset>>,
    mut commands: Commands,
) {
    let (entity, spine) = *spine;
    let Some(asset) = skeletons.get(spine.skeleton_handle()) else {
        return;
    };
    let names = asset.info();
    let Some(fallback) = names.animations.first().copied() else {
        return;
    };
    let choose = |candidates: &[&str]| {
        candidates
            .iter()
            .copied()
            .find(|name| names.animations.contains(name))
            .unwrap_or(fallback)
            .to_owned()
    };
    let clips = Clips {
        idle: choose(&["idle", "stand"]),
        walk: choose(&["walk"]),
        run: choose(&["run"]),
        action: choose(&["jump", "attack", "hit"]),
    };
    commands.entity(entity).insert((
        SpineAnimation::new(&clips.idle),
        SpineAnimationStateConfig::new()
            .with_default_mix(0.2)
            .with_mix(&clips.idle, &clips.walk, 0.35)
            .with_mix(&clips.walk, &clips.run, 0.25),
    ));
    commands.insert_resource(clips);
}

fn handle_keyboard(keyboard: Res<ButtonInput<KeyCode>>, mut demo: ResMut<PresetDemo>) {
    let keys = [
        KeyCode::Digit1,
        KeyCode::Digit2,
        KeyCode::Digit3,
        KeyCode::Digit4,
        KeyCode::Digit5,
        KeyCode::Digit6,
        KeyCode::Digit7,
    ];
    if let Some(index) = keys.into_iter().position(|key| keyboard.just_pressed(key)) {
        demo.pending = Some(index);
        demo.autoplay = false;
    }
    if keyboard.just_pressed(KeyCode::Space) {
        demo.autoplay = !demo.autoplay;
        demo.timer.reset();
    }
}

fn run_presets(
    time: Res<Time>,
    entity: Single<Entity, With<SpineReady>>,
    clips: Option<Res<Clips>>,
    mut demo: ResMut<PresetDemo>,
    mut commands: MessageWriter<SpineAnimationCommand>,
) {
    let Some(clips) = clips else { return };
    let index = if let Some(index) = demo.pending.take() {
        index
    } else if demo.autoplay && demo.timer.tick(time.delta()).just_finished() {
        (demo.selected + 1) % PRESETS.len()
    } else {
        return;
    };
    let preset = &PRESETS[index];
    demo.selected = index;
    demo.timer
        .set_duration(Duration::from_secs_f32(preset.hold));
    demo.timer.reset();
    let entity = *entity;
    let clip = |name: &str, speed, mix| {
        SpineAnimationCommand::set_animation(entity, 0, name, true)
            .with_entry_settings(entry(speed, mix))
    };
    match preset.action {
        PresetAction::Idle => {
            commands.write(clip(&clips.idle, 0.45, None));
        }
        PresetAction::Walk => {
            commands.write(clip(&clips.walk, 0.85, None));
        }
        PresetAction::Run => {
            commands.write(clip(&clips.run, 1.4, None));
        }
        PresetAction::Stop(mix) => {
            commands.write(clip(&clips.run, 1.4, Some(0.18)));
            commands.write(
                SpineAnimationCommand::add_animation(entity, 0, &clips.idle, true, 0.85)
                    .with_entry_settings(entry(0.45, Some(mix))),
            );
        }
        PresetAction::ActionThenRun => {
            commands.write(
                SpineAnimationCommand::set_animation(entity, 0, &clips.action, false)
                    .with_entry_settings(entry(1.0, Some(0.12))),
            );
            commands.write(
                SpineAnimationCommand::add_animation(entity, 0, &clips.run, true, 0.0)
                    .with_entry_settings(entry(1.4, Some(0.25)).with_delay(0.0)),
            );
        }
        PresetAction::Fade => {
            commands.write(SpineAnimationCommand::set_empty_animations(entity, 0.35));
        }
    }
}

fn entry(speed: f32, mix: Option<f32>) -> SpineTrackEntrySettings {
    let settings = SpineTrackEntrySettings::new()
        .with_time_scale(speed)
        .with_mix_interpolation(MixInterpolation::Smooth);
    if let Some(mix) = mix {
        settings.with_mix_duration(mix)
    } else {
        settings
    }
}

fn preset_panel(
    mut contexts: EguiContexts,
    mut demo: ResMut<PresetDemo>,
    runtime: Single<Option<&SpineRuntimeState>, With<Spine>>,
) {
    let Ok(context) = contexts.ctx_mut() else {
        return;
    };
    egui::Window::new("Mixing presets")
        .default_pos(egui::pos2(14.0, 14.0))
        .default_width(292.0)
        .resizable(false)
        .show(context, |ui| {
            if ui
                .checkbox(&mut demo.autoplay, "Autoplay  (Space)")
                .changed()
            {
                demo.timer.reset();
            }
            ui.separator();
            for (index, preset) in PRESETS.iter().enumerate() {
                if ui
                    .selectable_label(
                        index == demo.selected,
                        format!("{}   {}", index + 1, preset.label),
                    )
                    .clicked()
                {
                    demo.pending = Some(index);
                    demo.autoplay = false;
                }
            }
            ui.label(PRESETS[demo.selected].description);
            if demo.autoplay {
                ui.add(egui::ProgressBar::new(demo.timer.fraction()).text("Next preset"));
            }
            ui.separator();
            mixer::playback_readout(ui, *runtime);
        });
}
