# Spine 4.3 Upstream Audit — v0.6.0

## Baseline and review method

| Item | Value |
| --- | --- |
| Upstream repository | [EsotericSoftware/spine-runtimes](https://github.com/EsotericSoftware/spine-runtimes) |
| Target version | `4.3@75a8048c` |
| Pinned commit / source of truth | `75a8048c23631ca7f4bc03683bdb95e0ba649b89` |
| Primary behavioral reference | `spine-cpp/` at that commit |
| Comparison branch | `4.3` |
| Tag recorded for context | `spine-ts-4.3.13` |
| Baseline manifests | `spine-upstream.toml`, `scripts/upstream_baseline.json` and the golden `SOURCE.txt` records |

The review uses the immutable commit to compare observable runtime behavior, starting with `spine-cpp`. Named deviations U5 and U6 use the specific libGDX and TypeScript changes recorded in [Architecture Decisions, Section 0](decisions.md#0-upstream-source-of-truth--named-deviations). The inactive-constraint discrepancy also has an explicit decision. The same baseline provides the exported JSON/binary examples for the pose and render oracles.

The read-only baseline check resolved the local checkout and `4.3` comparison ref to the pinned commit, with no drift in `spine-cpp`. The baseline includes the upstream license update. Future changes to the moving branch require a fresh review and controlled golden refresh.

## U1–U7 audit record

### U1 — World-transform preservation across constraints

**Reference.** [`b1324d8d8`](https://github.com/EsotericSoftware/spine-runtimes/commit/b1324d8d8), the C/C++ port of the constraint transform-preservation change (`50e82f316`). It affects `BonePose`, `PathConstraint`, `PhysicsConstraint` and `TransformConstraint` in `spine-cpp`.

**Behavior.** World-space modification must preserve children whose transforms were already evaluated for the current update. Marking a bone world-modified before writing its transform lets the runtime reconcile those children's applied local transforms against the previous parent world transform. This maintains the correct update order when consecutive constraints affect related bones.

**Rust result.** `runtime/skeleton/bone.rs` implements `reset_world_children_if_updated` using world-transform epochs. Path, physics and transform solvers invoke `bone_modify_world` before replacing world values. The raw and applied pose separation is maintained throughout the solver cycle.

**Verification.** `world_constraints_preserve_already_updated_child_transforms_before_moving_parent`, the skeleton and constraint unit tests, and the full pose corpus passed. The two-bone IK non-normal-inherit regression also checks that the early-out preserves already modified child transforms.

### U2 — AnimationState mix duration, delay, track end and rotation

**Reference.** [`1ad4e94bc`](https://github.com/EsotericSoftware/spine-runtimes/commit/1ad4e94bc), upstream [#3184](https://github.com/EsotericSoftware/spine-runtimes/issues/3184), incorporating C# changes `7f0bc21f7` and `8bb01e493` into `spine-cpp/AnimationState`.

**Behavior.** A finished track clears only after its mix-out pose has been applied. Setting or transitioning tracks resets the relevant mixed-out marker. Empty animations use the requested mix duration when deriving automatic delay. Coincident rotation values retain the correct full-turn accumulator. Unkeyed properties must return to the intended raw/setup pose as their former tracks mix out.

**Rust result.** `runtime/animation_state.rs` tracks `mixed_out`, resolves queued delays, and gates track completion and mixing-from disposal on applied state. `runtime/animation.rs` normalizes the full-turn rotation accumulator when the rotation difference is zero. The state retains per-timeline mix modes, additive behavior and rotation continuity through transitions.

**Verification.** `track_end_clears_only_after_a_mix_out_apply`, `setting_a_track_requires_a_fresh_mix_out_of_the_previous_entry`, `queued_empty_animation_uses_the_requested_mix_to_resolve_delay`, `coincident_rotation_keys_snap_the_accumulator_to_the_nearest_full_turn` and the 64-bone unkeyed rotation/event/physics-reset regression passed. The animation-state tests and mixed-track, interrupted transition, empty-animation, reverse and jittered-time pose oracles passed.

### U3 — Clipping, triangulation and large geometry

**Reference.** Upstream [#3206](https://github.com/EsotericSoftware/spine-runtimes/issues/3206), [#3209](https://github.com/EsotericSoftware/spine-runtimes/issues/3209), [`a1f7e8d9c`](https://github.com/EsotericSoftware/spine-runtimes/commit/a1f7e8d9c), [`641f7e8ac`](https://github.com/EsotericSoftware/spine-runtimes/commit/641f7e8ac) and [`31e3df470`](https://github.com/EsotericSoftware/spine-runtimes/commit/31e3df470), covering clipping divergence, overlapping edges/duplicate points and clipping/decomposition improvements. libGDX change `80fc67fa1` provides the overlapping-edge reference.

**Behavior.** Polygon orientation and convex decomposition must handle degenerate, concave and repeated points. Advancing the shared edge during successive polygon merges preserves the intended decomposition. The clip operation's boolean reports whether the result requires the clipped buffers, including the fully removed and inverse-clip cases. Unchanged geometry can use the original triangles.

**Rust result.** `geometry.rs` implements winding/convex normalization, shared-edge progression in `Triangulator::decompose`, reusable normal and inverse clipping buffers and the upstream `clip_triangles` return contract. Renderer integration retains `u32` vertex indices throughout and permits large meshes and clipped meshes beyond the upstream 16-bit command grouping limit. The oracle-compatible draw options reproduce the C++ grouping for comparison.

**Verification.** The geometry suite, `clipping_result_distinguishes_unclipped_partial_removed_and_inverse_triangles`, `clipping_handles_concave_winding_duplicate_and_degenerate_points`, `decompose_advances_the_shared_edge_across_two_merges_of_a_seven_vertex_polygon`, and `draw_list_preserves_mesh_indices_beyond_u16` passed. The 42 JSON/binary C++ render goldens passed with the established comparison tolerances.

### U4 — Per-instance Y conventions and physics forces

**Reference.** [`d6e239975`](https://github.com/EsotericSoftware/spine-runtimes/commit/d6e239975), the C++/Godot correction to Y-down physics constraint forces. The upstream C++ runtime retains a global Y-down convention.

**Behavior.** Y-down changes the effective Y scale and the signed Y contribution to physics rotation/scale. Skeletons sharing immutable data need independent coordinate conventions when sampled concurrently by different application instances.

**Rust result.** `Skeleton::set_y_down` owns the setting per skeleton. The solver reads the instance's convention during world-transform and physics updates, including the rotational/scale Y force correction. Public `raw_scale_y()` returns the stored scale independently of `scale_y()`'s convention-adjusted result. The previous process-global `Bone` switch is removed.

**Verification.** `shared_data_can_solve_all_five_constraints_in_both_y_conventions` passed with both conventions across IK, transform, path, physics and slider constraints. `six_threads_share_assets_and_reproduce_both_coordinate_conventions` passed using shared skeleton/atlas data and separate mutable runtime instances. Pose oracles retain the pinned Y-up reference.

### U5 — Named deviation from libGDX for cross-slot linked meshes

**Reference.** `spine-libgdx@75a8048c`, [`f83b75ea9`](https://github.com/EsotericSoftware/spine-runtimes/commit/f83b75ea9), fixes linked meshes in multiple slots driven by a slider in `Slider.java`.

**Behavior.** A deform or sequence timeline identifies its source attachment. Linked meshes can display that timeline attachment in other slots. The slider must mark the source slot and every related `timeline_slots` entry as constrained, allowing each slot's applied state to be written independently of its raw pose.

**Rust result.** Linked mesh resolution retains timeline identity and records cross-slot timeline relationships. `runtime/skeleton/cache.rs` uses those relationships when building slider-constrained slot storage for deform and sequence timelines. This explicitly follows the libGDX behavior at the pin.

**Verification.** `slider_constrains_cross_slot_deform_and_sequence_poses_in_isolation` passed, checking both source and linked slots and raw/applied isolation. The slider, sequence, deform and custom-skin regression suites and the existing C++ pose/render corpus passed.

### U6 — Named deviation from TypeScript for clipping handoff

**Reference.** `spine-ts@75a8048c`, [`966736b7a`](https://github.com/EsotericSoftware/spine-runtimes/commit/966736b7a), aligns the `SkeletonRendererCore` clipping lifecycle.

**Behavior.** A slot may simultaneously be the `end_slot` of clip A and carry clipping attachment B. Finish clip A at that slot before beginning clip B. Empty slots and inactive bones must also honor a preceding clip's end slot. This keeps clipping lifetime consistent between draw geometry and visible bounds.

**Rust result.** `render.rs` and `Skeleton::render_bounds` apply the `clip_end` → `clip_start` handoff. The renderer retains clipping scratch state, clearing clip lifetime at the appropriate slot and skeleton boundaries.

**Verification.** `clip_end_slot_can_start_the_next_clip_in_the_same_draw_pass` passed along with the existing render clipping regressions and all render oracle cases. This decision also agrees with the clipping lifecycle used by the pinned C++ bounds calculation.

### U7 — Timeline property identity and local IDs

**Reference.** `spine-cpp@75a8048c`, `spine-cpp/include/spine/Property.h`, `DeformTimeline.cpp` and `SequenceTimeline.cpp`. The pinned C++ representation combines slot and attachment/sequence identity in a 32-bit payload with a 16-bit slot offset. That representation has a limited collision-free local ID range.

**Rust result.** `model/timeline.rs` retains all 32 property kinds and defines a Rust-specific 64-bit property representation with six high bits for the kind and a payload supporting a 26-bit slot index and a full 32-bit local vertex attachment or sequence ID. Per-skeleton ID allocation replaces process-global attachment identity growth. `Timeline::property_ids()` exposes a reusable inline or borrowed property view, and `Animation` precomputes its property lookups. Numeric property values are scoped to the data and should not be carried across version upgrades or unrelated loads.

**Verification.** `deform_and_sequence_property_ids_keep_attachment_bits_above_sixteen` passed. The mixing and linked-mesh suites retain property identity during cross-track and cross-slot application. The full pose corpus passed with the revised internal keys.

## Inactive constraint timelines — C++ multiple-inheritance discrepancy

The pinned C++ `ConstraintGeneric` inherits `PosedGeneric`, `PosedActive` and `Constraint`. The latter two contain separate `_active` fields. `PosedActive` initializes its field to true and exposes `isActive()` through that field. `Skeleton::updateCache` sets the `Constraint::_active` field used to determine whether the solver enters the update cache. See the pinned [`Constraint.h`](https://github.com/EsotericSoftware/spine-runtimes/blob/75a8048c23631ca7f4bc03683bdb95e0ba649b89/spine-cpp/include/spine/Constraint.h), [`PosedActive.h`](https://github.com/EsotericSoftware/spine-runtimes/blob/75a8048c23631ca7f4bc03683bdb95e0ba649b89/spine-cpp/include/spine/PosedActive.h) and [`Skeleton.cpp`](https://github.com/EsotericSoftware/spine-runtimes/blob/75a8048c23631ca7f4bc03683bdb95e0ba649b89/spine-cpp/src/spine/Skeleton.cpp).

Constraint timeline code, for example `TransformConstraintTimeline::apply`, gates on `isActive()`. The two fields can therefore disagree when a constraint's source or skin is inactive. The C++ timeline then changes an unused constraint pose, even though the solver is excluded from the update cache. The pinned libGDX and TypeScript animation timeline implementations check the same activity value used by their update caches and skip inactive constraints. `spine2d` uses this consistent gating for all five constraint types.

The C API's activity accessor has the same discrepancy. The repository-owned C++ pose driver (`scripts/spine_cpp_lite_oracle.cpp`) derives the reported activity from actual update-cache membership. The Rust comparator requires matching activity in both outputs. It skips otherwise unused constraint pose values only when both are inactive, while continuing to compare active constraint values, world transforms, slots and draw order. This is the explicit oracle interpretation documented in `runtime/oracle_scenario_parity_tests.rs`.

## Additional 4.3 alignment and host behavior

| Item | Behavior retained by v0.6 | Evidence |
| --- | --- | --- |
| Raw/applied poses | Unconstrained poses alias, and constrained poses reset from raw state before solving | U1, repeated-transform and self-referencing additive transform regressions |
| IK early-out | Non-normal inherit preserves previously modified children | `two_bone_ik_with_non_normal_inherit_preserves_world_modified_children` |
| Slider time and setup | Signed loop time wraps, zero-duration animations remain stable, omitted binary setup mix defaults to zero | `looped_slider_resolves_signed_time_and_handles_zero_duration`, binary slider flag regression |
| Attachment identity | Reselecting the same attachment preserves its sequence index, and deform reset follows vertex timeline identity | `setting_the_same_attachment_keeps_its_sequence_index`, deform and attachment tests |
| Reverse events | Multiple event timelines sample at their reversed times | `reverse_playback_visits_both_event_timelines_at_their_reversed_times` |
| Skin composition | `add_skin` shares attachments and `copy_skin` creates independent attachment copies, including linked meshes | `add_skin_shares_attachments_and_copy_skin_creates_linked_mesh_copies` |
| Host physics movement | `SkeletonPhysicsMovement` follows `spine-ts@75a8048c`. Inheritance is opt-in, the first sample establishes a baseline, current host transforms convert positions, and angle deltas wrap at the 180-degree seam. Baseline resets support discontinuities and reloads. | `runtime_ergonomics_and_concurrency.rs`, `runtime/physics_movement.rs` and the public adapter coverage note in [parity.md](parity.md). |
| Bounds | Bounding-box attachments expose AABB and exact polygon hit tests, and drawable bounds can include atlas trim and clipping | `SkeletonBounds` and clipping/render tests |

## Oracle golden verification

The committed golden corpus was refreshed against the pin on 2026-12-08. `spine2d/tests/golden/SOURCE.txt` records the pose baseline and the render directories record their format, commit and successful recording status. The C++ driver programs build against a local upstream `spine-c`/`spine-cpp` checkout, and Python runners collect numeric pose and draw output.

| Golden directory | Cases | Verified behavior |
| --- | ---: | --- |
| `oracle_scenarios/` | 162 | JSON poses, bone/slot state, draw order and constraints across animation scenarios |
| `oracle_scenarios_skel/` | 154 | Binary poses and representative JSON-equivalent scenarios |
| `render_oracle_scenarios/` | 21 | JSON render geometry (18 single-animation cases and 3 scenarios) |
| `render_oracle_scenarios_skel/` | 21 | Binary render geometry (18 single-animation cases and 3 scenarios) |
| **Total** | **358** | **All recorded cases matched within their comparison tolerances.** |

The pose comparator checks bone matrices and applied locals, slot/attachment/deform/sequence state, draw order, and active constraints. It retains case-specific absolute tolerances and a small relative term for large-magnitude values. Render comparisons retain position tolerances of `1e-3` for individual cases and `3e-3` for scenarios, UV tolerance `1e-5`, and two levels per 8-bit color channel. Oracle-compatible batching checks the C++ command grouping in addition to the triangle stream.

The local v0.6 verification used stable Rust 1.100.0, the pinned upstream example exports and the already-recorded goldens.

| Gate | Result |
| --- | --- |
| `cargo fmt --all -- --check` | Passed |
| Core Clippy (`--lib --tests --no-default-features` and `--lib --tests --benches --features json,binary,bytemuck`, with `--locked` and `-D warnings`) | Passed |
| All six feature combinations (`--all-targets` Clippy and `cargo test`) | Passed |
| Minimal normal/build dependency tree | Passed, excludes `serde`, `serde_core` and `byteorder` |
| `cargo nextest run --locked -p spine2d --no-default-features` | 93 passed, 0 skipped |
| `cargo nextest run --locked -p spine2d --features json,binary,bytemuck` | 369 passed, 0 skipped |
| `cargo nextest run --locked -p spine2d --features json,binary,bytemuck,upstream-smoke` | 753 passed, 2 skipped, including all 358 golden comparisons |
| Five core integration-test binaries (`upstream_43_regressions`, `security_and_validation`, `runtime_ergonomics_and_concurrency`, `zero_alloc_steady_state`, `audit_hardening_regressions`) | 61 passed, 0 ignored with the runtime features enabled |
| `zero_alloc_steady_state` | Embedded clipping/deform/physics scene, alternating-atlas/string-event scene, plus spineboy, tank and snowglobe — each 200 measured frames after warm-up with zero counted heap allocations |
| `spine2d-wgpu` (`SPINE2D_WGPU_REQUIRE_ADAPTER=1`), `spine2d-bevy` (`SPINE2D_BEVY_GPU_TESTS=1`), `spine2d-web` (native + `wasm32` Clippy) | 7 wgpu + 31 bevy (including 4 GPU readback tests) + 9 web passed, 0 skipped; offscreen visual captures verified on both backends |
| `cargo bench --locked -p spine2d --bench runtime_bench --features json,binary -- --quick` | 20 Criterion cases passed, covering JSON/binary parsing, animation, transforms and rendering |
| `scripts/check_upstream_baseline.py --repo ...` | Pinned commit equals the comparison ref, no `spine-cpp` drift |

The two skipped tests are historical JSON-versus-binary pose comparisons retained in optional upstream tests for follow-up. All non-upstream core tests run with zero ignored cases.

Repeat the verification with a checkout in `repo-ref/spine-runtimes/` using these commands.

```sh
python3 scripts/check_upstream_baseline.py --repo repo-ref/spine-runtimes
cargo nextest run --locked -p spine2d --features json,binary,bytemuck,upstream-smoke
cargo bench --locked -p spine2d --bench runtime_bench --features json,binary -- --test
```

Set `SPINE2D_UPSTREAM_EXAMPLES_DIR` to the licensed reference checkout's `examples` directory if it is stored elsewhere. The oracle tests require the exported assets as well as the committed dumps. On a future upstream baseline refresh, regenerate pose and render fixtures using `scripts/record_oracle_goldens.py` and `scripts/record_oracle_render_goldens.py` with `--formats all`. The cross-platform `scripts/spine_cpp_oracle.py` builds and runs the local reference drivers. Update the manifests when the baseline changes.

## License & Source-Boundary Review

The v0.6 workspace is a standalone, clean-room Rust implementation of Spine 4.3 behavior, distributed under **MIT OR Apache-2.0**. The pinned upstream checkout is a behavioral reference and the input to optional local oracle runs. The number of upstream Spine Runtimes source files and libraries redistributed with this workspace and its Rust crates is **zero**.

The source/distribution review verified the following repository boundaries.

| Boundary | Review result |
| --- | --- |
| Project licenses and package metadata | The workspace declares `MIT OR Apache-2.0` and tracks `LICENSE-MIT` and `LICENSE-APACHE`. All four crate manifests inherit the workspace license. |
| `repo-ref/` | Gitignored and excluded from workspace discovery. The tracked tree contains no upstream checkout files. Oracle compilation uses a separate local reference checkout. |
| Official exported example assets | `assets/spine-runtimes/` is ignored apart from its `.keep` marker. `third_party/spine-runtimes/` is also ignored. The tracked tree contains only the marker and local import documentation in these locations. |
| C/C++ source | The tracked C++ files are the project's comparison drivers (`scripts/spine_cpp_lite_oracle.cpp`, `scripts/spine_cpp_lite_render_oracle.cpp`, `scripts/spine_cpp_lite_dump_constraints.cpp`). They use upstream APIs against local sources. Oracle build and compatibility patch artifacts are generated locally. |
| Runtime implementation and dependencies | `spine2d` implements parsing, model, solvers, animation and geometry in Rust, with `#![forbid(unsafe_code)]`. Render integrations consume the Rust API. The crate manifests require no official Spine Runtime library. |
| Golden fixtures | The 358 tracked JSON dumps contain numeric pose/render observations from the oracle. The associated `SOURCE.txt` manifests record the baseline and recording provenance. |
| Published core package | `spine2d/Cargo.toml` explicitly excludes `tests/**`, including the repository's golden corpus. `cargo package --locked -p spine2d --list --allow-dirty` confirmed the package boundary. The wgpu and Bevy crates depend on the Rust core, and the web crate is marked `publish = false`. |

The project license governs the Rust implementation and its own test/oracle tooling. The upstream license governs the upstream checkout and official runtime/example assets used in local comparisons. The `75a8048c` baseline includes the upstream license revision, and users obtaining or using those inputs must comply with the terms applicable to their Spine Editor license. See the [pinned upstream license](https://github.com/EsotericSoftware/spine-runtimes/blob/75a8048c23631ca7f4bc03683bdb95e0ba649b89/LICENSE) and the [Spine Editor license](https://esotericsoftware.com/spine-editor-license).
