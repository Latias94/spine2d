# Spine 4.3@75a8048c Parity Matrix

Version 0.6.0 targets Spine 4.3 exports at [`75a8048c23631ca7f4bc03683bdb95e0ba649b89`](https://github.com/EsotericSoftware/spine-runtimes/tree/75a8048c23631ca7f4bc03683bdb95e0ba649b89). The primary reference is `spine-cpp`, with the named libGDX and TypeScript deviations in [Architecture Decisions, Section 0](decisions.md#0-upstream-source-of-truth--named-deviations). See the [audit record](upstream-audit-4.3-latest.md) for U1–U7.

A row marked **Verified** has a passing deterministic Rust regression or a recorded C++ oracle comparison. **Deviation** identifies a deliberate behavior choice with a named upstream reference. **Extension** identifies Rust or host functionality beyond the C++ runtime contract. **Partial** identifies remaining verification or API coverage. These statuses apply to the listed behavior and evidence at the pinned revision.

## Data formats and shared model

All three host integrations use the same `spine2d` JSON, binary, atlas, animation and constraint implementation. They inherit the core behavior covered below.

| Feature | JSON | Binary `.skel` | Core runtime / atlas | Evidence and status |
| --- | --- | --- | --- | --- |
| Spine 4.3 version and skeleton metadata | `json` | `binary` (decode & encode) | Ordered header, bones, slots, skins, events and animations | **Verified** — `version_tests`, `binary_tests` (synthetic + 16 official `.skel` encode/decode/pose roundtrips), `model_lookup_tests`. |
| Parse scaling | Yes | Yes | Geometry, bone translations, constraint distances and paths are expressed in skeleton units | **Verified** — `json_scale_tests`, binary loader and physics-demo tests. |
| Declaration order, first-match lookup and asset ownership | Yes | Yes | Indexed named lookups, shared `Arc` data, per-load identities | **Verified / Extension** — `model_lookup_tests`, skin and concurrency tests. |
| Resource limits and validation | Yes | Yes | `LoadLimits` for loaders and `SkeletonData::validate()` | **Verified** — `security_and_validation.rs` covers configured resource limits, strict 32-bit varint decoding, invalid references and structured errors. |
| Atlas text | External atlas | External atlas | Multiple pages, dimensions, region bounds, rotation, trim, UVs, page formats, filters, wrapping, PMA and custom fields | **Verified** — atlas and render tests, C++ render goldens. `Atlas::set_page_size()` supports dimensions resolved by hosts. |
| Feature isolation | Optional | Optional, independent | Empty defaults and optional `bytemuck`. The minimal normal/build dependency tree excludes `serde`, `serde_core` and `byteorder`. | **Verified** — six Clippy/test configurations and minimal dependency-tree check. |

## Pose, animation and events

| Spine 4.3 behavior | Runtime status | Regression evidence |
| --- | --- | --- |
| Bone local transforms, combined and single-axis rotate/translate/scale/shear timelines | **Verified** | `animation_tests`, `pose_integration_tests`, `json_timeline_parity_tests`, JSON and binary pose goldens. |
| Inherit modes (`normal`, `onlyTranslation`, `noRotationOrReflection`, `noScale`, `noScaleOrReflection`) and inherit timeline | **Verified** | Skeleton and animation unit tests, pose goldens. |
| Linear, stepped and per-value cubic Bezier curves in time/value space | **Verified** | JSON curve/scale/timeline tests and animation sampling tests. |
| Timeline frame order, duration, end-frame curve handling and property metadata | **Verified** | `json_timeline_order_tests`, `json_timeline_parity_tests`, `upstream_43_regressions.rs`. |
| Raw versus applied bone, slot, constraint and draw-order poses | **Verified** | Constrained pose reset, aliasing and repeated world-transform regressions. |
| Bone world-transform epochs, child preservation and local/world conversions | **Verified (U1)** | `skeleton_tests`, IK demo tests and U1 world-constraint regression. |
| Independent skeleton Y-axis convention | **Verified / Extension (U4)** | Concurrent shared-asset instances and mixed Y-convention tests across all five constraints. |
| AnimationState timing, track queues, delays, empty animations, interruption, track end and disposal | **Verified (U2)** | `animation_state_tests`, `animation_state_mixing_semantics_tests`, U2 regressions and multi-track pose goldens. |
| Property modes, hold behavior, additive overlays, mix interpolation, attachment/draw-order/event thresholds | **Verified** | Mixing semantics tests and multi-track, interrupted mix, mix-out and jitter scenarios. |
| Rotation accumulators, zero-difference full-turn normalization, shortest-rotation mode and unkeyed bones | **Verified (U2)** | Rotation and 64-bone unkeyed-animation regressions. |
| Reverse playback and multiple event timelines | **Verified** | `upstream_event_timeline_tests` and reverse/multiple-event regression. |
| Event order, looping/completion, audio defaults and full event payload | **Verified** | Animation-state, JSON event, binary and event-timeline tests. |
| Re-entrant listeners, generational handles, manual disposal, scoped event capture & snapshots | **Verified / Extension** | AnimationState behavioral tests, `EventQueueGuard` / `defer_events` / `capture_events` tests, and `runtime_ergonomics_and_concurrency.rs`. |
| Per-skeleton local attachment/sequence IDs and full-width property keys | **Verified / Extension (U7)** | `upstream_43_regressions.rs` verifies lossless property IDs. Mixing uses the ordered timeline property metadata. |
| All possible multi-track, timeline and interruption combinations | **Partial** | The regression suite exercises representative combinations and edge cases. The combinatorial space remains open for new reproductions. |

## Constraints

The loaders implement setup data and animation timelines for the following five constraint types. The update cache orders them globally and derives active state from skin and dependency membership. Applied poses are reset before evaluation, and inactive constraint timelines use the documented activity semantics.

| Constraint | Covered behavior | Regression evidence |
| --- | --- | --- |
| IK | **Verified** — one- and two-bone solve, mix, softness, bend direction, compression/stretch, scale Y mode, non-normal inherit early-out | `ik_tests`, `ik_timeline_tests`, upstream IK demo JSON/binary, U1 and U4 regressions. |
| Transform | **Verified** — local/world source and target spaces, additive/absolute mapping, clamp, transform property ranges, mix channels and self-referencing source reads | `transform_constraint_tests`, `transform_constraint_timeline_tests`, `json_transform_constraint_tests`, U1/U4 and self-reference regressions. |
| Path | **Verified** — fixed/percent position, length/fixed/percent/proportional spacing, rotate modes, constant-speed and closed paths, position/spacing/mix timelines | `path_constraint_solve_tests`, `path_constraint_timeline_tests`, vine and constraint pose goldens, U1/U4. |
| Physics | **Verified** — named/global timelines, reset, inertia, strength, damping, mass, wind, gravity, mix, fixed-step accumulation and `Physics::{None, Reset, Update, Pose}` | JSON/binary defaults tests, libGDX behavior fixtures, long-running and jittered sack/snowglobe/cloud-pot/celestial-circus goldens, U1/U4. |
| Slider | **Verified / Deviation (U5)** — animation-driven constraints, property and optional bone binding, loop/clamp, additive mix, signed-time wrapping, zero-duration handling and binary mix flags | `slider_timeline_tests`, diamond goldens, U4/U5 and slider regression cases. Deform/sequence on linked meshes constrain all affected slots. |
| Inactive constraints | **Deviation** — skip writes to inactive constraint poses, including skin-required constraints | Actual update-cache activity is compared by the C++ oracle. Unused inactive constraint values are excluded because of the C++ `Constraint::_active` / `PosedActive::_active` shadowing bug. |
| Host movement | **Extension** — `SkeletonPhysicsMovement` follows the TypeScript helper, with zero default inheritance, baseline resets and wrapped angular deltas | `runtime_ergonomics_and_concurrency.rs` covers the public `PhysicsMovementAdapter`, `PhysicsMovementTransform` and `SkeletonPhysicsMovement` workflow, baseline suppression and ±180° wrapped angular deltas. |

## Skins, attachments and slots

| Feature | Coverage at the pin | Regression evidence |
| --- | --- | --- |
| Default-skin fallback, explicit named skin, skin-required activity, skin-to-skin attachment transitions | **Verified** | `skin_active_semantics_tests`, `slots_tests`, mix-and-match goldens. |
| Runtime skin composition, shared attachments and copied linked meshes | **Verified** | `SkinData::add_skin`, `copy_skin`, `Skeleton::set_custom_skin` and U5-related integration regressions. |
| Region attachments | **Verified** — transforms, trim, rotation and atlas UVs | `render_tests`, JSON/binary render goldens. |
| Mesh and linked mesh | **Verified** — weighted/unweighted world vertices, shared geometry and deform timeline identity | `deform_tests`, `render_tests`, owl/hero/tank and cross-slot linked-mesh goldens/regressions. |
| Attachment sequences | **Verified / Deviation (U5)** — default single image, frame modes, slot sequence index, preserved index when reselecting the same attachment, linked mesh timeline slots | `sequence_timeline_tests`, dragon pose/render scenarios, U5 and attachment regressions. |
| Attachment selection and deform reset | **Verified** — named slot lookup, empty/missing attachment, shared vertex timeline identity | `upstream_attachment_timeline_tests`, deform and slot tests. |
| Path, bounding-box and point attachments | **Verified** — path solving, world position/rotation helpers, bounding-box polygon queries | Path solver, point attachment and `SkeletonBounds` tests. These attachment types supply runtime geometry/queries. |
| Clipping attachments | **Verified / Deviation (U3, U6)** — normal and inverse clips, convex/concave polygons, duplicate/degenerate points and same-slot handoff | `geometry_tests`, `render_tests`, render goldens and U3/U6 regressions. |
| Slot light tint, alpha and two-color tint | **Verified** — RGBA, RGB, alpha, RGBA2 and RGB2 timeline application | `color_timeline_tests`, `slot_timeline_tests`, light/dark vertex color render comparisons. |
| Draw order and draw-order folders | **Verified** — raw/applied order and mixing thresholds | AnimationState mixing/slot tests and pose/render oracle scenarios. |

## Rendering and host integration matrix

`Core` means the host consumes the corresponding `spine2d` behavior. Renderer-specific tests provide additional coverage for texture submission, pixels and host lifecycle. Those checks are independent of the C++ geometry oracle.

| Capability | `spine2d` | `spine2d-wgpu` (31) | `spine2d-bevy` (0.20) | `spine2d-web` |
| --- | --- | --- | --- | --- |
| JSON and binary loading | Optional `json` / `binary` | Core features, native viewer | Both loaders, asset loading | Both loaders, fetched export/manifest |
| Atlas pages and texture identity | `AtlasId`, page index, metadata | `AtlasTextureMap`, sampler creation | `SpineAtlasAsset` image dependencies and sampler/material cache | Core and wgpu texture bindings |
| Pose and all five constraints | Shared runtime | Core | Core, per-entity stepping and controls | Core |
| Geometry, clipping, UV and trim | `SkeletonRenderer`, applied output | Core draw lists | Core draw lists to meshes | Core + wgpu |
| Tint/color, blend and alpha | 48-byte light/dark vertex, normal/additive/multiply/screen modes, straight/PMA | Pipeline variants and two-color shader | Specialized `SpineMaterial`, WESL | wgpu pipelines |
| Draw-order batching and large meshes | Compatible adjacent batches, `u32` indices and oracle-compatible split option | Uint32 indexed drawing | Uint32 mesh indices, ordered child meshes | wgpu indexed drawing |
| Multiple independent skeletons | Shared `Arc` data, separate state | Offset-allocated `PreparedDraw`, multiple lists per frame | Per-entity `SpineRuntime`, parallel ECS queries | Viewer scene runtime |
| Bounds and gameplay geometry | `estimate_bounds`, `render_bounds`, `SkeletonBounds` | Exposes core bounds to hosts | `SpineBounds`, runtime state inspection | Camera fitting |
| Events and controls | Synchronous listener and owned snapshots | Application uses core API | Commands, control components, lifecycle and animation messages | Play/pause, restart, animation and skin selection, speed |
| Coordinate and physics movement | Per-instance `y_down`, physics movement helper | Host matrices | Solver convention, optional host inheritance and render mirroring | Host camera and core solver |
| Asset reload / lifecycle | Per-load IDs, checked bindings | Rebuild page map on load | Asset generations, readiness, recreation, pooled render entities | Load generation and latest-result selection |
| Headless/GPU rendering | CPU geometry oracle | Offscreen readback, MSAA and optional depth tests | Headless ECS and mesh/material tests, native examples | Native viewer-state tests, browser surfaces |
| Native and WASM | Safe, IO-independent Rust | Native and wasm, optional WebGL2 feature | Native integration | `wasm32-unknown-unknown`, WebGPU then WebGL2 |
| Memory reuse | Zero measured core allocations after warm-up | Reused upload storage, no intermediate GPU vertex conversion | Per-entity core buffers and mesh/material reuse | Reused core and renderer state |

### Renderer-specific evidence

- Core `render_tests.rs`, `render_oracle_parity_tests.rs` and 42 recorded C++ render goldens cover geometry and UVs, light/dark colors, draw order, texture page selection, blend mode, PMA, clipping and batching. Default Rust batching and large indices are extensions. The oracle-compatible options reproduce C++ grouping.
- In `spine2d-wgpu`, `tests/offscreen.rs` covers separate prepared ranges across buffer growth, atlas identity, two-color tint and blend readback on linear/sRGB targets, transparent texels and MSAA/depth behavior. GPU-dependent cases require an available adapter. Native examples exercise texture loading and full animation rendering.
- The `spine2d-bevy` runtime and asset tests cover `Send + Sync`, readiness and queued commands, reload generation, runtime controls, track/event messages and page assets. Examples cover basic playback, multi-spine, metadata, bounds and mix tuning. The integration gate lints all targets, tests the crate and checks examples.
- Native `spine2d-web` tests cover the bundled spin animation, backend fallback sequencing, load selection, manifest handling and HiDPI canvas sizing. CI compiles the real WebAssembly target with Clippy. The browser viewer exercises the same wgpu pipeline on WebGPU and WebGL2.

### Remaining coverage boundaries

- Full pixel equality across all upstream engines, GPU formats, drivers and browser backends is **Partial**. C++ oracle goldens verify renderer-independent geometry and draw metadata. The wgpu readback tests cover selected color/blend/sampling cases.
- Editor integrations and other upstream engine-specific APIs (Unity, Godot, Unreal and host-specific rendering extensions) remain outside this workspace's four-crate scope.
- Core model and timing semantics align to the pinned 4.3 export format. Other Spine major/minor export formats are outside the v0.6 parity target.

## Verification at the v0.6 baseline

| Corpus | Golden files |
| --- | ---: |
| `oracle_scenarios/` (JSON poses) | 162 |
| `oracle_scenarios_skel/` (binary poses) | 154 |
| `render_oracle_scenarios/` (JSON geometry) | 21 |
| `render_oracle_scenarios_skel/` (binary geometry) | 21 |
| **Total** | **358** |

The local pinned-checkout gate on Rust stable 1.100.0 passed 753 core tests with 2 ignored tests (covering the 358 C++ oracle goldens and 61 tests across five core integration binaries), plus 7 `spine2d-wgpu` tests (with adapter required), 31 `spine2d-bevy` tests (including GPU readback) and 9 `spine2d-web` native tests (plus `wasm32-unknown-unknown` Clippy). The two ignored tests are historical cross-format pose comparisons. Core-only runs passed 93 tests without features and 369 tests with `json,binary,bytemuck` (zero skipped). All six core CI feature configurations passed Clippy and tests. Five zero-allocation cases (embedded, alternating atlases/string events, and three real upstream examples) and 20 Criterion benchmarks passed. See the [upstream audit](upstream-audit-4.3-latest.md) for the baseline and verification commands.

Re-run the optional oracle suite with licensed upstream exports at the pinned commit.

```sh
python3 scripts/check_upstream_baseline.py --repo repo-ref/spine-runtimes
cargo nextest run --locked -p spine2d --features json,binary,bytemuck,upstream-smoke
```

Set `SPINE2D_UPSTREAM_EXAMPLES_DIR` to the checkout's `examples` directory when it lives elsewhere. The repository's normal feature matrix runs without an upstream checkout.
