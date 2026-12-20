#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod assets;
mod color_tools;
mod develop_effects;
mod engine;
mod library;
mod masking;
mod raw;
mod source_cache;
mod studio;
mod theme;
mod tone_curve;
mod worker;

fn main() -> eframe::Result {
    let mut args = std::env::args_os().skip(1);
    if args.next().is_some_and(|arg| arg == "--smoke-render") {
        let input = args.next().map(Into::into);
        let output: Option<std::path::PathBuf> = args.next().map(Into::into);
        if let Some(dir) = output.clone() {
            std::panic::set_hook(Box::new(move |error| {
                let _ = std::fs::write(dir.join("error.txt"), error.to_string());
            }));
        }
        if let Err(error) = smoke_render(input, output.clone()) {
            if let Some(dir) = output {
                let _ = std::fs::write(dir.join("error.txt"), error.to_string());
            }
            std::process::exit(1);
        }
        return Ok(());
    }
    let mut viewport = eframe::egui::ViewportBuilder::default()
        .with_inner_size([1360.0, 800.0])
        .with_min_inner_size([850.0, 550.0]);
    if let Ok(icon) = eframe::icon_data::from_png_bytes(include_bytes!("../../build/icon.png")) {
        viewport = viewport.with_icon(icon);
    }
    eframe::run_native(
        "Lith — Photo Studio",
        eframe::NativeOptions {
            viewport,
            ..Default::default()
        },
        Box::new(|cc| Ok(Box::new(studio::Studio::new(cc)))),
    )
}

fn smoke_render(
    input: Option<std::path::PathBuf>,
    output_dir: Option<std::path::PathBuf>,
) -> engine::anyhow_result::Result<()> {
    use image::GenericImageView;
    let source = engine::develop_source(&input.ok_or("Expected an input photo")?)?;
    let folder = output_dir.ok_or("Expected an output folder")?;
    let mut recipe = engine::Recipe::default();
    recipe.phases[0].grade.exposure = 0.5;
    recipe.phases[0].grade.glow = 20.0;
    let started = std::time::Instant::now();
    let proxy = source.thumbnail(720, 720);
    let resized = started.elapsed();
    let started = std::time::Instant::now();
    assert_eq!(
        engine::display(&proxy, &recipe, false).dimensions(),
        proxy.dimensions()
    );
    let preview = started.elapsed();
    let mut scratch = engine::PreviewScratch::default();
    let _ = engine::preview(&proxy, &recipe, false, &mut scratch, || false).unwrap();
    recipe.phases[0].grade.glow = 60.0;
    let started = std::time::Instant::now();
    let cached = engine::preview(&proxy, &recipe, false, &mut scratch, || false).unwrap();
    let cached_time = started.elapsed();
    assert_eq!(cached, engine::display(&proxy, &recipe, false));
    assert!(engine::preview(&proxy, &recipe, false, &mut scratch, || true).is_none());
    let mut mask = masking::Mask::new(masking::Kind::Linear);
    mask.start = Some(masking::Point { x: 0.0, y: 0.5 });
    mask.end = Some(masking::Point { x: 1.0, y: 0.5 });
    mask.adjustments.exposure = -1.0;
    let plain = engine::display(&proxy, &recipe, false);
    recipe.phases[0].masks.push(mask);
    let masked = engine::display(&proxy, &recipe, false);
    assert_ne!(
        plain.get_pixel(0, proxy.height() / 2),
        masked.get_pixel(0, proxy.height() / 2)
    );
    assert_eq!(
        plain.get_pixel(proxy.width() - 1, proxy.height() / 2),
        masked.get_pixel(proxy.width() - 1, proxy.height() / 2)
    );
    recipe.phases[0].masks.clear();
    let mut layered = recipe.clone();
    layered.phases.push(engine::Phase::default());
    for exposure in [0.1, 0.3] {
        layered.phases[1].grade.exposure = exposure;
        assert_eq!(
            engine::preview(&proxy, &layered, false, &mut scratch, || false).unwrap(),
            engine::display(&proxy, &layered, false)
        );
    }
    layered.phases[1].grade = recipe.phases[0].grade;
    assert_eq!(
        engine::preview(&proxy, &layered, false, &mut scratch, || false).unwrap(),
        engine::display(&proxy, &layered, false)
    );
    layered.phases.remove(0);
    assert_eq!(
        engine::preview(&proxy, &layered, false, &mut scratch, || false).unwrap(),
        engine::display(&proxy, &layered, false)
    );
    let started = std::time::Instant::now();
    let full = engine::render(&source, &recipe, false);
    let rendered = started.elapsed();
    let fit = source.resize(1536, 1536, image::imageops::FilterType::Triangle);
    let started = std::time::Instant::now();
    let _ = engine::display(&fit, &recipe, false);
    let fit_rendered = started.elapsed();
    assert_eq!(source.dimensions(), full.dimensions());
    assert_ne!(source.to_rgba8().as_raw(), full.to_rgba8().as_raw());
    let started = std::time::Instant::now();
    worker::write(
        &folder,
        "Lith smoke",
        full.clone(),
        worker::Format::Jpeg,
        100,
    )?;
    let jpeg_time = started.elapsed();
    let started = std::time::Instant::now();
    worker::write(&folder, "Lith smoke", full, worker::Format::Png16, 100)?;
    let png_time = started.elapsed();
    let png = engine::develop_source(&folder.join("Lith smoke-edited.png"))?;
    assert_eq!(png.dimensions(), source.dimensions());
    assert_eq!(png.color().bits_per_pixel(), 64);
    let mut effects = engine::Recipe::default();
    let original = engine::display(&proxy, &effects, false);
    let mut curve = tone_curve::IDENTITY;
    curve[4] = 0.72;
    effects.phases[0].grade.curve_points = Some(curve);
    assert_ne!(original, engine::display(&proxy, &effects, false));
    for (label, edit) in [
        (
            "flare",
            (|e: &mut develop_effects::Effects| e.flare = 80.0)
                as fn(&mut develop_effects::Effects),
        ),
        ("shutter", |e: &mut develop_effects::Effects| {
            e.shutter = 80.0;
            e.shutter_length = 60.0;
        }),
        ("fisheye", |e: &mut develop_effects::Effects| {
            e.fisheye = 80.0
        }),
        ("leak", |e: &mut develop_effects::Effects| {
            e.leak = 80.0;
            e.leak_size = 80.0;
        }),
        ("bokeh", |e: &mut develop_effects::Effects| {
            e.bokeh = 80.0;
            e.bokeh_size = 30.0;
        }),
        ("relight", |e: &mut develop_effects::Effects| {
            e.relight = 80.0;
            e.light_size = 60.0;
        }),
    ] {
        effects = engine::Recipe::default();
        edit(&mut effects.phases[0].grade.effects);
        assert_ne!(
            original,
            engine::display(&proxy, &effects, false),
            "{label} should change pixels"
        );
    }
    effects = engine::Recipe::default();
    effects.exposure_blend.image = Some(folder.join("Lith smoke-edited.png"));
    effects.exposure_blend.amount = 50.0;
    assert_ne!(original, engine::display(&proxy, &effects, false));
    assert_eq!(
        engine::develop_source(&folder.join("Lith smoke-edited.jpg"))?.dimensions(),
        source.dimensions()
    );
    std::fs::write(
        folder.join("result.txt"),
        format!(
            "Source: {} × {}\nProxy resize: {resized:.1?}\nProxy render: {preview:.1?}\nCached strength render: {cached_time:.1?}\nFull render: {rendered:.1?}\n1536px fit render: {fit_rendered:.1?}\nJPEG quality 100 encode + write: {jpeg_time:.1?}\n16-bit PNG encode + write: {png_time:.1?}\nVerified both full-size outputs, gradient coverage, cache parity and cancellation\n",
            source.width(),
            source.height(),
        ),
    )?;
    Ok(())
}
