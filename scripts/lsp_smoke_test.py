#!/usr/bin/env python3
"""End-to-end smoke test: drives snapcode-ls through a real LSP session.

Usage: python3 scripts/lsp_smoke_test.py [path-to-snapcode-ls]
"""

import glob
import json
import subprocess
import sys
import tempfile

BINARY = sys.argv[1] if len(sys.argv) > 1 else "snapcode-ls/target/release/snapcode-ls"

workspace = tempfile.mkdtemp(prefix="snapcode-smoke-")
source = 'def greet(name):\n    return f"hello {name}"\n\nprint(greet("zed"))\n'
uri = f"file://{workspace}/demo.py"
selection = {"start": {"line": 0, "character": 0}, "end": {"line": 1, "character": 25}}


def message(payload: dict) -> bytes:
    body = json.dumps({"jsonrpc": "2.0", **payload}).encode()
    return b"Content-Length: %d\r\n\r\n%b" % (len(body), body)


session = b"".join(
    [
        message(
            {
                "id": 1,
                "method": "initialize",
                "params": {
                    "processId": None,
                    "rootUri": f"file://{workspace}",
                    "capabilities": {},
                    "initializationOptions": {"line_numbers": True},
                },
            }
        ),
        message({"method": "initialized", "params": {}}),
        message(
            {
                "method": "textDocument/didOpen",
                "params": {
                    "textDocument": {
                        "uri": uri,
                        "languageId": "python",
                        "version": 1,
                        "text": source,
                    }
                },
            }
        ),
        message(
            {
                "id": 2,
                "method": "textDocument/codeAction",
                "params": {
                    "textDocument": {"uri": uri},
                    "range": selection,
                    "context": {"diagnostics": []},
                },
            }
        ),
        message(
            {
                "id": 3,
                "method": "workspace/executeCommand",
                "params": {
                    "command": "snapcode.snapPng",
                    "arguments": [{"uri": uri, "range": selection}],
                },
            }
        ),
        message({"id": 4, "method": "shutdown", "params": None}),
        message({"method": "exit", "params": None}),
    ]
)

proc = subprocess.run(
    [BINARY], input=session, stdout=subprocess.PIPE, timeout=120, check=False
)
stdout = proc.stdout.decode(errors="replace")
print(stdout)

assert proc.returncode == 0, f"server exited with {proc.returncode}"
assert '"codeActionProvider":true' in stdout.replace(" ", ""), "missing capabilities"
assert "snap selection as PNG" in stdout, "missing code action"
assert "Snapped!" in stdout, "snapshot not confirmed via window/showMessage"
pngs = glob.glob(f"{workspace}/snapcode-*.png")
assert pngs, "no PNG written to the workspace root"
print(f"\nOK: wrote {pngs[0]}")
