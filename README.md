<p align="center">
  <picture>
    <source media="(prefers-color-scheme: light)" srcset="docs/wordmark-light.png">
    <img src="docs/wordmark.png" alt="Paperbat, estudio de PDF sin internet" width="720">
  </picture>
</p>

Editor de PDF para escritorio, línea de comandos y agentes de IA (MCP), escrito en Rust. Los documentos se procesan en tu equipo: no hay cuentas, servidores ni telemetría.

Este proyecto parte de [Paperbat de TargetZero1](https://github.com/TargetZero1/paperbat) (MIT) y sigue su propio camino. Los cambios están en el [CHANGELOG](CHANGELOG.md).

## Qué hace

| | |
| :--- | :--- |
| **Editar** | Cambiar, mover o borrar el texto y las imágenes del PDF, buscar y reemplazar, agregar texto, imágenes, notas, resaltados, dibujos y sellos |
| **Tachar** | Tapar una zona o buscar un dato y taparlo en todo el documento. El texto y los píxeles se borran del archivo, no solo se cubren |
| **Reconocer texto (OCR)** | Vuelve buscables las páginas escaneadas, con los idiomas instalados en Windows |
| **Exportar** | Excel con las tablas en celdas, Word con tablas, Markdown, HTML, PNG, JPEG y texto |
| **Organizar** | Unir (conserva marcadores y formularios), dividir, ordenar, rotar, recortar, comprimir, numerar páginas |
| **Firmar y proteger** | Firma dibujada o escrita, cifrado AES-256, quitar contraseña, limpiar metadatos |
| **Revisar** | Comparar dos versiones, auditoría de impresión, marcadores, formularios, resumen |

La aplicación arranca en español y se puede cambiar a otros nueve idiomas; las partes más nuevas solo están en español e inglés.

### Límites que conviene conocer

- El OCR solo funciona en Windows 10 y 11, y depende de la calidad del escaneo. Los idiomas se agregan en *Configuración > Hora e idioma*.
- "Buscar y tachar" encuentra lo que se puede leer como texto. En un documento escaneado, pasa primero el OCR; si quedan páginas sin texto, el programa lo avisa. Revisa siempre el resultado antes de compartirlo.
- Las tablas se detectan por sus bordes o por la alineación de las columnas. Las muy irregulares pueden necesitar retoques en Excel.

## Compilar

Necesitas Rust 1.92 o posterior. No hace falta Node.js.

```sh
git clone https://github.com/joaquin98gv/paperbat.git
cd paperbat
cargo build --release -p paperbat-cli      # línea de comandos y servidor MCP

rustup target add wasm32-unknown-unknown
cargo install trunk tauri-cli
cd apps/desktop/src-tauri
cargo tauri build                          # aplicación e instaladores
```

## Línea de comandos

```sh
paperbat sample -o demo.pdf --pages 10
paperbat inspect demo.pdf --json
paperbat text demo.pdf --pages "1-3, 5"
paperbat search demo.pdf "invoice"
paperbat preflight demo.pdf --json
paperbat summary demo.pdf --max-points 5
paperbat export-docx demo.pdf -o demo.docx
paperbat export-xlsx demo.pdf -o demo.xlsx
paperbat export-md demo.pdf -o demo.md
paperbat export-html demo.pdf -o demo.html
paperbat to-images demo.pdf -o ./pages --dpi 150
paperbat from-images -o album.pdf a.png b.jpg
paperbat merge -o combined.pdf a.pdf b.pdf
paperbat split demo.pdf --pages "1-2, 5" -o subset.pdf
paperbat burst demo.pdf --pages-per-chunk 2 -o ./chunks
paperbat rotate demo.pdf --degrees 90 -o rotated.pdf
paperbat compress heavy.pdf -o small.pdf --preset balanced
paperbat crop demo.pdf --top 0.05 --bottom 0.05 -o c.pdf
paperbat bates demo.pdf --prefix "EXH-" --page-numbers -o b.pdf
paperbat watermark demo.pdf -t "CONFIDENTIAL" -o wm.pdf
paperbat sign demo.pdf --signature sig.png -o signed.pdf
paperbat insert-blank demo.pdf --after 1 -o plus.pdf
paperbat insert-image demo.pdf --image logo.png -o img.pdf
paperbat protect demo.pdf -p secret -o locked.pdf
paperbat unlock locked.pdf -p secret -o unlocked.pdf
paperbat ocr escaneado.pdf -o con-texto.pdf --lang es
paperbat redact demo.pdf --text "dato privado" -o tapado.pdf
paperbat sanitize demo.pdf -o clean.pdf
paperbat compare v1.pdf v2.pdf --page 1 --diff-output d.png
paperbat bookmarks demo.pdf --json
paperbat forms demo.pdf --json
paperbat fill-forms form.pdf --field Name=Alice -o out.pdf
paperbat mcp
```

`paperbat --help` muestra todos los comandos, y `paperbat <comando> --help` sus opciones.

## Agentes de IA (MCP)

`paperbat mcp` expone 25 herramientas por entrada y salida estándar, sin abrir puertos. Se puede limitar a ciertas carpetas:

```sh
claude mcp add --scope user paperbat -- /ruta/paperbat.exe mcp --read-root /ruta/pdfs --write-root /ruta/pdfs/salida
```

| Opción | Para qué sirve |
| :--- | :--- |
| `--read-root <DIR>` | Solo permite leer dentro de esa carpeta (se puede repetir) |
| `--write-root <DIR>` | Solo permite escribir dentro de esa carpeta (se puede repetir) |
| `--read-only` | Oculta las herramientas que modifican o exportan |
| `--max-file-mb <N>` | Rechaza archivos más grandes (100 MB por defecto) |

## Estructura

```text
crates/pdf-core/          motor de PDF, sin código unsafe
apps/cli/                 línea de comandos y servidor MCP
apps/desktop/src-ui/      interfaz (Leptos, WebAssembly)
apps/desktop/src-tauri/   aplicación de escritorio (Tauri 2)
```

Antes de proponer un cambio, corre `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings` y `cargo test -p pdf-core -p paperbat-cli`. Más detalles en [CONTRIBUTING](CONTRIBUTING.md) y [SECURITY](SECURITY.md).

## Licencia

[MIT](LICENSE).
