use serde::Deserialize;

/// Appearance and behavior settings for snapshots.
///
/// These are passed by the Zed extension as LSP `initializationOptions`,
/// which users configure in their Zed `settings.json`:
///
/// ```json
/// {
///   "lsp": {
///     "snapcode-ls": {
///       "initialization_options": {
///         "theme": "base16-ocean.dark",
///         "background": "#667eea,#764ba2",
///         "line_numbers": true
///       }
///     }
///   }
/// }
/// ```
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct Config {
    /// syntect theme name. Run `snapcode-ls --themes` for the available ones.
    pub theme: String,
    /// Backdrop behind the window: `"#rrggbb"` for a solid color, a
    /// comma-separated list of colors for a gradient, or `"transparent"`.
    pub background: String,
    /// Space between the window and the image edge, in pixels.
    pub padding: f32,
    /// Code font size in pixels.
    pub font_size: f32,
    /// Render a line-number gutter.
    pub line_numbers: bool,
    /// Render macOS-style traffic-light window controls.
    pub window_controls: bool,
    /// Fixed window title. Defaults to the file name.
    pub window_title: Option<String>,
    /// Drop shadow under the window.
    pub shadow: bool,
    /// Window corner radius in pixels.
    pub corner_radius: f32,
    /// PNG supersampling factor (2.0 = retina-crisp).
    pub scale: f32,
    /// Width used when expanding hard tabs.
    pub tab_width: usize,
    /// Where images are saved. Defaults to the workspace root, so snapshots
    /// show up right in Zed's project panel. Supports `~/` expansion.
    pub output_dir: Option<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            theme: "base16-ocean.dark".into(),
            background: "#667eea,#764ba2".into(),
            padding: 48.0,
            font_size: 14.0,
            line_numbers: false,
            window_controls: true,
            window_title: None,
            shadow: true,
            corner_radius: 12.0,
            scale: 2.0,
            tab_width: 4,
            output_dir: None,
        }
    }
}

impl Config {
    pub fn from_value(value: Option<serde_json::Value>) -> Self {
        value
            .and_then(|value| serde_json::from_value(value).ok())
            .unwrap_or_default()
    }
}
