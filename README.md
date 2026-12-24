<p align="center">
  <picture>
    <source media="(prefers-color-scheme: light)" srcset="docs/wordmark-light.png">
    <img src="docs/wordmark.png" alt="Quinti, estudio de PDF sin internet" width="720">
  </picture>
</p>

Editor de PDF para escritorio, línea de comandos y agentes de IA (MCP), escrito en Rust. Los documentos se procesan en tu equipo: no hay cuentas, servidores ni telemetría.

El nombre viene de *q'inti*, colibrí en quechua.

Este proyecto parte de [Paperbat de TargetZero1](https://github.com/TargetZero1/paperbat) (MIT) y sigue su propio camino. Los cambios están en el [CHANGELOG](CHANGELOG.md).

## Descargar

Para Windows 10 y 11: baja el archivo `Quinti_…_x64-setup.exe` de la [última versión](https://github.com/joaquin98gv/quinti/releases/latest) y ábrelo. Si ya tienes Quinti, lo actualiza.

El instalador todavía no está firmado, así que Windows puede mostrar un aviso azul: *Más información > Ejecutar de todas formas*. Para comprobar que el archivo es el original, compara el resultado de `Get-FileHash` en PowerShell con `SHA256SUMS.txt`, que está en la misma página.

Ahí mismo están la versión portátil, el `.msi` para administradores y la línea de comandos para Windows y Linux.

## Qué hace

| | |
| :--- | :--- |
| **Editar** | Cambiar párrafos completos, mover o borrar textos e imágenes, buscar y reemplazar, agregar texto, imágenes, notas, resaltados, dibujos y sellos |
| **Leer y comentar** | Una página, dos o como libro; enlaces que se pueden pulsar; comentarios con respuestas; impresión a tamaño real con vista previa |
| **Convertir** | Abrir Word, Excel y PowerPoint como PDF. Exportar a Excel con las tablas en celdas, Word con tablas, PowerPoint, Markdown, HTML, PNG, JPEG y texto |
| **Firmar** | Firma digital con certificado (archivo `.pfx` o instalado en Windows), comprobar firmas de otros, firma dibujada o escrita |
| **Formularios** | Crear campos de texto, casillas, opciones y listas; rellenarlos |
| **Tachar** | Tapar una zona o buscar un dato y taparlo en todo el documento. El texto y los píxeles se borran del archivo, no solo se cubren |
| **Reconocer texto (OCR)** | Vuelve buscables las páginas escaneadas, con los idiomas instalados en Windows |
| **Organizar** | Unir (conserva marcadores y formularios), dividir, ordenar, rotar, recortar, comprimir, numerar páginas |
| **Proteger** | Cifrado AES-256, quitar contraseña, limpiar metadatos |
| **Archivar y accesibilidad** | Convertir a PDF/A-2b, preparar para lectores de pantalla (estructura, título, idioma y descripción de imágenes) |
| **Revisar** | Comparar dos versiones, auditoría de impresión, marcadores, resumen |

La aplicación está en español y en inglés.

![Comentarios con respuestas al costado del documento](docs/images/comentarios.png)

| Dos páginas | Firmas digitales |
| :---: | :---: |
| ![Vista de dos páginas](docs/images/dos-paginas.png) | ![Panel con una firma comprobada](docs/images/firmas.png) |

### Límites que conviene conocer

- El OCR solo funciona en Windows 10 y 11, y depende de la calidad del escaneo. Los idiomas se agregan en *Configuración > Hora e idioma*.
- "Buscar y tachar" encuentra lo que se puede leer como texto. En un documento escaneado, pasa primero el OCR; si quedan páginas sin texto, el programa lo avisa. Revisa siempre el resultado antes de compartirlo.
- Las tablas se detectan por sus bordes o por la alineación de las columnas. Las muy irregulares pueden necesitar retoques en Excel.
- La firma digital sigue el formato PAdES, sin sello de tiempo: la fecha es la del equipo. Firma al final, porque cualquier cambio posterior invalida la firma.
- Excel y PowerPoint se convierten con lo esencial: texto, tablas, colores, imágenes y formas simples. Los gráficos, SmartArt y animaciones no se dibujan. Los formatos antiguos (`.doc`, `.xls`, `.ppt`) no se abren.
- Preparar un documento para lectores de pantalla deduce títulos, párrafos, listas y tablas por su aspecto; conviene revisarlo. No declara conformidad con PDF/UA.
- La única conexión que existe es buscar una versión nueva en GitHub, y solo si tú la pides o la activas. Más en [PRIVACIDAD](PRIVACY.md).

## Compilar

Necesitas Rust 1.92 o posterior. No hace falta Node.js.

```sh
git clone https://github.com/joaquin98gv/quinti.git
cd quinti
cargo build --release -p quinti-cli      # línea de comandos y servidor MCP

rustup target add wasm32-unknown-unknown
cargo install trunk tauri-cli
cd apps/desktop/src-tauri
cargo tauri build                          # aplicación e instaladores
```

## Línea de comandos

```sh
quinti sample -o demo.pdf --pages 10
quinti inspect demo.pdf --json
quinti text demo.pdf --pages "1-3, 5"
quinti search demo.pdf "invoice"
quinti preflight demo.pdf --json
quinti summary demo.pdf --max-points 5
quinti export-docx demo.pdf -o demo.docx
quinti export-xlsx demo.pdf -o demo.xlsx
quinti export-pptx demo.pdf -o demo.pptx
quinti from-office libro.xlsx -o libro.pdf
quinti export-md demo.pdf -o demo.md
quinti export-html demo.pdf -o demo.html
quinti to-images demo.pdf -o ./pages --dpi 150
quinti from-images -o album.pdf a.png b.jpg
quinti merge -o combined.pdf a.pdf b.pdf
quinti split demo.pdf --pages "1-2, 5" -o subset.pdf
quinti burst demo.pdf --pages-per-chunk 2 -o ./chunks
quinti rotate demo.pdf --degrees 90 -o rotated.pdf
quinti compress heavy.pdf -o small.pdf --preset balanced
quinti crop demo.pdf --top 0.05 --bottom 0.05 -o c.pdf
quinti bates demo.pdf --prefix "EXH-" --page-numbers -o b.pdf
quinti watermark demo.pdf -t "CONFIDENTIAL" -o wm.pdf
quinti sign demo.pdf --signature sig.png -o signed.pdf
quinti insert-blank demo.pdf --after 1 -o plus.pdf
quinti insert-image demo.pdf --image logo.png -o img.pdf
quinti protect demo.pdf -p secret -o locked.pdf
quinti unlock locked.pdf -p secret -o unlocked.pdf
quinti ocr escaneado.pdf -o con-texto.pdf --lang es
quinti redact demo.pdf --text "dato privado" -o tapado.pdf
quinti signatures firmado.pdf
quinti sign-digital demo.pdf --certificate mio.pfx -o firmado.pdf   # contraseña en QUINTI_CERT_PASSWORD
quinti comments demo.pdf
quinti archive demo.pdf -o archivo.pdf
quinti check-accessibility demo.pdf
quinti make-accessible demo.pdf --title "Informe" --lang es -o accesible.pdf
quinti sanitize demo.pdf -o clean.pdf
quinti compare v1.pdf v2.pdf --page 1 --diff-output d.png
quinti bookmarks demo.pdf --json
quinti forms demo.pdf --json
quinti fill-forms form.pdf --field Name=Alice -o out.pdf
quinti mcp
```

`quinti --help` muestra todos los comandos, y `quinti <comando> --help` sus opciones.

## Agentes de IA (MCP)

`quinti mcp` expone 33 herramientas por entrada y salida estándar, sin abrir puertos. Se puede limitar a ciertas carpetas:

```sh
claude mcp add --scope user quinti -- /ruta/quinti.exe mcp --read-root /ruta/pdfs --write-root /ruta/pdfs/salida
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
crates/printing/          impresión en Windows con medidas exactas
apps/cli/                 línea de comandos y servidor MCP
apps/desktop/src-ui/      interfaz (Leptos, WebAssembly)
apps/desktop/src-tauri/   aplicación de escritorio (Tauri 2)
```

Antes de proponer un cambio, corre `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings` y `cargo test -p pdf-core -p quinti-cli`. Más detalles en [CONTRIBUTING](CONTRIBUTING.md) y [SECURITY](SECURITY.md).

## Licencia

[MIT](LICENSE).
