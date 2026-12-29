//! Animate, render, and hit-test a small Spine 4.3 rig with embedded assets.
//! Run with `cargo run -p spine2d --example quickstart --features json`.

use std::sync::Arc;
use std::thread;

use spine2d::{
    AnimationState, AnimationStateData, AnimationStateEvent, Atlas, DrawList, Error, LoadLimits,
    Physics, Skeleton, SkeletonBounds, SkeletonData, SkeletonRenderer,
};

const RIG: &str = r#"{
    "skeleton": {"spine": "4.3.00"},
    "bones": [{"name": "root"}],
    "slots": [
        {"name": "art", "bone": "root", "attachment": "tile"},
        {"name": "hitbox", "bone": "root", "attachment": "square"}
    ],
    "skins": [{"name": "default", "attachments": {
        "art": {"tile": {"type": "region", "width": 8, "height": 8}},
        "hitbox": {"square": {"type": "boundingbox", "vertexCount": 4,
            "vertices": [-3, -3, 3, -3, 3, 3, -3, 3]}}
    }}],
    "events": {"step": {}},
    "animations": {"slide": {
        "bones": {"root": {"translate": [{"x": 0}, {"time": 1, "x": 8}]}},
        "events": [{"time": 0.25, "name": "step"}]
    }}
}"#;

const ATLAS: &str = "tiles.png\nsize: 16, 16\nfilter: Linear, Linear\ntile\nbounds: 0, 0, 8, 8\n";

fn main() -> Result<(), Error> {
    let limits = LoadLimits {
        max_input_bytes: 4096,
        ..LoadLimits::default()
    };
    let data = SkeletonData::from_json_str_with_limits(RIG, 1.0, limits)?;
    let atlas = Atlas::parse_with_limits(ATLAS, &limits)?;

    // Each thread owns its pose while the loaded setup data is shared.
    let worker_data = Arc::clone(&data);
    let worker = thread::spawn(move || {
        let mut skeleton = Skeleton::new(worker_data);
        skeleton.update_world_transform(Physics::Pose);
        skeleton.bones()[0].world_x()
    });

    let mut skeleton = Skeleton::new(Arc::clone(&data));
    let mut state = AnimationState::new(AnimationStateData::new(data));

    let mut events = Vec::new();
    let mut renderer = SkeletonRenderer::new();
    let mut draws = DrawList::new();
    let mut bounds = SkeletonBounds::new();

    let dt = 0.25; // Seconds.
    let mut keyed_events = 0;
    for frame in 0..2 {
        events.clear();
        if frame == 0 {
            // Capture Start before update and apply append their events to the same buffer.
            let entry = state
                .capture_events(&mut events, |state| state.set_animation(0, "slide", false))?;
            assert_eq!(events[0].entry, entry);
            assert!(matches!(events[0].event, AnimationStateEvent::Start));
        }
        state.update_with_events(dt, &mut events);
        state.try_apply_with_events(&mut skeleton, &mut events)?;
        skeleton.update(dt * state.time_scale());
        skeleton.update_world_transform(Physics::Update);

        // Render replaces the draw list contents and retains capacity for the next frame.
        renderer.render(&skeleton, Some(&atlas), &mut draws);
        bounds.update(&skeleton, true);
        keyed_events += events
            .iter()
            .filter(|record| matches!(record.event, AnimationStateEvent::Event(_)))
            .count();
    }

    let hit = bounds.contains_point(&skeleton, 4.0, 0.0).is_some();
    let worker_x = worker.join().expect("setup-pose worker panicked");
    println!(
        "{} draw batch, {} triangles, {keyed_events} keyed event, hit at (4, 0) = {hit}, \
         worker root x = {worker_x:.1}",
        draws.draws.len(),
        draws.indices.len() / 3,
    );
    Ok(())
}
