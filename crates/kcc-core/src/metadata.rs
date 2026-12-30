//! `ComicInfo.xml` metadata parser mirroring `kindlecomicconverter.metadata`.

use quick_xml::events::Event;
use quick_xml::Reader;

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ComicMetadata {
    pub title: Option<String>,
    pub series: Option<String>,
    pub volume: Option<String>,
    pub number: Option<String>,
    pub writers: Vec<String>,
    pub pencillers: Vec<String>,
    pub inkers: Vec<String>,
    pub colorists: Vec<String>,
    pub summary: Option<String>,
}

impl ComicMetadata {
    pub fn from_comic_info_xml(xml: &[u8]) -> Result<Self, quick_xml::Error> {
        let mut reader = Reader::from_reader(xml);
        reader.config_mut().trim_text(true);

        let mut meta = ComicMetadata::default();
        let mut current_tag = String::new();
        let mut buf = Vec::new();

        loop {
            match reader.read_event_into(&mut buf) {
                Ok(Event::Start(e)) => {
                    current_tag = String::from_utf8_lossy(e.name().as_ref()).into_owned();
                }
                Ok(Event::Text(e)) => {
                    let val = e.unescape()?.into_owned();
                    if !val.is_empty() {
                        match current_tag.as_str() {
                            "Title" => meta.title = Some(val),
                            "Series" => meta.series = Some(val),
                            "Volume" => meta.volume = Some(val),
                            "Number" => meta.number = Some(val),
                            "Writer" => push_csv(&mut meta.writers, &val),
                            "Penciller" => push_csv(&mut meta.pencillers, &val),
                            "Inker" => push_csv(&mut meta.inkers, &val),
                            "Colorist" => push_csv(&mut meta.colorists, &val),
                            "Summary" => meta.summary = Some(val),
                            _ => {}
                        }
                    }
                }
                Ok(Event::End(_)) => {
                    current_tag.clear();
                }
                Ok(Event::Eof) => break,
                Err(e) => return Err(e),
                _ => {}
            }
            buf.clear();
        }

        Ok(meta)
    }

    pub fn display_title(&self, fallback: &str) -> String {
        if let Some(ref title) = self.title {
            return title.clone();
        }
        match (&self.series, &self.volume, &self.number) {
            (Some(s), Some(v), _) => format!("{s} v{v}"),
            (Some(s), None, Some(n)) => format!("{s} #{n}"),
            (Some(s), None, None) => s.clone(),
            _ => fallback.to_string(),
        }
    }

    pub fn primary_authors(&self) -> Vec<String> {
        let mut out = Vec::new();
        for group in [&self.writers, &self.pencillers, &self.inkers, &self.colorists] {
            for name in group {
                if !out.contains(name) {
                    out.push(name.clone());
                }
            }
        }
        out
    }
}

fn push_csv(target: &mut Vec<String>, raw: &str) {
    for part in raw.split(',') {
        let trimmed = part.trim();
        if !trimmed.is_empty() {
            target.push(trimmed.to_string());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_basic_comic_info() {
        let xml = br#"
            <ComicInfo>
                <Series>Test Manga</Series>
                <Volume>3</Volume>
                <Writer>Alice, Bob</Writer>
                <Summary>Sample summary</Summary>
            </ComicInfo>
        "#;
        let meta = ComicMetadata::from_comic_info_xml(xml).unwrap();
        assert_eq!(meta.display_title("fallback"), "Test Manga v3");
        assert_eq!(meta.primary_authors(), vec!["Alice", "Bob"]);
        assert_eq!(meta.summary.as_deref(), Some("Sample summary"));
    }
}
