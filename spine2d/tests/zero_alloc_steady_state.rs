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
