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

    pub fn weight(&self, p: Point, rgb: [f32; 4], aspect: f32) -> f32 {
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
