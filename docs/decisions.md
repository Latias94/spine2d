# Architecture Decisions

These decisions describe the v0.7.1 workspace and the contract for future Spine 4.3 parity work.
For implementation examples and a pre-ship checklist, see [Host Integration Best Practices](host-integration.md).

## 0. Upstream Source-of-Truth & Named Deviations

The primary behavioral arbiter is **`spine-cpp@75a8048c23631ca7f4bc03683bdb95e0ba649b89`**. The same commit is recorded in `spine-upstream.toml`, `scripts/upstream_baseline.json` and the golden manifests. `spine-ts-4.3.13` is the upstream tag recorded for reference. The immutable commit is the reproducibility anchor, and the baseline checker compares the `spine-cpp` runtime path with the upstream `4.3` branch.

The C++ oracle supplies the default pose and geometry reference. When another runtime resolves a known inconsistency in the C++ implementation or exposes a host-specific helper, record the scope and upstream reference here.

| Decision | Reference at the pinned revision | Rust behavior and rationale |
| --- | --- | --- |
| U5 — linked mesh slider targets | [`spine-libgdx@75a8048c`, `f83b75ea9`](https://github.com/EsotericSoftware/spine-runtimes/commit/f83b75ea9) | Constrain every slot reached through a deform or sequence timeline's source attachment and its cross-slot linked meshes. Loaders retain `timeline_slots`, and the slider update cache uses them to allocate independent applied slot poses. This preserves raw attachment state when a slider affects a mesh displayed in another slot. |
| U6 — clipping handoff | [`spine-ts@75a8048c`, `966736b7a`](https://github.com/EsotericSoftware/spine-runtimes/commit/966736b7a) | When a slot ends the current clip and carries a new clipping attachment, run `clip_end` before `clip_start`. Rendering and clipping-aware bounds share this lifecycle, including ending clips on inactive or empty end slots. |
| Inactive constraint timelines | `spine-cpp@75a8048c`, `Constraint` and `PosedActive` | C++ has two `_active` members through multiple inheritance. `Skeleton::updateCache` writes `Constraint::_active`, while `isActive()` on a posed constraint reads `PosedActive::_active`, initially true. libGDX and TypeScript have consistent activity gating. Rust uses the actual update-cache activity flag and skips inactive constraint timelines. The oracle compares activity first and ignores the unused pose fields when both constraints are inactive. |
| Host physics movement | `spine-ts@75a8048c`, `SkeletonPhysicsMovement` | Provide the TypeScript host helper's behavior in Rust. Track host translation and rotation through an adapter, convert both positions with the current host transform, and inject deltas into skeleton physics. Inheritance defaults to zero. The first observation and baseline resets avoid spurious impulses. |

The [upstream audit](upstream-audit-4.3-latest.md) records U1–U7 and the corresponding regression evidence. A pinned golden mismatch requires investigation of the underlying runtime semantics before changing tolerances or choosing an alternate reference.

## 1. Crate and platform boundaries

| Crate | Responsibility |
| --- | --- |
| `spine2d` | In-memory parsing, data validation, animation, skeleton poses, constraints, geometry and renderer-independent draw output. |
| `spine2d-wgpu` | wgpu 31 upload buffers, pipelines, texture bindings and draw submission. |
| `spine2d-bevy` | Bevy 0.20 asset loading, instance lifecycle, ECS systems, control components, events and 2D materials. |
| `spine2d-web` | Unpublished WebAssembly viewer, browser input and asset fetching, surface management and WebGPU/WebGL2 selection. |

Rust 1.98 and the 2024 edition are the shared build contract. Native targets and `wasm32-unknown-unknown` use the Rust implementation directly. The core accepts `&str` and `&[u8]` inputs and leaves file, network, GPU and engine operations to hosts. All four libraries enforce `#![forbid(unsafe_code)]`.

## 2. Shared asset ownership and local identities

- `SkeletonData` preserves file declaration order and builds first-match name indices for bones, slots, skins, events and animations. `Atlas` preserves page and region order and indexes region names. This combines upstream lookup semantics with constant-time average name lookup.
- Each loaded skeleton and atlas has a stable runtime identity (`SkeletonDataId` and `AtlasId`). Cloning the shared `Arc` retains the identity. A new load gets a new identity. Loaded animations and skins carry their origin identity, and runtime binding operations reject known mismatches. Recreate runtime state when a skeleton's asset generation changes.
- Loaded animations, events and attachments use shared `Arc` ownership. Linked mesh geometry can be shared while attachment and timeline identities remain distinct. `SkinData::add_skin()` shares attachments and `copy_skin()` creates copies with linked mesh geometry, matching the upstream distinction. A runtime-composed skin can be assigned with `Skeleton::set_custom_skin(Arc<SkinData>)`.
- Attachment, vertex and sequence IDs are allocated locally during loading. `Timeline` holds one ordered enum sequence of timelines and precomputed property metadata. Property IDs use a 64-bit representation with full 32-bit local attachment/sequence IDs, as described in audit U7. Treat these IDs as runtime data, scoped to the owning skeleton.

## 3. Raw and applied pose ownership

The internal generic `Posed<T>` represents the raw animation pose and the constrained applied pose. For an unconstrained object, both accessors refer to the same storage. For a constrained object, the update cache installs independent applied storage and refreshes it from the raw pose with `clone_from` before world-transform evaluation. A constraint therefore cannot accumulate its previous output into the next raw pose unless the application explicitly changes the raw pose.

`Skeleton::update_cache()` derives active bones and constraints from the selected skin and dependencies, establishes constrained poses and orders the solver work. A newly created skeleton has no explicit active skin, with the default skin available for attachment lookup. Constraint timelines respect this activity. World-transform epochs preserve previously evaluated children when a parent is modified by a world-space constraint (U1).

`BoneLocalPose`, `SlotPose` and the typed constraint pose structs expose raw and applied values through `pose()`/`pose_mut()` and `applied()`/`applied_mut()`. Rendering consumes applied slot and bone data and the applied draw order. `draw_order_pose_mut()` edits the raw draw order.

`Skeleton::set_y_down()` chooses the coordinate convention per instance, including the physics forces and effective Y scale. It replaces the global `Bone` switch. `raw_scale_y()` exposes the unadjusted stored scale. Host-specific render mirroring, such as Bevy's `SpineFlipY`, remains an independent transform choice.

## 4. Animation state and synchronization

`AnimationState` uses an entry arena with generational, state-bound `TrackEntryHandle` values. Handles resolve through the owning state and become invalid when the entry is disposed. This keeps track lifetime explicit and allows mutation through a single `&mut AnimationState`.

`AnimationStateData` retains its `Arc<SkeletonData>` and mix configuration. `set_animation`, `add_animation`, mix setters and custom skin binding return errors for invalid inputs or known data identity mismatches. `try_apply` exposes the state/skeleton identity error to callers. Mix durations must be finite and non-negative.

Animation dispatch retains the upstream update/apply time model, mixing and event ordering. State and entry listeners are synchronous and re-entrant, with `Send + Sync` bounds and unwind-safe dispatch/disposal restoration. Gameplay hosts can collect owned `AnimationEventRecord` snapshots during `update_with_events` and `apply_with_events` (or `try_apply_with_events`), and defer/capture command-phase lifecycle events panic-safely via `AnimationState::defer_events()` (`EventQueueGuard`), `capture_events()`, and `flush_events()`. Records retain the animation reference, track index, entry handle and event even when a disposal has already invalidated the handle.

All primary core data and runtime types are compile-time checked for `Send + Sync`. Share immutable data through `Arc` and keep a separate mutable skeleton, animation state and renderer for each concurrent instance. Event handling and per-instance pose mutation use ordinary Rust ownership and borrows.

## 5. Bounded loading and validation

The atlas parser is always available. The optional `json` feature enables `serde`, `serde_json` and `indexmap/serde`. The `binary` feature uses standard-library big-endian I/O for both `.skel` decoding and `.skel` encoding (`SkeletonData::to_skel_bytes` / `SkelEncodeOptions`). The default library dependency tree excludes `serde`, `serde_core` and `byteorder` on normal and build edges.

JSON, binary and atlas loaders share `LoadLimits`. The defaults bound raw input to 64 MiB and the cumulative decoded payload budget to 256 MiB, with independent limits for tables, geometry, timelines, sequences, linked mesh depth and JSON nesting. Applications can choose smaller budgets at their own asset boundary. The decoded budget accounts for modeled payloads during loading.

JSON and binary skeleton loaders call `SkeletonData::validate()` before returning shared data. Validation checks structural and referential consistency, including parent relationships, attachment geometry, constraint targets and timeline data. Host loaders enforce the input budget when reading bytes and propagate contextual `Error` values. Validation supplements the asset identity and mix-duration checks on the runtime API.

## 6. Reusable core geometry and zero steady-state allocations

`SkeletonRenderer` owns clipping, geometry, path and atlas-page scratch state. `DrawList` owns reusable vertex, index and draw buffers. `render()` clears the output and `append()` extends it, allowing hosts to combine skeletons. Use the same objects between frames to retain capacity. Shared attachment, animation and page-path references avoid allocating names during evaluation.

`DrawListOptions::default()` coalesces compatible adjacent draws with 32-bit indices. `DrawListOptions::oracle_compatible()` uses color-sensitive splitting and an index ceiling to reproduce the upstream C++ command grouping for diagnostics. Both modes preserve applied draw order and the same geometry.

The `#[repr(C)]` `Vertex` layout is checked at compile time (48 bytes, position/UV/light/dark offsets 0/8/16/32). `bytemuck` enables safe POD casts. `Draw` identifies a page by `(AtlasId, page_index)` and retains an `Arc<str>` path for diagnostics or unindexed texture fallback.

Animation-entry, event, pose, geometry and clipping buffers retain storage after warm-up. The measured core update/apply/world-transform/render loop allocates zero heap objects across 200 steady-state frames in each allocation test. Loading, topology changes, buffer growth, explicit bounds queries and host GPU/ECS work have their own allocation costs.

`SkeletonBounds` reuses bounding-box attachment polygons for AABB and exact hit tests. For drawable geometry, `Skeleton::estimate_bounds()` computes a fast unclipped estimate and `render_bounds()` incorporates atlas trim and clipping.

## 7. GPU integration

`spine2d-wgpu` targets wgpu 31 directly, re-exporting `wgpu` and supporting optional `webgl`. Backend version selectors and the corresponding compatibility helpers were removed in v0.6.

A `SpineRenderer` owns the pipelines, camera uniform, and reusable vertex/index upload buffers. `begin_frame()` resets cursors and draw ranges. `prepare()` appends each `DrawList` into the current frame's storage and returns an offset-allocated `PreparedDraw` with the relevant upload ranges and draw span. Hosts can reuse the CPU draw list immediately and submit multiple prepared lists before the next frame. The renderer uses `bytemuck` to upload existing core vertices and uses `Uint32` index buffers.

Texture providers receive the entire `Draw`. `AtlasTextureMap` resolves indexed pages through the atlas identity and page index. Texture binding keys remain unambiguous when different skeleton assets use the same filename. Pipeline selection respects normal, additive, multiply and screen blend modes, straight and premultiplied alpha, two-color tint, sample count and optional depth testing. Atlas pages retain their sampler metadata and original color/alpha encoding.

## 8. Bevy integration

`SpineRuntime` is an ordinary `Send + Sync` ECS component holding the independently mutable runtime and its reusable render data. Bevy 0.20 can step instances through a parallel query. Asset generations define when the instance must be recreated, and `SpineReady` plus `SpineLifecycleEvent` describe instance transitions.

`Spine2dPlugin` registers `.spine.json`, `.skel` and `.atlas`, with a configurable opt-in for plain `.json` and a shared `LoadLimits` value. Atlas assets declare ordered texture dependencies. Runtime creation waits for the corresponding assets and resolves page dimensions before rendering.

Control components and queued command messages configure animation state, animation/skin, skeleton controls and host-transform physics movement. `SpineSystemSet` exposes cleanup, spawn, config, command, update and render phases for scheduling. `SpineRuntimeState`, `SpineBounds` and owned animation-event messages support gameplay inspection.

One `SpineMaterial` and a WESL shader provide the Bevy 2D rendering path. Material pipeline keys encode blending and premultiplied alpha, and material/sampler caching uses the texture asset and atlas sampler information. Reusable child meshes display the core's draw batches in order.

## 9. Web integration

The web viewer builds for `wasm32-unknown-unknown` using the same core and wgpu 31 renderer. Initialization attempts WebGPU and then WebGL2. A successful backend owns the surface and resources for the current viewer. Resize, surface recovery and renderer errors are managed at the host boundary. The native test build exercises viewer state and backend selection without requiring a browser GPU. Trunk serves bundled demo assets and optional locally prepared example manifests.

## 10. Reproducible tests and source distribution

Use the pinned C++ runtime as a local oracle. Source checkout and exported assets stay in ignored reference/asset directories or paths supplied by the caller. The four golden directories under `spine2d/tests/golden/` hold recorded pose and geometry outputs. When updating the baseline, re-record all affected goldens and run the full parity gate.

Synthetic behavior, validation, concurrency and allocation tests run without upstream files. The `upstream-smoke` feature opts in to local exported assets and oracle comparisons. Criterion measures parse, animation, transforms and rendering. CI tests feature combinations on stable and Rust 1.98, including integration crates and the actual WebAssembly target.

Project runtime code is an independent, clean-room Rust implementation licensed under MIT OR Apache-2.0. Upstream source and example assets are local reference inputs and retain their own license conditions. The tracked C++ files are oracle driver programs, and the published core package excludes `tests/**`. See the [license and source-boundary review](upstream-audit-4.3-latest.md#license--source-boundary-review) for the tree and packaging checks.
