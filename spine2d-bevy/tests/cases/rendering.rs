use bevy::{
    asset::{AssetEvent, AssetId, RenderAssetUsages},
    camera::{primitives::Aabb, visibility::RenderLayers},
    core_pipeline::tonemapping::Tonemapping,
    ecs::message::Messages,
    mesh::{Indices, VertexAttributeValues},
    prelude::*,
    render::render_resource::{
        AddressMode, BlendFactor, Extent3d, FilterMode, TextureDimension, TextureFormat,
    },
    sprite_render::MeshMaterial2d,
};
use spine2d::{Atlas, AtlasFilter, AtlasWrap, BlendMode, SkeletonData};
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
fn detached_pool_children_are_despawned_and_replaced() {
    let mut app = app();
    let handles = assets(&mut app, true);
    let entity = app
        .world_mut()
        .spawn(Spine::new(handles.skeleton, handles.atlas))
        .id();
    step(&mut app, 0.0);
    let pool = children(&app, entity);
    let orphan = pool[1];
    app.world_mut().entity_mut(orphan).remove::<ChildOf>();
    step(&mut app, 0.0);
    assert!(app.world().get_entity(orphan).is_err());
    let replacement_pool = children(&app, entity);
    assert_eq!(replacement_pool.len(), 3);
    assert!(replacement_pool.contains(&pool[0]) && replacement_pool.contains(&pool[2]));

    // A child also belongs to the pool when its owner despawns before the next mesh sync.
    app.world_mut().entity_mut(pool[0]).remove::<ChildOf>();
    app.world_mut().despawn(entity);
    step(&mut app, 0.0);
    for child in replacement_pool {
        assert!(app.world().get_entity(child).is_err());
    }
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
fn large_owner_depths_keep_distinct_draws_in_available_world_z_values() {
    let mut app = app();
    let handles = assets(&mut app, true);
    let z = 16_777_216.0_f32;
    let entities = [z, z + 6.0].map(|z| {
        app.world_mut()
            .spawn((
                Spine::new(handles.skeleton.clone(), handles.atlas.clone()),
                Transform::from_xyz(0.0, 0.0, z),
            ))
            .id()
    });
    step(&mut app, 0.0);
    let draw_depths = entities
        .iter()
        .flat_map(|entity| children(&app, *entity))
        .map(|child| {
            app.world()
                .get::<GlobalTransform>(child)
                .unwrap()
                .translation()
                .z
        })
        .collect::<Vec<_>>();
    assert_eq!(
        draw_depths,
        [z, z + 2.0, z + 4.0, z + 6.0, z + 8.0, z + 10.0]
    );
}

#[test]
fn only_mipmap_filters_enable_lower_mip_levels() {
    let descriptor = |min_filter| {
        SpineSamplerKey {
            min_filter,
            mag_filter: AtlasFilter::Nearest,
            wrap_u: AtlasWrap::ClampToEdge,
            wrap_v: AtlasWrap::ClampToEdge,
        }
        .descriptor()
    };
    for filter in [
        AtlasFilter::Unknown,
        AtlasFilter::Nearest,
        AtlasFilter::Linear,
    ] {
        assert_eq!(descriptor(filter).lod_max_clamp, 0.0);
    }
    for filter in [
        AtlasFilter::MipMapNearestNearest,
        AtlasFilter::MipMapLinearLinear,
    ] {
        assert!(descriptor(filter).lod_max_clamp > 0.0);
    }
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
const BACKGROUND: [u8; 4] = [51, 77, 102, 96];
const TEXTURES: [([u8; 4], [u8; 4], bool, bool); 3] = [
    ([172, 100, 40, 128], [63, 224, 125, 0], false, true),
    ([86, 50, 20, 128], [0, 0, 0, 0], true, true),
    ([86, 50, 20, 128], [0, 0, 0, 0], true, false),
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

fn from_byte(value: u8) -> f32 {
    f32::from(value) / 255.0
}

fn to_byte(value: f32) -> u8 {
    (value.clamp(0.0, 1.0) * 255.0).round() as u8
}

fn expected_pixel(pixel: [u8; 4], pma: bool, blend: &str) -> [u8; 4] {
    let alpha = from_byte(pixel[3]);
    if alpha == 0.0 {
        return BACKGROUND;
    }
    let coverage = alpha * from_byte(LIGHT[3]);
    std::array::from_fn(|channel| {
        if channel == 3 {
            let dst_factor = if blend == "additive" {
                1.0
            } else {
                1.0 - coverage
            };
            return to_byte(coverage + from_byte(BACKGROUND[3]) * dst_factor);
        }
        let rgb = from_byte(pixel[channel]);
        let straight = if pma { rgb / alpha } else { rgb };
        let light = from_byte(LIGHT[channel]);
        let dark = from_byte(DARK[channel]);
        let tint = decode(straight * light + (1.0 - straight) * dark) * coverage;
        let dst = decode(from_byte(BACKGROUND[channel]));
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

fn gpu_app(clear: [u8; 4]) -> Option<App> {
    gpu_app_with_assets(clear, |_| {})
}

fn gpu_app_with_assets(clear: [u8; 4], register: impl FnOnce(&mut App)) -> Option<App> {
    if std::env::var_os("SPINE2D_BEVY_GPU_TESTS").is_none() {
        eprintln!("Set SPINE2D_BEVY_GPU_TESTS=1 to run the GPU pixel tests");
        return None;
    }
    let mut app = App::new();
    register(&mut app);
    app.add_plugins(super::gpu::plugins().disable::<bevy::log::LogPlugin>())
        .add_plugins(Spine2dPlugin::default())
        .insert_resource(ClearColor(Color::srgba_u8(
            clear[0], clear[1], clear[2], clear[3],
        )));
    super::gpu::finish(&mut app).unwrap();
    Some(app)
}

fn target(app: &mut App, width: u32, height: u32) -> Handle<Image> {
    let target = super::gpu::render_target(app, width, height).unwrap();
    app.world_mut().spawn((
        Camera2d,
        super::gpu::camera_target(&target),
        Msaa::Off,
        Tonemapping::None,
    ));
    target
}

fn readback(app: &mut App, target: &Handle<Image>) -> image::RgbaImage {
    super::gpu::screenshot(app, target.clone())
        .unwrap()
        .try_into_dynamic()
        .unwrap()
        .to_rgba8()
}

fn assert_pixel(actual: [u8; 4], expected: [u8; 4], label: impl std::fmt::Display) {
    assert!(
        actual
            .iter()
            .zip(expected)
            .all(|(actual, expected)| actual.abs_diff(expected) <= 2),
        "{label}: {actual:?} != {expected:?}"
    );
}

fn add_image(app: &mut App, size: [u32; 2], bytes: Vec<u8>, srgb: bool) -> Handle<Image> {
    let image = Image::new(
        Extent3d {
            width: size[0],
            height: size[1],
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        bytes,
        if srgb {
            TextureFormat::Rgba8UnormSrgb
        } else {
            TextureFormat::Rgba8Unorm
        },
        RenderAssetUsages::default(),
    );
    app.world_mut().resource_mut::<Assets<Image>>().add(image)
}

#[derive(Default)]
struct Scene {
    slots: Vec<serde_json::Value>,
    attachments: serde_json::Map<String, serde_json::Value>,
    atlas: String,
    images: Vec<Handle<Image>>,
}

impl Scene {
    fn quad(&mut self, page: &str, center: [i32; 2], size: i32, light: &str, dark: &str) {
        let name = format!("slot{}", self.slots.len());
        self.slots.push(
            serde_json::json!({"name": name, "bone": "root", "attachment": "quad",
            "color": light, "dark": dark}),
        );
        self.attachments.insert(
            name,
            serde_json::json!({"quad": {"path": page,
            "x": center[0], "y": center[1], "width": size, "height": size}}),
        );
    }

    fn spine(self, app: &mut App) -> Spine {
        let json = serde_json::json!({"skeleton": {"spine": "4.3.00"}, "bones": [{"name": "root"}],
            "slots": self.slots, "skins": {"default": self.attachments}, "animations": {}});
        let skeleton = app
            .world_mut()
            .resource_mut::<Assets<SpineSkeletonAsset>>()
            .add(SpineSkeletonAsset::new(
                SkeletonData::from_json_str(&json.to_string()).unwrap(),
            ));
        let atlas = app
            .world_mut()
            .resource_mut::<Assets<SpineAtlasAsset>>()
            .add(SpineAtlasAsset::new(self.atlas.parse::<Atlas>().unwrap(), self.images).unwrap());
        Spine::new(skeleton, atlas)
    }
}

#[test]
fn gpu_wesl_tints_and_blends_match_linear_reference_pixels() {
    let Some(mut app) = gpu_app(BACKGROUND) else {
        return;
    };
    let mut scene = Scene::default();
    for (row, (pixel, transparent, pma, srgb)) in TEXTURES.into_iter().enumerate() {
        let page = format!("page{row}");
        scene.atlas.push_str(&format!("{page}.png\nsize: 2,1\nfilter: Nearest,Nearest\npma: {pma}\n{page}\nbounds: 0,0,2,1\n\n"));
        scene.images.push(add_image(
            &mut app,
            [2, 1],
            [pixel, transparent].concat(),
            srgb,
        ));
        for (column, blend) in BLENDS.into_iter().enumerate() {
            let name = format!("slot{row}_{column}");
            scene.slots.push(serde_json::json!({"name": name, "bone": "root", "attachment": "quad", "blend": blend, "color": "b4d45aa0", "dark": "283c64"}));
            scene.attachments.insert(name, serde_json::json!({"quad": {"path": page, "x": column as i32 * 48 - 72, "y": 48 - row as i32 * 48, "width": 32, "height": 32}}));
        }
    }
    let spine = scene.spine(&mut app);
    let entity = app.world_mut().spawn(spine).id();
    let target = target(&mut app, 192, 144);
    super::gpu::wait_for_draws(&mut app, 12).unwrap();
    assert_eq!(runtime(&app, entity).draw_list().draws.len(), 12);
    let screenshot = readback(&mut app, &target);
    for (row, (pixel, transparent, pma, _)) in TEXTURES.into_iter().enumerate() {
        for (column, blend) in BLENDS.into_iter().enumerate() {
            for (offset, texel) in [(16, pixel), (32, transparent)] {
                let actual = screenshot
                    .get_pixel(column as u32 * 48 + offset, row as u32 * 48 + 24)
                    .0;
                assert_pixel(
                    actual,
                    expected_pixel(texel, pma, blend),
                    format_args!("row {row}, {blend}, texel {texel:?}"),
                );
            }
        }
    }
}

#[test]
fn gpu_linear_pma_edges_and_two_color_tint_use_encoded_texels() {
    let Some(mut app) = gpu_app([0; 4]) else {
        return;
    };
    let mut scene = Scene::default();
    let gray = [128, 128, 128, 255];
    let black = [0, 0, 0, 255];
    let transparent = [0; 4];
    let midpoint = [encode(decode(from_byte(128)) * 0.5); 3];
    let edge = [midpoint[0], midpoint[1], midpoint[2], 128];
    let tinted = [127, 127, 127, 255];
    let half_alpha_tint = [
        encode(from_byte(128)),
        encode(from_byte(128)),
        encode(from_byte(128)),
        128,
    ];
    let cases = [
        (
            "raw PMA edge",
            [gray, transparent],
            true,
            false,
            "ffffffff",
            "000000",
            0,
            "none",
            edge,
        ),
        (
            "sRGB PMA edge",
            [gray, transparent],
            true,
            true,
            "ffffffff",
            "000000",
            0,
            "none",
            edge,
        ),
        (
            "opaque two-color tint",
            [gray, gray],
            true,
            false,
            "000000ff",
            "ffffff",
            0,
            "none",
            tinted,
        ),
        (
            "straight half-alpha tint",
            [black, black],
            false,
            false,
            "00000080",
            "ffffff",
            0,
            "none",
            half_alpha_tint,
        ),
        (
            "PMA half-alpha tint",
            [black, black],
            true,
            true,
            "00000080",
            "ffffff",
            0,
            "none",
            half_alpha_tint,
        ),
        (
            "sRGB clamp edge",
            [gray, transparent],
            true,
            true,
            "ffffffff",
            "000000",
            1,
            "none",
            transparent,
        ),
        (
            "sRGB repeat seam",
            [gray, transparent],
            true,
            true,
            "ffffffff",
            "000000",
            1,
            "x",
            edge,
        ),
    ];
    for (column, (_, pixels, pma, srgb, light, dark, u, repeat, _)) in cases.into_iter().enumerate()
    {
        let page = format!("page{column}");
        scene.atlas.push_str(&format!("{page}.png\nsize: 2,1\nfilter: Linear,Linear\nrepeat: {repeat}\npma: {pma}\n{page}\nbounds: {u},0,2,1\n\n"));
        scene
            .images
            .push(add_image(&mut app, [2, 1], pixels.concat(), srgb));
        scene.quad(&page, [20 * column as i32 - 60, 0], 16, light, dark);
    }
    let spine = scene.spine(&mut app);
    app.world_mut().spawn(spine);
    let target = target(&mut app, 141, 33);
    super::gpu::wait_for_draws(&mut app, cases.len()).unwrap();
    let screenshot = readback(&mut app, &target);
    for (column, (label, _, _, _, _, _, _, _, expected)) in cases.into_iter().enumerate() {
        assert_pixel(
            screenshot.get_pixel(10 + 20 * column as u32, 16).0,
            expected,
            label,
        );
    }
}

#[test]
fn gpu_atlas_lod_clamp_keeps_non_mipmap_filters_at_level_zero() {
    let Some(mut app) = gpu_app([0; 4]) else {
        return;
    };
    let mut scene = Scene::default();
    let base = [0, 255, 0, 255];
    let mip = [255, 0, 0, 255];
    let filters = [
        "Nearest",
        "Linear",
        "MipMapNearestNearest",
        "MipMapLinearLinear",
    ];
    for (row, srgb) in [false, true].into_iter().enumerate() {
        let image = add_image(&mut app, [16, 16], base.repeat(16 * 16), srgb);
        {
            let mut images = app.world_mut().resource_mut::<Assets<Image>>();
            let mut image = images.get_mut(&image).unwrap();
            image.texture_descriptor.mip_level_count = 2;
            image.data.as_mut().unwrap().extend(mip.repeat(8 * 8));
        }
        for (column, filter) in filters.into_iter().enumerate() {
            let page = format!("page{row}_{column}");
            scene.atlas.push_str(&format!(
                "{page}.png\nsize: 16,16\nfilter: {filter},Nearest\n{page}\nbounds: 0,0,16,16\n\n"
            ));
            scene.images.push(image.clone());
            scene.quad(
                &page,
                [column as i32 * 8 - 12, 4 - row as i32 * 8],
                2,
                "ffffffff",
                "000000",
            );
        }
    }
    let spine = scene.spine(&mut app);
    app.world_mut().spawn(spine);
    let target = target(&mut app, 33, 17);
    super::gpu::wait_for_draws(&mut app, 8).unwrap();
    let screenshot = readback(&mut app, &target);
    for row in 0..2 {
        for (column, filter) in filters.into_iter().enumerate() {
            let expected = if filter.starts_with("MipMap") {
                mip
            } else {
                base
            };
            assert_pixel(
                screenshot.get_pixel(4 + 8 * column as u32, 4 + 8 * row).0,
                expected,
                format_args!("row {row}, {filter}"),
            );
        }
    }
}

#[test]
fn gpu_static_overlapping_instances_reorder_after_world_z_swap() {
    let Some(mut app) = gpu_app([0; 4]) else {
        return;
    };
    let red = [255, 0, 0, 255];
    let blue = [0, 0, 255, 255];
    let mut spine = |pixel: [u8; 4]| {
        let mut scene = Scene {
            atlas: "page.png\nsize: 1,1\nfilter: Nearest,Nearest\nquad\nbounds: 0,0,1,1\n".into(),
            images: vec![add_image(&mut app, [1, 1], pixel.to_vec(), false)],
            ..default()
        };
        scene.quad("quad", [0, 0], 16, "ffffffff", "000000");
        scene.spine(&mut app)
    };
    let (red_spine, blue_spine) = (spine(red), spine(blue));
    let parent = app
        .world_mut()
        .spawn(Transform::from_xyz(0.0, 0.0, 1.0))
        .id();
    let red_owner = app.world_mut().spawn((red_spine, ChildOf(parent))).id();
    let blue_owner = app
        .world_mut()
        .spawn((blue_spine, Transform::from_xyz(0.0, 0.0, 2.0)))
        .id();
    let target = target(&mut app, 33, 33);
    super::gpu::wait_for_draws(&mut app, 2).unwrap();
    assert_pixel(
        readback(&mut app, &target).get_pixel(16, 16).0,
        blue,
        "initial overlap",
    );

    let entities = [red_owner, blue_owner];
    let children_before = entities.map(|owner| children(&app, owner)[0]);
    let meshes_before = children_before.map(|child| mesh_id(&app, child));
    let materials_before = children_before.map(|child| material_id(&app, child));
    app.world_mut()
        .get_mut::<Transform>(parent)
        .unwrap()
        .translation
        .z = 2.0;
    app.world_mut()
        .get_mut::<Transform>(blue_owner)
        .unwrap()
        .translation
        .z = 1.0;
    assert_pixel(
        readback(&mut app, &target).get_pixel(16, 16).0,
        red,
        "overlap after swapping Z",
    );

    let children_after = entities.map(|owner| children(&app, owner)[0]);
    assert_eq!(children_after, children_before);
    assert_eq!(
        children_after.map(|child| mesh_id(&app, child)),
        meshes_before
    );
    assert_eq!(
        children_after.map(|child| material_id(&app, child)),
        materials_before
    );
}

#[test]
fn gpu_shared_png_keeps_sprite_and_spine_srgb_pixels_in_both_load_orders() {
    use super::assets::await_asset;
    use bevy::asset::io::{
        AssetSourceBuilder, AssetSourceId,
        memory::{Dir, MemoryAssetReader},
    };
    use std::{io::Cursor, path::Path};

    let root = Dir::default();
    let pixel = [180, 100, 40, 255];
    let mut png = Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(4, 4, image::Rgba(pixel))
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    for dir in ["spine", "sprite"] {
        root.insert_asset(&Path::new(dir).join("sheet.png"), png.get_ref().clone());
        root.insert_asset_text(
            &Path::new(dir).join("page.atlas"),
            "sheet.png\nsize: 4,4\nfilter: Nearest,Nearest\nquad\nbounds: 0,0,4,4\n",
        );
    }
    let Some(mut app) = gpu_app_with_assets([0; 4], |app| {
        app.register_asset_source(
            AssetSourceId::Default,
            AssetSourceBuilder::new(move || Box::new(MemoryAssetReader { root: root.clone() })),
        );
    }) else {
        return;
    };
    let server = app.world().resource::<AssetServer>().clone();
    let skeleton = app
        .world_mut()
        .resource_mut::<Assets<SpineSkeletonAsset>>()
        .add(SpineSkeletonAsset::new(
            SkeletonData::from_json_str(
                r#"{
          "skeleton":{"spine":"4.3.00"}, "bones":[{"name":"root"}],
          "slots":[{"name":"slot","bone":"root","attachment":"quad"}],
          "skins":{"default":{"slot":{"quad":{"width":16,"height":16}}}}
        }"#,
            )
            .unwrap(),
        ));
    for (dir, y) in [("spine", 12.0), ("sprite", -12.0)] {
        let load_image = || server.load::<Image>(format!("{dir}/sheet.png"));
        let load_atlas = || server.load::<SpineAtlasAsset>(format!("{dir}/page.atlas"));
        let (atlas, image) = if dir == "spine" {
            let atlas = load_atlas();
            await_asset(&mut app, &atlas).unwrap();
            (atlas, load_image())
        } else {
            let image = load_image();
            await_asset(&mut app, &image).unwrap();
            (load_atlas(), image)
        };
        await_asset(&mut app, &atlas).unwrap();
        assert_eq!(
            app.world()
                .resource::<Assets<SpineAtlasAsset>>()
                .get(&atlas)
                .unwrap()
                .page_images(),
            std::slice::from_ref(&image)
        );
        assert!(
            app.world()
                .resource::<Assets<Image>>()
                .get(&image)
                .unwrap()
                .texture_descriptor
                .format
                .is_srgb()
        );
        app.world_mut().spawn((
            Spine::new(skeleton.clone(), atlas),
            Transform::from_xyz(-12.0, y, 0.0),
        ));
        app.world_mut().spawn((
            Sprite {
                image,
                custom_size: Some(Vec2::splat(16.0)),
                ..default()
            },
            Transform::from_xyz(12.0, y, 0.0),
        ));
    }
    let target = target(&mut app, 48, 48);
    super::gpu::wait_for_draws(&mut app, 4).unwrap();
    let screenshot = readback(&mut app, &target);
    for y in [12, 36] {
        for x in [12, 36] {
            assert_pixel(
                screenshot.get_pixel(x, y).0,
                pixel,
                format_args!("({x}, {y})"),
            );
        }
    }
}
