use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex};

use spine2d::{
    Animation, AnimationState, AnimationStateData, AnimationStateEvent, Atlas, DrawList,
    PhysicsMovementTransform, Skeleton, SkeletonBounds, SkeletonData, SkeletonPhysicsMovement,
    SkeletonRenderer, TrackEntryHandle,
};

const _: fn() = || {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<SkeletonData>();
    assert_send_sync::<Skeleton>();
    assert_send_sync::<AnimationStateData>();
    assert_send_sync::<AnimationState>();
    assert_send_sync::<Atlas>();
    assert_send_sync::<SkeletonRenderer>();
    assert_send_sync::<DrawList>();
    assert_send_sync::<SkeletonBounds>();
    assert_send_sync::<SkeletonPhysicsMovement>();
    assert_send_sync::<PhysicsMovementTransform>();
    assert_send_sync::<TrackEntryHandle>();
};

fn event_kind(event: &AnimationStateEvent) -> &'static str {
    match event {
        AnimationStateEvent::Start => "start",
        AnimationStateEvent::Interrupt => "interrupt",
        AnimationStateEvent::End => "end",
        AnimationStateEvent::Dispose => "dispose",
        AnimationStateEvent::Complete => "complete",
        AnimationStateEvent::Event(_) => "event",
    }
}

#[test]
fn complete_listener_can_start_an_animation_and_event_snapshots_outlive_disposal() {
    let data = Arc::new(SkeletonData::default());
    let mut state = AnimationState::new(AnimationStateData::new(Arc::clone(&data)));
    let mut skeleton = Skeleton::new(data);
    let clip = |name| {
        let mut animation = Animation::new(name);
        animation.set_duration(1.0);
        Arc::new(animation)
    };
    let intro = clip("intro");
    let idle = clip("idle");
    let observed = Arc::new(Mutex::new(Vec::new()));
    let observed_in_listener = Arc::clone(&observed);
    let idle_in_listener = Arc::clone(&idle);
    state.set_listener(
        move |state: &mut AnimationState, entry: TrackEntryHandle, event: &AnimationStateEvent| {
            observed_in_listener
                .lock()
                .unwrap()
                .push((entry, event_kind(event)));
            if matches!(event, AnimationStateEvent::Complete) {
                assert_eq!(entry.entry(state).unwrap().animation().name(), "intro");
                state.set_animation(0, &idle_in_listener, true).unwrap();
            }
        },
    );

    let intro_entry = state.set_animation(0, &intro, false).unwrap();
    assert_eq!(*observed.lock().unwrap(), [(intro_entry, "start")]);
    observed.lock().unwrap().clear();
    assert!(state.apply(&mut skeleton));
    state.update(1.0);

    let mut snapshots = Vec::new();
    assert!(state.apply_with_events(&mut skeleton, &mut snapshots));
    let idle_entry = state.track(0).unwrap();
    assert_ne!(idle_entry, intro_entry);
    let expected = [
        (intro_entry, "complete"),
        (intro_entry, "interrupt"),
        (idle_entry, "start"),
    ];
    assert_eq!(*observed.lock().unwrap(), expected);
    let snapshot_order: Vec<_> = snapshots
        .iter()
        .map(|record| (record.entry, event_kind(&record.event)))
        .collect();
    assert_eq!(snapshot_order, expected);
    assert!(snapshots.iter().all(|record| record.track_index == 0));
    assert!(Arc::ptr_eq(&snapshots[0].animation, &intro));
    assert!(Arc::ptr_eq(&snapshots[2].animation, &idle));

    assert!(state.apply(&mut skeleton));
    let mut disposed = Vec::new();
    state.update_with_events(0.0, &mut disposed);
    assert!(intro_entry.entry(&state).is_none());
    assert_eq!(snapshots[0].animation_name(), "intro");
    assert!(matches!(&disposed[..], [end, dispose]
        if matches!(end.event, AnimationStateEvent::End)
            && matches!(dispose.event, AnimationStateEvent::Dispose)
            && dispose.entry == intro_entry
            && Arc::ptr_eq(&dispose.animation, &intro)));
}

#[test]
fn animation_state_queue_observability_tracks_scopes_disable_and_unwind() {
    let data = Arc::new(SkeletonData::default());
    let mut state = AnimationState::new(AnimationStateData::new(Arc::clone(&data)));
    let animation = Arc::new(Animation::new("idle"));

    {
        let mut scope = state.defer_events();
        scope.set_animation(0, &animation, true).unwrap();
        assert_eq!(scope.pending_event_count(), 1);
        assert!(scope.is_queue_deferred());
    }
    assert_eq!(state.pending_event_count(), 1);
    assert!(!state.is_queue_deferred());
    state.flush_events(&mut Vec::new());
    assert_eq!(state.pending_event_count(), 0);

    state.disable_queue();
    state.set_animation(0, &animation, true).unwrap();
    assert!(state.is_queue_deferred());
    assert!(state.pending_event_count() > 0);
    state.enable_queue();
    state.flush_events(&mut Vec::new());
    assert_eq!(state.pending_event_count(), 0);

    let result = catch_unwind(AssertUnwindSafe(|| {
        let mut scope = state.defer_events();
        scope.set_animation(0, &animation, true).unwrap();
        assert!(scope.is_queue_deferred());
        panic!("leave events queued");
    }));
    assert!(result.is_err());
    assert!(state.pending_event_count() > 0);
    assert!(!state.is_queue_deferred());
    state.flush_events(&mut Vec::new());
    assert_eq!(state.pending_event_count(), 0);

    // Clearing a track queues one `End` entry that dispatches both `End` and `Dispose`.
    let mut records = Vec::new();
    {
        let mut scope = state.defer_events();
        scope.clear_track(0);
        assert_eq!(scope.pending_event_count(), 1);
        scope.flush_events(&mut records);
    }
    assert_eq!(state.pending_event_count(), 0);
    assert!(matches!(
        records.as_slice(),
        [end, dispose]
            if matches!(end.event, AnimationStateEvent::End)
                && matches!(dispose.event, AnimationStateEvent::Dispose)
    ));
}

#[test]
fn physics_movement_inheritance_is_opt_in_and_retained_on_baseline_invalidation() {
    let defaults = SkeletonPhysicsMovement::new();
    assert_eq!(defaults.position_inheritance_x(), 0.0);
    assert_eq!(defaults.position_inheritance_y(), 0.0);
    assert_eq!(defaults.rotation_inheritance(), 0.0);

    let mut movement = SkeletonPhysicsMovement::with_inheritance(0.25, 0.75, 0.5);
    movement.invalidate_baseline();
    assert_eq!(movement.position_inheritance_x(), 0.25);
    assert_eq!(movement.position_inheritance_y(), 0.75);
    assert_eq!(movement.rotation_inheritance(), 0.5);
}

#[cfg(feature = "json")]
mod json {
    use std::sync::Barrier;
    use std::thread;

    use spine2d::{Physics, polygon_contains_point, polygon_intersects_segment};

    use super::*;

    const ATLAS: &str = "test-page.png\nsize: 32,32\nbody\nbounds: 0,0,8,8\n";

    fn sample_frames(data: &Arc<SkeletonData>, atlas: &Atlas, y_down: bool) -> Vec<DrawList> {
        let mut skeleton = Skeleton::new(Arc::clone(data));
        skeleton.set_y_down(y_down);
        let mut state = AnimationState::new(AnimationStateData::new(Arc::clone(data)));
        state.set_animation(0, "orbit", true).unwrap();
        let mut list = DrawList::new();
        let mut renderer = SkeletonRenderer::new();
        let mut frames = Vec::new();
        for frame in 0..240 {
            let delta = if frame % 3 == 0 {
                1.0 / 30.0
            } else {
                1.0 / 120.0
            };
            state.update(delta);
            assert!(state.apply(&mut skeleton));
            skeleton.update(delta);
            skeleton.update_world_transform(Physics::Update);
            renderer.render(&skeleton, Some(atlas), &mut list);
            assert_eq!(list.vertices.len(), 4);
            assert_eq!(list.draws[0].atlas_id, Some(atlas.id()));
            if frame % 13 == 0 {
                frames.push(list.clone());
            }
        }
        frames
    }

    #[test]
    fn six_threads_share_assets_and_reproduce_both_coordinate_conventions() {
        const WORKERS: usize = 6;
        let data = SkeletonData::from_json_str(r#"{
            "bones":[{"name":"root","y":3}, {"name":"rotor","parent":"root","x":1,"y":2,"length":3}],
            "slots":[{"name":"art","bone":"rotor","attachment":"body"}],
            "skins":{"default":{"art":{"body":{"width":4,"height":4}}}},
            "constraints":[{"type":"physics","name":"rotor","bone":"rotor","x":1,"y":1,"rotate":1}],
            "animations":{"orbit":{"bones":{"rotor":{
                "rotate":[{"value":0},{"time":0.5,"value":70},{"time":1,"value":0}],
                "translate":[{"x":0},{"time":0.5,"x":4,"y":2},{"time":1,"x":0}]
            }}}}
        }"#).unwrap();
        let atlas = Arc::new(Atlas::parse(ATLAS).unwrap());
        let reference = [
            sample_frames(&data, &atlas, false),
            sample_frames(&data, &atlas, true),
        ];
        assert_ne!(reference[0][0], reference[0][1]);
        for (up, down) in reference[0].iter().zip(&reference[1]) {
            assert_eq!(up.indices, down.indices);
            assert_eq!(up.draws, down.draws);
            for (a, b) in up.vertices.iter().zip(&down.vertices) {
                assert!((a.position[0] - b.position[0]).abs() < 0.0001);
                assert!((a.position[1] + b.position[1]).abs() < 0.0001);
                assert_eq!(a.uv, b.uv);
            }
        }

        let barrier = Arc::new(Barrier::new(WORKERS));
        let workers: Vec<_> = (0..WORKERS)
            .map(|worker| {
                let data = Arc::clone(&data);
                let atlas = Arc::clone(&atlas);
                let barrier = Arc::clone(&barrier);
                thread::spawn(move || {
                    barrier.wait();
                    sample_frames(&data, &atlas, worker % 2 == 1)
                })
            })
            .collect();
        for (worker, join) in workers.into_iter().enumerate() {
            assert_eq!(
                join.join().unwrap(),
                reference[worker % 2],
                "worker {worker}"
            );
        }
    }

    #[test]
    fn bounds_expose_world_polygons_and_distinguish_aabb_from_exact_hits() {
        let data = SkeletonData::from_json_str(r#"{
            "bones":[{"name":"root","x":10,"y":-3},{"name":"peg","parent":"root","x":8,"y":2}],
            "slots":[
                {"name":"triangle","bone":"root","attachment":"triangle"},
                {"name":"art","bone":"root","attachment":"art"},
                {"name":"square","bone":"peg","attachment":"square"}
            ],
            "skins":{"default":{
                "triangle":{"triangle":{"type":"boundingbox","vertexCount":3,"vertices":[-2,-1, 2,-1, -2,3]}},
                "art":{"art":{"width":60,"height":60}},
                "square":{"square":{"type":"boundingbox","vertexCount":4,"vertices":[-1,-1, 1,-1, 1,1, -1,1]}}
            }}
        }"#).unwrap();
        let mut skeleton = Skeleton::new(data);
        skeleton.update_world_transform(Physics::None);
        let mut bounds = SkeletonBounds::new();
        bounds.update(&skeleton, true);
        assert_eq!(bounds.aabb(), Some((8.0, -4.0, 11.0, 4.0)));
        assert_eq!(bounds.slot_indices(), &[0, 2]);
        assert_eq!(bounds.polygons()[0], [8.0, -4.0, 12.0, -4.0, 8.0, 0.0]);
        assert!(bounds.aabb_contains_point(11.0, -1.0));
        assert_eq!(bounds.contains_point_slot(11.0, -1.0), None);
        assert_eq!(bounds.contains_point_slot(9.0, -3.0), Some(0));
        assert_eq!(
            bounds.contains_point(&skeleton, 18.0, -1.0).unwrap().name(),
            "square"
        );
        assert!(bounds.aabb_intersects_segment(16.0, -1.0, 20.0, -1.0));
        assert_eq!(
            bounds.intersects_segment_slot(16.0, -1.0, 20.0, -1.0),
            Some(2)
        );
        assert_eq!(
            bounds
                .intersects_segment(&skeleton, 7.0, -3.0, 13.0, -3.0)
                .unwrap()
                .name(),
            "triangle"
        );
        assert!(!bounds.aabb_intersects_segment(6.0, 2.0, 20.0, 2.0));
        assert_eq!(bounds.intersects_segment_slot(12.0, -1.0, 16.0, -1.0), None);
        assert!(polygon_contains_point(&bounds.polygons()[0], 9.0, -3.0));
        assert!(polygon_intersects_segment(
            &bounds.polygons()[1],
            16.0,
            -1.0,
            20.0,
            -1.0
        ));

        bounds.update(&skeleton, false);
        assert!(bounds.aabb().is_none());
        assert_eq!(bounds.contains_point_slot(18.0, -1.0), Some(2));
        skeleton.set_attachment("square", None).unwrap();
        bounds.update(&skeleton, true);
        assert_eq!(bounds.slot_indices(), &[0]);
        assert_eq!(bounds.aabb(), Some((8.0, -4.0, 4.0, 4.0)));
        assert_eq!(bounds.contains_point_slot(18.0, -1.0), None);
    }

    #[test]
    fn physics_solver_clamps_inherited_translation_and_angular_displacement_then_resets() {
        let data = SkeletonData::from_json_str(
            r#"{
            "bones":[{"name":"root"},{"name":"linear","parent":"root"},
                {"name":"angular","parent":"root","x":2,"length":4}],
            "constraints":[
                {"type":"physics","name":"linear","bone":"linear","x":1,"y":1,
                    "limit":4,"strength":0,"inertia":1,"gravity":0,"wind":0},
                {"type":"physics","name":"angular","bone":"angular","rotate":1,
                    "limit":4,"strength":0,"inertia":1,"gravity":0,"wind":0}
            ]
        }"#,
        )
        .unwrap();
        let mut skeleton = Skeleton::new(data);
        skeleton.set_scale(2.0, 3.0);
        skeleton.update_world_transform(Physics::Update);
        assert_eq!(skeleton.find_bone("linear").unwrap().world_x(), 0.0);
        assert_eq!(
            skeleton.find_bone("angular").unwrap().world_rotation_x(),
            0.0
        );

        skeleton.physics_translate(0.0, 100.0);
        skeleton.update(0.125);
        skeleton.update_world_transform(Physics::Update);
        assert_eq!(skeleton.find_bone("linear").unwrap().world_y(), -1.5);
        let angular = skeleton.find_bone("angular").unwrap().world_rotation_x();
        assert!(
            (angular - (-1.5_f32).atan2(8.0).to_degrees()).abs() < 0.001,
            "{angular}"
        );

        skeleton.set_position(40.0, -70.0);
        skeleton.update_world_transform(Physics::Reset);
        assert_eq!(skeleton.find_bone("linear").unwrap().world_y(), -70.0);
        assert_eq!(
            skeleton.find_bone("angular").unwrap().world_rotation_x(),
            0.0
        );
        skeleton.update(0.125);
        skeleton.update_world_transform(Physics::Update);
        assert_eq!(skeleton.find_bone("linear").unwrap().world_x(), 40.0);
        assert_eq!(skeleton.find_bone("linear").unwrap().world_y(), -70.0);
        assert_eq!(
            skeleton.find_bone("angular").unwrap().world_rotation_x(),
            0.0
        );
    }

    #[test]
    fn host_physics_movement_adapter_supports_public_transform_and_wrapped_rotation() {
        use spine2d::PhysicsMovementAdapter;

        struct HostAdapter {
            transform: PhysicsMovementTransform,
        }

        impl PhysicsMovementAdapter for HostAdapter {
            fn read_transform(&self, _read_rotation: bool) -> PhysicsMovementTransform {
                self.transform
            }

            fn world_to_skeleton(&self, x: f32, y: f32, _z: f32) -> [f32; 2] {
                [x, y]
            }
        }

        let data = SkeletonData::from_json_str(
            r#"{
            "bones":[{"name":"root"},{"name":"pendulum","parent":"root","x":2,"length":4}],
            "constraints":[
                {"type":"physics","name":"spring","bone":"pendulum","x":1,"y":1,"rotate":1,
                    "limit":50,"strength":0,"inertia":1,"gravity":0,"wind":0}
            ]
        }"#,
        )
        .unwrap();
        let mut skeleton = Skeleton::new(data);
        skeleton.update_world_transform(Physics::Update);

        let mut movement = SkeletonPhysicsMovement::with_inheritance(1.0, 1.0, 1.0);
        let mut adapter = HostAdapter {
            transform: PhysicsMovementTransform {
                x: 10.0,
                y: 0.0,
                z: 0.0,
                rotation: 175.0,
            },
        };
        // First observation establishes the baseline without injecting an impulse.
        movement.apply_transform_movement(&mut skeleton, &adapter);
        skeleton.update(0.125);
        skeleton.update_world_transform(Physics::Update);
        assert_eq!(skeleton.find_bone("pendulum").unwrap().world_x(), 2.0);
        assert_eq!(
            skeleton.find_bone("pendulum").unwrap().world_rotation_x(),
            0.0
        );

        // Moving across the +180/-180 degree seam wraps cleanly to +10 deg, not -350 deg.
        adapter.transform.x = 14.0;
        adapter.transform.rotation = -175.0;
        movement.apply_transform_movement(&mut skeleton, &adapter);
        skeleton.update(0.125);
        skeleton.update_world_transform(Physics::Update);
        let bone = skeleton.find_bone("pendulum").unwrap();
        assert!(
            bone.world_x() < 2.0,
            "expected inherited translation lag, got {}",
            bone.world_x()
        );
        assert!(
            bone.world_rotation_x().abs() < 45.0,
            "expected wrapped angular delta, got {}",
            bone.world_rotation_x()
        );

        // Invalidating the baseline suppresses any impulse on the next large jump.
        skeleton.update_world_transform(Physics::Reset);
        movement.invalidate_baseline();
        adapter.transform.x = 1000.0;
        adapter.transform.rotation = 0.0;
        movement.apply_transform_movement(&mut skeleton, &adapter);
        skeleton.update(0.125);
        skeleton.update_world_transform(Physics::Update);
        assert_eq!(skeleton.find_bone("pendulum").unwrap().world_x(), 2.0);
    }
}
