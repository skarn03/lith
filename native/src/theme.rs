use eframe::egui::{
    self, Color32, CornerRadius, FontFamily, FontId, Margin, Stroke, TextStyle, Vec2,
};

fn rgb(channels: [u8; 3]) -> Color32 {
    Color32::from_rgb(channels[0], channels[1], channels[2])
}

pub fn secondary(v: &egui::Visuals) -> Color32 {
    if v.dark_mode {
        rgb([168, 164, 154])
    } else {
        rgb([90, 83, 71])
    }
}

pub fn icon_tint(key: &str, dark: [u8; 3], light: bool) -> Color32 {
    if !light {
        return rgb(dark);
    }
    rgb(match key {
        "light" | "star" | "curve" | "sample" => [139, 79, 16],
        "color" | "overlay" | "trash" => [155, 48, 91],
        "effects" | "looks" | "flip" | "radial" | "invert" | "prism" | "grain" | "bokeh"
        | "double" => [102, 62, 158],
        "frame" | "reset" | "rotate" | "erase" => [151, 64, 39],
        "nodes" | "power" | "photo" | "plus" | "brush" | "mask" => [30, 104, 79],
        _ => [37, 85, 145],
    })
}

pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        "cormorant".into(),
        egui::FontData::from_static(include_bytes!(
            "../../fonts/cormorantgaramond/CormorantGaramond[wght].ttf"
        ))
        .into(),
    );
    let mut display_fonts = vec!["cormorant".into()];
    display_fonts.extend(fonts.families[&FontFamily::Proportional].iter().cloned());
    fonts
        .families
        .insert(FontFamily::Name("display".into()), display_fonts);
    ctx.set_fonts(fonts);
}

pub fn display(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("display".into()))
}

pub fn apply(ctx: &egui::Context, light: bool) {
    let (canvas, panel, surface, raised, line, text, muted, accent, selected) = if light {
        (
            [224, 220, 210],
            [242, 238, 228],
            [233, 228, 216],
            [222, 214, 197],
            [199, 189, 169],
            [39, 34, 26],
            [100, 89, 70],
            [111, 75, 34],
            [231, 214, 183],
        )
    } else {
        (
            [20, 20, 20],
            [29, 29, 28],
            [37, 36, 34],
            [50, 47, 42],
            [65, 61, 53],
            [245, 240, 229],
            [168, 164, 154],
            [230, 192, 136],
            [66, 52, 37],
        )
    };
    let mut v = if light {
        egui::Visuals::light()
    } else {
        egui::Visuals::dark()
    };
    v.panel_fill = rgb(panel);
    v.window_fill = rgb(panel);
    v.extreme_bg_color = rgb(canvas);
    v.faint_bg_color = rgb(surface);
    v.override_text_color = Some(rgb(text));
    v.hyperlink_color = rgb(accent);
    v.selection.bg_fill = rgb(selected);
    v.selection.stroke = Stroke::new(1.0_f32, rgb(accent));
    v.window_stroke = Stroke::new(1.0_f32, rgb(line));
    v.window_corner_radius = CornerRadius::same(16);
    v.menu_corner_radius = CornerRadius::same(10);
    v.slider_trailing_fill = true;
    for w in [
        &mut v.widgets.noninteractive,
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        w.corner_radius = CornerRadius::same(7);
        w.expansion = 0.0;
        w.fg_stroke = Stroke::new(1.5_f32, rgb(text));
    }
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, rgb(line));
    v.widgets.noninteractive.bg_fill = rgb(raised);
    v.widgets.inactive.weak_bg_fill = rgb(surface);
    v.widgets.inactive.bg_fill = rgb(raised);
    v.widgets.inactive.bg_stroke = Stroke::NONE;
    v.widgets.hovered.weak_bg_fill = rgb(raised);
    v.widgets.hovered.bg_fill = rgb(raised);
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, rgb(muted));
    v.widgets.active.bg_fill = rgb(selected);
    v.widgets.active.weak_bg_fill = rgb(selected);
    v.widgets.active.bg_stroke = v.selection.stroke;
    v.widgets.open.weak_bg_fill = rgb(raised);
    ctx.set_visuals(v);
    ctx.style_mut(|s| {
        s.spacing.item_spacing = Vec2::new(8.0, 8.0);
        s.spacing.button_padding = Vec2::new(11.0, 5.0);
        s.spacing.interact_size.y = 30.0;
        s.spacing.slider_rail_height = 3.0;
        s.spacing.window_margin = Margin::same(16);
        s.spacing.menu_margin = Margin::same(8);
        s.spacing.scroll = egui::style::ScrollStyle::thin();
        s.animation_time = 0.14;
        s.text_styles.insert(TextStyle::Heading, display(25.0));
        s.text_styles
            .insert(TextStyle::Body, FontId::proportional(13.0));
        s.text_styles
            .insert(TextStyle::Button, FontId::proportional(12.0));
    });
}

pub fn panel(ctx: &egui::Context, horizontal: i8, vertical: i8) -> egui::Frame {
    let v = ctx.style().visuals.clone();
    egui::Frame::new()
        .fill(v.panel_fill)
        .inner_margin(Margin::symmetric(horizontal, vertical))
        .stroke(v.window_stroke)
}

pub fn primary(ui: &mut egui::Ui, label: impl Into<String>) -> egui::Response {
    let v = ui.visuals();
    let fill = v.hyperlink_color;
    let ink = if v.dark_mode {
        Color32::from_rgb(38, 27, 16)
    } else {
        Color32::WHITE
    };
    ui.add(
        egui::Button::new(egui::RichText::new(label.into()).strong().color(ink))
            .fill(fill)
            .min_size(Vec2::new(78.0, 32.0)),
    )
}
