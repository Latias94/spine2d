use crate::runtime::animation::ApplyContext;
use std::sync::Arc;

use super::animation::{apply_rotate_mixed, apply_timeline};
use crate::model::SkeletonDataId;
use crate::{
    Animation, AttachmentData, AttachmentFrame, AttachmentTimeline, BlendMode, BoneData,
    BoneTimeline, Curve, DrawOrderFolderTimeline, DrawOrderFrame, DrawOrderTimeline, Event,
    EventData, EventTimeline, Inherit, InheritFrame, InheritTimeline, MixFrom,
    RegionAttachmentData, RotateFrame, RotateTimeline, ScaleTimeline, SequenceDef, ShearTimeline,
    Skeleton, SkeletonData, SkinData, SlotData, Timeline, TranslateTimeline, Vec2Frame,
};

fn assert_approx(actual: f32, expected: f32) {
    let diff = (actual - expected).abs();
    assert!(
        diff <= 1.0e-6,
        "expected {expected}, got {actual} (diff {diff})"
    );
}

fn make_animation(name: &str, duration: f32, timelines: Vec<Timeline>) -> Animation {
    Animation::from_timelines(
        name.to_string(),
        duration,
        Animation::DEFAULT_COLOR,
        timelines,
        Vec::new(),
        None,
    )
}

fn animation_with_event_timeline() -> Animation {
    let event_data = Arc::new(EventData::new("event"));
    let mut event = Event::new(0.5, event_data);
    event.set_string("tick".to_string());

    make_animation(
        "event",
        1.0,
        vec![Timeline::Event(EventTimeline::from_events(vec![event]))],
    )
}

fn animation_with_looping_event_timeline() -> Animation {
    let event_data = Arc::new(EventData::new("event"));
    let mut early = Event::new(0.1, event_data.clone());
    early.set_string("early".to_string());
    let mut late = Event::new(0.75, event_data);
    late.set_string("late".to_string());

    make_animation(
        "loop-event",
        1.0,
        vec![Timeline::Event(EventTimeline::from_events(vec![
            early, late,
        ]))],
    )
}

#[test]
fn animation_apply_collects_events() {
    let data = skeleton_data_with_root(0.0, 0.0, 0.0);
    let mut skeleton = Skeleton::new(data);
    let animation = animation_with_event_timeline();

    let mut events = Vec::new();
    animation.apply(
        &mut skeleton,
        0.0,
        0.75,
        false,
        Some(&mut events),
        1.0,
        MixFrom::Setup,
        false,
        false,
        false,
    );

    assert_eq!(events.len(), 1);
    assert_eq!(events[0].string(), "tick");
}

#[test]
fn animation_apply_collects_events_across_loop_wrap() {
    let data = skeleton_data_with_root(0.0, 0.0, 0.0);
    let mut skeleton = Skeleton::new(data);
    let animation = animation_with_looping_event_timeline();

    let mut events = Vec::new();
    animation.apply(
        &mut skeleton,
        0.6,
        0.2,
        true,
        Some(&mut events),
        1.0,
        MixFrom::Setup,
        false,
        false,
        false,
    );

    assert_eq!(events.len(), 2);
    assert_eq!(events[0].string(), "late");
    assert_eq!(events[1].string(), "early");
}

#[test]
#[cfg(feature = "json")]
fn animation_apply_uses_previous_time_for_physics_reset() {
    let data = SkeletonData::from_json_str(
        r#"
{
  "skeleton": { "spine": "4.3.00" },
  "bones": [ { "name": "root" } ],
  "physics": [
    { "name": "physics0", "bone": "root" }
  ],
  "animations": {
    "reset": {
      "physics": {
        "physics0": {
          "reset": [
            { "time": 0.5 },
            { "time": 1.0 }
          ]
        }
      }
    }
  }
}
"#,
    )
    .unwrap();
    let animation = data.find_animation("reset").unwrap().clone();
    let mut skeleton = Skeleton::new(Arc::clone(&data));

    animation.apply(
        &mut skeleton,
        0.75,
        1.25,
        true,
        None,
        1.0,
        MixFrom::Setup,
        false,
        false,
        false,
    );

    assert!(skeleton.physics_constraints[0].reset);
}

#[test]
fn animation_apply_applies_attachment_timelines() {
    let data = skeleton_data_with_attachment_slot();
    let mut skeleton = Skeleton::new(data.clone());
    skeleton.setup_pose();
    let animation = data.find_animation("attach").unwrap().clone();

    animation.apply(
        &mut skeleton,
        0.0,
        0.75,
        false,
        None,
        1.0,
        MixFrom::Setup,
        false,
        false,
        false,
    );

    assert_eq!(skeleton.slots[0].attachment_name(), Some("attachment2"));
}

#[test]
fn animation_apply_writes_applied_pose_bones() {
    // Unconstrained bones alias `applied` -> `pose` matching upstream `PosedGeneric::_appliedPose = &_pose`.
    let data = skeleton_data_with_applied_pose_bone();
    let mut skeleton = Skeleton::new(Arc::clone(&data));
    skeleton.setup_pose();

    let animation = data.find_animation("bone").unwrap().clone();
    animation.apply(
        &mut skeleton,
        0.0,
        0.75,
        false,
        None,
        1.0,
        MixFrom::Setup,
        false,
        false,
        true,
    );

    assert_eq!(skeleton.bones()[0].x(), 6.0);
    assert_eq!(skeleton.bones()[0].y(), 2.0);
    assert_eq!(skeleton.bones()[0].applied().x, 6.0);
    assert_eq!(skeleton.bones()[0].applied().y, 2.0);

    // Constrained bones keep independent `applied` vs `pose` storage.
    let constrained_data = skeleton_data_with_applied_pose_slider();
    let mut constrained = Skeleton::new(Arc::clone(&constrained_data));
    constrained.setup_pose();
    constrained.bones[0].applied_mut().x = 99.0;
    let slider_anim = constrained_data.find_animation("slider").unwrap().clone();
    slider_anim.apply(
        &mut constrained,
        0.0,
        0.75,
        false,
        None,
        1.0,
        MixFrom::Setup,
        false,
        false,
        true,
    );
    assert_eq!(constrained.bones()[0].x(), 1.0);
    assert_eq!(constrained.bones()[0].y(), 2.0);
    assert_eq!(constrained.bones()[0].applied().x, 6.0);
    assert_eq!(constrained.bones()[0].applied().y, 2.0);
}

#[test]
fn animation_apply_writes_applied_draw_order() {
    // Unconstrained draw order aliases `applied` -> `pose` matching upstream `DrawOrder::_appliedPose = &_pose`.
    let data = skeleton_data_with_applied_pose_draw_order();
    let mut skeleton = Skeleton::new(Arc::clone(&data));
    skeleton.setup_pose();

    let animation = data.find_animation("draw").unwrap().clone();
    animation.apply(
        &mut skeleton,
        0.0,
        0.75,
        false,
        None,
        1.0,
        MixFrom::Setup,
        false,
        false,
        true,
    );

    assert_eq!(skeleton.draw_order(), &[1, 0]);
    assert_eq!(skeleton.draw_order_pose(), &[1, 0]);

    // Constrained draw order (slider animation has drawOrder) keeps independent applied vs pose.
    let constrained_data = skeleton_data_with_applied_pose_slider();
    let mut constrained = Skeleton::new(Arc::clone(&constrained_data));
    constrained.setup_pose();
    let slider_anim = constrained_data.find_animation("slider").unwrap().clone();
    slider_anim.apply(
        &mut constrained,
        0.0,
        0.75,
        false,
        None,
        1.0,
        MixFrom::Setup,
        false,
        false,
        true,
    );
    assert_eq!(constrained.draw_order(), &[1, 0]);
    assert_eq!(constrained.draw_order_pose(), &[0, 1]);
}

#[test]
fn animation_apply_writes_applied_pose_for_slider_rebuilds() {
    let data = skeleton_data_with_applied_pose_slider();
    let mut skeleton = Skeleton::new(Arc::clone(&data));

    animation_apply_to_applied_pose(&mut skeleton, data.find_animation("slider").unwrap());

    assert_eq!(skeleton.bones()[0].x(), 1.0);
    assert_eq!(skeleton.bones()[0].applied().x, 6.0);
    assert_eq!(skeleton.draw_order(), &[1, 0]);
    assert_eq!(skeleton.draw_order_pose(), &[1, 0]);
}

#[test]
#[cfg(feature = "json")]
fn animation_apply_updates_slider_and_draw_order_in_out_mix() {
    let data = slider_draw_order_skeleton_data();
    let animation = data.find_animation("anim").unwrap().clone();
    let mut skeleton = Skeleton::new(Arc::clone(&data));
    skeleton.setup_pose();
    skeleton.draw_order_pose_mut().swap(0, 1);

    animation.apply(
        &mut skeleton,
        0.0,
        0.5,
        false,
        None,
        1.0,
        MixFrom::Current,
        false,
        true,
        true,
    );

    assert_approx(skeleton.slider_constraints[0].applied().time, 3.0);
    assert_approx(skeleton.slider_constraints[0].applied().mix, 0.9);
    assert_eq!(skeleton.draw_order_pose(), &[1, 0]);
    assert_eq!(skeleton.draw_order(), &[0, 1]);
}

fn skeleton_data_with_root(setup_x: f32, setup_y: f32, setup_rotation: f32) -> Arc<SkeletonData> {
    let mut data = SkeletonData::new_with_id(SkeletonDataId::next());
    data.bones = vec![BoneData {
        index: 0,
        name: "root".to_string(),
        parent: None,
        length: 0.0,
        x: setup_x,
        y: setup_y,
        rotation: setup_rotation,
        scale_x: 2.0,
        scale_y: 4.0,
        shear_x: 0.0,
        shear_y: 0.0,
        inherit: Inherit::Normal,
        skin_required: false,
        ..Default::default()
    }];
    data.rebuild_indices();
    Arc::new(data)
}

fn skeleton_data_with_attachment_slot() -> Arc<SkeletonData> {
    let mut data = SkeletonData::new_with_id(SkeletonDataId::next());
    data.bones = vec![BoneData {
        index: 0,
        name: "bone".to_string(),
        parent: None,
        length: 0.0,
        x: 0.0,
        y: 0.0,
        rotation: 0.0,
        scale_x: 1.0,
        scale_y: 1.0,
        shear_x: 0.0,
        shear_y: 0.0,
        inherit: Inherit::Normal,
        skin_required: false,
        ..Default::default()
    }];
    data.slots = vec![SlotData {
        index: 0,
        name: "slot".to_string(),
        bone: 0,
        attachment: Some(Arc::from("attachment1")),
        setup_pose: Default::default(),
        blend: BlendMode::Normal,
        ..Default::default()
    }];

    let mut default_skin = SkinData::new("default");
    for (idx, name) in ["attachment1", "attachment2"].into_iter().enumerate() {
        let aid = (idx + 1) as u32;
        default_skin.set_attachment(
            0,
            name,
            AttachmentData::Region(RegionAttachmentData {
                attachment_id: aid,
                timeline_attachment_id: aid,
                name: name.to_string(),
                path: format!("{name}.png"),
                sequence: SequenceDef::default_single(aid),
                color: [1.0, 1.0, 1.0, 1.0],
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
    }
    data.skins = vec![default_skin];
    data.default_skin = Some(0);
    data.animations = vec![Arc::new(make_animation(
        "attach",
        1.0,
        vec![Timeline::SlotAttachment(AttachmentTimeline {
            slot_index: 0,
            frames: vec![
                AttachmentFrame {
                    time: 0.0,
                    name: Some(Arc::from("attachment1")),
                },
                AttachmentFrame {
                    time: 0.5,
                    name: Some(Arc::from("attachment2")),
                },
            ],
        })],
    ))];
    data.rebuild_indices();
    Arc::new(data)
}

#[cfg(feature = "json")]
fn slider_draw_order_skeleton_data() -> Arc<SkeletonData> {
    SkeletonData::from_json_str(
        r#"
{
  "skeleton": { "spine": "4.3.00" },
  "bones": [ { "name": "root" } ],
  "slots": [
    { "name": "slot0", "bone": "root", "attachment": "a" },
    { "name": "slot1", "bone": "root", "attachment": "b" }
  ],
  "skins": {
    "default": {
      "slot0": { "a": { "type": "region", "path": "a.png", "width": 10, "height": 10 } },
      "slot1": { "b": { "type": "region", "path": "b.png", "width": 10, "height": 10 } }
    }
  },
  "slider": [
    {
      "name": "slider",
      "time": 1.0,
      "mix": 0.5,
      "animation": "anim"
    }
  ],
  "animations": {
    "idle": {},
    "anim": {
      "drawOrder": [
        { "time": 0.0, "offsets": [ { "slot": "slot1", "offset": -1 } ] }
      ],
      "slider": {
        "slider": {
          "time": [
            { "time": 0.0, "value": 3.0 },
            { "time": 1.0, "value": 3.0 }
          ],
          "mix": [
            { "time": 0.0, "value": 0.9 },
            { "time": 1.0, "value": 0.9 }
          ]
        }
      }
    }
  }
}
"#,
    )
    .unwrap()
}

fn skeleton_data_with_applied_pose_slider() -> Arc<SkeletonData> {
    let mut data = SkeletonData::new_with_id(SkeletonDataId::next());
    data.bones = vec![BoneData {
        index: 0,
        name: "root".to_string(),
        parent: None,
        length: 0.0,
        x: 1.0,
        y: 2.0,
        rotation: 0.0,
        scale_x: 1.0,
        scale_y: 1.0,
        shear_x: 0.0,
        shear_y: 0.0,
        inherit: Inherit::Normal,
        skin_required: false,
        ..Default::default()
    }];
    data.slots = vec![
        SlotData {
            index: 0,
            name: "slot".to_string(),
            bone: 0,
            attachment: None,
            setup_pose: Default::default(),
            blend: BlendMode::Normal,
            ..Default::default()
        },
        SlotData {
            index: 1,
            name: "slot1".to_string(),
            bone: 0,
            attachment: None,
            setup_pose: Default::default(),
            blend: BlendMode::Normal,
            ..Default::default()
        },
    ];
    data.animations = vec![Arc::new(make_animation(
        "slider",
        0.0,
        vec![
            Timeline::Bone(BoneTimeline::Translate(TranslateTimeline {
                bone_index: 0,
                frames: vec![Vec2Frame {
                    time: 0.0,
                    x: 5.0,
                    y: 0.0,
                    curve: [Curve::Linear; 2],
                }],
            })),
            Timeline::DrawOrder(DrawOrderTimeline {
                frames: vec![DrawOrderFrame {
                    time: 0.0,
                    draw_order_to_setup_index: Some(vec![1, 0]),
                }],
            }),
        ],
    ))];
    data.physics_constraints = vec![crate::PhysicsConstraintData {
        name: "physics".to_string(),
        order: 0,
        skin_required: false,
        bone: 0,
        x: 0.0,
        y: 0.0,
        rotate: 0.0,
        scale_x: 0.0,
        inertia: 0.0,
        strength: 0.0,
        damping: 0.0,
        mass_inverse: 1.0,
        wind: 0.0,
        gravity: 0.0,
        mix: 0.0,
        scale_y_mode: crate::ScaleYMode::None,
        shear_x: 0.0,
        limit: 0.0,
        step: 0.0,
        inertia_global: false,
        strength_global: false,
        damping_global: false,
        mass_global: false,
        wind_global: false,
        gravity_global: false,
        mix_global: false,
    }];
    data.slider_constraints = vec![crate::SliderConstraintData {
        name: "slider".to_string(),
        order: 1,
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
        animation: Some(0),
        animation_name: Some("slider".to_string()),
    }];
    data.rebuild_indices();
    Arc::new(data)
}

fn skeleton_data_with_applied_pose_bone() -> Arc<SkeletonData> {
    let mut data = SkeletonData::new_with_id(SkeletonDataId::next());
    data.bones = vec![BoneData {
        index: 0,
        name: "root".to_string(),
        parent: None,
        length: 0.0,
        x: 1.0,
        y: 2.0,
        rotation: 0.0,
        scale_x: 1.0,
        scale_y: 1.0,
        shear_x: 0.0,
        shear_y: 0.0,
        inherit: Inherit::Normal,
        skin_required: false,
        ..Default::default()
    }];
    data.slots = vec![SlotData {
        index: 0,
        name: "slot".to_string(),
        bone: 0,
        attachment: None,
        setup_pose: Default::default(),
        blend: BlendMode::Normal,
        ..Default::default()
    }];
    data.animations = vec![Arc::new(make_animation(
        "bone",
        0.0,
        vec![Timeline::Bone(BoneTimeline::Translate(TranslateTimeline {
            bone_index: 0,
            frames: vec![Vec2Frame {
                time: 0.0,
                x: 5.0,
                y: 0.0,
                curve: [Curve::Linear; 2],
            }],
        }))],
    ))];
    data.rebuild_indices();
    Arc::new(data)
}

fn skeleton_data_with_applied_pose_draw_order() -> Arc<SkeletonData> {
    let mut data = SkeletonData::new_with_id(SkeletonDataId::next());
    data.bones = vec![BoneData {
        index: 0,
        name: "root".to_string(),
        parent: None,
        length: 0.0,
        x: 0.0,
        y: 0.0,
        rotation: 0.0,
        scale_x: 1.0,
        scale_y: 1.0,
        shear_x: 0.0,
        shear_y: 0.0,
        inherit: Inherit::Normal,
        skin_required: false,
        ..Default::default()
    }];
    data.slots = vec![
        SlotData {
            index: 0,
            name: "slot0".to_string(),
            bone: 0,
            attachment: None,
            setup_pose: Default::default(),
            blend: BlendMode::Normal,
            ..Default::default()
        },
        SlotData {
            index: 1,
            name: "slot1".to_string(),
            bone: 0,
            attachment: None,
            setup_pose: Default::default(),
            blend: BlendMode::Normal,
            ..Default::default()
        },
    ];
    data.animations = vec![Arc::new(make_animation(
        "draw",
        0.0,
        vec![Timeline::DrawOrder(DrawOrderTimeline {
            frames: vec![DrawOrderFrame {
                time: 0.0,
                draw_order_to_setup_index: Some(vec![1, 0]),
            }],
        })],
    ))];
    data.rebuild_indices();
    Arc::new(data)
}

fn animation_apply_to_applied_pose(skeleton: &mut Skeleton, animation: &Animation) {
    skeleton.setup_pose();
    skeleton.bones[0].set_x(1.0);
    skeleton.bones[0].applied_mut().x = 6.0;
    skeleton.draw_order_pose_mut().swap(0, 1);
    skeleton.update_world_transform(crate::Physics::None);

    animation.apply(
        skeleton,
        0.0,
        0.75,
        false,
        None,
        1.0,
        MixFrom::Setup,
        false,
        false,
        true,
    );
}

#[test]
fn translate_timeline_interpolates() {
    let data = skeleton_data_with_root(2.0, 3.0, 0.0);
    let mut skeleton = Skeleton::new(data);

    let animation = make_animation(
        "a",
        1.0,
        vec![Timeline::Bone(BoneTimeline::Translate(TranslateTimeline {
            bone_index: 0,
            frames: vec![
                Vec2Frame {
                    time: 0.0,
                    x: 0.0,
                    y: 0.0,
                    curve: [Curve::Linear; 2],
                },
                Vec2Frame {
                    time: 1.0,
                    x: 10.0,
                    y: 0.0,
                    curve: [Curve::Linear; 2],
                },
            ],
        }))],
    );

    animation.apply(
        &mut skeleton,
        0.0,
        0.5,
        false,
        None,
        1.0,
        MixFrom::Current,
        false,
        false,
        false,
    );
    assert_approx(skeleton.bones[0].x(), 7.0);
    assert_approx(skeleton.bones[0].y(), 3.0);
}

#[test]
fn rotate_timeline_interpolates_linearly() {
    let data = skeleton_data_with_root(0.0, 0.0, 20.0);
    let mut skeleton = Skeleton::new(data);

    let animation = make_animation(
        "a",
        1.0,
        vec![Timeline::Bone(BoneTimeline::Rotate(RotateTimeline {
            bone_index: 0,
            frames: vec![
                RotateFrame {
                    time: 0.0,
                    angle: 170.0,
                    curve: Curve::Linear,
                },
                RotateFrame {
                    time: 1.0,
                    angle: -170.0,
                    curve: Curve::Linear,
                },
            ],
        }))],
    );

    animation.apply(
        &mut skeleton,
        0.0,
        0.5,
        false,
        None,
        1.0,
        MixFrom::Current,
        false,
        false,
        false,
    );
    assert_approx(skeleton.bones[0].rotation(), 20.0);
}

#[test]
fn rotate_timeline_mixes_shortest_path() {
    let data = skeleton_data_with_root(0.0, 0.0, 0.0);
    let mut skeleton = Skeleton::new(data);
    skeleton.bones[0].set_rotation(170.0);

    let animation = make_animation(
        "a",
        1.0,
        vec![Timeline::Bone(BoneTimeline::Rotate(RotateTimeline {
            bone_index: 0,
            frames: vec![RotateFrame {
                time: 0.0,
                angle: -170.0,
                curve: Curve::Linear,
            }],
        }))],
    );

    animation.apply(
        &mut skeleton,
        0.0,
        0.0,
        false,
        None,
        0.5,
        MixFrom::Current,
        false,
        false,
        false,
    );

    // Upstream RotateTimeline does not normalize the final rotation, it uses CurveTimeline1
    // relative blending (see spine-cpp `RotateTimeline::apply`).
    assert_approx(skeleton.bones[0].rotation(), 0.0);
}

#[test]
fn rotate_timeline_before_first_frame_distinguishes_current_and_first() {
    let data = skeleton_data_with_root(0.0, 0.0, 0.0);
    let mut skeleton = Skeleton::new(data);
    skeleton.bones[0].set_rotation(20.0);

    let timeline = RotateTimeline {
        bone_index: 0,
        frames: vec![RotateFrame {
            time: 0.5,
            angle: 30.0,
            curve: Curve::Linear,
        }],
    };
    let wrapped = Timeline::Bone(BoneTimeline::Rotate(timeline.clone()));
    let mut state = [0.0f32; 2];

    apply_timeline(
        &wrapped,
        &mut skeleton,
        ApplyContext {
            last_time: 0.0,
            time: 0.0,
            alpha: 0.5,
            from: MixFrom::Current,
            add: false,
            out: false,
            applied_pose: false,
        },
        None,
    );
    assert_approx(skeleton.bones[0].rotation(), 20.0);

    skeleton.bones[0].set_rotation(20.0);
    apply_timeline(
        &wrapped,
        &mut skeleton,
        ApplyContext {
            last_time: 0.0,
            time: 0.0,
            alpha: 0.5,
            from: MixFrom::First,
            add: false,
            out: false,
            applied_pose: false,
        },
        None,
    );
    assert_approx(skeleton.bones[0].rotation(), 10.0);

    skeleton.bones[0].set_rotation(20.0);
    apply_rotate_mixed(
        &timeline,
        &mut skeleton,
        0.0,
        0.5,
        MixFrom::First,
        &mut state,
        0,
        true,
    );
    assert_approx(skeleton.bones[0].rotation(), 10.0);
}

#[test]
fn inherit_timeline_applies_to_the_keyed_bone() {
    let mut data = SkeletonData::new_with_id(SkeletonDataId::next());
    data.bones = vec![
        BoneData {
            index: 0,
            name: "root".to_string(),
            parent: None,
            length: 0.0,
            x: 0.0,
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
        BoneData {
            index: 1,
            name: "child".to_string(),
            parent: Some(0),
            length: 0.0,
            x: 0.0,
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
    data.rebuild_indices();
    let data = Arc::new(data);

    let animation = make_animation(
        "inherit",
        1.0,
        vec![Timeline::Bone(BoneTimeline::Inherit(InheritTimeline {
            bone_index: 1,
            frames: vec![InheritFrame {
                time: 0.0,
                inherit: Inherit::NoScaleOrReflection,
            }],
        }))],
    );

    let mut skeleton = Skeleton::new(data);
    skeleton.setup_pose();
    animation.apply(
        &mut skeleton,
        0.0,
        0.0,
        false,
        None,
        1.0,
        MixFrom::Current,
        false,
        false,
        false,
    );

    assert_eq!(skeleton.bones[0].inherit(), Inherit::Normal);
    assert_eq!(skeleton.bones[1].inherit(), Inherit::NoScaleOrReflection);
}

#[test]
fn inherit_timeline_out_restores_setup_for_first_and_setup_blends() {
    let data = skeleton_data_with_root(0.0, 0.0, 0.0);
    let mut skeleton = Skeleton::new(data);
    skeleton.bones[0].set_inherit(Inherit::OnlyTranslation);

    let timeline = Timeline::Bone(BoneTimeline::Inherit(InheritTimeline {
        bone_index: 0,
        frames: vec![InheritFrame {
            time: 0.0,
            inherit: Inherit::NoScaleOrReflection,
        }],
    }));

    apply_timeline(
        &timeline,
        &mut skeleton,
        ApplyContext {
            last_time: 0.0,
            time: 0.5,
            alpha: 1.0,
            from: MixFrom::First,
            add: false,
            out: true,
            applied_pose: false,
        },
        None,
    );
    assert_eq!(skeleton.bones[0].inherit(), Inherit::Normal);

    skeleton.bones[0].set_inherit(Inherit::OnlyTranslation);
    apply_timeline(
        &timeline,
        &mut skeleton,
        ApplyContext {
            last_time: 0.0,
            time: 0.5,
            alpha: 1.0,
            from: MixFrom::Setup,
            add: false,
            out: true,
            applied_pose: false,
        },
        None,
    );
    assert_eq!(skeleton.bones[0].inherit(), Inherit::Normal);
}

#[test]
fn inherit_timeline_mix_out_restores_setup_for_first_and_setup_modes() {
    let mut data = SkeletonData::new_with_id(SkeletonDataId::next());
    data.bones = vec![BoneData {
        index: 0,
        name: "root".to_string(),
        parent: None,
        length: 0.0,
        x: 0.0,
        y: 0.0,
        rotation: 0.0,
        scale_x: 2.0,
        scale_y: 4.0,
        shear_x: 0.0,
        shear_y: 0.0,
        inherit: Inherit::NoScaleOrReflection,
        skin_required: false,
        ..Default::default()
    }];
    data.rebuild_indices();
    let data = Arc::new(data);

    let animation = make_animation(
        "inherit",
        1.0,
        vec![Timeline::Bone(BoneTimeline::Inherit(InheritTimeline {
            bone_index: 0,
            frames: vec![InheritFrame {
                time: 0.0,
                inherit: Inherit::OnlyTranslation,
            }],
        }))],
    );

    let mut skeleton = Skeleton::new(data);
    skeleton.setup_pose();

    animation.apply(
        &mut skeleton,
        0.0,
        0.0,
        false,
        None,
        1.0,
        MixFrom::First,
        false,
        false,
        false,
    );
    assert_eq!(skeleton.bones[0].inherit(), Inherit::OnlyTranslation);

    animation.apply(
        &mut skeleton,
        0.0,
        0.0,
        false,
        None,
        1.0,
        MixFrom::Current,
        false,
        false,
        false,
    );
    assert_eq!(skeleton.bones[0].inherit(), Inherit::OnlyTranslation);

    animation.apply(
        &mut skeleton,
        0.0,
        0.0,
        false,
        None,
        1.0,
        MixFrom::Setup,
        false,
        false,
        false,
    );
    assert_eq!(skeleton.bones[0].inherit(), Inherit::OnlyTranslation);
}

#[test]
fn looping_wraps_time_by_duration() {
    let data = skeleton_data_with_root(1.0, 0.0, 0.0);
    let mut skeleton = Skeleton::new(data);

    let animation = make_animation(
        "a",
        1.0,
        vec![Timeline::Bone(BoneTimeline::Translate(TranslateTimeline {
            bone_index: 0,
            frames: vec![
                Vec2Frame {
                    time: 0.0,
                    x: 0.0,
                    y: 0.0,
                    curve: [Curve::Linear; 2],
                },
                Vec2Frame {
                    time: 1.0,
                    x: 10.0,
                    y: 0.0,
                    curve: [Curve::Linear; 2],
                },
            ],
        }))],
    );

    animation.apply(
        &mut skeleton,
        0.0,
        1.25,
        true,
        None,
        1.0,
        MixFrom::Current,
        false,
        false,
        false,
    );
    assert_approx(skeleton.bones[0].x(), 3.5);
}

#[test]
fn setup_blend_uses_setup_as_base() {
    let data = skeleton_data_with_root(2.0, 0.0, 0.0);
    let mut skeleton = Skeleton::new(data);
    skeleton.bones[0].set_x(100.0);

    let animation = make_animation(
        "a",
        1.0,
        vec![Timeline::Bone(BoneTimeline::Translate(TranslateTimeline {
            bone_index: 0,
            frames: vec![Vec2Frame {
                time: 0.0,
                x: 10.0,
                y: 0.0,
                curve: [Curve::Linear; 2],
            }],
        }))],
    );

    animation.apply(
        &mut skeleton,
        0.0,
        0.0,
        false,
        None,
        0.5,
        MixFrom::Setup,
        false,
        false,
        false,
    );
    assert_approx(skeleton.bones[0].x(), 7.0);
}

#[test]
fn scale_timeline_applies() {
    let data = skeleton_data_with_root(0.0, 0.0, 0.0);
    let mut skeleton = Skeleton::new(data);

    let animation = make_animation(
        "a",
        1.0,
        vec![Timeline::Bone(BoneTimeline::Scale(ScaleTimeline {
            bone_index: 0,
            frames: vec![
                Vec2Frame {
                    time: 0.0,
                    x: 1.0,
                    y: 1.0,
                    curve: [Curve::Linear; 2],
                },
                Vec2Frame {
                    time: 1.0,
                    x: 3.0,
                    y: 5.0,
                    curve: [Curve::Linear; 2],
                },
            ],
        }))],
    );

    animation.apply(
        &mut skeleton,
        0.0,
        0.25,
        false,
        None,
        1.0,
        MixFrom::Current,
        false,
        false,
        false,
    );
    assert_approx(skeleton.bones[0].scale_x(), 3.0);
    assert_approx(skeleton.bones[0].scale_y(), 8.0);
}

#[test]
fn stepped_curve_holds_previous_value() {
    let data = skeleton_data_with_root(0.0, 0.0, 0.0);
    let mut skeleton = Skeleton::new(data);

    let animation = make_animation(
        "a",
        1.0,
        vec![Timeline::Bone(BoneTimeline::Translate(TranslateTimeline {
            bone_index: 0,
            frames: vec![
                Vec2Frame {
                    time: 0.0,
                    x: 0.0,
                    y: 0.0,
                    curve: [Curve::Stepped; 2],
                },
                Vec2Frame {
                    time: 1.0,
                    x: 10.0,
                    y: 0.0,
                    curve: [Curve::Linear; 2],
                },
            ],
        }))],
    );

    animation.apply(
        &mut skeleton,
        0.0,
        0.5,
        false,
        None,
        1.0,
        MixFrom::Current,
        false,
        false,
        false,
    );
    assert_approx(skeleton.bones[0].x(), 0.0);
}

#[test]
fn shear_timeline_applies_to_bone() {
    let data = skeleton_data_with_root(0.0, 0.0, 0.0);
    let mut skeleton = Skeleton::new(data);

    let animation = make_animation(
        "a",
        1.0,
        vec![Timeline::Bone(BoneTimeline::Shear(ShearTimeline {
            bone_index: 0,
            frames: vec![
                Vec2Frame {
                    time: 0.0,
                    x: 0.0,
                    y: 0.0,
                    curve: [Curve::Linear; 2],
                },
                Vec2Frame {
                    time: 1.0,
                    x: 10.0,
                    y: 20.0,
                    curve: [Curve::Linear; 2],
                },
            ],
        }))],
    );

    animation.apply(
        &mut skeleton,
        0.0,
        0.5,
        false,
        None,
        1.0,
        MixFrom::Current,
        false,
        false,
        false,
    );
    assert_approx(skeleton.bones[0].shear_x(), 5.0);
    assert_approx(skeleton.bones[0].shear_y(), 10.0);
}

#[test]
fn bezier_curve_interpolates_in_value_space() {
    let data = skeleton_data_with_root(0.0, 0.0, 0.0);
    let mut skeleton = Skeleton::new(data);

    // When x control points are at 1/3 and 2/3 of the segment, x(t) becomes linear.
    // With value1=0, value2=10 and cy1=cy2=0, then y(t)=10*t^3, so y(0.5)=1.25.
    let animation = make_animation(
        "a",
        1.0,
        vec![Timeline::Bone(BoneTimeline::Translate(TranslateTimeline {
            bone_index: 0,
            frames: vec![
                Vec2Frame {
                    time: 0.0,
                    x: 0.0,
                    y: 0.0,
                    curve: [
                        Curve::Bezier {
                            cx1: 1.0 / 3.0,
                            cy1: 0.0,
                            cx2: 2.0 / 3.0,
                            cy2: 0.0,
                        },
                        Curve::Linear,
                    ],
                },
                Vec2Frame {
                    time: 1.0,
                    x: 10.0,
                    y: 0.0,
                    curve: [Curve::Linear; 2],
                },
            ],
        }))],
    );

    animation.apply(
        &mut skeleton,
        0.0,
        0.5,
        false,
        None,
        1.0,
        MixFrom::Current,
        false,
        false,
        false,
    );
    assert_approx(skeleton.bones[0].x(), 1.25);
}

#[test]
fn animation_from_timelines_preserves_order_and_computes_indices() {
    let animation = make_animation(
        "order",
        0.0,
        vec![
            Timeline::Bone(BoneTimeline::Rotate(RotateTimeline {
                bone_index: 0,
                frames: vec![RotateFrame {
                    time: 0.0,
                    angle: 0.0,
                    curve: Curve::Linear,
                }],
            })),
            Timeline::SlotAttachment(AttachmentTimeline {
                slot_index: 0,
                frames: vec![AttachmentFrame {
                    time: 0.0,
                    name: None,
                }],
            }),
            Timeline::DrawOrder(DrawOrderTimeline { frames: Vec::new() }),
            Timeline::DrawOrderFolder(DrawOrderFolderTimeline::new(vec![0], Vec::new())),
        ],
    );

    assert_eq!(animation.timelines().len(), 4);
    assert!(matches!(
        animation.timelines()[0],
        Timeline::Bone(BoneTimeline::Rotate(_))
    ));
    assert!(matches!(
        animation.timelines()[1],
        Timeline::SlotAttachment(_)
    ));
    assert!(matches!(animation.timelines()[2], Timeline::DrawOrder(_)));
    assert!(matches!(
        animation.timelines()[3],
        Timeline::DrawOrderFolder(_)
    ));
    assert!(animation.has_draw_order());
    assert_eq!(animation.bones(), &[0]);
}

#[cfg(feature = "json")]
#[test]
fn physics_timelines_ignore_nonfinite_intervals_and_invalid_mass_reciprocals() {
    let data = SkeletonData::from_json_str(r#"{"bones":[{"name":"root"}],"constraints":[{"type":"physics","name":"spring","bone":"root","x":1}]}"#).unwrap();
    let mut skeleton = Skeleton::new(data);
    let reset = Timeline::PhysicsReset(crate::PhysicsConstraintResetTimeline {
        constraint_index: 0,
        frames: vec![0.2, 0.8],
    });
    let ctx = ApplyContext {
        last_time: 0.7,
        time: 0.1,
        alpha: 1.0,
        from: MixFrom::Setup,
        add: false,
        out: false,
        applied_pose: false,
    };
    skeleton.physics_constraints[0].reset = false;
    for last_time in [f32::INFINITY, f32::NEG_INFINITY, f32::NAN] {
        apply_timeline(
            &reset,
            &mut skeleton,
            ApplyContext { last_time, ..ctx },
            None,
        );
        assert!(!skeleton.physics_constraints[0].reset);
    }
    apply_timeline(&reset, &mut skeleton, ctx, None);
    assert!(skeleton.physics_constraints[0].reset);
    skeleton.physics_constraints[0].pose_mut().mass_inverse = 0.5;
    for value in [0.0, -1.0, f32::NAN, f32::INFINITY, f32::from_bits(1), 4.0] {
        let timeline = Timeline::PhysicsConstraint(crate::PhysicsConstraintTimeline::Mass(
            crate::PhysicsConstraintFloatTimeline {
                constraint_index: 0,
                frames: vec![crate::FloatFrame {
                    time: 0.0,
                    value,
                    curve: Curve::Linear,
                }],
            },
        ));
        apply_timeline(&timeline, &mut skeleton, ctx, None);
        assert_eq!(
            skeleton.physics_constraints[0].pose().mass_inverse,
            if value == 4.0 { 0.25 } else { 0.5 }
        );
    }
}
