#[cfg(feature = "upstream-smoke")]
use crate::{MixFrom, Skeleton};
use crate::{PositionMode, SkeletonData};
#[cfg(feature = "upstream-smoke")]
use std::path::PathBuf;
#[cfg(feature = "upstream-smoke")]
use std::sync::Arc;

#[cfg(feature = "upstream-smoke")]
fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .canonicalize()
        .expect("repo root")
}

#[cfg(feature = "upstream-smoke")]
fn upstream_examples_root() -> PathBuf {
    if let Ok(dir) = std::env::var("SPINE2D_UPSTREAM_EXAMPLES_DIR") {
        let p = PathBuf::from(dir);
        if p.is_dir() {
            return p;
        }
    }

    let root = repo_root();
    let candidates = [
        root.join("repo-ref/spine-runtimes/examples"),
        root.join(".cache/spine-runtimes/examples"),
        root.join("assets/spine-runtimes/examples"),
        root.join("third_party/spine-runtimes/examples"),
    ];
    for p in candidates {
        if p.is_dir() {
            return p;
        }
    }

    panic!(
        "Upstream Spine examples not found. Run `python3 ./scripts/fetch_spine_runtimes_examples.py --mode export --scope tests` \
or set SPINE2D_UPSTREAM_EXAMPLES_DIR to <spine-runtimes>/examples."
    );
}

#[cfg(feature = "upstream-smoke")]
fn load_example_bytes(rel: &str) -> Vec<u8> {
    let path = upstream_examples_root().join(rel);
    std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

#[test]
fn binary_path_constraint_position_mode_uses_latest_flag_bits() {
    assert_eq!(
        crate::binary::decode_path_constraint_position_mode_for_test(0b0000_0010),
        PositionMode::Percent
    );
    assert_eq!(
        crate::binary::decode_path_constraint_position_mode_for_test(0b0000_0100),
        PositionMode::Fixed
    );
}

#[test]
fn binary_weighted_vertices_reads_latest_packed_bone_length() {
    fn varint(value: i32) -> Vec<u8> {
        let mut value = value as u32;
        let mut out = Vec::new();
        loop {
            let mut b = (value & 0x7f) as u8;
            value >>= 7;
            if value != 0 {
                b |= 0x80;
            }
            out.push(b);
            if value == 0 {
                break;
            }
        }
        out
    }

    fn f32_be(value: f32) -> [u8; 4] {
        value.to_be_bytes()
    }

    let mut bytes = Vec::new();
    bytes.extend(varint(2)); // vertexCount
    bytes.extend(varint(5)); // bones array length: [2, 0, 1, 1, 2]
    bytes.extend(varint(2)); // vertex 0 has two bones
    bytes.extend(varint(0));
    bytes.extend(f32_be(1.0));
    bytes.extend(f32_be(2.0));
    bytes.extend(f32_be(0.25));
    bytes.extend(varint(1));
    bytes.extend(f32_be(3.0));
    bytes.extend(f32_be(4.0));
    bytes.extend(f32_be(0.75));
    bytes.extend(varint(1)); // vertex 1 has one bone
    bytes.extend(varint(2));
    bytes.extend(f32_be(5.0));
    bytes.extend(f32_be(6.0));
    bytes.extend(f32_be(1.0));

    let (vertices, world_vertices_length, cursor) =
        crate::binary::read_vertices_for_test(&bytes, true, 2.0).expect("read vertices");

    assert_eq!(world_vertices_length, 4);
    assert_eq!(cursor, bytes.len());
    let crate::MeshVertices::Weighted(weights) = vertices else {
        panic!("expected weighted vertices");
    };
    assert_eq!(weights.len(), 2);
    assert_eq!(weights[0].len(), 2);
    assert_eq!(weights[0][0].bone, 0);
    assert_approx(weights[0][0].x, 2.0, 1.0e-6, "v0 w0 x");
    assert_approx(weights[0][0].y, 4.0, 1.0e-6, "v0 w0 y");
    assert_approx(weights[0][0].weight, 0.25, 1.0e-6, "v0 w0 weight");
    assert_eq!(weights[1][0].bone, 2);
    assert_approx(weights[1][0].x, 10.0, 1.0e-6, "v1 w0 x");
    assert_approx(weights[1][0].y, 12.0, 1.0e-6, "v1 w0 y");
    assert_approx(weights[1][0].weight, 1.0, 1.0e-6, "v1 w0 weight");
}

#[test]
fn binary_nonessential_bone_slot_and_animation_fields_are_preserved() {
    fn varint(value: i32) -> Vec<u8> {
        let mut value = value as u32;
        let mut out = Vec::new();
        loop {
            let mut b = (value & 0x7f) as u8;
            value >>= 7;
            if value != 0 {
                b |= 0x80;
            }
            out.push(b);
            if value == 0 {
                break;
            }
        }
        out
    }

    fn f32_be(value: f32) -> [u8; 4] {
        value.to_be_bytes()
    }

    fn push_string(out: &mut Vec<u8>, s: Option<&str>) {
        match s {
            None => out.push(0),
            Some("") => out.push(1),
            Some(s) => {
                out.push((s.len() + 1) as u8);
                out.extend_from_slice(s.as_bytes());
            }
        }
    }

    let mut bytes = Vec::new();
    bytes.extend_from_slice(&42_i64.to_be_bytes()); // hash
    push_string(&mut bytes, Some("4.3.00"));
    bytes.extend(f32_be(1.0)); // x
    bytes.extend(f32_be(2.0)); // y
    bytes.extend(f32_be(3.0)); // width
    bytes.extend(f32_be(4.0)); // height
    bytes.extend(f32_be(50.0)); // referenceScale
    bytes.push(1); // nonessential = true
    bytes.extend(f32_be(24.0)); // fps
    push_string(&mut bytes, Some("images/")); // imagesPath
    push_string(&mut bytes, Some("audio/")); // audioPath
    bytes.extend(varint(0)); // strings
    bytes.extend(varint(1)); // bones
    push_string(&mut bytes, Some("root"));
    bytes.extend(f32_be(0.0)); // rotation
    bytes.extend(f32_be(0.0)); // x
    bytes.extend(f32_be(0.0)); // y
    bytes.extend(f32_be(1.0)); // scaleX
    bytes.extend(f32_be(1.0)); // scaleY
    bytes.extend(f32_be(0.0)); // shearX
    bytes.extend(f32_be(0.0)); // shearY
    bytes.push(0); // inherit normal
    bytes.extend(f32_be(0.0)); // length
    bytes.push(0); // skinRequired
    bytes.extend_from_slice(&[0x11, 0x22, 0x33, 0x44]); // color
    push_string(&mut bytes, Some("root-icon"));
    bytes.extend(f32_be(2.5)); // iconSize
    bytes.extend(f32_be(45.0)); // iconRotation
    bytes.push(0); // visible=false

    bytes.extend(varint(1)); // slots
    push_string(&mut bytes, Some("slot0"));
    bytes.extend(varint(0)); // bone
    bytes.extend_from_slice(&[0xff, 0xff, 0xff, 0xff]); // slot color
    bytes.extend_from_slice(&[0xff, 0xff, 0xff, 0xff]); // slot dark
    push_string(&mut bytes, None); // attachment
    bytes.extend(varint(0)); // blend normal
    bytes.push(0); // nonessential visible=false? false => 0

    bytes.extend(varint(0)); // constraints
    bytes.extend(varint(0)); // default skins
    bytes.extend(varint(0)); // named skins
    bytes.extend(varint(0)); // events
    bytes.extend(varint(1)); // animations
    push_string(&mut bytes, Some("anim"));
    bytes.extend(varint(0)); // timeline count hint
    bytes.extend(varint(0)); // slot timelines
    bytes.extend(varint(0)); // bone timelines
    bytes.extend(varint(0)); // ik timelines
    bytes.extend(varint(0)); // transform timelines
    bytes.extend(varint(0)); // path timelines
    bytes.extend(varint(0)); // physics timelines
    bytes.extend(varint(0)); // slider timelines
    bytes.extend(varint(0)); // attachment timelines
    bytes.extend(varint(0)); // draw order timeline
    bytes.extend(varint(0)); // draw order folder timelines
    bytes.extend(varint(0)); // event timeline
    bytes.extend_from_slice(&[0xaa, 0xbb, 0xcc, 0xdd]); // animation color

    let data = SkeletonData::from_skel_bytes(&bytes).expect("parse skel");
    assert_eq!(data.name, "");
    assert_eq!(data.spine_version.as_deref(), Some("4.3.00"));
    assert_eq!(data.hash, "42");
    assert_eq!(data.x, 1.0);
    assert_eq!(data.y, 2.0);
    assert_eq!(data.width, 3.0);
    assert_eq!(data.height, 4.0);
    assert_eq!(data.reference_scale, 50.0);
    assert_eq!(data.fps, 24.0);
    assert_eq!(data.images_path, "images/");
    assert_eq!(data.audio_path, "audio/");

    let bone = &data.bones[0];
    assert_eq!(
        bone.color(),
        [
            0x11 as f32 / 255.0,
            0x22 as f32 / 255.0,
            0x33 as f32 / 255.0,
            0x44 as f32 / 255.0
        ]
    );
    assert_eq!(bone.icon(), "root-icon");
    assert_eq!(bone.icon_size(), 2.5);
    assert_eq!(bone.icon_rotation(), 45.0);
    assert!(!bone.visible());
    assert!(!data.slots[0].visible());

    let animation = data.find_animation("anim").unwrap();
    assert_eq!(
        animation.color,
        [
            0xaa as f32 / 255.0,
            0xbb as f32 / 255.0,
            0xcc as f32 / 255.0,
            0xdd as f32 / 255.0
        ]
    );
}

#[test]
fn binary_nonessential_attachment_colors_are_preserved() {
    fn varint(value: i32) -> Vec<u8> {
        let mut value = value as u32;
        let mut out = Vec::new();
        loop {
            let mut b = (value & 0x7f) as u8;
            value >>= 7;
            if value != 0 {
                b |= 0x80;
            }
            out.push(b);
            if value == 0 {
                break;
            }
        }
        out
    }

    fn f32_be(value: f32) -> [u8; 4] {
        value.to_be_bytes()
    }

    fn push_string(out: &mut Vec<u8>, s: Option<&str>) {
        match s {
            None => out.push(0),
            Some("") => out.push(1),
            Some(s) => {
                out.push((s.len() + 1) as u8);
                out.extend_from_slice(s.as_bytes());
            }
        }
    }

    let mut bytes = Vec::new();
    bytes.extend_from_slice(&42_i64.to_be_bytes()); // hash
    push_string(&mut bytes, Some("4.3.00"));
    bytes.extend(f32_be(1.0)); // x
    bytes.extend(f32_be(2.0)); // y
    bytes.extend(f32_be(3.0)); // width
    bytes.extend(f32_be(4.0)); // height
    bytes.extend(f32_be(50.0)); // referenceScale
    bytes.push(1); // nonessential = true
    bytes.extend(f32_be(24.0)); // fps
    push_string(&mut bytes, Some("images/")); // imagesPath
    push_string(&mut bytes, Some("audio/")); // audioPath
    bytes.extend(varint(4)); // strings
    push_string(&mut bytes, Some("bbox"));
    push_string(&mut bytes, Some("path"));
    push_string(&mut bytes, Some("point"));
    push_string(&mut bytes, Some("clip"));

    bytes.extend(varint(1)); // bones
    push_string(&mut bytes, Some("root"));
    bytes.extend(f32_be(0.0)); // rotation
    bytes.extend(f32_be(0.0)); // x
    bytes.extend(f32_be(0.0)); // y
    bytes.extend(f32_be(1.0)); // scaleX
    bytes.extend(f32_be(1.0)); // scaleY
    bytes.extend(f32_be(0.0)); // shearX
    bytes.extend(f32_be(0.0)); // shearY
    bytes.push(0); // inherit normal
    bytes.extend(f32_be(0.0)); // length
    bytes.push(0); // skinRequired
    bytes.extend_from_slice(&[0x11, 0x22, 0x33, 0x44]); // bone color
    push_string(&mut bytes, Some("root-icon"));
    bytes.extend(f32_be(2.5)); // iconSize
    bytes.extend(f32_be(45.0)); // iconRotation
    bytes.push(0); // visible=false

    bytes.extend(varint(1)); // slots
    push_string(&mut bytes, Some("slot0"));
    bytes.extend(varint(0)); // bone
    bytes.extend_from_slice(&[0xff, 0xff, 0xff, 0xff]); // slot color
    bytes.extend_from_slice(&[0xff, 0xff, 0xff, 0xff]); // slot dark
    push_string(&mut bytes, None); // attachment
    bytes.extend(varint(0)); // blend normal
    bytes.push(0); // visible=false

    bytes.extend(varint(0)); // constraints
    bytes.extend(varint(1)); // default skin slot entries
    bytes.extend(varint(0)); // slot index
    bytes.extend(varint(4)); // attachment count

    bytes.extend(varint(1)); // bbox key ref
    bytes.push(1); // boundingbox
    bytes.extend(varint(0)); // vertex count
    bytes.extend_from_slice(&[0x10, 0x20, 0x30, 0x40]);

    bytes.extend(varint(2)); // path key ref
    bytes.push(4); // path
    bytes.extend(varint(0)); // vertex count
    bytes.extend_from_slice(&[0x11, 0x21, 0x31, 0x41]);

    bytes.extend(varint(3)); // point key ref
    bytes.push(5); // point
    bytes.extend(f32_be(12.5)); // rotation
    bytes.extend(f32_be(1.5)); // x
    bytes.extend(f32_be(2.5)); // y
    bytes.extend_from_slice(&[0x12, 0x22, 0x32, 0x42]);

    bytes.extend(varint(4)); // clip key ref
    bytes.push(6); // clipping
    bytes.extend(varint(0)); // end slot index
    bytes.extend(varint(0)); // vertex count
    bytes.extend_from_slice(&[0x13, 0x23, 0x33, 0x43]);

    bytes.extend(varint(0)); // named skins
    bytes.extend(varint(0)); // events
    bytes.extend(varint(0)); // animations

    let data = SkeletonData::from_skel_bytes(&bytes).expect("parse skel");
    let skin = data.find_skin("default").expect("default skin");

    match skin.attachment(0, "bbox").unwrap() {
        crate::AttachmentData::BoundingBox(bb) => assert_eq!(
            bb.color,
            [
                0x10 as f32 / 255.0,
                0x20 as f32 / 255.0,
                0x30 as f32 / 255.0,
                0x40 as f32 / 255.0
            ]
        ),
        other => panic!("expected bounding box, got {other:?}"),
    }
    match skin.attachment(0, "path").unwrap() {
        crate::AttachmentData::Path(path) => assert_eq!(
            path.color,
            [
                0x11 as f32 / 255.0,
                0x21 as f32 / 255.0,
                0x31 as f32 / 255.0,
                0x41 as f32 / 255.0
            ]
        ),
        other => panic!("expected path, got {other:?}"),
    }
    match skin.attachment(0, "point").unwrap() {
        crate::AttachmentData::Point(point) => assert_eq!(
            point.color,
            [
                0x12 as f32 / 255.0,
                0x22 as f32 / 255.0,
                0x32 as f32 / 255.0,
                0x42 as f32 / 255.0
            ]
        ),
        other => panic!("expected point, got {other:?}"),
    }
    match skin.attachment(0, "clip").unwrap() {
        crate::AttachmentData::Clipping(clip) => assert_eq!(
            clip.color,
            [
                0x13 as f32 / 255.0,
                0x23 as f32 / 255.0,
                0x33 as f32 / 255.0,
                0x43 as f32 / 255.0
            ]
        ),
        other => panic!("expected clipping, got {other:?}"),
    }
}

#[test]
#[cfg(all(feature = "json", feature = "upstream-smoke"))]
fn binary_animation_preserves_parse_order_in_timeline_order() {
    let skel = load_example_bytes("tank/export/tank-pro.skel");
    let json = load_example_string("tank/export/tank-pro.json");

    let data_skel = SkeletonData::from_skel_bytes(&skel).expect("parse skel");
    let data_json = SkeletonData::from_json_str(&json).expect("parse json");

    let animation_skel = data_skel.find_animation("shoot").expect("shoot animation");
    let animation_json = data_json.find_animation("shoot").expect("shoot animation");

    let skel_kinds: Vec<_> = animation_skel
        .timelines()
        .iter()
        .map(std::mem::discriminant)
        .collect();
    let json_kinds: Vec<_> = animation_json
        .timelines()
        .iter()
        .map(std::mem::discriminant)
        .collect();
    assert_eq!(
        skel_kinds, json_kinds,
        "binary and json should preserve the same parse order"
    );
}

#[cfg(all(feature = "json", feature = "upstream-smoke"))]
fn load_example_string(rel: &str) -> String {
    let path = upstream_examples_root().join(rel);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

#[cfg(feature = "upstream-smoke")]
fn pose_at(data: Arc<SkeletonData>, animation_name: &str, time: f32) -> Skeleton {
    let anim = data
        .find_animation(animation_name)
        .expect("animation exists");
    let mut skeleton = Skeleton::new(data.clone());
    skeleton.setup_pose();
    anim.apply(
        &mut skeleton,
        0.0,
        time,
        true,
        None,
        1.0,
        MixFrom::Current,
        false,
        false,
        false,
    );
    skeleton.update_world_transform(crate::Physics::None);
    skeleton
}

#[cfg(all(feature = "json", feature = "binary", feature = "upstream-smoke"))]
fn slot_index(data: &SkeletonData, name: &str) -> usize {
    data.slots
        .iter()
        .position(|s| s.name == name)
        .unwrap_or_else(|| panic!("missing slot {name:?}"))
}

fn assert_approx(a: f32, b: f32, eps: f32, ctx: &str) {
    if !a.is_finite() || !b.is_finite() || (a - b).abs() > eps {
        panic!("{ctx}: expected {b}, got {a} (diff {})", (a - b).abs());
    }
}

#[cfg(all(feature = "json", feature = "upstream-smoke"))]
fn bone_name(s: &Skeleton, data_index: usize) -> &str {
    s.data
        .bones
        .get(data_index)
        .map(|d| d.name.as_str())
        .unwrap_or("?")
}

#[cfg(all(feature = "json", feature = "upstream-smoke"))]
fn assert_pose_close(a: &Skeleton, b: &Skeleton, eps: f32, ctx: &str) {
    assert_eq!(a.bones.len(), b.bones.len(), "bones length");
    assert_eq!(a.slots.len(), b.slots.len(), "slots length");
    assert_eq!(a.draw_order(), b.draw_order(), "draw order");

    for (i, (ba, bb)) in a.bones.iter().zip(&b.bones).enumerate() {
        let name_a = bone_name(a, ba.data_index);
        let name_b = bone_name(b, bb.data_index);
        assert_eq!(ba.data_index, bb.data_index, "{ctx}: bone[{i}] data_index");
        assert_eq!(name_a, name_b, "{ctx}: bone[{i}] name");
        assert_eq!(ba.active, bb.active, "{ctx}: bone[{i}]({name_a}).active");
        assert_eq!(
            ba.inherit(),
            bb.inherit(),
            "{ctx}: bone[{i}]({name_a}).inherit"
        );
        assert_eq!(
            ba.parent, bb.parent,
            "{ctx}: bone[{i}]({name_a}).parent_index"
        );

        assert_approx(
            ba.x(),
            bb.x(),
            eps,
            &format!("{ctx}: bone[{i}]({name_a}).x"),
        );
        assert_approx(
            ba.y(),
            bb.y(),
            eps,
            &format!("{ctx}: bone[{i}]({name_a}).y"),
        );
        assert_approx(
            ba.rotation(),
            bb.rotation(),
            eps,
            &format!("{ctx}: bone[{i}]({name_a}).rotation"),
        );
        assert_approx(
            ba.scale_x(),
            bb.scale_x(),
            eps,
            &format!("{ctx}: bone[{i}]({name_a}).scale_x"),
        );
        assert_approx(
            ba.scale_y(),
            bb.scale_y(),
            eps,
            &format!("{ctx}: bone[{i}]({name_a}).scale_y"),
        );
        assert_approx(
            ba.shear_x(),
            bb.shear_x(),
            eps,
            &format!("{ctx}: bone[{i}]({name_a}).shear_x"),
        );
        assert_approx(
            ba.shear_y(),
            bb.shear_y(),
            eps,
            &format!("{ctx}: bone[{i}]({name_a}).shear_y"),
        );
        assert_approx(ba.a, bb.a, eps, &format!("{ctx}: bone[{i}]({name_a}).a"));
        assert_approx(ba.b, bb.b, eps, &format!("{ctx}: bone[{i}]({name_a}).b"));
        assert_approx(ba.c, bb.c, eps, &format!("{ctx}: bone[{i}]({name_a}).c"));
        assert_approx(ba.d, bb.d, eps, &format!("{ctx}: bone[{i}]({name_a}).d"));
        assert_approx(
            ba.world_x,
            bb.world_x,
            eps,
            &format!("{ctx}: bone[{i}]({name_a}).world_x"),
        );
        assert_approx(
            ba.world_y,
            bb.world_y,
            eps,
            &format!("{ctx}: bone[{i}]({name_a}).world_y"),
        );
    }

    for (i, (sa, sb)) in a.slots.iter().zip(&b.slots).enumerate() {
        assert_eq!(
            sa.attachment_name(),
            sb.attachment_name(),
            "slot[{i}].attachment"
        );
        assert_eq!(
            sa.sequence_index(),
            sb.sequence_index(),
            "slot[{i}].sequence_index"
        );
        assert_eq!(sa.deform().len(), sb.deform().len(), "slot[{i}].deform.len");
        for (j, (&da, &db)) in sa.deform().iter().zip(sb.deform()).enumerate() {
            assert_approx(da, db, eps, &format!("slot[{i}].deform[{j}]"));
        }
        for k in 0..4 {
            assert_approx(
                sa.color()[k],
                sb.color()[k],
                eps,
                &format!("slot[{i}].color[{k}]"),
            );
        }
        assert_eq!(
            sa.has_dark_color(),
            sb.has_dark_color(),
            "slot[{i}].has_dark"
        );
        for k in 0..3 {
            assert_approx(
                sa.dark_color()[k],
                sb.dark_color()[k],
                eps,
                &format!("slot[{i}].dark_color[{k}]"),
            );
        }
    }

    assert_eq!(
        a.ik_constraints.len(),
        b.ik_constraints.len(),
        "ik constraints length"
    );
    for (i, (ca, cb)) in a.ik_constraints.iter().zip(&b.ik_constraints).enumerate() {
        assert_approx(ca.mix(), cb.mix(), eps, &format!("ik[{i}].mix"));
        assert_approx(
            ca.softness(),
            cb.softness(),
            eps,
            &format!("ik[{i}].softness"),
        );
        // `.skel` and `.json` exports may differ in `bend_direction` for single-bone IK
        // constraints (it is ignored by the solver). Only enforce it for two-bone IK.
        if ca.bones.len() == 2 || cb.bones.len() == 2 {
            assert_eq!(
                ca.bend_direction(),
                cb.bend_direction(),
                "ik[{i}].bend_direction"
            );
        }
    }

    assert_eq!(
        a.transform_constraints.len(),
        b.transform_constraints.len(),
        "transform constraints length"
    );
    for (i, (ca, cb)) in a
        .transform_constraints
        .iter()
        .zip(&b.transform_constraints)
        .enumerate()
    {
        assert_approx(
            ca.mix_rotate(),
            cb.mix_rotate(),
            eps,
            &format!("transform[{i}].mix_rotate"),
        );
        assert_approx(
            ca.mix_x(),
            cb.mix_x(),
            eps,
            &format!("transform[{i}].mix_x"),
        );
        assert_approx(
            ca.mix_y(),
            cb.mix_y(),
            eps,
            &format!("transform[{i}].mix_y"),
        );
        assert_approx(
            ca.mix_scale_x(),
            cb.mix_scale_x(),
            eps,
            &format!("transform[{i}].mix_scale_x"),
        );
        assert_approx(
            ca.mix_scale_y(),
            cb.mix_scale_y(),
            eps,
            &format!("transform[{i}].mix_scale_y"),
        );
        assert_approx(
            ca.mix_shear_y(),
            cb.mix_shear_y(),
            eps,
            &format!("transform[{i}].mix_shear_y"),
        );
    }

    assert_eq!(
        a.path_constraints.len(),
        b.path_constraints.len(),
        "path constraints length"
    );
    for (i, (ca, cb)) in a
        .path_constraints
        .iter()
        .zip(&b.path_constraints)
        .enumerate()
    {
        assert_approx(
            ca.position(),
            cb.position(),
            eps,
            &format!("path[{i}].position"),
        );
        assert_approx(
            ca.spacing(),
            cb.spacing(),
            eps,
            &format!("path[{i}].spacing"),
        );
        assert_approx(
            ca.mix_rotate(),
            cb.mix_rotate(),
            eps,
            &format!("path[{i}].mix_rotate"),
        );
        assert_approx(ca.mix_x(), cb.mix_x(), eps, &format!("path[{i}].mix_x"));
        assert_approx(ca.mix_y(), cb.mix_y(), eps, &format!("path[{i}].mix_y"));
    }
}

#[test]
#[cfg(feature = "upstream-smoke")]
fn skel_smoke_loads_spineboy_pro() {
    let bytes = load_example_bytes("spineboy/export/spineboy-pro.skel");
    let data = SkeletonData::from_skel_bytes(&bytes).expect("parse skel");
    assert!(
        data.find_animation("run").is_some(),
        "missing 'run' animation"
    );
    let _ = pose_at(data, "run", 0.2);
}

#[test]
#[cfg(feature = "upstream-smoke")]
fn skel_spineboy_constraints_match_spine_cpp_lite_reference() {
    // Expected values are dumped from the official C++ runtime (oracle) loading
    // `spineboy-pro.skel` (see `scripts/run_spine_cpp_lite_dump_constraints.zsh`).
    let bytes = load_example_bytes("spineboy/export/spineboy-pro.skel");
    let data = SkeletonData::from_skel_bytes(&bytes).expect("parse skel");

    let ik = |name: &str| {
        data.ik_constraints
            .iter()
            .find(|c| c.name == name)
            .unwrap_or_else(|| panic!("missing ik constraint {name:?}"))
    };
    let tr = |name: &str| {
        data.transform_constraints
            .iter()
            .find(|c| c.name == name)
            .unwrap_or_else(|| panic!("missing transform constraint {name:?}"))
    };

    assert_approx(ik("aim-ik").mix, 0.0, 1.0e-6, "aim-ik mix");
    assert_eq!(ik("aim-ik").bend_direction, -1, "aim-ik bend");

    assert_approx(ik("aim-torso-ik").mix, 1.0, 1.0e-6, "aim-torso-ik mix");
    assert_eq!(ik("aim-torso-ik").bend_direction, -1, "aim-torso-ik bend");

    assert_approx(ik("front-leg-ik").mix, 1.0, 1.0e-6, "front-leg-ik mix");
    assert_eq!(ik("front-leg-ik").bend_direction, -1, "front-leg-ik bend");

    assert_approx(ik("rear-leg-ik").mix, 1.0, 1.0e-6, "rear-leg-ik mix");
    assert_eq!(ik("rear-leg-ik").bend_direction, -1, "rear-leg-ik bend");
    assert_approx(ik("rear-foot-ik").mix, 1.0, 1.0e-6, "rear-foot-ik mix");
    assert_eq!(ik("rear-foot-ik").bend_direction, -1, "rear-foot-ik bend");

    assert_approx(
        tr("aim-front-arm-transform").mix_rotate,
        0.0,
        1.0e-6,
        "aim-front-arm-transform mix_rotate",
    );
    assert_approx(
        tr("aim-front-arm-transform").mix_x,
        0.0,
        1.0e-6,
        "aim-front-arm-transform mix_x",
    );
    assert_approx(
        tr("aim-front-arm-transform").mix_y,
        0.0,
        1.0e-6,
        "aim-front-arm-transform mix_y",
    );

    assert_approx(
        tr("shoulder").mix_rotate,
        0.0,
        1.0e-6,
        "shoulder mix_rotate",
    );
    assert_approx(tr("shoulder").mix_x, -1.0, 1.0e-6, "shoulder mix_x");
    assert_approx(tr("shoulder").mix_y, -1.0, 1.0e-6, "shoulder mix_y");
}

#[test]
#[cfg(all(feature = "json", feature = "binary", feature = "upstream-smoke"))]
fn skel_spineboy_ik_constraints_match_json_parse() {
    let skel = load_example_bytes("spineboy/export/spineboy-pro.skel");
    let json = load_example_string("spineboy/export/spineboy-pro.json");

    let data_skel = SkeletonData::from_skel_bytes(&skel).expect("parse skel");
    let data_json = SkeletonData::from_json_str(&json).expect("parse json");

    assert_eq!(
        data_skel.ik_constraints.len(),
        data_json.ik_constraints.len(),
        "ik constraints length",
    );

    for (i, (a, b)) in data_skel
        .ik_constraints
        .iter()
        .zip(&data_json.ik_constraints)
        .enumerate()
    {
        assert_eq!(a.name, b.name, "ik[{i}].name");
        assert_eq!(a.order, b.order, "ik[{i}].order");
        assert_eq!(a.skin_required, b.skin_required, "ik[{i}].skin_required");
        assert_eq!(a.bones, b.bones, "ik[{i}].bones");
        assert_eq!(a.target, b.target, "ik[{i}].target");
        assert_eq!(a.compress, b.compress, "ik[{i}].compress");
        assert_eq!(a.stretch, b.stretch, "ik[{i}].stretch");
        assert_eq!(a.scale_y_mode, b.scale_y_mode, "ik[{i}].scale_y_mode");
        if a.bones.len() > 1 {
            assert_eq!(a.bend_direction, b.bend_direction, "ik[{i}].bend_direction");
        }
        assert_approx(a.mix, b.mix, 1.0e-6, &format!("ik[{i}].mix"));
        assert_approx(a.softness, b.softness, 1.0e-6, &format!("ik[{i}].softness"));
    }
}

#[test]
#[cfg(all(feature = "json", feature = "binary", feature = "upstream-smoke"))]
fn skel_tank_treads_path_attachment_matches_json() {
    let skel = load_example_bytes("tank/export/tank-pro.skel");
    let json = load_example_string("tank/export/tank-pro.json");

    let data_skel = SkeletonData::from_skel_bytes(&skel).expect("parse skel");
    let data_json = SkeletonData::from_json_str(&json).expect("parse json");

    let slot_name = "treads-path";
    let slot_skel = slot_index(&data_skel, slot_name);
    let slot_json = slot_index(&data_json, slot_name);
    assert_eq!(slot_skel, slot_json, "slot index");

    let skin_skel = data_skel.find_skin("default").expect("default skin (skel)");
    let skin_json = data_json.find_skin("default").expect("default skin (json)");

    let att_skel = skin_skel
        .attachment(slot_skel, slot_name)
        .unwrap_or_else(|| panic!("missing {slot_name:?} attachment in skel default skin"));
    let att_json = skin_json
        .attachment(slot_json, slot_name)
        .unwrap_or_else(|| panic!("missing {slot_name:?} attachment in json default skin"));

    let (p_skel, p_json) = match (att_skel, att_json) {
        (crate::AttachmentData::Path(a), crate::AttachmentData::Path(b)) => (a, b),
        _ => panic!("treads-path attachment must be Path"),
    };

    assert_eq!(p_skel.closed, p_json.closed, "closed");
    assert_eq!(
        p_skel.constant_speed, p_json.constant_speed,
        "constant_speed"
    );
    assert_eq!(p_skel.lengths.len(), p_json.lengths.len(), "lengths.len");
    for (i, (&a, &b)) in p_skel.lengths.iter().zip(&p_json.lengths).enumerate() {
        assert_approx(a, b, 1.0e-3, &format!("lengths[{i}]"));
    }
}

#[test]
#[cfg(all(feature = "json", feature = "binary", feature = "upstream-smoke"))]
fn skel_tank_treads_path_constraint_matches_json() {
    let skel = load_example_bytes("tank/export/tank-pro.skel");
    let json = load_example_string("tank/export/tank-pro.json");

    let data_skel = SkeletonData::from_skel_bytes(&skel).expect("parse skel");
    let data_json = SkeletonData::from_json_str(&json).expect("parse json");

    let path_skel = data_skel
        .path_constraints
        .iter()
        .find(|c| c.name == "treads-path")
        .expect("treads-path constraint (skel)");
    let path_json = data_json
        .path_constraints
        .iter()
        .find(|c| c.name == "treads-path")
        .expect("treads-path constraint (json)");

    assert_eq!(path_skel.position_mode, path_json.position_mode);
    assert_eq!(path_skel.spacing_mode, path_json.spacing_mode);
    assert_eq!(path_skel.rotate_mode, path_json.rotate_mode);
    assert_eq!(
        path_skel.position_mode,
        crate::PositionMode::Percent,
        "binary path flags must decode percent position mode"
    );
    assert_approx(path_skel.position, path_json.position, 1.0e-6, "position");
    assert_approx(path_skel.spacing, path_json.spacing, 1.0e-6, "spacing");
    assert_approx(
        path_skel.mix_rotate,
        path_json.mix_rotate,
        1.0e-6,
        "mix_rotate",
    );
    assert_approx(path_skel.mix_x, path_json.mix_x, 1.0e-6, "mix_x");
    assert_approx(path_skel.mix_y, path_json.mix_y, 1.0e-6, "mix_y");
}

#[test]
#[cfg(all(feature = "json", feature = "upstream-smoke"))]
fn skel_matches_json_pose_spineboy_run() {
    let skel = load_example_bytes("spineboy/export/spineboy-pro.skel");
    let json = load_example_string("spineboy/export/spineboy-pro.json");

    let data_skel = SkeletonData::from_skel_bytes(&skel).expect("parse skel");
    let data_json = SkeletonData::from_json_str(&json).expect("parse json");

    for &t in &[0.0, 0.1, 0.2, 0.4, 0.6] {
        let a = pose_at(data_skel.clone(), "run", t);
        let b = pose_at(data_json.clone(), "run", t);
        // `.skel` stores binary `f32`s while JSON stores decimals; small export/parse drift is
        // expected and can accumulate through constraints.
        assert_pose_close(&a, &b, 2.5e-1, &format!("spineboy.run t={t}"));
    }
}

#[test]
#[cfg(all(feature = "json", feature = "upstream-smoke"))]
fn skel_matches_json_pose_tank_shoot() {
    let skel = load_example_bytes("tank/export/tank-pro.skel");
    let json = load_example_string("tank/export/tank-pro.json");

    let data_skel = SkeletonData::from_skel_bytes(&skel).expect("parse skel");
    let data_json = SkeletonData::from_json_str(&json).expect("parse json");

    for &t in &[0.1, 0.3, 0.5] {
        let a = pose_at(data_skel.clone(), "shoot", t);
        let b = pose_at(data_json.clone(), "shoot", t);
        assert_pose_close(&a, &b, 2.5e-1, &format!("tank.shoot t={t}"));
    }
}

#[test]
#[cfg(feature = "json")]
fn skel_encoder_round_trips_rich_synthetic_json_and_options() {
    let json = r##"{
      "skeleton": {
        "hash": "lWe/fmfjp2E",
        "spine": "4.3.00",
        "x": -12.5,
        "y": -4.0,
        "width": 120.0,
        "height": 200.0,
        "referenceScale": 100.0,
        "fps": 60,
        "images": "./images/",
        "audio": "./audio/"
      },
      "bones": [
        { "name": "root", "color": "ff2233ff", "icon": "star", "iconSize": 1.5, "iconRotation": 15, "visible": false },
        { "name": "hip", "parent": "root", "x": 10, "y": 20, "rotation": 5, "length": 40, "inherit": "noScale" },
        { "name": "arm", "parent": "hip", "x": 30, "y": 0, "length": 35, "skin": true },
        { "name": "target", "parent": "root", "x": 50, "y": 40 }
      ],
      "slots": [
        { "name": "bg", "bone": "root", "attachment": "quad", "color": "8899aaff", "dark": "112233", "blend": "additive", "visible": false },
        { "name": "body", "bone": "hip", "attachment": "mesh_main", "blend": "multiply" },
        { "name": "linked_slot", "bone": "hip", "attachment": "mesh_link", "blend": "screen" },
        { "name": "path_slot", "bone": "root", "attachment": "track" },
        { "name": "clip_slot", "bone": "root", "attachment": "mask" },
        { "name": "meta_slot", "bone": "root", "attachment": "box" }
      ],
      "constraints": [
        {
          "name": "ik_arm",
          "type": "ik",
          "bones": ["hip", "arm"],
          "target": "target",
          "mix": 0.75,
          "softness": 4.5,
          "compress": true,
          "stretch": true,
          "bendPositive": false,
          "scaleY": "volume",
          "skin": true
        },
        {
          "name": "tf_arm",
          "type": "transform",
          "bones": ["arm"],
          "source": "target",
          "localSource": true,
          "localTarget": true,
          "additive": true,
          "clamp": true,
          "x": 2.0,
          "y": -3.0,
          "rotation": 10.0,
          "properties": {
            "x": { "offset": 1.0, "to": { "y": { "offset": 2.0, "max": 50.0, "scale": 0.5 } } }
          },
          "mixY": 0.6
        },
        {
          "name": "path_c",
          "type": "path",
          "bones": ["hip"],
          "slot": "path_slot",
          "positionMode": "fixed",
          "spacingMode": "fixed",
          "rotateMode": "chainScale",
          "rotation": 12.0,
          "position": 5.0,
          "spacing": 8.0,
          "mixRotate": 0.8,
          "mixX": 0.9,
          "mixY": 0.4
        },
        {
          "name": "phys_c",
          "type": "physics",
          "bone": "hip",
          "x": 0.5,
          "y": 0.25,
          "rotate": 0.75,
          "scaleX": 0.4,
          "scaleY": "uniform",
          "shearX": 0.1,
          "limit": 2500.0,
          "fps": 120,
          "inertia": 0.6,
          "strength": 90.0,
          "damping": 0.7,
          "mass": 2.0,
          "wind": 1.5,
          "gravity": -9.8,
          "mix": 0.85,
          "windGlobal": true
        },
        {
          "name": "slider_c",
          "type": "slider",
          "animation": "pose",
          "loop": true,
          "additive": true,
          "mix": 0.5,
          "bone": "target",
          "property": "x",
          "from": 1.0,
          "to": 0.2,
          "max": 2.0,
          "scale": 0.01,
          "local": true
        }
      ],
      "skins": [
        {
          "name": "default",
          "attachments": {
            "bg": {
              "quad": {
                "name": "quad_custom",
                "path": "art/quad_",
                "sequence": { "count": 4, "start": 1, "digits": 2, "setup": 1 },
                "color": "ff8844cc",
                "x": 3, "y": 4, "rotation": 15, "scaleX": 1.2, "scaleY": 0.8, "width": 32, "height": 16
              }
            },
            "body": {
              "mesh_main": {
                "type": "mesh",
                "uvs": [0, 0, 1, 0, 1, 1, 0, 1],
                "triangles": [0, 1, 2, 2, 3, 0],
                "vertices": [-10, -10, 10, -10, 10, 10, -10, 10],
                "hull": 4,
                "edges": [0, 2, 2, 4, 4, 6, 6, 0],
                "width": 20,
                "height": 20
              }
            },
            "linked_slot": {
              "mesh_link": {
                "type": "linkedmesh",
                "source": "mesh_main",
                "slot": "body",
                "timelines": true,
                "width": 20,
                "height": 20
              }
            },
            "path_slot": {
              "track": {
                "type": "path",
                "closed": true,
                "constantSpeed": false,
                "vertexCount": 6,
                "vertices": [0, 0, 10, 0, 20, 0, 30, 0, 40, 0, 50, 0],
                "lengths": [15.0, 45.0]
              }
            },
            "clip_slot": {
              "mask": {
                "type": "clipping",
                "end": "meta_slot",
                "convex": true,
                "inverse": true,
                "vertexCount": 3,
                "vertices": [0, 0, 10, 0, 5, 10]
              }
            },
            "meta_slot": {
              "box": {
                "type": "boundingbox",
                "vertexCount": 3,
                "vertices": [0, 0, 5, 0, 0, 5]
              },
              "pt": {
                "type": "point",
                "x": 2, "y": 3, "rotation": 45
              }
            }
          }
        },
        {
          "name": "alt",
          "color": "11aa22ff",
          "bones": ["arm"],
          "ik": ["ik_arm"],
          "attachments": {
            "body": {
              "mesh_main": {
                "type": "linkedmesh",
                "source": "mesh_main",
                "skin": "default",
                "timelines": false
              }
            }
          }
        }
      ],
      "events": {
        "step": { "int": 7, "float": 0.5, "string": "default_str", "audio": "step.wav", "volume": 0.8, "balance": -0.25 }
      },
      "animations": {
        "pose": {
          "slots": {
            "bg": {
              "attachment": [{ "time": 0, "name": "quad" }, { "time": 0.5, "name": null }],
              "rgba": [{ "time": 0, "color": "ffffffff", "curve": [0.1, 0.9, 0.2, 0.8, 0.1, 0.9, 0.2, 0.8, 0.1, 0.9, 0.2, 0.8, 0.1, 0.9, 0.2, 0.8] }, { "time": 1, "color": "00ff0080" }],
              "rgba2": [{ "time": 0, "light": "ffffffff", "dark": "000000" }, { "time": 1, "light": "808080ff", "dark": "204060" }]
            },
            "body": {
              "rgb": [{ "time": 0, "color": "ffffff", "curve": "stepped" }, { "time": 1, "color": "112233" }],
              "alpha": [{ "time": 0, "value": 1.0 }, { "time": 1, "value": 0.25 }]
            },
            "linked_slot": {
              "rgb2": [{ "time": 0, "light": "ffffff", "dark": "000000" }, { "time": 1, "light": "445566", "dark": "112233" }]
            }
          },
          "bones": {
            "hip": {
              "rotate": [{ "time": 0, "value": 0, "curve": [0.25, 10, 0.75, 20] }, { "time": 1, "value": 30 }],
              "translate": [{ "time": 0, "x": 0, "y": 0 }, { "time": 1, "x": 12, "y": -6 }],
              "translatex": [{ "time": 0, "value": 0 }, { "time": 1, "value": 4 }],
              "translatey": [{ "time": 0, "value": 0 }, { "time": 1, "value": 5 }],
              "scale": [{ "time": 0, "x": 1, "y": 1 }, { "time": 1, "x": 1.5, "y": 0.5 }],
              "scalex": [{ "time": 0, "value": 1 }, { "time": 1, "value": 2 }],
              "scaley": [{ "time": 0, "value": 1 }, { "time": 1, "value": 0.75 }],
              "shear": [{ "time": 0, "x": 0, "y": 0 }, { "time": 1, "x": 5, "y": -5 }],
              "shearx": [{ "time": 0, "value": 0 }, { "time": 1, "value": 2 }],
              "sheary": [{ "time": 0, "value": 0 }, { "time": 1, "value": -2 }],
              "inherit": [{ "time": 0, "inherit": "normal" }, { "time": 0.5, "inherit": "onlyTranslation" }]
            }
          },
          "ik": {
            "ik_arm": [
              { "time": 0, "mix": 0.5, "softness": 2.0, "bendPositive": false, "compress": true, "stretch": false, "curve": [0.2, 0.6, 0.8, 0.9, 0.2, 2.5, 0.8, 3.5] },
              { "time": 1, "mix": 1.0, "softness": 4.0, "bendPositive": true, "compress": false, "stretch": true }
            ]
          },
          "transform": {
            "tf_arm": [
              { "time": 0, "mixRotate": 0, "mixX": 0.2, "mixY": 0.3, "mixScaleX": 0.4, "mixScaleY": 0.5, "mixShearY": 0.6 },
              { "time": 1, "mixRotate": 1, "mixX": 1, "mixY": 1, "mixScaleX": 1, "mixScaleY": 1, "mixShearY": 1 }
            ]
          },
          "path": {
            "path_c": {
              "position": [{ "time": 0, "value": 0 }, { "time": 1, "value": 10 }],
              "spacing": [{ "time": 0, "value": 5 }, { "time": 1, "value": 15 }],
              "mix": [{ "time": 0, "mixRotate": 0.5, "mixX": 0.5, "mixY": 0.5 }, { "time": 1, "mixRotate": 1, "mixX": 1, "mixY": 1 }]
            }
          },
          "physics": {
            "phys_c": {
              "inertia": [{ "time": 0, "value": 0.5 }, { "time": 1, "value": 1.0 }],
              "strength": [{ "time": 0, "value": 80 }, { "time": 1, "value": 120 }],
              "damping": [{ "time": 0, "value": 0.5 }, { "time": 1, "value": 0.9 }],
              "mass": [{ "time": 0, "value": 1.0 }, { "time": 1, "value": 3.0 }],
              "wind": [{ "time": 0, "value": 0.0 }, { "time": 1, "value": 4.0 }],
              "gravity": [{ "time": 0, "value": 0.0 }, { "time": 1, "value": -5.0 }],
              "mix": [{ "time": 0, "value": 0.0 }, { "time": 1, "value": 1.0 }],
              "reset": [{ "time": 0.25 }]
            },
            "": {
              "wind": [{ "time": 0, "value": 2.0 }, { "time": 1, "value": -2.0 }],
              "reset": [{ "time": 0.75 }]
            }
          },
          "slider": {
            "slider_c": {
              "time": [{ "time": 0, "value": 0.1 }, { "time": 1, "value": 0.9 }],
              "mix": [{ "time": 0, "value": 0.2 }, { "time": 1, "value": 0.8 }]
            }
          },
          "attachments": {
            "default": {
              "bg": {
                "quad": {
                  "sequence": [
                    { "time": 0, "mode": "loop", "index": 0, "delay": 0.05 },
                    { "time": 0.5, "mode": "pingpongReverse", "index": 2, "delay": 0.1 }
                  ]
                }
              },
              "body": {
                "mesh_main": {
                  "deform": [
                    { "time": 0, "offset": 2, "vertices": [1.5, -2.5] },
                    { "time": 1 }
                  ]
                }
              }
            }
          },
          "drawOrder": [
            { "time": 0, "offsets": [{ "slot": "bg", "offset": 4 }, { "slot": "meta_slot", "offset": -3 }] },
            { "time": 0.5 }
          ],
          "drawOrderFolder": {
            "f0": {
              "slots": ["body", "linked_slot", "path_slot"],
              "keys": [
                { "time": 0.25, "offsets": [{ "slot": "body", "offset": 2 }] },
                { "time": 0.75 }
              ]
            }
          },
          "events": [
            { "time": 0.2, "name": "step" },
            { "time": 0.4, "name": "step", "int": -99, "float": 3.5, "string": "", "volume": 0.25, "balance": 0.5 }
          ]
        }
      }
    }"##;

    let from_json = SkeletonData::from_json_str(json).expect("parse json");

    // 1. Default encode (preserves nonessential = true from JSON) + exact hash round-trip.
    let full_bytes = from_json.to_skel_bytes().expect("encode full skel");
    let from_full = SkeletonData::from_skel_bytes(&full_bytes).expect("decode full skel");
    assert_eq!(from_full.hash(), "-7680960089827334303");
    assert_eq!(from_full.version(), Some("4.3.00"));
    assert_eq!(from_full.fps(), 60.0);
    assert_eq!(from_full.images_path(), "./images/");
    assert_eq!(from_full.audio_path(), "./audio/");
    assert!(
        from_full
            .find_animation("pose")
            .expect("pose anim")
            .timelines()
            .iter()
            .any(|tl| matches!(tl, crate::Timeline::DrawOrderFolder(_))),
        "DrawOrderFolder timeline must survive JSON -> .skel -> decode round-trip"
    );
    assert_eq!(from_full.bones()[0].icon(), "star");
    assert!(!from_full.bones()[0].visible());
    assert!(!from_full.slots()[0].visible());
    assert_eq!(from_full.skins().len(), 2);
    assert_eq!(from_full.events().len(), 1);

    // Linked mesh provenance survived JSON -> .skel -> SkeletonData -> .skel:
    // default.linked_slot.mesh_link inherits timelines from default.body.mesh_main, while
    // alt.body.mesh_main does NOT inherit timelines.
    let main_mesh = match from_full.skins()[0].attachment(1, "mesh_main").unwrap() {
        crate::AttachmentData::Mesh(m) => m,
        other => panic!("expected mesh, got {other:?}"),
    };
    let link_inherit = match from_full.skins()[0].attachment(2, "mesh_link").unwrap() {
        crate::AttachmentData::Mesh(m) => m,
        other => panic!("expected mesh, got {other:?}"),
    };
    let link_independent = match from_full.skins()[1].attachment(1, "mesh_main").unwrap() {
        crate::AttachmentData::Mesh(m) => m,
        other => panic!("expected mesh, got {other:?}"),
    };
    assert_eq!(link_inherit.timeline_attachment_id, main_mesh.attachment_id);
    assert_ne!(
        link_independent.timeline_attachment_id,
        main_mesh.attachment_id
    );
    assert!(main_mesh.timeline_slots.contains(&2));
    assert_eq!(main_mesh.edges(), &[0, 2, 2, 4, 4, 6, 6, 0]);

    // Event override to empty string `""` must survive round-trip instead of reverting to setup `"default_str"`.
    let anim = from_full.find_animation("pose").unwrap();
    let event_tl = anim
        .timelines()
        .iter()
        .find_map(|tl| match tl {
            crate::Timeline::Event(t) => Some(t),
            _ => None,
        })
        .expect("event timeline");
    assert_eq!(event_tl.events()[0].string(), "default_str");
    assert_eq!(event_tl.events()[1].string(), "");
    assert_eq!(event_tl.events()[1].int_value(), -99);

    // 2. Compact runtime encode (`nonessential = false`) must be strictly smaller and produce identical poses.
    let compact_bytes = from_json
        .to_skel_bytes_with_options(crate::SkelEncodeOptions::compact())
        .expect("encode compact skel");
    assert!(
        compact_bytes.len() < full_bytes.len(),
        "compact ({}) should be smaller than full ({})",
        compact_bytes.len(),
        full_bytes.len()
    );
    let from_compact = SkeletonData::from_skel_bytes(&compact_bytes).expect("decode compact skel");

    // 3. Re-encoding a binary-decoded skeleton must be idempotent (byte-for-byte identical!).
    let reencoded_full = from_full.to_skel_bytes().expect("re-encode full skel");
    assert_eq!(full_bytes, reencoded_full);
    let reencoded_compact = from_compact
        .to_skel_bytes()
        .expect("re-encode compact skel");
    assert_eq!(compact_bytes, reencoded_compact);

    // 4. Scaled load + inverse-scale encode + scaled reload recovers identical world coordinates.
    let scaled_json = SkeletonData::from_json_str_with_scale(json, 0.5).expect("scaled json");
    let unscaled_bytes = scaled_json
        .to_skel_bytes_with_options(crate::SkelEncodeOptions::compact().with_scale(0.5))
        .expect("unscaled skel");
    let reloaded_scaled =
        SkeletonData::from_skel_bytes_with_scale(&unscaled_bytes, 0.5).expect("reloaded scaled");
    for (a, b) in scaled_json.bones().iter().zip(reloaded_scaled.bones()) {
        assert_approx(a.x(), b.x(), 1e-5, "scaled bone x");
        assert_approx(a.y(), b.y(), 1e-5, "scaled bone y");
        assert_approx(a.length(), b.length(), 1e-5, "scaled bone length");
    }

    // 5. Runtime pose parity across JSON -> full .skel -> compact .skel.
    for &t in &[0.0, 0.25, 0.5, 0.75, 1.0] {
        let mut s_json = crate::Skeleton::new(from_json.clone());
        let mut s_full = crate::Skeleton::new(from_full.clone());
        let mut s_compact = crate::Skeleton::new(from_compact.clone());
        for s in [&mut s_json, &mut s_full, &mut s_compact] {
            s.set_skin("alt").unwrap();
            s.setup_pose();
        }
        let anim_json = from_json.find_animation("pose").unwrap();
        let anim_full = from_full.find_animation("pose").unwrap();
        let anim_compact = from_compact.find_animation("pose").unwrap();
        for (s, a) in [
            (&mut s_json, anim_json),
            (&mut s_full, anim_full),
            (&mut s_compact, anim_compact),
        ] {
            a.apply(
                s,
                t,
                t,
                false,
                None,
                1.0,
                crate::MixFrom::Current,
                false,
                false,
                false,
            );
            s.update(0.016);
            s.update_world_transform(crate::Physics::Update);
        }
        for i in 0..s_json.bones().len() {
            assert_approx(
                s_json.bones()[i].world_x(),
                s_full.bones()[i].world_x(),
                1e-4,
                "full world_x",
            );
            assert_approx(
                s_json.bones()[i].world_y(),
                s_full.bones()[i].world_y(),
                1e-4,
                "full world_y",
            );
            assert_approx(
                s_json.bones()[i].world_x(),
                s_compact.bones()[i].world_x(),
                1e-4,
                "compact world_x",
            );
            assert_approx(
                s_json.bones()[i].world_y(),
                s_compact.bones()[i].world_y(),
                1e-4,
                "compact world_y",
            );
        }
        assert_eq!(s_json.draw_order(), s_full.draw_order());
        assert_eq!(s_json.draw_order(), s_compact.draw_order());
    }
}

#[test]
fn skel_encoder_rejects_wire_constraint_violations() {
    // 1. Multiple root bones.
    let mut multi_root = SkeletonData::default();
    multi_root.bones.push(crate::BoneData {
        index: 0,
        name: "r0".into(),
        ..Default::default()
    });
    multi_root.bones.push(crate::BoneData {
        index: 1,
        name: "r1".into(),
        parent: None,
        ..Default::default()
    });
    multi_root.rebuild_indices();
    assert!(matches!(
        multi_root.to_skel_bytes(),
        Err(crate::Error::BinaryEncode { message }) if message.contains("single root bone")
    ));

    // 2. Invalid encode scale.
    let empty = SkeletonData::default();
    assert!(matches!(
        empty.to_skel_bytes_with_options(crate::SkelEncodeOptions::default().with_scale(0.0)),
        Err(crate::Error::InvalidValue { .. })
    ));

    // 3. Physics fps > 255.
    let mut bad_fps = SkeletonData::default();
    bad_fps.bones.push(crate::BoneData {
        index: 0,
        name: "root".into(),
        ..Default::default()
    });
    bad_fps
        .physics_constraints
        .push(crate::PhysicsConstraintData {
            name: "p".into(),
            order: 0,
            skin_required: false,
            bone: 0,
            x: 0.0,
            y: 0.0,
            rotate: 0.0,
            scale_x: 0.0,
            scale_y_mode: crate::ScaleYMode::None,
            shear_x: 0.0,
            limit: 5000.0,
            step: 1.0 / 300.0,
            inertia: 0.5,
            strength: 100.0,
            damping: 0.85,
            mass_inverse: 1.0,
            wind: 0.0,
            gravity: 0.0,
            mix: 1.0,
            inertia_global: false,
            strength_global: false,
            damping_global: false,
            mass_global: false,
            wind_global: false,
            gravity_global: false,
            mix_global: false,
        });
    bad_fps.rebuild_indices();
    assert!(matches!(
        bad_fps.to_skel_bytes(),
        Err(crate::Error::BinaryEncode { message }) if message.contains("1..=255")
    ));

    // 4. Slider missing animation.
    let mut bad_slider = SkeletonData::default();
    bad_slider.bones.push(crate::BoneData {
        index: 0,
        name: "root".into(),
        ..Default::default()
    });
    bad_slider
        .slider_constraints
        .push(crate::SliderConstraintData {
            name: "sl".into(),
            order: 0,
            skin_required: false,
            setup_time: 0.0,
            setup_mix: 1.0,
            additive: false,
            looped: false,
            bone: None,
            property: None,
            property_offset: 0.0,
            offset: 0.0,
            max: 0.0,
            scale: 0.0,
            local: false,
            animation: None,
            animation_name: None,
        });
    bad_slider.rebuild_indices();
    assert!(matches!(
        bad_slider.to_skel_bytes(),
        Err(crate::Error::BinaryEncode { message }) if message.contains("valid animation")
    ));
}

#[test]
#[cfg(all(feature = "json", feature = "upstream-smoke"))]
fn skel_encoder_round_trips_all_official_spine_43_examples_with_pose_and_render_parity() {
    let cases = [
        (
            "spineboy/export/spineboy-pro.json",
            "spineboy/export/spineboy-pma.atlas",
            "run",
        ),
        (
            "tank/export/tank-pro.json",
            "tank/export/tank-pma.atlas",
            "drive",
        ),
        (
            "snowglobe/export/snowglobe-pro.json",
            "snowglobe/export/snowglobe-pma.atlas",
            "shake",
        ),
        (
            "owl/export/owl-pro.json",
            "owl/export/owl-pma.atlas",
            "blink",
        ),
        (
            "hero/export/hero-pro.json",
            "hero/export/hero-pma.atlas",
            "run",
        ),
        (
            "vine/export/vine-pro.json",
            "vine/export/vine-pma.atlas",
            "grow",
        ),
        (
            "coin/export/coin-pro.json",
            "coin/export/coin-pma.atlas",
            "animation",
        ),
        (
            "mix-and-match/export/mix-and-match-pro.json",
            "mix-and-match/export/mix-and-match-pma.atlas",
            "walk",
        ),
        (
            "dragon/export/dragon-ess.json",
            "dragon/export/dragon-pma.atlas",
            "flying",
        ),
        (
            "celestial-circus/export/celestial-circus-pro.json",
            "celestial-circus/export/celestial-circus-pma.atlas",
            "swing",
        ),
        (
            "cloud-pot/export/cloud-pot.json",
            "cloud-pot/export/cloud-pot-pma.atlas",
            "playing-in-the-rain",
        ),
        (
            "diamond/export/diamond-pro.json",
            "diamond/export/diamond-pma.atlas",
            "animation",
        ),
        (
            "raptor/export/raptor-pro.json",
            "raptor/export/raptor-pma.atlas",
            "walk",
        ),
        (
            "goblins/export/goblins-pro.json",
            "goblins/export/goblins-pma.atlas",
            "walk",
        ),
        (
            "alien/export/alien-pro.json",
            "alien/export/alien-pma.atlas",
            "run",
        ),
        (
            "stretchyman/export/stretchyman-pro.json",
            "stretchyman/export/stretchyman-pma.atlas",
            "sneak",
        ),
    ];

    for (json_rel, atlas_rel, anim_name) in cases {
        let json = load_example_string(json_rel);
        let atlas_str = load_example_string(atlas_rel);
        let atlas = crate::Atlas::parse(&atlas_str).expect("parse atlas");

        let from_json =
            SkeletonData::from_json_str(&json).unwrap_or_else(|e| panic!("parse {json_rel}: {e}"));
        let encoded = from_json
            .to_skel_bytes_with_options(crate::SkelEncodeOptions::compact())
            .unwrap_or_else(|e| panic!("encode {json_rel}: {e}"));
        let from_encoded = SkeletonData::from_skel_bytes(&encoded)
            .unwrap_or_else(|e| panic!("decode encoded {json_rel}: {e}"));

        // Re-encoding the binary-decoded asset must be byte-for-byte idempotent.
        let reencoded = from_encoded
            .to_skel_bytes()
            .unwrap_or_else(|e| panic!("re-encode {json_rel}: {e}"));
        assert_eq!(
            encoded, reencoded,
            "{json_rel}: compact re-encode not idempotent"
        );

        for &t in &[0.0, 0.25, 0.5] {
            let mut s_a = Skeleton::new(from_json.clone());
            let mut s_b = Skeleton::new(from_encoded.clone());
            if from_json.find_skin("full-skins/girl").is_some() {
                s_a.set_skin("full-skins/girl").unwrap();
                s_b.set_skin("full-skins/girl").unwrap();
            }
            s_a.setup_pose();
            s_b.setup_pose();

            let a_anim = from_json
                .find_animation(anim_name)
                .unwrap_or_else(|| &from_json.animations()[0]);
            let b_anim = from_encoded.find_animation(a_anim.name()).unwrap();
            a_anim.apply(
                &mut s_a,
                t,
                t,
                true,
                None,
                1.0,
                MixFrom::Current,
                false,
                false,
                false,
            );
            b_anim.apply(
                &mut s_b,
                t,
                t,
                true,
                None,
                1.0,
                MixFrom::Current,
                false,
                false,
                false,
            );
            s_a.update(0.016);
            s_b.update(0.016);
            s_a.update_world_transform(crate::Physics::Update);
            s_b.update_world_transform(crate::Physics::Update);

            assert_pose_close(&s_a, &s_b, 1e-3, &format!("{json_rel} {anim_name} t={t}"));

            let mut r = crate::SkeletonRenderer::new();
            let mut dl_a = crate::DrawList::new();
            let mut dl_b = crate::DrawList::new();
            r.render(&s_a, Some(&atlas), &mut dl_a);
            r.render(&s_b, Some(&atlas), &mut dl_b);
            assert_eq!(dl_a.draws.len(), dl_b.draws.len(), "{json_rel} draw count");
            assert_eq!(dl_a.indices, dl_b.indices, "{json_rel} indices");
            assert_eq!(
                dl_a.vertices.len(),
                dl_b.vertices.len(),
                "{json_rel} vertices len"
            );
            for (vi, (va, vb)) in dl_a.vertices.iter().zip(&dl_b.vertices).enumerate() {
                assert_approx(
                    va.position[0],
                    vb.position[0],
                    2e-3,
                    &format!("{json_rel} v[{vi}].x"),
                );
                assert_approx(
                    va.position[1],
                    vb.position[1],
                    2e-3,
                    &format!("{json_rel} v[{vi}].y"),
                );
                assert_approx(va.uv[0], vb.uv[0], 1e-5, &format!("{json_rel} v[{vi}].u"));
                assert_approx(va.uv[1], vb.uv[1], 1e-5, &format!("{json_rel} v[{vi}].v"));
            }
        }
    }
}

#[test]
#[cfg(feature = "json")]
fn skel_encoder_hardens_physics_hull_default_skin_hash_and_chained_linked_meshes() {
    // 1. Physics ScaleYMode::Volume tiny positive scale_x underflow and Uniform -0.99999999.
    let tiny_vol = r#"{
        "skeleton": { "spine": "4.3.00" },
        "bones": [{ "name": "root" }],
        "constraints": [{
            "type": "physics", "name": "ph", "bone": "root",
            "scaleX": 1e-7, "scaleY": "volume"
        }]
    }"#;
    let data = SkeletonData::from_json_str(tiny_vol).unwrap();
    assert!(matches!(
        data.to_skel_bytes(),
        Err(crate::Error::BinaryEncode { .. })
    ));

    // 2. Mesh with omitted hull whose Euler formula infers hull_wire > vcount.
    let bad_hull = r#"{
        "skeleton": { "spine": "4.3.00" },
        "bones": [{ "name": "root" }],
        "slots": [{ "name": "s", "bone": "root", "attachment": "m" }],
        "skins": [{
            "name": "default",
            "attachments": {
                "s": {
                    "m": {
                        "type": "mesh",
                        "uvs": [0,0, 1,0, 1,1, 0,1],
                        "vertices": [0,0, 1,0, 1,1, 0,1],
                        "triangles": [0, 1, 2]
                    }
                }
            }
        }]
    }"#;
    let data = SkeletonData::from_json_str(bad_hull).unwrap();
    assert!(matches!(
        data.to_skel_bytes(),
        Err(crate::Error::BinaryEncode { .. })
    ));

    // 3. Non-"default" skin assigned as default_skin via public setter.
    let skins_json = r#"{
        "skeleton": { "spine": "4.3.00" },
        "bones": [{ "name": "root" }],
        "slots": [{ "name": "s", "bone": "root" }],
        "skins": [
            { "name": "default", "attachments": { "s": { "r": { "width": 2, "height": 2 } } } },
            { "name": "hero", "attachments": { "s": { "r": { "width": 4, "height": 4 } } } }
        ]
    }"#;
    let mut cloned = SkeletonData::from_json_str(skins_json)
        .unwrap()
        .as_ref()
        .clone();
    let hero = cloned.find_skin("hero").unwrap().clone();
    cloned.set_default_skin(Some(&hero));
    assert!(matches!(
        cloned.to_skel_bytes(),
        Err(crate::Error::BinaryEncode { .. })
    ));

    // 4. Base64 hashes starting with '+' or '0' must NOT be misparsed as decimal i64.
    let mut hash_base = SkeletonData::from_json_str(
        r#"{ "skeleton": { "spine": "4.3.00" }, "bones": [{ "name": "root" }] }"#,
    )
    .unwrap()
    .as_ref()
    .clone();
    hash_base.set_hash("+0123456780");
    let decoded_plus = SkeletonData::from_skel_bytes(&hash_base.to_skel_bytes().unwrap()).unwrap();
    assert_eq!(decoded_plus.hash(), "-338483694442713139");

    hash_base.set_hash("00000000000");
    let decoded_zero = SkeletonData::from_skel_bytes(&hash_base.to_skel_bytes().unwrap()).unwrap();
    assert_eq!(decoded_zero.hash(), "-3220860076361985203");

    hash_base.set_hash("0");
    assert_eq!(
        SkeletonData::from_skel_bytes(&hash_base.to_skel_bytes().unwrap())
            .unwrap()
            .hash(),
        ""
    );
    hash_base.set_hash("-42");
    assert_eq!(
        SkeletonData::from_skel_bytes(&hash_base.to_skel_bytes().unwrap())
            .unwrap()
            .hash(),
        "-42"
    );

    // 5. Chained cross-slot linked meshes:
    // - When C (skin 0) inherits timelines from linked mesh B (skin 1, emitted later), official
    //   single-pass `SkeletonBinary.cpp` cannot preserve both direct parent timelines and populated
    //   geometry -> encoder rejects cleanly.
    let reverse_inherit_chain = r#"{
        "skeleton": { "spine": "4.3.00" },
        "bones": [{ "name": "root" }],
        "slots": [
            { "name": "s_a", "bone": "root", "attachment": "m_a" },
            { "name": "s_b", "bone": "root" },
            { "name": "s_c", "bone": "root" }
        ],
        "skins": [
            {
                "name": "default",
                "attachments": {
                    "s_c": { "m_c": { "type": "linkedmesh", "skin": "mid", "slot": "s_b", "parent": "m_b", "timelines": true } }
                }
            },
            {
                "name": "mid",
                "attachments": {
                    "s_b": { "m_b": { "type": "linkedmesh", "skin": "root_skin", "slot": "s_a", "parent": "m_a", "timelines": true } }
                }
            },
            {
                "name": "root_skin",
                "attachments": {
                    "s_a": {
                        "m_a": {
                            "type": "mesh",
                            "uvs": [0,0, 1,0, 1,1, 0,1],
                            "vertices": [0,0, 10,0, 10,10, 0,10],
                            "triangles": [0,1,2, 2,3,0],
                            "hull": 4
                        }
                    }
                }
            }
        ]
    }"#;
    let rev_data = SkeletonData::from_json_str(reverse_inherit_chain).unwrap();
    assert!(matches!(
        rev_data.to_skel_bytes(),
        Err(crate::Error::BinaryEncode { .. })
    ));

    // - When C (skin 0) does NOT inherit timelines (`timelines: false`), encoder flattens C -> A
    //   so single-pass decoders always see populated geometry.
    let reverse_no_inherit = reverse_inherit_chain.replace(
        r#""parent": "m_b", "timelines": true"#,
        r#""parent": "m_b", "timelines": false"#,
    );
    let flat_json = SkeletonData::from_json_str(&reverse_no_inherit).unwrap();
    let flat_skel = SkeletonData::from_skel_bytes(&flat_json.to_skel_bytes().unwrap()).unwrap();
    let flat_c = match flat_skel
        .find_skin("default")
        .unwrap()
        .attachment(2, "m_c")
        .unwrap()
    {
        crate::AttachmentData::Mesh(m) => m,
        _ => panic!("expected mesh C"),
    };
    assert_eq!(flat_c.geometry.vertices.vertex_count(), 4);
    assert_eq!(flat_c.timeline_attachment_id, flat_c.attachment_id);

    // - When A (skin 0) -> B (skin 1) -> C (skin 2) are in forward wire order with `timelines: true`,
    //   direct parent timeline_attachment_id and cross-slot timeline_slots round-trip cleanly.
    let forward_chain = r#"{
        "skeleton": { "spine": "4.3.00" },
        "bones": [{ "name": "root" }],
        "slots": [
            { "name": "s_a", "bone": "root", "attachment": "m_a" },
            { "name": "s_b", "bone": "root" },
            { "name": "s_c", "bone": "root" }
        ],
        "skins": [
            {
                "name": "default",
                "attachments": {
                    "s_a": {
                        "m_a": {
                            "type": "mesh",
                            "uvs": [0,0, 1,0, 1,1, 0,1],
                            "vertices": [0,0, 10,0, 10,10, 0,10],
                            "triangles": [0,1,2, 2,3,0],
                            "hull": 4
                        }
                    }
                }
            },
            {
                "name": "mid",
                "attachments": {
                    "s_b": { "m_b": { "type": "linkedmesh", "skin": "default", "slot": "s_a", "parent": "m_a", "timelines": true } }
                }
            },
            {
                "name": "leaf",
                "attachments": {
                    "s_c": { "m_c": { "type": "linkedmesh", "skin": "mid", "slot": "s_b", "parent": "m_b", "timelines": true } }
                }
            }
        ]
    }"#;
    let from_json = SkeletonData::from_json_str(forward_chain).unwrap();
    let encoded = from_json.to_skel_bytes().unwrap();
    let from_skel = SkeletonData::from_skel_bytes(&encoded).unwrap();
    let b = match from_skel
        .find_skin("mid")
        .unwrap()
        .attachment(1, "m_b")
        .unwrap()
    {
        crate::AttachmentData::Mesh(m) => m,
        _ => panic!("expected mesh B"),
    };
    let c = match from_skel
        .find_skin("leaf")
        .unwrap()
        .attachment(2, "m_c")
        .unwrap()
    {
        crate::AttachmentData::Mesh(m) => m,
        _ => panic!("expected mesh C"),
    };
    assert_eq!(c.timeline_attachment_id, b.attachment_id);
    assert!(b.timeline_slots.contains(&2));

    // 6. TransformConstraint with 128 `to` properties exceeds signed readByte limit (127).
    let mut big_tc = from_json.as_ref().clone();
    let mut to_entries = Vec::with_capacity(128);
    for _ in 0..128 {
        to_entries.push(crate::TransformToProperty {
            property: crate::TransformProperty::X,
            offset: 0.0,
            max: 1.0,
            scale: 1.0,
        });
    }
    big_tc
        .transform_constraints
        .push(crate::TransformConstraintData {
            name: "too_many_to".to_owned(),
            order: 0,
            skin_required: false,
            bones: vec![0],
            source: 0,
            local_source: false,
            local_target: false,
            additive: false,
            clamp: false,
            offsets: [0.0; 6],
            mix_rotate: 1.0,
            mix_x: 1.0,
            mix_y: 1.0,
            mix_scale_x: 0.0,
            mix_scale_y: 0.0,
            mix_shear_y: 0.0,
            properties: vec![crate::TransformFromProperty {
                property: crate::TransformProperty::X,
                offset: 0.0,
                to: to_entries,
            }],
        });
    big_tc.rebuild_indices();
    assert!(matches!(
        big_tc.to_skel_bytes(),
        Err(crate::Error::BinaryEncode { .. })
    ));
}
