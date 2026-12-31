//! One raw atlas input, one independent transparent MOV stream per slot.
use super::*;
use crate::{encode::fps::Fps, normalize::RenderConfig, output::RenderOutputKind};
use ovrley_widgets::model::standard_metrics::{display_type_layout_mode, DisplayTypeLayoutMode};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::PathBuf,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Options {
    filenames: HashMap<String, String>,
    padding: u32,
    ntsc: bool,
    sync_offset: f64,
}

#[derive(Clone, Debug)]
struct Output {
    name: String,
    metadata: Value,
}

#[derive(Clone, Debug)]
pub(crate) struct IndividualExport {
    outputs: Vec<Output>,
    padding: u32,
    pub(crate) fps: Fps,
    start: f64,
    end: f64,
    sync_offset: f64,
}

fn valid_filename(name: &str) -> bool {
    let Some(stem) = name.strip_suffix(".mov") else {
        return false;
    };
    let device = stem.split('.').next().unwrap().trim().to_ascii_uppercase();
    !stem.is_empty()
        && stem.trim() == stem
        && !stem.ends_with('.')
        && !stem
            .chars()
            .any(|ch| ch.is_control() || r#"<>:"/\|?*"#.contains(ch))
        && !matches!(
            device.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
        )
        && !["COM", "LPT"].iter().any(|prefix| {
            device
                .strip_prefix(prefix)
                .is_some_and(|s| s.chars().count() == 1 && "0123456789¹²³".contains(s))
        })
}

impl IndividualExport {
    /// Capture editor IDs before validation discards presentation-only metadata.
    pub(crate) fn parse(raw: &Value, config: &RenderConfig) -> CoreResult<Option<Self>> {
        let Some(options) = raw.get("individual") else {
            return Ok(None);
        };
        let Options {
            mut filenames,
            padding,
            ntsc,
            sync_offset,
        } = serde_json::from_value(options.clone())
            .map_err(|e| CoreError::Config(format!("Individual widgets: {e}")))?;
        let scene = &config.scene;
        if scene.composite_video_path.is_some()
            || padding > 8192
            || (ntsc && ![24., 30., 60., 120.].contains(&scene.fps))
        {
            return Err(CoreError::Config(
                "Invalid individual widget mode, padding (0–8192 px) or broadcast rate".into(),
            ));
        }
        let mut names = HashSet::new();
        let mut layers = Vec::new();
        // Stable order of ExportWidgets::layers, including the two value layout passes.
        for (collection, kind) in [
            ("backdrops", "backdrop"),
            ("rasters", "raster"),
            ("labels", "label"),
            ("values", ""),
            ("plots", ""),
        ] {
            let rows = raw[collection]
                .as_array()
                .ok_or_else(|| CoreError::Config(format!("Missing {collection}")))?;
            for (index, row) in rows.iter().enumerate() {
                let id = row["id"]
                    .as_str()
                    .filter(|id| !id.is_empty())
                    .ok_or_else(|| CoreError::Config(format!("Missing {collection} widget ID")))?;
                let name = filenames.remove(id).ok_or_else(|| {
                    CoreError::Config(format!("Missing or duplicate widget ID {id}"))
                })?;
                if !valid_filename(&name) || !names.insert(name.to_lowercase()) {
                    return Err(CoreError::Config(format!(
                        "Invalid or duplicate MOV filename: {name}"
                    )));
                }
                let ty = if kind.is_empty() {
                    row["value"]
                        .as_str()
                        .ok_or_else(|| CoreError::Config("Missing widget type".into()))?
                } else {
                    kind
                };
                let rank = match collection {
                    "backdrops" => 0,
                    "rasters" => 2,
                    "labels" => 3,
                    "values" => match display_type_layout_mode(config.values[index].display_type) {
                        DisplayTypeLayoutMode::Intrinsic => 4,
                        DisplayTypeLayoutMode::Boxed => 5,
                    },
                    _ => match ty {
                        "map" => 1,
                        "course" => 6,
                        "elevation" => 7,
                        "diving_profile" => 8,
                        "rolling_chart" => 9,
                        _ => return Err(CoreError::Config(format!("Unsupported plot {ty}"))),
                    },
                };
                let metadata = json!({"id":id,"type":ty,"display_mode":row["display_type"],"lap_timer_mode":row["lap_timer_mode"],
                    "filename":name,"canvas_position":{"x":row["x"],"y":row["y"]}});
                layers.push((rank, Output { name, metadata }));
            }
        }
        if layers.is_empty() || !filenames.is_empty() {
            return Err(CoreError::Config(
                "Widget selection does not match the render configuration".into(),
            ));
        }
        layers.sort_by_key(|(rank, _)| *rank);
        let fps = if ntsc {
            Fps::new(scene.fps as u32 * 1000, 1001)?
        } else {
            Fps::new(scene.fps as u32, 1)?
        };
        Ok(Some(Self {
            outputs: layers.into_iter().map(|(_, output)| output).collect(),
            padding,
            fps,
            start: scene.start,
            end: scene.end,
            sync_offset,
        }))
    }

    pub(crate) fn target(&self, directory: &str) -> CoreResult<RenderOutputTarget> {
        let dir = Path::new(directory);
        if !dir.is_absolute() || !dir.is_dir() {
            return Err(CoreError::Config("Select an existing output folder".into()));
        }
        for name in self
            .outputs
            .iter()
            .map(|o| o.name.as_str())
            .chain(["manifest.json"])
        {
            if dir.join(name).exists() {
                return Err(CoreError::Config(format!(
                    "{name} already exists. Choose a different folder or filename."
                )));
            }
        }
        RenderOutputTarget::validate(
            &dir.join(&self.outputs[0].name).to_string_lossy(),
            RenderOutputKind::Transparent,
            false,
        )
    }
}

fn io_error(e: std::io::Error) -> CoreError {
    CoreError::Encode(format!("Individual widget export: {e}"))
}

/// Only job-owned files are removed. Hard links publish without replacing a racing writer.
struct Staging {
    dir: PathBuf,
    published: Vec<(PathBuf, same_file::Handle)>,
}
impl Drop for Staging {
    fn drop(&mut self) {
        for (path, owned) in &self.published {
            if same_file::Handle::from_path(path).is_ok_and(|current| &current == owned) {
                if let Err(e) = fs::remove_file(path) {
                    log::warn!("Widget rollback: {e}");
                }
            }
        }
        if let Err(e) = fs::remove_dir_all(&self.dir) {
            log::warn!("Widget staging cleanup: {e}")
        }
    }
}

impl Staging {
    fn new(parent: &Path) -> CoreResult<Self> {
        let dir = parent.join(format!(
            ".ovrley-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&dir).map_err(io_error)?;
        Ok(Self {
            dir,
            published: vec![],
        })
    }
    fn publish(mut self, job: &IndividualExport, controller: &RenderController) -> CoreResult<()> {
        for name in job
            .outputs
            .iter()
            .map(|o| o.name.as_str())
            .chain(["manifest.json"])
        {
            controller.check_cancelled()?;
            let dest = self.dir.parent().unwrap().join(name);
            let source = self.dir.join(name);
            let handle = same_file::Handle::from_path(&source).map_err(io_error)?;
            match fs::hard_link(&source, &dest) {
                Ok(()) => self.published.push((dest, handle)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    return Err(CoreError::OutputExists(dest.display().to_string()))
                }
                Err(_) => {
                    // Removable drives such as exFAT have no hard links. Copy the finished
                    // bitstream exclusively, keeping an identity handle for safe rollback.
                    use std::io::{Read, Write};
                    let mut input = fs::File::open(&source).map_err(io_error)?;
                    let file = fs::File::create_new(&dest)
                        .map_err(|e| CoreError::Encode(format!("Cannot publish {name}: {e}")))?;
                    let output = same_file::Handle::from_file(file).map_err(io_error)?;
                    self.published.push((dest, output));
                    let output = self.published.last_mut().unwrap().1.as_file_mut();
                    let mut buffer = vec![0; 1024 * 1024];
                    loop {
                        controller.check_cancelled()?;
                        let n = input.read(&mut buffer).map_err(io_error)?;
                        if n == 0 {
                            break;
                        }
                        output.write_all(&buffer[..n]).map_err(io_error)?;
                    }
                    output.sync_all().map_err(io_error)?;
                }
            }
        }
        controller.check_cancelled()?;
        self.published.clear();
        Ok(())
    }
}

impl IndividualExport {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn encode(
        &self,
        binary: &Path,
        export: &ExportWidgets<'_>,
        render: TransparentRenderPlan,
        controller: &RenderController,
        target: &RenderOutputTarget,
        frames: &[usize],
        source: Option<&str>,
        profiler: &mut RenderProfiler,
    ) -> CoreResult<String> {
        let plan = export.individual_atlas(frames, profiler, controller)?;
        let atlas = export.prepare_atlas(plan, profiler)?;
        let stage = Staging::new(target.path().parent().unwrap())?;
        let first = stage.dir.join(&self.outputs[0].name);
        let temp_target = RenderOutputTarget::validate(
            &first.to_string_lossy(),
            RenderOutputKind::Transparent,
            false,
        )?;
        let size = export.frame_size();
        let ff = &render.ffmpeg;
        let mut args = ff.raw_input(atlas.plan(), &render.container_fps, "rgba");
        args.extend(["-n".into(), "-filter_threads".into(), "1".into()]);
        let mut widgets = Vec::new();
        if self.outputs.len() != atlas.plan().slots().len() {
            return Err(CoreError::Render("Widget layer count changed".into()));
        }
        let pad = self.padding as i32;
        for (index, (slot, output)) in atlas.plan().slots().iter().zip(&self.outputs).enumerate() {
            if slot.layers != [index] {
                return Err(CoreError::Render("Unexpected shared widget layer".into()));
            }
            let (w, h) = (slot.scene.width(), slot.scene.height());
            let (width, height) = (w + 2 * pad, h + 2 * pad);
            let (x, y) = (slot.atlas_origin.x, slot.atlas_origin.y);
            let mut filter = format!("crop={w}:{h}:{x}:{y}:exact=1");
            if pad > 0 {
                filter.push_str(&format!(",pad={width}:{height}:{pad}:{pad}:color=black@0"));
            }
            if let Some(chain) = &ff.filter_complex {
                filter.push(',');
                filter.push_str(chain);
            }
            args.extend(["-map".into(), "0:v:0".into(), "-vf".into(), filter]);
            args.extend(ff.output_args.iter().cloned());
            args.extend([
                "-threads:v".into(),
                "1".into(),
                "-fps_mode".into(),
                "passthrough".into(),
                stage.dir.join(&output.name).to_string_lossy().into_owned(),
            ]);
            let mut metadata = output.metadata.clone();
            metadata["width"] = json!(width);
            metadata["height"] = json!(height);
            metadata["crop_origin"] = json!({"x":slot.scene.left-pad,"y":slot.scene.top-pad});
            metadata["center_on_canvas"] = json!({"x":slot.scene.left+w/2,"y":slot.scene.top+h/2});
            widgets.push(metadata);
        }
        let (num, den) = self.fps.divided_by(render.update_rate)?.components();
        let manifest = json!({"schema_version":1,"source_filename":source.and_then(|s|s.rsplit(['/', '\\']).next()),
        "canvas":{"width":size.width,"height":size.height},"fps":{"numerator":num,"denominator":den},
        "frame_count":render.output_frame_count,"update_rate":render.update_rate.get(),
        "range":{"start":self.start,"end":self.end},"timeline_offset":self.start-self.sync_offset,"sync_offset":self.sync_offset,
        "codec":ff.codec_id.metadata().external_name,"padding":pad,"anchor":"center","widgets":widgets});
        let pipeline = FramePipelinePlan {
            kind: PipelineKind::Transparent,
            frames: render.frames,
            atlas,
            pixel_format: OverlayPixelFormat::Rgba,
            output_frame_count: render.output_frame_count,
            cpu_cores_per_frame_worker: transparent_profile(ff.codec_id).cpu_cores_per_frame_worker,
            ffmpeg_args: args,
        };
        let encoding = VideoEncoding::Transparent(render);
        run_frame_pipeline(
            binary,
            export,
            pipeline,
            controller,
            &temp_target,
            &encoding,
            Arc::new(EncoderMonitor::default()),
            None,
        )?;
        for output in &self.outputs {
            diagnostics::verify_successful_output(&stage.dir.join(&output.name))?;
        }
        fs::write(stage.dir.join("manifest.json"), manifest.to_string()).map_err(io_error)?;
        stage.publish(self, controller)?;
        Ok(target.filename().to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn individual_publish_rolls_back_only_owned_files_on_collision() {
        let parent = Staging::new(&std::env::temp_dir()).unwrap();
        let stage = Staging::new(&parent.dir).unwrap();
        let job = IndividualExport {
            outputs: ["A.mov", "B.mov"]
                .into_iter()
                .map(|name| Output {
                    name: name.into(),
                    metadata: Value::Null,
                })
                .collect(),
            padding: 32,
            fps: Fps::new(30, 1).unwrap(),
            start: 0.,
            end: 1.,
            sync_offset: 0.,
        };
        for output in &job.outputs {
            fs::write(stage.dir.join(&output.name), b"encoded").unwrap();
        }
        fs::write(parent.dir.join("B.mov"), b"existing").unwrap();
        assert!(stage.publish(&job, &RenderController::default()).is_err());
        assert_eq!(fs::read(parent.dir.join("B.mov")).unwrap(), b"existing");
        assert_eq!(fs::read_dir(&parent.dir).unwrap().count(), 1);
    }
}
