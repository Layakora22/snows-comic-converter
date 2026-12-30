//! Fast fixed-layout EPUB3 and CBZ packagers.

use std::fs::File;
use std::io::{self, Write};
use std::path::Path;

use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use crate::image_proc::ProcessedPage;
use crate::metadata::ComicMetadata;

pub fn write_cbz(out_path: &Path, pages: &[ProcessedPage]) -> io::Result<()> {
    let file = File::create(out_path)?;
    let mut zip = ZipWriter::new(file);
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);

    for page in pages {
        zip.start_file(&page.filename, opts)
            .map_err(io::Error::other)?;
        zip.write_all(&page.jpeg_bytes)?;
    }

    zip.finish().map_err(io::Error::other)?;
    Ok(())
}

pub fn write_epub(
    out_path: &Path,
    title: &str,
    metadata: &ComicMetadata,
    pages: &[ProcessedPage],
    viewport_w: u32,
    viewport_h: u32,
    manga_style: bool,
) -> io::Result<()> {
    let file = File::create(out_path)?;
    let mut zip = ZipWriter::new(file);

    let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    let deflated = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    // 1. mimetype (must be first and uncompressed per EPUB spec)
    zip.start_file("mimetype", stored)
        .map_err(io::Error::other)?;
    zip.write_all(b"application/epub+zip")?;

    // 2. META-INF/container.xml
    zip.start_file("META-INF/container.xml", deflated)
        .map_err(io::Error::other)?;
    zip.write_all(
        br#"<?xml version="1.0" encoding="UTF-8"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
  <rootfiles>
    <rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/>
  </rootfiles>
</container>"#,
    )?;

    // 3. OEBPS/style.css
    zip.start_file("OEBPS/style.css", deflated)
        .map_err(io::Error::other)?;
    zip.write_all(
        b"html, body { margin: 0; padding: 0; background: #fff; text-align: center; }
img { max-width: 100%; max-height: 100%; display: block; margin: 0 auto; }",
    )?;

    // 4. Images & XHTML wrappers
    let mut manifest = String::new();
    let mut spine = String::new();
    for (idx, page) in pages.iter().enumerate() {
        let img_path = format!("OEBPS/images/{}", page.filename);
        zip.start_file(&img_path, stored)
            .map_err(io::Error::other)?;
        zip.write_all(&page.jpeg_bytes)?;

        let xhtml_name = format!("page_{idx:04}.xhtml");
        let xhtml_path = format!("OEBPS/{xhtml_name}");
        let xhtml = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE html>
<html xmlns="http://www.w3.org/1999/xhtml">
<head>
  <meta charset="utf-8"/>
  <meta name="viewport" content="width={w}, height={h}"/>
  <title>Page {num}</title>
  <link rel="stylesheet" type="text/css" href="style.css"/>
</head>
<body>
  <img src="images/{img}" alt="Page {num}"/>
</body>
</html>"#,
            w = page.width,
            h = page.height,
            num = idx + 1,
            img = page.filename,
        );
        zip.start_file(&xhtml_path, deflated)
            .map_err(io::Error::other)?;
        zip.write_all(xhtml.as_bytes())?;

        manifest.push_str(&format!(
            "    <item id=\"img_{idx:04}\" href=\"images/{}\" media-type=\"image/jpeg\"/>\n",
            page.filename
        ));
        manifest.push_str(&format!(
            "    <item id=\"page_{idx:04}\" href=\"{xhtml_name}\" media-type=\"application/xhtml+xml\"/>\n"
        ));
        spine.push_str(&format!("    <itemref idref=\"page_{idx:04}\"/>\n"));
    }

    // 5. OEBPS/nav.xhtml
    zip.start_file("OEBPS/nav.xhtml", deflated)
        .map_err(io::Error::other)?;
    zip.write_all(
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE html>
<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops">
<head><meta charset="utf-8"/><title>TOC</title></head>
<body>
  <nav epub:type="toc">
    <ol><li><a href="page_0000.xhtml">{}</a></li></ol>
  </nav>
</body>
</html>"#,
            escape_xml(title)
        )
        .as_bytes(),
    )?;

    // 6. OEBPS/content.opf
    let progression = if manga_style { "rtl" } else { "ltr" };
    let slug = make_safe_id(title);
    let authors_xml: String = metadata
        .primary_authors()
        .iter()
        .map(|a| format!("    <dc:creator>{}</dc:creator>\n", escape_xml(a)))
        .collect();
    let description_xml = metadata
        .summary
        .as_deref()
        .map(|s| format!("    <dc:description>{}</dc:description>\n", escape_xml(s)))
        .unwrap_or_default();
    let opf = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="uid">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:identifier id="uid">urn:kcc-rs:{slug}</dc:identifier>
    <dc:title>{title_escaped}</dc:title>
    <dc:language>en</dc:language>
{authors_xml}{description_xml}    <meta property="rendition:layout">pre-paginated</meta>
    <meta property="rendition:orientation">auto</meta>
    <meta property="rendition:spread">auto</meta>
    <meta name="fixed-layout">true</meta>
    <meta name="original-resolution" content="{viewport_w}x{viewport_h}"/>
    <meta name="book-type">comic</meta>
  </metadata>
  <manifest>
    <item id="style" href="style.css" media-type="text/css"/>
    <item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>
{manifest}  </manifest>
  <spine page-progression-direction="{progression}">
{spine}  </spine>
</package>"#,
        title_escaped = escape_xml(title),
    );
    zip.start_file("OEBPS/content.opf", deflated)
        .map_err(io::Error::other)?;
    zip.write_all(opf.as_bytes())?;

    zip.finish().map_err(io::Error::other)?;
    Ok(())
}

fn make_safe_id(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    let trimmed = out.trim_matches('-');
    if trimmed.is_empty() {
        "comic".to_string()
    } else {
        trimmed.to_string()
    }
}

fn escape_xml(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}
