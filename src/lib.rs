//! Snapcode — 📸 Polaroid for your code, in Zed.
//!
//! This is the WebAssembly side of the extension. Zed compiles it to
//! `wasm32-wasip2` and asks it how to launch the `snapcode-ls` language
//! server, which renders the actual snapshots (Zed extensions cannot open
//! webviews like Polacode does in VS Code, so all image generation happens
//! in the companion server via code actions).
//!
//! Server binary resolution order:
//!   1. `lsp.snapcode-ls.binary.path` from Zed settings
//!   2. `snapcode-ls` found on `$PATH` (e.g. `cargo install --path snapcode-ls`)
//!   3. Pre-built binary downloaded from GitHub releases (cached per version)

use std::fs;
use zed_extension_api::settings::LspSettings;
use zed_extension_api::{self as zed, LanguageServerId, Result};

/// GitHub repository that hosts pre-built `snapcode-ls` release binaries.
const GITHUB_REPO: &str = "mishalturkane/snapcode";
const SERVER_BINARY: &str = "snapcode-ls";

struct SnapcodeExtension {
    cached_binary_path: Option<String>,
}

impl SnapcodeExtension {
    fn language_server_binary_path(
        &mut self,
        language_server_id: &LanguageServerId,
        worktree: &zed::Worktree,
    ) -> Result<String> {
        // 1. Explicit path from settings.
        if let Ok(lsp_settings) = LspSettings::for_worktree(SERVER_BINARY, worktree) {
            if let Some(path) = lsp_settings.binary.and_then(|binary| binary.path) {
                return Ok(path);
            }
        }

        // 2. Binary on $PATH.
        if let Some(path) = worktree.which(SERVER_BINARY) {
            return Ok(path);
        }

        // 3. Previously downloaded binary.
        if let Some(path) = &self.cached_binary_path {
            if fs::metadata(path).is_ok_and(|stat| stat.is_file()) {
                return Ok(path.clone());
            }
        }

        // 4. Download a pre-built binary from GitHub releases.
        zed::set_language_server_installation_status(
            language_server_id,
            &zed::LanguageServerInstallationStatus::CheckingForUpdate,
        );
        let release = zed::latest_github_release(
            GITHUB_REPO,
            zed::GithubReleaseOptions {
                require_assets: true,
                pre_release: false,
            },
        )
        .map_err(|err| {
            format!(
                "failed to find a snapcode-ls release: {err}. \
                 You can install it manually with \
                 `cargo install --git https://github.com/{GITHUB_REPO} snapcode-ls` \
                 so it is available on your PATH."
            )
        })?;

        let (platform, arch) = zed::current_platform();
        let asset_name = format!(
            "snapcode-ls-{arch}-{os}.{ext}",
            arch = match arch {
                zed::Architecture::Aarch64 => "aarch64",
                zed::Architecture::X86 => "x86",
                zed::Architecture::X8664 => "x86_64",
            },
            os = match platform {
                zed::Os::Mac => "macos",
                zed::Os::Linux => "linux",
                zed::Os::Windows => "windows",
            },
            ext = match platform {
                zed::Os::Windows => "zip",
                _ => "tar.gz",
            },
        );

        let asset = release
            .assets
            .iter()
            .find(|asset| asset.name == asset_name)
            .ok_or_else(|| format!("no release asset found matching {asset_name:?}"))?;

        let version_dir = format!("snapcode-ls-{}", release.version);
        let binary_path = format!(
            "{version_dir}/{SERVER_BINARY}{suffix}",
            suffix = match platform {
                zed::Os::Windows => ".exe",
                _ => "",
            }
        );

        if !fs::metadata(&binary_path).is_ok_and(|stat| stat.is_file()) {
            zed::set_language_server_installation_status(
                language_server_id,
                &zed::LanguageServerInstallationStatus::Downloading,
            );

            zed::download_file(
                &asset.download_url,
                &version_dir,
                match platform {
                    zed::Os::Windows => zed::DownloadedFileType::Zip,
                    _ => zed::DownloadedFileType::GzipTar,
                },
            )
            .map_err(|err| format!("failed to download {asset_name}: {err}"))?;

            zed::make_file_executable(&binary_path)?;

            zed::set_language_server_installation_status(
                language_server_id,
                &zed::LanguageServerInstallationStatus::None,
            );

            // Clean up binaries from older releases.
            if let Ok(entries) = fs::read_dir(".") {
                for entry in entries.flatten() {
                    let name = entry.file_name();
                    let name = name.to_string_lossy();
                    if name.starts_with("snapcode-ls-") && name != version_dir {
                        fs::remove_dir_all(entry.path()).ok();
                    }
                }
            }
        }

        self.cached_binary_path = Some(binary_path.clone());
        Ok(binary_path)
    }
}

impl zed::Extension for SnapcodeExtension {
    fn new() -> Self {
        Self {
            cached_binary_path: None,
        }
    }

    fn language_server_command(
        &mut self,
        language_server_id: &LanguageServerId,
        worktree: &zed::Worktree,
    ) -> Result<zed::Command> {
        let args = LspSettings::for_worktree(SERVER_BINARY, worktree)
            .ok()
            .and_then(|settings| settings.binary)
            .and_then(|binary| binary.arguments)
            .unwrap_or_default();

        Ok(zed::Command {
            command: self.language_server_binary_path(language_server_id, worktree)?,
            args,
            env: Default::default(),
        })
    }

    fn language_server_initialization_options(
        &mut self,
        _language_server_id: &LanguageServerId,
        worktree: &zed::Worktree,
    ) -> Result<Option<zed::serde_json::Value>> {
        Ok(LspSettings::for_worktree(SERVER_BINARY, worktree)
            .ok()
            .and_then(|settings| settings.initialization_options))
    }
}

zed::register_extension!(SnapcodeExtension);
