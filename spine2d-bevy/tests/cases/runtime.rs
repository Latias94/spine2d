use bevy::{
    ecs::{entity_disabling::Disabled, message::Messages},
    prelude::*,
    sprite_render::MeshMaterial2d,
};
use spine2d::{
    AnimationState, DrawList, Physics, Skeleton, SkeletonData, SkeletonRenderer, TrackEntryHandle,
};
use spine2d_bevy::*;
use std::{
    io::Write,
    sync::{Arc, Mutex},
};

use super::fixtures::*;

fn lifecycle(app: &mut App, entity: Entity) -> Vec<SpineLifecycleEventKind> {
    app.world_mut()
        .resource_mut::<Messages<SpineLifecycleEvent>>()
        .drain()
        .filter(|event| event.entity == entity)
        .map(|event| event.kind)
        .collect()
}

fn track(app: &App, entity: Entity, index: usize) -> &SpineTrackState {
    app.world()
        .get::<SpineRuntimeState>(entity)
        .unwrap()
        .tracks()
        .iter()
        .find(|track| track.track_index() == index)
        .unwrap()
}

fn entry(app: &App, entity: Entity) -> TrackEntryHandle {
    runtime(app, entity).animation_state().track(0).unwrap()
}

#[test]
fn entity_owned_runtime_and_assets_are_send_sync() {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<SpineRuntime>();
    assert_send_sync::<SpineSkeletonAsset>();
    assert_send_sync::<SpineAtlasAsset>();
    assert_send_sync::<SpineMaterial>();
    assert_send_sync::<SpineAnimationEvent>();
    assert_send_sync::<SpineLifecycleEvent>();
    assert_send_sync::<SpineAnimationCommand>();
    assert_send_sync::<SpineSkeletonCommand>();
    assert_send_sync::<Skeleton>();
    assert_send_sync::<AnimationState>();
    assert_send_sync::<SkeletonRenderer>();
    assert_send_sync::<DrawList>();
}

#[test]
fn lifecycle_waits_for_images_and_keeps_commands_until_ready() {
    let mut app = app();
    let handles = assets(&mut app, false);
    let entity = app
        .world_mut()
        .spawn((
            Spine::new(handles.skeleton.clone(), handles.atlas.clone())
                .with_animation_name("first", true),
            SpineAnimation::new("first"),
            SpineSkin::new("alternate"),
        ))
        .id();
    app.world_mut()
        .write_message(SpineAnimationCommand::set_animation(
            entity, 0, "second", false,
        ));
    step(&mut app, 0.0);
    for _ in 0..3 {
        step(&mut app, 0.0);
        assert!(app.world().get::<SpineRuntime>(entity).is_none());
        assert!(app.world().get::<SpineReady>(entity).is_none());
        assert!(lifecycle(&mut app, entity).is_empty());
    }
    app.world_mut()
        .resource_mut::<Assets<Image>>()
        .insert(handles.image.id(), image(4))
        .unwrap();
    step(&mut app, 0.0);
    assert_eq!(
        lifecycle(&mut app, entity),
        [SpineLifecycleEventKind::Ready]
    );
    assert_eq!(track(&app, entity, 0).animation_name(), "second");
    assert!(!track(&app, entity, 0).looped());
    assert_eq!(
        runtime(&app, entity).skeleton().skin().unwrap().name(),
        "alternate"
    );
    assert_eq!(runtime(&app, entity).atlas().pages()[1].width, 4);
    assert_eq!(children(&app, entity).len(), 3);
    step(&mut app, 0.0);
    assert!(lifecycle(&mut app, entity).is_empty());

    let next = app
        .world()
        .resource::<Assets<SpineSkeletonAsset>>()
        .reserve_handle();
    app.world_mut()
        .get_mut::<Spine>(entity)
        .unwrap()
        .set_skeleton_handle(next.clone());
    step(&mut app, 0.0);
    assert_eq!(
        lifecycle(&mut app, entity),
        [SpineLifecycleEventKind::Released(
            SpineReleaseReason::ComponentChanged
        )]
    );
    assert!(app.world().get::<SpineRuntime>(entity).is_none());
    assert!(app.world().get::<SpineRuntimeState>(entity).is_none());
    assert!(app.world().get::<SpineBounds>(entity).is_none());
    assert!(
        children(&app, entity)
            .iter()
            .all(|child| app.world().get::<Visibility>(*child) == Some(&Visibility::Hidden))
    );
    app.world_mut()
        .resource_mut::<Assets<SpineSkeletonAsset>>()
        .insert(next.id(), skeleton_asset())
        .unwrap();
    step(&mut app, 0.0);
    assert_eq!(
        lifecycle(&mut app, entity),
        [SpineLifecycleEventKind::Ready]
    );
    assert_eq!(track(&app, entity, 0).animation_name(), "first");

    let owned_children = children(&app, entity);
    let unrelated = app
        .world_mut()
        .spawn((ChildOf(entity), Transform::default()))
        .id();
    let spine = app.world_mut().entity_mut(entity).take::<Spine>().unwrap();
    step(&mut app, 0.0);
    assert_eq!(
        lifecycle(&mut app, entity),
        [SpineLifecycleEventKind::Released(
            SpineReleaseReason::ComponentRemoved
        )]
    );
    assert!(app.world().get::<SpineRuntime>(entity).is_none());
    assert!(app.world().get::<SpineReady>(entity).is_none());
    assert!(app.world().get::<SpineAnimation>(entity).is_some());
    assert!(app.world().get::<SpineSkin>(entity).is_some());
    assert!(
        owned_children
            .iter()
            .all(|child| app.world().get_entity(*child).is_err())
    );
    assert!(app.world().get_entity(unrelated).is_ok());
    app.world_mut().entity_mut(entity).insert(spine);
    step(&mut app, 0.0);
    assert_eq!(
        lifecycle(&mut app, entity),
        [SpineLifecycleEventKind::Ready]
    );
    let owned_children = children(&app, entity);
    app.world_mut().despawn(entity);
    step(&mut app, 0.0);
    assert_eq!(
        lifecycle(&mut app, entity),
        [SpineLifecycleEventKind::Released(
            SpineReleaseReason::EntityDespawned
        )]
    );
    assert!(
        owned_children
            .iter()
            .all(|child| app.world().get_entity(*child).is_err())
    );
}

#[test]
fn hot_reload_recreates_runtime_with_new_generations_and_preserves_pool() {
    let mut app = app();
    let handles = assets(&mut app, true);
    let entity = app
        .world_mut()
        .spawn(
            Spine::new(handles.skeleton.clone(), handles.atlas.clone())
                .with_animation_name("first", true),
        )
        .id();
    step(&mut app, 0.0);
    step(&mut app, 0.0);
    assert_eq!(
        lifecycle(&mut app, entity),
        [SpineLifecycleEventKind::Ready]
    );
    let original = runtime(&app, entity).generation();
    let old_entry = entry(&app, entity);
    let pool = children(&app, entity);
    let replacement = skeleton_asset();
    let replacement_id = replacement.data().id();
    app.world_mut()
        .resource_mut::<Assets<SpineSkeletonAsset>>()
        .insert(handles.skeleton.id(), replacement)
        .unwrap();
    app.world_mut()
        .write_message(SpineAnimationCommand::set_animation(
            entity, 0, "second", false,
        ));
    // The replacement is already visible in Assets. Its Modified message arrives next Update.
    step(&mut app, 0.0);
    let reloaded = runtime(&app, entity);
    let generation = reloaded.generation();
    assert_eq!(generation.skeleton_asset_id, original.skeleton_asset_id);
    assert!(generation.skeleton_generation > original.skeleton_generation);
    assert_eq!(generation.atlas_generation, original.atlas_generation);
    assert_eq!(reloaded.skeleton().data().id(), replacement_id);
    assert!(old_entry.entry(reloaded.animation_state()).is_none());
    assert_eq!(track(&app, entity, 0).animation_name(), "second");
    assert_eq!(children(&app, entity), pool);
    assert_eq!(
        lifecycle(&mut app, entity),
        [
            SpineLifecycleEventKind::Released(SpineReleaseReason::AssetReload),
            SpineLifecycleEventKind::Ready
        ]
    );
    step(&mut app, 0.15);
    assert_eq!(runtime(&app, entity).generation(), generation);
    assert_eq!(track(&app, entity, 0).animation_name(), "second");
    approx(track(&app, entity, 0).track_time(), 0.15);
    assert!(lifecycle(&mut app, entity).is_empty());

    let replacement = atlas_asset(&handles.image);
    let replacement_id = replacement.atlas().id();
    app.world_mut()
        .resource_mut::<Assets<SpineAtlasAsset>>()
        .insert(handles.atlas.id(), replacement)
        .unwrap();
    step(&mut app, 0.0);
    let atlas_generation = runtime(&app, entity).generation();
    assert!(atlas_generation.atlas_generation > generation.atlas_generation);
    assert_eq!(
        atlas_generation.skeleton_generation,
        generation.skeleton_generation
    );
    assert_eq!(runtime(&app, entity).atlas().id(), replacement_id);
    assert_eq!(runtime(&app, entity).draw_list().draws.len(), pool.len());
    assert_eq!(children(&app, entity), pool);
    for &child in &pool {
        assert_eq!(
            app.world().get::<Visibility>(child),
            Some(&Visibility::Inherited)
        );
        assert!(
            app.world()
                .get::<MeshMaterial2d<SpineMaterial>>(child)
                .is_some()
        );
    }
    assert_eq!(
        lifecycle(&mut app, entity),
        [
            SpineLifecycleEventKind::Released(SpineReleaseReason::AssetReload),
            SpineLifecycleEventKind::Ready
        ]
    );
    step(&mut app, 0.0);
    assert_eq!(runtime(&app, entity).generation(), atlas_generation);
    assert!(lifecycle(&mut app, entity).is_empty());

    app.world_mut()
        .resource_mut::<Assets<Image>>()
        .insert(handles.image.id(), image(8))
        .unwrap();
    step(&mut app, 0.0);
    assert_eq!(runtime(&app, entity).atlas().pages()[1].width, 8);
    assert!(
        runtime(&app, entity).generation().atlas_generation > atlas_generation.atlas_generation
    );
    let resized_generation = runtime(&app, entity).generation();
    assert_eq!(
        lifecycle(&mut app, entity),
        [
            SpineLifecycleEventKind::Released(SpineReleaseReason::AssetReload),
            SpineLifecycleEventKind::Ready
        ]
    );
    step(&mut app, 0.0);
    assert_eq!(runtime(&app, entity).generation(), resized_generation);
    assert!(lifecycle(&mut app, entity).is_empty());

    let removed = app
        .world_mut()
        .resource_mut::<Assets<SpineSkeletonAsset>>()
        .remove(handles.skeleton.id())
        .unwrap();
    step(&mut app, 0.0);
    step(&mut app, 0.0);
    assert!(app.world().get::<SpineRuntime>(entity).is_none());
    assert_eq!(
        lifecycle(&mut app, entity),
        [SpineLifecycleEventKind::Released(
            SpineReleaseReason::AssetReload
        )]
    );
    app.world_mut()
        .resource_mut::<Assets<SpineSkeletonAsset>>()
        .insert(handles.skeleton.id(), removed)
        .unwrap();
    step(&mut app, 0.0);
    assert!(
        runtime(&app, entity).generation().skeleton_generation > generation.skeleton_generation
    );
    assert_eq!(
        lifecycle(&mut app, entity),
        [SpineLifecycleEventKind::Ready]
    );
    step(&mut app, 0.0);
    assert!(lifecycle(&mut app, entity).is_empty());
}

#[test]
fn same_frame_asset_swap_after_spawn_preserves_commands_for_new_runtime() {
    for replace_in_place in [false, true] {
        let mut app = app();
        let handles = assets(&mut app, true);
        let replacement_handle = app
            .world_mut()
            .resource_mut::<Assets<SpineSkeletonAsset>>()
            .add(skeleton_asset());
        let entity = app
            .world_mut()
            .spawn(
                Spine::new(handles.skeleton.clone(), handles.atlas)
                    .with_animation_name("first", true),
            )
            .id();
        step(&mut app, 0.0);
        lifecycle(&mut app, entity);
        let old = entry(&app, entity);
        let previous = runtime(&app, entity).generation();
        let mut replacement = Some(skeleton_asset());
        app.add_systems(
            Update,
            (move |mut spines: Query<&mut Spine>,
                   mut skeletons: ResMut<Assets<SpineSkeletonAsset>>| {
                let Some(asset) = replacement.take() else {
                    return;
                };
                let mut spine = spines.get_mut(entity).unwrap();
                if replace_in_place {
                    skeletons
                        .insert(spine.skeleton_handle().id(), asset)
                        .unwrap();
                } else {
                    spine.set_skeleton_handle(replacement_handle.clone());
                }
            })
            .in_set(SpineSystemSet::Config),
        );
        let wind = Vec2::new(3.0, 5.0);
        app.world_mut()
            .write_message(SpineAnimationCommand::set_animation(
                entity, 0, "second", false,
            ));
        app.world_mut()
            .write_message(SpineSkeletonCommand::set_wind(entity, wind));
        step(&mut app, 0.0);
        if !replace_in_place {
            assert_eq!(entry(&app, entity), old);
            assert_eq!(
                runtime(&app, entity).control().wind(),
                SpineSkeletonControl::default().wind()
            );
            step(&mut app, 0.0);
        }
        let generation = runtime(&app, entity).generation();
        assert_ne!(generation, previous);
        assert_eq!(track(&app, entity, 0).animation_name(), "second");
        assert_eq!(runtime(&app, entity).control().wind(), wind);
        assert_ne!(entry(&app, entity), old);
        assert_eq!(runtime(&app, entity).draw_list().draws.len(), 3);
        assert_eq!(lifecycle(&mut app, entity).len(), 2);
        step(&mut app, 0.0);
        assert_eq!(runtime(&app, entity).generation(), generation);
        assert!(lifecycle(&mut app, entity).is_empty());
    }
}

#[test]
fn pixel_only_image_update_rebinds_materials_without_restarting_animation() {
    let mut app = app();
    let handles = assets(&mut app, true);
    let entity = app
        .world_mut()
        .spawn(Spine::new(handles.skeleton, handles.atlas).with_animation_name("first", true))
        .id();
    step(&mut app, 0.0);
    step(&mut app, 0.2);
    lifecycle(&mut app, entity);
    let old_entry = entry(&app, entity);
    let generation = runtime(&app, entity).generation();
    let child = children(&app, entity)[0];
    let material = |app: &App| {
        app.world()
            .get::<MeshMaterial2d<SpineMaterial>>(child)
            .unwrap()
            .0
            .id()
    };
    let old_material = material(&app);
    app.world_mut()
        .resource_mut::<Assets<Image>>()
        .get_mut(&handles.image)
        .unwrap()
        .data
        .as_mut()
        .unwrap()[0] = 100;
    step(&mut app, 0.1);
    step(&mut app, 0.1);
    assert_ne!(material(&app), old_material);
    assert_eq!(runtime(&app, entity).generation(), generation);
    assert_eq!(runtime(&app, entity).atlas().pages()[1].width, 4);
    assert_eq!(entry(&app, entity), old_entry);
    approx(track(&app, entity, 0).track_time(), 0.4);
    assert!(app.world().get::<SpineReady>(entity).is_some());
    assert!(lifecycle(&mut app, entity).is_empty());
}

#[test]
fn removing_spine_from_a_disabled_entity_releases_runtime_and_pool() {
    let mut app = app();
    let handles = assets(&mut app, true);
    let entity = app
        .world_mut()
        .spawn(Spine::new(handles.skeleton, handles.atlas))
        .id();
    step(&mut app, 0.0);
    lifecycle(&mut app, entity);
    let pool = children(&app, entity);
    assert_eq!(pool.len(), 3);
    app.world_mut().entity_mut(pool[0]).remove::<ChildOf>();
    app.world_mut()
        .entity_mut(entity)
        .insert(Disabled)
        .remove::<Spine>();
    step(&mut app, 0.0);
    assert!(app.world().get::<SpineRuntime>(entity).is_none());
    assert!(app.world().get::<SpineReady>(entity).is_none());
    for child in pool {
        assert!(app.world().get_entity(child).is_err());
    }
    assert_eq!(
        lifecycle(&mut app, entity),
        [SpineLifecycleEventKind::Released(
            SpineReleaseReason::ComponentRemoved
        )]
    );
}

#[test]
fn invalid_animation_commands_preserve_tracks_queue_and_events() {
    let mut app = app();
    let handles = assets(&mut app, true);
    let entity = app
        .world_mut()
        .spawn(Spine::new(handles.skeleton, handles.atlas).with_animation_name("first", true))
        .id();
    step(&mut app, 0.0);
    let active = entry(&app, entity);
    let queued = |app: &App| active.next(runtime(app, entity).animation_state());
    app.world_mut()
        .write_message(SpineAnimationCommand::add_animation(
            entity, 0, "second", false, 0.0,
        ));
    step(&mut app, 0.15);
    let original_queue = queued(&app).unwrap();
    app.world_mut()
        .resource_mut::<Messages<SpineAnimationEvent>>()
        .clear();

    for settings in [
        SpineTrackEntrySettings::new().with_mix_duration(-0.1),
        SpineTrackEntrySettings::new().with_mix_duration(f32::NAN),
        SpineTrackEntrySettings::new().with_mix_duration(f32::INFINITY),
        SpineTrackEntrySettings::new().with_alpha(f32::NAN),
        SpineTrackEntrySettings::new().with_delay(f32::NEG_INFINITY),
        SpineTrackEntrySettings::new().with_animation_end(f32::NAN),
    ] {
        for command in [
            SpineAnimationCommand::set_animation(entity, 0, "hide", false),
            SpineAnimationCommand::add_animation(entity, 0, "hide", false, 0.0),
            SpineAnimationCommand::add_animation(entity, 1, "hide", false, 0.0),
        ] {
            app.world_mut()
                .write_message(command.with_entry_settings(settings.clone()));
        }
    }
    app.world_mut()
        .write_message(SpineAnimationCommand::add_animation(
            entity,
            1,
            "hide",
            false,
            f32::NAN,
        ));
    step(&mut app, 0.0);
    let state = runtime(&app, entity).animation_state();
    assert_eq!(state.track(0), Some(active));
    assert_eq!(active.next(state), Some(original_queue));
    assert!(original_queue.next(state).is_none());
    assert!(state.track(1).is_none());
    approx(track(&app, entity, 0).track_time(), 0.15);
    assert!(
        app.world()
            .resource::<Messages<SpineAnimationEvent>>()
            .is_empty()
    );
}

#[test]
fn queued_mix_duration_adjusts_automatic_delay() {
    let mut app = app();
    let handles = assets(&mut app, true);
    let entity = app
        .world_mut()
        .spawn((
            Spine::new(handles.skeleton, handles.atlas).with_animation_name("first", true),
            SpineAnimationStateConfig::new().with_default_mix(0.1),
        ))
        .id();
    step(&mut app, 0.0);
    app.world_mut().write_message(
        SpineAnimationCommand::add_animation(entity, 0, "second", false, 0.0).with_entry_settings(
            SpineTrackEntrySettings::new()
                .with_mix_duration(0.4)
                .with_delay(0.0),
        ),
    );
    step(&mut app, 0.0);
    let state = runtime(&app, entity).animation_state();
    let queued = entry(&app, entity)
        .next(state)
        .unwrap()
        .entry(state)
        .unwrap();
    approx(queued.delay(), 0.6);
    approx(queued.mix_duration(), 0.4);
}

#[test]
fn enabling_or_disabling_rotation_keeps_position_inheritance_and_rejects_invalid_hosts() {
    let mut app = app();
    let handles = assets(&mut app, true);
    let data = SkeletonData::from_json_str(
        r#"{
        "bones":[{"name":"root"},{"name":"pendulum","parent":"root","x":2,"length":4}],
        "constraints":[{"type":"physics","name":"spring","bone":"pendulum","x":1,"y":1,
            "rotate":1,"limit":50,"strength":0,"inertia":1,"gravity":0,"wind":0}]
    }"#,
    )
    .unwrap();
    let skeleton = app
        .world_mut()
        .resource_mut::<Assets<SpineSkeletonAsset>>()
        .add(SpineSkeletonAsset::new(data));
    let mut spawn = || {
        app.world_mut()
            .spawn((
                Spine::new(skeleton.clone(), handles.atlas.clone()),
                SpineSkeletonControl::new().with_physics(Physics::Update),
                SpinePhysicsMovement {
                    position_inheritance: Vec2::ONE,
                    rotation_inheritance: 0.0,
                },
            ))
            .id()
    };
    let moving = spawn();
    let control = spawn();
    step(&mut app, 0.0);
    let world_x = |app: &App, entity| {
        runtime(app, entity)
            .skeleton()
            .find_bone("pendulum")
            .unwrap()
            .world_x()
    };
    let initial_x = world_x(&app, moving);
    for (x, rotation) in [(4.0, 1.0), (8.0, 0.0)] {
        app.world_mut()
            .get_mut::<SpinePhysicsMovement>(moving)
            .unwrap()
            .rotation_inheritance = rotation;
        for entity in [moving, control] {
            app.world_mut()
                .get_mut::<Transform>(entity)
                .unwrap()
                .translation
                .x = x;
        }
        step(&mut app, 0.125);
        approx(world_x(&app, moving), world_x(&app, control));
        assert!(world_x(&app, moving) < initial_x);
    }

    for (moving_x, control_x) in [(f32::NAN, 8.0), (80.0, 8.0), (84.0, 12.0)] {
        app.world_mut()
            .get_mut::<Transform>(moving)
            .unwrap()
            .translation
            .x = moving_x;
        app.world_mut()
            .get_mut::<Transform>(control)
            .unwrap()
            .translation
            .x = control_x;
        step(&mut app, 0.125);
        approx(world_x(&app, moving), world_x(&app, control));
    }
}

#[test]
fn config_precedes_commands_and_unchanged_config_does_not_repeat() {
    let mut app = app();
    let handles = assets(&mut app, true);
    let entity = app
        .world_mut()
        .spawn((
            Spine::new(handles.skeleton, handles.atlas).with_animation_name("first", true),
            SpineAnimation::new("first"),
            SpineAnimationStateConfig::new()
                .with_default_mix(0.1)
                .with_mix("first", "second", 0.4),
            SpineSkeletonControl::new().with_physics(Physics::None),
        ))
        .id();
    app.world_mut()
        .write_message(SpineAnimationCommand::set_animation(
            entity, 0, "second", false,
        ));
    app.world_mut()
        .write_message(SpineSkeletonCommand::set_wind(entity, Vec2::new(3.0, 4.0)));
    step(&mut app, 0.0);
    assert_eq!(track(&app, entity, 0).animation_name(), "second");
    approx(track(&app, entity, 0).mix_duration(), 0.4);

    app.world_mut().entity_mut(entity).insert((
        SpineAnimation::new("hide"),
        SpineAnimationStateConfig::new()
            .with_default_mix(0.25)
            .with_mix("hide", "first", 0.75),
        SpineSkeletonControl::new()
            .with_physics(Physics::Reset)
            .with_gravity(Vec2::new(2.0, 3.0)),
    ));
    app.world_mut()
        .write_message(SpineAnimationCommand::set_default_mix(entity, 0.6));
    app.world_mut()
        .write_message(SpineAnimationCommand::set_animation(
            entity, 0, "first", true,
        ));
    app.world_mut()
        .write_message(SpineSkeletonCommand::set_physics(entity, Physics::Pose));
    app.world_mut()
        .write_message(SpineSkeletonCommand::set_time(entity, 4.0));
    step(&mut app, 0.0);
    assert_eq!(track(&app, entity, 0).animation_name(), "first");
    approx(track(&app, entity, 0).mix_duration(), 0.75);
    let state = runtime(&app, entity);
    approx(state.animation_state().data().default_mix(), 0.6);
    assert_eq!(state.control().physics(), Physics::Pose);
    assert_eq!(state.control().time_override(), Some(4.0));
    approx(state.skeleton().time(), 4.0);
    let handle = entry(&app, entity);
    step(&mut app, 0.15);
    assert_eq!(entry(&app, entity), handle);
    assert_eq!(runtime(&app, entity).control().physics(), Physics::Pose);
    approx(runtime(&app, entity).skeleton().time(), 4.15);
    approx(
        runtime(&app, entity).animation_state().data().default_mix(),
        0.6,
    );
}

#[test]
fn loop_only_change_keeps_track_entry_and_elapsed_time() {
    let mut app = app();
    let handles = assets(&mut app, true);
    let entity = app
        .world_mut()
        .spawn((
            Spine::new(handles.skeleton, handles.atlas),
            SpineAnimation::new("first"),
        ))
        .id();
    step(&mut app, 0.0);
    step(&mut app, 0.2);
    let handle = entry(&app, entity);
    let elapsed = track(&app, entity, 0).track_time();
    app.world_mut()
        .get_mut::<SpineAnimation>(entity)
        .unwrap()
        .set_loop(false);
    step(&mut app, 0.1);
    assert_eq!(entry(&app, entity), handle);
    assert!(!track(&app, entity, 0).looped());
    approx(track(&app, entity, 0).track_time(), elapsed + 0.1);
}

#[test]
fn removing_mix_entries_and_config_restores_defaults() {
    let mut app = app();
    let handles = assets(&mut app, true);
    let entity = app
        .world_mut()
        .spawn((
            Spine::new(handles.skeleton, handles.atlas),
            SpineAnimationStateConfig::new()
                .with_default_mix(0.2)
                .with_mix("first", "second", 0.7)
                .with_mix("second", "first", 0.8),
        ))
        .id();
    step(&mut app, 0.0);
    let data = runtime(&app, entity).animation_state().data();
    approx(data.mix_by_name("first", "second"), 0.7);
    app.world_mut()
        .get_mut::<SpineAnimationStateConfig>(entity)
        .unwrap()
        .remove_mix("first", "second");
    step(&mut app, 0.0);
    let data = runtime(&app, entity).animation_state().data();
    approx(data.mix_by_name("first", "second"), 0.2);
    approx(data.mix_by_name("second", "first"), 0.8);
    app.world_mut()
        .entity_mut(entity)
        .remove::<SpineAnimationStateConfig>();
    step(&mut app, 0.0);
    let data = runtime(&app, entity).animation_state().data();
    approx(data.default_mix(), 0.0);
    approx(data.mix_by_name("second", "first"), 0.0);
}

#[test]
fn clearing_skin_restores_default_attachments_without_recreating_runtime() {
    let mut app = app();
    let handles = assets(&mut app, true);
    let entity = app
        .world_mut()
        .spawn((
            Spine::new(handles.skeleton, handles.atlas),
            SpineSkin::new("alternate"),
        ))
        .id();
    step(&mut app, 0.0);
    let generation = runtime(&app, entity).generation();
    let alternate_max = app.world().get::<SpineBounds>(entity).unwrap().max().x;
    assert!(alternate_max > 30.0);
    app.world_mut()
        .get_mut::<SpineSkin>(entity)
        .unwrap()
        .set_name(None::<String>);
    step(&mut app, 0.0);
    assert_eq!(runtime(&app, entity).generation(), generation);
    assert!(runtime(&app, entity).skeleton().skin().is_none());
    approx(
        app.world().get::<SpineBounds>(entity).unwrap().max().x,
        16.0,
    );
}

#[derive(Clone, Default)]
struct WarningBuffer(Arc<Mutex<Vec<u8>>>);

impl Write for WarningBuffer {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().write(bytes)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn unknown_names_warn_and_preserve_the_current_animation_and_skin() {
    use bevy::log::{tracing, tracing_subscriber};
    let buffer = WarningBuffer::default();
    let writer = buffer.clone();
    // A global subscriber sees warnings emitted by the ECS compute pool as well.
    tracing::subscriber::set_global_default(
        tracing_subscriber::fmt()
            .with_writer(move || writer.clone())
            .with_max_level(tracing::Level::WARN)
            .with_ansi(false)
            .without_time()
            .finish(),
    )
    .unwrap();
    let mut app = app();
    let handles = assets(&mut app, true);
    let entity = app
        .world_mut()
        .spawn((
            Spine::new(handles.skeleton, handles.atlas),
            SpineAnimation::new("first"),
            SpineSkin::new("alternate"),
        ))
        .id();
    step(&mut app, 0.0);
    let handle = entry(&app, entity);
    app.world_mut()
        .get_mut::<SpineAnimation>(entity)
        .unwrap()
        .set_name(Some("missing_config_animation"));
    app.world_mut()
        .get_mut::<SpineSkin>(entity)
        .unwrap()
        .set_name(Some("missing_skin"));
    app.world_mut().write_message(
        SpineAnimationCommand::set_animation(entity, 0, "missing_command_animation", false)
            .with_entry_settings(SpineTrackEntrySettings::new().with_alpha(0.1)),
    );
    step(&mut app, 0.0);
    assert_eq!(entry(&app, entity), handle);
    approx(track(&app, entity, 0).alpha(), 1.0);
    assert_eq!(
        runtime(&app, entity).skeleton().skin().unwrap().name(),
        "alternate"
    );
    step(&mut app, 0.0);
    let warnings = String::from_utf8(buffer.0.lock().unwrap().clone()).unwrap();
    for name in [
        "missing_config_animation",
        "missing_skin",
        "missing_command_animation",
    ] {
        assert_eq!(warnings.matches(name).count(), 1, "{warnings}");
    }
}

#[derive(Resource, Default)]
struct Delivered(Vec<SpineAnimationEvent>);

fn start_tracks(
    mut commands: MessageWriter<SpineAnimationCommand>,
    entities: Query<Entity, Added<SpineReady>>,
) {
    commands.write_batch(
        entities
            .iter()
            .map(|entity| SpineAnimationCommand::set_animation(entity, 0, "first", false)),
    );
}

fn read_events(mut events: MessageReader<SpineAnimationEvent>, mut delivered: ResMut<Delivered>) {
    delivered.0.extend(events.read().cloned());
}

#[test]
fn parallel_entities_deliver_start_timeline_complete_and_dispose_messages() {
    let mut app = app();
    app.init_resource::<Delivered>().add_systems(
        Update,
        (
            start_tracks
                .after(SpineSystemSet::Spawn)
                .before(SpineSystemSet::Commands),
            read_events.after(SpineSystemSet::Render),
        ),
    );
    let handles = assets(&mut app, true);
    let entities = (0..64)
        .map(|index| {
            app.world_mut()
                .spawn((
                    Spine::new(handles.skeleton.clone(), handles.atlas.clone()),
                    Transform::from_xyz(index as f32 * 10.0, 0.0, 0.0),
                ))
                .id()
        })
        .collect::<Vec<_>>();
    step(&mut app, 0.0);
    for _ in 0..5 {
        step(&mut app, 0.25);
    }
    for entity in &entities {
        assert!(track(&app, *entity, 0).track_time() >= 1.0);
        app.world_mut()
            .write_message(SpineAnimationCommand::clear_track(*entity, 0));
    }
    step(&mut app, 0.0);
    let events = &app.world().resource::<Delivered>().0;
    for entity in entities {
        let events = events
            .iter()
            .filter(|event| event.entity == entity)
            .collect::<Vec<_>>();
        assert_eq!(events.len(), 5, "{events:?}");
        assert!(events.iter().all(|event| event.track_index == 0
            && event.animation_name() == "first"
            && event.entry == events[0].entry));
        assert!(matches!(events[0].kind, SpineAnimationEventKind::Start));
        assert!(
            matches!(&events[1].kind, SpineAnimationEventKind::Event(event) if event.data().name() == "hit" && event.int_value() == 7 && event.string() == "impact")
        );
        assert!(matches!(events[2].kind, SpineAnimationEventKind::Complete));
        assert!(matches!(events[3].kind, SpineAnimationEventKind::End));
        assert!(matches!(events[4].kind, SpineAnimationEventKind::Dispose));
        assert!(
            app.world()
                .get::<SpineRuntimeState>(entity)
                .unwrap()
                .tracks()
                .is_empty()
        );
    }
}

#[test]
fn pending_budget_coalesces_controls_preserves_queue_and_recovers_after_reload() {
    let mut app = app();
    let handles = assets(&mut app, false);
    let entity = app
        .world_mut()
        .spawn(Spine::new(handles.skeleton, handles.atlas).with_pending_command_limit(3))
        .id();
    for cycle in 0..2 {
        for frame in 0..100 {
            let wind = Vec2::new(frame as f32, -2.0);
            app.world_mut()
                .write_message(SpineSkeletonCommand::set_wind(entity, wind));
            app.world_mut()
                .write_message(SpineAnimationCommand::add_animation(
                    entity,
                    0,
                    if frame == 0 { "first" } else { "second" },
                    false,
                    1.0,
                ));
            step(&mut app, 0.0);
        }
        app.world_mut()
            .write_message(SpineSkeletonCommand::set_wind(entity, Vec2::NAN));
        step(&mut app, 0.0);
        assert!(app.world().get::<SpineRuntime>(entity).is_none());
        app.world_mut()
            .resource_mut::<Assets<Image>>()
            .insert(handles.image.id(), image(4))
            .unwrap();
        step(&mut app, 0.0);
        let runtime = runtime(&app, entity);
        assert_eq!(runtime.control().wind(), Vec2::new(99.0, -2.0));
        let state = runtime.animation_state();
        let first = entry(&app, entity);
        assert_eq!(first.entry(state).unwrap().animation().name(), "first");
        let second = first.next(state).unwrap();
        assert_eq!(second.entry(state).unwrap().animation().name(), "second");
        assert!(second.next(state).is_none());
        if cycle == 0 {
            app.world_mut()
                .resource_mut::<Assets<Image>>()
                .remove(handles.image.id());
            step(&mut app, 0.0);
        }
    }
}

#[test]
fn pending_controls_preserve_the_last_clock_write_without_displacing_animation() {
    let mut app = app();
    let handles = assets(&mut app, false);
    let entity = app
        .world_mut()
        .spawn(Spine::new(handles.skeleton, handles.atlas).with_pending_command_limit(3))
        .id();
    let control = SpineSkeletonControl::new().with_scale(-Vec2::ONE);
    for command in [
        SpineSkeletonCommand::set_control(entity, control.with_time_override(1.0)),
        SpineSkeletonCommand::set_time(entity, 2.0),
        SpineSkeletonCommand::set_gravity(entity, Vec2::ZERO),
        SpineSkeletonCommand::set_control(entity, control),
    ] {
        app.world_mut().write_message(command);
    }
    app.world_mut()
        .write_message(SpineAnimationCommand::set_animation(
            entity, 0, "first", true,
        ));
    step(&mut app, 0.0);
    app.world_mut()
        .resource_mut::<Assets<Image>>()
        .insert(handles.image.id(), image(4))
        .unwrap();
    step(&mut app, 0.0);
    assert_eq!(runtime(&app, entity).control(), &control);
    approx(runtime(&app, entity).skeleton().time(), 2.0);
    assert_eq!(track(&app, entity, 0).animation_name(), "first");
}

#[test]
fn disabled_owner_hides_and_restores_the_same_mesh_children() {
    let mut app = app();
    let handles = assets(&mut app, true);
    let entity = app
        .world_mut()
        .spawn(Spine::new(handles.skeleton, handles.atlas))
        .id();
    step(&mut app, 0.0);
    let pool = children(&app, entity);
    assert_eq!(pool.len(), 3);
    app.world_mut().entity_mut(entity).insert(Disabled);
    step(&mut app, 0.0);
    for &child in &pool {
        assert_eq!(
            app.world().get::<Visibility>(child),
            Some(&Visibility::Hidden)
        );
    }
    app.world_mut().entity_mut(entity).remove::<Disabled>();
    step(&mut app, 0.0);
    assert_eq!(children(&app, entity), pool);
    for child in pool {
        assert_eq!(
            app.world().get::<Visibility>(child),
            Some(&Visibility::Inherited)
        );
    }
}

#[test]
fn non_finite_inputs_preserve_last_valid_controls_and_rate() {
    let mut app = app();
    let handles = assets(&mut app, true);
    let control = SpineSkeletonControl::new()
        .with_scale(Vec2::new(-2.0, 1.0))
        .with_wind(Vec2::X)
        .with_gravity(Vec2::Y)
        .with_time_override(3.0);
    let entity = app
        .world_mut()
        .spawn((
            Spine::new(handles.skeleton, handles.atlas),
            SpineAnimation::new("first").with_time_scale(-0.5),
            control,
        ))
        .id();
    step(&mut app, 0.0);
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        app.world_mut()
            .get_mut::<SpineAnimation>(entity)
            .unwrap()
            .set_time_scale(bad);
        app.world_mut()
            .entity_mut(entity)
            .insert(control.with_scale(Vec2::splat(bad)));
        for command in [
            SpineSkeletonCommand::set_time(entity, bad),
            SpineSkeletonCommand::set_wind(entity, Vec2::new(bad, 1.0)),
            SpineSkeletonCommand::set_gravity(entity, Vec2::new(1.0, bad)),
            SpineSkeletonCommand::set_control(entity, control.with_time_override(bad)),
        ] {
            app.world_mut().write_message(command);
        }
        step(&mut app, 0.0);
        let runtime = runtime(&app, entity);
        assert_eq!(runtime.control(), &control);
        approx(runtime.skeleton().time(), 3.0);
        approx(runtime.animation_state().time_scale(), -0.5);
    }
    app.world_mut().entity_mut(entity).insert((
        SpineAnimation::new("first").with_time_scale(2.0),
        control.with_scale(Vec2::ONE),
    ));
    step(&mut app, 0.0);
    assert_eq!(runtime(&app, entity).control().scale(), Vec2::ONE);
    approx(runtime(&app, entity).animation_state().time_scale(), 2.0);
}

#[test]
fn mix_overrides_resolve_queue_offsets_and_empty_track_ends() {
    let mut app = app();
    let handles = assets(&mut app, true);
    let entity = app
        .world_mut()
        .spawn(Spine::new(handles.skeleton, handles.atlas))
        .id();
    for track in 0..5 {
        app.world_mut()
            .write_message(SpineAnimationCommand::set_animation(
                entity, track, "first", false,
            ));
    }
    step(&mut app, 0.0);
    let settings = SpineTrackEntrySettings::new().with_mix_duration(0.4);
    for command in [
        SpineAnimationCommand::add_animation(entity, 0, "second", false, -0.1),
        SpineAnimationCommand::add_animation(entity, 1, "second", false, 0.8),
        SpineAnimationCommand::add_empty_animation(entity, 2, 0.1, 0.0),
        SpineAnimationCommand::set_empty_animation(entity, 3, 0.1),
    ] {
        app.world_mut()
            .write_message(command.with_entry_settings(settings.clone()));
    }
    app.world_mut().write_message(
        SpineAnimationCommand::set_empty_animation(entity, 4, 0.1)
            .with_entry_settings(settings.with_track_end(0.9)),
    );
    step(&mut app, 0.0);
    let state = runtime(&app, entity).animation_state();
    let current = |i| state.track(i).unwrap();
    let queued = |i| current(i).next(state).unwrap().entry(state).unwrap();
    approx(queued(0).delay(), 0.5);
    approx(queued(1).delay(), 0.8);
    approx(queued(2).delay(), 0.6);
    approx(queued(2).track_end(), 0.4);
    approx(current(3).entry(state).unwrap().track_end(), 0.4);
    approx(current(4).entry(state).unwrap().track_end(), 0.9);
}

#[test]
fn nan_in_mix_config_does_not_clobber_commands_on_subsequent_frames() {
    let mut app = app();
    let handles = assets(&mut app, true);
    let entity = app
        .world_mut()
        .spawn((
            Spine::new(handles.skeleton, handles.atlas),
            SpineAnimationStateConfig::new()
                .with_default_mix(0.2)
                .with_mix("first", "second", f32::NAN),
        ))
        .id();
    step(&mut app, 0.0);
    approx(
        runtime(&app, entity).animation_state().data().default_mix(),
        0.2,
    );
    app.world_mut()
        .write_message(SpineAnimationCommand::set_default_mix(entity, 0.8));
    step(&mut app, 0.0);
    approx(
        runtime(&app, entity).animation_state().data().default_mix(),
        0.8,
    );
    // An unchanged config containing NaN must not reset mixes on the next frame.
    step(&mut app, 0.0);
    approx(
        runtime(&app, entity).animation_state().data().default_mix(),
        0.8,
    );
}

#[test]
fn bounds_preserve_precision_at_large_coordinates_with_flip_y() {
    let mut app = app();
    let handles = assets(&mut app, true);
    // Asymmetric range `[-1e8, +2.0]`: computing `min + (max - min)` in `f32` loses the `+2.0`
    // endpoint completely because 1 ULP at `1e8` is `8.0`; `DrawList::bounds_min_max` keeps it exact.
    let data = SkeletonData::from_json_str(
        r#"{
          "skeleton": { "spine": "4.3.00" },
          "bones": [
            { "name": "far", "x": -100000000.0, "y": -100000000.0 },
            { "name": "near", "x": 1.0, "y": 1.0 }
          ],
          "slots": [
            { "name": "s0", "bone": "far", "attachment": "r0" },
            { "name": "s1", "bone": "near", "attachment": "r1" }
          ],
          "skins": { "default": {
            "s0": { "r0": { "type": "region", "path": "unmapped_a", "width": 2, "height": 2 } },
            "s1": { "r1": { "type": "region", "path": "unmapped_b", "width": 2, "height": 2 } }
          } },
          "animations": {}
        }"#,
    )
    .unwrap();
    let skeleton = app
        .world_mut()
        .resource_mut::<Assets<SpineSkeletonAsset>>()
        .add(SpineSkeletonAsset::new(data));
    let entity = app
        .world_mut()
        .spawn((Spine::new(skeleton, handles.atlas), SpineFlipY::new(true)))
        .id();
    step(&mut app, 0.0);
    let bounds = app.world().get::<SpineBounds>(entity).unwrap();
    assert_eq!(bounds.min().x, -100_000_000.0);
    assert_eq!(bounds.max().x, 2.0);
    assert_eq!(bounds.min().y, -2.0);
    assert_eq!(bounds.max().y, 100_000_000.0);
}
