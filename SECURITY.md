# Security Policy

Quinti is built for sensitive documents — contracts, tax filings, medical records, and identity documents — where privacy and safety are non-negotiable.

## Supported Versions

| Version | Supported |
| :--- | :---: |
| Latest release | Yes |

## Security Architecture

- **Memory Safety (`#![forbid(unsafe_code)]`)**: `crates/pdf-core`, `apps/cli`, and `apps/desktop/src-tauri` forbid `unsafe` Rust at compile time, with zero native C/C++ PDFium or Poppler shared libraries.
- **Release Binary Hardening**: Release builds compile with `overflow-checks = true`, `lto = "fat"`, `strip = true`, and `panic = "abort"` to prevent silent integer wraparound on hostile PDFs and remove debug symbols and unwind metadata.
- **No Network by Default**: The Tauri 2 desktop app enforces a strict Content Security Policy (`script-src 'self'`, `object-src 'none'`). Its interface can only connect to one address: the GitHub release information of this project, asked only when the user looks for a new version. It uses least-privilege Tauri capabilities. See [PRIVACY](PRIVACY.md).
- **Opt-In Sandboxed MCP Server**: `quinti mcp` binds no network ports, runs only over stdin/stdout when launched by an AI client, and supports strict access gating:
  - `--read-root <DIR>` — canonicalizes and jails every input path inside approved read directories (blocks `../` and symlink escapes).
  - `--write-root <DIR>` — canonicalizes and jails every output path inside approved write directories.
  - `--read-only` — disables and hides all mutating/exporting tools.
  - `--max-file-mb <N>` — rejects oversized hostile inputs before parsing (default `100` MB).
- **Signing Keys**: Digital signatures use the certificate for the moment of signing only. Passwords are not stored, and keys installed in Windows never leave it.
- **Verified Checksums**: The release workflow publishes `SHA256SUMS.txt` with every release, so installers and binaries can be verified before execution.

## Reporting a Vulnerability

Please **do not** open a public GitHub issue for security vulnerabilities.

Instead, report vulnerabilities privately via **GitHub Security Advisories** on `joaquin98gv/quinti` (**Security → Advisories → Report a vulnerability**). Include:
1. Affected component (`pdf-core`, `quinti-cli`, `mcp`, or `quinti-desktop`) and version.
2. Minimal reproduction steps or sample malformed PDF.
3. Expected vs. observed impact.

We aim to acknowledge reports within 48 hours and ship a patched release as quickly as possible.
