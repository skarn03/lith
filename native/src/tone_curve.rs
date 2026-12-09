use eframe::egui::{self, Pos2, Stroke, Vec2};

pub const IDENTITY: [f32; 9] = [0.0, 0.125, 0.25, 0.375, 0.5, 0.625, 0.75, 0.875, 1.0];

pub fn legacy(offsets: [f32; 3]) -> [f32; 9] {
    let offsets = [0.0, offsets[0], offsets[1], offsets[2], 0.0];
    std::array::from_fn(|i| {
        (IDENTITY[i] + (offsets[i / 2] + offsets[i.div_ceil(2)]) * 0.005).clamp(0.0, 1.0)
    })
}

pub fn sample(points: &[f32; 9], x: f32) -> f32 {
    let position = x.clamp(0.0, 1.0) * 8.0;
    let index = (position as usize).min(7);
    let t = position - index as f32;
    let d0 = points[index] - IDENTITY[index];
    let d1 = points[index + 1] - IDENTITY[index + 1];
    x + d0 + (d1 - d0) * (t * t * (3.0 - 2.0 * t))
}

pub fn graph(ui: &mut egui::Ui, curve: &mut Option<[f32; 9]>, offsets: &mut [f32; 3]) {
    let mut points = curve.unwrap_or_else(|| legacy(*offsets));
    let side = ui.available_width().min(288.0);
    let (box_rect, response) =
        ui.allocate_exact_size(Vec2::splat(side), egui::Sense::click_and_drag());
    let bounds = box_rect.shrink(10.0);
    let at = |x: f32, y: f32| {
        Pos2::new(
            bounds.left() + x * bounds.width(),
            bounds.bottom() - y * bounds.height(),
        )
    };
    let active_id = response.id.with("point");
    if let Some(pointer) = response.interact_pointer_pos() {
        if response.drag_started() || response.clicked() {
            let fraction = (pointer.x - bounds.left()) / bounds.width();
            ui.data_mut(|data| {
                data.insert_temp(active_id, (fraction * 8.0).round().clamp(0.0, 8.0) as usize)
            });
        }
        if (response.dragged() || response.clicked())
            && let Some(index) = ui.data(|data| data.get_temp::<usize>(active_id))
        {
            points[index] = ((bounds.bottom() - pointer.y) / bounds.height()).clamp(0.0, 1.0);
            *curve = Some(points);
        }
    }
    let painter = ui.painter().with_clip_rect(box_rect);
    let visuals = ui.visuals();
    painter.rect(
        box_rect,
        8,
        visuals.extreme_bg_color,
        visuals.window_stroke,
        egui::StrokeKind::Inside,
    );
    for i in 0..=4 {
        let v = i as f32 * 0.25;
        painter.line_segment([at(v, 0.0), at(v, 1.0)], visuals.window_stroke);
        painter.line_segment([at(0.0, v), at(1.0, v)], visuals.window_stroke);
    }
    painter.line_segment([at(0.0, 0.0), at(1.0, 1.0)], visuals.window_stroke);
    painter.add(egui::Shape::line(
        (0..=96)
            .map(|i| {
                let x = i as f32 / 96.0;
                at(x, sample(&points, x).clamp(0.0, 1.0))
            })
            .collect(),
        Stroke::new(2.0_f32, visuals.hyperlink_color),
    ));
    for (i, y) in points.iter().enumerate() {
        painter.circle_filled(at(IDENTITY[i], *y), 3.5, visuals.hyperlink_color);
    }
    ui.horizontal(|ui| {
        ui.label("Drag points to shape tones");
        if ui.small_button("Reset").clicked() {
            *curve = None;
            *offsets = [0.0; 3];
        }
    });
}
