# Roadmap

## v0.6.0 baseline

The four-crate workspace now targets Spine 4.3@`75a8048c` with the Rust core as a shared foundation. The release establishes the following capabilities.

- `spine2d` supports JSON and binary formats, ordered data, animation mixing and events, five constraint solvers, skins/attachments, reusable clipping and draw lists, hit-test bounds and per-instance Y conventions.
- `spine2d-wgpu` targets wgpu 31 with direct vertex uploads, frame-local prepared ranges, atlas page identity and native and WebGL2-capable rendering.
- `spine2d-bevy` supports Bevy 0.20 with ECS-owned runtime state, parallel stepping, asset lifecycle, gameplay controls and a single specialized 2D material.
- `spine2d-web` provides a browser demo with WebGPU/WebGL2 selection and local-export support.
- The core verification suite covers six feature configurations, 358 pinned C++ oracle goldens, validation/concurrency tests and measured zero steady-state allocations in the core frame loop.

The [parity matrix](parity.md) is the current coverage checklist. [Architecture decisions](decisions.md) and the [upstream audit](upstream-audit-4.3-latest.md) define the semantic baseline and named deviations. The v0.5 plans are superseded by these documents.

## Follow-up coverage

- Review upstream Spine 4.3 changes against the pinned C++ runtime path. Update the reference and affected goldens together when a new revision is adopted.
- Resolve the retained binary reader validation regression and expand coverage of remaining rare animation mixing/overlay combinations as concrete differences are identified.
- Complete the public host-movement adapter surface and continue integration tests for asset lifecycle and high-frequency runtime control.
- Extend offscreen render comparisons and browser backend checks for additional texture formats, sampler modes, color-space behavior and device/surface recovery.
- Preserve the steady-state allocation gate and feature isolation when changing runtime representations or introducing new timeline behavior.

The current compatibility target remains Spine 4.3 exports, native Rust and `wasm32-unknown-unknown`. Engine-specific editor integrations and support for other Spine export versions require their own design and verification work.
