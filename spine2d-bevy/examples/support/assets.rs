use std::{
    env, fs,
    path::{Path, PathBuf},
};

use bevy::prelude::AssetServer;
use serde::Deserialize;
use spine2d_bevy::Spine;

const WORKSPACE_ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/..");
const IMPORT_ROOT: &str = "assets/spine-runtimes";
pub(super) const DEMO_NAME: &str = "Bundled demo";

pub(super) struct Catalog {
    pub root: PathBuf,
    pub examples: Vec<Example>,
}

#[derive(Deserialize)]
pub(super) struct Example {
    pub name: String,
    pub skeleton: PathBuf,
    pub atlas: PathBuf,
}

impl Example {
    pub fn load(&self, assets: &AssetServer) -> Spine {
        Spine::new(
            assets.load(self.skeleton.clone()),
            assets.load(self.atlas.clone()),
        )
    }
}

#[derive(Deserialize)]
struct WebManifest {
    base: Option<PathBuf>,
    examples: Vec<Example>,
}

pub(super) fn catalogs() -> impl Iterator<Item = Catalog> {
    let upstream = env::var_os("SPINE2D_UPSTREAM_EXAMPLES_DIR")
        .filter(|dir| !dir.is_empty())
        .and_then(|dir| std::path::absolute(dir).ok());
    catalogs_in(Path::new(WORKSPACE_ROOT), upstream)
}

fn catalogs_in(workspace: &Path, upstream: Option<PathBuf>) -> impl Iterator<Item = Catalog> {
    let upstream_roots = upstream
        .into_iter()
        .chain([workspace.join("repo-ref/spine-runtimes/examples")]);
    std::iter::once_with(|| manifest_catalog(workspace))
        .chain(upstream_roots.map(scan_catalog))
        .flatten()
        .chain(std::iter::once_with(bundled_catalog))
}

fn manifest_catalog(workspace: &Path) -> Option<Catalog> {
    let text = fs::read_to_string(workspace.join(IMPORT_ROOT).join("web_manifest.json")).ok()?;
    let manifest = serde_json::from_str::<WebManifest>(&text).ok()?;
    let root = workspace.join(manifest.base.unwrap_or_else(|| IMPORT_ROOT.into()));
    let mut examples = manifest.examples;
    examples
        .retain(|entry| root.join(&entry.skeleton).is_file() && root.join(&entry.atlas).is_file());
    (!examples.is_empty()).then_some(Catalog { root, examples })
}

fn scan_catalog(root: PathBuf) -> Option<Catalog> {
    let mut examples: Vec<_> = fs::read_dir(&root)
        .ok()?
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let model = Path::new(&name);
            let (skeleton, atlas) = export_pair(&root, &model.join("export"), &name)
                .or_else(|| export_pair(&root, model, &name))?;
            Some(Example {
                name,
                skeleton,
                atlas,
            })
        })
        .collect();
    examples.sort_by(|a, b| {
        (model_priority(&a.name), &a.name).cmp(&(model_priority(&b.name), &b.name))
    });
    (!examples.is_empty()).then_some(Catalog { root, examples })
}

fn model_priority(name: &str) -> u8 {
    match name {
        "spineboy" => 0,
        "tank" => 1,
        "snowglobe" => 2,
        _ => 3,
    }
}

fn export_pair(root: &Path, directory: &Path, name: &str) -> Option<(PathBuf, PathBuf)> {
    let files: Vec<_> = fs::read_dir(root.join(directory))
        .ok()?
        .filter_map(Result::ok)
        .filter(|entry| entry.path().is_file())
        .filter_map(|entry| entry.file_name().into_string().ok())
        .collect();
    let skeleton = pick_file(&files, name, &["-pro.json", "-ess.json", ".json"])?;
    let atlas = pick_file(&files, name, &["-pma.atlas", ".atlas"])?;
    Some((directory.join(skeleton), directory.join(atlas)))
}

fn pick_file<'a>(files: &'a [String], name: &str, suffixes: &[&str]) -> Option<&'a str> {
    suffixes.iter().find_map(|suffix| {
        let preferred = format!("{name}{suffix}");
        files
            .iter()
            .map(String::as_str)
            .filter(|file| file.ends_with(suffix))
            .min_by_key(|file| (*file != preferred, *file))
    })
}

fn bundled_catalog() -> Catalog {
    Catalog {
        root: super::app::DEMO_ROOT.into(),
        examples: vec![Example {
            name: DEMO_NAME.into(),
            skeleton: "demo.json".into(),
            atlas: "demo.atlas".into(),
        }],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovery_without_a_manifest_or_upstream_checkout_uses_the_bundled_pair() {
        let unavailable = Path::new(super::super::app::DEMO_ROOT).join("demo.json");
        let mut catalogs = catalogs_in(&unavailable, None);
        let catalog = catalogs.next().expect("bundled catalog");
        assert_eq!(catalog.examples.len(), 1);
        let demo = &catalog.examples[0];
        assert_eq!(demo.name, DEMO_NAME);
        assert!(catalog.root.join(&demo.skeleton).is_file());
        assert!(catalog.root.join(&demo.atlas).is_file());
        assert!(catalog.root.join("page.png").is_file());
        assert!(catalogs.next().is_none());
    }

    #[test]
    fn discovery_prefers_pro_skeletons_and_pma_atlases() {
        let files = [
            "spineboy.json",
            "spineboy-ess.json",
            "variant-pro.json",
            "spineboy-pro.json",
            "spineboy.atlas",
            "spineboy-pma.atlas",
        ]
        .map(str::to_owned);
        let json = ["-pro.json", "-ess.json", ".json"];
        assert_eq!(
            pick_file(&files, "spineboy", &json),
            Some("spineboy-pro.json")
        );
        assert_eq!(
            pick_file(&files[..2], "spineboy", &json),
            Some("spineboy-ess.json")
        );
        assert_eq!(
            pick_file(&files, "spineboy", &["-pma.atlas", ".atlas"]),
            Some("spineboy-pma.atlas")
        );
    }
}
