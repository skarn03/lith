use crate::engine::Grade;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stroke {
    pub points: Vec<Point>,
    pub size: f32,
    #[serde(default)]
    pub erase: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Brush,
    #[default]
    Linear,
    Radial,
    Color,
}

impl Kind {
    pub const ALL: [Self; 4] = [Self::Brush, Self::Linear, Self::Radial, Self::Color];
    pub fn title(self) -> &'static str {
        match self {
            Self::Brush => "Brush",
            Self::Linear => "Gradient",
            Self::Radial => "Radial",
            Self::Color => "Color range",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Combine {
    #[default]
    Add,
    Subtract,
    Intersect,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Mask {
    pub name: String,
    #[serde(rename = "type")]
    pub kind: Kind,
    pub enabled: bool,
    pub invert: bool,
    #[serde(rename = "combinedInvert")]
    pub combined_invert: bool,
    pub combine: Combine,
    pub feather: f32,
    pub start: Option<Point>,
    pub end: Option<Point>,
    pub angle: f32,
    pub color: String,
    pub tolerance: f32,
    pub strokes: Vec<Stroke>,
    pub components: Vec<Mask>,
    pub adjustments: Grade,
}

impl Default for Mask {
    fn default() -> Self {
        Self {
            name: String::new(),
            kind: Kind::Linear,
            enabled: true,
            invert: false,
            combined_invert: false,
            combine: Combine::Add,
            feather: 65.0,
            start: None,
            end: None,
            angle: 0.0,
            color: "#e0a060".into(),
            tolerance: 25.0,
            strokes: vec![],
            components: vec![],
            adjustments: Grade::default(),
        }
    }
}

impl Mask {
    pub fn same_selection(&self, other: &Self) -> bool {
        self.kind == other.kind
            && self.invert == other.invert
            && self.combined_invert == other.combined_invert
            && self.feather == other.feather
            && self.start == other.start
            && self.end == other.end
            && self.angle == other.angle
            && self.color == other.color
            && self.tolerance == other.tolerance
            && self.strokes == other.strokes
            && self.components == other.components
    }
    pub fn has_shape(&self) -> bool {
        match self.kind {
            Kind::Brush => self.strokes.iter().any(|stroke| !stroke.points.is_empty()),
            Kind::Linear | Kind::Radial => self.start.zip(self.end).is_some_and(|(a, b)| a != b),
            Kind::Color => true,
        }
    }

    pub fn new(kind: Kind) -> Self {
        Self {
            name: kind.title().into(),
            kind,
            ..Self::default()
        }
    }
    pub fn color_bytes(&self) -> [u8; 3] {
        let color = self
            .color
            .strip_prefix('#')
            .and_then(|s| u32::from_str_radix(s, 16).ok())
            .unwrap_or(0xe0a060);
        [(color >> 16) as u8, (color >> 8) as u8, color as u8]
    }
    fn shape(&self, p: Point, rgb: [f32; 4], aspect: f32) -> f32 {
        let f = (self.feather * 0.01).clamp(0.01, 1.0);
        let soften = |r: f32| ((1.0 - r) / f).clamp(0.0, 1.0);
        let weight = match self.kind {
            Kind::Linear | Kind::Radial => self.start.zip(self.end).map_or(0.0, |(a, b)| {
                let (dx, dy) = ((b.x - a.x) * aspect, b.y - a.y);
                let (x, y) = ((p.x - a.x) * aspect, p.y - a.y);
                if self.kind == Kind::Linear {
                    let d = dx * dx + dy * dy;
                    if d < 1e-8 {
                        return 0.0;
                    }
                    ((0.5 + f * 0.5 - (x * dx + y * dy) / d) / f).clamp(0.0, 1.0)
                } else {
                    let (s, c) = self.angle.to_radians().sin_cos();
                    soften(
                        ((x * c + y * s) / dx.abs().max(0.002))
                            .hypot((y * c - x * s) / dy.abs().max(0.002)),
                    )
                }
            }),
            Kind::Brush => {
                let mut alpha: f32 = 0.0;
                for stroke in &self.strokes {
                    let radius = stroke.size.max(0.0001) * aspect.min(1.0);
                    let mut coverage: f32 = 0.0;
                    let mut last = None;
                    for &point in &stroke.points {
                        let a: Point = last.unwrap_or(point);
                        let (dx, dy) = ((point.x - a.x) * aspect, point.y - a.y);
                        let (x, y) = ((p.x - a.x) * aspect, p.y - a.y);
                        let t =
                            ((x * dx + y * dy) / (dx * dx + dy * dy).max(1e-10)).clamp(0.0, 1.0);
                        coverage = coverage.max(soften((x - t * dx).hypot(y - t * dy) / radius));
                        last = Some(point);
                    }
                    alpha = if stroke.erase {
                        alpha * (1.0 - coverage)
                    } else {
                        alpha + (1.0 - alpha) * coverage
                    };
                }
                alpha
            }
            Kind::Color => {
                let target = self.color_bytes().map(|c| c as f32 / 255.0);
                let distance = (0..3)
                    .map(|i| (rgb[i] - target[i]).powi(2))
                    .sum::<f32>()
                    .sqrt();
                soften(distance / (self.tolerance / 100.0).max(0.01))
            }
        };
        if self.invert { 1.0 - weight } else { weight }
    }

    #[cfg(test)]
    fn weight(&self, p: Point, rgb: [f32; 4], aspect: f32) -> f32 {
        let mut coverage = self.shape(p, rgb, aspect);
        for shape in self.components.iter().filter(|s| s.enabled) {
            let v = shape.shape(p, rgb, aspect);
            coverage = match shape.combine {
                Combine::Add => coverage + (1.0 - coverage) * v,
                Combine::Subtract => coverage * (1.0 - v),
                Combine::Intersect => coverage * v,
            };
        }
        if self.combined_invert {
            1.0 - coverage
        } else {
            coverage
        }
    }
}

/// Rasterize brush segments only where their feathered footprint can reach.
pub struct Coverage<'a> {
    mask: &'a Mask,
    brush: Option<Vec<f32>>,
    components: Vec<Coverage<'a>>,
}

impl<'a> Coverage<'a> {
    pub fn new(
        mask: &'a Mask,
        width: usize,
        height: usize,
        stale: &impl Fn() -> bool,
    ) -> Option<Self> {
        Self::prepare(mask, width, height, stale, true)
    }

    fn prepare(
        mask: &'a Mask,
        width: usize,
        height: usize,
        stale: &impl Fn() -> bool,
        combined: bool,
    ) -> Option<Self> {
        let brush = if mask.kind == Kind::Brush && !mask.strokes.is_empty() {
            Some(raster_brush(mask, width, height, stale)?)
        } else {
            None
        };
        let components = if combined {
            mask.components
                .iter()
                .filter(|shape| shape.enabled)
                .map(|shape| Self::prepare(shape, width, height, stale, false))
                .collect::<Option<Vec<_>>>()?
        } else {
            Vec::new()
        };
        Some(Self {
            mask,
            brush,
            components,
        })
    }

    fn shape(&self, index: usize, point: Point, color: [f32; 4], aspect: f32) -> f32 {
        if let Some(brush) = &self.brush {
            let weight = brush[index];
            if self.mask.invert {
                1.0 - weight
            } else {
                weight
            }
        } else {
            self.mask.shape(point, color, aspect)
        }
    }

    pub fn weight(&self, index: usize, width: usize, height: usize, color: [f32; 4]) -> f32 {
        let point = Point {
            x: (index % width) as f32 / width as f32,
            y: (index / width) as f32 / height as f32,
        };
        let aspect = width as f32 / height as f32;
        let mut coverage = self.shape(index, point, color, aspect);
        for shape in &self.components {
            let value = shape.shape(index, point, color, aspect);
            coverage = match shape.mask.combine {
                Combine::Add => coverage + (1.0 - coverage) * value,
                Combine::Subtract => coverage * (1.0 - value),
                Combine::Intersect => coverage * value,
            };
        }
        if self.mask.combined_invert {
            1.0 - coverage
        } else {
            coverage
        }
    }
}

fn raster_brush(
    mask: &Mask,
    width: usize,
    height: usize,
    stale: &impl Fn() -> bool,
) -> Option<Vec<f32>> {
    let mut result = vec![0.0; width * height];
    let mut stroke_weights = vec![0.0_f32; width * height];
    let mut touched = Vec::new();
    let w = width as f32;
    let h = height as f32;
    let aspect = w / h;
    let feather = (mask.feather * 0.01).clamp(0.01, 1.0);
    for stroke in &mask.strokes {
        let radius = stroke.size.max(0.0001) * aspect.min(1.0);
        let rx = radius / aspect;
        let mut previous = None;
        for &b in &stroke.points {
            if stale() {
                return None;
            }
            let a: Point = previous.unwrap_or(b);
            previous = Some(b);
            let dx = (b.x - a.x) * aspect;
            let dy = b.y - a.y;
            let denom = (dx * dx + dy * dy).max(1e-10);
            let x0 = ((a.x.min(b.x) - rx) * w).floor().clamp(0.0, w) as usize;
            let x1 = ((a.x.max(b.x) + rx) * w).ceil().clamp(0.0, w) as usize;
            let y0 = ((a.y.min(b.y) - radius) * h).floor().clamp(0.0, h) as usize;
            let y1 = ((a.y.max(b.y) + radius) * h).ceil().clamp(0.0, h) as usize;
            for py in y0..y1 {
                let y = py as f32 / h - a.y;
                for px in x0..x1 {
                    let x = (px as f32 / w - a.x) * aspect;
                    let t = ((x * dx + y * dy) / denom).clamp(0.0, 1.0);
                    let distance = (x - t * dx).hypot(y - t * dy);
                    let weight = ((1.0 - distance / radius) / feather).clamp(0.0, 1.0);
                    if weight > 0.0 {
                        let index = py * width + px;
                        if stroke_weights[index] == 0.0 {
                            touched.push(index);
                        }
                        stroke_weights[index] = stroke_weights[index].max(weight);
                    }
                }
            }
        }
        for index in touched.drain(..) {
            let weight = std::mem::take(&mut stroke_weights[index]);
            let alpha = &mut result[index];
            *alpha = if stroke.erase {
                *alpha * (1.0 - weight)
            } else {
                *alpha + (1.0 - *alpha) * weight
            };
        }
    }
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rasterized_brush_matches_stroke_math() {
        let points: Vec<_> = (0..96)
            .map(|i| Point {
                x: 0.10 + i as f32 / 140.0,
                y: 0.45 + (i as f32 * 0.11).sin() * 0.12,
            })
            .collect();
        let mut mask = Mask {
            kind: Kind::Brush,
            strokes: vec![
                Stroke {
                    points: points.clone(),
                    size: 0.035,
                    erase: false,
                },
                Stroke {
                    points: points[25..52].to_vec(),
                    size: 0.016,
                    erase: true,
                },
            ],
            ..Mask::default()
        };
        mask.components.push(Mask {
            combine: Combine::Intersect,
            start: Some(Point { x: 0.0, y: 0.0 }),
            end: Some(Point { x: 1.0, y: 1.0 }),
            ..Mask::default()
        });
        for (w, h) in [(256, 160), (160, 256)] {
            let started = std::time::Instant::now();
            let expected: Vec<_> = (0..w * h)
                .map(|i| {
                    mask.weight(
                        Point {
                            x: (i % w) as f32 / w as f32,
                            y: (i / w) as f32 / h as f32,
                        },
                        [0.5; 4],
                        w as f32 / h as f32,
                    )
                })
                .collect();
            let old = started.elapsed();
            let started = std::time::Instant::now();
            let prepared = Coverage::new(&mask, w, h, &|| false).unwrap();
            let actual: Vec<_> = (0..w * h)
                .map(|i| prepared.weight(i, w, h, [0.5; 4]))
                .collect();
            let new = started.elapsed();
            assert_eq!(actual, expected);
            println!("{w}×{h}: stroke math {old:.2?}, rasterized {new:.2?}");
        }
    }
}
