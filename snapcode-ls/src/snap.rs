//! Orchestration: slice the selected lines, highlight, render, and save.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{bail, Context, Result};
use resvg::{tiny_skia, usvg};

use crate::config::Config;
use crate::highlight;
use crate::render::{self, Snapshot};

/// JetBrains Mono is bundled so PNG rendering looks identical on every
/// machine, even without any monospace fonts installed. (OFL licensed, see
/// assets/fonts/OFL.txt.)
const FONT_REGULAR: &[u8] = include_bytes!("../assets/fonts/JetBrainsMono-Regular.ttf");
const FONT_BOLD: &[u8] = include_bytes!("../assets/fonts/JetBrainsMono-Bold.ttf");
const FONT_ITALIC: &[u8] = include_bytes!("../assets/fonts/JetBrainsMono-Italic.ttf");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputFormat {
    Png,
    Svg,
}

impl OutputFormat {
    pub fn extension(self) -> &'static str {
        match self {
            OutputFormat::Png => "png",
            OutputFormat::Svg => "svg",
        }
    }
}

pub struct SnapRequest<'a> {
    /// Full document text.
    pub text: &'a str,
    /// File name shown in the window title bar, e.g. `main.rs`.
    pub file_name: Option<String>,
    /// File extension used for syntax detection.
    pub extension: Option<String>,
    /// LSP language id used for syntax detection (takes precedence).
    pub language_id: Option<String>,
    /// Zero-based, inclusive line span to snap. `None` snaps the whole file.
    pub lines: Option<(usize, usize)>,
    pub format: OutputFormat,
}

/// Renders the snapshot and writes it to disk, returning the written path.
pub fn snap(
    request: &SnapRequest,
    config: &Config,
    default_output_dir: Option<&Path>,
) -> Result<PathBuf> {
    let code = match request.lines {
        Some((start, end)) => slice_lines(request.text, start, end),
        None => request.text.to_string(),
    };
    let code = normalize(&code, config.tab_width);
    if code.trim().is_empty() {
        bail!("the selection is empty — select some code to snap");
    }

    let theme = highlight::theme(&config.theme);
    let lines = highlight::highlight(
        &code,
        request.language_id.as_deref(),
        request.extension.as_deref(),
        theme,
    )?;

    let title = config
        .window_title
        .clone()
        .or_else(|| request.file_name.clone());
    let svg = render::build_svg(&Snapshot {
        lines: &lines,
        theme,
        title: title.as_deref(),
        config,
    });

    let output_dir = resolve_output_dir(config, default_output_dir);
    fs::create_dir_all(&output_dir)
        .with_context(|| format!("failed to create output directory {}", output_dir.display()))?;

    let stem = request
        .file_name
        .as_deref()
        .and_then(|name| Path::new(name).file_stem())
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_else(|| "snippet".to_string());
    let path = output_dir.join(format!(
        "snapcode-{stem}-{}.{}",
        timestamp(),
        request.format.extension()
    ));

    match request.format {
        OutputFormat::Svg => fs::write(&path, svg.as_bytes())
            .with_context(|| format!("failed to write {}", path.display()))?,
        OutputFormat::Png => {
            let png = rasterize(&svg, config.scale)?;
            fs::write(&path, png).with_context(|| format!("failed to write {}", path.display()))?;
        }
    }
    Ok(path)
}

/// Rasterizes the SVG to a PNG using resvg with the bundled JetBrains Mono.
pub fn rasterize(svg: &str, scale: f32) -> Result<Vec<u8>> {
    let scale = if scale.is_finite() && scale > 0.0 {
        scale.clamp(0.25, 8.0)
    } else {
        2.0
    };

    let mut options = usvg::Options::default();
    {
        let fontdb = options.fontdb_mut();
        fontdb.load_font_data(FONT_REGULAR.to_vec());
        fontdb.load_font_data(FONT_BOLD.to_vec());
        fontdb.load_font_data(FONT_ITALIC.to_vec());
        fontdb.load_system_fonts();
        fontdb.set_monospace_family("JetBrains Mono");
    }
    options.font_family = "JetBrains Mono".to_string();

    let tree = usvg::Tree::from_str(svg, &options).context("failed to parse generated SVG")?;
    let size = tree.size();
    let width = ((size.width() * scale).ceil() as u32).max(1);
    let height = ((size.height() * scale).ceil() as u32).max(1);

    let mut pixmap =
        tiny_skia::Pixmap::new(width, height).context("failed to allocate image buffer")?;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    pixmap.encode_png().context("failed to encode PNG")
}

/// Returns the given zero-based, inclusive span of lines.
fn slice_lines(text: &str, start: usize, end: usize) -> String {
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    if lines.is_empty() {
        return String::new();
    }
    let start = start.min(lines.len() - 1);
    let end = end.clamp(start, lines.len() - 1);
    lines[start..=end].concat()
}

/// Expands hard tabs, strips the common leading indentation (so nested
/// selections sit flush like in Carbon), and drops blank edge lines.
fn normalize(code: &str, tab_width: usize) -> String {
    let expanded: Vec<String> = code
        .lines()
        .map(|line| expand_tabs(line, tab_width))
        .collect();

    let min_indent = expanded
        .iter()
        .filter(|line| !line.trim().is_empty())
        .map(|line| line.chars().take_while(|ch| *ch == ' ').count())
        .min()
        .unwrap_or(0);

    let mut lines: Vec<String> = expanded
        .iter()
        .map(|line| {
            let indent = line.chars().take_while(|ch| *ch == ' ').count();
            line[min_indent.min(indent)..].trim_end().to_string()
        })
        .collect();

    while lines.first().is_some_and(|line| line.is_empty()) {
        lines.remove(0);
    }
    while lines.last().is_some_and(|line| line.is_empty()) {
        lines.pop();
    }
    lines.join("\n")
}

fn expand_tabs(line: &str, tab_width: usize) -> String {
    let tab_width = tab_width.max(1);
    let mut out = String::with_capacity(line.len());
    let mut column = 0usize;
    for ch in line.chars() {
        if ch == '\t' {
            let spaces = tab_width - column % tab_width;
            out.extend(std::iter::repeat_n(' ', spaces));
            column += spaces;
        } else {
            out.push(ch);
            column += 1;
        }
    }
    out
}

fn resolve_output_dir(config: &Config, default_dir: Option<&Path>) -> PathBuf {
    if let Some(dir) = &config.output_dir {
        return expand_home(dir);
    }
    default_dir
        .map(Path::to_path_buf)
        .unwrap_or_else(std::env::temp_dir)
}

fn expand_home(path: &str) -> PathBuf {
    if let Some(rest) = path.strip_prefix("~/") {
        let home = std::env::var("HOME")
            .or_else(|_| std::env::var("USERPROFILE"))
            .ok();
        if let Some(home) = home {
            return PathBuf::from(home).join(rest);
        }
    }
    PathBuf::from(path)
}

/// `YYYYMMDD-HHMMSS` in UTC, without pulling in a date-time dependency.
fn timestamp() -> String {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0);
    let (year, month, day) = civil_from_days((seconds / 86_400) as i64);
    let rem = seconds % 86_400;
    format!(
        "{year:04}{month:02}{day:02}-{:02}{:02}{:02}",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

/// Howard Hinnant's `civil_from_days` algorithm.
fn civil_from_days(days_since_epoch: i64) -> (i64, u32, u32) {
    let z = days_since_epoch + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let day_of_era = (z - era * 146_097) as u64;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era as i64 + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let mp = (5 * day_of_year + 2) / 153;
    let day = (day_of_year - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if month <= 2 { year + 1 } else { year }, month, day)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slices_inclusive_line_spans() {
        let text = "one\ntwo\nthree\n";
        assert_eq!(slice_lines(text, 1, 2), "two\nthree\n");
        assert_eq!(slice_lines(text, 0, 0), "one\n");
        assert_eq!(slice_lines(text, 0, 99), text);
    }

    #[test]
    fn normalizes_indentation_and_tabs() {
        let code = "\t\tfn main() {\n\t\t\tprintln!();\n\t\t}\n";
        assert_eq!(normalize(code, 4), "fn main() {\n    println!();\n}");
    }

    #[test]
    fn renders_a_png() {
        let config = Config::default();
        let theme = highlight::theme(&config.theme);
        let lines =
            highlight::highlight("fn main() {}\n", Some("rust"), Some("rs"), theme).unwrap();
        let svg = render::build_svg(&Snapshot {
            lines: &lines,
            theme,
            title: Some("main.rs"),
            config: &config,
        });
        let png = rasterize(&svg, 1.0).unwrap();
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    }
}
