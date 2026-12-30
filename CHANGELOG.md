# Changelog

This project follows a pragmatic changelog format during early development.
Version numbers follow SemVer, but the public API is expected to change rapidly until `1.0`.

## [0.7.1]

Version 0.7.1 is a backward-compatible release that adds streaming bounded Spine 4.3 JSON deserialization, per-region atlas UV bounds and a zero-allocation `SkeletonRenderer::emit` custom-vertex pipeline, uniform model inspection and standalone `LoadLimits` re-checking, and two atlas/bounds correctness fixes. All four workspace crates stay `#![forbid(unsafe_code)]`, add zero new dependencies, and preserve the 48-byte `Vertex` layout.

### Added

- **Streaming bounded JSON deserialization (`json` feature)**: Rebuilt the Spine 4.3 JSON loader on streaming `DeserializeSeed` visitors that enforce `LoadLimits` (bones, slots, skins, attachments, vertices, sequences, animations, timelines, frames, and cumulative `max_decoded_bytes`) and Spine version checks fail-fast during deserialization with zero `serde_json::Value` or untagged/tagged serde content buffering, while dropping the unused `indexmap/serde` and `serde_json/preserve_order` features (removing transitive `foldhash` from the `json` dependency tree).
- **Custom vertex & 2D normal-map rendering pipeline**: Added `#[non_exhaustive] RenderPart<'a>` (`vertex_count()`, `uv_bounds()`, `uv_bounds_inset()`) and `SkeletonRenderer::emit(&mut self, skeleton, atlas, impl FnMut(RenderPart<'_>))` sharing the single authoritative clipping, UV, and sequence pipeline with `append()`, paired with `Atlas::{find_region_index, region, page_region_indices, has_unresolved_page_sizes}` and `AtlasRegion::{uv_bounds, uv_bounds_inset}` so custom shaders and 2D normal-map hosts can clamp UVs per region or index a static GPU storage buffer without bloating the default 48-byte `Vertex` or splitting single-page draw calls.
- **Uniform model inspection & standalone limit re-checking**: Added `Timeline::{frame_count, duration}`, `BoneTimeline::{frame_count, duration}`, `PathConstraintTimeline::{frame_count, duration}`, and `PhysicsConstraintTimeline::{frame_count, duration}` across all 19 top-level / 37 leaf variants; added `AttachmentData::{path, vertices, vertex_count, compute_world_vertices_into}`, made `AttachmentData::sequence()` unconditional, added `SkeletonData::is_nonessential()`, and added `SkeletonData::check_limits(&LoadLimits)` and `Atlas::check_limits(&LoadLimits)` for re-checking cached, edited, or hot-reloaded assets against stricter scene budgets.
- **Zero-allocation render bounds, indexed draw-list bounds & queue observability**: Added `SkeletonRenderer::render_bounds()` reusing the renderer's scratch buffers for zero steady-state allocations, `DrawList::{bounds, bounds_min_max}` scanning indexed triangles in `O(I)` time (adopted by `spine2d-bevy`'s `SpineRuntime::bounds()`), and `AnimationState::{pending_event_count, is_queue_deferred}` for command-phase deferral and unwind-recovery diagnostics.

### Fixed

- **180°/270° rotated atlas regions and `Region` UVs**: Fixed `Atlas` packed dimensions (`packed_width`/`packed_height` swap for `270°`), `Region` attachment local trim dimensions for `270°`, and `Region` attachment page UV mapping for `180°` and `270°` so `Region` and `Mesh` attachments match identically across all four packing angles (`0°`, `90°`, `180°`, `270°`) with and without `Atlas::flip_v()`.
- **Non-finite vertex handling in bounds queries**: Fixed `Skeleton::render_bounds()` and `Skeleton::estimate_bounds()` so a mixture of finite and `NaN`/infinite contributing vertices consistently returns `None` instead of silently ignoring `NaN` via IEEE `f32::min`/`max`, matching `DrawList::{bounds, bounds_min_max}`.

### Documentation

- **Host Integration Best Practices**: Updated [docs/host-integration.md](https://github.com/Latias94/spine2d/blob/main/docs/host-integration.md) with standalone `check_limits` & uniform inspection guidance, `Atlas::has_unresolved_page_sizes()`, `AnimationState` queue diagnostics, custom 2D normal-map `LitVertex` + `SkeletonRenderer::emit` + static GPU storage buffer patterns, and zero-allocation `render_bounds()` / `DrawList::bounds_min_max()` / `compute_world_vertices_into()` workflows.

## [0.7.0]

Version 0.7.0 adds a zero-extra-dependency Spine 4.3 `.skel` binary encoder, panic-safe RAII command-phase event capture on `AnimationState`, a comprehensive Host Integration Best Practices guide, `#![forbid(unsafe_code)]` across all four workspace crates, and broad runtime/codec/host hardening. Upgrade `spine2d`, `spine2d-wgpu`, and `spine2d-bevy` together to `0.7`.

### Migration Notes (v0.6 to v0.7)

- **`spine2d::Error` is now `#[non_exhaustive]`** and adds `Error::BinaryEncode` (under the `binary` feature) so future `0.7.x` patch releases can add diagnostics without breaking downstream `match` expressions. Add a wildcard `_ => ...` arm to exhaustive `match` blocks on `Error`.
- **Strict Spine 4.3 JSON schema**: Removed pre-4.3 legacy field aliases (`"target"` on path constraints — use official Spine 4.3 `"slot"`, `"target"` on transform constraints — use `"source"`, and `"deform"` on mesh attachments).

### Added

- **Spine 4.3 `.skel` binary encoder (`binary` feature)**: Added `SkeletonData::to_skel_bytes()`, `SkeletonData::to_skel_bytes_with_options(SkelEncodeOptions)`, `SkelEncodeOptions` (re-exported at crate root), and `Error::BinaryEncode` for zero-extra-dependency, `#![forbid(unsafe_code)]` offline JSON-to-`.skel` asset cooking (including Base64 header hash encoding, sparse linked-mesh metadata retention, and LIS minimal draw-order offsets).
- **RAII command-phase event capture on `AnimationState`**: Added `EventQueueGuard`, `AnimationState::defer_events()`, `AnimationState::capture_events()`, and `AnimationState::flush_events()` so hosts can batch `set_animation` / `add_animation` / `clear_track*` calls and capture `Start` / `Interrupt` / `End` / `Dispose` records alongside `update_with_events` / `apply_with_events` without error-prone manual `disable_queue()` / `enable_queue()` pairs. `spine2d-bevy` now uses `defer_events()` internally.
- **`AtlasFilter` sampling helpers**: Added `AtlasFilter::{is_texel_linear, mag_is_linear, min_is_linear, mipmap_is_linear, uses_mipmaps}` as a single source of truth shared by `spine2d-wgpu` and `spine2d-bevy`.
- **Bounded Bevy pending command queue**: Added `Spine::with_pending_command_limit()` (default 256 per entity) and self-contained demo assets in `spine2d-bevy/assets/demo/`.
- **Host Integration Best Practices guide**: Added `docs/host-integration.md` (linked from `README.md`, crate root docs, and `docs/decisions.md`) covering minimal runtime features, offline `.json` → `.skel` cooking, panic-safe command-phase event capture, zero-allocation loops, concurrency & hot-reload, the 48-byte `Vertex` + encoded-sRGB two-color tint + 4-blend-mode GPU contract, and `SkeletonBounds` / `SkeletonPhysicsMovement`.

### Changed & Hardened

- **Codec unification & stricter validation**: Extracted shared JSON/binary loader logic into `spine2d/src/codec.rs`, enforced `LoadLimits::max_decoded_bytes` pre-allocation element charging across both loaders, expanded `SkeletonData::validate()` finiteness checks across header/bones/slots/attachments/constraints/timelines, replaced allocation-heavy `to_string().powf()` curve parsing, and dropped pre-4.3 legacy serde field aliases (`PathConstraintDef` now uses official Spine 4.3 `"slot"`).
- **Runtime, rendering & solver hardening**: Split large runtime modules (`animation_state/`, `animation/`, `skeleton/{skin,bounds}`), reused pre-sorted `SkeletonData::ordered_constraint_entries()` in `Skeleton::constraints()` and `rebuild_update_cache()`, hardened `AnimationState` listener unwind safety and `rebind_data` atomicity, fixed `PhysicsResetTimeline` INF recursion, zero-mass physics reciprocal guard, 5-constraint `set_active` runtime symmetry, upstream zero-duration slider alignment (`50a35875f`), `SequenceTimeline` f32 rounding parity, `DrawListOptions::max_indices_per_draw < 3` / oracle `< 0xffff` batching, `SkeletonBounds` asset identity & finite AABB checks, and unified `SkeletonClipper` UV/position clipping.
- **Host crates, safety & dependencies**: Enforced `#![forbid(unsafe_code)]` across all four workspace crates (including `spine2d-web`); split `binary/encode/` into cohesive submodules (`mod`, `constraints`, `attachments`, `animations`) and streamlined `DrawKey`, clipping triangles, `EventData::with_setup_pose`, `Skeleton::constraints_mut()` (single-allocation in-place ordering), and IK/path/vertex parameter structs (removing 13 `too_many_arguments` suppressions); refreshed `Cargo.lock` across 60 packages to the latest Rust 1.98-compatible releases (`indexmap 2.15.0`, `thiserror 2.0.27`, `bevy_egui 0.43.2`, `wasm-bindgen 0.2.131`, `web-sys`/`js-sys 0.3.108`, etc.); fixed `spine2d-bevy` shared PNG `is_srgb` pollution, `mix_duration` override delay/track_end handling, finite-float validation, and `Disabled` entity mesh visibility; fixed `spine2d-wgpu` `MipMapLinearNearest`/`MipMapNearestLinear` mag-filter mapping and shared GPU test device; fixed `spine2d-web` fault mutex poison recovery and partial multi-page atlas error reporting; added `.config/nextest.toml` GPU serialization and expanded CI checks.

## [0.6.0]

Version 0.6.0 rebuilds the core around Spine 4.3@`75a8048c`, shared immutable asset data, independently mutable runtime instances, and reusable rendering buffers. Upgrade the runtime and renderer crates together. Source compatibility with v0.5 requires the following migrations.

### Breaking Migration Guide (v0.5 to v0.6)

#### Dependencies and features

| v0.5 | v0.6 migration |
| --- | --- |
| Rust 1.95 minimum | Rust **1.98** minimum, using the 2024 edition. |
| wgpu 29 (default) or wgpu 30 (opt-in) | Upgrade to **wgpu 31**. Remove the `wgpu-29` and `wgpu-30` features and dependency aliases from both native and web integrations. `spine2d_wgpu::wgpu` re-exports wgpu 31. |
| Bevy 0.19, `bevy_egui` 0.41 | Upgrade to **Bevy 0.20** and, for the Bevy viewer/inspector examples, **`bevy_egui` 0.43**. |
| Renderer `json`, `webgl` and a backend selector | Enable `json` and/or `binary` for the desired loaders, and `webgl` for WebGL2 support. The renderer has empty defaults and supports `--all-features`. The web viewer enables both loaders and WebGL2 itself. |
| Core dependencies included `byteorder` and unconditional `indexmap` serialization support | `spine2d` still defaults to an empty feature set. `json` enables `serde`, `serde_json` and `indexmap/serde`. `binary` uses standard-library decoding and works independently. Minimal normal/build dependencies exclude `serde`, `serde_core` and `byteorder`. |
| Application-specific GPU vertex conversion | Enable the new optional core `bytemuck` feature for `Vertex: Pod + Zeroable`. `spine2d-wgpu` enables it automatically. |
| `upstream-smoke` | Retained for repository development. Provide local Spine 4.3 exports through `SPINE2D_UPSTREAM_EXAMPLES_DIR` or `repo-ref/spine-runtimes/examples`. |

```toml
[dependencies]
spine2d = { version = "0.6", features = ["json", "binary"] }
spine2d-wgpu = { version = "0.6", features = ["json", "binary"] }
```

#### Core runtime, model and loading

The public API uses Rust-style property getters. Remove `get_` from ordinary read accessors and use the corresponding `*_mut` method when mutation is supported. Several methods also change return types or semantics, as listed below.

| v0.5 API | v0.6 API and migration |
| --- | --- |
| `SkeletonData::get_bones()`, `get_slots()`, `get_skins()`, `get_default_skin()` | `bones()`, `slots()`, `skins()`, `default_skin()`. Header and model accessors likewise use `name()`, `version()`, `hash()`, `width()`, `height()`, etc. |
| `SkeletonData::get_animations()`, `get_events()`, `find_animation()`, `find_event()` | `animations()` and `events()` return slices of `Arc<Animation>` and `Arc<EventData>`. The lookup methods return borrowed `Arc` references. Clone the `Arc` to retain a shared immutable asset. |
| `Skeleton::get_data()`, `get_bones[_mut]()`, `get_slots[_mut]()`, `get_root_bone()` | `data()`, `data_arc()`, `bones[_mut]()`, `slots[_mut]()`, `root_bone()`. New `find_bone_mut()` and `find_slot_mut()` support named mutation. |
| `Skeleton::get_draw_order()`, `get_draw_order_pose()`, `get_draw_order_mut()` | `draw_order()` reads the effective applied order, `draw_order_pose()` and `draw_order_pose_mut()` access the unconstrained order. |
| `Skeleton::get_constraints()`, `get_constraints_mut()`, mutable `find_constraint()` | `constraints()`, `constraints_mut()`, read-only `find_constraint()` and `find_constraint_mut()`. Typed constraint slices are available directly on both data and runtime. |
| `Skeleton::get_update_cache()` | `update_cache_items()`. `ConstraintRef::get_data()` becomes `data()`. |
| `Skeleton::update_world_transform_with_physics(physics)` | `Skeleton::update_world_transform(physics)`. Advance `Skeleton::update(delta)` for physics time, then evaluate transforms. |
| Static `Bone::set_y_down()` and `Bone::is_y_down()` | `skeleton.set_y_down(bool)` and `skeleton.is_y_down()` operate on each instance independently. `scale_y()` includes the Y-axis convention, and `raw_scale_y()` returns the stored scale. |
| `Bone::get_children(&skeleton)` returning a vector | `children(&skeleton)` returns an iterator. `data_index()` and `parent_index()` expose the corresponding indices. |
| `Bone::get_x()`, `get_rotation()`, `get_applied_rotation()`, `set_applied_rotation()` and similar accessors | `x()`, `rotation()`, `applied().rotation`, `applied_mut().rotation = value`. `pose()` / `pose_mut()` expose `BoneLocalPose` for raw local transforms. Constraints expose analogous raw and applied pose accessors. |
| `Slot::get_attachment(&skeleton)`, `get_applied_attachment(&skeleton)` | `attachment()` and `applied_attachment()` resolve directly from the slot's stored shared attachment. Read `pose()` and `applied()` for sequence, deform and tint state, or use accessors such as `applied_deform()`. |
| `SlotData::get_attachment_name()` returning `&str` | `attachment_name()` returns `Option<&str>`, and `set_attachment_name()` takes `Option<&str>`. |
| `Skeleton::get_skin()`, `set_skin(Some(name))`, `set_skin(None)` | `skin()`, fallible `set_skin(name)?`, and `clear_skin()`. `active_skin()` distinguishes no skin, a named skin and a custom skin. |
| `Skeleton::set_skin_data(Some(&skin))` | Compose a `SkinData` for the skeleton, then call `set_custom_skin(Arc::new(skin))?`. For a cleared skin use `clear_skin()`. `SkinData::for_skeleton(name, data.id())` binds custom skins to their source data. |
| `SkinData::get_attachments()`, `get_attachment()`, `get_constraints()` | `attachments()`, `attachment()`, `constraints()`. `attachment_arc()` exposes shared ownership. `add_skin()` (shared references) and `copy_skin()` (independent copies with linked mesh geometry) now return `Result<(), Error>` and reject mismatched `SkeletonDataId`s atomically. |
| `Skeleton::set_attachment(slot, name)` | `set_attachment(slot, Some(name))?`. Pass `None` to clear an attachment. Unknown slot names return an error. An unresolved attachment name clears the slot, following upstream attachment lookup semantics. |
| `Skeleton::get_attachment()` / `get_attachment_by_slot_name()` | `attachment()` / `attachment_by_slot_name()`. |
| `Skeleton::get_bounds()` | `estimate_bounds()` for a fast unclipped AABB. Use `render_bounds(Some(&atlas), &mut clipper)` for atlas- and clipping-aware visible bounds, and `SkeletonBounds` for bounding-box attachment hit tests. |
| `SliderConstraintData::get_time()` / `set_time()` and `get_mix()` / `set_mix()` | `setup_time()` / `set_setup_time()` and `setup_mix()` / `set_setup_mix()`. The runtime slider has `time()`, `mix()`, `applied_time()` and `applied_mix()`. `SliderConstraintData::get_loop()` / `set_loop()` become `looped()` / `set_looped()`. |
| `Animation::get_timelines()` / `TimelineRef`, `get_bones()` | Iterate the ordered `Timeline` enum through `timelines()`, and use `bones()` for the cached affected-bone slice. Use `Animation::from_timelines()` or `set_timelines()` when building animations programmatically. |
| Previously stored timeline property IDs | Recompute with `Timeline::property_ids()` and the v0.6 property helpers. IDs are local to the owning skeleton data and have a new 64-bit layout. |
| Individual event `get_int()` / `get_float()` and `get_string()` methods | `int_value()`, `float_value()` and `string()` on `Event` and `EventSetupPose`, with `data_arc()` for the shared event definition. |
| `Atlas::get_pages()`, `get_regions()`, `AtlasRegion::get_*()` | `pages()`, `regions()` and property getters such as `page()`, `name()`, `degrees()`, `u()`, `v()`. Region custom metadata uses `custom_names()` and `custom_values()`, including split/pad fields formerly exposed separately. `Atlas::parse()` and `FromStr` are available. |
| `from_json_str[_with_scale]()` and `from_skel_bytes[_with_scale]()` | Existing constructors return validated `Arc<SkeletonData>` using default `LoadLimits`. Use `from_json_str_with_limits(text, scale, limits)` or `from_skel_bytes_with_limits(bytes, scale, limits)` to select a budget, and `Atlas::parse_with_limits(text, &limits)` for atlas text. |
| Matching on individual `Error::JsonUnknown*` / `JsonInvalid*` field variants | Update error matches to the consolidated contextual `JsonParse`, `BinaryParse`, `AtlasParse`, `Validation` and `LimitExceeded` categories as appropriate. Dedicated version, color and curve errors remain. |

#### Animation state and events

| v0.5 API | v0.6 API and migration |
| --- | --- |
| Mutable `AnimationStateData::get_skeleton_data()` | `skeleton_data()` returns `&Arc<SkeletonData>`. Construct a fresh mix configuration and runtime when the underlying data is reloaded. |
| `get_default_mix()` / `get_mix(from, to)` | `default_mix()` / `mix(from, to)` or `mix_by_name(from, to)`. |
| Infallible `set_default_mix()`, `set_mix()` and empty-animation requests | Handle `Result`. All public mix-duration setters require finite, non-negative durations. `set_mix()` also validates names and bound animation identities. |
| `set_animation()` / `add_animation()` returning a handle directly, including borrowed `&Animation` inputs | Handle `Result<TrackEntryHandle, Error>`. Pass a name, an `Arc<Animation>`, a borrowed `&Arc<Animation>`, or an owned `Animation`. Use a shared animation from `find_animation()` when retaining identity. |
| `TrackEntryHandle::set_animation(&mut state, &animation)` | Pass an `Arc<Animation>` and handle `Result<()>`. |
| `AnimationState::get_data()` | Use `data()` for inspection and `data_mut()` (returning a scoped `AnimationStateDataMut<'_>` guard) to configure mixes safely without swapping `SkeletonData` out from under active tracks. Call `rebind_data()` to replace the underlying data while clearing tracks. |
| `AnimationState::get_track(index)` and `get_tracks()` returning an allocated vector | `track(index)`, `track_count()` and `tracks()`, an exact-size iterator over sparse current entries. |
| `TrackEntry::get_animation()`, `get_loop()`, `get_time_scale()`, `get_track_time()` | `animation()`, `animation_arc()`, `looped()`, `time_scale()`, `track_time()`. Other track properties follow the same getter naming. |
| `TrackEntryHandle::get_next()`, `get_previous()`, `get_mixing_from()`, `get_mixing_to()` | `next(&state)`, `previous(&state)`, `mixing_from(&state)`, `mixing_to(&state)`. `entry(&state)` continues to check handle lifetime and state ownership. |
| `TrackEntryHandle::get_animation_state()` | Keep the owning `AnimationState` explicitly and resolve the handle with `entry(&state)`. |
| Infallible `TrackEntryHandle::set_mix_duration()` / `set_mix_duration_with_delay()` | Handle `Result<()>`, and use valid durations. |
| `AnimationState::get_manual_track_entry_disposal()` | `manual_track_entry_disposal()`. Manual disposal and queue controls remain available. |
| Calling `apply(&mut skeleton)` after swapping skeleton data | Recreate the state for the new `SkeletonDataId`. `apply()` reports `false` on an identity mismatch, and `try_apply()` returns `Error::SkeletonDataMismatch`. |
| Listeners backed by `Rc`, `RefCell` or other thread-local captures | `AnimationStateListener` and `TrackEntryListener` now require `Send + Sync`. Use thread-safe shared captures or collect owned `AnimationEventRecord` values with `update_with_events()` and `apply_with_events()` / `try_apply_with_events()`. |

#### Rendering and host integrations

| v0.5 API | v0.6 API and migration |
| --- | --- |
| `build_draw_list()` / `build_draw_list_with_atlas()` | Keep a `SkeletonRenderer` and `DrawList`, then call `renderer.render(&skeleton, atlas_option, &mut draws)`. |
| `append_draw_list()` / `append_draw_list_with_atlas()` | `renderer.append(&skeleton, atlas_option, &mut draws)`. Clear the output once per frame to aggregate several skeletons. |
| Per-draw `String` texture paths | `Draw::texture_path` is `Arc<str>`. Bind indexed pages by `Draw::atlas_id` and `page_index`, which distinguish separate atlases with equal page filenames. |
| Draw splitting by color and 16-bit oracle limits | Normal batching uses 32-bit indices and coalesces compatible adjacent draws. For C++ render-command diagnostics, use `SkeletonRenderer::with_options(DrawListOptions::oracle_compatible())`. |
| `SpineRenderer::upload()` followed by `render(pass, &draw_list, textures)` | `begin_frame()`, then `prepare(device, queue, &draw_list)` returning `Result<PreparedDraw, PrepareError>`, then `render(pass, &prepared, textures)`. Prepare multiple lists in one frame and submit them before the next `begin_frame()`. |
| wgpu `TextureProvider::bind_group_for(&str)` and `HashMapTextureProvider` | Implement `SpineTextureProvider::bind_group_for(&Draw)` or use `AtlasTextureMap::default()`. Add page bindings with `insert(atlas.id(), page_index, binding)` or `insert_path(path, binding)`, and reclaim them with `remove_atlas(atlas.id())`. |
| `present_surface_texture(queue, texture)` compatibility helper | Use the wgpu 31 `queue.present(texture)` API. |
| Native egui `spine_runtimes spineboy run --speed ...` example | The native viewer now uses `--skeleton <file> --atlas <file> --anim <name>` and supports `.skel`, `--anim2`, `--skin`, `--time`, `--physics` and offscreen `--screenshot`. The example requires `json,binary`. |
| Unit `Spine2dPlugin` and automatic plain `.json` registration | `Spine2dPlugin::default()` registers `.spine.json`, `.skel` and `.atlas`. Opt in to plain `.json` with `register_plain_json_extension: true`. Set the plugin's `load_limits` to configure asset budgets. |
| `Spine::get_skeleton_handle()`, `get_atlas_handle()`, `get_animation_name()`, `get_skin_name()`, `get_loop()` | `skeleton_handle()`, `atlas_handle()`, `animation_name()`, `skin_name()`, `looped()`. Other Bevy wrapper getters use the same Rust naming as the core. |
| `SpineAnimationStateConfig::get_default_mix()` / `get_mixes()`, `SpineSkeletonControl::get_physics()` / `get_time_override()`, `SpineRuntimeState::get_tracks()` / `get_bounds()` | `default_mix()` / `mixes()`, `physics()` / `time_override()`, `tracks()` / `bounds()`. Track snapshots use accessors such as `animation_name()`, `track_time()` and `looped()`. |
| `SpineFlipY(true)` / `get_flip_y()` | `SpineFlipY::flipped()` or `SpineFlipY::new(true)`, and `flip_y()`. Use `SpineSkeletonControl::with_y_down()` when configuring the solver's coordinate system. |
| `SpineSkeletonAsset::get_data()` / `SpineAtlasAsset::get_atlas()` | `data()` / `atlas()` return shared asset references. `SpineAtlasAsset::new(atlas, page_images)` takes Bevy image handles in atlas-page order and returns `Result`. The atlas loader registers texture dependencies. |
| `SpineAnimationEvent.animation_name: String` and `track_time` | Read `animation_name()` or the shared `animation: Arc<Animation>`. Event snapshots include `entry: TrackEntryHandle` and the track index. Use runtime track state for live playback time. `SpineAnimationEventKind` re-exports the core event enum. |
| Centralized non-send Bevy runtime storage | Runtime instances are normal `SpineRuntime` ECS components. Use `SpineReady`, `SpineRuntimeState`, `SpineBounds`, lifecycle/animation messages and `SpineRuntime` read accessors for queries. Apply changes using the existing control components and commands, ordered through `SpineSystemSet`. |
| Unknown animation or skin names in Bevy controls | Runtime control handling uses the fallible core API, reporting invalid requests while retaining the current valid playback or skin. |

### Runtime correctness and upstream alignment

- Pin the reproducibility baseline to `75a8048c23631ca7f4bc03683bdb95e0ba649b89` (Spine 4.3). Preserve world transforms across constraint updates, align mixing/track-end and rotation behavior with upstream #3184, and correct clipping and triangulation behavior from #3206/#3209.
- Keep raw and applied poses distinct for constrained bones, slots, constraints and draw order. Reset applied poses in place at each world-transform update to avoid accumulating prior constraint output. Each skeleton selects its own Y-axis convention, including Y-down physics forces.
- Follow the named libGDX slider fix (U5, `f83b75ea9`) for cross-slot linked mesh deformation and sequence timelines, and the TypeScript clipping lifecycle fix (U6, `966736b7a`) for ending one clip and starting the next at the same slot. Skip animation timeline updates to inactive constraints, consistent with libGDX and TypeScript.
- Use per-skeleton attachment and sequence identities and full-width property keys to avoid timeline ID collisions on larger models (U7). Preserve file declaration order and first-match name lookup semantics.
- Align transform self-references, IK inherit early-outs, slider time wrapping and binary setup defaults, attachment sequence preservation, reverse event sampling and runtime skin composition. Add reusable bounding-box hit testing and host-transform physics movement with opt-in translation and rotation inheritance.

### Safe loading and concurrency

- Enforce shared `LoadLimits` for JSON, binary (including strict 32-bit varint decoding) and atlas input sizes, cumulative decoded payload budgets, table sizes, geometry, timelines, sequence metadata, sparse skin attachment maps and linked-mesh resolution. JSON and binary loaders validate the decoded skeleton through `SkeletonData::validate()` before returning it.
- Harden runtime solvers and loaders against adversarial inputs: bounded physics sub-steps (`MAX_PHYSICS_SUBSTEPS` + exact no-progress detection), non-finite timestamp and transform rejection, `i64` sequence indexing, iterative graph/reset traversals, unwind-safe listener draining with generation-checked unregistration, and `Arc<str>` interned binary string tables, events and atlas paths.
- Report structured loading, validation and mix-duration errors. Use `SkeletonDataId` to detect inconsistent loaded animation, skin and runtime bindings, and `AtlasId` plus page index to identify textures across independent atlases.
- Primary data, runtime, renderer and bounds types (including `PhysicsMovementTransform` at the crate root) satisfy `Send + Sync`. Share immutable assets and advance separate runtime instances concurrently with no process-global coordinate switch. The `spine2d`, `spine2d-wgpu` and `spine2d-bevy` libraries forbid unsafe code.

### Rendering and steady-state performance

- Eliminate per-frame core heap allocations in the regression-tested animation, physics/world-transform and draw-list loop after warm-up (2×–2.5× faster total per-frame CPU and 3.3×–5.6× faster `apply` compared to v0.5). Animation-state entry and event buffers, applied poses, clipper and triangulation buffers, shared `Arc<str>` event/atlas strings, and renderer scratch storage retain capacity. Five allocation regressions verify 200 zero-allocation frames across embedded fixtures, alternating atlases/string events, and spineboy, tank and snowglobe exports.
- Use a layout-checked 48-byte GPU-ready `Vertex` and `u32` indices. Both `spine2d-wgpu` (wgpu 31) and `spine2d-bevy` (Bevy 0.20) unify onto Spine's encoded-sRGB two-color tint contract across all four blend modes and straight/PMA textures (fixing straight-alpha double `light.a` weighting in `spine.wgsl` and loading `.atlas` pages as `Rgba8Unorm` in Bevy with per-texel sRGB recovery for manual `Rgba8UnormSrgb` PMA images, plus `lod_max_clamp: 0.0` on non-mipmap samplers).
- Bevy 0.20 advances per-entity runtimes in parallel with a single specialized `SpineMaterial`, generation-aware hot-reload, pixel-only image updates without restarting playback, static Z-swap transparent reordering, `Disabled` entity pool cleanup, and `SpinePhysicsMovement` backed by the public `PhysicsMovementAdapter`.
- The browser viewer (`spine2d-web`) uses the same wgpu 31 draw contract with WebGPU initialization followed by WebGL2 fallback, streaming bounded fetches, early load-generation cancellation, explicit renderer error states, local drag-and-drop preview, cursor-anchored pan/zoom, physics/background switchers, and a live telemetry HUD. It now bundles two clean-room hand-painted Spine 4.3 showcase rigs (**Astral Mage** with layered occlusion, 6 Physics constraints, weighted meshes, blinking eyes, additive spell VFX, 3 skins & 8 Bézier animations; **Arcane Lantern** with a Physics pendulum chain, stained-glass clipping window & 2 skins) and publishes automatically to GitHub Pages.
- Migrate tag-triggered crates.io publishing in `.github/workflows/release.yml` from static `CARGO_REGISTRY_TOKEN` secrets to crates.io OIDC Trusted Publishing (`rust-lang/crates-io-auth-action`) scoped to the `crates.io` GitHub Actions environment.

### Parity, documentation and verification

- Refresh 358 C++ oracle goldens covering JSON and binary pose and render scenarios. Add five core integration-test suites (U1–U7 regressions, security & validation, audit hardening, runtime ergonomics & concurrency, zero-alloc steady state), GPU readback tests on both wgpu and Bevy, and 20 Criterion benchmarks.
- Enable `#![warn(missing_docs)]` across `spine2d`, `spine2d-wgpu` and `spine2d-bevy`, add runnable doctests and CI `cargo doc -D warnings` gates, and refresh all native, Bevy and core examples (including a new zero-asset `quickstart` example and auto-discovery in viewers).
- Test all six core feature combinations, verify the minimal dependency tree, validate the real `wasm32-unknown-unknown` target on stable Rust and MSRV 1.98, and refresh `Cargo.lock` (`serde 1.0.230`, zero yanked crates). See the [parity matrix](https://github.com/Latias94/spine2d/blob/main/docs/parity.md) and [upstream audit](https://github.com/Latias94/spine2d/blob/main/docs/upstream-audit-4.3-latest.md) for coverage, results and the source-boundary review.

## v0.5.0

### Migration notes

- JSON animation loading now accepts only the official Spine 4.3 timeline names and fields. Replace Rust-only camel-case bone timeline aliases with the official lowercase names, rotate `angle` with `value`, and path key `position`/`spacing` with `value`; unknown non-empty bone and slot timelines now return contextual errors.
- Remove the unused `spine2d/glam` feature. It exposed no API or runtime behavior, so consumers should delete it from their feature lists.
- Remove `Error::JsonTwoColorTimelineRequiresDarkSlot` because the official loader accepts two-color timelines without a setup dark color; unknown non-empty bone and slot timelines now use `JsonUnknownBoneTimeline` and `JsonUnknownSlotTimeline`.

### Renderer compatibility

- Upgrade `spine2d-wgpu` from wgpu 27 to wgpu 29 by default and add an opt-in wgpu 30 backend. Exactly one backend feature must be enabled: builds that disable default features must explicitly select `wgpu-29` or `wgpu-30`, and renderer checks must test them separately instead of using `--all-features`. `spine2d-web` mirrors the same selection.
- Add an opt-in `spine2d-wgpu/webgl` backend and enable it in `spine2d-web`, allowing the web viewer to fall back to WebGL2 when a browser exposes WebGPU but cannot create an adapter.
- Upgrade the viewer ecosystem to egui 0.35, bevy_egui 0.41, and pollster 1.0 while keeping Bevy 0.19; refresh compatible direct and transitive dependency patches across the workspace.

### Fixed

- Decode an omitted physics `mix` timeline value as `1` for named and global physics constraints, matching the official C++ and TypeScript runtimes and fixing interpolation through the restored default ([#5](https://github.com/Latias94/spine2d/issues/5)).
- Match Spine 4.3 JSON timeline defaults and dispatch semantics for slot alpha, transform scale mixing, unknown path/physics/slider timelines, empty timelines, and two-color timelines without a setup dark color.
- Preserve JSON timeline frame order and last-frame duration, ignore the final frame's unused `curve`, and use official input-order searches during playback for hand-authored and malformed input.
- Use the official rotate `value` field in the bundled web demo so its `spin` animation changes the root pose instead of silently decoding to zero rotation.
- Correct the `spine2d-bevy` package metadata so its documentation link opens the Bevy integration API.
- Keep native renderer examples alive across transient surface states, recreate lost web surfaces, and stop the web animation loop after fatal surface failures.

### Tooling

- Validate both wgpu 29 and 30 renderer paths plus both real `wasm32-unknown-unknown` web builds in CI and before tagged releases.
- Stream Git transfer progress and report file import progress while preparing official web example assets.
- Run the bundled web demo regression test in CI and validate version/release-note metadata before publishing a tag.

## v0.4.0

### Migration notes

- The core Rust API now follows the official Spine C++ runtime more closely. Runtime, model, event, and atlas types favor explicit getters/setters, typed handles, named lookup methods, and narrower field visibility; migrate code that accessed fields or Rust-only convenience helpers to the new accessor surface.
- `AnimationState` and `TrackEntry` removed Rust-only mix removal, snapshot, convenience, index, and time helpers. Use direct mix accessors, handle-bound entry reads, current/queued entry accessors, and the C++-aligned track-entry getters/setters instead.
- `SkeletonData` and atlas lookups now follow C++ ordering and naming more closely. Skins/events stay ordered, named lookups scan by name, atlas regions are found with `find_region`, and C++ page/region metadata is exposed through getters.
- Bevy animation-state configuration now uses `SpineAnimationStateConfig` instead of the temporary `SpineAnimationMixes`; mix data is configured through `SpineAnimationStateConfig` or `SpineAnimationCommand::{set_default_mix,set_mix,clear_mix_data}`, and the Rust-only `remove_mix` command was removed.
- Per-entry Bevy playback options now use `SpineTrackEntrySettings` through settings-bearing animation commands, so gameplay code no longer needs to store raw runtime track-entry handles.
- Bevy wrapper names now make names, handles, and runtime objects explicit:

| Old API | New API |
| --- | --- |
| `Spine::with_animation(...)` | `Spine::with_animation_name(...)` |
| `Spine::with_skin(...)` | `Spine::with_skin_name(...)` |
| `Spine::get_animation()` | `Spine::get_animation_name()` |
| `Spine::get_skin()` | `Spine::get_skin_name()` |
| `Spine::get_skeleton()` / `set_skeleton(...)` | `Spine::get_skeleton_handle()` / `set_skeleton_handle(...)` |
| `Spine::get_atlas()` / `set_atlas(...)` | `Spine::get_atlas_handle()` / `set_atlas_handle(...)` |
| `SpineAnimationCommand::set(...)` / `add(...)` | `SpineAnimationCommand::set_animation(...)` / `add_animation(...)` |
| `SpineAnimationCommand::set_empty(...)` / `add_empty(...)` | `SpineAnimationCommand::set_empty_animation(...)` / `add_empty_animation(...)` |
| `SpineAnimationCommand::clear_mixes(...)` | `SpineAnimationCommand::clear_mix_data(...)` |
| `SpineSkeletonControl::with_time(...)` | `SpineSkeletonControl::with_time_override(...)` |
| `SpineTrackEntrySettings::with_looped(...)` | `SpineTrackEntrySettings::with_loop(...)` |

### Added

- Runtime: add C++-aligned animation-state and track-entry controls for mix configuration, queued/current entry inspection, entry mutation, event queue control, listener cleanup, manual entry disposal, and track slot inspection.
- Runtime: add skeleton-facing APIs for physics movement, named lookups, clipping-aware bounds, attachment world vertices, update-cache and constraint inspection, split setup-pose operations, skin slot queries, mesh metadata, and skeleton color mutation.
- Model and atlas: preserve and expose more source data, including skeleton headers, default skins, ordered skins/events, constraints, affected bones, animation and attachment colors, attachment metadata, bone-slot relationships, and C++ page/region atlas metadata.
- Bevy: add `SpineSkeletonControl`, `SpineSkeletonCommand`, `SpineRuntimeState`, `SpineReady`, `SpineLifecycleEvent`, `SpineBounds`, `SpineFlipY`, animation events, animation-state config components, and animation/skeleton command messages so gameplay code can control runtime state without accessing internal handles.
- Examples: add `runtime_controls`, `mixing`, and `mixing_inspector` for skeleton controls, gameplay-style animation mixing, queued recovery, empty-animation fades, and live mix tuning.

### Fixed

- Improve AnimationState parity with Spine C++ for track-entry delays, empty-track timing/defaults, event queue behavior, reverse playback, completion boundaries, animation-time math, mix completion, hold-previous behavior, and nonpositive timeline alpha.
- Improve skeleton and animation application parity for applied draw order, applied slot pose, shared-attachment deform, bone world epochs, IK mix propagation, point attachment world rotation, event audio defaults, explicit physics world transforms, and attachment timeline resolution.

### Parity and tooling

- Refresh the upstream Spine runtime baseline to the latest verified Spine 4.3 tag, `spine-ts-4.3.8`, and keep the reproducibility anchor in `spine-upstream.toml` and `scripts/upstream_baseline.json`.
- Expand the C++ oracle and render-oracle tooling, regenerate affected goldens, add model lookup coverage, add version parsing tests, and prune stale parity plans so the release tracks the current Spine C++ behavior more directly.

## 0.3.0

- Bevy: upgrade `spine2d-bevy` to `bevy 0.19.0` and make it publish alongside the core crates. The backend itself landed in PR #2 from @Iraeis.
- Runtime: refresh the Spine 4.3 baseline and merge the latest parity fixes.
- Tooling: raise the workspace MSRV to `1.95`, fix the remaining `clippy -D warnings` issues, and upgrade GitHub Actions.

## 0.2.0

- Parity: fix constraint pose timelines to apply even when the constraint is not in the update cache (Spine 4.3 `PosedActive` vs `Constraint::_active` semantics), locked by a new C++ oracle scenario.
- Render: add a regression test for clipping endSlot when the end slot bone is inactive (prevents “clipping leaks” to subsequent slots).
- Render oracle: add scenario-mode command stream support (`--set/--add/--mix/--entry-*/--step`) to lock down multi-track mixing + clipping geometry parity against the upstream C++ runtime.
- Tests: add render-oracle scenario parity cases (JSON + `.skel`) and record corresponding new goldens.
- Packaging: silence a `dead_code` warning in default (no-feature) builds by gating JSON-only helpers.
- Docs: clarify render oracle workflow and scenario coverage in `docs/parity.md` and `docs/roadmap.md`.

## 0.1.0

Initial experimental release.

Highlights:
- Pure Rust Spine 4.3 runtime core (`spine2d`) with JSON parsing and renderer-agnostic draw output.
- Native wgpu integration crate (`spine2d-wgpu`) with a runnable viewer example.
- wasm32 demo crate (`spine2d-web`, not published) for `wasm32-unknown-unknown` validation.
- Oracle-driven parity workflow against upstream `spine-runtimes` (pinned by commit) to avoid “approximate” behaviour.
