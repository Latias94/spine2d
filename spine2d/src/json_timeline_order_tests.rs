use crate::{
    Animation, AttachmentTimeline, BoneTimeline, DrawOrderTimeline, Event, EventData,
    EventTimeline, SkeletonData, Timeline,
};
use std::sync::Arc;

#[test]
fn json_animation_preserves_object_order_in_timelines() {
    let json = r#"
    {
      "bones": [{"name": "root"}],
      "slots": [{"name": "slot", "bone": "root"}],
      "animations": {
        "mix": {
          "slots": {
            "slot": {
              "attachment": [
                {"time": 0.0, "name": "a"}
              ],
              "rgba": [
                {"time": 0.0, "color": "FFFFFFFF"}
              ]
            }
          },
          "bones": {
            "root": {
              "translate": [
                {"time": 0.0, "x": 1.0, "y": 2.0}
              ],
              "rotate": [
                {"time": 0.0, "value": 3.0}
              ]
            }
          },
          "drawOrder": [
            {"time": 0.0}
          ]
        }
      }
    }
    "#;

    let data = SkeletonData::from_json_str(json).expect("parse json");
    let animation = data.find_animation("mix").expect("animation exists");
    let labels: Vec<&str> = animation
        .timelines()
        .iter()
        .map(|tl| match tl {
            Timeline::SlotAttachment(_) => "SlotAttachment",
            Timeline::SlotColor(_) => "SlotColor",
            Timeline::Bone(BoneTimeline::Translate(_)) => "BoneTranslate",
            Timeline::Bone(BoneTimeline::Rotate(_)) => "BoneRotate",
            Timeline::DrawOrder(_) => "DrawOrder",
            _ => "Other",
        })
        .collect();
    assert_eq!(
        labels,
        vec![
            "SlotAttachment",
            "SlotColor",
            "BoneTranslate",
            "BoneRotate",
            "DrawOrder",
        ]
    );
}

#[test]
fn animation_from_timelines_exposes_unified_cpp_order() {
    let animation = Animation::from_timelines(
        "mix",
        0.0,
        Animation::DEFAULT_COLOR,
        vec![
            Timeline::SlotAttachment(AttachmentTimeline {
                slot_index: 0,
                frames: Vec::new(),
            }),
            Timeline::DrawOrder(DrawOrderTimeline { frames: Vec::new() }),
            Timeline::Event(EventTimeline::from_events(vec![Event::new(
                0.0,
                Arc::new(EventData::new("hit")),
            )])),
        ],
        Vec::new(),
        None,
    );

    let labels = animation
        .timelines()
        .iter()
        .map(|timeline| match timeline {
            Timeline::SlotAttachment(_) => "SlotAttachment",
            Timeline::DrawOrder(_) => "DrawOrder",
            Timeline::Event(_) => "Event",
            _ => "Other",
        })
        .collect::<Vec<_>>();

    assert_eq!(labels, vec!["SlotAttachment", "DrawOrder", "Event"]);
    assert!(animation.has_draw_order());
    assert_eq!(animation.event_timeline_indices(), &[2]);
}
