use crate::engine::Recipe;
use eframe::egui::{self, TextureHandle};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Effects {
    pub mist_mode: u8,
    pub mist_radius: f32,
    pub bloom_gate: f32,
    pub bloom_softness: f32,
    pub halation_spread: f32,
    pub flare: f32,
    pub flare_width: f32,
    pub flare_height: f32,
    pub flare_angle: f32,
    pub prism_distance: f32,
    pub prism_angle: f32,
    pub grain_size: f32,
    pub grain_roughness: f32,
    pub vignette_feather: f32,
    pub shutter: f32,
    #[serde(rename = "shutterAngle")]
    pub shutter_angle: f32,
    #[serde(rename = "shutterLength")]
    pub shutter_length: f32,
    pub fisheye: f32,
    #[serde(rename = "lightLeak")]
    pub leak: f32,
    #[serde(rename = "leakAngle")]
    pub leak_angle: f32,
    #[serde(rename = "leakSize")]
    pub leak_size: f32,
    pub bokeh: f32,
    pub bokeh_size: f32,
    pub bokeh_x: f32,
    pub bokeh_y: f32,
    pub relight: f32,
    pub light_size: f32,
    pub light_x: f32,
    pub light_y: f32,
}

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ExposureBlend {
    pub image: Option<std::path::PathBuf>,
    pub amount: f32,
    pub mode: u8,
    pub scale: f32,
    pub x: f32,
    pub y: f32,
}

pub(crate) fn panel(
    ui: &mut egui::Ui,
    category: &mut usize,
    recipe: &mut Recipe,
    phase: usize,
    place: &mut Option<bool>,
    icons: &std::collections::HashMap<&str, TextureHandle>,
) {
    ui.horizontal_wrapped(|ui| {
        for (i, label) in ["Optics", "Film", "Creative", "Blend", "Finish"]
            .into_iter()
            .enumerate()
        {
            ui.selectable_value(category, i, label);
        }
    });
    ui.separator();
    let g = &mut recipe.phases[phase].grade;
    let e = &mut g.effects;
    let s = crate::studio::slider;
    match *category {
        0 => {
            card(ui, icons, "effects", "Diffusion / mist", true, |ui| {
                ui.horizontal_wrapped(|ui| {
                    for (label, mode, amount, radius) in [
                        ("Black mist ¼", 1, 25., 25.),
                        ("Soft portrait", 0, 38., 42.),
                        ("Dream mist", 0, 65., 65.),
                    ] {
                        if ui.small_button(label).clicked() {
                            e.mist_mode = mode;
                            g.diffusion = amount;
                            e.mist_radius = radius;
                        }
                    }
                });
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut e.mist_mode, 0, "White mist");
                    ui.selectable_value(&mut e.mist_mode, 1, "Black mist");
                });
                s(ui, "Filter strength", &mut g.diffusion, 0., 100.);
                egui::CollapsingHeader::new("Fine controls")
                    .show(ui, |ui| s(ui, "Mist radius", &mut e.mist_radius, 0., 100.));
            });
            card(ui, icons, "light", "Bloom & threshold gate", false, |ui| {
                s(ui, "Bloom strength", &mut g.glow, 0., 100.);
                s(ui, "Threshold (0 = auto)", &mut e.bloom_gate, 0., 100.);
                s(ui, "Gate softness", &mut e.bloom_softness, 0., 100.);
                s(ui, "Bloom radius", &mut g.glow_radius, 0., 100.);
            });
            card(ui, icons, "effects", "Layered halation", false, |ui| {
                s(ui, "Strength", &mut g.halation, 0., 100.);
                s(
                    ui,
                    "Threshold (0 = auto)",
                    &mut g.halation_threshold,
                    0.,
                    100.,
                );
                s(ui, "Wide spread", &mut e.halation_spread, 0., 100.);
            });
            card(ui, icons, "lens", "Anamorphic lens flare", false, |ui| {
                s(ui, "Strength", &mut e.flare, 0., 100.);
                s(ui, "Streak length", &mut e.flare_width, 0., 100.);
                s(ui, "Streak height", &mut e.flare_height, 0., 100.);
                s(ui, "Angle", &mut e.flare_angle, -180., 180.);
            });
            card(ui, icons, "prism", "Prism & glass", false, |ui| {
                s(ui, "Strength", &mut g.prism, 0., 100.);
                s(ui, "Distance", &mut e.prism_distance, 0., 100.);
                s(ui, "Angle", &mut e.prism_angle, -180., 180.);
            });
        }
        1 => {
            card(ui, icons, "curve", "Dynamic matte shadows", true, |ui| {
                s(ui, "Matte shadows", &mut g.matte, 0., 100.);
                s(ui, "Fade", &mut g.fade, 0., 100.);
            });
            card(ui, icons, "grain", "Grain structure", false, |ui| {
                s(ui, "Grain", &mut g.grain, 0., 100.);
                s(ui, "Size", &mut e.grain_size, 0., 100.);
                s(ui, "Roughness", &mut e.grain_roughness, 0., 100.);
            });
        }
        2 => {
            card(ui, icons, "motion", "Shutter drag", true, |ui| {
                s(ui, "Strength", &mut e.shutter, 0., 100.);
                s(ui, "Length", &mut e.shutter_length, 0., 100.);
                s(ui, "Angle", &mut e.shutter_angle, -180., 180.);
            });
            card(ui, icons, "lens", "Fisheye lens", false, |ui| {
                s(ui, "Distortion", &mut e.fisheye, -100., 100.)
            });
            card(ui, icons, "color", "Color bleeding", false, |ui| {
                s(ui, "Strength", &mut g.color_bleed, 0., 100.)
            });
            card(ui, icons, "light", "Darkroom light leaks", false, |ui| {
                s(ui, "Strength", &mut e.leak, 0., 100.);
                s(ui, "Spread", &mut e.leak_size, 0., 100.);
                s(ui, "Angle", &mut e.leak_angle, -180., 180.);
            });
            card(ui, icons, "bokeh", "Bokeh painter", false, |ui| {
                if ui.button("Place on photo").clicked() {
                    *place = Some(true);
                }
                s(ui, "Strength", &mut e.bokeh, 0., 100.);
                s(ui, "Size", &mut e.bokeh_size, 0., 100.);
            });
            card(
                ui,
                icons,
                "light",
                "Artificial light placement",
                false,
                |ui| {
                    if ui.button("Place on photo").clicked() {
                        *place = Some(false);
                    }
                    s(ui, "Strength", &mut e.relight, 0., 100.);
                    s(ui, "Size", &mut e.light_size, 0., 100.);
                },
            );
        }
        3 => card(ui, icons, "double", "Double exposure", true, |ui| {
            let b = &mut recipe.exposure_blend;
            if ui.button("Choose overlay photo…").clicked()
                && let Some(path) = rfd::FileDialog::new()
                    .add_filter("Photo", &["jpg", "jpeg", "png", "webp", "tif", "tiff"])
                    .pick_file()
            {
                b.image = Some(path);
                if b.amount == 0.0 {
                    b.amount = 50.0;
                }
            }
            if let Some(path) = &b.image {
                ui.label(path.file_name().unwrap_or_default().to_string_lossy());
            }
            ui.horizontal_wrapped(|ui| {
                for (i, mode) in ["Screen", "Multiply", "Normal"].into_iter().enumerate() {
                    ui.selectable_value(&mut b.mode, i as u8, mode);
                }
            });
            s(ui, "Strength", &mut b.amount, 0., 100.);
            s(ui, "Scale (0 = fit)", &mut b.scale, 0., 200.);
            s(ui, "Horizontal offset", &mut b.x, -100., 100.);
            s(ui, "Vertical offset", &mut b.y, -100., 100.);
            if b.image.is_some() && ui.small_button("Remove overlay").clicked() {
                *b = ExposureBlend::default();
            }
        }),
        _ => card(ui, icons, "radial", "Vignette", true, |ui| {
            s(ui, "Strength", &mut g.vignette, 0., 100.);
            s(ui, "Feather", &mut e.vignette_feather, 0., 100.);
        }),
    }
}

fn card(
    ui: &mut egui::Ui,
    icons: &std::collections::HashMap<&str, TextureHandle>,
    key: &str,
    title: &str,
    open: bool,
    body: impl FnOnce(&mut egui::Ui),
) {
    egui::Frame::new()
        .fill(ui.visuals().faint_bg_color)
        .corner_radius(10)
        .inner_margin(10)
        .stroke(ui.visuals().window_stroke)
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            crate::studio::develop_section(ui, icons, key, title, open, |ui| {
                ui.add_space(4.0);
                body(ui);
            });
        });
}
