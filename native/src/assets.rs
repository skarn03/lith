use crate::engine::LookLayer;
use eframe::egui::{self, Color32, ColorImage, TextureHandle};
use serde_json::Value;

pub fn icon(ctx: &egui::Context, key: &str, tint: Color32) -> Option<TextureHandle> {
    let mark = format!("{key}:'");
    let paths = [
        include_str!("../../workspace-ui.js"),
        include_str!("../../action-ui.js"),
    ]
    .into_iter()
    .find_map(|js| {
        js.split_once(&mark)?
            .1
            .split_once('\'')
            .map(|(path, _)| path)
    })?;
    let stroke = format!("#{:02x}{:02x}{:02x}", tint.r(), tint.g(), tint.b());
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"><g fill="none" stroke="{stroke}" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round">{paths}</g></svg>"#
    );
    let tree = resvg::usvg::Tree::from_str(&svg, &Default::default()).ok()?;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(48, 48)?;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(2.0, 2.0),
        &mut pixmap.as_mut(),
    );
    Some(ctx.load_texture(
        key,
        ColorImage::from_rgba_premultiplied([48, 48], pixmap.data()),
        Default::default(),
    ))
}

pub fn looks() -> Vec<LookLayer> {
    let mut looks: Vec<_> = include_str!("../../app.js")
        .lines()
        .filter_map(|line| {
            let (name, rest) = line.trim().strip_prefix("['")?.split_once("',")?;
            if name == "Original" {
                return None;
            }
            let (_, fields) = rest.split_once('{')?;
            let (fields, _) = fields.split_once('}')?;
            let grade = fields
                .split(',')
                .filter_map(|field| {
                    let (key, value) = field.split_once(':')?;
                    Some((
                        key.trim().to_owned(),
                        Value::from(value.trim().parse::<f64>().ok()?),
                    ))
                })
                .collect();
            Some(LookLayer {
                name: name.into(),
                amount: 100.0,
                grade: serde_json::from_value(Value::Object(grade)).ok()?,
                phases: vec![],
            })
        })
        .collect();
    let raw = include_str!("../../looks-library.js")
        .trim()
        .trim_start_matches("window.extraLooks=")
        .trim_end_matches(';');
    if let Ok(rows) = serde_json::from_str::<Vec<(String, String, Value)>>(raw) {
        looks.extend(rows.into_iter().filter_map(|(name, _, value)| {
            let mut grade: crate::engine::Grade = serde_json::from_value(value.clone()).ok()?;
            grade.color_tools.import_classic(&value);
            Some(LookLayer {
                name,
                grade,
                amount: 100.0,
                phases: vec![],
            })
        }));
    }
    looks
}
