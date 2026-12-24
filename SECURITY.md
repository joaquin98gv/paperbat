# Security Policy

Paperbat is built for sensitive documents — contracts, tax filings, medical records, and identity documents — where privacy and safety are non-negotiable.

## Supported Versions

| Version | Supported |
| :--- | :---: |
| `1.0.x` | Yes |

## Security Architecture

- **Memory Safety (`#![forbid(unsafe_code)]`)**: `crates/pdf-core`, `apps/cli`, and `apps/desktop/src-tauri` forbid `unsafe` Rust at compile time, with zero native C/C++ PDFium or Poppler shared libraries.
- **Release Binary Hardening**: Release builds compile with `overflow-checks = true`, `lto = "fat"`, `strip = true`, and `panic = "abort"` to prevent silent integer wraparound on hostile PDFs and remove debug symbols and unwind metadata.
- **Zero-Network Desktop Sandbox**: The Tauri 2 desktop app enforces a strict Content Security Policy (`connect-src 'none'`, `script-src 'self'`, `object-src 'none'`), ships with production source maps disabled (`sourcemap: false`), uses least-privilege Tauri capabilities, and wipes session temp files on clean exit.
- **Opt-In Sandboxed MCP Server**: `paperbat mcp` binds no network ports, runs only over stdin/stdout when launched by an AI client, and supports strict access gating:
  - `--read-root <DIR>` — canonicalizes and jails every input path inside approved read directories (blocks `../` and symlink escapes).
  - `--write-root <DIR>` — canonicalizes and jails every output path inside approved write directories.
  - `--read-only` — disables and hides all mutating/exporting tools.
  - `--max-file-mb <N>` — rejects oversized hostile inputs before parsing (default `100` MB).
- **Verified Checksums**: Every GitHub Release includes `SHA256SUMS.txt` so installers and binaries can be verified before execution.

## Reporting a Vulnerability

Please **do not** open a public GitHub issue for security vulnerabilities.

Instead, report vulnerabilities privately via **GitHub Security Advisories** on `joaquin98gv/paperbat` (**Security → Advisories → Report a vulnerability**). Include:
1. Affected component (`pdf-core`, `paperbat-cli`, `mcp`, or `paperbat-desktop`) and version.
2. Minimal reproduction steps or sample malformed PDF.
3. Expected vs. observed impact.

We aim to acknowledge reports within 48 hours and ship a patched release as quickly as possible.
