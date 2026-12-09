use std::io::Cursor;
use std::sync::Arc;

use image::RgbaImage;
use spine2d::{
    AnimationState, AnimationStateData, Atlas, LoadLimits, Physics, Skeleton, SkeletonData,
};
use spine2d_wgpu::AtlasTextureMap;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;
use web_sys::Window;

use super::gpu::Graphics;
use crate::viewer::{DEMO_ATLAS, DEMO_SKELETON_JSON, Manifest, SkeletonFormat};

const MANIFEST_URL: &str = "assets/spine-runtimes/web_manifest.json";
pub(super) const DEMO_NAME: &str = "demo";

pub(super) struct Bundle {
    name: String,
    atlas: Atlas,
    data: Arc<SkeletonData>,
    images: Vec<Option<RgbaImage>>,
}

impl Bundle {
    pub(super) fn demo() -> Result<Self, String> {
        let limits = LoadLimits::default();
        let mut atlas = Atlas::parse_with_limits(DEMO_ATLAS, &limits).map_err(|e| e.to_string())?;
        let data = SkeletonData::from_json_str_with_limits(DEMO_SKELETON_JSON, 1.0, limits)
            .map_err(|e| e.to_string())?;
        let image = decode_png(
            include_bytes!("../../assets/page.png"),
            limits.max_decoded_bytes,
        )?;
        atlas
            .set_page_size(0, image.width(), image.height())
            .map_err(|e| e.to_string())?;
        Ok(Self {
            name: DEMO_NAME.into(),
            atlas,
            data,
            images: vec![Some(image)],
        })
    }

    pub(super) async fn fetch(
        window: &Window,
        name: String,
        skeleton_url: &str,
        atlas_url: &str,
    ) -> Result<Self, String> {
        let limits = LoadLimits::default();
        let skeleton = fetch_bytes(window, skeleton_url, limits.max_input_bytes).await?;
        let data = match SkeletonFormat::from_url(skeleton_url) {
            Some(SkeletonFormat::Json) => {
                let text = std::str::from_utf8(&skeleton)
                    .map_err(|e| format!("Read {skeleton_url}: {e}"))?;
                SkeletonData::from_json_str_with_limits(text, 1.0, limits)
            }
            Some(SkeletonFormat::Binary) => {
                SkeletonData::from_skel_bytes_with_limits(&skeleton, 1.0, limits)
            }
            None => return Err(format!("Unsupported skeleton format for {skeleton_url}")),
        }
        .map_err(|e| format!("Parse {skeleton_url}: {e}"))?;
        let text = fetch_text(window, atlas_url, limits.max_input_bytes).await?;
        let mut atlas = Atlas::parse_with_limits(&text, &limits)
            .map_err(|e| format!("Parse {atlas_url}: {e}"))?;
        let path = atlas_url.split(['?', '#']).next().unwrap_or(atlas_url);
        let dir = path
            .rsplit_once('/')
            .map_or(String::new(), |(dir, _)| format!("{dir}/"));
        let mut remaining = limits.max_decoded_bytes;
        let mut images = Vec::with_capacity(atlas.pages().len());
        for index in 0..atlas.pages().len() {
            let url = format!("{dir}{}", atlas.pages()[index].texture_path);
            let result = fetch_bytes(window, &url, limits.max_input_bytes)
                .await
                .and_then(|bytes| decode_png(&bytes, remaining));
            let image = match result {
                Ok(image) => {
                    remaining -= image.as_raw().len();
                    atlas
                        .set_page_size(index, image.width(), image.height())
                        .map_err(|e| e.to_string())?;
                    Some(image)
                }
                Err(e) => {
                    log::warn!("Skip atlas page {url}: {e}");
                    None
                }
            };
            images.push(image);
        }
        if images.iter().all(Option::is_none) {
            return Err(format!("No atlas pages could be loaded from {atlas_url}"));
        }
        Ok(Self {
            name,
            atlas,
            data,
            images,
        })
    }

    pub(super) fn textures(&self, graphics: &Graphics) -> Result<AtlasTextureMap, String> {
        let mut textures = AtlasTextureMap::default();
        let mut uploaded = false;
        for (page, image) in self.atlas.pages().iter().zip(&self.images) {
            let Some(image) = image else {
                continue;
            };
            if let Some(binding) = graphics.renderer.create_atlas_page_bind_group(
                &graphics.device,
                &graphics.queue,
                page,
                image.as_raw(),
            ) {
                textures.insert(self.atlas.id(), page.index, binding);
                uploaded = true;
            } else {
                log::warn!(
                    "Atlas page {} ({} by {}) exceeds device limits or has invalid pixel data",
                    page.texture_path,
                    page.width,
                    page.height
                );
            }
        }
        if !uploaded {
            return Err(format!(
                "No atlas pages for {:?} fit this graphics device",
                self.name
            ));
        }
        Ok(textures)
    }
}

pub(super) struct Scene {
    pub(super) bundle: Bundle,
    pub(super) skeleton: Skeleton,
    pub(super) animation: Option<String>,
    state: AnimationState,
}

impl Scene {
    pub(super) fn new(
        bundle: Bundle,
        requested_anim: Option<&str>,
        requested_skin: Option<&str>,
    ) -> Result<Self, String> {
        let mut skeleton = Skeleton::new(Arc::clone(&bundle.data));
        if let Some(skin) = default_skin(&bundle, requested_skin) {
            skeleton.set_skin(skin).map_err(|e| e.to_string())?;
            skeleton.setup_pose_slots();
        }
        let animation = default_animation(&bundle.data, requested_anim).map(str::to_owned);
        let state = AnimationState::new(AnimationStateData::new(Arc::clone(&bundle.data)));
        let mut scene = Self {
            bundle,
            skeleton,
            animation,
            state,
        };
        scene.restart()?;
        Ok(scene)
    }

    pub(super) fn name(&self) -> &str {
        &self.bundle.name
    }

    pub(super) fn atlas(&self) -> &Atlas {
        &self.bundle.atlas
    }

    pub(super) fn advance(&mut self, dt: f32) {
        self.state.update(dt);
        self.state.apply(&mut self.skeleton);
        self.skeleton.update(dt);
        self.skeleton.update_world_transform(Physics::Update);
    }

    pub(super) fn restart(&mut self) -> Result<(), String> {
        self.state.clear_tracks();
        self.skeleton.setup_pose();
        self.skeleton.set_time(0.0);
        if let Some(name) = &self.animation {
            self.state
                .set_animation(0, name, true)
                .map_err(|e| e.to_string())?;
        }
        self.state.update(0.0);
        self.state.apply(&mut self.skeleton);
        self.skeleton.update(0.0);
        self.skeleton.update_world_transform(Physics::Reset);
        Ok(())
    }

    pub(super) fn set_animation(&mut self, name: &str) -> Result<(), String> {
        if self.animation.as_deref() == Some(name) {
            return self.restart();
        }
        self.state
            .set_animation(0, name, true)
            .map_err(|e| e.to_string())?;
        self.animation = Some(name.to_owned());
        Ok(())
    }

    pub(super) fn set_skin(&mut self, name: &str) -> Result<(), String> {
        if name.is_empty() {
            self.skeleton.clear_skin();
        } else {
            self.skeleton.set_skin(name).map_err(|e| e.to_string())?;
        }
        self.skeleton.setup_pose_slots();
        Ok(())
    }
}

fn default_animation<'a>(data: &'a SkeletonData, requested: Option<&str>) -> Option<&'a str> {
    requested
        .and_then(|name| data.find_animation(name))
        .or_else(|| {
            [
                "dance",
                "flying",
                "animation",
                "run",
                "walk",
                "idle",
                "spin",
            ]
            .into_iter()
            .find_map(|name| data.find_animation(name))
        })
        .or_else(|| data.animations().first())
        .map(|animation| animation.name())
}

fn default_skin<'a>(bundle: &'a Bundle, requested: Option<&str>) -> Option<&'a str> {
    if let Some(name) = requested {
        if name.is_empty() {
            return None;
        }
        if let Some(skin) = bundle.data.find_skin(name) {
            return Some(skin.name());
        }
    }
    let recommended = match bundle.name.as_str() {
        "goblins" => "goblin",
        "mix-and-match" => "full-skins/girl-blue-cape",
        "chibi-stickers" => "spineboy",
        _ => "default",
    };
    bundle
        .data
        .find_skin(recommended)
        .or_else(|| bundle.data.default_skin())
        .or_else(|| {
            bundle
                .data
                .skins()
                .iter()
                .rev()
                .max_by_key(|skin| skin.attachments().count())
        })
        .map(|skin| skin.name())
}

pub(super) async fn fetch_manifest(window: &Window) -> Result<Manifest, String> {
    let text = fetch_text(window, MANIFEST_URL, LoadLimits::default().max_input_bytes).await?;
    Manifest::parse(&text)
}

async fn fetch_text(window: &Window, url: &str, limit: usize) -> Result<String, String> {
    String::from_utf8(fetch_bytes(window, url, limit).await?)
        .map_err(|e| format!("Read {url}: {e}"))
}

async fn fetch_bytes(window: &Window, url: &str, limit: usize) -> Result<Vec<u8>, String> {
    let error = |e| format!("Fetch {url}: {e:?}");
    let response: web_sys::Response = JsFuture::from(window.fetch_with_str(url))
        .await
        .map_err(error)?
        .dyn_into()
        .map_err(error)?;
    if !response.ok() {
        return Err(format!("Fetch {url}: HTTP {}", response.status()));
    }
    let bytes = JsFuture::from(response.array_buffer().map_err(error)?)
        .await
        .map_err(error)?;
    let bytes = js_sys::Uint8Array::new(&bytes);
    if bytes.length() as usize > limit {
        return Err(format!("Fetch {url}: input exceeds {limit} bytes"));
    }
    Ok(bytes.to_vec())
}

fn decode_png(bytes: &[u8], limit: usize) -> Result<RgbaImage, String> {
    let mut reader = image::ImageReader::with_format(Cursor::new(bytes), image::ImageFormat::Png);
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(limit as u64);
    reader.limits(limits);
    let image = reader
        .decode()
        .map_err(|e| format!("Decode atlas PNG: {e}"))?;
    if u64::from(image.width()) * u64::from(image.height()) > (limit / 4) as u64 {
        return Err("Atlas PNG exceeds the remaining decoded image budget".into());
    }
    Ok(image.into_rgba8())
}
