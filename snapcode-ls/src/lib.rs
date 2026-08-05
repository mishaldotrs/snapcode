//! snapcode-ls — the rendering engine behind the Snapcode Zed extension.
//!
//! A tiny language server whose only job is to offer "📸 snap this code"
//! code actions and turn the selected lines into beautiful, Polacode-style
//! PNG/SVG images:
//!
//! - [`server`]    — the LSP plumbing (code actions + executeCommand)
//! - [`highlight`] — syntax highlighting via syntect
//! - [`render`]    — builds the polaroid-style SVG (window chrome, shadow, …)
//! - [`snap`]      — orchestration: slice selection, highlight, render, save
//! - [`config`]    — user-tweakable appearance settings

pub mod config;
pub mod highlight;
pub mod render;
pub mod server;
pub mod snap;
