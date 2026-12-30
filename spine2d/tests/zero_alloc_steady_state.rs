#![cfg(feature = "json")]

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::hint::black_box;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use spine2d::{
    AnimationState, AnimationStateData, Atlas, DrawList, Physics, Skeleton, SkeletonData,
    SkeletonRenderer,
};

thread_local! {
    static ALLOCATIONS: Cell<Option<usize>> = const { Cell::new(None) };
}

struct CountingAlloc;

impl CountingAlloc {
    fn record() {
        let _ = ALLOCATIONS.try_with(|count| {
            if let Some(current) = count.get() {
                count.set(Some(current + 1));
            }
        });
    }
}

// SAFETY: Every memory operation is forwarded to System with its original pointer and layout.
// The counter uses an allocation-free, const-initialized thread local.
unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        Self::record();
        // SAFETY: The caller provides a valid allocation layout.
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        Self::record();
        // SAFETY: The caller provides a valid allocation layout.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        Self::record();
        // SAFETY: The caller supplies the live allocation, its original layout, and the new size.
        unsafe { System.realloc(ptr, layout, size) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: The caller supplies the live allocation and its original layout.
        unsafe { System.dealloc(ptr, layout) };
    }
}

#[global_allocator]
static ALLOCATOR: CountingAlloc = CountingAlloc;

const SYNTHETIC_RIG: &str = r#"{
    "skeleton":{"spine":"4.3.00"},
    "bones":[{"name":"root"},{"name":"spring","parent":"root","length":4}],
    "slots":[
        {"name":"mask","bone":"root","attachment":"window"},
        {"name":"fabric","bone":"spring","attachment":"fabric"},
        {"name":"marker","bone":"root","attachment":"marker","blend":"additive"}
    ],
    "skins":{"default":{
        "mask":{"window":{"type":"clipping","end":"fabric","vertexCount":6,
            "vertices":[-3,-3, 2,-3, 2,-1, 0,-1, 0,3, -3,3]}},
        "fabric":{"fabric":{"type":"mesh","uvs":[0,0, 1,0, 1,1, 0,1],
            "vertices":[-4,-2, 4,-2, 4,2, -4,2],"triangles":[0,1,2, 2,3,0]}},
        "marker":{"marker":{"x":5,"width":2,"height":2}}
    }},
    "constraints":[{"type":"physics","name":"spring","bone":"spring","x":1,"y":1,
        "rotate":0.5,"gravity":0.2,"strength":40}],
    "animations":{"sway":{
        "bones":{"spring":{"translate":[{"x":0},{"time":0.5,"x":0.5,"y":0.5},{"time":1,"x":0}]}},
        "attachments":{"default":{"fabric":{"fabric":{
            "deform":[{"vertices":[0,0.5]},{"time":0.5,"vertices":[0,-1]},{"time":1,"vertices":[0,0.5]}]
        }}}}
    }}
}"#;

const SYNTHETIC_ATLAS: &str = "test-page.png\nsize: 32,32\n\
    fabric\nbounds: 0,0,8,4\nmarker\nbounds: 8,0,2,2\n";
const DELTA: f32 = 1.0 / 64.0;
const MEASURED_FRAMES: usize = 200;

fn frame(
    state: &mut AnimationState,
    skeleton: &mut Skeleton,
    renderer: &mut SkeletonRenderer,
    atlas: &Atlas,
    draws: &mut DrawList,
) {
    state.update(DELTA);
    assert!(state.apply(skeleton));
    skeleton.update(DELTA);
    skeleton.update_world_transform(Physics::Update);
    draws.clear();
    renderer.append(skeleton, Some(atlas), draws);
}

fn assert_zero_allocations(
    data: Arc<SkeletonData>,
    atlas: &Atlas,
    animation: &str,
    inspect: impl FnOnce(&Skeleton, &DrawList),
) {
    let duration = data.find_animation(animation).unwrap().duration();
    assert!(duration > 0.0);
    let mut skeleton = Skeleton::new(Arc::clone(&data));
    let mut state = AnimationState::new(AnimationStateData::new(data));
    let entry = state.set_animation(0, animation, true).unwrap();
    let mut renderer = SkeletonRenderer::new();
    let mut draws = DrawList::new();

    let warmup_frames = (2.0 * duration / DELTA).ceil() as usize + 2;
    for _ in 0..warmup_frames {
        frame(&mut state, &mut skeleton, &mut renderer, atlas, &mut draws);
    }
    assert!(entry.entry(&state).unwrap().track_time() > duration);
    assert!(
        !draws.indices.is_empty(),
        "{animation} rendered no geometry"
    );
    assert!(
        draws
            .draws
            .iter()
            .any(|draw| draw.atlas_id == Some(atlas.id()))
    );
    inspect(&skeleton, &draws);

    ALLOCATIONS.set(Some(0));
    for _ in 0..MEASURED_FRAMES {
        frame(&mut state, &mut skeleton, &mut renderer, atlas, &mut draws);
        black_box(&draws);
    }
    let allocations = ALLOCATIONS.replace(None).unwrap();
    assert_eq!(
        allocations, 0,
        "{animation}: allocations across {MEASURED_FRAMES} steady-state frames"
    );
}

#[test]
fn embedded_clipping_deform_and_physics_loop_is_allocation_free() {
    let data = SkeletonData::from_json_str(SYNTHETIC_RIG).unwrap();
    let atlas = Atlas::parse(SYNTHETIC_ATLAS).unwrap();
    assert_zero_allocations(data, &atlas, "sway", |skeleton, draws| {
        assert!(skeleton.physics_constraints()[0].is_active());
        assert_eq!(
            skeleton.find_slot("fabric").unwrap().applied_deform().len(),
            8
        );
        assert_eq!(draws.draws.len(), 2);
        let clipped = &draws.draws[0];
        let clipped_indices =
            &draws.indices[clipped.first_index..clipped.first_index + clipped.index_count];
        assert!(!clipped_indices.is_empty());
        assert!(
            clipped_indices
                .iter()
                .all(|&i| draws.vertices[i as usize].position[0].abs() <= 3.001)
        );
        assert!(draws.vertices.iter().any(|vertex| vertex.position[0] > 3.0));
    });
}

fn upstream_examples_dir() -> Option<PathBuf> {
    let configured = std::env::var("SPINE2D_UPSTREAM_EXAMPLES_DIR")
        .ok()
        .map(PathBuf::from);
    configured.filter(|dir| dir.is_dir()).or_else(|| {
        let fallback =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../repo-ref/spine-runtimes/examples");
        fallback.is_dir().then_some(fallback)
    })
}

fn assert_upstream_loop(name: &str, animation: &str) {
    let Some(directory) = upstream_examples_dir() else {
        eprintln!("Skipping {name}: no upstream examples directory");
        return;
    };
    let export = directory.join(name).join("export");
    let json = export.join(format!("{name}-pro.json"));
    let atlas = export.join(format!("{name}.atlas"));
    if !json.is_file() || !atlas.is_file() {
        eprintln!("Skipping {name}: incomplete upstream export");
        return;
    }
    let data = SkeletonData::from_json_str(&std::fs::read_to_string(json).unwrap()).unwrap();
    let atlas = Atlas::parse(&std::fs::read_to_string(atlas).unwrap()).unwrap();
    assert_zero_allocations(data, &atlas, animation, |_, _| {});
}

#[test]
fn upstream_spineboy_is_allocation_free() {
    assert_upstream_loop("spineboy", "run");
}

#[test]
fn upstream_tank_is_allocation_free() {
    assert_upstream_loop("tank", "shoot");
}

#[test]
fn upstream_snowglobe_is_allocation_free() {
    assert_upstream_loop("snowglobe", "idle");
}

#[test]
fn alternating_atlases_and_string_events_are_allocation_free() {
    let rig = r#"{
        "skeleton": {"spine": "4.3.00"},
        "bones": [{"name": "root"}],
        "slots": [{"name": "s", "bone": "root", "attachment": "p"}],
        "skins": [{"name": "default", "attachments": {"s": {"p": {"width": 16, "height": 16}}}}],
        "events": {"step": {"string": "footstep_payload_string_that_must_not_reallocate"}},
        "animations": {"loop_ev": {
            "bones": {"root": {"rotate": [{"time": 0, "value": 0}, {"time": 0.5, "value": 45}]}},
            "events": [{"time": 0.1, "name": "step"}, {"time": 0.3, "name": "step", "string": "custom_override_payload"}]
        }}
    }"#;
    let data = SkeletonData::from_json_str(rig).unwrap();
    let atlas_a = Atlas::parse("page_a.png\nsize: 64,64\np\n  bounds: 0,0,16,16\n").unwrap();
    let atlas_b = Atlas::parse("page_b.png\nsize: 64,64\np\n  bounds: 0,0,16,16\n").unwrap();

    let mut skeleton = Skeleton::new(Arc::clone(&data));
    let mut state = AnimationState::new(AnimationStateData::new(data));
    state.set_animation(0, "loop_ev", true).unwrap();
    let mut renderer = SkeletonRenderer::new();
    let mut draws = DrawList::new();
    let mut events = Vec::with_capacity(16);

    for i in 0..20 {
        events.clear();
        state.update(1.0 / 60.0);
        state
            .try_apply_with_events(&mut skeleton, &mut events)
            .unwrap();
        skeleton.update_world_transform(Physics::None);
        let atlas = if i % 2 == 0 { &atlas_a } else { &atlas_b };
        renderer.render(&skeleton, Some(atlas), &mut draws);
    }

    ALLOCATIONS.replace(Some(0));
    let mut total_events = 0usize;
    for i in 0..MEASURED_FRAMES {
        events.clear();
        state.update(1.0 / 60.0);
        state
            .try_apply_with_events(&mut skeleton, &mut events)
            .unwrap();
        total_events += events.len();
        skeleton.update_world_transform(Physics::None);
        let atlas = if i % 2 == 0 { &atlas_a } else { &atlas_b };
        renderer.render(&skeleton, Some(atlas), &mut draws);
    }
    let allocations = ALLOCATIONS.replace(None).unwrap();
    assert!(total_events > 0, "expected looping string events to fire");
    assert_eq!(
        allocations, 0,
        "alternating atlases and string events allocated {allocations} times across {MEASURED_FRAMES} frames"
    );
}

#[test]
fn command_capture_recycles_entry_buffers_and_fallback_paths() {
    let data = SkeletonData::from_json_str(SYNTHETIC_RIG).unwrap();
    let mut skeleton = Skeleton::new(data.clone());
    let mut state = AnimationState::new(AnimationStateData::new(data));
    let mut renderer = SkeletonRenderer::new();
    let mut draws = DrawList::new();
    let mut events = Vec::new();
    let missing = Atlas::parse("page.png\nsize: 32,32\nother\nbounds: 0,0,8,8\n").unwrap();
    state.set_manual_track_entry_disposal(true);
    state.set_listener(
        |state: &mut AnimationState,
         entry: spine2d::TrackEntryHandle,
         event: &spine2d::AnimationStateEvent| {
            if matches!(event, spine2d::AnimationStateEvent::Dispose) {
                state.dispose_track_entry(entry);
            }
        },
    );
    let mut step = |atlas| {
        events.clear();
        state.capture_events(&mut events, |state| {
            state.set_animation(1, "sway", true).unwrap();
            state.update(DELTA);
            assert!(state.apply(&mut skeleton));
            state.clear_track(1);
        });
        assert_eq!(events.len(), 3);
        skeleton.update_world_transform(Physics::None);
        renderer.render(&skeleton, atlas, &mut draws);
        assert_eq!(draws.draws.len(), 2);
        assert!(draws.draws.iter().all(|d| d.atlas_id.is_none()));
    };
    step(None);
    step(Some(&missing));
    ALLOCATIONS.set(Some(0));
    for _ in 0..MEASURED_FRAMES {
        step(None);
        step(Some(&missing));
    }
    assert_eq!(ALLOCATIONS.replace(None), Some(0));
}

#[test]
fn renderer_emit_render_bounds_and_draw_bounds_are_allocation_free() {
    let data = SkeletonData::from_json_str(SYNTHETIC_RIG).unwrap();
    let atlas = Atlas::parse(SYNTHETIC_ATLAS).unwrap();
    let mut skeleton = Skeleton::new(Arc::clone(&data));
    skeleton.setup_pose();
    skeleton.update_world_transform(Physics::None);
    let mut renderer = SkeletonRenderer::new();
    let mut draws = DrawList::new();

    for _ in 0..16 {
        renderer.render(&skeleton, Some(&atlas), &mut draws);
        renderer.emit(&skeleton, Some(&atlas), |part| {
            black_box(part.vertex_count());
        });
        black_box(renderer.render_bounds(&skeleton, Some(&atlas)));
        black_box(draws.bounds());
    }

    ALLOCATIONS.set(Some(0));
    for _ in 0..MEASURED_FRAMES {
        renderer.emit(&skeleton, Some(&atlas), |part| {
            black_box((part.slot_index, part.vertex_count(), part.indices.len()));
        });
        black_box(renderer.render_bounds(&skeleton, Some(&atlas)));
        black_box(draws.bounds());
    }
    assert_eq!(ALLOCATIONS.replace(None), Some(0));
}
