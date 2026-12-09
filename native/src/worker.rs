use crate::{engine, library::Photo};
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
}

pub type PreviewResult = (u64, std::time::Instant, Result<RgbaImage, String>);

#[derive(Default)]
struct Inbox {
    next: Option<PreviewJob>,
    closed: bool,
}

pub struct PreviewWorker(Arc<(Mutex<Inbox>, Condvar)>, Arc<AtomicU64>);

impl PreviewWorker {
    pub fn start(ctx: egui::Context) -> (Self, Receiver<PreviewResult>) {
        let (send, receive) = mpsc::channel();
        let inbox = Arc::new((Mutex::new(Inbox::default()), Condvar::new()));
        let shared = inbox.clone();
        let latest = Arc::new(AtomicU64::new(0));
        let current = latest.clone();
        std::thread::spawn(move || {
            let mut decoded = None;
            let mut proxies: [Option<(u32, DynamicImage)>; 2] = [None, None];
            let mut scratch = engine::PreviewScratch::default();
            let mut scratch_edge = 0;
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
                let started = std::time::Instant::now();
                let stale = || current.load(Ordering::Relaxed) != job.id;
                let source_key = (job.path.clone(), job.recipe.raw);
                if scratch_edge != job.edge
                    || decoded.as_ref().is_none_or(|(key, _)| key != &source_key)
                {
                    scratch = engine::PreviewScratch::default();
                    scratch_edge = job.edge;
                }
                let output = (|| {
                    if decoded.as_ref().is_none_or(|(key, _)| key != &source_key) {
                        decoded = Some((
                            source_key,
                            engine::develop_with_settings(&job.path, job.recipe.raw, false)
                                .map_err(|e| e.to_string())?,
                        ));
                        proxies = [None, None];
                    }
                    let source = &decoded.as_ref().unwrap().1;
                    let input = if source.width().max(source.height()) <= job.edge {
                        source
                    } else {
                        let proxy = &mut proxies[usize::from(job.edge > 720)];
                        if proxy.as_ref().is_none_or(|(edge, _)| *edge != job.edge) {
                            *proxy = Some((
                                job.edge,
                                source.resize(
                                    job.edge,
                                    job.edge,
                                    image::imageops::FilterType::Triangle,
                                ),
                            ));
                        }
                        &proxy.as_ref().unwrap().1
                    };
                    Ok(engine::preview(
                        input,
                        &job.recipe,
                        job.before,
                        &mut scratch,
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
                if send.send((job.id, started, output)).is_err() {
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
) {
    std::thread::spawn(move || {
        let pool = rayon::ThreadPoolBuilder::new().num_threads(2).build().ok();
        let (prepared, incoming) = mpsc::sync_channel(0);
        let cancelling = stop.clone();
        std::thread::spawn(move || {
            let mut source: Option<((PathBuf, crate::raw::Settings), Arc<DynamicImage>)> = None;
            for photo in photos {
                if cancelling.load(Ordering::Relaxed) {
                    break;
                }
                let started = std::time::Instant::now();
                let key = (photo.path.clone(), photo.recipe.raw);
                let decoded = match &source {
                    Some((old, image)) if old == &key => Ok(Arc::clone(image)),
                    _ => decode_for_export(&photo.path, photo.recipe.raw).map(Arc::new),
                };
                source = decoded.as_ref().ok().map(|image| (key, image.clone()));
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
    path: &Path,
    raw: crate::raw::Settings,
) -> engine::anyhow_result::Result<DynamicImage> {
    if crate::raw::is_raw(path) {
        return engine::develop_with_settings(path, raw, false);
    }
    let (width, height) = image::ImageReader::open(path)?
        .with_guessed_format()?
        .into_dimensions()?;
    if u64::from(width) * u64::from(height) > 100_000_000 {
        return Err("Photo exceeds the native export queue's 100 MP limit".into());
    }
    engine::develop_source(path)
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
