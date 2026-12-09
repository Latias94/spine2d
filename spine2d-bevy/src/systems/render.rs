use bevy::{
    asset::RenderAssetUsages,
    camera::{primitives::Aabb, visibility::RenderLayers},
    ecs::{query::QueryData, system::SystemParam},
    mesh::{Indices, PrimitiveTopology, VertexAttributeValues},
    prelude::*,
    sprite_render::MeshMaterial2d,
    transform::helper::TransformHelper,
};
use spine2d::{Draw, DrawList, Vertex};

use crate::{
    Spine, SpineAtlasAsset, SpineMaterial, SpineMaterialKey, SpineRuntime, SpineSamplerKey,
    materials::{DARK_COLOR_ATTRIBUTE, SpineMaterialCache},
};

/// Stable child entities indexed by the draw ordinal. Invisible surplus entries retain their
/// mesh buffers but release the material handle so unused page textures can unload.
#[derive(Component, Default)]
pub(crate) struct SpineMeshPool {
    pub children: Vec<Entity>,
}

#[derive(Component)]
pub(super) struct SpineMeshChild;

#[derive(QueryData)]
#[query_data(mutable)]
pub(super) struct MeshChild {
    mesh: &'static Mesh2d,
    material: Option<&'static MeshMaterial2d<SpineMaterial>>,
    visibility: &'static mut Visibility,
    transform: &'static Transform,
    layers: Option<&'static RenderLayers>,
    aabb: Option<&'static Aabb>,
    parent: &'static ChildOf,
}

#[derive(QueryData)]
#[query_data(mutable)]
pub(super) struct RenderOwner {
    entity: Entity,
    spine: &'static Spine,
    runtime: Option<&'static SpineRuntime>,
    pool: &'static mut SpineMeshPool,
    layers: Option<&'static RenderLayers>,
}

pub(super) struct DrawDepth {
    entity: Entity,
    world_z: f32,
    local_z_axis: Vec3,
    count: usize,
    first: f32,
    step: f32,
}

impl DrawDepth {
    fn new(entity: Entity, transform: GlobalTransform, count: usize) -> Self {
        let affine = transform.affine();
        let determinant = affine.matrix3.determinant();
        let local_z_axis = if determinant.is_finite() && determinant != 0.0 {
            affine.inverse().transform_vector3(Vec3::Z)
        } else {
            Vec3::Z / affine.matrix3.z_axis.z
        };
        let world_z = affine.translation.z;
        Self {
            entity,
            world_z: if world_z.is_finite() && world_z != 0.0 {
                world_z
            } else {
                0.0
            },
            local_z_axis: if local_z_axis.is_finite() {
                local_z_axis
            } else {
                Vec3::ZERO
            },
            count,
            first: 0.0,
            step: 0.0,
        }
    }

    fn transform(&self, ordinal: usize) -> Transform {
        Transform::from_translation(self.local_z_axis * (self.first + ordinal as f32 * self.step))
    }
}

/// Keep each skeleton's draws contiguous even when owners have equal or closely spaced Z.
/// Use world-space depth intervals, then convert offsets to the owner's local space so
/// a scaled or rotated parent doesn't change the ordering.
fn assign_depths(depths: &mut [DrawDepth]) {
    depths.sort_unstable_by(|a, b| {
        a.world_z
            .total_cmp(&b.world_z)
            .then(a.entity.cmp(&b.entity))
    });
    let mut start = 0;
    while start < depths.len() {
        let z = depths[start].world_z;
        let end =
            start + depths[start..].partition_point(|depth| depth.world_z.total_cmp(&z).is_eq());
        let span = depths
            .get(end)
            .map_or(0.25, |next| (next.world_z - z).clamp(0.0, 0.25));
        let group = &mut depths[start..end];
        let count = group.iter().map(|depth| depth.count).sum::<usize>().max(1);
        let step = span / count as f32;
        let mut first = 0;
        for depth in group {
            depth.first = first as f32 * step;
            depth.step = step;
            first += depth.count;
        }
        start = end;
    }
}

#[derive(SystemParam)]
pub(super) struct RenderAssets<'w> {
    meshes: ResMut<'w, Assets<Mesh>>,
    materials: ResMut<'w, Assets<SpineMaterial>>,
    cache: ResMut<'w, SpineMaterialCache>,
    atlases: Res<'w, Assets<SpineAtlasAsset>>,
}

pub(super) fn sync_meshes(
    mut commands: Commands,
    mut assets: RenderAssets,
    mut owners: Query<RenderOwner>,
    mut children: Query<MeshChild, With<SpineMeshChild>>,
    transforms: TransformHelper,
    mut depths: Local<Vec<DrawDepth>>,
) {
    depths.clear();
    depths.extend(owners.iter().map(|owner| {
        DrawDepth::new(
            owner.entity,
            transforms
                .compute_global_transform(owner.entity)
                .unwrap_or_default(),
            owner
                .runtime
                .map_or(0, |runtime| runtime.draw_list.draws.len()),
        )
    }));
    assign_depths(&mut depths);
    for depth in depths.iter() {
        let Ok(RenderOwnerItem {
            entity,
            spine,
            runtime,
            mut pool,
            layers,
        }) = owners.get_mut(depth.entity)
        else {
            continue;
        };
        let atlas = assets.atlases.get(spine.atlas_handle());
        let draws = runtime
            .zip(atlas)
            .filter(|(runtime, atlas)| runtime.atlas().id() == atlas.atlas().id());
        let count = draws.map_or(0, |(runtime, _)| runtime.draw_list.draws.len());
        if pool.children.len() < count {
            pool.children.resize(count, Entity::PLACEHOLDER);
        }
        for (ordinal, child_entity) in pool.children.iter_mut().enumerate() {
            let render_data = draws.and_then(|(runtime, atlas)| {
                let draw = runtime.draw_list.draws.get(ordinal)?;
                let page_index = draw.page_index?;
                let texture = atlas.page_image(draw.atlas_id?, page_index)?;
                let page = runtime.atlas().pages().get(page_index)?;
                Some((
                    DrawMesh::new(&runtime.draw_list, draw, runtime.flip_y)?,
                    texture,
                    SpineSamplerKey::from(page),
                    SpineMaterialKey {
                        blend: draw.blend,
                        premultiplied_alpha: draw.premultiplied_alpha,
                    },
                ))
            });
            let child = children.get_mut(*child_entity).ok().filter(|child| {
                if child.parent.parent() == entity {
                    true
                } else {
                    // These children are owned by the pool and must never survive a reparent.
                    commands.entity(*child_entity).despawn();
                    false
                }
            });
            let Some((geometry, texture, sampler, key)) = render_data else {
                if let Some(mut child) = child {
                    child.visibility.set_if_neq(Visibility::Hidden);
                    if child.material.is_some() {
                        commands
                            .entity(*child_entity)
                            .remove::<MeshMaterial2d<SpineMaterial>>();
                    }
                }
                continue;
            };
            let material = assets
                .cache
                .material(&mut assets.materials, texture, sampler, key);
            let transform = depth.transform(ordinal);
            if let Some(mut child) = child {
                let mesh_id = child.mesh.0.id();
                if let Some(mesh) = assets.meshes.get(mesh_id) {
                    if !geometry.matches(mesh) {
                        if let Some(mut mesh) = assets.meshes.get_mut(mesh_id) {
                            geometry.write(&mut mesh);
                        }
                        let aabb = geometry.aabb();
                        if child.aabb != Some(&aabb) {
                            commands.entity(*child_entity).insert(aabb);
                        }
                    } else if child.aabb.is_none() {
                        commands.entity(*child_entity).insert(geometry.aabb());
                    }
                } else {
                    let mesh = assets.meshes.add(geometry.mesh());
                    commands
                        .entity(*child_entity)
                        .insert((Mesh2d(mesh), geometry.aabb()));
                }
                child.visibility.set_if_neq(Visibility::Inherited);
                if child.transform != &transform {
                    commands.entity(*child_entity).insert(transform);
                }
                if child.material.is_none_or(|current| current.0 != material) {
                    commands
                        .entity(*child_entity)
                        .insert(MeshMaterial2d(material));
                }
                if child.layers != layers {
                    let mut child_commands = commands.entity(*child_entity);
                    match layers {
                        Some(layers) => {
                            child_commands.insert(layers.clone());
                        }
                        None => {
                            child_commands.remove::<RenderLayers>();
                        }
                    }
                }
            } else {
                let mesh = assets.meshes.add(geometry.mesh());
                let mut child = commands.spawn((
                    SpineMeshChild,
                    ChildOf(entity),
                    Mesh2d(mesh),
                    MeshMaterial2d(material),
                    transform,
                    Visibility::Inherited,
                    geometry.aabb(),
                ));
                if let Some(layers) = layers {
                    child.insert(layers.clone());
                }
                *child_entity = child.id();
            }
        }
    }
}

/// A draw references a contiguous slice of vertices, with indices rebased for its Mesh2d.
struct DrawMesh<'a> {
    vertices: &'a [Vertex],
    indices: &'a [u32],
    first_vertex: u32,
    flip_y: bool,
}

impl<'a> DrawMesh<'a> {
    fn new(list: &'a DrawList, draw: &Draw, flip_y: bool) -> Option<Self> {
        let indices = list
            .indices
            .get(draw.first_index..draw.first_index.checked_add(draw.index_count)?)?;
        let first_vertex = *indices.iter().min()?;
        let last_vertex = *indices.iter().max()?;
        let vertices = list
            .vertices
            .get(first_vertex as usize..=last_vertex as usize)?;
        Some(Self {
            vertices,
            indices,
            first_vertex,
            flip_y,
        })
    }

    fn positions(&self) -> impl Iterator<Item = [f32; 3]> + '_ {
        self.vertices.iter().map(|vertex| {
            let [x, y] = vertex.position;
            [x, if self.flip_y { -y } else { y }, 0.0]
        })
    }

    fn indices(&self) -> impl Iterator<Item = u32> + '_ {
        self.indices.iter().map(|index| index - self.first_vertex)
    }

    fn aabb(&self) -> Aabb {
        Aabb::enclosing(self.positions().map(Vec3::from_array)).unwrap_or_default()
    }

    fn matches(&self, mesh: &Mesh) -> bool {
        matches!(mesh.indices(), Some(Indices::U32(values)) if values.iter().copied().eq(self.indices()))
            && matches!(mesh.attribute(Mesh::ATTRIBUTE_POSITION), Some(VertexAttributeValues::Float32x3(values)) if values.iter().copied().eq(self.positions()))
            && matches!(mesh.attribute(Mesh::ATTRIBUTE_UV_0), Some(VertexAttributeValues::Float32x2(values)) if values.iter().copied().eq(self.vertices.iter().map(|v| v.uv)))
            && matches!(mesh.attribute(Mesh::ATTRIBUTE_COLOR), Some(VertexAttributeValues::Float32x4(values)) if values.iter().copied().eq(self.vertices.iter().map(|v| v.color)))
            && matches!(mesh.attribute(DARK_COLOR_ATTRIBUTE), Some(VertexAttributeValues::Float32x4(values)) if values.iter().copied().eq(self.vertices.iter().map(|v| v.dark_color)))
    }

    fn mesh(&self) -> Mesh {
        let mut mesh = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
        );
        self.write(&mut mesh);
        mesh
    }

    fn write(&self, mesh: &mut Mesh) {
        // Reuse the attribute and index vector capacities for changing poses.
        if let Some(Indices::U32(indices)) = mesh.indices_mut() {
            indices.clear();
            indices.extend(self.indices());
        } else {
            mesh.insert_indices(Indices::U32(self.indices().collect()));
        }
        macro_rules! write_attribute {
            ($attribute:expr, $variant:ident, $values:expr) => {
                if let Some(VertexAttributeValues::$variant(values)) =
                    mesh.attribute_mut($attribute)
                {
                    values.clear();
                    values.extend($values);
                } else {
                    mesh.insert_attribute($attribute, $values.collect::<Vec<_>>());
                }
            };
        }
        write_attribute!(Mesh::ATTRIBUTE_POSITION, Float32x3, self.positions());
        write_attribute!(
            Mesh::ATTRIBUTE_UV_0,
            Float32x2,
            self.vertices.iter().map(|v| v.uv)
        );
        write_attribute!(
            Mesh::ATTRIBUTE_COLOR,
            Float32x4,
            self.vertices.iter().map(|v| v.color)
        );
        write_attribute!(
            DARK_COLOR_ATTRIBUTE,
            Float32x4,
            self.vertices.iter().map(|v| v.dark_color)
        );
    }
}
