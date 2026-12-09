use bevy::{
    asset::{AssetEvent, AssetId, RenderAssetUsages},
    camera::{primitives::Aabb, visibility::RenderLayers},
    ecs::message::Messages,
    mesh::{Indices, VertexAttributeValues},
    prelude::*,
    render::render_resource::{
        AddressMode, BlendFactor, Extent3d, FilterMode, TextureDimension, TextureFormat,
    },
    sprite_render::MeshMaterial2d,
};
use spine2d::{Atlas, BlendMode, SkeletonData};
use spine2d_bevy::*;

use super::fixtures::*;

fn mesh_id(app: &App, child: Entity) -> AssetId<Mesh> {
    app.world().get::<Mesh2d>(child).unwrap().0.id()
}

fn material_id(app: &App, child: Entity) -> AssetId<SpineMaterial> {
    app.world()
        .get::<MeshMaterial2d<SpineMaterial>>(child)
        .unwrap()
        .0
        .id()
}

fn mesh_events(app: &mut App) -> Vec<AssetEvent<Mesh>> {
    app.world_mut()
        .resource_mut::<Messages<AssetEvent<Mesh>>>()
        .drain()
        .collect()
}

#[test]
fn mesh_attributes_indices_aabbs_and_tracked_updates_match_draw_list() {
    let mut app = app();
    let handles = assets(&mut app, true);
    let entity = app
        .world_mut()
        .spawn((
            Spine::new(handles.skeleton, handles.atlas).with_animation_name("first", true),
            RenderLayers::layer(3),
        ))
        .id();
    step(&mut app, 0.0);
    let pool = children(&app, entity);
    assert_eq!(pool.len(), 3);
    let ids = pool
        .iter()
        .map(|child| mesh_id(&app, *child))
        .collect::<Vec<_>>();
    let list = runtime(&app, entity).draw_list();
    let meshes = app.world().resource::<Assets<Mesh>>();
    for (child, draw) in pool.iter().zip(&list.draws) {
        let indices = &list.indices[draw.first_index..draw.first_index + draw.index_count];
        let min = *indices.iter().min().unwrap();
        let max = *indices.iter().max().unwrap();
        let vertices = &list.vertices[min as usize..=max as usize];
        let mesh = meshes.get(mesh_id(&app, *child)).unwrap();
        let positions = vertices
            .iter()
            .map(|vertex| [vertex.position[0], vertex.position[1], 0.0])
            .collect::<Vec<_>>();
        assert!(
            matches!(mesh.indices(), Some(Indices::U32(actual)) if actual.iter().copied().eq(indices.iter().map(|index| index - min)))
        );
        assert_eq!(
            mesh.attribute(Mesh::ATTRIBUTE_POSITION),
            Some(&VertexAttributeValues::Float32x3(positions.clone()))
        );
        assert_eq!(
            mesh.attribute(Mesh::ATTRIBUTE_UV_0),
            Some(&VertexAttributeValues::Float32x2(
                vertices.iter().map(|vertex| vertex.uv).collect()
            ))
        );
        assert_eq!(
            mesh.attribute(Mesh::ATTRIBUTE_COLOR),
            Some(&VertexAttributeValues::Float32x4(
                vertices.iter().map(|vertex| vertex.color).collect()
            ))
        );
        assert_eq!(
            mesh.attribute(DARK_COLOR_ATTRIBUTE),
            Some(&VertexAttributeValues::Float32x4(
                vertices.iter().map(|vertex| vertex.dark_color).collect()
            ))
        );
        assert_eq!(
            app.world().get::<Aabb>(*child).copied(),
            Aabb::enclosing(positions.into_iter().map(Vec3::from_array))
        );
        assert_eq!(
            app.world().get::<RenderLayers>(*child),
            Some(&RenderLayers::layer(3))
        );
    }
    let original_aabb = *app.world().get::<Aabb>(pool[0]).unwrap();
    let original_bounds = *app.world().get::<SpineBounds>(entity).unwrap();
    mesh_events(&mut app);
    step(&mut app, 0.0);
    assert!(
        !mesh_events(&mut app)
            .iter()
            .any(|event| matches!(event, AssetEvent::Modified { .. }))
    );
    step(&mut app, 0.2);
    assert_eq!(children(&app, entity), pool);
    let events = mesh_events(&mut app);
    for (child, id) in pool.iter().zip(&ids) {
        assert_eq!(mesh_id(&app, *child), *id);
        assert!(events.iter().any(|event| event.is_modified(*id)));
    }
    approx(
        app.world().get::<Aabb>(pool[0]).unwrap().center.x,
        original_aabb.center.x + 2.0,
    );
    approx(
        app.world().get::<SpineBounds>(entity).unwrap().min().x,
        original_bounds.min().x + 2.0,
    );
    app.world_mut()
        .entity_mut(entity)
        .insert(SpineFlipY::flipped())
        .remove::<RenderLayers>();
    step(&mut app, 0.0);
    let bounds = app.world().get::<SpineBounds>(entity).unwrap();
    approx(bounds.min().y, -original_bounds.max().y);
    approx(bounds.max().y, -original_bounds.min().y);
    approx(
        app.world().get::<Aabb>(pool[0]).unwrap().center.y,
        -original_aabb.center.y,
    );
    assert!(
        pool.iter()
            .all(|child| app.world().get::<RenderLayers>(*child).is_none())
    );
}

#[test]
fn ordinal_pool_reuses_meshes_and_releases_unused_sampler_keyed_materials() {
    let mut app = app();
    let handles = assets(&mut app, true);
    let first = app
        .world_mut()
        .spawn(Spine::new(handles.skeleton.clone(), handles.atlas.clone()))
        .id();
    let second = app
        .world_mut()
        .spawn(Spine::new(handles.skeleton, handles.atlas))
        .id();
    step(&mut app, 0.0);
    let pool = children(&app, first);
    let ids = pool
        .iter()
        .map(|child| mesh_id(&app, *child))
        .collect::<Vec<_>>();
    let materials = pool
        .iter()
        .map(|child| material_id(&app, *child))
        .collect::<Vec<_>>();
    assert_eq!(materials.len(), 3);
    assert_ne!(materials[0], materials[1]);
    assert_ne!(materials[0], materials[2]);
    let shared = children(&app, second)
        .iter()
        .map(|child| material_id(&app, *child))
        .collect::<Vec<_>>();
    assert_eq!(materials, shared);
    let assets = app.world().resource::<Assets<SpineMaterial>>();
    let nearest = assets.get(materials[0]).unwrap();
    let linear = assets.get(materials[1]).unwrap();
    assert_eq!(nearest.texture, handles.image);
    assert_eq!(linear.texture, handles.image);
    assert_eq!(nearest.key, linear.key);
    assert_eq!(nearest.sampler.descriptor().min_filter, FilterMode::Nearest);
    assert_eq!(linear.sampler.descriptor().min_filter, FilterMode::Linear);
    assert_eq!(
        linear.sampler.descriptor().address_mode_u,
        AddressMode::Repeat
    );

    for entity in [first, second] {
        app.world_mut()
            .write_message(SpineAnimationCommand::set_animation(
                entity, 0, "hide", false,
            ));
    }
    step(&mut app, 0.0);
    step(&mut app, 0.0);
    step(&mut app, 0.0);
    assert_eq!(runtime(&app, first).draw_list().draws.len(), 1);
    assert_eq!(children(&app, first), pool);
    for child in &pool[1..] {
        assert_eq!(
            app.world().get::<Visibility>(*child),
            Some(&Visibility::Hidden)
        );
        assert!(
            app.world()
                .get::<MeshMaterial2d<SpineMaterial>>(*child)
                .is_none()
        );
    }
    let assets = app.world().resource::<Assets<SpineMaterial>>();
    assert!(assets.contains(materials[0]));
    assert!(!assets.contains(materials[1]));
    assert!(!assets.contains(materials[2]));

    app.world_mut()
        .write_message(SpineAnimationCommand::set_animation(
            first, 0, "show", false,
        ));
    step(&mut app, 0.0);
    assert_eq!(children(&app, first), pool);
    for (child, id) in pool.iter().zip(&ids) {
        assert_eq!(mesh_id(&app, *child), *id);
        assert_eq!(
            app.world().get::<Visibility>(*child),
            Some(&Visibility::Inherited)
        );
        assert!(
            app.world()
                .get::<MeshMaterial2d<SpineMaterial>>(*child)
                .is_some()
        );
    }
    assert_eq!(material_id(&app, pool[0]), materials[0]);

    // A missing pooled child is recreated at its draw ordinal.
    app.world_mut().despawn(pool[1]);
    step(&mut app, 0.0);
    assert_eq!(children(&app, first).len(), 3);
    assert_eq!(mesh_id(&app, pool[0]), ids[0]);
    assert_eq!(mesh_id(&app, pool[2]), ids[2]);
}

#[test]
fn draw_depth_ranges_do_not_interleave_even_with_equal_z_and_scaled_parents() {
    let mut app = app();
    let handles = assets(&mut app, true);
    let parent = app
        .world_mut()
        .spawn(Transform::from_xyz(0.0, 0.0, 12.0).with_scale(Vec3::new(2.0, 2.0, -3.0)))
        .id();
    let first = app
        .world_mut()
        .spawn((
            Spine::new(handles.skeleton.clone(), handles.atlas.clone()),
            ChildOf(parent),
        ))
        .id();
    let second = app
        .world_mut()
        .spawn((
            Spine::new(handles.skeleton.clone(), handles.atlas.clone()),
            Transform::from_xyz(0.0, 0.0, 12.0),
        ))
        .id();
    let third = app
        .world_mut()
        .spawn((
            Spine::new(handles.skeleton, handles.atlas),
            Transform::from_xyz(0.0, 0.0, 12.05),
        ))
        .id();
    step(&mut app, 0.0);
    let depths = |entity| {
        children(&app, entity)
            .iter()
            .map(|child| {
                app.world()
                    .get::<GlobalTransform>(*child)
                    .unwrap()
                    .translation()
                    .z
            })
            .collect::<Vec<_>>()
    };
    let a = depths(first);
    let b = depths(second);
    let c = depths(third);
    for z in [&a, &b, &c] {
        assert!(z.windows(2).all(|pair| pair[0] < pair[1]), "{z:?}");
    }
    assert!(a[2] < b[0] || b[2] < a[0], "{a:?}, {b:?}");
    assert!(a[2].max(b[2]) < c[0], "{a:?}, {b:?}, {c:?}");
    assert!(c[2] < 13.0);
}

#[test]
fn material_blend_factors_cover_all_eight_pipeline_keys() {
    for pma in [false, true] {
        let source = if pma {
            BlendFactor::One
        } else {
            BlendFactor::SrcAlpha
        };
        for (blend, src, dst) in [
            (BlendMode::Normal, source, BlendFactor::OneMinusSrcAlpha),
            (BlendMode::Additive, source, BlendFactor::One),
            (
                BlendMode::Multiply,
                BlendFactor::Dst,
                BlendFactor::OneMinusSrcAlpha,
            ),
            (
                BlendMode::Screen,
                BlendFactor::One,
                BlendFactor::OneMinusSrc,
            ),
        ] {
            let state = SpineMaterialKey {
                blend,
                premultiplied_alpha: pma,
            }
            .blend_state();
            assert_eq!(state.color.src_factor, src);
            assert_eq!(state.color.dst_factor, dst);
            assert_eq!(state.alpha.src_factor, BlendFactor::One);
        }
    }
}

const LIGHT: [u8; 4] = [180, 212, 90, 160];
const DARK: [u8; 3] = [40, 60, 100];
const BACKGROUND: [u8; 3] = [51, 77, 102];
const TEXTURES: [([u8; 4], [u8; 4], bool, bool); 3] = [
    ([172, 100, 40, 128], [63, 224, 125, 0], false, true),
    ([86, 50, 20, 128], [0, 0, 0, 0], true, true),
    ([53, 16, 3, 128], [0, 0, 0, 0], true, false),
];
const BLENDS: [&str; 4] = ["normal", "additive", "multiply", "screen"];

fn decode(srgb: f32) -> f32 {
    if srgb <= 0.04045 {
        srgb / 12.92
    } else {
        ((srgb + 0.055) / 1.055).powf(2.4)
    }
}

fn encode(linear: f32) -> u8 {
    let linear = linear.clamp(0.0, 1.0);
    let srgb = if linear <= 0.0031308 {
        12.92 * linear
    } else {
        1.055 * linear.powf(1.0 / 2.4) - 0.055
    };
    (srgb * 255.0).round() as u8
}

fn expected_pixel(pixel: [u8; 4], pma: bool, srgb: bool, blend: &str) -> [u8; 3] {
    let alpha = f32::from(pixel[3]) / 255.0;
    if alpha == 0.0 {
        return BACKGROUND;
    }
    let coverage = alpha * f32::from(LIGHT[3]) / 255.0;
    std::array::from_fn(|channel| {
        let rgb = f32::from(pixel[channel]) / 255.0;
        let straight = if pma { rgb / alpha } else { rgb };
        let texture = if srgb { decode(straight) } else { straight };
        let light = decode(f32::from(LIGHT[channel]) / 255.0);
        let dark = decode(f32::from(DARK[channel]) / 255.0);
        let tint = (texture * light + (1.0 - texture) * dark) * coverage;
        let dst = decode(f32::from(BACKGROUND[channel]) / 255.0);
        let final_color = match blend {
            "normal" => tint + dst * (1.0 - coverage),
            "additive" => tint + dst,
            "multiply" => tint * dst + dst * (1.0 - coverage),
            "screen" => tint + dst * (1.0 - tint),
            _ => unreachable!(),
        };
        encode(final_color)
    })
}

#[test]
fn gpu_wesl_tints_and_blends_match_linear_reference_pixels() {
    // The CPU tests run everywhere. Enable this test on a machine with a working GPU adapter.
    if std::env::var_os("SPINE2D_BEVY_GPU_TESTS").is_none() {
        eprintln!("Set SPINE2D_BEVY_GPU_TESTS=1 to run the GPU pixel test");
        return;
    }
    let mut app = App::new();
    app.add_plugins(super::gpu::plugins().disable::<bevy::log::LogPlugin>())
        .add_plugins(Spine2dPlugin::default())
        .insert_resource(ClearColor(Color::srgb_u8(
            BACKGROUND[0],
            BACKGROUND[1],
            BACKGROUND[2],
        )));
    super::gpu::finish(&mut app).unwrap();
    let mut slots = Vec::new();
    let mut attachments = serde_json::Map::new();
    let mut atlas = String::new();
    let mut images = Vec::new();
    for (row, (pixel, transparent, pma, srgb)) in TEXTURES.into_iter().enumerate() {
        let page = format!("page{row}");
        atlas.push_str(&format!("{page}.png\nsize: 2,1\nfilter: Nearest,Nearest\npma: {pma}\n{page}\nbounds: 0,0,2,1\n\n"));
        let image = Image::new(
            Extent3d {
                width: 2,
                height: 1,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            [pixel, transparent].concat(),
            if srgb {
                TextureFormat::Rgba8UnormSrgb
            } else {
                TextureFormat::Rgba8Unorm
            },
            RenderAssetUsages::default(),
        );
        images.push(app.world_mut().resource_mut::<Assets<Image>>().add(image));
        for (column, blend) in BLENDS.into_iter().enumerate() {
            let name = format!("slot{row}_{column}");
            slots.push(serde_json::json!({"name": name, "bone": "root", "attachment": "quad", "blend": blend, "color": "b4d45aa0", "dark": "283c64"}));
            attachments.insert(name, serde_json::json!({"quad": {"path": page, "x": column as i32 * 48 - 72, "y": 48 - row as i32 * 48, "width": 32, "height": 32}}));
        }
    }
    let json = serde_json::json!({"skeleton": {"spine": "4.3.00"}, "bones": [{"name": "root"}], "slots": slots, "skins": {"default": attachments}, "animations": {}});
    let skeleton = app
        .world_mut()
        .resource_mut::<Assets<SpineSkeletonAsset>>()
        .add(SpineSkeletonAsset::new(
            SkeletonData::from_json_str(&json.to_string()).unwrap(),
        ));
    let atlas = app
        .world_mut()
        .resource_mut::<Assets<SpineAtlasAsset>>()
        .add(SpineAtlasAsset::new(atlas.parse::<Atlas>().unwrap(), images).unwrap());
    let entity = app.world_mut().spawn(Spine::new(skeleton, atlas)).id();
    let target = super::gpu::render_target(&mut app, 192, 144).unwrap();
    app.world_mut()
        .spawn((Camera2d, super::gpu::camera_target(&target), Msaa::Off));
    super::gpu::wait_for_draws(&mut app, 12).unwrap();
    assert_eq!(runtime(&app, entity).draw_list().draws.len(), 12);
    let screenshot = super::gpu::screenshot(&mut app, target)
        .unwrap()
        .try_into_dynamic()
        .unwrap()
        .to_rgb8();
    for (row, (pixel, transparent, pma, srgb)) in TEXTURES.into_iter().enumerate() {
        for (column, blend) in BLENDS.into_iter().enumerate() {
            for (offset, texel) in [(16, pixel), (32, transparent)] {
                let actual = screenshot
                    .get_pixel(column as u32 * 48 + offset, row as u32 * 48 + 24)
                    .0;
                let expected = expected_pixel(texel, pma, srgb, blend);
                assert!(
                    actual
                        .iter()
                        .zip(expected)
                        .all(|(actual, expected)| actual.abs_diff(expected) <= 2),
                    "row {row}, {blend}, texel {texel:?}: {actual:?} != {expected:?}"
                );
            }
        }
    }
}
