use crate::{SkeletonData, Timeline};

#[test]
fn json_events_parse_defaults_and_key_overrides() {
    let json = r#"
{
  "skeleton": { "spine": "4.3.00" },
  "bones": [ { "name": "root" } ],
  "events": {
    "e": { "int": 7, "float": 1.5, "string": "setup", "audio": "sound.ogg", "volume": 0.25, "balance": -0.5 },
    "silent": { "int": 1, "volume": 0.5, "balance": 0.9 }
  },
  "animations": {
    "a": {
      "events": [
        { "time": 0.5, "name": "e" },
        { "time": 1.0, "name": "e", "int": 9, "float": 2.0, "string": "key", "volume": 0.8, "balance": -0.2 },
        { "time": 1.5, "name": "silent", "volume": 0.2, "balance": -0.1 }
      ]
    }
  }
}
"#;

    let data = SkeletonData::from_json_str(json).expect("parse");

    let e = data.find_event("e").expect("event data e");
    let setup = e.setup_pose();
    assert_eq!(setup.int_value(), 7);
    assert!((setup.float_value() - 1.5).abs() < 1e-6);
    assert_eq!(setup.string(), "setup");
    assert_eq!(e.audio_path(), "sound.ogg");
    assert!((setup.volume() - 0.25).abs() < 1e-6);
    assert!((setup.balance() + 0.5).abs() < 1e-6);

    // Match spine-cpp SkeletonJson: volume/balance are only parsed when audioPath is present.
    let silent = data.find_event("silent").expect("event data silent");
    let silent_setup = silent.setup_pose();
    assert_eq!(silent.audio_path(), "");
    assert!((silent_setup.volume() - 0.0).abs() < 1e-6);
    assert!((silent_setup.balance() - 0.0).abs() < 1e-6);

    let anim = data.find_animation("a").expect("animation a");
    let timeline = anim
        .timelines()
        .iter()
        .find_map(|t| match t {
            Timeline::Event(ev) => Some(ev),
            _ => None,
        })
        .expect("event timeline");
    let events = timeline.events();
    assert_eq!(events.len(), 3);

    // First key: int/float/string/volume/balance use EventData setup defaults.
    let ev0 = &events[0];
    assert!((ev0.time() - 0.5).abs() < 1e-6);
    assert_eq!(ev0.data().name(), "e");
    assert_eq!(ev0.int_value(), 7);
    assert!((ev0.float_value() - 1.5).abs() < 1e-6);
    assert_eq!(ev0.string(), "setup");
    assert_eq!(ev0.data().audio_path(), "sound.ogg");
    assert!((ev0.volume() - 0.25).abs() < 1e-6);
    assert!((ev0.balance() + 0.5).abs() < 1e-6);

    // Second key: overrides.
    let ev1 = &events[1];
    assert!((ev1.time() - 1.0).abs() < 1e-6);
    assert_eq!(ev1.int_value(), 9);
    assert!((ev1.float_value() - 2.0).abs() < 1e-6);
    assert_eq!(ev1.string(), "key");
    assert!((ev1.volume() - 0.8).abs() < 1e-6);
    assert!((ev1.balance() + 0.2).abs() < 1e-6);

    // No-audio events ignore per-key volume/balance.
    let ev2 = &events[2];
    assert_eq!(ev2.data().name(), "silent");
    assert_eq!(ev2.data().audio_path(), "");
    assert!((ev2.volume() - 0.0).abs() < 1e-6);
    assert!((ev2.balance() - 0.0).abs() < 1e-6);
}

#[test]
fn json_events_keep_file_order_for_same_time() {
    // Upstream runtimes preserve file order for all event keys.
    let json = r#"
{
  "skeleton": { "spine": "4.3.00" },
  "bones": [ { "name": "root" } ],
  "events": {
    "a": { "string": "A" },
    "b": { "string": "B" }
  },
  "animations": {
    "anim": {
      "events": [
        { "time": 0.5, "name": "b" },
        { "time": 0.5, "name": "a" }
      ]
    }
  }
}
"#;

    let data = SkeletonData::from_json_str(json).expect("parse");
    let anim = data.find_animation("anim").expect("animation");
    let timeline = anim
        .timelines()
        .iter()
        .find_map(|t| match t {
            Timeline::Event(ev) => Some(ev),
            _ => None,
        })
        .expect("event timeline");
    let events = timeline.events();
    assert_eq!(events.len(), 2);
    assert_eq!(events[0].data().name(), "b");
    assert_eq!(events[1].data().name(), "a");
}

#[test]
fn json_audio_event_default_volume_matches_spine_cpp() {
    let json = r#"
{
  "skeleton": { "spine": "4.3.00" },
  "bones": [ { "name": "root" } ],
  "events": {
    "audio": { "audio": "sound.ogg" }
  },
  "animations": {
    "anim": {
      "events": [
        { "time": 0.25, "name": "audio" }
      ]
    }
  }
}
"#;

    let data = SkeletonData::from_json_str(json).expect("parse");
    let event_data = data.find_event("audio").expect("event data");
    assert_eq!(event_data.audio_path(), "sound.ogg");
    assert!((event_data.setup_pose().volume() - 1.0).abs() < 1e-6);
    assert!((event_data.setup_pose().balance() - 0.0).abs() < 1e-6);

    let event = &data
        .find_animation("anim")
        .expect("animation")
        .timelines()
        .iter()
        .find_map(|t| match t {
            Timeline::Event(ev) => Some(ev),
            _ => None,
        })
        .expect("event timeline")
        .events()[0];

    assert!((event.volume() - 1.0).abs() < 1e-6);
    assert!((event.balance() - 0.0).abs() < 1e-6);
}
