use crate::{
    engine,
    library::Photo,
    source_cache::{SourceCache, SourceKey},
};
use eframe::egui;
use image::{DynamicImage, ImageFormat, RgbaImage, codecs::jpeg::JpegEncoder};
use std::{
    io::{Cursor, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{self, Receiver, Sender},
    },
};

pub fn match_exposure(
    ctx: egui::Context,
    sources: Arc<SourceCache>,
    reference: Photo,
    targets: Vec<Photo>,
    send: Sender<Result<Vec<(Photo, f32)>, String>>,
) {
    std::thread::spawn(move || {
        let meter = |photo: &Photo| -> engine::anyhow_result::Result<f32> {
            let key = SourceKey::read(&photo.path, photo.recipe.raw)?;
            let source = sources.get(&key, 384)?;
            let pixels = engine::display(&source, &photo.recipe, false);
            let mut samples: Vec<_> = pixels
                .pixels()
                .step_by(7)
                .filter(|p| p[3] > 127)
                .map(|p| {
                    (0.2126 * f32::from(p[0]) + 0.7152 * f32::from(p[1]) + 0.0722 * f32::from(p[2]))
                        / 255.0
                })
                .collect();
            if samples.is_empty() {
                return Err("The photo has no visible pixels".into());
            }
            samples.sort_unstable_by(f32::total_cmp);
            let low = samples.len() / 10;
            let middle = &samples[low..samples.len() - low];
            Ok((middle.iter().sum::<f32>() / middle.len() as f32).max(0.03))
        };
        let result = meter(&reference)
            .map_err(|e| format!("{}: {e}", reference.name))
            .and_then(|level| {
                targets
                    .into_iter()
                    .map(|photo| {
                        let sample = meter(&photo).map_err(|e| format!("{}: {e}", photo.name))?;
                        let ev = ((level / sample).log2() * 100.0).round() * 0.01;
                        Ok((photo, ev.clamp(-2.0, 2.0)))
                    })
                    .collect()
            });
        let _ = send.send(result);
        ctx.request_repaint();
    });
}

#[derive(Default)]
pub struct ExportTiming {
    pub decode: std::time::Duration,
    pub render: std::time::Duration,
    pub encode: std::time::Duration,
    pub write: std::time::Duration,
}

#[derive(Default)]
pub struct PreviewJob {
    pub id: u64,
    pub path: PathBuf,
    pub recipe: engine::Recipe,
    pub edge: u32,
    pub before: bool,
    pub quick_first: bool,
    pub overlay: Option<crate::masking::Mask>,
}

pub type PreviewResult = (u64, bool, Result<RgbaImage, String>);

#[derive(Default)]
struct Inbox {
    next: Option<PreviewJob>,
    closed: bool,
}

pub struct PreviewWorker(Arc<(Mutex<Inbox>, Condvar)>, Arc<AtomicU64>);

impl PreviewWorker {
    pub fn start(ctx: egui::Context, sources: Arc<SourceCache>) -> (Self, Receiver<PreviewResult>) {
        let (send, receive) = mpsc::channel();
        let inbox = Arc::new((Mutex::new(Inbox::default()), Condvar::new()));
        let shared = inbox.clone();
        let latest = Arc::new(AtomicU64::new(0));
        let current = latest.clone();
        std::thread::spawn(move || {
            let mut tier_cache = [None, None];
            loop {
                let job = {
                    let (lock, wake) = &*shared;
                    let mut state = wake
                        .wait_while(lock.lock().unwrap(), |s| s.next.is_none() && !s.closed)
                        .unwrap();
                    if state.closed {
                        break;
                    }
                    state.next.take().unwrap()
                };
                let stale = || current.load(Ordering::Relaxed) != job.id;
                let output = (|| {
                    let key =
                        SourceKey::read(&job.path, job.recipe.raw).map_err(|e| e.to_string())?;
                    if let Some(mask) = &job.overlay {
                        let source = sources
                            .get(&key, job.edge)
                            .map_err(|e| e.to_string())?
                            .to_rgba8();
                        let (w, h) = (source.width() as usize, source.height() as usize);
                        let Some(coverage) = crate::masking::Coverage::new(mask, w, h, &stale)
                        else {
                            return Ok(None);
                        };
                        let mut image = RgbaImage::new(w as u32, h as u32);
                        for (i, (pixel, rgba)) in
                            image.pixels_mut().zip(source.pixels()).enumerate()
                        {
                            if i % w.max(1) == 0 && stale() {
                                return Ok(None);
                            }
                            let alpha =
                                coverage.weight(i, w, h, rgba.0.map(|v| f32::from(v) / 255.0));
                            *pixel = image::Rgba([255, 75, 135, (alpha * 112.0).round() as u8]);
                        }
                        return Ok(Some(image));
                    }
                    if job.quick_first && job.edge > 720 {
                        let proxy = sources.get(&key, 720).map_err(|e| e.to_string())?;
                        if let Some(image) = engine::preview(
                            &proxy,
                            &job.recipe,
                            job.before,
                            &mut engine::PreviewScratch::default(),
                            stale,
                        ) {
                            let _ = send.send((job.id, false, Ok(image)));
                            ctx.request_repaint();
                        }
                    }
                    if stale() {
                        return Ok(None);
                    }
                    let input = sources.get(&key, job.edge).map_err(|e| e.to_string())?;
                    let tier = &mut tier_cache[usize::from(job.edge > 720)];
                    if tier
                        .as_ref()
                        .is_none_or(|(previous, _)| previous != &(key.clone(), job.edge))
                    {
                        *tier = Some(((key, job.edge), engine::PreviewScratch::default()));
                    }
                    let (_, scratch) = tier.as_mut().unwrap();
                    Ok(engine::preview(
                        &input,
                        &job.recipe,
                        job.before,
                        scratch,
                        stale,
                    ))
                })();
                let output = match output {
                    Ok(Some(image)) => Ok(image),
                    Ok(None) => continue,
                    Err(error) => Err(error),
                };
                if stale() {
                    continue;
                }
                if send.send((job.id, true, output)).is_err() {
                    break;
                }
                ctx.request_repaint();
            }
        });
        (Self(inbox, latest), receive)
    }

    pub fn submit(&self, job: PreviewJob) {
        let (mutex, wake) = &*self.0;
        self.1.store(job.id, Ordering::Relaxed);
        mutex.lock().unwrap().next = Some(job);
        wake.notify_one();
    }

    pub fn invalidate(&self, id: u64) {
        let (mutex, _) = &*self.0;
        self.1.store(id, Ordering::Relaxed);
        mutex.lock().unwrap().next = None;
    }
}

impl Drop for PreviewWorker {
    fn drop(&mut self) {
        let (mutex, wake) = &*self.0;
        mutex.lock().unwrap().closed = true;
        wake.notify_one();
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Format {
    Jpeg,
    Png16,
}

pub enum ExportEvent {
    Written(String),
    Failed(String, String),
    Finished(ExportTiming),
}

pub fn export(
    photos: Vec<Photo>,
    dir: PathBuf,
    format: Format,
    quality: u8,
    edge: u32,
    stop: Arc<AtomicBool>,
    events: Sender<ExportEvent>,
    ctx: egui::Context,
    sources: Arc<SourceCache>,
) {
    std::thread::spawn(move || {
        let pool = rayon::ThreadPoolBuilder::new().num_threads(2).build().ok();
        let (prepared, incoming) = mpsc::sync_channel(0);
        let cancelling = stop.clone();
        std::thread::spawn(move || {
            for photo in photos {
                if cancelling.load(Ordering::Relaxed) {
                    break;
                }
                let started = std::time::Instant::now();
                let decoded = decode_for_export(&sources, &photo.path, photo.recipe.raw);
                if prepared.send((photo, decoded, started.elapsed())).is_err() {
                    break;
                }
            }
        });
        let mut timing = ExportTiming::default();
        for (photo, decoded, decode_time) in incoming {
            if stop.load(Ordering::Relaxed) {
                break;
            }
            let result = (|| -> engine::anyhow_result::Result<()> {
                timing.decode += decode_time;
                let source = decoded?;
                let started = std::time::Instant::now();
                let render = || engine::render(&source, &photo.recipe, false);
                let output = if let Some(pool) = &pool {
                    pool.install(render)
                } else {
                    render()
                };
                timing.render += started.elapsed();
                let started = std::time::Instant::now();
                let output = if edge > 0 && output.width().max(output.height()) > edge {
                    output.resize(edge, edge, image::imageops::FilterType::Lanczos3)
                } else {
                    output
                };
                let bytes = encode(output, format, quality)?;
                timing.encode += started.elapsed();
                let started = std::time::Instant::now();
                let result = write_bytes(&dir, &photo.name, &bytes, format);
                timing.write += started.elapsed();
                result
            })();
            let event = match result {
                Ok(()) => ExportEvent::Written(photo.key),
                Err(error) => ExportEvent::Failed(photo.key, format!("{}: {error}", photo.name)),
            };
            if events.send(event).is_err() {
                return;
            }
            ctx.request_repaint();
        }
        let _ = events.send(ExportEvent::Finished(timing));
        ctx.request_repaint();
    });
}

fn decode_for_export(
    sources: &SourceCache,
    path: &Path,
    raw: crate::raw::Settings,
) -> engine::anyhow_result::Result<Arc<DynamicImage>> {
    if !crate::raw::is_raw(path) {
        let (width, height) = image::ImageReader::open(path)?
            .with_guessed_format()?
            .into_dimensions()?;
        if u64::from(width) * u64::from(height) > 100_000_000 {
            return Err("Photo exceeds the native export queue's 100 MP limit".into());
        }
    }
    sources.get(&SourceKey::read(path, raw)?, 0)
}

pub(crate) fn write(
    dir: &Path,
    name: &str,
    image: DynamicImage,
    format: Format,
    quality: u8,
) -> engine::anyhow_result::Result<()> {
    write_bytes(dir, name, &encode(image, format, quality)?, format)
}

fn encode(
    image: DynamicImage,
    format: Format,
    quality: u8,
) -> engine::anyhow_result::Result<Vec<u8>> {
    let mut out = Cursor::new(Vec::new());
    match format {
        Format::Jpeg => JpegEncoder::new_with_quality(&mut out, quality)
            .encode_image(&DynamicImage::ImageRgb8(image.into_rgb8()))?,
        Format::Png16 => {
            DynamicImage::ImageRgba16(image.into_rgba16()).write_to(&mut out, ImageFormat::Png)?
        }
    }
    Ok(out.into_inner())
}

fn write_bytes(
    dir: &Path,
    name: &str,
    bytes: &[u8],
    format: Format,
) -> engine::anyhow_result::Result<()> {
    let name = Path::new(name)
        .file_stem()
        .and_then(|n| n.to_str())
        .unwrap_or("Photo");
    let stem: String = name
        .chars()
        .take(100)
        .map(|c| {
            if c.is_control() || "<>:\"/\\|?*".contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let ext = if format == Format::Jpeg { "jpg" } else { "png" };
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    file.write_all(bytes)?;
    file.flush()?;
    for index in 0..10000 {
        let suffix = if index == 0 {
            String::new()
        } else {
            format!(" ({})", index + 1)
        };
        let path = dir.join(format!("{stem}-edited{suffix}.{ext}"));
        match file.persist_noclobber(path) {
            Ok(_) => return Ok(()),
            Err(e) if e.error.kind() == std::io::ErrorKind::AlreadyExists => file = e.file,
            Err(e) => return Err(e.error.into()),
        }
    }
    Err("Too many exports with this name".into())
}
