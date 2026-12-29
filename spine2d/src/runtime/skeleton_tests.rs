use std::sync::Arc;

use crate::model::SkeletonDataId;
use crate::{
    Animation, AttachmentData, AttachmentFrame, AttachmentTimeline, BlendMode, BoneData,
    ClippingAttachmentData, ColorFrame, ColorTimeline, ConstraintRef, ConstraintRefMut, Curve,
    DrawOrderFrame, DrawOrderTimeline, IkConstraint, IkConstraintData, Inherit, MeshAttachmentData,
    MeshGeometry, MeshVertices, PathConstraint, PathConstraintData, PhysicsConstraint,
    PhysicsConstraintData, PositionMode, RegionAttachmentData, RotateMode, ScaleYMode, SequenceDef,
    Skeleton, SkeletonClipper, SkeletonData, SkinData, SliderConstraint, SliderConstraintData,
    SlotData, SpacingMode, Timeline, TransformConstraint, TransformConstraintData, UpdateCacheItem,
};

fn assert_approx(actual: f32, expected: f32) {
    let diff = (actual - expected).abs();
    assert!(
        diff <= 1.0e-6,
        "expected {expected}, got {actual} (diff {diff})"
    );
}

fn assert_approx_pair(actual: (f32, f32), expected: (f32, f32)) {
    assert_approx(actual.0, expected.0);
    assert_approx(actual.1, expected.1);
}

fn assert_approx_angle(actual: f32, expected: f32) {
    let diff = (actual - expected).abs();
    assert!(
        diff <= 1.0e-5,
        "expected {expected}, got {actual} (diff {diff})"
    );
}

fn finish_data(mut data: SkeletonData) -> Arc<SkeletonData> {
    data.rebuild_indices();
    Arc::new(data)
}

fn empty_skeleton_data() -> Arc<SkeletonData> {
    finish_data(SkeletonData::new_with_id(SkeletonDataId::next()))
}

fn region_attachment(id: u32, name: &str, color: [f32; 4]) -> AttachmentData {
    AttachmentData::Region(RegionAttachmentData {
        attachment_id: id,
        timeline_attachment_id: id,
        name: name.to_string(),
        path: name.to_string(),
        sequence: SequenceDef::default_single(id),
        color,
        timeline_slots: Vec::new(),
        x: 0.0,
        y: 0.0,
        rotation: 0.0,
        scale_x: 1.0,
        scale_y: 1.0,
        width: 1.0,
        height: 1.0,
    })
}

fn mesh_attachment(
    attachment_id: u32,
    timeline_attachment_id: u32,
    name: &str,
    vertex_id: u32,
) -> AttachmentData {
    AttachmentData::Mesh(MeshAttachmentData {
        attachment_id,
        timeline_attachment_id,
        vertex_id,
        name: name.to_string(),
        path: name.to_string(),
        timeline_slots: vec![0],
        sequence: SequenceDef::default_single(attachment_id),
        color: [1.0, 1.0, 1.0, 1.0],
        geometry: Arc::new(MeshGeometry {
            vertices: MeshVertices::Unweighted(vec![
                [-1.0, -1.0],
                [1.0, -1.0],
                [1.0, 1.0],
                [-1.0, 1.0],
            ]),
            uvs: vec![[0.0, 0.0]; 4],
            triangles: vec![0, 1, 2, 2, 3, 0],
            hull_length: 0,
            edges: Vec::new(),
        }),
        width: 0.0,
        height: 0.0,
    })
}

fn named_attachment_skeleton_data() -> Arc<SkeletonData> {
    let id = SkeletonDataId::next();
    let mut default_skin = SkinData::for_skeleton("default", id);
    default_skin.set_attachment(
        0,
        "shared",
        region_attachment(1, "default-shared", [1.0, 0.0, 0.0, 1.0]),
    );
    default_skin.set_attachment(
        1,
        "fallback",
        region_attachment(2, "default-fallback", [0.0, 1.0, 0.0, 1.0]),
    );

    let mut custom_skin = SkinData::for_skeleton("custom", id);
    custom_skin.set_attachment(
        0,
        "shared",
        region_attachment(3, "custom-shared", [0.0, 0.0, 1.0, 1.0]),
    );

    let mut data = SkeletonData::new_with_id(id);
    data.bones = vec![
        BoneData {
            index: 0,
            name: "root".to_string(),
            parent: None,
            length: 0.0,
            skin_required: false,
            ..Default::default()
        },
        BoneData {
            index: 1,
            name: "child".to_string(),
            parent: Some(0),
            length: 0.0,
            skin_required: false,
            ..Default::default()
        },
    ];
    data.slots = vec![
        SlotData {
            index: 0,
            name: "slot0".to_string(),
            bone: 0,
            attachment: Some(Arc::from("shared")),
            ..Default::default()
        },
        SlotData {
            index: 1,
            name: "slot1".to_string(),
            bone: 1,
            attachment: None,
            ..Default::default()
        },
    ];
    data.skins = vec![default_skin, custom_skin];
    data.default_skin = Some(0);
    finish_data(data)
}

fn linked_mesh_attachment_skeleton_data() -> Arc<SkeletonData> {
    let id = SkeletonDataId::next();
    let mut default_skin = SkinData::for_skeleton("default", id);
    // `parent` and `child` share `timeline_attachment_id = 1`; `other` has `timeline_attachment_id = 3`.
    default_skin.set_attachment(0, "parent", mesh_attachment(1, 1, "parent", 1));
    default_skin.set_attachment(0, "child", mesh_attachment(2, 1, "child", 2));
    default_skin.set_attachment(0, "other", mesh_attachment(3, 3, "other", 3));

    let mut data = SkeletonData::new_with_id(id);
    data.bones = vec![BoneData {
        index: 0,
        name: "root".to_string(),
        parent: None,
        length: 0.0,
        skin_required: false,
        ..Default::default()
    }];
    data.slots = vec![SlotData {
        index: 0,
        name: "slot0".to_string(),
        bone: 0,
        attachment: Some(Arc::from("parent")),
        ..Default::default()
    }];
    data.skins = vec![default_skin];
    data.default_skin = Some(0);
    finish_data(data)
}

fn skin_switch_linked_mesh_skeleton_data() -> Arc<SkeletonData> {
    let id = SkeletonDataId::next();
    let mut default_skin = SkinData::for_skeleton("default", id);
    default_skin.set_attachment(0, "mesh", mesh_attachment(1, 100, "default-mesh", 0));

    let mut old_skin = SkinData::for_skeleton("old", id);
    old_skin.set_attachment(0, "mesh", mesh_attachment(2, 100, "old-mesh", 1));

    let mut new_skin = SkinData::for_skeleton("new", id);
    new_skin.set_attachment(0, "mesh", mesh_attachment(3, 100, "new-mesh", 2));

    let mut data = SkeletonData::new_with_id(id);
    data.bones = vec![BoneData {
        index: 0,
        name: "root".to_string(),
        parent: None,
        length: 0.0,
        skin_required: false,
        ..Default::default()
    }];
    data.slots = vec![SlotData {
        index: 0,
        name: "slot0".to_string(),
        bone: 0,
        attachment: Some(Arc::from("mesh")),
        ..Default::default()
    }];
    data.skins = vec![default_skin, old_skin, new_skin];
    data.default_skin = Some(0);
    finish_data(data)
}

fn physics_constraint_data(name: &str, order: i32, bone: usize) -> PhysicsConstraintData {
    PhysicsConstraintData {
        name: name.to_string(),
        order,
        skin_required: false,
        bone,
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
        mix: 1.0,
        inertia_global: false,
        strength_global: false,
        damping_global: false,
        mass_global: false,
        wind_global: false,
        gravity_global: false,
        mix_global: false,
    }
}

fn constraint_lookup_skeleton_data() -> Arc<SkeletonData> {
    let mut data = SkeletonData::new_with_id(SkeletonDataId::next());
    data.bones = vec![BoneData {
        index: 0,
        name: "root".to_string(),
        parent: None,
        length: 0.0,
        skin_required: false,
        ..Default::default()
    }];
    data.slots = vec![SlotData {
        index: 0,
        name: "slot".to_string(),
        bone: 0,
        attachment: None,
        ..Default::default()
    }];
    data.ik_constraints = vec![IkConstraintData {
        name: "ik".to_string(),
        order: 0,
        skin_required: false,
        bones: vec![0],
        target: 0,
        scale_y_mode: ScaleYMode::None,
        mix: 1.0,
        softness: 0.0,
        compress: false,
        stretch: false,
        bend_direction: 1,
    }];
    data.transform_constraints = vec![TransformConstraintData {
        name: "transform".to_string(),
        order: 1,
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
    }];
    data.path_constraints = vec![PathConstraintData {
        name: "path".to_string(),
        order: 2,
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
    }];
    data.physics_constraints = vec![physics_constraint_data("physics", 3, 0)];
    data.slider_constraints = vec![SliderConstraintData {
        name: "slider".to_string(),
        order: 4,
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
        scale: 1.0,
        local: false,
        animation: None,
        animation_name: None,
    }];
    finish_data(data)
}

fn slider_draw_order_skeleton_data() -> Arc<SkeletonData> {
    let id = SkeletonDataId::next();
    let animation = Arc::new(Animation::from_timelines(
        "slider-draw".to_string(),
        0.0,
        Animation::DEFAULT_COLOR,
        vec![Timeline::DrawOrder(DrawOrderTimeline {
            frames: vec![DrawOrderFrame {
                time: 0.0,
                draw_order_to_setup_index: Some(vec![1, 0]),
            }],
        })],
        Vec::new(),
        Some(id),
    ));
    let mut data = SkeletonData::new_with_id(id);
    data.bones = vec![BoneData {
        index: 0,
        name: "root".to_string(),
        parent: None,
        length: 0.0,
        skin_required: false,
        ..Default::default()
    }];
    data.slots = vec![
        SlotData {
            index: 0,
            name: "slot0".to_string(),
            bone: 0,
            attachment: None,
            ..Default::default()
        },
        SlotData {
            index: 1,
            name: "slot1".to_string(),
            bone: 0,
            attachment: None,
            ..Default::default()
        },
    ];
    data.animations = vec![animation];
    data.slider_constraints = vec![SliderConstraintData {
        name: "slider".to_string(),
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
        scale: 1.0,
        local: false,
        animation: Some(0),
        animation_name: Some("slider-animation".to_string()),
    }];
    finish_data(data)
}

fn slider_slot_pose_skeleton_data() -> Arc<SkeletonData> {
    let id = SkeletonDataId::next();
    let animation = Arc::new(Animation::from_timelines(
        "slider-slot-pose".to_string(),
        0.0,
        Animation::DEFAULT_COLOR,
        vec![
            Timeline::SlotAttachment(AttachmentTimeline {
                slot_index: 0,
                frames: vec![AttachmentFrame {
                    time: 0.0,
                    name: Some(Arc::from("alt")),
                }],
            }),
            Timeline::SlotColor(ColorTimeline {
                slot_index: 0,
                frames: vec![ColorFrame {
                    time: 0.0,
                    color: [0.2, 0.3, 0.4, 0.5],
                    curve: [Curve::Linear; 4],
                }],
            }),
        ],
        Vec::new(),
        Some(id),
    ));

    let mut default_skin = SkinData::for_skeleton("default", id);
    default_skin.set_attachment(
        0,
        "base",
        AttachmentData::Region(RegionAttachmentData {
            attachment_id: 1,
            timeline_attachment_id: 1,
            name: "base".to_string(),
            path: "base".to_string(),
            sequence: SequenceDef::default_single(1),
            color: [1.0, 1.0, 1.0, 1.0],
            timeline_slots: Vec::new(),
            x: 0.0,
            y: 0.0,
            rotation: 0.0,
            scale_x: 1.0,
            scale_y: 1.0,
            width: 2.0,
            height: 2.0,
        }),
    );
    default_skin.set_attachment(
        0,
        "alt",
        AttachmentData::Region(RegionAttachmentData {
            attachment_id: 2,
            timeline_attachment_id: 2,
            name: "alt".to_string(),
            path: "alt".to_string(),
            sequence: SequenceDef::default_single(2),
            color: [1.0, 1.0, 1.0, 1.0],
            timeline_slots: Vec::new(),
            x: 0.0,
            y: 0.0,
            rotation: 0.0,
            scale_x: 1.0,
            scale_y: 1.0,
            width: 2.0,
            height: 2.0,
        }),
    );

    let mut data = SkeletonData::new_with_id(id);
    data.bones = vec![BoneData {
        index: 0,
        name: "root".to_string(),
        parent: None,
        length: 0.0,
        skin_required: false,
        ..Default::default()
    }];
    data.slots = vec![SlotData {
        index: 0,
        name: "slot0".to_string(),
        bone: 0,
        attachment: Some(Arc::from("base")),
        setup_pose: crate::SlotSetupPose {
            color: [0.1, 0.2, 0.3, 0.4],
            has_dark: false,
            dark_color: [0.0, 0.0, 0.0],
            sequence_index: 0,
        },
        ..Default::default()
    }];
    data.skins = vec![default_skin];
    data.default_skin = Some(0);
    data.animations = vec![animation];
    data.slider_constraints = vec![SliderConstraintData {
        name: "slider".to_string(),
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
        scale: 1.0,
        local: false,
        animation: Some(0),
        animation_name: Some("slider-animation".to_string()),
    }];
    finish_data(data)
}

fn setup_pose_split_skeleton_data() -> Arc<SkeletonData> {
    let mut physics = physics_constraint_data("physics", 3, 0);
    physics.inertia = 0.1;
    physics.strength = 0.2;
    physics.damping = 0.3;
    physics.mass_inverse = 0.4;
    physics.wind = 0.5;
    physics.gravity = 0.6;
    physics.mix = 0.7;

    let mut data = SkeletonData::new_with_id(SkeletonDataId::next());
    data.bones = vec![BoneData {
        index: 0,
        name: "root".to_string(),
        parent: None,
        length: 0.0,
        skin_required: false,
        x: 1.0,
        y: 2.0,
        rotation: 3.0,
        scale_x: 4.0,
        scale_y: 5.0,
        shear_x: 6.0,
        shear_y: 7.0,
        ..Default::default()
    }];
    data.slots = vec![
        SlotData {
            index: 0,
            name: "slot0".to_string(),
            bone: 0,
            attachment: None,
            setup_pose: crate::SlotSetupPose {
                color: [0.1, 0.2, 0.3, 0.4],
                has_dark: true,
                dark_color: [0.5, 0.6, 0.7],
                sequence_index: 0,
            },
            blend: BlendMode::Additive,
            visible: true,
        },
        SlotData {
            index: 1,
            name: "slot1".to_string(),
            bone: 0,
            attachment: None,
            ..Default::default()
        },
    ];
    data.ik_constraints = vec![IkConstraintData {
        name: "ik".to_string(),
        order: 0,
        skin_required: false,
        bones: vec![0],
        target: 0,
        scale_y_mode: ScaleYMode::Volume,
        mix: 0.8,
        softness: 0.9,
        compress: true,
        stretch: true,
        bend_direction: -1,
    }];
    data.transform_constraints = vec![TransformConstraintData {
        name: "transform".to_string(),
        order: 1,
        skin_required: false,
        bones: vec![0],
        source: 0,
        local_source: false,
        local_target: false,
        additive: false,
        clamp: false,
        offsets: [0.0; 6],
        properties: Vec::new(),
        mix_rotate: 0.11,
        mix_x: 0.12,
        mix_y: 0.13,
        mix_scale_x: 0.14,
        mix_scale_y: 0.15,
        mix_shear_y: 0.16,
    }];
    data.path_constraints = vec![PathConstraintData {
        name: "path".to_string(),
        order: 2,
        bones: vec![0],
        target: 0,
        position_mode: PositionMode::Fixed,
        spacing_mode: SpacingMode::Length,
        rotate_mode: RotateMode::Tangent,
        offset_rotation: 0.0,
        position: 1.1,
        spacing: 1.2,
        mix_rotate: 1.3,
        mix_x: 1.4,
        mix_y: 1.5,
        skin_required: false,
    }];
    data.physics_constraints = vec![physics];
    data.slider_constraints = vec![SliderConstraintData {
        name: "slider".to_string(),
        order: 4,
        skin_required: false,
        setup_time: 2.1,
        setup_mix: 2.2,
        additive: false,
        looped: false,
        bone: Some(0),
        property: None,
        property_offset: 0.0,
        offset: 0.0,
        max: 0.0,
        scale: 1.0,
        local: false,
        animation: None,
        animation_name: None,
    }];
    finish_data(data)
}

fn clipping_bounds_skeleton_data() -> Arc<SkeletonData> {
    let id = SkeletonDataId::next();
    let mut default_skin = SkinData::for_skeleton("default", id);
    default_skin.set_attachment(
        0,
        "clip",
        AttachmentData::Clipping(ClippingAttachmentData {
            attachment_id: 1,
            timeline_attachment_id: 1,
            vertex_id: 1,
            name: "clip".to_string(),
            color: ClippingAttachmentData::DEFAULT_COLOR,
            timeline_slots: Vec::new(),
            vertices: MeshVertices::Unweighted(vec![
                [-1.0, -1.0],
                [1.0, -1.0],
                [1.0, 1.0],
                [-1.0, 1.0],
            ]),
            end_slot: Some(1),
            convex: false,
            inverse: false,
        }),
    );
    default_skin.set_attachment(
        1,
        "region0",
        AttachmentData::Region(RegionAttachmentData {
            attachment_id: 2,
            timeline_attachment_id: 2,
            name: "region0".to_string(),
            path: "region0".to_string(),
            sequence: SequenceDef::default_single(2),
            color: [1.0, 1.0, 1.0, 1.0],
            timeline_slots: Vec::new(),
            x: 0.0,
            y: 0.0,
            rotation: 0.0,
            scale_x: 1.0,
            scale_y: 1.0,
            width: 4.0,
            height: 4.0,
        }),
    );
    default_skin.set_attachment(
        2,
        "region1",
        AttachmentData::Region(RegionAttachmentData {
            attachment_id: 3,
            timeline_attachment_id: 3,
            name: "region1".to_string(),
            path: "region1".to_string(),
            sequence: SequenceDef::default_single(3),
            color: [1.0, 1.0, 1.0, 1.0],
            timeline_slots: Vec::new(),
            x: 4.0,
            y: 0.0,
            rotation: 0.0,
            scale_x: 1.0,
            scale_y: 1.0,
            width: 2.0,
            height: 2.0,
        }),
    );

    let mut data = SkeletonData::new_with_id(id);
    data.bones = vec![BoneData {
        index: 0,
        name: "root".to_string(),
        parent: None,
        length: 0.0,
        skin_required: false,
        ..Default::default()
    }];
    data.slots = vec![
        SlotData {
            index: 0,
            name: "clip".to_string(),
            bone: 0,
            attachment: Some(Arc::from("clip")),
            ..Default::default()
        },
        SlotData {
            index: 1,
            name: "region0".to_string(),
            bone: 0,
            attachment: Some(Arc::from("region0")),
            ..Default::default()
        },
        SlotData {
            index: 2,
            name: "region1".to_string(),
            bone: 0,
            attachment: Some(Arc::from("region1")),
            ..Default::default()
        },
    ];
    data.skins = vec![default_skin];
    data.default_skin = Some(0);
    finish_data(data)
}

#[test]
fn skeleton_world_controls_follow_cpp_direct_assignment() {
    let mut skeleton = Skeleton::new(empty_skeleton_data());

    assert_eq!((skeleton.wind_x(), skeleton.wind_y()), (1.0, 0.0));
    assert_eq!(skeleton.wind_x(), 1.0);
    assert_eq!(skeleton.wind_y(), 0.0);
    assert_eq!((skeleton.gravity_x(), skeleton.gravity_y()), (0.0, 1.0));
    assert_eq!(skeleton.gravity_x(), 0.0);
    assert_eq!(skeleton.gravity_y(), 1.0);
    assert_eq!(skeleton.time(), 0.0);

    skeleton.set_wind_x(2.0);
    skeleton.set_wind_y(3.0);
    skeleton.set_gravity_x(4.0);
    skeleton.set_gravity_y(5.0);
    skeleton.set_time(1.5);

    assert_eq!((skeleton.wind_x(), skeleton.wind_y()), (2.0, 3.0));
    assert_eq!(skeleton.wind_x(), 2.0);
    assert_eq!(skeleton.wind_y(), 3.0);
    assert_eq!((skeleton.gravity_x(), skeleton.gravity_y()), (4.0, 5.0));
    assert_eq!(skeleton.gravity_x(), 4.0);
    assert_eq!(skeleton.gravity_y(), 5.0);
    assert_eq!(skeleton.time(), 1.5);

    skeleton.set_wind_x(-2.0);
    skeleton.set_wind_y(6.0);
    skeleton.set_gravity_x(7.0);
    skeleton.set_gravity_y(-5.0);
    skeleton.set_time(0.5);
    skeleton.update(-1.0);

    assert_eq!((skeleton.wind_x(), skeleton.wind_y()), (-2.0, 6.0));
    assert_eq!((skeleton.gravity_x(), skeleton.gravity_y()), (7.0, -5.0));
    assert_eq!(skeleton.time(), -0.5);

    skeleton.update(0.25);
    assert_eq!(skeleton.time(), -0.25);
}

#[test]
fn skeleton_setup_pose_methods_match_cpp_split() {
    let mut skeleton = Skeleton::new(setup_pose_split_skeleton_data());

    skeleton.bones_mut()[0].set_position(10.0, 20.0);
    skeleton.bones_mut()[0].set_rotation(30.0);
    skeleton
        .find_constraint_mut::<IkConstraint>("ik")
        .unwrap()
        .set_mix(0.25);
    skeleton
        .find_constraint_mut::<IkConstraint>("ik")
        .unwrap()
        .set_bend_direction(1);
    skeleton
        .find_constraint_mut::<TransformConstraint>("transform")
        .unwrap()
        .set_mix_x(0.35);
    skeleton
        .find_constraint_mut::<PathConstraint>("path")
        .unwrap()
        .set_position(0.45);
    skeleton.physics_constraints_mut()[0].set_gravity(0.55);
    skeleton
        .find_constraint_mut::<SliderConstraint>("slider")
        .unwrap()
        .set_time(0.65);
    *skeleton.slots_mut()[0].color_mut() = [0.9, 0.8, 0.7, 0.6];
    {
        let slot = &mut skeleton.slots_mut()[0];
        slot.pose_mut().attachment_name = Some(Arc::from("manual"));
        slot.pose_mut().attachment = None;
        slot.set_sequence_index(7);
        slot.deform_mut().extend_from_slice(&[1.0, 2.0]);
    }
    skeleton.draw_order_pose_mut().swap(0, 1);

    skeleton.setup_pose_bones();

    assert_eq!(
        (skeleton.bones()[0].x(), skeleton.bones()[0].y()),
        (1.0, 2.0)
    );
    assert_eq!(skeleton.bones()[0].rotation(), 3.0);
    assert_eq!(
        (
            skeleton.bones()[0].applied().x,
            skeleton.bones()[0].applied().y
        ),
        (1.0, 2.0)
    );
    assert_eq!(
        skeleton
            .find_constraint::<IkConstraint>("ik")
            .unwrap()
            .mix(),
        0.8
    );
    assert_eq!(
        skeleton
            .find_constraint::<IkConstraint>("ik")
            .unwrap()
            .bend_direction(),
        -1
    );
    assert_eq!(
        skeleton
            .find_constraint::<TransformConstraint>("transform")
            .unwrap()
            .mix_x(),
        0.12
    );
    assert_eq!(
        skeleton
            .find_constraint::<PathConstraint>("path")
            .unwrap()
            .position(),
        1.1
    );
    assert_eq!(skeleton.physics_constraints()[0].gravity(), 0.6);
    assert_eq!(
        skeleton
            .find_constraint::<SliderConstraint>("slider")
            .unwrap()
            .time(),
        2.1
    );
    assert_eq!(skeleton.slots()[0].color(), [0.9, 0.8, 0.7, 0.6]);
    assert_eq!(skeleton.slots()[0].attachment_name(), Some("manual"));
    assert_eq!(skeleton.slots()[0].sequence_index(), 7);
    assert_eq!(skeleton.draw_order_pose(), &[1, 0]);

    skeleton.bones_mut()[0].set_position(40.0, 50.0);
    skeleton
        .find_constraint_mut::<IkConstraint>("ik")
        .unwrap()
        .set_mix(0.33);

    skeleton.setup_pose_slots();

    assert_eq!(
        (skeleton.bones()[0].x(), skeleton.bones()[0].y()),
        (40.0, 50.0)
    );
    assert_eq!(
        skeleton
            .find_constraint::<IkConstraint>("ik")
            .unwrap()
            .mix(),
        0.33
    );
    assert_eq!(skeleton.slots()[0].color(), [0.1, 0.2, 0.3, 0.4]);
    assert!(skeleton.slots()[0].has_dark_color());
    assert_eq!(skeleton.slots()[0].dark_color(), [0.5, 0.6, 0.7]);
    assert_eq!(skeleton.data().slots[0].blend, BlendMode::Additive);
    assert_eq!(skeleton.slots()[0].attachment_name(), None);
    assert_eq!(skeleton.slots()[0].sequence_index(), -1);
    assert!(skeleton.slots()[0].deform().is_empty());
    assert_eq!(skeleton.draw_order(), &[0, 1]);

    skeleton.bones_mut()[0].set_position(70.0, 80.0);
    skeleton
        .find_constraint_mut::<IkConstraint>("ik")
        .unwrap()
        .set_mix(0.44);
    *skeleton.slots_mut()[0].color_mut() = [0.2, 0.3, 0.4, 0.5];
    skeleton.draw_order_pose_mut().swap(0, 1);

    skeleton.setup_pose();

    assert_eq!(
        (skeleton.bones()[0].x(), skeleton.bones()[0].y()),
        (1.0, 2.0)
    );
    assert_eq!(
        skeleton
            .find_constraint::<IkConstraint>("ik")
            .unwrap()
            .mix(),
        0.8
    );
    assert_eq!(skeleton.slots()[0].color(), [0.1, 0.2, 0.3, 0.4]);
    assert_eq!(skeleton.slots()[0].sequence_index(), 0);
    assert_eq!(skeleton.draw_order(), &[0, 1]);
    assert_eq!(skeleton.bones()[0].data(&skeleton).name(), "root");
    assert_eq!(skeleton.slots()[0].data(&skeleton).name(), "slot0");
}

#[test]
fn slider_draw_order_uses_applied_buffer_without_mutating_pose() {
    let mut skeleton = Skeleton::new(slider_draw_order_skeleton_data());

    assert_eq!(skeleton.draw_order_pose(), &[0, 1]);
    assert_eq!(skeleton.draw_order(), &[0, 1]);

    skeleton.update_world_transform(crate::Physics::None);

    assert_eq!(skeleton.draw_order_pose(), &[0, 1]);
    assert_eq!(skeleton.draw_order(), &[1, 0]);

    skeleton
        .find_constraint_mut::<SliderConstraint>("slider")
        .unwrap()
        .set_mix(0.0);
    skeleton.update_world_transform(crate::Physics::None);

    assert_eq!(skeleton.draw_order_pose(), &[0, 1]);
    assert_eq!(skeleton.draw_order(), &[0, 1]);
}

#[test]
fn slider_slot_pose_uses_applied_buffer_without_mutating_pose() {
    let mut skeleton = Skeleton::new(slider_slot_pose_skeleton_data());

    assert_eq!(skeleton.slots()[0].attachment_name(), Some("base"));
    assert_eq!(skeleton.slots()[0].applied_attachment_name(), Some("base"));
    assert_eq!(skeleton.slots()[0].color(), [0.1, 0.2, 0.3, 0.4]);
    assert_eq!(skeleton.slots()[0].applied_color(), [0.1, 0.2, 0.3, 0.4]);

    skeleton.update_world_transform(crate::Physics::None);

    assert_eq!(skeleton.slots()[0].attachment_name(), Some("base"));
    assert_eq!(skeleton.slots()[0].applied_attachment_name(), Some("alt"));
    assert_eq!(skeleton.slots()[0].color(), [0.1, 0.2, 0.3, 0.4]);
    assert_eq!(skeleton.slots()[0].applied_color(), [0.2, 0.3, 0.4, 0.5]);
    assert_eq!(
        skeleton.slots()[0]
            .applied_attachment()
            .map(AttachmentData::name),
        Some("alt")
    );

    skeleton
        .find_constraint_mut::<SliderConstraint>("slider")
        .unwrap()
        .set_mix(0.0);
    skeleton.update_world_transform(crate::Physics::None);

    assert_eq!(skeleton.slots()[0].attachment_name(), Some("base"));
    assert_eq!(skeleton.slots()[0].applied_attachment_name(), Some("base"));
    assert_eq!(skeleton.slots()[0].applied_color(), [0.1, 0.2, 0.3, 0.4]);
}

#[test]
fn skeleton_accessors_expose_runtime_controls_without_public_vec_fields() {
    let mut skeleton = Skeleton::new(empty_skeleton_data());

    assert_eq!(skeleton.data().bones.len(), 0);
    assert_eq!(skeleton.bones().len(), 0);
    assert_eq!(skeleton.bones_mut().len(), 0);
    assert_eq!(skeleton.slots().len(), 0);
    assert_eq!(skeleton.slots_mut().len(), 0);
    assert!(skeleton.draw_order().is_empty());
    assert!(skeleton.draw_order_pose_mut().is_empty());
    assert!(skeleton.skin().is_none());
    assert_eq!(skeleton.constraints().len(), 0);
    assert_eq!(skeleton.constraints_mut().len(), 0);
    assert_eq!(skeleton.physics_constraints().len(), 0);
    assert_eq!(skeleton.physics_constraints_mut().len(), 0);
    assert!(skeleton.update_cache_items().is_empty());

    assert_eq!(skeleton.color(), [1.0, 1.0, 1.0, 1.0]);
    skeleton.set_color([0.25, 0.5, 0.75, 0.875]);
    assert_eq!(skeleton.color(), [0.25, 0.5, 0.75, 0.875]);
    *skeleton.color_mut() = [0.6, 0.4, 0.2, 0.1];
    assert_eq!(skeleton.color(), [0.6, 0.4, 0.2, 0.1]);

    assert_eq!((skeleton.x(), skeleton.y()), (0.0, 0.0));
    skeleton.set_position(10.0, -2.0);
    assert_eq!(skeleton.position(), (10.0, -2.0));
    assert_eq!((skeleton.x(), skeleton.y()), (10.0, -2.0));
    assert_eq!(skeleton.x(), 10.0);
    assert_eq!(skeleton.y(), -2.0);

    skeleton.set_x(3.0);
    skeleton.set_y(4.0);
    assert_eq!(skeleton.position(), (3.0, 4.0));
    assert_eq!((skeleton.x(), skeleton.y()), (3.0, 4.0));

    assert_eq!((skeleton.scale_x(), skeleton.scale_y()), (1.0, 1.0));
    skeleton.set_scale(2.0, -3.0);
    assert_eq!((skeleton.scale_x(), skeleton.scale_y()), (2.0, -3.0));
    assert_eq!(skeleton.scale_x(), 2.0);
    assert_eq!(skeleton.scale_y(), -3.0);

    skeleton.set_scale_x(5.0);
    skeleton.set_scale_y(6.0);
    assert_eq!((skeleton.scale_x(), skeleton.scale_y()), (5.0, 6.0));
}

#[test]
fn skeleton_update_cache_items_expose_read_only_solver_order() {
    let skeleton = Skeleton::new(constraint_lookup_skeleton_data());

    assert_eq!(
        skeleton.update_cache_items(),
        &[
            UpdateCacheItem::Bone(0),
            UpdateCacheItem::Ik(0),
            UpdateCacheItem::Bone(0),
            UpdateCacheItem::Transform(0),
            UpdateCacheItem::Path(0),
            UpdateCacheItem::Physics(0),
            UpdateCacheItem::Slider(0),
        ]
    );
}

#[test]
fn skeleton_finders_match_setup_order() {
    let mut skeleton = Skeleton::new(named_attachment_skeleton_data());

    assert_eq!(skeleton.root_bone().unwrap().data_index, 0);
    assert_eq!(skeleton.bones_mut().first_mut().unwrap().data_index, 0);
    assert_eq!(skeleton.find_bone("root").unwrap().data_index, 0);
    assert_eq!(skeleton.find_bone("child").unwrap().data_index, 1);
    assert!(skeleton.find_bone("").is_none());
    assert!(skeleton.find_slot("").is_none());
    assert_eq!(skeleton.find_bone("child").unwrap().parent, Some(0));

    skeleton.bones_mut().first_mut().unwrap().set_y(3.0);
    assert_eq!(skeleton.bones()[0].y(), 3.0);

    skeleton.bones_mut()[1].set_x(7.0);
    assert_eq!(skeleton.bones()[1].x(), 7.0);

    assert_eq!(skeleton.find_slot("slot1").unwrap().data_index, 1);
    assert_eq!(skeleton.find_slot("slot0").unwrap().bone, 0);
    *skeleton.slots_mut()[1].color_mut() = [0.2, 0.3, 0.4, 0.5];
    assert_eq!(skeleton.slots()[1].color(), [0.2, 0.3, 0.4, 0.5]);
}

#[test]
fn skeleton_constraint_finders_match_data_names() {
    let mut skeleton = Skeleton::new(constraint_lookup_skeleton_data());

    assert_eq!(
        skeleton
            .find_constraint::<IkConstraint>("ik")
            .unwrap()
            .data_index,
        0
    );
    skeleton
        .find_constraint_mut::<IkConstraint>("ik")
        .unwrap()
        .set_mix(0.25);
    assert_eq!(
        skeleton
            .find_constraint::<IkConstraint>("ik")
            .unwrap()
            .mix(),
        0.25
    );

    assert_eq!(
        skeleton
            .find_constraint::<TransformConstraint>("transform")
            .unwrap()
            .data_index,
        0
    );
    skeleton
        .find_constraint_mut::<TransformConstraint>("transform")
        .unwrap()
        .set_mix_x(0.5);
    assert_eq!(
        skeleton
            .find_constraint::<TransformConstraint>("transform")
            .unwrap()
            .mix_x(),
        0.5
    );

    assert_eq!(
        skeleton
            .find_constraint::<PathConstraint>("path")
            .unwrap()
            .data_index,
        0
    );
    skeleton
        .find_constraint_mut::<PathConstraint>("path")
        .unwrap()
        .set_position(2.0);
    assert_eq!(
        skeleton
            .find_constraint::<PathConstraint>("path")
            .unwrap()
            .position(),
        2.0
    );

    assert_eq!(
        skeleton
            .find_constraint::<PhysicsConstraint>("physics")
            .unwrap()
            .data_index,
        0
    );
    skeleton.physics_constraints_mut()[0].set_mix(0.75);
    assert_eq!(skeleton.physics_constraints()[0].mix(), 0.75);

    assert_eq!(
        skeleton
            .find_constraint::<SliderConstraint>("slider")
            .unwrap()
            .data_index,
        0
    );
    skeleton
        .find_constraint_mut::<SliderConstraint>("slider")
        .unwrap()
        .set_time(3.0);
    assert_eq!(
        skeleton
            .find_constraint::<SliderConstraint>("slider")
            .unwrap()
            .time(),
        3.0
    );

    assert!(skeleton.find_constraint::<IkConstraint>("").is_none());
    assert!(
        skeleton
            .find_constraint::<TransformConstraint>("missing")
            .is_none()
    );
    assert!(skeleton.find_constraint::<PathConstraint>("").is_none());
    assert!(
        skeleton
            .find_constraint::<PhysicsConstraint>("missing")
            .is_none()
    );
    assert!(skeleton.find_constraint::<SliderConstraint>("").is_none());
}

#[test]
fn skeleton_constraints_expose_ordered_typed_constraint_refs() {
    let skeleton = Skeleton::new(constraint_lookup_skeleton_data());
    let constraints = skeleton.constraints();

    assert_eq!(constraints.len(), 5);
    assert!(constraints.iter().all(ConstraintRef::is_active));
    match constraints.as_slice() {
        [
            ConstraintRef::Ik(ik),
            ConstraintRef::Transform(transform),
            ConstraintRef::Path(path),
            ConstraintRef::Physics(physics),
            ConstraintRef::Slider(slider),
        ] => {
            assert_eq!(ik.data_index, 0);
            assert_eq!(transform.data_index, 0);
            assert_eq!(path.data_index, 0);
            assert_eq!(physics.data_index, 0);
            assert_eq!(slider.data_index, 0);
        }
        other => panic!("unexpected constraint order: {other:?}"),
    }
}

#[test]
fn skeleton_constraints_mut_expose_ordered_typed_constraint_refs() {
    let mut skeleton = Skeleton::new(constraint_lookup_skeleton_data());
    let mut constraints = skeleton.constraints_mut();

    assert_eq!(constraints.len(), 5);
    assert!(constraints.iter().all(ConstraintRefMut::is_active));
    let names = constraints
        .iter()
        .map(|constraint| constraint.data().name().to_string())
        .collect::<Vec<_>>();
    assert_eq!(names, ["ik", "transform", "path", "physics", "slider"]);

    match constraints.as_mut_slice() {
        [
            ConstraintRefMut::Ik(ik, ik_data),
            ConstraintRefMut::Transform(transform, transform_data),
            ConstraintRefMut::Path(path, path_data),
            ConstraintRefMut::Physics(physics, physics_data),
            ConstraintRefMut::Slider(slider, slider_data),
        ] => {
            assert_eq!(ik_data.name(), "ik");
            assert_eq!(transform_data.name(), "transform");
            assert_eq!(path_data.name(), "path");
            assert_eq!(physics_data.name(), "physics");
            assert_eq!(slider_data.name(), "slider");

            ik.set_mix(0.25);
            transform.set_mix_x(0.5);
            path.set_position(2.0);
            physics.set_mix(0.75);
            slider.set_time(3.0);
        }
        other => panic!("unexpected mutable constraint order: {other:?}"),
    }
    drop(constraints);

    assert_eq!(
        skeleton
            .find_constraint::<IkConstraint>("ik")
            .unwrap()
            .mix(),
        0.25
    );
    assert_eq!(
        skeleton
            .find_constraint::<TransformConstraint>("transform")
            .unwrap()
            .mix_x(),
        0.5
    );
    assert_eq!(
        skeleton
            .find_constraint::<PathConstraint>("path")
            .unwrap()
            .position(),
        2.0
    );
    assert_eq!(skeleton.physics_constraints()[0].mix(), 0.75);
    assert_eq!(
        skeleton
            .find_constraint::<SliderConstraint>("slider")
            .unwrap()
            .time(),
        3.0
    );
}

#[test]
fn slider_invalid_bone_index_does_not_activate_constraint() {
    let mut data = SkeletonData::new_with_id(SkeletonDataId::next());
    data.bones = vec![BoneData {
        index: 0,
        name: "root".to_string(),
        parent: None,
        length: 0.0,
        skin_required: false,
        ..Default::default()
    }];
    data.slider_constraints = vec![SliderConstraintData {
        name: "slider".to_string(),
        order: 0,
        skin_required: false,
        setup_time: 0.0,
        setup_mix: 1.0,
        additive: false,
        looped: false,
        bone: Some(99),
        property: None,
        property_offset: 0.0,
        offset: 0.0,
        max: 0.0,
        scale: 1.0,
        local: false,
        animation: None,
        animation_name: None,
    }];
    let data = finish_data(data);

    let skeleton = Skeleton::new(data);
    assert!(
        !skeleton
            .find_constraint::<SliderConstraint>("slider")
            .unwrap()
            .is_active()
    );
}

#[test]
fn skeleton_attachment_lookup_prefers_current_skin_then_default_skin() {
    let mut skeleton = Skeleton::new(named_attachment_skeleton_data());

    assert_eq!(
        skeleton.attachment(0, "shared").unwrap().name(),
        "default-shared"
    );
    assert_eq!(
        skeleton.attachment(1, "fallback").unwrap().name(),
        "default-fallback"
    );
    assert_eq!(
        skeleton
            .attachment_by_slot_name("slot0", "shared")
            .unwrap()
            .name(),
        "default-shared"
    );
    assert!(skeleton.attachment(0, "").is_none());

    assert!(skeleton.set_skin("missing").is_err());
    assert!(skeleton.skin().is_none());
    assert_eq!(
        skeleton.attachment(0, "shared").unwrap().name(),
        "default-shared"
    );

    skeleton.set_skin("custom").unwrap();
    assert_eq!(skeleton.skin().map(SkinData::name), Some("custom"));
    assert_eq!(
        skeleton.attachment(0, "shared").unwrap().name(),
        "custom-shared"
    );
    assert_eq!(
        skeleton
            .attachment_by_slot_name("slot0", "shared")
            .unwrap()
            .name(),
        "custom-shared"
    );
    assert_eq!(
        skeleton.attachment(1, "fallback").unwrap().name(),
        "default-fallback"
    );

    let custom_skin = Arc::new(skeleton.data().find_skin("custom").unwrap().clone());
    skeleton.clear_skin();
    skeleton.set_custom_skin(custom_skin).unwrap();
    assert_eq!(skeleton.skin().map(SkinData::name), Some("custom"));
    assert_eq!(
        skeleton.attachment(0, "shared").unwrap().name(),
        "custom-shared"
    );

    skeleton.set_skin("custom").unwrap();
    let before = (
        skeleton.slots()[0].attachment_name().map(str::to_string),
        skeleton.slots()[0]
            .attachment()
            .map(|a| a.name().to_string()),
        skeleton.slots()[0].sequence_index(),
    );
    skeleton.set_skin("custom").unwrap();
    assert_eq!(
        (
            skeleton.slots()[0].attachment_name().map(str::to_string),
            skeleton.slots()[0]
                .attachment()
                .map(|a| a.name().to_string()),
            skeleton.slots()[0].sequence_index(),
        ),
        before
    );
}

#[test]
fn skeleton_set_attachment_updates_source_skin_and_pose_state() {
    let mut skeleton = Skeleton::new(named_attachment_skeleton_data());

    skeleton.set_skin("custom").unwrap();
    assert_eq!(
        skeleton.slots()[0].attachment().map(AttachmentData::name),
        Some("custom-shared")
    );

    {
        let slot = &mut skeleton.slots_mut()[0];
        slot.deform_mut().extend_from_slice(&[1.0, 2.0]);
        slot.set_sequence_index(7);
    }

    skeleton.clear_skin();
    skeleton.set_attachment("slot0", Some("shared")).unwrap();
    assert_eq!(skeleton.slots()[0].attachment_name(), Some("shared"));
    assert_eq!(
        skeleton.slots()[0].attachment().map(AttachmentData::name),
        Some("default-shared")
    );
    assert_eq!(skeleton.slots()[0].sequence_index(), -1);
    assert!(skeleton.slots()[0].deform().is_empty());

    {
        let slot = &mut skeleton.slots_mut()[0];
        slot.deform_mut().extend_from_slice(&[3.0]);
        slot.set_sequence_index(9);
    }

    skeleton.set_attachment("slot0", Some("shared")).unwrap();
    assert_eq!(
        skeleton.slots()[0].attachment().map(AttachmentData::name),
        Some("default-shared")
    );
    assert_eq!(skeleton.slots()[0].sequence_index(), 9);
    assert_eq!(skeleton.slots()[0].deform(), &[3.0]);

    skeleton.set_attachment("slot0", None).unwrap();
    assert_eq!(skeleton.slots()[0].attachment_name(), None);
    assert!(skeleton.slots()[0].attachment().is_none());
    assert!(skeleton.slots()[0].deform().is_empty());
    assert_eq!(skeleton.slots()[0].sequence_index(), -1);
    assert!(skeleton.set_attachment("missing", Some("shared")).is_err());
    assert!(skeleton.set_attachment("", Some("shared")).is_err());
    assert_eq!(skeleton.slots()[0].attachment_name(), None);
}

#[test]
fn skeleton_default_skin_uses_explicit_index_not_magic_name() {
    let mut fallback_skin = SkinData::new("fallback");
    fallback_skin.set_attachment(
        0,
        "shared",
        region_attachment(1, "fallback-shared", [0.8, 0.2, 0.1, 1.0]),
    );

    let mut data = SkeletonData::new_with_id(SkeletonDataId::next());
    data.bones.push(BoneData {
        index: 0,
        name: "root".to_string(),
        parent: None,
        length: 0.0,
        skin_required: false,
        ..Default::default()
    });
    data.slots.push(SlotData {
        index: 0,
        name: "slot0".to_string(),
        bone: 0,
        attachment: Some(Arc::from("shared")),
        ..Default::default()
    });
    data.skins.push(fallback_skin);
    data.rebuild_indices();

    assert!(data.default_skin().is_none());
    let fallback = data.find_skin("fallback").cloned();
    data.set_default_skin(fallback.as_ref());
    assert_eq!(data.default_skin().map(SkinData::name), Some("fallback"));

    let mut skeleton = Skeleton::new(finish_data(data));
    assert_eq!(
        skeleton.attachment(0, "shared").map(AttachmentData::name),
        Some("fallback-shared")
    );

    skeleton.setup_pose_slots();
    assert_eq!(
        skeleton.slots()[0].attachment().map(AttachmentData::name),
        Some("fallback-shared")
    );
}

#[test]
fn skeleton_set_attachment_preserves_deform_for_matching_timeline_attachment() {
    let mut skeleton = Skeleton::new(linked_mesh_attachment_skeleton_data());

    {
        let slot = &mut skeleton.slots_mut()[0];
        slot.deform_mut().extend_from_slice(&[1.0, 2.0, 3.0, 4.0]);
        slot.set_sequence_index(7);
    }

    skeleton.set_attachment("slot0", Some("child")).unwrap();
    assert_eq!(skeleton.slots()[0].attachment_name(), Some("child"));
    assert_eq!(skeleton.slots()[0].sequence_index(), -1);
    assert_eq!(skeleton.slots()[0].deform(), &[1.0, 2.0, 3.0, 4.0]);

    skeleton.slots_mut()[0].set_sequence_index(9);
    skeleton.set_attachment("slot0", Some("other")).unwrap();
    assert_eq!(skeleton.slots()[0].attachment_name(), Some("other"));
    assert_eq!(skeleton.slots()[0].sequence_index(), -1);
    assert!(skeleton.slots()[0].deform().is_empty());
}

#[test]
fn skeleton_set_skin_preserves_deform_for_matching_timeline_attachment() {
    let mut skeleton = Skeleton::new(skin_switch_linked_mesh_skeleton_data());

    skeleton.set_skin("old").unwrap();
    assert_eq!(skeleton.slots()[0].attachment_name(), Some("mesh"));
    assert_eq!(
        skeleton.slots()[0].attachment().map(AttachmentData::name),
        Some("old-mesh")
    );

    {
        let slot = &mut skeleton.slots_mut()[0];
        slot.deform_mut().extend_from_slice(&[5.0, 6.0]);
        slot.set_sequence_index(4);
    }

    skeleton.set_skin("new").unwrap();
    assert_eq!(skeleton.skin().map(SkinData::name), Some("new"));
    assert_eq!(
        skeleton.slots()[0].attachment().map(AttachmentData::name),
        Some("new-mesh")
    );
    assert_eq!(skeleton.slots()[0].sequence_index(), -1);
    assert_eq!(skeleton.slots()[0].deform(), &[5.0, 6.0]);
}

#[test]
fn skeleton_set_skin_from_default_preserves_deform_for_matching_timeline_attachment() {
    let mut skeleton = Skeleton::new(skin_switch_linked_mesh_skeleton_data());

    assert!(skeleton.skin().is_none());
    assert_eq!(skeleton.slots()[0].attachment_name(), Some("mesh"));
    assert_eq!(
        skeleton.slots()[0].attachment().map(AttachmentData::name),
        Some("default-mesh")
    );

    {
        let slot = &mut skeleton.slots_mut()[0];
        slot.deform_mut().extend_from_slice(&[7.0, 8.0]);
        slot.set_sequence_index(6);
    }

    skeleton.set_skin("new").unwrap();
    assert_eq!(skeleton.skin().map(SkinData::name), Some("new"));
    assert_eq!(
        skeleton.slots()[0].attachment().map(AttachmentData::name),
        Some("new-mesh")
    );
    assert_eq!(skeleton.slots()[0].sequence_index(), -1);
    assert_eq!(skeleton.slots()[0].deform(), &[7.0, 8.0]);
}

#[test]
fn skeleton_bounds_cover_region_and_mesh_attachments() {
    let id = SkeletonDataId::next();
    let mut default_skin = SkinData::for_skeleton("default", id);
    default_skin.set_attachment(
        0,
        "region",
        AttachmentData::Region(RegionAttachmentData {
            attachment_id: 1,
            timeline_attachment_id: 1,
            name: "region".to_string(),
            path: "region".to_string(),
            sequence: SequenceDef::default_single(1),
            color: [1.0, 1.0, 1.0, 1.0],
            timeline_slots: Vec::new(),
            x: 0.0,
            y: 0.0,
            rotation: 0.0,
            scale_x: 1.0,
            scale_y: 1.0,
            width: 2.0,
            height: 2.0,
        }),
    );
    default_skin.set_attachment(
        1,
        "mesh",
        AttachmentData::Mesh(MeshAttachmentData {
            attachment_id: 2,
            timeline_attachment_id: 2,
            vertex_id: 1,
            name: "mesh".to_string(),
            path: "mesh".to_string(),
            timeline_slots: vec![1],
            sequence: SequenceDef::default_single(2),
            color: [1.0, 1.0, 1.0, 1.0],
            geometry: Arc::new(MeshGeometry {
                vertices: MeshVertices::Unweighted(vec![
                    [3.0, 4.0],
                    [5.0, 4.0],
                    [5.0, 6.0],
                    [3.0, 6.0],
                ]),
                uvs: vec![[0.0, 0.0]; 4],
                triangles: vec![0, 1, 2, 2, 3, 0],
                hull_length: 0,
                edges: Vec::new(),
            }),
            width: 0.0,
            height: 0.0,
        }),
    );

    let mut data = SkeletonData::new_with_id(id);
    data.bones = vec![BoneData {
        index: 0,
        name: "root".to_string(),
        parent: None,
        length: 0.0,
        skin_required: false,
        ..Default::default()
    }];
    data.slots = vec![
        SlotData {
            index: 0,
            name: "region-slot".to_string(),
            bone: 0,
            attachment: Some(Arc::from("region")),
            ..Default::default()
        },
        SlotData {
            index: 1,
            name: "mesh-slot".to_string(),
            bone: 0,
            attachment: Some(Arc::from("mesh")),
            ..Default::default()
        },
    ];
    data.skins = vec![default_skin];
    data.default_skin = Some(0);
    let data = finish_data(data);

    let mut skeleton = Skeleton::new(data);
    skeleton.update_world_transform(crate::Physics::None);
    assert_eq!(skeleton.estimate_bounds(), Some((-1.0, -1.0, 6.0, 7.0)));
}

#[test]
fn skeleton_bounds_with_clipping_respects_clip_polygons_and_end_slots() {
    let mut skeleton = Skeleton::new(clipping_bounds_skeleton_data());
    skeleton.setup_pose();
    skeleton.update_world_transform(crate::Physics::None);

    assert_eq!(skeleton.estimate_bounds(), Some((-2.0, -2.0, 7.0, 4.0)));
    let mut clipper = SkeletonClipper::new();
    assert_eq!(
        skeleton.render_bounds(None, &mut clipper),
        Some((-1.0, -1.0, 6.0, 2.0))
    );
}

#[test]
fn bone_accessors_expose_local_applied_and_world_pose() {
    let mut data = SkeletonData::new_with_id(SkeletonDataId::next());
    data.bones = vec![BoneData {
        index: 0,
        name: "root".to_string(),
        parent: None,
        length: 0.0,
        skin_required: false,
        ..Default::default()
    }];
    let data = finish_data(data);

    let mut skeleton = Skeleton::new(data);
    let bone = &mut skeleton.bones_mut()[0];

    assert!(bone.is_active());
    bone.set_active(false);
    assert!(!bone.is_active());

    bone.set_inherit(Inherit::OnlyTranslation);
    bone.set_position(1.0, 2.0);
    bone.set_rotation(3.0);
    bone.set_scale(4.0);
    bone.set_shear_x(6.0);
    bone.set_shear_y(7.0);
    assert_eq!(bone.inherit(), Inherit::OnlyTranslation);
    assert_eq!((bone.x(), bone.y()), (1.0, 2.0));
    assert_eq!(bone.rotation(), 3.0);
    assert_eq!((bone.scale_x(), bone.scale_y()), (4.0, 4.0));
    bone.set_scale_xy(4.0, 5.0);
    assert_eq!((bone.scale_x(), bone.scale_y()), (4.0, 5.0));
    assert_eq!(bone.shear_x(), 6.0);
    assert_eq!(bone.shear_y(), 7.0);

    {
        let applied = bone.applied_mut();
        applied.x = 8.0;
        applied.y = 9.0;
        applied.rotation = 10.0;
        applied.scale_x = 11.0;
        applied.scale_y = 12.0;
        applied.shear_x = 13.0;
        applied.shear_y = 14.0;
    }
    assert_eq!((bone.applied().x, bone.applied().y), (8.0, 9.0));
    assert_eq!(bone.applied().rotation, 10.0);
    assert_eq!(
        (bone.applied().scale_x, bone.applied().scale_y),
        (11.0, 12.0)
    );
    assert_eq!(
        (bone.applied().shear_x, bone.applied().shear_y),
        (13.0, 14.0)
    );

    bone.set_a(3.0);
    bone.set_b(0.0);
    bone.set_c(4.0);
    bone.set_d(2.0);
    bone.set_world_x(15.0);
    bone.set_world_y(16.0);
    assert_eq!(bone.a(), 3.0);
    assert_eq!(bone.b(), 0.0);
    assert_eq!(bone.c(), 4.0);
    assert_eq!(bone.d(), 2.0);
    assert_eq!((bone.world_x(), bone.world_y()), (15.0, 16.0));
    assert_approx(bone.world_scale_x(), 5.0);
    assert_approx(bone.world_scale_y(), 2.0);
    assert_approx_angle(bone.world_rotation_x(), 4.0f32.atan2(3.0).to_degrees());
    assert_approx(bone.world_rotation_y(), 90.0);
    assert_eq!(skeleton.bones()[0].data(&skeleton).name(), "root");
}

#[test]
fn skeleton_y_down_switch_is_per_instance_and_controls_scale_y() {
    let mut data = SkeletonData::new_with_id(SkeletonDataId::next());
    data.bones = vec![BoneData {
        index: 0,
        name: "root".to_string(),
        parent: None,
        length: 0.0,
        skin_required: false,
        x: 1.0,
        y: 2.0,
        ..Default::default()
    }];
    let data = finish_data(data);

    let mut y_up = Skeleton::new(data.clone());
    let mut y_down = Skeleton::new(data);
    y_down.set_y_down(true);

    y_up.set_scale(2.0, 3.0);
    y_down.set_scale(2.0, 3.0);
    y_up.update_world_transform(crate::Physics::None);
    y_down.update_world_transform(crate::Physics::None);

    assert!(!y_up.is_y_down());
    assert_eq!((y_up.scale_x(), y_up.scale_y()), (2.0, 3.0));
    assert_approx_pair(
        (y_up.bones()[0].world_x(), y_up.bones()[0].world_y()),
        (2.0, 6.0),
    );
    assert_approx(y_up.bones()[0].d(), 3.0);

    assert!(y_down.is_y_down());
    assert_eq!((y_down.scale_x(), y_down.scale_y()), (2.0, -3.0));
    assert_approx_pair(
        (y_down.bones()[0].world_x(), y_down.bones()[0].world_y()),
        (2.0, -6.0),
    );
    assert_approx(y_down.bones()[0].d(), -3.0);
}

#[test]
fn bone_parent_and_children_expose_skeleton_hierarchy() {
    let skeleton = Skeleton::new(named_attachment_skeleton_data());

    assert!(skeleton.bones()[0].parent(&skeleton).is_none());
    assert_eq!(
        skeleton.bones()[0]
            .children(&skeleton)
            .map(|bone| bone.data_index)
            .collect::<Vec<_>>(),
        vec![1]
    );
    assert_eq!(
        skeleton.bones()[1]
            .parent(&skeleton)
            .map(|bone| bone.data_index),
        Some(0)
    );
    assert_eq!(skeleton.bones()[1].children(&skeleton).count(), 0);
}

#[test]
fn bone_parent_space_helpers_follow_parent_world_transform() {
    let mut skeleton = Skeleton::new(named_attachment_skeleton_data());
    {
        let root = &mut skeleton.bones_mut()[0];
        root.set_a(2.0);
        root.set_b(0.25);
        root.set_c(0.5);
        root.set_d(3.0);
        root.set_world_x(10.0);
        root.set_world_y(20.0);
    }

    let root = &skeleton.bones()[0];
    let child = &skeleton.bones()[1];

    assert_approx_pair(root.world_to_parent(&skeleton, 17.0, 29.0), (17.0, 29.0));
    assert_approx_pair(root.parent_to_world(&skeleton, 7.0, 9.0), (7.0, 9.0));

    let world = (18.25, 29.5);
    let parent = child.world_to_parent(&skeleton, world.0, world.1);
    assert_approx_pair(parent, root.world_to_local(world.0, world.1));
    assert_approx_pair(child.parent_to_world(&skeleton, parent.0, parent.1), world);
}

#[test]
fn bone_rotation_helpers_match_bone_pose_formulas() {
    let mut skeleton = Skeleton::new(named_attachment_skeleton_data());
    let bone = &mut skeleton.bones_mut()[0];

    bone.set_a(0.0);
    bone.set_b(-1.0);
    bone.set_c(1.0);
    bone.set_d(0.0);
    bone.applied_mut().rotation = 0.0;
    bone.applied_mut().shear_x = 0.0;

    assert_approx_angle(bone.local_to_world_rotation(0.0), 90.0);
    assert_approx_angle(bone.world_to_local_rotation(90.0), 0.0);

    bone.set_a(1.0);
    bone.set_b(0.0);
    bone.set_c(0.0);
    bone.set_d(1.0);
    bone.rotate_world(90.0);

    assert_approx(bone.a(), 0.0);
    assert_approx(bone.b(), -1.0);
    assert_approx(bone.c(), 1.0);
    assert_approx(bone.d(), 0.0);
}

#[test]
fn skeleton_bone_world_transform_helper_recomputes_modified_local_pose() {
    let mut skeleton = Skeleton::new(named_attachment_skeleton_data());
    skeleton.update_world_transform(crate::Physics::None);

    skeleton.bones_mut()[0].applied_mut().x = 12.0;
    skeleton.bones_mut()[0].applied_mut().y = 34.0;
    skeleton.bones_mut()[0].applied_mut().rotation = 90.0;
    skeleton.modify_bone_local(0);
    skeleton.update_bone_world_transform(0);

    let bone = &skeleton.bones()[0];
    assert_approx_pair((bone.world_x(), bone.world_y()), (12.0, 34.0));
    assert_approx(bone.world_rotation_x(), 90.0);
}

#[test]
fn skeleton_bone_local_transform_helper_rebuilds_applied_pose_from_world() {
    let mut skeleton = Skeleton::new(named_attachment_skeleton_data());
    skeleton.set_position(2.0, 3.0);
    skeleton.update_world_transform(crate::Physics::None);
    skeleton.modify_bone_local(0);

    let bone = &mut skeleton.bones_mut()[0];
    bone.set_world_x(12.0);
    bone.set_world_y(18.0);
    bone.set_a(0.0);
    bone.set_b(-1.0);
    bone.set_c(1.0);
    bone.set_d(0.0);

    skeleton.update_bone_local_transform(0);

    let bone = &skeleton.bones()[0];
    assert_approx_pair((bone.applied().x, bone.applied().y), (10.0, 15.0));
    assert_approx(bone.applied().rotation, 90.0);
    assert_approx_pair((bone.applied().scale_x, bone.applied().scale_y), (1.0, 1.0));
    assert_approx_pair((bone.applied().shear_x, bone.applied().shear_y), (0.0, 0.0));

    skeleton.bones_mut()[0].applied_mut().x = 99.0;
    skeleton.bones_mut()[0].applied_mut().y = 99.0;
    skeleton.update_bone_world_transform(0);
    assert_approx_pair(
        (skeleton.bones()[0].world_x(), skeleton.bones()[0].world_y()),
        (12.0, 18.0),
    );
}

#[test]
fn skeleton_validate_bone_local_transform_uses_world_modified_marker() {
    let mut skeleton = Skeleton::new(named_attachment_skeleton_data());
    skeleton.update_world_transform(crate::Physics::None);

    skeleton.bones_mut()[0].set_world_x(21.0);
    skeleton.bones_mut()[0].set_world_y(22.0);
    skeleton.validate_bone_local_transform(0);
    assert_approx_pair(
        (
            skeleton.bones()[0].applied().x,
            skeleton.bones()[0].applied().y,
        ),
        (0.0, 0.0),
    );

    skeleton.modify_bone_world(0);
    skeleton.validate_bone_local_transform(0);
    assert_approx_pair(
        (
            skeleton.bones()[0].applied().x,
            skeleton.bones()[0].applied().y,
        ),
        (21.0, 22.0),
    );
}

#[test]
fn slot_accessors_expose_attachment_tint_and_deform_state() {
    let mut data = SkeletonData::new_with_id(SkeletonDataId::next());
    data.bones = vec![BoneData {
        index: 0,
        name: "root".to_string(),
        parent: None,
        length: 0.0,
        skin_required: false,
        ..Default::default()
    }];
    data.slots = vec![SlotData {
        index: 0,
        name: "slot".to_string(),
        bone: 0,
        attachment: None,
        ..Default::default()
    }];
    let data = finish_data(data);

    let mut skeleton = Skeleton::new(data);
    let slot = &mut skeleton.slots_mut()[0];

    assert_eq!(slot.bone, 0);

    *slot.color_mut() = [0.1, 0.2, 0.3, 0.4];
    slot.set_has_dark_color(true);
    *slot.dark_color_mut() = [0.5, 0.6, 0.7];
    assert_eq!(slot.color(), [0.1, 0.2, 0.3, 0.4]);
    assert!(slot.has_dark_color());
    assert_eq!(slot.dark_color(), [0.5, 0.6, 0.7]);

    slot.set_sequence_index(4);
    slot.deform_mut().extend_from_slice(&[1.0, 2.0, 3.0]);
    assert_eq!(slot.sequence_index(), 4);
    assert_eq!(slot.deform(), &[1.0, 2.0, 3.0]);
}

#[test]
fn constraint_accessors_expose_pose_state() {
    let mut data = SkeletonData::new_with_id(SkeletonDataId::next());
    data.bones = vec![
        BoneData {
            index: 0,
            name: "root".to_string(),
            parent: None,
            ..Default::default()
        },
        BoneData {
            index: 1,
            name: "bone-1".to_string(),
            parent: Some(0),
            ..Default::default()
        },
        BoneData {
            index: 2,
            name: "bone-2".to_string(),
            parent: Some(1),
            ..Default::default()
        },
        BoneData {
            index: 3,
            name: "bone-3".to_string(),
            parent: Some(2),
            ..Default::default()
        },
    ];
    data.slots = vec![
        SlotData {
            index: 0,
            name: "slot-0".to_string(),
            bone: 0,
            ..Default::default()
        },
        SlotData {
            index: 1,
            name: "slot-1".to_string(),
            bone: 1,
            ..Default::default()
        },
        SlotData {
            index: 2,
            name: "slot-2".to_string(),
            bone: 2,
            ..Default::default()
        },
    ];
    data.ik_constraints = vec![IkConstraintData {
        name: "ik".to_string(),
        order: 0,
        skin_required: false,
        bones: vec![0],
        target: 2,
        scale_y_mode: ScaleYMode::None,
        mix: 0.25,
        softness: 1.0,
        compress: false,
        stretch: true,
        bend_direction: 1,
    }];
    data.transform_constraints = vec![TransformConstraintData {
        name: "transform".to_string(),
        order: 1,
        skin_required: false,
        bones: vec![1],
        source: 0,
        local_source: false,
        local_target: false,
        additive: false,
        clamp: false,
        offsets: [0.0; 6],
        properties: Vec::new(),
        mix_rotate: 0.1,
        mix_x: 0.2,
        mix_y: 0.3,
        mix_scale_x: 0.4,
        mix_scale_y: 0.5,
        mix_shear_y: 0.6,
    }];
    data.path_constraints = vec![PathConstraintData {
        name: "path".to_string(),
        order: 2,
        bones: vec![0],
        target: 1,
        position_mode: PositionMode::Fixed,
        spacing_mode: SpacingMode::Length,
        rotate_mode: RotateMode::Tangent,
        offset_rotation: 0.0,
        position: 2.0,
        spacing: 3.0,
        mix_rotate: 4.0,
        mix_x: 5.0,
        mix_y: 6.0,
        skin_required: false,
    }];
    data.physics_constraints = vec![physics_constraint_data("physics", 3, 0)];
    data.slider_constraints = vec![SliderConstraintData {
        name: "slider".to_string(),
        order: 4,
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
        scale: 1.0,
        local: false,
        animation: None,
        animation_name: None,
    }];
    let mut skeleton = Skeleton::new(finish_data(data));

    {
        let target_bone = skeleton.bones[3].clone();
        let ik = &mut skeleton.ik_constraints[0];
        ik.bones_mut().push(1);
        ik.set_target(&target_bone);
        ik.set_scale_y_mode(ScaleYMode::Volume);
        ik.set_mix(0.5);
        ik.set_softness(2.0);
        ik.set_compress(true);
        ik.set_stretch(false);
        ik.set_bend_direction(-1);
        ik.set_active(false);
    }
    assert_eq!(skeleton.ik_constraints[0].bones(), &[0, 1]);
    assert_eq!(skeleton.ik_constraints[0].target(&skeleton).data_index, 3);
    assert_eq!(
        skeleton.ik_constraints[0].scale_y_mode(),
        ScaleYMode::Volume
    );
    assert_eq!(skeleton.ik_constraints[0].mix(), 0.5);
    assert_eq!(skeleton.ik_constraints[0].softness(), 2.0);
    assert!(skeleton.ik_constraints[0].compress());
    assert!(!skeleton.ik_constraints[0].stretch());
    assert_eq!(skeleton.ik_constraints[0].bend_direction(), -1);
    assert!(!skeleton.ik_constraints[0].is_active());

    {
        let source_bone = skeleton.bones[3].clone();
        let transform = &mut skeleton.transform_constraints[0];
        transform.bones_mut().push(2);
        transform.set_source(&source_bone);
        transform.set_mix_rotate(1.1);
        transform.set_mix_x(1.2);
        transform.set_mix_y(1.3);
        transform.set_mix_scale_x(1.4);
        transform.set_mix_scale_y(1.5);
        transform.set_mix_shear_y(1.6);
        transform.set_active(false);
    }
    assert_eq!(skeleton.transform_constraints[0].bones(), &[1, 2]);
    assert_eq!(
        skeleton.transform_constraints[0]
            .source(&skeleton)
            .data_index,
        3
    );
    assert_eq!(skeleton.transform_constraints[0].mix_rotate(), 1.1);
    assert_eq!(skeleton.transform_constraints[0].mix_x(), 1.2);
    assert_eq!(skeleton.transform_constraints[0].mix_y(), 1.3);
    assert_eq!(skeleton.transform_constraints[0].mix_scale_x(), 1.4);
    assert_eq!(skeleton.transform_constraints[0].mix_scale_y(), 1.5);
    assert_eq!(skeleton.transform_constraints[0].mix_shear_y(), 1.6);
    assert!(!skeleton.transform_constraints[0].is_active());

    {
        let target_slot = skeleton.slots[2].clone();
        let path = &mut skeleton.path_constraints[0];
        path.bones_mut().push(1);
        path.set_slot(&target_slot);
        path.set_position(7.0);
        path.set_spacing(8.0);
        path.set_mix_rotate(9.0);
        path.set_mix_x(10.0);
        path.set_mix_y(11.0);
        path.set_active(false);
    }
    assert_eq!(skeleton.path_constraints[0].bones(), &[0, 1]);
    assert_eq!(skeleton.path_constraints[0].slot(&skeleton).data_index, 2);
    assert_eq!(skeleton.path_constraints[0].position(), 7.0);
    assert_eq!(skeleton.path_constraints[0].spacing(), 8.0);
    assert_eq!(skeleton.path_constraints[0].mix_rotate(), 9.0);
    assert_eq!(skeleton.path_constraints[0].mix_x(), 10.0);
    assert_eq!(skeleton.path_constraints[0].mix_y(), 11.0);
    assert!(!skeleton.path_constraints[0].is_active());

    {
        let physics = &mut skeleton.physics_constraints[0];
        physics.bone = 2;
        physics.set_inertia(1.1);
        physics.set_strength(1.2);
        physics.set_damping(1.3);
        physics.set_mass_inverse(1.4);
        physics.set_wind(1.5);
        physics.set_gravity(1.6);
        physics.set_mix(1.7);
        physics.set_scale_y_mode(ScaleYMode::Uniform);
        physics.set_active(false);
        assert_eq!(physics.bone, 2);
        assert_eq!(physics.inertia(), 1.1);
        assert_eq!(physics.strength(), 1.2);
        assert_eq!(physics.damping(), 1.3);
        assert_eq!(physics.mass_inverse(), 1.4);
        assert_eq!(physics.wind(), 1.5);
        assert_eq!(physics.gravity(), 1.6);
        assert_eq!(physics.mix(), 1.7);
        assert_eq!(physics.scale_y_mode(), ScaleYMode::Uniform);
        assert!(!physics.is_active());

        physics.translate(3.0, -2.0);
        assert_eq!(
            (physics.ux, physics.uy, physics.cx, physics.cy),
            (-3.0, 2.0, -3.0, 2.0)
        );

        physics.ux = 0.0;
        physics.uy = 0.0;
        physics.cx = 1.0;
        physics.cy = 0.0;
        physics.rotate(0.0, 0.0, 90.0);
        assert_approx(physics.ux, 1.0);
        assert_approx(physics.uy, -1.0);
        assert_approx(physics.cx, 2.0);
        assert_approx(physics.cy, -1.0);
    }

    {
        let bone = skeleton.bones[0].clone();
        let slider = skeleton
            .find_constraint_mut::<SliderConstraint>("slider")
            .unwrap();
        slider.set_bone(Some(&bone));
        slider.set_time(2.5);
        slider.set_mix(0.75);
        slider.set_active(false);
        assert_eq!(slider.bone, Some(0));
        assert_eq!(slider.data_index, 0);
        assert_eq!(slider.time(), 2.5);
        assert_eq!(slider.mix(), 0.75);
        assert!(!slider.is_active());
    }
    let slider = skeleton
        .constraints()
        .into_iter()
        .find_map(|constraint| match constraint {
            ConstraintRef::Slider(slider) => Some(slider),
            _ => None,
        })
        .unwrap();
    assert_eq!(slider.bone(&skeleton).map(|bone| bone.data_index), Some(0));
}

#[test]
fn skeleton_physics_controls_broadcast_to_all_constraints() {
    let mut data = SkeletonData::new_with_id(SkeletonDataId::next());
    data.bones = vec![BoneData {
        index: 0,
        name: "root".to_string(),
        parent: None,
        length: 0.0,
        skin_required: false,
        ..Default::default()
    }];
    data.physics_constraints = vec![
        physics_constraint_data("physics-a", 0, 0),
        physics_constraint_data("physics-b", 1, 0),
    ];
    let mut skeleton = Skeleton::new(finish_data(data));

    {
        let constraints = skeleton.physics_constraints_mut();
        constraints[0].ux = 10.0;
        constraints[0].uy = 20.0;
        constraints[0].cx = 30.0;
        constraints[0].cy = 40.0;
        constraints[1].ux = -5.0;
        constraints[1].uy = -6.0;
        constraints[1].cx = -7.0;
        constraints[1].cy = -8.0;
    }

    skeleton.physics_translate(3.0, -2.0);
    assert_eq!(
        (
            skeleton.physics_constraints()[0].ux,
            skeleton.physics_constraints()[0].uy,
            skeleton.physics_constraints()[0].cx,
            skeleton.physics_constraints()[0].cy,
        ),
        (7.0, 22.0, 27.0, 42.0)
    );
    assert_eq!(
        (
            skeleton.physics_constraints()[1].ux,
            skeleton.physics_constraints()[1].uy,
            skeleton.physics_constraints()[1].cx,
            skeleton.physics_constraints()[1].cy,
        ),
        (-8.0, -4.0, -10.0, -6.0)
    );

    {
        let constraints = skeleton.physics_constraints_mut();
        constraints[0].ux = 0.0;
        constraints[0].uy = 0.0;
        constraints[0].cx = 1.0;
        constraints[0].cy = 0.0;
        constraints[1].ux = 2.0;
        constraints[1].uy = 3.0;
        constraints[1].cx = 1.0;
        constraints[1].cy = 0.0;
    }

    skeleton.physics_rotate(0.0, 0.0, 90.0);
    assert_approx(skeleton.physics_constraints()[0].ux, 1.0);
    assert_approx(skeleton.physics_constraints()[0].uy, -1.0);
    assert_approx(skeleton.physics_constraints()[0].cx, 2.0);
    assert_approx(skeleton.physics_constraints()[0].cy, -1.0);
    assert_approx(skeleton.physics_constraints()[1].ux, 3.0);
    assert_approx(skeleton.physics_constraints()[1].uy, 2.0);
    assert_approx(skeleton.physics_constraints()[1].cx, 2.0);
    assert_approx(skeleton.physics_constraints()[1].cy, -1.0);
}

#[test]
fn update_world_transform_root_and_child() {
    let mut data = SkeletonData::new_with_id(SkeletonDataId::next());
    data.bones = vec![
        BoneData {
            index: 0,
            name: "root".to_string(),
            parent: None,
            length: 0.0,
            x: 10.0,
            y: 20.0,
            rotation: 0.0,
            scale_x: 1.0,
            scale_y: 1.0,
            shear_x: 0.0,
            shear_y: 0.0,
            inherit: Inherit::Normal,
            skin_required: false,
            ..Default::default()
        },
        BoneData {
            index: 1,
            name: "child".to_string(),
            parent: Some(0),
            length: 0.0,
            x: 5.0,
            y: 0.0,
            rotation: 90.0,
            scale_x: 1.0,
            scale_y: 1.0,
            shear_x: 0.0,
            shear_y: 0.0,
            inherit: Inherit::Normal,
            skin_required: false,
            ..Default::default()
        },
    ];
    let mut skeleton = Skeleton::new(finish_data(data));
    skeleton.update_world_transform(crate::Physics::None);

    let root = &skeleton.bones[0];
    assert_approx(root.world_x, 10.0);
    assert_approx(root.world_y, 20.0);
    assert_approx(root.a, 1.0);
    assert_approx(root.b, 0.0);
    assert_approx(root.c, 0.0);
    assert_approx(root.d, 1.0);

    let child = &skeleton.bones[1];
    assert_approx(child.world_x, 15.0);
    assert_approx(child.world_y, 20.0);
    assert_approx(child.a, 0.0);
    assert_approx(child.b, -1.0);
    assert_approx(child.c, 1.0);
    assert_approx(child.d, 0.0);
}

#[test]
fn update_world_transform_parent_rotation_affects_child_translation() {
    let mut data = SkeletonData::new_with_id(SkeletonDataId::next());
    data.bones = vec![
        BoneData {
            index: 0,
            name: "root".to_string(),
            parent: None,
            length: 0.0,
            x: 0.0,
            y: 0.0,
            rotation: 90.0,
            scale_x: 1.0,
            scale_y: 1.0,
            shear_x: 0.0,
            shear_y: 0.0,
            inherit: Inherit::Normal,
            skin_required: false,
            ..Default::default()
        },
        BoneData {
            index: 1,
            name: "child".to_string(),
            parent: Some(0),
            length: 0.0,
            x: 1.0,
            y: 0.0,
            rotation: 0.0,
            scale_x: 1.0,
            scale_y: 1.0,
            shear_x: 0.0,
            shear_y: 0.0,
            inherit: Inherit::Normal,
            skin_required: false,
            ..Default::default()
        },
    ];
    let mut skeleton = Skeleton::new(finish_data(data));
    skeleton.update_world_transform(crate::Physics::None);

    let child = &skeleton.bones[1];
    assert_approx(child.world_x, 0.0);
    assert_approx(child.world_y, 1.0);
}

#[cfg(feature = "json")]
#[test]
fn cached_solvers_respect_runtime_activation_without_rebuilding_the_cache() {
    use crate::Physics;
    let data = SkeletonData::from_json_str(r#"{
        "bones":[{"name":"root"},{"name":"target","parent":"root","y":3},
                 {"name":"aim","parent":"root","length":1},{"name":"copy","parent":"root"},
                 {"name":"follow","parent":"root"},{"name":"spring","parent":"root"},
                 {"name":"slide","parent":"root"}],
        "slots":[{"name":"pathSlot","bone":"root","attachment":"p"}],
        "skins":{"default":{"pathSlot":{"p":{"type":"path","vertexCount":6,
          "vertices":[0,0,0,0,3.3333333,0,6.6666665,0,10,0,10,0],"lengths":[10]}}}},
        "constraints":[
          {"type":"ik","name":"aim","bones":["aim"],"target":"target"},
          {"type":"transform","name":"copy","source":"target","bones":["copy"],"mixY":1,"properties":{"y":{"to":{"y":{}}}}},
          {"type":"path","name":"follow","bones":["follow"],"target":"pathSlot","positionMode":"fixed","position":5},
          {"type":"physics","name":"spring","bone":"spring","x":1},
          {"type":"slider","name":"slide","animation":"push"}
        ],
        "animations":{"push":{"bones":{"slide":{"translatey":[{"value":2}]}}}}
    }"#).unwrap();
    let mut skeleton = Skeleton::new(data);
    skeleton.physics_constraints[0].reset = true;
    for active in [false, true] {
        skeleton.ik_constraints_mut()[0].set_active(active);
        skeleton.transform_constraints_mut()[0].set_active(active);
        skeleton.path_constraints_mut()[0].set_active(active);
        skeleton.physics_constraints_mut()[0].set_active(active);
        skeleton.slider_constraints_mut()[0].set_active(active);
        skeleton.update_world_transform(Physics::Update);
        assert_eq!(skeleton.find_bone("aim").unwrap().c().abs() > 0.9, active);
        assert_eq!(skeleton.find_bone("copy").unwrap().world_y() > 2.9, active);
        assert_eq!(
            skeleton.find_bone("follow").unwrap().world_x() > 4.9,
            active
        );
        assert_eq!(!skeleton.physics_constraints[0].reset, active);
        assert_eq!(skeleton.find_bone("slide").unwrap().world_y() > 1.9, active);
    }
}
