//! ONNX Runtime sessions of the models, each with its own input layout and output decoding.
use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use ort::session::{RunOptions, Session, SessionInputValue, builder::GraphOptimizationLevel, builder::SessionBuilder};
use ort::value::{DynValue, Tensor, TensorRef};

use crate::frame::{Frame, Rect};

pub(crate) fn ort_error<E: std::fmt::Display>(error: E) -> anyhow::Error {
    anyhow!("ONNX Runtime: {error}")
}

/// `threads` 0 lets ONNX Runtime use every core; the small models run one thread each, beside
/// other workers.
pub(crate) fn session(path: &Path, threads: usize) -> Result<Session> {
    builder(threads)?.commit_from_file(path).map_err(ort_error).with_context(|| format!("Loading {}", path.display()))
}

/// The session of a model whose file is in memory.
pub(crate) fn session_of(model: &[u8]) -> Result<Session> {
    builder(0)?.commit_from_memory(model).map_err(ort_error).context("Loading a model")
}

fn builder(threads: usize) -> Result<SessionBuilder> {
    crate::runtime::require()?;
    let mut builder = Session::builder()
        .map_err(ort_error)?
        .with_optimization_level(GraphOptimizationLevel::Level3)
        .map_err(ort_error)?;
    if threads > 0 {
        builder = builder.with_intra_threads(threads).map_err(ort_error)?;
    }
    // Threads that wait for each other in a loop take the processor from everything else, the most on a busy computer.
    builder.with_intra_op_spinning(false).map_err(ort_error)
}

/// Whether the models that enlarge pictures and follow objects run on the graphics chip: on a Mac's, through Core ML.
pub(crate) const HAS_CHIP: bool = cfg!(target_os = "macos");

/// A builder of sessions on the graphics chip, with the sizes the model leaves open set to `sizes`; an error where
/// there is no Core ML. iOS takes the chip from an app in the background, so runs go through `with_chip`.
#[cfg_attr(not(target_vendor = "apple"), allow(unused_variables))]
pub(crate) fn chip_builder(sizes: &[(&str, i64)]) -> Result<SessionBuilder> {
    #[cfg(target_vendor = "apple")]
    {
        use ort::ep::coreml::{ComputeUnits, CoreML, ModelFormat};
        let chip = CoreML::default()
            .with_model_format(ModelFormat::MLProgram)
            .with_compute_units(ComputeUnits::CPUAndGPU)
            .with_static_input_shapes(true)
            .build()
            .error_on_failure();
        crate::runtime::require()?;
        let mut builder = Session::builder().map_err(ort_error)?.with_execution_providers([chip]).map_err(ort_error)?;
        for (name, size) in sizes {
            builder = builder.with_dimension_override(*name, *size).map_err(ort_error)?;
        }
        Ok(builder)
    }
    #[cfg(not(target_vendor = "apple"))]
    bail!("No model runs on this graphics chip")
}

/// The session of `path` on the graphics chip (`chip_builder`), where the chip takes it.
pub(crate) fn chip(path: &Path, sizes: &[(&str, i64)]) -> Option<Session> {
    if !HAS_CHIP {
        return None;
    }
    let built = chip_builder(sizes).and_then(|mut builder| builder.commit_from_file(path).map_err(ort_error));
    built.inspect_err(|error| log::warn!("Running {} on the processor: {error:#}", path.display())).ok()
}

/// The graphics chip's session of a model the processor can run as well, for a video, whose pictures all have one size.
/// The chip takes seconds to get ready, so it does on a thread of its own once a few pictures came, and the processor
/// goes on meanwhile.
#[derive(Default)]
struct Chip {
    size: (usize, usize),
    seen: usize,
    making: Option<JoinHandle<Result<Session>>>,
    session: Option<Session>,
}

/// Whether an iPhone's graphics chip looks at videos for people and faces. A simulator has no Core ML for it, and a
/// computer's processor is quick enough.
const DRAWS_VIDEO: bool = cfg!(all(target_os = "ios", not(target_abi = "sim")));
/// Pictures of one size after which more are likely to come.
const VIDEO: usize = 12;

impl Chip {
    /// The session for the next picture, of `size`, once it is there; `make` makes it and runs it once, which takes the
    /// longest.
    fn next(
        &mut self,
        size: (usize, usize),
        make: impl FnOnce() -> Result<Session> + Send + 'static,
    ) -> Option<&mut Session> {
        if self.size != size {
            *self = Self { size, ..Self::default() };
        }
        self.seen += 1;
        if self.seen == VIDEO && DRAWS_VIDEO {
            self.making = std::thread::Builder::new().name("chip".into()).spawn(make).ok();
        }
        if let Some(made) = self.making.take_if(|making| making.is_finished()) {
            match made.join() {
                Ok(Ok(session)) => self.session = Some(session),
                Ok(Err(error)) => log::warn!("Going on on the processor: {error:#}"),
                Err(_) => log::warn!("Going on on the processor: getting the chip ready crashed"),
            }
        }
        self.session.as_mut()
    }

    /// Leaves the rest to the processor after a run that failed with `error`, unless `cancel` ended it.
    fn give_up(&mut self, error: &anyhow::Error, cancel: &AtomicBool) -> Result<()> {
        check_cancel(cancel)?;
        log::warn!("Going on on the processor: {error:#}");
        self.session = None;
        Ok(())
    }
}

/// Waits until the app may use the graphics chip and keeps it from being taken away during a run.
pub(crate) fn with_chip<T>(cancel: &AtomicBool, run: impl FnOnce() -> Result<T>) -> Result<T> {
    let _running = nuzky_engine::hold::drawing(cancel);
    check_cancel(cancel)?;
    run()
}

pub(crate) fn check_cancel(cancel: &AtomicBool) -> Result<()> {
    if cancel.load(Ordering::Relaxed) {
        bail!("CANCELLED: job cancelled");
    }
    Ok(())
}

/// One float output, owned.
pub(crate) struct Output {
    pub shape: Vec<i64>,
    pub data: Vec<f32>,
}

/// Runs a model on one float tensor and copies its float outputs, in the model's output order.
/// A watcher stops the run within a few tens of milliseconds of `cancel`, even mid-inference.
pub(crate) fn run(session: &mut Session, shape: &[usize], input: &[f32], cancel: &AtomicBool) -> Result<Vec<Output>> {
    cancellable(cancel, |options| {
        let tensor = TensorRef::from_array_view((shape.to_vec(), input)).map_err(ort_error)?;
        let outputs = session.run_with_options(ort::inputs![tensor], options).map_err(ort_error)?;
        outputs
            .iter()
            .map(|(_, value)| {
                let (shape, data) = value.try_extract_tensor::<f32>().map_err(ort_error)?;
                Ok(Output { shape: shape.to_vec(), data: data.to_vec() })
            })
            .collect::<Result<Vec<_>>>()
    })
}

/// Runs `run` with options a watcher terminates within a few tens of milliseconds of `cancel`, even mid-inference.
pub(crate) fn cancellable<T>(cancel: &AtomicBool, run: impl FnOnce(&RunOptions) -> Result<T>) -> Result<T> {
    check_cancel(cancel)?;
    let options = RunOptions::new().map_err(ort_error)?;
    let done = AtomicBool::new(false);
    let result = std::thread::scope(|scope| {
        let watcher = scope.spawn(|| {
            while !done.load(Ordering::Acquire) {
                if cancel.load(Ordering::Relaxed) {
                    let _ = options.terminate();
                    return;
                }
                std::thread::park_timeout(Duration::from_millis(20));
            }
        });
        let result = run(&options);
        done.store(true, Ordering::Release);
        watcher.thread().unpark();
        result
    });
    // A terminated run fails; report it as the cancellation it was.
    check_cancel(cancel)?;
    result
}

/// One face found by YuNet, in the pixels of the frame it looked at.
#[derive(Clone, Debug)]
pub struct Detection {
    pub rect: Rect,
    pub score: f32,
    /// Right eye, left eye, nose tip, right and left mouth corner (the person's sides).
    pub points: [[f32; 2]; 5],
}

impl Detection {
    pub fn scaled(&self, k: f32) -> Detection {
        Detection { rect: self.rect.map(|v| v * k), score: self.score, points: self.points.map(|p| p.map(|v| v * k)) }
    }
}

/// YuNet (OpenCV Zoo): BGR 0..255 in, padded to a multiple of 32; decoding follows OpenCV's
/// `FaceDetectorYN`.
///
/// In a video an iPhone's graphics chip looks, on an iPhone 17 in a third of the time.
pub struct Yunet {
    processor: Session,
    file: PathBuf,
    chip: Chip,
}

const YUNET_STRIDES: [usize; 3] = [8, 16, 32];
const YUNET_MIN_SCORE: f32 = 0.6;
const YUNET_NMS: f32 = 0.3;

impl Yunet {
    pub fn load(dir: &Path) -> Result<Self> {
        let file = crate::models::YUNET.path(dir);
        Ok(Self { processor: session(&file, 1)?, file, chip: Chip::default() })
    }

    fn look(&mut self, (pw, ph): (usize, usize), input: &[f32], cancel: &AtomicBool) -> Result<Vec<Output>> {
        let shape = [1, 3, ph, pw];
        if let Some(_running) = nuzky_engine::hold::drawing_now() {
            let file = self.file.clone();
            let make = move || {
                let sizes = [("height", ph as i64), ("width", pw as i64)];
                let mut session = chip_builder(&sizes)?.commit_from_file(file).map_err(ort_error)?;
                let (nothing, go_on) = (vec![0.0; 3 * ph * pw], AtomicBool::new(false));
                with_chip(&go_on, || run(&mut session, &shape, &nothing, &go_on))?;
                Ok(session)
            };
            if let Some(chip) = self.chip.next((pw, ph), make) {
                match run(chip, &shape, input, cancel) {
                    Ok(seen) => return Ok(seen),
                    Err(error) => self.chip.give_up(&error, cancel)?,
                }
            }
        }
        run(&mut self.processor, &shape, input, cancel)
    }

    pub fn detect(&mut self, frame: &Frame, cancel: &AtomicBool) -> Result<Vec<Detection>> {
        let (w, h) = (frame.width as usize, frame.height as usize);
        let (pw, ph) = (w.div_ceil(32) * 32, h.div_ceil(32) * 32);
        let mut input = vec![0f32; 3 * pw * ph];
        for y in 0..h {
            for x in 0..w {
                let p = &frame.rgba[(y * w + x) * 4..][..3];
                for (plane, c) in [2, 1, 0].into_iter().enumerate() {
                    input[plane * pw * ph + y * pw + x] = p[c] as f32;
                }
            }
        }
        let outputs = self.look((pw, ph), &input, cancel)?;
        if outputs.len() != 12 {
            bail!("Unexpected face detector outputs");
        }
        let mut found = Vec::new();
        for (i, stride) in YUNET_STRIDES.into_iter().enumerate() {
            let (cls, obj, bbox, kps) =
                (&outputs[i].data, &outputs[i + 3].data, &outputs[i + 6].data, &outputs[i + 9].data);
            let cols = pw / stride;
            for idx in 0..cls.len().min(obj.len()) {
                let score = (cls[idx].clamp(0.0, 1.0) * obj[idx].clamp(0.0, 1.0)).sqrt();
                if score < YUNET_MIN_SCORE {
                    continue;
                }
                let (c, r) = ((idx % cols) as f32, (idx / cols) as f32);
                let s = stride as f32;
                let b = &bbox[idx * 4..][..4];
                let (cx, cy) = ((c + b[0]) * s, (r + b[1]) * s);
                let (bw, bh) = (b[2].exp() * s, b[3].exp() * s);
                let k = &kps[idx * 10..][..10];
                let points = std::array::from_fn(|n| [(k[2 * n] + c) * s, (k[2 * n + 1] + r) * s]);
                found.push(Detection { rect: [cx - bw / 2.0, cy - bh / 2.0, bw, bh], score, points });
            }
        }
        found.sort_by(|a, b| b.score.total_cmp(&a.score));
        let mut kept: Vec<Detection> = Vec::new();
        for face in found {
            if kept.iter().all(|k| iou(k.rect, face.rect) <= YUNET_NMS) {
                kept.push(face);
            }
        }
        Ok(kept)
    }
}

pub fn iou(a: Rect, b: Rect) -> f32 {
    let w = (a[0] + a[2]).min(b[0] + b[2]) - a[0].max(b[0]);
    let h = (a[1] + a[3]).min(b[1] + b[3]) - a[1].max(b[1]);
    let both = w.max(0.0) * h.max(0.0);
    let union = a[2] * a[3] + b[2] * b[3] - both;
    if union <= 0.0 { 0.0 } else { both / union }
}

/// RGBA pixels as the planes of red, green and blue that models trained on ImageNet read.
pub fn normalised(rgba: &[u8]) -> Vec<f32> {
    const MEAN: [f32; 3] = [0.485, 0.456, 0.406];
    const STD: [f32; 3] = [0.229, 0.224, 0.225];
    let pixels = rgba.as_chunks::<4>().0;
    let mut planes = vec![0f32; 3 * pixels.len()];
    for (c, plane) in planes.chunks_exact_mut(pixels.len()).enumerate() {
        let table: [f32; 256] = std::array::from_fn(|v| (v as f32 / 255.0 - MEAN[c]) / STD[c]);
        plane.iter_mut().zip(pixels).for_each(|(out, p)| *out = table[p[c] as usize]);
    }
    planes
}

/// BiRefNet_lite: the whole frame squeezed to 1024², ImageNet normalisation, one logit per pixel.
pub struct BiRefNet(Session);

pub const BIREFNET_SIDE: usize = 1024;

impl BiRefNet {
    /// Without ONNX Runtime's memory arena and preplanned buffers, and with its hungriest steps taken in parts
    /// (`lean`), it needs about 1.25 GB at once instead of 2.1 GB; it runs inside the app.
    pub fn load(dir: &Path) -> Result<Self> {
        crate::runtime::require()?;
        let path = crate::models::BIREFNET.path(dir);
        let file = std::fs::read(&path).with_context(|| format!("Loading {}", path.display()))?;
        let model = crate::lean::lean(&file, BIREFNET_SIDE).unwrap_or(file);
        let session = Session::builder()
            .map_err(ort_error)?
            .with_memory_pattern(false)
            .map_err(ort_error)?
            .with_execution_providers([ort::ep::CPU::default().with_arena_allocator(false).build()])
            .map_err(ort_error)?
            .commit_from_memory(&model)
            .map_err(ort_error)
            .with_context(|| format!("Loading {}", path.display()))?;
        Ok(Self(session))
    }

    /// Foreground probability per pixel of a 1024×1024 grid over the frame.
    pub fn segment(&mut self, frame: &Frame, cancel: &AtomicBool) -> Result<Vec<f32>> {
        let n = BIREFNET_SIDE;
        let small = frame.resized(n as u32, n as u32);
        let outputs = run(&mut self.0, &[1, 3, n, n], &normalised(&small.rgba), cancel)?;
        let logits = outputs.into_iter().next().context("Subject mask model gave no output")?;
        if logits.data.len() != n * n {
            bail!("Unexpected subject mask size {:?}", logits.shape);
        }
        Ok(logits.data.into_iter().map(|v| 1.0 / (1.0 + (-v).exp())).collect())
    }
}

/// 478 face landmarks in the pixels of the frame, and the square crop the model saw.
pub struct Landmarks {
    pub points: Vec<[f32; 3]>,
    pub crop: Frame,
    /// Angle of the eye line in the frame, radians.
    pub roll: f32,
}

impl Landmarks {
    /// Head turn: the nose tip's offset from between the outer eye corners along the eye line, in eye widths; 0 faces
    /// the camera.
    pub fn yaw(&self) -> f32 {
        let (nose, right, left) = (self.points[1], self.points[33], self.points[263]);
        let (cos, sin) = (self.roll.cos(), self.roll.sin());
        let along = |q: [f32; 3]| q[0] * cos + q[1] * sin;
        let width = (along(left) - along(right)).abs().max(1e-3);
        (along(nose) - (along(left) + along(right)) / 2.0) / width
    }
}

/// MediaPipe Face Mesh V2 on a square crop around the face, turned so the eyes are level and
/// 1.5 times the face box, as MediaPipe's face landmarker crops.
pub struct FaceMesh(Session);

const MESH_SIDE: usize = 256;
const MESH_SCALE: f32 = 1.5;
const MESH_MIN_PRESENCE: f32 = 0.5;

impl FaceMesh {
    pub fn load(dir: &Path) -> Result<Self> {
        Ok(Self(session(&crate::models::FACE_MESH.path(dir), 1)?))
    }

    /// None when the model does not see a face in the crop after all.
    pub fn landmarks(&mut self, frame: &Frame, face: &Detection, cancel: &AtomicBool) -> Result<Option<Landmarks>> {
        self.landmarks_sampled(frame, face, 1, cancel)
    }

    /// As `landmarks`, averaging `taps` × `taps` points of the frame for each pixel of the crop, so a face much
    /// larger than the crop does not alias into it.
    pub fn landmarks_sampled(
        &mut self,
        frame: &Frame,
        face: &Detection,
        taps: usize,
        cancel: &AtomicBool,
    ) -> Result<Option<Landmarks>> {
        let [right_eye, left_eye] = [face.points[0], face.points[1]];
        let roll = (left_eye[1] - right_eye[1]).atan2(left_eye[0] - right_eye[0]);
        let (cx, cy) = (face.rect[0] + face.rect[2] / 2.0, face.rect[1] + face.rect[3] / 2.0);
        let side = face.rect[2].max(face.rect[3]) * MESH_SCALE;
        let (cos, sin) = (roll.cos(), roll.sin());
        let n = MESH_SIDE as f32;
        let to_frame = |u: f32, v: f32| {
            let (dx, dy) = ((u / n - 0.5) * side, (v / n - 0.5) * side);
            [cx + cos * dx - sin * dy, cy + sin * dx + cos * dy]
        };
        let mut input = Vec::with_capacity(MESH_SIDE * MESH_SIDE * 3);
        let mut rgba = Vec::with_capacity(MESH_SIDE * MESH_SIDE * 4);
        let taps = taps.max(1);
        for v in 0..MESH_SIDE {
            for u in 0..MESH_SIDE {
                let mut p = [0.0; 3];
                for j in 0..taps {
                    for i in 0..taps {
                        let (du, dv) = ((i as f32 + 0.5) / taps as f32, (j as f32 + 0.5) / taps as f32);
                        let [x, y] = to_frame(u as f32 + du, v as f32 + dv);
                        let q = frame.sample(x, y);
                        p = std::array::from_fn(|c| p[c] + q[c] / (taps * taps) as f32);
                    }
                }
                input.extend(p);
                rgba.extend(p.map(|c| (c * 255.0).round() as u8));
                rgba.push(255);
            }
        }
        let outputs = run(&mut self.0, &[1, MESH_SIDE, MESH_SIDE, 3], &input, cancel)?;
        // Outputs: landmarks (x, y, z in crop pixels), presence logit, tongue out.
        let [points, presence, ..] = &outputs[..] else { bail!("Unexpected face landmark outputs") };
        anyhow::ensure!(points.data.len() == 478 * 3, "Unexpected face landmark count {}", points.data.len());
        if 1.0 / (1.0 + (-presence.data[0]).exp()) < MESH_MIN_PRESENCE {
            return Ok(None);
        }
        let points = points
            .data
            .as_chunks::<3>()
            .0
            .iter()
            .map(|p| {
                let [x, y] = to_frame(p[0], p[1]);
                [x, y, p[2] * side / n]
            })
            .collect();
        let crop = Frame { width: MESH_SIDE as u32, height: MESH_SIDE as u32, rgba };
        Ok(Some(Landmarks { points, crop, roll }))
    }
}

/// What a cover cares about in a face, from MediaPipe's blendshapes, each 0..1 except `yaw`.
#[derive(Clone, Debug)]
pub struct Expression {
    /// The more closed eye.
    pub blink: f32,
    /// Mouth corners up. Some faces read as smiling at rest, so compare it with the same face.
    pub smile: f32,
    /// Gap between the inner lips over the mouth's inner width; about 0 when closed.
    pub lips_apart: f32,
    /// Lips pushed forward, as for an o or a u.
    pub purse: f32,
    /// Brows down, nose wrinkled, upper lip raised or mouth corners down.
    pub frown: f32,
    /// The eyes' strongest look away from straight ahead.
    pub look_away: f32,
    /// Head turn, `Landmarks::yaw`.
    pub yaw: f32,
}

/// MediaPipe Blendshape V2: 146 of the landmarks as (x, y) in image pixels, 52 scores out.
pub struct Blendshapes(Session);

impl Blendshapes {
    pub fn load(dir: &Path) -> Result<Self> {
        Ok(Self(session(&crate::models::BLENDSHAPES.path(dir), 1)?))
    }

    pub fn expression(&mut self, landmarks: &Landmarks, cancel: &AtomicBool) -> Result<Expression> {
        let input: Vec<f32> =
            BLENDSHAPE_LANDMARKS.iter().flat_map(|&i| [landmarks.points[i][0], landmarks.points[i][1]]).collect();
        let outputs = run(&mut self.0, &[1, BLENDSHAPE_LANDMARKS.len(), 2], &input, cancel)?;
        let s = &outputs.first().context("Expression model gave no output")?.data;
        anyhow::ensure!(s.len() == 52, "Unexpected expression output size {}", s.len());
        let smile = (s[MOUTH_SMILE_LEFT] + s[MOUTH_SMILE_RIGHT]) / 2.0;
        let looks = [EYE_LOOK_DOWN_LEFT, EYE_LOOK_IN_LEFT, EYE_LOOK_OUT_LEFT, EYE_LOOK_UP_LEFT];
        let look_away = looks.iter().flat_map(|&i| [s[i], s[i + 1]]).fold(0.0, f32::max);
        let p = &landmarks.points;
        let pair = |left: usize| (s[left] + s[left + 1]) / 2.0;
        let distance = |a: usize, b: usize| (p[a][0] - p[b][0]).hypot(p[a][1] - p[b][1]);
        let lips_apart =
            distance(UPPER_LIP_INNER, LOWER_LIP_INNER) / distance(MOUTH_INNER_RIGHT, MOUTH_INNER_LEFT).max(1e-3);
        Ok(Expression {
            blink: s[EYE_BLINK_LEFT].max(s[EYE_BLINK_RIGHT]),
            smile,
            lips_apart,
            purse: s[MOUTH_FUNNEL].max(s[MOUTH_PUCKER]),
            frown: [BROW_DOWN_LEFT, MOUTH_FROWN_LEFT, MOUTH_UPPER_UP_LEFT, NOSE_SNEER_LEFT]
                .map(pair)
                .into_iter()
                .fold(0.0, f32::max),
            look_away,
            yaw: landmarks.yaw(),
        })
    }
}

// Face Mesh landmarks of the inner lips: the middle of each and the mouth's inner corners.
const UPPER_LIP_INNER: usize = 13;
const LOWER_LIP_INNER: usize = 14;
const MOUTH_INNER_RIGHT: usize = 78;
const MOUTH_INNER_LEFT: usize = 308;

// Indices into MediaPipe's 52 blendshape categories; a left one is followed by its right twin.
const BROW_DOWN_LEFT: usize = 1;
const EYE_BLINK_LEFT: usize = 9;
const EYE_BLINK_RIGHT: usize = 10;
const EYE_LOOK_DOWN_LEFT: usize = 11;
const EYE_LOOK_IN_LEFT: usize = 13;
const EYE_LOOK_OUT_LEFT: usize = 15;
const EYE_LOOK_UP_LEFT: usize = 17;
const MOUTH_FUNNEL: usize = 32;
const MOUTH_PUCKER: usize = 38;
const MOUTH_SMILE_LEFT: usize = 44;
const MOUTH_SMILE_RIGHT: usize = 45;
const MOUTH_FROWN_LEFT: usize = 30;
const MOUTH_UPPER_UP_LEFT: usize = 48;
const NOSE_SNEER_LEFT: usize = 50;

/// The landmarks MediaPipe feeds the blendshape model, in its order (`kLandmarksSubsetIdxs` in
/// mediapipe/tasks/cc/vision/face_landmarker/face_blendshapes_graph.cc).
const BLENDSHAPE_LANDMARKS: [usize; 146] = [
    0, 1, 4, 5, 6, 7, 8, 10, 13, 14, 17, 21, 33, 37, 39, 40, 46, 52, 53, 54, 55, 58, 61, 63, 65, 66, 67, 70, 78, 80,
    81, 82, 84, 87, 88, 91, 93, 95, 103, 105, 107, 109, 127, 132, 133, 136, 144, 145, 146, 148, 149, 150, 152, 153,
    154, 155, 157, 158, 159, 160, 161, 162, 163, 168, 172, 173, 176, 178, 181, 185, 191, 195, 197, 234, 246, 249, 251,
    263, 267, 269, 270, 276, 282, 283, 284, 285, 288, 291, 293, 295, 296, 297, 300, 308, 310, 311, 312, 314, 317, 318,
    321, 323, 324, 332, 334, 336, 338, 356, 361, 362, 365, 373, 374, 375, 377, 378, 379, 380, 381, 382, 384, 385, 386,
    387, 388, 389, 390, 397, 398, 400, 402, 405, 409, 415, 454, 466, 468, 469, 470, 471, 472, 473, 474, 475, 476, 477,
];

/// MediaPipe Selfie Segmenter: the frame squeezed to 256², a person probability per pixel.
pub struct Selfie(Session);

pub const SELFIE_SIDE: usize = 256;
/// Smallest share of the frame that counts as a person rather than noise.
const SELFIE_MIN_SHARE: f32 = 0.005;

impl Selfie {
    pub fn load(dir: &Path) -> Result<Self> {
        Ok(Self(session(&crate::models::SELFIE.path(dir), 1)?))
    }

    /// The probability of a person in each cell of a `SELFIE_SIDE`² RGBA picture, the whole frame squeezed into it.
    pub fn probabilities(&mut self, rgba: &[u8], cancel: &AtomicBool) -> Result<Vec<f32>> {
        let n = SELFIE_SIDE;
        anyhow::ensure!(rgba.len() == n * n * 4, "The person model takes {n}×{n} pixels");
        let input: Vec<f32> =
            rgba.as_chunks::<4>().0.iter().flat_map(|p| [p[0], p[1], p[2]].map(|c| c as f32 / 255.0)).collect();
        let outputs = run(&mut self.0, &[1, n, n, 3], &input, cancel)?;
        let mask = outputs.into_iter().next().context("Person model gave no output")?.data;
        anyhow::ensure!(mask.len() == n * n, "Unexpected person mask size {}", mask.len());
        Ok(mask)
    }

    /// Box around the person in the frame's pixels, or none.
    pub fn person(&mut self, frame: &Frame, cancel: &AtomicBool) -> Result<Option<Rect>> {
        let n = SELFIE_SIDE;
        let small = frame.resized(n as u32, n as u32);
        let mask = self.probabilities(&small.rgba, cancel)?;
        let (mut x0, mut y0, mut x1, mut y1, mut count) = (n, n, 0, 0, 0usize);
        for (i, &p) in mask.iter().enumerate() {
            if p >= 0.5 {
                let (x, y) = (i % n, i / n);
                (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
                count += 1;
            }
        }
        if (count as f32) < SELFIE_MIN_SHARE * (n * n) as f32 {
            return Ok(None);
        }
        let (kx, ky) = (frame.width as f32 / n as f32, frame.height as f32 / n as f32);
        Ok(Some([x0 as f32 * kx, y0 as f32 * ky, (x1 - x0 + 1) as f32 * kx, (y1 - y0 + 1) as f32 * ky]))
    }
}

/// Robust Video Matting: the frames of a stretch of video in order, the person's alpha in every pixel out. It
/// carries what it saw in the frames before to the next, so the outline holds still and hair stays hair.
///
/// In a video an iPhone's graphics chip draws it (`lean::sized`), on an iPhone 17 in 27 instead of 73 ms and with a
/// thirteenth of the processor's work, the same to five decimal places.
pub struct Matting {
    processor: Session,
    file: PathBuf,
    chip: Chip,
    /// Its recurrent state after the last frame, `r1` to `r4`; none at the start of a stretch.
    state: Option<[DynValue; 4]>,
    /// The sizes of the state, once a frame was drawn.
    sizes: [Vec<i64>; 4],
}

/// The longer side the model looks at the frame with; its refiner brings the alpha back to the size it was given.
const MATTING_LOOK: f32 = 480.0;
/// How far shadows are lifted for it where asked: a black hoodie on a black chair is one dark shape to it otherwise.
const MATTING_LIFT: f32 = 0.4;
const MATTING_STATE: [&str; 4] = ["r1i", "r2i", "r3i", "r4i"];

impl Matting {
    /// Takes up to four cores, half of them on smaller machines, so the editor stays responsive beside it.
    pub fn load(dir: &Path) -> Result<Self> {
        let threads = std::thread::available_parallelism().map_or(1, |n| (n.get() / 2).clamp(1, 4));
        let file = crate::models::MATTING.path(dir);
        let processor = session(&file, threads)?;
        Ok(Self { processor, file, chip: Chip::default(), state: None, sizes: Default::default() })
    }

    /// The person's alpha, 0..1, in each pixel of an upright RGBA frame, which follows the one given before
    /// unless `first`; `lift` brightens the shadows it looks at.
    pub fn alpha(
        &mut self,
        rgba: &[u8],
        (width, height): (u32, u32),
        first: bool,
        lift: bool,
        cancel: &AtomicBool,
    ) -> Result<Vec<f32>> {
        let (w, h) = (width as usize, height as usize);
        anyhow::ensure!(rgba.len() == w * h * 4, "The person model got {} bytes for {w}×{h} pixels", rgba.len());
        let power = if lift { MATTING_LIFT } else { 1.0 };
        let levels: [f32; 256] = std::array::from_fn(|v| (v as f32 / 255.0).powf(power));
        let mut src = vec![0f32; 3 * w * h];
        for (i, p) in rgba.as_chunks::<4>().0.iter().enumerate() {
            for c in 0..3 {
                src[c * w * h + i] = levels[p[c] as usize];
            }
        }
        if first {
            self.state = None;
        }
        let ratio = (MATTING_LOOK / width.max(height) as f32).min(1.0);
        let (src, shape) = (&src[..], vec![1usize, 3, h, w]);
        if let Some(_running) = nuzky_engine::hold::drawing_now() {
            let (file, sizes) = (self.file.clone(), self.sizes.clone());
            let make = move || {
                let (h, w) = (h as i64, w as i64);
                let states = MATTING_STATE.into_iter().zip(sizes.iter().cloned());
                let inputs: Vec<_> = std::iter::once(("src", vec![1, 3, h, w])).chain(states).collect();
                let file = std::fs::read(&file).context("Loading the person model")?;
                let model = crate::lean::sized(&file, &inputs, ("downsample_ratio", ratio));
                let model = model.context("The person model is not built as expected")?;
                let mut session = chip_builder(&[])?.commit_from_memory(&model).map_err(ort_error)?;
                let nothing = Tensor::from_array((vec![1, 3, h, w], vec![0f32; (3 * h * w) as usize]));
                let nothing = vec![("src".into(), nothing.map_err(ort_error)?.into())];
                let go_on = AtomicBool::new(false);
                with_chip(&go_on, || Self::draw(&mut session, nothing, None, sizes, &go_on))?;
                Ok(session)
            };
            if let Some(chip) = self.chip.next((w, h), make) {
                let src = TensorRef::from_array_view((shape.clone(), src)).map_err(ort_error)?;
                let nothing = self.sizes.each_ref().map(|size| size.clone());
                match Self::draw(chip, vec![("src".into(), src.into())], self.state.as_ref(), nothing, cancel) {
                    Ok((alpha, state)) => return self.keep(alpha, state, w * h),
                    Err(error) => self.chip.give_up(&error, cancel)?,
                }
            }
        }
        let inputs: Vec<(Cow<'_, str>, SessionInputValue<'_>)> = vec![
            ("src".into(), TensorRef::from_array_view((shape, src)).map_err(ort_error)?.into()),
            ("downsample_ratio".into(), Tensor::from_array((vec![1usize], vec![ratio])).map_err(ort_error)?.into()),
        ];
        let nothing = std::array::from_fn(|_| vec![1; 4]);
        let (alpha, state) = Self::draw(&mut self.processor, inputs, self.state.as_ref(), nothing, cancel)?;
        self.keep(alpha, state, w * h)
    }

    /// Runs the model after the frame that left `state`, or after none, which is a state of zeros of the sizes `nothing`.
    fn draw<'a>(
        session: &mut Session,
        mut inputs: Vec<(Cow<'a, str>, SessionInputValue<'a>)>,
        state: Option<&'a [DynValue; 4]>,
        nothing: [Vec<i64>; 4],
        cancel: &AtomicBool,
    ) -> Result<(DynValue, [DynValue; 4])> {
        match state {
            Some(state) => inputs.extend(MATTING_STATE.into_iter().zip(state).map(|(n, v)| (n.into(), v.into()))),
            None => {
                for (name, size) in MATTING_STATE.into_iter().zip(nothing) {
                    let zeros = vec![0f32; size.iter().product::<i64>() as usize];
                    inputs.push((name.into(), Tensor::from_array((size, zeros)).map_err(ort_error)?.into()));
                }
            }
        }
        cancellable(cancel, |options| {
            let mut outputs = session.run_with_options(inputs, options).map_err(ort_error)?;
            let mut take =
                |name: &str| outputs.remove(name).with_context(|| format!("The person model gave no {name}"));
            Ok((take("pha")?, [take("r1o")?, take("r2o")?, take("r3o")?, take("r4o")?]))
        })
    }

    fn keep(&mut self, alpha: DynValue, state: [DynValue; 4], pixels: usize) -> Result<Vec<f32>> {
        let (shape, alpha) = alpha.try_extract_tensor::<f32>().map_err(ort_error)?;
        anyhow::ensure!(alpha.len() == pixels, "Unexpected person alpha of shape {shape:?}");
        for (size, state) in self.sizes.iter_mut().zip(&state) {
            *size = state.try_extract_tensor::<f32>().map_err(ort_error)?.0.to_vec();
        }
        self.state = Some(state);
        Ok(alpha.to_vec())
    }
}

/// RF-DETR-Seg Nano: finds people and everyday things in a picture, with a coarse outline of each.
pub struct People(Session);

/// What the recogniser saw in a picture, as log odds in square grids over the whole of it.
#[derive(Clone)]
pub struct Seen {
    /// A person is there; at most 0, which says nothing, on a thing somebody may hold.
    pub person: Vec<f32>,
    /// What people sit or lie on is there.
    pub seat: Vec<f32>,
    /// A person is on a seat or right beside it.
    pub seated: bool,
}

/// The side of the square the whole picture is squeezed into for it.
const PEOPLE_SIDE: u32 = 312;
const PEOPLE_MIN_SCORE: f32 = 0.3;
/// How sure it counts as at most, in log odds.
const PEOPLE_SUREST: f32 = 12.0;
const PEOPLE_LIFT: f32 = 0.5;
// Classes as COCO numbers them.
const PERSON_CLASS: usize = 1;
/// A bench, a chair, a couch and a bed.
const SEATS: [usize; 4] = [15, 62, 63, 65];
/// Things people hold, wear or show: bags and an umbrella, sports gear, dishes, food, a remote, a phone, a book, a
/// vase, scissors, a teddy bear, a hair drier and a toothbrush.
const IN_HAND: [std::ops::RangeInclusive<usize>; 6] = [27..=34, 37..=43, 44..=61, 75..=75, 77..=77, 84..=90];
/// The cells of a seat beside a person from which they count as on it.
const SEATED_CELLS: usize = 12;

impl People {
    /// Two cores of an iPhone are as fast as three, which share the work with slower ones, and take a third less power.
    pub fn load(dir: &Path) -> Result<Self> {
        let half = std::thread::available_parallelism().map_or(1, |n| (n.get() / 2).clamp(1, 4));
        let threads = if cfg!(target_os = "ios") { half.min(2) } else { half };
        Ok(Self(session(&crate::models::PEOPLE.path(dir), threads)?))
    }

    /// The people and seats in an upright RGBA picture.
    pub fn find(&mut self, rgba: &[u8], (width, height): (u32, u32), cancel: &AtomicBool) -> Result<Seen> {
        let lifted: [u8; 256] = std::array::from_fn(|v| ((v as f32 / 255.0).powf(PEOPLE_LIFT) * 255.0).round() as u8);
        let picture = Frame { width, height, rgba: rgba.iter().map(|&v| lifted[v as usize]).collect() };
        let picture = picture.resized(PEOPLE_SIDE, PEOPLE_SIDE);
        let n = PEOPLE_SIDE as usize;
        let mut input = vec![0f32; 3 * n * n];
        for (i, p) in picture.rgba.as_chunks::<4>().0.iter().enumerate() {
            for (c, (mean, spread)) in [(0.485, 0.229), (0.456, 0.224), (0.406, 0.225)].into_iter().enumerate() {
                input[c * n * n + i] = (p[c] as f32 / 255.0 - mean) / spread;
            }
        }
        let outputs = run(&mut self.0, &[1, 3, n, n], &input, cancel)?;
        let [scores, _, masks] = &outputs[..] else { bail!("Unexpected outputs of the person recogniser") };
        let (&[_, found, classes], &[_, outlined, rows, columns]) = (&scores.shape[..], &masks.shape[..]) else {
            bail!("Unexpected outputs of the person recogniser");
        };
        let (classes, side) = (classes as usize, rows as usize);
        let cells = side * side;
        let fits = found == outlined
            && rows == columns
            && side > 2
            && classes > *IN_HAND[5].end()
            && scores.data.len() == found as usize * classes
            && masks.data.len() == found as usize * cells;
        anyhow::ensure!(fits, "Unexpected outputs of the person recogniser");
        let least = (PEOPLE_MIN_SCORE / (1.0 - PEOPLE_MIN_SCORE)).ln();
        let nothing = || vec![-PEOPLE_SUREST; cells];
        let (mut person, mut seat, mut anybody) = (nothing(), nothing(), false);
        for (score, mask) in scores.data.chunks_exact(classes).zip(masks.data.chunks_exact(cells)) {
            let is = |class: usize| score[class] > least;
            let add = |grid: &mut [f32], most: f32| {
                for (cell, &inside) in grid.iter_mut().zip(mask) {
                    *cell = cell.max(inside.min(most));
                }
            };
            if is(PERSON_CLASS) {
                anybody = true;
                add(&mut person, PEOPLE_SUREST);
                continue;
            }
            if IN_HAND.into_iter().flatten().any(is) {
                add(&mut person, 0.0);
            }
            if SEATS.into_iter().any(is) {
                add(&mut seat, PEOPLE_SUREST);
            }
        }
        if !anybody {
            return Ok(Seen { person: vec![0.0; cells], seat: nothing(), seated: false });
        }
        // It doubts that a person goes on to the very top and bottom of the picture, where they are often cut off.
        for (edge, beside) in [(0, 1), (side - 1, side - 2)] {
            for x in 0..side {
                person[edge * side + x] = person[edge * side + x].max(person[beside * side + x].min(0.0));
            }
        }
        let beside_person = |cell: usize| {
            let (x, y) = (cell % side, cell / side);
            (y.saturating_sub(1)..=(y + 1).min(side - 1))
                .any(|y| (x.saturating_sub(1)..=(x + 1).min(side - 1)).any(|x| person[y * side + x] > 0.0))
        };
        let seated = (0..cells).filter(|&cell| seat[cell] > 0.0 && beside_person(cell)).count() >= SEATED_CELLS;
        Ok(Seen { person, seat, seated })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn still(name: &str) -> Frame {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tmp-test").join(name);
        let file = std::fs::File::open(&path)
            .unwrap_or_else(|_| panic!("{} is missing: run scripts/fixtures.sh", path.display()));
        let mut reader = png::Decoder::new(std::io::BufReader::new(file)).read_info().unwrap();
        let mut rgb = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut rgb).unwrap();
        assert_eq!(info.color_type, png::ColorType::Rgb);
        let rgba = rgb.as_chunks::<3>().0.iter().flat_map(|p| [p[0], p[1], p[2], 255]).collect();
        Frame { width: info.width, height: info.height, rgba }
    }

    #[test]
    #[ignore = "Requires tmp-test/face-open.png and the models; run with scripts/isolated.sh"]
    fn the_subject_model_finds_the_same_in_less_memory() {
        let dir = PathBuf::from(std::env::var_os("XDG_DATA_HOME").expect("run with scripts/isolated.sh"))
            .join("nuzky/models");
        let file = std::fs::read(crate::models::BIREFNET.path(&dir)).unwrap();
        assert!(crate::lean::lean(&file, BIREFNET_SIDE).is_some());
        crate::runtime::require().unwrap();
        let (frame, cancel) = (still("face-open.png"), AtomicBool::new(false));
        let as_it_comes = Session::builder().unwrap().commit_from_memory(&file).unwrap();
        let expected = BiRefNet(as_it_comes).segment(&frame, &cancel).unwrap();
        let found = BiRefNet::load(&dir).unwrap().segment(&frame, &cancel).unwrap();
        let apart = expected.iter().zip(&found).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
        assert!(apart < 0.002, "{apart}");
    }

    /// The face models on two stills, without the renderer, so it also runs under an emulated CPU
    /// without AVX: .github/workflows/checks.yml runs it with `qemu-x86_64-static -cpu Nehalem`.
    #[test]
    #[ignore = "Requires tmp-test/face-open.png, face-blink.png and the models; run with scripts/isolated.sh"]
    fn the_face_models_tell_open_eyes_from_a_blink() {
        let dir = PathBuf::from(std::env::var_os("XDG_DATA_HOME").expect("run with scripts/isolated.sh"))
            .join("nuzky/models");
        let cancel = AtomicBool::new(false);
        let (mut yunet, mut mesh, mut blend) =
            (Yunet::load(&dir).unwrap(), FaceMesh::load(&dir).unwrap(), Blendshapes::load(&dir).unwrap());
        let mut blink = |name: &str| {
            let frame = still(name);
            let small = frame.fit(640);
            let k = frame.width as f32 / small.width as f32;
            let faces = yunet.detect(&small, &cancel).unwrap();
            assert_eq!(faces.len(), 1, "{name}");
            let landmarks = mesh.landmarks(&frame, &faces[0].scaled(k), &cancel).unwrap().expect("a face");
            blend.expression(&landmarks, &cancel).unwrap().blink
        };
        let (open, shut) = (blink("face-open.png"), blink("face-blink.png"));
        assert!(open < 0.3 && shut > 0.5, "open {open}, blink {shut}");
    }
}
