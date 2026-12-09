use std::hint::black_box;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use criterion::{BenchmarkId, Criterion, Throughput, criterion_group, criterion_main};
use spine2d::{
    AnimationState, AnimationStateData, Atlas, DrawList, Physics, Skeleton, SkeletonData,
    SkeletonRenderer,
};

const DELTA: f32 = 1.0 / 64.0;
const SYNTHETIC_JSON: &str = r#"{
    "skeleton":{"spine":"4.3.00"},
    "bones":[{"name":"root"},{"name":"sprite","parent":"root","length":4}],
    "slots":[{"name":"mask","bone":"root","attachment":"window"},
        {"name":"sprite","bone":"sprite","attachment":"image"}],
    "skins":{"default":{
        "mask":{"window":{"type":"clipping","end":"sprite","vertexCount":4,
            "vertices":[-1,-1, 1,-1, 1,1, -1,1]}},
        "sprite":{"image":{"width":4,"height":4}}
    }},
    "constraints":[{"type":"physics","name":"spring","bone":"sprite","x":1}],
    "animations":{"turn":{"bones":{"sprite":{"rotate":[{"value":0},{"time":1,"value":90}]}}}}
}"#;
const SYNTHETIC_ATLAS: &str = "bench.png\nsize: 32,32\nimage\nbounds: 0,0,4,4\n";

fn write_string(bytes: &mut Vec<u8>, value: &str) {
    bytes.push(u8::try_from(value.len() + 1).unwrap());
    bytes.extend_from_slice(value.as_bytes());
}

fn write_floats(bytes: &mut Vec<u8>, values: &[f32]) {
    bytes.extend(values.iter().flat_map(|value| value.to_be_bytes()));
}

fn synthetic_binary() -> Vec<u8> {
    let mut bytes = vec![0; 8]; // Header hash.
    write_string(&mut bytes, "4.3.00");
    write_floats(&mut bytes, &[0.0, 0.0, 0.0, 0.0, 100.0]); // Bounds and reference scale.
    bytes.extend([0, 2]); // No nonessential data, two strings.
    write_string(&mut bytes, "window");
    write_string(&mut bytes, "image");

    bytes.push(2); // Bones.
    for (name, parent, length) in [("root", None, 0.0), ("sprite", Some(0), 4.0)] {
        write_string(&mut bytes, name);
        bytes.extend(parent);
        write_floats(&mut bytes, &[0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0]);
        bytes.push(0); // Normal inheritance.
        write_floats(&mut bytes, &[length]);
        bytes.push(0); // Skin required.
    }

    bytes.push(2); // Slots.
    for (name, bone, attachment) in [("mask", 0, 1), ("sprite", 1, 2)] {
        write_string(&mut bytes, name);
        bytes.push(bone);
        bytes.extend([0xff; 8]); // White tint and absent dark tint.
        bytes.extend([attachment, 0]); // Setup attachment and normal blend.
    }

    bytes.push(1); // Constraints.
    write_string(&mut bytes, "spring");
    bytes.extend([3, 1, 2]); // Physics constraint, sprite bone, X enabled.
    write_floats(&mut bytes, &[1.0]);
    bytes.push(60); // Simulation rate.
    write_floats(&mut bytes, &[0.5, 100.0, 0.85, 0.0, 0.0]);
    bytes.push(0); // Global flags and default mix.

    bytes.push(2); // Default skin slot count.
    bytes.extend([0, 1, 1, 6, 1, 4]); // Mask slot, clipping attachment, end slot and vertex count.
    write_floats(&mut bytes, &[-1.0, -1.0, 1.0, -1.0, 1.0, 1.0, -1.0, 1.0]);
    bytes.extend([1, 1, 2, 0]); // Sprite slot, one region attachment.
    write_floats(&mut bytes, &[0.0, 0.0, 1.0, 1.0, 4.0, 4.0]);

    bytes.extend([0, 0, 1]); // Named skins, events, animations.
    write_string(&mut bytes, "turn");
    bytes.extend([1, 0, 1, 1, 1]); // Timeline hint, slot groups, sprite's bone group and timeline count.
    bytes.extend([0, 2, 0]); // Rotate timeline, two frames and no Beziers.
    write_floats(&mut bytes, &[0.0, 0.0, 1.0, 90.0]);
    bytes.push(0); // Linear interpolation.
    bytes.extend([0; 9]); // Remaining timeline sections.
    bytes
}

struct Asset {
    name: &'static str,
    animation: &'static str,
    json: String,
    binary: Vec<u8>,
    atlas: Atlas,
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

fn benchmark_assets() -> Vec<Asset> {
    let mut assets = vec![Asset {
        name: "synthetic",
        animation: "turn",
        json: SYNTHETIC_JSON.to_owned(),
        binary: synthetic_binary(),
        atlas: Atlas::parse(SYNTHETIC_ATLAS).unwrap(),
    }];

    if let Some(directory) = upstream_examples_dir() {
        for (name, animation) in [
            ("spineboy", "run"),
            ("tank", "shoot"),
            ("snowglobe", "idle"),
        ] {
            let export = directory.join(name).join("export");
            let json = export.join(format!("{name}-pro.json"));
            let binary = export.join(format!("{name}-pro.skel"));
            let atlas = export.join(format!("{name}.atlas"));
            if json.is_file() && binary.is_file() && atlas.is_file() {
                assets.push(Asset {
                    name,
                    animation,
                    json: std::fs::read_to_string(json).unwrap(),
                    binary: std::fs::read(binary).unwrap(),
                    atlas: Atlas::parse(&std::fs::read_to_string(atlas).unwrap()).unwrap(),
                });
            }
        }
    }
    assets
}

fn runtime_benchmarks(criterion: &mut Criterion) {
    let assets = benchmark_assets();
    let mut group = criterion.benchmark_group("parse");
    for asset in &assets {
        group.throughput(Throughput::Bytes(asset.json.len() as u64));
        group.bench_with_input(
            BenchmarkId::new("json", asset.name),
            &asset.json,
            |bench, input| {
                bench.iter(|| black_box(SkeletonData::from_json_str(black_box(input)).unwrap()));
            },
        );
        group.throughput(Throughput::Bytes(asset.binary.len() as u64));
        group.bench_with_input(
            BenchmarkId::new("binary", asset.name),
            &asset.binary,
            |bench, input| {
                bench.iter(|| black_box(SkeletonData::from_skel_bytes(black_box(input)).unwrap()));
            },
        );
    }
    group.finish();

    let mut playback: Vec<_> = assets
        .iter()
        .map(|asset| {
            let data = SkeletonData::from_json_str(&asset.json).unwrap();
            let mut skeleton = Skeleton::new(Arc::clone(&data));
            let duration = data.find_animation(asset.animation).unwrap().duration();
            let mut state = AnimationState::new(AnimationStateData::new(data));
            state.set_animation(0, asset.animation, true).unwrap();
            for _ in 0..((2.0 * duration / DELTA).ceil() as usize + 1) {
                state.update(DELTA);
                state.apply(&mut skeleton);
                skeleton.update(DELTA);
                skeleton.update_world_transform(Physics::Update);
            }
            (asset, skeleton, state)
        })
        .collect();

    let mut group = criterion.benchmark_group("animation_apply");
    for (asset, skeleton, state) in &mut playback {
        group.bench_function(asset.name, |bench| {
            bench.iter(|| {
                state.update(black_box(DELTA));
                black_box(state.apply(black_box(skeleton)));
            });
        });
    }
    group.finish();

    let mut group = criterion.benchmark_group("world_transform");
    for (asset, skeleton, _) in &mut playback {
        group.bench_function(asset.name, |bench| {
            bench.iter(|| {
                skeleton.update(black_box(DELTA));
                skeleton.update_world_transform(Physics::Update);
                black_box(skeleton.bones());
            });
        });
    }
    group.finish();

    let mut group = criterion.benchmark_group("render");
    for (asset, skeleton, _) in &playback {
        let mut renderer = SkeletonRenderer::new();
        let mut draws = DrawList::new();
        renderer.render(skeleton, Some(&asset.atlas), &mut draws);
        assert!(!draws.indices.is_empty());
        if asset.name == "synthetic" {
            assert!(draws.vertices.iter().all(|vertex| {
                vertex.position[0].abs() <= 1.001 && vertex.position[1].abs() <= 1.001
            }));
        }
        group.bench_function(asset.name, |bench| {
            bench.iter(|| {
                renderer.render(black_box(skeleton), Some(&asset.atlas), &mut draws);
                black_box(&draws);
            });
        });
    }
    group.finish();
}

criterion_group!(benches, runtime_benchmarks);
criterion_main!(benches);
