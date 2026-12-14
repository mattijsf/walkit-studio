// SPDX-License-Identifier: GPL-3.0-or-later

//! Software renderer, `SkinHost`, and simulated `Player` for `walkit-studio`.
//! Supports `@2x` high-density assets with automatic `1×` fallback, gamma tinting,
//! shaped window regions, and `walkit::truetype` text rendering.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

use walkit::draw::{DrawCmd, FontDef, Gamma, Rect, Region, TextCmd};
use walkit::files::SkinFiles;
use walkit::gdi::FontFace;
use walkit::host::{ActionFrom, SkinHost};
use walkit::player::{Player, Status, Track};
use walkit::truetype::{em, Font, Style};

const LIBERATION_REGULAR: &[u8] = include_bytes!("../assets/fonts/LiberationSans.ttf");
const LIBERATION_BOLD: &[u8] = include_bytes!("../assets/fonts/LiberationSans-Bold.ttf");
const DEJAVU_CONDENSED: &[u8] = include_bytes!("../assets/fonts/DejaVuSansCondensed.ttf");

const DEFAULT_FONT: &str = "fonts/LiberationSans.ttf";
const DEFAULT_BOLD_FONT: &str = "fonts/LiberationSans-Bold.ttf";

/// A decoded skin image in ARGB (`0xAARRGGBB`).
pub struct Picture {
    pub w: i32,
    pub h: i32,
    pub argb: Vec<u32>,
}

impl Picture {
    pub fn at(&self, x: i32, y: i32) -> Option<u32> {
        if x < 0 || y < 0 || x >= self.w || y >= self.h {
            return None;
        }
        Some(self.argb[(y * self.w + x) as usize])
    }
}

pub struct TextFace {
    pub font: Rc<Font>,
    pub fake_bold: bool,
}

/// Shared image/font cache used by both `StudioHost` and the software renderer.
pub struct StudioAssets {
    files: Box<dyn SkinFiles>,
    pictures: HashMap<String, Option<Rc<Picture>>>,
    fonts: HashMap<String, Option<Rc<Font>>>,
}

impl StudioAssets {
    pub fn new(files: Box<dyn SkinFiles>) -> Self {
        Self {
            files,
            pictures: HashMap::new(),
            fonts: HashMap::new(),
        }
    }

    /// Replaces the backing file store while keeping decoded pictures and fonts cached.
    pub fn set_files(&mut self, files: Box<dyn SkinFiles>) {
        self.files = files;
    }

    pub fn picture(&mut self, file: &str) -> Option<Rc<Picture>> {
        let key = file.to_lowercase();
        if let Some(p) = self.pictures.get(&key) {
            return p.clone();
        }
        let decoded = self.files.read(file).and_then(|b| decode(&b)).map(Rc::new);
        self.pictures.insert(key, decoded.clone());
        decoded
    }

    /// Hot-swaps a decoded image in the live renderer cache from raw RGBA bytes
    /// (zero PNG encode/decode overhead for 60 fps live paint preview).
    pub fn set_picture_rgba(&mut self, file: &str, w: i32, h: i32, rgba: &[u8]) {
        let mut argb = Vec::with_capacity((w.max(0) * h.max(0)) as usize);
        for px in rgba.chunks_exact(4) {
            argb.push(
                ((px[3] as u32) << 24)
                    | ((px[0] as u32) << 16)
                    | ((px[1] as u32) << 8)
                    | (px[2] as u32),
            );
        }
        self.pictures
            .insert(file.to_lowercase(), Some(Rc::new(Picture { w, h, argb })));
    }

    pub fn read(&self, file: &str) -> Option<Rc<[u8]>> {
        if let Some(bytes) = self.files.read(file) {
            return Some(bytes);
        }
        builtin_font_bytes(file).map(Rc::from)
    }

    pub fn face(&mut self, font: Option<&FontDef>, bold: bool, style: Style) -> Option<TextFace> {
        if style == Style::Modern && bold {
            let face = self.face(font, false, style)?;
            return Some(TextFace {
                font: face.font,
                fake_bold: true,
            });
        }
        let face = FontFace::of(font, bold);
        let (found, fake_bold) = match &face {
            FontFace::StandIn { .. } => {
                let file = face.file().unwrap_or_default();
                (self.skin_font(&file), false)
            }
            FontFace::SkinFile { font, fake_bold } => (self.skin_font(&font.file), *fake_bold),
            FontFace::Default { fake_bold } => (None, *fake_bold),
        };
        if let Some(font) = found {
            return Some(TextFace { font, fake_bold });
        }
        let file = if fake_bold {
            DEFAULT_BOLD_FONT
        } else {
            DEFAULT_FONT
        };
        let font = self.skin_font(file)?;
        Some(TextFace {
            font,
            fake_bold: false,
        })
    }

    fn skin_font(&mut self, file: &str) -> Option<Rc<Font>> {
        if file.is_empty() {
            return None;
        }
        let key = file.to_lowercase();
        if let Some(f) = self.fonts.get(&key) {
            return f.clone();
        }
        let bytes = self.read(file);
        let font = bytes.and_then(Font::parse);
        self.fonts.insert(key, font.clone());
        font
    }
}

fn builtin_font_bytes(file: &str) -> Option<&'static [u8]> {
    let lc = file.to_lowercase();
    if lc.ends_with("liberationsans-bold.ttf") {
        Some(LIBERATION_BOLD)
    } else if lc.ends_with("liberationsans.ttf") {
        Some(LIBERATION_REGULAR)
    } else if lc.ends_with("dejavusanscondensed.ttf") {
        Some(DEJAVU_CONDENSED)
    } else {
        None
    }
}

fn decode(bytes: &[u8]) -> Option<Picture> {
    let rgba = image::load_from_memory(bytes).ok()?.to_rgba8();
    let (w, h) = rgba.dimensions();
    let argb = rgba
        .pixels()
        .map(|p| {
            let [r, g, b, a] = p.0;
            (u32::from(a) << 24) | (u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b)
        })
        .collect();
    Some(Picture {
        w: w as i32,
        h: h as i32,
        argb,
    })
}

/// Event logged into the studio console.
#[derive(Debug, Clone)]
pub struct ConsoleEntry {
    pub kind: &'static str,
    pub message: String,
}

/// Host implementation shared with `StudioApp`.
pub struct StudioHost {
    pub assets: Rc<RefCell<StudioAssets>>,
    pub logs: Rc<RefCell<Vec<ConsoleEntry>>>,
}

impl StudioHost {
    fn measure(
        &mut self,
        text: &str,
        font: Option<&FontDef>,
        size: i32,
        bold: bool,
        style: Style,
    ) -> f32 {
        let face = self.assets.borrow_mut().face(font, bold, style);
        match face {
            Some(face) => {
                let b = i32::from(face.fake_bold);
                face.font.width(text, style, em(style, size), b) as f32
            }
            None => text.chars().count() as f32 * size as f32 * 0.6,
        }
    }

    fn line(
        &mut self,
        font: Option<&FontDef>,
        size: i32,
        bold: bool,
        style: Style,
    ) -> Option<(f32, f32)> {
        let face = self.assets.borrow_mut().face(font, bold, style)?;
        Some(face.font.line(style, em(style, size)))
    }
}

impl SkinHost for StudioHost {
    fn image_size(&mut self, file: &str) -> Option<(i32, i32)> {
        let p = self.assets.borrow_mut().picture(file)?;
        Some((p.w, p.h))
    }

    fn pixel(&mut self, file: &str, x: i32, y: i32) -> Option<u32> {
        self.assets.borrow_mut().picture(file)?.at(x, y)
    }

    fn text_width(&mut self, text: &str, font: Option<&FontDef>, size: i32, bold: bool) -> i32 {
        self.measure(text, font, size, bold, Style::Classic).ceil() as i32
    }

    fn text_advance(&mut self, text: &str, font: Option<&FontDef>, size: i32, bold: bool) -> f32 {
        self.measure(text, font, size, bold, Style::Classic)
    }

    fn smooth_text_advance(
        &mut self,
        text: &str,
        font: Option<&FontDef>,
        size: i32,
        bold: bool,
    ) -> Option<f32> {
        Some(self.measure(text, font, size, bold, Style::Modern))
    }

    fn line_metrics(
        &mut self,
        font: Option<&FontDef>,
        size: i32,
        bold: bool,
    ) -> Option<(f32, f32)> {
        self.line(font, size, bold, Style::Classic)
    }

    fn smooth_line_metrics(
        &mut self,
        font: Option<&FontDef>,
        size: i32,
        bold: bool,
    ) -> Option<(f32, f32)> {
        self.line(font, size, bold, Style::Modern)
    }

    fn font_file(&mut self, file: &str) -> Option<Rc<[u8]>> {
        self.assets.borrow().read(file)
    }

    fn log(&mut self, message: &str) {
        let mut logs = self.logs.borrow_mut();
        logs.push(ConsoleEntry {
            kind: "maki",
            message: message.to_string(),
        });
        if logs.len() > 250 {
            logs.drain(0..50);
        }
    }

    fn invalidate(&mut self) {}

    fn host_action(&mut self, action: &str, param: Option<&str>, _from: Option<ActionFrom>) {
        let mut logs = self.logs.borrow_mut();
        let msg = match param {
            Some(p) if !p.is_empty() => format!("{action} ({p})"),
            _ => action.to_string(),
        };
        logs.push(ConsoleEntry {
            kind: "action",
            message: msg,
        });
    }
}

/// Shared simulated player state driving the skin inside `walkit-studio`.
pub struct SharedPlayerState {
    pub status: Status,
    pub track_index: usize,
    pub position_ms: f64,
    pub volume: i32,
    pub pan: i32,
    pub shuffle: bool,
    pub repeat: bool,
    pub crossfade: bool,
    pub eq_enabled: bool,
    pub eq_preamp: i32,
    pub eq_bands: [i32; 10],
    pub vis_enabled: bool,
    pub time_sec: f64,
    pub tracks: Vec<Track>,
}

impl Default for SharedPlayerState {
    fn default() -> Self {
        Self {
            status: Status::Playing,
            track_index: 0,
            position_ms: 42_000.0,
            volume: 204,
            pan: 0,
            shuffle: false,
            repeat: false,
            crossfade: false,
            eq_enabled: true,
            eq_preamp: 128,
            eq_bands: [158, 148, 138, 128, 118, 118, 128, 143, 158, 168],
            vis_enabled: true,
            time_sec: 0.0,
            tracks: vec![
                Track {
                    title: "DJ Mike Llama - Llama Whippin' Intro".into(),
                    length_ms: 198_000,
                },
                Track {
                    title: "Walkit Studio - Modern Skin Workshop".into(),
                    length_ms: 224_000,
                },
                Track {
                    title: "Nullsoft - Winamp 5 Groove".into(),
                    length_ms: 175_000,
                },
            ],
        }
    }
}

impl SharedPlayerState {
    pub fn step(&mut self, dt_sec: f64) {
        self.time_sec += dt_sec;
        if self.status == Status::Playing {
            self.position_ms += dt_sec * 1000.0;
            let len = self.current_track().length_ms as f64;
            if len > 0.0 && self.position_ms >= len {
                self.position_ms = 0.0;
                self.track_index = (self.track_index + 1) % self.tracks.len().max(1);
            }
        }
    }

    pub fn current_track(&self) -> &Track {
        &self.tracks[self.track_index.min(self.tracks.len() - 1)]
    }
}

pub struct StudioPlayer {
    pub state: Rc<RefCell<SharedPlayerState>>,
    pub logs: Rc<RefCell<Vec<ConsoleEntry>>>,
}

impl StudioPlayer {
    fn push(&self, msg: String) {
        let mut logs = self.logs.borrow_mut();
        logs.push(ConsoleEntry {
            kind: "player",
            message: msg,
        });
        if logs.len() > 250 {
            logs.drain(0..50);
        }
    }
}

impl Player for StudioPlayer {
    fn status(&self) -> Status {
        self.state.borrow().status
    }
    fn position_ms(&self) -> i32 {
        self.state.borrow().position_ms as i32
    }
    fn length_ms(&self) -> i32 {
        self.state.borrow().current_track().length_ms
    }
    fn title(&self) -> String {
        self.state.borrow().current_track().title.clone()
    }
    fn bitrate_kbps(&self) -> i32 {
        320
    }
    fn sample_rate_khz(&self) -> i32 {
        44
    }
    fn channels(&self) -> i32 {
        2
    }
    fn tags(&self) -> BTreeMap<String, String> {
        let mut m = BTreeMap::new();
        m.insert("artist".into(), "DJ Mike Llama".into());
        m.insert("album".into(), "Winamp Modern Studio".into());
        m.insert("title".into(), self.title());
        m
    }
    fn decoder_name(&self) -> String {
        "mpg123".into()
    }
    fn volume(&self) -> i32 {
        self.state.borrow().volume
    }
    fn set_volume(&mut self, v: i32) {
        self.state.borrow_mut().volume = v.clamp(0, 255);
        self.push(format!("volume ({v})"));
    }
    fn shuffle(&self) -> bool {
        self.state.borrow().shuffle
    }
    fn set_shuffle(&mut self, on: bool) {
        self.state.borrow_mut().shuffle = on;
        self.push(format!("shuffle ({on})"));
    }
    fn repeat(&self) -> bool {
        self.state.borrow().repeat
    }
    fn set_repeat(&mut self, on: bool) {
        self.state.borrow_mut().repeat = on;
        self.push(format!("repeat ({on})"));
    }
    fn crossfade(&self) -> bool {
        self.state.borrow().crossfade
    }
    fn set_crossfade(&mut self, on: bool) {
        self.state.borrow_mut().crossfade = on;
    }
    fn eq_enabled(&self) -> bool {
        self.state.borrow().eq_enabled
    }
    fn set_eq_enabled(&mut self, on: bool) {
        self.state.borrow_mut().eq_enabled = on;
        self.push(format!("eq ({on})"));
    }
    fn eq_bands(&self) -> Vec<i32> {
        self.state.borrow().eq_bands.to_vec()
    }
    fn eq_preamp(&self) -> i32 {
        self.state.borrow().eq_preamp
    }
    fn set_eq_preamp(&mut self, v: i32) {
        self.state.borrow_mut().eq_preamp = v.clamp(0, 255);
        self.push(format!("preamp ({v})"));
    }
    fn pan(&self) -> i32 {
        self.state.borrow().pan
    }
    fn set_pan(&mut self, v: i32) {
        self.state.borrow_mut().pan = v.clamp(-127, 127);
        self.push(format!("pan ({v})"));
    }
    fn play(&mut self) {
        self.state.borrow_mut().status = Status::Playing;
        self.push("play".into());
    }
    fn pause(&mut self) {
        let mut s = self.state.borrow_mut();
        s.status = if s.status == Status::Playing {
            Status::Paused
        } else {
            Status::Playing
        };
        let st = s.status;
        drop(s);
        self.push(format!("pause -> {st:?}"));
    }
    fn stop(&mut self) {
        let mut s = self.state.borrow_mut();
        s.status = Status::Stopped;
        s.position_ms = 0.0;
        drop(s);
        self.push("stop".into());
    }
    fn next(&mut self) {
        let mut s = self.state.borrow_mut();
        s.track_index = (s.track_index + 1) % s.tracks.len().max(1);
        s.position_ms = 0.0;
        drop(s);
        self.push("next".into());
    }
    fn previous(&mut self) {
        let mut s = self.state.borrow_mut();
        let n = s.tracks.len().max(1);
        s.track_index = (s.track_index + n - 1) % n;
        s.position_ms = 0.0;
        drop(s);
        self.push("previous".into());
    }
    fn eject(&mut self) {
        self.push("eject".into());
    }
    fn seek_to(&mut self, ms: i32) {
        let mut s = self.state.borrow_mut();
        let len = s.current_track().length_ms;
        s.position_ms = f64::from(ms.clamp(0, len));
        drop(s);
        self.push(format!("seek ({ms} ms)"));
    }
    fn set_eq_band(&mut self, band: i32, value: i32) {
        if let Ok(idx) = usize::try_from(band) {
            if idx < 10 {
                self.state.borrow_mut().eq_bands[idx] = value.clamp(0, 255);
                self.push(format!("band{idx} ({value})"));
            }
        }
    }
    fn tracks(&self) -> Vec<Track> {
        self.state.borrow().tracks.clone()
    }
    fn track_index(&self) -> i32 {
        self.state.borrow().track_index as i32
    }
    fn play_track(&mut self, index: i32) {
        let mut s = self.state.borrow_mut();
        if let Ok(i) = usize::try_from(index) {
            if i < s.tracks.len() {
                s.track_index = i;
                s.position_ms = 0.0;
                s.status = Status::Playing;
            }
        }
    }
    fn spectrum(&self) -> Vec<f32> {
        let s = self.state.borrow();
        if s.status != Status::Playing || !s.vis_enabled {
            return vec![0.0; 75];
        }
        let t = s.time_sec;
        // Rhythmic 124 BPM kick/snare envelope + shifting harmonic peaks across all 75 bands
        let beat_phase = (t * (124.0 / 60.0)).fract();
        let kick = (-beat_phase * 7.5).exp();
        let snare_phase = (t * (62.0 / 60.0) + 0.5).fract();
        let snare = (-snare_phase * 10.0).exp();
        let hat_phase = (t * (248.0 / 60.0)).fract();
        let hat = (-hat_phase * 14.0).exp();

        (0..75)
            .map(|i| {
                let x = i as f64 / 74.0;
                // Bass thump on low bands
                let bass = (-x * 7.0).exp() * (0.35 + 0.65 * kick);
                // Moving melodic mid-band formants
                let c1 = 0.24 + 0.14 * (t * 0.75).sin();
                let c2 = 0.48 + 0.18 * (t * 1.15 + 1.3).cos();
                let mid1 = (-((x - c1) / 0.10).powi(2)).exp()
                    * (0.45 + 0.35 * (t * 3.8 + i as f64 * 0.4).sin().abs());
                let mid2 = (-((x - c2) / 0.12).powi(2)).exp() * (0.30 + 0.45 * snare);
                // Crisp high-frequency shimmer
                let high = (x * 1.1).powi(2)
                    * (0.12 + 0.35 * hat)
                    * (0.5 + 0.5 * (t * 19.0 + i as f64 * 1.7).sin());
                // Subtle per-band organic variation
                let jitter = 0.08 * (t * 11.3 + i as f64 * 2.37).sin().abs();
                let v =
                    (bass * 0.92 + mid1 * 0.65 + mid2 * 0.52 + high + jitter) * (1.0 - 0.18 * x);
                v.clamp(0.0, 1.0) as f32
            })
            .collect()
    }
    fn waveform(&self) -> Vec<f32> {
        let s = self.state.borrow();
        if s.status != Status::Playing || !s.vis_enabled {
            return vec![0.0; 576];
        }
        let t = s.time_sec;
        // Organic musical oscilloscope: slow fundamental + rich harmonics + beat dynamics,
        // kept centered around 0 inside [-0.58, +0.58] so both halves fit cleanly in 76×16.
        let beat_phase = (t * (124.0 / 60.0)).fract();
        let env = 0.28 + 0.42 * (-beat_phase * 4.5).exp() + 0.14 * (t * 2.7).sin().abs();
        let f1 = 1.6 + 0.5 * (t * 0.65).sin();
        let f2 = 3.7 + 0.9 * (t * 1.1).cos();
        let f3 = 7.3 + 1.4 * (t * 1.9).sin();
        let f4 = 13.5 + 2.1 * (t * 3.1).cos();
        let p1 = t * 9.5;
        let p2 = t * 17.3 + 0.9;
        let p3 = t * 29.1 + 2.1;
        let p4 = t * 47.0;

        (0..576)
            .map(|i| {
                let u = i as f64 / 576.0;
                let tau = std::f64::consts::TAU;
                // Gentle Hann-like edge taper isn't used in real Winamp, so keep full-width real audio look
                let w = 0.50 * (tau * f1 * u + p1).sin()
                    + 0.26 * (tau * f2 * u + p2).sin()
                    + 0.15 * (tau * f3 * u + p3).sin()
                    + 0.09 * (tau * f4 * u + p4).sin();
                (w * env * 0.62).clamp(-0.58, 0.58) as f32
            })
            .collect()
    }
    fn vu(&self) -> (i32, i32) {
        let s = self.state.borrow();
        if s.status == Status::Playing && s.vis_enabled {
            let v = ((s.time_sec * 6.0).sin() * 40.0 + 160.0) as i32;
            (v.clamp(0, 255), (v - 12).clamp(0, 255))
        } else {
            (0, 0)
        }
    }
}

// ---------------------------------------------------------------------------
// Software rasterizer (adapted from walkit-cli/src/render.rs)

struct Canvas {
    w: i32,
    #[allow(dead_code)]
    h: i32,
    pixels: Vec<u32>,
}

struct Mask {
    area: Rect,
    bits: Vec<bool>,
}

impl Mask {
    fn empty(area: Rect) -> Self {
        Self {
            area,
            bits: vec![false; (area.width.max(0) * area.height.max(0)) as usize],
        }
    }
    fn idx(&self, x: i32, y: i32) -> Option<usize> {
        self.area
            .contains(x, y)
            .then(|| ((y - self.area.top) * self.area.width + (x - self.area.left)) as usize)
    }
    fn get(&self, x: i32, y: i32) -> bool {
        self.idx(x, y).is_some_and(|i| self.bits[i])
    }
    fn set(&mut self, x: i32, y: i32) {
        if let Some(i) = self.idx(x, y) {
            self.bits[i] = true;
        }
    }
    fn merge(&mut self, other: &Mask, op: impl Fn(bool, bool) -> bool) {
        for (a, b) in self.bits.iter_mut().zip(&other.bits) {
            *a = op(*a, *b);
        }
    }
}

struct Pen {
    scale: i32,
    clips: Vec<Rect>,
    mask: Option<Mask>,
}

impl Pen {
    fn device(&self, r: Rect) -> Rect {
        let s = self.scale;
        Rect::new(r.left * s, r.top * s, r.width * s, r.height * s)
    }
    fn clip(&self) -> Rect {
        *self.clips.last().expect("window clip")
    }
    fn blend(&self, canvas: &mut Canvas, x: i32, y: i32, argb: u32, alpha: i32) {
        if !self.clip().contains(x, y) || self.mask.as_ref().is_some_and(|m| !m.get(x, y)) {
            return;
        }
        let a = ((argb >> 24) as i32 * alpha / 255).clamp(0, 255) as u32;
        if a == 0 {
            return;
        }
        let i = (y * canvas.w + x) as usize;
        let under = canvas.pixels[i];
        let under_a = under >> 24;
        let keep = under_a * (255 - a) / 255;
        let out_a = a + keep;
        let mix = |shift: u32| {
            let s = (argb >> shift) & 0xff;
            let d = (under >> shift) & 0xff;
            ((s * a + d * keep) / out_a) << shift
        };
        canvas.pixels[i] = (out_a << 24) | mix(16) | mix(8) | mix(0);
    }
    fn blend_letter(
        &self,
        canvas: &mut Canvas,
        x: i32,
        y: i32,
        color: u32,
        cover: u8,
        gamma: f32,
        alpha: i32,
    ) {
        let i = (y * canvas.w + x) as usize;
        let opaque = canvas.pixels.get(i).is_some_and(|p| (p >> 24) == 0xff);
        if gamma == 1.0 || !opaque {
            let argb = (u32::from(cover) << 24) | (color & 0x00ff_ffff);
            self.blend(canvas, x, y, argb, alpha);
            return;
        }
        if !self.clip().contains(x, y) || self.mask.as_ref().is_some_and(|m| !m.get(x, y)) {
            return;
        }
        let a = (u32::from(cover) * alpha.clamp(0, 255) as u32 / 255) as u8;
        let under = canvas.pixels[i];
        let mixed = walkit::truetype::blend(color & 0x00ff_ffff, under & 0x00ff_ffff, a, gamma);
        canvas.pixels[i] = 0xff00_0000 | mixed;
    }
}

/// An unmultiplied RGBA pixel buffer rendered from a window's draw list.
#[derive(Debug, Clone)]
pub struct RgbaImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Renders one window's draw list at integer density `scale` (1 or 2) into an [`RgbaImage`].
pub fn render_window_image(
    assets: &mut StudioAssets,
    rect: Rect,
    commands: &[DrawCmd],
    scale: i32,
) -> RgbaImage {
    let s = scale.max(1);
    let w = (rect.width.max(1)) * s;
    let h = (rect.height.max(1)) * s;
    let mut canvas = Canvas {
        w,
        h,
        pixels: vec![0u32; (w * h) as usize],
    };
    let mut pen = Pen {
        scale: s,
        clips: vec![Rect::new(0, 0, w, h)],
        mask: None,
    };
    for cmd in commands {
        draw_cmd(&mut canvas, assets, &mut pen, cmd);
    }
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for p in &canvas.pixels {
        let a = (p >> 24) as u8;
        if a == 0 {
            rgba.extend_from_slice(&[0, 0, 0, 0]);
        } else {
            rgba.extend_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, *p as u8, a]);
        }
    }
    RgbaImage {
        width: w as u32,
        height: h as u32,
        rgba,
    }
}

fn draw_cmd(canvas: &mut Canvas, assets: &mut StudioAssets, pen: &mut Pen, cmd: &DrawCmd) {
    match cmd {
        DrawCmd::Image {
            bitmap,
            dst,
            alpha,
            gamma,
            smooth,
        } => {
            let pic_2x = if pen.scale > 1 {
                bitmap.file_2x.as_deref().and_then(|f| assets.picture(f))
            } else {
                None
            };
            let (pic, mult) = match pic_2x {
                Some(p) => (p, 2),
                None => match assets.picture(&bitmap.file) {
                    Some(p) => (p, 1),
                    None => return,
                },
            };
            let src = Rect::new(
                bitmap.x * mult,
                bitmap.y * mult,
                bitmap.w.map_or(pic.w - bitmap.x * mult, |w| w * mult),
                bitmap.h.map_or(pic.h - bitmap.y * mult, |h| h * mult),
            );
            let tint = gamma.filter(|g| !g.is_identity());
            if mult == 2 || *smooth {
                stretch_smooth(canvas, pen, *dst, src, *alpha, |x, y| {
                    pic.at(x, y).map(|p| tinted(p, tint))
                });
            } else {
                stretch(canvas, pen, *dst, src, *alpha, |x, y| {
                    pic.at(x, y).map(|p| tinted(p, tint))
                });
            }
        }
        DrawCmd::Fill { rect, color, alpha } => {
            let d = pen.device(*rect).cut_to(&pen.clip());
            for y in d.top..d.bottom() {
                for x in d.left..d.right() {
                    pen.blend(canvas, x, y, 0xff00_0000 | color.0, *alpha);
                }
            }
        }
        DrawCmd::Pixels {
            rect,
            w,
            h,
            argb,
            alpha,
            ..
        } => {
            let src = Rect::new(0, 0, *w, *h);
            stretch(canvas, pen, *rect, src, *alpha, |x, y| {
                argb.get((y * w + x) as usize).copied()
            });
        }
        DrawCmd::Text(text) => draw_text(canvas, assets, pen, text),
        DrawCmd::Clip(rect) => {
            let inner = pen.device(*rect).cut_to(&pen.clip());
            pen.clips.push(inner);
        }
        DrawCmd::Unclip => {
            if pen.clips.len() > 1 {
                pen.clips.pop();
            }
        }
        DrawCmd::WindowStart(region) => {
            let area = pen.clips[0];
            pen.mask = Some(rasterize(region, area, assets, pen));
        }
        DrawCmd::WindowEnd => pen.mask = None,
        DrawCmd::BitmapText(_) => {}
    }
}

fn tinted(argb: u32, gamma: Option<Gamma>) -> u32 {
    gamma.map_or(argb, |g| g.apply(argb))
}

fn stretch(
    canvas: &mut Canvas,
    pen: &Pen,
    dst: Rect,
    src: Rect,
    alpha: i32,
    sample: impl Fn(i32, i32) -> Option<u32>,
) {
    let d = pen.device(dst);
    if d.width <= 0 || d.height <= 0 || src.width <= 0 || src.height <= 0 {
        return;
    }
    let visible = d.cut_to(&pen.clip());
    for y in visible.top..visible.bottom() {
        let sy = src.top + (y - d.top) * src.height / d.height;
        for x in visible.left..visible.right() {
            let sx = src.left + (x - d.left) * src.width / d.width;
            if let Some(p) = sample(sx, sy) {
                pen.blend(canvas, x, y, p, alpha);
            }
        }
    }
}

fn bilerp_argb(p00: u32, p10: u32, p01: u32, p11: u32, wx: f32, wy: f32) -> u32 {
    let w00 = (1.0 - wx) * (1.0 - wy);
    let w10 = wx * (1.0 - wy);
    let w01 = (1.0 - wx) * wy;
    let w11 = wx * wy;
    let ch = |shift: u32| -> u32 {
        let v = ((p00 >> shift) & 0xff) as f32 * w00
            + ((p10 >> shift) & 0xff) as f32 * w10
            + ((p01 >> shift) & 0xff) as f32 * w01
            + ((p11 >> shift) & 0xff) as f32 * w11;
        (v.round().clamp(0.0, 255.0) as u32) << shift
    };
    ch(24) | ch(16) | ch(8) | ch(0)
}

fn stretch_smooth(
    canvas: &mut Canvas,
    pen: &Pen,
    dst: Rect,
    src: Rect,
    alpha: i32,
    sample: impl Fn(i32, i32) -> Option<u32>,
) {
    let d = pen.device(dst);
    if d.width <= 0 || d.height <= 0 || src.width <= 0 || src.height <= 0 {
        return;
    }
    if d.width == src.width && d.height == src.height {
        return stretch(canvas, pen, dst, src, alpha, sample);
    }
    let visible = d.cut_to(&pen.clip());
    let max_x = src.right() - 1;
    let max_y = src.bottom() - 1;
    for y in visible.top..visible.bottom() {
        let fy = ((y - d.top) as f32 + 0.5) * src.height as f32 / d.height as f32 - 0.5;
        let y0 = (fy.floor() as i32).clamp(src.top, max_y);
        let y1 = (y0 + 1).min(max_y);
        let wy = (fy - y0 as f32).clamp(0.0, 1.0);
        for x in visible.left..visible.right() {
            let fx = ((x - d.left) as f32 + 0.5) * src.width as f32 / d.width as f32 - 0.5;
            let x0 = (fx.floor() as i32).clamp(src.left, max_x);
            let x1 = (x0 + 1).min(max_x);
            let wx = (fx - x0 as f32).clamp(0.0, 1.0);
            let p00 = sample(x0, y0).unwrap_or(0);
            let p10 = sample(x1, y0).unwrap_or(p00);
            let p01 = sample(x0, y1).unwrap_or(p00);
            let p11 = sample(x1, y1).unwrap_or(p00);
            pen.blend(canvas, x, y, bilerp_argb(p00, p10, p01, p11, wx, wy), alpha);
        }
    }
}

fn draw_text(canvas: &mut Canvas, assets: &mut StudioAssets, pen: &mut Pen, text: &TextCmd) {
    let style = if text.smooth {
        Style::Modern
    } else {
        Style::Classic
    };
    let Some(face) = assets.face(text.font.as_ref(), text.bold, style) else {
        return;
    };
    let s = pen.scale;
    let px = em(style, text.size) * s as f32;
    let left = (text.x * s as f32).round() as i32;
    let baseline = (text.baseline * s as f32).round() as i32;
    pen.clips.push(pen.device(text.rect).cut_to(&pen.clip()));
    let mut runs = Vec::new();
    if let Some(shadow) = text.shadow {
        runs.push((
            left + text.shadow_dx * s,
            baseline + text.shadow_dy * s,
            shadow.0,
        ));
    }
    runs.push((left, baseline, text.color.0));
    let strokes: &[i32] = if face.fake_bold { &[0, s] } else { &[0] };
    let letters = face
        .font
        .run(&text.text, style, px, if face.fake_bold { s } else { 0 });
    for (x0, y0, color) in runs {
        for &dx in strokes {
            for (at, glyph) in &letters {
                let (gx, gy) = (x0 + dx + at + glyph.left, y0 - glyph.top);
                for row in 0..glyph.h {
                    for col in 0..glyph.w {
                        let cover = glyph.coverage[row * glyph.w + col];
                        if cover > 0 {
                            pen.blend_letter(
                                canvas,
                                gx + col as i32,
                                gy + row as i32,
                                color,
                                cover,
                                glyph.gamma,
                                text.alpha,
                            );
                        }
                    }
                }
            }
        }
    }
    pen.clips.pop();
}

fn rasterize(region: &Region, area: Rect, assets: &mut StudioAssets, pen: &Pen) -> Mask {
    let mut mask = Mask::empty(area);
    match region {
        Region::Box(r) => {
            let d = pen.device(*r).cut_to(&area);
            for y in d.top..d.bottom() {
                for x in d.left..d.right() {
                    mask.set(x, y);
                }
            }
        }
        Region::Pic(img) => {
            let b = &img.bitmap;
            let pic_2x = if pen.scale > 1 {
                b.file_2x.as_deref().and_then(|f| assets.picture(f))
            } else {
                None
            };
            let (pic, mult) = match pic_2x {
                Some(p) => (p, 2),
                None => match assets.picture(&b.file) {
                    Some(p) => (p, 1),
                    None => return mask,
                },
            };
            let src = Rect::new(
                b.x * mult,
                b.y * mult,
                b.w.map_or(pic.w - b.x * mult, |w| w * mult),
                b.h.map_or(pic.h - b.y * mult, |h| h * mult),
            );
            let d = pen.device(img.dst);
            if d.width <= 0 || d.height <= 0 || src.width <= 0 || src.height <= 0 {
                return mask;
            }
            let visible = d.cut_to(&area);
            for y in visible.top..visible.bottom() {
                let sy = src.top + (y - d.top) * src.height / d.height;
                for x in visible.left..visible.right() {
                    let sx = src.left + (x - d.left) * src.width / d.width;
                    if pic.at(sx, sy).is_some_and(DrawCmd::is_cut_pixel) {
                        mask.set(x, y);
                    }
                }
            }
        }
        Region::Op {
            base,
            add,
            keep,
            cut,
        } => {
            if let Some(base) = base {
                mask = rasterize(base, area, assets, pen);
            }
            if !keep.is_empty() {
                let mut kept = Mask::empty(area);
                for k in keep {
                    kept.merge(&rasterize(k, area, assets, pen), |a, b| a || b);
                }
                mask.merge(&kept, |a, b| a && b);
            }
            for a in add {
                mask.merge(&rasterize(a, area, assets, pen), |a, b| a || b);
            }
            for c in cut {
                mask.merge(&rasterize(c, area, assets, pen), |a, b| a && !b);
            }
        }
    }
    mask
}
