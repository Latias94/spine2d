use std::sync::Arc;

use crate::{
    AlphaTimeline, Animation, AttachmentTimeline, BoneData, BoneTimeline, ClippingAttachmentData,
    ColorTimeline, ConstraintDataRef, DeformTimeline, DrawOrderFolderTimeline, DrawOrderTimeline,
    EventData, EventDataId, EventTimeline, FloatFrame, IkConstraintData, IkConstraintTimeline,
    MeshAttachmentData, MeshGeometry, MeshVertices, PathConstraintData,
    PathConstraintPositionTimeline, PathConstraintTimeline, PhysicsConstraintData,
    PhysicsConstraintFloatTimeline, PhysicsConstraintResetTimeline, PhysicsConstraintTimeline,
    PointAttachmentData, PositionMode, RegionAttachmentData, Rgb2Timeline, RgbTimeline,
    Rgba2Timeline, RotateMode, RotateTimeline, ScaleXTimeline, ScaleYMode, SequenceDef,
    SequenceTimeline, Skeleton, SkeletonData, SkinConstraintEntry, SkinConstraintKind, SkinData,
    SliderConstraintData, SliderConstraintTimeline, SlotData, SpacingMode, Timeline,
    TransformConstraintData, TransformConstraintTimeline, TransformFromProperty, TransformProperty,
    TransformToProperty,
};

fn sort_constraint_refs(constraints: &mut [ConstraintDataRef<'_>]) {
    constraints.sort_by_key(|constraint| match constraint {
        ConstraintDataRef::Ik(_, data) => data.order,
        ConstraintDataRef::Transform(_, data) => data.order,
        ConstraintDataRef::Path(_, data) => data.order,
        ConstraintDataRef::Physics(_, data) => data.order,
        ConstraintDataRef::Slider(_, data) => data.order,
    });
}

#[test]
fn timeline_inspection_covers_all_top_level_variants() {
    let empty = vec![
        Timeline::Event(EventTimeline::from_events(Vec::new())),
        Timeline::SlotAttachment(AttachmentTimeline {
            slot_index: 0,
            frames: Vec::new(),
        }),
        Timeline::Deform(DeformTimeline {
            skin: Arc::from(""),
            slot_index: 0,
            attachment: Arc::from(""),
            timeline_attachment_id: 0,
            vertex_count: 0,
            property_id: 0,
            setup_vertices: None,
            frames: Vec::new(),
        }),
        Timeline::Sequence(SequenceTimeline {
            skin: Arc::from(""),
            slot_index: 0,
            attachment: Arc::from(""),
            timeline_attachment_id: 0,
            property_id: 0,
            frames: Vec::new(),
        }),
        Timeline::Bone(BoneTimeline::Rotate(RotateTimeline {
            bone_index: 0,
            frames: Vec::new(),
        })),
        Timeline::SlotColor(ColorTimeline {
            slot_index: 0,
            frames: Vec::new(),
        }),
        Timeline::SlotRgb(RgbTimeline {
            slot_index: 0,
            frames: Vec::new(),
        }),
        Timeline::SlotAlpha(AlphaTimeline {
            slot_index: 0,
            frames: Vec::new(),
        }),
        Timeline::SlotRgba2(Rgba2Timeline {
            slot_index: 0,
            frames: Vec::new(),
        }),
        Timeline::SlotRgb2(Rgb2Timeline {
            slot_index: 0,
            frames: Vec::new(),
        }),
        Timeline::IkConstraint(IkConstraintTimeline {
            constraint_index: 0,
            frames: Vec::new(),
        }),
        Timeline::TransformConstraint(TransformConstraintTimeline {
            constraint_index: 0,
            frames: Vec::new(),
        }),
        Timeline::PathConstraint(PathConstraintTimeline::Position(
            PathConstraintPositionTimeline {
                constraint_index: 0,
                frames: Vec::new(),
            },
        )),
        Timeline::PhysicsConstraint(PhysicsConstraintTimeline::Inertia(
            PhysicsConstraintFloatTimeline {
                constraint_index: 0,
                frames: Vec::new(),
            },
        )),
        Timeline::PhysicsReset(PhysicsConstraintResetTimeline {
            constraint_index: 0,
            frames: Vec::new(),
        }),
        Timeline::SliderTime(SliderConstraintTimeline {
            constraint_index: 0,
            frames: Vec::new(),
        }),
        Timeline::SliderMix(SliderConstraintTimeline {
            constraint_index: 0,
            frames: Vec::new(),
        }),
        Timeline::DrawOrder(DrawOrderTimeline { frames: Vec::new() }),
        Timeline::DrawOrderFolder(DrawOrderFolderTimeline::new(Vec::new(), Vec::new())),
    ];
    assert_eq!(empty.len(), 19);
    for timeline in &empty {
        assert_eq!(timeline.frame_count(), 0);
        assert_eq!(timeline.duration(), 0.0);
    }

    let frame = FloatFrame {
        time: 2.5,
        value: 1.0,
        curve: crate::Curve::Linear,
    };
    let cases = [
        Timeline::Bone(BoneTimeline::TranslateX(crate::TranslateXTimeline {
            bone_index: 0,
            frames: vec![frame.clone()],
        })),
        Timeline::PathConstraint(PathConstraintTimeline::Spacing(
            crate::PathConstraintSpacingTimeline {
                constraint_index: 0,
                frames: vec![frame.clone()],
            },
        )),
        Timeline::PhysicsConstraint(PhysicsConstraintTimeline::Mix(
            PhysicsConstraintFloatTimeline {
                constraint_index: 0,
                frames: vec![frame.clone()],
            },
        )),
    ];
    for timeline in cases {
        assert_eq!(timeline.frame_count(), 1);
        assert_eq!(timeline.duration(), 2.5);
    }

    let assert_one = |timeline: Timeline| {
        assert_eq!(timeline.frame_count(), 1);
        assert_eq!(timeline.duration(), 2.5);
    };
    let vec_frame = crate::Vec2Frame {
        time: 2.5,
        x: 0.0,
        y: 0.0,
        curve: [crate::Curve::Linear; 2],
    };
    assert_one(Timeline::Bone(BoneTimeline::Rotate(
        crate::RotateTimeline {
            bone_index: 0,
            frames: vec![crate::RotateFrame {
                time: 2.5,
                angle: 0.0,
                curve: crate::Curve::Linear,
            }],
        },
    )));
    assert_one(Timeline::Bone(BoneTimeline::Translate(
        crate::TranslateTimeline {
            bone_index: 0,
            frames: vec![vec_frame.clone()],
        },
    )));
    assert_one(Timeline::Bone(BoneTimeline::TranslateY(
        crate::TranslateYTimeline {
            bone_index: 0,
            frames: vec![frame.clone()],
        },
    )));
    assert_one(Timeline::Bone(BoneTimeline::Scale(crate::ScaleTimeline {
        bone_index: 0,
        frames: vec![vec_frame.clone()],
    })));
    assert_one(Timeline::Bone(BoneTimeline::ScaleX(
        crate::ScaleXTimeline {
            bone_index: 0,
            frames: vec![frame.clone()],
        },
    )));
    assert_one(Timeline::Bone(BoneTimeline::ScaleY(
        crate::ScaleYTimeline {
            bone_index: 0,
            frames: vec![frame.clone()],
        },
    )));
    assert_one(Timeline::Bone(BoneTimeline::Shear(crate::ShearTimeline {
        bone_index: 0,
        frames: vec![vec_frame.clone()],
    })));
    assert_one(Timeline::Bone(BoneTimeline::ShearX(
        crate::ShearXTimeline {
            bone_index: 0,
            frames: vec![frame.clone()],
        },
    )));
    assert_one(Timeline::Bone(BoneTimeline::ShearY(
        crate::ShearYTimeline {
            bone_index: 0,
            frames: vec![frame.clone()],
        },
    )));
    assert_one(Timeline::Bone(BoneTimeline::Inherit(
        crate::InheritTimeline {
            bone_index: 0,
            frames: vec![crate::InheritFrame {
                time: 2.5,
                inherit: crate::Inherit::Normal,
            }],
        },
    )));
    let path_mix = crate::PathMixFrame {
        time: 2.5,
        mix_rotate: 0.0,
        mix_x: 0.0,
        mix_y: 0.0,
        curve: [crate::Curve::Linear; 3],
    };
    assert_one(Timeline::PathConstraint(PathConstraintTimeline::Position(
        PathConstraintPositionTimeline {
            constraint_index: 0,
            frames: vec![frame.clone()],
        },
    )));
    assert_one(Timeline::PathConstraint(PathConstraintTimeline::Spacing(
        crate::PathConstraintSpacingTimeline {
            constraint_index: 0,
            frames: vec![frame.clone()],
        },
    )));
    assert_one(Timeline::PathConstraint(PathConstraintTimeline::Mix(
        crate::PathConstraintMixTimeline {
            constraint_index: 0,
            frames: vec![path_mix],
        },
    )));
    for timeline in [
        PhysicsConstraintTimeline::Inertia,
        PhysicsConstraintTimeline::Strength,
        PhysicsConstraintTimeline::Damping,
        PhysicsConstraintTimeline::Mass,
        PhysicsConstraintTimeline::Wind,
        PhysicsConstraintTimeline::Gravity,
        PhysicsConstraintTimeline::Mix,
    ] {
        assert_one(Timeline::PhysicsConstraint(timeline(
            PhysicsConstraintFloatTimeline {
                constraint_index: 0,
                frames: vec![frame.clone()],
            },
        )));
    }
}

#[test]
fn attachment_inspection_and_world_vertex_buffer_are_uniform() {
    let region = crate::AttachmentData::Region(RegionAttachmentData {
        attachment_id: 1,
        timeline_attachment_id: 1,
        name: "region".into(),
        path: "region.png".into(),
        sequence: SequenceDef::default_single(4),
        color: [1.0; 4],
        timeline_slots: Vec::new(),
        x: 0.0,
        y: 0.0,
        rotation: 0.0,
        scale_x: 1.0,
        scale_y: 1.0,
        width: 1.0,
        height: 1.0,
    });
    assert_eq!(region.path(), Some("region.png"));
    assert_eq!(region.sequence().map(SequenceDef::count), Some(1));
    assert!(region.vertices().is_none());
    assert_eq!(region.vertex_count(), 0);

    let point = crate::AttachmentData::Point(PointAttachmentData {
        attachment_id: 2,
        timeline_attachment_id: 2,
        name: "point".into(),
        x: 0.0,
        y: 0.0,
        rotation: 0.0,
        color: [1.0; 4],
        timeline_slots: Vec::new(),
    });
    let mut data = SkeletonData::default();
    data.bones.push(BoneData {
        index: 0,
        name: "root".into(),
        x: 10.0,
        y: -5.0,
        ..BoneData::default()
    });
    data.slots.push(SlotData {
        index: 0,
        name: "slot0".into(),
        bone: 0,
        ..SlotData::default()
    });
    let mut skeleton = Skeleton::new(Arc::new(data));
    skeleton.update_world_transform(crate::Physics::None);

    let mut out = vec![1.0, 2.0];
    assert!(!point.compute_world_vertices_into(&skeleton, 0, &mut out));
    assert!(out.is_empty());

    let mesh = crate::AttachmentData::Mesh(MeshAttachmentData {
        attachment_id: 3,
        timeline_attachment_id: 3,
        vertex_id: 3,
        name: "mesh".into(),
        path: "mesh.png".into(),
        timeline_slots: Vec::new(),
        sequence: SequenceDef::default_single(5),
        color: [1.0; 4],
        geometry: Arc::new(MeshGeometry {
            vertices: MeshVertices::Unweighted(vec![[1.0, 2.0], [3.0, 4.0]]),
            uvs: vec![[0.0, 0.0]; 2],
            triangles: vec![0, 1, 0],
            hull_length: 4,
            edges: Vec::new(),
        }),
        width: 1.0,
        height: 1.0,
    });
    assert_eq!(mesh.path(), Some("mesh.png"));
    assert_eq!(mesh.vertex_count(), 2);
    let capacity = {
        out.reserve(8);
        out.capacity()
    };
    assert!(mesh.compute_world_vertices_into(&skeleton, 0, &mut out));
    assert_eq!(out, [11.0, -3.0, 13.0, -1.0]);
    assert_eq!(out.capacity(), capacity);
    assert_eq!(
        mesh.compute_world_vertices(&skeleton, 0).as_deref(),
        Some(out.as_slice())
    );

    // Out-of-bounds slot index must reject and clear any stale vertex data.
    assert!(!mesh.compute_world_vertices_into(&skeleton, 99, &mut out));
    assert!(out.is_empty());
    assert!(mesh.compute_world_vertices(&skeleton, 99).is_none());
}

#[test]
fn skeleton_data_check_limits_handles_shared_event_strings_non_sequenced_and_aux_vecs() {
    let mut data = SkeletonData::default();
    let mut skin = SkinData::new("default");
    skin.set_attachment(
        0,
        "region",
        crate::AttachmentData::Region(RegionAttachmentData {
            attachment_id: 1,
            timeline_attachment_id: 1,
            name: "region".into(),
            path: "region".into(),
            sequence: SequenceDef::default_single(1),
            color: [1.0; 4],
            timeline_slots: Vec::new(),
            x: 0.0,
            y: 0.0,
            rotation: 0.0,
            scale_x: 1.0,
            scale_y: 1.0,
            width: 1.0,
            height: 1.0,
        }),
    );
    data.skins.push(skin);

    // Non-sequenced attachments (`default_single`) must NOT trip `max_sequence_count: 0`.
    let zero_seq_limits = crate::LoadLimits {
        max_sequence_count: 0,
        ..crate::LoadLimits::default()
    };
    data.check_limits(&zero_seq_limits).unwrap();

    // Shared default event string (`Arc::ptr_eq`) is only charged once, not per keyframe.
    let shared_default: Arc<str> = Arc::from("X".repeat(4096));
    let event_data = Arc::new(EventData::with_setup_pose(
        EventDataId(0),
        "cue",
        "",
        crate::EventSetupPose {
            int_value: 0,
            float_value: 0.0,
            string: Arc::clone(&shared_default),
            volume: 1.0,
            balance: 0.0,
        },
    ));
    let mut events = Vec::with_capacity(64);
    for i in 0..64 {
        let mut ev = crate::Event::new(i as f32 * 0.1, Arc::clone(&event_data));
        ev.set_string(Arc::clone(&shared_default));
        events.push(ev);
    }
    data.events.push(Arc::clone(&event_data));
    data.animations.push(Arc::new(Animation::from_timelines(
        "a",
        6.4,
        [1.0; 4],
        vec![Timeline::Event(EventTimeline::from_events(events))],
        Vec::new(),
        None,
    )));
    // 64 * 4 KiB would be 256 KiB if double-charged; with dedup total is ~12 KiB.
    let tight = crate::LoadLimits {
        max_decoded_bytes: 32 * 1024,
        ..crate::LoadLimits::default()
    };
    data.check_limits(&tight).unwrap();

    // Overriding each keyframe with distinct strings must exceed the same budget.
    let mut distinct_events = Vec::with_capacity(64);
    for i in 0..64 {
        let mut ev = crate::Event::new(i as f32 * 0.1, Arc::clone(&event_data));
        ev.set_string(format!("{i:04}{}", "Y".repeat(4092)));
        distinct_events.push(ev);
    }
    data.animations[0] = Arc::new(Animation::from_timelines(
        "a",
        6.4,
        [1.0; 4],
        vec![Timeline::Event(EventTimeline::from_events(distinct_events))],
        Vec::new(),
        None,
    ));
    assert!(matches!(
        data.check_limits(&tight),
        Err(crate::Error::LimitExceeded {
            limit: "max_decoded_bytes",
            ..
        })
    ));

    // Slider `animation_name` bytes and `affected_bones` / `timeline_slots` are budgeted.
    let mut slider_data = SkeletonData::default();
    slider_data.slider_constraints.push(SliderConstraintData {
        name: "s".into(),
        order: 0,
        skin_required: false,
        setup_time: 0.0,
        setup_mix: 1.0,
        additive: false,
        looped: false,
        bone: None,
        property: None,
        property_offset: 0.0,
        offset: 0.0,
        max: 0.0,
        scale: 0.0,
        local: false,
        animation: None,
        animation_name: Some("Z".repeat(2048)),
    });
    assert!(matches!(
        slider_data.check_limits(&crate::LoadLimits {
            max_decoded_bytes: 1024,
            ..crate::LoadLimits::default()
        }),
        Err(crate::Error::LimitExceeded {
            limit: "max_decoded_bytes",
            ..
        })
    ));
}

#[test]
fn skeleton_data_limits_and_nonessential_are_publicly_inspectable() {
    let mut data = SkeletonData::default();
    data.bones.push(BoneData::default());
    assert!(!data.is_nonessential());
    assert!(data.check_limits(&crate::LoadLimits::default()).is_ok());
    let mut limits = crate::LoadLimits {
        max_bones: 0,
        ..crate::LoadLimits::default()
    };
    let error = data.check_limits(&limits).unwrap_err();
    assert!(matches!(
        error,
        crate::Error::LimitExceeded {
            limit: "max_bones",
            ..
        }
    ));
    limits = crate::LoadLimits {
        max_decoded_bytes: 0,
        ..crate::LoadLimits::default()
    };
    let error = data.check_limits(&limits).unwrap_err();
    assert!(matches!(
        error,
        crate::Error::LimitExceeded {
            limit: "max_decoded_bytes",
            ..
        }
    ));
}

#[test]
fn skeleton_data_check_limits_covers_each_model_limit() {
    fn assert_limit(
        data: SkeletonData,
        configure: impl FnOnce(&mut crate::LoadLimits),
        expected: &'static str,
    ) {
        let mut limits = crate::LoadLimits::default();
        configure(&mut limits);
        let error = data.check_limits(&limits).unwrap_err();
        assert!(matches!(error, crate::Error::LimitExceeded { limit, .. } if limit == expected));
    }

    let mut slots_data = SkeletonData::default();
    slots_data.slots.push(SlotData::default());
    assert_limit(slots_data, |limits| limits.max_slots = 0, "max_slots");

    let mut skins_data = SkeletonData::default();
    skins_data.skins.push(SkinData::new("skin"));
    assert_limit(skins_data, |limits| limits.max_skins = 0, "max_skins");

    let point = |id: u32, name: &str| {
        crate::AttachmentData::Point(PointAttachmentData {
            attachment_id: id,
            timeline_attachment_id: id,
            name: name.into(),
            x: 0.0,
            y: 0.0,
            rotation: 0.0,
            color: [1.0; 4],
            timeline_slots: Vec::new(),
        })
    };
    let mut attachments_data = SkeletonData::default();
    let mut skin = SkinData::new("skin");
    skin.set_attachment(0, "a", point(1, "a"));
    skin.set_attachment(0, "b", point(2, "b"));
    attachments_data.skins.push(skin);
    assert_limit(
        attachments_data,
        |limits| limits.max_attachments_per_skin = 1,
        "max_attachments_per_skin",
    );

    let mesh = crate::AttachmentData::Mesh(MeshAttachmentData {
        attachment_id: 1,
        timeline_attachment_id: 1,
        vertex_id: 1,
        name: "mesh".into(),
        path: "mesh".into(),
        timeline_slots: Vec::new(),
        sequence: SequenceDef::default_single(1),
        color: [1.0; 4],
        geometry: Arc::new(MeshGeometry {
            vertices: MeshVertices::Unweighted(vec![[0.0, 0.0], [1.0, 1.0]]),
            uvs: Vec::new(),
            triangles: Vec::new(),
            hull_length: 0,
            edges: Vec::new(),
        }),
        width: 0.0,
        height: 0.0,
    });
    let mut vertices_data = SkeletonData::default();
    let mut skin = SkinData::new("skin");
    skin.set_attachment(0, "mesh", mesh);
    vertices_data.skins.push(skin);
    assert_limit(
        vertices_data,
        |limits| limits.max_vertices_per_attachment = 1,
        "max_vertices_per_attachment",
    );

    let mut sequence_data = SkeletonData::default();
    let mut skin = SkinData::new("skin");
    skin.set_attachment(
        0,
        "region",
        crate::AttachmentData::Region(RegionAttachmentData {
            attachment_id: 1,
            timeline_attachment_id: 1,
            name: "region".into(),
            path: "region".into(),
            sequence: SequenceDef {
                id: 1,
                count: 2,
                path_suffix: true,
                start: 0,
                digits: 3,
                setup_index: 0,
            },
            color: [1.0; 4],
            timeline_slots: Vec::new(),
            x: 0.0,
            y: 0.0,
            rotation: 0.0,
            scale_x: 1.0,
            scale_y: 1.0,
            width: 0.0,
            height: 0.0,
        }),
    );
    sequence_data.skins.push(skin);
    assert_limit(
        sequence_data.clone(),
        |limits| limits.max_sequence_count = 1,
        "max_sequence_count",
    );
    assert_limit(
        sequence_data,
        |limits| limits.max_sequence_digits = 2,
        "max_sequence_digits",
    );

    let mut animations_data = SkeletonData::default();
    animations_data
        .animations
        .push(Arc::new(Animation::new("a")));
    assert_limit(
        animations_data,
        |limits| limits.max_animations = 0,
        "max_animations",
    );

    let timeline = Timeline::Bone(BoneTimeline::TranslateX(crate::TranslateXTimeline {
        bone_index: 0,
        frames: vec![FloatFrame {
            time: 1.0,
            value: 0.0,
            curve: crate::Curve::Linear,
        }],
    }));
    let mut timeline_data = SkeletonData::default();
    timeline_data
        .animations
        .push(Arc::new(Animation::from_timelines(
            "a",
            1.0,
            [1.0; 4],
            vec![timeline.clone(), timeline],
            Vec::new(),
            None,
        )));
    assert_limit(
        timeline_data.clone(),
        |limits| limits.max_timelines_per_animation = 1,
        "max_timelines_per_animation",
    );
    if let Some(animation) = Arc::get_mut(&mut timeline_data.animations[0]) {
        animation.timelines[0] =
            Timeline::Bone(BoneTimeline::TranslateX(crate::TranslateXTimeline {
                bone_index: 0,
                frames: vec![
                    FloatFrame {
                        time: 1.0,
                        value: 0.0,
                        curve: crate::Curve::Linear,
                    },
                    FloatFrame {
                        time: 2.0,
                        value: 0.0,
                        curve: crate::Curve::Linear,
                    },
                ],
            }));
    }
    assert_limit(
        timeline_data,
        |limits| limits.max_frames_per_timeline = 1,
        "max_frames_per_timeline",
    );
}

#[test]
fn skeleton_data_named_lookup_helpers_match_cpp_surface() {
    let mut data = SkeletonData::default();
    data.bones.push(BoneData {
        name: "root".to_string(),
        ..BoneData::default()
    });
    data.bones.push(BoneData {
        name: "child".to_string(),
        parent: Some(0),
        ..BoneData::default()
    });
    data.slots.push(SlotData {
        name: "slot".to_string(),
        bone: 1,
        setup_pose: crate::SlotSetupPose::default(),
        ..SlotData::default()
    });
    data.skins.push(SkinData::new("skin"));
    data.events.push(Arc::new(EventData::with_setup_pose(
        EventDataId(0),
        "event",
        "",
        crate::EventSetupPose {
            int_value: 1,
            float_value: 2.0,
            string: Arc::from("payload"),
            volume: 1.0,
            balance: 0.0,
        },
    )));
    data.animations.push(Arc::new(Animation::new("animation")));
    data.ik_constraints.push(IkConstraintData {
        name: "ik".to_string(),
        order: 2,
        skin_required: false,
        bones: vec![0],
        target: 0,
        scale_y_mode: ScaleYMode::None,
        mix: 1.0,
        softness: 0.0,
        compress: false,
        stretch: false,
        bend_direction: 1,
    });
    data.transform_constraints.push(TransformConstraintData {
        name: "transform".to_string(),
        order: 4,
        skin_required: false,
        bones: vec![0],
        source: 0,
        local_source: false,
        local_target: false,
        additive: false,
        clamp: false,
        offsets: [0.0; 6],
        properties: Vec::new(),
        mix_rotate: 1.0,
        mix_x: 1.0,
        mix_y: 1.0,
        mix_scale_x: 1.0,
        mix_scale_y: 1.0,
        mix_shear_y: 1.0,
    });
    data.path_constraints.push(PathConstraintData {
        name: "path".to_string(),
        order: 1,
        bones: vec![0],
        target: 0,
        position_mode: PositionMode::Fixed,
        spacing_mode: SpacingMode::Length,
        rotate_mode: RotateMode::Tangent,
        offset_rotation: 0.0,
        position: 0.0,
        spacing: 0.0,
        mix_rotate: 1.0,
        mix_x: 1.0,
        mix_y: 1.0,
        skin_required: false,
    });
    data.physics_constraints.push(PhysicsConstraintData {
        name: "physics".to_string(),
        order: 3,
        skin_required: false,
        bone: 0,
        x: 0.0,
        y: 0.0,
        rotate: 0.0,
        scale_x: 0.0,
        scale_y_mode: ScaleYMode::None,
        shear_x: 0.0,
        limit: 0.0,
        step: 1.0 / 60.0,
        inertia: 1.0,
        strength: 100.0,
        damping: 1.0,
        mass_inverse: 1.0,
        wind: 0.0,
        gravity: 0.0,
        mix: 1.0,
        inertia_global: false,
        strength_global: false,
        damping_global: false,
        mass_global: false,
        wind_global: false,
        gravity_global: false,
        mix_global: false,
    });
    data.slider_constraints.push(SliderConstraintData {
        name: "slider".to_string(),
        order: 0,
        skin_required: false,
        setup_time: 0.0,
        setup_mix: 1.0,
        additive: false,
        looped: false,
        bone: Some(0),
        property: None,
        property_offset: 0.0,
        offset: 0.0,
        max: 0.0,
        scale: 0.0,
        local: false,
        animation: None,
        animation_name: None,
    });

    data.rebuild_indices();

    let mut color_bone = BoneData::default();
    color_bone.color_mut()[0] = 0.25;
    assert_eq!(color_bone.color()[0], 0.25);

    assert_eq!(data.find_bone("root").unwrap().name(), "root");
    assert_eq!(
        data.find_bone("child")
            .unwrap()
            .parent(&data)
            .unwrap()
            .name(),
        "root"
    );
    assert_eq!(data.find_slot("slot").unwrap().name(), "slot");
    assert_eq!(data.find_slot("slot").unwrap().bone(&data).name(), "child");
    assert_eq!(data.find_skin("skin").unwrap().name(), "skin");
    assert_eq!(
        data.find_event("event").unwrap().setup_pose().string(),
        "payload"
    );
    assert_eq!(
        data.find_animation("animation").unwrap().name(),
        "animation"
    );
    assert_eq!(
        data.find_constraint::<IkConstraintData>("ik")
            .unwrap()
            .target(&data)
            .name(),
        "root"
    );
    assert_eq!(
        data.find_constraint::<TransformConstraintData>("transform")
            .unwrap()
            .source(&data)
            .name(),
        "root"
    );
    assert_eq!(
        data.find_constraint::<PathConstraintData>("path")
            .unwrap()
            .slot(&data)
            .name(),
        "slot"
    );
    assert_eq!(
        data.find_constraint::<PhysicsConstraintData>("physics")
            .unwrap()
            .bone(&data)
            .name(),
        "root"
    );
    assert_eq!(
        data.find_constraint::<SliderConstraintData>("slider")
            .unwrap()
            .bone(&data)
            .unwrap()
            .name(),
        "root"
    );

    let constraints = {
        let mut constraints = vec![
            ConstraintDataRef::Physics(0, &data.physics_constraints[0]),
            ConstraintDataRef::Slider(0, &data.slider_constraints[0]),
            ConstraintDataRef::Ik(0, &data.ik_constraints[0]),
            ConstraintDataRef::Path(0, &data.path_constraints[0]),
            ConstraintDataRef::Transform(0, &data.transform_constraints[0]),
        ];
        sort_constraint_refs(&mut constraints);
        constraints
    };
    assert_eq!(
        constraints
            .iter()
            .map(|constraint| {
                let order = match constraint {
                    ConstraintDataRef::Ik(_, data) => data.order,
                    ConstraintDataRef::Transform(_, data) => data.order,
                    ConstraintDataRef::Path(_, data) => data.order,
                    ConstraintDataRef::Physics(_, data) => data.order,
                    ConstraintDataRef::Slider(_, data) => data.order,
                };
                (order, constraint.name())
            })
            .collect::<Vec<_>>(),
        vec![
            (0, "slider"),
            (1, "path"),
            (2, "ik"),
            (3, "physics"),
            (4, "transform"),
        ]
    );
    assert!(matches!(
        constraints[0],
        ConstraintDataRef::Slider(_, data) if data.name() == "slider"
    ));

    assert!(data.find_bone("").is_none());
    assert!(data.find_slot("").is_none());
    assert!(data.find_skin("").is_none());
    assert!(data.find_event("").is_none());
    assert!(data.find_animation("").is_none());
    assert!(data.find_constraint::<IkConstraintData>("").is_none());
    assert!(
        data.find_constraint::<TransformConstraintData>("")
            .is_none()
    );
    assert!(data.find_constraint::<PathConstraintData>("").is_none());
    assert!(data.find_constraint::<PhysicsConstraintData>("").is_none());
    assert!(data.find_constraint::<SliderConstraintData>("").is_none());
}

#[test]
fn constraint_data_accessors_match_cpp_surface() {
    let mut ik = IkConstraintData::new("ik");
    assert_eq!(ik.name(), "ik");
    assert!(!ik.skin_required());
    assert!(ik.bones().is_empty());
    let mut relation_data = SkeletonData::default();
    relation_data.bones.push(BoneData {
        index: 0,
        name: "root".to_string(),
        ..BoneData::default()
    });
    relation_data.bones.push(BoneData {
        index: 1,
        name: "child".to_string(),
        parent: Some(0),
        ..BoneData::default()
    });
    relation_data.slots.push(SlotData {
        index: 0,
        name: "slot".to_string(),
        bone: 0,
        setup_pose: crate::SlotSetupPose::default(),
        ..SlotData::default()
    });
    relation_data
        .animations
        .push(Arc::new(Animation::new("slider-animation")));
    relation_data.rebuild_indices();

    assert_eq!(ik.target(&relation_data).name(), "root");
    assert_eq!(ik.scale_y_mode(), ScaleYMode::None);
    assert_eq!(ik.mix(), 0.0);
    assert_eq!(ik.softness(), 0.0);
    assert_eq!(ik.bend_direction(), 0);
    assert!(!ik.compress());
    assert!(!ik.stretch());

    ik.set_skin_required(true);
    ik.bones_mut().extend([1, 2]);
    ik.set_target(&relation_data.bones[1]);
    ik.set_scale_y_mode(ScaleYMode::Volume);
    ik.set_mix(0.75);
    ik.set_softness(4.5);
    ik.set_bend_direction(-1);
    ik.set_compress(true);
    ik.set_stretch(true);

    assert!(ik.skin_required());
    assert_eq!(ik.bones(), [1, 2]);
    relation_data.bones.push(BoneData {
        index: 2,
        name: "target".to_string(),
        ..BoneData::default()
    });
    relation_data.bones.push(BoneData {
        index: 3,
        name: "new-target".to_string(),
        ..BoneData::default()
    });
    ik.set_target(&relation_data.bones[3]);
    assert_eq!(ik.target(&relation_data).name(), "new-target");
    assert_eq!(ik.scale_y_mode(), ScaleYMode::Volume);
    assert_eq!(ik.mix(), 0.75);
    assert_eq!(ik.softness(), 4.5);
    assert_eq!(ik.bend_direction(), -1);
    assert!(ik.compress());
    assert!(ik.stretch());

    let mut transform = TransformConstraintData::new("transform");
    assert_eq!(transform.name(), "transform");
    assert!(!transform.skin_required());
    assert!(transform.bones().is_empty());
    assert_eq!(transform.source(&relation_data).name(), "root");
    assert_eq!(TransformConstraintData::ROTATION, 0);
    assert_eq!(TransformConstraintData::X, 1);
    assert_eq!(TransformConstraintData::Y, 2);
    assert_eq!(TransformConstraintData::SCALE_X, 3);
    assert_eq!(TransformConstraintData::SCALE_Y, 4);
    assert_eq!(TransformConstraintData::SHEAR_Y, 5);
    assert_eq!(transform.offset_rotation(), 0.0);
    assert_eq!(transform.offset_x(), 0.0);
    assert_eq!(transform.offset_y(), 0.0);
    assert_eq!(transform.offset_scale_x(), 0.0);
    assert_eq!(transform.offset_scale_y(), 0.0);
    assert_eq!(transform.offset_shear_y(), 0.0);
    assert!(!transform.local_source());
    assert!(!transform.local_target());
    assert!(!transform.additive());
    assert!(!transform.clamp());
    assert!(transform.properties().is_empty());
    assert_eq!(transform.mix_rotate(), 0.0);
    assert_eq!(transform.mix_x(), 0.0);
    assert_eq!(transform.mix_y(), 0.0);
    assert_eq!(transform.mix_scale_x(), 0.0);
    assert_eq!(transform.mix_scale_y(), 0.0);
    assert_eq!(transform.mix_shear_y(), 0.0);

    transform.set_skin_required(true);
    transform.bones_mut().extend([4, 5]);
    let transform_base = relation_data.bones.len();
    relation_data.bones.extend((0..5).map(|index| BoneData {
        index: transform_base + index,
        name: format!("transform-{index}"),
        ..BoneData::default()
    }));
    transform.set_source(&relation_data.bones[6]);
    transform.set_offset_rotation(10.0);
    transform.set_offset_x(11.0);
    transform.set_offset_y(12.0);
    transform.set_offset_scale_x(13.0);
    transform.set_offset_scale_y(14.0);
    transform.set_offset_shear_y(15.0);
    transform.set_local_source(true);
    transform.set_local_target(true);
    transform.set_additive(true);
    transform.set_clamp(true);
    transform.properties_mut().push(TransformFromProperty {
        property: TransformProperty::Rotate,
        offset: 1.5,
        to: vec![TransformToProperty {
            property: TransformProperty::X,
            offset: 2.5,
            max: 3.5,
            scale: 4.5,
        }],
    });
    transform.set_mix_rotate(0.1);
    transform.set_mix_x(0.2);
    transform.set_mix_y(0.3);
    transform.set_mix_scale_x(0.4);
    transform.set_mix_scale_y(0.5);
    transform.set_mix_shear_y(0.6);

    assert!(transform.skin_required());
    assert_eq!(transform.bones(), [4, 5]);
    let extra_base = relation_data.bones.len();
    relation_data.bones.extend((0..3).map(|index| BoneData {
        index: extra_base + index,
        name: format!("extra-{index}"),
        ..BoneData::default()
    }));
    assert_eq!(transform.source(&relation_data).name(), "transform-2");
    assert_eq!(transform.offset_rotation(), 10.0);
    assert_eq!(transform.offset_x(), 11.0);
    assert_eq!(transform.offset_y(), 12.0);
    assert_eq!(transform.offset_scale_x(), 13.0);
    assert_eq!(transform.offset_scale_y(), 14.0);
    assert_eq!(transform.offset_shear_y(), 15.0);
    assert!(transform.local_source());
    assert!(transform.local_target());
    assert!(transform.additive());
    assert!(transform.clamp());
    assert_eq!(
        transform.properties()[0].property,
        TransformProperty::Rotate
    );
    assert_eq!(transform.properties()[0].offset, 1.5);
    assert_eq!(
        transform.properties()[0].to[0].property,
        TransformProperty::X
    );
    assert_eq!(transform.mix_rotate(), 0.1);
    assert_eq!(transform.mix_x(), 0.2);
    assert_eq!(transform.mix_y(), 0.3);
    assert_eq!(transform.mix_scale_x(), 0.4);
    assert_eq!(transform.mix_scale_y(), 0.5);
    assert_eq!(transform.mix_shear_y(), 0.6);

    let mut path = PathConstraintData::new("path");
    assert_eq!(path.name(), "path");
    assert!(!path.skin_required());
    assert!(path.bones().is_empty());
    assert_eq!(path.slot(&relation_data).name(), "slot");
    assert_eq!(path.position_mode(), PositionMode::Fixed);
    assert_eq!(path.spacing_mode(), SpacingMode::Length);
    assert_eq!(path.rotate_mode(), RotateMode::Tangent);
    assert_eq!(path.offset_rotation(), 0.0);
    assert_eq!(path.position(), 0.0);
    assert_eq!(path.spacing(), 0.0);
    assert_eq!(path.mix_rotate(), 0.0);
    assert_eq!(path.mix_x(), 0.0);
    assert_eq!(path.mix_y(), 0.0);

    path.set_skin_required(true);
    path.bones_mut().extend([7, 8]);
    let slot_base = relation_data.slots.len();
    relation_data.slots.extend((0..10).map(|index| SlotData {
        index: slot_base + index,
        name: format!("slot-{index}"),
        bone: 0,
        setup_pose: crate::SlotSetupPose::default(),
        ..SlotData::default()
    }));
    path.set_slot(&relation_data.slots[10]);
    path.set_position_mode(PositionMode::Percent);
    path.set_spacing_mode(SpacingMode::Proportional);
    path.set_rotate_mode(RotateMode::ChainScale);
    path.set_offset_rotation(25.0);
    path.set_position(26.0);
    path.set_spacing(27.0);
    path.set_mix_rotate(0.7);
    path.set_mix_x(0.8);
    path.set_mix_y(0.9);

    assert!(path.skin_required());
    assert_eq!(path.bones(), [7, 8]);
    assert_eq!(path.slot(&relation_data).name(), "slot-9");
    assert_eq!(path.position_mode(), PositionMode::Percent);
    assert_eq!(path.spacing_mode(), SpacingMode::Proportional);
    assert_eq!(path.rotate_mode(), RotateMode::ChainScale);
    assert_eq!(path.offset_rotation(), 25.0);
    assert_eq!(path.position(), 26.0);
    assert_eq!(path.spacing(), 27.0);
    assert_eq!(path.mix_rotate(), 0.7);
    assert_eq!(path.mix_x(), 0.8);
    assert_eq!(path.mix_y(), 0.9);

    let mut physics = PhysicsConstraintData::new("physics");
    assert_eq!(physics.name(), "physics");
    assert!(!physics.skin_required());
    assert_eq!(physics.bone(&relation_data).name(), "root");
    assert_eq!(physics.step(), 0.0);
    assert_eq!(physics.x(), 0.0);
    assert_eq!(physics.y(), 0.0);
    assert_eq!(physics.rotate(), 0.0);
    assert_eq!(physics.scale_x(), 0.0);
    assert_eq!(physics.scale_y_mode(), ScaleYMode::None);
    assert_eq!(physics.shear_x(), 0.0);
    assert_eq!(physics.limit(), 0.0);
    assert_eq!(physics.inertia(), 0.0);
    assert_eq!(physics.strength(), 0.0);
    assert_eq!(physics.damping(), 0.0);
    assert_eq!(physics.mass_inverse(), 0.0);
    assert_eq!(physics.wind(), 0.0);
    assert_eq!(physics.gravity(), 0.0);
    assert_eq!(physics.mix(), 0.0);
    assert!(!physics.inertia_global());
    assert!(!physics.strength_global());
    assert!(!physics.damping_global());
    assert!(!physics.mass_global());
    assert!(!physics.wind_global());
    assert!(!physics.gravity_global());
    assert!(!physics.mix_global());

    physics.set_skin_required(true);
    let physics_base = relation_data.bones.len();
    relation_data.bones.extend((0..11).map(|index| BoneData {
        index: physics_base + index,
        name: format!("physics-{index}"),
        ..BoneData::default()
    }));
    physics.set_bone(&relation_data.bones[15]);
    physics.set_step(1.0 / 30.0);
    physics.set_x(0.11);
    physics.set_y(0.12);
    physics.set_rotate(0.13);
    physics.set_scale_x(0.14);
    physics.set_scale_y_mode(ScaleYMode::Uniform);
    physics.set_shear_x(0.15);
    physics.set_limit(20.0);
    physics.set_inertia(0.21);
    physics.set_strength(0.22);
    physics.set_damping(0.23);
    physics.set_mass_inverse(0.24);
    physics.set_wind(0.25);
    physics.set_gravity(0.26);
    physics.set_mix(0.27);
    physics.set_inertia_global(true);
    physics.set_strength_global(true);
    physics.set_damping_global(true);
    physics.set_mass_global(true);
    physics.set_wind_global(true);
    physics.set_gravity_global(true);
    physics.set_mix_global(true);

    assert!(physics.skin_required());
    assert_eq!(physics.bone(&relation_data).name(), "physics-3");
    assert_eq!(physics.step(), 1.0 / 30.0);
    assert_eq!(physics.x(), 0.11);
    assert_eq!(physics.y(), 0.12);
    assert_eq!(physics.rotate(), 0.13);
    assert_eq!(physics.scale_x(), 0.14);
    assert_eq!(physics.scale_y_mode(), ScaleYMode::Uniform);
    assert_eq!(physics.shear_x(), 0.15);
    assert_eq!(physics.limit(), 20.0);
    assert_eq!(physics.inertia(), 0.21);
    assert_eq!(physics.strength(), 0.22);
    assert_eq!(physics.damping(), 0.23);
    assert_eq!(physics.mass_inverse(), 0.24);
    assert_eq!(physics.wind(), 0.25);
    assert_eq!(physics.gravity(), 0.26);
    assert_eq!(physics.mix(), 0.27);
    assert!(physics.inertia_global());
    assert!(physics.strength_global());
    assert!(physics.damping_global());
    assert!(physics.mass_global());
    assert!(physics.wind_global());
    assert!(physics.gravity_global());
    assert!(physics.mix_global());

    let mut slider = SliderConstraintData::new("slider");
    assert_eq!(slider.name(), "slider");
    assert!(!slider.skin_required());
    assert!(slider.animation(&relation_data).is_none());
    assert!(!slider.additive());
    assert!(!slider.looped());
    assert!(slider.bone(&relation_data).is_none());
    assert_eq!(slider.property(), None);
    assert_eq!(slider.offset(), 0.0);
    assert_eq!(slider.property_offset(), 0.0);
    assert_eq!(slider.scale(), 0.0);
    assert_eq!(slider.max(), 0.0);
    assert!(!slider.local());
    assert_eq!(slider.setup_time(), 0.0);
    assert_eq!(slider.setup_mix(), 0.0);

    slider.set_skin_required(true);
    slider.set_additive(true);
    slider.set_looped(true);
    let slider_base = relation_data.bones.len();
    relation_data.bones.extend((0..13).map(|index| BoneData {
        index: slider_base + index,
        name: format!("slider-{index}"),
        ..BoneData::default()
    }));
    slider.set_bone(Some(&relation_data.bones[24]));
    slider.set_property(Some(TransformProperty::ShearY));
    slider.set_property_offset(7.0);
    slider.set_offset(31.0);
    slider.set_scale(32.0);
    slider.set_max(33.0);
    slider.set_local(true);
    slider.set_setup_time(34.0);
    slider.set_setup_mix(0.35);
    slider.set_animation(&relation_data.animations[0]);

    assert!(slider.skin_required());
    assert_eq!(
        slider.animation(&relation_data).map(|a| a.name()),
        Some("slider-animation")
    );
    assert!(slider.additive());
    assert!(slider.looped());
    assert_eq!(
        slider.bone(&relation_data).map(BoneData::name),
        Some("slider-1")
    );
    assert_eq!(slider.property(), Some(TransformProperty::ShearY));
    assert_eq!(slider.property_offset(), 7.0);
    assert_eq!(slider.offset(), 31.0);
    assert_eq!(slider.scale(), 32.0);
    assert_eq!(slider.max(), 33.0);
    assert!(slider.local());
    assert_eq!(slider.setup_time(), 34.0);
    assert_eq!(slider.setup_mix(), 0.35);

    slider.animation = None;
    slider.animation_name = None;
    slider.set_bone(None);
    slider.set_property(None);
    assert!(slider.animation(&relation_data).is_none());
    assert!(slider.bone(&relation_data).is_none());
    assert_eq!(slider.property(), None);

    let mut clip_data = SkeletonData::default();
    clip_data.slots.push(SlotData {
        index: 0,
        name: "clip-start".to_string(),
        ..SlotData::default()
    });
    clip_data.slots.push(SlotData {
        index: 1,
        name: "clip-end".to_string(),
        ..SlotData::default()
    });
    let clip = ClippingAttachmentData {
        attachment_id: 1,
        timeline_attachment_id: 1,
        vertex_id: 0,
        name: "clip".to_string(),
        color: ClippingAttachmentData::DEFAULT_COLOR,
        timeline_slots: Vec::new(),
        vertices: crate::MeshVertices::Unweighted(Vec::new()),
        end_slot: Some(1),
        convex: true,
        inverse: false,
    };

    let mut clip_with_end = clip.clone();
    clip_with_end.set_end_slot(Some(&clip_data.slots[1]));

    assert_eq!(
        clip.end_slot(&clip_data).map(SlotData::name),
        Some("clip-end")
    );
    assert_eq!(
        clip_with_end.end_slot(&clip_data).map(SlotData::name),
        Some("clip-end")
    );
}

#[test]
fn skeleton_data_header_getters_match_cpp_names() {
    let mut data = SkeletonData::default();
    data.set_name("hero");
    data.set_version("4.3.8");
    data.set_hash("123");
    data.set_x(1.0);
    data.set_y(2.0);
    data.set_width(3.0);
    data.set_height(4.0);
    data.set_reference_scale(50.0);
    data.set_fps(24.0);
    data.set_images_path("images/");
    data.set_audio_path("audio/");

    assert_eq!(data.name(), "hero");
    assert_eq!(data.version(), Some("4.3.8"));
    assert_eq!(data.hash(), "123");
    assert_eq!(data.x(), 1.0);
    assert_eq!(data.y(), 2.0);
    assert_eq!(data.width(), 3.0);
    assert_eq!(data.height(), 4.0);
    assert_eq!(data.reference_scale(), 50.0);
    assert_eq!(data.fps(), 24.0);
    assert_eq!(data.images_path(), "images/");
    assert_eq!(data.audio_path(), "audio/");
}

#[test]
fn bone_and_slot_data_accessors_match_cpp_surface() {
    let mut bone = BoneData::default();
    bone.set_length(12.5);
    bone.set_skin_required(true);
    bone.set_icon("root-icon");
    bone.set_icon_size(2.5);
    bone.set_icon_rotation(45.0);
    bone.set_visible(false);

    assert_eq!(bone.name(), "");
    assert_eq!(bone.length(), 12.5);
    assert!(bone.skin_required());
    assert_eq!(bone.color(), [0.61, 0.61, 0.61, 1.0]);
    assert_eq!(bone.icon(), "root-icon");
    assert_eq!(bone.icon_size(), 2.5);
    assert_eq!(bone.icon_rotation(), 45.0);
    assert!(!bone.visible());

    let mut slot = SlotData::default();
    slot.set_attachment_name(Some("head"));
    slot.set_blend_mode(crate::BlendMode::Additive);
    slot.set_visible(false);

    assert_eq!(slot.name(), "");
    assert_eq!(slot.attachment_name(), Some("head"));
    assert_eq!(slot.blend_mode(), crate::BlendMode::Additive);
    assert!(!slot.visible());
}

#[test]
fn animation_getters_and_duration_setter_match_cpp_surface() {
    let mut animation = Animation::new("walk");

    assert_eq!(animation.name(), "walk");
    assert_eq!(animation.duration(), 0.0);
    assert_eq!(animation.color(), Animation::DEFAULT_COLOR);
    assert!(animation.timelines().is_empty());
    assert!(animation.bones().is_empty());

    animation.set_duration(1.25);
    animation.color_mut()[2] = 0.5;

    assert_eq!(animation.duration(), 1.25);
    assert_eq!(animation.color(), [1.0, 1.0, 0.5, 1.0]);
}

#[test]
fn animation_search_matches_cpp_scan_semantics() {
    let frames = [0.0, 0.3, 0.6, 0.9];

    assert_eq!(Animation::search(&frames, -0.1), 0);
    assert_eq!(Animation::search(&frames, 0.0), 0);
    assert_eq!(Animation::search(&frames, 0.29), 0);
    assert_eq!(Animation::search(&frames, 0.3), 1);
    assert_eq!(Animation::search(&frames, 0.89), 2);
    assert_eq!(Animation::search(&frames, 1.0), 3);
}

#[test]
fn animation_search_with_step_matches_cpp_scan_semantics() {
    let frames = [0.0, 0.1, 0.3, 0.2, 0.6, 0.5, 0.9, 0.8];

    assert_eq!(Animation::search_with_step(&frames, 0.29, 2), 0);
    assert_eq!(Animation::search_with_step(&frames, 0.3, 2), 2);
    assert_eq!(Animation::search_with_step(&frames, 0.59, 2), 2);
    assert_eq!(Animation::search_with_step(&frames, 0.9, 2), 6);
}

#[test]
fn animation_has_timeline_matches_cpp_property_scan_semantics() {
    let rotate_tl = Timeline::Bone(BoneTimeline::Rotate(RotateTimeline {
        bone_index: 0,
        frames: Vec::new(),
    }));
    let path_tl = Timeline::PathConstraint(crate::PathConstraintTimeline::Position(
        crate::PathConstraintPositionTimeline {
            constraint_index: 0,
            frames: Vec::new(),
        },
    ));
    let draw_order_tl = Timeline::DrawOrder(crate::DrawOrderTimeline { frames: Vec::new() });

    let rotate_ids = rotate_tl.property_ids().as_slice().to_vec();
    let path_ids = path_tl.property_ids().as_slice().to_vec();
    let draw_order_ids = draw_order_tl.property_ids().as_slice().to_vec();

    let mut animation = Animation::new("anim");
    animation.set_timelines(vec![rotate_tl, path_tl, draw_order_tl], Vec::new());

    assert!(!animation.has_timeline(&[]));
    assert!(animation.has_timeline(&rotate_ids));
    assert!(animation.has_timeline(&path_ids));
    assert!(animation.has_timeline(&draw_order_ids));
    assert!(!animation.has_timeline(&[u64::MAX]));
}

#[test]
fn skin_data_color_and_bone_accessors_match_cpp_surface() {
    let mut skin = SkinData::new("skin");
    skin.color_mut()[1] = 0.75;
    skin.bones_mut().extend([1, 3]);

    assert_eq!(skin.color(), [0.99607843, 0.75, 0.30980393, 1.0]);
    assert_eq!(skin.bones(), [1, 3]);
}

#[test]
fn skin_data_constraints_follow_cpp_section_order() {
    let mut data = SkeletonData::default();
    data.ik_constraints.push(IkConstraintData {
        name: "ik".to_string(),
        order: 2,
        skin_required: false,
        bones: vec![],
        target: 0,
        scale_y_mode: ScaleYMode::None,
        mix: 0.0,
        softness: 0.0,
        compress: false,
        stretch: false,
        bend_direction: 0,
    });
    data.transform_constraints.push(TransformConstraintData {
        name: "transform".to_string(),
        order: 4,
        skin_required: false,
        bones: vec![],
        source: 0,
        local_source: false,
        local_target: false,
        additive: false,
        clamp: false,
        offsets: [0.0; 6],
        properties: Vec::new(),
        mix_rotate: 0.0,
        mix_x: 0.0,
        mix_y: 0.0,
        mix_scale_x: 0.0,
        mix_scale_y: 0.0,
        mix_shear_y: 0.0,
    });
    data.path_constraints.push(PathConstraintData {
        name: "path".to_string(),
        order: 1,
        bones: vec![],
        target: 0,
        position_mode: PositionMode::Fixed,
        spacing_mode: SpacingMode::Length,
        rotate_mode: RotateMode::Tangent,
        offset_rotation: 0.0,
        position: 0.0,
        spacing: 0.0,
        mix_rotate: 0.0,
        mix_x: 0.0,
        mix_y: 0.0,
        skin_required: false,
    });
    data.physics_constraints.push(PhysicsConstraintData {
        name: "physics".to_string(),
        order: 3,
        skin_required: false,
        bone: 0,
        x: 0.0,
        y: 0.0,
        rotate: 0.0,
        scale_x: 0.0,
        scale_y_mode: ScaleYMode::None,
        shear_x: 0.0,
        limit: 0.0,
        step: 0.0,
        inertia: 0.0,
        strength: 0.0,
        damping: 0.0,
        mass_inverse: 0.0,
        wind: 0.0,
        gravity: 0.0,
        mix: 0.0,
        inertia_global: false,
        strength_global: false,
        damping_global: false,
        mass_global: false,
        wind_global: false,
        gravity_global: false,
        mix_global: false,
    });
    data.slider_constraints
        .push(SliderConstraintData::new("slider"));
    data.slider_constraints[0].order = 0;

    let mut skin = SkinData::new("skin");
    skin.constraints_mut().extend([
        SkinConstraintEntry::new(SkinConstraintKind::Ik, 0),
        SkinConstraintEntry::new(SkinConstraintKind::Transform, 0),
        SkinConstraintEntry::new(SkinConstraintKind::Path, 0),
        SkinConstraintEntry::new(SkinConstraintKind::Physics, 0),
        SkinConstraintEntry::new(SkinConstraintKind::Slider, 0),
    ]);

    let mut constraints = vec![
        ConstraintDataRef::Ik(0, &data.ik_constraints[0]),
        ConstraintDataRef::Transform(0, &data.transform_constraints[0]),
        ConstraintDataRef::Path(0, &data.path_constraints[0]),
        ConstraintDataRef::Physics(0, &data.physics_constraints[0]),
        ConstraintDataRef::Slider(0, &data.slider_constraints[0]),
    ];
    sort_constraint_refs(&mut constraints);
    assert_eq!(
        constraints
            .iter()
            .map(|constraint| {
                let order = match constraint {
                    ConstraintDataRef::Ik(_, data) => data.order,
                    ConstraintDataRef::Transform(_, data) => data.order,
                    ConstraintDataRef::Path(_, data) => data.order,
                    ConstraintDataRef::Physics(_, data) => data.order,
                    ConstraintDataRef::Slider(_, data) => data.order,
                };
                (order, constraint.name())
            })
            .collect::<Vec<_>>(),
        vec![
            (0, "slider"),
            (1, "path"),
            (2, "ik"),
            (3, "physics"),
            (4, "transform"),
        ]
    );
}

#[test]
fn skin_data_attachment_entries_expose_flattened_cpp_style_view() {
    let mut skin = SkinData::new("skin");
    skin.set_attachment(
        1,
        "slot-1-a",
        crate::AttachmentData::Region(crate::RegionAttachmentData {
            attachment_id: 1,
            timeline_attachment_id: 1,
            name: "slot-1-a".to_string(),
            path: "slot-1-a.png".to_string(),
            sequence: crate::SequenceDef::default_single(1),
            color: [1.0, 1.0, 1.0, 1.0],
            timeline_slots: Vec::new(),
            x: 0.0,
            y: 0.0,
            rotation: 0.0,
            scale_x: 1.0,
            scale_y: 1.0,
            width: 0.0,
            height: 0.0,
        }),
    );
    skin.set_attachment(
        0,
        "slot-0-a",
        crate::AttachmentData::Region(crate::RegionAttachmentData {
            attachment_id: 2,
            timeline_attachment_id: 2,
            name: "slot-0-a".to_string(),
            path: "slot-0-a.png".to_string(),
            sequence: crate::SequenceDef::default_single(2),
            color: [1.0, 1.0, 1.0, 1.0],
            timeline_slots: Vec::new(),
            x: 0.0,
            y: 0.0,
            rotation: 0.0,
            scale_x: 1.0,
            scale_y: 1.0,
            width: 0.0,
            height: 0.0,
        }),
    );

    let entries = skin.attachments().collect::<Vec<_>>();
    assert_eq!(
        entries
            .iter()
            .map(|entry| (
                entry.slot_index(),
                entry.placeholder(),
                entry.attachment().name()
            ))
            .collect::<Vec<_>>(),
        vec![(0, "slot-0-a", "slot-0-a"), (1, "slot-1-a", "slot-1-a"),]
    );
}

#[test]
fn animation_bones_reports_unique_affected_bone_indices_like_cpp() {
    let mut animation = Animation::new("bones");
    animation.set_timelines(
        vec![
            Timeline::Bone(BoneTimeline::Rotate(RotateTimeline {
                bone_index: 2,
                frames: Vec::new(),
            })),
            Timeline::Bone(BoneTimeline::ScaleX(ScaleXTimeline {
                bone_index: 0,
                frames: Vec::new(),
            })),
            Timeline::Bone(BoneTimeline::Rotate(RotateTimeline {
                bone_index: 2,
                frames: Vec::new(),
            })),
        ],
        Vec::new(),
    );

    assert_eq!(animation.bones(), &[2, 0]);
}

#[test]
fn skeleton_data_skins_and_events_preserve_cpp_array_order() {
    let mut data = SkeletonData::default();
    for skin_name in ["skin-b", "default", "skin-a"] {
        data.skins.push(SkinData::new(skin_name));
    }
    for (idx, event_name) in ["event-b", "event-a"].into_iter().enumerate() {
        data.events.push(Arc::new(EventData::with_setup_pose(
            EventDataId(idx as u32),
            event_name,
            "",
            crate::EventSetupPose {
                int_value: 0,
                float_value: 0.0,
                string: Arc::from(""),
                volume: 1.0,
                balance: 0.0,
            },
        )));
    }

    assert_eq!(
        data.skins.iter().map(SkinData::name).collect::<Vec<_>>(),
        vec!["skin-b", "default", "skin-a"]
    );
    assert_eq!(
        data.events
            .iter()
            .map(|event| event.name())
            .collect::<Vec<_>>(),
        vec!["event-b", "event-a"]
    );
}

#[cfg(feature = "json")]
#[test]
fn skeleton_data_constraints_follow_cpp_unified_order_after_json_parse() {
    let data = SkeletonData::from_json_str(
        r#"
{
  "skeleton": { "spine": "4.3.00" },
  "bones": [
    { "name": "root" },
    { "name": "child", "parent": "root" }
  ],
  "slots": [
    { "name": "slot", "bone": "root" }
  ],
  "skins": {},
  "constraints": [
    { "type": "physics", "name": "physics", "bone": "child" },
    { "type": "slider", "name": "slider", "bone": "child", "property": "x", "from": 0, "to": 1, "scale": 1, "animation": "anim" },
    { "type": "ik", "name": "ik", "bones": ["child"], "target": "root" },
    { "type": "path", "name": "path", "bones": ["child"], "slot": "slot" },
    { "type": "transform", "name": "transform", "bones": ["child"], "source": "root" }
  ],
  "animations": {
    "anim": {}
  }
}
"#,
    )
    .expect("parse skeleton json");

    assert_eq!(
        data.constraints()
            .iter()
            .map(|constraint| {
                let order = match constraint {
                    ConstraintDataRef::Ik(_, data) => data.order,
                    ConstraintDataRef::Transform(_, data) => data.order,
                    ConstraintDataRef::Path(_, data) => data.order,
                    ConstraintDataRef::Physics(_, data) => data.order,
                    ConstraintDataRef::Slider(_, data) => data.order,
                };
                (order, constraint.name())
            })
            .collect::<Vec<_>>(),
        vec![
            (0, "physics"),
            (1, "slider"),
            (2, "ik"),
            (3, "path"),
            (4, "transform"),
        ]
    );
}

#[test]
fn skin_data_constraint_entries_expose_flattened_cpp_style_view() {
    let mut skin = SkinData::new("skin");
    skin.constraints_mut().extend([
        SkinConstraintEntry::new(SkinConstraintKind::Ik, 2),
        SkinConstraintEntry::new(SkinConstraintKind::Transform, 4),
        SkinConstraintEntry::new(SkinConstraintKind::Path, 6),
        SkinConstraintEntry::new(SkinConstraintKind::Physics, 8),
        SkinConstraintEntry::new(SkinConstraintKind::Slider, 10),
    ]);

    assert_eq!(
        skin.constraints()
            .iter()
            .map(|entry| (entry.kind(), entry.index()))
            .collect::<Vec<_>>(),
        vec![
            (crate::SkinConstraintKind::Ik, 2),
            (crate::SkinConstraintKind::Transform, 4),
            (crate::SkinConstraintKind::Path, 6),
            (crate::SkinConstraintKind::Physics, 8),
            (crate::SkinConstraintKind::Slider, 10),
        ]
    );
}

#[cfg(feature = "json")]
#[test]
fn skeleton_data_skins_and_events_follow_cpp_order_after_json_parse() {
    let data = SkeletonData::from_json_str(
        r#"
{
  "skeleton": { "spine": "4.3.00" },
  "bones": [
    { "name": "root" }
  ],
  "slots": [
    { "name": "slot", "bone": "root" }
  ],
  "skins": [
    { "name": "skin-b" },
    { "name": "default" },
    { "name": "skin-a" }
  ],
  "events": {
    "event-b": { "int": 2 },
    "event-a": { "int": 1 }
  },
  "animations": {}
}
"#,
    )
    .expect("parse skeleton json");

    assert_eq!(
        data.skins.iter().map(SkinData::name).collect::<Vec<_>>(),
        vec!["skin-b", "default", "skin-a"]
    );
    assert_eq!(
        data.events
            .iter()
            .map(|event| event.name())
            .collect::<Vec<_>>(),
        vec!["event-b", "event-a"]
    );
}
