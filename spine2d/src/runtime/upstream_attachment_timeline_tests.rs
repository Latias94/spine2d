use crate::model::{IdAllocator, SkeletonDataId};
use crate::runtime::{AnimationState, AnimationStateData};
use crate::{
    Animation, AttachmentData, AttachmentFrame, AttachmentTimeline, BlendMode, BoneData,
    RegionAttachmentData, SequenceDef, Skeleton, SkeletonData, SkinData, SlotData, Timeline,
};
use indexmap::IndexMap;
use std::sync::Arc;

fn build_data() -> Arc<SkeletonData> {
    let skeleton_id = SkeletonDataId::next();
    let mut ids = IdAllocator::new();

    let bones = vec![BoneData {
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
        inherit: Default::default(),
        skin_required: false,
        ..Default::default()
    }];

    let slots = vec![SlotData {
        index: 0,
        name: "slot".to_string(),
        bone: 0,
        attachment: None,
        setup_pose: crate::SlotSetupPose::default(),
        blend: BlendMode::Normal,
        ..Default::default()
    }];

    let animation = Arc::new(Animation::from_timelines(
        "animation".to_string(),
        1.0,
        crate::Animation::DEFAULT_COLOR,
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
        Vec::new(),
        Some(skeleton_id),
    ));

    let mut attachments = vec![IndexMap::new()];
    for name in ["attachment1", "attachment2"] {
        let aid = ids.next_attachment_id();
        attachments[0].insert(
            name.to_string(),
            Arc::new(AttachmentData::Region(RegionAttachmentData {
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
            })),
        );
    }
    let mut default_skin = SkinData::for_skeleton("default", skeleton_id);
    default_skin.attachments = attachments;

    let mut data = SkeletonData::new_with_id(skeleton_id);
    data.bones = bones;
    data.slots = slots;
    data.skins = vec![default_skin];
    data.default_skin = Some(0);
    data.animations = vec![animation];
    data.rebuild_indices();
    Arc::new(data)
}

#[test]
fn attachment_timeline_libgdx_upstream_tests() {
    let data = build_data();
    let mut skeleton = Skeleton::new(data.clone());

    let state_data = AnimationStateData::new(data);
    let mut state = AnimationState::new(state_data);

    state.set_animation(0, "animation", true).unwrap();

    let mut test_step = |delta: f32, expected: &str| {
        state.update(delta);
        state.apply(&mut skeleton);
        assert_eq!(skeleton.slots[0].attachment_name(), Some(expected));
    };

    test_step(0.0, "attachment1");
    test_step(0.0, "attachment1");
    test_step(0.25, "attachment1");
    test_step(0.0, "attachment1");
    test_step(0.25, "attachment2");
    test_step(0.25, "attachment2");
}
