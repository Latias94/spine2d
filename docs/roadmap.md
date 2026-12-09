# Roadmap

## v0.6.0 baseline

The four-crate workspace targets Spine 4.3@`75a8048c` with a safe (`#![forbid(unsafe_code)]`), `Send + Sync`, zero-steady-state-allocation Rust core as the shared foundation:

- **`spine2d`** supports JSON and binary `.skel` formats, ordered data with O(1) first-match lookup, `LoadLimits` + `SkeletonData::validate()`, `AnimationState` mixing and events, all five constraint solvers (IK, Transform, Path, Physics, Slider), reusable clipping and draw lists, `SkeletonBounds`, `SkeletonPhysicsMovement`, and per-instance Y-axis conventions.
- **`spine2d-wgpu`** targets wgpu 31 directly with direct 48-byte vertex uploads, `u32` indices, frame-local offset-allocated `PreparedDraw` ranges, multi-atlas page identity, unified encoded-sRGB two-color tinting, MSAA/depth options, and optional WebGL2 support.
- **`spine2d-bevy`** integrates natively with Bevy 0.20 via per-entity `Send + Sync` `SpineRuntime` components, parallel ECS stepping, generation-aware asset hot-reload, gameplay commands/messages, `SpinePhysicsMovement`, and a single specialized 2D `SpineMaterial`.
- **`spine2d-web`** provides a WebAssembly viewer (`wasm32-unknown-unknown`) with WebGPU → WebGL2 fallback, streaming bounded fetches, and local-export manifest support.
- Verification covers all six core feature configurations, minimal dependency isolation, 358 pinned C++ oracle goldens, five core integration-test suites (including security hardening and zero steady-state allocations), GPU pixel readback on both wgpu and Bevy, `#![warn(missing_docs)]` + runnable doctests, and 20 Criterion benchmarks.

The [parity matrix](parity.md), [architecture decisions](decisions.md), and [upstream audit](upstream-audit-4.3-latest.md) define the active v0.6 contract.

## Follow-up priorities (v0.6.x / v0.7)

- **Upstream tracking**: Periodically review new Spine 4.3 upstream commits against the pinned `spine-cpp` / `spine-libgdx` / `spine-ts` baseline, updating `spine-upstream.toml`, `scripts/upstream_baseline.json`, and affected goldens atomically.
- **Cross-format pose diagnostics**: Audit and resolve the two retained historical JSON-versus-binary cross-format pose comparisons in optional upstream tests.
- **Rendering & browser matrix**: Expand automated pixel-readback and browser smoke coverage across additional render-target formats, MSAA sample counts, sampler wrap/filter modes, and WebGPU/WebGL2 device-lost recovery flows.
- **Performance & fuzzing**: Preserve the zero-allocation steady-state gate and minimal dependency tree while adding continuous fuzz targets for JSON, `.skel`, and `.atlas` decoders.
- **Future Spine major/minor exports**: Support for future Spine export versions (beyond 4.3) and engine-specific editor tooling remain separate design milestones.
