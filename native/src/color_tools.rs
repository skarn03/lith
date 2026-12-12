use eframe::egui::{self, Color32, Vec2};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Band {
    pub hue: f32,
    pub saturation: f32,
    pub luminance: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Wheel {
    pub hue: f32,
    pub strength: f32,
    pub luminance: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Color {
    pub bands: [Band; 8],
    pub wheels: [Wheel; 4],
    pub balance: f32,
    pub blending: f32,
}

const BANDS: [(&str, f32); 8] = [
    ("Red", 0.),
    ("Orange", 30.),
    ("Yellow", 60.),
    ("Green", 120.),
    ("Aqua", 180.),
    ("Blue", 240.),
    ("Purple", 275.),
    ("Magenta", 315.),
];
const WHEELS: [&str; 4] = ["Shadows", "Midtones", "Highlights", "Global"];

fn rgb(h: f32, chroma: f32, base: f32) -> [f32; 3] {
    let sector = h.rem_euclid(360.) / 60.;
    let x = chroma * (1. - (sector.rem_euclid(2.) - 1.).abs());
    let color = match sector as u8 {
        0 => [chroma, x, 0.],
        1 => [x, chroma, 0.],
        2 => [0., chroma, x],
        3 => [0., x, chroma],
        4 => [x, 0., chroma],
        _ => [chroma, 0., x],
    };
    color.map(|v| base + v)
}

fn hue([r, g, b]: [f32; 3], top: f32, span: f32) -> f32 {
    (60. * if r == top {
        (g - b) / span
    } else if g == top {
        2. + (b - r) / span
    } else {
        4. + (r - g) / span
    })
    .rem_euclid(360.)
}

fn luminance([r, g, b]: [f32; 3]) -> f32 {
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

fn smooth(v: f32) -> f32 {
    let v = v.clamp(0., 1.);
    v * v * (3. - 2. * v)
}

impl Color {
    pub fn mix(&self, source: [f32; 3]) -> [f32; 3] {
        if self.bands == [Band::default(); 8] {
            return source;
        }
        let sample = source.map(|v| v.clamp(0., 1.));
        let top = sample.into_iter().fold(0., f32::max);
        let bottom = sample.into_iter().fold(1., f32::min);
        let span = top - bottom;
        if span < 1e-5 {
            return source;
        }
        let light = (top + bottom) * 0.5;
        let h = hue(sample, top, span);
        let upper = BANDS
            .iter()
            .position(|(_, center)| *center > h)
            .unwrap_or(8);
        let (left, right) = (upper.saturating_sub(1), upper % 8);
        let a = self.bands[left];
        let b = self.bands[right];
        if a == Band::default() && b == Band::default() {
            return source;
        }
        let end = if right == 0 { 360. } else { BANDS[right].1 };
        let weight = smooth((h - BANDS[left].1) / (end - BANDS[left].1));
        let blend = |a: f32, b: f32| a + (b - a) * weight;
        let hue_shift = blend(a.hue, b.hue);
        let sat = blend(a.saturation, b.saturation) * 0.01;
        let lum = blend(a.luminance, b.luminance) * 0.01;
        let original_sat = span / (1. - (2. * light - 1.).abs()).max(1e-5);
        let target_sat = (original_sat * (1. + sat)).clamp(0., 1.);
        let target_light = light + lum * if lum > 0. { 1. - light } else { light };
        let chroma = (1. - (2. * target_light - 1.).abs()) * target_sat;
        let target = rgb(h + hue_shift, chroma, target_light - chroma * 0.5);
        std::array::from_fn(|i| source[i] + target[i] - sample[i])
    }

    pub fn grade(&self, source: [f32; 3]) -> [f32; 3] {
        if self.wheels == [Wheel::default(); 4] {
            return source;
        }
        let y = (luminance(source).clamp(0., 1.) - self.balance * 0.0025).clamp(0., 1.);
        let overlap = 0.13 + self.blending * 0.0025;
        let shadows = 1. - smooth((y - (0.29 - overlap)) / (2. * overlap));
        let highlights = smooth((y - (0.71 - overlap)) / (2. * overlap));
        let mids = (1. - shadows) * (1. - highlights);
        let mut output = source;
        for (wheel, weight) in self.wheels.iter().zip([shadows, mids, highlights, 1.]) {
            if weight == 0. || (wheel.strength == 0. && wheel.luminance == 0.) {
                continue;
            }
            let tint = rgb(wheel.hue, 1., 0.);
            let neutral = luminance(tint);
            for i in 0..3 {
                output[i] += weight
                    * ((tint[i] - neutral) * wheel.strength * 0.0022 + wheel.luminance * 0.0025);
            }
        }
        output
    }

    pub fn import_classic(&mut self, value: &serde_json::Value) {
        let number = |key: &str| value[key].as_f64().unwrap_or_default() as f32;
        for (i, (name, _)) in BANDS.iter().enumerate() {
            for (suffix, field) in [("Hue", 0), ("Sat", 1), ("Lum", 2)] {
                let key = format!("hsl{name}{suffix}");
                if value.get(&key).is_some() {
                    let band = &mut self.bands[i];
                    *match field {
                        0 => &mut band.hue,
                        1 => &mut band.saturation,
                        _ => &mut band.luminance,
                    } = number(&key);
                }
            }
        }
        for (wheel, name) in self.wheels.iter_mut().zip(WHEELS) {
            let key = format!("grade{name}");
            if value.get(&key).is_some() {
                wheel.strength = number(&key).clamp(0., 100.);
            }
            if let Some(hex) = value[format!("{key}Color")]
                .as_str()
                .and_then(|v| v.strip_prefix('#'))
                && hex.len() == 6
                && let Ok(n) = u32::from_str_radix(hex, 16)
            {
                let rgb = [n >> 16, n >> 8 & 255, n & 255].map(|v| v as f32 / 255.);
                let top = rgb.into_iter().fold(0., f32::max);
                let span = top - rgb.into_iter().fold(1., f32::min);
                if span > 0. {
                    wheel.hue = hue(rgb, top, span);
                }
                wheel.strength *= span;
            }
        }
        if value.get("gradeBalance").is_some() {
            self.balance = number("gradeBalance").clamp(-100., 100.);
        }
        if value.get("gradeBlend").is_some() {
            self.blending = number("gradeBlend").clamp(0., 100.);
        }
    }
}

fn selection(ui: &egui::Ui, id: &str, len: usize) -> (egui::Id, usize) {
    let id = ui.make_persistent_id(id);
    let selected = ui
        .ctx()
        .data(|data| data.get_temp::<usize>(id))
        .unwrap_or(0)
        .min(len - 1);
    (id, selected)
}

fn swatch(hue: f32, strength: f32) -> Color32 {
    let [r, g, b] = rgb(hue, strength, (1. - strength) * 0.67).map(|v| (v * 255.) as u8);
    Color32::from_rgb(r, g, b)
}

fn wheel(ui: &mut egui::Ui, color: &mut Wheel, size: f32) {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::click_and_drag());
    let radius = (size * 0.5 - 4.).max(1.);
    let center = rect.center();
    if let Some(pos) = response.interact_pointer_pos()
        && (response.clicked() || response.dragged() || response.drag_started())
    {
        let delta = pos - center;
        color.strength = (delta.length() * 100. / radius).clamp(0., 100.);
        if color.strength > 0. {
            color.hue = (-delta.y.atan2(delta.x).to_degrees()).rem_euclid(360.);
        }
    }
    if response.double_clicked() {
        color.strength = 0.;
    }
    let mesh = ui.ctx().data_mut(|data| {
        let id = egui::Id::new("color wheel geometry");
        if let Some(mesh) = data.get_temp::<egui::Mesh>(id) {
            return mesh;
        }
        let mut mesh = egui::Mesh::default();
        mesh.colored_vertex(egui::Pos2::ZERO, swatch(0., 0.));
        for step in 0..=60 {
            let hue = step as f32 * 6.;
            let angle = hue.to_radians();
            mesh.colored_vertex(egui::pos2(angle.cos(), -angle.sin()), swatch(hue, 0.92));
            if step > 0 {
                mesh.add_triangle(0, step, step + 1);
            }
        }
        data.insert_temp(id, mesh.clone());
        mesh
    });
    let mut mesh = mesh;
    for vertex in &mut mesh.vertices {
        vertex.pos = center + vertex.pos.to_vec2() * radius;
    }
    ui.painter().add(egui::Shape::mesh(mesh));
    let angle = color.hue.to_radians();
    let point = center + Vec2::new(angle.cos(), -angle.sin()) * (radius * color.strength * 0.01);
    ui.painter().circle_filled(point, 5., Color32::WHITE);
    ui.painter()
        .circle_stroke(point, 5., egui::Stroke::new(1.5_f32, Color32::BLACK));
    response.on_hover_text("Drag to choose a tint. Double-click to set strength to zero.");
}

#[derive(Clone, Copy, Default, PartialEq)]
pub enum Panel {
    #[default]
    Basic,
    Grading,
    Mixer,
}

impl Panel {
    pub fn tabs(&mut self, ui: &mut egui::Ui, basic: &str) {
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(self, Self::Basic, basic);
            ui.selectable_value(self, Self::Grading, "Grading");
            ui.selectable_value(self, Self::Mixer, "HSL Mixer");
        });
        ui.separator();
    }
}

pub fn grading_panel(ui: &mut egui::Ui, color: &mut Color) {
    let slider = crate::studio::slider;
    ui.scope(|ui| {
        let (id, mut selected) = selection(ui, "tonal range", WHEELS.len());
        ui.horizontal_wrapped(|ui| {
            for (i, label) in WHEELS.iter().enumerate() {
                ui.selectable_value(&mut selected, i, *label);
            }
        });
        ui.ctx().data_mut(|data| data.insert_temp(id, selected));
        let range = &mut color.wheels[selected];
        ui.horizontal(|ui| {
            wheel(ui, range, 112.);
            ui.vertical(|ui| {
                ui.label(WHEELS[selected]);
                ui.label(format!("{:.0}° · {:.0}%", range.hue, range.strength));
                if ui.small_button("Reset range").clicked() {
                    *range = Wheel::default();
                }
            });
        });
        slider(ui, "Tint hue", &mut range.hue, 0., 360.);
        slider(ui, "Tint strength", &mut range.strength, 0., 100.);
        slider(ui, "Tonal luminance", &mut range.luminance, -100., 100.);
        slider(
            ui,
            "Shadow / highlight balance",
            &mut color.balance,
            -100.,
            100.,
        );
        slider(ui, "Tonal overlap", &mut color.blending, 0., 100.);
    });
}

pub fn mixer_panel(ui: &mut egui::Ui, color: &mut Color) {
    let slider = crate::studio::slider;
    ui.scope(|ui| {
        let (id, mut selected) = selection(ui, "color band", BANDS.len());
        ui.horizontal_wrapped(|ui| {
            for (i, (label, hue)) in BANDS.iter().enumerate() {
                let (rect, hit) = ui.allocate_exact_size(Vec2::splat(23.), egui::Sense::click());
                ui.painter()
                    .circle_filled(rect.center(), 8., swatch(*hue, 0.88));
                if selected == i || hit.hovered() {
                    ui.painter()
                        .circle_stroke(rect.center(), 10., ui.visuals().selection.stroke);
                }
                hit.widget_info(|| {
                    egui::WidgetInfo::selected(
                        egui::WidgetType::SelectableLabel,
                        true,
                        selected == i,
                        *label,
                    )
                });
                if hit.on_hover_text(*label).clicked() {
                    selected = i;
                }
            }
        });
        ui.ctx().data_mut(|data| data.insert_temp(id, selected));
        ui.strong(BANDS[selected].0);
        let band = &mut color.bands[selected];
        slider(ui, "Hue shift", &mut band.hue, -60., 60.);
        slider(ui, "Saturation", &mut band.saturation, -100., 100.);
        slider(ui, "Luminance", &mut band.luminance, -100., 100.);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hue_bands_and_tonal_ranges_are_selective() {
        let mut c = Color::default();
        c.bands[0].saturation = -100.;
        let red = c.mix([0.8, 0.2, 0.2]);
        assert!((red[0] - red[1]).abs() < 1e-6);
        assert_eq!([0.2, 0.8, 0.2], c.mix([0.2, 0.8, 0.2]));
        c.wheels[0] = Wheel {
            hue: 210.,
            strength: 40.,
            luminance: 10.,
        };
        assert_ne!(c.grade([0.12; 3]), [0.12; 3]);
        assert_eq!(c.grade([0.9; 3]), [0.9; 3]);
        c.wheels[1].luminance = 50.;
        assert!(c.grade([0.5; 3])[0] > 0.5);
    }

    #[test]
    fn photo_preview_and_export_apply_color_tools() {
        use crate::engine::{self, Recipe};
        let source = image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
            8,
            8,
            image::Rgb([204, 51, 51]),
        ));
        let mut recipe = Recipe::default();
        let plain = engine::display(&source, &recipe, false);
        let tools = &mut recipe.phases[0].grade.color_tools;
        tools.bands[0].saturation = -100.;
        tools.wheels[1].luminance = 35.;
        let preview = engine::display(&source, &recipe, false);
        let export = engine::render(&source, &recipe, false).to_rgba8();
        assert_eq!(export, preview);
        assert_ne!(preview, plain);
        assert_eq!(preview.get_pixel(0, 0)[0], preview.get_pixel(0, 0)[1]);
        let saved = serde_json::to_vec(&recipe).unwrap();
        assert_eq!(recipe, serde_json::from_slice(&saved).unwrap());
    }
}
