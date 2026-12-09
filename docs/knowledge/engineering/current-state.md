---
type: "Current State"
title: "Current Engineering State"
description: "Short durable summary of the active engineering state."
tags: ["engineering-memory"]
timestamp: 2026-12-09T01:32:49Z
status: "active"
---

# Current State

- Release target is `spine2d` v0.6.0 with Rust 2024, MSRV 1.98, wgpu 31 and Bevy 0.20.
- The primary baseline is `spine-cpp@75a8048c23631ca7f4bc03683bdb95e0ba649b89`. Named U5 slider and U6 clipping deviations follow the pinned libGDX and TypeScript references. Inactive constraint timelines follow actual update-cache activity.
- The core uses `Arc` asset ownership and IDs, ordered timeline metadata, Rust-style accessors, `Posed<T>` raw/applied storage, per-skeleton Y convention, bounded loaders, `Send + Sync` and reusable `SkeletonRenderer` / `DrawList`.
- Integration architecture includes wgpu `PreparedDraw` ranges and atlas-page identities, Bevy entity-owned runtimes and specialized 2D material, and browser WebGPU-to-WebGL2 selection.
- On stable Rust 1.100.0, 93 minimal tests, 369 runtime-feature tests (0 skipped) and 753 complete upstream-feature tests (2 historical cross-format pose comparisons skipped) passed. The full run uses all 358 stored C++ oracle comparisons and 61 tests across five core integration binaries. All six feature configurations passed Clippy and tests, alongside `spine2d-wgpu` (7 tests with adapter required), `spine2d-bevy` (31 tests including GPU pixel readback), `spine2d-web` (9 native tests + `wasm32-unknown-unknown` Clippy), five zero-allocation cases and 20 Criterion benchmarks.
- Remaining coverage is limited to the two ignored historical cross-format pose tests and cross-browser/driver matrix variance.

## Current references

- [Architecture Decisions](../../decisions.md)
- [Parity Matrix](../../parity.md)
- [Upstream Audit](../../upstream-audit-4.3-latest.md)
- [Upstream Behavior Tests](../../upstream-tests.md)
- [Roadmap](../../roadmap.md)
- [Release Notes and Migration Guide](../../../CHANGELOG.md#060)

Earlier decisions, progress entries and verification records remain historical evidence of the v0.5 development line. The active v0.6 contract is recorded in the documents above.
