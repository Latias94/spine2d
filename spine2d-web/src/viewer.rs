//! Platform-independent backend, scene selection, and camera rules.
//!
//! The browser viewer starts in `Connecting` and moves to `Ready` or `Failed`. In `Ready`,
//! animation frames are scheduled once atlas textures are available. A WebGPU fault restarts
//! the connection with WebGL2. Scene loads use generation tickets so only the current
//! selection can replace the scene and its textures.

use std::collections::{HashMap, HashSet};

use serde::Deserialize;
use spine2d::Atlas;

/// A scene may be mounted only after every page has a binding.
pub(crate) fn upload_pages<T>(
    atlas: &Atlas,
    images: &[T],
    mut upload: impl FnMut(&spine2d::AtlasPage, &T) -> Option<()>,
) -> Result<(), String> {
    if images.is_empty() || images.len() != atlas.pages().len() {
        return Err(format!(
            "Expected {} atlas pages, got {}",
            atlas.pages().len(),
            images.len()
        ));
    }
    for (page, image) in atlas.pages().iter().zip(images) {
        upload(page, image).ok_or_else(|| {
            format!(
                "Atlas page {:?} ({} by {}) exceeds device limits or has invalid pixel data",
                page.texture_path, page.width, page.height
            )
        })?;
    }
    Ok(())
}

pub(crate) const DEMO_SKELETON_JSON: &str = include_str!("../assets/demo.json");
pub(crate) const DEMO_ATLAS: &str = include_str!("../assets/demo.atlas");
pub(crate) const DEMO_NAME: &str = "demo";

const ASTRAL_MAGE_JSON: &str = include_str!("../assets/samples/astral-mage.json");
const ASTRAL_MAGE_ATLAS: &str = include_str!("../assets/samples/astral-mage.atlas");
const ARCANE_LANTERN_JSON: &str = include_str!("../assets/samples/arcane-lantern.json");
const ARCANE_LANTERN_ATLAS: &str = include_str!("../assets/samples/arcane-lantern.atlas");

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum BundledExample {
    AstralMage,
    ArcaneLantern,
    Demo,
}

impl BundledExample {
    pub(crate) const DEFAULT: Self = Self::AstralMage;
    pub(crate) const ALL: [Self; 3] = [Self::AstralMage, Self::ArcaneLantern, Self::Demo];

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::AstralMage => "astral-mage",
            Self::ArcaneLantern => "arcane-lantern",
            Self::Demo => DEMO_NAME,
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::AstralMage => "Astral Mage",
            Self::ArcaneLantern => "Arcane Lantern",
            Self::Demo => "Minimal Demo",
        }
    }

    pub(crate) fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|entry| entry.name() == name)
    }

    pub(crate) fn skeleton_json(self) -> &'static str {
        match self {
            Self::AstralMage => ASTRAL_MAGE_JSON,
            Self::ArcaneLantern => ARCANE_LANTERN_JSON,
            Self::Demo => DEMO_SKELETON_JSON,
        }
    }

    pub(crate) fn atlas_text(self) -> &'static str {
        match self {
            Self::AstralMage => ASTRAL_MAGE_ATLAS,
            Self::ArcaneLantern => ARCANE_LANTERN_ATLAS,
            Self::Demo => DEMO_ATLAS,
        }
    }

    #[cfg(target_arch = "wasm32")]
    pub(crate) fn png_bytes(self) -> &'static [u8] {
        match self {
            Self::AstralMage => include_bytes!("../assets/samples/astral-mage.png"),
            Self::ArcaneLantern => include_bytes!("../assets/samples/arcane-lantern.png"),
            Self::Demo => include_bytes!("../assets/page.png"),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Backend {
    WebGpu,
    WebGl2,
}

impl Backend {
    pub(crate) fn fallback(self) -> Option<Self> {
        match self {
            Self::WebGpu => Some(Self::WebGl2),
            Self::WebGl2 => None,
        }
    }
}

pub(crate) async fn connect_with_fallback<T, E>(
    first: Backend,
    mut connect: impl AsyncFnMut(Backend) -> Result<T, E>,
) -> Result<T, E> {
    match connect(first).await {
        Ok(connection) => Ok(connection),
        Err(error) => match first.fallback() {
            Some(backend) => connect(backend).await,
            None => Err(error),
        },
    }
}

#[derive(Default)]
pub(crate) struct LoadGeneration(u64);

impl LoadGeneration {
    pub(crate) fn begin(&mut self) -> u64 {
        self.0 += 1;
        self.0
    }

    pub(crate) fn is_current(&self, ticket: u64) -> bool {
        ticket == self.0
    }
}

pub(crate) fn canvas_size(width: i32, height: i32, dpr: f64, limit: u32) -> Option<(u32, u32)> {
    if width <= 0 || height <= 0 || limit == 0 {
        return None;
    }
    let dpr = if dpr.is_finite() && dpr > 0.0 {
        dpr
    } else {
        1.0
    };
    let scale = dpr.min(f64::from(limit) / f64::from(width.max(height)));
    let pixels = |logical| {
        (f64::from(logical) * scale)
            .round()
            .clamp(1.0, f64::from(limit)) as u32
    };
    Some((pixels(width), pixels(height)))
}

pub(crate) struct CameraView {
    pan_x: f32,
    pan_y: f32,
    zoom: f32,
    bounds: Option<[f32; 4]>,
}

impl Default for CameraView {
    fn default() -> Self {
        Self {
            pan_x: 0.0,
            pan_y: 0.0,
            zoom: 1.0,
            bounds: None,
        }
    }
}

impl CameraView {
    pub(crate) fn fit_bounds(&mut self, bounds: Option<[f32; 4]>) {
        self.bounds = bounds.filter(|&[min_x, min_y, max_x, max_y]| {
            [min_x, min_y, max_x, max_y].into_iter().all(f32::is_finite)
                && min_x <= max_x
                && min_y <= max_y
        });
    }

    pub(crate) fn has_bounds(&self) -> bool {
        self.bounds.is_some()
    }

    pub(crate) fn pan_by_pixels(&mut self, dx: f32, dy: f32, width: f32, height: f32) {
        if valid_viewport(width, height) && dx.is_finite() && dy.is_finite() {
            self.pan_x += 2.0 * (dx / width);
            self.pan_y -= 2.0 * (dy / height);
        }
    }

    pub(crate) fn zoom_at(&mut self, x: f32, y: f32, width: f32, height: f32, factor: f32) {
        if !valid_viewport(width, height)
            || !x.is_finite()
            || !y.is_finite()
            || !factor.is_finite()
            || factor <= 0.0
        {
            return;
        }
        let zoom = (self.zoom * factor).clamp(0.1, 20.0);
        if zoom != self.zoom {
            // Scale around the cursor in clip space using the zoom actually applied.
            let ratio = zoom / self.zoom;
            let x = 2.0 * (x / width) - 1.0;
            let y = 1.0 - 2.0 * (y / height);
            self.pan_x = x + (self.pan_x - x) * ratio;
            self.pan_y = y + (self.pan_y - y) * ratio;
            self.zoom = zoom;
        }
    }

    pub(crate) fn reset(&mut self) {
        self.pan_x = 0.0;
        self.pan_y = 0.0;
        self.zoom = 1.0;
    }

    /// Returns the column-major world-to-clip matrix used by the renderer.
    pub(crate) fn matrix(&self, width: f32, height: f32) -> [[f32; 4]; 4] {
        let identity = [
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ];
        let Some(bounds) = self.bounds.filter(|_| valid_viewport(width, height)) else {
            return identity;
        };
        let [min_x, min_y, max_x, max_y] = bounds.map(f64::from);
        let (width, height) = (f64::from(width), f64::from(height));
        let units_per_pixel = ((max_x - min_x) / width).max((max_y - min_y) / height);
        let units_per_pixel = if units_per_pixel > 0.0 {
            units_per_pixel
        } else {
            1.0 / width.min(height)
        };
        let scale = (0.90 * 2.0) * f64::from(self.zoom) / units_per_pixel;
        let sx = scale / width;
        let sy = scale / height;
        let x = f64::from(self.pan_x) - 0.5 * (min_x + max_x) * sx;
        let y = f64::from(self.pan_y) - 0.5 * (min_y + max_y) * sy;
        let [sx, sy, x, y] = [sx, sy, x, y].map(|value| value as f32);
        if [sx, sy, x, y].into_iter().all(f32::is_finite) {
            [
                [sx, 0.0, 0.0, 0.0],
                [0.0, sy, 0.0, 0.0],
                [0.0, 0.0, 1.0, 0.0],
                [x, y, 0.0, 1.0],
            ]
        } else {
            identity
        }
    }
}

fn valid_viewport(width: f32, height: f32) -> bool {
    width.is_finite() && height.is_finite() && width > 0.0 && height > 0.0
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum SkeletonFormat {
    Json,
    Binary,
}

impl SkeletonFormat {
    pub(crate) fn from_url(url: &str) -> Option<Self> {
        Self::from_path(url.split(['?', '#']).next()?)
    }

    fn from_path(path: &str) -> Option<Self> {
        let extension = local_extension(path)?;
        if extension.eq_ignore_ascii_case("json") {
            Some(Self::Json)
        } else if extension.eq_ignore_ascii_case("skel") {
            Some(Self::Binary)
        } else {
            None
        }
    }
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) struct LocalSelection {
    pub(crate) skeleton: usize,
    pub(crate) format: SkeletonFormat,
    pub(crate) atlas: usize,
}

impl LocalSelection {
    pub(crate) fn select(paths: &[String]) -> Result<Self, String> {
        let mut binary = Vec::new();
        let mut json = Vec::new();
        let mut atlases = Vec::new();
        for (index, path) in paths.iter().enumerate() {
            match SkeletonFormat::from_path(path) {
                Some(SkeletonFormat::Binary) => binary.push(index),
                Some(SkeletonFormat::Json) => json.push(index),
                None if has_extension(path, "atlas") => atlases.push(index),
                None => {}
            }
        }
        let (skeleton, format) = match (binary.as_slice(), json.as_slice()) {
            ([index], _) => (*index, SkeletonFormat::Binary),
            ([], [index]) => (*index, SkeletonFormat::Json),
            ([], []) => {
                return Err("No skeleton selected. Add a .skel or .json file.".into());
            }
            _ => return Err("Multiple skeletons selected. Choose one .skel or .json file.".into()),
        };
        let atlas = match atlases.as_slice() {
            [index] => *index,
            [] => return Err("No atlas selected. Add the skeleton's .atlas file.".into()),
            _ => return Err("Multiple atlases selected. Choose one .atlas file.".into()),
        };
        Ok(Self {
            skeleton,
            format,
            atlas,
        })
    }

    /// Finds the selected PNG for each texture page, in atlas order.
    pub(crate) fn match_pages(
        &self,
        paths: &[String],
        atlas: &Atlas,
    ) -> Result<Vec<usize>, String> {
        let atlas_path = normalize_local_path(&paths[self.atlas]);
        let atlas_dir = atlas_path.rsplit_once('/').map(|(dir, _)| dir);
        let mut by_path = PngIndex::default();
        let mut by_name = PngIndex::default();
        for (index, file) in paths
            .iter()
            .enumerate()
            .filter(|(_, path)| has_extension(path, "png"))
        {
            let path = normalize_local_path(file);
            by_name.insert(local_basename(&path).to_owned(), index);
            by_path.insert(path, index);
        }
        let mut indices = Vec::with_capacity(atlas.pages().len());
        let mut missing = Vec::new();
        for page in atlas.pages() {
            let page_path = &page.texture_path;
            let path = normalize_local_path(page_path);
            let relative = atlas_dir.map(|dir| normalize_local_path(&format!("{dir}/{page_path}")));
            let mut candidates = relative.as_deref().into_iter().chain([path.as_str()]);
            let name = local_basename(&path);
            let matched = candidates
                .clone()
                .find_map(|path| by_path.exact.get(path))
                .or_else(|| candidates.find_map(|path| by_path.folded.get(&path.to_lowercase())))
                .or_else(|| by_name.exact.get(name))
                .or_else(|| by_name.folded.get(&name.to_lowercase()));
            match matched {
                Some(PngMatch::Unique(index)) => indices.push(*index),
                Some(PngMatch::Ambiguous) => {
                    return Err(format!(
                        "Multiple PNG files match atlas page {page_path:?}. Choose only the matching PNG."
                    ));
                }
                None => missing.push(page_path),
            }
        }
        if missing.is_empty() {
            return Ok(indices);
        }
        let mut names = missing
            .iter()
            .take(4)
            .map(|name| format!("{name:?}"))
            .collect::<Vec<_>>()
            .join(", ");
        if missing.len() > 4 {
            names.push_str(&format!(" and {} more", missing.len() - 4));
        }
        Err(format!(
            "Missing atlas page PNGs ({names}). Include all PNG files named in the atlas."
        ))
    }
}

#[derive(Clone, Copy)]
enum PngMatch {
    Unique(usize),
    Ambiguous,
}

#[derive(Default)]
struct PngIndex {
    exact: HashMap<String, PngMatch>,
    folded: HashMap<String, PngMatch>,
}

impl PngIndex {
    fn insert(&mut self, key: String, index: usize) {
        let folded = key.to_lowercase();
        for (map, key) in [(&mut self.exact, key), (&mut self.folded, folded)] {
            map.entry(key)
                .and_modify(|entry| *entry = PngMatch::Ambiguous)
                .or_insert(PngMatch::Unique(index));
        }
    }
}

fn normalize_local_path(path: &str) -> String {
    let mut parts = Vec::new();
    for part in path.split(['/', '\\']) {
        match part {
            "" | "." => {}
            ".." if parts.last().is_some_and(|last| *last != "..") => {
                parts.pop();
            }
            _ => parts.push(part),
        }
    }
    parts.join("/")
}

fn local_basename(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

fn local_extension(path: &str) -> Option<&str> {
    local_basename(path).rsplit_once('.').map(|(_, ext)| ext)
}

fn has_extension(path: &str, ext: &str) -> bool {
    local_extension(path).is_some_and(|value| value.eq_ignore_ascii_case(ext))
}

#[derive(Debug, Deserialize)]
pub(crate) struct Manifest {
    version: u32,
    #[serde(default)]
    base: Option<String>,
    pub(crate) examples: Vec<ManifestExample>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct ManifestExample {
    pub(crate) name: String,
    skeleton: String,
    atlas: String,
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) enum ExampleSource {
    Bundled(BundledExample),
    Export {
        name: String,
        skeleton: String,
        atlas: String,
    },
}

pub(crate) fn query_param<'a>(search: &'a str, key: &str) -> Option<&'a str> {
    search.trim_start_matches('?').split('&').find_map(|pair| {
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        (name == key).then_some(value)
    })
}

pub(crate) fn select_example(
    manifest: Option<&Manifest>,
    requested: Option<&str>,
) -> Result<ExampleSource, String> {
    match requested {
        None => Ok(ExampleSource::Bundled(BundledExample::DEFAULT)),
        Some(name) => {
            if let Some(bundled) = BundledExample::from_name(name) {
                return Ok(ExampleSource::Bundled(bundled));
            }
            let manifest = manifest.ok_or_else(|| {
                format!("Cannot load example {name:?}: the example manifest is unavailable.")
            })?;
            let entry = manifest
                .find(name)
                .ok_or_else(|| format!("Unknown example {name:?}."))?;
            let (skeleton, atlas) = manifest.urls(entry);
            Ok(ExampleSource::Export {
                name: entry.name.clone(),
                skeleton,
                atlas,
            })
        }
    }
}

impl Manifest {
    pub(crate) fn parse(text: &str) -> Result<Self, String> {
        let manifest: Self =
            serde_json::from_str(text).map_err(|e| format!("Parse example manifest: {e}"))?;
        if manifest.version != 1 {
            return Err(format!(
                "Unsupported example manifest version {}",
                manifest.version
            ));
        }
        let mut names = HashSet::new();
        for entry in &manifest.examples {
            if BundledExample::from_name(&entry.name).is_some() {
                return Err(format!(
                    "Example name {:?} is reserved for a bundled showcase",
                    entry.name
                ));
            }
            if entry.name.trim().is_empty() || !names.insert(&entry.name) {
                return Err(format!("Empty or duplicate example name {:?}", entry.name));
            }
            if SkeletonFormat::from_url(&entry.skeleton).is_none() || entry.atlas.trim().is_empty()
            {
                return Err(format!(
                    "Example {:?} requires a JSON or SKEL skeleton and an atlas",
                    entry.name
                ));
            }
        }
        Ok(manifest)
    }

    pub(crate) fn find(&self, name: &str) -> Option<&ManifestExample> {
        self.examples.iter().find(|entry| entry.name == name)
    }

    pub(crate) fn urls(&self, entry: &ManifestExample) -> (String, String) {
        let base = self
            .base
            .as_deref()
            .unwrap_or("assets/spine-runtimes")
            .trim_end_matches('/');
        let url = |path: &str| {
            if base.is_empty() {
                path.to_owned()
            } else {
                format!("{base}/{path}")
            }
        };
        (url(&entry.skeleton), url(&entry.atlas))
    }
}

#[cfg(test)]
mod tests {
    use std::future::Future;
    use std::task::{Context, Poll, Waker};

    use spine2d::{
        AnimationState, AnimationStateData, LoadLimits, Physics, Skeleton, SkeletonData,
    };

    use super::*;

    #[test]
    fn incomplete_atlas_upload_fails_even_after_a_successful_page() {
        let atlas = atlas_with_pages(&["a.png", "b.png"]);
        assert!(upload_pages(&atlas, &[true], |_, _| Some(())).is_err());
        let error = upload_pages(&atlas, &[true, false], |_, ok| ok.then_some(())).unwrap_err();
        assert!(error.contains("b.png"));
        upload_pages(&atlas, &[true, true], |_, ok| ok.then_some(())).unwrap();
    }

    #[test]
    fn demo_atlas_has_one_page_and_region() {
        let atlas = Atlas::parse(DEMO_ATLAS).expect("parse demo atlas");
        assert_eq!(atlas.pages().len(), 1);
        assert_eq!(atlas.pages()[0].texture_path, "page.png");
        assert_eq!(atlas.regions().len(), 1);
        assert_eq!(atlas.find_region("mesh0").unwrap().page(), 0);
    }

    #[test]
    fn demo_spin_changes_root_rotation() {
        let limits = LoadLimits::default();
        let data = SkeletonData::from_json_str_with_limits(DEMO_SKELETON_JSON, 1.0, limits)
            .expect("parse demo skeleton");
        let mut skeleton = Skeleton::new(data.clone());
        let mut state = AnimationState::new(AnimationStateData::new(data));
        state
            .set_animation(0, "spin", true)
            .expect("select demo animation");
        state.update(0.25);
        assert!(state.apply(&mut skeleton));
        skeleton.update(0.25);
        skeleton.update_world_transform(Physics::Update);
        let rotation = skeleton.bones()[0].rotation();
        assert!(
            rotation.abs() > 1.0,
            "spin left root rotation at {rotation}"
        );
    }

    #[test]
    fn webgpu_success_stops_and_each_initialization_failure_falls_back_to_webgl2() {
        for fail_at in [None, Some("adapter"), Some("surface"), Some("device")] {
            let mut attempts = Vec::new();
            let outcome = std::pin::pin!(connect_with_fallback(Backend::WebGpu, async |backend| {
                attempts.push(backend);
                match (backend, fail_at) {
                    (Backend::WebGpu, Some(stage)) => Err(stage),
                    _ => Ok(backend),
                }
            }))
            .poll(&mut Context::from_waker(Waker::noop()));
            if fail_at.is_some() {
                assert_eq!(outcome, Poll::Ready(Ok(Backend::WebGl2)));
                assert_eq!(attempts, [Backend::WebGpu, Backend::WebGl2]);
            } else {
                assert_eq!(outcome, Poll::Ready(Ok(Backend::WebGpu)));
                assert_eq!(attempts, [Backend::WebGpu]);
            }
        }
    }

    #[test]
    fn backend_failures_end_after_webgl2_fails() {
        let mut attempts = Vec::new();
        let outcome = std::pin::pin!(connect_with_fallback(Backend::WebGpu, async |backend| {
            attempts.push(backend);
            Err::<(), _>(backend)
        }))
        .poll(&mut Context::from_waker(Waker::noop()));
        assert_eq!(outcome, Poll::Ready(Err(Backend::WebGl2)));
        assert_eq!(attempts, [Backend::WebGpu, Backend::WebGl2]);
    }

    #[test]
    fn only_the_latest_load_can_publish() {
        let mut generation = LoadGeneration::default();
        let slow = generation.begin();
        let fast = generation.begin();
        assert!(fast > slow);
        assert!(generation.is_current(fast));
        assert!(!generation.is_current(slow));
        let reselect_slow = generation.begin();
        assert!(generation.is_current(reselect_slow));
        assert!(!generation.is_current(fast));
    }

    #[test]
    fn canvas_backing_size_honors_dpr_aspect_and_limit() {
        assert_eq!(canvas_size(640, 480, 1.5, 2048), Some((960, 720)));
        assert_eq!(canvas_size(3200, 1600, 3.0, 2048), Some((2048, 1024)));
        assert_eq!(canvas_size(1, i32::MAX, f64::MAX, 4096), Some((1, 4096)));
        assert_eq!(canvas_size(20, 10, f64::NAN, 32), Some((20, 10)));
        assert_eq!(canvas_size(0, 100, 2.0, 4096), None);
        assert_eq!(canvas_size(100, 0, 2.0, 4096), None);
    }

    fn file_paths(paths: &[&str]) -> Vec<String> {
        paths.iter().map(|path| (*path).to_owned()).collect()
    }

    fn atlas_with_pages(paths: &[&str]) -> Atlas {
        let text = paths
            .iter()
            .map(|path| format!("{path}\nsize: 16, 16\n"))
            .collect::<Vec<_>>()
            .join("\n");
        Atlas::parse(&text).expect("parse test atlas")
    }

    #[test]
    fn local_selection_uses_the_only_skeleton_or_prefers_skel() {
        assert_eq!(
            LocalSelection::select(&file_paths(&["hero#1.JSON", "hero.ATLAS", "hero.png"])),
            Ok(LocalSelection {
                skeleton: 0,
                format: SkeletonFormat::Json,
                atlas: 1,
            })
        );
        assert_eq!(
            LocalSelection::select(&file_paths(&["hero.json", "hero.atlas", "hero.SKEL"])),
            Ok(LocalSelection {
                skeleton: 2,
                format: SkeletonFormat::Binary,
                atlas: 1,
            })
        );
    }

    #[test]
    fn local_selection_reports_missing_and_ambiguous_inputs() {
        for (paths, expected) in [
            (&["hero.atlas", "hero.png"][..], "No skeleton selected"),
            (&["hero.skel", "hero.png"], "No atlas selected"),
            (
                &["hero.json", "other.json", "hero.atlas"],
                "Multiple skeletons",
            ),
            (
                &["hero.skel", "other.SKEL", "hero.atlas"],
                "Multiple skeletons",
            ),
            (
                &["hero.skel", "hero.atlas", "other.ATLAS"],
                "Multiple atlases",
            ),
        ] {
            let error = LocalSelection::select(&file_paths(paths)).unwrap_err();
            assert!(error.contains(expected), "{error}");
        }
    }

    #[test]
    fn local_pages_match_normalized_paths_and_case_insensitive_fallbacks_in_atlas_order() {
        let paths = file_paths(&[
            "export/hero.skel",
            "export/hero.atlas",
            "head.PNG",
            "elsewhere/body.png",
            "export/textures/body.png",
            "elsewhere/HAT.png",
            "shared/emblem.png",
            "unrelated/glow.png",
            "Textures/GLOW.PNG",
        ]);
        let atlas = atlas_with_pages(&[
            r".\textures\unused\..\body.png",
            "Textures/glow.png",
            "./art/Hat.png",
            "diff/head.png",
            "../shared/emblem.png",
        ]);
        let selection = LocalSelection::select(&paths).unwrap();
        assert_eq!(
            selection.match_pages(&paths, &atlas),
            Ok(vec![4, 8, 5, 2, 6])
        );
    }

    #[test]
    fn local_pages_prefer_exact_case_and_report_ambiguous_filenames() {
        let paths = file_paths(&["hero.json", "hero.atlas", "a/page.PNG", "b/Page.png"]);
        let selection = LocalSelection::select(&paths).unwrap();
        assert_eq!(
            selection.match_pages(&paths, &atlas_with_pages(&["Page.png"])),
            Ok(vec![3])
        );
        let error = selection
            .match_pages(&paths, &atlas_with_pages(&["textures/page.png"]))
            .unwrap_err();
        assert!(error.contains("Multiple PNG files match atlas page \"textures/page.png\""));

        let paths = file_paths(&["hero.json", "hero.atlas", "page.png", "page.png"]);
        let selection = LocalSelection::select(&paths).unwrap();
        assert!(
            selection
                .match_pages(&paths, &atlas_with_pages(&["page.png"]))
                .is_err()
        );
    }

    #[test]
    fn local_pages_report_every_missing_texture_for_small_atlases() {
        let paths = file_paths(&["hero.json", "hero.atlas", "body.png", "hat.webp"]);
        let selection = LocalSelection::select(&paths).unwrap();
        let error = selection
            .match_pages(
                &paths,
                &atlas_with_pages(&["body.png", "hat.png", "pack/shoes.png"]),
            )
            .unwrap_err();
        assert!(error.contains("Missing atlas page PNGs"));
        assert!(error.contains("\"hat.png\", \"pack/shoes.png\""));
        assert!(!error.contains("body.png"));
    }

    fn project(matrix: [[f32; 4]; 4], x: f32, y: f32) -> [f32; 2] {
        [
            matrix[0][0] * x + matrix[3][0],
            matrix[1][1] * y + matrix[3][1],
        ]
    }

    fn assert_position(actual: [f32; 2], expected: [f32; 2]) {
        for (actual, expected) in actual.into_iter().zip(expected) {
            assert!((actual - expected).abs() < 1e-5, "{actual} != {expected}");
        }
    }

    #[test]
    fn camera_fits_and_centers_in_both_viewport_orientations() {
        let mut camera = CameraView::default();
        camera.fit_bounds(Some([10.0, 20.0, 210.0, 120.0]));
        for (width, height, corner) in
            [(800.0, 300.0, [0.675, 0.9]), (300.0, 800.0, [0.9, 0.16875])]
        {
            let matrix = camera.matrix(width, height);
            assert_position(project(matrix, 110.0, 70.0), [0.0, 0.0]);
            assert_position(project(matrix, 210.0, 120.0), corner);
            assert_position(project(matrix, 10.0, 20.0), corner.map(|axis| -axis));
        }
        camera.fit_bounds(Some([0.0, 0.0, 0.5, 0.25]));
        assert_position(project(camera.matrix(800.0, 400.0), 0.5, 0.25), [0.9, 0.9]);
    }

    #[test]
    fn camera_pans_in_css_pixels_and_reset_restores_the_fit_matrix() {
        let mut camera = CameraView::default();
        camera.fit_bounds(Some([-100.0, -50.0, 100.0, 50.0]));
        let fitted = camera.matrix(800.0, 400.0);
        camera.pan_by_pixels(80.0, 20.0, 800.0, 400.0);
        assert_position(project(camera.matrix(1600.0, 800.0), 0.0, 0.0), [0.2, -0.1]);
        camera.zoom_at(400.0, 200.0, 800.0, 400.0, 2.0);
        assert_position(project(camera.matrix(800.0, 400.0), 0.0, 0.0), [0.4, -0.2]);
        camera.reset();
        assert_eq!(camera.matrix(800.0, 400.0), fitted);
    }

    #[test]
    fn camera_zoom_preserves_cursor_anchor_at_both_limits() {
        let mut camera = CameraView::default();
        camera.fit_bounds(Some([-90.0, -45.0, 90.0, 45.0]));
        camera.pan_by_pixels(40.0, 20.0, 800.0, 400.0);
        let anchor = [0.3, -0.2];
        let world = [20.0, -5.0];
        assert_position(
            project(camera.matrix(800.0, 400.0), world[0], world[1]),
            anchor,
        );
        for (factor, zoom) in [
            (2.0, 2.0),
            (1000.0, 20.0),
            (2.0, 20.0),
            (0.0001, 0.1),
            (0.5, 0.1),
        ] {
            camera.zoom_at(520.0, 240.0, 800.0, 400.0, factor);
            assert_eq!(camera.zoom, zoom);
            assert_position(
                project(camera.matrix(800.0, 400.0), world[0], world[1]),
                anchor,
            );
        }
    }

    #[test]
    fn camera_handles_degenerate_bounds_and_ignores_invalid_gestures() {
        let mut camera = CameraView::default();
        assert!(!camera.has_bounds());
        let identity = camera.matrix(800.0, 600.0);
        camera.fit_bounds(Some([3.0, 4.0, 3.0, 4.0]));
        assert!(camera.has_bounds());
        let fitted = camera.matrix(800.0, 600.0);
        assert_position(project(fitted, 3.0, 4.0), [0.0, 0.0]);
        camera.pan_by_pixels(10.0, 10.0, 0.0, 600.0);
        camera.pan_by_pixels(10.0, f32::INFINITY, 800.0, 600.0);
        for factor in [0.0, -1.0, f32::NAN, f32::INFINITY] {
            camera.zoom_at(10.0, 10.0, 800.0, 600.0, factor);
        }
        assert_eq!(camera.matrix(800.0, 600.0), fitted);
        assert_eq!(camera.matrix(800.0, 0.0), identity);
        camera.fit_bounds(Some([f32::NAN, 0.0, 2.0, 2.0]));
        assert!(!camera.has_bounds());
        assert_eq!(camera.matrix(800.0, 600.0), identity);
    }

    #[test]
    fn manifest_parses_json_and_binary_paths() {
        let manifest = Manifest::parse(
            r#"{"version":1,"base":"exports/","examples":[
            {"name":"hero","skeleton":"hero.JSON","atlas":"hero.atlas"},
            {"name":"villain","skeleton":"villain.skel?v=1","atlas":"villain.atlas"}
        ]}"#,
        )
        .unwrap();
        let entry = manifest.find("villain").unwrap();
        assert_eq!(
            manifest.urls(entry),
            (
                "exports/villain.skel?v=1".into(),
                "exports/villain.atlas".into()
            )
        );
        assert_eq!(
            SkeletonFormat::from_url(&entry.skeleton),
            Some(SkeletonFormat::Binary)
        );
        assert_eq!(
            SkeletonFormat::from_url(&manifest.examples[0].skeleton),
            Some(SkeletonFormat::Json)
        );
        assert!(manifest.find("unknown").is_none());
        let default_base = Manifest::parse(r#"{"version":1,"examples":[{"name":"hero","skeleton":"hero.json","atlas":"hero.atlas"}]}"#).unwrap();
        assert_eq!(
            default_base.urls(&default_base.examples[0]).0,
            "assets/spine-runtimes/hero.json"
        );
    }

    #[test]
    fn url_selects_the_bundled_examples_unless_an_export_is_requested() {
        let manifest = Manifest::parse(
            r#"{"version":1,"base":"exports","examples":[
            {"name":"hero","skeleton":"hero.json","atlas":"hero.atlas"}
        ]}"#,
        )
        .unwrap();
        let select = |search| select_example(Some(&manifest), query_param(search, "example"));
        assert_eq!(
            select("").unwrap(),
            ExampleSource::Bundled(BundledExample::AstralMage)
        );
        assert_eq!(
            select("?anim=cast").unwrap(),
            ExampleSource::Bundled(BundledExample::AstralMage)
        );
        assert_eq!(
            select("?example=astral-mage").unwrap(),
            ExampleSource::Bundled(BundledExample::AstralMage)
        );
        assert_eq!(
            select("?example=arcane-lantern").unwrap(),
            ExampleSource::Bundled(BundledExample::ArcaneLantern)
        );
        assert_eq!(
            select("?example=demo").unwrap(),
            ExampleSource::Bundled(BundledExample::Demo)
        );
        assert_eq!(
            select("?anim=idle&example=hero").unwrap(),
            ExampleSource::Export {
                name: "hero".into(),
                skeleton: "exports/hero.json".into(),
                atlas: "exports/hero.atlas".into(),
            }
        );
        assert_eq!(
            select("?example=typo").unwrap_err(),
            "Unknown example \"typo\"."
        );
        assert!(select("?example").is_err());
        assert!(
            select_example(None, Some("hero"))
                .unwrap_err()
                .contains("manifest is unavailable")
        );
        assert_eq!(
            select_example(None, None).unwrap(),
            ExampleSource::Bundled(BundledExample::AstralMage)
        );
    }

    #[test]
    fn bundled_showcase_examples_validate_and_render() {
        use spine2d::{DrawList, SkeletonRenderer};

        let limits = LoadLimits::default();
        for example in BundledExample::ALL {
            assert!(!example.label().is_empty());
            let atlas = Atlas::parse_with_limits(example.atlas_text(), &limits)
                .unwrap_or_else(|e| panic!("parse atlas for {}: {e}", example.name()));
            let data =
                SkeletonData::from_json_str_with_limits(example.skeleton_json(), 1.0, limits)
                    .unwrap_or_else(|e| panic!("parse skeleton for {}: {e}", example.name()));
            data.validate()
                .unwrap_or_else(|e| panic!("validate {}: {e}", example.name()));
            assert!(
                !data.animations().is_empty(),
                "{} must define animations",
                example.name()
            );
            let mut skeleton = Skeleton::new(data.clone());
            let mut state = AnimationState::new(AnimationStateData::new(data.clone()));
            let mut renderer = SkeletonRenderer::new();
            let mut draws = DrawList::new();
            for animation in data.animations() {
                state.set_animation(0, animation.name(), true).unwrap();
                for _ in 0..6 {
                    state.update(1.0 / 30.0);
                    assert!(state.apply(&mut skeleton));
                    skeleton.update(1.0 / 30.0);
                    skeleton.update_world_transform(Physics::Update);
                }
                renderer.render(&skeleton, Some(&atlas), &mut draws);
                assert!(
                    !draws.draws.is_empty() && !draws.indices.is_empty(),
                    "{} (anim {}) produced empty draw list",
                    example.name(),
                    animation.name()
                );
            }
            for skin in data.skins() {
                skeleton.set_skin(skin.name()).unwrap_or_else(|e| {
                    panic!("set skin {} on {}: {e}", skin.name(), example.name())
                });
                skeleton.setup_pose_slots();
                skeleton.update_world_transform(Physics::Update);
                renderer.render(&skeleton, Some(&atlas), &mut draws);
                assert!(
                    !draws.draws.is_empty() && !draws.indices.is_empty(),
                    "{} (skin {}) produced empty draw list",
                    example.name(),
                    skin.name()
                );
            }
        }
    }

    #[test]
    fn manifest_rejects_bad_version_extensions_and_duplicate_names() {
        assert!(Manifest::parse(r#"{"version":2,"examples":[]}"#).is_err());
        assert!(
            Manifest::parse(
                r#"{"version":1,"examples":[{"name":"a","skeleton":"a.png","atlas":"a.atlas"}]}"#
            )
            .is_err()
        );
        for reserved in ["astral-mage", "arcane-lantern", "demo"] {
            assert!(
                Manifest::parse(&format!(
                    r#"{{"version":1,"examples":[{{"name":"{reserved}","skeleton":"a.json","atlas":"a.atlas"}}]}}"#
                ))
                .is_err()
            );
        }
        assert!(
            Manifest::parse(
                r#"{"version":1,"examples":[
            {"name":"a","skeleton":"a.json","atlas":"a.atlas"},
            {"name":"a","skeleton":"b.skel","atlas":"b.atlas"}
        ]}"#
            )
            .is_err()
        );
    }
}
