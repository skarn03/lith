use crate::engine::{self, Grade, LookLayer, Phase, Recipe};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Deserialize, Serialize)]
pub struct Photo {
    pub key: String,
    pub name: String,
    pub path: PathBuf,
    #[serde(default)]
    pub thumbnail: Option<PathBuf>,
    pub project: String,
    pub recipe: Recipe,
    #[serde(default)]
    pub favorite: bool,
    #[serde(default)]
    pub rating: u8,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Store {
    pub imported: Vec<Photo>,
    pub edits: HashMap<String, Recipe>,
    pub favorites: HashMap<String, bool>,
    pub ratings: HashMap<String, u8>,
    pub projects: Vec<String>,
    pub project_aliases: HashMap<String, String>,
    pub light: bool,
    pub queue: Vec<Photo>,
    pub queue_failures: HashMap<String, String>,
    pub export_presets: Vec<ExportPreset>,
    pub export_folder: Option<PathBuf>,
    pub export_defaults: Option<ExportPreset>,
    pub rejected: std::collections::HashSet<String>,
    pub bindings: HashMap<String, String>,
    pub snapshots: HashMap<String, Vec<(String, Recipe)>>,
    pub custom_looks: Vec<LookLayer>,
    pub history: HashMap<String, Vec<(u64, Recipe)>>,
    pub exported: std::collections::HashSet<String>,
    pub collections: Vec<SmartCollection>,
}

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct SmartCollection {
    pub name: String,
    pub minimum_rating: u8,
    pub edited: bool,
    pub pending_export: bool,
}

impl Store {
    pub fn record_edit(&mut self, key: &str, old: &Recipe, next: &Recipe) {
        if old == next {
            return;
        }
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let history = self.history.entry(key.to_owned()).or_default();
        if history.is_empty() {
            history.push((now, old.clone()));
        }
        if history.last().is_some_and(|(_, saved)| saved == next) {
            return;
        }
        history.push((now, next.clone()));
        if history.len() > 24 {
            history.remove(0);
        }
    }
}

#[derive(Clone, serde::Deserialize, serde::Serialize)]
pub struct ExportPreset {
    pub name: String,
    pub png: bool,
    pub quality: u8,
    pub edge: u32,
}

#[cfg(test)]
mod workflow_tests {
    use super::*;

    #[test]
    fn workflow_settings_survive_catalog_reload() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("studio.json");
        let mut store: Store = serde_json::from_str(r#"{"projects":["Grad"]}"#).unwrap();
        let mut recipe = Recipe::default();
        recipe.phases[0].grade.exposure = 1.0;
        recipe.raw.wb = crate::raw::Balance::Auto;
        let key = "test".to_owned();
        store
            .snapshots
            .insert(key.clone(), vec![("First edit".into(), recipe.clone())]);
        store.bindings.insert("Looks".into(), "Shift+L".into());
        store.rejected.insert(key.clone());
        store.custom_looks.push(LookLayer {
            name: "Soft print".into(),
            grade: Grade::default(),
            amount: 100.0,
            phases: recipe.phases.clone(),
        });
        store.export_presets.push(ExportPreset {
            name: "Print".into(),
            png: true,
            quality: 100,
            edge: 0,
        });
        store.queue.push(Photo {
            key: key.clone(),
            name: "photo.dng".into(),
            path: "photo.dng".into(),
            thumbnail: None,
            project: "Grad".into(),
            recipe: recipe.clone(),
            favorite: false,
            rating: 0,
        });
        store.queue_failures.insert(key.clone(), "Disk full".into());
        save(&path, &store).unwrap();
        store.queue[0].recipe.phases[0].grade.exposure = 2.0;
        save(&path, &store).unwrap();
        let restored: Store = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
        assert_eq!(restored.snapshots[&key][0].1, recipe);
        assert_eq!(restored.queue[0].recipe.phases[0].grade.exposure, 2.0);
        assert_eq!(restored.custom_looks[0].phases, recipe.phases);
        assert!(restored.export_presets[0].png);
        assert_eq!(restored.bindings["Looks"], "Shift+L");
        assert!(restored.rejected.contains(&key));
        assert_eq!(restored.queue_failures[&key], "Disk full");
    }
}

pub struct Catalog {
    pub photos: Vec<Photo>,
    pub projects: Vec<String>,
    pub looks: Vec<LookLayer>,
    pub limitations: usize,
}

fn string<'a>(value: &'a Value, field: &str) -> Option<&'a str> {
    value.get(field)?.as_str()
}

pub fn catalog(folder: &Path, builtin: &[LookLayer]) -> engine::anyhow_result::Result<Catalog> {
    let folder = if folder.is_file() {
        folder.parent().ok_or("Invalid catalog path")?
    } else {
        folder
    };
    let catalog: Value = serde_json::from_slice(&fs::read(folder.join("catalog.json"))?)?;
    let items = catalog["photos"].as_array().ok_or("Invalid Lith catalog")?;
    let project_names: HashMap<_, _> = catalog["projects"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|p| Some((string(p, "id")?, string(p, "name")?)))
        .collect();
    let mut looks = builtin.to_vec();
    for look in catalog["customLooks"].as_array().into_iter().flatten() {
        if let Some(name) = string(look, "name") {
            let params = look
                .get("settings")
                .or_else(|| look.get("adjustments"))
                .or_else(|| look.get("values"));
            let phases = read_phases(&look["recipe"], &looks);
            if params.is_some() || !phases.is_empty() {
                looks.push(LookLayer {
                    name: name.into(),
                    amount: 100.0,
                    grade: params.map_or_else(Grade::default, grade),
                    phases,
                });
            }
        }
    }
    let mut photos = Vec::new();
    for photo in items {
        if string(photo, "kind") == Some("video") {
            continue;
        }
        let Some(id) = string(photo, "id") else {
            continue;
        };
        let source = string(photo, "sourceId").unwrap_or(id);
        let ext = string(photo, "ext").unwrap_or("");
        if ![source, id]
            .iter()
            .all(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))
            || !ext.starts_with('.')
            || !ext[1..].bytes().all(|b| b.is_ascii_alphanumeric())
        {
            continue;
        }
        let path = folder.join("originals").join(format!("{source}{ext}"));
        if !supported(&path) {
            continue;
        }
        let settings = &photo["settings"];
        let mut recipe = Recipe::default();
        if let Ok(raw) = serde_json::from_value(settings["rawDevelop"].clone()) {
            recipe.raw = raw;
        }
        if let Some(nodes) = settings["nodes"].as_array().filter(|v| !v.is_empty()) {
            recipe.phases = nodes
                .iter()
                .enumerate()
                .map(|(index, node)| phase(node, index, &looks))
                .collect();
        } else if settings.is_object() {
            recipe.phases[0].grade = grade(settings);
        }
        migration_frame(&mut recipe, settings.get("frame").unwrap_or(settings));
        for node in settings["nodes"].as_array().into_iter().flatten() {
            if node["enabled"].as_bool() != Some(false) {
                migration_frame(&mut recipe, &node["frame"]);
            }
        }
        photos.push(Photo {
            key: format!("{}#{id}", folder.display()),
            name: string(photo, "name").unwrap_or(id).into(),
            path,
            thumbnail: Some(folder.join("thumbnails").join(format!("{source}.jpg")))
                .filter(|p| p.is_file()),
            project: string(photo, "projectId")
                .and_then(|id| project_names.get(id).copied())
                .unwrap_or("Imported library")
                .into(),
            recipe,
            favorite: photo["favorite"].as_bool().unwrap_or(false),
            rating: photo["rating"].as_u64().unwrap_or(0).min(5) as u8,
        });
    }
    Ok(Catalog {
        limitations: items.len() - photos.len(),
        photos,
        projects: project_names.values().map(|n| (*n).into()).collect(),
        looks,
    })
}

fn grade(value: &Value) -> Grade {
    let mut grade: Grade = serde_json::from_value(value.clone()).unwrap_or_default();
    grade.color_tools.import_classic(value);
    let offsets = [
        "curveBlack",
        "curveShadow",
        "curveMid",
        "curveHighlight",
        "curveWhite",
    ]
    .map(|key| number(value, key, 0.0));
    if grade.curve_points.is_none() && offsets != [0.0; 5] {
        grade.curve_points = Some(std::array::from_fn(|i| {
            let base = crate::tone_curve::IDENTITY[i];
            (base + (offsets[i / 2] + offsets[i.div_ceil(2)]) * 0.005).clamp(0.0, 1.0)
        }));
    }
    grade
}

fn migration_frame(recipe: &mut Recipe, frame: &Value) {
    if let Some(rotation) = frame["rotation"].as_i64() {
        recipe.rotation = rotation.div_euclid(90).rem_euclid(4) as u8;
    }
    if let Some(flip) = frame["flip"].as_bool() {
        recipe.flip = flip;
    }
    recipe.ratio = number(frame, "crop", recipe.ratio).clamp(0.0, 10.0);
}

fn number(value: &Value, key: &str, default: f32) -> f32 {
    value[key].as_f64().map_or(default, |v| v as f32)
}

fn phase(node: &Value, index: usize, looks: &[LookLayer]) -> Phase {
    let layers = node["looks"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|layer| {
            if layer["enabled"].as_bool() == Some(false) {
                return None;
            }
            let mut look = if let Some(values) = layer.get("values").filter(|v| v.is_object()) {
                LookLayer {
                    name: string(layer, "name").unwrap_or("Imported look").into(),
                    amount: 100.0,
                    grade: grade(values),
                    phases: read_phases(&values["recipeNodes"], looks),
                }
            } else if let Some(name) = string(layer, "name") {
                looks.iter().find(|l| l.name == name)?.clone()
            } else {
                looks
                    .get(layer["id"].as_u64()?.checked_sub(1)? as usize)?
                    .clone()
            };
            look.amount = number(layer, "amount", 100.0).clamp(0.0, 100.0);
            Some(look)
        })
        .collect();
    Phase {
        name: string(node, "label").map_or_else(|| format!("Phase {}", index + 1), str::to_owned),
        enabled: node["enabled"].as_bool().unwrap_or(true),
        mix: number(node, "mix", 100.0).clamp(0.0, 100.0),
        grade: grade(&node["adjustments"]),
        looks: layers,
        masks: node["adjustments"]["masks"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|m| serde_json::from_value(m.clone()).ok())
            .collect(),
    }
}

fn read_phases(values: &Value, looks: &[LookLayer]) -> Vec<Phase> {
    values
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .map(|(i, node)| phase(node, i, looks))
        .collect()
}

pub fn supported(path: &Path) -> bool {
    crate::raw::is_raw(path)
        || path
            .extension()
            .and_then(|x| x.to_str())
            .is_some_and(|ext| {
                matches!(
                    ext.to_ascii_lowercase().as_str(),
                    "jpg" | "jpeg" | "png" | "webp" | "tif" | "tiff" | "bmp" | "gif"
                )
            })
}

pub fn save(path: &Path, data: &Store) -> engine::anyhow_result::Result<()> {
    let folder = path.parent().ok_or("Missing settings folder")?;
    fs::create_dir_all(folder)?;
    let file = tempfile::NamedTempFile::new_in(folder)?;
    serde_json::to_writer(file.as_file(), data)?;
    file.as_file().sync_all()?;
    file.persist(path)?;
    Ok(())
}
