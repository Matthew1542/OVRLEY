use super::*;
use crate::{
    encode::pipeline::{encode_video, individual::IndividualExport, VideoEncodingRequest},
    normalize::parse_config_value,
    render_jobs::planning::plan_single_with_outputs,
};
use serde_json::{json, Value};

fn request() -> Value {
    let speed = json!({"x":120,"y":110,"prefix":"","suffix":"","decimals":0,"display_type":"text","unit_color":"#00ff00","show_icon":false,"icon_size":53,"icon_offset_x":-2,"icon_offset_y":0,"icon_color":"#c780ce","font":"Furore.otf","font_size":48,"color":"#ff0000","opacity":0.8,"show_units":false,"display_unit":"kmh","id":"one","value":"speed","content_alignment":"left"});
    let mut second = speed.clone();
    second["id"] = json!("two");
    second["color"] = json!("#00ff00");
    json!({"scene":{"scale":1,"opacity":1,"shadow_strength":0,"shadow_distance":0,"shadow_color":"#000000","border_color":"#000000","border_thickness":0,"width":640,"height":360,"fps":60,"start":0.1,"end":0.4,"update_rate":1,"custom_export_range_active":true,"ffmpeg":{"codec":"qtrle"}},
        "backdrops":[],"labels":[],"rasters":[],"plots":[],"values":[speed,second],
        "individual":{"padding":32,"ntsc":true,"sync_offset":0.05,"filenames":{"one":"Speed_01.mov","two":"Speed_02.mov"}}})
}

fn run(
    paths: &AppPaths,
    dir: &Path,
    raw: &Value,
    controller: &RenderController,
) -> crate::error::CoreResult<Value> {
    let activity=crate::activity::vbo::parse_vbo_activity_reader(
        "[column names]\nelapsed_time lat long velocity\n[data]\n0 1200 3000 3\n0.1 1200 3000 5\n0.2 1200 3000 88\n0.3 1200 3000 123\n0.5 1200 3000 130\n".as_bytes(),"synthetic.vbo",None)?.parsed_activity;
    export_activity(paths, dir, raw, controller, &activity)
}

fn export_activity(
    paths: &AppPaths,
    dir: &Path,
    raw: &Value,
    controller: &RenderController,
    activity: &ParsedActivity,
) -> crate::error::CoreResult<Value> {
    let config = parse_config_value(raw)?;
    let job = IndividualExport::parse(raw, &config)?.unwrap();
    let target = job.target(dir.to_str().unwrap())?;
    let plan = plan_single_with_outputs(
        config,
        validate_render_activity(activity)?,
        None,
        None,
        Some(job),
    )?;
    let dense = plan.prepare_activity(activity)?;
    let VideoRenderModePlan::Transparent(render) = plan.mode else {
        unreachable!()
    };
    encode_video(
        paths,
        &plan.config,
        activity,
        &dense,
        controller,
        &target,
        VideoEncodingRequest::Transparent(render),
        None,
    )?;
    Ok(serde_json::from_slice(&fs::read(dir.join("manifest.json")).unwrap()).unwrap())
}

#[test]
fn individual_overlapping_speed_streams_match_single_exports() {
    let paths = test_paths();
    let root = paths.temp_dir.join(format!(
        "individual-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&root).unwrap();
    let controller = RenderController::default();
    let mut raw = request();
    let manifest = run(&paths, &root, &raw, &controller).unwrap();
    assert_eq!(
        manifest["fps"],
        json!({"numerator":60000,"denominator":1001})
    );
    assert_eq!(manifest["frame_count"], 18);
    assert_eq!(manifest["timeline_offset"], 0.05);
    assert_eq!(manifest["source_filename"], "synthetic.vbo");
    assert!(run(&paths, &root, &raw, &controller).is_err());
    let mut timestamps = None;
    for (i, widget) in manifest["widgets"].as_array().unwrap().iter().enumerate() {
        let file = widget["filename"].as_str().unwrap();
        let video = root.join(file);
        let probe = Command::new(
            resolve_ffmpeg_binary(&paths.repo_root)
                .unwrap()
                .with_file_name(if cfg!(windows) {
                    "ffprobe.exe"
                } else {
                    "ffprobe"
                }),
        )
        .args([
            "-v",
            "error",
            "-show_entries",
            "stream=avg_frame_rate,nb_frames:frame=pts_time",
            "-of",
            "json",
        ])
        .arg(&video)
        .output()
        .unwrap();
        assert!(probe.status.success());
        let info: Value = serde_json::from_slice(&probe.stdout).unwrap();
        assert_eq!(info["streams"][0]["avg_frame_rate"], "60000/1001");
        assert_eq!(info["frames"].as_array().unwrap().len(), 18);
        assert_eq!(
            &info["frames"],
            timestamps.get_or_insert(info["frames"].clone())
        );
        let pixels = decode_as(&paths, &video, "rgba");
        let w = widget["width"].as_u64().unwrap() as usize;
        let h = widget["height"].as_u64().unwrap() as usize;
        assert_eq!(pixels.len(), w * h * 4 * 18);
        let mut widths = std::collections::HashSet::new();
        for frame in pixels.chunks_exact(w * h * 4) {
            let mut right = 0;
            for (p, c) in frame.chunks_exact(4).enumerate().filter(|(_, c)| c[3] != 0) {
                assert!(p % w >= 32 && p % w < w - 32 && p / w >= 32 && p / w < h - 32);
                assert_eq!(c[1 - i], 0);
                right = right.max(p % w);
            }
            assert!(right > 0);
            widths.insert(right);
        }
        assert!(widths.len() > 1);
        let mut single = request();
        single["values"].as_array_mut().unwrap().remove(1 - i);
        single["individual"]["filenames"] = json!({(widget["id"].as_str().unwrap()):file});
        let dir = root.join(i.to_string());
        fs::create_dir(&dir).unwrap();
        run(&paths, &dir, &single, &RenderController::default()).unwrap();
        assert_eq!(pixels, decode_as(&paths, &dir.join(file), "rgba"));
    }
    let empty = root.join("empty");
    fs::create_dir(&empty).unwrap();
    raw["individual"]["filenames"]["two"] = json!("speed_01.mov");
    assert!(run(&paths, &empty, &raw, &controller).is_err());
    let mut invalid = request();
    invalid["scene"]["ffmpeg"]["pix_fmt"] = json!("invalid_pixel_format");
    assert!(run(&paths, &empty, &invalid, &RenderController::default()).is_err());
    assert_eq!(fs::read_dir(&empty).unwrap().count(), 0);
    controller
        .cancel_flag()
        .store(true, std::sync::atomic::Ordering::SeqCst);
    assert!(matches!(
        run(&paths, &empty, &request(), &controller),
        Err(crate::error::CoreError::Cancelled)
    ));
    assert_eq!(fs::read_dir(&empty).unwrap().count(), 0);
    fs::remove_dir_all(root).unwrap();
}

fn lap_request() -> Value {
    let mut raw = request();
    raw["values"][1] = json!({"id":"two","value":"lap_timer","display_type":"lap_timer","lap_timer_mode":"lap_log",
        "x":0,"y":0,"font":"Inter.ttf","font_size":30,"color":"#abcdef","label_font":"Teko.ttf","label_font_size":18,
        "label_color":"#123456","opacity":1,"show_label":true,"label":"Lap Times","positive_delta_color":"#00ff00",
        "negative_delta_color":"#ff0000","decimals":3,"lap_log_rows": 0, "renumber_laps": true});
    raw["individual"]["filenames"]["two"] = json!("History.mov");
    raw["scene"]["update_rate"] = json!(2);
    raw
}

#[test]
fn individual_lap_history_grows_inside_a_fixed_padded_crop() {
    let paths = test_paths();
    let dir = paths.temp_dir.join(format!(
        "history-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&dir).unwrap();
    let activity=crate::activity::vbo::parse_vbo_activity_reader(
        "[comments]\nGenerated by RaceBox\n[laptiming]\nStart 1200 3000 1200.01 3000\n[column names]\nelapsed_time lat long velocity\n[data]\n0 1200.005 2999.999 5\n0.1 1200.005 3000.001 6\n0.2 1200.005 2999.999 7\n0.3 1200.005 3000.001 8\n0.4 1200.005 2999.999 9\n0.5 1200.005 3000.001 10\n".as_bytes(),"synthetic.vbo",None).unwrap().parsed_activity;
    let raw = lap_request();
    let manifest =
        export_activity(&paths, &dir, &raw, &RenderController::default(), &activity).unwrap();
    assert_eq!(
        manifest["fps"],
        json!({"numerator":30000,"denominator":1001})
    );
    let widget = &manifest["widgets"][1];
    assert_eq!(widget["lap_timer_mode"], "lap_log");
    assert!(widget["crop_origin"]["x"].as_i64().unwrap() < 0);
    let w = widget["width"].as_u64().unwrap() as usize;
    let h = widget["height"].as_u64().unwrap() as usize;
    let pixels = decode_as(&paths, &dir.join("History.mov"), "rgba");
    assert_eq!(pixels.len(), 9 * w * h * 4);
    let rows: Vec<_> = pixels
        .chunks_exact(w * h * 4)
        .map(|frame| {
            frame
                .chunks_exact(w * 4)
                .filter(|row| row.chunks_exact(4).any(|px| px[3] > 0))
                .count()
        })
        .collect();
    assert!(rows[8] > rows[0]);
    fs::remove_dir_all(dir).unwrap();
}
