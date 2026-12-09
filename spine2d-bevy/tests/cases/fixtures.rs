use bevy::{
    asset::{AssetPlugin, RenderAssetUsages},
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
    time::TimeUpdateStrategy,
};
use spine2d::{Atlas, SkeletonData};
use spine2d_bevy::{Spine2dPlugin, SpineAtlasAsset, SpineRuntime, SpineSkeletonAsset};
use std::time::Duration;

pub const SKELETON: &str = r#"{
  "skeleton": {"spine": "4.3.00"},
  "bones": [{"name": "root"}],
  "slots": [
    {"name": "base", "bone": "root", "attachment": "base", "color": "a0c080c0", "dark": "203040"},
    {"name": "overlay", "bone": "root", "attachment": "overlay"},
    {"name": "glow", "bone": "root", "attachment": "glow", "blend": "additive"}
  ],
  "skins": {
    "default": {
      "base": {"base": {"x": 3, "y": 5, "width": 8, "height": 6}},
      "overlay": {"overlay": {"x": 12, "y": 5, "width": 8, "height": 6}},
      "glow": {"glow": {"x": -8, "y": 5, "width": 8, "height": 6}}
    },
    "alternate": {
      "base": {"base": {"x": 30, "y": 5, "width": 8, "height": 6}}
    }
  },
  "events": {"hit": {"int": 7, "string": "setup"}},
  "animations": {
    "first": {
      "bones": {"root": {"translate": [{}, {"time": 1, "x": 10}]}},
      "events": [{"time": 0.1, "name": "hit", "string": "impact"}]
    },
    "second": {"bones": {"root": {"translate": [{"x": 20}, {"time": 1, "x": 20}]}}},
    "hide": {"slots": {"overlay": {"attachment": [{"name": null}]}, "glow": {"attachment": [{"name": null}]}}},
    "show": {"slots": {"overlay": {"attachment": [{"name": "overlay"}]}, "glow": {"attachment": [{"name": "glow"}]}}}
  }
}"#;

// Two pages share a texture, but have distinct sampling state. The second page deliberately
// omits its size, which must be resolved from its image.
pub const ATLAS: &str = "sheet.png\nsize: 4,4\nfilter: Nearest,Nearest\npma: false\n\
base\nbounds: 0,0,2,2\nglow\nbounds: 2,0,2,2\n\n\
sheet.png\nfilter: Linear,Linear\nrepeat: x\npma: false\n\
overlay\nbounds: 0,0,2,2\n";

pub fn app() -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        TransformPlugin,
        AssetPlugin::default(),
        Spine2dPlugin::default(),
    ))
    .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
    app.finish();
    app.cleanup();
    app
}

pub fn skeleton_asset() -> SpineSkeletonAsset {
    SpineSkeletonAsset::new(SkeletonData::from_json_str(SKELETON).unwrap())
}

pub fn atlas_asset(image: &Handle<Image>) -> SpineAtlasAsset {
    SpineAtlasAsset::new(
        ATLAS.parse::<Atlas>().unwrap(),
        vec![image.clone(), image.clone()],
    )
    .unwrap()
}

pub fn image(size: u32) -> Image {
    Image::new_fill(
        Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        &[180, 100, 40, 255],
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    )
}

pub struct Handles {
    pub skeleton: Handle<SpineSkeletonAsset>,
    pub atlas: Handle<SpineAtlasAsset>,
    pub image: Handle<Image>,
}

pub fn assets(app: &mut App, image_loaded: bool) -> Handles {
    let world = app.world_mut();
    let image_handle = if image_loaded {
        world.resource_mut::<Assets<Image>>().add(image(4))
    } else {
        world.resource::<Assets<Image>>().reserve_handle()
    };
    let skeleton = world
        .resource_mut::<Assets<SpineSkeletonAsset>>()
        .add(skeleton_asset());
    let atlas = world
        .resource_mut::<Assets<SpineAtlasAsset>>()
        .add(atlas_asset(&image_handle));
    Handles {
        skeleton,
        atlas,
        image: image_handle,
    }
}

pub fn step(app: &mut App, seconds: f64) {
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(
        seconds,
    )));
    app.update();
}

pub fn runtime(app: &App, entity: Entity) -> &SpineRuntime {
    app.world().get::<SpineRuntime>(entity).unwrap()
}

pub fn children(app: &App, entity: Entity) -> Vec<Entity> {
    app.world()
        .get::<Children>(entity)
        .map_or_else(Vec::new, |children| {
            children
                .iter()
                .filter(|child| app.world().get::<Mesh2d>(*child).is_some())
                .collect()
        })
}

pub fn approx(actual: f32, expected: f32) {
    assert!((actual - expected).abs() <= 1e-4, "{actual} != {expected}");
}
