//! Render a small articulated Spine 4.3 robot with one procedural atlas page.
//!
//! ```text
//! cargo run -p spine2d-wgpu --example basic --features json
//! ```
//!
//! The inline rig reuses one grayscale region for every part. Slot tints color the
//! panels, and the idle animation rocks the body, swings the arm, and pulses its lamp.
//! `common::Scene` advances the pose and builds a draw list. The window loop uploads
//! that list and draws it with `SpineRenderer`.

mod common;

use std::process::ExitCode;

use image::{Rgba, RgbaImage};
use spine2d::{Atlas, LoadLimits, Physics, SkeletonData};

const SKELETON: &str = r#"{
  "skeleton": { "spine": "4.3.00" },
  "bones": [
    { "name": "root" },
    { "name": "arm", "parent": "root", "x": 36, "y": 5 }
  ],
  "slots": [
    { "name": "left-foot",  "bone": "root", "attachment": "panel", "color": "63ABAFFF", "dark": "254467" },
    { "name": "right-foot", "bone": "root", "attachment": "panel", "color": "63ABAFFF", "dark": "254467" },
    { "name": "arm",        "bone": "arm",  "attachment": "panel", "color": "E9A86DFF", "dark": "8C4558" },
    { "name": "body",       "bone": "root", "attachment": "panel", "color": "72EDCEFF", "dark": "27748B" },
    { "name": "visor",      "bone": "root", "attachment": "panel", "color": "283A59FF" },
    { "name": "left-eye",   "bone": "root", "attachment": "panel", "color": "C6FFF0FF", "dark": "5FCDB9" },
    { "name": "right-eye",  "bone": "root", "attachment": "panel", "color": "C6FFF0FF", "dark": "5FCDB9" },
    { "name": "lamp",       "bone": "arm",  "attachment": "panel", "color": "FFE5A0FF", "dark": "EA7A57" }
  ],
  "skins": [{ "name": "default", "attachments": {
    "left-foot":  { "panel": { "x": -25, "y": -46, "width": 29, "height": 25 } },
    "right-foot": { "panel": { "x":  25, "y": -46, "width": 29, "height": 25 } },
    "arm":        { "panel": { "x":  25, "width": 47, "height": 19 } },
    "body":       { "panel": { "width": 88, "height": 99 } },
    "visor":      { "panel": { "y": 14, "width": 66, "height": 34 } },
    "left-eye":   { "panel": { "x": -15, "y": 15, "width": 10, "height": 14 } },
    "right-eye":  { "panel": { "x":  15, "y": 15, "width": 10, "height": 14 } },
    "lamp":       { "panel": { "x":  51, "width": 23, "height": 23 } }
  } }],
  "animations": { "idle": {
    "bones": {
      "root": { "rotate": [{ "value": -7 }, { "time": 1, "value": 7 }, { "time": 2, "value": -7 }] },
      "arm":  { "rotate": [{ "value": 12 }, { "time": 1, "value": 40 }, { "time": 2, "value": 12 }] }
    },
    "slots": { "lamp": { "rgba2": [
      { "light": "FFE5A0FF", "dark": "EA7A57" },
      { "time": 1, "light": "ECAF63FF", "dark": "A04B5C" },
      { "time": 2, "light": "FFE5A0FF", "dark": "EA7A57" }
    ] } }
  } }
}"#;
const ATLAS: &str = "panel.png\nsize: 128,128\nfilter: Linear,Linear\npanel\nbounds: 0,0,128,128\n";

fn run() -> Result<(), String> {
    let limits = LoadLimits::default();
    let data = SkeletonData::from_json_str_with_limits(SKELETON, 1.0, limits)
        .map_err(|e| e.to_string())?;
    let atlas = Atlas::parse_with_limits(ATLAS, &limits).map_err(|e| e.to_string())?;
    // Rounded alpha edges and a grayscale ramp give the light and dark tints room to blend.
    let panel = RgbaImage::from_fn(128, 128, |x, y| {
        let corner = |coord: u32| ((coord as f32 - 63.5).abs() - 40.0).max(0.0);
        let alpha = (23.5 - corner(x).hypot(corner(y))).clamp(0.0, 1.0);
        let shade = 247 - y as u8;
        Rgba([shade, shade, shade, (alpha * 255.0) as u8])
    });
    let scene = common::Scene::new(
        data,
        atlas,
        vec![panel],
        common::Playback {
            animation: Some("idle"),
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
