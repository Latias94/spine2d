//! A small interactive Spine scene with a procedural atlas page.

mod common;

use std::process::ExitCode;

use image::{Rgba, RgbaImage};
use spine2d::{Atlas, LoadLimits, Physics, SkeletonData};

const SKELETON: &str = r#"{
  "skeleton": { "spine": "4.3.00" },
  "bones": [{ "name": "root" }],
  "slots": [{ "name": "quad", "bone": "root", "attachment": "quad" }],
  "skins": [{ "name": "default", "attachments": { "quad": { "quad": { "width": 64, "height": 64 } } } }],
  "animations": { "spin": { "bones": { "root": { "rotate": [{ "value": 0 }, { "time": 2, "value": 360 }] } } } }
}"#;
const ATLAS: &str = "quad.png\nsize: 64,64\nfilter: Nearest,Nearest\nquad\nbounds: 0,0,64,64\n";

fn run() -> Result<(), String> {
    let limits = LoadLimits::default();
    let data = SkeletonData::from_json_str_with_limits(SKELETON, 1.0, limits)
        .map_err(|e| e.to_string())?;
    let atlas = Atlas::parse_with_limits(ATLAS, &limits).map_err(|e| e.to_string())?;
    let pattern = RgbaImage::from_fn(64, 64, |x, y| {
        let blue = if (x / 8 + y / 8) % 2 == 0 { 212 } else { 100 };
        Rgba([(x * 4) as u8, (y * 4) as u8, blue, 255])
    });
    let scene = common::Scene::new(
        data,
        atlas,
        vec![pattern],
        common::Playback {
            animation: Some("spin"),
            animation2: None,
            skin: None,
            physics: Physics::Update,
        },
    )?;
    common::run_window(scene, 768, 640)
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
