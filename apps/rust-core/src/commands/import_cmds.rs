//! Artwork import. The parsing happens here in Rust; the command returns only the new
//! object, so the UI (the source of truth) adds it to its own project without a
//! whole-project round trip that could overwrite unsynced edits.

use std::path::Path;

use makerlaser_common::{
    ImageData, ImageFormat, ObjectKind, Path2D, PathPaint, Transform2D, WorkspaceObject,
};
use serde::Serialize;
use tauri::State;
use uuid::Uuid;

use crate::state::{lock, AppState};

const MAX_FILE_BYTES: u64 = 200 * 1024 * 1024;
/// Where a freshly imported object is placed on the bed.
const PLACEMENT_MARGIN_MM: f64 = 10.0;

#[derive(Debug, Serialize)]
pub struct ImportedArtwork {
    /// One object per colour group (one for DXF and pictures).
    pub objects: Vec<WorkspaceObject>,
    pub warnings: Vec<String>,
}

/// Geometry that shares one source colour, kept together as one object.
struct ColourGroup {
    colour: Option<String>,
    paths: Vec<Path2D>,
    paint: Vec<PathPaint>,
}

/// Splits imported paths into colour groups, in the order the colours first appear. Paths
/// without a visible colour (or all the same colour) stay one group, so a plain SVG imports
/// exactly as it did before.
fn group_by_colour(paths: Vec<Path2D>, paints: Vec<PathPaint>) -> Vec<ColourGroup> {
    let mut groups: Vec<ColourGroup> = Vec::new();
    for (path, paint) in paths.into_iter().zip(
        paints
            .into_iter()
            .chain(std::iter::repeat(PathPaint::default())),
    ) {
        let colour = paint.group_color().map(str::to_string);
        match groups.iter_mut().find(|g| g.colour == colour) {
            Some(group) => {
                group.paths.push(path);
                group.paint.push(paint);
            }
            None => groups.push(ColourGroup {
                colour,
                paths: vec![path],
                paint: vec![paint],
            }),
        }
    }
    groups
}

/// "logo" when the artwork is one group, otherwise "logo #FF0000" or "logo (no colour)".
fn group_name(base: &str, colour: Option<&str>, several: bool) -> String {
    if !several {
        return base.to_string();
    }
    match colour {
        Some(colour) => format!("{base} {colour}"),
        None => format!("{base} (no colour)"),
    }
}

fn file_stem(path: &Path) -> String {
    path.file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Imported")
        .to_string()
}

fn read_limited(path: &Path) -> Result<Vec<u8>, String> {
    let len = std::fs::metadata(path)
        .map_err(|e| format!("Cannot read '{}': {e}", path.display()))?
        .len();
    if len > MAX_FILE_BYTES {
        return Err(format!(
            "'{}' is too large to import ({} MB).",
            path.display(),
            len / 1024 / 1024
        ));
    }
    std::fs::read(path).map_err(|e| format!("Cannot read '{}': {e}", path.display()))
}

#[tauri::command(async)]
pub fn import_artwork(
    state: State<'_, AppState>,
    path: String,
    z_index: i32,
) -> Result<ImportedArtwork, String> {
    let path = Path::new(&path);
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let name = file_stem(path);
    let place = Transform2D::translate(PLACEMENT_MARGIN_MM, PLACEMENT_MARGIN_MM);

    match ext.as_str() {
        "svg" | "dxf" => {
            let bytes = read_limited(path)?;
            let text = String::from_utf8_lossy(&bytes);
            let (mut paths, paints, warnings) = if ext == "svg" {
                let r = makerlaser_geometry::parse_svg(&text).map_err(|e| e.to_string())?;
                (r.paths, r.path_paint, r.warnings)
            } else {
                let r = makerlaser_geometry::parse_dxf(&text).map_err(|e| e.to_string())?;
                (r.paths, Vec::new(), r.warnings)
            };
            if paths.is_empty() {
                let detail = if warnings.is_empty() { String::new() } else { format!(" {}", warnings.join(" ")) };
                return Err(format!("'{name}' contains no shapes MakerLaser can import.{detail}"));
            }
            // All the groups are shifted together, so they keep their relative places.
            makerlaser_geometry::normalize_to_origin(&mut paths);
            let groups = group_by_colour(paths, paints);
            let several = groups.len() > 1;
            let mut objects = Vec::with_capacity(groups.len());
            for (i, group) in groups.into_iter().enumerate() {
                let object_name = group_name(&name, group.colour.as_deref(), several);
                let mut object =
                    WorkspaceObject::new_vector(object_name, group.paths, z_index.saturating_add(i as i32));
                if let ObjectKind::Vector(v) = &mut object.kind {
                    if group.paint.iter().any(|p| !p.is_empty()) {
                        v.path_paint = Some(group.paint);
                    }
                }
                object.transform = place;
                objects.push(object);
            }
            Ok(ImportedArtwork { objects, warnings })
        }
        "png" | "jpg" | "jpeg" | "bmp" => {
            let format = ImageFormat::from_extension(&ext)
                .ok_or_else(|| format!("Unsupported image type: .{ext}"))?;
            let bytes = read_limited(path)?;
            let decoded = makerlaser_raster::load_grayscale(&bytes)
                .map_err(|e| format!("'{name}' is not a readable image: {e}"))?;
            let image = ImageData {
                asset_id: Uuid::new_v4(),
                format,
                source_path: Some(path.display().to_string()),
                width_px: decoded.width(),
                height_px: decoded.height(),
                dpi: 96.0,
            };

            // Fit oversized pictures onto the bed (80%) so a 4000 px photo does not arrive
            // metres wide.
            let (nat_w, nat_h) = image.natural_size_mm();
            let bed = lock(&state.project)?.machine.bed_bounds();
            let (max_w, max_h) = (bed.width() * 0.8, bed.height() * 0.8);
            let mut warnings = Vec::new();
            let scale = (max_w / nat_w).min(max_h / nat_h).min(1.0);
            let mut transform = place;
            if scale < 1.0 {
                transform = Transform2D::scale(scale, scale).then(&place);
                warnings.push(format!(
                    "The image was scaled to {:.0}% to fit the bed.",
                    scale * 100.0
                ));
            }

            lock(&state.assets)?.insert(image.asset_id, bytes);
            let mut object = WorkspaceObject::new_image(name, image, z_index);
            object.transform = transform;
            Ok(ImportedArtwork { objects: vec![object], warnings })
        }
        "" => Err("The file has no extension; MakerLaser imports .svg, .dxf, .png, .jpg, .jpeg and .bmp.".to_string()),
        other => Err(format!(
            "'.{other}' files are not supported. MakerLaser imports .svg, .dxf, .png, .jpg, .jpeg and .bmp."
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use makerlaser_common::Point2;

    #[test]
    fn stems_fall_back_gracefully() {
        assert_eq!(file_stem(Path::new("/a/b/logo.svg")), "logo");
        assert_eq!(file_stem(Path::new("")), "Imported");
    }

    fn line(x: f64) -> Path2D {
        Path2D::new(vec![Point2::new(x, 0.0), Point2::new(x + 1.0, 0.0)], false)
    }

    fn paint(stroke: Option<&str>, fill: Option<&str>) -> PathPaint {
        PathPaint {
            stroke: stroke.map(str::to_string),
            fill: fill.map(str::to_string),
        }
    }

    #[test]
    fn paths_are_grouped_by_colour_in_first_appearance_order() {
        let groups = group_by_colour(
            vec![line(0.0), line(1.0), line(2.0), line(3.0)],
            vec![
                paint(Some("#FF0000"), None),
                paint(Some("#00FF00"), None),
                paint(Some("#FF0000"), None),
                paint(None, Some("#00FF00")),
            ],
        );
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].colour.as_deref(), Some("#FF0000"));
        assert_eq!(groups[0].paths.len(), 2);
        // A fill-only path of the same colour joins the stroke group: the group key is the colour.
        assert_eq!(groups[1].colour.as_deref(), Some("#00FF00"));
        assert_eq!(groups[1].paths.len(), 2);
        assert_eq!(groups[1].paint[1].fill.as_deref(), Some("#00FF00"));
    }

    #[test]
    fn paths_without_a_colour_form_one_group_and_keep_an_empty_paint() {
        let groups = group_by_colour(
            vec![line(0.0), line(1.0)],
            vec![PathPaint::default(), PathPaint::default()],
        );
        assert_eq!(groups.len(), 1);
        assert!(groups[0].colour.is_none());
        assert!(groups[0].paint.iter().all(|p| p.is_empty()));
    }

    #[test]
    fn a_missing_paint_entry_is_treated_as_no_colour() {
        let groups = group_by_colour(
            vec![line(0.0), line(1.0)],
            vec![paint(Some("#FF0000"), None)],
        );
        assert_eq!(groups.len(), 2);
        assert!(groups[1].colour.is_none());
    }

    #[test]
    fn names_only_mention_the_colour_when_there_are_several_groups() {
        assert_eq!(group_name("logo", Some("#FF0000"), false), "logo");
        assert_eq!(group_name("logo", Some("#FF0000"), true), "logo #FF0000");
        assert_eq!(group_name("logo", None, true), "logo (no colour)");
    }
}
