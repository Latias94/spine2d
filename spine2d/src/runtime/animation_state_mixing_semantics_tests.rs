use crate::model::SkeletonDataId;
use crate::runtime::{AnimationState, AnimationStateData};
use crate::{
    Animation, AttachmentData, AttachmentFrame, AttachmentTimeline, BlendMode, BoneData,
    BoneTimeline, Curve, DrawOrderFolderFrame, DrawOrderFolderTimeline, DrawOrderFrame,
    DrawOrderTimeline, Inherit, MixFrom, RegionAttachmentData, SequenceDef, Skeleton, SkeletonData,
    SkinData, SlotData, Timeline, TranslateTimeline, Vec2Frame,
};
use std::sync::Arc;

fn assert_approx(actual: f32, expected: f32) {
    let diff = (actual - expected).abs();
    assert!(
        diff <= 1.0e-6,
        "expected {expected}, got {actual} (diff {diff})"
    );
}

fn base_skeleton_data() -> SkeletonData {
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
    data
}

fn finish_data(mut data: SkeletonData) -> Arc<SkeletonData> {
    data.rebuild_indices();
    Arc::new(data)
}

fn region_att(id: u32, name: &str) -> AttachmentData {
    AttachmentData::Region(RegionAttachmentData {
        attachment_id: id,
        timeline_attachment_id: id,
        name: name.to_string(),
        path: format!("{name}.png"),
        sequence: SequenceDef::default_single(id),
        color: [1.0, 1.0, 1.0, 1.0],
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

fn set_named_default_skin(data: &mut SkeletonData) {
    data.rebuild_indices();
    let default_skin = data.find_skin(SkeletonData::DEFAULT_SKIN_NAME).cloned();
    data.set_default_skin(default_skin.as_ref());
}

fn additive_path_physics_json() -> String {
    r#"
{
  "skeleton": { "spine": "4.3.00" },
  "bones": [
    { "name": "root" },
    { "name": "b", "parent": "root" }
  ],
  "slots": [
    { "name": "pathSlot", "bone": "root", "attachment": "p" }
  ],
  "skins": {
    "default": {
      "pathSlot": {
        "p": {
          "type": "path",
          "vertexCount": 3,
          "vertices": [ 0, 0, 10, 0, 20, 0 ],
          "lengths": [ 20 ],
          "closed": false,
          "constantSpeed": true
        }
      }
    }
  },
  "path": [
    {
      "name": "pc",
      "bones": ["b"],
      "target": "pathSlot",
      "positionMode": "percent",
      "spacingMode": "length",
      "rotateMode": "tangent",
      "position": 0,
      "spacing": 0,
      "mixRotate": 0,
      "mixX": 0,
      "mixY": 0
    }
  ],
  "physics": [
    { "name": "p0", "bone": "b", "wind": 0 },
    { "name": "p1", "bone": "b", "inertia": 0.2 }
  ],
  "animations": {
    "base": {
      "path": {
        "pc": {
          "position": [
            { "time": 0.0, "value": 10.0 },
            { "time": 1.0, "value": 10.0 }
          ],
          "spacing": [
            { "time": 0.0, "value": 6.0 },
            { "time": 1.0, "value": 6.0 }
          ],
          "mix": [
            { "time": 0.0, "mixRotate": 0.25, "mixX": 0.25, "mixY": 0.25 },
            { "time": 1.0, "mixRotate": 0.25, "mixX": 0.25, "mixY": 0.25 }
          ]
        }
      },
      "physics": {
        "p0": {
          "wind": [
            { "time": 0.0, "value": 5.0 },
            { "time": 1.0, "value": 5.0 }
          ]
        },
        "p1": {
          "inertia": [
            { "time": 0.0, "value": 0.4 },
            { "time": 1.0, "value": 0.4 }
          ]
        }
      }
    },
    "overlay": {
      "path": {
        "pc": {
          "position": [
            { "time": 0.0, "value": 3.0 },
            { "time": 1.0, "value": 3.0 }
          ],
          "spacing": [
            { "time": 0.0, "value": 2.0 },
            { "time": 1.0, "value": 2.0 }
          ],
          "mix": [
            { "time": 0.0, "mixRotate": 0.5, "mixX": 0.5, "mixY": 0.5 },
            { "time": 1.0, "mixRotate": 0.5, "mixX": 0.5, "mixY": 0.5 }
          ]
        }
      },
      "physics": {
        "p0": {
          "wind": [
            { "time": 0.0, "value": 2.0 },
            { "time": 1.0, "value": 2.0 }
          ]
        },
        "p1": {
          "inertia": [
            { "time": 0.0, "value": 0.8 },
            { "time": 1.0, "value": 0.8 }
          ]
        }
      }
    }
  }
}
"#
    .to_string()
}

fn translate_animation(name: &str, x: f32) -> Arc<Animation> {
    Arc::new(Animation::from_timelines(
        name.to_string(),
        0.0,
        Animation::DEFAULT_COLOR,
        vec![Timeline::Bone(BoneTimeline::Translate(TranslateTimeline {
            bone_index: 0,
            frames: vec![Vec2Frame {
                time: 0.0,
                x,
                y: 0.0,
                curve: [Curve::Linear; 2],
            }],
        }))],
        Vec::new(),
        None,
    ))
}

fn empty_test_animation(name: &str) -> Arc<Animation> {
    Arc::new(Animation::new(name))
}

fn additive_mix_out_x(additive: bool) -> f32 {
    let mut data = base_skeleton_data();
    data.animations = vec![
        translate_animation("base", 0.0),
        translate_animation("from", 10.0),
        empty_test_animation("to"),
    ];
    let data = finish_data(data);

    let mut state_data = AnimationStateData::new(data.clone());
    state_data.set_mix("from", "to", 1.0).unwrap();
    let mut state = AnimationState::new(state_data);
    let mut skeleton = Skeleton::new(data);

    state.set_animation(0, "base", false).unwrap();
    state.set_animation(1, "from", false).unwrap();
    skeleton.setup_pose();
    state.apply(&mut skeleton);

    let to = state.set_animation(1, "to", false).unwrap();
    to.set_additive(&mut state, additive);
    state.update(0.5);

    skeleton.setup_pose();
    state.apply(&mut skeleton);
    skeleton.bones[0].x()
}

fn setup_two_track_translate_state(
    overlay_alpha: f32,
    overlay_additive: bool,
) -> (AnimationState, Skeleton) {
    let anim_base = translate_animation("base", 10.0);
    let anim_overlay = translate_animation("overlay", 3.0);

    let mut data = base_skeleton_data();
    data.animations = vec![anim_base, anim_overlay];
    let data = finish_data(data);

    let mut state = AnimationState::new(AnimationStateData::new(data.clone()));
    let skeleton = Skeleton::new(data);

    state.set_animation(0, "base", false).unwrap();
    let overlay = state.set_animation(1, "overlay", false).unwrap();
    overlay.set_alpha(&mut state, overlay_alpha);
    overlay.set_additive(&mut state, overlay_additive);

    (state, skeleton)
}

fn setup_additive_path_physics_state() -> (AnimationState, Skeleton) {
    let data = SkeletonData::from_json_str(&additive_path_physics_json()).unwrap();
    let state_data = AnimationStateData::new(data.clone());
    let mut state = AnimationState::new(state_data);
    let skeleton = Skeleton::new(data);

    state.set_animation(0, "base", false).unwrap();
    let overlay = state.set_animation(1, "overlay", false).unwrap();
    overlay.set_additive(&mut state, true);

    (state, skeleton)
}

#[test]
fn additive_next_entry_does_not_hold_outgoing_timeline() {
    assert_approx(additive_mix_out_x(false), 5.0);
    assert_approx(additive_mix_out_x(true), 5.0);
}

#[test]
fn track_entry_additive_variants_match_cpp_current_entry_pose() {
    let cases = [(false, 6.5), (true, 11.5)];

    for (additive, expected_x) in cases {
        let (mut state, mut skeleton) = setup_two_track_translate_state(0.5, additive);

        skeleton.setup_pose();
        state.apply(&mut skeleton);

        assert_approx(skeleton.bones[0].x(), expected_x);
    }
}

#[test]
fn track_entry_additive_adds_current_pose() {
    let (mut state, mut skeleton) = setup_two_track_translate_state(1.0, true);

    skeleton.setup_pose();
    state.apply(&mut skeleton);

    assert_approx(skeleton.bones[0].x(), 13.0);
}

#[test]
fn track_entry_mix_interpolation_smooth_changes_mix_percentage() {
    let anim_base = translate_animation("base", 10.0);

    let mut data = base_skeleton_data();
    data.animations = vec![anim_base];
    let data = finish_data(data);

    let mut state = AnimationState::new(AnimationStateData::new(data.clone()));
    let mut skeleton = Skeleton::new(data);

    state.set_animation(0, "base", false).unwrap();
    let fade = state.set_empty_animation(0, 1.0).unwrap();
    fade.set_mix_interpolation(&mut state, crate::runtime::MixInterpolation::Smooth);

    state.update(0.25);
    skeleton.setup_pose();
    state.apply(&mut skeleton);

    assert_approx(skeleton.bones[0].x(), 8.4375);
}

#[test]
fn track_entry_mix_interpolation_defaults_to_linear() {
    let anim_base = translate_animation("base", 10.0);

    let mut data = base_skeleton_data();
    data.animations = vec![anim_base];
    let data = finish_data(data);

    let mut state = AnimationState::new(AnimationStateData::new(data.clone()));
    let mut skeleton = Skeleton::new(data);

    state.set_animation(0, "base", false).unwrap();
    state.set_empty_animation(0, 1.0).unwrap();

    state.update(0.25);
    skeleton.setup_pose();
    state.apply(&mut skeleton);

    assert_approx(skeleton.bones[0].x(), 7.5);
}

#[test]
fn track_entry_mix_interpolation_keeps_negative_linear_mix() {
    let anim_base = translate_animation("base", 10.0);

    let mut data = base_skeleton_data();
    data.animations = vec![anim_base];
    let data = finish_data(data);

    let mut state = AnimationState::new(AnimationStateData::new(data.clone()));
    let entry = state.set_empty_animation(0, 1.0).unwrap();
    entry.set_mix_time(&mut state, -0.25);

    assert_approx(
        entry
            .entry(&state)
            .map(|entry| entry.mix_percent())
            .unwrap(),
        -0.25,
    );
}

#[test]
fn completed_hold_mix_chain_detaches_current_mixing_from() {
    let from_anim = translate_animation("from", 10.0);
    let to_anim = translate_animation("to", 20.0);

    let mut data = base_skeleton_data();
    data.animations = vec![from_anim, to_anim];
    let data = finish_data(data);

    let mut state_data = AnimationStateData::new(data.clone());
    state_data.set_mix("from", "to", 0.5).unwrap();
    let mut state = AnimationState::new(state_data);
    let mut skeleton = Skeleton::new(data);

    state.set_animation(0, "from", false).unwrap();
    skeleton.setup_pose();
    state.apply(&mut skeleton);

    let to = state.set_animation(0, "to", false).unwrap();
    state.update(0.25);
    skeleton.setup_pose();
    state.apply(&mut skeleton);
    assert!(to.mixing_from(&state).is_some());

    state.update(0.25);
    skeleton.setup_pose();
    state.apply(&mut skeleton);
    assert!(to.mixing_from(&state).is_some());

    state.update(0.0);
    assert_eq!(to.mixing_from(&state), None);
}

#[test]
fn completed_hold_mix_chain_with_negative_track_time_still_detaches() {
    let from_anim = translate_animation("from", 10.0);
    let to_anim = translate_animation("to", 20.0);

    let mut data = base_skeleton_data();
    data.animations = vec![from_anim, to_anim];
    let data = finish_data(data);

    let mut state_data = AnimationStateData::new(data.clone());
    state_data.set_mix("from", "to", 0.5).unwrap();
    let mut state = AnimationState::new(state_data);
    let mut skeleton = Skeleton::new(data);

    state.set_animation(0, "from", false).unwrap();
    skeleton.setup_pose();
    state.apply(&mut skeleton);

    let to = state.set_animation(0, "to", false).unwrap();
    to.set_time_scale(&mut state, 0.0);
    to.set_track_time(&mut state, -0.1);
    to.set_mix_time(&mut state, 0.5);

    skeleton.setup_pose();
    state.apply(&mut skeleton);

    state.update(0.0);
    skeleton.setup_pose();
    state.apply(&mut skeleton);

    assert_eq!(to.mixing_from(&state), None);
}

#[test]
fn track_entry_additive_mixes_out_as_additive() {
    let anim_base = translate_animation("base", 10.0);
    let anim_overlay = translate_animation("overlay", 3.0);

    let mut data = base_skeleton_data();
    data.animations = vec![anim_base, anim_overlay];
    let data = finish_data(data);

    let state_data = AnimationStateData::new(data.clone());
    let mut state = AnimationState::new(state_data);
    let mut skeleton = Skeleton::new(data);

    state.set_animation(0, "base", false).unwrap();
    let overlay = state.set_animation(1, "overlay", false).unwrap();
    overlay.set_additive(&mut state, true);

    state.set_empty_animation(1, 1.0).unwrap();
    state.update(0.5);

    skeleton.setup_pose();
    state.apply(&mut skeleton);

    assert_approx(skeleton.bones[0].x(), 11.5);
}

#[test]
fn additive_next_entry_does_not_hold_outgoing_numeric_timeline() {
    let anim_base = translate_animation("base", 10.0);
    let anim_overlay = translate_animation("overlay", 5.0);

    let mut data = base_skeleton_data();
    data.animations = vec![anim_base, anim_overlay];
    let data = finish_data(data);

    let mut state_data = AnimationStateData::new(data.clone());
    state_data.set_mix("base", "overlay", 1.0).unwrap();
    let mut state = AnimationState::new(state_data);
    let mut skeleton = Skeleton::new(data);

    state.set_animation(0, "base", false).unwrap();
    skeleton.setup_pose();
    state.apply(&mut skeleton);
    assert_approx(skeleton.bones[0].x(), 10.0);

    let overlay = state.set_animation(0, "overlay", false).unwrap();
    overlay.set_additive(&mut state, true);
    state.update(0.5);

    skeleton.setup_pose();
    state.apply(&mut skeleton);

    // Upstream does not hold the outgoing base timeline against an additive incoming
    // timeline, but both entries still use the half-complete mix weight.
    assert_approx(skeleton.bones[0].x(), 7.5);
}

#[test]
fn additive_path_and_physics_timelines_follow_upstream_add_rules() {
    let (mut state, mut skeleton) = setup_additive_path_physics_state();

    skeleton.setup_pose();
    state.update(0.5);
    state.apply(&mut skeleton);

    assert_approx(skeleton.path_constraints[0].position(), 13.0);
    assert_approx(skeleton.path_constraints[0].spacing(), 2.0);
    assert_approx(skeleton.path_constraints[0].mix_rotate(), 0.75);
    assert_approx(skeleton.path_constraints[0].mix_x(), 0.75);
    assert_approx(skeleton.path_constraints[0].mix_y(), 0.75);

    assert_approx(skeleton.physics_constraints[0].wind(), 7.0);
    assert_approx(skeleton.physics_constraints[1].inertia(), 0.8);
}

#[test]
fn physics_constraint_timeline_applies_negative_alpha_like_cpp() {
    let data = SkeletonData::from_json_str(&additive_path_physics_json()).unwrap();
    let anim = data.find_animation("base").unwrap();
    let mut skeleton = Skeleton::new(data.clone());

    skeleton.setup_pose();
    anim.apply(
        &mut skeleton,
        0.0,
        0.5,
        false,
        None,
        -0.5,
        MixFrom::Current,
        false,
        false,
        false,
    );

    assert_approx(skeleton.physics_constraints[0].wind(), -2.5);
    assert_approx(skeleton.physics_constraints[1].inertia(), 0.1);
}

#[test]
fn mixing_thresholds_gate_attachment_and_draw_order_from_mixing_from() {
    let anim_a = Arc::new(Animation::from_timelines(
        "a".to_string(),
        0.0,
        Animation::DEFAULT_COLOR,
        vec![
            Timeline::SlotAttachment(AttachmentTimeline {
                slot_index: 0,
                frames: vec![AttachmentFrame {
                    time: 0.0,
                    name: Some(Arc::from("A")),
                }],
            }),
            Timeline::DrawOrder(DrawOrderTimeline {
                frames: vec![DrawOrderFrame {
                    time: 0.0,
                    draw_order_to_setup_index: Some(vec![1, 0]),
                }],
            }),
        ],
        Vec::new(),
        None,
    ));

    // B does not key attachments/draw order, so A can be held via mix thresholds.
    let anim_b = empty_test_animation("b");

    let mut data = base_skeleton_data();
    data.slots = vec![
        SlotData {
            index: 0,
            name: "s0".to_string(),
            bone: 0,
            attachment: Some(Arc::from("setup0")),
            setup_pose: crate::SlotSetupPose::default(),
            blend: BlendMode::Normal,
            ..Default::default()
        },
        SlotData {
            index: 1,
            name: "s1".to_string(),
            bone: 0,
            attachment: Some(Arc::from("setup1")),
            setup_pose: crate::SlotSetupPose::default(),
            blend: BlendMode::Normal,
            ..Default::default()
        },
    ];

    let mut default_skin = SkinData::new("default");
    default_skin.set_attachment(0, "setup0", region_att(1, "setup0"));
    default_skin.set_attachment(0, "A", region_att(2, "A"));
    default_skin.set_attachment(1, "setup1", region_att(3, "setup1"));
    data.skins.push(default_skin);
    set_named_default_skin(&mut data);

    data.animations = vec![anim_a, anim_b];
    let data = finish_data(data);

    let mut state_data = AnimationStateData::new(data.clone());
    state_data.set_mix("a", "b", 1.0).unwrap();

    let mut state = AnimationState::new(state_data);
    let mut skeleton = Skeleton::new(data);

    let a = state.set_animation(0, "a", false).unwrap();
    a.set_mix_attachment_threshold(&mut state, 0.5);
    a.set_mix_draw_order_threshold(&mut state, 0.5);

    skeleton.setup_pose();
    state.apply(&mut skeleton);
    assert_eq!(skeleton.slots[0].attachment_name(), Some("A"));
    assert_eq!(skeleton.draw_order_pose(), &[1, 0]);

    state.set_animation(0, "b", false).unwrap();

    // mix=0.4: mixingFrom(A) still applies attachment/draw order.
    state.update(0.4);
    skeleton.setup_pose();
    state.apply(&mut skeleton);
    assert_eq!(skeleton.slots[0].attachment_name(), Some("A"));
    assert_eq!(skeleton.draw_order_pose(), &[1, 0]);

    // mix=0.6: mixingFrom(A) no longer applies attachment/draw order.
    state.update(0.2);
    skeleton.setup_pose();
    state.apply(&mut skeleton);
    assert_eq!(skeleton.slots[0].attachment_name(), Some("setup0"));
    assert_eq!(skeleton.draw_order_pose(), &[0, 1]);
}

#[test]
fn draw_order_current_mix_out_does_not_keep_mixing_from_alive() {
    let draw_order_anim = Arc::new(Animation::from_timelines(
        "draw".to_string(),
        0.0,
        Animation::DEFAULT_COLOR,
        vec![Timeline::DrawOrder(DrawOrderTimeline {
            frames: vec![DrawOrderFrame {
                time: 0.0,
                draw_order_to_setup_index: Some(vec![1, 0]),
            }],
        })],
        Vec::new(),
        None,
    ));

    let mut data = base_skeleton_data();
    data.slots = vec![
        SlotData {
            index: 0,
            name: "s0".to_string(),
            bone: 0,
            attachment: None,
            setup_pose: crate::SlotSetupPose::default(),
            blend: BlendMode::Normal,
            ..Default::default()
        },
        SlotData {
            index: 1,
            name: "s1".to_string(),
            bone: 0,
            attachment: None,
            setup_pose: crate::SlotSetupPose::default(),
            blend: BlendMode::Normal,
            ..Default::default()
        },
    ];
    data.animations = vec![draw_order_anim];
    let data = finish_data(data);

    let mut state = AnimationState::new(AnimationStateData::new(data.clone()));
    let mut skeleton = Skeleton::new(data);

    state.set_animation(0, "draw", true).unwrap();
    state.set_animation(1, "draw", false).unwrap();
    let empty = state.set_empty_animation(1, 0.5).unwrap();

    state.update(0.25);
    skeleton.setup_pose();
    state.apply(&mut skeleton);
    assert!(empty.mixing_from(&state).is_some());

    state.update(0.25);
    skeleton.setup_pose();
    state.apply(&mut skeleton);
    assert!(empty.mixing_from(&state).is_some());

    state.update(0.0);
    assert_eq!(empty.mixing_from(&state), None);
}

#[test]
fn draw_order_folder_applies_after_draw_order_timeline() {
    let anim_a = Arc::new(Animation::from_timelines(
        "a".to_string(),
        1.0,
        Animation::DEFAULT_COLOR,
        vec![
            Timeline::DrawOrder(DrawOrderTimeline {
                frames: vec![DrawOrderFrame {
                    time: 0.0,
                    draw_order_to_setup_index: Some(vec![2, 1, 0]),
                }],
            }),
            Timeline::DrawOrderFolder(DrawOrderFolderTimeline::new(
                vec![1, 2],
                vec![
                    DrawOrderFolderFrame {
                        time: 0.5,
                        folder_draw_order: Some(vec![1, 0]),
                    },
                    DrawOrderFolderFrame {
                        time: 1.0,
                        folder_draw_order: None,
                    },
                ],
            )),
        ],
        Vec::new(),
        None,
    ));

    let mut data = base_skeleton_data();
    data.slots = vec![
        SlotData {
            index: 0,
            name: "s0".to_string(),
            bone: 0,
            attachment: Some(Arc::from("setup0")),
            setup_pose: crate::SlotSetupPose::default(),
            blend: BlendMode::Normal,
            ..Default::default()
        },
        SlotData {
            index: 1,
            name: "s1".to_string(),
            bone: 0,
            attachment: Some(Arc::from("setup1")),
            setup_pose: crate::SlotSetupPose::default(),
            blend: BlendMode::Normal,
            ..Default::default()
        },
        SlotData {
            index: 2,
            name: "s2".to_string(),
            bone: 0,
            attachment: Some(Arc::from("setup2")),
            setup_pose: crate::SlotSetupPose::default(),
            blend: BlendMode::Normal,
            ..Default::default()
        },
    ];

    let mut default_skin = SkinData::new("default");
    default_skin.set_attachment(0, "setup0", region_att(1, "setup0"));
    default_skin.set_attachment(1, "setup1", region_att(2, "setup1"));
    default_skin.set_attachment(2, "setup2", region_att(3, "setup2"));
    data.skins.push(default_skin);
    set_named_default_skin(&mut data);
    data.animations = vec![anim_a];
    let data = finish_data(data);

    let mut state = AnimationState::new(AnimationStateData::new(data.clone()));
    let mut skeleton = Skeleton::new(data);

    state.set_animation(0, "a", false).unwrap();

    skeleton.setup_pose();
    state.apply(&mut skeleton);
    assert_eq!(skeleton.draw_order_pose(), &[1, 2, 0]);

    state.update(0.6);
    skeleton.setup_pose();
    state.apply(&mut skeleton);
    assert_eq!(skeleton.draw_order_pose(), &[2, 1, 0]);

    state.update(0.5);
    skeleton.setup_pose();
    state.apply(&mut skeleton);
    assert_eq!(skeleton.draw_order_pose(), &[1, 2, 0]);
}

#[test]
fn track0_additive_does_not_override_alpha_attachment_threshold_for_attachments() {
    let anim_a = Arc::new(Animation::from_timelines(
        "a".to_string(),
        0.0,
        Animation::DEFAULT_COLOR,
        vec![Timeline::SlotAttachment(AttachmentTimeline {
            slot_index: 0,
            frames: vec![AttachmentFrame {
                time: 0.0,
                name: Some(Arc::from("A")),
            }],
        })],
        Vec::new(),
        None,
    ));
    let anim_b = empty_test_animation("b");

    let mut data = base_skeleton_data();
    data.slots = vec![SlotData {
        index: 0,
        name: "slot".to_string(),
        bone: 0,
        attachment: Some(Arc::from("setup")),
        setup_pose: crate::SlotSetupPose::default(),
        blend: BlendMode::Normal,
        ..Default::default()
    }];

    let mut default_skin = SkinData::new("default");
    default_skin.set_attachment(0, "setup", region_att(1, "setup"));
    default_skin.set_attachment(0, "A", region_att(2, "A"));
    data.skins.push(default_skin);
    set_named_default_skin(&mut data);
    data.animations = vec![anim_a, anim_b];
    let data = finish_data(data);

    let mut state = AnimationState::new(AnimationStateData::new(data.clone()));
    let mut skeleton = Skeleton::new(data);

    let a = state.set_animation(0, "a", false).unwrap();
    a.set_alpha(&mut state, 0.5);
    a.set_alpha_attachment_threshold(&mut state, 0.6);
    a.set_additive(&mut state, true);

    skeleton.setup_pose();
    state.apply(&mut skeleton);
    assert_eq!(skeleton.slots[0].attachment_name(), Some("setup"));
}
