# Releasing

The workspace publishes the core, wgpu renderer and Bevy integration in dependency order. `spine2d-web` is the unpublished browser demo. All four crate versions must agree with the release tag.

## Release checklist

1. Update the workspace crate versions and local dependency version requirements together, and refresh the lockfile while preparing the release.
2. Add a non-empty H2 section to `CHANGELOG.md` for the new version, including breaking migration notes. The release-note extractor accepts bracketed headings such as `## [0.6.0]`.
3. Validate the pinned upstream reference and run the CI matrix on stable Rust and the declared MSRV (1.98 for v0.6.0).
4. Verify the core package contents and the publish sequence.

```sh
python3 scripts/extract_release_notes.py --changelog CHANGELOG.md --tag v0.6.0
cargo fmt --all -- --check
RUSTDOCFLAGS="-D warnings" cargo doc --locked --no-deps -p spine2d --features json,binary,bytemuck
RUSTDOCFLAGS="-D warnings" cargo doc --locked --no-deps -p spine2d-wgpu --all-features
RUSTDOCFLAGS="-D warnings" cargo doc --locked --no-deps -p spine2d-bevy
cargo test --locked --doc -p spine2d --features json,binary,bytemuck
cargo test --locked --doc -p spine2d-wgpu --all-features
cargo test --locked --doc -p spine2d-bevy
cargo clippy --locked -p spine2d --all-targets --features json,binary,bytemuck -- -D warnings
cargo nextest run --locked -p spine2d --no-default-features
cargo nextest run --locked -p spine2d --features json,binary,bytemuck
cargo bench --locked -p spine2d --bench runtime_bench --features json,binary -- --test
cargo clippy --locked -p spine2d-wgpu --all-features --all-targets -- -D warnings
SPINE2D_WGPU_REQUIRE_ADAPTER=1 cargo test --locked -p spine2d-wgpu --all-features --all-targets
cargo clippy --locked -p spine2d-web --target wasm32-unknown-unknown -- -D warnings
cargo test --locked -p spine2d-web
cargo clippy --locked -p spine2d-bevy --all-targets -- -D warnings
cargo test --locked -p spine2d-bevy
cargo check --locked -p spine2d-bevy --examples
```

Run the complete upstream gate when the pinned checkout and its examples are available locally.

```sh
python3 scripts/check_upstream_baseline.py --repo repo-ref/spine-runtimes
cargo nextest run --locked -p spine2d --features json,binary,bytemuck,upstream-smoke
```

## Packaging and publishing

```sh
cargo package --locked -p spine2d --list
cargo publish --locked -p spine2d --dry-run
```

Check that the core package excludes `tests/**`, including the oracle corpus. Local upstream checkouts and imported official example assets remain outside distributed packages.

The tagged release workflow validates crate versions and extracts the matching changelog section. The publish order follows the workspace dependencies.

1. `spine2d`
2. `spine2d-wgpu`
3. `spine2d-bevy`

Renderer package publishing resolves the versioned `spine2d` dependency through crates.io, so dependent packages can be verified in their packaged state after the matching core release is available. The workflow publishes in order and creates the GitHub release using the extracted notes. Keep the tag/version contract aligned with the release workflow.
