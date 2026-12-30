use std::sync::Arc;

use spine2d::{
    Animation, AnimationState, AnimationStateData, Atlas, Error, LoadLimits, SkeletonData,
};

fn assert_limit<T: std::fmt::Debug>(result: Result<T, Error>, expected_limit: &str) {
    let error = result.expect_err(expected_limit);
    assert!(
        matches!(&error, Error::LimitExceeded { limit, actual, max, .. }
            if *limit == expected_limit && actual > max),
        "expected {expected_limit}, got {error}"
    );
}

#[test]
fn atlas_enforces_input_page_region_and_cumulative_budgets() {
    const PAGE: &str = "page.png\nsize: 32,32\npatch\nbounds: 0,0,8,8\n";
    let input = format!("{PAGE}\n{PAGE}");
    let atlas = Atlas::parse(&input).unwrap();
    assert_eq!(atlas.pages().len(), 2);
    assert_eq!(atlas.regions().len(), 2);

    let mut limits = LoadLimits {
        max_input_bytes: input.len() - 1,
        ..LoadLimits::default()
    };
    assert_limit(Atlas::parse_with_limits(&input, &limits), "max_input_bytes");

    limits.max_input_bytes = input.len();
    limits.max_atlas_pages = 1;
    assert_limit(Atlas::parse_with_limits(&input, &limits), "max_atlas_pages");

    limits.max_atlas_pages = 2;
    limits.max_atlas_regions = 1;
    assert_limit(
        Atlas::parse_with_limits(&input, &limits),
        "max_atlas_regions",
    );

    limits.max_atlas_regions = 2;
    limits.max_decoded_bytes = std::mem::size_of::<spine2d::AtlasPage>()
        + 2 * "page.png".len()
        + std::mem::size_of::<spine2d::AtlasRegion>()
        + "patch".len();
    Atlas::parse_with_limits(PAGE, &limits).unwrap();
    assert_limit(
        Atlas::parse_with_limits(&input, &limits),
        "max_decoded_bytes",
    );
}

#[test]
fn invalid_mix_durations_are_rejected_without_mutating_the_state() {
    let data = Arc::new(SkeletonData::default());
    let animation = Arc::new(Animation::new("idle"));
    let mut config = AnimationStateData::new(data);
    config.set_default_mix(0.125).unwrap();
    config.set_mix(&animation, &animation, 0.25).unwrap();
    let mut state = AnimationState::new(config);
    let entry = state.set_animation(0, &animation, true).unwrap();
    entry.set_mix_duration(&mut state, 0.5).unwrap();

    for invalid in [-0.25, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let results = [
            state.data_mut().set_default_mix(invalid),
            state.data_mut().set_mix(&animation, &animation, invalid),
            state.set_empty_animation(0, invalid).map(|_| ()),
            state.add_empty_animation(0, invalid, 0.0).map(|_| ()),
            state.set_empty_animations(invalid),
            entry.set_mix_duration(&mut state, invalid),
            entry.set_mix_duration_with_delay(&mut state, invalid, 0.0),
        ];
        for result in results {
            assert!(
                matches!(result, Err(Error::InvalidMixDuration { value })
                if value.to_bits() == invalid.to_bits()),
                "{result:?}"
            );
        }
        assert_eq!(state.data().default_mix(), 0.125);
        assert_eq!(state.data().mix(&animation, &animation), 0.25);
        assert_eq!(state.track(0), Some(entry));
        assert_eq!(entry.next(&state), None);
        assert_eq!(entry.entry(&state).unwrap().mix_duration(), 0.5);
    }
    entry.set_mix_duration(&mut state, 0.0).unwrap();
    assert_eq!(entry.entry(&state).unwrap().mix_duration(), 0.0);
}

#[cfg(any(feature = "json", feature = "binary"))]
fn assert_skeleton_limits(
    input_bytes: usize,
    load: impl Fn(LoadLimits) -> Result<Arc<SkeletonData>, Error>,
) {
    let data = load(LoadLimits::default()).unwrap();
    data.validate().unwrap();
    assert_eq!(data.bones().len(), 2);
    assert_eq!(data.slots().len(), 2);
    assert_eq!(data.skins().len(), 2);
    assert_eq!(data.animations()[0].timelines().len(), 2);

    macro_rules! check {
        ($limit:ident, $max:expr) => {
            assert_limit(
                load(LoadLimits {
                    $limit: $max,
                    ..LoadLimits::default()
                }),
                stringify!($limit),
            );
        };
    }
    check!(max_input_bytes, input_bytes - 1);
    check!(max_bones, 1);
    check!(max_slots, 1);
    check!(max_skins, 1);
    check!(max_attachments_per_skin, 1);
    check!(max_animations, 0);
    check!(max_timelines_per_animation, 1);
    check!(max_frames_per_timeline, 1);
    check!(max_vertices_per_attachment, 2);
    check!(max_sequence_count, 1);
    check!(max_sequence_digits, 1);

    // Each table fits individually, but the cumulative budget exceeds max_decoded_bytes.
    let limits = LoadLimits {
        max_decoded_bytes: 2 * std::mem::size_of::<spine2d::BoneData>() + 64,
        ..LoadLimits::default()
    };
    assert!(matches!(load(limits), Err(Error::LimitExceeded {
        limit: "max_decoded_bytes", context, ..
    }) if context.ends_with(" slots")));
}

#[cfg(feature = "json")]
mod json {
    use super::*;
    use serde_json::json;
    use spine2d::{Skeleton, SkinData};

    const RIG: &str = r#"{
        "skeleton": {"spine":"4.3.00"},
        "bones": [{"name":"root"}, {"name":"child", "parent":"root"}],
        "slots": [{"name":"art", "bone":"child"}, {"name":"badge", "bone":"root"}],
        "skins": [
            {"name":"default", "attachments": {
                "art": {"mesh": {"type":"mesh", "uvs":[0,0, 1,0, 0,1],
                    "vertices":[0,0, 1,0, 0,1], "triangles":[0,1,2]}},
                "badge": {"badge": {"width":1, "height":1, "sequence":{"count":2,"digits":2}}}
            }},
            {"name":"extra"}
        ],
        "animations": {"move": {"bones": {"child": {
            "rotate":[{"value":0},{"time":1,"value":30}], "translatex":[{"value":2}]
        }}}}
    }"#;

    #[test]
    fn json_enforces_skeleton_load_limits() {
        assert_skeleton_limits(RIG.len(), |limits| {
            SkeletonData::from_json_str_with_limits(RIG, 1.0, limits)
        });
    }

    #[test]
    fn json_streaming_limits_fail_fast_before_parsing_trailing_payload() {
        // Because streaming DeserializeSeed aborts on the first token of item `max + 1`,
        // malformed/truncated trailing JSON never reaches serde's parser or allocates a Root tree.
        assert_limit(
            SkeletonData::from_json_str_with_limits(
                r#"{"bones":[{"name":"root"}, UNREACHABLE_MALFORMED"#,
                1.0,
                LoadLimits {
                    max_bones: 1,
                    ..LoadLimits::default()
                },
            ),
            "max_bones",
        );

        assert_limit(
            SkeletonData::from_json_str_with_limits(
                r#"{"bones":[{"name":"root"}],"slots":[{"name":"s0","bone":"root"}, BROKEN"#,
                1.0,
                LoadLimits {
                    max_slots: 1,
                    ..LoadLimits::default()
                },
            ),
            "max_slots",
        );

        // Both array and legacy map skin formats fail fast without untagged buffering.
        assert_limit(
            SkeletonData::from_json_str_with_limits(
                r#"{"skins":[{"name":"default"}, BROKEN"#,
                1.0,
                LoadLimits {
                    max_skins: 1,
                    ..LoadLimits::default()
                },
            ),
            "max_skins",
        );
        assert_limit(
            SkeletonData::from_json_str_with_limits(
                r#"{"skins":{"default":{}, "extra": BROKEN"#,
                1.0,
                LoadLimits {
                    max_skins: 1,
                    ..LoadLimits::default()
                },
            ),
            "max_skins",
        );

        assert_limit(
            SkeletonData::from_json_str_with_limits(
                r#"{"skins":[{"name":"default","attachments":{"art":{"a":{},"b": BROKEN"#,
                1.0,
                LoadLimits {
                    max_attachments_per_skin: 1,
                    ..LoadLimits::default()
                },
            ),
            "max_attachments_per_skin",
        );

        assert_limit(
            SkeletonData::from_json_str_with_limits(
                r#"{"skins":[{"name":"default","attachments":{"art":{"m":{"type":"mesh","uvs":[0,0,1,0,0,1, BROKEN"#,
                1.0,
                LoadLimits {
                    max_vertices_per_attachment: 2,
                    ..LoadLimits::default()
                },
            ),
            "max_vertices_per_attachment",
        );

        assert_limit(
            SkeletonData::from_json_str_with_limits(
                r#"{"animations":{"a":{}, "b": BROKEN"#,
                1.0,
                LoadLimits {
                    max_animations: 1,
                    ..LoadLimits::default()
                },
            ),
            "max_animations",
        );

        assert_limit(
            SkeletonData::from_json_str_with_limits(
                r#"{"animations":{"a":{"bones":{"root":{"rotate":[{"time":0}],"translatex":[BROKEN"#,
                1.0,
                LoadLimits {
                    max_timelines_per_animation: 1,
                    ..LoadLimits::default()
                },
            ),
            "max_timelines_per_animation",
        );

        assert_limit(
            SkeletonData::from_json_str_with_limits(
                r#"{"animations":{"a":{"bones":{"root":{"rotate":[{"time":0},{"time":1}, BROKEN"#,
                1.0,
                LoadLimits {
                    max_frames_per_timeline: 2,
                    ..LoadLimits::default()
                },
            ),
            "max_frames_per_timeline",
        );

        // Oversized deform vertex payload aborts mid-array against max_decoded_bytes.
        let mut deform = String::from(
            r#"{"animations":{"a":{"attachments":{"default":{"art":{"m":{"deform":[{"vertices":[0"#,
        );
        for _ in 0..512 {
            deform.push_str(",0");
        }
        deform.push_str(", BROKEN");
        assert_limit(
            SkeletonData::from_json_str_with_limits(
                &deform,
                1.0,
                LoadLimits {
                    max_decoded_bytes: 1024,
                    ..LoadLimits::default()
                },
            ),
            "max_decoded_bytes",
        );

        // Massive empty-object map amplification is bounded by max_decoded_bytes during streaming.
        let mut many_slots = String::from(r#"{"animations":{"a":{"slots":{"s0":{}"#);
        for i in 1..200 {
            many_slots.push_str(&format!(r#","s{i}":{{}}"#));
        }
        many_slots.push_str(", BROKEN");
        assert_limit(
            SkeletonData::from_json_str_with_limits(
                &many_slots,
                1.0,
                LoadLimits {
                    max_decoded_bytes: 1024,
                    ..LoadLimits::default()
                },
            ),
            "max_decoded_bytes",
        );

        // Oversized curve array drains in O(1) memory and surfaces structured JsonInvalidCurve.
        let mut big_curve = String::from(
            r#"{"skeleton":{"spine":"4.3.00"},"bones":[{"name":"root"}],"animations":{"a":{"bones":{"root":{"rotate":[{"time":0,"curve":[0"#,
        );
        for _ in 0..200 {
            big_curve.push_str(",0");
        }
        big_curve.push_str(r#"]},{"time":1,"value":10}]}}}}}"#);
        assert!(matches!(
            SkeletonData::from_json_str(&big_curve),
            Err(Error::JsonInvalidCurve { message, .. }) if message.contains("expected 4 numbers, got 201")
        ));
    }

    #[test]
    fn json_streaming_handles_key_order_version_duplicates_and_nested_budgets() {
        // 1. Arbitrary top-level key order (animations/skins/slots/bones/skeleton reversed).
        let reversed = r#"{
            "animations": {"move": {"bones": {"child": {"rotate": [{"time":0,"value":15}]}}}},
            "skins": [{"name":"default","attachments":{"art":{"r":{"width":2,"height":3}}}}],
            "slots": [{"name":"art","bone":"child"}],
            "bones": [{"name":"root"},{"name":"child","parent":"root"}],
            "skeleton": {"spine":"4.3.00"}
        }"#;
        let data = SkeletonData::from_json_str(reversed).unwrap();
        assert_eq!(data.bones().len(), 2);
        assert_eq!(data.slots().len(), 1);
        assert_eq!(data.animations().len(), 1);

        // 2. Incompatible Spine version fails fast with `Error::JsonSpineVersion` before parsing
        //    later legacy sections that do not conform to Spine 4.3.
        let spine38 = r#"{
            "skeleton": {"spine": "3.8.99"},
            "bones": [{"name":"root"}],
            "animations": {"a": {"bones": {"root": {"rotate": [{"time":0,"angle":10,"curve":0.5}]}}}}
        }"#;
        assert!(matches!(
            SkeletonData::from_json_str(spine38),
            Err(Error::JsonSpineVersion { value }) if value == "3.8.99"
        ));

        // 3. Fail-fast sequence count/digits, vertexCount, and odd UVs JsonParse parity.
        assert_limit(
            SkeletonData::from_json_str_with_limits(
                r#"{"skins":[{"name":"default","attachments":{"s":{"r":{"sequence":{"count":5,"digits":1}, BROKEN"#,
                1.0,
                LoadLimits {
                    max_sequence_count: 2,
                    ..LoadLimits::default()
                },
            ),
            "max_sequence_count",
        );
        assert_limit(
            SkeletonData::from_json_str_with_limits(
                r#"{"skins":[{"name":"default","attachments":{"s":{"r":{"sequence":{"count":1,"digits":5}, BROKEN"#,
                1.0,
                LoadLimits {
                    max_sequence_digits: 2,
                    ..LoadLimits::default()
                },
            ),
            "max_sequence_digits",
        );
        assert_limit(
            SkeletonData::from_json_str_with_limits(
                r#"{"skins":[{"name":"default","attachments":{"s":{"p":{"type":"path","vertexCount":10, BROKEN"#,
                1.0,
                LoadLimits {
                    max_vertices_per_attachment: 4,
                    ..LoadLimits::default()
                },
            ),
            "max_vertices_per_attachment",
        );
        // Odd UVs array of length `2 * max + 1` must preserve `JsonParse` (not `LimitExceeded`).
        assert!(matches!(
            SkeletonData::from_json_str_with_limits(
                r#"{"bones":[{"name":"root"}],"slots":[{"name":"s","bone":"root"}],"skins":[{"name":"default","attachments":{"s":{"m":{"type":"mesh","uvs":[0,0, 1,0, 0],"vertices":[0,0, 1,0],"triangles":[]}}}}]}"#,
                1.0,
                LoadLimits {
                    max_vertices_per_attachment: 2,
                    ..LoadLimits::default()
                },
            ),
            Err(Error::JsonParse { message }) if message.contains("odd")
        ));

        // 4. Oversized string fields, Bezier curve arrays, and nested animation maps hit `max_decoded_bytes`.
        let big = "a".repeat(2048);
        let tight = LoadLimits {
            max_decoded_bytes: 1024,
            ..LoadLimits::default()
        };
        for payload in [
            format!(r#"{{"bones":[{{"name":"r","parent":"{big}"}}]}}"#),
            format!(
                r#"{{"bones":[{{"name":"r"}}],"slots":[{{"name":"s","bone":"r","color":"{big}"}}]}}"#
            ),
            format!(r#"{{"skins":[{{"name":"default","color":"{big}"}}]}}"#),
            format!(
                r#"{{"skins":[{{"name":"default","attachments":{{"s":{{"a":{{"color":"{big}"}}}}}}}}]}}"#
            ),
            format!(r#"{{"constraints":[{{"type":"slider","name":"s","property":"{big}"}}]}}"#),
            format!(
                r#"{{"bones":[{{"name":"r"}}],"slots":[{{"name":"s","bone":"r"}}],"animations":{{"a":{{"slots":{{"s":{{"rgba":[{{"color":"{big}"}}]}}}}}}}}}}"#
            ),
        ] {
            assert_limit(
                SkeletonData::from_json_str_with_limits(&payload, 1.0, tight),
                "max_decoded_bytes",
            );
        }

        // Bezier curve heap allocations are charged against `max_decoded_bytes`.
        let mut many_curves = String::from(
            r#"{"bones":[{"name":"r"}],"slots":[{"name":"s","bone":"r"}],"animations":{"a":{"slots":{"s":{"rgba2":["#,
        );
        for i in 0..32 {
            if i > 0 {
                many_curves.push(',');
            }
            many_curves.push_str(
                r#"{"time":0,"light":"ffffffff","dark":"000000","curve":[0,0,1,1,0,0,1,1,0,0,1,1,0,0,1,1,0,0,1,1,0,0,1,1,0,0,1,1]}"#,
            );
        }
        many_curves.push_str("]}}}}}}");
        assert_limit(
            SkeletonData::from_json_str_with_limits(
                &many_curves,
                1.0,
                LoadLimits {
                    max_decoded_bytes: 3500,
                    ..LoadLimits::default()
                },
            ),
            "max_decoded_bytes",
        );

        // 5. Duplicate skin key in legacy map skins uses last-wins AND counts duplicates against `max_skins`.
        let dup_skin = r#"{
            "bones": [{"name":"root"}],
            "slots": [{"name":"s","bone":"root"}],
            "skins": {
                "default": {"s": {"first": {"width":1,"height":1}}},
                "default": {"s": {"second": {"width":2,"height":2}}}
            }
        }"#;
        let loaded = SkeletonData::from_json_str(dup_skin).unwrap();
        assert_eq!(loaded.skins().len(), 1);
        let skin = loaded.default_skin().unwrap();
        assert!(skin.attachment(0, "first").is_none());
        assert!(skin.attachment(0, "second").is_some());
        assert_limit(
            SkeletonData::from_json_str_with_limits(
                dup_skin,
                1.0,
                LoadLimits {
                    max_skins: 1,
                    ..LoadLimits::default()
                },
            ),
            "max_skins",
        );

        // 6. Duplicate timeline key overwritten by `[]` or `null` clears the earlier timeline.
        let cleared_tl = r#"{
            "bones": [{"name":"root"}],
            "animations": {
                "a": {"bones": {"root": {"rotate": [{"time":0,"value":30}], "rotate": []}}},
                "b": {"bones": {"root": {"rotate": [{"time":0,"value":30}], "rotate": null}}}
            }
        }"#;
        let loaded = SkeletonData::from_json_str(cleared_tl).unwrap();
        assert!(loaded.find_animation("a").unwrap().timelines().is_empty());
        assert!(loaded.find_animation("b").unwrap().timelines().is_empty());

        // 7. Legacy constraint arrays ignore unrelated constraint fields; duplicate `scaleY` resets cleanly.
        let legacy_ik = r#"{
            "bones": [{"name":"root"},{"name":"t"}],
            "ik": [{"name":"ik0","bones":["root"],"target":"t","properties":123,"loop":"ignored"}]
        }"#;
        let loaded = SkeletonData::from_json_str(legacy_ik).unwrap();
        assert_eq!(loaded.ik_constraints().len(), 1);

        let dup_scale_y = r#"{
            "bones": [{"name":"root"},{"name":"t"}],
            "constraints": [
                {"type":"ik","name":"ik0","bones":["root"],"target":"t","scaleY":1.5,"scaleY":"uniform"},
                {"type":"transform","name":"tr0","bones":["root"],"source":"t","scaleY":"uniform","scaleY":2.0}
            ]
        }"#;
        let loaded = SkeletonData::from_json_str(dup_scale_y).unwrap();
        assert_eq!(loaded.ik_constraints().len(), 1);
        assert_eq!(loaded.transform_constraints().len(), 1);
        assert_eq!(loaded.transform_constraints()[0].offsets()[4], 2.0);
    }

    #[test]
    fn json_nesting_limit_counts_structure_and_ignores_escaped_string_contents() {
        let limits = LoadLimits {
            max_json_depth: 3,
            ..LoadLimits::default()
        };
        let input = r#"{"skeleton":{"spine":"4.3.00","hash":"\"[[{{"},"bones":[{"name":"root"}]}"#;
        SkeletonData::from_json_str_with_limits(input, 1.0, limits).unwrap();
        let input = r#"{"skeleton":{"spine":"4.3.00"},"ignored":[[[0]]]}"#;
        assert_limit(
            SkeletonData::from_json_str_with_limits(input, 1.0, limits),
            "max_json_depth",
        );
    }

    #[test]
    fn json_rejects_invalid_syntax_bone_parents_and_enum_tags() {
        for input in [
            r#"{"bones":["#,
            r#"{"bones":[{"name":"a","parent":"b"},{"name":"b","parent":"a"}]}"#,
            r#"{"bones":[{"name":"root","inherit":"invalid"}]}"#,
            r#"{"bones":[{"name":"root"}],"slots":[{"name":"art","bone":"missing"}]}"#,
        ] {
            assert!(
                matches!(
                    SkeletonData::from_json_str(input),
                    Err(Error::JsonParse { .. })
                ),
                "{input}"
            );
        }
    }

    #[test]
    fn json_rejects_nonpositive_or_nonfinite_physics_fps() {
        for fps in ["0", "-1", "NaN", "Infinity", "1e1000"] {
            let input = format!(
                r#"{{"bones":[{{"name":"root"}}],"constraints":[{{
                "type":"physics","name":"spring","bone":"root","fps":{fps}
            }}]}}"#
            );
            let error = SkeletonData::from_json_str(&input).unwrap_err();
            match fps {
                "0" | "-1" => assert!(matches!(error, Error::Validation { message }
                    if message.contains("non-positive fps"))),
                _ => assert!(
                    matches!(error, Error::JsonParse { .. }),
                    "fps {fps}: {error}"
                ),
            }
        }
    }

    #[test]
    fn json_rejects_out_of_range_draw_order_offsets_and_deform_slices() {
        let mut rig: serde_json::Value = serde_json::from_str(RIG).unwrap();
        rig["animations"]["move"]["drawOrder"] =
            json!([{"offsets":[{"slot":"badge","offset":-1}]}]);
        SkeletonData::from_json_str(&rig.to_string()).unwrap();
        rig["animations"]["move"]["drawOrder"][0]["offsets"][0]["offset"] = json!(-2);
        assert!(matches!(SkeletonData::from_json_str(&rig.to_string()),
            Err(Error::JsonParse { message }) if message.contains("drawOrder target index -1 out of bounds")));

        rig["animations"]["move"] = json!({"attachments":{"default":{"art":{"mesh":{
            "deform":[{"offset":5,"vertices":[1]}]
        }}}}});
        SkeletonData::from_json_str(&rig.to_string()).unwrap();
        rig["animations"]["move"]["attachments"]["default"]["art"]["mesh"]["deform"][0]["vertices"] =
            json!([1, 2]);
        assert!(matches!(SkeletonData::from_json_str(&rig.to_string()),
            Err(Error::JsonParse { message }) if message.contains("deform range 5..7 exceeds vertex length 6")));
    }

    #[test]
    fn json_bounds_linked_mesh_resolution_and_rejects_cycles() {
        let links = LoadLimits::default().max_linked_mesh_depth + 1;
        let mut rig: serde_json::Value = serde_json::from_str(RIG).unwrap();
        let mut attachments = serde_json::Map::new();
        for index in 0..links {
            let source = if index + 1 == links {
                "mesh".into()
            } else {
                format!("link{}", index + 1)
            };
            attachments.insert(
                format!("link{index}"),
                json!({"type":"mesh", "source":source}),
            );
        }
        attachments.insert(
            "mesh".into(),
            rig["skins"][0]["attachments"]["art"]["mesh"].take(),
        );
        rig["skins"][0]["attachments"]["art"] = attachments.into();
        assert_limit(
            SkeletonData::from_json_str(&rig.to_string()),
            "max_linked_mesh_depth",
        );
        SkeletonData::from_json_str_with_limits(
            &rig.to_string(),
            1.0,
            LoadLimits {
                max_linked_mesh_depth: links,
                ..LoadLimits::default()
            },
        )
        .unwrap();

        rig["skins"][0]["attachments"]["art"] = json!({
            "a": {"type":"mesh", "source":"b"}, "b": {"type":"mesh", "source":"a"}
        });
        assert!(matches!(SkeletonData::from_json_str(&rig.to_string()),
            Err(Error::Validation { message }) if message.contains("cycle")));
    }

    #[test]
    fn handles_from_another_load_are_rejected_even_with_identical_names() {
        let local = SkeletonData::from_json_str(RIG).unwrap();
        let foreign = SkeletonData::from_json_str(RIG).unwrap();
        assert_ne!(local.id(), foreign.id());
        let local_animation = local.find_animation("move").unwrap();
        let foreign_animation = foreign.find_animation("move").unwrap();
        let mut state = AnimationState::new(AnimationStateData::new(Arc::clone(&local)));
        let current = state.set_animation(0, local_animation, true).unwrap();
        assert!(matches!(
            state.set_animation(0, foreign_animation, true),
            Err(Error::SkeletonDataMismatch {
                context: "AnimationState animation binding"
            })
        ));
        assert_eq!(state.track(0), Some(current));

        for (from, to) in [
            (foreign_animation, local_animation),
            (local_animation, foreign_animation),
        ] {
            assert!(matches!(
                state.data_mut().set_mix(from, to, 0.25),
                Err(Error::SkeletonDataMismatch {
                    context: "AnimationStateData::set_mix"
                })
            ));
        }
        let mut skeleton = Skeleton::new(local);
        assert!(matches!(
            skeleton.set_custom_skin(Arc::new(foreign.default_skin().unwrap().clone())),
            Err(Error::SkeletonDataMismatch {
                context: "Skeleton::set_custom_skin"
            })
        ));
        assert!(skeleton.skin().is_none());
        skeleton
            .set_custom_skin(Arc::new(SkinData::for_skeleton(
                "local",
                skeleton.data().id(),
            )))
            .unwrap();
        assert!(matches!(
            state.try_apply(&mut Skeleton::new(foreign)),
            Err(Error::SkeletonDataMismatch { .. })
        ));
        assert!(state.try_apply(&mut skeleton).unwrap());
    }
}

#[cfg(feature = "binary")]
mod binary {
    use super::*;

    fn wire_string(bytes: &mut Vec<u8>, value: &str) {
        bytes.push(u8::try_from(value.len() + 1).unwrap());
        bytes.extend_from_slice(value.as_bytes());
    }

    fn floats(bytes: &mut Vec<u8>, values: &[f32]) {
        bytes.extend(values.iter().flat_map(|value| value.to_be_bytes()));
    }

    fn header(strings: &[&str]) -> Vec<u8> {
        let mut bytes = vec![0; 8];
        wire_string(&mut bytes, "4.3.00");
        floats(&mut bytes, &[0.0, 0.0, 2.0, 2.0, 100.0]);
        bytes.push(0); // Nonessential data.
        bytes.push(u8::try_from(strings.len()).unwrap());
        for value in strings {
            wire_string(&mut bytes, value);
        }
        bytes
    }

    fn bone(bytes: &mut Vec<u8>, name: &str, parent: Option<u8>, inherit: u8) {
        wire_string(bytes, name);
        bytes.extend(parent);
        floats(bytes, &[0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0]);
        bytes.push(inherit);
        floats(bytes, &[1.0]);
        bytes.push(0); // Skin required.
    }

    fn slot(bytes: &mut Vec<u8>, name: &str, parent: u8, blend: u8) {
        wire_string(bytes, name);
        bytes.push(parent);
        bytes.extend([0xff; 8]); // White color and absent dark color.
        bytes.extend([0, blend]); // No setup attachment and blend mode.
    }

    fn mesh(bytes: &mut Vec<u8>, name_ref: u8) {
        bytes.extend([name_ref, 2, 3, 3]); // Placeholder, mesh, hull vertices, vertices.
        floats(bytes, &[0.0, 0.0, 1.0, 0.0, 0.0, 1.0]); // Positions.
        floats(bytes, &[0.0, 0.0, 1.0, 0.0, 0.0, 1.0]); // UVs.
        bytes.extend([0, 1, 2, 0]); // One triangle and no timeline slots.
    }

    fn fixture() -> Vec<u8> {
        let mut bytes = header(&["mesh", "badge"]);
        bytes.push(2);
        bone(&mut bytes, "root", None, 0);
        bone(&mut bytes, "child", Some(0), 0);
        bytes.push(2);
        slot(&mut bytes, "art", 1, 0);
        slot(&mut bytes, "badge", 0, 0);
        bytes.extend([0, 2]); // Constraints and default skin slots.
        bytes.extend([0, 1]); // Default skin slot 0, one attachment.
        mesh(&mut bytes, 1);
        bytes.extend([1, 1]); // Default skin slot 1, one attachment.
        bytes.extend([2, 64, 2, 1, 2, 0]); // Sequenced region: count, start, digits, setup.
        floats(&mut bytes, &[0.0, 0.0, 1.0, 1.0, 1.0, 1.0]); // Region transform and size.
        bytes.push(1); // Named skins.
        wire_string(&mut bytes, "extra");
        bytes.extend([0, 0, 0, 0, 1]); // Skin bones, constraints, slots, events, animations.
        wire_string(&mut bytes, "move");
        bytes.extend([2, 0, 1, 1, 2]); // Timeline hint, slot groups, bone groups, bone, timelines.
        bytes.extend([0, 2, 0]); // Rotate, frames, Beziers.
        floats(&mut bytes, &[0.0, 0.0, 1.0, 30.0]);
        bytes.push(0); // Linear curve.
        bytes.extend([2, 1, 0]); // Translate X, frames, Beziers.
        floats(&mut bytes, &[0.0, 2.0]);
        bytes.extend([0; 9]); // Remaining timeline sections.
        bytes
    }

    fn assert_parse_error(bytes: &[u8], expected: &str) {
        let error = SkeletonData::from_skel_bytes(bytes).unwrap_err();
        assert!(
            matches!(&error, Error::BinaryParse { message } if message.contains(expected)),
            "expected {expected}, got {error}"
        );
    }

    #[test]
    fn binary_enforces_skeleton_load_limits() {
        let bytes = fixture();
        assert_skeleton_limits(bytes.len(), |limits| {
            SkeletonData::from_skel_bytes_with_limits(&bytes, 1.0, limits)
        });
    }

    #[test]
    fn binary_rejects_every_truncated_prefix_and_negative_counts() {
        let bytes = fixture();
        SkeletonData::from_skel_bytes(&bytes).unwrap();
        for len in 0..bytes.len() {
            assert!(
                SkeletonData::from_skel_bytes(&bytes[..len]).is_err(),
                "prefix length {len}"
            );
        }

        let mut bytes = header(&[]);
        bytes.extend([0x80; 4]);
        assert_parse_error(&bytes, "bones: unexpected EOF");

        let mut bytes = header(&[]);
        bytes.extend([0xff, 0xff, 0xff, 0xff, 0x0f]); // Signed -1 encoded as an unsigned varint.
        assert_parse_error(&bytes, "negative varint count");
    }

    #[test]
    fn binary_rejects_varint_with_more_than_32_payload_bits() {
        for fifth_byte in [0x10u8, 0x80u8, 0xffu8] {
            let mut bytes = header(&[]);
            bytes.extend([0x80, 0x80, 0x80, 0x80, fifth_byte]); // Bone count exceeds 32-bit varint.
            bytes.extend([0; 6]); // Empty slots, constraints, both skin sections, events, animations.
            assert_parse_error(&bytes, "varint");
        }
    }

    #[test]
    fn binary_rejects_out_of_range_draw_order_offsets_and_deform_slices() {
        let draw_order = |slot| {
            let mut bytes = fixture();
            bytes.truncate(bytes.len() - 3); // Replace draw order, folder and event sections.
            bytes.push(1);
            floats(&mut bytes, &[0.0]);
            bytes.extend([1, slot, 0xff, 0xff, 0xff, 0xff, 0x0f]); // One signed offset of -1.
            bytes.extend([0; 2]);
            bytes
        };
        SkeletonData::from_skel_bytes(&draw_order(1)).unwrap();
        assert_parse_error(&draw_order(0), "drawOrder target index -1 out of bounds");

        let deform = |start| {
            let mut bytes = fixture();
            bytes.truncate(bytes.len() - 4); // Replace attachment and later timeline sections.
            bytes.extend([1, 0, 1, 0, 1, 1]); // One skin, slot and attachment, all in the default skin.
            bytes.extend([0, 1, 0]); // Deform, one frame, no Beziers.
            floats(&mut bytes, &[0.0]);
            bytes.extend([2, start]); // Two coordinates starting at the supplied offset.
            floats(&mut bytes, &[1.0, 2.0]);
            bytes.extend([0; 3]);
            bytes
        };
        SkeletonData::from_skel_bytes(&deform(4)).unwrap();
        assert_parse_error(&deform(5), "deform slice 5..7 exceeds vertex length 6");
    }

    #[test]
    fn binary_rejects_invalid_indices_and_enums() {
        let mut body = header(&[]);
        body.push(1);
        bone(&mut body, "root", None, 5);
        body.extend([0; 6]);
        assert_parse_error(&body, "invalid inherit enum");

        for (parent, blend, expected) in [
            (1, 0, "slot.bone: index 1 out of bounds"),
            (0, 4, "invalid blend mode enum"),
        ] {
            let mut bytes = header(&[]);
            bytes.push(1);
            bone(&mut bytes, "root", None, 0);
            bytes.push(1);
            slot(&mut bytes, "art", parent, blend);
            bytes.extend([0; 5]);
            assert_parse_error(&bytes, expected);
        }
    }

    #[test]
    fn binary_loader_validation_rejects_cyclic_bone_hierarchies() {
        let rig = |second_parent| {
            let mut bytes = header(&[]);
            bytes.push(3);
            bone(&mut bytes, "root", None, 0);
            bone(&mut bytes, "first", Some(2), 0);
            bone(&mut bytes, "second", Some(second_parent), 0);
            bytes.extend([0; 6]); // Slots, constraints, both skin sections, events, animations.
            bytes
        };
        SkeletonData::from_skel_bytes(&rig(0))
            .unwrap()
            .validate()
            .unwrap();
        assert!(matches!(SkeletonData::from_skel_bytes(&rig(1)),
            Err(Error::Validation { message }) if message.contains("cycle detected in bone parent hierarchy")));
    }

    #[test]
    fn binary_rejects_zero_fps_and_nonfinite_physics_limits() {
        for (fps, limit, expected) in [
            (0, 1.0, "fps == 0"),
            (60, f32::NAN, "invalid limit"),
            (60, f32::INFINITY, "invalid limit"),
        ] {
            let mut bytes = header(&[]);
            bytes.push(1);
            bone(&mut bytes, "root", None, 0);
            bytes.extend([0, 1]); // Slots, constraints.
            wire_string(&mut bytes, "spring");
            bytes.extend([3, 0, 64]); // Physics constraint, root, limit present.
            floats(&mut bytes, &[limit]);
            bytes.push(fps);
            floats(&mut bytes, &[1.0, 0.0, 1.0, 0.0, 0.0]);
            bytes.extend([0; 5]); // Global flags, both skin sections, events, animations.
            assert!(matches!(SkeletonData::from_skel_bytes(&bytes),
                Err(Error::Validation { message }) if message.contains(expected)));
        }
    }

    #[test]
    fn binary_bounds_linked_mesh_resolution_and_rejects_cycles() {
        let rig = |cycle| {
            let mut bytes = header(&["a", "b", "mesh"]);
            bytes.push(1);
            bone(&mut bytes, "root", None, 0);
            bytes.push(1);
            slot(&mut bytes, "art", 0, 0);
            bytes.extend([0, 1, 0, 3]); // Constraints, one default skin slot, slot index, attachments.
            bytes.extend([1, 131, 0, 0, 2]); // A links to B and inherits timelines.
            bytes.extend([2, 131, 0, 0, if cycle { 1 } else { 3 }]);
            mesh(&mut bytes, 3);
            bytes.extend([0; 3]); // Named skins, events, animations.
            bytes
        };
        let chain = rig(false);
        SkeletonData::from_skel_bytes(&chain).unwrap();
        assert_limit(
            SkeletonData::from_skel_bytes_with_limits(
                &chain,
                1.0,
                LoadLimits {
                    max_linked_mesh_depth: 1,
                    ..LoadLimits::default()
                },
            ),
            "max_linked_mesh_depth",
        );
        assert!(matches!(SkeletonData::from_skel_bytes(&rig(true)),
            Err(Error::Validation { message }) if message.contains("cycle")));
    }

    #[test]
    fn binary_charges_decoded_budget_for_skin_constraints_and_rejects_nan_physics() {
        // 1. Skin with many constraint references must trigger `max_decoded_bytes` budget.
        let mut bytes = header(&[]);
        bytes.push(1);
        bone(&mut bytes, "root", None, 0);
        bytes.push(0); // 0 slots
        bytes.push(1); // 1 IK constraint
        wire_string(&mut bytes, "ik0");
        bytes.push(0); // CONSTRAINT_IK
        bytes.extend([1, 0, 0, 0]); // 1 bone [0], target 0, flags 0
        bytes.push(0); // 0 default skin slots
        bytes.push(1); // 1 named skin
        wire_string(&mut bytes, "heavy");
        bytes.push(0); // 0 skin bones
        bytes.push(200); // 200 skin constraint entries (~3200 B > 1024 B budget)
        bytes.extend(std::iter::repeat_n(0u8, 200));
        bytes.extend([0, 0, 0]); // 0 skin slots, 0 events, 0 animations
        assert_limit(
            SkeletonData::from_skel_bytes_with_limits(
                &bytes,
                1.0,
                LoadLimits {
                    max_decoded_bytes: 1024,
                    ..LoadLimits::default()
                },
            ),
            "max_decoded_bytes",
        );

        // 2. Binary physics constraint with NaN mass_inverse must fail validate().
        let mut nan_phys = header(&[]);
        nan_phys.push(1);
        bone(&mut nan_phys, "root", None, 0);
        nan_phys.push(0); // 0 slots
        nan_phys.push(1); // 1 physics constraint
        wire_string(&mut nan_phys, "ph");
        nan_phys.push(3); // CONSTRAINT_PHYSICS
        nan_phys.push(0); // bone 0
        nan_phys.push(128); // flags: write mass_inverse
        nan_phys.push(60); // fps
        nan_phys.extend(0.5f32.to_be_bytes()); // inertia
        nan_phys.extend(100.0f32.to_be_bytes()); // strength
        nan_phys.extend(0.85f32.to_be_bytes()); // damping
        nan_phys.extend(f32::NAN.to_be_bytes()); // mass_inverse = NaN
        nan_phys.extend(0.0f32.to_be_bytes()); // wind
        nan_phys.extend(0.0f32.to_be_bytes()); // gravity
        nan_phys.push(0); // global flags
        nan_phys.extend([0, 0, 0, 0]); // default skin, named skins, events, animations
        assert!(matches!(
            SkeletonData::from_skel_bytes(&nan_phys),
            Err(Error::Validation { message }) if message.contains("mass_inverse")
        ));
    }

    #[test]
    fn binary_string_table_repeated_attachment_refs_respect_decoded_bytes_budget() {
        let mut bytes = Vec::new();
        bytes.extend([0u8; 8]);
        wire_string(&mut bytes, "4.3.00");
        floats(&mut bytes, &[0.0, 0.0, 2.0, 2.0, 100.0]);
        bytes.push(0); // nonessential = false

        // String table with 1 large string (16 KiB).
        bytes.push(1);
        let big = "A".repeat(16 * 1024);
        let mut len = (big.len() + 1) as u32;
        while len >= 0x80 {
            bytes.push(((len & 0x7f) as u8) | 0x80);
            len >>= 7;
        }
        bytes.push(len as u8);
        bytes.extend_from_slice(big.as_bytes());

        // 1 bone.
        bytes.push(1);
        bone(&mut bytes, "root", None, 0);

        // 64 slots each referencing string[0] (1-based ref = 1) as setup attachment (shared Arc).
        let slot_count = 64u8;
        bytes.push(slot_count);
        for i in 0..slot_count {
            wire_string(&mut bytes, &format!("s{i}"));
            bytes.push(0); // bone 0
            bytes.extend([0xff; 8]);
            bytes.extend([1, 0]); // string ref 1, blend normal
        }

        // 0 constraints.
        bytes.push(0);

        // Default skin: 64 slot buckets, each with 1 region attachment referencing string[0] as
        // placeholder/name/path (each materializes 3x 16 KiB owned Strings -> ~3 MiB total).
        bytes.push(slot_count);
        for i in 0..slot_count {
            bytes.push(i); // slot_idx
            bytes.push(1); // 1 attachment in slot
            bytes.push(1); // placeholder = string ref 1
            bytes.push(0); // flags = ATTACHMENT_REGION (name = placeholder, path = name)
            floats(&mut bytes, &[0.0, 0.0, 1.0, 1.0, 10.0, 10.0]);
        }
        bytes.extend([0, 0, 0]); // named skins, events, animations

        assert_limit(
            SkeletonData::from_skel_bytes_with_limits(
                &bytes,
                1.0,
                LoadLimits {
                    max_decoded_bytes: 512 * 1024,
                    ..LoadLimits::default()
                },
            ),
            "max_decoded_bytes",
        );
    }
}

#[cfg(feature = "json")]
#[test]
fn json_curves_reject_extreme_exponent_overflow_instead_of_nan() {
    let json = r#"{
      "skeleton": { "spine": "4.3.00" },
      "bones": [{ "name": "root" }],
      "animations": {
        "a": {
          "bones": {
            "root": {
              "rotate": [
                { "time": 0, "value": 0, "curve": [0e500, 0, 0.5, 1] },
                { "time": 1, "value": 90 }
              ]
            }
          }
        }
      }
    }"#;
    // `0e500` parses as finite `0.0` in serde_json (not NaN); `1e500` overflows to non-finite.
    let parsed_zero = SkeletonData::from_json_str(json).expect("0e500 must be finite 0.0, not NaN");
    let anim = parsed_zero.find_animation("a").unwrap();
    let spine2d::Timeline::Bone(spine2d::BoneTimeline::Rotate(rot)) = &anim.timelines()[0] else {
        panic!("expected rotate");
    };
    assert!(matches!(
        rot.frames[0].curve,
        spine2d::Curve::Bezier { cx1, .. } if cx1 == 0.0 && cx1.is_finite()
    ));

    let overflow_json = json.replace("0e500", "1e40");
    assert!(matches!(
        SkeletonData::from_json_str(&overflow_json),
        Err(Error::JsonInvalidCurve { .. })
    ));
}

#[test]
fn atlas_handles_utf8_bom_strict_tuples_and_filter_ssot() {
    use spine2d::{Atlas, AtlasFilter};

    let bom_atlas = "\u{feff}page.png\nsize: 32, 32\nhead\n  bounds: 0, 0, 16, 16\n";
    let atlas = Atlas::parse(bom_atlas).expect("BOM atlas must parse");
    assert_eq!(atlas.pages()[0].name, "page.png");
    assert!(atlas.find_region("head").is_some());

    let extra_token = "page.png\nsize: 32, 32\nhead\n  bounds: 0, 0, 16, 16, 99\n";
    assert!(matches!(
        Atlas::parse(extra_token),
        Err(Error::AtlasParse { .. })
    ));

    let extra_filter =
        "page.png\nsize: 16, 16\nfilter: Linear, Linear, Extra\nreg\nbounds: 0, 0, 8, 8\n";
    assert!(matches!(
        Atlas::parse(extra_filter),
        Err(Error::AtlasParse { .. })
    ));

    // Verify OpenGL / Spine filter SSOT across all variants.
    assert!(!AtlasFilter::Nearest.mag_is_linear());
    assert!(!AtlasFilter::Nearest.min_is_linear());
    assert!(!AtlasFilter::Nearest.mipmap_is_linear());
    assert!(!AtlasFilter::Nearest.uses_mipmaps());

    assert!(AtlasFilter::Linear.mag_is_linear());
    assert!(AtlasFilter::Linear.min_is_linear());
    assert!(!AtlasFilter::Linear.mipmap_is_linear());
    assert!(!AtlasFilter::Linear.uses_mipmaps());

    assert!(AtlasFilter::MipMapLinearNearest.mag_is_linear());
    assert!(AtlasFilter::MipMapLinearNearest.min_is_linear());
    assert!(!AtlasFilter::MipMapLinearNearest.mipmap_is_linear());
    assert!(AtlasFilter::MipMapLinearNearest.uses_mipmaps());

    assert!(!AtlasFilter::MipMapNearestLinear.mag_is_linear());
    assert!(!AtlasFilter::MipMapNearestLinear.min_is_linear());
    assert!(AtlasFilter::MipMapNearestLinear.mipmap_is_linear());
    assert!(AtlasFilter::MipMapNearestLinear.uses_mipmaps());

    assert!(AtlasFilter::MipMapLinearLinear.mag_is_linear());
    assert!(AtlasFilter::MipMapLinearLinear.min_is_linear());
    assert!(AtlasFilter::MipMapLinearLinear.mipmap_is_linear());
    assert!(AtlasFilter::MipMapLinearLinear.uses_mipmaps());
}
