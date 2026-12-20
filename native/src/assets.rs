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
    })
    .or_else(|| match key {
        "zoom" => Some(r#"<circle cx="10" cy="10" r="6"/><path d="m15 15 5 5M7 10h6m-3-3v6"/>"#),
        "rotate" => Some(r#"<path d="M3 4v6h6M3 10a9 9 0 1 1 2 8M11 10h6v6h-6z"/>"#),
        "flip" => Some(r#"<path d="M12 3v18M8 6l-5 9h5V6Zm8 0 5 9h-5V6Z"/>"#),
        "brush" => Some(r#"<path d="m10 13 8-9a2 2 0 0 1 3 3l-9 8m0 0c0 4-3 6-8 5 2-1 1-3 2-5s4-2 6 0Z"/>"#),
        "gradient" => Some(r#"<rect x="3" y="4" width="18" height="16" rx="2"/><path d="M7 8v8m4-6v6m4-4v4m3-2v2"/>"#),
        "radial" => Some(r#"<circle cx="12" cy="12" r="9"/><circle cx="12" cy="12" r="5"/><path d="M12 12h.01"/>"#),
        "sample" => Some(r#"<path d="m14 7 3-3a2 2 0 0 1 3 3l-3 3M12 6l6 6m-5-3-9 9v2h2l9-9"/>"#),
        "overlay" => Some(r#"<path d="M2 12s4-6 10-6 10 6 10 6-4 6-10 6S2 12 2 12Z"/><circle cx="12" cy="12" r="2.5"/>"#),
        "invert" => Some(r#"<circle cx="12" cy="12" r="8"/><path d="M12 4v16m0-4 5-5m-5 1 4-4"/>"#),
        "erase" => Some(r#"<path d="m3 14 9-10 8 7-8 9H8l-5-6Zm4-4 8 7m-3 3h9"/>"#),
        _ => None,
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
