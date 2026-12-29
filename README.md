# spine2d

[![CI](https://github.com/Latias94/spine2d/actions/workflows/ci.yml/badge.svg)](https://github.com/Latias94/spine2d/actions/workflows/ci.yml)
[![crates.io](https://img.shields.io/crates/v/spine2d.svg)](https://crates.io/crates/spine2d)
[![docs.rs](https://docs.rs/spine2d/badge.svg)](https://docs.rs/spine2d)
[![MSRV 1.98](https://img.shields.io/badge/MSRV-1.98-blue.svg)](https://www.rust-lang.org)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](https://github.com/Latias94/spine2d/blob/main/LICENSE-MIT)

**Unofficial, pure Rust runtime for [Spine 4.3](https://esotericsoftware.com/) skeletal animations.**

Version **0.6.0** targets [Spine 4.3@`75a8048c`](https://github.com/EsotericSoftware/spine-runtimes/tree/75a8048c23631ca7f4bc03683bdb95e0ba649b89) with a safe (`#![forbid(unsafe_code)]`), `Send + Sync`, zero-steady-state-allocation core and first-class integrations for **wgpu 31**, **Bevy 0.20**, and **WebAssembly** (WebGPU with WebGL2 fallback). Requires **Rust 1.98+** (2024 edition).

<p align="center">
  <img src="https://raw.githubusercontent.com/Latias94/spine2d/main/screenshots/spine2d.gif" alt="spine2d v0.6 runtime showcase: Spineboy, Snowglobe and Celestial Circus" width="860" />
</p>

## Workspace Crates

| Crate | Links | Purpose |
| --- | --- | --- |
| **`spine2d`** | [crates.io](https://crates.io/crates/spine2d) · [docs.rs](https://docs.rs/spine2d) | Renderer-agnostic Spine 4.3 core: JSON & `.skel` loaders + `.skel` binary encoder, atlas parser, `AnimationState` with scoped event capture, all 5 constraint solvers (IK, Transform, Path, Physics, Slider), clipping, `SkeletonBounds`, and reusable `DrawList`. |
| **`spine2d-wgpu`** | [crates.io](https://crates.io/crates/spine2d-wgpu) · [docs.rs](https://docs.rs/spine2d-wgpu) | Pure **wgpu 31** renderer with direct 48-byte `Vertex` uploads, `u32` indices, frame-local offset-allocated `PreparedDraw`, multi-atlas page identity, two-color tint, MSAA, depth testing, and optional `webgl`. |
| **`spine2d-bevy`** | [crates.io](https://crates.io/crates/spine2d-bevy) · [docs.rs](https://docs.rs/spine2d-bevy) | **Bevy 0.20** integration with native `Send + Sync` per-entity `SpineRuntime` components, parallel ECS stepping, asset hot-reload, gameplay commands/messages, `SpinePhysicsMovement`, and a specialized 2D `SpineMaterial`. |
| **`spine2d-web`** | [live demo](https://latias94.github.io/spine2d/) · [source](https://github.com/Latias94/spine2d/tree/main/spine2d-web) | Browser viewer (`wasm32-unknown-unknown` + Trunk + wgpu 31) with automatic WebGPU → WebGL2 fallback (unpublished workspace demo). |

## Why `spine2d` v0.6?

- **Verified Spine 4.3 parity.** Implements JSON & binary `.skel`, skins & linked meshes, attachment sequences, deformation, draw-order folders, two-color tinting, clipping, and all five constraints (IK, Transform, Path, Physics, Slider). Verified against **358 recorded `spine-cpp@75a8048c` pose and render oracle goldens** plus U1–U7 behavioral regressions. See the [parity matrix](https://github.com/Latias94/spine2d/blob/main/docs/parity.md) and [upstream audit](https://github.com/Latias94/spine2d/blob/main/docs/upstream-audit-4.3-latest.md).
- **Safe & concurrent by construction.** `#![forbid(unsafe_code)]` across `spine2d`, `spine2d-wgpu`, `spine2d-bevy`, and `spine2d-web`. All primary data, runtime, renderer, and bounds types are compile-time asserted `Send + Sync`. Share immutable `Arc<SkeletonData>` and `Arc<Atlas>` across threads with independent per-skeleton `y_down` conventions.
- **Zero steady-state heap allocations.** After warm-up, the core `update → apply → update_world_transform → render` loop performs **0 heap allocations** (measured across 200+ frames on embedded fixtures, alternating atlases/string events, and official Spineboy/Tank/Snowglobe exports).
- **Bounded & validated loading.** Unified `LoadLimits` caps raw input sizes, decoded payload budgets, tables, geometry, timelines, sequences, and linked-mesh depth; `SkeletonData::validate()` runs automatically on load, and `SkeletonDataId` / `AtlasId` reject mismatched bindings.

### Steady-State Performance (v0.5.0 → v0.6.0)

Measured on official Spine 4.3 JSON exports over 500 steady-state frames (`update + apply + world_transform + render` in release mode, x86_64 desktop CPU):

| Export & Animation | v0.5 Heap Allocs / Frame | v0.6 Heap Allocs / Frame | v0.5 `apply` | v0.6 `apply` | v0.5 Frame Total | v0.6 Frame Total | Draws |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `spineboy` (`run` + `shoot`) | 195.5 / 94.2 KB | **0 / 0 B** | 8.18 µs | **1.72 µs** (4.8×) | 20.23 µs | **10.34 µs** (2.0×) | 2 → 2 |
| `tank` (`drive` + `shoot`) | 1,010.5 / 278.5 KB | **0 / 0 B** | 34.85 µs | **6.96 µs** (5.0×) | 90.28 µs | **36.54 µs** (2.5×) | 36 → **3** |
| `snowglobe` (`shake` + physics) | 392.0 / 197.6 KB | **0 / 0 B** | 2.67 µs | **0.82 µs** (3.3×) | 48.51 µs | **24.21 µs** (2.0×) | 8 → 8 |

## Feature Flags

`spine2d` defaults to an **empty feature set** (`indexmap` + `thiserror` only — zero `serde`, `serde_core`, or `byteorder`).

| Crate & Feature | Effect |
| --- | --- |
| `spine2d` (default / `--no-default-features`) | Runtime model, `Atlas` parser, `AnimationState`, all 5 constraints, clipping, `SkeletonBounds`, `SkeletonRenderer`, `DrawList`. |
| `spine2d/json` | Spine 4.3 JSON loader (`serde`, `serde_json`, `indexmap/serde`). |
| `spine2d/binary` | Spine 4.3 `.skel` decoder and encoder (`from_skel_bytes` / `to_skel_bytes`) using pure stdlib big-endian I/O (independent of `json`). |
| `spine2d/bytemuck` | `Pod` + `Zeroable` for the 48-byte `#[repr(C)]` `Vertex`. |
| `spine2d-wgpu/{json,binary,webgl}` | Forwards core loaders and enables `wgpu/webgl` for WebGL2. Automatically enables `spine2d/bytemuck` and re-exports `spine2d_wgpu::wgpu`. |

## Quick Start

See [Host Integration Best Practices](https://github.com/Latias94/spine2d/blob/main/docs/host-integration.md) for asset cooking, event capture, hot reload, GPU blending, and hit-testing.

### 1. Core Runtime (`spine2d`)

```toml
[dependencies]
spine2d = { version = "0.6", features = ["json", "binary"] }
```

```rust,no_run
use std::sync::Arc;
use spine2d::{
    AnimationEventRecord, AnimationState, AnimationStateData, Atlas, DrawList, LoadLimits,
    Physics, Skeleton, SkeletonData, SkeletonRenderer,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let limits = LoadLimits::default();
    let data = SkeletonData::from_json_str_with_limits(
        &std::fs::read_to_string("character.json")?,
        1.0,
        limits,
    )?;
    let atlas = Atlas::parse_with_limits(&std::fs::read_to_string("character.atlas")?, &limits)?;

    let mut skeleton = Skeleton::new(Arc::clone(&data));
    let mut mix = AnimationStateData::new(data);
    mix.set_default_mix(0.2)?;
    let mut state = AnimationState::new(mix);
    state.set_animation(0, "idle", true)?;

    let mut renderer = SkeletonRenderer::new();
    let mut draws = DrawList::new();
    let mut events: Vec<AnimationEventRecord> = Vec::new();

    for _ in 0..60 {
        let dt = 1.0 / 60.0;
        events.clear();
        state.update_with_events(dt, &mut events);
        state.try_apply_with_events(&mut skeleton, &mut events)?;
        skeleton.update(dt);
        skeleton.update_world_transform(Physics::Update);
        renderer.render(&skeleton, Some(&atlas), &mut draws);
        // Upload draws.vertices, draws.indices and draws.draws to your GPU backend.
    }
    Ok(())
}
```

For binary exports, call `SkeletonData::from_skel_bytes(&bytes)` or `from_skel_bytes_with_limits(...)`, and cook loaded skeletons back into compact `.skel` bytes offline with `SkeletonData::to_skel_bytes()` / `to_skel_bytes_with_options(SkelEncodeOptions)`. To capture command-phase `Start`/`Interrupt`/`Dispose` events safely without manual queue toggling, use `AnimationState::capture_events` or `AnimationState::defer_events()` (RAII `EventQueueGuard`). Use `SkeletonRenderer::append` to batch multiple skeletons into one `DrawList`, `SkeletonBounds` for bounding-box hit testing, and `Skeleton::render_bounds` for clipping- and trim-aware visible bounds.

### 2. Native / WebGPU Renderer (`spine2d-wgpu`)

```toml
[dependencies]
spine2d = { version = "0.6", features = ["json", "binary"] }
spine2d-wgpu = { version = "0.6", features = ["json", "binary"] }
```

```rust,no_run
use spine2d::{Atlas, DrawList};
use spine2d_wgpu::{AtlasTextureMap, PrepareError, PreparedDraw, SpineRenderer, wgpu};

fn upload_atlas_page(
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
    textures.insert(atlas.id(), page, binding);
    Some(())
}

fn prepare_frame(
    renderer: &mut SpineRenderer,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    draws: &DrawList,
) -> Result<PreparedDraw, PrepareError> {
    renderer.begin_frame();
    renderer.update_globals_ortho_centered(queue, 1280.0, 720.0);
    renderer.prepare(device, queue, draws)
}

fn draw_frame(
    renderer: &SpineRenderer,
    pass: &mut wgpu::RenderPass<'_>,
    prepared: &PreparedDraw,
    textures: &AtlasTextureMap,
) {
    renderer.render(pass, prepared, textures);
}
```

Use `SpineRenderer::with_options` for MSAA and depth testing, and `AtlasTextureMap::remove_atlas` when unloading an atlas. Multiple `PreparedDraw` ranges can be prepared per frame and rendered in separate passes before the next `begin_frame()`.

### 3. Bevy 0.20 Integration (`spine2d-bevy`)

```toml
[dependencies]
bevy = "0.20"
spine2d-bevy = "0.6"
```

`Spine2dPlugin::default()` registers `.spine.json`, `.skel`, and `.atlas` asset loaders (opt in to plain `.json` via `register_plain_json_extension: true`).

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

Control playback via `SpineAnimationCommand` / `SpineSkeletonCommand` messages or `SpineAnimation` / `SpineSkin` / `SpineSkeletonControl` / `SpinePhysicsMovement` / `SpineFlipY` components, scheduled around `SpineSystemSet`. Inspect live state via `SpineReady`, `SpineRuntime`, `SpineRuntimeState`, `SpineBounds`, `SpineLifecycleEvent`, and `SpineAnimationEvent`.

### 4. Browser Viewer (`spine2d-web`)

The browser viewer ships with clean-room, hand-painted Spine 4.3 showcase models (**Astral Mage** with layered hat/capelet/hand-grip/skirt occlusion, 6 Physics constraints across charm/cape/tail, weighted cloth & tail meshes, blinking eyes, additive spell VFX, two-color tint, 3 skins & 8 Bézier animations; **Arcane Lantern** with Physics pendulum chain, stained-glass clipping window, additive spirit & weighted silk ribbon across 2 skins) plus drag-and-drop preview of any local `.skel`/`.json` + `.atlas` + `.png` export, cursor-anchored pan/zoom, physics & background switchers, and a live WebGPU/WebGL2 telemetry HUD.

```sh
rustup target add wasm32-unknown-unknown
cargo install trunk --locked
cd spine2d-web && trunk serve --open
```

Optionally run `python3 scripts/prepare_spine_runtimes_web_assets.py --scope tests` to also add local licensed `spine-runtimes` exports to the example selector.

## Runnable Examples

Every interactive example works out of the box (using bundled procedural/demo assets or auto-discovering local `repo-ref/spine-runtimes/examples` when present):

| Crate | Command | What it demonstrates |
| --- | --- | --- |
| `spine2d` | `cargo run --locked -p spine2d --example quickstart --features json` | Headless loading, events, physics, draw list, bounds hit-test & multi-thread `Arc` sharing |
| `spine2d-wgpu` | `cargo run --locked -p spine2d-wgpu --example basic --features json` | Minimal procedural articulated wgpu 31 window |
| `spine2d-wgpu` | `cargo run --locked -p spine2d-wgpu --example spine_runtimes --features json,binary` | Full interactive Spine 4.3 viewer & deterministic `--screenshot <out.png>` capture |
| `spine2d-bevy` | `cargo run --locked -p spine2d-bevy --example basic` | Playback, mix transitions, lifecycle & animation events |
| `spine2d-bevy` | `cargo run --locked -p spine2d-bevy --example runtime_controls` | Physics modes, wind/gravity, `SpineFlipY`, solver `y_down`, host `SpinePhysicsMovement` |
| `spine2d-bevy` | `cargo run --locked -p spine2d-bevy --example multi_spine` | Parallel ECS stepping of shared `Arc<SkeletonData>` instances with live spawn/despawn |
| `spine2d-bevy` | `cargo run --locked -p spine2d-bevy --example bounds` | Live `SpineBounds` gizmo & cursor AABB hit-testing |
| `spine2d-bevy` | `cargo run --locked -p spine2d-bevy --example metadata` | Inspecting bones, slots, skins, animations, events & constraints on load |
| `spine2d-bevy` | `cargo run --locked -p spine2d-bevy --example mixing` | `bevy_egui` preset mixing showcase (auto-loads `spineboy` when available) |
| `spine2d-bevy` | `cargo run --locked -p spine2d-bevy --example mixing_inspector` | `bevy_egui` live mix/delay/track inspector |
| `spine2d-bevy` | `cargo run --locked -p spine2d-bevy --example viewer` | Multi-model interactive browser & deterministic `--screenshot <out.png>` capture |
| `spine2d-web` | `cd spine2d-web && trunk serve --open` | WebGPU / WebGL2 browser viewer |

## Verification & Development

Core tests, allocation gates, and synthetic Criterion benchmarks run without upstream files. To run the complete 358-golden C++ oracle suite, place a licensed `spine-runtimes` checkout at the pinned commit under `repo-ref/spine-runtimes/` (or set `SPINE2D_UPSTREAM_EXAMPLES_DIR`).

```sh
# Formatting, rustdoc, doctests & lints
cargo fmt --all -- --check
RUSTDOCFLAGS="-D warnings" cargo doc --locked --no-deps -p spine2d --features json,binary,bytemuck
cargo test --locked --doc -p spine2d --features json,binary,bytemuck
cargo clippy --locked -p spine2d --all-targets --features json,binary,bytemuck -- -D warnings

# Core tests & Criterion benchmarks
cargo nextest run --locked -p spine2d --no-default-features
cargo nextest run --locked -p spine2d --features json,binary,bytemuck
cargo bench --locked -p spine2d --bench runtime_bench --features json,binary -- --quick

# Full pinned upstream parity gate (requires local licensed checkout)
python3 scripts/check_upstream_baseline.py --repo repo-ref/spine-runtimes
cargo nextest run --locked -p spine2d --features json,binary,bytemuck,upstream-smoke

# GPU integration & WebAssembly checks
SPINE2D_WGPU_REQUIRE_ADAPTER=1 cargo nextest run --locked -p spine2d-wgpu --all-features
SPINE2D_BEVY_GPU_TESTS=1 cargo nextest run --locked -p spine2d-bevy
cargo clippy --locked -p spine2d-web --target wasm32-unknown-unknown -- -D warnings
cargo nextest run --locked -p spine2d-web
```

## Documentation

- [Changelog & v0.5 → v0.6 Migration Guide](https://github.com/Latias94/spine2d/blob/main/CHANGELOG.md#060)
- [Architecture Decisions & Named Upstream Deviations](https://github.com/Latias94/spine2d/blob/main/docs/decisions.md)
- [Spine 4.3 Parity Matrix](https://github.com/Latias94/spine2d/blob/main/docs/parity.md)
- [Upstream Audit (U1–U7) & License Boundary Review](https://github.com/Latias94/spine2d/blob/main/docs/upstream-audit-4.3-latest.md)
- [Upstream Behavior Tests & Oracle Workflow](https://github.com/Latias94/spine2d/blob/main/docs/upstream-tests.md)
- [Roadmap](https://github.com/Latias94/spine2d/blob/main/docs/roadmap.md)
- [Releasing](https://github.com/Latias94/spine2d/blob/main/docs/releasing.md)

## License & Spine Notice

`spine2d` is dual-licensed under **MIT OR Apache-2.0**. See [LICENSE-MIT](https://github.com/Latias94/spine2d/blob/main/LICENSE-MIT) and [LICENSE-APACHE](https://github.com/Latias94/spine2d/blob/main/LICENSE-APACHE).

Spine is developed by Esoteric Software. `spine2d` is an independent, clean-room Rust implementation and is unaffiliated with Esoteric Software. Neither this repository's runtime code nor the published crates redistribute upstream Spine Runtimes source files. Use of Spine exports is subject to the applicable [Spine license terms](https://esotericsoftware.com/spine-editor-license).
