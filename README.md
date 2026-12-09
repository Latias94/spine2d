# spine2d

`spine2d` is an unofficial, pure Rust runtime for Spine 4.3 exported skeletal animations. Version 0.6.0 targets [Spine 4.3@75a8048c](https://github.com/EsotericSoftware/spine-runtimes/tree/75a8048c23631ca7f4bc03683bdb95e0ba649b89), with a safe, renderer-independent core and native and WebAssembly integrations. The workspace uses Rust 2024 and requires Rust **1.98 or newer**.

## Crates

| Crate | Purpose |
| --- | --- |
| [`spine2d`](spine2d/) | Skeleton and atlas loaders, animation state, all five constraint solvers, clipping, bounds and reusable draw lists. |
| [`spine2d-wgpu`](spine2d-wgpu/) | Renderer using wgpu 31, direct vertex uploads, 32-bit indices, multiple atlases and optional WebGL2 support. |
| [`spine2d-bevy`](spine2d-bevy/) | Bevy 0.20 integration with asset loaders, parallel ECS animation, runtime controls, events and a specialized 2D material. |
| [`spine2d-web`](spine2d-web/) | Browser viewer built with Rust, Trunk and wgpu. Prefers WebGPU and falls back to WebGL2. Workspace demo (unpublished). |

## Runtime highlights

- **Spine 4.3 semantics.** JSON and binary skeletons, skins and linked meshes, attachment sequences, deformation, draw order, two-color tinting, IK, transform, path, physics and slider constraints. The parity suite contains 358 C++ oracle goldens at the pinned baseline. See [the parity matrix](docs/parity.md) and [upstream audit](docs/upstream-audit-4.3-latest.md) for coverage and intentional deviations.
- **Safe, shared assets.** The core and wgpu libraries declare `#![forbid(unsafe_code)]`. Primary core types are compile-time checked for `Send + Sync`, allowing independent `Skeleton`, `AnimationState` and `SkeletonRenderer` instances to share immutable `Arc<SkeletonData>` and `Arc<Atlas>` across threads. Y-up and Y-down conventions are per skeleton.
- **Zero steady-state heap allocations.** Following warm-up, the tested animation, world-transform and render-list loop allocates zero heap objects across 200 measured frames. Retain renderer scratch state and draw-list capacity between frames. Allocation regressions cover an embedded clipping/deform/physics scene and, with local upstream exports, spineboy, tank and snowglobe. Loading assets, growing buffers and changing runtime topology may allocate.
- **Validated loading.** `LoadLimits` bounds inputs and decoded payloads, and skeleton loaders call `SkeletonData::validate()`. Asset identities protect animation and skin bindings across reloads.

## Install

```toml
[dependencies]
spine2d = { version = "0.6", features = ["json", "binary"] }
```

The core's default feature set is empty. Choose the formats and integrations your application needs.

| `spine2d` feature | Effect |
| --- | --- |
| Default / `--no-default-features` | Animation, runtime model, atlas text, geometry and render output. The library's normal/build dependency tree excludes `serde`, `serde_core` and `byteorder`. |
| `json` | Spine 4.3 JSON loader, with optional `serde` and `serde_json`. |
| `binary` | Spine 4.3 `.skel` loader using standard-library decoding. Works independently of `json`. |
| `bytemuck` | `Pod` and `Zeroable` implementations for the 48-byte `Vertex`. |
| `upstream-smoke` | Repository-development tests against locally available upstream exports and recorded goldens. |

`spine2d-wgpu` exposes `json`, `binary` and `webgl` features and enables the core's `bytemuck` support internally. It uses wgpu 31 directly and re-exports it as `spine2d_wgpu::wgpu`. All renderer features can be enabled together.

## Quick start

### Core runtime

Load a Spine 4.3 export and its atlas, create an independent runtime instance, and keep the output buffers for subsequent frames. The following example uses the `json` feature and assumes the export contains an animation named `idle`.

```rust,no_run
use std::sync::Arc;
use spine2d::{
    AnimationState, AnimationStateData, Atlas, DrawList, Physics, Skeleton, SkeletonData,
    SkeletonRenderer,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let data = SkeletonData::from_json_str(&std::fs::read_to_string("character.json")?)?;
    let atlas = Atlas::parse(&std::fs::read_to_string("character.atlas")?)?;
    let mut skeleton = Skeleton::new(Arc::clone(&data));
    let mut mix = AnimationStateData::new(data);
    mix.set_default_mix(0.2)?;
    let mut state = AnimationState::new(mix);
    state.set_animation(0, "idle", true)?;

    let mut renderer = SkeletonRenderer::new();
    let mut draws = DrawList::new();
    for _ in 0..60 {
        let delta = 1.0 / 60.0;
        state.update(delta);
        state.try_apply(&mut skeleton)?;
        skeleton.update(delta);
        skeleton.update_world_transform(Physics::Update);
        renderer.render(&skeleton, Some(&atlas), &mut draws);
        // Submit draws.vertices, draws.indices and draws.draws to your renderer here.
    }
    Ok(())
}
```

`SkeletonRenderer::render` clears the output and reuses its capacity. Use `SkeletonRenderer::append` to combine several skeletons in one `DrawList`. Animation and slot evaluation operate in the raw pose, and constrained applied poses are refreshed during world-transform updates. Call `skeleton.setup_pose()` when you explicitly want to reset the pose.

For binary exports, enable `binary` and use `SkeletonData::from_skel_bytes(&bytes)`. Both skeleton loaders return `Arc<SkeletonData>` and offer scale and resource-limit variants.

```rust,no_run
use spine2d::{Atlas, LoadLimits, SkeletonData};

fn load(json: &str, atlas_text: &str) -> Result<(), spine2d::Error> {
    let limits = LoadLimits {
        max_input_bytes: 16 * 1024 * 1024,
        ..LoadLimits::default()
    };
    let data = SkeletonData::from_json_str_with_limits(json, 1.0, limits)?;
    let _atlas = Atlas::parse_with_limits(atlas_text, &limits)?;
    data.validate()?;
    Ok(())
}
```

For gameplay event collection, pass a reusable `Vec<AnimationEventRecord>` to `update_with_events` and `try_apply_with_events`. Records own the animation reference and track index, so their metadata remains available after a track entry is disposed. Use `SkeletonBounds` for bounding-box attachment hit tests and `Skeleton::render_bounds` when atlas trim and clipping must contribute to the visible bounds.

### wgpu 31

```toml
[dependencies]
spine2d = { version = "0.6", features = ["json", "binary"] }
spine2d-wgpu = { version = "0.6", features = ["json", "binary"] }
```

Create a `SpineRenderer` for the target format using your existing wgpu device. Upload atlas pages once and keep their bind groups in a map created with `AtlasTextureMap::default()`, using the atlas identity and page index as keys. For PNG exports, use the page's original straight or premultiplied alpha encoding.

```rust,no_run
use spine2d::{Atlas, DrawList};
use spine2d_wgpu::{AtlasTextureMap, PrepareError, PreparedDraw, SpineRenderer, wgpu};

fn prepare_frame(
    renderer: &mut SpineRenderer,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    draws: &DrawList,
) -> Result<PreparedDraw, PrepareError> {
    // Call begin_frame once per frame, then prepare as many draw lists as needed.
    renderer.begin_frame();
    renderer.update_globals_ortho_centered(queue, 1280.0, 720.0);
    renderer.prepare(device, queue, draws)
}

fn render_scene(
    renderer: &SpineRenderer,
    pass: &mut wgpu::RenderPass<'_>,
    prepared: &PreparedDraw,
    textures: &AtlasTextureMap,
) {
    renderer.render(pass, prepared, textures);
}

fn bind_atlas_page(
    renderer: &SpineRenderer,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    atlas: &Atlas,
    page: usize,
    rgba8: &[u8],
    textures: &mut AtlasTextureMap,
) -> Option<()> {
    let page_data = atlas.pages().get(page)?;
    let binding = renderer.create_atlas_page_bind_group(device, queue, page_data, rgba8)?;
    let _ = textures.insert(atlas.id(), page, binding);
    Some(())
}
```

Construct the renderer with `SpineRenderer::new(&device, target_format)` or `SpineRenderer::with_options` to configure MSAA and depth testing. Each `PreparedDraw` retains its own upload ranges for the current frame, allowing multiple skeletons in separate render passes. Submit all passes before the next `begin_frame()`.

Run the native procedural demo or point the viewer at your own export.

```sh
cargo run --locked -p spine2d-wgpu --example basic --features json
cargo run --locked -p spine2d-wgpu --example spine_runtimes --features json,binary -- --skeleton character.json --atlas character.atlas --anim idle
```

The viewer also supports deterministic offscreen output with `--screenshot <file.png>` and a specific animation `--time`.

### Bevy 0.20

```toml
[dependencies]
bevy = "0.20"
spine2d-bevy = "0.6"
```

Put the skeleton, atlas and referenced texture pages in your Bevy project's asset directory. The default plugin registers `.spine.json`, `.skel` and `.atlas` loaders. To load plain `.json` files, opt in with `Spine2dPlugin { register_plain_json_extension: true, ..Default::default() }`.

```rust,no_run
use bevy::prelude::*;
use spine2d_bevy::{Spine, Spine2dPlugin, SpineAnimationStateConfig};

fn main() {
    App::new()
        .add_plugins(DefaultPlugins)
        .add_plugins(Spine2dPlugin::default())
        .add_systems(Startup, setup)
        .run();
}

fn setup(mut commands: Commands, assets: Res<AssetServer>) {
    commands.spawn(Camera2d);
    commands.spawn((
        Spine::new(
            assets.load("character.spine.json"),
            assets.load("character.atlas"),
        )
        .with_animation_name("idle", true),
        SpineAnimationStateConfig::new().with_default_mix(0.2),
        Transform::default(),
    ));
}
```

Use `SpineAnimationCommand` and `SpineSkeletonCommand` messages for queued actions, `SpineTrackEntrySettings` for per-track settings, and `SpineAnimation` or `SpineSkin` for component-driven playback changes. `SpineReady`, `SpineLifecycleEvent`, `SpineRuntimeState` and `SpineBounds` expose lifecycle, tracks and bounds to gameplay systems.

`SpineSkeletonControl` sets physics mode, wind, gravity, scale, time override and the solver's Y-axis convention. `SpinePhysicsMovement` opts in to host-transform inheritance. For render-space mirroring, use `SpineFlipY::flipped()`.

```sh
cargo run --locked -p spine2d-bevy --example basic
cargo run --locked -p spine2d-bevy --example runtime_controls
cargo run --locked -p spine2d-bevy --example mixing_inspector
```

The workspace also includes `metadata`, `bounds`, `multi_spine`, `mixing` and `viewer` examples.

### Browser viewer

```sh
rustup target add wasm32-unknown-unknown
cargo install trunk --locked
cd spine2d-web
trunk serve
```

The viewer starts with bundled demo assets. It prefers WebGPU, retries initialization using WebGL2, and reports unavailable or lost renderers through the UI. Controls include playback, animation and skin selection, speed, and camera fitting. Preparing local upstream example exports adds them to the example selector.

## Development and upstream examples

Regular tests and the synthetic allocation/benchmark fixtures run without upstream files. To exercise real exported skeletons, supply your own licensed checkout of `spine-runtimes` at the pinned revision. Set `SPINE2D_UPSTREAM_EXAMPLES_DIR` to its `examples` directory or place the checkout under `repo-ref/spine-runtimes/`.

```sh
cargo fmt --all -- --check
cargo clippy --locked -p spine2d --all-targets --features json,binary,bytemuck -- -D warnings
cargo test --locked -p spine2d --no-default-features
cargo nextest run --locked -p spine2d --features json,binary,bytemuck
cargo bench --locked -p spine2d --bench runtime_bench --features json,binary -- --test
```

When the pinned upstream checkout is available, verify the baseline and run the full parity gate.

```sh
python3 scripts/check_upstream_baseline.py --repo repo-ref/spine-runtimes
cargo nextest run --locked -p spine2d --features json,binary,bytemuck,upstream-smoke
```

To populate the browser viewer's example selector, run `python3 scripts/prepare_spine_runtimes_web_assets.py --scope tests`. The generated manifest and imported exports live in `assets/spine-runtimes/`. Pass those export paths to the native viewer as well. Imported files and reference sources remain in ignored directories outside the distributed project source.

- [Migration guide and release notes](CHANGELOG.md#060)
- [Architecture decisions and named upstream deviations](docs/decisions.md)
- [Spine 4.3 parity matrix](docs/parity.md)
- [Upstream audit and license/source-boundary review](docs/upstream-audit-4.3-latest.md)
- [Upstream behavior tests](docs/upstream-tests.md)

## License and Spine notice

`spine2d` is dual-licensed under MIT OR Apache-2.0. See [LICENSE-MIT](LICENSE-MIT) and [LICENSE-APACHE](LICENSE-APACHE).

Spine is developed by Esoteric Software. `spine2d` is an independent Rust implementation and is unaffiliated with Esoteric Software. The repository's runtime code and published Rust crates contain no redistributed upstream Spine Runtimes source files. Upstream sources and official example exports are optional local development inputs. Use of Spine data is subject to the applicable [Spine license terms](https://esotericsoftware.com/spine-editor-license).
