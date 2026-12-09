use bevy::asset::{AssetLoader, AsyncReadExt, LoadContext, io::Reader};
use bevy::image::ImageLoaderSettings;
use bevy::prelude::*;
use spine2d::{Atlas, AtlasId, LoadLimits, SkeletonData};
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

#[derive(Asset, TypePath, Debug)]
pub struct SpineSkeletonAsset {
    data: Arc<SkeletonData>,
}

impl SpineSkeletonAsset {
    pub fn new(data: Arc<SkeletonData>) -> Self {
        Self { data }
    }

    pub fn data(&self) -> &Arc<SkeletonData> {
        &self.data
    }

    pub fn info(&self) -> SpineSkeletonInfo<'_> {
        let mut animations = self
            .data
            .animations()
            .iter()
            .map(|animation| animation.name())
            .collect::<Vec<_>>();
        let mut skins = self
            .data
            .skins()
            .iter()
            .map(|skin| skin.name())
            .collect::<Vec<_>>();
        let mut events = self
            .data
            .events()
            .iter()
            .map(|event| event.name())
            .collect::<Vec<_>>();

        animations.sort_unstable();
        skins.sort_unstable();
        events.sort_unstable();

        SpineSkeletonInfo {
            animations,
            skins,
            events,
        }
    }

    pub fn animations(&self) -> impl Iterator<Item = &str> {
        self.data
            .animations()
            .iter()
            .map(|animation| animation.name())
    }

    pub fn skins(&self) -> impl Iterator<Item = &str> {
        self.data.skins().iter().map(|skin| skin.name())
    }

    pub fn events(&self) -> impl Iterator<Item = &str> {
        self.data.events().iter().map(|event| event.name())
    }

    pub fn has_animation(&self, name: &str) -> bool {
        self.data.find_animation(name).is_some()
    }

    pub fn has_skin(&self, name: &str) -> bool {
        self.data.find_skin(name).is_some()
    }

    pub fn has_event(&self, name: &str) -> bool {
        self.data.find_event(name).is_some()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpineSkeletonInfo<'a> {
    pub animations: Vec<&'a str>,
    pub skins: Vec<&'a str>,
    pub events: Vec<&'a str>,
}

/// Parsed atlas and the image dependencies in atlas page order.
#[derive(Asset, TypePath, Debug)]
pub struct SpineAtlasAsset {
    atlas: Arc<Atlas>,
    // A new asset can supply different images or a modified clone with the same AtlasId.
    revision: u64,
    #[dependency]
    page_images: Vec<Handle<Image>>,
}

impl SpineAtlasAsset {
    pub fn new(
        atlas: impl Into<Arc<Atlas>>,
        page_images: Vec<Handle<Image>>,
    ) -> Result<Self, SpineAssetError> {
        let atlas = atlas.into();
        if atlas.pages().len() != page_images.len() {
            return Err(SpineAssetError::PageCount {
                pages: atlas.pages().len(),
                images: page_images.len(),
            });
        }
        static NEXT_REVISION: AtomicU64 = AtomicU64::new(1);
        Ok(Self {
            atlas,
            revision: NEXT_REVISION.fetch_add(1, Ordering::Relaxed),
            page_images,
        })
    }

    pub fn atlas(&self) -> &Arc<Atlas> {
        &self.atlas
    }

    pub fn page_images(&self) -> &[Handle<Image>] {
        &self.page_images
    }

    pub(crate) fn revision(&self) -> u64 {
        self.revision
    }

    pub fn page_image(&self, atlas_id: AtlasId, page_index: usize) -> Option<&Handle<Image>> {
        if atlas_id != self.atlas.id() {
            return None;
        }
        self.page_images.get(page_index)
    }

    /// Resolves deferred page dimensions before constructing the runtime renderer.
    pub(crate) fn resolved_atlas(&self, images: &Assets<Image>) -> Option<Arc<Atlas>> {
        if self
            .page_images
            .iter()
            .any(|handle| !images.contains(handle))
        {
            return None;
        }
        let mut atlas = Arc::clone(&self.atlas);
        for (index, (page, handle)) in self.atlas.pages().iter().zip(&self.page_images).enumerate()
        {
            if page.width == 0 || page.height == 0 {
                let image = images.get(handle)?;
                Arc::make_mut(&mut atlas)
                    .set_page_size(index, image.width(), image.height())
                    .ok()?;
            }
        }
        Some(atlas)
    }

    pub(crate) fn matches_resolved_atlas(&self, resolved: &Atlas, images: &Assets<Image>) -> bool {
        resolved.id() == self.atlas.id()
            && self
                .page_images
                .iter()
                .zip(self.atlas.pages().iter().zip(resolved.pages()))
                .all(|(handle, (page, resolved_page))| {
                    images.get(handle).is_some_and(|image| {
                        (page.width != 0 && page.height != 0)
                            || (image.width(), image.height())
                                == (resolved_page.width, resolved_page.height)
                    })
                })
    }
}

#[derive(Debug, thiserror::Error)]
pub enum SpineAssetError {
    #[error("failed to read Spine asset: {0}")]
    Io(#[from] std::io::Error),
    #[error("Spine asset is not UTF-8: {0}")]
    Encoding(#[from] std::str::Utf8Error),
    #[error(transparent)]
    Spine(#[from] spine2d::Error),
    #[error("invalid atlas page path: {0}")]
    PagePath(#[from] bevy::asset::ParseAssetPathError),
    #[error("atlas has {pages} pages, but {images} image handles were supplied")]
    PageCount { pages: usize, images: usize },
}

// Bound the read itself, so even oversized files are rejected before an unbounded allocation.
async fn read_limited(
    reader: &mut dyn Reader,
    limits: &LoadLimits,
) -> Result<Vec<u8>, SpineAssetError> {
    let mut bytes = Vec::new();
    let mut chunk = [0; 8192];
    loop {
        let count = reader.read(&mut chunk).await?;
        if count == 0 {
            break;
        }
        limits.check_input_bytes(bytes.len().saturating_add(count), "Bevy asset loader")?;
        bytes.extend_from_slice(&chunk[..count]);
    }
    Ok(bytes)
}

#[derive(Default, TypePath)]
pub struct JsonSkeletonLoader {
    pub limits: LoadLimits,
    pub register_plain_json_extension: bool,
}

impl AssetLoader for JsonSkeletonLoader {
    type Asset = SpineSkeletonAsset;
    type Settings = ();
    type Error = SpineAssetError;

    async fn load(
        &self,
        reader: &mut dyn Reader,
        _settings: &(),
        _load_context: &mut LoadContext<'_>,
    ) -> Result<SpineSkeletonAsset, Self::Error> {
        let bytes = read_limited(reader, &self.limits).await?;
        let data = SkeletonData::from_json_str_with_limits(
            std::str::from_utf8(&bytes)?,
            1.0,
            self.limits,
        )?;
        Ok(SpineSkeletonAsset::new(data))
    }

    fn extensions(&self) -> &[&str] {
        if self.register_plain_json_extension {
            &["spine.json", "json"]
        } else {
            &["spine.json"]
        }
    }
}

#[derive(Default, TypePath)]
pub struct BinarySkeletonLoader {
    pub limits: LoadLimits,
}

impl AssetLoader for BinarySkeletonLoader {
    type Asset = SpineSkeletonAsset;
    type Settings = ();
    type Error = SpineAssetError;

    async fn load(
        &self,
        reader: &mut dyn Reader,
        _settings: &(),
        _load_context: &mut LoadContext<'_>,
    ) -> Result<SpineSkeletonAsset, Self::Error> {
        let bytes = read_limited(reader, &self.limits).await?;
        let data = SkeletonData::from_skel_bytes_with_limits(&bytes, 1.0, self.limits)?;
        Ok(SpineSkeletonAsset::new(data))
    }

    fn extensions(&self) -> &[&str] {
        &["skel"]
    }
}

#[derive(Default, TypePath)]
pub struct AtlasLoader {
    pub limits: LoadLimits,
}

impl AssetLoader for AtlasLoader {
    type Asset = SpineAtlasAsset;
    type Settings = ();
    type Error = SpineAssetError;

    async fn load(
        &self,
        reader: &mut dyn Reader,
        _settings: &(),
        load_context: &mut LoadContext<'_>,
    ) -> Result<SpineAtlasAsset, Self::Error> {
        let bytes = read_limited(reader, &self.limits).await?;
        let atlas = Atlas::parse_with_limits(std::str::from_utf8(&bytes)?, &self.limits)?;
        let mut images = Vec::with_capacity(atlas.pages().len());
        for page in atlas.pages() {
            let path = load_context.path().resolve_embed_str(&page.texture_path)?;
            // Spine stores encoded color bytes, including premultiplication before decoding.
            images.push(
                load_context
                    .load_builder()
                    .with_settings(|settings: &mut ImageLoaderSettings| settings.is_srgb = false)
                    .load(path),
            );
        }
        SpineAtlasAsset::new(atlas, images)
    }

    fn extensions(&self) -> &[&str] {
        &["atlas"]
    }
}
