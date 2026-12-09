use serde_json::json;
use spine2d::{
    AnimationState, AnimationStateData, ConstraintDataRef, ConstraintRef, Curve, IkConstraintData,
    MixInterpolation, Physics, Skeleton, SkeletonData, Timeline, TrackEntryHandle, UpdateCacheItem,
};
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn print_usage_and_exit() -> ! {
    eprintln!(
        "Usage:\n  pose_dump_scenario <skeleton.(json|skel)> <commands...>\n\nCommands:\n  --set-skin <name|none>\n  --dump-slot-vertices <slotName>\n  --dump-update-cache\n  --dump-animation-data <name>\n  --mix <from> <to> <duration>\n  --set <track> <animation> <loop 0|1>\n  --add <track> <animation> <loop 0|1> <delay>\n  --set-empty <track> <mixDuration>\n  --add-empty <track> <mixDuration> <delay>\n  --entry-alpha <alpha>\n  --entry-event-threshold <threshold>\n  --entry-alpha-attachment-threshold <threshold>\n  --entry-mix-attachment-threshold <threshold>\n  --entry-mix-draw-order-threshold <threshold>\n  --entry-additive <0|1>\n  --entry-mix-interpolation <linear|smooth|slow-fast|fast-slow|circle>\n  --entry-reverse <0|1>\n  --entry-shortest-rotation <0|1>\n  --entry-reset-rotation-directions\n  --physics <none|reset|update|pose>\n  --step <dt>\n"
    );
    std::process::exit(2);
}

fn load_skeleton_data(path: &Path) -> Arc<SkeletonData> {
    let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("");
    if ext.eq_ignore_ascii_case("skel") {
        #[cfg(feature = "binary")]
        {
            let bytes = std::fs::read(path).expect("read skel");
            return SkeletonData::from_skel_bytes(&bytes).expect("parse skel");
        }
        #[cfg(not(feature = "binary"))]
        {
            panic!("Input is .skel but spine2d was built without feature `binary`.");
        }
    }

    let json = std::fs::read_to_string(path).expect("read json");
    SkeletonData::from_json_str(&json).expect("parse json")
}

fn parse_physics(s: &str) -> Option<Physics> {
    match s {
        "none" => Some(Physics::None),
        "reset" => Some(Physics::Reset),
        "update" => Some(Physics::Update),
        "pose" => Some(Physics::Pose),
        _ => None,
    }
}

fn parse_mix_interpolation(s: &str) -> Option<MixInterpolation> {
    match s {
        "linear" => Some(MixInterpolation::Linear),
        "smooth" => Some(MixInterpolation::Smooth),
        "slow-fast" => Some(MixInterpolation::SlowFast),
        "fast-slow" => Some(MixInterpolation::FastSlow),
        "circle" => Some(MixInterpolation::Circle),
        _ => None,
    }
}

fn ik_constraint_data(data: &SkeletonData, data_index: usize) -> Option<&IkConstraintData> {
    data.ik_constraints().get(data_index)
}

fn ik_constraint_name(data: &SkeletonData, data_index: usize) -> String {
    ik_constraint_data(data, data_index)
        .map(|constraint| constraint.name().to_string())
        .unwrap_or_else(|| "<unknown>".to_string())
}

fn runtime_constraint_name(
    skeleton: &Skeleton,
    prefix: &str,
    matches: impl Fn(ConstraintRef<'_>) -> bool,
) -> String {
    let name = skeleton
        .constraints()
        .into_iter()
        .find(|constraint| matches(*constraint))
        .map(|constraint| constraint.data(skeleton).name().to_string())
        .unwrap_or_else(|| "<unknown>".to_string());
    format!("{prefix} {name}")
}

fn update_cache_debug_labels(skeleton: &Skeleton) -> Vec<String> {
    fn bone_name(skeleton: &Skeleton, index: usize) -> &str {
        skeleton
            .data()
            .bones()
            .get(index)
            .map(|b| b.name())
            .unwrap_or("<unknown>")
    }

    skeleton
        .update_cache_items()
        .iter()
        .map(|item| match *item {
            UpdateCacheItem::Bone(index) => format!("bone {}", bone_name(skeleton, index)),
            UpdateCacheItem::Ik(index) => runtime_constraint_name(skeleton, "ik", |constraint| {
                matches!(
                    constraint.data(skeleton),
                    ConstraintDataRef::Ik(i, _) if i == index
                )
            }),
            UpdateCacheItem::Transform(index) => {
                runtime_constraint_name(skeleton, "transform", |constraint| {
                    matches!(
                        constraint.data(skeleton),
                        ConstraintDataRef::Transform(i, _) if i == index
                    )
                })
            }
            UpdateCacheItem::Path(index) => {
                runtime_constraint_name(skeleton, "path", |constraint| {
                    matches!(
                        constraint.data(skeleton),
                        ConstraintDataRef::Path(i, _) if i == index
                    )
                })
            }
            UpdateCacheItem::Physics(index) => skeleton
                .physics_constraints()
                .get(index)
                .map(|constraint| format!("physics {}", constraint.data(skeleton).name()))
                .unwrap_or_else(|| "physics <unknown>".to_string()),
            UpdateCacheItem::Slider(index) => {
                runtime_constraint_name(skeleton, "slider", |constraint| {
                    matches!(
                        constraint.data(skeleton),
                        ConstraintDataRef::Slider(i, _) if i == index
                    )
                })
            }
        })
        .collect()
}

fn bone_timeline_info(
    data: &SkeletonData,
    index: usize,
    timeline: &spine2d::BoneTimeline,
) -> serde_json::Value {
    let (kind, bone_index, frames) = match timeline {
        spine2d::BoneTimeline::Rotate(t) => (
            "Rotate",
            t.bone_index,
            json!(
                t.frames
                    .iter()
                    .map(|frame| {
                        json!({
                            "time": frame.time,
                            "angle": frame.angle,
                            "curve": curve_info(&frame.curve),
                        })
                    })
                    .collect::<Vec<_>>()
            ),
        ),
        spine2d::BoneTimeline::Translate(t) => (
            "Translate",
            t.bone_index,
            json!(
                t.frames
                    .iter()
                    .map(|frame| {
                        json!({
                            "time": frame.time,
                            "x": frame.x,
                            "y": frame.y,
                            "curve": [
                                curve_info(&frame.curve[0]),
                                curve_info(&frame.curve[1]),
                            ],
                        })
                    })
                    .collect::<Vec<_>>()
            ),
        ),
        spine2d::BoneTimeline::TranslateX(t) => (
            "TranslateX",
            t.bone_index,
            json!(
                t.frames
                    .iter()
                    .map(|frame| {
                        json!({
                            "time": frame.time,
                            "value": frame.value,
                            "curve": curve_info(&frame.curve),
                        })
                    })
                    .collect::<Vec<_>>()
            ),
        ),
        spine2d::BoneTimeline::TranslateY(t) => (
            "TranslateY",
            t.bone_index,
            json!(
                t.frames
                    .iter()
                    .map(|frame| {
                        json!({
                            "time": frame.time,
                            "value": frame.value,
                            "curve": curve_info(&frame.curve),
                        })
                    })
                    .collect::<Vec<_>>()
            ),
        ),
        spine2d::BoneTimeline::Scale(t) => (
            "Scale",
            t.bone_index,
            json!(
                t.frames
                    .iter()
                    .map(|frame| {
                        json!({
                            "time": frame.time,
                            "x": frame.x,
                            "y": frame.y,
                            "curve": [
                                curve_info(&frame.curve[0]),
                                curve_info(&frame.curve[1]),
                            ],
                        })
                    })
                    .collect::<Vec<_>>()
            ),
        ),
        spine2d::BoneTimeline::ScaleX(t) => (
            "ScaleX",
            t.bone_index,
            json!(
                t.frames
                    .iter()
                    .map(|frame| {
                        json!({
                            "time": frame.time,
                            "value": frame.value,
                            "curve": curve_info(&frame.curve),
                        })
                    })
                    .collect::<Vec<_>>()
            ),
        ),
        spine2d::BoneTimeline::ScaleY(t) => (
            "ScaleY",
            t.bone_index,
            json!(
                t.frames
                    .iter()
                    .map(|frame| {
                        json!({
                            "time": frame.time,
                            "value": frame.value,
                            "curve": curve_info(&frame.curve),
                        })
                    })
                    .collect::<Vec<_>>()
            ),
        ),
        spine2d::BoneTimeline::Shear(t) => (
            "Shear",
            t.bone_index,
            json!(
                t.frames
                    .iter()
                    .map(|frame| {
                        json!({
                            "time": frame.time,
                            "x": frame.x,
                            "y": frame.y,
                            "curve": [
                                curve_info(&frame.curve[0]),
                                curve_info(&frame.curve[1]),
                            ],
                        })
                    })
                    .collect::<Vec<_>>()
            ),
        ),
        spine2d::BoneTimeline::ShearX(t) => (
            "ShearX",
            t.bone_index,
            json!(
                t.frames
                    .iter()
                    .map(|frame| {
                        json!({
                            "time": frame.time,
                            "value": frame.value,
                            "curve": curve_info(&frame.curve),
                        })
                    })
                    .collect::<Vec<_>>()
            ),
        ),
        spine2d::BoneTimeline::ShearY(t) => (
            "ShearY",
            t.bone_index,
            json!(
                t.frames
                    .iter()
                    .map(|frame| {
                        json!({
                            "time": frame.time,
                            "value": frame.value,
                            "curve": curve_info(&frame.curve),
                        })
                    })
                    .collect::<Vec<_>>()
            ),
        ),
        spine2d::BoneTimeline::Inherit(t) => (
            "Inherit",
            t.bone_index,
            json!(
                t.frames
                    .iter()
                    .map(|frame| {
                        json!({
                            "time": frame.time,
                            "inherit": format!("{:?}", frame.inherit),
                        })
                    })
                    .collect::<Vec<_>>()
            ),
        ),
    };
    json!({
        "index": index,
        "kind": kind,
        "boneIndex": bone_index,
        "boneName": data.bones().get(bone_index).map(|b| b.name()).unwrap_or("<unknown>"),
        "frames": frames,
    })
}

fn curve_info(curve: &Curve) -> serde_json::Value {
    match curve {
        Curve::Linear => json!({"kind": "Linear"}),
        Curve::Stepped => json!({"kind": "Stepped"}),
        Curve::Bezier { cx1, cy1, cx2, cy2 } => json!({
            "kind": "Bezier",
            "cx1": cx1,
            "cy1": cy1,
            "cx2": cx2,
            "cy2": cy2,
        }),
    }
}

fn timeline_label(index: usize, timeline: &Timeline) -> String {
    match timeline {
        Timeline::Event(_) => "Event".to_string(),
        Timeline::SlotAttachment(_) => format!("SlotAttachment({index})"),
        Timeline::Deform(_) => format!("Deform({index})"),
        Timeline::Sequence(_) => format!("Sequence({index})"),
        Timeline::Bone(_) => format!("Bone({index})"),
        Timeline::SlotColor(_) => format!("SlotColor({index})"),
        Timeline::SlotRgb(_) => format!("SlotRgb({index})"),
        Timeline::SlotAlpha(_) => format!("SlotAlpha({index})"),
        Timeline::SlotRgba2(_) => format!("SlotRgba2({index})"),
        Timeline::SlotRgb2(_) => format!("SlotRgb2({index})"),
        Timeline::IkConstraint(_) => format!("IkConstraint({index})"),
        Timeline::TransformConstraint(_) => format!("TransformConstraint({index})"),
        Timeline::PathConstraint(_) => format!("PathConstraint({index})"),
        Timeline::PhysicsConstraint(_) => format!("PhysicsConstraint({index})"),
        Timeline::PhysicsReset(_) => format!("PhysicsReset({index})"),
        Timeline::SliderTime(_) => format!("SliderTime({index})"),
        Timeline::SliderMix(_) => format!("SliderMix({index})"),
        Timeline::DrawOrder(_) => "DrawOrder".to_string(),
        Timeline::DrawOrderFolder(_) => format!("DrawOrderFolder({index})"),
    }
}

fn dump_animation_data(data: &SkeletonData, name: &str) {
    let Some((index, animation)) = data
        .animations()
        .iter()
        .enumerate()
        .find(|(_, animation)| animation.name() == name)
    else {
        panic!("missing animation: {name}");
    };
    let ik_timelines: Vec<_> = animation
        .timelines()
        .iter()
        .filter_map(|timeline| match timeline {
            Timeline::IkConstraint(t) => Some(t),
            _ => None,
        })
        .map(|timeline| {
            let constraint_name = ik_constraint_name(data, timeline.constraint_index);
            let frames: Vec<_> = timeline
                .frames
                .iter()
                .map(|frame| {
                    json!({
                        "time": frame.time,
                        "mix": frame.mix,
                        "softness": frame.softness,
                        "bendDirection": frame.bend_direction,
                        "compress": frame.compress,
                        "stretch": frame.stretch,
                        "curve": [
                            curve_info(&frame.curve[0]),
                            curve_info(&frame.curve[1]),
                        ],
                    })
                })
                .collect();
            json!({
                "constraintIndex": timeline.constraint_index,
                "constraintName": constraint_name,
                "frames": frames,
            })
        })
        .collect();
    let bone_timelines: Vec<_> = animation
        .timelines()
        .iter()
        .enumerate()
        .filter_map(|(i, timeline)| match timeline {
            Timeline::Bone(t) => Some((i, t)),
            _ => None,
        })
        .map(|(i, timeline)| bone_timeline_info(data, i, timeline))
        .collect();
    let out = json!({
        "index": index,
        "name": animation.name(),
        "duration": animation.duration(),
        "timelineOrder": animation
            .timelines()
            .iter()
            .enumerate()
            .map(|(i, t)| timeline_label(i, t))
            .collect::<Vec<_>>(),
        "ikTimelines": ik_timelines,
        "boneTimelines": bone_timelines,
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&out).expect("animation data json")
    );
}

fn debug_dump_bones(label: &str, skeleton: &Skeleton, total_time: f32) {
    let Ok(filter) = std::env::var("SPINE2D_DEBUG_BONES") else {
        return;
    };
    let names: Vec<&str> = filter
        .split(',')
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .collect();
    if names.is_empty() {
        return;
    }

    eprintln!("[DEBUG-runwalk] {label} t={total_time:.6}");
    for name in names {
        let Some((i, bone)) = skeleton.bones().iter().enumerate().find(|(i, _)| {
            skeleton
                .data()
                .bones()
                .get(*i)
                .is_some_and(|b| b.name() == name)
        }) else {
            eprintln!("[DEBUG-runwalk] missing bone {name}");
            continue;
        };
        let p = bone.pose();
        let a = bone.applied();
        eprintln!(
            "[DEBUG-runwalk] bone[{i}] {name} pose x={:.9} y={:.9} rot={:.9} sx={:.9} sy={:.9} shx={:.9} shy={:.9} world a={:.9} b={:.9} c={:.9} d={:.9} x={:.9} y={:.9} applied x={:.9} y={:.9} rot={:.9} sx={:.9} sy={:.9} shx={:.9} shy={:.9}",
            p.x,
            p.y,
            p.rotation,
            p.scale_x,
            p.scale_y,
            p.shear_x,
            p.shear_y,
            bone.a(),
            bone.b(),
            bone.c(),
            bone.d(),
            bone.world_x(),
            bone.world_y(),
            a.x,
            a.y,
            a.rotation,
            a.scale_x,
            a.scale_y,
            a.shear_x,
            a.shear_y,
        );
    }
}

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        print_usage_and_exit();
    }

    let json_path = PathBuf::from(args.remove(0));
    let mut dump_slot_vertices: Option<String> = None;
    let mut dump_update_cache: bool = false;
    let mut dump_animation_data_name: Option<String> = None;
    let data: Arc<SkeletonData> = load_skeleton_data(&json_path);

    let mut skeleton = Skeleton::new(data.clone());
    let mut state = AnimationState::new(AnimationStateData::new(data.clone()));
    let mut last_entry: Option<TrackEntryHandle> = None;
    let mut total_time = 0.0f32;
    let mut physics: Physics = Physics::None;

    skeleton.setup_pose();

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--dump-slot-vertices" if i + 1 < args.len() => {
                dump_slot_vertices = args.get(i + 1).cloned();
                i += 2;
            }
            "--dump-update-cache" => {
                dump_update_cache = true;
                i += 1;
            }
            "--dump-animation-data" if i + 1 < args.len() => {
                dump_animation_data_name = args.get(i + 1).cloned();
                i += 2;
            }
            "--set-skin" if i + 1 < args.len() => {
                let name = args[i + 1].as_str();
                if name == "none" {
                    skeleton.clear_skin();
                } else {
                    skeleton.set_skin(name).expect("valid skin");
                }
                i += 2;
            }
            "--mix" if i + 3 < args.len() => {
                let from = args[i + 1].as_str();
                let to = args[i + 2].as_str();
                let duration: f32 = args[i + 3].parse().unwrap();
                state
                    .data_mut()
                    .set_mix(from, to, duration)
                    .expect("valid mix");
                i += 4;
            }
            "--set" if i + 3 < args.len() => {
                let track: usize = args[i + 1].parse().unwrap();
                let anim = args[i + 2].as_str();
                let looped: bool = args[i + 3].parse::<i32>().unwrap_or(0) != 0;
                last_entry = Some(
                    state
                        .set_animation(track, anim, looped)
                        .expect("valid anim"),
                );
                i += 4;
            }
            "--add" if i + 4 < args.len() => {
                let track: usize = args[i + 1].parse().unwrap();
                let anim = args[i + 2].as_str();
                let looped: bool = args[i + 3].parse::<i32>().unwrap_or(0) != 0;
                let delay: f32 = args[i + 4].parse().unwrap();
                last_entry = Some(
                    state
                        .add_animation(track, anim, looped, delay)
                        .expect("valid anim"),
                );
                i += 5;
            }
            "--set-empty" if i + 2 < args.len() => {
                let track: usize = args[i + 1].parse().unwrap();
                let mix_duration: f32 = args[i + 2].parse().unwrap();
                last_entry = Some(
                    state
                        .set_empty_animation(track, mix_duration)
                        .expect("valid mix duration"),
                );
                i += 3;
            }
            "--add-empty" if i + 3 < args.len() => {
                let track: usize = args[i + 1].parse().unwrap();
                let mix_duration: f32 = args[i + 2].parse().unwrap();
                let delay: f32 = args[i + 3].parse().unwrap();
                last_entry = Some(
                    state
                        .add_empty_animation(track, mix_duration, delay)
                        .expect("valid mix duration"),
                );
                i += 4;
            }
            "--entry-alpha" if i + 1 < args.len() => {
                let alpha: f32 = args[i + 1].parse().unwrap();
                last_entry
                    .as_ref()
                    .unwrap_or_else(|| panic!("--entry-alpha requires a preceding --set/--add"))
                    .set_alpha(&mut state, alpha);
                i += 2;
            }
            "--entry-event-threshold" if i + 1 < args.len() => {
                let threshold: f32 = args[i + 1].parse().unwrap();
                last_entry
                    .as_ref()
                    .unwrap_or_else(|| {
                        panic!("--entry-event-threshold requires a preceding --set/--add")
                    })
                    .set_event_threshold(&mut state, threshold);
                i += 2;
            }
            "--entry-alpha-attachment-threshold" if i + 1 < args.len() => {
                let threshold: f32 = args[i + 1].parse().unwrap();
                last_entry
                    .as_ref()
                    .unwrap_or_else(|| {
                        panic!(
                            "--entry-alpha-attachment-threshold requires a preceding --set/--add"
                        )
                    })
                    .set_alpha_attachment_threshold(&mut state, threshold);
                i += 2;
            }
            "--entry-mix-attachment-threshold" if i + 1 < args.len() => {
                let threshold: f32 = args[i + 1].parse().unwrap();
                last_entry
                    .as_ref()
                    .unwrap_or_else(|| {
                        panic!("--entry-mix-attachment-threshold requires a preceding --set/--add")
                    })
                    .set_mix_attachment_threshold(&mut state, threshold);
                i += 2;
            }
            "--entry-mix-draw-order-threshold" if i + 1 < args.len() => {
                let threshold: f32 = args[i + 1].parse().unwrap();
                last_entry
                    .as_ref()
                    .unwrap_or_else(|| {
                        panic!("--entry-mix-draw-order-threshold requires a preceding --set/--add")
                    })
                    .set_mix_draw_order_threshold(&mut state, threshold);
                i += 2;
            }
            "--entry-additive" if i + 1 < args.len() => {
                let additive: bool = args[i + 1].parse::<i32>().unwrap_or(0) != 0;
                last_entry
                    .as_ref()
                    .unwrap_or_else(|| panic!("--entry-additive requires a preceding --set/--add"))
                    .set_additive(&mut state, additive);
                i += 2;
            }
            "--entry-mix-interpolation" if i + 1 < args.len() => {
                let mix_interpolation = parse_mix_interpolation(&args[i + 1]).unwrap_or_else(|| {
                    panic!(
                        "--entry-mix-interpolation must be linear|smooth|slow-fast|fast-slow|circle"
                    )
                });
                last_entry
                    .as_ref()
                    .unwrap_or_else(|| {
                        panic!("--entry-mix-interpolation requires a preceding --set/--add")
                    })
                    .set_mix_interpolation(&mut state, mix_interpolation);
                i += 2;
            }
            "--entry-reverse" if i + 1 < args.len() => {
                let reverse: bool = args[i + 1].parse::<i32>().unwrap_or(0) != 0;
                last_entry
                    .as_ref()
                    .unwrap_or_else(|| panic!("--entry-reverse requires a preceding --set/--add"))
                    .set_reverse(&mut state, reverse);
                i += 2;
            }
            "--entry-shortest-rotation" if i + 1 < args.len() => {
                let shortest_rotation: bool = args[i + 1].parse::<i32>().unwrap_or(0) != 0;
                last_entry
                    .as_ref()
                    .unwrap_or_else(|| {
                        panic!("--entry-shortest-rotation requires a preceding --set/--add")
                    })
                    .set_shortest_rotation(&mut state, shortest_rotation);
                i += 2;
            }
            "--entry-reset-rotation-directions" => {
                last_entry
                    .as_ref()
                    .unwrap_or_else(|| {
                        panic!("--entry-reset-rotation-directions requires a preceding --set/--add")
                    })
                    .reset_rotation_directions(&mut state);
                i += 1;
            }
            "--physics" if i + 1 < args.len() => {
                let next = args[i + 1].as_str();
                physics =
                    parse_physics(next).unwrap_or_else(|| panic!("invalid physics mode: {next}"));
                i += 2;
            }
            "--step" if i + 1 < args.len() => {
                let dt: f32 = args[i + 1].parse().unwrap();
                state.update(dt);
                state.apply(&mut skeleton);
                debug_dump_bones("after-apply-before-world", &skeleton, total_time + dt);
                skeleton.update(dt);
                skeleton.update_world_transform(physics);
                debug_dump_bones("after-world", &skeleton, total_time + dt);
                total_time += dt;
                i += 2;
            }
            _ => {
                print_usage_and_exit();
            }
        }
    }

    let bones: Vec<_> = skeleton
        .bones()
        .iter()
        .enumerate()
        .map(|(i, bone)| {
            let name = skeleton
                .data()
                .bones()
                .get(i)
                .map(|b| b.name())
                .unwrap_or("<unknown>");
            let a = bone.applied();
            json!({
                "i": i,
                "name": name,
                "active": if bone.is_active() { 1 } else { 0 },
                "world": {"a": bone.a(), "b": bone.b(), "c": bone.c(), "d": bone.d(), "x": bone.world_x(), "y": bone.world_y()},
                "applied": {"x": a.x, "y": a.y, "rotation": a.rotation, "scaleX": a.scale_x, "scaleY": a.scale_y, "shearX": a.shear_x, "shearY": a.shear_y},
            })
        })
        .collect();

    let slots: Vec<_> = skeleton
        .slots()
        .iter()
        .enumerate()
        .map(|(i, slot)| {
            let name = skeleton
                .data()
                .slots()
                .get(i)
                .map(|s| s.name())
                .unwrap_or("<unknown>");
            let attachment = slot.applied_attachment().map(|a| json!({"name": a.name()}));
            let has_dark = if slot.applied_has_dark_color() { 1 } else { 0 };
            let dark_color = if slot.applied_has_dark_color() {
                let dark = slot.applied_dark_color();
                [dark[0], dark[1], dark[2], 1.0]
            } else {
                [0.0, 0.0, 0.0, 0.0]
            };
            json!({
                "i": i,
                "name": name,
                "color": slot.applied_color(),
                "hasDark": has_dark,
                "darkColor": dark_color,
                "attachment": attachment,
            })
        })
        .collect();

    let draw_order: Vec<_> = skeleton
        .draw_order()
        .iter()
        .copied()
        .map(|slot_index| slot_index as i32)
        .collect();

    let raw_draw_order: Vec<_> = skeleton
        .draw_order_pose()
        .iter()
        .copied()
        .map(|slot_index| slot_index as i32)
        .collect();

    let ik_constraints: Vec<_> = skeleton
        .ik_constraints()
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let p = c.applied();
            json!({
                "i": i,
                "name": c.data(&skeleton).name(),
                "mix": p.mix,
                "softness": p.softness,
                "bendDirection": p.bend_direction,
                "active": if c.is_active() { 1 } else { 0 },
            })
        })
        .collect();

    let transform_constraints: Vec<_> = skeleton
        .transform_constraints()
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let p = c.applied();
            json!({
                "i": i,
                "name": c.data(&skeleton).name(),
                "mixRotate": p.mix_rotate,
                "mixX": p.mix_x,
                "mixY": p.mix_y,
                "mixScaleX": p.mix_scale_x,
                "mixScaleY": p.mix_scale_y,
                "mixShearY": p.mix_shear_y,
                "active": if c.is_active() { 1 } else { 0 },
            })
        })
        .collect();

    let path_constraints: Vec<_> = skeleton
        .path_constraints()
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let p = c.applied();
            json!({
                "i": i,
                "name": c.data(&skeleton).name(),
                "position": p.position,
                "spacing": p.spacing,
                "mixRotate": p.mix_rotate,
                "mixX": p.mix_x,
                "mixY": p.mix_y,
                "active": if c.is_active() { 1 } else { 0 },
            })
        })
        .collect();

    let slider_constraints: Vec<_> = skeleton
        .slider_constraints()
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let p = c.applied();
            json!({
                "i": i,
                "name": c.data(&skeleton).name(),
                "time": p.time,
                "mix": p.mix,
                "active": if c.is_active() { 1 } else { 0 },
            })
        })
        .collect();

    let mut debug_map = serde_json::Map::new();
    if dump_update_cache {
        debug_map.insert(
            "updateCache".to_string(),
            json!(update_cache_debug_labels(&skeleton)),
        );
        let transform_constraint_data: Vec<_> = skeleton
            .transform_constraints()
            .iter()
            .map(|c| {
                let c = c.data(&skeleton);
                let bone_names: Vec<_> = c
                    .bones()
                    .iter()
                    .filter_map(|&i| skeleton.data().bones().get(i).map(|b| b.name()))
                    .collect();
                let source_name = c.source(skeleton.data()).name();
                json!({
                    "name": c.name(),
                    "bones": c.bones().len(),
                    "boneNames": bone_names,
                    "source": source_name,
                    "properties": c.properties().len(),
                    "mixX": c.mix_x(),
                    "mixY": c.mix_y(),
                    "localSource": c.local_source(),
                    "localTarget": c.local_target(),
                    "additive": c.additive(),
                    "clamp": c.clamp(),
                })
            })
            .collect();
        debug_map.insert(
            "transformConstraintData".to_string(),
            json!(transform_constraint_data),
        );
    }
    if let Some(slot_name) = dump_slot_vertices.as_deref()
        && let Some(slot_index) = skeleton.data().find_slot_index(slot_name)
    {
        let slot = &skeleton.slots()[slot_index];
        if let Some(world_vertices) = slot
            .applied_attachment()
            .and_then(|attachment| attachment.compute_world_vertices(&skeleton, slot_index))
        {
            debug_map.insert("slot".to_string(), json!(slot_name));
            debug_map.insert("slotIndex".to_string(), json!(slot_index as i32));
            debug_map.insert("worldVertices".to_string(), json!(world_vertices));
        }
    }

    if let Some(animation_name) = dump_animation_data_name.as_deref() {
        dump_animation_data(&data, animation_name);
        return;
    }

    let debug = if debug_map.is_empty() {
        None
    } else {
        Some(serde_json::Value::Object(debug_map))
    };

    let out = json!({
        "mode": "scenario",
        "time": total_time,
        "bones": bones,
        "slots": slots,
        "drawOrder": draw_order,
        "rawDrawOrder": raw_draw_order,
        "ikConstraints": ik_constraints,
        "transformConstraints": transform_constraints,
        "pathConstraints": path_constraints,
        "sliderConstraints": slider_constraints,
        "debug": debug,
    });

    println!("{}", serde_json::to_string(&out).expect("json"));
}
