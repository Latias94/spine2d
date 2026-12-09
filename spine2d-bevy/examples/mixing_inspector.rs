//! Inspect two animation entries, crossfade settings, and live track state in egui.
//!
//! Run with `cargo run --locked -p spine2d-bevy --example mixing_inspector`.
//! Use the sliders and checkboxes to tune mixing, then blend to A or B, queue A,
//! or fade to the setup pose. The panel shows the current entry and its mix progress.
//! Uses spineboy from the imported manifest, `SPINE2D_UPSTREAM_EXAMPLES_DIR`, or
//! `repo-ref/spine-runtimes/examples`. The bundled demo works without an upstream checkout.

#[path = "support/app.rs"]
mod app;
#[path = "support/assets.rs"]
mod assets;
#[path = "support/mixer.rs"]
mod mixer;

use bevy::prelude::*;
use bevy_egui::{EguiContexts, EguiPrimaryContextPass, egui};
use spine2d::MixInterpolation;
use spine2d_bevy::{
    Spine, SpineAnimation, SpineAnimationCommand, SpineAnimationStateConfig, SpineRuntimeState,
    SpineSkeletonAsset, SpineSystemSet, SpineTrackEntrySettings,
};

#[derive(Resource)]
struct MixingAssets {
    first: String,
    second: String,
    second_start: f32,
}

#[derive(Resource)]
struct MixingControls {
    default_mix: f32,
    pair_mix: f32,
    entry_mix: f32,
    queued_mix: f32,
    empty_mix: f32,
    alpha: f32,
    override_pair: bool,
    override_entry: bool,
    additive: bool,
    smooth_mix: bool,
    reverse: bool,
}

impl Default for MixingControls {
    fn default() -> Self {
        Self {
            default_mix: 0.15,
            pair_mix: 0.35,
            entry_mix: 0.35,
            queued_mix: 0.25,
            empty_mix: 0.3,
            alpha: 1.0,
            override_pair: true,
            override_entry: false,
            additive: false,
            smooth_mix: true,
            reverse: false,
        }
    }
}

impl MixingControls {
    fn config(&self, assets: &MixingAssets) -> SpineAnimationStateConfig {
        let config = SpineAnimationStateConfig::new().with_default_mix(self.default_mix);
        if self.override_pair {
            config
                .with_mix(&assets.first, &assets.second, self.pair_mix)
                .with_mix(&assets.second, &assets.first, self.pair_mix)
        } else {
            config
        }
    }

    fn entry(&self, mix_duration: Option<f32>) -> SpineTrackEntrySettings {
        let interpolation = if self.smooth_mix {
            MixInterpolation::Smooth
        } else {
            MixInterpolation::Linear
        };
        let settings = SpineTrackEntrySettings::new()
            .with_mix_interpolation(interpolation)
            .with_alpha(self.alpha)
            .with_additive(self.additive)
            .with_reverse(self.reverse);
        if let Some(duration) = mix_duration {
            settings.with_mix_duration(duration)
        } else {
            settings
        }
    }
}

fn main() {
    mixer::launch("Spine · Mixing inspector")
        .init_resource::<MixingControls>()
        .init_resource::<MixingIntents>()
        .add_systems(
            Update,
            (configure_mixes, consume_intents)
                .chain()
                .in_set(SpineSystemSet::Config),
        )
        .add_systems(EguiPrimaryContextPass, inspector_panel)
        .run();
}

fn configure_mixes(
    spine: Single<(Entity, &Spine), Without<SpineAnimationStateConfig>>,
    skeletons: Res<Assets<SpineSkeletonAsset>>,
    controls: Res<MixingControls>,
    mut commands: Commands,
) {
    let (entity, spine) = *spine;
    let Some(asset) = skeletons.get(spine.skeleton_handle()) else {
        return;
    };
    let names = asset.info();
    let Some(first) = names
        .animations
        .iter()
        .copied()
        .find(|name| *name == "walk")
        .or_else(|| names.animations.first().copied())
    else {
        return;
    };
    let second = names
        .animations
        .iter()
        .copied()
        .find(|name| *name == "run" && *name != first)
        .or_else(|| names.animations.iter().copied().find(|name| *name != first))
        .unwrap_or(first);
    // The bundled demo has one animation. Start B halfway through it to show a pose crossfade.
    let second_start = if first == second {
        asset
            .data()
            .find_animation(second)
            .map_or(0.0, |clip| clip.duration() * 0.5)
    } else {
        0.0
    };
    let assets = MixingAssets {
        first: first.to_owned(),
        second: second.to_owned(),
        second_start,
    };
    commands
        .entity(entity)
        .insert((SpineAnimation::new(first), controls.config(&assets)));
    commands.insert_resource(assets);
}

#[derive(Resource, Default)]
struct MixingIntents {
    config: Option<(Entity, SpineAnimationStateConfig)>,
    commands: Vec<(u64, MixingAction, SpineAnimationCommand)>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum MixingAction {
    BlendA,
    BlendB,
    QueueA,
    Fade,
}

impl MixingIntents {
    fn enqueue(&mut self, frame: u64, action: MixingAction, command: SpineAnimationCommand) {
        // egui can repeat a layout pass within a frame. Keep at most one intent per
        // clicked action for that frame, while retaining clicks from successive frames.
        if !self
            .commands
            .iter()
            .any(|(previous_frame, previous_action, _)| {
                *previous_frame == frame && *previous_action == action
            })
        {
            self.commands.push((frame, action, command));
        }
    }
}

fn consume_intents(
    mut intents: ResMut<MixingIntents>,
    mut configs: Query<&mut SpineAnimationStateConfig, With<Spine>>,
    mut commands: MessageWriter<SpineAnimationCommand>,
) {
    if let Some((entity, config)) = intents.config.take()
        && let Ok(mut current) = configs.get_mut(entity)
    {
        current.set_if_neq(config);
    }
    commands.write_batch(intents.commands.drain(..).map(|(_, _, command)| command));
}

fn inspector_panel(
    mut contexts: EguiContexts,
    assets: Option<Res<MixingAssets>>,
    mut controls: ResMut<MixingControls>,
    mut intents: ResMut<MixingIntents>,
    spine: Single<(Entity, Option<&SpineRuntimeState>), With<Spine>>,
) {
    let Ok(context) = contexts.ctx_mut() else {
        return;
    };
    let frame = context.cumulative_frame_nr();
    let (entity, runtime) = *spine;
    egui::Window::new("Mixing inspector")
        .default_pos(egui::pos2(14.0, 14.0))
        .default_width(305.0)
        .resizable(false)
        .show(context, |ui| {
            let Some(assets) = assets.as_deref() else {
                ui.label("Loading skeleton animations…");
                return;
            };
            ui.label(format!("A   {}", assets.first));
            if assets.second_start > 0.0 {
                ui.label(format!(
                    "B   {} from {:.2} s",
                    assets.second, assets.second_start
                ));
            } else {
                ui.label(format!("B   {}", assets.second));
            }
            ui.separator();
            let mut config_changed = ui
                .add(seconds(&mut controls.default_mix, "Default mix"))
                .changed();
            ui.horizontal(|ui| {
                config_changed |= ui.checkbox(&mut controls.override_pair, "").changed();
                let enabled = controls.override_pair;
                config_changed |= ui
                    .add_enabled(enabled, seconds(&mut controls.pair_mix, "Pair override"))
                    .changed();
            });
            if config_changed {
                intents.config = Some((entity, controls.config(assets)));
            }
            ui.horizontal(|ui| {
                ui.checkbox(&mut controls.override_entry, "");
                let enabled = controls.override_entry;
                ui.add_enabled(enabled, seconds(&mut controls.entry_mix, "Entry override"));
            });
            ui.add(seconds(&mut controls.queued_mix, "Queued mix"));
            ui.add(seconds(&mut controls.empty_mix, "Fade duration"));
            ui.add(egui::Slider::new(&mut controls.alpha, 0.0..=1.0).text("Entry alpha"));
            ui.horizontal(|ui| {
                ui.checkbox(&mut controls.smooth_mix, "Smooth mix");
                ui.checkbox(&mut controls.additive, "Additive");
                ui.checkbox(&mut controls.reverse, "Reverse");
            });
            ui.separator();
            let entry_mix = controls.override_entry.then_some(controls.entry_mix);
            ui.horizontal(|ui| {
                if ui.button("Blend to A").clicked() {
                    intents.enqueue(
                        frame,
                        MixingAction::BlendA,
                        SpineAnimationCommand::set_animation(entity, 0, &assets.first, true)
                            .with_entry_settings(controls.entry(entry_mix)),
                    );
                }
                if ui.button("Blend to B").clicked() {
                    intents.enqueue(
                        frame,
                        MixingAction::BlendB,
                        SpineAnimationCommand::set_animation(entity, 0, &assets.second, true)
                            .with_entry_settings(
                                controls
                                    .entry(entry_mix)
                                    .with_animation_start(assets.second_start),
                            ),
                    );
                }
            });
            ui.horizontal(|ui| {
                if ui.button("Queue A").clicked() {
                    intents.enqueue(
                        frame,
                        MixingAction::QueueA,
                        SpineAnimationCommand::add_animation(entity, 0, &assets.first, false, 0.0)
                            .with_entry_settings(
                                controls.entry(Some(controls.queued_mix)).with_delay(0.0),
                            ),
                    );
                }
                if ui.button("Fade to setup").clicked() {
                    intents.enqueue(
                        frame,
                        MixingAction::Fade,
                        SpineAnimationCommand::set_empty_animation(entity, 0, controls.empty_mix),
                    );
                }
            });
            ui.separator();
            mixer::playback_readout(ui, runtime);
        });
}

fn seconds<'a>(value: &'a mut f32, label: &str) -> egui::Slider<'a> {
    egui::Slider::new(value, 0.0..=1.0).suffix(" s").text(label)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::message::Messages;

    #[test]
    fn intents_deduplicate_layout_passes_and_are_consumed_once() {
        let mut app = App::new();
        app.init_resource::<MixingIntents>()
            .add_message::<SpineAnimationCommand>()
            .add_systems(Update, consume_intents);
        let entity = app
            .world_mut()
            .spawn((Spine::default(), SpineAnimationStateConfig::default()))
            .id();
        let mut intents = app.world_mut().resource_mut::<MixingIntents>();
        intents.config = Some((
            entity,
            SpineAnimationStateConfig::new().with_default_mix(0.5),
        ));
        for frame in [10, 10, 11] {
            intents.enqueue(
                frame,
                MixingAction::QueueA,
                SpineAnimationCommand::add_animation(entity, 0, "walk", false, 0.0),
            );
        }
        intents.enqueue(
            11,
            MixingAction::Fade,
            SpineAnimationCommand::set_empty_animation(entity, 0, 0.2),
        );
        app.update();
        let commands = app
            .world_mut()
            .resource_mut::<Messages<SpineAnimationCommand>>()
            .drain()
            .collect::<Vec<_>>();
        assert_eq!(commands.len(), 3);
        assert_eq!(
            app.world()
                .get::<SpineAnimationStateConfig>(entity)
                .unwrap()
                .default_mix(),
            0.5
        );
        app.update();
        assert!(
            app.world_mut()
                .resource_mut::<Messages<SpineAnimationCommand>>()
                .drain()
                .next()
                .is_none()
        );
        assert!(app.world().resource::<MixingIntents>().config.is_none());
    }
}
