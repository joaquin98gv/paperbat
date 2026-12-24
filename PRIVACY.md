# Privacidad

Quinti trabaja en tu equipo. No hay cuentas, servidores propios, publicidad ni telemetría.

## Qué se guarda en tu equipo

- Los documentos que guardas, donde tú elijas.
- Copias temporales mientras editas, en la carpeta temporal del sistema. Se borran al salir de Quinti. Si quedaron cambios sin guardar, se conservan hasta una semana para ofrecértelos la próxima vez.
- Preferencias: idioma, tema, archivos recientes, la página donde quedaste y el nombre que pones en los comentarios.

## Cuándo se conecta a internet

- **Buscar una versión nueva**: solo si pulsas el botón o activas la casilla en *Menú > Acerca de y versiones nuevas*. Viene desactivada. Se le pregunta a GitHub cuál es la última versión; GitHub ve la dirección IP de la consulta, como con cualquier página web. No se envía nada sobre ti ni sobre tus documentos.
- **Enlaces**: si pulsas un enlace de un PDF, se abre en tu navegador.
- **Firmas digitales**: Windows puede consultar a la entidad emisora al comprobar si un certificado es de confianza.
- **Instalador**: descarga WebView2 de Microsoft si el equipo no lo tiene.

La interfaz no puede conectarse a ninguna otra dirección: está limitada por la política de seguridad de `tauri.conf.json`.

## Servidor MCP

`quinti mcp` entrega el contenido de los documentos al agente de IA que lo ejecuta. Lo que ese agente haga con él depende de su proveedor. Limita las carpetas con `--read-root` y `--write-root`.
