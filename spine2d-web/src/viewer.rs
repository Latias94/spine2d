//! Platform-independent backend, example selection, and canvas sizing rules.
//!
//! The browser viewer starts in `Connecting` and moves to `Ready` or `Failed`. In `Ready`,
//! animation frames are scheduled once atlas textures are available. A WebGPU fault restarts
//! the connection with WebGL2. Scene loads use generation tickets so only the current
//! selection can replace the scene and its textures.

use std::collections::HashSet;

use serde::Deserialize;

pub(crate) const DEMO_SKELETON_JSON: &str = include_str!("../assets/demo.json");
pub(crate) const DEMO_ATLAS: &str = include_str!("../assets/demo.atlas");
pub(crate) const DEMO_NAME: &str = "demo";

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

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum SkeletonFormat {
    Json,
    Binary,
}

impl SkeletonFormat {
    pub(crate) fn from_url(url: &str) -> Option<Self> {
        let path = url.split(['?', '#']).next()?;
        let (_, extension) = path.rsplit_once('.')?;
        if extension.eq_ignore_ascii_case("json") {
            Some(Self::Json)
        } else if extension.eq_ignore_ascii_case("skel") {
            Some(Self::Binary)
        } else {
            None
        }
    }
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
    Demo,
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
        None | Some(DEMO_NAME) => Ok(ExampleSource::Demo),
        Some(name) => {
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
            if entry.name == DEMO_NAME {
                return Err(format!(
                    "Example name {DEMO_NAME:?} is reserved for the bundled demo"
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
        AnimationState, AnimationStateData, Atlas, LoadLimits, Physics, Skeleton, SkeletonData,
    };

    use super::*;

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
    fn url_selects_the_bundled_demo_unless_an_export_is_requested() {
        let manifest = Manifest::parse(
            r#"{"version":1,"base":"exports","examples":[
            {"name":"hero","skeleton":"hero.json","atlas":"hero.atlas"}
        ]}"#,
        )
        .unwrap();
        let select = |search| select_example(Some(&manifest), query_param(search, "example"));
        assert_eq!(select("").unwrap(), ExampleSource::Demo);
        assert_eq!(select("?anim=spin").unwrap(), ExampleSource::Demo);
        assert_eq!(select("?example=demo").unwrap(), ExampleSource::Demo);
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
        assert_eq!(select_example(None, None).unwrap(), ExampleSource::Demo);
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
        assert!(Manifest::parse(r#"{"version":1,"examples":[{"name":"demo","skeleton":"a.json","atlas":"a.atlas"}]}"#).is_err());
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
