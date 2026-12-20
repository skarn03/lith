use crate::{
    assets,
    engine::{Crop, LookLayer, Phase, Recipe},
    library::{self, Photo, Store},
    masking::{Kind, Mask, Point, Stroke},
    worker::{self, ExportEvent, Format, PreviewJob, PreviewResult, PreviewWorker},
};
use eframe::egui::{self, Align2, Color32, ColorImage, Key, RichText, TextureHandle, Vec2};
use std::{
    collections::{BTreeSet, HashMap, VecDeque},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver},
    },
    time::{Duration, Instant},
};

const TOOLS: &[(&str, &str, [u8; 3])] = &[
    ("light", "Light", [239, 172, 91]),
    ("color", "Color", [232, 133, 168]),
    ("detail", "Detail", [124, 175, 247]),
    ("effects", "Effects", [180, 152, 240]),
    ("frame", "Frame", [229, 153, 117]),
    ("looks", "Looks", [180, 152, 240]),
    ("mask", "Masks", [110, 203, 178]),
];

#[derive(Clone)]
enum EditClipboard {
    Photo(Recipe),
    Phases(Vec<Phase>),
}

const EDIT_CLIPBOARD_TAG: &str = "Lith Native photo edits";

#[derive(Default)]
struct CropEditor {
    draft: Option<Crop>,
    drag: Option<(egui::Pos2, Crop, CropHandle)>,
}

#[derive(Clone, Copy)]
enum CropHandle {
    Draw,
    Move,
    Resize(i8, i8),
}

#[derive(Clone, Copy)]
enum PhaseAction {
    Rename,
    Duplicate,
    Earlier,
    Later,
    Remove,
    Bypass,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SettingsTab {
    Projects,
    Appearance,
    Shortcuts,
    Export,
}

const REBINDABLE: &[(&str, Key, bool, bool)] = &[
    ("Before / after", Key::B, false, false),
    ("Max detail", Key::H, false, false),
    ("Masks", Key::M, false, false),
    ("Looks", Key::L, false, false),
    ("Favorite", Key::F, false, false),
    ("Rename phase", Key::F2, false, false),
    ("Add phase", Key::N, true, false),
    ("Bypass phase", Key::D, true, false),
    ("Duplicate phase", Key::D, true, true),
    ("Photo focus", Key::F, true, false),
    ("Import photos", Key::O, true, false),
    ("Add to export queue", Key::E, true, false),
    ("Open export queue", Key::E, true, true),
    ("Fit photo", Key::Num0, false, false),
];

fn binding_name(key: Key, command: bool, shift: bool, alt: bool) -> String {
    format!(
        "{}{}{}{}",
        if command { "Ctrl+" } else { "" },
        if shift { "Shift+" } else { "" },
        if alt { "Alt+" } else { "" },
        key.name()
    )
}

fn sync_sections(target: &mut Phase, source: &Phase, checked: [bool; 5]) {
    let (a, b) = (&mut target.grade, &source.grade);
    if checked[0] {
        a.temperature = b.temperature;
        a.tint = b.tint;
        a.saturation = b.saturation;
        a.vibrance = b.vibrance;
        a.color_tools = b.color_tools;
    }
    if checked[1] {
        a.effects = b.effects;
        a.fade = b.fade;
        a.grain = b.grain;
        a.vignette = b.vignette;
        a.glow = b.glow;
        a.halation = b.halation;
        a.diffusion = b.diffusion;
        a.sharpen = b.sharpen;
        a.clarity = b.clarity;
        a.texture = b.texture;
        a.glow_radius = b.glow_radius;
        a.halation_threshold = b.halation_threshold;
        a.matte = b.matte;
        a.prism = b.prism;
        a.color_bleed = b.color_bleed;
    }
    if checked[2] {
        target.looks = source.looks.clone();
    }
    if checked[3] {
        a.exposure = b.exposure;
        a.contrast = b.contrast;
        a.highlights = b.highlights;
        a.shadows = b.shadows;
        a.highlight_compression = b.highlight_compression;
        a.native_curve = b.native_curve;
        a.curve_points = b.curve_points;
    }
    if checked[4] {
        target.masks = source.masks.clone();
    }
}

#[cfg(test)]
mod workflow_tests {
    use super::*;

    #[test]
    fn selective_sync_keeps_destination_light_and_masks() {
        let mut source = Phase::default();
        source.grade.exposure = 2.0;
        source.grade.temperature = 17.0;
        source.grade.diffusion = 45.0;
        let mut destination = Phase::default();
        destination.grade.exposure = -1.0;
        destination.masks.push(Mask::new(Kind::Linear));
        sync_sections(&mut destination, &source, [true, true, false, false, false]);
        assert_eq!(destination.grade.temperature, 17.0);
        assert_eq!(destination.grade.diffusion, 45.0);
        assert_eq!(destination.grade.exposure, -1.0);
        assert_eq!(destination.masks.len(), 1);
    }

    #[test]
    fn slider_drag_leaves_neighbor_values_untouched() {
        let ctx = egui::Context::default();
        let mut values = [0.0, 12.5];
        let frame = |values: &mut [f32; 2], events| {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        Vec2::new(400.0, 220.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        slider(ui, "Exposure", &mut values[0], -4.0, 4.0);
                        slider(ui, "Highlights", &mut values[1], -100.0, 100.0);
                    });
                },
            );
        };
        frame(&mut values, vec![]);
        assert_eq!(values, [0.0, 12.5]);
        let pos = egui::pos2(260.0, 49.0);
        let press = |pos, pressed| egui::Event::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: egui::Modifiers::NONE,
        };
        frame(
            &mut values,
            vec![egui::Event::PointerMoved(pos), press(pos, true)],
        );
        let end = egui::pos2(330.0, 49.0);
        frame(&mut values, vec![egui::Event::PointerMoved(end)]);
        frame(&mut values, vec![press(end, false)]);
        assert!(values[0] > 0.0);
        assert_eq!(values[1], 12.5);
    }
}

const SHORTCUTS: &[(&str, &[(&str, &str)])] = &[
    (
        "Browse & review",
        &[
            ("Ctrl+Shift+F", "Find photos"),
            ("← / →", "Previous / next photo"),
            ("Alt+0–5", "Clear or set rating"),
            ("Ctrl+Shift+K", "Create virtual copy"),
        ],
    ),
    (
        "Develop & view",
        &[
            ("1–7", "Switch Develop tools"),
            ("Tab", "Toggle photo focus"),
            ("+ / −", "Zoom in / zoom out"),
            ("Esc", "Cancel preview or leave focus"),
        ],
    ),
    (
        "Phases",
        &[
            ("Ctrl+1–7", "Select a phase or add the next one"),
            ("Alt+← / →", "Move active phase earlier or later"),
            ("Ctrl+Backspace", "Remove active phase"),
        ],
    ),
    (
        "Copy, save & export",
        &[
            ("Ctrl+C / Ctrl+V", "Copy and paste edits"),
            ("Ctrl+Shift+C", "Copy all photo edits"),
            ("Ctrl+Z / Ctrl+Shift+Z", "Undo / redo"),
            ("Ctrl+S", "Save edits"),
            ("F1", "Show this guide"),
        ],
    ),
];

pub struct Studio {
    store: Store,
    sources: Arc<crate::source_cache::SourceCache>,
    state_path: PathBuf,
    installed_session: Option<PathBuf>,
    install_announced: bool,
    next_install_poll: Instant,
    photos: Vec<Photo>,
    catalog_path: Option<PathBuf>,
    projects: Vec<String>,
    project: String,
    project_name: String,
    show_settings: bool,
    gallery_open: bool,
    reveal_filmstrip: bool,
    phases_open: bool,
    reference: Option<usize>,
    survey: bool,
    collection: Option<usize>,
    collection_open: bool,
    collection_draft: library::SmartCollection,
    exposure_open: bool,
    exposure_result: Option<Vec<(Photo, f32)>>,
    exposure_rx: Option<Receiver<Result<Vec<(Photo, f32)>, String>>>,
    history_preview: Option<Recipe>,
    settings_tab: SettingsTab,
    selected: Option<usize>,
    phase: usize,
    tab: usize,
    query: String,
    look_query: String,
    audition: Option<LookLayer>,
    look_thumbnails: HashMap<String, TextureHandle>,
    look_jobs: mpsc::SyncSender<(PathBuf, LookLayer)>,
    look_results: Receiver<(PathBuf, String, image::RgbaImage)>,
    pending_looks: std::collections::HashSet<String>,
    only_favorites: bool,
    only_rejected: bool,
    minimum_rating: u8,
    before: bool,
    zoom: f32,
    pan: Vec2,
    icons: HashMap<&'static str, TextureHandle>,
    looks: Vec<LookLayer>,
    request: u64,
    preview: PreviewWorker,
    preview_result: Receiver<PreviewResult>,
    preview_at: Instant,
    preview_ms: Option<u128>,
    preview_pending: bool,
    preview_failed: bool,
    maximum_preview: bool,
    effect_category: usize,
    color_panel: crate::color_tools::Panel,
    place_effect: Option<bool>,
    mask_index: usize,
    sub_mask: Option<usize>,
    mask_overlay: bool,
    mask_erase: bool,
    brush_size: f32,
    mask_handle: u8,
    mask_overlay_worker: PreviewWorker,
    mask_overlay_result: Receiver<PreviewResult>,
    mask_overlay_request: u64,
    mask_overlay_key: Option<(PathBuf, crate::raw::Settings, Mask)>,
    mask_overlay_texture: Option<TextureHandle>,
    mask_drag_old: Option<Recipe>,
    mask_drag_shape: Option<(Point, Point)>,
    texture: Option<TextureHandle>,
    preview_has_frame: bool,
    preview_crop_source: bool,
    crop_editor: Option<CropEditor>,
    last_preview: Option<(PathBuf, Recipe, u32, bool, bool)>,
    refine_at: Option<Instant>,
    save_at: Option<Instant>,
    notice: String,
    feedback: Option<(String, Instant)>,
    thumbs: HashMap<PathBuf, Option<TextureHandle>>,
    thumb_order: VecDeque<PathBuf>,
    thumb_jobs: mpsc::SyncSender<PathBuf>,
    thumb_result: Receiver<(PathBuf, Option<image::RgbaImage>)>,
    export_edge: u32,
    preset_name: String,
    batch_targets: BTreeSet<usize>,
    batch_open: bool,
    batch_sections: [bool; 5],
    compare_with: Option<usize>,
    compare_original: bool,
    compare_query: String,
    compare_worker: PreviewWorker,
    compare_result: Receiver<PreviewResult>,
    compare_failed: bool,
    compare_texture: Option<TextureHandle>,
    compare_request: u64,
    shortcut_search: String,
    shortcut_capture: Option<String>,
    snapshot_name: String,
    custom_look_name: String,
    show_export: bool,
    format: Format,
    quality: u8,
    export: Option<(Arc<AtomicBool>, Receiver<ExportEvent>)>,
    export_from_queue: bool,
    export_done: usize,
    export_failed: usize,
    export_total: usize,
    undo: Vec<Recipe>,
    redo: Vec<Recipe>,
    edit_anchor: Option<Recipe>,
    phase_selection: BTreeSet<usize>,
    clipboard: Option<EditClipboard>,
    focus_view: bool,
    rename_phase: bool,
    gallery_focus: bool,
}

impl Studio {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let ctx = &cc.egui_ctx;
        crate::theme::install_fonts(ctx);
        let state_path = std::env::var_os("LITH_NATIVE_STATE")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                dirs::data_local_dir()
                    .unwrap_or_else(std::env::temp_dir)
                    .join("Lith Native")
                    .join("studio.json")
            });
        let store: Store = std::fs::read(&state_path)
            .ok()
            .and_then(|v| serde_json::from_slice(&v).ok())
            .unwrap_or_default();
        let sources = Arc::new(crate::source_cache::SourceCache::default());
        let (preview, preview_result) = PreviewWorker::start(ctx.clone(), sources.clone());
        let (compare_worker, compare_result) = PreviewWorker::start(ctx.clone(), sources.clone());
        let (mask_overlay_worker, mask_overlay_result) =
            PreviewWorker::start(ctx.clone(), sources.clone());
        let (thumb_jobs, jobs) = mpsc::sync_channel::<PathBuf>(16);
        let (send, thumb_result) = mpsc::channel();
        let repaint = ctx.clone();
        let thumbnail_sources = sources.clone();
        std::thread::spawn(move || {
            while let Ok(path) = jobs.recv() {
                let image = if let Some(source) =
                    thumbnail_sources.existing_decode(&path, Default::default())
                {
                    Some(source.thumbnail(168, 112).into_rgba8())
                } else {
                    crate::engine::develop_with_settings(&path, Default::default(), true)
                        .ok()
                        .map(|v| v.thumbnail(168, 112).into_rgba8())
                };
                if send.send((path, image)).is_err() {
                    break;
                }
                repaint.request_repaint();
            }
        });
        let (look_jobs, look_rx) = mpsc::sync_channel::<(PathBuf, LookLayer)>(8);
        let (look_tx, look_results) = mpsc::channel();
        let repaint = ctx.clone();
        std::thread::spawn(move || {
            let pool = rayon::ThreadPoolBuilder::new().num_threads(1).build().ok();
            let mut source = None;
            while let Ok((path, look)) = look_rx.recv() {
                if source
                    .as_ref()
                    .is_none_or(|(old, _): &(PathBuf, image::DynamicImage)| old != &path)
                {
                    source = crate::engine::develop_with_settings(&path, Default::default(), true)
                        .ok()
                        .map(|img| (path.clone(), img.thumbnail(144, 144)));
                }
                let mut recipe = Recipe::default();
                let name = look.name.clone();
                recipe.phases[0].looks.push(look);
                let image = if let Some((_, img)) = &source {
                    let render = || crate::engine::display(img, &recipe, false);
                    if let Some(pool) = &pool {
                        pool.install(render)
                    } else {
                        render()
                    }
                } else {
                    image::RgbaImage::new(1, 1)
                };
                if look_tx.send((path, name, image)).is_err() {
                    break;
                }
                repaint.request_repaint();
            }
        });
        let icons = studio_icons(ctx, store.light);
        crate::theme::apply(ctx, store.light);
        let (format, quality, export_edge) =
            store
                .export_defaults
                .as_ref()
                .map_or((Format::Jpeg, 100, 0), |preset| {
                    (
                        if preset.png {
                            Format::Png16
                        } else {
                            Format::Jpeg
                        },
                        preset.quality,
                        preset.edge,
                    )
                });
        let mut app = Self {
            photos: store.imported.clone(),
            store,
            sources,
            state_path,
            installed_session: std::env::var_os("LITH_INSTALL_SESSION").map(PathBuf::from),
            install_announced: false,
            next_install_poll: Instant::now(),
            catalog_path: None,
            projects: vec![],
            project: "All projects".into(),
            project_name: String::new(),
            show_settings: false,
            gallery_open: false,
            reveal_filmstrip: false,
            phases_open: false,
            reference: None,
            survey: false,
            collection: None,
            collection_open: false,
            collection_draft: Default::default(),
            exposure_open: false,
            exposure_result: None,
            exposure_rx: None,
            history_preview: None,
            settings_tab: SettingsTab::Projects,
            selected: None,
            phase: 0,
            tab: 0,
            query: String::new(),
            look_query: String::new(),
            audition: None,
            look_thumbnails: HashMap::new(),
            look_jobs,
            look_results,
            pending_looks: std::collections::HashSet::new(),
            only_favorites: false,
            only_rejected: false,
            minimum_rating: 0,
            before: false,
            zoom: 1.0,
            pan: Vec2::ZERO,
            icons,
            looks: assets::looks(),
            request: 0,
            preview,
            preview_result,
            preview_at: Instant::now(),
            preview_ms: None,
            preview_pending: false,
            preview_failed: false,
            maximum_preview: true,
            effect_category: 0,
            color_panel: Default::default(),
            place_effect: None,
            mask_index: 0,
            sub_mask: None,
            mask_overlay: true,
            mask_erase: false,
            brush_size: 0.04,
            mask_handle: 0,
            mask_overlay_worker,
            mask_overlay_result,
            mask_overlay_request: 0,
            mask_overlay_key: None,
            mask_overlay_texture: None,
            mask_drag_old: None,
            mask_drag_shape: None,
            texture: None,
            preview_has_frame: false,
            preview_crop_source: false,
            crop_editor: None,
            last_preview: None,
            refine_at: None,
            save_at: None,
            notice: String::new(),
            feedback: None,
            thumbs: HashMap::new(),
            thumb_order: VecDeque::new(),
            thumb_jobs,
            thumb_result,
            export_edge,
            preset_name: String::new(),
            batch_targets: BTreeSet::new(),
            batch_open: false,
            batch_sections: [true, true, true, false, false],
            compare_with: None,
            compare_original: false,
            compare_query: String::new(),
            compare_worker,
            compare_result,
            compare_failed: false,
            compare_texture: None,
            compare_request: 0,
            shortcut_search: String::new(),
            shortcut_capture: None,
            snapshot_name: String::new(),
            custom_look_name: String::new(),
            show_export: false,
            format,
            quality,
            export: None,
            export_from_queue: false,
            export_done: 0,
            export_failed: 0,
            export_total: 0,
            undo: vec![],
            redo: vec![],
            edit_anchor: None,
            phase_selection: BTreeSet::new(),
            clipboard: None,
            focus_view: false,
            rename_phase: false,
            gallery_focus: false,
        };
        let old = std::env::var_os("LUMA_DATA_DIR")
            .map(PathBuf::from)
            .or_else(|| dirs::data_dir().map(|p| p.join("Lith").join("library")));
        if let Some(old) = old.filter(|p| p.join("catalog.json").is_file()) {
            app.open_catalog(&old);
        }
        if app.selected.is_none() && !app.photos.is_empty() {
            app.select(0);
        }
        app
    }

    fn open_catalog(&mut self, path: &Path) {
        self.reference = None;
        self.survey = false;
        self.batch_targets.clear();
        self.compare_with = None;
        self.compare_original = false;
        self.remember();
        match library::catalog(path, &assets::looks()) {
            Ok(catalog) => {
                self.selected = None;
                self.request += 1;
                self.preview.invalidate(self.request);
                self.texture = None;
                self.photos = self.store.imported.clone();
                self.photos
                    .extend(catalog.photos.into_iter().map(|mut photo| {
                        if let Some(alias) = self.store.project_aliases.get(&photo.project) {
                            photo.project = alias.clone();
                        }
                        photo
                    }));
                self.projects = catalog
                    .projects
                    .into_iter()
                    .map(|name| {
                        self.store
                            .project_aliases
                            .get(&name)
                            .cloned()
                            .unwrap_or(name)
                    })
                    .collect();
                self.looks = catalog.looks;
                self.catalog_path = Some(if path.is_file() {
                    path.parent().unwrap().into()
                } else {
                    path.into()
                });
                self.project = "All projects".into();
                self.notice = format!(
                    "Opened {} photos from Lith · {} unsupported files skipped",
                    self.photos.len(),
                    catalog.limitations
                );
                if !self.photos.is_empty() {
                    self.select(0);
                }
            }
            Err(e) => self.notice = e.to_string(),
        }
    }

    fn select(&mut self, index: usize) {
        self.crop_editor = None;
        self.mask_drag_old = None;
        self.mask_drag_shape = None;
        self.settle_history();
        self.reveal_filmstrip = true;
        self.history_preview = None;
        self.request += 1;
        self.preview.invalidate(self.request);
        if self.compare_with == Some(index) {
            self.compare_with = None;
        }
        self.phase_selection.clear();
        self.place_effect = None;
        self.look_thumbnails.clear();
        self.pending_looks.clear();
        self.remember();
        self.selected = Some(index);
        self.compare_original = false;
        let photo = &mut self.photos[index];
        if let Some(recipe) = self.store.edits.get(&photo.key) {
            photo.recipe = recipe.clone();
        }
        if let Some(favorite) = self.store.favorites.get(&photo.key) {
            photo.favorite = *favorite;
        }
        if photo.recipe.phases.is_empty() {
            photo.recipe.phases.push(Phase::default());
        }
        self.phase = 0;
        self.undo.clear();
        self.redo.clear();
        self.edit_anchor = None;
        self.audition = None;
        self.before = false;
        self.zoom = 1.0;
        self.pan = Vec2::ZERO;
        self.texture = None;
        self.preview_has_frame = false;
        self.preview_crop_source = false;
        self.preview_pending = false;
        self.preview_failed = false;
        self.last_preview = None;
    }

    fn remember(&mut self) {
        if let Some(photo) = self.selected.and_then(|i| self.photos.get(i)) {
            self.store
                .edits
                .insert(photo.key.clone(), photo.recipe.clone());
            self.store
                .favorites
                .insert(photo.key.clone(), photo.favorite);
        }
    }

    fn save(&mut self) {
        self.settle_history();
        self.remember();
        if let Err(e) = library::save(&self.state_path, &self.store) {
            self.notice = format!("Could not save edits: {e}");
        }
        self.save_at = None;
    }

    fn import(&mut self, paths: Vec<PathBuf>) {
        let project = if self.project == "All projects" {
            "My photographs".into()
        } else {
            self.project.clone()
        };
        let start = self.photos.len();
        for path in paths.into_iter().filter(|p| library::supported(p)) {
            let path = path.canonicalize().unwrap_or(path);
            let key = format!("{project}:{}", path.display());
            if self
                .photos
                .iter()
                .any(|p| p.key == key || (p.path == path && p.project == project))
            {
                continue;
            }
            let photo = Photo {
                name: path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into(),
                path,
                thumbnail: None,
                key,
                project: project.clone(),
                recipe: Recipe::default(),
                favorite: false,
                rating: 0,
            };
            self.store.imported.push(photo.clone());
            self.photos.push(photo);
        }
        if self.photos.len() > start {
            self.select(start);
            self.save();
        }
        self.notice = format!("Added {} photos", self.photos.len() - start);
    }

    fn visible(&self) -> Vec<usize> {
        let query = self.query.trim().to_lowercase();
        self.photos
            .iter()
            .enumerate()
            .filter(|(_, p)| {
                (self.project == "All projects" || p.project == self.project)
                    && self.store.ratings.get(&p.key).copied().unwrap_or(p.rating)
                        >= self.minimum_rating
                    && (!self.only_favorites
                        || self
                            .store
                            .favorites
                            .get(&p.key)
                            .copied()
                            .unwrap_or(p.favorite))
                    && (!self.only_rejected || self.store.rejected.contains(&p.key))
                    && (query.is_empty() || p.name.to_lowercase().contains(&query))
                    && self
                        .collection
                        .and_then(|i| self.store.collections.get(i))
                        .is_none_or(|rule| {
                            let recipe = self.store.edits.get(&p.key).unwrap_or(&p.recipe);
                            self.store.ratings.get(&p.key).copied().unwrap_or(p.rating)
                                >= rule.minimum_rating
                                && (!rule.edited || recipe != &Recipe::default())
                                && (!rule.pending_export || !self.store.exported.contains(&p.key))
                        })
            })
            .map(|(index, _)| index)
            .collect()
    }

    fn drain(&mut self, ctx: &egui::Context) {
        while let Ok((id, _, result)) = self.mask_overlay_result.try_recv() {
            if id == self.mask_overlay_request
                && let Ok(image) = result
            {
                self.mask_overlay_texture = Some(texture(ctx, "Mask coverage", image));
            }
        }
        if let Some(result) = self
            .exposure_rx
            .as_ref()
            .and_then(|rx| match rx.try_recv() {
                Ok(result) => Some(result),
                Err(mpsc::TryRecvError::Disconnected) => {
                    Some(Err("Exposure matching stopped".into()))
                }
                Err(mpsc::TryRecvError::Empty) => None,
            })
        {
            self.exposure_rx = None;
            match result {
                Ok(matches) if self.exposure_open => self.exposure_result = Some(matches),
                Ok(_) => {}
                Err(error) => self.notice = error,
            }
        }
        while let Ok((id, _, result)) = self.compare_result.try_recv() {
            if id == self.compare_request {
                match result {
                    Ok(image) => self.compare_texture = Some(texture(ctx, "Compare", image)),
                    Err(_) => self.compare_failed = true,
                }
            }
        }
        while let Ok((path, name, image)) = self.look_results.try_recv() {
            if self.selected.is_some_and(|i| self.photos[i].path == path) {
                self.pending_looks.remove(&name);
                self.look_thumbnails
                    .insert(name, texture(ctx, "Look thumbnail", image));
            }
        }
        while let Ok((id, done, result)) = self.preview_result.try_recv() {
            if id != self.request {
                continue;
            }
            self.preview_pending = !done;
            match result {
                Ok(image) => {
                    let size = [image.width() as usize, image.height() as usize];
                    let pixels = ColorImage::from_rgba_unmultiplied(size, image.as_raw());
                    if let Some(texture) = &mut self.texture {
                        texture.set(pixels, egui::TextureOptions::LINEAR);
                    } else {
                        self.texture = Some(ctx.load_texture(
                            "Photo preview",
                            pixels,
                            egui::TextureOptions::LINEAR,
                        ));
                    }
                    self.preview_ms = Some(self.preview_at.elapsed().as_millis());
                    if let Some((_, recipe, _, before, crop_source)) = &self.last_preview {
                        self.preview_has_frame = !before && recipe.has_frame();
                        self.preview_crop_source = *crop_source;
                    }
                }
                Err(error) => {
                    self.preview_failed = true;
                    self.notice = error;
                }
            }
        }
        while let Ok((path, result)) = self.thumb_result.try_recv() {
            if let Some(image) = result {
                self.thumbs
                    .insert(path.clone(), Some(texture(ctx, "Gallery thumbnail", image)));
            }
            self.thumb_order.push_back(path);
            if self.thumb_order.len() > 160 {
                self.thumbs.remove(&self.thumb_order.pop_front().unwrap());
            }
        }
        let mut finished = None;
        let mut queue_changed = false;
        if let Some((_, events)) = &self.export {
            for event in events.try_iter() {
                match event {
                    ExportEvent::Written(key) => {
                        self.store.exported.insert(key.clone());
                        queue_changed = true;
                        self.export_done += 1;
                        if self.export_from_queue {
                            self.store.queue.retain(|p| p.key != key);
                            self.store.queue_failures.remove(&key);
                        }
                    }
                    ExportEvent::Failed(key, error) => {
                        self.export_failed += 1;
                        if self.export_from_queue {
                            self.store.queue_failures.insert(key, error.clone());
                            queue_changed = true;
                        }
                        self.notice = error;
                    }
                    ExportEvent::Finished(timing) => finished = Some(timing),
                }
            }
        }
        if queue_changed {
            self.save();
        }
        if let Some(timing) = finished {
            self.export = None;
            self.notice = format!(
                "Exported {} of {} · {} failed · Decode {:.1?} · Render {:.1?} · Encode {:.1?} · Write {:.1?}",
                self.export_done,
                self.export_total,
                self.export_failed,
                timing.decode,
                timing.render,
                timing.encode,
                timing.write
            );
        }
    }

    fn schedule(
        &mut self,
        ctx: &egui::Context,
        view_edge: f32,
        mask_canvas_visible: bool,
        crop_source: bool,
    ) {
        if self.mask_drag_old.is_some() {
            return;
        }
        let Some(index) = self.selected else {
            return;
        };
        let photo = &self.photos[index];
        let mut recipe = self
            .history_preview
            .clone()
            .unwrap_or_else(|| photo.recipe.clone());
        if self.history_preview.is_none()
            && let Some(look) = &self.audition
        {
            recipe.phases[self.phase].looks.push(look.clone());
        }
        if mask_canvas_visible
            && self.tab == 6
            && !self.before
            && self.history_preview.is_none()
            && !recipe.phases[self.phase].masks.is_empty()
        {
            recipe.rotation = 0;
            recipe.flip = false;
            recipe.ratio = 0.;
            recipe.crop = None;
            recipe.border = 0.;
        }
        if crop_source {
            recipe.ratio = 0.;
            recipe.crop = None;
            recipe.border = 0.;
        }
        let now = Instant::now();
        let interactive = self.refine_at.is_some_and(|end| now < end);
        if let Some(end) = self.refine_at.filter(|end| *end > now) {
            ctx.request_repaint_after(end - now);
        }
        if interactive
            && let Some((path, rendered, _, _, _)) = &self.last_preview
            && *path == photo.path
            && rendered.raw != recipe.raw
        {
            return;
        }
        let limit = ctx.input(|i| i.max_texture_side).clamp(800, 8192) as f32;
        let fit = (view_edge * ctx.pixels_per_point() * 1.15).clamp(800.0, limit.min(2560.0));
        let detail = (fit * self.zoom.max(1.0)).min(if self.maximum_preview {
            limit
        } else {
            limit.min(4096.0)
        });
        let edge = if interactive {
            720
        } else {
            ((detail as u32).div_ceil(128) * 128).min(limit as u32)
        };
        let before = self.before
            && !self.compare_original
            && self.compare_with.is_none()
            && self.reference.is_none();
        let signature = (photo.path.clone(), recipe, edge, before, crop_source);
        if self.last_preview.as_ref() == Some(&signature) {
            return;
        }
        self.request += 1;
        self.preview_at = now;
        self.preview_pending = true;
        self.preview_failed = false;
        self.preview.submit(PreviewJob {
            id: self.request,
            path: signature.0.clone(),
            recipe: signature.1.clone(),
            edge,
            before,
            quick_first: self.last_preview.is_none(),
            overlay: None,
        });
        self.last_preview = Some(signature);
    }

    fn edit(&mut self, old: Recipe, ctx: &egui::Context) {
        self.history_preview = None;
        if self.edit_anchor.is_none() {
            self.edit_anchor = Some(old);
            self.redo.clear();
        }
        let now = Instant::now();
        self.refine_at = Some(now + Duration::from_millis(140));
        let save_at = now + Duration::from_millis(420);
        self.save_at = Some(save_at);
        ctx.request_repaint_after(Duration::from_millis(420));
    }

    fn settle_history(&mut self) {
        if let Some(old) = self.edit_anchor.take() {
            if let Some(photo) = self.selected.and_then(|i| self.photos.get(i)) {
                self.store.record_edit(&photo.key, &old, &photo.recipe);
            }
            if self.undo.len() == 32 {
                self.undo.remove(0);
            }
            self.undo.push(old);
        }
    }

    fn history(&mut self, redo: bool) {
        self.settle_history();
        let Some(photo) = self.selected.and_then(|i| self.photos.get_mut(i)) else {
            return;
        };
        let (from, to) = if redo {
            (&mut self.redo, &mut self.undo)
        } else {
            (&mut self.undo, &mut self.redo)
        };
        if let Some(recipe) = from.pop() {
            let old = std::mem::replace(&mut photo.recipe, recipe);
            self.store.record_edit(&photo.key, &old, &photo.recipe);
            to.push(old);
            self.history_preview = None;
            self.phase = self.phase.min(photo.recipe.phases.len() - 1);
            self.audition = None;
            self.phase_selection.clear();
            self.save();
            self.feedback(if redo { "Redid edit" } else { "Undid edit" });
        }
    }

    fn copy_settings(&mut self, index: usize, whole_photo: bool, ctx: &egui::Context) {
        let recipe = &self.photos[index].recipe;
        let (clip, message) = if whole_photo || self.phase_selection.is_empty() {
            (
                EditClipboard::Photo(recipe.clone()),
                "Copied all photo edits".into(),
            )
        } else {
            let phases: Vec<_> = self
                .phase_selection
                .iter()
                .filter_map(|&i| recipe.phases.get(i).cloned())
                .collect();
            let message = if let [phase] = phases.as_slice() {
                format!("Copied {}", phase.name)
            } else {
                format!("Copied {} phases", phases.len())
            };
            (EditClipboard::Phases(phases), message)
        };
        self.clipboard = Some(clip);
        self.feedback(message);
        ctx.copy_text(EDIT_CLIPBOARD_TAG.into());
    }

    fn paste_settings(&mut self, ctx: &egui::Context) {
        let Some(clip) = self.clipboard.clone() else {
            return;
        };
        let Some(index) = self.selected else {
            return;
        };
        self.settle_history();
        let recipe = &mut self.photos[index].recipe;
        let old = recipe.clone();
        self.phase_selection.clear();
        let message = match clip {
            EditClipboard::Photo(source) => {
                *recipe = source;
                self.phase = 0;
                "Pasted all photo edits".into()
            }
            EditClipboard::Phases(phases) if !phases.is_empty() => {
                self.phase = recipe.phases.len();
                let message = if let [phase] = phases.as_slice() {
                    format!("Pasted {}", phase.name)
                } else {
                    format!("Pasted {} phases", phases.len())
                };
                recipe.phases.extend(phases);
                self.phase_selection.extend(self.phase..recipe.phases.len());
                message
            }
            EditClipboard::Phases(_) => return,
        };
        self.finish_edit_action(old, ctx);
        self.feedback(message);
    }

    fn finish_edit_action(&mut self, old: Recipe, ctx: &egui::Context) {
        self.audition = None;
        self.place_effect = None;
        self.before = false;
        self.sub_mask = None;
        self.mask_index = 0;
        self.edit(old, ctx);
        self.settle_history();
        self.save();
    }

    fn reset_all(&mut self, ctx: &egui::Context) {
        let Some(index) = self.selected else {
            return;
        };
        self.settle_history();
        self.crop_editor = None;
        let old = std::mem::take(&mut self.photos[index].recipe);
        self.phase = 0;
        self.phase_selection.clear();
        self.finish_edit_action(old, ctx);
        self.feedback("Reset all edits · Ctrl+Z to undo");
    }

    fn virtual_copy(&mut self, index: usize) {
        let mut photo = self.photos[index].clone();
        photo.rating = self
            .store
            .ratings
            .get(&photo.key)
            .copied()
            .unwrap_or(photo.rating);
        let (stem, ext) = photo.name.rsplit_once('.').unwrap_or((&photo.name, ""));
        let stem = stem.split_once(" · Copy ").map_or(stem, |(base, _)| base);
        let mut number = 1;
        loop {
            let name = if ext.is_empty() {
                format!("{stem} · Copy {number}")
            } else {
                format!("{stem} · Copy {number}.{ext}")
            };
            if !self.photos.iter().any(|entry| {
                entry.path == photo.path && entry.project == photo.project && entry.name == name
            }) {
                photo.name = name;
                break;
            }
            number += 1;
        }
        let id = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        photo.key = format!("virtual:{id}:{}", self.store.imported.len());
        self.store.imported.push(photo.clone());
        self.photos.insert(index + 1, photo);
        self.reference = None;
        self.batch_targets.clear();
        self.compare_with = None;
        if let Some(selected) = self.selected.as_mut()
            && *selected > index
        {
            *selected += 1;
        }
        self.only_favorites = false;
        self.only_rejected = false;
        self.minimum_rating = 0;
        self.query.clear();
        self.select(index + 1);
        self.feedback("Created virtual copy");
        self.save();
    }

    fn panel_title(&self, ui: &mut egui::Ui, icon: &str, title: &str) {
        ui.horizontal(|ui| {
            if let Some(icon) = self.icons.get(icon) {
                ui.image((icon.id(), Vec2::splat(19.0)));
            }
            ui.heading(RichText::new(title).strong());
        });
    }

    fn gallery(&mut self, ui: &mut egui::Ui) {
        let visible = self.visible();
        ui.horizontal(|ui| {
            self.panel_title(ui, "gallery", "Gallery");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(visible.len().to_string())
                        .small()
                        .color(crate::theme::secondary(ui.visuals())),
                );
            });
        });
        ui.add_space(3.0);
        let search = ui.add_sized(
            [ui.available_width(), 32.0],
            egui::TextEdit::singleline(&mut self.query).hint_text("Find a photo"),
        );
        if std::mem::take(&mut self.gallery_focus) {
            search.request_focus();
        }
        egui::ComboBox::from_id_salt("smart collections")
            .selected_text(
                self.collection
                    .and_then(|i| self.store.collections.get(i))
                    .map_or("All collections", |c| &c.name),
            )
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut self.collection, None, "All collections");
                for (i, rule) in self.store.collections.iter().enumerate() {
                    ui.selectable_value(&mut self.collection, Some(i), &rule.name);
                }
                if ui.button("Create collection…").clicked() {
                    self.collection_open = true;
                    ui.close_menu();
                }
            });
        ui.horizontal_wrapped(|ui| {
            if ui
                .selectable_label(!self.only_favorites && !self.only_rejected, "All")
                .clicked()
            {
                self.only_favorites = false;
                self.only_rejected = false;
            }
            if ui
                .selectable_label(self.only_favorites, "Favorites")
                .clicked()
            {
                self.only_favorites = true;
                self.only_rejected = false;
            }
            if ui
                .selectable_label(self.only_rejected, "Rejected")
                .clicked()
            {
                self.only_rejected = true;
                self.only_favorites = false;
            }
            egui::ComboBox::from_id_salt("minimum rating")
                .selected_text(if self.minimum_rating == 0 {
                    "Rating".into()
                } else {
                    format!("{}★+", self.minimum_rating)
                })
                .width(47.0)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.minimum_rating, 0, "Any rating");
                    for n in 1..=5 {
                        ui.selectable_value(&mut self.minimum_rating, n, format!("{n}★ or higher"));
                    }
                });
        });
        ui.horizontal_wrapped(|ui| {
            ui.menu_button("Batch", |ui| {
                if ui
                    .add_enabled(self.selected.is_some(), egui::Button::new("Sync edits…"))
                    .clicked()
                {
                    self.batch_open = true;
                    ui.close_menu();
                }
                if ui
                    .add_enabled(
                        self.selected.is_some(),
                        egui::Button::new("Match exposure…"),
                    )
                    .clicked()
                {
                    self.exposure_open = true;
                    ui.close_menu();
                }
            });
            if ui.button("Survey").clicked() {
                self.start_survey();
            }
            if !self.batch_targets.is_empty() {
                ui.weak(format!("{} targets", self.batch_targets.len()));
            }
        });
        let width = (ui.available_width() / 2.0 - 5.0).max(55.0);
        let mut picked = None;
        let mut duplicate = None;
        let mut copy = None;
        let mut paste = None;
        let mut compare = None;
        let mut pin = None;
        let mut target = None;
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show_rows(ui, 100.0, visible.len().div_ceil(2), |ui, range| {
                for row in range {
                    ui.horizontal(|ui| {
                        for &index in visible.iter().skip(row * 2).take(2) {
                            let photo = &self.photos[index];
                            let (rect, response) = ui
                                .allocate_exact_size(Vec2::new(width, 100.0), egui::Sense::click());
                            let selected = self.selected == Some(index);
                            let fill = if selected || response.hovered() {
                                ui.visuals().selection.bg_fill
                            } else {
                                ui.visuals().faint_bg_color
                            };
                            ui.painter().rect_filled(rect, 10.0, fill);
                            if selected {
                                ui.painter().rect_stroke(
                                    rect,
                                    10.0,
                                    ui.visuals().selection.stroke,
                                    egui::StrokeKind::Inside,
                                );
                            }
                            let thumb_path = photo.thumbnail.as_ref().unwrap_or(&photo.path);
                            if let Some(Some(tex)) = self.thumbs.get(thumb_path) {
                                let area = egui::Rect::from_min_max(
                                    rect.min + Vec2::splat(4.0),
                                    egui::pos2(rect.right() - 4.0, rect.bottom() - 21.0),
                                );
                                let size = tex.size_vec2();
                                let scale = (area.width() / size.x).min(area.height() / size.y);
                                ui.painter().image(
                                    tex.id(),
                                    egui::Rect::from_center_size(area.center(), size * scale),
                                    unit_rect(),
                                    Color32::WHITE,
                                );
                            } else if !self.thumbs.contains_key(thumb_path)
                                && self.thumb_jobs.try_send(thumb_path.clone()).is_ok()
                            {
                                self.thumbs.insert(thumb_path.clone(), None);
                            }
                            let painter = ui.painter().with_clip_rect(rect.shrink(3.0));
                            painter.text(
                                egui::pos2(rect.center().x, rect.bottom() - 10.0),
                                Align2::CENTER_CENTER,
                                &photo.name,
                                egui::FontId::proportional(11.0),
                                ui.visuals().text_color(),
                            );
                            response.context_menu(|ui| {
                                if ui.button("Pin as editing reference").clicked() {
                                    pin = Some(index);
                                    ui.close_menu();
                                }
                                if ui.button("Compare with current photo").clicked() {
                                    compare = Some(index);
                                    ui.close_menu();
                                }
                                if ui
                                    .button(if self.batch_targets.contains(&index) {
                                        "Remove batch target"
                                    } else {
                                        "Add batch target"
                                    })
                                    .clicked()
                                {
                                    target = Some(index);
                                    ui.close_menu();
                                }
                                if ui.button("Create virtual copy").clicked() {
                                    duplicate = Some(index);
                                    ui.close_menu();
                                }
                                if ui.button("Copy all edits  Ctrl+C").clicked() {
                                    copy = Some(index);
                                    ui.close_menu();
                                }
                                if ui
                                    .add_enabled(
                                        self.clipboard.is_some(),
                                        egui::Button::new("Paste edits  Ctrl+V"),
                                    )
                                    .clicked()
                                {
                                    paste = Some(index);
                                    ui.close_menu();
                                }
                            });
                            let response = response.on_hover_text(&photo.name);
                            if response.clicked() {
                                response.surrender_focus();
                                picked = Some(index);
                            }
                        }
                    });
                }
            });
        if let Some(index) = picked {
            if ui.input(|i| i.modifiers.command) {
                target = Some(index);
            } else {
                self.select(index);
            }
        }
        if let Some(i) = target {
            if !self.batch_targets.insert(i) {
                self.batch_targets.remove(&i);
            }
        }
        if let Some(i) = compare {
            self.compare_photo(i, ui.ctx());
        }
        if let Some(i) = pin {
            self.pin_reference(i, ui.ctx());
        }
        if let Some(index) = duplicate {
            self.virtual_copy(index);
        }
        if let Some(index) = copy {
            self.copy_settings(index, true, ui.ctx());
        }
        if let Some(index) = paste {
            if self.selected != Some(index) {
                self.select(index);
            }
            self.paste_settings(ui.ctx());
        }
    }

    fn batch_dialog(&mut self, ctx: &egui::Context) {
        let Some(source) = self.selected else {
            self.batch_open = false;
            return;
        };
        let mut apply = false;
        let mut open = self.batch_open;
        egui::Window::new("Batch sync").open(&mut open).show(ctx,|ui|{
            ui.label(format!("Reference: {}",self.photos[source].name));
            ui.horizontal(|ui|{
                if ui.button("Select visible").clicked(){self.batch_targets=self.visible().into_iter().filter(|&i|i!=source).collect();}
                if ui.button("Clear").clicked(){self.batch_targets.clear();}
            });
            let count=self.batch_targets.iter().filter(|&&i|i!=source).count();
            ui.label(format!("{count} destination photos"));
            for (enabled,label) in self.batch_sections.iter_mut().zip(["Color","Effects & detail","Looks","Light & curves","Masks"]) {ui.checkbox(enabled,label);}
            ui.weak("Copies checked settings into the matching phase, or adds a phase if the destination has fewer phases.");
            apply=ui.add_enabled(count>0&&self.batch_sections.iter().any(|&v|v),egui::Button::new("Sync checked settings")).clicked();
        });
        self.batch_open = open && !apply;
        if apply {
            let phase = self.photos[source].recipe.phases[self.phase].clone();
            let mut count = 0;
            for &i in self.batch_targets.iter().filter(|&&i| i != source) {
                let photo = &mut self.photos[i];
                let mut recipe = self
                    .store
                    .edits
                    .get(&photo.key)
                    .cloned()
                    .unwrap_or_else(|| photo.recipe.clone());
                let original = recipe.clone();
                let target = if self.phase < recipe.phases.len() {
                    self.phase
                } else {
                    recipe.phases.push(Phase {
                        name: phase.name.clone(),
                        ..Phase::default()
                    });
                    recipe.phases.len() - 1
                };
                sync_sections(&mut recipe.phases[target], &phase, self.batch_sections);
                self.store.record_edit(&photo.key, &original, &recipe);
                self.store.edits.insert(photo.key.clone(), recipe.clone());
                photo.recipe = recipe;
                count += 1;
            }
            self.save();
            self.feedback(format!("Synced {count} photos"));
        }
    }

    fn match_dialog(&mut self, ctx: &egui::Context) {
        let mut open = self.exposure_open;
        let mut apply = false;
        egui::Window::new("Match exposure")
            .open(&mut open)
            .show(ctx, |ui| {
                let Some(i) = self.selected else {
                    ui.label("Select a reference photo");
                    return;
                };
                ui.label(format!("Reference · {}", self.photos[i].name));
                if self.exposure_rx.is_some() {
                    ui.spinner();
                    ui.label("Measuring edited brightness…");
                } else if let Some(matches) = &mut self.exposure_result {
                    egui::ScrollArea::vertical()
                        .max_height(280.0)
                        .show(ui, |ui| {
                            for (photo, ev) in matches {
                                ui.horizontal(|ui| {
                                    ui.add(
                                        egui::DragValue::new(ev)
                                            .range(-2.0..=2.0)
                                            .speed(0.02)
                                            .suffix(" EV"),
                                    );
                                    ui.label(&photo.name);
                                });
                            }
                        });
                    apply = crate::theme::primary(ui, "Apply exposure changes").clicked();
                } else {
                    if ui.button("Select visible photos").clicked() {
                        self.batch_targets =
                            self.visible().into_iter().filter(|j| *j != i).collect();
                    }
                    let targets: Vec<_> = self
                        .batch_targets
                        .iter()
                        .filter(|&&j| j != i)
                        .map(|&j| self.photos[j].clone())
                        .collect();
                    ui.weak(format!(
                        "{} targets · Uses visible brightness after edits",
                        targets.len()
                    ));
                    if ui
                        .add_enabled(
                            !targets.is_empty(),
                            egui::Button::new("Calculate adjustments"),
                        )
                        .clicked()
                    {
                        let (send, receive) = mpsc::channel();
                        self.exposure_rx = Some(receive);
                        worker::match_exposure(
                            ctx.clone(),
                            self.sources.clone(),
                            self.photos[i].clone(),
                            targets,
                            send,
                        );
                    }
                }
            });
        if apply && let Some(matches) = self.exposure_result.take() {
            let mut count = 0;
            for (original, ev) in matches {
                if let Some(photo) = self.photos.iter_mut().find(|p| p.key == original.key)
                    && photo.recipe == original.recipe
                    && ev.abs() >= 0.01
                {
                    photo.recipe.phases.push(Phase {
                        name: "Matched exposure".into(),
                        grade: crate::engine::Grade {
                            exposure: ev,
                            ..Default::default()
                        },
                        ..Default::default()
                    });
                    self.store
                        .record_edit(&photo.key, &original.recipe, &photo.recipe);
                    self.store
                        .edits
                        .insert(photo.key.clone(), photo.recipe.clone());
                    count += 1;
                }
            }
            self.save();
            self.feedback(format!("Matched exposure on {count} photos"));
            open = false;
        }
        self.exposure_open = open;
        if !open {
            self.exposure_result = None;
        }
    }

    fn collections_dialog(&mut self, ctx: &egui::Context) {
        let mut open = self.collection_open;
        let mut save = false;
        egui::Window::new("Smart collections")
            .open(&mut open)
            .show(ctx, |ui| {
                ui.text_edit_singleline(&mut self.collection_draft.name);
                ui.add(
                    egui::Slider::new(&mut self.collection_draft.minimum_rating, 0..=5)
                        .text("Minimum stars"),
                );
                ui.checkbox(&mut self.collection_draft.edited, "Edited photos");
                ui.checkbox(
                    &mut self.collection_draft.pending_export,
                    "Never exported in Studio",
                );
                save = ui
                    .add_enabled(
                        !self.collection_draft.name.trim().is_empty(),
                        egui::Button::new("Save collection"),
                    )
                    .clicked();
            });
        if save {
            let draft = std::mem::take(&mut self.collection_draft);
            if let Some(i) = self
                .store
                .collections
                .iter()
                .position(|c| c.name == draft.name)
            {
                self.store.collections[i] = draft;
                self.collection = Some(i);
            } else {
                self.collection = Some(self.store.collections.len());
                self.store.collections.push(draft);
            }
            self.gallery_open = true;
            self.save();
            open = false;
        }
        self.collection_open = open;
    }

    fn history_menu(&mut self, ui: &mut egui::Ui, index: usize, key: &str) {
        ui.menu_button("History", |ui| {
            let mut preview = None;
            if let Some(entries) = self.store.history.get(key) {
                for (i, (_, recipe)) in entries.iter().enumerate().rev() {
                    let label = if i + 1 == entries.len() {
                        format!("Edit {} · latest", i + 1)
                    } else {
                        format!("Edit {}", i + 1)
                    };
                    if ui.button(label).clicked() {
                        preview = Some(recipe.clone());
                        ui.close_menu();
                    }
                }
            } else {
                ui.weak("New edits appear here");
            }
            self.snapshot_menu(ui, index, key);
            if let Some(recipe) = preview {
                self.audition = None;
                self.before = false;
                self.history_preview = Some(recipe);
            }
        });
    }

    fn filmstrip(&mut self, ui: &mut egui::Ui) {
        let photos = self.visible();
        let mut picked = None;
        let mut pinned = None;
        let mut copied = None;
        let mut duplicated = None;
        let mut compared = None;
        let mut selected_target = None;
        let selected = self.selected;
        let id = ui.make_persistent_id(egui::Id::new("photo filmstrip"));
        let stride = 86.0;
        let mut strip = egui::ScrollArea::horizontal().id_salt("photo filmstrip");
        if std::mem::take(&mut self.reveal_filmstrip)
            && let Some(position) = photos.iter().position(|i| Some(*i) == selected)
        {
            let current = egui::scroll_area::State::load(ui.ctx(), id).map_or(0., |s| s.offset.x);
            let target = position as f32 * stride;
            let width = ui.available_width().max(stride);
            if target < current || target + stride > current + width {
                strip = strip.horizontal_scroll_offset((target - width / 2.).max(0.));
            }
        }
        ui.scope(|ui| {
            ui.style_mut().always_scroll_the_only_direction = true;
            strip.show_viewport(ui, |ui, viewport| {
                let count = photos.len();
                let first = (viewport.min.x / stride).floor().max(0.0) as usize;
                let end = ((viewport.max.x / stride).ceil() as usize + 1).min(count);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    ui.add_space(first.min(count) as f32 * stride);
                    for &i in photos.get(first..end).unwrap_or_default() {
                        let (rect, hit) =
                            ui.allocate_exact_size(Vec2::new(82.0, 54.0), egui::Sense::click());
                        let active = selected == Some(i) || self.batch_targets.contains(&i);
                        ui.painter().rect(
                            rect,
                            5.0,
                            ui.visuals().faint_bg_color,
                            if active {
                                ui.visuals().selection.stroke
                            } else {
                                ui.visuals().window_stroke
                            },
                            egui::StrokeKind::Inside,
                        );
                        self.paint_thumbnail(ui, i, rect.shrink(4.0));
                        let hit = hit.on_hover_text(&self.photos[i].name);
                        if hit.clicked() {
                            if ui.input(|i| i.modifiers.command) {
                                selected_target = Some(i);
                            } else {
                                picked = Some(i);
                            }
                        }
                        hit.context_menu(|ui| {
                            if ui.button("Pin as editing reference").clicked() {
                                pinned = Some(i);
                                ui.close_menu();
                            }
                            if ui.button("Compare with current photo").clicked() {
                                compared = Some(i);
                                ui.close_menu();
                            }
                            if ui.button("Create virtual copy").clicked() {
                                duplicated = Some(i);
                                ui.close_menu();
                            }
                            if ui.button("Copy all edits").clicked() {
                                copied = Some(i);
                                ui.close_menu();
                            }
                        });
                    }
                    ui.add_space(count.saturating_sub(end) as f32 * stride);
                });
            });
        });
        if let Some(i) = picked {
            self.select(i);
        }
        if let Some(i) = pinned {
            self.pin_reference(i, ui.ctx());
        }
        if let Some(i) = compared {
            self.compare_photo(i, ui.ctx());
        }
        if let Some(i) = copied {
            self.copy_settings(i, true, ui.ctx());
        }
        if let Some(i) = selected_target
            && !self.batch_targets.insert(i)
        {
            self.batch_targets.remove(&i);
        }
        if let Some(i) = duplicated {
            self.virtual_copy(i);
        }
    }

    fn paint_thumbnail(&mut self, ui: &egui::Ui, index: usize, rect: egui::Rect) {
        let photo = &self.photos[index];
        let path = photo.thumbnail.as_ref().unwrap_or(&photo.path);
        if let Some(Some(tex)) = self.thumbs.get(path) {
            let size = tex.size_vec2();
            let scale = (rect.width() / size.x).min(rect.height() / size.y);
            ui.painter().image(
                tex.id(),
                egui::Rect::from_center_size(rect.center(), size * scale),
                unit_rect(),
                Color32::WHITE,
            );
        } else if !self.thumbs.contains_key(path) && self.thumb_jobs.try_send(path.clone()).is_ok()
        {
            self.thumbs.insert(path.clone(), None);
        }
    }

    fn pin_reference(&mut self, index: usize, ctx: &egui::Context) {
        self.reference = Some(index);
        self.compare_with = None;
        self.compare_original = false;
        self.survey = false;
        self.history_preview = None;
        self.remember();
        self.refresh_comparison(index, false, ctx);
    }

    fn survey_view(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.heading("Survey");
            ui.weak("Ctrl-click to add photos");
            if ui.button("Done").clicked() {
                self.survey = false;
            }
        });
        let candidates: Vec<_> = self.batch_targets.iter().copied().collect();
        let mut remove = None;
        let mut edit = None;
        let mut inspect = None;
        let columns = ((ui.available_width() / 220.0) as usize).max(1);
        egui::ScrollArea::vertical().show(ui, |ui| {
            for row in candidates.chunks(columns) {
                ui.columns(columns, |panes| {
                    for (pane, &i) in panes.iter_mut().zip(row) {
                        let (rect, hit) = pane.allocate_exact_size(
                            Vec2::new(pane.available_width(), 150.0),
                            egui::Sense::click(),
                        );
                        self.paint_thumbnail(pane, i, rect);
                        if hit.double_clicked() {
                            edit = Some(i);
                        }
                        hit.context_menu(|ui| {
                            if ui.button("Compare at full detail").clicked() {
                                inspect = Some(i);
                                ui.close_menu();
                            }
                        });
                        pane.horizontal_wrapped(|ui| {
                            let photo = &self.photos[i];
                            let key = photo.key.clone();
                            ui.add(egui::Label::new(&photo.name).truncate());
                            let mut rating = self
                                .store
                                .ratings
                                .get(&key)
                                .copied()
                                .unwrap_or(photo.rating);
                            if ui
                                .add(egui::DragValue::new(&mut rating).range(0..=5).suffix(" ★"))
                                .changed()
                            {
                                self.store.ratings.insert(key.clone(), rating);
                                self.save();
                            }
                            if ui
                                .selectable_label(self.store.rejected.contains(&key), "Reject")
                                .clicked()
                            {
                                if !self.store.rejected.remove(&key) {
                                    self.store.rejected.insert(key);
                                }
                                self.save();
                            }
                            if ui
                                .small_button("×")
                                .on_hover_text("Remove from survey")
                                .clicked()
                            {
                                remove = Some(i);
                            }
                        });
                    }
                });
            }
        });
        if let Some(i) = remove {
            self.batch_targets.remove(&i);
        }
        if let Some(i) = edit {
            self.survey = false;
            self.select(i);
        }
        if let Some(i) = inspect {
            if self.selected == Some(i) {
                self.survey = false;
                self.compare_original = true;
                self.refresh_comparison(i, true, ui.ctx());
            } else {
                self.compare_photo(i, ui.ctx());
            }
        }
    }

    fn start_survey(&mut self) {
        if self.batch_targets.is_empty() {
            self.batch_targets = self.visible().into_iter().take(12).collect();
        }
        self.survey = true;
        self.reference = None;
        self.compare_original = false;
        self.compare_with = None;
    }

    fn compare_photo(&mut self, index: usize, ctx: &egui::Context) {
        if self.selected == Some(index) {
            return;
        }
        self.reference = None;
        self.survey = false;
        self.compare_original = false;
        self.compare_with = Some(index);
        self.refresh_comparison(index, false, ctx);
    }

    fn refresh_comparison(&mut self, index: usize, original: bool, ctx: &egui::Context) {
        self.compare_texture = None;
        self.compare_failed = false;
        self.compare_request += 1;
        let p = &self.photos[index];
        self.compare_worker.submit(PreviewJob {
            id: self.compare_request,
            path: p.path.clone(),
            recipe: self
                .store
                .edits
                .get(&p.key)
                .cloned()
                .unwrap_or_else(|| p.recipe.clone()),
            edge: ctx.input(|i| i.max_texture_side).clamp(2048, 8192) as u32,
            before: original,
            quick_first: true,
            overlay: None,
        });
    }

    fn compare_canvas(&mut self, ui: &mut egui::Ui) {
        let Some(a) = self.selected else {
            return;
        };
        let original = self.compare_original;
        let pinned = self.reference.is_some();
        let b = self.reference.or(self.compare_with).unwrap_or(a);
        ui.horizontal_wrapped(|ui| {
            ui.heading(if pinned {
                "Reference editing"
            } else {
                "Review"
            });
            if pinned {
                if ui.button("Unpin").clicked() {
                    self.reference = None;
                }
                return;
            }
            if ui.selectable_label(original, "Before / after").clicked() && !original {
                self.compare_with = None;
                self.compare_original = true;
                self.refresh_comparison(a, true, ui.ctx());
                ui.ctx().request_repaint();
            }
            egui::ComboBox::from_id_salt("compare reference")
                .width(125.0)
                .selected_text("Compare photo…")
                .show_ui(ui, |ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.compare_query)
                            .hint_text("Find a reference photo")
                            .desired_width(205.0),
                    );
                    let query = self.compare_query.trim().to_lowercase();
                    let choices: Vec<_> = self
                        .visible()
                        .into_iter()
                        .filter(|&i| {
                            i != a
                                && (query.is_empty()
                                    || self.photos[i].name.to_lowercase().contains(&query))
                        })
                        .collect();
                    if choices.is_empty() {
                        ui.weak("No matching photos");
                    }
                    let mut picked = None;
                    egui::ScrollArea::vertical().max_height(265.0).show_rows(
                        ui,
                        30.0,
                        choices.len(),
                        |ui, rows| {
                            for row in rows {
                                let i = choices[row];
                                if ui
                                    .add_sized(
                                        [205.0, 30.0],
                                        egui::Button::new(&self.photos[i].name)
                                            .selected(!original && i == b)
                                            .truncate(),
                                    )
                                    .clicked()
                                {
                                    picked = Some(i);
                                }
                            }
                        },
                    );
                    if let Some(i) = picked {
                        self.compare_photo(i, ui.ctx());
                        ui.close_menu();
                    }
                });
            if !original && ui.button("Swap sides").clicked() {
                self.select(b);
                self.compare_photo(a, ui.ctx());
            }
            if ui.button("Fit").clicked() {
                self.zoom = 1.0;
                self.pan = Vec2::ZERO;
            }
            if ui.button("Done").clicked() {
                self.compare_with = None;
                self.compare_original = false;
                ui.ctx().request_repaint();
            }
        });
        if pinned {
            self.look_preview_controls(ui, a);
        }
        let h = ui.available_height().max(30.0);
        let background = ui.visuals().extreme_bg_color;
        let ctx = ui.ctx().clone();
        ui.columns(2, |columns| {
            let mut panes = Vec::with_capacity(2);
            let ordered = if pinned { [b, a] } else { [a, b] };
            for (side, (ui, index)) in columns.iter_mut().zip(ordered).enumerate() {
                ui.horizontal(|ui| {
                    if original {
                        ui.strong(if side == 0 { "Edited" } else { "Original" });
                        return;
                    }
                    let p = &self.photos[index];
                    let key = p.key.clone();
                    let rating = self.store.ratings.get(&key).copied().unwrap_or(p.rating);
                    let title = if pinned {
                        format!(
                            "{} · {}",
                            if side == 0 { "Pinned" } else { "Editing" },
                            p.name
                        )
                    } else {
                        p.name.clone()
                    };
                    ui.add(egui::Label::new(RichText::new(title).strong()).truncate());
                    ui.menu_button(
                        if rating == 0 {
                            "Rate".into()
                        } else {
                            format!("{rating} ★")
                        },
                        |ui| {
                            for n in 0..=5 {
                                let label = if n == 0 {
                                    "Unrated".into()
                                } else {
                                    format!("{n} stars")
                                };
                                if ui.selectable_label(rating == n, label).clicked() {
                                    self.store.ratings.insert(key.clone(), n);
                                    self.save();
                                    ui.close_menu();
                                }
                            }
                        },
                    );
                    let rejected = self.store.rejected.contains(&key);
                    if ui.selectable_label(rejected, "Reject").clicked() {
                        if rejected {
                            self.store.rejected.remove(&key);
                        } else {
                            self.store.rejected.insert(key);
                        }
                        self.save();
                    }
                });
                let (rect, response) = ui.allocate_exact_size(
                    Vec2::new(ui.available_width(), (h - 34.0).max(25.0)),
                    egui::Sense::click_and_drag(),
                );
                if response.double_clicked() && !(pinned && side == 1 && self.tab == 6) {
                    self.zoom = if self.zoom > 1.0 { 1.0 } else { 2.0 };
                    self.pan = Vec2::ZERO;
                }
                if response.hovered() {
                    let delta = ui.input(|i| i.raw_scroll_delta.y);
                    if delta != 0.0 {
                        self.zoom = (self.zoom * (delta * 0.004).exp()).clamp(1.0, 8.0);
                        if self.zoom == 1.0 {
                            self.pan = Vec2::ZERO;
                        }
                    }
                }
                if self.zoom > 1.0 && response.dragged() && !(pinned && side == 1 && self.tab == 6)
                {
                    self.pan += ui.input(|i| i.pointer.delta());
                }
                let painter = ui.painter().with_clip_rect(rect);
                panes.push((painter, rect, response));
            }
            for (side, (ui, (painter, rect, response))) in columns.iter().zip(panes).enumerate() {
                painter.rect_filled(rect, 8.0, background);
                let active = if pinned { side == 1 } else { side == 0 };
                let tex = if active {
                    self.texture.as_ref()
                } else {
                    self.compare_texture.as_ref()
                };
                if let Some(tex) = tex {
                    let size = tex.size_vec2();
                    let scale = (rect.width() / size.x).min(rect.height() / size.y) * self.zoom;
                    let photo_rect =
                        egui::Rect::from_center_size(rect.center() + self.pan, size * scale);
                    painter.image(tex.id(), photo_rect, unit_rect(), Color32::WHITE);
                    if pinned && active && self.tab == 6 {
                        self.mask_canvas(a, photo_rect, &response, &painter, &ctx);
                    }
                } else {
                    preview_status(
                        ui,
                        &painter,
                        rect,
                        true,
                        if active {
                            self.preview_failed
                        } else {
                            self.compare_failed
                        },
                    );
                }
            }
        });
        self.schedule(ui.ctx(), h, pinned, false);
    }

    fn develop(&mut self, ui: &mut egui::Ui) {
        self.panel_title(ui, "effects", "Develop");
        ui.add_space(4.0);
        let tile_width = ((ui.available_width() - 15.0) / 4.0).floor();
        egui::Grid::new("native categories")
            .num_columns(4)
            .spacing([5.0, 5.0])
            .show(ui, |ui| {
                for (i, (icon, label, _)) in TOOLS.iter().enumerate() {
                    let (rect, response) =
                        ui.allocate_exact_size(Vec2::new(tile_width, 44.0), egui::Sense::click());
                    let active = self.tab == i;
                    let v = ui.visuals();
                    let hover = ui.ctx().animate_bool(response.id, response.hovered());
                    let fill = if active {
                        v.selection.bg_fill
                    } else {
                        egui::lerp(
                            egui::Rgba::from(v.widgets.inactive.weak_bg_fill)
                                ..=egui::Rgba::from(v.widgets.hovered.weak_bg_fill),
                            hover,
                        )
                        .into()
                    };
                    ui.painter().rect(
                        rect,
                        9.0,
                        fill,
                        if active {
                            v.selection.stroke
                        } else if response.hovered() {
                            v.widgets.hovered.bg_stroke
                        } else {
                            egui::Stroke::NONE
                        },
                        egui::StrokeKind::Inside,
                    );
                    if let Some(icon) = self.icons.get(icon) {
                        let icon_rect = egui::Rect::from_center_size(
                            egui::pos2(rect.center().x, rect.top() + 13.0),
                            Vec2::splat(16.0),
                        );
                        ui.painter()
                            .image(icon.id(), icon_rect, unit_rect(), Color32::WHITE);
                    }
                    ui.painter().text(
                        egui::pos2(rect.center().x, rect.bottom() - 10.0),
                        Align2::CENTER_CENTER,
                        label,
                        egui::FontId::proportional(12.0),
                        v.text_color(),
                    );
                    if response
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(format!("{label} · {}", i + 1))
                        .clicked()
                    {
                        self.tab = i;
                        if i != 4 {
                            self.crop_editor = None;
                        }
                    }
                    if i % 4 == 3 {
                        ui.end_row();
                    }
                }
            });
        ui.separator();
        let Some(index) = self.selected else {
            ui.colored_label(
                crate::theme::secondary(ui.visuals()),
                "Open a photo to start editing.",
            );
            return;
        };
        let old = self.photos[index].recipe.clone();
        ui.horizontal(|ui| {
            let previous = self.phase;
            egui::ComboBox::from_id_salt("develop phase")
                .selected_text(&old.phases[self.phase].name)
                .show_ui(ui, |ui| {
                    for (index, phase) in old.phases.iter().enumerate() {
                        ui.selectable_value(&mut self.phase, index, &phase.name);
                    }
                });
            if previous != self.phase {
                self.phase_selection.clear();
                self.phase_selection.insert(self.phase);
                self.audition = None;
                self.mask_index = 0;
                self.sub_mask = None;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("+ Phase").clicked() {
                    self.add_phase(ui.ctx());
                }
            });
        });
        let old = self.photos[index].recipe.clone();
        egui::ScrollArea::vertical()
            .id_salt(("develop tool", self.tab))
            .drag_to_scroll(false)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if self.tab == 5 {
                    self.look_panel(ui, index);
                    return;
                }
                if self.tab == 6 {
                    self.mask_panel(ui, index);
                    return;
                }
                if self.tab == 4 {
                    self.frame_panel(ui, index);
                    return;
                }
                if self.tab == 3 {
                    crate::develop_effects::panel(
                        ui,
                        &mut self.effect_category,
                        &mut self.photos[index].recipe,
                        self.phase,
                        &mut self.place_effect,
                        &self.icons,
                    );
                    return;
                }
                let photo = &mut self.photos[index];
                let g = &mut photo.recipe.phases[self.phase].grade;
                match self.tab {
                    0 => {
                        if crate::raw::is_raw(&photo.path) {
                            develop_section(ui, &self.icons, "photo", "Camera RAW", false, |ui| {
                                use crate::raw::Balance;
                                let r = &mut photo.recipe.raw;
                                ui.horizontal_wrapped(|ui| {
                                    for (v, label) in [
                                        (Balance::Camera, "As shot"),
                                        (Balance::Auto, "Auto"),
                                        (Balance::Custom, "Custom"),
                                    ] {
                                        ui.selectable_value(&mut r.wb, v, label);
                                    }
                                });
                                if r.wb == Balance::Custom {
                                    slider(
                                        ui,
                                        "RAW temperature",
                                        &mut r.temperature,
                                        -100.0,
                                        100.0,
                                    );
                                    slider(ui, "RAW tint", &mut r.tint, -100.0, 100.0);
                                }
                                slider(ui, "RAW exposure", &mut r.exposure, -2.0, 3.0);
                                egui::ComboBox::from_label("Highlight recovery")
                                    .selected_text(format!("Level {}", r.highlight))
                                    .show_ui(ui, |ui| {
                                        for (value, label) in [
                                            (0, "Clip"),
                                            (2, "Blend"),
                                            (5, "Recover"),
                                            (9, "Strong"),
                                        ] {
                                            ui.selectable_value(&mut r.highlight, value, label);
                                        }
                                    });
                            });
                        }
                        section_title(ui, &self.icons, "light", "Tone");
                        slider(ui, "Exposure", &mut g.exposure, -4.0, 4.0);
                        slider(ui, "Contrast", &mut g.contrast, -100.0, 100.0);
                        slider(ui, "Highlights", &mut g.highlights, -100.0, 100.0);
                        slider(ui, "Shadows", &mut g.shadows, -100.0, 100.0);
                        slider(
                            ui,
                            "Highlight compression",
                            &mut g.highlight_compression,
                            0.0,
                            100.0,
                        );
                        develop_section(ui, &self.icons, "curve", "Tone curve", false, |ui| {
                            crate::tone_curve::graph(ui, &mut g.curve_points, &mut g.native_curve);
                        });
                    }
                    1 => {
                        use crate::color_tools::{self, Panel};
                        self.color_panel.tabs(ui, "Basic");
                        match self.color_panel {
                            Panel::Basic => {
                                section_title(ui, &self.icons, "sample", "White balance");
                                slider(ui, "Temperature", &mut g.temperature, -100.0, 100.0);
                                slider(ui, "Tint", &mut g.tint, -100.0, 100.0);
                                section_title(ui, &self.icons, "color", "Color intensity");
                                slider(ui, "Saturation", &mut g.saturation, -100.0, 100.0);
                                slider(ui, "Vibrance", &mut g.vibrance, -100.0, 100.0);
                            }
                            Panel::Grading => {
                                section_title(ui, &self.icons, "color", "Color grading");
                                color_tools::grading_panel(ui, &mut g.color_tools);
                            }
                            Panel::Mixer => {
                                section_title(ui, &self.icons, "settings", "Color mixer");
                                color_tools::mixer_panel(ui, &mut g.color_tools);
                            }
                        }
                    }
                    2 => {
                        section_title(ui, &self.icons, "detail", "Sharpness & texture");
                        slider(ui, "Sharpen", &mut g.sharpen, 0.0, 100.0);
                        slider(ui, "Clarity", &mut g.clarity, -100.0, 100.0);
                        slider(ui, "Texture", &mut g.texture, -100.0, 100.0);
                    }
                    _ => {}
                }
            });
        if self.photos[index].recipe != old {
            self.edit(old, ui.ctx());
        }
    }

    fn look_panel(&mut self, ui: &mut egui::Ui, index: usize) {
        section_title(ui, &self.icons, "looks", "Film & custom looks");
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.custom_look_name)
                    .hint_text("Custom look name")
                    .desired_width(125.0),
            );
            if ui.button("Save look").clicked() && !self.custom_look_name.trim().is_empty() {
                let name = self.custom_look_name.trim().to_owned();
                if self.looks.iter().any(|v| v.name == name)
                    || self.store.custom_looks.iter().any(|v| v.name == name)
                {
                    self.feedback("Choose a unique look name");
                } else {
                    let mut phases = self.photos[index].recipe.phases.clone();
                    for p in &mut phases {
                        p.masks.clear();
                    }
                    self.store.custom_looks.push(LookLayer {
                        name,
                        amount: 100.0,
                        grade: Default::default(),
                        phases,
                    });
                    self.custom_look_name.clear();
                    self.save();
                    self.feedback("Saved custom look");
                }
            }
        });
        let layers = &mut self.photos[index].recipe.phases[self.phase].looks;
        let mut remove = None;
        for (i, layer) in layers.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                ui.strong(&layer.name);
                if ui.small_button("×").on_hover_text("Remove look").clicked() {
                    remove = Some(i);
                }
            });
            slider(ui, "Strength", &mut layer.amount, 0.0, 100.0);
        }
        if let Some(i) = remove {
            layers.remove(i);
        }
        ui.text_edit_singleline(&mut self.look_query)
            .on_hover_text("Search looks by name");
        let query = self.look_query.to_lowercase();
        for look in self
            .looks
            .iter()
            .chain(&self.store.custom_looks)
            .filter(|l| l.name.to_lowercase().contains(&query))
        {
            let active = self.audition.as_ref().is_some_and(|a| a.name == look.name);
            let (rect, response) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 62.0), egui::Sense::click());
            if ui.is_rect_visible(rect) {
                let v = ui.visuals();
                ui.painter().rect(
                    rect,
                    8.0,
                    if active {
                        v.selection.bg_fill
                    } else {
                        ui.style().interact(&response).weak_bg_fill
                    },
                    if active {
                        v.selection.stroke
                    } else {
                        v.window_stroke
                    },
                    egui::StrokeKind::Inside,
                );
                if let Some(image) = self.look_thumbnails.get(&look.name) {
                    let size = image.size_vec2();
                    let scale = (68.0 / size.x).min(52.0 / size.y);
                    ui.painter().image(
                        image.id(),
                        egui::Rect::from_center_size(
                            egui::pos2(rect.left() + 38.0, rect.center().y),
                            size * scale,
                        ),
                        unit_rect(),
                        Color32::WHITE,
                    );
                } else if !self.pending_looks.contains(&look.name) {
                    let photo = &self.photos[index];
                    let path = photo.path.clone();
                    if self.look_jobs.try_send((path, look.clone())).is_ok() {
                        self.pending_looks.insert(look.name.clone());
                    }
                }
                let mut text_ui =
                    ui.new_child(egui::UiBuilder::new().max_rect(egui::Rect::from_min_max(
                        egui::pos2(rect.left() + 79.0, rect.top() + 10.0),
                        rect.right_bottom() - Vec2::splat(6.0),
                    )));
                text_ui.label(&look.name);
            }
            if response.on_hover_text(&look.name).clicked() {
                self.audition = (!active).then(|| look.clone());
                if self.audition.is_some() {
                    self.before = false;
                    self.history_preview = None;
                }
                self.refine_at = Some(Instant::now() + Duration::from_millis(115));
            }
        }
    }

    fn mask_panel(&mut self, ui: &mut egui::Ui, index: usize) {
        use crate::masking::Combine;
        let icons = &self.icons;
        let masks = &mut self.photos[index].recipe.phases[self.phase].masks;
        ui.horizontal(|ui| {
            section_title(ui, icons, "mask", "Masks");
            ui.menu_button("+ New mask", |ui| {
                for kind in Kind::ALL {
                    if icon_action(ui, icons, mask_icon(kind), kind.title()).clicked() {
                        let mut mask = Mask::new(kind);
                        mask.name = format!("{} {}", kind.title(), masks.len() + 1);
                        masks.push(mask);
                        self.mask_index = masks.len() - 1;
                        self.sub_mask = None;
                        self.mask_erase = false;
                        self.mask_overlay = true;
                        ui.close_menu();
                    }
                }
            });
        });
        if masks.is_empty() {
            ui.weak("Create a mask to edit part of the photo.");
            return;
        }
        self.mask_index = self.mask_index.min(masks.len() - 1);
        let mut action = None;
        self.sub_mask = self
            .sub_mask
            .filter(|&i| i < masks[self.mask_index].components.len());
        for (i, mask) in masks.iter().enumerate() {
            let label = if mask.name.trim().is_empty() {
                mask.kind.title()
            } else {
                &mask.name
            };
            let populated = mask.has_shape()
                || mask
                    .components
                    .iter()
                    .any(|shape| shape.enabled && shape.has_shape());
            let state = if !mask.enabled {
                "Off"
            } else if populated {
                ""
            } else {
                "Empty"
            };
            if mask_row(ui, icons, mask.kind, label, state, self.mask_index == i) {
                self.mask_index = i;
                self.sub_mask = None;
                self.mask_erase = false;
            }
        }
        mask_card(ui, true, |ui| {
            ui.horizontal_wrapped(|ui| {
                let mask = &mut masks[self.mask_index];
                if icon_text_button(ui, icons, "overlay", "Overlay", self.mask_overlay)
                    .on_hover_text("Toggle mask coverage · O")
                    .clicked()
                {
                    self.mask_overlay = !self.mask_overlay;
                }
                let state = if mask.enabled { "Enabled" } else { "Disabled" };
                if icon_text_button(ui, icons, "power", state, mask.enabled).clicked() {
                    mask.enabled = !mask.enabled;
                }
                if icon_text_button(ui, icons, "invert", "Invert", mask.combined_invert).clicked() {
                    mask.combined_invert = !mask.combined_invert;
                }
                ui.menu_button("Options", |ui| {
                    ui.label("Mask name");
                    ui.text_edit_singleline(&mut mask.name);
                    if ui.button("Duplicate and invert").clicked() {
                        action = Some(true);
                        ui.close_menu();
                    }
                    if ui.button("Remove mask").clicked() {
                        action = Some(false);
                        ui.close_menu();
                    }
                })
                .response
                .on_hover_text("Mask actions");
            });
        });
        match action {
            Some(true) => {
                let mut copy = masks[self.mask_index].clone();
                copy.name.push_str(" · inverse");
                copy.combined_invert = !copy.combined_invert;
                masks.push(copy);
                self.mask_index = masks.len() - 1;
                self.sub_mask = None;
                self.mask_erase = false;
            }
            Some(false) => {
                masks.remove(self.mask_index);
                self.mask_index = self.mask_index.saturating_sub(1);
                self.sub_mask = None;
                return;
            }
            None => {}
        }
        let mask = &mut masks[self.mask_index];
        mask_card(ui, false, |ui| {
            egui::CollapsingHeader::new(format!("Mask shapes · {}", 1 + mask.components.len()))
                .id_salt(("mask components", self.mask_index))
                .default_open(true)
                .show(ui, |ui| {
                    if mask_row(
                        ui,
                        icons,
                        mask.kind,
                        mask.kind.title(),
                        "Base",
                        self.sub_mask.is_none(),
                    ) {
                        self.sub_mask = None;
                        self.mask_erase = false;
                    }
                    for (i, part) in mask.components.iter().enumerate() {
                        let op = match part.combine {
                            Combine::Add => "Add",
                            Combine::Subtract => "Subtract",
                            Combine::Intersect => "Intersect",
                        };
                        let status = if part.enabled { op } else { "Off" };
                        if mask_row(
                            ui,
                            icons,
                            part.kind,
                            &format!("{} {}", part.kind.title(), i + 1),
                            status,
                            self.sub_mask == Some(i),
                        ) {
                            self.sub_mask = Some(i);
                            self.mask_erase = false;
                        }
                    }
                    ui.menu_button("+ Sub-mask", |ui| {
                        for (combine, label) in [
                            (Combine::Add, "Add"),
                            (Combine::Subtract, "Subtract"),
                            (Combine::Intersect, "Intersect"),
                        ] {
                            ui.menu_button(label, |ui| {
                                for kind in Kind::ALL {
                                    if icon_action(ui, icons, mask_icon(kind), kind.title())
                                        .clicked()
                                    {
                                        mask.components.push(Mask {
                                            combine,
                                            ..Mask::new(kind)
                                        });
                                        self.sub_mask = Some(mask.components.len() - 1);
                                        self.mask_erase = false;
                                        ui.close_menu();
                                    }
                                }
                            });
                        }
                    });
                    if let Some(i) = self.sub_mask.filter(|i| *i < mask.components.len()) {
                        ui.horizontal_wrapped(|ui| {
                            let part = &mut mask.components[i];
                            if icon_text_button(
                                ui,
                                icons,
                                "power",
                                if part.enabled { "On" } else { "Off" },
                                part.enabled,
                            )
                            .on_hover_text("Enable or disable this sub-mask")
                            .clicked()
                            {
                                part.enabled = !part.enabled;
                            }
                            if icon_button(ui, icons, "trash", "Remove sub-mask").clicked() {
                                self.sub_mask = None;
                            }
                        });
                        if self.sub_mask.is_none() {
                            mask.components.remove(i);
                        }
                    }
                });
        });
        let shape = if let Some(part) = self.sub_mask.and_then(|i| mask.components.get_mut(i)) {
            part
        } else {
            &mut *mask
        };
        ui.push_id((self.mask_index, self.sub_mask), |ui| {
            mask_card(ui, false, |ui| {
                section_title(ui, icons, mask_icon(shape.kind), shape.kind.title());
                match shape.kind {
                    Kind::Brush => {
                        ui.horizontal(|ui| {
                            if icon_text_button(ui, icons, "brush", "Paint", !self.mask_erase)
                                .clicked()
                            {
                                self.mask_erase = false;
                            }
                            if icon_text_button(ui, icons, "erase", "Erase", self.mask_erase)
                                .clicked()
                            {
                                self.mask_erase = true;
                            }
                        });
                        let mut size = self.brush_size * 100.;
                        slider(ui, "Brush size", &mut size, 0.5, 25.);
                        self.brush_size = (size * 0.01).clamp(0.005, 0.25);
                    }
                    Kind::Color => {
                        ui.horizontal(|ui| {
                            let mut color = shape.color_bytes();
                            if ui.color_edit_button_srgb(&mut color).changed() {
                                shape.color =
                                    format!("#{:02x}{:02x}{:02x}", color[0], color[1], color[2]);
                            }
                            ui.weak("Click the photo to sample");
                        });
                        slider(ui, "Tolerance", &mut shape.tolerance, 1., 100.);
                    }
                    Kind::Radial | Kind::Linear => {
                        ui.weak("Drag to draw. Drag the center to move.");
                        if shape.kind == Kind::Radial {
                            slider(ui, "Angle", &mut shape.angle, -180., 180.);
                        }
                    }
                }
                slider(ui, "Feather", &mut shape.feather, 0., 100.);
            });
        });
        mask_card(ui, false, |ui| {
            section_title(ui, icons, "settings", "Local adjustments");
            let g = &mut mask.adjustments;
            slider(ui, "Exposure", &mut g.exposure, -4., 4.);
            slider(ui, "Contrast", &mut g.contrast, -100., 100.);
            slider(ui, "Highlights", &mut g.highlights, -100., 100.);
            slider(ui, "Shadows", &mut g.shadows, -100., 100.);
            egui::CollapsingHeader::new("Local color").show(ui, |ui| {
                section_title(ui, icons, "color", "Color balance");
                slider(ui, "Temperature", &mut g.temperature, -100., 100.);
                slider(ui, "Tint", &mut g.tint, -100., 100.);
                slider(ui, "Saturation", &mut g.saturation, -100., 100.);
            });
        });
    }

    fn update_mask_overlay(&mut self, index: usize, ctx: &egui::Context) {
        if !self.mask_overlay || self.mask_drag_old.is_some() {
            return;
        }
        let photo = &self.photos[index];
        let Some(mask) = photo.recipe.phases[self.phase].masks.get(self.mask_index) else {
            self.mask_overlay_key = None;
            self.mask_overlay_texture = None;
            return;
        };
        if self
            .mask_overlay_key
            .as_ref()
            .is_some_and(|(path, raw, previous)| {
                *path == photo.path && *raw == photo.recipe.raw && previous.same_selection(mask)
            })
        {
            return;
        }
        let key = (photo.path.clone(), photo.recipe.raw, mask.clone());
        self.mask_overlay_request += 1;
        self.mask_overlay_texture = None;
        self.mask_overlay_worker.submit(PreviewJob {
            id: self.mask_overlay_request,
            path: key.0.clone(),
            recipe: Recipe {
                raw: key.1,
                ..Default::default()
            },
            edge: 480,
            overlay: Some(key.2.clone()),
            ..Default::default()
        });
        self.mask_overlay_key = Some(key);
        ctx.request_repaint();
    }

    fn mask_canvas(
        &mut self,
        index: usize,
        area: egui::Rect,
        response: &egui::Response,
        painter: &egui::Painter,
        ctx: &egui::Context,
    ) {
        if self.tab != 6 || self.before || self.history_preview.is_some() {
            return;
        }
        let recipe = &self.photos[index].recipe;
        let editing = recipe.phases[self.phase]
            .masks
            .get(self.mask_index)
            .is_some();
        if !editing {
            return;
        }
        if recipe.has_frame() {
            painter.text(
                area.left_top() + Vec2::splat(12.),
                Align2::LEFT_TOP,
                "Mask editing · Full photo",
                egui::FontId::proportional(13.),
                Color32::WHITE,
            );
        }
        if self.preview_has_frame {
            return;
        }

        self.update_mask_overlay(index, ctx);
        if self.mask_overlay
            && let Some(tex) = &self.mask_overlay_texture
        {
            painter.image(tex.id(), area, unit_rect(), Color32::WHITE);
        }
        let navigating = ctx.input(|i| i.modifiers.ctrl || i.key_down(Key::Space));
        let start = response.drag_started() || response.clicked();
        let point = response.interact_pointer_pos();
        let normalized = |p: egui::Pos2| Point {
            x: ((p.x - area.left()) / area.width()).clamp(0., 1.),
            y: ((p.y - area.top()) / area.height()).clamp(0., 1.),
        };
        let project = |p: Point| {
            egui::pos2(
                area.left() + p.x * area.width(),
                area.top() + p.y * area.height(),
            )
        };
        if !navigating && start && point.is_some_and(|p| area.contains(p)) {
            self.mask_drag_old = Some(self.photos[index].recipe.clone());
        }
        let photo = &mut self.photos[index];
        let recipe = &mut photo.recipe;
        let mask = &mut recipe.phases[self.phase].masks[self.mask_index];
        let shape = match self.sub_mask {
            Some(i) if i < mask.components.len() => &mut mask.components[i],
            _ => mask,
        };
        if let Some(p) = point
            && self.mask_drag_old.is_some()
            && !navigating
        {
            let at = normalized(p);
            if start {
                self.mask_drag_shape = shape.start.zip(shape.end);
                match shape.kind {
                    Kind::Brush => {
                        let origin = ctx
                            .input(|i| i.pointer.press_origin())
                            .filter(|p| area.contains(*p))
                            .unwrap_or(p);
                        shape.strokes.push(Stroke {
                            points: vec![normalized(origin)],
                            size: self.brush_size,
                            erase: self.mask_erase,
                        });
                    }
                    Kind::Color if response.clicked() => {
                        if let Some(source) = self.sources.existing_decode(&photo.path, recipe.raw)
                        {
                            use image::GenericImageView;
                            let x = (at.x * source.width() as f32) as u32;
                            let y = (at.y * source.height() as f32) as u32;
                            let [r, g, b, _] = source
                                .get_pixel(x.min(source.width() - 1), y.min(source.height() - 1))
                                .0;
                            shape.color = format!("#{r:02x}{g:02x}{b:02x}");
                        }
                    }
                    Kind::Linear | Kind::Radial if response.drag_started() => {
                        let origin = ctx.input(|i| i.pointer.press_origin()).unwrap_or(p);
                        self.mask_handle =
                            if shape
                                .start
                                .is_some_and(|a| project(a).distance(origin) < 11.)
                            {
                                1
                            } else if shape.end.is_some_and(|b| {
                                radial_tip(shape, area, project)
                                    .unwrap_or_else(|| project(b))
                                    .distance(origin)
                                    < 11.
                            }) {
                                2
                            } else if shape.start.zip(shape.end).is_some_and(|(a, b)| {
                                project(midpoint(a, b)).distance(origin) < 14.
                            }) {
                                3
                            } else {
                                shape.start = Some(normalized(origin));
                                shape.end = Some(at);
                                2
                            };
                    }
                    _ => {}
                }
            }
            if response.dragged() {
                match shape.kind {
                    Kind::Brush => {
                        if let Some(stroke) = shape.strokes.last_mut()
                            && stroke
                                .points
                                .last()
                                .is_none_or(|old| project(*old).distance(p) >= 1.5)
                        {
                            stroke.points.push(at);
                        }
                    }
                    Kind::Linear | Kind::Radial => match self.mask_handle {
                        1 if shape.kind == Kind::Linear => shape.start = Some(at),
                        1 | 3 => {
                            if let Some((a, b)) = self.mask_drag_shape {
                                let origin = ctx.input(|i| i.pointer.press_origin()).unwrap_or(p);
                                let origin = normalized(origin);
                                let dx = (at.x - origin.x).clamp(-a.x.min(b.x), 1. - a.x.max(b.x));
                                let dy = (at.y - origin.y).clamp(-a.y.min(b.y), 1. - a.y.max(b.y));
                                shape.start = Some(Point {
                                    x: a.x + dx,
                                    y: a.y + dy,
                                });
                                shape.end = Some(Point {
                                    x: b.x + dx,
                                    y: b.y + dy,
                                });
                            }
                        }
                        2 => {
                            if shape.kind == Kind::Radial
                                && let Some(a) = shape.start
                            {
                                let delta = p - project(a);
                                let (sin, cos) = shape.angle.to_radians().sin_cos();
                                shape.end = Some(Point {
                                    x: a.x + (delta.x * cos + delta.y * sin) / area.width(),
                                    y: a.y + (-delta.x * sin + delta.y * cos) / area.height(),
                                });
                            } else {
                                shape.end = Some(at);
                            }
                        }
                        _ => {}
                    },
                    Kind::Color => {}
                }
            }
        }
        if !navigating {
            let ink = Color32::from_rgb(255, 133, 178);
            if let Some((a, b)) = shape.start.zip(shape.end) {
                let (center, tip) = (
                    project(a),
                    radial_tip(shape, area, project).unwrap_or_else(|| project(b)),
                );
                if shape.kind == Kind::Radial {
                    let radii = (project(b) - center).abs();
                    let (sin, cos) = shape.angle.to_radians().sin_cos();
                    let path = (0..=64)
                        .map(|i| {
                            let theta = i as f32 * std::f32::consts::TAU / 64.;
                            let (x, y) = (theta.cos() * radii.x, theta.sin() * radii.y);
                            center + Vec2::new(x * cos - y * sin, x * sin + y * cos)
                        })
                        .collect();
                    painter.add(egui::Shape::line(path, egui::Stroke::new(1.25_f32, ink)));
                } else {
                    painter.line_segment([center, tip], egui::Stroke::new(1.25_f32, ink));
                    painter.circle_stroke(
                        project(midpoint(a, b)),
                        5.,
                        egui::Stroke::new(1.5_f32, ink),
                    );
                }
                for p in [center, tip] {
                    painter.circle_filled(p, 4., ink);
                    painter.circle_stroke(p, 5., egui::Stroke::new(1.0_f32, Color32::BLACK));
                }
            }
            if shape.kind == Kind::Brush
                && let Some(p) = response.hover_pos().filter(|p| area.contains(*p))
            {
                let radius = self.brush_size * area.width().min(area.height());
                painter.circle_stroke(p, radius, egui::Stroke::new(1.4_f32, ink));
                painter.circle_stroke(
                    p,
                    (radius * (1. - shape.feather * 0.01)).max(1.),
                    egui::Stroke::new(1.0_f32, Color32::WHITE),
                );
                if self.mask_overlay
                    && self.mask_drag_old.is_some()
                    && let Some(stroke) = shape.strokes.last()
                {
                    let marks: Vec<_> = stroke.points.iter().map(|p| project(*p)).collect();
                    let tint = if stroke.erase {
                        Color32::from_white_alpha(55)
                    } else {
                        Color32::from_rgba_unmultiplied(255, 75, 135, 95)
                    };
                    if marks.len() > 1 {
                        painter.add(egui::Shape::line(
                            marks,
                            egui::Stroke::new(radius * 2., tint),
                        ));
                    }
                    painter.circle_filled(p, radius, tint);
                }
            }
        }
        if !ctx.input(|i| i.pointer.primary_down())
            && let Some(old) = self.mask_drag_old.take()
        {
            self.mask_drag_shape = None;
            self.mask_handle = 0;
            if *recipe != old {
                self.edit(old, ctx);
            }
        }
    }

    fn phases(&mut self, ui: &mut egui::Ui) {
        let mut copy = false;
        let mut phase_action = None;
        ui.horizontal(|ui| {
            self.panel_title(ui, "nodes", "Phases");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add_enabled(self.selected.is_some(), egui::Button::new("+ Add phase"))
                    .on_hover_text("Ctrl+N adds a phase. Ctrl+2 selects or creates Phase 2.")
                    .clicked()
                {
                    self.add_phase(ui.ctx());
                }
                if !self.phase_selection.is_empty()
                    && ui
                        .button(format!("Copy {}", self.phase_selection.len()))
                        .on_hover_text("Copy selected phases · Ctrl+C")
                        .clicked()
                {
                    copy = true;
                }
            });
        });
        let Some(index) = self.selected else {
            return;
        };
        let old = self.photos[index].recipe.clone();
        let recipe = &mut self.photos[index].recipe;
        egui::ScrollArea::horizontal()
            .id_salt("phase strip")
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Original").color(crate::theme::secondary(ui.visuals())));
                    for (i, p) in recipe.phases.iter().enumerate() {
                        phase_connector(ui);
                        let name:String=p.name.chars().take(18).collect();
                        let label=format!("{:02}  {}{}",i+1,name,if p.enabled {""}else{"  · off"});
                        let response = ui
                            .add(egui::Button::new(if i==self.phase {RichText::new(label).strong()}else{RichText::new(label)}).min_size(Vec2::new(96.0,35.0)).selected(i==self.phase || self.phase_selection.contains(&i)))
                            .on_hover_text(
                                format!("{} · {:.0}% strength\nClick to select · Ctrl-click to select multiple phases", p.name,p.mix),
                            );
                        if response.clicked() {
                            response.surrender_focus();
                            if ui.input(|input| input.modifiers.command) {
                                if self.phase_selection.is_empty() {
                                    self.phase_selection.insert(self.phase);
                                    self.phase_selection.insert(i);
                                } else if !self.phase_selection.insert(i)
                                    && self.phase_selection.len() > 1
                                {
                                    self.phase_selection.remove(&i);
                                }
                            } else {
                                self.phase_selection.clear();
                                self.phase_selection.insert(i);
                            }
                            self.phase = i;
                            self.audition = None;
                        }
                        response.context_menu(|ui| {
                            if ui.button("Copy phase  Ctrl+C").clicked() {
                                if !self.phase_selection.contains(&i) {
                                    self.phase_selection.clear();
                                    self.phase_selection.insert(i);
                                }
                                copy = true;
                                ui.close_menu();
                            }
                        });
                    }
                    phase_connector(ui);
                    ui.label(RichText::new("Output").color(crate::theme::secondary(ui.visuals())));
                });
            });
        let count = recipe.phases.len();
        let phase = &mut recipe.phases[self.phase];
        ui.horizontal_wrapped(|ui| {
            let state = if phase.enabled { "Enabled" } else { "Bypassed" };
            if ui
                .add(egui::Button::new(state).selected(phase.enabled))
                .on_hover_text("Enable or bypass selected phase · Ctrl+D")
                .clicked()
            {
                phase.enabled = !phase.enabled;
            }
            let name = ui.add(
                egui::TextEdit::singleline(&mut phase.name)
                    .desired_width(100.0)
                    .hint_text("Phase name"),
            );
            if std::mem::take(&mut self.rename_phase) {
                name.request_focus();
            }
            if name.has_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                name.surrender_focus();
            }
            ui.label("Mix");
            ui.scope(|ui| {
                ui.spacing_mut().slider_width = 62.0;
                ui.add(
                    egui::Slider::new(&mut phase.mix, 0.0..=100.0)
                        .clamping(egui::SliderClamping::Edits)
                        .suffix("%")
                        .max_decimals(0),
                );
            });
            ui.scope(|ui| {
                ui.menu_button("Phase actions", |ui| {
                    for (label, action, enabled) in [
                        ("Rename  F2", PhaseAction::Rename, true),
                        ("Duplicate  Ctrl+Shift+D", PhaseAction::Duplicate, true),
                        (
                            "Move earlier  Alt+Left",
                            PhaseAction::Earlier,
                            self.phase > 0,
                        ),
                        (
                            "Move later  Alt+Right",
                            PhaseAction::Later,
                            self.phase + 1 < count,
                        ),
                        ("Remove  Ctrl+Backspace", PhaseAction::Remove, count > 1),
                    ] {
                        if ui.add_enabled(enabled, egui::Button::new(label)).clicked() {
                            phase_action = Some(action);
                            ui.close_menu();
                        }
                    }
                });
            });
        });
        if *recipe != old {
            self.edit(old, ui.ctx());
        }
        if copy {
            self.copy_settings(index, false, ui.ctx());
        }
        if let Some(action) = phase_action {
            self.phase_action(action, ui.ctx());
        }
    }

    fn add_phase(&mut self, ctx: &egui::Context) {
        let Some(photo) = self.selected.and_then(|i| self.photos.get_mut(i)) else {
            return;
        };
        let old = photo.recipe.clone();
        let phases = &mut photo.recipe.phases;
        phases.push(Phase {
            name: format!("Phase {}", phases.len() + 1),
            ..Phase::default()
        });
        self.phase = phases.len() - 1;
        self.phase_selection.clear();
        self.phase_selection.insert(self.phase);
        self.audition = None;
        self.edit(old, ctx);
        let name = self.photos[self.selected.unwrap()].recipe.phases[self.phase]
            .name
            .clone();
        self.feedback(format!("Added {name}"));
    }

    fn phase_action(&mut self, action: PhaseAction, ctx: &egui::Context) {
        let Some(index) = self.selected else {
            return;
        };
        if matches!(action, PhaseAction::Rename) {
            self.focus_view = false;
            self.rename_phase = true;
            return;
        }
        let recipe = &mut self.photos[index].recipe;
        let old = recipe.clone();
        let phases = &mut recipe.phases;
        let current = self.phase;
        let name = phases[current].name.clone();
        match action {
            PhaseAction::Duplicate => {
                let mut phase = phases[current].clone();
                phase.name.push_str(" · Copy");
                self.phase += 1;
                phases.insert(self.phase, phase);
            }
            PhaseAction::Earlier if current > 0 => {
                self.phase -= 1;
                phases.swap(current, self.phase);
            }
            PhaseAction::Later if current + 1 < phases.len() => {
                self.phase += 1;
                phases.swap(current, self.phase);
            }
            PhaseAction::Remove if phases.len() > 1 => {
                phases.remove(current);
                self.phase = current.min(phases.len() - 1);
            }
            PhaseAction::Bypass => {
                phases[current].enabled = !phases[current].enabled;
            }
            _ => return,
        }
        self.phase_selection.clear();
        self.phase_selection.insert(self.phase);
        self.finish_edit_action(old, ctx);
        let message = match action {
            PhaseAction::Duplicate => format!("Duplicated {name}"),
            PhaseAction::Earlier => format!("Moved {name} earlier"),
            PhaseAction::Later => format!("Moved {name} later"),
            PhaseAction::Remove => format!("Removed {name} · Ctrl+Z to undo"),
            PhaseAction::Bypass => {
                if self.photos[index].recipe.phases[self.phase].enabled {
                    format!("Enabled {name}")
                } else {
                    format!("Bypassed {name}")
                }
            }
            PhaseAction::Rename => return,
        };
        self.feedback(message);
    }

    fn open_photos(&mut self) {
        let extensions: Vec<_> = ["jpg", "jpeg", "png", "webp", "tif", "tiff", "bmp", "gif"]
            .into_iter()
            .chain(crate::raw::EXTENSIONS.iter().copied())
            .collect();
        if let Some(paths) = rfd::FileDialog::new()
            .add_filter("Photos", &extensions)
            .pick_files()
        {
            self.import(paths);
        }
    }

    fn add_to_queue(&mut self) {
        if let Some(index) = self.selected {
            if self.export.is_some() {
                return;
            }
            let photo = self.photos[index].clone();
            self.store.queue.retain(|p| p.key != photo.key);
            self.store.queue_failures.remove(&photo.key);
            self.store.queue.push(photo);
            self.save();
            self.feedback("Added to export queue");
        }
    }

    fn feedback(&mut self, message: impl Into<String>) {
        self.feedback = Some((message.into(), Instant::now()));
    }

    fn show_feedback(&mut self, ctx: &egui::Context) {
        let Some((message, start)) = &self.feedback else {
            return;
        };
        let elapsed = start.elapsed();
        let hold = Duration::from_millis(1450);
        let fade = Duration::from_millis(240);
        if elapsed >= hold + fade {
            self.feedback = None;
            return;
        }
        let opacity =
            1.0 - (elapsed.saturating_sub(hold).as_secs_f32() / fade.as_secs_f32()).clamp(0.0, 1.0);
        ctx.request_repaint_after(if elapsed < hold {
            hold - elapsed
        } else {
            Duration::from_millis(16)
        });
        egui::Area::new(egui::Id::new("shortcut feedback"))
            .anchor(Align2::CENTER_BOTTOM, Vec2::new(0.0, -42.0))
            .order(egui::Order::Foreground)
            .interactable(false)
            .show(ctx, |ui| {
                ui.set_opacity(opacity);
                let v = ui.visuals();
                egui::Frame::new()
                    .fill(v.panel_fill)
                    .stroke(v.window_stroke)
                    .corner_radius(12)
                    .inner_margin(egui::Margin::symmetric(13, 7))
                    .show(ui, |ui| {
                        ui.set_max_width(360.0);
                        ui.horizontal(|ui| {
                            ui.colored_label(ui.visuals().hyperlink_color, "●");
                            ui.label(RichText::new(message).size(13.0));
                        });
                    });
            });
    }

    fn shortcut_settings(&mut self, ui: &mut egui::Ui) {
        let mut changes = None;
        let mut reset = false;
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.shortcut_search)
                    .hint_text("Search shortcut actions"),
            );
            if ui.button("Restore defaults").clicked() {
                reset = true;
            }
        });
        ui.strong("Editable bindings");
        let query = self.shortcut_search.to_lowercase();
        egui::Grid::new("editable bindings")
            .num_columns(3)
            .striped(true)
            .show(ui, |ui| {
                for &(name, key, ctrl, shift) in REBINDABLE
                    .iter()
                    .filter(|row| row.0.to_lowercase().contains(&query))
                {
                    ui.label(name);
                    ui.monospace(
                        self.store
                            .bindings
                            .get(name)
                            .cloned()
                            .unwrap_or_else(|| binding_name(key, ctrl, shift, false)),
                    );
                    if ui
                        .small_button(if self.shortcut_capture.as_deref() == Some(name) {
                            "Press keys…"
                        } else {
                            "Change"
                        })
                        .clicked()
                    {
                        changes = Some(name.to_owned());
                    }
                    ui.end_row();
                }
            });
        for (section, rows) in SHORTCUTS {
            ui.add_space(5.0);
            ui.strong(*section);
            egui::Grid::new(*section)
                .num_columns(2)
                .striped(true)
                .min_col_width(160.0)
                .show(ui, |ui| {
                    for (keys, action) in rows
                        .iter()
                        .filter(|(_, action)| action.to_lowercase().contains(&query))
                    {
                        ui.monospace(*keys);
                        ui.label(*action);
                        ui.end_row();
                    }
                });
        }
        if reset {
            self.store.bindings.clear();
            self.shortcut_capture = None;
            self.save();
            self.feedback("Restored shortcut defaults");
        }
        if changes.is_some() {
            self.shortcut_capture = changes;
        }
    }

    fn project_names(&self) -> Vec<String> {
        let mut names = self.projects.clone();
        names.extend(self.store.projects.iter().cloned());
        names.extend(self.photos.iter().map(|p| p.project.clone()));
        names.sort_unstable();
        names.dedup();
        names
    }

    fn choose_project(&mut self, project: String) {
        if self.project == project {
            return;
        }
        self.project = project;
        self.reference = None;
        self.survey = false;
        self.batch_targets.clear();
        self.compare_with = None;
        self.compare_original = false;
        if self.project != "All projects"
            && self
                .selected
                .is_none_or(|i| self.photos[i].project != self.project)
        {
            if let Some(i) = self
                .photos
                .iter()
                .position(|photo| photo.project == self.project)
            {
                self.select(i);
            } else {
                self.remember();
                self.selected = None;
                self.request += 1;
                self.preview.invalidate(self.request);
                self.texture = None;
            }
        }
    }

    fn project_settings(&mut self, ui: &mut egui::Ui) {
        let projects = self.project_names();
        let current = self.project.clone();
        let mut next = current.clone();
        egui::ComboBox::from_id_salt("settings project")
            .selected_text(&current)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut next, "All projects".into(), "All projects");
                for name in &projects {
                    ui.selectable_value(&mut next, name.clone(), name);
                }
            });
        self.choose_project(next);
        ui.add_space(8.0);
        ui.add(egui::TextEdit::singleline(&mut self.project_name).hint_text("Project name"));
        let name = self.project_name.trim().to_owned();
        let valid = !name.is_empty()
            && !name.eq_ignore_ascii_case("All projects")
            && !projects.iter().any(|p| p.eq_ignore_ascii_case(&name));
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(valid, egui::Button::new("Create project"))
                .clicked()
            {
                self.store.projects.push(name.clone());
                self.choose_project(name.clone());
                self.project_name.clear();
                self.save();
                self.feedback("Project created");
            }
            if ui
                .add_enabled(
                    valid && self.project != "All projects",
                    egui::Button::new("Rename current"),
                )
                .clicked()
            {
                let old = self.project.clone();
                let mut is_alias = false;
                for alias in self.store.project_aliases.values_mut() {
                    if *alias == old {
                        *alias = name.clone();
                        is_alias = true;
                    }
                }
                if !is_alias && self.projects.contains(&old) {
                    self.store.project_aliases.insert(old.clone(), name.clone());
                }
                for p in self
                    .photos
                    .iter_mut()
                    .chain(&mut self.store.imported)
                    .chain(&mut self.store.queue)
                {
                    if p.project == old {
                        p.project.clone_from(&name);
                    }
                }
                for project in self.projects.iter_mut().chain(&mut self.store.projects) {
                    if *project == old {
                        project.clone_from(&name);
                    }
                }
                self.project = name.clone();
                self.project_name.clear();
                self.save();
                self.feedback("Project renamed");
            }
        });
        ui.separator();
        if ui.button("Open Lith library…").clicked()
            && let Some(path) = rfd::FileDialog::new()
                .add_filter("Lith catalog", &["json"])
                .pick_file()
        {
            self.open_catalog(&path);
        }
    }

    fn settings(&mut self, ctx: &egui::Context) {
        let mut open = self.show_settings;
        egui::Window::new("Settings")
            .open(&mut open)
            .collapsible(false)
            .default_width(530.0)
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    for (tab, label) in [
                        (SettingsTab::Projects, "Projects"),
                        (SettingsTab::Appearance, "Appearance"),
                        (SettingsTab::Shortcuts, "Shortcuts"),
                        (SettingsTab::Export, "Export"),
                    ] {
                        if ui
                            .selectable_value(&mut self.settings_tab, tab, label)
                            .changed()
                        {
                            self.shortcut_capture = None;
                        }
                    }
                });
                ui.separator();
                egui::ScrollArea::vertical()
                    .id_salt(self.settings_tab as u8)
                    .drag_to_scroll(false)
                    .max_height((ctx.screen_rect().height() - 150.0).max(160.0))
                    .show(ui, |ui| {
                        ui.set_min_width(260.0);
                        match self.settings_tab {
                            SettingsTab::Projects => self.project_settings(ui),
                            SettingsTab::Shortcuts => self.shortcut_settings(ui),
                            SettingsTab::Appearance => {
                                let before = self.store.light;
                                ui.horizontal(|ui| {
                                    ui.selectable_value(
                                        &mut self.store.light,
                                        false,
                                        "Dark charcoal",
                                    );
                                    ui.selectable_value(&mut self.store.light, true, "Soft ivory");
                                });
                                if before != self.store.light {
                                    crate::theme::apply(ctx, self.store.light);
                                    self.icons = studio_icons(ctx, self.store.light);
                                    self.save();
                                }
                                if self.installed_session.is_some() {
                                    ui.separator();
                                    ui.label(format!("Lith {}", env!("CARGO_PKG_VERSION")));
                                    if ui.button("Check for updates").clicked() {
                                        self.install_request("check");
                                    }
                                    if ui.button("Open Classic editor…").clicked() {
                                        self.install_request("classic");
                                    }
                                }
                            }
                            SettingsTab::Export => {
                                if self.export.is_some() {
                                    ui.label("Export in progress");
                                } else if self.export_controls(ui) {
                                    self.save();
                                }
                            }
                        }
                    });
            });
        self.show_settings = open;
        if !open {
            self.shortcut_capture = None;
        }
    }

    fn install_request(&mut self, action: &str) {
        if let Some(dir) = &self.installed_session
            && let Err(err) = std::fs::write(dir.join(action), [])
        {
            self.notice = format!("Could not reach the Lith launcher: {err}");
        }
    }

    fn poll_installed_session(&mut self, ctx: &egui::Context) {
        let Some(dir) = &self.installed_session else {
            return;
        };
        let now = Instant::now();
        if now >= self.next_install_poll {
            self.next_install_poll = now + Duration::from_millis(350);
            if !self.install_announced {
                self.install_announced = std::fs::write(dir.join("ready"), []).is_ok();
            }
            if std::fs::remove_file(dir.join("close")).is_ok() {
                let dir = dir.clone();
                self.remember();
                match library::save(&self.state_path, &self.store) {
                    Ok(()) => {
                        self.save_at = None;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                    Err(error) => {
                        self.notice = format!("Could not save edits: {error}");
                        let _ = std::fs::write(dir.join("save-failed"), []);
                    }
                }
            }
        }
        ctx.request_repaint_after(self.next_install_poll.saturating_duration_since(now));
    }

    fn snapshot_menu(&mut self, ui: &mut egui::Ui, index: usize, key: &str) {
        let mut snapshot = None;
        ui.menu_button("Snapshots", |ui| {
            ui.add(egui::TextEdit::singleline(&mut self.snapshot_name).hint_text("Snapshot name"));
            if ui.button("Save current edits").clicked() && !self.snapshot_name.trim().is_empty() {
                let name = self.snapshot_name.trim().to_owned();
                let list = self.store.snapshots.entry(key.to_owned()).or_default();
                list.retain(|(existing, _)| existing != &name);
                list.push((name, self.photos[index].recipe.clone()));
                self.snapshot_name.clear();
                self.save();
                self.feedback("Saved snapshot");
            }
            if let Some(list) = self.store.snapshots.get(key) {
                for (name, recipe) in list {
                    if ui.button(name).clicked() {
                        snapshot = Some(recipe.clone());
                        ui.close_menu();
                    }
                }
            }
        });
        if let Some(recipe) = snapshot {
            self.settle_history();
            let old = std::mem::replace(&mut self.photos[index].recipe, recipe);
            self.phase = 0;
            self.phase_selection.clear();
            self.finish_edit_action(old, ui.ctx());
            self.feedback("Restored snapshot");
        }
    }

    fn canvas(&mut self, ui: &mut egui::Ui) {
        let Some(index) = self.selected else {
            ui.centered_and_justified(|ui| {
                ui.heading("Open photos to begin");
            });
            return;
        };
        ui.horizontal(|ui| {
            let name = &self.photos[index].name;
            let key = self.photos[index].key.clone();
            let rating = self
                .store
                .ratings
                .get(&key)
                .copied()
                .unwrap_or(self.photos[index].rating);
            let caption: String = name.chars().take(23).collect();
            ui.add(egui::Label::new(RichText::new(caption).strong()).truncate())
                .on_hover_text(name);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .selectable_label(self.photos[index].favorite, "★")
                    .on_hover_text("Favorite photo")
                    .clicked()
                {
                    self.photos[index].favorite = !self.photos[index].favorite;
                    self.save();
                }
                ui.menu_button(
                    if rating == 0 {
                        "Rate".into()
                    } else {
                        format!("{rating} ★")
                    },
                    |ui| {
                        for n in 0..=5 {
                            let label = if n == 0 {
                                "Unrated".into()
                            } else {
                                format!("{n} stars")
                            };
                            if ui.selectable_label(rating == n, label).clicked() {
                                self.store.ratings.insert(key.clone(), n);
                                self.save();
                                ui.close_menu();
                            }
                        }
                    },
                );
                self.history_menu(ui, index, &key);
            });
        });
        ui.horizontal_wrapped(|ui| {
            if icon_button(ui, &self.icons, "undo", "Undo").clicked() {
                self.history(false);
            }
            if icon_button(ui, &self.icons, "redo", "Redo").clicked() {
                self.history(true);
            }
            if icon_button(ui, &self.icons, "reset", "Reset all photo edits").clicked() {
                self.reset_all(ui.ctx());
            }
            ui.separator();
            ui.toggle_value(&mut self.before, "Before");
            if ui.button("Fit").clicked() {
                self.zoom = 1.0;
                self.pan = Vec2::ZERO;
            }
            let detail_status = self.preview_ms.map_or_else(|| String::new(), |ms| format!("\nLast preview: {ms} ms"));
            ui.toggle_value(&mut self.maximum_preview, "Max detail")
                .on_hover_text(format!("Use source detail where the display allows. Dragging uses a fast preview.{detail_status}"));
        });
        if let Some(recipe) = self.history_preview.clone() {
            ui.horizontal(|ui| {
                ui.label("History preview");
                if crate::theme::primary(ui, "Restore as new edit").clicked() {
                    self.history_preview = None;
                    let old = std::mem::replace(&mut self.photos[index].recipe, recipe);
                    self.phase = self
                        .phase
                        .min(self.photos[index].recipe.phases.len().saturating_sub(1));
                    self.finish_edit_action(old, ui.ctx());
                }
                if ui.button("Return to current").clicked() {
                    self.history_preview = None;
                }
            });
        }
        self.look_preview_controls(ui, index);
        let (area, response) =
            ui.allocate_exact_size(ui.available_size(), egui::Sense::click_and_drag());
        let cropping = self.tab == 4
            && self.crop_editor.is_some()
            && self.history_preview.is_none()
            && !self.before;
        let navigating = ui.input(|i| i.modifiers.ctrl || i.key_down(Key::Space));
        let painter = ui.painter().with_clip_rect(area);
        painter.rect(
            area,
            12.0,
            ui.visuals().extreme_bg_color,
            ui.visuals().window_stroke,
            egui::StrokeKind::Inside,
        );
        if response.double_clicked() && self.tab != 6 && !cropping {
            self.zoom = if self.zoom > 1.0 { 1.0 } else { 2.0 };
            self.pan = Vec2::ZERO;
        }
        if response.hovered() {
            let delta = ui.input(|i| {
                if i.modifiers.ctrl || i.key_down(Key::Space) {
                    i.raw_scroll_delta.y
                } else {
                    0.0
                }
            });
            if delta != 0.0 {
                self.zoom = (self.zoom * (delta * 0.004).exp()).clamp(1.0, 8.0);
                if self.zoom == 1.0 {
                    self.pan = Vec2::ZERO;
                }
            }
        }
        if self.zoom > 1.0
            && response.dragged()
            && ((!cropping && self.tab != 6)
                || (navigating
                    && self
                        .crop_editor
                        .as_ref()
                        .is_none_or(|editor| editor.drag.is_none())))
        {
            self.pan += ui.input(|i| i.pointer.delta());
        }
        if let Some(tex) = &self.texture {
            let size = tex.size_vec2();
            let inset = area.shrink(10.0);
            let scale = (inset.width() / size.x)
                .min(inset.height() / size.y)
                .max(0.0)
                * self.zoom;
            let image_area = egui::Rect::from_center_size(area.center() + self.pan, size * scale);
            painter.image(tex.id(), image_area, unit_rect(), Color32::WHITE);
            self.mask_canvas(index, image_area, &response, &painter, ui.ctx());
            if cropping && self.preview_crop_source {
                self.crop_editor
                    .as_mut()
                    .unwrap()
                    .canvas(image_area, &response, &painter, navigating);
            }
            if self.tab == 3
                && self.effect_category == 2
                && let Some(bokeh) = self.place_effect
            {
                if let Some(p) = response.hover_pos().filter(|p| image_area.contains(*p)) {
                    painter.circle_stroke(p, 10.0, egui::Stroke::new(1.5_f32, Color32::WHITE));
                }
                if response.clicked()
                    && let Some(p) = response
                        .interact_pointer_pos()
                        .filter(|p| image_area.contains(*p))
                {
                    let recipe = &mut self.photos[index].recipe;
                    let old = recipe.clone();
                    let e = &mut recipe.phases[self.phase].grade.effects;
                    let x = (p.x - image_area.left()) * 2.0 / image_area.width() - 1.0;
                    let y = (p.y - image_area.top()) * 2.0 / image_area.height() - 1.0;
                    if bokeh {
                        e.bokeh_x = x;
                        e.bokeh_y = y;
                        if e.bokeh == 0.0 {
                            e.bokeh = 50.0;
                        }
                        if e.bokeh_size == 0.0 {
                            e.bokeh_size = 12.0;
                        }
                    } else {
                        e.light_x = x;
                        e.light_y = y;
                        if e.relight == 0.0 {
                            e.relight = 45.0;
                        }
                        if e.light_size == 0.0 {
                            e.light_size = 40.0;
                        }
                    }
                    self.place_effect = None;
                    self.edit(old, ui.ctx());
                }
            }
        }
        self.schedule(ui.ctx(), area.width().max(area.height()), true, cropping);
        if self.texture.is_none() || self.preview_failed || self.preview_pending {
            let empty = self.texture.is_none();
            let delay = Duration::from_millis(280);
            if empty || self.preview_failed || self.preview_at.elapsed() >= delay {
                preview_status(ui, &painter, area, empty, self.preview_failed);
            } else {
                ui.ctx()
                    .request_repaint_after(delay.saturating_sub(self.preview_at.elapsed()));
            }
        }
    }

    fn look_preview_controls(&mut self, ui: &mut egui::Ui, index: usize) {
        let Some(look) = &mut self.audition else {
            return;
        };
        let (apply, cancel) = ui
            .horizontal_wrapped(|ui| {
                ui.label(format!("Preview · {}", look.name));
                let label = ui.label("Strength");
                let strength = ui
                    .add(
                        egui::Slider::new(&mut look.amount, 0.0..=100.0)
                            .step_by(1.0)
                            .suffix("%"),
                    )
                    .labelled_by(label.id)
                    .on_hover_text("Preview the look at this strength before applying");
                if strength.changed() {
                    self.before = false;
                    self.history_preview = None;
                    self.refine_at = Some(Instant::now() + Duration::from_millis(140));
                }
                let apply = crate::theme::primary(ui, "Apply look").clicked();
                let cancel = ui.button("Cancel").clicked();
                (apply, cancel)
            })
            .inner;
        if apply {
            let recipe = &mut self.photos[index].recipe;
            let old = recipe.clone();
            recipe.phases[self.phase]
                .looks
                .push(self.audition.take().unwrap());
            self.before = false;
            self.edit(old, ui.ctx());
        } else if cancel {
            self.audition = None;
        }
    }

    fn frame_panel(&mut self, ui: &mut egui::Ui, index: usize) {
        section_title(ui, &self.icons, "zoom", "Preview zoom");
        ui.horizontal(|ui| {
            if icon_action(ui, &self.icons, "focus", "Fit").clicked() {
                self.zoom = 1.;
                self.pan = Vec2::ZERO;
            }
            ui.add(
                egui::Slider::new(&mut self.zoom, 1.0..=8.0)
                    .logarithmic(true)
                    .custom_formatter(|v, _| format!("{v:.1}×")),
            );
        });
        if self.zoom <= 1. {
            self.pan = Vec2::ZERO;
        }
        ui.weak("Ctrl or Space + wheel to zoom. Hold either to pan.");
        ui.separator();
        section_title(ui, &self.icons, "frame", "Crop & orient");
        let recipe = &mut self.photos[index].recipe;
        if let Some(editor) = &mut self.crop_editor {
            ui.weak("Draw on the photo. Drag an edge or corner to resize, or drag inside to move.");
            if ui.small_button("Draw new crop").clicked() {
                editor.draft = None;
                editor.drag = None;
            }
            let draft = editor.draft.filter(|_| editor.drag.is_none());
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(draft.is_some(), egui::Button::new("Apply crop"))
                    .clicked()
                {
                    recipe.crop = draft.filter(|crop| *crop != Crop::FULL);
                    recipe.ratio = 0.;
                    self.crop_editor = None;
                    self.zoom = 1.;
                    self.pan = Vec2::ZERO;
                }
                if ui.button("Cancel").clicked() {
                    self.crop_editor = None;
                }
            });
            return;
        }
        ui.horizontal_wrapped(|ui| {
            if icon_action(ui, &self.icons, "rotate", "Rotate 90°").clicked() {
                recipe.rotation = (recipe.rotation + 1) % 4;
                recipe.crop = recipe.crop.map(|crop| {
                    if recipe.flip {
                        crop.rotated().rotated().rotated()
                    } else {
                        crop.rotated()
                    }
                });
            }
            if icon_text_button(ui, &self.icons, "flip", "Flip", recipe.flip).clicked() {
                recipe.flip = !recipe.flip;
                recipe.crop = recipe.crop.map(Crop::flipped);
            }
        });
        if icon_text_button(ui, &self.icons, "frame", "Free crop", recipe.crop.is_some()).clicked()
        {
            self.before = false;
            self.history_preview = None;
            self.audition = None;
            if self.reference.is_some() || self.compare_with.is_some() || self.compare_original {
                self.reference = None;
                self.compare_with = None;
                self.compare_original = false;
            }
            self.crop_editor = Some(CropEditor {
                draft: recipe.crop,
                drag: None,
            });
            self.zoom = 1.;
            self.pan = Vec2::ZERO;
        }
        ui.horizontal_wrapped(|ui| {
            for (label, ratio) in [
                ("Original", 0.0),
                ("Square", 1.0),
                ("4:5", 0.8),
                ("3:2", 1.5),
                ("9:16", 9.0 / 16.0),
                ("16:9", 16.0 / 9.0),
            ] {
                if ui
                    .selectable_label(recipe.crop.is_none() && recipe.ratio == ratio, label)
                    .clicked()
                {
                    recipe.ratio = ratio;
                    recipe.crop = None;
                }
            }
        });
        ui.separator();
        section_title(ui, &self.icons, "photo", "Border");
        slider(ui, "White border", &mut recipe.border, 0., 15.);
    }

    fn export_controls(&mut self, ui: &mut egui::Ui) -> bool {
        let previous = (self.format, self.quality, self.export_edge);
        let mut changed = false;
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.format, Format::Jpeg, "JPEG");
            ui.selectable_value(&mut self.format, Format::Png16, "16-bit PNG");
            egui::ComboBox::from_id_salt("export resolution")
                .selected_text(if self.export_edge == 0 {
                    "Original size".into()
                } else {
                    format!("{} px", self.export_edge)
                })
                .show_ui(ui, |ui| {
                    for (size, label) in [
                        (0, "Original"),
                        (1080, "1080 px"),
                        (2048, "2048 px"),
                        (3840, "3840 px"),
                    ] {
                        ui.selectable_value(&mut self.export_edge, size, label);
                    }
                });
        });
        ui.horizontal(|ui| {
            ui.menu_button("Presets", |ui| {
                for p in &self.store.export_presets {
                    if ui.button(&p.name).clicked() {
                        self.format = if p.png { Format::Png16 } else { Format::Jpeg };
                        self.quality = p.quality;
                        self.export_edge = p.edge;
                        ui.close_menu();
                    }
                }
                if ui.button("Full-res delivery").clicked() {
                    self.format = Format::Jpeg;
                    self.quality = 100;
                    self.export_edge = 0;
                    ui.close_menu();
                }
                if ui.button("Instagram · 1080 px").clicked() {
                    self.format = Format::Jpeg;
                    self.quality = 92;
                    self.export_edge = 1080;
                    ui.close_menu();
                }
            });
            ui.add(
                egui::TextEdit::singleline(&mut self.preset_name)
                    .hint_text("Preset name")
                    .desired_width(125.0),
            );
            if ui.button("Save preset").clicked() && !self.preset_name.trim().is_empty() {
                let name = self.preset_name.trim().to_owned();
                self.store.export_presets.retain(|p| p.name != name);
                self.store.export_presets.push(library::ExportPreset {
                    name,
                    png: self.format == Format::Png16,
                    quality: self.quality,
                    edge: self.export_edge,
                });
                self.preset_name.clear();
                changed = true;
            }
        });
        if let Some(folder) = &self.store.export_folder {
            ui.weak(folder.display().to_string());
        }
        if ui.button("Choose output folder…").clicked()
            && let Some(folder) = rfd::FileDialog::new().pick_folder()
        {
            self.store.export_folder = Some(folder);
            changed = true;
        }
        if self.format == Format::Jpeg {
            ui.add(egui::Slider::new(&mut self.quality, 10..=100).text("JPEG quality"));
        }
        if previous != (self.format, self.quality, self.export_edge) {
            self.store.export_defaults = Some(library::ExportPreset {
                name: String::new(),
                png: self.format == Format::Png16,
                quality: self.quality,
                edge: self.export_edge,
            });
            changed = true;
        }
        changed
    }

    fn export_dialog(&mut self, ctx: &egui::Context) {
        let mut start = None;
        let mut changed = false;
        let mut open = self.show_export;
        egui::Window::new("Export queue")
            .open(&mut open)
            .resizable(true)
            .default_width(380.0)
            .show(ctx, |ui| {
                if let Some((stop, _)) = &self.export {
                    let done = self.export_done + self.export_failed;
                    ui.add(
                        egui::ProgressBar::new(done as f32 / self.export_total.max(1) as f32)
                            .text(format!("{done} / {} processed", self.export_total)),
                    );
                    if ui.button("Stop after current photo").clicked() {
                        stop.store(true, Ordering::Relaxed);
                    }
                    return;
                }
                changed |= self.export_controls(ui);
                egui::ScrollArea::vertical()
                    .max_height(180.0)
                    .show(ui, |ui| {
                        let mut remove = None;
                        for (i, photo) in self.store.queue.iter().enumerate() {
                            ui.horizontal(|ui| {
                                ui.label(&photo.name);
                                if let Some(error) = self.store.queue_failures.get(&photo.key) {
                                    ui.weak("Failed").on_hover_text(error);
                                }
                                if ui
                                    .small_button("×")
                                    .on_hover_text("Remove from queue")
                                    .clicked()
                                {
                                    remove = Some(i);
                                }
                            });
                        }
                        if let Some(i) = remove {
                            let photo = self.store.queue.remove(i);
                            self.store.queue_failures.remove(&photo.key);
                            changed = true;
                        }
                    });
                if ui
                    .add_enabled(
                        !self.store.queue.is_empty(),
                        egui::Button::new(format!("Export {} queued", self.store.queue.len())),
                    )
                    .clicked()
                {
                    start = Some((self.store.queue.clone(), true));
                }
                if !self.store.queue_failures.is_empty() && ui.button("Retry failed").clicked() {
                    start = Some((
                        self.store
                            .queue
                            .iter()
                            .filter(|p| self.store.queue_failures.contains_key(&p.key))
                            .cloned()
                            .collect(),
                        true,
                    ));
                }
                if ui
                    .add_enabled(
                        self.selected.is_some(),
                        egui::Button::new("Export current photo"),
                    )
                    .clicked()
                {
                    start = self.selected.map(|i| (vec![self.photos[i].clone()], false));
                }
            });
        self.show_export = open;
        if changed {
            self.save();
        }
        if let Some((photos, from_queue)) = start {
            let Some(dir) = self.store.export_folder.clone().or_else(|| {
                rfd::FileDialog::new()
                    .set_title("Choose an export folder")
                    .pick_folder()
            }) else {
                return;
            };
            if self.catalog_path.as_ref().is_some_and(|root| {
                dir.canonicalize()
                    .ok()
                    .zip(root.canonicalize().ok())
                    .is_some_and(|(dir, root)| dir.starts_with(root))
            }) {
                self.notice = "Choose an export folder outside the Lith library.".into();
                return;
            }
            self.store.export_folder = Some(dir.clone());
            self.save();
            let (tx, rx) = mpsc::channel();
            let stop = Arc::new(AtomicBool::new(false));
            self.export_total = photos.len();
            self.export_done = 0;
            self.export_failed = 0;
            self.export_from_queue = from_queue;
            worker::export(
                photos,
                dir,
                self.format,
                self.quality,
                self.export_edge,
                stop.clone(),
                tx,
                ctx.clone(),
                self.sources.clone(),
            );
            self.export = Some((stop, rx));
        }
    }

    fn shortcuts(&mut self, ctx: &egui::Context) {
        let key_event = ctx.input(|i| {
            i.events.iter().find_map(|event| match event {
                egui::Event::Key {
                    key,
                    modifiers,
                    pressed: true,
                    repeat: false,
                    ..
                } => Some((*key, *modifiers)),
                _ => None,
            })
        });
        if let Some(name) = self.shortcut_capture.clone() {
            if let Some((key, m)) = key_event {
                if key == Key::Escape {
                    self.shortcut_capture = None;
                    return;
                }
                let binding = binding_name(key, m.command, m.shift, m.alt);
                let conflict = REBINDABLE.iter().any(|&(other, k, c, s)| {
                    other != name
                        && self
                            .store
                            .bindings
                            .get(other)
                            .cloned()
                            .unwrap_or_else(|| binding_name(k, c, s, false))
                            == binding
                });
                let reserved = matches!(
                    key,
                    Key::F1
                        | Key::Escape
                        | Key::Tab
                        | Key::ArrowLeft
                        | Key::ArrowRight
                        | Key::Num1
                        | Key::Num2
                        | Key::Num3
                        | Key::Num4
                        | Key::Num5
                        | Key::Num6
                        | Key::Num7
                        | Key::Backspace
                        | Key::Plus
                        | Key::Equals
                        | Key::Minus
                        | Key::Questionmark
                ) || (m.alt && key == Key::Num0)
                    || (m.command
                        && (matches!(key, Key::C | Key::V | Key::S | Key::Z | Key::K)
                            || (m.shift && key == Key::F)));
                if conflict || reserved {
                    self.feedback("That shortcut is already in use");
                } else {
                    self.store.bindings.insert(name, binding);
                    self.shortcut_capture = None;
                    self.save();
                    self.feedback("Shortcut updated");
                }
            }
            return;
        }
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            if self.show_settings {
                self.show_settings = false;
                return;
            }
            if self.show_export {
                self.show_export = false;
                return;
            }
            if self.crop_editor.take().is_some() {
                return;
            }
            if self.history_preview.take().is_some()
                || self.reference.take().is_some()
                || std::mem::take(&mut self.survey)
            {
                return;
            }
            if self.compare_original || self.compare_with.is_some() {
                self.compare_original = false;
                self.compare_with = None;
                return;
            }
            if self.audition.take().is_some() || self.place_effect.take().is_some() {
                return;
            }
            if self.focus_view {
                self.focus_view = false;
                return;
            }
        }
        if ctx.wants_keyboard_input() {
            return;
        }
        if self.tab == 6 && ctx.input(|i| i.modifiers.is_none() && i.key_pressed(Key::O)) {
            self.mask_overlay = !self.mask_overlay;
            return;
        }
        let modifiers = ctx.input(|i| {
            i.events
                .iter()
                .find_map(|event| {
                    if let egui::Event::Key {
                        pressed: true,
                        modifiers,
                        ..
                    } = event
                    {
                        Some(*modifiers)
                    } else {
                        None
                    }
                })
                .unwrap_or(i.modifiers)
        });
        let (command, shift, alt) = (modifiers.command, modifiers.shift, modifiers.alt);
        let pressed = |key| ctx.input(|i| i.key_pressed(key));
        if pressed(Key::F1) || (!command && pressed(Key::Questionmark)) {
            self.show_settings = !self.show_settings || self.settings_tab != SettingsTab::Shortcuts;
            self.settings_tab = SettingsTab::Shortcuts;
            return;
        }
        if self.show_settings {
            return;
        }
        if let Some((key, m)) = key_event {
            let binding = binding_name(key, m.command, m.shift, m.alt);
            let action = REBINDABLE
                .iter()
                .find(|&&(name, k, c, s)| {
                    self.store
                        .bindings
                        .get(name)
                        .cloned()
                        .unwrap_or_else(|| binding_name(k, c, s, false))
                        == binding
                })
                .map(|row| row.0);
            if let Some(action) = action {
                self.run_binding(action, ctx);
                return;
            }
        }
        if command {
            if pressed(Key::S) {
                if self.selected.is_some() {
                    self.save();
                    self.feedback("Saved edits");
                }
            }
            if pressed(Key::Backspace) {
                self.phase_action(PhaseAction::Remove, ctx);
            }
            if shift && pressed(Key::F) {
                self.focus_view = false;
                self.gallery_focus = true;
                self.gallery_open = true;
            }
            if shift && pressed(Key::K) {
                if let Some(i) = self.selected {
                    self.virtual_copy(i);
                }
            }
        } else if alt {
            if pressed(Key::ArrowLeft) {
                self.phase_action(PhaseAction::Earlier, ctx);
            }
            if pressed(Key::ArrowRight) {
                self.phase_action(PhaseAction::Later, ctx);
            }
            if let Some(i) = self.selected
                && let Some(n) = [
                    Key::Num0,
                    Key::Num1,
                    Key::Num2,
                    Key::Num3,
                    Key::Num4,
                    Key::Num5,
                ]
                .into_iter()
                .position(pressed)
            {
                self.store
                    .ratings
                    .insert(self.photos[i].key.clone(), n as u8);
                self.save();
                self.feedback(if n == 0 {
                    "Cleared rating".into()
                } else {
                    format!("Rated {n} out of 5")
                });
            }
            return;
        } else {
            if pressed(Key::Tab) {
                self.focus_view = !self.focus_view;
            }
            if pressed(Key::Plus) || pressed(Key::Equals) {
                self.zoom = (self.zoom * 1.25).min(8.0);
            }
            if pressed(Key::Minus) {
                self.zoom = (self.zoom / 1.25).max(1.0);
                if self.zoom == 1.0 {
                    self.pan = Vec2::ZERO;
                }
            }
        }
        let (copy, paste, whole) = ctx.input(|input| {
            let copy = input.events.iter().any(|e| matches!(e, egui::Event::Copy))
                || (input.modifiers.command && input.key_pressed(Key::C));
            let paste = input
                .events
                .iter()
                .any(|e| matches!(e,egui::Event::Paste(text) if text==EDIT_CLIPBOARD_TAG))
                || (input.modifiers.command && input.key_pressed(Key::V));
            (copy, paste, input.modifiers.shift)
        });
        if copy && let Some(index) = self.selected {
            self.copy_settings(index, whole || shift, ctx);
        }
        if paste && !shift {
            self.paste_settings(ctx);
        }
        let requested = ctx.input(|input| {
            [
                Key::Num1,
                Key::Num2,
                Key::Num3,
                Key::Num4,
                Key::Num5,
                Key::Num6,
                Key::Num7,
            ]
            .into_iter()
            .position(|key| input.key_pressed(key))
            .map(|i| (i, command))
        });
        if let Some((i, false)) = requested {
            self.tab = i;
            self.feedback(TOOLS[i].1);
        }
        if let Some((i, true)) = requested {
            if let Some(index) = self.selected {
                if i < self.photos[index].recipe.phases.len() {
                    self.phase = i;
                    self.phase_selection.clear();
                    self.phase_selection.insert(i);
                    self.audition = None;
                    let name = self.photos[index].recipe.phases[i].name.clone();
                    self.feedback(format!("Editing {name}"));
                } else {
                    self.add_phase(ctx);
                }
            }
        }
        if command && pressed(Key::Z) {
            self.history(shift);
        }
        let direction = ctx.input(|i| {
            if i.key_pressed(Key::ArrowLeft) {
                -1
            } else if i.key_pressed(Key::ArrowRight) {
                1
            } else {
                0
            }
        });
        if direction != 0 && !command {
            let visible = self.visible();
            let next = visible
                .iter()
                .position(|i| Some(*i) == self.selected)
                .map_or(0, |p| p.saturating_add_signed(direction));
            if let Some(&index) = visible.get(next) {
                if Some(index) != self.selected {
                    self.select(index);
                }
            }
        }
    }

    fn run_binding(&mut self, name: &str, ctx: &egui::Context) {
        match name {
            "Before / after" => {
                self.before = !self.before;
                self.feedback(if self.before {
                    "Showing original"
                } else {
                    "Showing edited photo"
                });
            }
            "Max detail" => {
                self.maximum_preview = !self.maximum_preview;
                self.feedback(if self.maximum_preview {
                    "Max detail on"
                } else {
                    "Max detail off"
                });
            }
            "Masks" => {
                self.tab = 6;
                self.focus_view = false;
            }
            "Looks" => {
                self.tab = 5;
                self.focus_view = false;
            }
            "Favorite" => {
                if let Some(i) = self.selected {
                    self.photos[i].favorite = !self.photos[i].favorite;
                    self.save();
                    self.feedback(if self.photos[i].favorite {
                        "Added to favorites"
                    } else {
                        "Removed from favorites"
                    });
                }
            }
            "Rename phase" => self.phase_action(PhaseAction::Rename, ctx),
            "Add phase" => self.add_phase(ctx),
            "Bypass phase" => self.phase_action(PhaseAction::Bypass, ctx),
            "Duplicate phase" => self.phase_action(PhaseAction::Duplicate, ctx),
            "Photo focus" => self.focus_view = !self.focus_view,
            "Import photos" => self.open_photos(),
            "Add to export queue" => self.add_to_queue(),
            "Open export queue" => self.show_export = true,
            "Fit photo" => {
                self.zoom = 1.0;
                self.pan = Vec2::ZERO;
            }
            _ => {}
        }
    }
}

impl eframe::App for Studio {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.poll_installed_session(ctx);
        self.drain(ctx);
        self.shortcuts(ctx);
        if self.tab != 4 || self.selected.is_none() {
            self.crop_editor = None;
        }
        if !ctx.input(|i| i.pointer.primary_down()) {
            if let Some(old) = self.mask_drag_old.take() {
                self.mask_drag_shape = None;
                self.mask_handle = 0;
                if self.selected.is_some_and(|i| self.photos[i].recipe != old) {
                    self.edit(old, ctx);
                }
            }
            self.settle_history();
        }
        if let Some(at) = self.save_at {
            if Instant::now() >= at {
                self.save();
            } else {
                ctx.request_repaint_after(at.saturating_duration_since(Instant::now()));
            }
        }
        let drops = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect::<Vec<_>>()
        });
        if !drops.is_empty() {
            self.import(drops);
        }
        egui::TopBottomPanel::top("toolbar")
            .frame(crate::theme::panel(ctx, 14, 8))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if let Some(logo) = self.icons.get("logo") {
                        ui.image((logo.id(), Vec2::splat(35.0)));
                    }
                    ui.label(RichText::new("Lith").font(crate::theme::display(34.0)));
                    ui.separator();
                    let project = self.project.clone();
                    let mut next = project.clone();
                    let mut manage = false;
                    egui::ComboBox::from_id_salt("project switcher")
                        .width(125.0)
                        .selected_text(project.chars().take(20).collect::<String>())
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut next, "All projects".into(), "All projects");
                            for name in self.project_names() {
                                ui.selectable_value(&mut next, name.clone(), name);
                            }
                            ui.separator();
                            if ui.button("Manage projects…").clicked() {
                                manage = true;
                                ui.close_menu();
                            }
                        });
                    self.choose_project(next);
                    if manage {
                        self.settings_tab = SettingsTab::Projects;
                        self.show_settings = true;
                    }
                    if ui.selectable_label(self.gallery_open, "Gallery").clicked() {
                        self.gallery_open = !self.gallery_open;
                    }
                    let reviewing =
                        self.compare_original || self.compare_with.is_some() || self.survey;
                    if ui.selectable_label(!reviewing, "Edit").clicked() {
                        self.compare_original = false;
                        self.compare_with = None;
                        self.survey = false;
                        self.reference = None;
                    }
                    ui.menu_button("Review", |ui| {
                        if ui
                            .add_enabled(
                                self.selected.is_some(),
                                egui::Button::new("Before / after"),
                            )
                            .clicked()
                            && let Some(index) = self.selected
                        {
                            self.survey = false;
                            self.reference = None;
                            self.compare_with = None;
                            self.compare_original = true;
                            self.refresh_comparison(index, true, ctx);
                            ui.close_menu();
                        }
                        if ui
                            .add_enabled(
                                self.selected.is_some(),
                                egui::Button::new("Pin current photo"),
                            )
                            .clicked()
                            && let Some(index) = self.selected
                        {
                            self.pin_reference(index, ctx);
                            ui.close_menu();
                        }
                        if ui.button("Survey selection").clicked() {
                            self.start_survey();
                            ui.close_menu();
                        }
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let export = if self.store.queue.is_empty() {
                            "Export".into()
                        } else {
                            format!("Export · {}", self.store.queue.len())
                        };
                        if crate::theme::primary(ui, export).clicked() {
                            self.show_export = true;
                        }
                        if icon_button(ui, &self.icons, "settings", "Settings").clicked() {
                            self.show_settings = !self.show_settings;
                        }
                        if ui.button("Import").on_hover_text("Import photos").clicked() {
                            self.open_photos();
                        }
                        if ui.available_width() > 145.0
                            && ui
                                .add_enabled(
                                    self.selected.is_some(),
                                    egui::Button::new("Add to queue"),
                                )
                                .clicked()
                        {
                            self.add_to_queue();
                        }
                        if ui.available_width() > 45.0
                            && icon_button(ui, &self.icons, "focus", "Toggle focus view").clicked()
                        {
                            self.focus_view = !self.focus_view;
                        }
                    });
                });
            });
        if self.export.is_some() || !self.notice.is_empty() {
            egui::TopBottomPanel::bottom("status")
                .frame(crate::theme::panel(ctx, 12, 3))
                .show(ctx, |ui| {
                    let status = if self.export.is_some() {
                        format!(
                            "Exporting · {} / {}",
                            self.export_done + self.export_failed,
                            self.export_total
                        )
                    } else {
                        self.notice.clone()
                    };
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(status)
                                .color(crate::theme::secondary(ui.visuals()))
                                .size(12.0),
                        );
                        if self.export.is_none()
                            && ui
                                .small_button("×")
                                .on_hover_text("Dismiss status")
                                .clicked()
                        {
                            self.notice.clear();
                        }
                    });
                });
        }
        let reviewing = self.compare_original || self.compare_with.is_some() || self.survey;
        if !self.focus_view && self.gallery_open {
            egui::SidePanel::left("studio gallery")
                .resizable(true)
                .default_width(202.0)
                .width_range(185.0..=385.0)
                .frame(crate::theme::panel(ctx, 12, 12))
                .show(ctx, |ui| self.gallery(ui));
        }
        if !self.focus_view {
            egui::TopBottomPanel::bottom("compact photo strip")
                .frame(crate::theme::panel(ctx, 10, 4))
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        if ui.selectable_label(self.phases_open, "Phases").clicked() {
                            self.phases_open = !self.phases_open;
                        }
                        if self.selected.is_some() {
                            ui.menu_button("Batch", |ui| {
                                if ui.button("Sync edits…").clicked() {
                                    self.batch_open = true;
                                    ui.close_menu();
                                }
                                if ui.button("Match exposure…").clicked() {
                                    self.exposure_open = true;
                                    ui.close_menu();
                                }
                            });
                        }
                        self.filmstrip(ui);
                    });
                });
        }
        if !self.focus_view && !reviewing {
            egui::SidePanel::right("studio develop")
                .resizable(true)
                .default_width(288.0)
                .width_range(250.0..=435.0)
                .frame(crate::theme::panel(ctx, 14, 12))
                .show(ctx, |ui| self.develop(ui));
            if self.phases_open {
                egui::TopBottomPanel::bottom("phases panel")
                    .frame(crate::theme::panel(ctx, 12, 8))
                    .show(ctx, |ui| self.phases(ui));
            }
        }
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(ctx.style().visuals.extreme_bg_color)
                    .inner_margin(egui::Margin::same(6)),
            )
            .show(ctx, |ui| {
                if self.survey {
                    self.survey_view(ui);
                } else if (self.reference.is_some()
                    || self.compare_original
                    || self.compare_with.is_some())
                    && self.selected.is_some()
                {
                    self.compare_canvas(ui);
                } else {
                    self.canvas(ui);
                }
            });
        if self.batch_open {
            self.batch_dialog(ctx);
        }
        if self.exposure_open {
            self.match_dialog(ctx);
        }
        if self.collection_open {
            self.collections_dialog(ctx);
        }
        if self.show_export {
            self.export_dialog(ctx);
        }
        if self.show_settings {
            self.settings(ctx);
        }
        self.show_feedback(ctx);
    }
}

impl Drop for Studio {
    fn drop(&mut self) {
        if self.save_at.is_some() {
            self.save();
        }
    }
}

fn midpoint(a: Point, b: Point) -> Point {
    Point {
        x: (a.x + b.x) * 0.5,
        y: (a.y + b.y) * 0.5,
    }
}

fn radial_tip(
    shape: &Mask,
    area: egui::Rect,
    project: impl Fn(Point) -> egui::Pos2,
) -> Option<egui::Pos2> {
    if shape.kind != Kind::Radial {
        return None;
    }
    let (a, b) = shape.start.zip(shape.end)?;
    let (sin, cos) = shape.angle.to_radians().sin_cos();
    let x = (b.x - a.x) * area.width();
    let y = (b.y - a.y) * area.height();
    Some(project(a) + Vec2::new(x * cos - y * sin, x * sin + y * cos))
}

fn phase_connector(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(13.0, 20.0), egui::Sense::hover());
    let a = egui::pos2(rect.left(), rect.center().y);
    let b = egui::pos2(rect.right() - 1.0, rect.center().y);
    let stroke = egui::Stroke::new(1.25_f32, crate::theme::secondary(ui.visuals()));
    for segment in [
        [a, b],
        [b - Vec2::new(4.0, 3.0), b],
        [b - Vec2::new(4.0, -3.0), b],
    ] {
        ui.painter().line_segment(segment, stroke);
    }
}

fn studio_icons(ctx: &egui::Context, light: bool) -> HashMap<&'static str, TextureHandle> {
    let mut icons: HashMap<_, _> = TOOLS
        .iter()
        .copied()
        .chain([
            ("gallery", "", [124, 175, 247]),
            ("nodes", "", [110, 203, 178]),
            ("plus", "", [169, 205, 140]),
            ("undo", "", [140, 170, 213]),
            ("redo", "", [140, 170, 213]),
            ("settings", "", [230, 192, 136]),
            ("focus", "", [168, 164, 154]),
            ("reset", "", [229, 153, 117]),
            ("zoom", "", [124, 175, 247]),
            ("rotate", "", [229, 153, 117]),
            ("flip", "", [180, 152, 240]),
            ("photo", "", [124, 175, 247]),
            ("curve", "", [239, 172, 91]),
            ("brush", "", [110, 203, 178]),
            ("gradient", "", [124, 175, 247]),
            ("radial", "", [180, 152, 240]),
            ("sample", "", [239, 172, 91]),
            ("overlay", "", [232, 133, 168]),
            ("invert", "", [180, 152, 240]),
            ("power", "", [110, 203, 178]),
            ("erase", "", [229, 153, 117]),
            ("trash", "", [232, 133, 168]),
            ("prism", "", [180, 152, 240]),
            ("grain", "", [180, 152, 240]),
            ("motion", "", [124, 175, 247]),
            ("lens", "", [124, 175, 247]),
            ("bokeh", "", [180, 152, 240]),
            ("double", "", [180, 152, 240]),
        ])
        .filter_map(|(key, _, dark)| {
            Some((
                key,
                assets::icon(ctx, key, crate::theme::icon_tint(key, dark, light))?,
            ))
        })
        .collect();
    if let Ok(logo) = image::load_from_memory(include_bytes!("../../build/icon.png")) {
        icons.insert(
            "logo",
            texture(ctx, "Lith brand", logo.thumbnail(80, 80).into_rgba8()),
        );
    }
    icons
}

fn icon_button(
    ui: &mut egui::Ui,
    icons: &HashMap<&str, TextureHandle>,
    key: &str,
    label: &str,
) -> egui::Response {
    let button = icons.get(key).map_or_else(
        || egui::Button::new(label),
        |icon| egui::Button::image((icon.id(), Vec2::splat(16.0))),
    );
    ui.add(button).on_hover_text(label)
}

pub(crate) fn slider(ui: &mut egui::Ui, label: &str, value: &mut f32, min: f32, max: f32) {
    ui.push_id(label, |ui| {
        let step = if max <= 4.0 { 0.01 } else { 1.0 };
        let neutral = 0.0_f32.clamp(min, max);
        let label_id = ui
            .horizontal(|ui| {
                let id = ui.label(label).id;
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add_enabled(*value != neutral, egui::Button::new("↺").small())
                        .on_hover_text(format!("Reset {label}"))
                        .clicked()
                    {
                        *value = neutral;
                    }
                    ui.add_sized(
                        [62.0, 20.0],
                        egui::DragValue::new(value)
                            .range(min..=max)
                            .clamp_existing_to_range(false)
                            .speed(step)
                            .fixed_decimals(if step < 1.0 { 2 } else { 0 }),
                    )
                    .on_hover_text("Click to enter a value");
                });
                id
            })
            .inner;
        ui.scope(|ui| {
            ui.spacing_mut().slider_width = (ui.available_width() - 2.0).max(1.0);
            ui.spacing_mut().interact_size.y = 13.0;
            let response = ui
                .add(
                    egui::Slider::new(value, min..=max)
                        .show_value(false)
                        .clamping(egui::SliderClamping::Edits)
                        .step_by(step),
                )
                .labelled_by(label_id);
            if response.double_clicked() {
                *value = neutral;
            }
        });
    });
}

impl CropEditor {
    fn canvas(
        &mut self,
        area: egui::Rect,
        response: &egui::Response,
        painter: &egui::Painter,
        navigating: bool,
    ) {
        let screen = |crop: Crop| {
            egui::Rect::from_min_max(
                area.min + Vec2::new(crop.left, crop.top) * area.size(),
                area.min + Vec2::new(crop.right, crop.bottom) * area.size(),
            )
        };
        let normalize =
            |p: egui::Pos2| ((p - area.min) / area.size()).clamp(Vec2::ZERO, Vec2::splat(1.));
        let handle_at = |p: egui::Pos2, crop: Crop| {
            let rect = screen(crop);
            let axis = |v: f32, low: f32, high: f32| -> i8 {
                if (v - low).abs() <= 9. && (v - low).abs() <= (v - high).abs() {
                    -1
                } else if (v - high).abs() <= 9. {
                    1
                } else {
                    0
                }
            };
            if rect.expand(9.).contains(p) {
                let x = axis(p.x, rect.left(), rect.right());
                let y = axis(p.y, rect.top(), rect.bottom());
                if x != 0 || y != 0 {
                    return CropHandle::Resize(x, y);
                }
                if rect.contains(p) {
                    return CropHandle::Move;
                }
            }
            CropHandle::Draw
        };
        if !navigating
            && response.drag_started()
            && let Some(start) = response.ctx.input(|i| i.pointer.press_origin())
            && area.expand(9.).contains(start)
        {
            let handle = self
                .draft
                .map_or(CropHandle::Draw, |crop| handle_at(start, crop));
            self.drag = Some((start, self.draft.unwrap_or(Crop::FULL), handle));
        }
        if let Some((start, original, handle)) = self.drag {
            if let Some(pos) = response.interact_pointer_pos() {
                let origin = normalize(start);
                let current = normalize(pos);
                let delta = current - origin;
                let mut crop = original;
                let min =
                    (Vec2::splat(8.) / area.size()).clamp(Vec2::splat(0.005), Vec2::splat(0.2));
                match handle {
                    CropHandle::Draw => {
                        if delta.x.abs() >= min.x && delta.y.abs() >= min.y {
                            crop = Crop {
                                left: origin.x.min(current.x),
                                right: origin.x.max(current.x),
                                top: origin.y.min(current.y),
                                bottom: origin.y.max(current.y),
                            };
                            self.draft = Some(crop);
                        }
                    }
                    CropHandle::Move => {
                        let x = delta.x.clamp(-crop.left, (1. - crop.right).max(-crop.left));
                        let y = delta.y.clamp(-crop.top, (1. - crop.bottom).max(-crop.top));
                        crop.left += x;
                        crop.right += x;
                        crop.top += y;
                        crop.bottom += y;
                        self.draft = Some(crop);
                    }
                    CropHandle::Resize(x, y) => {
                        if x < 0 {
                            crop.left =
                                (crop.left + delta.x).clamp(0., (crop.right - min.x).max(0.));
                        }
                        if x > 0 {
                            crop.right =
                                (crop.right + delta.x).clamp((crop.left + min.x).min(1.), 1.);
                        }
                        if y < 0 {
                            crop.top =
                                (crop.top + delta.y).clamp(0., (crop.bottom - min.y).max(0.));
                        }
                        if y > 0 {
                            crop.bottom =
                                (crop.bottom + delta.y).clamp((crop.top + min.y).min(1.), 1.);
                        }
                        self.draft = Some(crop);
                    }
                }
            }
            if !response.ctx.input(|i| i.pointer.primary_down()) {
                self.drag = None;
            }
        }
        if !navigating
            && let Some(pos) = response
                .hover_pos()
                .filter(|pos| area.expand(9.).contains(*pos))
        {
            let cursor = match self
                .draft
                .map_or(CropHandle::Draw, |crop| handle_at(pos, crop))
            {
                CropHandle::Move => egui::CursorIcon::Move,
                CropHandle::Resize(0, _) => egui::CursorIcon::ResizeVertical,
                CropHandle::Resize(_, 0) => egui::CursorIcon::ResizeHorizontal,
                CropHandle::Resize(x, y) if x == y => egui::CursorIcon::ResizeNwSe,
                CropHandle::Resize(_, _) => egui::CursorIcon::ResizeNeSw,
                CropHandle::Draw => egui::CursorIcon::Crosshair,
            };
            response.ctx.set_cursor_icon(cursor);
        }
        let Some(crop) = self.draft else {
            return;
        };
        let rect = screen(crop);
        for margin in [
            egui::Rect::from_min_max(area.min, egui::pos2(area.right(), rect.top())),
            egui::Rect::from_min_max(egui::pos2(area.left(), rect.bottom()), area.max),
            egui::Rect::from_min_max(
                egui::pos2(area.left(), rect.top()),
                egui::pos2(rect.left(), rect.bottom()),
            ),
            egui::Rect::from_min_max(
                egui::pos2(rect.right(), rect.top()),
                egui::pos2(area.right(), rect.bottom()),
            ),
        ] {
            painter.rect_filled(margin, 0., Color32::from_black_alpha(145));
        }
        let white = egui::Stroke::new(1.5_f32, Color32::WHITE);
        painter.rect_stroke(rect, 0., white, egui::StrokeKind::Middle);
        let grid = egui::Stroke::new(1.0_f32, Color32::from_white_alpha(100));
        for fraction in [1. / 3., 2. / 3.] {
            let x = rect.left() + rect.width() * fraction;
            let y = rect.top() + rect.height() * fraction;
            painter.line_segment(
                [egui::pos2(x, rect.top()), egui::pos2(x, rect.bottom())],
                grid,
            );
            painter.line_segment(
                [egui::pos2(rect.left(), y), egui::pos2(rect.right(), y)],
                grid,
            );
        }
        for pos in [
            rect.left_top(),
            rect.right_top(),
            rect.left_bottom(),
            rect.right_bottom(),
            rect.center_top(),
            rect.center_bottom(),
            rect.left_center(),
            rect.right_center(),
        ] {
            let handle = egui::Rect::from_center_size(pos, Vec2::splat(8.));
            painter.rect(
                handle,
                2.,
                Color32::WHITE,
                egui::Stroke::new(1.0_f32, Color32::BLACK),
                egui::StrokeKind::Outside,
            );
        }
    }
}

fn preview_status(
    ui: &egui::Ui,
    painter: &egui::Painter,
    area: egui::Rect,
    empty: bool,
    failed: bool,
) {
    let message = if failed {
        "Preview unavailable"
    } else if empty {
        "Loading preview"
    } else {
        "Refining preview"
    };
    let color = ui.visuals().text_color();
    let text = painter.layout_no_wrap(message.into(), egui::FontId::proportional(13.), color);
    let width = text.size().x + if failed { 24. } else { 49. };
    let center = if empty {
        area.center()
    } else {
        area.right_bottom() - Vec2::new(width / 2. + 14., 29.)
    };
    let chip = egui::Rect::from_center_size(center, Vec2::new(width, 32.));
    painter.rect(
        chip,
        8.,
        ui.visuals().panel_fill,
        ui.visuals().window_stroke,
        egui::StrokeKind::Inside,
    );
    if !failed {
        egui::Spinner::new()
            .color(ui.visuals().hyperlink_color)
            .paint_at(
                ui,
                egui::Rect::from_center_size(
                    chip.left_center() + Vec2::new(17., 0.),
                    Vec2::splat(14.),
                ),
            );
    }
    painter.galley(
        egui::pos2(
            chip.left() + if failed { 12. } else { 33. },
            center.y - text.size().y / 2.,
        ),
        text,
        color,
    );
}

pub(crate) fn section_title(
    ui: &mut egui::Ui,
    icons: &HashMap<&str, TextureHandle>,
    icon: &str,
    title: &str,
) {
    ui.horizontal(|ui| {
        if let Some(mark) = icons.get(icon) {
            ui.image((mark.id(), Vec2::splat(15.)));
        }
        ui.strong(title);
    });
}

pub(crate) fn develop_section(
    ui: &mut egui::Ui,
    icons: &HashMap<&str, TextureHandle>,
    key: &str,
    title: &str,
    open: bool,
    contents: impl FnOnce(&mut egui::Ui),
) {
    let id = ui.make_persistent_id(title);
    let mut state =
        egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, open);
    if icon_text_button(
        ui,
        icons,
        key,
        &format!("{}  {title}", if state.is_open() { "−" } else { "+" }),
        state.is_open(),
    )
    .clicked()
    {
        state.toggle(ui);
        state.store(ui.ctx());
    }
    state.show_body_unindented(ui, contents);
}

fn icon_text_button(
    ui: &mut egui::Ui,
    icons: &HashMap<&str, TextureHandle>,
    key: &str,
    label: &str,
    selected: bool,
) -> egui::Response {
    let button = icons.get(key).map_or_else(
        || egui::Button::new(label),
        |icon| egui::Button::image_and_text((icon.id(), Vec2::splat(14.)), label),
    );
    ui.add(button.selected(selected))
}

fn icon_action(
    ui: &mut egui::Ui,
    icons: &HashMap<&str, TextureHandle>,
    key: &str,
    label: &str,
) -> egui::Response {
    icon_text_button(ui, icons, key, label, false)
}

fn mask_icon(kind: Kind) -> &'static str {
    match kind {
        Kind::Brush => "brush",
        Kind::Linear => "gradient",
        Kind::Radial => "radial",
        Kind::Color => "sample",
    }
}

fn mask_card(ui: &mut egui::Ui, active: bool, contents: impl FnOnce(&mut egui::Ui)) {
    let v = ui.visuals();
    egui::Frame::new()
        .fill(if active {
            v.selection.bg_fill.gamma_multiply(0.27)
        } else {
            v.faint_bg_color
        })
        .stroke(if active {
            v.selection.stroke
        } else {
            v.window_stroke
        })
        .corner_radius(9)
        .inner_margin(8)
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            contents(ui);
        });
}

fn mask_row(
    ui: &mut egui::Ui,
    icons: &HashMap<&str, TextureHandle>,
    kind: Kind,
    label: &str,
    state: &str,
    active: bool,
) -> bool {
    let text = if state.is_empty() {
        label.to_owned()
    } else {
        format!("{label}  ·  {state}")
    };
    let button = icons.get(mask_icon(kind)).map_or_else(
        || egui::Button::new(&text),
        |icon| egui::Button::image_and_text((icon.id(), Vec2::splat(15.)), &text),
    );
    let v = ui.visuals();
    ui.add_sized(
        [ui.available_width(), 29.],
        button
            .truncate()
            .stroke(if active {
                v.selection.stroke
            } else {
                v.window_stroke
            })
            .selected(active),
    )
    .on_hover_text(text)
    .clicked()
}

fn unit_rect() -> egui::Rect {
    egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0))
}

fn texture(ctx: &egui::Context, name: &str, buffer: image::RgbaImage) -> TextureHandle {
    let size = [buffer.width() as usize, buffer.height() as usize];
    ctx.load_texture(
        name,
        ColorImage::from_rgba_unmultiplied(size, buffer.as_raw()),
        egui::TextureOptions::LINEAR,
    )
}
