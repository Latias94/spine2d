use std::sync::Arc;

use spine2d::{
    Animation, AnimationState, AnimationStateData, AnimationStateEvent, Event, EventData,
    EventTimeline, Skeleton, SkeletonClipper, SkeletonData, Timeline, Triangulator,
    deform_property_id, sequence_property_id,
};

#[test]
fn track_end_clears_only_after_a_mix_out_apply() {
    let data = Arc::new(SkeletonData::default());
    let mut skeleton = Skeleton::new(Arc::clone(&data));
    let mut state = AnimationState::new(AnimationStateData::new(data));
    let entry = state
        .set_animation(0, Animation::new("stop"), false)
        .unwrap();
    entry.set_track_end(&mut state, 0.25);
    assert!(state.apply(&mut skeleton));

    state.update(0.5);
    state.update(0.5);
    assert_eq!(state.track(0), Some(entry));
    assert!(state.apply(&mut skeleton));
    let mut events = Vec::new();
    state.update_with_events(0.0, &mut events);
    assert_eq!(state.track(0), None);
    assert!(matches!(&events[..], [end, dispose]
        if end.entry == entry && matches!(end.event, AnimationStateEvent::End)
            && dispose.entry == entry && matches!(dispose.event, AnimationStateEvent::Dispose)));
}

#[test]
fn setting_a_track_requires_a_fresh_mix_out_of_the_previous_entry() {
    let data = Arc::new(SkeletonData::default());
    let mut skeleton = Skeleton::new(Arc::clone(&data));
    let mut state = AnimationState::new(AnimationStateData::new(data));
    let outgoing = state
        .set_animation(0, Animation::new("outgoing"), false)
        .unwrap();
    outgoing.set_track_end(&mut state, 0.25);
    state.update(0.5);
    assert!(state.apply(&mut skeleton));

    let incoming = state
        .set_animation(0, Animation::new("incoming"), false)
        .unwrap();
    state.update(0.0);
    assert_eq!(incoming.mixing_from(&state), Some(outgoing));
    assert!(state.apply(&mut skeleton));
    state.update(0.0);
    assert_eq!(incoming.mixing_from(&state), None);
    assert!(outgoing.entry(&state).is_none());
}

#[test]
fn queued_empty_animation_uses_the_requested_mix_to_resolve_delay() {
    let mut animation = Animation::new("idle");
    animation.set_duration(1.0);
    let animation = Arc::new(animation);
    for (request, expected) in [(0.0, 0.625), (-0.125, 0.5), (-2.0, 0.0), (0.25, 0.25)] {
        let data = Arc::new(SkeletonData::default());
        let mut skeleton = Skeleton::new(Arc::clone(&data));
        let mut config = AnimationStateData::new(data);
        config.set_default_mix(0.25).unwrap();
        let mut state = AnimationState::new(config);
        let outgoing = state.set_animation(0, &animation, false).unwrap();
        let empty = state.add_empty_animation(0, 0.375, request).unwrap();
        let queued = empty.entry(&state).unwrap();
        assert!(queued.is_empty_animation());
        assert_eq!(queued.mix_duration(), 0.375);
        assert_eq!(queued.track_end(), 0.375);
        assert_eq!(queued.delay(), expected);

        state.update(expected);
        assert!(state.apply(&mut skeleton));
        assert_eq!(state.track(0), Some(outgoing));
        state.update(0.0);
        assert_eq!(state.track(0), Some(empty));
        assert_eq!(empty.mixing_from(&state), Some(outgoing));
    }
}

#[test]
fn reverse_playback_visits_both_event_timelines_at_their_reversed_times() {
    let timeline = |time, name| {
        Timeline::Event(EventTimeline::from_events(vec![Event::new(
            time,
            Arc::new(EventData::new(name)),
        )]))
    };
    let animation = Arc::new(Animation::from_timelines(
        "events",
        1.0,
        Animation::DEFAULT_COLOR,
        vec![timeline(0.25, "early"), timeline(0.75, "late")],
        vec![],
        None,
    ));
    assert_eq!(animation.event_timeline_indices(), &[0, 1]);

    for reverse in [false, true] {
        let data = Arc::new(SkeletonData::default());
        let mut skeleton = Skeleton::new(Arc::clone(&data));
        let mut state = AnimationState::new(AnimationStateData::new(data));
        let entry = state.set_animation(0, &animation, false).unwrap();
        entry.set_reverse(&mut state, reverse);
        assert!(state.apply(&mut skeleton));
        let mut events = Vec::new();
        state.update(0.5);
        assert!(state.apply_with_events(&mut skeleton, &mut events));
        assert_eq!(events.len(), 1);
        state.update(0.5);
        assert!(state.apply_with_events(&mut skeleton, &mut events));
        let names: Vec<_> = events
            .iter()
            .map(|record| match &record.event {
                AnimationStateEvent::Event(event) => event.data().name(),
                AnimationStateEvent::Complete => "complete",
                other => panic!("unexpected playback event: {other:?}"),
            })
            .collect();
        let expected = if reverse {
            ["late", "early", "complete"]
        } else {
            ["early", "late", "complete"]
        };
        assert_eq!(names, expected);
    }
}

#[test]
fn clipping_result_distinguishes_unclipped_partial_removed_and_inverse_triangles() {
    const SQUARE: [f32; 8] = [0.0, 0.0, 4.0, 0.0, 4.0, 4.0, 0.0, 4.0];
    const INSIDE: [f32; 6] = [1.0, 1.0, 3.0, 1.0, 1.0, 3.0];
    const OUTSIDE: [f32; 6] = [5.0, 1.0, 7.0, 1.0, 5.0, 3.0];
    const CROSSING: [f32; 6] = [2.0, 1.0, 6.0, 1.0, 2.0, 3.0];
    const TRIANGLE: [u32; 3] = [0, 1, 2];
    const UVS: [f32; 6] = [0.0, 0.0, 1.0, 0.0, 0.0, 1.0];

    let mut clipper = SkeletonClipper::new();
    assert!(!clipper.clip_triangles(&INSIDE, &TRIANGLE, &UVS, 2));
    assert!(clipper.clipped_triangles().is_empty());

    assert!(clipper.clip_start(&SQUARE, false, false));
    assert!(!clipper.clip_triangles(&INSIDE, &TRIANGLE, &UVS, 2));
    assert_eq!(clipper.clipped_triangles(), &TRIANGLE);
    assert_eq!(clipper.clipped_vertices(), &INSIDE);
    assert_eq!(clipper.clipped_uvs(), &UVS);

    assert!(clipper.clip_triangles(&CROSSING, &TRIANGLE, &UVS, 2));
    assert_eq!(clipper.clipped_triangles().len(), 6);
    assert!(
        clipper
            .clipped_vertices()
            .as_chunks::<2>()
            .0
            .iter()
            .all(|p| p[0] <= 4.0)
    );
    assert!(clipper.clip_triangles(&OUTSIDE, &TRIANGLE, &UVS, 2));
    assert!(clipper.clipped_triangles().is_empty());
    assert!(clipper.clipped_vertices().is_empty());
    assert!(clipper.clipped_uvs().is_empty());

    clipper.clip_end();
    assert!(clipper.clip_start(&SQUARE, true, true));
    assert!(clipper.clip_triangles(&INSIDE, &TRIANGLE, &UVS, 2));
    assert!(clipper.clipped_triangles().is_empty());
    assert!(clipper.clip_triangles(&OUTSIDE, &TRIANGLE, &UVS, 2));
    assert_eq!(clipper.clipped_triangles(), &TRIANGLE);
    assert!(clipper.clip_triangles(&CROSSING, &TRIANGLE, &UVS, 2));
    assert_eq!(clipper.clipped_triangles().len(), 3);
    assert!(
        clipper
            .clipped_vertices()
            .as_chunks::<2>()
            .0
            .iter()
            .all(|p| p[0] >= 4.0)
    );
}

#[test]
fn clipping_handles_concave_winding_duplicate_and_degenerate_points() {
    let mut clipper = SkeletonClipper::new();
    // A valid 3+ vertex convex mask that collapses to a line activates clipping with zero
    // polygons: normal clipping drops all geometry, while inverse clipping preserves it.
    const SAMPLE_TRI: [f32; 6] = [0.0, 0.0, 2.0, 0.0, 1.0, 2.0];
    const SAMPLE_UVS: [f32; 6] = [0.0, 0.0, 1.0, 0.0, 0.5, 1.0];
    assert!(clipper.clip_start(&[0.0, 0.0, 1.0, 0.0, 1.0, 0.0, 2.0, 0.0], true, false));
    assert!(clipper.is_clipping());
    assert!(clipper.clip_triangles(&SAMPLE_TRI, &[0, 1, 2], &SAMPLE_UVS, 2));
    assert!(clipper.clipped_triangles().is_empty());
    clipper.clip_end();
    assert!(!clipper.is_clipping());

    assert!(clipper.clip_start(&[0.0, 0.0, 1.0, 0.0, 1.0, 0.0, 2.0, 0.0], true, true));
    assert!(clipper.clip_triangles(&SAMPLE_TRI, &[0, 1, 2], &SAMPLE_UVS, 2));
    assert_eq!(clipper.clipped_triangles(), &[0, 1, 2]);
    clipper.clip_end();

    // The triangle is wholly inside the notch of the L and inside its convex hull.
    const NOTCH: [f32; 6] = [2.0, 2.0, 2.5, 2.0, 2.0, 2.5];
    const TRIANGLE: [u32; 3] = [0, 1, 2];
    let l_shape = [
        [0.0, 0.0],
        [4.0, 0.0],
        [4.0, 1.0],
        [1.0, 1.0],
        [1.0, 4.0],
        [0.0, 4.0],
    ];
    let reversed: Vec<_> = l_shape.iter().rev().copied().flatten().collect();
    for polygon in [l_shape.as_flattened(), reversed.as_slice()] {
        assert!(clipper.clip_start(polygon, false, false));
        assert!(clipper.clip_triangles_positions(&NOTCH, &TRIANGLE));
        assert!(clipper.clipped_triangles().is_empty());
        clipper.clip_end();
    }

    let mut with_duplicate = l_shape.to_vec();
    with_duplicate.insert(3, l_shape[2]);
    assert!(clipper.clip_start(with_duplicate.as_flattened(), true, false));
    assert!(!clipper.clip_triangles_positions(&NOTCH, &TRIANGLE));
    assert_eq!(clipper.clipped_vertices(), &NOTCH);
}

#[test]
fn decompose_advances_the_shared_edge_across_two_merges_of_a_seven_vertex_polygon() {
    let vertices = [
        0.0, 0.0, 0.0, 3.0, 1.0, 4.0, 3.0, 4.0, 4.0, 3.0, 4.0, 0.0, 6.0, -1.0,
    ];
    // Put the two triangles to be merged on either side of the central fan in the input.
    let triangles = [0, 4, 5, 0, 1, 2, 0, 2, 3, 5, 6, 0, 0, 3, 4];
    let parts = Triangulator::new().decompose(&vertices, &triangles);
    assert_eq!(
        parts,
        vec![vertices[..12].to_vec(), vec![4.0, 0.0, 6.0, -1.0, 0.0, 0.0]]
    );
}

#[test]
fn deform_and_sequence_property_ids_keep_attachment_bits_above_sixteen() {
    for property in [deform_property_id, sequence_property_id] {
        assert_ne!(property(3, 1), property(3, 65_537));
        assert_ne!(property(3, 65_537), property(4, 65_537));
        assert_ne!(property(3, 65_537), property(3, u32::MAX));
    }
    assert_ne!(
        deform_property_id(3, 65_537),
        sequence_property_id(3, 65_537)
    );
}

#[cfg(feature = "json")]
mod json {
    use super::*;
    use serde_json::json;
    use spine2d::{ActiveSkin, AttachmentData, DrawList, Physics, SkeletonRenderer, SkinData};

    fn close(actual: f32, expected: f32) {
        assert!(
            (actual - expected).abs() < 0.001,
            "expected {expected}, got {actual}"
        );
    }

    #[test]
    fn world_constraints_preserve_already_updated_child_transforms_before_moving_parent() {
        let path = json!({"type":"path", "name":"move-parent", "bones":["parent"],
            "target":"path-slot", "positionMode":"fixed", "mixRotate":0});
        let physics = json!({"type":"physics", "name":"move-parent", "bone":"parent",
            "x":1, "y":1, "inertia":1, "strength":0, "damping":1, "wind":0, "gravity":0});
        for (constraint, mode, dx, dy) in [
            (path, Physics::None, 19.0, 8.0),
            (physics, Physics::Update, 4.0, 3.0),
        ] {
            let rig = json!({
                "bones": [
                    {"name":"root"}, {"name":"parent","parent":"root","x":1,"y":2},
                    {"name":"child","parent":"parent","x":2,"y":1},
                    {"name":"tip","parent":"child","x":3},
                    {"name":"anchor","parent":"root","x":9,"y":3},
                    {"name":"follower","parent":"root"}
                ],
                "slots": [{"name":"path-slot","bone":"root","attachment":"rail"}],
                "skins": {"default":{"path-slot":{"rail":{
                    "type":"path","vertexCount":6,"lengths":[12],
                    "vertices":[20,10, 20,10, 24,10, 28,10, 32,10, 32,10]
                }}}},
                "constraints": [
                    {"type":"transform","name":"place-child","source":"anchor","bones":["child"],
                        "properties":{"x":{"to":{"x":{}}},"y":{"to":{"y":{}}}}},
                    constraint,
                    {"type":"transform","name":"read-parent-local","source":"parent","bones":["follower"],
                        "localSource":true,"localTarget":true,
                        "properties":{"x":{"to":{"x":{}}},"y":{"to":{"y":{}}}}}
                ]
            });
            let mut skeleton =
                Skeleton::new(SkeletonData::from_json_str(&rig.to_string()).unwrap());
            skeleton.update_world_transform(Physics::Reset);
            skeleton.physics_translate(-4.0, -3.0);
            skeleton.update(0.125);
            skeleton.update_world_transform(mode);

            let child = skeleton.find_bone("child").unwrap();
            close(child.pose().x, 2.0);
            close(child.applied().x, 8.0);
            close(child.applied().y, 1.0);
            close(child.world_x(), 9.0 + dx);
            close(child.world_y(), 3.0 + dy);
            close(skeleton.find_bone("tip").unwrap().world_x(), 12.0 + dx);
            let follower = skeleton.find_bone("follower").unwrap();
            close(follower.world_x(), 1.0 + dx);
            close(follower.world_y(), 2.0 + dy);
        }
    }

    #[test]
    fn coincident_rotation_keys_snap_the_accumulator_to_the_nearest_full_turn() {
        for (keys, expected) in [
            ([60, 30, 0], [50.0, 35.0, 20.0]),
            ([160, 220, 360], [100.0, 130.0, 200.0]),
        ] {
            let rig = json!({
                "bones":[{"name":"root", "rotation":20}],
                "animations":{"rotate":{"bones":{"root":{"rotate":[
                    {"value":keys[0]}, {"time":0.5,"value":keys[1]}, {"time":1,"value":keys[2]}
                ]}}}}
            });
            let data = SkeletonData::from_json_str(&rig.to_string()).unwrap();
            let mut skeleton = Skeleton::new(Arc::clone(&data));
            let mut state = AnimationState::new(AnimationStateData::new(data));
            let track = state.set_animation(0, "rotate", false).unwrap();
            track.set_alpha(&mut state, 0.5);
            for (time, expected) in [0.0, 0.5, 1.0].into_iter().zip(expected) {
                track.set_track_time(&mut state, time);
                assert!(state.apply(&mut skeleton));
                close(skeleton.root_bone().unwrap().rotation(), expected);
            }
        }
    }

    #[test]
    fn mixing_to_unkeyed_event_and_physics_reset_timelines_restores_all_64_bones() {
        // Same poses and timing as AnimationStateTests.testUnkeyedRotation.
        let bones: Vec<_> = (0..64)
            .map(|index| {
                let mut bone = json!({"name":format!("bone{index}"),"rotation":20});
                if index > 0 {
                    bone["parent"] = json!("bone0");
                }
                bone
            })
            .collect();
        let keyed: serde_json::Map<_, _> = (0..64)
            .map(|index| {
                (
                    format!("bone{index}"),
                    json!({"rotate":[{"value":60},{"time":1,"value":60}]}),
                )
            })
            .collect();
        let rig = json!({
            "bones":bones, "events":{"beat":{}},
            "animations":{
                "keyed":{"bones":keyed},
                "events":{"events":[{"name":"beat"}, {"time":1,"name":"beat"}]},
                "reset":{"physics":{"":{"reset":[{}, {"time":1}]}}}
            }
        });
        let data = SkeletonData::from_json_str(&rig.to_string()).unwrap();
        for unkeyed in ["events", "reset"] {
            let animation = data.find_animation(unkeyed).unwrap();
            assert!(animation.bones().is_empty());
            assert_eq!(animation.timelines().len(), 1);
            let mut skeleton = Skeleton::new(Arc::clone(&data));
            let mut config = AnimationStateData::new(Arc::clone(&data));
            config.set_default_mix(0.5).unwrap();
            let mut state = AnimationState::new(config);
            state.set_animation(0, "keyed", true).unwrap();
            assert!(state.apply(&mut skeleton));
            assert!(skeleton.bones().iter().all(|bone| bone.rotation() == 80.0));
            let entry = state.set_animation(0, unkeyed, true).unwrap();
            for expected in [50.0, 20.0, 20.0] {
                state.update(0.25);
                assert!(state.apply(&mut skeleton));
                for bone in skeleton.bones() {
                    close(bone.rotation(), expected);
                }
            }
            assert_eq!(entry.mixing_from(&state), None);
        }
    }

    #[test]
    fn draw_list_preserves_mesh_indices_beyond_u16() {
        const VERTEX_COUNT: u32 = 65_538;
        let mut positions = Vec::with_capacity(VERTEX_COUNT as usize * 2);
        let mut uvs = Vec::with_capacity(positions.capacity());
        for triangle in 0..VERTEX_COUNT / 3 {
            let x = (triangle * 2) as f32;
            positions.extend([x, 0.0, x + 1.0, 0.0, x, 1.0]);
            uvs.extend([0, 0, 1, 0, 0, 1]);
        }
        let rig = json!({
            "bones":[{"name":"root"}],
            "slots":[{"name":"quad","bone":"root","attachment":"quad"},
                {"name":"large","bone":"root","attachment":"large"}],
            "skins":{"default":{
                "quad":{"quad":{"width":1,"height":1}},
                "large":{"large":{"type":"mesh", "vertices":positions, "uvs":uvs,
                    "triangles":(0..VERTEX_COUNT).collect::<Vec<_>>()}}
            }}
        });
        let mut skeleton = Skeleton::new(SkeletonData::from_json_str(&rig.to_string()).unwrap());
        skeleton.update_world_transform(Physics::None);
        let mut draws = DrawList::new();
        SkeletonRenderer::new().render(&skeleton, None, &mut draws);
        assert_eq!(draws.vertices.len(), VERTEX_COUNT as usize + 4);
        assert_eq!(draws.indices.len(), VERTEX_COUNT as usize + 6);
        let last = VERTEX_COUNT + 3;
        assert_eq!(
            &draws.indices[draws.indices.len() - 3..],
            &[last - 2, last - 1, last]
        );
        assert_eq!(draws.vertices[last as usize].position, [43_690.0, 1.0]);
    }

    #[test]
    fn shared_data_can_solve_all_five_constraints_in_both_y_conventions() {
        let data = SkeletonData::from_json_str(r#"{
            "bones":[
                {"name":"root"}, {"name":"upper","parent":"root","x":1,"y":1,"length":3},
                {"name":"lower","parent":"upper","x":3,"length":2},
                {"name":"aim","parent":"root","x":4,"y":4,"rotation":25},
                {"name":"copy","parent":"root"}, {"name":"rider","parent":"root"},
                {"name":"spring","parent":"root","y":2,"length":4},
                {"name":"slid","parent":"root","y":1}
            ],
            "slots":[{"name":"path","bone":"root","attachment":"rail"}],
            "skins":{"default":{"path":{"rail":{"type":"path","vertexCount":6,
                "vertices":[1,3, 1,3, 3,4, 5,5, 7,6, 7,6], "lengths":[6.708204]}}}},
            "constraints":[
                {"type":"ik","name":"aim","target":"aim","bones":["upper","lower"]},
                {"type":"transform","name":"copy","source":"aim","bones":["copy"],
                    "properties":{"rotate":{"to":{"rotate":{}}},"y":{"to":{"y":{}}}}},
                {"type":"path","name":"ride","target":"path","bones":["rider"],
                    "positionMode":"percent","position":0.5},
                {"type":"physics","name":"spring","bone":"spring","rotate":1,"y":1,"gravity":1},
                {"type":"slider","name":"slider","animation":"slide","bone":"aim",
                    "property":"y","scale":0.125}
            ],
            "animations":{"slide":{"bones":{"slid":{"translatey":[{"value":0},{"time":1,"value":6}]}}}}
        }"#).unwrap();
        let mut up = Skeleton::new(Arc::clone(&data));
        let mut down = Skeleton::new(data);
        down.set_y_down(true);
        assert!(Arc::ptr_eq(up.data_arc(), down.data_arc()));
        assert!(!up.is_y_down());
        assert!(down.is_y_down());
        assert_eq!(up.constraints().len(), 5);
        assert!(
            up.constraints()
                .iter()
                .all(spine2d::ConstraintRef::is_active)
        );

        for _ in 0..40 {
            for skeleton in [&mut down, &mut up] {
                skeleton.update(1.0 / 60.0);
                skeleton.update_world_transform(Physics::Update);
            }
            for (a, b) in up.bones().iter().zip(down.bones()) {
                for (expected, actual) in [
                    (a.world_x(), b.world_x()),
                    (-a.world_y(), b.world_y()),
                    (a.a(), b.a()),
                    (a.b(), b.b()),
                    (-a.c(), b.c()),
                    (-a.d(), b.d()),
                ] {
                    close(actual, expected);
                }
            }
        }
        let (tip_x, tip_y) = up.find_bone("lower").unwrap().local_to_world(2.0, 0.0);
        close(tip_x, 4.0);
        close(tip_y, 4.0);
        close(up.find_bone("copy").unwrap().world_rotation_x(), 25.0);
        close(up.find_bone("rider").unwrap().world_y(), 4.5);
        assert!(up.find_bone("spring").unwrap().world_rotation_x().abs() > 0.01);
        close(up.slider_constraints()[0].applied_time(), 0.5);
        close(down.slider_constraints()[0].applied_time(), 0.5);
        close(up.find_bone("slid").unwrap().world_y(), 4.0);
    }

    #[test]
    fn slider_constrains_cross_slot_deform_and_sequence_poses_in_isolation() {
        let data = SkeletonData::from_json_str(
            r#"{
            "bones":[{"name":"root"}],
            "slots":[{"name":"source","bone":"root","attachment":"mesh"},
                {"name":"linked","bone":"root","attachment":"mesh"}],
            "skins":{"default":{
                "source":{"mesh":{"type":"mesh","uvs":[0,0, 1,0, 0,1],
                    "vertices":[0,0, 1,0, 0,1],"triangles":[0,1,2],
                    "sequence":{"count":3,"start":1,"digits":2}}},
                "linked":{"mesh":{"type":"mesh","source":"mesh","slot":"source"}}
            }},
            "constraints":[{"type":"slider","name":"slider","animation":"slide","time":0.25}],
            "animations":{"slide":{"attachments":{"default":{"source":{"mesh":{
                "deform":[{"offset":1,"vertices":[2]}],
                "sequence":[{"mode":"hold","index":2,"delay":0.1}]
            }}}}}}
        }"#,
        )
        .unwrap();
        let mut skeleton = Skeleton::new(data);
        for slot in skeleton.slots_mut() {
            slot.set_sequence_index(1);
        }
        for _ in 0..3 {
            skeleton.update_world_transform(Physics::None);
            for slot in skeleton.slots() {
                assert!(!std::ptr::eq(slot.pose(), slot.applied()));
                assert!(slot.deform().is_empty());
                assert_eq!(slot.sequence_index(), 1);
                assert_eq!(slot.applied_deform(), &[0.0, 2.0, 1.0, 0.0, 0.0, 1.0]);
                assert_eq!(slot.applied_sequence_index(), 2);
            }
        }
        skeleton.slider_constraints_mut()[0].set_mix(0.0);
        skeleton.update_world_transform(Physics::None);
        for slot in skeleton.slots() {
            assert!(slot.applied_deform().is_empty());
            assert_eq!(slot.applied_sequence_index(), 1);
        }
    }

    #[test]
    fn clip_end_slot_can_start_the_next_clip_in_the_same_draw_pass() {
        let data = SkeletonData::from_json_str(
            r#"{
            "bones":[{"name":"root"}],
            "slots":[
                {"name":"clip-a","bone":"root","attachment":"clip"},
                {"name":"left","bone":"root","attachment":"left"},
                {"name":"clip-b","bone":"root","attachment":"clip"},
                {"name":"right","bone":"root","attachment":"right"},
                {"name":"end-b","bone":"root"},
                {"name":"free","bone":"root","attachment":"free"}
            ],
            "skins":{"default":{
                "clip-a":{"clip":{"type":"clipping","end":"clip-b","vertexCount":4,
                    "vertices":[-3,-1, -1,-1, -1,1, -3,1]}},
                "clip-b":{"clip":{"type":"clipping","end":"end-b","vertexCount":4,
                    "vertices":[1,-1, 3,-1, 3,1, 1,1]}},
                "left":{"left":{"width":8,"height":4}},
                "right":{"right":{"width":8,"height":4}},
                "free":{"free":{"width":8,"height":4}}
            }}
        }"#,
        )
        .unwrap();
        let mut skeleton = Skeleton::new(data);
        skeleton.update_world_transform(Physics::None);
        let mut out = DrawList::new();
        SkeletonRenderer::new().render(&skeleton, None, &mut out);
        assert_eq!(out.draws.len(), 3);
        for (draw, (texture, min, max)) in out.draws.iter().zip([
            ("left", -3.0, -1.0),
            ("right", 1.0, 3.0),
            ("free", -4.0, 4.0),
        ]) {
            assert_eq!(draw.texture_path.as_ref(), texture);
            let xs = out.indices[draw.first_index..draw.first_index + draw.index_count]
                .iter()
                .map(|i| out.vertices[*i as usize].position[0]);
            close(xs.clone().fold(f32::INFINITY, f32::min), min);
            close(xs.fold(f32::NEG_INFINITY, f32::max), max);
        }
        skeleton.set_attachment("free", None).unwrap();
        let bounds = skeleton
            .render_bounds(None, &mut SkeletonClipper::new())
            .unwrap();
        for (actual, expected) in [bounds.0, bounds.1, bounds.2, bounds.3]
            .into_iter()
            .zip([-3.0, -1.0, 6.0, 2.0])
        {
            close(actual, expected);
        }
    }

    #[test]
    fn self_referencing_additive_transform_reads_live_source_without_pose_drift() {
        let data = SkeletonData::from_json_str(
            r#"{
            "bones":[{"name":"root"},{"name":"source","parent":"root","x":2},
                {"name":"follower","parent":"root","x":1}],
            "constraints":[{"type":"transform","name":"double","source":"source",
                "bones":["source","follower"],"localSource":true,"localTarget":true,
                "additive":true,"properties":{"x":{"to":{"x":{}}}}}]
        }"#,
        )
        .unwrap();
        let mut skeleton = Skeleton::new(data);
        let root = skeleton.root_bone().unwrap();
        assert!(std::ptr::eq(root.pose(), root.applied()));
        for _ in 0..8 {
            skeleton.update_world_transform(Physics::None);
            let source = skeleton.find_bone("source").unwrap();
            let follower = skeleton.find_bone("follower").unwrap();
            assert!(!std::ptr::eq(source.pose(), source.applied()));
            assert!(!std::ptr::eq(follower.pose(), follower.applied()));
            assert_eq!(source.pose().x, 2.0);
            assert_eq!(follower.pose().x, 1.0);
            assert_eq!(source.applied().x, 4.0);
            assert_eq!(follower.applied().x, 5.0);
            assert_eq!(follower.world_x(), 5.0);
        }
    }

    #[test]
    fn two_bone_ik_with_non_normal_inherit_preserves_world_modified_children() {
        for (upper, lower) in [("onlyTranslation", "normal"), ("normal", "onlyTranslation")] {
            let rig = json!({
                "bones":[{"name":"root"},
                    {"name":"upper","parent":"root","length":2,"inherit":upper},
                    {"name":"lower","parent":"upper","x":2,"length":3,"inherit":lower},
                    {"name":"tip","parent":"lower","x":3},
                    {"name":"anchor","parent":"root","x":9,"y":2}],
                "constraints":[
                    {"type":"transform","name":"place","source":"anchor","bones":["lower"],
                        "properties":{"x":{"to":{"x":{}}},"y":{"to":{"y":{}}}}},
                    {"type":"ik","name":"skip","target":"anchor","bones":["upper","lower"]}
                ]
            });
            let mut skeleton =
                Skeleton::new(SkeletonData::from_json_str(&rig.to_string()).unwrap());
            skeleton.update_world_transform(Physics::None);
            let child = skeleton.find_bone("lower").unwrap();
            assert_eq!(child.world_x(), 9.0);
            assert_eq!(child.world_y(), 2.0);
            assert_eq!(child.applied().x, 2.0);
            assert_eq!(skeleton.find_bone("tip").unwrap().world_x(), 12.0);
        }
    }

    #[test]
    fn looped_slider_resolves_signed_time_and_handles_zero_duration() {
        let data = SkeletonData::from_json_str(r#"{
            "bones":[{"name":"root","x":-0.25},{"name":"sample","parent":"root"}],
            "constraints":[
                {"type":"slider","name":"looped","bone":"root","property":"x","loop":true,"animation":"sample"},
                {"type":"slider","name":"zero-duration","bone":"root","property":"x","loop":true,"animation":"zero"}
            ],
            "animations":{"sample":{"bones":{"sample":{"translatey":[{"value":0},{"time":1,"value":8}]}}},"zero":{}}
        }"#).unwrap();
        let mut skeleton = Skeleton::new(data);
        skeleton.update_world_transform(Physics::None);
        assert_eq!(skeleton.slider_constraints()[0].applied_time(), 0.75);
        assert_eq!(skeleton.slider_constraints()[1].applied_time(), 0.0);
        assert_eq!(skeleton.find_bone("sample").unwrap().world_y(), 6.0);
        skeleton.bones_mut()[0].set_x(0.25);
        skeleton.update_world_transform(Physics::None);
        assert_eq!(skeleton.slider_constraints()[1].applied_time(), 0.25);
    }

    #[test]
    fn setting_the_same_attachment_keeps_its_sequence_index() {
        let data = SkeletonData::from_json_str(
            r#"{
            "bones":[{"name":"root"}], "slots":[{"name":"art","bone":"root","attachment":"a"}],
            "skins":{"default":{"art":{
                "a":{"sequence":{"count":3,"start":1,"digits":2}}, "b":{}
            }}}
        }"#,
        )
        .unwrap();
        let mut skeleton = Skeleton::new(data);
        skeleton.slots_mut()[0].set_sequence_index(2);
        let attachment = Arc::clone(skeleton.slots()[0].pose().attachment_arc().unwrap());
        skeleton.set_attachment("art", Some("a")).unwrap();
        assert!(Arc::ptr_eq(
            skeleton.slots()[0].pose().attachment_arc().unwrap(),
            &attachment
        ));
        assert_eq!(skeleton.slots()[0].sequence_index(), 2);
        skeleton.set_attachment("art", Some("b")).unwrap();
        assert_eq!(skeleton.slots()[0].sequence_index(), -1);
    }

    #[test]
    fn add_skin_shares_attachments_and_copy_skin_creates_linked_mesh_copies() {
        let data = SkeletonData::from_json_str(r#"{
            "bones":[{"name":"root"}],
            "slots":[{"name":"art","bone":"root","attachment":"mesh"}],
            "skins":{"wardrobe":{"art":{
                "mesh":{"type":"mesh","uvs":[0,0, 1,0, 0,1],"vertices":[0,0, 1,0, 0,1],"triangles":[0,1,2]},
                "region":{"width":2,"height":3}
            }}}
        }"#).unwrap();
        let source = data.find_skin("wardrobe").unwrap();
        let mut added = SkinData::for_skeleton("added", data.id());
        let mut copied = SkinData::for_skeleton("copied", data.id());
        added.add_skin(source).unwrap();
        copied.copy_skin(source).unwrap();
        for key in ["mesh", "region"] {
            let attachment = source.attachment_arc(0, key).unwrap();
            assert!(Arc::ptr_eq(
                attachment,
                added.attachment_arc(0, key).unwrap()
            ));
            assert!(!Arc::ptr_eq(
                attachment,
                copied.attachment_arc(0, key).unwrap()
            ));
        }
        let (Some(AttachmentData::Mesh(source_mesh)), Some(AttachmentData::Mesh(copied_mesh))) =
            (source.attachment(0, "mesh"), copied.attachment(0, "mesh"))
        else {
            panic!("expected two meshes")
        };
        assert!(std::ptr::eq(source_mesh.vertices(), copied_mesh.vertices()));
        assert_eq!(source_mesh.triangles(), copied_mesh.triangles());

        let mut skeleton = Skeleton::new(data);
        for skin in [Arc::new(added), Arc::new(copied)] {
            skeleton.set_custom_skin(Arc::clone(&skin)).unwrap();
            assert!(
                matches!(skeleton.active_skin(), ActiveSkin::Custom(active) if Arc::ptr_eq(active, &skin))
            );
            assert!(Arc::ptr_eq(
                skeleton.slots()[0].pose().attachment_arc().unwrap(),
                skin.attachment_arc(0, "mesh").unwrap()
            ));
        }
    }
}

#[cfg(feature = "binary")]
#[test]
fn binary_slider_mix_flag_distinguishes_omitted_default_one_and_explicit_values() {
    for (flags, explicit_mix, expected) in
        [(0, None, 0.0), (16, None, 1.0), (48, Some(0.25_f32), 0.25)]
    {
        let mut bytes = vec![0; 8]; // Hash.
        bytes.extend_from_slice(b"\x074.3.00");
        bytes.extend([0; 16]); // Bounds.
        bytes.extend(100.0_f32.to_be_bytes());
        bytes.extend([0; 4]); // Nonessential flag, strings, bones, slots.
        bytes.extend_from_slice(b"\x01\x07slider\x04"); // One constraint, name, slider type.
        bytes.push(flags);
        if let Some(mix) = explicit_mix {
            bytes.extend(mix.to_be_bytes());
        }
        bytes.extend_from_slice(b"\x00\x00\x00\x01\x06drive"); // Skins, events, one animation.
        bytes.extend([0; 13]); // Empty timeline sections and slider binding to animation zero.
        let data = SkeletonData::from_skel_bytes(&bytes).unwrap();
        assert_eq!(data.slider_constraints()[0].setup_mix(), expected);
        assert_eq!(
            Skeleton::new(data).slider_constraints()[0].applied_mix(),
            expected
        );
    }
}
