pub(crate) mod render;

use std::collections::{HashMap, HashSet};

use bevy::{
    asset::{AssetEvent, AssetId},
    ecs::{lifecycle::RemovedComponents, query::QueryData},
    prelude::*,
    transform::helper::TransformHelper,
};

use crate::{
    Spine, SpineAnimation, SpineAnimationCommand, SpineAnimationEvent, SpineAnimationStateConfig,
    SpineAssetGeneration, SpineAtlasAsset, SpineBounds, SpineFlipY, SpineLifecycleEvent,
    SpineLifecycleEventKind, SpinePendingCommands, SpinePhysicsMovement, SpineReady,
    SpineReleaseReason, SpineRuntime, SpineRuntimeState, SpineSkeletonAsset, SpineSkeletonCommand,
    SpineSkeletonControl, SpineSkin, SpineSystemSet, materials::SpineMaterialCache,
    runtime::RuntimeConfig,
};
use render::SpineMeshPool;

#[derive(Resource, Default)]
struct AssetGenerations {
    skeletons: AssetRevisions<SpineSkeletonAsset>,
    atlases: AssetRevisions<SpineAtlasAsset>,
}

struct AssetRevisions<A: Asset> {
    next: u64,
    live: HashMap<AssetId<A>, u64>,
}

impl<A: Asset> Default for AssetRevisions<A> {
    fn default() -> Self {
        Self {
            next: 0,
            live: HashMap::new(),
        }
    }
}

impl<A: Asset> AssetRevisions<A> {
    fn advance(&mut self, id: AssetId<A>) -> u64 {
        self.next += 1;
        self.live.insert(id, self.next);
        self.next
    }

    fn revision(&mut self, id: AssetId<A>) -> u64 {
        match self.live.get(&id) {
            Some(&revision) => revision,
            None => self.advance(id),
        }
    }

    fn collect(&mut self, events: impl Iterator<Item = AssetEvent<A>>, assets: &Assets<A>) {
        for event in events {
            if let AssetEvent::Modified { id } | AssetEvent::Removed { id } = event {
                if assets.contains(id) {
                    self.advance(id);
                } else {
                    // The global revision counter survives removal, so reinserting the same
                    // asset ID still produces a distinct generation without retaining dead IDs.
                    self.live.remove(&id);
                }
            }
        }
    }
}

pub(crate) fn install(app: &mut App) {
    app.init_resource::<AssetGenerations>()
        .configure_sets(
            Update,
            (
                SpineSystemSet::Cleanup,
                SpineSystemSet::Spawn,
                SpineSystemSet::Config,
                SpineSystemSet::Commands,
                SpineSystemSet::Update,
                SpineSystemSet::Render,
            )
                .chain(),
        )
        .add_observer(release_despawned_runtime)
        .add_systems(
            Update,
            (
                (cleanup_removed_spines, collect_asset_changes).in_set(SpineSystemSet::Cleanup),
                reconcile_runtimes.in_set(SpineSystemSet::Spawn),
                collect_commands.in_set(SpineSystemSet::Commands),
                update_runtimes.in_set(SpineSystemSet::Update),
                (publish_animation_events, render::sync_meshes)
                    .chain()
                    .in_set(SpineSystemSet::Render),
            ),
        );
}

fn release_despawned_runtime(
    event: On<Despawn<SpineRuntime>>,
    mut events: MessageWriter<SpineLifecycleEvent>,
) {
    events.write(SpineLifecycleEvent {
        entity: event.entity,
        kind: SpineLifecycleEventKind::Released(SpineReleaseReason::EntityDespawned),
    });
}

#[derive(QueryData)]
#[query_data(mutable)]
struct RemovedSpine {
    runtime: Option<&'static SpineRuntime>,
    spine: Option<&'static Spine>,
    pool: Option<&'static mut SpineMeshPool>,
    pending: Option<&'static mut SpinePendingCommands>,
}

fn cleanup_removed_spines(
    mut commands: Commands,
    mut removed: RemovedComponents<Spine>,
    mut query: Query<RemovedSpine>,
    mut events: MessageWriter<SpineLifecycleEvent>,
) {
    let mut seen = HashSet::new();
    for entity in removed.read() {
        if !seen.insert(entity) {
            continue;
        }
        let Ok(RemovedSpineItem {
            runtime,
            spine,
            pool,
            pending,
        }) = query.get_mut(entity)
        else {
            continue;
        };
        if runtime.is_some() {
            events.write(SpineLifecycleEvent {
                entity,
                kind: SpineLifecycleEventKind::Released(SpineReleaseReason::ComponentRemoved),
            });
        }
        if let Some(mut pool) = pool {
            for child in pool.children.drain(..) {
                if let Ok(mut child) = commands.get_entity(child) {
                    child.despawn();
                }
            }
        }
        let mut owner = commands.entity(entity);
        owner.remove::<(SpineRuntime, SpineReady, SpineBounds, SpineRuntimeState)>();
        if spine.is_none() {
            owner.remove::<(SpineMeshPool, SpinePendingCommands)>();
        } else if let Some(mut pending) = pending {
            // Removal followed by reinsertion before this schedule still starts a fresh instance.
            pending.skeleton.clear();
            pending.animation.clear();
        }
    }
}

fn collect_asset_changes(
    mut generations: ResMut<AssetGenerations>,
    mut skeleton_events: MessageReader<AssetEvent<SpineSkeletonAsset>>,
    mut atlas_events: MessageReader<AssetEvent<SpineAtlasAsset>>,
    mut image_events: MessageReader<AssetEvent<Image>>,
    skeletons: Res<Assets<SpineSkeletonAsset>>,
    atlases: Res<Assets<SpineAtlasAsset>>,
    mut cache: ResMut<SpineMaterialCache>,
) {
    generations
        .skeletons
        .collect(skeleton_events.read().copied(), &skeletons);
    generations
        .atlases
        .collect(atlas_events.read().copied(), &atlases);
    // If a page's dimensions were deferred to the image, a resized image also invalidates
    // that atlas's resolved UVs. Rebind materials whenever a GPU image can have changed.
    for event in image_events.read().copied() {
        cache.invalidate_images(std::iter::once(event));
        if let AssetEvent::Modified { id } | AssetEvent::Removed { id } = event {
            for (atlas_id, atlas) in atlases.iter() {
                if atlas
                    .atlas()
                    .pages()
                    .iter()
                    .zip(atlas.page_images())
                    .any(|(page, image)| image.id() == id && (page.width == 0 || page.height == 0))
                {
                    generations.atlases.advance(atlas_id);
                }
            }
        }
    }
    cache.prune();
}

fn reconcile_runtimes(
    mut commands: Commands,
    query: Query<(Entity, &Spine, Option<&SpineRuntime>)>,
    skeletons: Res<Assets<SpineSkeletonAsset>>,
    atlases: Res<Assets<SpineAtlasAsset>>,
    images: Res<Assets<Image>>,
    mut generations: ResMut<AssetGenerations>,
    mut events: MessageWriter<SpineLifecycleEvent>,
) {
    for (entity, spine, runtime) in &query {
        let skeleton_asset_id = spine.skeleton_handle().id();
        let atlas_asset_id = spine.atlas_handle().id();
        let assets = skeletons
            .get(skeleton_asset_id)
            .zip(atlases.get(atlas_asset_id));
        let assets = assets.filter(|(_, atlas)| {
            atlas
                .page_images()
                .iter()
                .all(|image| images.contains(image))
        });
        let generation = assets.map(|_| SpineAssetGeneration {
            skeleton_asset_id,
            skeleton_generation: generations.skeletons.revision(skeleton_asset_id),
            atlas_asset_id,
            atlas_generation: generations.atlases.revision(atlas_asset_id),
        });
        if generation.is_some()
            && runtime.is_some_and(|runtime| Some(runtime.generation()) == generation)
        {
            continue;
        }
        if let Some(runtime) = runtime {
            let previous = runtime.generation();
            let reason = if previous.skeleton_asset_id != skeleton_asset_id
                || previous.atlas_asset_id != atlas_asset_id
            {
                SpineReleaseReason::ComponentChanged
            } else {
                SpineReleaseReason::AssetReload
            };
            events.write(SpineLifecycleEvent {
                entity,
                kind: SpineLifecycleEventKind::Released(reason),
            });
            commands
                .entity(entity)
                .remove::<(SpineRuntime, SpineReady, SpineBounds, SpineRuntimeState)>();
        }
        let Some(((skeleton, atlas), generation)) = assets.zip(generation) else {
            continue;
        };
        let Some(atlas) = atlas.resolved_atlas(&images) else {
            continue;
        };
        let runtime = SpineRuntime::new(generation, skeleton.data().clone(), atlas);
        let bounds = runtime.bounds();
        let mut snapshot = SpineRuntimeState::new(
            true,
            Vec::new(),
            0.0,
            runtime.control().physics(),
            runtime.control().wind(),
            runtime.control().gravity(),
            bounds,
        );
        snapshot.sync(&runtime, bounds);
        commands
            .entity(entity)
            .insert((runtime, SpineReady, bounds, snapshot));
        events.write(SpineLifecycleEvent {
            entity,
            kind: SpineLifecycleEventKind::Ready,
        });
    }
}

fn collect_commands(
    mut skeletons: MessageReader<SpineSkeletonCommand>,
    mut animations: MessageReader<SpineAnimationCommand>,
    mut query: Query<&mut SpinePendingCommands, With<Spine>>,
) {
    // Pending commands live on the owning entity, including while its assets are loading.
    for message in skeletons.read() {
        if let Ok(mut pending) = query.get_mut(message.entity) {
            pending.skeleton.push(message.command.clone());
        }
    }
    for message in animations.read() {
        if let Ok(mut pending) = query.get_mut(message.entity) {
            pending.animation.push(message.command.clone());
        }
    }
}

#[derive(QueryData)]
#[query_data(mutable)]
struct UpdateSpine {
    entity: Entity,
    spine: &'static Spine,
    animation: Option<&'static SpineAnimation>,
    skin: Option<&'static SpineSkin>,
    mixes: Option<&'static SpineAnimationStateConfig>,
    control: Option<&'static SpineSkeletonControl>,
    flip_y: Option<&'static SpineFlipY>,
    movement: Option<&'static SpinePhysicsMovement>,
    pending: &'static mut SpinePendingCommands,
    runtime: &'static mut SpineRuntime,
    bounds: &'static mut SpineBounds,
    snapshot: &'static mut SpineRuntimeState,
}

fn update_runtimes(mut query: Query<UpdateSpine>, time: Res<Time>, transforms: TransformHelper) {
    let delta = time.delta_secs();
    query.par_iter_mut().for_each(|mut item| {
        let config = RuntimeConfig {
            spine: item.spine,
            animation: item.animation,
            skin: item.skin,
            mixes: item.mixes,
            control: item.control,
            flip_y: item.flip_y,
            movement: item.movement,
        };
        item.runtime.begin_frame();
        item.runtime.apply_config(item.entity, config);
        item.runtime.apply_commands(item.entity, &mut item.pending);
        let host = if item.movement.is_some() {
            transforms.compute_global_transform(item.entity).ok()
        } else {
            None
        };
        item.runtime.step(delta, host);
        let bounds = item.runtime.bounds();
        item.bounds.set_if_neq(bounds);
        item.snapshot.sync(&item.runtime, bounds);
    });
}

fn publish_animation_events(
    mut query: Query<(Entity, &mut SpineRuntime)>,
    mut events: MessageWriter<SpineAnimationEvent>,
) {
    for (entity, mut runtime) in &mut query {
        events.write_batch(
            runtime
                .event_scratch
                .drain(..)
                .map(|record| SpineAnimationEvent {
                    entity,
                    track_index: record.track_index,
                    animation: record.animation,
                    entry: record.entry,
                    kind: record.event,
                }),
        );
    }
}
