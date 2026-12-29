pub(crate) mod render;

use std::collections::{HashMap, HashSet, hash_map::Entry};
use std::sync::Arc;

use bevy::{
    asset::{AssetEvent, AssetId, LoadState, UntypedAssetId},
    ecs::{
        change_detection::Tick,
        entity_disabling::Disabled,
        lifecycle::RemovedComponents,
        query::{Allow, QueryData},
        system::SystemParam,
    },
    prelude::*,
    sprite_render::check_entities_needing_specialization,
    transform::TransformSystems,
    transform::helper::TransformHelper,
};
use spine2d::{Atlas, SkeletonDataId};

use crate::{
    Spine, SpineAnimation, SpineAnimationCommand, SpineAnimationEvent, SpineAnimationStateConfig,
    SpineAssetGeneration, SpineAtlasAsset, SpineBounds, SpineFlipY, SpineLifecycleEvent,
    SpineLifecycleEventKind, SpinePendingCommands, SpinePhysicsMovement, SpineReady,
    SpineReleaseReason, SpineRuntime, SpineRuntimeState, SpineSkeletonAsset, SpineSkeletonCommand,
    SpineSkeletonCommandKind, SpineSkeletonControl, SpineSkin, SpineSystemSet,
    materials::SpineMaterialCache, runtime::RuntimeConfig,
};
use render::SpineMeshPool;

#[derive(Resource, Default)]
struct AssetGenerations {
    next: u64,
    observed_assets: [Tick; 3],
    skeletons: HashMap<AssetId<SpineSkeletonAsset>, (SkeletonDataId, u64)>,
    atlases: HashMap<AssetId<SpineAtlasAsset>, ResolvedAtlas>,
}

struct ResolvedAtlas {
    source_revision: u64,
    generation: u64,
    atlas: Arc<Atlas>,
}

impl AssetGenerations {
    fn skeleton(&mut self, id: AssetId<SpineSkeletonAsset>, data_id: SkeletonDataId) -> u64 {
        let entry = self.skeletons.entry(id);
        match entry {
            Entry::Occupied(entry) if entry.get().0 == data_id => entry.get().1,
            entry => {
                self.next += 1;
                entry.insert_entry((data_id, self.next));
                self.next
            }
        }
    }

    fn atlas(
        &mut self,
        id: AssetId<SpineAtlasAsset>,
        asset: &SpineAtlasAsset,
        images: &Assets<Image>,
    ) -> Option<&ResolvedAtlas> {
        let entry = self.atlases.entry(id);
        match entry {
            Entry::Occupied(entry)
                if entry.get().source_revision == asset.revision()
                    && asset.matches_resolved_atlas(&entry.get().atlas, images) =>
            {
                Some(entry.into_mut())
            }
            entry => {
                let Some(atlas) = asset.resolved_atlas(images) else {
                    if let Entry::Occupied(stale) = entry {
                        stale.remove();
                    }
                    return None;
                };
                self.next += 1;
                Some(
                    entry
                        .insert_entry(ResolvedAtlas {
                            source_revision: asset.revision(),
                            generation: self.next,
                            atlas,
                        })
                        .into_mut(),
                )
            }
        }
    }
}

#[derive(SystemParam)]
pub(super) struct SpineAssets<'w> {
    skeletons: Res<'w, Assets<SpineSkeletonAsset>>,
    atlases: Res<'w, Assets<SpineAtlasAsset>>,
    images: Res<'w, Assets<Image>>,
}

impl SpineAssets<'_> {
    fn change_ticks(&self) -> [Tick; 3] {
        [
            self.skeletons.last_changed(),
            self.atlases.last_changed(),
            self.images.last_changed(),
        ]
    }

    fn matches_runtime(&self, spine: &Spine, runtime: &SpineRuntime) -> bool {
        let generation = runtime.generation();
        generation.skeleton_asset_id == spine.skeleton_handle().id()
            && generation.atlas_asset_id == spine.atlas_handle().id()
            && self
                .skeletons
                .get(spine.skeleton_handle())
                .is_some_and(|asset| asset.data().id() == runtime.skeleton().data().id())
            && self.atlases.get(spine.atlas_handle()).is_some_and(|asset| {
                asset.revision() == runtime.atlas_revision
                    && asset.matches_resolved_atlas(runtime.atlas(), &self.images)
            })
    }

    fn failed_dependency(&self, spine: &Spine, server: &AssetServer) -> Option<UntypedAssetId> {
        let skeleton = spine.skeleton_handle().id();
        let atlas_id = spine.atlas_handle().id();
        let atlas = self.atlases.get(atlas_id);
        let missing = [
            (!self.skeletons.contains(skeleton)).then_some(skeleton.untyped()),
            atlas.is_none().then_some(atlas_id.untyped()),
        ];
        missing
            .into_iter()
            .flatten()
            .chain(
                atlas
                    .into_iter()
                    .flat_map(SpineAtlasAsset::page_images)
                    .filter(|image| !self.images.contains(*image))
                    .map(|image| image.id().untyped()),
            )
            .find(|id| matches!(server.get_load_state(*id), Some(LoadState::Failed(_))))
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
        .add_observer(render::cleanup_detached_children_on_despawn)
        .add_systems(
            Update,
            (
                (cleanup_removed_spines, collect_asset_changes).in_set(SpineSystemSet::Cleanup),
                reconcile_runtimes.in_set(SpineSystemSet::Spawn),
                collect_commands.in_set(SpineSystemSet::Commands),
                // Config and command-producing systems can replace assets during Update.
                // Reconcile those changes before the parallel step sees the old runtime.
                reconcile_runtimes
                    .run_if(assets_changed_since_reconciliation)
                    .after(SpineSystemSet::Commands)
                    .before(SpineSystemSet::Update),
                update_runtimes.in_set(SpineSystemSet::Update),
                (
                    publish_animation_events,
                    render::sync_meshes,
                    render::hide_disabled_meshes,
                )
                    .chain()
                    .in_set(SpineSystemSet::Render),
            ),
        )
        .add_systems(
            PostUpdate,
            render::refresh_draw_depths
                .after(TransformSystems::Propagate)
                .before(check_entities_needing_specialization::<crate::SpineMaterial>),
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
    mut query: Query<RemovedSpine, Allow<Disabled>>,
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
                    child.try_despawn();
                }
            }
        }
        let mut owner = commands.entity(entity);
        owner.remove::<(SpineRuntime, SpineReady, SpineBounds, SpineRuntimeState)>();
        if spine.is_none() {
            owner.remove::<(SpineMeshPool, SpinePendingCommands)>();
        } else if let Some(mut pending) = pending {
            // Removal followed by reinsertion before this schedule still starts a fresh instance.
            *pending = SpinePendingCommands::default();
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
    // Reconciliation reads the current asset data. Modified messages can arrive after that
    // data has already been used to rebuild, so only use these messages to retire dead IDs.
    for event in skeleton_events.read() {
        if let AssetEvent::Removed { id } = event
            && !skeletons.contains(*id)
        {
            generations.skeletons.remove(id);
        }
    }
    for event in atlas_events.read() {
        if let AssetEvent::Removed { id } = event
            && !atlases.contains(*id)
        {
            generations.atlases.remove(id);
        }
    }
    cache.invalidate_images(image_events.read().copied());
    cache.prune();
}

fn reconcile_runtimes(
    mut commands: Commands,
    mut query: Query<(
        Entity,
        &Spine,
        Option<&SpineRuntime>,
        &mut SpinePendingCommands,
    )>,
    assets: SpineAssets,
    server: Res<AssetServer>,
    mut generations: ResMut<AssetGenerations>,
    mut events: MessageWriter<SpineLifecycleEvent>,
) {
    generations.observed_assets = assets.change_ticks();
    for (entity, spine, runtime, mut pending) in &mut query {
        let skeleton_asset_id = spine.skeleton_handle().id();
        let atlas_asset_id = spine.atlas_handle().id();
        let skeleton = assets.skeletons.get(skeleton_asset_id);
        let skeleton_generation =
            skeleton.map(|asset| generations.skeleton(skeleton_asset_id, asset.data().id()));
        if skeleton.is_none() {
            generations.skeletons.remove(&skeleton_asset_id);
        }
        let atlas = assets.atlases.get(atlas_asset_id);
        if atlas.is_none() {
            generations.atlases.remove(&atlas_asset_id);
        }
        let atlas =
            atlas.and_then(|asset| generations.atlas(atlas_asset_id, asset, &assets.images));
        let generation = skeleton_generation
            .zip(atlas)
            .map(|(skeleton_generation, atlas)| SpineAssetGeneration {
                skeleton_asset_id,
                skeleton_generation,
                atlas_asset_id,
                atlas_generation: atlas.generation,
            });
        if generation.is_none() {
            record_asset_failure(
                entity,
                &mut pending,
                assets.failed_dependency(spine, &server),
                &server,
            );
        } else if pending.failed_dependency.is_some() {
            pending.failed_dependency = None;
        }
        if runtime.is_some_and(|runtime| Some(runtime.generation()) == generation) {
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
        let Some(((skeleton, atlas), generation)) = skeleton.zip(atlas).zip(generation) else {
            continue;
        };
        let runtime = SpineRuntime::new(
            generation,
            Arc::clone(skeleton.data()),
            Arc::clone(&atlas.atlas),
            atlas.source_revision,
        );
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

fn assets_changed_since_reconciliation(
    assets: SpineAssets,
    revisions: Res<AssetGenerations>,
) -> bool {
    assets.change_ticks() != revisions.observed_assets
}

fn collect_commands(
    mut skeletons: MessageReader<SpineSkeletonCommand>,
    mut animations: MessageReader<SpineAnimationCommand>,
    mut query: Query<(&Spine, Option<&SpineRuntime>, &mut SpinePendingCommands)>,
    assets: SpineAssets,
    server: Res<AssetServer>,
) {
    // Pending commands live on the owning entity, including while its assets are loading.
    for message in skeletons.read() {
        if let Ok((spine, runtime, mut pending)) = query.get_mut(message.entity)
            && accepts_commands(spine, &pending, &assets, &server)
        {
            use SpineSkeletonCommandKind::*;
            let valid = match &message.command {
                SetControl(control) => control.is_finite(),
                SetWind(value) | SetGravity(value) => value.is_finite(),
                SetTime(value) => value.is_finite(),
                SetPhysics(_) | SetupPose => true,
            };
            if !valid {
                bevy::log::warn!(
                    "Spine entity {:?}: ignoring non-finite command {:?}",
                    message.entity,
                    message.command
                );
                continue;
            }
            if runtime.is_none_or(|runtime| !assets.matches_runtime(spine, runtime)) {
                pending.coalesce(&message.command);
                if !pending.has_room(message.entity, spine) {
                    continue;
                }
            }
            pending.skeleton.push(message.command.clone());
        }
    }
    for message in animations.read() {
        if let Ok((spine, runtime, mut pending)) = query.get_mut(message.entity)
            && accepts_commands(spine, &pending, &assets, &server)
            && (runtime.is_some_and(|runtime| assets.matches_runtime(spine, runtime))
                || pending.has_room(message.entity, spine))
        {
            pending.animation.push(message.command.clone());
        }
    }
}

impl SpinePendingCommands {
    fn has_room(&mut self, entity: Entity, spine: &Spine) -> bool {
        let limit = spine.pending_command_limit();
        if self.skeleton.len() + self.animation.len() < limit {
            return true;
        }
        if !self.overflowed {
            bevy::log::warn!(
                "Spine entity {entity:?}: pending command limit {limit} reached, dropping excess commands"
            );
            self.overflowed = true;
        }
        false
    }

    fn coalesce(&mut self, command: &SpineSkeletonCommandKind) {
        use SpineSkeletonCommandKind::*;
        // Only collapse writes since the last setup pose. A full control without a
        // time override leaves the skeleton clock untouched, so retain that write.
        let start = self
            .skeleton
            .iter()
            .rposition(|old| matches!(old, SetupPose))
            .map_or(0, |i| i + 1);
        let tail = &self.skeleton[start..];
        match command {
            SetupPose => {}
            SetControl(control) => {
                let clock = tail.iter().rev().find_map(|old| match old {
                    SetTime(time) => Some(*time),
                    SetControl(old) => old.time_override(),
                    _ => None,
                });
                let keep_clock = clock.filter(|_| control.time_override().is_none());
                if keep_clock.is_some() && tail.len() == 1 {
                    // Do not discard a previous control if the new one cannot fit.
                    return;
                }
                self.skeleton.truncate(start);
                if let Some(time) = keep_clock {
                    self.skeleton.push(SetTime(time));
                }
            }
            _ => {
                if let Some(i) = tail
                    .iter()
                    .position(|old| std::mem::discriminant(old) == std::mem::discriminant(command))
                {
                    self.skeleton.remove(start + i);
                }
            }
        }
    }
}

fn accepts_commands(
    spine: &Spine,
    pending: &SpinePendingCommands,
    assets: &SpineAssets,
    server: &AssetServer,
) -> bool {
    // Config systems can swap handles after reconciliation. Allow commands for a replacement
    // even if the previous dependency has failed.
    pending.failed_dependency.is_none() || assets.failed_dependency(spine, server).is_none()
}

fn record_asset_failure(
    entity: Entity,
    pending: &mut SpinePendingCommands,
    failure: Option<UntypedAssetId>,
    server: &AssetServer,
) {
    if pending.failed_dependency != failure {
        pending.failed_dependency = failure;
        if let Some(id) = failure
            && let Some(LoadState::Failed(error)) = server.get_load_state(id)
        {
            bevy::log::warn!(
                "Spine entity {entity:?}: discarding commands for failed asset: {error}"
            );
        }
    }
    if failure.is_some() && !(pending.skeleton.is_empty() && pending.animation.is_empty()) {
        pending.skeleton = Vec::new();
        pending.animation = Vec::new();
        pending.overflowed = false;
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

fn update_runtimes(
    mut query: Query<UpdateSpine>,
    time: Res<Time>,
    transforms: TransformHelper,
    assets: SpineAssets,
) {
    let delta = time.delta_secs();
    query.par_iter_mut().for_each(|mut item| {
        if !assets.matches_runtime(item.spine, &item.runtime) {
            return;
        }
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
