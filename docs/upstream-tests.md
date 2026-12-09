# Upstream behavior tests

The v0.6.0 test baseline is `spine-runtimes@75a8048c23631ca7f4bc03683bdb95e0ba649b89` (Spine 4.3), using `spine-cpp` as the primary behavioral reference. The [audit](upstream-audit-4.3-latest.md) records the libGDX/TypeScript deviations and the C++ activity discrepancy. The Rust behavioral fixtures express test expectations drawn from upstream behavior and the local C++ oracle.

## Behavior coverage

| Upstream behavior reference | Rust regression coverage |
| --- | --- |
| C# and libGDX `AnimationStateTests` (historical numbered cases and mixing/event lifecycle expectations) | `spine2d/src/runtime/animation_state_tests.rs` and `animation_state_mixing_semantics_tests.rs` |
| libGDX event and attachment timeline tests | `spine2d/src/runtime/upstream_event_timeline_tests.rs` and `upstream_attachment_timeline_tests.rs` |
| libGDX mix-and-match skin transitions | `spine2d/src/runtime/skin_active_semantics_tests.rs`, skin composition integration regressions and mix-and-match goldens |
| libGDX IK demo behavior | `spine2d/src/runtime/upstream_ik_demo_tests.rs` and `upstream_ik_demo_skel_tests.rs` |
| libGDX physics demo behavior | `spine2d/src/runtime/upstream_libgdx_physics_demo_tests.rs`, physics scenario goldens and host-movement regressions |
| C/C++ headless skeleton sampling | `spine2d/src/runtime/upstream_spine_c_smoke_tests.rs`, `upstream_spine_skel_smoke_tests.rs` and example pose/smoke tests |
| Triangulation, clipping and draw order | `spine2d/src/geometry_tests.rs`, `render_tests.rs`, mixing tests and render oracle cases |
| `spine-cpp` 4.3 pose and rendering oracles | `spine2d/src/runtime/oracle_scenario_parity_tests.rs` and `spine2d/src/render_oracle_parity_tests.rs`, using the 358 committed goldens |
| U1–U7 behavior changes at the v0.6 pin | `spine2d/tests/upstream_43_regressions.rs` |
| Rust asset validation, audit hardening, event snapshots, concurrency, bounds and memory reuse | `spine2d/tests/security_and_validation.rs`, `audit_hardening_regressions.rs`, `runtime_ergonomics_and_concurrency.rs`, `zero_alloc_steady_state.rs` |

The workspace's synthetic fixtures run without upstream data. Test suites tied to other engines' editors and scene integrations remain outside the core test scope. The rendering oracle compares numeric geometry and metadata, and host-specific pixel and lifecycle checks live with the respective integration crates.

## Run the tests

```sh
cargo test --locked -p spine2d --no-default-features
cargo nextest run --locked -p spine2d --features json,binary,bytemuck
cargo bench --locked -p spine2d --bench runtime_bench --features json,binary -- --test
```

For the complete upstream gate, provide a licensed checkout at the pinned commit in `repo-ref/spine-runtimes/`, or set `SPINE2D_UPSTREAM_EXAMPLES_DIR` to its `examples` directory. Imported examples can also live in `assets/spine-runtimes/examples`. These upstream files remain local.

```sh
python3 scripts/check_upstream_baseline.py --repo repo-ref/spine-runtimes
cargo nextest run --locked -p spine2d --features json,binary,bytemuck,upstream-smoke
```

The four golden directories contain 162 JSON and 154 binary pose cases, plus 21 JSON and 21 binary render cases. The v0.6 pinned-checkout run passed 753 core tests with two ignored historical cross-format pose comparisons, including all 358 golden comparisons and 61 tests across five core integration binaries. The ordinary core feature matrix and allocation/benchmark tests are described in [parity.md](parity.md).

## Maintaining the oracle

The scripts `spine_cpp_oracle.py`, `record_oracle_goldens.py`, `record_oracle_render_goldens.py`, `compare_pose.py` and `compare_render.py` provide the local reference workflow. Review changes in the pinned runtime path, update `spine-upstream.toml` and `scripts/upstream_baseline.json`, record affected fixtures and run the full gate when updating the baseline. Preserve the activity interpretation and named deviations in the architecture decisions.
