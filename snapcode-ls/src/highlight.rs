use std::sync::OnceLock;

use anyhow::Result;
use syntect::easy::HighlightLines;
use syntect::highlighting::{Style, Theme, ThemeSet};
use syntect::parsing::{SyntaxReference, SyntaxSet};
use syntect::util::LinesWithEndings;

pub const DEFAULT_THEME: &str = "base16-ocean.dark";

/// One source line as a list of styled spans.
pub type StyledLine = Vec<(Style, String)>;

fn syntax_set() -> &'static SyntaxSet {
    static SET: OnceLock<SyntaxSet> = OnceLock::new();
    SET.get_or_init(SyntaxSet::load_defaults_newlines)
}

fn theme_set() -> &'static ThemeSet {
    static SET: OnceLock<ThemeSet> = OnceLock::new();
    SET.get_or_init(ThemeSet::load_defaults)
}

/// Looks up a theme by name, falling back to the default.
pub fn theme(name: &str) -> &'static Theme {
    let themes = theme_set();
    themes
        .themes
        .get(name)
        .unwrap_or_else(|| &themes.themes[DEFAULT_THEME])
}

pub fn available_themes() -> Vec<String> {
    theme_set().themes.keys().cloned().collect()
}

fn find_syntax(
    code: &str,
    language_id: Option<&str>,
    extension: Option<&str>,
) -> &'static SyntaxReference {
    let syntaxes = syntax_set();
    language_id
        .and_then(|id| syntaxes.find_syntax_by_token(id))
        .or_else(|| extension.and_then(|ext| syntaxes.find_syntax_by_extension(ext)))
        .or_else(|| {
            code.lines()
                .next()
                .and_then(|line| syntaxes.find_syntax_by_first_line(line))
        })
        .unwrap_or_else(|| syntaxes.find_syntax_plain_text())
}

/// Syntax-highlights `code`, returning styled spans per line.
///
/// The language is detected from the LSP `languageId` first, then the file
/// extension, then the first line (e.g. shebangs), falling back to plain text.
pub fn highlight(
    code: &str,
    language_id: Option<&str>,
    extension: Option<&str>,
    theme: &Theme,
) -> Result<Vec<StyledLine>> {
    let syntaxes = syntax_set();
    let syntax = find_syntax(code, language_id, extension);
    let mut highlighter = HighlightLines::new(syntax, theme);

    let mut lines = Vec::new();
    for line in LinesWithEndings::from(code) {
        let regions = highlighter.highlight_line(line, syntaxes)?;
        lines.push(
            regions
                .into_iter()
                .map(|(style, text)| (style, text.trim_end_matches(['\r', '\n']).to_string()))
                .collect(),
        );
    }
    if lines.is_empty() {
        lines.push(Vec::new());
    }
    Ok(lines)
}
