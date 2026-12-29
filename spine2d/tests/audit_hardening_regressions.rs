use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use spine2d::{
    Animation, AnimationState, AnimationStateData, AnimationStateEvent, Atlas, Error, Skeleton,
    SkeletonClipper, SkeletonData, TrackEntryHandle, Triangulator, polygon_contains_point,
    polygon_intersects_segment,
};

#[test]
fn atlas_rejects_u32_bounds_overflow_and_preserves_exact_integer_region_size() {
    let overflow = "page.png\nsize: 64,64\nregion\nbounds: 4294967290,0,10,10\n";
    assert!(matches!(
        Atlas::parse(overflow),
        Err(Error::AtlasParse { message }) if message.contains("overflow")
    ));

    // Classic f32 roundtrip truncation case: page width 10, x=4, w=1 -> ((0.5 - 0.4) * 10) < 1.0.
    let atlas = Atlas::parse("page.png\nsize: 10,10\npatch\nbounds: 4,4,1,1\n").unwrap();
    let region = atlas.find_region("patch").unwrap();
    assert_eq!(region.region_width(), 1);
    assert_eq!(region.region_height(), 1);
}

#[test]
fn public_geometry_and_bounds_handle_malformed_inputs_and_degenerate_triangles() {
    // Odd coordinate lengths must never panic.
    assert!(!polygon_contains_point(
        &[0.0, 0.0, 1.0, 0.0, 0.0],
        0.1,
        0.1
    ));
    assert!(!polygon_intersects_segment(
        &[0.0, 0.0, 1.0, 0.0, 0.0],
        0.0,
        0.0,
        1.0,
        1.0
    ));

    let mut tri = Triangulator::new();
    let out = tri.decompose(&[0.0, 0.0, 1.0, 0.0], &[0, 1, 999]);
    assert!(out.is_empty());

    let mut clipper = SkeletonClipper::new();
    assert!(clipper.clip_start(&[0.0, 0.0, 10.0, 0.0, 10.0, 10.0, 0.0, 10.0], true, false));
    // Out-of-bounds indices and invalid stride must not panic.
    assert!(!clipper.clip_triangles(&[0.0, 0.0], &[0, 1, 2], &[0.0, 0.0], 1));
    let _ = clipper.clip_triangles(&[0.0, 0.0, 1.0, 1.0], &[0, 1, 99], &[0.0, 0.0, 1.0, 1.0], 2);

    // Zero-area source triangle partially inside clip mask must never emit NaN/Inf UVs.
    let degen_verts = [-5.0, 5.0, 5.0, 5.0, 15.0, 5.0];
    let degen_uvs = [0.0, 0.0, 0.5, 0.5, 1.0, 1.0];
    clipper.clip_triangles(&degen_verts, &[0, 1, 2], &degen_uvs, 2);
    assert!(clipper.clipped_uvs().iter().all(|v| v.is_finite()));
    clipper.clip_end();

    assert!(clipper.clip_start(&[0.0, 0.0, 10.0, 0.0, 10.0, 10.0, 0.0, 10.0], true, true));
    clipper.clip_triangles(&degen_verts, &[0, 1, 2], &degen_uvs, 2);
    assert!(clipper.clipped_uvs().iter().all(|v| v.is_finite()));
    clipper.clip_end();
}

#[test]
fn animation_state_hardening_guards_listeners_unwind_tracks_delay_and_deep_mix_chain() {
    let data = Arc::new(SkeletonData::default());
    let anim_a = Arc::new(Animation::new("a"));
    let anim_b = Arc::new(Animation::new("b"));
    let mut state = AnimationState::new(AnimationStateData::new(Arc::clone(&data)));

    // 1. Huge track index fails gracefully without panicking/OOM.
    assert!(matches!(
        state.set_animation(usize::MAX, &anim_a, false),
        Err(Error::InvalidValue { .. })
    ));

    // 2. Listener unsubscribing inside its own End callback must NOT receive Dispose.
    let events_seen = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&events_seen);
    let handle = state.set_animation(0, &anim_a, false).unwrap();
    handle.set_listener(
        &mut state,
        move |st: &mut AnimationState, h: TrackEntryHandle, ev: &AnimationStateEvent| {
            counter.fetch_add(1, Ordering::SeqCst);
            if matches!(ev, AnimationStateEvent::End) {
                h.clear_listener(st);
            }
        },
    );
    state.clear_track(0);
    assert_eq!(
        events_seen.load(Ordering::SeqCst),
        1,
        "entry listener should not be restored after clear_listener inside End"
    );

    // 3. Premature dispose_track_entry on a live queued entry must not stall queue progression.
    let mut state = AnimationState::new(AnimationStateData::new(Arc::clone(&data)));
    state.set_manual_track_entry_disposal(true);
    let _first = state.set_animation(0, &anim_a, false).unwrap();
    let queued = state.add_animation(0, &anim_b, false, 0.0).unwrap();
    state.dispose_track_entry(queued); // Must be ignored while live/queued!
    assert!(queued.entry(&state).is_some());

    // 4. NaN delay is sanitized and does not stall queue progression.
    let h = state.add_animation(1, &anim_a, false, f32::NAN).unwrap();
    assert!(!h.entry(&state).unwrap().delay().is_nan());
    h.set_delay(&mut state, f32::NAN);
    assert!(!h.entry(&state).unwrap().delay().is_nan());

    // 5. Caught panic inside a listener must not permanently block dispatch.
    let mut panic_state = AnimationState::new(AnimationStateData::new(Arc::clone(&data)));
    panic_state.set_listener(
        |_: &mut AnimationState, _: TrackEntryHandle, ev: &AnimationStateEvent| {
            if matches!(ev, AnimationStateEvent::Start) {
                panic!("boom");
            }
        },
    );
    let _ = catch_unwind(AssertUnwindSafe(|| {
        let _ = panic_state.set_animation(0, &anim_a, false);
    }));
    let after = Arc::new(AtomicUsize::new(0));
    let after_c = Arc::clone(&after);
    panic_state.set_listener(
        move |_: &mut AnimationState, _: TrackEntryHandle, _: &AnimationStateEvent| {
            after_c.fetch_add(1, Ordering::SeqCst);
        },
    );
    panic_state.clear_track(0);
    assert!(
        after.load(Ordering::SeqCst) > 0,
        "event draining must recover after caught listener panic"
    );

    // 6. Deep 1,500-entry mixing chain updates and applies iteratively without stack overflow.
    let mut deep_state = AnimationState::new(AnimationStateData::new(Arc::clone(&data)));
    deep_state.data_mut().set_default_mix(10.0).unwrap();
    for i in 0..1500 {
        let a = if i % 2 == 0 { &anim_a } else { &anim_b };
        deep_state.set_animation(0, a, true).unwrap();
    }
    let mut skeleton = Skeleton::new(Arc::clone(&data));
    deep_state.update(0.016);
    deep_state.try_apply(&mut skeleton).unwrap();

    // 7. rebind_data clears tracks cleanly and binds to new SkeletonData.
    let other_data = Arc::new(SkeletonData::default());
    deep_state.rebind_data(AnimationStateData::new(Arc::clone(&other_data)));
    assert_eq!(deep_state.track_count(), 0);
    let mut other_skeleton = Skeleton::new(other_data);
    deep_state.try_apply(&mut other_skeleton).unwrap();
}

#[cfg(feature = "json")]
mod json_hardening {
    use super::*;
    use spine2d::{
        DrawList, DrawListOptions, LoadLimits, MixFrom, Physics, SkeletonBounds, SkeletonRenderer,
        SkinData,
    };

    #[test]
    fn physics_huge_time_jump_terminates_cleanly_without_hanging() {
        let data = SkeletonData::from_json_str(
            r#"{
            "skeleton": {"spine": "4.3.00"},
            "bones": [{"name": "root"}, {"name": "tip", "parent": "root", "x": 10, "length": 10}],
            "constraints": [
                {"type": "physics", "name": "p", "bone": "tip", "x": 1, "y": 1, "rotate": 1, "scaleX": 1, "fps": 1000, "mix": 1}
            ]
        }"#,
        )
        .unwrap();
        let mut skel = Skeleton::new(data);
        skel.update_world_transform(Physics::Update);
        // Huge finite forward time jump where f32 `a - step == a` would otherwise loop forever.
        skel.set_time(1.0e12);
        skel.update_world_transform(Physics::Update);
        assert!(skel.bones()[1].world_x().is_finite());
        assert!(skel.bones()[1].world_y().is_finite());

        // Excessive fps (> 1_000_000) is rejected by loader validation.
        let bad_fps = r#"{
            "skeleton": {"spine": "4.3.00"},
            "bones": [{"name": "root"}],
            "constraints": [{"type": "physics", "name": "p", "bone": "root", "fps": 2000000}]
        }"#;
        assert!(matches!(
            SkeletonData::from_json_str(bad_fps),
            Err(Error::Validation { .. })
        ));
    }

    #[test]
    fn deep_bone_chain_builds_cache_and_resets_world_iteratively_without_stack_overflow() {
        let mut bones = String::from(r#"[{"name":"b0"}"#);
        for i in 1..2500 {
            bones.push_str(&format!(
                r#",{{"name":"b{i}","parent":"b{}","x":1}}"#,
                i - 1
            ));
        }
        bones.push(']');
        let json = format!(
            r#"{{
            "skeleton": {{"spine": "4.3.00"}},
            "bones": {bones},
            "constraints": [
                {{"type": "transform", "name": "leaf_first", "order": 0, "bones": ["b2499"], "source": "b0", "local": false, "properties": {{"x": {{"x": 1}}}}}},
                {{"type": "transform", "name": "root_second", "order": 1, "bones": ["b1"], "source": "b0", "local": false, "properties": {{"x": {{"x": 1}}}}}}
            ]
        }}"#
        );
        let data = SkeletonData::from_json_str(&json).unwrap();
        let mut skel = Skeleton::new(data);
        skel.update_world_transform(Physics::None);
        assert!(skel.bones()[2499].world_x().is_finite());
    }

    #[test]
    fn sparse_skins_over_many_slots_stay_within_decoded_budget() {
        let mut slots = String::from("[");
        for i in 0..400 {
            if i > 0 {
                slots.push(',');
            }
            slots.push_str(&format!(r#"{{"name":"s{i}","bone":"root"}}"#));
        }
        slots.push(']');
        let mut skins = String::from("[");
        for i in 0..50 {
            if i > 0 {
                skins.push(',');
            }
            skins.push_str(&format!(
                r#"{{"name":"k{i}","attachments":{{"s0":{{"r":{{"width":4,"height":4}}}}}}}}"#
            ));
        }
        skins.push(']');
        let json = format!(
            r#"{{"skeleton":{{"spine":"4.3.00"}},"bones":[{{"name":"root"}}],"slots":{slots},"skins":{skins}}}"#
        );
        // Dense allocation would allocate 50 * 400 = 20,000 IndexMaps (> 1 MiB); sparse allocates 50.
        let limits = LoadLimits {
            max_decoded_bytes: 256 * 1024,
            ..LoadLimits::default()
        };
        let data = SkeletonData::from_json_str_with_limits(&json, 1.0, limits).unwrap();
        assert_eq!(data.skins().len(), 50);
    }

    #[test]
    fn reverse_sequence_near_i32_max_never_overflows() {
        let data = SkeletonData::from_json_str(
            r#"{
            "skeleton": {"spine": "4.3.00"},
            "bones": [{"name": "root"}],
            "slots": [{"name": "s", "bone": "root", "attachment": "r"}],
            "skins": [{"name": "default", "attachments": {"s": {"r": {
                "width": 8, "height": 8, "sequence": {"count": 4, "digits": 2}
            }}}}],
            "animations": {
                "once_rev": {"attachments": {"default": {"s": {"r": {"sequence": [
                    {"time": 0, "mode": "onceReverse", "index": 2147483640, "delay": 0.01}
                ]}}}}},
                "pp_rev": {"attachments": {"default": {"s": {"r": {"sequence": [
                    {"time": 0, "mode": "pingpongReverse", "index": 2147483640, "delay": 0.01}
                ]}}}}}
            }
        }"#,
        )
        .unwrap();
        let mut skel = Skeleton::new(Arc::clone(&data));
        for name in ["once_rev", "pp_rev"] {
            let anim = data.find_animation(name).unwrap();
            anim.try_apply(
                &mut skel,
                0.0,
                1.0,
                false,
                None,
                1.0,
                MixFrom::Setup,
                false,
                false,
                false,
            )
            .unwrap();
            let idx = skel.slots()[0].pose().sequence_index();
            assert!((0..4).contains(&idx), "{name}: got {idx}");
        }
    }

    #[test]
    fn linked_mesh_depth_is_order_independent_and_preserves_direct_timeline_parent() {
        let forward = r#"{
            "skeleton": {"spine": "4.3.00"},
            "bones": [{"name": "root"}],
            "slots": [{"name": "s", "bone": "root"}],
            "skins": [{"name": "default", "attachments": {"s": {
                "root_m": {"type": "mesh", "uvs": [0,0, 1,0, 0,1], "vertices": [0,0, 1,0, 0,1], "triangles": [0,1,2]},
                "mid_m": {"type": "linkedmesh", "parent": "root_m", "timelines": true},
                "leaf_m": {"type": "linkedmesh", "parent": "mid_m", "timelines": true}
            }}}],
            "animations": {"deform_mid": {"attachments": {"default": {"s": {"mid_m": {"deform": [
                {"time": 0, "vertices": [5, 0, 5, 0, 5, 0]}
            ]}}}}}}
        }"#;
        let reverse = r#"{
            "skeleton": {"spine": "4.3.00"},
            "bones": [{"name": "root"}],
            "slots": [{"name": "s", "bone": "root"}],
            "skins": [{"name": "default", "attachments": {"s": {
                "leaf_m": {"type": "linkedmesh", "parent": "mid_m", "timelines": true},
                "mid_m": {"type": "linkedmesh", "parent": "root_m", "timelines": true},
                "root_m": {"type": "mesh", "uvs": [0,0, 1,0, 0,1], "vertices": [0,0, 1,0, 0,1], "triangles": [0,1,2]}
            }}}]
        }"#;
        let tight = LoadLimits {
            max_linked_mesh_depth: 1,
            ..LoadLimits::default()
        };
        assert!(matches!(
            SkeletonData::from_json_str_with_limits(forward, 1.0, tight),
            Err(Error::LimitExceeded {
                limit: "max_linked_mesh_depth",
                ..
            })
        ));
        assert!(matches!(
            SkeletonData::from_json_str_with_limits(reverse, 1.0, tight),
            Err(Error::LimitExceeded {
                limit: "max_linked_mesh_depth",
                ..
            })
        ));

        // Direct parent timeline: deform keyed on `mid_m` drives `leaf_m` (whose direct parent is `mid_m`).
        let data = SkeletonData::from_json_str(forward).unwrap();
        let mut skel = Skeleton::new(Arc::clone(&data));
        skel.set_attachment("s", Some("leaf_m")).unwrap();
        data.find_animation("deform_mid")
            .unwrap()
            .try_apply(
                &mut skel,
                0.0,
                0.0,
                false,
                None,
                1.0,
                MixFrom::Setup,
                false,
                false,
                false,
            )
            .unwrap();
        assert!(!skel.slots()[0].pose().deform().is_empty());
    }

    #[test]
    fn skin_composition_guards_owner_unique_copy_ids_and_non_mesh_timelines() {
        let json = r#"{
            "skeleton": {"spine": "4.3.00"},
            "bones": [{"name": "root"}],
            "slots": [{"name": "s", "bone": "root", "attachment": "r"}],
            "skins": [
                {"name": "default", "attachments": {"s": {"r": {
                    "width": 8, "height": 8, "sequence": {"count": 4, "digits": 2}
                }}}},
                {"name": "alt", "attachments": {"s": {"r": {"width": 16, "height": 16}}}}
            ],
            "animations": {"seq": {"attachments": {"default": {"s": {"r": {"sequence": [
                {"time": 0, "mode": "hold", "index": 2}
            ]}}}}}}
        }"#;
        let data_a = SkeletonData::from_json_str(json).unwrap();
        let data_b = SkeletonData::from_json_str(json).unwrap();

        // Cross-skeleton add_skin & copy_skin fail atomically.
        let mut custom = SkinData::for_skeleton("custom", data_a.id());
        assert!(matches!(
            custom.add_skin(data_b.find_skin("default").unwrap()),
            Err(Error::SkeletonDataMismatch { .. })
        ));
        assert!(matches!(
            custom.copy_skin(data_b.find_skin("default").unwrap()),
            Err(Error::SkeletonDataMismatch { .. })
        ));
        assert!(custom.attachments().next().is_none());

        // Animation::try_apply rejects foreign skeleton.
        let mut skel_b = Skeleton::new(Arc::clone(&data_b));
        assert!(matches!(
            data_a.find_animation("seq").unwrap().try_apply(
                &mut skel_b,
                0.0,
                0.0,
                false,
                None,
                1.0,
                MixFrom::Setup,
                false,
                false,
                false
            ),
            Err(Error::SkeletonDataMismatch { .. })
        ));

        // Two separately copied skins receive distinct copy IDs AND preserve non-mesh sequence timelines!
        let mut copy1 = SkinData::for_skeleton("copy1", data_a.id());
        copy1
            .copy_skin(data_a.find_skin("default").unwrap())
            .unwrap();
        let mut copy2 = SkinData::for_skeleton("copy2", data_a.id());
        copy2.copy_skin(data_a.find_skin("alt").unwrap()).unwrap();

        let mut skel_a = Skeleton::new(Arc::clone(&data_a));
        skel_a.set_custom_skin(Arc::new(copy1)).unwrap();
        skel_a.setup_pose_slots();
        data_a
            .find_animation("seq")
            .unwrap()
            .try_apply(
                &mut skel_a,
                0.0,
                0.0,
                false,
                None,
                1.0,
                MixFrom::Setup,
                false,
                false,
                false,
            )
            .unwrap();
        assert_eq!(skel_a.slots()[0].pose().sequence_index(), 2);

        // Switching to copy2 must replace the slot attachment (not falsely short-circuit on same copy ID).
        skel_a.set_custom_skin(Arc::new(copy2)).unwrap();
        skel_a.setup_pose_slots();
        let att = skel_a.slots()[0].pose().attachment().unwrap();
        match att {
            spine2d::AttachmentData::Region(r) => assert_eq!(r.width(), 16.0),
            other => panic!("expected region width 16, got {other:?}"),
        }
    }

    #[test]
    fn draw_order_folder_rejects_duplicate_slots() {
        let json = r#"{
            "skeleton": {"spine": "4.3.00"},
            "bones": [{"name": "root"}],
            "slots": [{"name": "a", "bone": "root"}, {"name": "b", "bone": "root"}],
            "animations": {"dup": {"drawOrderFolder": {"f": {
                "slots": ["a", "a"],
                "keys": [{"time": 0}]
            }}}}
        }"#;
        assert!(matches!(
            SkeletonData::from_json_str(json),
            Err(Error::Validation { message }) if message.contains("duplicate slot")
        ));
    }

    #[test]
    fn flip_v_maps_mesh_and_region_uvs_consistently_and_splits_large_draw_by_max_indices() {
        let data = SkeletonData::from_json_str(
            r#"{
            "skeleton": {"spine": "4.3.00"},
            "bones": [{"name": "root"}],
            "slots": [
                {"name": "reg", "bone": "root", "attachment": "r"},
                {"name": "msh", "bone": "root", "attachment": "m"}
            ],
            "skins": [{"name": "default", "attachments": {
                "reg": {"r": {"path": "tex", "width": 32, "height": 32}},
                "msh": {"m": {
                    "type": "mesh", "path": "tex",
                    "uvs": [0,0, 1,0, 1,1, 0,1],
                    "vertices": [0,0, 32,0, 32,32, 0,32],
                    "triangles": [0,1,2, 2,3,0]
                }}
            }}]
        }"#,
        )
        .unwrap();
        let mut atlas = Atlas::parse(
            "page.png\nsize: 64,64\ntex\n  bounds: 8,16,32,32\n  offsets: 0,0,32,32\n",
        )
        .unwrap();
        atlas.flip_v();

        let mut skel = Skeleton::new(data);
        skel.update_world_transform(Physics::None);
        let mut renderer = SkeletonRenderer::with_options(DrawListOptions {
            batch_by_color: false,
            max_indices_per_draw: Some(3),
        });
        let mut list = DrawList::new();
        renderer.render(&skel, Some(&atlas), &mut list);

        // Single 6-index attachments must be split into <= 3-index draws when max_indices_per_draw=3.
        assert!(list.draws.iter().all(|d| d.index_count <= 3));
        assert_eq!(list.draws.len(), 4);

        // Flipped region V range and flipped mesh V range must match exactly ([0.25, 0.75]).
        let reg_v_min = list.vertices[0..4]
            .iter()
            .map(|v| v.uv[1])
            .fold(f32::INFINITY, f32::min);
        let reg_v_max = list.vertices[0..4]
            .iter()
            .map(|v| v.uv[1])
            .fold(f32::NEG_INFINITY, f32::max);
        let msh_v_min = list.vertices[4..8]
            .iter()
            .map(|v| v.uv[1])
            .fold(f32::INFINITY, f32::min);
        let msh_v_max = list.vertices[4..8]
            .iter()
            .map(|v| v.uv[1])
            .fold(f32::NEG_INFINITY, f32::max);
        assert!(
            (reg_v_min - msh_v_min).abs() < 1e-5,
            "{reg_v_min} vs {msh_v_min}"
        );
        assert!(
            (reg_v_max - msh_v_max).abs() < 1e-5,
            "{reg_v_max} vs {msh_v_max}"
        );
    }

    #[test]
    fn no_scale_child_under_zero_scale_parent_stays_finite_and_bounds_detect_corner_diagonal() {
        let data = SkeletonData::from_json_str(
            r#"{
            "skeleton": {"spine": "4.3.00"},
            "bones": [
                {"name": "root", "scaleX": 0, "scaleY": 0},
                {"name": "child", "parent": "root", "inherit": "noScale", "x": 5}
            ],
            "slots": [{"name": "bb", "bone": "root", "attachment": "box"}],
            "skins": [{"name": "default", "attachments": {"bb": {
                "box": {"type": "boundingbox", "vertexCount": 4, "vertices": [0,0, 10,0, 10,10, 0,10]},
                "other": {"type": "boundingbox", "vertexCount": 4, "vertices": [0,0, 10,0, 10,10, 0,10]}
            }}}]
        }"#,
        )
        .unwrap();
        let mut skel = Skeleton::new(data);
        skel.update_world_transform(Physics::None);
        let child = &skel.bones()[1];
        assert!(
            child.a().is_finite()
                && child.b().is_finite()
                && child.c().is_finite()
                && child.d().is_finite()
        );

        skel.bones_mut()[0].pose_mut().scale_x = 1.0;
        skel.bones_mut()[0].pose_mut().scale_y = 1.0;
        skel.update_world_transform(Physics::None);

        let mut bounds = SkeletonBounds::new();
        bounds.update(&skel, true);
        // Exact diagonal through both opposite corners (0,0) -> (10,10).
        assert!(bounds.aabb_intersects_segment(-2.0, -2.0, 12.0, 12.0));
        assert_eq!(
            bounds.contains_point(&skel, 5.0, 5.0).unwrap().name(),
            "box"
        );
        // Replacing the slot's attachment without re-updating bounds must not return the wrong attachment.
        skel.set_attachment("bb", Some("other")).unwrap();
        skel.update_world_transform(Physics::None);
        assert!(bounds.contains_point(&skel, 5.0, 5.0).is_none());
    }
}

#[test]
fn scoped_event_capture_preserves_fifo_across_nested_commands_and_unwind() {
    let mut state = AnimationState::new(AnimationStateData::new(Arc::default()));
    let animation = Arc::new(Animation::new("a"));
    let calls = Arc::new(AtomicUsize::new(0));
    let observed = calls.clone();
    state.set_listener(
        move |s: &mut AnimationState, _: TrackEntryHandle, _: &AnimationStateEvent| {
            if observed.fetch_add(1, Ordering::Relaxed) == 0 {
                s.enable_queue();
                s.set_animation(1, Animation::new("b"), false).unwrap();
                let mut nested = Vec::new();
                s.flush_events(&mut nested);
                assert!(nested.is_empty());
            }
        },
    );
    let mut records = Vec::new();
    let mut inner = Vec::new();
    let h = state.capture_events(&mut records, |s| {
        let h = s.capture_events(&mut inner, |s| {
            s.set_animation(0, &animation, false).unwrap()
        });
        assert!(inner.is_empty());
        let mut guard: spine2d::EventQueueGuard<'_> = s.defer_events();
        guard.clear_track(0);
        guard.flush_events(&mut inner);
        assert!(inner.is_empty());
        h
    });
    assert_eq!(calls.load(Ordering::Relaxed), 4);
    assert_eq!(records.len(), 4);
    assert_eq!(records[0].entry, h);
    assert!(matches!(records[0].event, AnimationStateEvent::Start));
    assert!(matches!(records[1].event, AnimationStateEvent::End));
    assert!(matches!(records[2].event, AnimationStateEvent::Dispose));
    assert_eq!(records[3].animation_name(), "b");
    assert!(
        catch_unwind(AssertUnwindSafe(|| state.capture_events(
            &mut records,
            |s| {
                s.clear_tracks();
                panic!("abort command batch");
            }
        )))
        .is_err()
    );
    assert_eq!(calls.load(Ordering::Relaxed), 4);
    state.disable_queue();
    state.capture_events(&mut records, |s| {
        s.set_animation(0, &animation, false).unwrap()
    });
    assert_eq!(records.len(), 4);
    state.enable_queue();
    state.flush_events(&mut records);
    assert_eq!(records.len(), 7);
    assert_eq!(calls.load(Ordering::Relaxed), 7);
}

#[test]
fn panicking_listeners_are_restored_unless_explicitly_replaced_or_removed() {
    let mut state = AnimationState::new(AnimationStateData::new(Arc::default()));
    let mut scope = state.defer_events();
    let handle = scope.set_animation(0, Animation::new("a"), false).unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    let observed = calls.clone();
    handle.set_listener(
        &mut scope,
        move |_: &mut AnimationState, _: TrackEntryHandle, _: &AnimationStateEvent| {
            if observed.fetch_add(1, Ordering::Relaxed) == 0 {
                panic!("entry");
            }
        },
    );
    assert!(catch_unwind(AssertUnwindSafe(|| scope.flush_events(&mut Vec::new()))).is_err());
    let replaced = Arc::new(AtomicUsize::new(0));
    let counter = replaced.clone();
    state.set_listener(
        move |s: &mut AnimationState, h: TrackEntryHandle, _: &AnimationStateEvent| {
            h.clear_listener(s);
            let counter = counter.clone();
            s.set_listener(
                move |_: &mut AnimationState, _: TrackEntryHandle, _: &AnimationStateEvent| {
                    counter.fetch_add(1, Ordering::Relaxed);
                },
            );
            panic!("state");
        },
    );
    assert!(
        catch_unwind(AssertUnwindSafe(|| state.set_animation(
            0,
            Animation::new("b"),
            false
        )))
        .is_err()
    );
    state.clear_tracks();
    assert_eq!(calls.load(Ordering::Relaxed), 2);
    assert_eq!(replaced.load(Ordering::Relaxed), 5);
}

#[test]
fn lifecycle_panics_restore_state_listener_and_allow_entry_reclamation() {
    for manual in [false, true] {
        for on_end in [false, true] {
            let mut state = AnimationState::new(AnimationStateData::new(Arc::default()));
            state.set_manual_track_entry_disposal(manual);
            let animation = Arc::new(Animation::new("a"));
            let h = state.set_animation(0, &animation, false).unwrap();
            let calls = Arc::new(AtomicUsize::new(0));
            let observed = calls.clone();
            state.set_listener(
                move |_: &mut AnimationState, _: TrackEntryHandle, ev: &AnimationStateEvent| {
                    if matches!(ev, AnimationStateEvent::Start) {
                        observed.fetch_add(1, Ordering::Relaxed);
                    }
                    if matches!(
                        (ev, on_end),
                        (AnimationStateEvent::End, true) | (AnimationStateEvent::Dispose, false)
                    ) {
                        panic!("lifecycle");
                    }
                },
            );
            assert!(catch_unwind(AssertUnwindSafe(|| state.clear_track(0))).is_err());
            assert_eq!(h.entry(&state).is_some(), manual);
            if manual {
                state.dispose_track_entry(h);
            }
            assert!(h.entry(&state).is_none());
            assert_eq!(Arc::strong_count(&animation), 1);
            state.set_animation(0, &animation, false).unwrap();
            assert_eq!(calls.load(Ordering::Relaxed), 1);
        }
    }
}

#[cfg(feature = "json")]
#[test]
fn rebind_dispatches_old_lifecycle_only_after_installing_the_new_asset() {
    let rig = r#"{"bones":[{"name":"root"}],"animations":{"idle":{}}}"#;
    let old = SkeletonData::from_json_str(rig).unwrap();
    let new = SkeletonData::from_json_str(rig).unwrap();
    let mut state = AnimationState::new(AnimationStateData::new(old));
    state.set_animation(0, "idle", false).unwrap();
    state.set_listener(
        |s: &mut AnimationState, h: TrackEntryHandle, event: &AnimationStateEvent| {
            if matches!(event, AnimationStateEvent::End) {
                let stale = h.entry(s).unwrap().animation_arc().clone();
                assert!(matches!(
                    s.add_animation(0, stale, false, 0.0),
                    Err(Error::SkeletonDataMismatch { .. })
                ));
                s.set_animation(0, "idle", false).unwrap();
            }
        },
    );
    state.rebind_data(AnimationStateData::new(new.clone()));
    let current = state.track(0).unwrap().entry(&state).unwrap();
    assert!(Arc::ptr_eq(
        current.animation_arc(),
        new.find_animation("idle").unwrap()
    ));
}

#[cfg(feature = "json")]
#[test]
fn bounds_reject_matching_slot_and_attachment_ids_from_another_asset() {
    let load = || {
        let data = SkeletonData::from_json_str(r#"{"bones":[{"name":"root"}],"slots":[{"name":"s","bone":"root","attachment":"box"}],"skins":{"default":{"s":{"box":{"type":"boundingbox","vertexCount":4,"vertices":[0,0,10,0,10,10,0,10]}}}}}"#).unwrap();
        let mut skeleton = Skeleton::new(data);
        skeleton.update_world_transform(spine2d::Physics::None);
        skeleton
    };
    let (first, second) = (load(), load());
    let mut bounds = spine2d::SkeletonBounds::new();
    bounds.update(&first, true);
    assert!(bounds.contains_point(&first, 5.0, 5.0).is_some());
    assert!(
        bounds
            .intersects_segment(&first, -1.0, 5.0, 11.0, 5.0)
            .is_some()
    );
    assert!(bounds.contains_point(&second, 5.0, 5.0).is_none());
    assert!(
        bounds
            .intersects_segment(&second, -1.0, 5.0, 11.0, 5.0)
            .is_none()
    );
}

#[test]
fn both_clipping_paths_drop_degenerate_triangles_and_emit_the_same_fragments() {
    let vertices = [-1.0, 1.0, 1.0, 1.0, 3.0, 1.0, 1.0, 3.0];
    for inverse in [false, true] {
        let mut clipper = SkeletonClipper::new();
        assert!(clipper.clip_start(&[0.0, 0.0, 2.0, 0.0, 2.0, 2.0, 0.0, 2.0], true, inverse));
        let triangles = [0, 1, 2, 0, 2, 3];
        clipper.clip_triangles(&vertices, &triangles, &vertices, 2);
        let positions = clipper.clipped_vertices().to_vec();
        let indices = clipper.clipped_triangles().to_vec();
        assert!(!indices.is_empty());
        clipper.clip_triangles_positions(&vertices, &triangles);
        assert_eq!(positions, clipper.clipped_vertices());
        assert_eq!(indices, clipper.clipped_triangles());
        assert!(clipper.clipped_uvs().is_empty());
        clipper.clip_triangles_positions(&vertices, &triangles[3..]);
        assert_eq!(positions, clipper.clipped_vertices());
    }
}

#[cfg(feature = "json")]
#[test]
fn replacing_animation_state_in_listener_stops_draining_and_isolates_replacement() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    let rig = r#"{"bones":[{"name":"root"}],"animations":{"idle":{},"walk":{}}}"#;
    let data1 = SkeletonData::from_json_str(rig).unwrap();
    let data2 = SkeletonData::from_json_str(rig).unwrap();
    let next_listener_calls = Arc::new(AtomicUsize::new(0));
    let next_calls_clone = Arc::clone(&next_listener_calls);

    let mut state = AnimationState::new(AnimationStateData::new(data1));
    state.set_listener(
        move |s: &mut AnimationState, _h: TrackEntryHandle, ev: &AnimationStateEvent| {
            if matches!(ev, AnimationStateEvent::Start) {
                let mut next = AnimationState::new(AnimationStateData::new(Arc::clone(&data2)));
                next.disable_queue();
                let calls = Arc::clone(&next_calls_clone);
                next.set_listener(
                    move |s2: &mut AnimationState,
                          _h2: TrackEntryHandle,
                          _ev2: &AnimationStateEvent| {
                        calls.fetch_add(1, Ordering::SeqCst);
                        s2.disable_queue();
                    },
                );
                next.set_animation(0, "walk", true).unwrap();
                *s = next;
            }
        },
    );

    let mut captured = Vec::new();
    state.capture_events(&mut captured, |s| {
        s.set_animation(0, "idle", false).unwrap();
    });

    // Only the original Start event should have been captured; replacement's queue stayed disabled.
    assert_eq!(captured.len(), 1);
    assert_eq!(captured[0].animation_name(), "idle");
    assert_eq!(next_listener_calls.load(Ordering::SeqCst), 0);

    // Explicitly re-enabling and flushing the replacement state dispatches its queued Start once.
    state.enable_queue();
    let mut after = Vec::new();
    state.flush_events(&mut after);
    assert_eq!(after.len(), 1);
    assert_eq!(after[0].animation_name(), "walk");
    assert_eq!(next_listener_calls.load(Ordering::SeqCst), 1);
}

#[cfg(feature = "json")]
#[test]
fn add_empty_animation_delay_ignores_default_mix_overflow() {
    let rig = r#"{
        "bones":[{"name":"root"}],
        "animations":{"walk":{"bones":{"root":{"rotate":[{"time":0,"value":0},{"time":1,"value":10}]}}}}
    }"#;
    let data = SkeletonData::from_json_str(rig).unwrap();
    let mut state_data = AnimationStateData::new(data);
    state_data.set_default_mix(2.0).unwrap();
    let mut state = AnimationState::new(state_data);
    state.set_animation(0, "walk", false).unwrap();
    let empty = state.add_empty_animation(0, 0.2, 0.0).unwrap();
    let delay = empty.entry(&state).unwrap().delay();
    assert!(
        (delay - 0.8).abs() < 1e-5,
        "expected delay 0.8, got {delay}"
    );
}

#[cfg(feature = "json")]
#[test]
fn draw_order_folder_respects_mix_draw_order_threshold() {
    let rig = r#"{
        "bones":[{"name":"root"}],
        "slots":[
            {"name":"s0","bone":"root"},
            {"name":"s1","bone":"root"},
            {"name":"s2","bone":"root"}
        ],
        "animations":{
            "a":{
                "drawOrderFolder":{
                    "f":{
                        "slots":["s1","s2"],
                        "keys":[{"time":0,"offsets":[{"slot":"s1","offset":1}]}]
                    }
                }
            },
            "b":{}
        }
    }"#;
    let data = SkeletonData::from_json_str(rig).unwrap();
    let mut skeleton = Skeleton::new(Arc::clone(&data));
    let mut state_data = AnimationStateData::new(data);
    state_data.set_mix("a", "b", 1.0).unwrap();
    let mut state = AnimationState::new(state_data);

    let a = state.set_animation(0, "a", false).unwrap();
    a.set_mix_draw_order_threshold(&mut state, 0.5);
    state.set_animation(0, "b", false).unwrap();

    state.update(0.4); // mix = 0.4 < 0.5 threshold -> folder order should still apply
    assert!(state.apply(&mut skeleton));
    assert_eq!(skeleton.draw_order(), &[0, 2, 1]);

    state.update(0.2); // mix = 0.6 >= 0.5 threshold -> reset to setup order
    assert!(state.apply(&mut skeleton));
    assert_eq!(skeleton.draw_order(), &[0, 1, 2]);
}

#[cfg(feature = "json")]
#[test]
fn physics_constraint_timeline_ignores_nan_time_and_bounds_guard_overflow() {
    let rig = r#"{
        "bones":[{"name":"root"}],
        "slots":[{"name":"box_slot","bone":"root","attachment":"bb"}],
        "skins":{"default":{"box_slot":{"bb":{"type":"boundingbox","vertexCount":4,"vertices":[-2e38,0,2e38,0,0,1,-1,1]}}}},
        "constraints":[{"type":"physics","name":"ph","bone":"root","strength":5}],
        "animations":{"a":{"physics":{"ph":{"strength":[{"time":0,"value":9}]}}}}
    }"#;
    let data = SkeletonData::from_json_str(rig).unwrap();
    let mut skeleton = Skeleton::new(Arc::clone(&data));
    let anim = data.find_animation("a").unwrap();
    anim.apply(
        &mut skeleton,
        0.0,
        f32::NAN,
        false,
        None,
        1.0,
        spine2d::MixFrom::Setup,
        false,
        false,
        false,
    );
    assert_eq!(skeleton.physics_constraints()[0].strength(), 5.0);

    skeleton.update_world_transform(spine2d::Physics::None);
    let mut bounds = spine2d::SkeletonBounds::new();
    bounds.update(&skeleton, true);
    assert_eq!(bounds.aabb(), None);

    skeleton.bones_mut()[0].set_x(f32::NAN);
    skeleton.update_world_transform(spine2d::Physics::None);
    assert_eq!(skeleton.estimate_bounds(), None);
    let mut clipper = SkeletonClipper::new();
    assert_eq!(skeleton.render_bounds(None, &mut clipper), None);
}
