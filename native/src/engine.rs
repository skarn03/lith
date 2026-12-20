use image::{DynamicImage, ImageDecoder, ImageReader, RgbaImage};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Grade {
    pub exposure: f32,
    pub contrast: f32,
    pub highlights: f32,
    pub shadows: f32,
    pub temperature: f32,
    pub tint: f32,
    pub saturation: f32,
    pub vibrance: f32,
    pub color_tools: crate::color_tools::Color,
    pub fade: f32,
    pub grain: f32,
    pub vignette: f32,
    pub glow: f32,
    pub halation: f32,
    pub diffusion: f32,
    pub sharpen: f32,
    pub clarity: f32,
    pub texture: f32,
    #[serde(rename = "highlightCompression")]
    pub highlight_compression: f32,
    pub native_curve: [f32; 3],
    pub curve_points: Option<[f32; 9]>,
    #[serde(flatten)]
    pub effects: crate::develop_effects::Effects,
    #[serde(rename = "glowRadius")]
    pub glow_radius: f32,
    #[serde(rename = "halationThreshold")]
    pub halation_threshold: f32,
    pub matte: f32,
    pub prism: f32,
    #[serde(rename = "colorBleed")]
    pub color_bleed: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Phase {
    pub name: String,
    pub enabled: bool,
    pub mix: f32,
    pub grade: Grade,
    pub looks: Vec<LookLayer>,
    #[serde(default)]
    pub masks: Vec<crate::masking::Mask>,
}

impl Default for Phase {
    fn default() -> Self {
        Self {
            name: "Phase 1".into(),
            enabled: true,
            mix: 100.0,
            grade: Grade::default(),
            looks: vec![],
            masks: vec![],
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LookLayer {
    pub name: String,
    pub amount: f32,
    pub grade: Grade,
    #[serde(default)]
    pub phases: Vec<Phase>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Recipe {
    pub raw: crate::raw::Settings,
    pub phases: Vec<Phase>,
    pub rotation: u8,
    pub flip: bool,
    pub ratio: f32,
    pub crop: Option<Crop>,
    pub border: f32,
    pub exposure_blend: crate::develop_effects::ExposureBlend,
}

impl Default for Recipe {
    fn default() -> Self {
        Self {
            raw: Default::default(),
            phases: vec![Phase::default()],
            rotation: 0,
            flip: false,
            ratio: 0.0,
            crop: None,
            border: 0.0,
            exposure_blend: Default::default(),
        }
    }
}

/// Normalized coordinates in the rotated and flipped photo, before adding the border.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Crop {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl Crop {
    pub const FULL: Self = Self {
        left: 0.,
        top: 0.,
        right: 1.,
        bottom: 1.,
    };

    fn pixels(self, width: u32, height: u32) -> (u32, u32, u32, u32) {
        let edge = |value: f32, size: u32| (value * size as f32).round() as u32;
        let left = edge(self.left, width).min(width - 1);
        let top = edge(self.top, height).min(height - 1);
        let right = edge(self.right, width).clamp(left + 1, width);
        let bottom = edge(self.bottom, height).clamp(top + 1, height);
        (left, top, right - left, bottom - top)
    }

    pub fn rotated(self) -> Self {
        Self {
            left: 1. - self.bottom,
            top: self.left,
            right: 1. - self.top,
            bottom: self.right,
        }
    }

    pub fn flipped(self) -> Self {
        Self {
            left: 1. - self.right,
            right: 1. - self.left,
            ..self
        }
    }
}

impl Recipe {
    pub fn has_frame(&self) -> bool {
        self.rotation % 4 != 0
            || self.flip
            || self.ratio > 0.
            || self.crop.is_some()
            || self.border > 0.
    }
}

pub fn develop_source(path: &Path) -> anyhow_result::Result<DynamicImage> {
    develop_with_settings(path, Default::default(), false)
}

pub fn develop_with_settings(
    path: &Path,
    raw: crate::raw::Settings,
    half: bool,
) -> anyhow_result::Result<DynamicImage> {
    if crate::raw::is_raw(path) {
        return crate::raw::decode(path, raw, half);
    }
    let mut decoder = ImageReader::open(path)?
        .with_guessed_format()?
        .into_decoder()?;
    let orientation = decoder.orientation()?;
    let mut source = DynamicImage::from_decoder(decoder)?;
    source.apply_orientation(orientation);
    Ok(source)
}

pub mod anyhow_result {
    pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
}

type Pixel = [f32; 4];
const PIXEL_CHUNK: usize = 16_384;

fn lum(p: Pixel) -> f32 {
    0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2]
}

fn tone(mut p: Pixel, g: &Grade, exposure: f32) -> Pixel {
    let y = lum(p).clamp(0.0, 1.0);
    let t = 0.0042 * (g.shadows * (1.0 - y).powi(2) + g.highlights * y * y);
    for (channel, offset) in p[..3].iter_mut().zip([
        g.temperature * 0.0011 + g.tint * 0.00035,
        -g.tint * 0.00065,
        -g.temperature * 0.0011 + g.tint * 0.00035,
    ]) {
        *channel = (*channel * exposure + t - 0.5) * (1.0 + g.contrast / 100.0) + 0.5 + offset;
    }
    let gray = lum(p);
    let spread = p[0].max(p[1]).max(p[2]) - p[0].min(p[1]).min(p[2]);
    let sat = 1.0 + (g.saturation + g.vibrance * (1.0 - spread.min(1.0))) / 100.0;
    for v in &mut p[..3] {
        *v = (gray + (*v - gray) * sat) * (1.0 - g.fade * 0.0022) + g.fade * 0.0007;
        *v += (1.0 - gray.clamp(0.0, 1.0)).powi(2) * g.matte * 0.0015;
    }
    if g.highlight_compression != 0.0 {
        let excess = (lum(p) - 0.6).max(0.0);
        let reduction = excess * excess * g.highlight_compression * 0.007;
        for channel in &mut p[..3] {
            *channel -= reduction;
        }
    }
    if let Some(points) = &g.curve_points {
        for channel in &mut p[..3] {
            *channel = crate::tone_curve::sample(points, *channel);
        }
    } else if g.native_curve != [0.0; 3] {
        let offset = [
            0.0,
            g.native_curve[0],
            g.native_curve[1],
            g.native_curve[2],
            0.0,
        ];
        for channel in &mut p[..3] {
            let segment = channel.clamp(0.0, 1.0) * 4.0;
            let index = (segment as usize).min(3);
            let fraction = segment - index as f32;
            *channel += (offset[index] * (1.0 - fraction) + offset[index + 1] * fraction) * 0.01;
        }
    }
    let color = g.color_tools.grade(g.color_tools.mix([p[0], p[1], p[2]]));
    p[..3].copy_from_slice(&color);
    p
}

fn blend(a: Pixel, b: Pixel, strength: f32) -> Pixel {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * strength)
}

fn spatial(g: Grade) -> bool {
    [
        g.grain,
        g.vignette,
        g.glow,
        g.halation,
        g.diffusion,
        g.sharpen,
        g.clarity,
        g.texture,
        g.prism,
        g.color_bleed,
        g.effects.flare,
        g.effects.shutter,
        g.effects.fisheye,
        g.effects.leak,
        g.effects.bokeh,
        g.effects.relight,
    ]
    .iter()
    .any(|v| *v != 0.0)
}

#[derive(Default)]
pub struct PreviewScratch {
    tones: Vec<Pixel>,
    far: Vec<Pixel>,
    radius: usize,
    overlay: Option<(std::path::PathBuf, image::Rgba32FImage)>,
    key: Option<Grade>,
    prefix: Option<(Vec<Phase>, Vec<Pixel>)>,
}

fn apply(
    pixels: &mut [Pixel],
    width: usize,
    height: usize,
    grade: Grade,
    amount: f32,
    mut scratch: Option<&mut PreviewScratch>,
    stale: &(impl Fn() -> bool + Sync),
) {
    if grade == Grade::default() || amount == 0.0 {
        return;
    }
    let exposure = grade.exposure.exp2();
    let amount = (amount * 0.01).clamp(0.0, 1.0);
    if !spatial(grade) {
        pixels.par_chunks_mut(PIXEL_CHUNK).for_each(|chunk| {
            if !stale() {
                for p in chunk {
                    *p = blend(*p, tone(*p, &grade, exposure), amount);
                }
            }
        });
        return;
    }
    let mut temporary = PreviewScratch::default();
    let cache = scratch.as_deref_mut().unwrap_or(&mut temporary);
    let key = Grade {
        glow: 0.0,
        halation: 0.0,
        diffusion: 0.0,
        grain: 0.0,
        vignette: 0.0,
        sharpen: 0.0,
        texture: 0.0,
        clarity: 0.0,
        prism: 0.0,
        color_bleed: 0.0,
        effects: Default::default(),
        ..grade
    };
    let e = grade.effects;
    if cache.key != Some(key) || cache.tones.len() != pixels.len() {
        cache.key = None;
        cache.far.clear();
        cache.tones.resize(pixels.len(), [0.0; 4]);
        let aborted = AtomicBool::new(false);
        pixels
            .par_chunks(PIXEL_CHUNK)
            .zip(cache.tones.par_chunks_mut(PIXEL_CHUNK))
            .for_each(|(input, output)| {
                if stale() {
                    aborted.store(true, Ordering::Relaxed);
                    return;
                }
                for (p, result) in input.iter().zip(output) {
                    *result = tone(*p, &grade, exposure);
                }
            });
        if aborted.load(Ordering::Relaxed) || stale() {
            return;
        }
        cache.key = Some(key);
    }
    let toned = &cache.tones;
    let large_radius = ((width.max(height) as f32 / 160.0)
        * if grade.glow_radius > 0.0 {
            grade.glow_radius.clamp(1.0, 100.0) / 40.0
        } else {
            1.0
        })
    .round()
    .max(2.0) as usize;
    let soft = grade.glow != 0.0
        || grade.halation != 0.0
        || grade.diffusion != 0.0
        || grade.clarity != 0.0
        || grade.color_bleed != 0.0;
    if cache.radius != large_radius {
        cache.far.clear();
        cache.radius = large_radius;
    }
    if soft && cache.far.is_empty() && toned.len() <= 4_500_000 {
        let aborted = AtomicBool::new(false);
        cache.far.resize(toned.len(), [0.0; 4]);
        cache
            .far
            .par_chunks_mut(PIXEL_CHUNK)
            .enumerate()
            .for_each(|(block, output)| {
                if stale() {
                    aborted.store(true, Ordering::Relaxed);
                    return;
                }
                for (offset, result) in output.iter_mut().enumerate() {
                    *result = average(
                        toned,
                        width,
                        height,
                        block * PIXEL_CHUNK + offset,
                        large_radius,
                    );
                }
            });
        if aborted.load(Ordering::Relaxed) || stale() {
            cache.far.clear();
            return;
        }
    }
    let far_cache = &cache.far;
    let has_creative = [e.shutter, e.fisheye, e.flare, e.leak, e.bokeh, e.relight]
        .into_iter()
        .any(|v| v != 0.0);
    let detail = grade.sharpen * 0.008 + grade.texture * 0.005;
    let grain_unit = (1.0 + e.grain_size * width.max(height) as f32 / 120_000.0).max(1.0);
    let vignette_power = (2.0 - e.vignette_feather * 0.015).clamp(0.5, 2.0);
    pixels
        .par_chunks_mut(PIXEL_CHUNK)
        .enumerate()
        .for_each(|(block, chunk)| {
            if stale() {
                return;
            }
            for (offset_in_chunk, original) in chunk.iter_mut().enumerate() {
                let i = block * PIXEL_CHUNK + offset_in_chunk;
                let (x, y) = (i % width, i / width);
                let mut p = toned[i];
                let near = if detail != 0.0 {
                    average(toned, width, height, i, 1)
                } else {
                    p
                };
                let far = if soft {
                    far_cache
                        .get(i)
                        .copied()
                        .unwrap_or_else(|| average(toned, width, height, i, large_radius))
                } else {
                    p
                };
                let brightness = lum(far);
                let gate = if e.bloom_gate == 0.0 {
                    0.55
                } else {
                    e.bloom_gate * 0.01
                };
                let excess = (brightness - gate).max(0.0);
                let bright = excess * (excess / (0.03 + e.bloom_softness * 0.004)).clamp(0.0, 1.0);
                let gate = if grade.halation_threshold > 0.0 {
                    grade.halation_threshold.clamp(1.0, 100.0) / 100.0
                } else {
                    0.55
                };
                let wide = if grade.halation != 0.0 && e.halation_spread > 0.0 {
                    lum(average(
                        toned,
                        width,
                        height,
                        i,
                        large_radius + (e.halation_spread * large_radius as f32 * 0.02) as usize,
                    ))
                } else {
                    brightness
                };
                let halation = ((brightness - gate).max(0.0) + (wide - gate).max(0.0)) * 0.5;
                let displaced = if grade.prism != 0.0 {
                    let (s, c) = e.prism_angle.to_radians().sin_cos();
                    offset(
                        toned,
                        width,
                        height,
                        x,
                        y,
                        c,
                        s,
                        large_radius as f32 * (1.0 + e.prism_distance * 0.04),
                    )
                } else {
                    p
                };
                let original_luma = lum(p);
                let dx = (x as f32 / width as f32 - 0.5) * 2.0;
                let dy = (y as f32 / height as f32 - 0.5) * 2.0;
                let vignette = if grade.vignette == 0.0 {
                    1.0
                } else {
                    1.0 - (dx * dx + dy * dy).min(1.0).powf(vignette_power) * grade.vignette * 0.006
                };
                let noise = if grade.grain == 0.0 {
                    0.0
                } else {
                    let seed = ((x as f32 / grain_unit) as u32).wrapping_mul(374761393)
                        ^ ((y as f32 / grain_unit) as u32).wrapping_mul(668265263);
                    (((seed ^ (seed >> 13)).wrapping_mul(1274126177) >> 16) as f32 / 65535.0 - 0.5)
                        * grade.grain
                        * (0.001 + e.grain_roughness * 0.000007)
                };
                let mist = if grade.diffusion != 0.0 && e.mist_radius > 0.0 {
                    average(
                        toned,
                        width,
                        height,
                        i,
                        (large_radius as f32 * e.mist_radius / 40.0)
                            .round()
                            .max(1.0) as usize,
                    )
                } else {
                    far
                };
                for c in 0..3 {
                    p[c] += ((far[c] - brightness) - (p[c] - original_luma))
                        * grade.color_bleed
                        * 0.006;
                    p[c] += (displaced[c] - p[c]) * grade.prism * [0.004, 0.002, 0.006][c];
                    p[c] += (p[c] - near[c]) * detail + (p[c] - far[c]) * grade.clarity * 0.006;
                    p[c] += (mist[c] - p[c]) * grade.diffusion * 0.004
                        + if e.mist_mode == 0 {
                            (lum(mist) - 0.4).max(0.0) * grade.diffusion * 0.0015
                        } else {
                            0.0
                        };
                    p[c] = p[c] * vignette
                        + bright * grade.glow * 0.007
                        + halation * grade.halation * [0.009, 0.003, 0.001][c]
                        + noise;
                }
                if has_creative {
                    creative(&mut p, toned, width, height, x, y, dx, dy, e);
                }
                *original = blend(*original, p, amount);
            }
        });
}

fn offset(
    pixels: &[Pixel],
    width: usize,
    height: usize,
    x: usize,
    y: usize,
    dx: f32,
    dy: f32,
    length: f32,
) -> Pixel {
    let xx = x
        .saturating_add_signed((dx * length).round() as isize)
        .min(width - 1);
    let yy = y
        .saturating_add_signed((dy * length).round() as isize)
        .min(height - 1);
    pixels[yy * width + xx]
}

#[allow(clippy::too_many_arguments)]
fn creative(
    p: &mut Pixel,
    pixels: &[Pixel],
    w: usize,
    h: usize,
    x: usize,
    y: usize,
    dx: f32,
    dy: f32,
    e: crate::develop_effects::Effects,
) {
    if e.shutter != 0.0 {
        let (s, c) = e.shutter_angle.to_radians().sin_cos();
        let length = (0.005 + e.shutter_length * 0.001) * w.max(h) as f32;
        for step in [0.25, 0.5, 0.75, 1.0] {
            *p = blend(
                *p,
                offset(pixels, w, h, x, y, -c, -s, length * step),
                e.shutter * 0.0025,
            );
        }
    }
    if e.fisheye != 0.0 {
        let bend = (dx * dx + dy * dy).min(2.0) * e.fisheye * 0.003;
        let sx =
            ((1.0 + dx * (1.0 - bend)) * 0.5 * (w - 1) as f32).clamp(0.0, (w - 1) as f32) as usize;
        let sy =
            ((1.0 + dy * (1.0 - bend)) * 0.5 * (h - 1) as f32).clamp(0.0, (h - 1) as f32) as usize;
        *p = pixels[sy * w + sx];
    }
    if e.flare != 0.0 {
        let (s, c) = e.flare_angle.to_radians().sin_cos();
        let length = w as f32 * (0.015 + e.flare_width * 0.0016);
        let thickness = (1.0 + e.flare_height * h as f32 * 0.00022).max(1.0);
        let mut light = 0.0;
        for step in [-1.0, -0.66, -0.33, 0.0, 0.33, 0.66, 1.0] {
            let a = offset(pixels, w, h, x, y, c, s, length * step);
            let b = offset(
                pixels,
                w,
                h,
                x,
                y,
                c * length * step - s * thickness,
                s * length * step + c * thickness,
                1.0,
            );
            light += (lum(a).max(lum(b)) - 0.7).max(0.0);
        }
        for (v, tint) in p[..3].iter_mut().zip([0.35, 0.65, 1.0]) {
            *v += light * e.flare * 0.004 * tint;
        }
    }
    let position =
        |xx: f32, yy: f32, size: f32| ((dx - xx).hypot(dy - yy) / (0.1 + size * 0.013)).max(0.0);
    let mut leak = 0.0;
    if e.leak != 0.0 {
        let (s, c) = e.leak_angle.to_radians().sin_cos();
        leak = (1.0 - position(c, s, e.leak_size)).max(0.0).powi(2) * e.leak * 0.009;
    }
    let bokeh = (1.0 - position(e.bokeh_x, e.bokeh_y, e.bokeh_size)).clamp(0.0, 0.2)
        * 5.0
        * e.bokeh
        * 0.004;
    let light = (1.0 - position(e.light_x, e.light_y, e.light_size))
        .max(0.0)
        .powi(2)
        * e.relight
        * 0.01;
    for (v, tint) in p[..3].iter_mut().zip([1.0, 0.53, 0.22]) {
        *v = *v * (1.0 + light) + tint * leak + bokeh * (0.55 + tint * 0.45);
    }
}

fn average(toned: &[Pixel], width: usize, height: usize, i: usize, radius: usize) -> Pixel {
    let (x, y) = (i % width, i / width);
    let taps = [
        toned[y * width + x.saturating_sub(radius)],
        toned[y * width + (x + radius).min(width - 1)],
        toned[y.saturating_sub(radius) * width + x],
        toned[(y + radius).min(height - 1) * width + x],
    ];
    std::array::from_fn(|c| taps.iter().map(|p| p[c]).sum::<f32>() * 0.25)
}

fn apply_phases(
    pixels: &mut [Pixel],
    width: usize,
    height: usize,
    phases: &[Phase],
    mut scratch: Option<&mut PreviewScratch>,
    stale: &(impl Fn() -> bool + Sync),
) {
    for (index, phase) in phases
        .iter()
        .enumerate()
        .filter(|(_, p)| p.enabled && p.mix > 0.0)
    {
        if stale() {
            return;
        }
        let original = (phase.mix < 100.0).then(|| pixels.to_vec());
        apply(
            pixels,
            width,
            height,
            phase.grade,
            100.0,
            if index == 0 {
                scratch.as_deref_mut()
            } else {
                None
            },
            stale,
        );
        for layer in phase.looks.iter().filter(|layer| layer.amount > 0.0) {
            if stale() {
                return;
            }
            if layer.phases.is_empty() {
                apply(
                    pixels,
                    width,
                    height,
                    layer.grade,
                    layer.amount,
                    None,
                    stale,
                );
            } else {
                let original = (layer.amount < 100.0).then(|| pixels.to_vec());
                apply_phases(pixels, width, height, &layer.phases, None, stale);
                mix_original(pixels, original, layer.amount);
            }
        }
        for mask in phase
            .masks
            .iter()
            .filter(|m| m.enabled && m.adjustments != Grade::default())
        {
            if stale() {
                return;
            }
            let exposure = mask.adjustments.exposure.exp2();
            let Some(coverage) = crate::masking::Coverage::new(mask, width, height, stale) else {
                return;
            };
            pixels
                .par_chunks_mut(PIXEL_CHUNK)
                .enumerate()
                .for_each(|(block, chunk)| {
                    if stale() {
                        return;
                    }
                    for (offset, p) in chunk.iter_mut().enumerate() {
                        let i = block * PIXEL_CHUNK + offset;
                        let weight = coverage.weight(i, width, height, *p);
                        if weight > 0.0 {
                            *p = blend(*p, tone(*p, &mask.adjustments, exposure), weight);
                        }
                    }
                });
        }
        mix_original(pixels, original, phase.mix);
    }
}

fn mix_original(pixels: &mut [Pixel], original: Option<Vec<Pixel>>, amount: f32) {
    if let Some(original) = original {
        pixels
            .par_iter_mut()
            .zip(original)
            .for_each(|(p, a)| *p = blend(a, *p, amount / 100.0));
    }
}

pub fn render(source: &DynamicImage, recipe: &Recipe, before: bool) -> DynamicImage {
    render_inner(source, recipe, before, None, &|| false).expect("uncancelled export render")
}

fn render_inner(
    source: &DynamicImage,
    recipe: &Recipe,
    before: bool,
    mut scratch: Option<&mut PreviewScratch>,
    stale: &(impl Fn() -> bool + Sync),
) -> Option<DynamicImage> {
    if stale() {
        return None;
    }
    if before {
        return Some(source.clone());
    }
    let mut buffer = source.to_rgba32f();
    let (width, height) = buffer.dimensions();
    if width == 0 || height == 0 {
        return Some(DynamicImage::ImageRgba32F(buffer));
    }
    let channels = buffer.as_flat_samples_mut();
    let (pixels, rest) = channels.samples.as_chunks_mut::<4>();
    debug_assert!(rest.is_empty());
    let (w, h) = (width as usize, height as usize);
    if let Some(cache) = scratch
        .as_deref_mut()
        .filter(|_| recipe.phases.len() > 1 && pixels.len() <= 2_500_000)
    {
        let (prefix, last) = recipe.phases.split_at(recipe.phases.len() - 1);
        if let Some((_, result)) = cache
            .prefix
            .as_ref()
            .filter(|(previous, result)| previous == prefix && result.len() == pixels.len())
        {
            pixels.copy_from_slice(result);
        } else {
            cache.key = None;
            cache.far.clear();
            apply_phases(pixels, w, h, prefix, None, stale);
            if stale() {
                return None;
            }
            let (key, result) = cache.prefix.get_or_insert_with(|| (Vec::new(), Vec::new()));
            result.clear();
            result.extend_from_slice(pixels);
            key.clear();
            key.extend_from_slice(prefix);
        }
        apply_phases(pixels, w, h, last, Some(cache), stale);
    } else {
        if let Some(cache) = scratch.as_deref_mut()
            && cache.prefix.take().is_some()
        {
            cache.key = None;
            cache.far.clear();
        }
        apply_phases(pixels, w, h, &recipe.phases, scratch.as_deref_mut(), stale);
    }
    if stale() {
        return None;
    }
    let mut output = DynamicImage::ImageRgba32F(buffer);
    if recipe.exposure_blend.amount > 0.0
        && let Some(path) = &recipe.exposure_blend.image
    {
        let mut temporary = PreviewScratch::default();
        let cache = scratch.unwrap_or(&mut temporary);
        if cache
            .overlay
            .as_ref()
            .is_none_or(|(previous, _)| previous != path)
        {
            cache.overlay = develop_source(path).ok().map(|image| {
                let image = if image.width().max(image.height()) > width.max(height) {
                    image.resize(
                        width.max(height),
                        width.max(height),
                        image::imageops::FilterType::Triangle,
                    )
                } else {
                    image
                };
                (path.clone(), image.into_rgba32f())
            });
        }
        if let Some((_, overlay)) = &cache.overlay
            && let DynamicImage::ImageRgba32F(image) = &mut output
        {
            let b = &recipe.exposure_blend;
            let scale = if b.scale > 0.0 {
                (b.scale * 0.01).max(0.05)
            } else {
                1.0
            };
            let cover = (width as f32 / overlay.width() as f32)
                .max(height as f32 / overlay.height() as f32)
                * scale;
            let pixels = image.as_flat_samples_mut().samples.as_chunks_mut::<4>().0;
            pixels.par_iter_mut().enumerate().for_each(|(i, p)| {
                let x = ((i % w) as f32 - width as f32 * (0.5 + b.x * 0.005)) / cover
                    + overlay.width() as f32 * 0.5;
                let y = ((i / w) as f32 - height as f32 * (0.5 + b.y * 0.005)) / cover
                    + overlay.height() as f32 * 0.5;
                if x < 0.0 || y < 0.0 || x >= overlay.width() as f32 || y >= overlay.height() as f32
                {
                    return;
                }
                let q = overlay.get_pixel(x as u32, y as u32).0;
                for c in 0..3 {
                    let mixed = match b.mode {
                        0 => 1.0 - (1.0 - p[c]) * (1.0 - q[c]),
                        1 => p[c] * q[c],
                        _ => q[c],
                    };
                    p[c] += (mixed - p[c]) * q[3] * b.amount * 0.01;
                }
            });
        }
    }
    output = match recipe.rotation % 4 {
        1 => output.rotate90(),
        2 => output.rotate180(),
        3 => output.rotate270(),
        _ => output,
    };
    if recipe.flip {
        output = output.fliph();
    }
    if let Some(crop) = recipe.crop {
        let (x, y, w, h) = crop.pixels(output.width(), output.height());
        output = output.crop_imm(x, y, w, h);
    } else if recipe.ratio > 0.0 {
        let w = output.width();
        let h = output.height();
        let cw = (h as f32 * recipe.ratio).round().clamp(1.0, w as f32) as u32;
        let ch = (w as f32 / recipe.ratio).round().clamp(1.0, h as f32) as u32;
        output = output.crop_imm((w - cw) / 2, (h - ch) / 2, cw, ch);
    }
    if recipe.border > 0.0 {
        let src = output.into_rgba32f();
        let pad = (src.width().min(src.height()) as f32 * recipe.border * 0.01).round() as u32;
        let mut framed = image::Rgba32FImage::from_pixel(
            src.width() + 2 * pad,
            src.height() + 2 * pad,
            image::Rgba([1.0; 4]),
        );
        image::imageops::replace(&mut framed, &src, i64::from(pad), i64::from(pad));
        output = DynamicImage::ImageRgba32F(framed);
    }
    Some(output)
}

pub fn preview(
    source: &DynamicImage,
    recipe: &Recipe,
    before: bool,
    scratch: &mut PreviewScratch,
    stale: impl Fn() -> bool + Sync,
) -> Option<RgbaImage> {
    render_inner(source, recipe, before, Some(scratch), &stale).map(DynamicImage::into_rgba8)
}

#[cfg(test)]
mod crop_tests {
    use super::*;

    #[test]
    fn free_crop_uses_the_oriented_image_for_preview_and_export() {
        let source = DynamicImage::ImageRgba8(image::RgbaImage::from_fn(12, 8, |x, y| {
            image::Rgba([x as u8 * 17, y as u8 * 30, 0, 255])
        }));
        let crop = Crop {
            left: 0.25,
            top: 0.25,
            right: 0.75,
            bottom: 1.0,
        };
        let recipe = Recipe {
            rotation: 1,
            flip: true,
            crop: Some(crop),
            ..Recipe::default()
        };
        let rendered = render(&source, &recipe, false).into_rgba8();
        let expected = source.rotate90().fliph().crop_imm(2, 3, 4, 9).into_rgba8();
        assert_eq!(rendered, expected);
        assert_eq!(
            preview(
                &source,
                &recipe,
                false,
                &mut PreviewScratch::default(),
                || false
            )
            .unwrap(),
            expected
        );
        let saved = serde_json::to_string(&recipe).unwrap();
        assert_eq!(
            serde_json::from_str::<Recipe>(&saved).unwrap().crop,
            Some(crop)
        );
        let legacy = serde_json::from_str::<Recipe>(r#"{"ratio":1.0}"#).unwrap();
        let legacy_crop = render(&source, &legacy, false).into_rgba8();
        assert_eq!(legacy_crop.dimensions(), (8, 8));
    }
}

pub fn display(source: &DynamicImage, recipe: &Recipe, before: bool) -> RgbaImage {
    render(source, recipe, before).into_rgba8()
}
