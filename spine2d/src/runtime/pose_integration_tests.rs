use crate::model::SkeletonDataId;
use crate::runtime::{AnimationState, AnimationStateData};
use crate::{
    Animation, BoneData, BoneTimeline, Curve, Inherit, RotateFrame, RotateTimeline, SkeletonData,
    Timeline, TranslateTimeline, Vec2Frame,
};
use std::sync::Arc;

fn assert_approx(actual: f32, expected: f32) {
    let diff = (actual - expected).abs();
    assert!(
        diff <= 1.0e-6,
        "expected {expected}, got {actual} (diff {diff})"
    );
}

fn single_bone_skeleton_data(
    root_x: f32,
    animations: Vec<(String, f32, Vec<Timeline>)>,
) -> Arc<SkeletonData> {
    let id = SkeletonDataId::next();
    let mut data = SkeletonData::new_with_id(id);
    data.bones = vec![BoneData {
        index: 0,
        name: "root".to_string(),
        parent: None,
        length: 0.0,
        x: root_x,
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
    data.animations = animations
        .into_iter()
        .map(|(name, duration, timelines)| {
            Arc::new(Animation::from_timelines(
                name,
                duration,
                Animation::DEFAULT_COLOR,
                timelines,
                Vec::new(),
                Some(id),
            ))
        })
        .collect();
    data.rebuild_indices();
    Arc::new(data)
}

#[test]
fn animation_state_apply_drives_skeleton_pose() {
    let skeleton_data = single_bone_skeleton_data(
        2.0,
        vec![(
            "move".to_string(),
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
        )],
    );

    let mut state = AnimationState::new(AnimationStateData::new(skeleton_data.clone()));
    let mut skeleton = crate::Skeleton::new(skeleton_data);

    state.set_animation(0, "move", false).unwrap();
    state.update(0.5);
    skeleton.setup_pose();
    state.apply(&mut skeleton);
    skeleton.update_world_transform(crate::Physics::None);

    assert_approx(skeleton.bones[0].x(), 7.0);
    assert_approx(skeleton.bones[0].world_x, 7.0);
}

#[test]
fn animation_state_mixes_pose_between_entries() {
    let skeleton_data = single_bone_skeleton_data(
        0.0,
        vec![
            (
                "a".to_string(),
                0.0,
                vec![Timeline::Bone(BoneTimeline::Translate(TranslateTimeline {
                    bone_index: 0,
                    frames: vec![Vec2Frame {
                        time: 0.0,
                        x: 10.0,
                        y: 0.0,
                        curve: [Curve::Linear; 2],
                    }],
                }))],
            ),
            (
                "b".to_string(),
                0.0,
                vec![Timeline::Bone(BoneTimeline::Translate(TranslateTimeline {
                    bone_index: 0,
                    frames: vec![Vec2Frame {
                        time: 0.0,
                        x: 20.0,
                        y: 0.0,
                        curve: [Curve::Linear; 2],
                    }],
                }))],
            ),
        ],
    );

    let mut data = AnimationStateData::new(skeleton_data.clone());
    data.set_mix("a", "b", 1.0).unwrap();

    let mut state = AnimationState::new(data);
    let mut skeleton = crate::Skeleton::new(skeleton_data);

    state.set_animation(0, "a", false).unwrap();
    state.update(0.0);
    skeleton.setup_pose();
    state.apply(&mut skeleton);
    assert_approx(skeleton.bones[0].x(), 10.0);

    state.set_animation(0, "b", false).unwrap();
    state.update(0.5);
    skeleton.setup_pose();
    state.apply(&mut skeleton);
    assert_approx(skeleton.bones[0].x(), 15.0);
}

#[test]
fn track_entry_shortest_rotation_disables_rotation_accumulator() {
    fn run_case(shortest_rotation: bool) -> f32 {
        let skeleton_data = single_bone_skeleton_data(
            0.0,
            vec![(
                "spin".to_string(),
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
            )],
        );

        let mut state = AnimationState::new(AnimationStateData::new(skeleton_data.clone()));
        let mut skeleton = crate::Skeleton::new(skeleton_data);
        skeleton.setup_pose();

        let entry = state.set_animation(0, "spin", false).unwrap();
        entry.set_alpha(&mut state, 0.5);
        entry.set_shortest_rotation(&mut state, shortest_rotation);

        state.update(0.0);
        state.apply(&mut skeleton);
        assert_approx(skeleton.bones[0].rotation(), 85.0);

        state.update(1.0);
        state.apply(&mut skeleton);
        skeleton.bones[0].rotation()
    }

    assert_approx(run_case(false), 95.0);
    assert_approx(run_case(true), -85.0);
}

#[test]
fn track_entry_reverse_samples_from_animation_end() {
    let skeleton_data = single_bone_skeleton_data(
        0.0,
        vec![(
            "move".to_string(),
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
        )],
    );

    let mut state = AnimationState::new(AnimationStateData::new(skeleton_data.clone()));
    let mut skeleton = crate::Skeleton::new(skeleton_data);
    skeleton.setup_pose();

    let entry = state.set_animation(0, "move", false).unwrap();
    entry.set_reverse(&mut state, true);

    state.update(0.25);
    state.apply(&mut skeleton);

    // Reverse uses applyTime = duration - animationTime, so 0.25 samples at 0.75.
    assert_approx(skeleton.bones[0].x(), 7.5);
}
