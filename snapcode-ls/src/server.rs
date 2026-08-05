//! The LSP plumbing: Zed asks for code actions on the current selection, we
//! offer "📸 snap as PNG/SVG", and execute them via `workspace/executeCommand`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use anyhow::Result;
use lsp_server::{Connection, ErrorCode, Message, Notification, Request, RequestId, Response};
use lsp_types::{
    CodeActionParams, DidChangeTextDocumentParams, DidCloseTextDocumentParams,
    DidOpenTextDocumentParams, ExecuteCommandParams, InitializeParams, MessageType, Range,
    ShowDocumentParams, ShowMessageParams, Url,
};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::config::Config;
use crate::snap::{self, OutputFormat, SnapRequest};

pub const COMMAND_SNAP_PNG: &str = "snapcode.snapPng";
pub const COMMAND_SNAP_SVG: &str = "snapcode.snapSvg";

struct Document {
    text: String,
    language_id: Option<String>,
}

#[derive(Deserialize)]
struct SnapArguments {
    uri: Url,
    range: Range,
}

pub fn run() -> Result<()> {
    let (connection, io_threads) = Connection::stdio();

    let capabilities = json!({
        "textDocumentSync": 1,
        "codeActionProvider": true,
        "executeCommandProvider": {
            "commands": [COMMAND_SNAP_PNG, COMMAND_SNAP_SVG],
        },
    });

    let initialize_params = connection.initialize(capabilities)?;
    let initialize_params: InitializeParams = serde_json::from_value(initialize_params)?;

    let config = Config::from_value(initialize_params.initialization_options.clone());
    let root = workspace_root(&initialize_params);

    let result = {
        let mut server = Server {
            connection: &connection,
            documents: HashMap::new(),
            config,
            root,
            next_request_id: 1_000_000,
        };
        server.main_loop()
    };

    // Drop the connection so the writer thread sees a closed channel and
    // `join` doesn't block forever.
    drop(connection);
    io_threads.join()?;
    result
}

#[allow(deprecated)] // `root_uri` is deprecated in LSP but still what Zed sends.
fn workspace_root(params: &InitializeParams) -> Option<PathBuf> {
    params
        .workspace_folders
        .as_ref()
        .and_then(|folders| folders.first())
        .and_then(|folder| folder.uri.to_file_path().ok())
        .or_else(|| {
            params
                .root_uri
                .as_ref()
                .and_then(|uri| uri.to_file_path().ok())
        })
}

struct Server<'a> {
    connection: &'a Connection,
    documents: HashMap<Url, Document>,
    config: Config,
    root: Option<PathBuf>,
    next_request_id: i32,
}

impl Server<'_> {
    fn main_loop(&mut self) -> Result<()> {
        for message in &self.connection.receiver {
            match message {
                Message::Request(request) => {
                    if self.connection.handle_shutdown(&request)? {
                        return Ok(());
                    }
                    self.handle_request(request)?;
                }
                Message::Notification(notification) => self.handle_notification(notification),
                // Replies to our own window/showDocument requests.
                Message::Response(_) => {}
            }
        }
        Ok(())
    }

    fn handle_request(&mut self, request: Request) -> Result<()> {
        let response = match request.method.as_str() {
            "textDocument/codeAction" => match serde_json::from_value(request.params) {
                Ok(params) => Response::new_ok(request.id, self.code_actions(params)),
                Err(err) => invalid_params(request.id, err),
            },
            "workspace/executeCommand" => match serde_json::from_value(request.params) {
                Ok(params) => {
                    match self.execute_command(&params) {
                        Ok(path) => {
                            self.show_message(
                                MessageType::INFO,
                                format!("📸 Snapped! Saved to {}", path.display()),
                            );
                            self.show_document(&path);
                        }
                        Err(err) => {
                            self.show_message(
                                MessageType::ERROR,
                                format!("Snapcode failed: {err:#}"),
                            );
                        }
                    }
                    Response::new_ok(request.id, Value::Null)
                }
                Err(err) => invalid_params(request.id, err),
            },
            other => Response::new_err(
                request.id,
                ErrorCode::MethodNotFound as i32,
                format!("unhandled method: {other}"),
            ),
        };
        self.connection.sender.send(Message::Response(response))?;
        Ok(())
    }

    fn handle_notification(&mut self, notification: Notification) {
        match notification.method.as_str() {
            "textDocument/didOpen" => {
                if let Ok(params) =
                    serde_json::from_value::<DidOpenTextDocumentParams>(notification.params)
                {
                    let document = params.text_document;
                    self.documents.insert(
                        document.uri,
                        Document {
                            text: document.text,
                            language_id: Some(document.language_id),
                        },
                    );
                }
            }
            "textDocument/didChange" => {
                if let Ok(params) =
                    serde_json::from_value::<DidChangeTextDocumentParams>(notification.params)
                {
                    // Full sync: the last change contains the whole document.
                    if let Some(change) = params.content_changes.into_iter().last() {
                        let uri = params.text_document.uri;
                        match self.documents.get_mut(&uri) {
                            Some(document) => document.text = change.text,
                            None => {
                                self.documents.insert(
                                    uri,
                                    Document {
                                        text: change.text,
                                        language_id: None,
                                    },
                                );
                            }
                        }
                    }
                }
            }
            "textDocument/didClose" => {
                if let Ok(params) =
                    serde_json::from_value::<DidCloseTextDocumentParams>(notification.params)
                {
                    self.documents.remove(&params.text_document.uri);
                }
            }
            _ => {}
        }
    }

    fn code_actions(&self, params: CodeActionParams) -> Value {
        let target = if params.range.start == params.range.end {
            "file"
        } else {
            "selection"
        };
        let arguments = json!([{ "uri": params.text_document.uri, "range": params.range }]);
        json!([
            {
                "title": format!("📸 Snapcode: snap {target} as PNG"),
                "command": {
                    "title": "Snap as PNG",
                    "command": COMMAND_SNAP_PNG,
                    "arguments": arguments,
                },
            },
            {
                "title": format!("📸 Snapcode: snap {target} as SVG"),
                "command": {
                    "title": "Snap as SVG",
                    "command": COMMAND_SNAP_SVG,
                    "arguments": arguments,
                },
            },
        ])
    }

    fn execute_command(&mut self, params: &ExecuteCommandParams) -> Result<PathBuf> {
        let format = match params.command.as_str() {
            COMMAND_SNAP_PNG => OutputFormat::Png,
            COMMAND_SNAP_SVG => OutputFormat::Svg,
            other => anyhow::bail!("unknown command: {other}"),
        };
        let argument = params
            .arguments
            .first()
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("missing command arguments"))?;
        let SnapArguments { uri, range } = serde_json::from_value(argument)?;

        let (text, language_id) = self.document_text(&uri)?;
        let file_path = uri.to_file_path().ok();
        let file_name = file_path
            .as_ref()
            .and_then(|path| path.file_name())
            .map(|name| name.to_string_lossy().into_owned());
        let extension = file_path
            .as_ref()
            .and_then(|path| path.extension())
            .map(|ext| ext.to_string_lossy().into_owned());

        let default_dir = self.root.clone().or_else(|| {
            file_path
                .as_ref()
                .and_then(|path| path.parent().map(Path::to_path_buf))
        });

        let request = SnapRequest {
            text: &text,
            file_name,
            extension,
            language_id,
            lines: line_span(&range),
            format,
        };
        snap::snap(&request, &self.config, default_dir.as_deref())
    }

    fn document_text(&self, uri: &Url) -> Result<(String, Option<String>)> {
        if let Some(document) = self.documents.get(uri) {
            return Ok((document.text.clone(), document.language_id.clone()));
        }
        let path = uri
            .to_file_path()
            .map_err(|()| anyhow::anyhow!("cannot resolve {uri} to a local file"))?;
        let text = std::fs::read_to_string(&path)?;
        Ok((text, None))
    }

    fn show_message(&self, typ: MessageType, message: String) {
        let notification = Notification::new(
            "window/showMessage".to_string(),
            ShowMessageParams { typ, message },
        );
        self.connection
            .sender
            .send(Message::Notification(notification))
            .ok();
    }

    /// Politely asks the client to open the snapshot (Zed shows images
    /// in a native viewer). Harmless if the client ignores it.
    fn show_document(&mut self, path: &Path) {
        let Ok(uri) = Url::from_file_path(path) else {
            return;
        };
        self.next_request_id += 1;
        let request = Request::new(
            RequestId::from(self.next_request_id),
            "window/showDocument".to_string(),
            ShowDocumentParams {
                uri,
                external: Some(false),
                take_focus: Some(true),
                selection: None,
            },
        );
        self.connection.sender.send(Message::Request(request)).ok();
    }
}

/// Converts an LSP selection into a zero-based inclusive line span,
/// expanding to whole lines. An empty selection means "the whole file".
fn line_span(range: &Range) -> Option<(usize, usize)> {
    if range.start == range.end {
        return None;
    }
    let start = range.start.line as usize;
    let mut end = range.end.line as usize;
    // A selection ending at column 0 doesn't visually include that line.
    if range.end.character == 0 && end > start {
        end -= 1;
    }
    Some((start, end))
}

fn invalid_params(id: RequestId, err: serde_json::Error) -> Response {
    Response::new_err(id, ErrorCode::InvalidParams as i32, err.to_string())
}
