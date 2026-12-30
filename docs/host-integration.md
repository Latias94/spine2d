# Host Integration Best Practices

This guide targets `spine2d` 0.7 and Spine 4.3 exports. The core loads data, evaluates poses and emits triangles. The host owns I/O, clocks, input coordinates and GPU resources. Start with the [runnable quickstart](../spine2d/examples/quickstart.rs).

## 1. Cargo features and offline asset cooking

The empty default feature set includes the runtime and atlas parser. Its direct dependencies are `indexmap` and `thiserror`. The `binary` feature adds the `.skel` decoder and encoder without adding dependencies. Keep `json` in the offline cooker if the game only loads binary assets. Cargo unifies features, so check the shipping package with `cargo tree -e normal,features`.

```toml
# Shipping game
[dependencies]
spine2d = { version = "0.7", default-features = false, features = ["binary"] }
```

Build the cooker with `features = ["json", "binary"]`. Cook at export scale and apply any finite, positive unit conversion once at load time. Fail the build on an encoding or reload error.

```rust
use spine2d::{Error, LoadLimits, SkelEncodeOptions, SkeletonData};

fn cook(json: &str, limits: LoadLimits) -> Result<Vec<u8>, Error> {
    let data = SkeletonData::from_json_str_with_limits(json, 1.0, limits)?;
    let bytes = data.to_skel_bytes_with_options(SkelEncodeOptions::compact())?;
    SkeletonData::from_skel_bytes_with_limits(&bytes, 1.0, limits)?;
    Ok(bytes)
}
```

`compact()` strips nonessential metadata. Use `data.to_skel_bytes()?` to preserve the source's nonessential flag. Package the atlas text and page images alongside the skeleton.

- Start from `LoadLimits::default()` and tune `max_input_bytes`, `max_decoded_bytes` and table limits to your content. Both JSON (`from_json_str_with_limits`) and binary (`from_skel_bytes_with_limits`) loaders enforce limits while streaming. Re-check cached, edited or hot-reloaded assets against stricter scene budgets with `data.check_limits(&limits)?` and `atlas.check_limits(&limits)?`, or inspect timelines and attachments uniformly via `Timeline::frame_count()`, `Timeline::duration()`, and `AttachmentData::{path, sequence, vertices}`. Cap reads before buffering files or browser responses and budget decoded image pixels separately.
- Parse with `Atlas::parse_with_limits(text, &limits)?`. Check `atlas.has_unresolved_page_sizes()` and call `atlas.set_page_size(page_index, width, height)?` with each decoded image's nonzero pixel dimensions before sharing the atlas or building GPU bindings.

## 2. Frame loop and panic-safe command capture

Clear the event buffer once **before commands**. A direct `set_animation` can dispatch `Start` immediately. Capture that phase and append update and apply events to the same buffer. In this example the host passes `Some(name)` only when it wants to start or replace track 0.

```rust
use spine2d::{
    AnimationEventRecord, AnimationState, Atlas, DrawList, Error, Physics,
    PhysicsMovementAdapter, Skeleton, SkeletonPhysicsMovement, SkeletonRenderer,
};

struct Actor {
    skeleton: Skeleton,
    state: AnimationState,
    movement: SkeletonPhysicsMovement,
    events: Vec<AnimationEventRecord>,
}

impl Actor {
    fn frame(
        &mut self,
        dt: f32,
        start: Option<&str>,
        host: &impl PhysicsMovementAdapter,
        atlas: &Atlas,
        renderer: &mut SkeletonRenderer,
        draws: &mut DrawList,
    ) -> Result<(), Error> {
        let Self { skeleton, state, movement, events } = self;
        events.clear();
        if let Some(name) = start {
            state.capture_events(events, |s| s.set_animation(0, name, true))?;
        }
        state.update_with_events(dt, events);
        state.try_apply_with_events(skeleton, events)?;
        skeleton.update(dt * state.time_scale());
        movement.apply_transform_movement(skeleton, host);
        skeleton.update_world_transform(Physics::Update);
        renderer.render(skeleton, Some(atlas), draws);
        Ok(())
    }
}
```

**Clock policy.** Supply seconds. Reject negative or non-finite frame deltas at the host boundary. Validate time scales, their products with the delta, transforms and external pose inputs before use. Bound catch-up after a browser tab resumes. Pass unscaled `dt` to the state, which applies its own scale internally. Advance the separate skeleton physics clock once using the scaled delta.

**Zero delta.** A tick with `dt == 0.0` can still start tracks, process due transitions and apply the initial pose. Run the sequence above when commands need to take effect. For a frozen redraw reuse the draw list. To recompute transforms with existing physics offsets and no simulation step, use `Physics::Pose` and skip movement injection.

**Dispatch and recovery.** `capture_events` wraps `defer_events()` and flushes on normal return, including a returned `Err`. For a batch, issue commands through the returned `EventQueueGuard` and consume it with `guard.flush_events(events)`. Dropping the guard only restores the nesting depth. If a command unwinds, already executed commands remain effective and pending events stay queued; check `state.pending_event_count()` or `state.is_queue_deferred()`, and after recovery call `state.flush_events(events)` before another dispatching operation. An outer guard, manual queue disable or active listener delays draining. Consume records in FIFO order and use `record.animation_name()` and `record.track_index` even if disposal has invalidated `record.entry`.

**Bevy ECS.** `Spine2dPlugin` drives this lifecycle for each `SpineRuntime`. Write controls in `SpineSystemSet::Config` and read bounds and `SpineAnimationEvent` messages after `SpineSystemSet::Render`. Avoid ticking the same entity twice. The loader recognizes `.spine.json` and `.skel` by default. Plain `.json` requires `register_plain_json_extension`.

## 3. Zero steady-state heap allocations

Keep each actor's `Skeleton`, `AnimationState`, `Vec<AnimationEventRecord>` and `SkeletonBounds` alive. Reuse a `SkeletonRenderer` and `DrawList` per worker or ordered pass. Warm up representative mixes, clipping, deforms, sequences and bursts of events. Larger workloads can grow buffers again.

- `render` clears the output while retaining capacity. For multiple actors, clear once and call `append` in painter's order. Compatible adjacent draws can merge across actors. Bake each actor's placement into the vertices or keep separate submissions when model matrices differ.
- Resolve atlas pages up front. Switching skeleton data clears the renderer's fallback path cache. Alternating unresolved assets can allocate every frame.
- Keep loading, collecting `constraints_mut()` and one-shot bounds queries outside the allocation-sensitive loop. Measure host callbacks, ECS messages and GPU staging separately from the [core allocation tests](../spine2d/tests/zero_alloc_steady_state.rs).

```rust
use spine2d::{Atlas, DrawList, Skeleton, SkeletonRenderer};

fn batch(renderer: &mut SkeletonRenderer, out: &mut DrawList, actors: &[(&Skeleton, &Atlas)]) {
    out.clear();
    for &(skeleton, atlas) in actors {
        renderer.append(skeleton, Some(atlas), out);
    }
}
```

## 4. Concurrency, coordinates and hot reload

Share immutable `Arc<SkeletonData>` and `Arc<Atlas>` across instances. The skeleton loaders already return an `Arc`. The core types are `Send + Sync`, so workers can evaluate independent actors in parallel. Give each actor one mutable owner per tick and preserve submission order when combining worker output.

Choose the Y axis per instance with `skeleton.set_y_down(true)` for downward-positive coordinates. Check it with `is_y_down()`. Apply the camera projection once and invert it for pointer input. Texture orientation is independent. Use `Atlas::flip_v()` only when the texture convention requires it.

**Reload at a frame boundary.**

1. Load and validate the replacement data, atlas and textures before swapping. Keep the last working generation if loading fails. Compare `skeleton.data().id()` with `new_data.id()`. Each fresh load gets a new `SkeletonDataId` even when filenames match.
2. For new skeleton data, build a fresh `Skeleton` and restore instance settings. Rebuild mix settings on `AnimationStateData::new(new_data)` and call `state.rebind_data(mixes)`. This clears tracks. Outgoing listeners already see the new binding. Capture the rebind if you need lifecycle records. Resolve skins and animations by name again and discard stale entry handles.
3. Invalidate movement history, refresh bounds and rebuild draws. For an atlas-only change, replace the atlas and page bindings while retaining playback. Once old draws have retired, call `textures.remove_atlas(old_atlas.id())` on `spine2d_wgpu::AtlasTextureMap`. Separately retire any obsolete path bindings with `remove_path`.

## 5. GPU rendering contract

For wgpu, Vulkan, DX12 or Metal, use an indexed triangle list and preserve draw order. The `#[repr(C)]` `Vertex` stride is **48 bytes**. The [wgpu shader](../spine2d-wgpu/src/spine.wgsl) reads these attributes.

| Location | Field | Byte offset | Format |
| --- | --- | ---: | --- |
| 0 | `position` | 0 | Float32x2 |
| 1 | `uv` | 8 | Float32x2 |
| 2 | `color` (light) | 16 | Float32x4 |
| 3 | `dark_color` (dark) | 32 | Float32x4 |

Enable `spine2d/bytemuck` and add `bytemuck` as a direct host dependency for byte uploads.

```rust
fn uploads(draws: &spine2d::DrawList) -> (&[u8], &[u8]) {
    (bytemuck::cast_slice(&draws.vertices), bytemuck::cast_slice(&draws.indices))
}
```

Bind **u32** indices. Each `Draw` uses `first_index..first_index + index_count` in index elements. Indices already include the vertex base within the list. Bind textures by `draw.atlas_id.zip(draw.page_index)`. Use `draw.texture_path` only when the pair is incomplete. A missing binding for a complete key is a resource error. Falling back by filename can pick another atlas's page.

### Two-color tint and alpha

Sample the original encoded-sRGB bytes in the atlas page's alpha representation. The wgpu uploader uses `Rgba8Unorm`. If hardware decodes sRGB on sample, restore encoded RGB before tinting. Preserve alpha throughout. Select premultiplied alpha (PMA) with `draw.premultiplied_alpha`. On two-color vertices `dark.a` is 1 for PMA and 0 for straight alpha. One-color vertices carry zero dark RGB and `dark.a = 1` in both modes.

For texel `T`, light `L` and dark `D`, the core has already associated the PMA tint RGB with light alpha. Use component-wise operations.

```text
A = T.a * L.a
if T.a <= 0 or A <= 0: return transparent black
straight RGB = T.rgb * L.rgb + (1 - T.rgb) * D.rgb
PMA RGB      = T.rgb * L.rgb + ((T.a - 1) * D.a + 1 - T.rgb) * D.rgb
```

For an sRGB attachment expecting linear fragment output, convert straight RGB with `srgb_to_linear(RGB)` and PMA RGB with `srgb_to_linear(RGB / A) * A`. For an encoded UNORM pass retain encoded RGB. **Straight Multiply and Screen require one extra step** after conversion and before blending. Multiply RGB by `A`. PMA already includes that factor.

### Custom vertex layouts, 2D normal maps and per-region UV clamp

Keep the default 48-byte `Vertex` + `DrawList` path for standard shaders. When a custom 2D pipeline needs per-region UV clamp bounds (for companion normal maps, outlines or bilinear filtering on multi-region atlas pages), packing rotation (`AtlasRegion::degrees()`), or per-slot material hooks without splitting a single atlas page into one draw call per slot, stream clipped geometry directly through `SkeletonRenderer::emit`:

```rust
use spine2d::{Atlas, Skeleton, SkeletonRenderer};

#[repr(C)]
struct LitVertex {
    position: [f32; 2],
    uv: [f32; 2],
    color: [f32; 4],
    dark_color: [f32; 4],
    uv_bounds: [f32; 4], // [u_min, v_min, u_max, v_max] in the atlas's current V convention.
}

fn build_lit_vertices(
    renderer: &mut SkeletonRenderer,
    skeleton: &Skeleton,
    atlas: &Atlas,
    out_vertices: &mut Vec<LitVertex>,
    out_indices: &mut Vec<u32>,
) {
    out_vertices.clear();
    out_indices.clear();
    renderer.emit(skeleton, Some(atlas), |part| {
        // Half-texel inset stays ordered (min <= max) after `Atlas::flip_v()` and on 1x1 regions.
        let uv_bounds = part.uv_bounds_inset(0.5).unwrap_or([0.0, 0.0, 1.0, 1.0]);
        let base = out_vertices.len() as u32;
        out_vertices.extend(part.positions.iter().zip(part.uvs).map(|(&position, &uv)| {
            LitVertex {
                position,
                uv,
                color: part.color,
                dark_color: part.dark_color,
                uv_bounds,
            }
        }));
        out_indices.extend(part.indices.iter().map(|&i| base + i));
    });
}
```

Alternatively, once `!atlas.has_unresolved_page_sizes()` (and rebuilt after any `set_page_size` or `flip_v` call), upload `atlas.regions()` once into a static GPU storage buffer (keyed by `part.region_index`, storing `region.uv_bounds_inset(page, 0.5)` and `region.degrees()`) and write only a compact `u32` region index per vertex. Pack companion normal maps without PMA and disable packer rotation unless your shader rotates tangent vectors using `region.degrees()` or screen-space derivatives (`dpdx`/`dpdy`).

### Blend factors and sampling

Use Add for both equations. Each cell lists (source, destination). `Dst` and `Src` in the RGB columns mean destination and source color. Alpha factors are identical for straight and PMA inputs.

| Mode | Straight RGB | PMA RGB | Alpha (both) |
| --- | --- | --- | --- |
| Normal | SrcAlpha, OneMinusSrcAlpha | One, OneMinusSrcAlpha | One, OneMinusSrcAlpha |
| Additive | SrcAlpha, One | One, One | One, One |
| Multiply | Dst, OneMinusSrcAlpha | Dst, OneMinusSrcAlpha | One, OneMinusSrcAlpha |
| Screen | One, OneMinusSrc | One, OneMinusSrc | One, OneMinusSrcAlpha |

Use `AtlasFilter` as the single source of truth. Read `page.min_filter.min_is_linear()`, `page.mag_filter.mag_is_linear()` and `page.min_filter.mipmap_is_linear()` separately. Honor `wrap_u` and `wrap_v`. Set `lod_max_clamp = 0.0` when `!page.min_filter.uses_mipmaps()`. A nearest mip filter alone still selects lower levels. Supply a mip chain when required. The [wgpu page uploader](../spine2d-wgpu/src/textures.rs) creates only level zero.

## 6. Gameplay bounds, hit-testing and host physics

After world transforms, choose the query that matches the question.

| Question | Query |
| --- | --- |
| Which authored hitbox did the pointer hit? | `bounds.update(&skeleton, true)` on a reusable `SkeletonBounds`, then `aabb_contains_point(x, y)` for early rejection and `contains_point(&skeleton, x, y)` for the polygon. Use `intersects_segment` for a segment. |
| What is the approximate extent of the artwork? | `skeleton.estimate_bounds()` covers active regions and meshes without atlas trim or clipping. |
| What geometry remains after trim and clipping? | `renderer.render_bounds(&skeleton, Some(&atlas))` (zero steady-state allocations reusing the renderer's scratch buffers), or `draws.bounds()` / `draws.bounds_min_max()` scanning indexed triangles in `O(I)` straight from an already built `DrawList` (matching `render_bounds`). For one-shot queries without a renderer, use `skeleton.render_bounds(Some(&atlas), &mut clipper)`. For vertex-bearing attachment queries in a hot loop, reuse a buffer with `attachment.compute_world_vertices_into(&skeleton, slot_index, &mut buf)`. |

Use the same pose and skeleton-space world coordinates for both the query and the cached polygons. Refresh after skin or attachment changes. `bounds.aabb()` and both artwork queries return an optional `(min_x, min_y, width, height)`. Handle `None` explicitly.

For moving hosts, implement `PhysicsMovementAdapter::read_transform` with world position and requested rotation in degrees. Implement `world_to_skeleton` using the current inverse host transform. Keep one `SkeletonPhysicsMovement` per actor. Inheritance starts disabled. For full translation and rotation use `SkeletonPhysicsMovement::with_inheritance(1.0, 1.0, 1.0)`. The first valid sample establishes a baseline. Subsequent samples project both positions using the current adapter and wrap angular deltas across ±180°. Call `reset_transform(host)` after teleporting or `invalidate_baseline()` on reload. Bevy exposes this through `SpinePhysicsMovement`.

## 7. Pre-ship checklist and common pitfalls

- [ ] Reload cooked assets under shipping limits. Check missing page dimensions and duplicate filenames across atlases.
- [ ] Exercise a zero-delta start, interrupted mix and listener recovery. Confirm each expected event reaches gameplay once.
- [ ] Profile a warmed scene with clipping, events and many actors. Check that later actors append without erasing earlier ones.
- [ ] Test both Y conventions, camera zoom, hitboxes, teleport and hot reload during playback.
- [ ] Check all four blend modes on straight and PMA pages over light and dark backgrounds. Include transparent borders and a minified sprite.
- [ ] On WebAssembly, test tab resume and graphics recovery. The [browser viewer](../spine2d-web/src/lib.rs) tries WebGPU and falls back to WebGL2 on a fresh canvas. Recreate device resources and page bindings when switching backends.
