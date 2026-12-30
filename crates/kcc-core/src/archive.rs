//! Native archive (CBZ/ZIP) and directory input handling with natural sorting.

use std::cmp::Ordering;
use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

use thiserror::Error;
use walkdir::WalkDir;
use zip::ZipArchive;

use crate::metadata::ComicMetadata;

pub const IMAGE_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "gif", "webp"];

#[derive(Debug, Error)]
pub enum ArchiveError {
    #[error("I/O error: {0}")]
    Io(#[from] io::Error),
    #[error("ZIP archive error: {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("unsupported input format: {0}")]
    UnsupportedFormat(String),
    #[error("no image pages found in input")]
    NoImages,
}

#[derive(Debug, Clone)]
pub struct SourcePage {
    pub name: String,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct LoadedComic {
    pub title_hint: String,
    pub metadata: ComicMetadata,
    pub pages: Vec<SourcePage>,
}

pub fn is_image_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(".ds_store") || lower.contains("__macosx/") {
        return false;
    }
    Path::new(&lower)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| IMAGE_EXTENSIONS.contains(&ext))
}

/// Loads either a directory of images or a CBZ/ZIP archive into memory.
pub fn load_input(path: &Path) -> Result<LoadedComic, ArchiveError> {
    if path.is_dir() {
        load_directory(path)
    } else {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();
        match ext.as_str() {
            "cbz" | "zip" => load_zip(path),
            other => Err(ArchiveError::UnsupportedFormat(other.to_string())),
        }
    }
}

fn load_directory(dir: &Path) -> Result<LoadedComic, ArchiveError> {
    let title_hint = dir
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("Comic")
        .to_string();

    let mut metadata = ComicMetadata::default();
    let mut image_paths = Vec::new();

    for entry in WalkDir::new(dir).follow_links(false).into_iter().flatten() {
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        let rel = path
            .strip_prefix(dir)
            .unwrap_or(path)
            .to_string_lossy()
            .replace('\\', "/");

        if rel.eq_ignore_ascii_case("ComicInfo.xml")
            || rel.to_ascii_lowercase().ends_with("/comicinfo.xml")
        {
            if let Ok(xml) = std::fs::read(path) {
                if let Ok(parsed) = ComicMetadata::from_comic_info_xml(&xml) {
                    metadata = parsed;
                }
            }
            continue;
        }

        if is_image_name(&rel) {
            image_paths.push((rel, path.to_path_buf()));
        }
    }

    image_paths.sort_by(|a, b| natural_cmp(&a.0, &b.0));
    if image_paths.is_empty() {
        return Err(ArchiveError::NoImages);
    }

    let mut pages = Vec::with_capacity(image_paths.len());
    for (name, p) in image_paths {
        let bytes = std::fs::read(p)?;
        pages.push(SourcePage { name, bytes });
    }

    Ok(LoadedComic {
        title_hint,
        metadata,
        pages,
    })
}

fn load_zip(path: &Path) -> Result<LoadedComic, ArchiveError> {
    let title_hint = path
        .file_stem()
        .and_then(|n| n.to_str())
        .unwrap_or("Comic")
        .to_string();

    let file = File::open(path)?;
    let mut archive = ZipArchive::new(file)?;
    let mut metadata = ComicMetadata::default();
    let mut entries = Vec::new();

    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        if entry.is_dir() {
            continue;
        }
        let name = entry.name().replace('\\', "/");
        if name.eq_ignore_ascii_case("ComicInfo.xml")
            || name.to_ascii_lowercase().ends_with("/comicinfo.xml")
        {
            let mut xml = Vec::new();
            entry.read_to_end(&mut xml)?;
            if let Ok(parsed) = ComicMetadata::from_comic_info_xml(&xml) {
                metadata = parsed;
            }
            continue;
        }
        if is_image_name(&name) {
            let mut bytes = Vec::with_capacity(entry.size() as usize);
            entry.read_to_end(&mut bytes)?;
            entries.push(SourcePage { name, bytes });
        }
    }

    entries.sort_by(|a, b| natural_cmp(&a.name, &b.name));
    if entries.is_empty() {
        return Err(ArchiveError::NoImages);
    }

    Ok(LoadedComic {
        title_hint,
        metadata,
        pages: entries,
    })
}

/// Zero-dependency natural sort comparator (`page2.png` < `page10.png`).
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let mut ia = a.bytes().peekable();
    let mut ib = b.bytes().peekable();

    loop {
        match (ia.peek().copied(), ib.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(ca), Some(cb)) if ca.is_ascii_digit() && cb.is_ascii_digit() => {
                let mut na = String::new();
                while let Some(&d) = ia.peek() {
                    if d.is_ascii_digit() {
                        na.push(d as char);
                        ia.next();
                    } else {
                        break;
                    }
                }
                let mut nb = String::new();
                while let Some(&d) = ib.peek() {
                    if d.is_ascii_digit() {
                        nb.push(d as char);
                        ib.next();
                    } else {
                        break;
                    }
                }
                let ta = na.trim_start_matches('0');
                let tb = nb.trim_start_matches('0');
                match ta.len().cmp(&tb.len()).then_with(|| ta.cmp(tb)) {
                    Ordering::Equal => match na.len().cmp(&nb.len()) {
                        Ordering::Equal => continue,
                        other => return other,
                    },
                    other => return other,
                }
            }
            (Some(ca), Some(cb)) => {
                let la = ca.to_ascii_lowercase();
                let lb = cb.to_ascii_lowercase();
                match la.cmp(&lb) {
                    Ordering::Equal => {
                        ia.next();
                        ib.next();
                    }
                    other => return other,
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn natural_sort_orders_numeric_pages() {
        let mut names = vec!["page10.png", "page2.png", "page1.png", "Page3.png"];
        names.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(names, vec!["page1.png", "page2.png", "Page3.png", "page10.png"]);
    }
}
