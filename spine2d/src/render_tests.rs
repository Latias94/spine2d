use crate::{
    Atlas, DrawListOptions, SkeletonData, SkeletonRenderer, build_draw_list,
    build_draw_list_with_atlas,
};

fn assert_approx(actual: f32, expected: f32) {
    let diff = (actual - expected).abs();
    assert!(
        diff <= 1.0e-6,
        "expected {expected}, got {actual} (diff {diff})"
    );
}

#[test]
fn emit_reconstructs_clipped_pma_dark_geometry() {
    let data = SkeletonData::from_json_str(
        r#"
{
  "skeleton": { "spine": "4.3.00" },
  "bones": [ { "name": "root" } ],
  "slots": [
    { "name": "clip", "bone": "root", "attachment": "mask" },
    { "name": "mesh", "bone": "root", "attachment": "fabric", "dark": "808080" }
  ],
  "skins": {
    "default": {
      "clip": { "mask": { "type": "clipping", "end": "mesh", "vertexCount": 6,
        "vertices": [-1,-1, 3,-1, 3,3, 1,3, 1,-1, -1,3] } },
      "mesh": { "fabric": { "type": "mesh", "path": "fabric",
        "uvs": [0,0, 1,0, 1,1, 0,1],
        "vertices": [0,0, 2,0, 2,2, 0,2], "triangles": [0,1,2, 2,3,0] } }
    }
  },
  "animations": {}
}
"#,
    )
    .unwrap();
    let mut skeleton = crate::Skeleton::new(data);
    skeleton.setup_pose();
    skeleton.update_world_transform(crate::Physics::None);
    let atlas = r#"page.png
size: 16,16
pma: true
fabric
  bounds: 0,0,8,8
"#
    .parse::<Atlas>()
    .unwrap();

    let mut renderer = SkeletonRenderer::new();
    let mut expected = crate::DrawList::default();
    renderer.render(&skeleton, Some(&atlas), &mut expected);

    let mut actual = crate::DrawList::default();
    renderer.emit(&skeleton, Some(&atlas), |part| {
        let base = actual.vertices.len() as u32;
        for (&position, &uv) in part.positions.iter().zip(part.uvs.iter()) {
            actual.vertices.push(crate::Vertex {
                position,
                uv,
                color: part.color,
                dark_color: part.dark_color,
            });
        }
        let first_index = actual.indices.len();
        actual
            .indices
            .extend(part.indices.iter().map(|index| base + *index));
        actual.draws.push(crate::Draw {
            atlas_id: part.atlas_id,
            page_index: part.page_index,
            texture_path: part.texture_path.clone(),
            blend: part.blend,
            premultiplied_alpha: part.premultiplied_alpha,
            first_index,
            index_count: part.indices.len(),
        });
    });

    assert_eq!(actual, expected);
    assert_eq!(expected.draws.len(), 1);
    assert!(
        expected
            .vertices
            .iter()
            .all(|vertex| vertex.dark_color[3] == 1.0)
    );
    assert!(expected.vertices.iter().all(|vertex| vertex.color[3] > 0.0));
}

#[test]
fn draw_and_renderer_bounds_match_skeleton_render_bounds() {
    let data = SkeletonData::from_json_str(
        r#"
{
  "skeleton": { "spine": "4.3.00" },
  "bones": [ { "name": "root" } ],
  "slots": [ { "name": "slot0", "bone": "root", "attachment": "head" } ],
  "skins": { "default": { "slot0": {
    "head": { "type": "region", "path": "head", "x": 1, "y": 2, "width": 4, "height": 6 }
  } } },
  "animations": {}
}
"#,
    )
    .unwrap();
    let mut skeleton = crate::Skeleton::new(data);
    skeleton.setup_pose();
    skeleton.update_world_transform(crate::Physics::None);
    let atlas = r#"page.png
size: 32,32
head
  bounds: 0,0,8,8
"#
    .parse::<Atlas>()
    .unwrap();
    let mut renderer = SkeletonRenderer::new();
    let mut draw_list = crate::DrawList::default();
    renderer.render(&skeleton, Some(&atlas), &mut draw_list);
    let mut clipper = crate::SkeletonClipper::new();

    assert_eq!(
        draw_list.bounds(),
        skeleton.render_bounds(Some(&atlas), &mut clipper)
    );
    assert_eq!(
        renderer.render_bounds(&skeleton, Some(&atlas)),
        skeleton.render_bounds(Some(&atlas), &mut clipper)
    );
}

#[test]
fn region_attachment_uvs_and_bounds_match_mesh_for_all_four_rotations() {
    for degrees in [0, 90, 180, 270] {
        let mut atlas = format!(
            "page.png\nsize: 100,200\nimg\n  rotate: {degrees}\n  xy: 20,30\n  size: 20,10\n"
        )
        .parse::<Atlas>()
        .unwrap();

        let data = SkeletonData::from_json_str(
            r#"{
              "skeleton": { "spine": "4.3.00" },
              "bones": [ { "name": "root" } ],
              "slots": [
                { "name": "rslot", "bone": "root", "attachment": "r" },
                { "name": "mslot", "bone": "root", "attachment": "m" }
              ],
              "skins": { "default": {
                "rslot": { "r": { "type": "region", "path": "img", "width": 20, "height": 10 } },
                "mslot": { "m": {
                  "type": "mesh", "path": "img",
                  "uvs": [1,1, 0,1, 0,0, 1,0],
                  "vertices": [10,-5, -10,-5, -10,5, 10,5],
                  "triangles": [0,1,2, 2,3,0]
                } }
              } },
              "animations": {}
            }"#,
        )
        .unwrap();

        for flip in [false, true] {
            if flip {
                atlas.flip_v();
            }
            let mut skeleton = crate::Skeleton::new(std::sync::Arc::clone(&data));
            skeleton.setup_pose();
            skeleton.update_world_transform(crate::Physics::None);

            let mut renderer = SkeletonRenderer::new();
            let mut emitted_uvs: Vec<Vec<[f32; 2]>> = Vec::new();
            let mut emitted_bounds: Vec<[f32; 4]> = Vec::new();
            renderer.emit(&skeleton, Some(&atlas), |part| {
                emitted_uvs.push(part.uvs.to_vec());
                emitted_bounds.push(part.uv_bounds().unwrap());
            });
            assert_eq!(emitted_uvs.len(), 2, "degrees={degrees} flip={flip}");
            assert_eq!(emitted_bounds[0], emitted_bounds[1]);
            for (r_uv, m_uv) in emitted_uvs[0].iter().zip(&emitted_uvs[1]) {
                assert_approx(r_uv[0], m_uv[0]);
                assert_approx(r_uv[1], m_uv[1]);
                assert!(r_uv[0] >= emitted_bounds[0][0] - 1.0e-6);
                assert!(r_uv[0] <= emitted_bounds[0][2] + 1.0e-6);
                assert!(r_uv[1] >= emitted_bounds[0][1] - 1.0e-6);
                assert!(r_uv[1] <= emitted_bounds[0][3] + 1.0e-6);
            }
        }
    }
}

#[test]
fn draw_list_and_render_bounds_ignore_unreferenced_vertices_and_reject_mixed_nan() {
    // 1. DrawList ignores unreferenced vertices (even NaN/huge) and rejects referenced NaN.
    let mut list = crate::DrawList::new();
    let v = |position| crate::Vertex {
        position,
        uv: [0.0, 0.0],
        color: [1.0; 4],
        dark_color: [0.0, 0.0, 0.0, 1.0],
    };
    list.vertices = vec![
        v([0.0, 1.0]),
        v([4.0, 5.0]),
        v([2.0, 3.0]),
        v([f32::NAN, 999.0]), // unreferenced
    ];
    list.indices = vec![0, 1, 2];
    assert_eq!(list.bounds_min_max(), Some(([0.0, 1.0], [4.0, 5.0])));
    assert_eq!(list.bounds(), Some((0.0, 1.0, 4.0, 4.0)));

    // Referenced NaN returns None even when other vertices are finite.
    list.indices.push(3);
    assert_eq!(list.bounds_min_max(), None);
    assert_eq!(list.bounds(), None);

    // Extreme finite coordinates where max - min overflows f32: bounds_min_max succeeds, bounds returns None.
    list.vertices = vec![v([-3.0e38, -1.0]), v([3.0e38, 1.0]), v([0.0, 0.0])];
    list.indices = vec![0, 1, 2];
    assert_eq!(
        list.bounds_min_max(),
        Some(([-3.0e38, -1.0], [3.0e38, 1.0]))
    );
    assert_eq!(list.bounds(), None);

    // 2. Mixed finite + NaN slots return None across render_bounds, renderer.render_bounds, estimate_bounds.
    let data = SkeletonData::from_json_str(
        r#"{
          "skeleton": { "spine": "4.3.00" },
          "bones": [ { "name": "ok" }, { "name": "bad" } ],
          "slots": [
            { "name": "s0", "bone": "ok", "attachment": "r0" },
            { "name": "s1", "bone": "bad", "attachment": "r1" }
          ],
          "skins": { "default": {
            "s0": { "r0": { "type": "region", "path": "a", "width": 2, "height": 2 } },
            "s1": { "r1": { "type": "region", "path": "b", "width": 2, "height": 2 } }
          } },
          "animations": {}
        }"#,
    )
    .unwrap();
    let mut skeleton = crate::Skeleton::new(data);
    skeleton.setup_pose();
    skeleton.bones_mut()[1].set_x(f32::NAN);
    skeleton.update_world_transform(crate::Physics::None);

    let mut clipper = crate::SkeletonClipper::new();
    let mut renderer = SkeletonRenderer::new();
    let mut draw_list = crate::DrawList::new();
    renderer.render(&skeleton, None, &mut draw_list);
    assert_eq!(skeleton.estimate_bounds(), None);
    assert_eq!(skeleton.render_bounds(None, &mut clipper), None);
    assert_eq!(renderer.render_bounds(&skeleton, None), None);
    assert_eq!(draw_list.bounds(), None);
}

#[test]
fn emit_supports_one_page_normal_map_batches_with_region_metadata() {
    let data = SkeletonData::from_json_str(
        r#"
{
  "skeleton": { "spine": "4.3.00" },
  "bones": [ { "name": "root" } ],
  "slots": [
    { "name": "a", "bone": "root", "attachment": "a" },
    { "name": "b", "bone": "root", "attachment": "b" }
  ],
  "skins": { "default": {
    "a": { "a": { "type": "region", "path": "a", "width": 4, "height": 8 } },
    "b": { "b": { "type": "region", "path": "b", "x": 5, "width": 8, "height": 4 } }
  } },
  "animations": {}
}
"#,
    )
    .unwrap();
    let mut skeleton = crate::Skeleton::new(data);
    skeleton.setup_pose();
    skeleton.update_world_transform(crate::Physics::None);
    let atlas = r#"page.png
size: 100,100
a
  bounds: 0,0,10,20
b
  rotate: 90
  bounds: 20,0,20,10
"#
    .parse::<Atlas>()
    .unwrap();

    #[derive(Debug)]
    struct NormalMapVertex {
        position: [f32; 2],
        uv: [f32; 2],
        region_uv_bounds: [f32; 4],
        region_index: usize,
    }

    let mut renderer = SkeletonRenderer::new();
    let mut normal_map_vertices = Vec::new();
    let mut active_page = None;
    let mut page_draw_calls = 0;
    renderer.emit(&skeleton, Some(&atlas), |part| {
        let page_key = (part.atlas_id, part.page_index);
        if active_page != Some(page_key) {
            active_page = Some(page_key);
            page_draw_calls += 1;
        }
        let bounds = part.uv_bounds_inset(0.5).unwrap();
        let region_index = part.region_index.unwrap();
        for (&position, &uv) in part.positions.iter().zip(part.uvs.iter()) {
            normal_map_vertices.push(NormalMapVertex {
                position,
                uv,
                region_uv_bounds: bounds,
                region_index,
            });
        }
    });

    assert_eq!(page_draw_calls, 1);
    assert_eq!(normal_map_vertices.len(), 8);
    assert_eq!(
        normal_map_vertices
            .iter()
            .map(|vertex| vertex.region_index)
            .collect::<std::collections::BTreeSet<_>>(),
        [0, 1].into_iter().collect()
    );
    assert!(normal_map_vertices.iter().all(|vertex| {
        vertex.position.iter().all(|value| value.is_finite())
            && vertex.uv.iter().all(|value| value.is_finite())
            && vertex.region_uv_bounds[0] <= vertex.region_uv_bounds[2]
            && vertex.region_uv_bounds[1] <= vertex.region_uv_bounds[3]
    }));
}

#[test]
fn build_draw_list_region_attachment_quad() {
    let data = SkeletonData::from_json_str(
        r#"
{
  "skeleton": { "spine": "4.3.00" },
  "bones": [ { "name": "root" } ],
  "slots": [ { "name": "slot0", "bone": "root", "attachment": "head" } ],
  "skins": {
    "default": {
      "slot0": {
        "head": { "type": "region", "path": "head.png", "x": 1, "y": 2, "rotation": 0, "scaleX": 1, "scaleY": 1, "width": 2, "height": 2 }
      }
    }
  },
  "animations": {}
}
"#
    )
    .unwrap();
    let mut skeleton = crate::Skeleton::new(data);
    skeleton.setup_pose();
    skeleton.update_world_transform(crate::Physics::None);

    let draw_list = build_draw_list(&skeleton);
    assert_eq!(draw_list.draws.len(), 1);
    assert_eq!(draw_list.vertices.len(), 4);
    assert_eq!(draw_list.indices.len(), 6);
    assert_eq!(draw_list.draws[0].texture_path.as_ref(), "head.png");
    assert_eq!(draw_list.draws[0].blend, crate::BlendMode::Normal);
    assert!(!draw_list.draws[0].premultiplied_alpha);

    // Vertex order matches spine-cpp `RegionAttachment.computeWorldVertices`: BR, BL, UL, UR.
    let br = draw_list.vertices[0].position;
    let bl = draw_list.vertices[1].position;
    let ul = draw_list.vertices[2].position;
    let ur = draw_list.vertices[3].position;
    assert_approx(br[0], 2.0);
    assert_approx(br[1], 1.0);
    assert_approx(bl[0], 0.0);
    assert_approx(bl[1], 1.0);
    assert_approx(ul[0], 0.0);
    assert_approx(ul[1], 3.0);
    assert_approx(ur[0], 2.0);
    assert_approx(ur[1], 3.0);
}

#[test]
fn build_draw_list_batches_draws_by_texture_path() {
    let data = SkeletonData::from_json_str(
        r#"
{
  "skeleton": { "spine": "4.3.00" },
  "bones": [ { "name": "root" } ],
  "slots": [
    { "name": "slot0", "bone": "root", "attachment": "a" },
    { "name": "slot1", "bone": "root", "attachment": "b" }
  ],
  "skins": {
    "default": {
      "slot0": { "a": { "type": "region", "path": "page.png", "width": 2, "height": 2 } },
      "slot1": { "b": { "type": "region", "path": "page.png", "width": 2, "height": 2 } }
    }
  },
  "animations": {}
}
"#,
    )
    .unwrap();
    let mut skeleton = crate::Skeleton::new(data);
    skeleton.setup_pose();
    skeleton.update_world_transform(crate::Physics::None);

    let draw_list = build_draw_list(&skeleton);
    assert_eq!(draw_list.draws.len(), 1);
    assert_eq!(draw_list.draws[0].texture_path.as_ref(), "page.png");
    assert_eq!(draw_list.draws[0].blend, crate::BlendMode::Normal);
    assert!(!draw_list.draws[0].premultiplied_alpha);
    assert_eq!(draw_list.indices.len(), 12);
    assert_eq!(draw_list.draws[0].first_index, 0);
    assert_eq!(draw_list.draws[0].index_count, 12);
}

#[test]
fn build_draw_list_batches_color_by_default_and_splits_in_oracle_mode() {
    let data = SkeletonData::from_json_str(
        r#"
{
  "skeleton": { "spine": "4.3.00" },
  "bones": [ { "name": "root" } ],
  "slots": [
    { "name": "slot0", "bone": "root", "attachment": "a", "color": "ffffffff" },
    { "name": "slot1", "bone": "root", "attachment": "b", "color": "808080ff" }
  ],
  "skins": {
    "default": {
      "slot0": { "a": { "type": "region", "path": "page.png", "width": 2, "height": 2 } },
      "slot1": { "b": { "type": "region", "path": "page.png", "width": 2, "height": 2 } }
    }
  },
  "animations": {}
}
"#,
    )
    .unwrap();
    let mut skeleton = crate::Skeleton::new(data);
    skeleton.setup_pose();
    skeleton.update_world_transform(crate::Physics::None);

    // Default v0.6 draw list batches different vertex colors into a single draw call.
    let draw_list = build_draw_list(&skeleton);
    assert_eq!(draw_list.draws.len(), 1);
    assert_eq!(draw_list.draws[0].texture_path.as_ref(), "page.png");
    assert_eq!(draw_list.draws[0].first_index, 0);
    assert_eq!(draw_list.draws[0].index_count, 12);

    // Oracle-compatible mode splits draws when vertex color changes (matching spine-cpp RenderCommand).
    let mut renderer = SkeletonRenderer::with_options(DrawListOptions::oracle_compatible());
    let mut oracle_list = crate::DrawList::default();
    renderer.append(&skeleton, None, &mut oracle_list);
    assert_eq!(oracle_list.draws.len(), 2);
    assert_eq!(oracle_list.draws[0].texture_path.as_ref(), "page.png");
    assert_eq!(oracle_list.draws[0].first_index, 0);
    assert_eq!(oracle_list.draws[0].index_count, 6);
    assert_eq!(oracle_list.draws[1].texture_path.as_ref(), "page.png");
    assert_eq!(oracle_list.draws[1].first_index, 6);
    assert_eq!(oracle_list.draws[1].index_count, 6);
}

#[test]
fn build_draw_list_with_atlas_sets_uv_and_page_texture() {
    let data = SkeletonData::from_json_str(
        r#"
{
  "skeleton": { "spine": "4.3.00" },
  "bones": [ { "name": "root" } ],
  "slots": [ { "name": "slot0", "bone": "root", "attachment": "head" } ],
  "skins": {
    "default": {
      "slot0": {
        "head": { "type": "region", "path": "head", "x": 0, "y": 0, "rotation": 0, "scaleX": 1, "scaleY": 1, "width": 2, "height": 2 }
      }
    }
  },
  "animations": {}
}
"#
    )
    .unwrap();
    let mut skeleton = crate::Skeleton::new(data);
    skeleton.setup_pose();
    skeleton.update_world_transform(crate::Physics::None);

    let atlas = r#"
page.png
size: 64,64
head
  rotate: false
  xy: 16, 32
  size: 16, 16
"#
    .parse::<Atlas>()
    .unwrap();

    let draw_list = build_draw_list_with_atlas(&skeleton, &atlas);
    assert_eq!(draw_list.draws[0].texture_path.as_ref(), "page.png");
    assert!(!draw_list.draws[0].premultiplied_alpha);

    let uv0 = draw_list.vertices[0].uv;
    let uv2 = draw_list.vertices[2].uv;
    // Vertex order: BR, BL, UL, UR.
    assert_approx(uv0[0], 32.0 / 64.0);
    assert_approx(uv0[1], 48.0 / 64.0);
    assert_approx(uv2[0], 16.0 / 64.0);
    assert_approx(uv2[1], 32.0 / 64.0);
}

#[test]
fn build_draw_list_uses_flipped_atlas_region_v_coordinates() {
    let data = SkeletonData::from_json_str(
        r#"
{
  "skeleton": { "spine": "4.3.00" },
  "bones": [ { "name": "root" } ],
  "slots": [ { "name": "slot0", "bone": "root", "attachment": "head" } ],
  "skins": {
    "default": {
      "slot0": {
        "head": { "type": "region", "path": "head", "width": 2, "height": 2 }
      }
    }
  },
  "animations": {}
}
"#,
    )
    .unwrap();
    let mut skeleton = crate::Skeleton::new(data);
    skeleton.setup_pose();
    skeleton.update_world_transform(crate::Physics::None);

    let mut atlas = r#"
page.png
size: 64,64
head
  rotate: false
  xy: 16, 32
  size: 16, 16
"#
    .parse::<Atlas>()
    .unwrap();
    atlas.flip_v();

    let draw_list = build_draw_list_with_atlas(&skeleton, &atlas);
    let uv0 = draw_list.vertices[0].uv;
    let uv2 = draw_list.vertices[2].uv;
    assert_approx(uv0[0], 32.0 / 64.0);
    assert_approx(uv0[1], 1.0 - 48.0 / 64.0);
    assert_approx(uv2[0], 16.0 / 64.0);
    assert_approx(uv2[1], 1.0 - 32.0 / 64.0);
}

#[test]
fn build_draw_list_with_rotated_atlas_region_rotates_uvs() {
    let data = SkeletonData::from_json_str(
        r#"
{
  "skeleton": { "spine": "4.3.00" },
  "bones": [ { "name": "root" } ],
  "slots": [ { "name": "slot0", "bone": "root", "attachment": "head" } ],
  "skins": {
    "default": {
      "slot0": {
        "head": { "type": "region", "path": "head", "x": 0, "y": 0, "rotation": 0, "scaleX": 1, "scaleY": 1, "width": 2, "height": 2 }
      }
    }
  },
  "animations": {}
}
"#
    )
    .unwrap();
    let mut skeleton = crate::Skeleton::new(data);
    skeleton.setup_pose();
    skeleton.update_world_transform(crate::Physics::None);

    let atlas = r#"
page.png
size: 64,64
head
  rotate: true
  xy: 16, 32
  size: 16, 8
"#
    .parse::<Atlas>()
    .unwrap();

    let draw_list = build_draw_list_with_atlas(&skeleton, &atlas);
    assert_eq!(draw_list.draws[0].texture_path.as_ref(), "page.png");
    assert!(!draw_list.draws[0].premultiplied_alpha);

    let u = 16.0 / 64.0;
    let v = 32.0 / 64.0;
    let u2 = 24.0 / 64.0;
    let v2 = 48.0 / 64.0;

    let uv0 = draw_list.vertices[0].uv;
    let uv1 = draw_list.vertices[1].uv;
    let uv2 = draw_list.vertices[2].uv;
    let uv3 = draw_list.vertices[3].uv;

    // Vertex order: BR, BL, UL, UR.
    // For degrees=90, spine-cpp maps:
    // BR=(u2,v), BL=(u2,v2), UL=(u,v2), UR=(u,v).
    assert_approx(uv0[0], u2);
    assert_approx(uv0[1], v);
    assert_approx(uv1[0], u2);
    assert_approx(uv1[1], v2);
    assert_approx(uv2[0], u);
    assert_approx(uv2[1], v2);
    assert_approx(uv3[0], u);
    assert_approx(uv3[1], v);
}

#[test]
fn build_draw_list_mesh_attachment_outputs_vertices_and_indices() {
    let data = SkeletonData::from_json_str(
        r#"
{
  "skeleton": { "spine": "4.3.00" },
  "bones": [ { "name": "root" } ],
  "slots": [ { "name": "slot0", "bone": "root", "attachment": "mesh0" } ],
  "skins": {
    "default": {
      "slot0": {
        "mesh0": {
          "type": "mesh",
          "path": "mesh0",
          "uvs": [0,0, 1,0, 1,1, 0,1],
          "vertices": [-1,-1, 1,-1, 1,1, -1,1],
          "triangles": [0,1,2, 2,3,0]
        }
      }
    }
  },
  "animations": {}
}
"#,
    )
    .unwrap();
    let mut skeleton = crate::Skeleton::new(data);
    skeleton.setup_pose();
    skeleton.update_world_transform(crate::Physics::None);

    let draw_list = build_draw_list(&skeleton);
    assert_eq!(draw_list.vertices.len(), 4);
    assert_eq!(draw_list.indices, vec![0, 1, 2, 2, 3, 0]);
    assert_eq!(draw_list.draws.len(), 1);
    assert_eq!(draw_list.draws[0].blend, crate::BlendMode::Normal);
    assert!(!draw_list.draws[0].premultiplied_alpha);
}

#[test]
fn build_draw_list_with_atlas_maps_mesh_uvs_to_region_rect() {
    let data = SkeletonData::from_json_str(
        r#"
{
  "skeleton": { "spine": "4.3.00" },
  "bones": [ { "name": "root" } ],
  "slots": [ { "name": "slot0", "bone": "root", "attachment": "mesh0" } ],
  "skins": {
    "default": {
      "slot0": {
        "mesh0": {
          "type": "mesh",
          "path": "mesh0",
          "uvs": [0,0, 1,0, 1,1, 0,1],
          "vertices": [-1,-1, 1,-1, 1,1, -1,1],
          "triangles": [0,1,2, 2,3,0]
        }
      }
    }
  },
  "animations": {}
}
"#,
    )
    .unwrap();
    let mut skeleton = crate::Skeleton::new(data);
    skeleton.setup_pose();
    skeleton.update_world_transform(crate::Physics::None);

    let atlas = r#"
page.png
size: 64,64
mesh0
  rotate: false
  xy: 16, 32
  size: 16, 16
"#
    .parse::<Atlas>()
    .unwrap();

    let draw_list = build_draw_list_with_atlas(&skeleton, &atlas);
    assert_eq!(draw_list.draws[0].texture_path.as_ref(), "page.png");
    assert!(!draw_list.draws[0].premultiplied_alpha);
    let uv0 = draw_list.vertices[0].uv;
    let uv2 = draw_list.vertices[2].uv;
    assert_approx(uv0[0], 16.0 / 64.0);
    assert_approx(uv0[1], 32.0 / 64.0);
    assert_approx(uv2[0], 32.0 / 64.0);
    assert_approx(uv2[1], 48.0 / 64.0);
}

#[test]
fn build_draw_list_with_atlas_maps_region_uvs_for_rotated_region_90() {
    let data = SkeletonData::from_json_str(
        r#"
{
  "skeleton": { "spine": "4.3.00" },
  "bones": [ { "name": "root" } ],
  "slots": [ { "name": "slot0", "bone": "root", "attachment": "head" } ],
  "skins": {
    "default": {
      "slot0": {
        "head": { "type": "region", "path": "head", "width": 10, "height": 10 }
      }
    }
  },
  "animations": {}
}
"#,
    )
    .unwrap();
    let mut skeleton = crate::Skeleton::new(data);
    skeleton.setup_pose();
    skeleton.update_world_transform(crate::Physics::None);

    let atlas = r#"
page.png
size: 64,64
head
  rotate: true
  xy: 16, 32
  size: 10, 20
"#
    .parse::<Atlas>()
    .unwrap();

    let draw_list = build_draw_list_with_atlas(&skeleton, &atlas);
    assert_eq!(draw_list.vertices.len(), 4);

    // Vertex order: BR, BL, UL, UR.
    let u = 16.0 / 64.0;
    let v = 32.0 / 64.0;
    let u2 = (16.0 + 20.0) / 64.0;
    let v2 = (32.0 + 10.0) / 64.0;

    let uv_br = draw_list.vertices[0].uv;
    let uv_bl = draw_list.vertices[1].uv;
    let uv_ul = draw_list.vertices[2].uv;
    let uv_ur = draw_list.vertices[3].uv;

    assert_approx(uv_br[0], u2);
    assert_approx(uv_br[1], v);
    assert_approx(uv_bl[0], u2);
    assert_approx(uv_bl[1], v2);
    assert_approx(uv_ul[0], u);
    assert_approx(uv_ul[1], v2);
    assert_approx(uv_ur[0], u);
    assert_approx(uv_ur[1], v);
}

#[test]
fn build_draw_list_skips_attachments_on_inactive_bones() {
    let data = SkeletonData::from_json_str(
        r#"
{
  "skeleton": { "spine": "4.3.00" },
  "bones": [
    { "name": "root" },
    { "name": "weapon", "parent": "root", "skin": true }
  ],
  "slots": [
    { "name": "slot0", "bone": "weapon", "attachment": "a" }
  ],
  "skins": {
    "default": {
      "slot0": {
        "a": { "type": "region", "path": "a", "width": 10, "height": 10 }
      }
    }
  },
  "animations": {}
}
"#,
    )
    .unwrap();

    let mut skeleton = crate::Skeleton::new(data);
    skeleton.setup_pose();
    skeleton.update_world_transform(crate::Physics::None);

    // `weapon` is skinRequired and no skin is set, so the bone is inactive and spine-cpp skips
    // rendering attachments in this slot.
    assert_eq!(skeleton.bones.len(), 2);
    assert!(!skeleton.bones[1].active);

    let draw_list = build_draw_list(&skeleton);
    assert_eq!(draw_list.draws.len(), 0);
    assert_eq!(draw_list.vertices.len(), 0);
    assert_eq!(draw_list.indices.len(), 0);
}

#[test]
fn build_draw_list_weighted_mesh_uses_multiple_bones() {
    let data = SkeletonData::from_json_str(
        r#"
{
  "skeleton": { "spine": "4.3.00" },
  "bones": [
    { "name": "root" },
    { "name": "child", "parent": "root", "x": 10 }
  ],
  "slots": [ { "name": "slot0", "bone": "root", "attachment": "mesh0" } ],
  "skins": {
    "default": {
      "slot0": {
        "mesh0": {
          "type": "mesh",
          "path": "mesh0",
          "uvs": [0,0, 1,0, 1,1, 0,1],
          "vertices": [
            2, 0, -1,-1, 0.5, 1, -1,-1, 0.5,
            2, 0,  1,-1, 0.5, 1,  1,-1, 0.5,
            2, 0,  1, 1, 0.5, 1,  1, 1, 0.5,
            2, 0, -1, 1, 0.5, 1, -1, 1, 0.5
          ],
          "triangles": [0,1,2, 2,3,0]
        }
      }
    }
  },
  "animations": {}
}
"#,
    )
    .unwrap();
    let mut skeleton = crate::Skeleton::new(data);
    skeleton.setup_pose();
    skeleton.update_world_transform(crate::Physics::None);

    let draw_list = build_draw_list(&skeleton);
    assert_eq!(draw_list.vertices.len(), 4);
    let p0 = draw_list.vertices[0].position;
    let p2 = draw_list.vertices[2].position;
    assert_approx(p0[0], 4.0);
    assert_approx(p0[1], -1.0);
    assert_approx(p2[0], 6.0);
    assert_approx(p2[1], 1.0);
}

#[test]
fn build_draw_list_clipping_end_slot_ends_after_target_slot() {
    let data = SkeletonData::from_json_str(
        r#"
{
  "skeleton": { "spine": "4.3.00" },
  "bones": [ { "name": "root" } ],
  "slots": [
    { "name": "clip", "bone": "root", "attachment": "clipper" },
    { "name": "a", "bone": "root", "attachment": "a" },
    { "name": "b", "bone": "root", "attachment": "b" }
  ],
  "skins": {
    "default": {
      "clip": {
        "clipper": {
          "type": "clipping",
          "end": "a",
          "vertexCount": 3,
          "vertices": [ 0,0, 0.5,0, 0,0.5 ]
        }
      },
      "a": {
        "a": { "type": "region", "path": "a.png", "width": 2, "height": 2 }
      },
      "b": {
        "b": { "type": "region", "path": "b.png", "width": 2, "height": 2 }
      }
    }
  },
  "animations": {}
}
"#,
    )
    .unwrap();

    let mut skeleton = crate::Skeleton::new(data);
    skeleton.setup_pose();
    skeleton.update_world_transform(crate::Physics::None);

    let draw_list = build_draw_list(&skeleton);
    assert_eq!(draw_list.draws.len(), 2);

    // The clipping attachment ends after slot `a`, so slot `b` must not be clipped.
    let draw_b = draw_list.draws.last().unwrap();
    assert_eq!(draw_b.texture_path.as_ref(), "b.png");
    assert_eq!(draw_b.index_count, 6);

    // Slot `b` is a normal region quad (BR, BL, UL, UR) and should match the un-clipped setup pose.
    assert!(draw_list.vertices.len() >= 4);
    let v = &draw_list.vertices[draw_list.vertices.len() - 4..];
    assert_approx(v[0].position[0], 1.0);
    assert_approx(v[0].position[1], -1.0);
    assert_approx(v[1].position[0], -1.0);
    assert_approx(v[1].position[1], -1.0);
    assert_approx(v[2].position[0], -1.0);
    assert_approx(v[2].position[1], 1.0);
    assert_approx(v[3].position[0], 1.0);
    assert_approx(v[3].position[1], 1.0);
}

#[test]
fn build_draw_list_clipping_end_slot_ends_on_non_rendered_attachment_slot() {
    let data = SkeletonData::from_json_str(
        r#"
{
  "skeleton": { "spine": "4.3.00" },
  "bones": [ { "name": "root" } ],
  "slots": [
    { "name": "clip", "bone": "root", "attachment": "clipper" },
    { "name": "a", "bone": "root", "attachment": "a" },
    { "name": "b", "bone": "root", "attachment": "b" }
  ],
  "skins": {
    "default": {
      "clip": {
        "clipper": {
          "type": "clipping",
          "end": "a",
          "vertexCount": 3,
          "vertices": [ 0,0, 0.5,0, 0,0.5 ]
        }
      },
      "a": {
        "a": { "type": "boundingbox", "vertexCount": 4, "vertices": [ 0,0, 1,0, 1,1, 0,1 ] }
      },
      "b": {
        "b": { "type": "region", "path": "b.png", "width": 2, "height": 2 }
      }
    }
  },
  "animations": {}
}
"#,
    )
    .unwrap();

    let mut skeleton = crate::Skeleton::new(data);
    skeleton.setup_pose();
    skeleton.update_world_transform(crate::Physics::None);

    let draw_list = build_draw_list(&skeleton);
    assert_eq!(draw_list.draws.len(), 1);

    // Clipping ends after slot `a`, even though slot `a` is not renderable.
    let draw_b = draw_list.draws.last().unwrap();
    assert_eq!(draw_b.texture_path.as_ref(), "b.png");
    assert_eq!(draw_b.index_count, 6);

    assert!(draw_list.vertices.len() >= 4);
    let v = &draw_list.vertices[draw_list.vertices.len() - 4..];
    assert_approx(v[0].position[0], 1.0);
    assert_approx(v[0].position[1], -1.0);
    assert_approx(v[1].position[0], -1.0);
    assert_approx(v[1].position[1], -1.0);
    assert_approx(v[2].position[0], -1.0);
    assert_approx(v[2].position[1], 1.0);
    assert_approx(v[3].position[0], 1.0);
    assert_approx(v[3].position[1], 1.0);
}

#[test]
fn build_draw_list_clipping_slot_inactive_does_not_start_clipping() {
    let data = SkeletonData::from_json_str(
        r#"
{
  "skeleton": { "spine": "4.3.00" },
  "bones": [
    { "name": "root" },
    { "name": "clipBone", "parent": "root" },
    { "name": "drawBone", "parent": "root" }
  ],
  "slots": [
    { "name": "clip", "bone": "clipBone", "attachment": "clipper" },
    { "name": "b", "bone": "drawBone", "attachment": "b" }
  ],
  "skins": {
    "default": {
      "clip": {
        "clipper": {
          "type": "clipping",
          "end": "b",
          "vertexCount": 3,
          "vertices": [ 0,0, 0.5,0, 0,0.5 ]
        }
      },
      "b": {
        "b": { "type": "region", "path": "b.png", "width": 2, "height": 2 }
      }
    }
  },
  "animations": {}
}
"#,
    )
    .unwrap();

    let mut skeleton = crate::Skeleton::new(data);
    skeleton.setup_pose();
    skeleton.update_world_transform(crate::Physics::None);

    // Simulate skinRequired exclusion: clip slot's bone is inactive.
    let clip_bone_index = 1usize;
    skeleton.bones[clip_bone_index].active = false;

    let draw_list = build_draw_list(&skeleton);
    assert_eq!(draw_list.draws.len(), 1);
    let draw_b = draw_list.draws.last().unwrap();
    assert_eq!(draw_b.texture_path.as_ref(), "b.png");
    assert_eq!(draw_b.index_count, 6);

    // Slot `b` should not be clipped.
    assert!(draw_list.vertices.len() >= 4);
    let v = &draw_list.vertices[draw_list.vertices.len() - 4..];
    assert_approx(v[0].position[0], 1.0);
    assert_approx(v[0].position[1], -1.0);
    assert_approx(v[1].position[0], -1.0);
    assert_approx(v[1].position[1], -1.0);
    assert_approx(v[2].position[0], -1.0);
    assert_approx(v[2].position[1], 1.0);
    assert_approx(v[3].position[0], 1.0);
    assert_approx(v[3].position[1], 1.0);
}

#[test]
fn build_draw_list_clipping_end_slot_bone_inactive_still_ends_clipping() {
    let data = SkeletonData::from_json_str(
        r#"
{
  "skeleton": { "spine": "4.3.00" },
  "bones": [
    { "name": "root" },
    { "name": "skinRequired", "parent": "root", "skin": true }
  ],
  "slots": [
    { "name": "clip", "bone": "root", "attachment": "clipper" },
    { "name": "a", "bone": "skinRequired", "attachment": "a" },
    { "name": "b", "bone": "root", "attachment": "b" }
  ],
  "skins": {
    "default": {
      "clip": {
        "clipper": {
          "type": "clipping",
          "end": "a",
          "vertexCount": 3,
          "vertices": [ 0,0, 0.5,0, 0,0.5 ]
        }
      },
      "a": {
        "a": { "type": "region", "path": "a.png", "width": 2, "height": 2 }
      },
      "b": {
        "b": { "type": "region", "path": "b.png", "width": 2, "height": 2 }
      }
    }
  },
  "animations": {}
}
"#,
    )
    .unwrap();

    let mut skeleton = crate::Skeleton::new(data);
    skeleton.setup_pose();
    skeleton.update_world_transform(crate::Physics::None);

    // `skinRequired` is inactive (no skin set), but it is the clip end slot. Clipping must still
    // end there so subsequent slots are not clipped.
    assert_eq!(skeleton.bones.len(), 2);
    assert!(!skeleton.bones[1].active);

    let draw_list = build_draw_list(&skeleton);
    assert_eq!(draw_list.draws.len(), 1);

    let draw_b = draw_list.draws.last().unwrap();
    assert_eq!(draw_b.texture_path.as_ref(), "b.png");
    assert_eq!(draw_b.index_count, 6);

    assert_eq!(draw_list.vertices.len(), 4);
    let v = &draw_list.vertices;
    assert_approx(v[0].position[0], 1.0);
    assert_approx(v[0].position[1], -1.0);
    assert_approx(v[1].position[0], -1.0);
    assert_approx(v[1].position[1], -1.0);
    assert_approx(v[2].position[0], -1.0);
    assert_approx(v[2].position[1], 1.0);
    assert_approx(v[3].position[0], 1.0);
    assert_approx(v[3].position[1], 1.0);
}

#[test]
fn build_draw_list_splits_draws_by_blend_mode() {
    let data = SkeletonData::from_json_str(
        r#"
{
  "skeleton": { "spine": "4.3.00" },
  "bones": [ { "name": "root" } ],
  "slots": [
    { "name": "slot0", "bone": "root", "attachment": "a", "blend": "additive" },
    { "name": "slot1", "bone": "root", "attachment": "b", "blend": "multiply" }
  ],
  "skins": {
    "default": {
      "slot0": { "a": { "type": "region", "path": "page.png", "width": 2, "height": 2 } },
      "slot1": { "b": { "type": "region", "path": "page.png", "width": 2, "height": 2 } }
    }
  },
  "animations": {}
}
"#,
    )
    .unwrap();
    let mut skeleton = crate::Skeleton::new(data);
    skeleton.setup_pose();
    skeleton.update_world_transform(crate::Physics::None);

    let draw_list = build_draw_list(&skeleton);
    assert_eq!(draw_list.draws.len(), 2);
    assert_eq!(draw_list.draws[0].texture_path.as_ref(), "page.png");
    assert_eq!(draw_list.draws[0].blend, crate::BlendMode::Additive);
    assert_eq!(draw_list.draws[1].texture_path.as_ref(), "page.png");
    assert_eq!(draw_list.draws[1].blend, crate::BlendMode::Multiply);
}

#[test]
fn build_draw_list_with_atlas_marks_pma_and_premultiplies_vertex_color() {
    let data = SkeletonData::from_json_str(
        r#"
{
  "skeleton": { "spine": "4.3.00" },
  "bones": [ { "name": "root" } ],
  "slots": [
    { "name": "slot0", "bone": "root", "attachment": "head", "color": "ffffff80" }
  ],
  "skins": {
    "default": {
      "slot0": {
        "head": { "type": "region", "path": "head", "width": 2, "height": 2 }
      }
    }
  },
  "animations": {}
}
"#,
    )
    .unwrap();
    let mut skeleton = crate::Skeleton::new(data);
    skeleton.setup_pose();
    skeleton.update_world_transform(crate::Physics::None);

    let atlas = r#"
page.png
size: 64,64
pma: true
head
  rotate: false
  xy: 0, 0
  size: 16, 16
"#
    .parse::<Atlas>()
    .unwrap();

    let draw_list = build_draw_list_with_atlas(&skeleton, &atlas);
    assert_eq!(draw_list.draws.len(), 1);
    assert!(draw_list.draws[0].premultiplied_alpha);

    let c = draw_list.vertices[0].color;
    assert_approx(c[3], 128.0 / 255.0);
    assert_approx(c[0], c[3]);
    assert_approx(c[1], c[3]);
    assert_approx(c[2], c[3]);
}

#[test]
fn build_draw_list_multiplies_skeleton_slot_and_attachment_tints() {
    let data = SkeletonData::from_json_str(
        r#"
{
  "skeleton": { "spine": "4.3.00" },
  "bones": [ { "name": "root" } ],
  "slots": [
    { "name": "slot0", "bone": "root", "attachment": "head", "color": "80808080" }
  ],
  "skins": {
    "default": {
      "slot0": {
        "head": { "type": "region", "path": "head.png", "width": 2, "height": 2, "color": "ff000080" }
      }
    }
  },
  "animations": {}
}
"#
    )
    .unwrap();

    let mut skeleton = crate::Skeleton::new(data);
    skeleton.setup_pose();
    skeleton.color = [0.5, 1.0, 1.0, 0.5];
    skeleton.update_world_transform(crate::Physics::None);

    let draw_list = build_draw_list(&skeleton);
    assert_eq!(draw_list.vertices.len(), 4);

    let half = 128.0 / 255.0;
    let expected_r = 0.5 * half;
    let expected_a = 0.5 * half * half;

    for v in &draw_list.vertices {
        assert_approx(v.color[0], expected_r);
        assert_approx(v.color[1], 0.0);
        assert_approx(v.color[2], 0.0);
        assert_approx(v.color[3], expected_a);
    }
}

#[test]
fn build_draw_list_two_color_tint_sets_dark_color_alpha_by_pma_and_premultiplies_dark_rgb() {
    let json = r#"
{
  "skeleton": { "spine": "4.3.00" },
  "bones": [ { "name": "root" } ],
  "slots": [
    { "name": "slot0", "bone": "root", "attachment": "head", "color": "ffffffff", "dark": "ffffff" }
  ],
  "skins": {
    "default": {
      "slot0": {
        "head": { "type": "region", "path": "head", "width": 2, "height": 2 }
      }
    }
  },
  "animations": {}
}
"#;
    let data = SkeletonData::from_json_str(json).unwrap();

    let atlas_pma = r#"
page.png
size: 64,64
pma: true
head
  rotate: false
  xy: 0, 0
  size: 16, 16
"#
    .parse::<Atlas>()
    .unwrap();

    let atlas_non_pma = r#"
page.png
size: 64,64
pma: false
head
  rotate: false
  xy: 0, 0
  size: 16, 16
"#
    .parse::<Atlas>()
    .unwrap();

    // PMA: dark.rgb is premultiplied by final alpha, and dark.a=1.
    let mut skeleton = crate::Skeleton::new(data.clone());
    skeleton.setup_pose();
    skeleton.color = [1.0, 1.0, 1.0, 0.5];
    skeleton.update_world_transform(crate::Physics::None);
    let draw_list = build_draw_list_with_atlas(&skeleton, &atlas_pma);
    assert_eq!(draw_list.vertices.len(), 4);
    for v in &draw_list.vertices {
        assert_approx(v.dark_color[0], 0.5);
        assert_approx(v.dark_color[1], 0.5);
        assert_approx(v.dark_color[2], 0.5);
        assert_approx(v.dark_color[3], 1.0);
    }

    // non-PMA: dark.rgb is not premultiplied, and dark.a=0.
    let mut skeleton = crate::Skeleton::new(data);
    skeleton.setup_pose();
    skeleton.color = [1.0, 1.0, 1.0, 0.5];
    skeleton.update_world_transform(crate::Physics::None);
    let draw_list = build_draw_list_with_atlas(&skeleton, &atlas_non_pma);
    assert_eq!(draw_list.vertices.len(), 4);
    for v in &draw_list.vertices {
        assert_approx(v.dark_color[0], 1.0);
        assert_approx(v.dark_color[1], 1.0);
        assert_approx(v.dark_color[2], 1.0);
        assert_approx(v.dark_color[3], 0.0);
    }
}

#[test]
fn build_draw_list_with_atlas_applies_region_trim_offset_and_orig() {
    let data = SkeletonData::from_json_str(
        r#"
{
  "skeleton": { "spine": "4.3.00" },
  "bones": [ { "name": "root" } ],
  "slots": [ { "name": "slot0", "bone": "root", "attachment": "head" } ],
  "skins": {
    "default": {
      "slot0": {
        "head": { "type": "region", "path": "head", "width": 10, "height": 10 }
      }
    }
  },
  "animations": {}
}
"#,
    )
    .unwrap();
    let mut skeleton = crate::Skeleton::new(data);
    skeleton.setup_pose();
    skeleton.update_world_transform(crate::Physics::None);

    let atlas = r#"
page.png
size: 64,64
head
  rotate: false
  xy: 0, 0
  size: 10, 10
  orig: 20, 20
  offset: 5, 5
"#
    .parse::<Atlas>()
    .unwrap();

    let draw_list = build_draw_list_with_atlas(&skeleton, &atlas);
    assert_eq!(draw_list.vertices.len(), 4);

    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for v in &draw_list.vertices {
        min_x = min_x.min(v.position[0]);
        min_y = min_y.min(v.position[1]);
        max_x = max_x.max(v.position[0]);
        max_y = max_y.max(v.position[1]);
    }

    assert_approx(min_x, -2.5);
    assert_approx(min_y, -2.5);
    assert_approx(max_x, 2.5);
    assert_approx(max_y, 2.5);
}

#[test]
fn build_draw_list_with_atlas_applies_rotated_region_trim_using_packed_swap() {
    let data = SkeletonData::from_json_str(
        r#"
{
  "skeleton": { "spine": "4.3.00" },
  "bones": [ { "name": "root" } ],
  "slots": [ { "name": "slot0", "bone": "root", "attachment": "head" } ],
  "skins": {
    "default": {
      "slot0": {
        "head": { "type": "region", "path": "head", "width": 10, "height": 10 }
      }
    }
  },
  "animations": {}
}
"#,
    )
    .unwrap();
    let mut skeleton = crate::Skeleton::new(data);
    skeleton.setup_pose();
    skeleton.update_world_transform(crate::Physics::None);

    let atlas = r#"
page.png
size: 64,64
head
  rotate: true
  xy: 0, 0
  size: 5, 9
  orig: 20, 20
  offset: 0, 0
"#
    .parse::<Atlas>()
    .unwrap();

    let draw_list = build_draw_list_with_atlas(&skeleton, &atlas);
    assert_eq!(draw_list.vertices.len(), 4);

    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for v in &draw_list.vertices {
        min_x = min_x.min(v.position[0]);
        min_y = min_y.min(v.position[1]);
        max_x = max_x.max(v.position[0]);
        max_y = max_y.max(v.position[1]);
    }

    assert_approx(min_x, -5.0);
    assert_approx(min_y, -5.0);
    assert_approx(max_x, -2.5);
    assert_approx(max_y, -0.5);
}

#[test]
fn build_draw_list_with_atlas_maps_mesh_uvs_with_trim_and_rotate_90() {
    let data = SkeletonData::from_json_str(
        r#"
{
  "skeleton": { "spine": "4.3.00" },
  "bones": [ { "name": "root" } ],
  "slots": [ { "name": "slot0", "bone": "root", "attachment": "mesh0" } ],
  "skins": {
    "default": {
      "slot0": {
        "mesh0": {
          "type": "mesh",
          "path": "mesh0",
          "uvs": [0,0, 1,0, 1,1, 0,1],
          "vertices": [-1,-1, 1,-1, 1,1, -1,1],
          "triangles": [0,1,2, 2,3,0]
        }
      }
    }
  },
  "animations": {}
}
"#,
    )
    .unwrap();
    let mut skeleton = crate::Skeleton::new(data);
    skeleton.setup_pose();
    skeleton.update_world_transform(crate::Physics::None);

    let atlas = r#"
page.png
size: 100,100
mesh0
  rotate: 90
  bounds: 30, 20, 30, 40
  orig: 50, 60
  offset: 7, 11
"#
    .parse::<Atlas>()
    .unwrap();

    let draw_list = build_draw_list_with_atlas(&skeleton, &atlas);
    assert_eq!(draw_list.draws[0].texture_path.as_ref(), "page.png");

    // Expected values from upstream `MeshAttachment::computeUVs()` (spine-cpp) for degrees=90.
    let uv0 = draw_list.vertices[0].uv; // region_uv (0,0)
    let uv2 = draw_list.vertices[2].uv; // region_uv (1,1)
    assert_approx(uv0[0], 0.21);
    assert_approx(uv0[1], 0.57);
    assert_approx(uv2[0], 0.81);
    assert_approx(uv2[1], 0.07);
}

#[test]
fn build_draw_list_with_atlas_maps_mesh_uvs_with_trim_and_rotate_180() {
    let data = SkeletonData::from_json_str(
        r#"
{
  "skeleton": { "spine": "4.3.00" },
  "bones": [ { "name": "root" } ],
  "slots": [ { "name": "slot0", "bone": "root", "attachment": "mesh0" } ],
  "skins": {
    "default": {
      "slot0": {
        "mesh0": {
          "type": "mesh",
          "path": "mesh0",
          "uvs": [0,0, 1,0, 1,1, 0,1],
          "vertices": [-1,-1, 1,-1, 1,1, -1,1],
          "triangles": [0,1,2, 2,3,0]
        }
      }
    }
  },
  "animations": {}
}
"#,
    )
    .unwrap();
    let mut skeleton = crate::Skeleton::new(data);
    skeleton.setup_pose();
    skeleton.update_world_transform(crate::Physics::None);

    let atlas = r#"
page.png
size: 100,100
mesh0
  rotate: 180
  bounds: 30, 20, 30, 40
  orig: 50, 60
  offset: 7, 11
"#
    .parse::<Atlas>()
    .unwrap();

    let draw_list = build_draw_list_with_atlas(&skeleton, &atlas);
    assert_eq!(draw_list.draws[0].texture_path.as_ref(), "page.png");

    // Expected values from upstream `MeshAttachment::computeUVs()` (spine-cpp) for degrees=180.
    let uv0 = draw_list.vertices[0].uv; // region_uv (0,0)
    let uv2 = draw_list.vertices[2].uv; // region_uv (1,1)
    assert_approx(uv0[0], 0.67);
    assert_approx(uv0[1], 0.69);
    assert_approx(uv2[0], 0.17);
    assert_approx(uv2[1], 0.09);
}

#[test]
fn build_draw_list_with_atlas_maps_mesh_uvs_with_trim_and_rotate_270() {
    let data = SkeletonData::from_json_str(
        r#"
{
  "skeleton": { "spine": "4.3.00" },
  "bones": [ { "name": "root" } ],
  "slots": [ { "name": "slot0", "bone": "root", "attachment": "mesh0" } ],
  "skins": {
    "default": {
      "slot0": {
        "mesh0": {
          "type": "mesh",
          "path": "mesh0",
          "uvs": [0,0, 1,0, 1,1, 0,1],
          "vertices": [-1,-1, 1,-1, 1,1, -1,1],
          "triangles": [0,1,2, 2,3,0]
        }
      }
    }
  },
  "animations": {}
}
"#,
    )
    .unwrap();
    let mut skeleton = crate::Skeleton::new(data);
    skeleton.setup_pose();
    skeleton.update_world_transform(crate::Physics::None);

    let atlas = r#"
page.png
size: 100,100
mesh0
  rotate: 270
  bounds: 30, 20, 30, 40
  orig: 50, 60
  offset: 7, 11
"#
    .parse::<Atlas>()
    .unwrap();

    let draw_list = build_draw_list_with_atlas(&skeleton, &atlas);
    assert_eq!(draw_list.draws[0].texture_path.as_ref(), "page.png");

    // Expected values from upstream `MeshAttachment::computeUVs()` (spine-cpp) for degrees=270.
    let uv0 = draw_list.vertices[0].uv; // region_uv (0,0)
    let uv2 = draw_list.vertices[2].uv; // region_uv (1,1)
    assert_approx(uv0[0], 0.79);
    assert_approx(uv0[1], 0.13);
    assert_approx(uv2[0], 0.19);
    assert_approx(uv2[1], 0.63);
}

#[test]
fn build_draw_list_clipping_attachment_clips_region_geometry() {
    let data = SkeletonData::from_json_str(
        r#"
{
  "skeleton": { "spine": "4.3.00" },
  "bones": [ { "name": "root" } ],
  "slots": [
    { "name": "slot0", "bone": "root", "attachment": "clip" },
    { "name": "slot1", "bone": "root", "attachment": "region0" }
  ],
  "skins": {
    "default": {
      "slot0": {
        "clip": {
          "type": "clipping",
          "end": "slot1",
          "vertexCount": 4,
          "vertices": [-1,-1, 1,-1, 1,1, -1,1]
        }
      },
      "slot1": {
        "region0": { "type": "region", "path": "page.png", "width": 4, "height": 4 }
      }
    }
  },
  "animations": {}
}
"#,
    )
    .unwrap();
    let mut skeleton = crate::Skeleton::new(data);
    skeleton.setup_pose();
    skeleton.update_world_transform(crate::Physics::None);

    let draw_list = build_draw_list(&skeleton);
    assert_eq!(draw_list.draws.len(), 1);
    assert_eq!(draw_list.draws[0].texture_path.as_ref(), "page.png");
    assert_eq!(draw_list.draws[0].blend, crate::BlendMode::Normal);
    assert!(!draw_list.draws[0].premultiplied_alpha);
    assert_eq!(draw_list.draws[0].first_index, 0);
    assert_eq!(draw_list.draws[0].index_count, draw_list.indices.len());
    assert_eq!(draw_list.indices.len() % 3, 0);
    assert!(
        draw_list.vertices.len() > 4,
        "expected clipping to increase vertex count (got {})",
        draw_list.vertices.len()
    );

    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for v in &draw_list.vertices {
        assert!(v.position[0].is_finite());
        assert!(v.position[1].is_finite());
        min_x = min_x.min(v.position[0]);
        min_y = min_y.min(v.position[1]);
        max_x = max_x.max(v.position[0]);
        max_y = max_y.max(v.position[1]);
    }

    let eps = 1.0e-4;
    assert!(min_x >= -1.0 - eps, "min_x={min_x}");
    assert!(min_y >= -1.0 - eps, "min_y={min_y}");
    assert!(max_x <= 1.0 + eps, "max_x={max_x}");
    assert!(max_y <= 1.0 + eps, "max_y={max_y}");
}

#[test]
fn build_draw_list_inverse_clipping_attachment_keeps_outer_region_geometry() {
    let data = SkeletonData::from_json_str(
        r#"
{
  "skeleton": { "spine": "4.3.00" },
  "bones": [ { "name": "root" } ],
  "slots": [
    { "name": "slot0", "bone": "root", "attachment": "clip" },
    { "name": "slot1", "bone": "root", "attachment": "region0" }
  ],
  "skins": {
    "default": {
      "slot0": {
        "clip": {
          "type": "clipping",
          "inverse": true,
          "end": "slot1",
          "vertexCount": 4,
          "vertices": [-1,-1, 1,-1, 1,1, -1,1]
        }
      },
      "slot1": {
        "region0": { "type": "region", "path": "page.png", "width": 4, "height": 4 }
      }
    }
  },
  "animations": {}
}
"#,
    )
    .unwrap();
    let mut skeleton = crate::Skeleton::new(data);
    skeleton.setup_pose();
    skeleton.update_world_transform(crate::Physics::None);

    let draw_list = build_draw_list(&skeleton);
    assert_eq!(draw_list.draws.len(), 1);
    assert_eq!(draw_list.draws[0].texture_path.as_ref(), "page.png");
    assert!(draw_list.vertices.len() > 4);

    let eps = 1.0e-4;
    assert!(
        draw_list
            .vertices
            .iter()
            .any(|v| { v.position[0].abs() > 1.0 + eps || v.position[1].abs() > 1.0 + eps }),
        "expected inverse clipping to keep vertices outside the clip polygon: {:?}",
        draw_list.vertices
    );
}
