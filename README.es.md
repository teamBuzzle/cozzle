[English](README.md) | [한국어](README.ko.md) | [日本語](README.ja.md) | [简体中文](README.zh-CN.md) | **Español** | [Français](README.fr.md) | [Deutsch](README.de.md) | [Português (Brasil)](README.pt-BR.md)

<p align="center"><img src="assets/icon/cozzle-512.png" width="96" alt="Icono de cozzle"></p>

# cozzle

cozzle es un entorno de desarrollo agéntico (ADE, Agentic Development Environment): una sola ventana nativa en la que tú y tus agentes de programación (Claude Code y Codex) compartís terminales, un navegador, el historial de Git y los archivos. Lo desarrolla el equipo de Buzzle en Rust con [gpui](https://www.gpui.rs/).

<p align="center"><img src="assets/screenshots/agent-demo.gif" alt="Un agente marca un botón desbordado en la página, lo corrige y lo comprueba"></p>

<table>
  <tr>
    <td><img src="assets/screenshots/main-window.png" alt="Terminal, árbol de archivos y barra de estado"></td>
    <td><img src="assets/screenshots/graph-tab.png" alt="Pestaña del grafo de Git"></td>
  </tr>
</table>

## Instalación

macOS (Apple silicon e Intel). Ejecuta esto en una terminal (recomendado):

```sh
curl -fsSL https://raw.githubusercontent.com/teamBuzzle/cozzle/main/scripts/install.sh | sh
```

Descarga la última versión, la comprueba con `SHA256SUMS.txt` y coloca `cozzle.app` en `/Applications` (o `~/Applications`). Cuando sale una versión nueva, cozzle muestra **Actualizar ahora** (지금 업데이트) y se actualiza de la misma forma.

Con Homebrew:
```sh
brew install --cask teambuzzle/cozzle/cozzle
```

También puedes descargar el `.dmg` desde [Releases](https://github.com/teamBuzzle/cozzle/releases). La app no está firmada con un Apple Developer ID, así que macOS bloquea el primer inicio, y desde macOS 15 clic derecho → Abrir ya no lo evita. El comando de instalación de arriba no tiene este problema porque quita el atributo de cuarentena de la descarga. Con el `.dmg`, intenta abrir cozzle una vez y luego ve a Ajustes del Sistema → Privacidad y seguridad y haz clic en **Abrir igualmente**, o ejecuta `xattr -dr com.apple.quarantine /Applications/cozzle.app`.

Linux (x86_64 y aarch64; glibc 2.39 o posterior, como Ubuntu 24.04, con WebKitGTK 4.1): el mismo comando instala `cozzle` y `cozzle-cli` en `~/.local/bin` y una entrada de menú en `~/.local/share/applications`. Para actualizar, ejecútalo de nuevo; en Linux la tarjeta de actualización ofrece **Descargar** para el nuevo `.tar.gz`.

Windows (x86_64): descarga `cozzle-<versión>-windows-x86_64.zip` desde [Releases](https://github.com/teamBuzzle/cozzle/releases), descomprímelo y ejecuta `cozzle.exe`. Los binarios no tienen firma de código, así que SmartScreen puede avisar en el primer inicio (Más información → Ejecutar de todas formas).

## Funciones

**Espacios de trabajo y pestañas**
- Abre varias carpetas de proyecto como espacios de trabajo. Cada uno tiene sus propias pestañas: terminal, navegador, grafo de Git y editor de archivos.
- La barra lateral izquierda muestra los espacios de trabajo y las pestañas. El panel derecho tiene Archivos, Control de código fuente, Búsqueda, Agente, Notificaciones y Ajustes.
- Los iconos de pestaña muestran el favicon del sitio en las pestañas de navegador y el programa en ejecución en las de terminal.
- La paleta de comandos (`⇧⌘P`) ejecuta cualquier acción por su nombre.

**Terminal**
- Las pestañas de terminal usan el motor de terminal Ghostty (a través de `gpui-cn`).
- Tamaño de fuente ajustable, y las teclas de edición de línea de macOS (`⌘←`, `⌘→`, `⌘⌫`, `⌥←`, `⌥→`, `⌥⌫`) se traducen a lo que entiende la shell.

**Navegador integrado**
- Las pestañas de navegador usan la vista web del sistema operativo (WKWebView en macOS).
- Tamaños de pantalla predefinidos: ajustar, móvil 390×844, tableta 820×1180, PC 1440×900, TV 1920×1080.
- Inspector web, además de consola, red, almacenamiento, cookies y rendimiento, que los agentes pueden consultar.
- Los agentes pueden dibujar recuadros, resaltados, flechas y etiquetas sobre la página para mostrarte a qué se refieren. Los dibujos no bloquean los clics y siguen el desplazamiento.

**Git**
- Pestaña de grafo de Git: carriles de commits, columnas de ramas y etiquetas, búsqueda, detalle del commit, cambio a una rama, etiqueta o commit, y creación de ramas. Las operaciones destructivas (reset hard, push forzado, borrar una rama o etiqueta) piden confirmación antes de ejecutarse.
- Panel de control de código fuente: ver cambios, hacer commit de todos los cambios (`⌘↩`) y push.
- Avatares de los autores en el grafo (en [Acceso a la red](#network-access) se detalla exactamente qué se envía).

**Archivos y búsqueda**
- Árbol de archivos con iconos; los archivos ocultos aparecen atenuados.
- Pestañas de edición con resaltado de sintaxis para Rust, TypeScript/TSX, JavaScript, Python, Go, HTML, CSS, JSON, TOML, YAML, Markdown y Bash. Guarda con `⌘S`; si cierras una pestaña con cambios sin guardar, hay que cerrarla otra vez para descartarlos. No se abren archivos de más de 2 MB ni binarios.
- El panel de búsqueda ejecuta `git grep` en todo el espacio de trabajo (archivos con y sin seguimiento).

**Integración con Claude Code y Codex**
- Al ejecutar `claude` o `codex` en una terminal de cozzle (zsh, bash o sh), cozzle le pasa al agente la guía de la CLI de cozzle (una nota breve y un plugin con la skill `cozzle` mediante `--plugin-dir` en Claude Code; una nota breve en `developer_instructions` en Codex, con la skill instalable desde Ajustes), para que sepa que puede manejar el navegador, las terminales y el editor. Los subcomandos como `claude mcp` o `codex login` no se tocan.
- La barra de estado muestra el modelo de cada agente en ejecución, la ventana de contexto restante y los límites restantes del plan (5 horas y semanal).
- El panel Agente muestra la configuración de Claude Code y Codex del espacio de trabajo (CLAUDE.md, AGENTS.md, skills, reglas, comandos, agentes, MCP, plugins) y, en su pestaña Sesiones, las sesiones recientes para reanudarlas.
- Restauración de sesión: cierra y vuelve a abrir cozzle y recuperarás tus espacios de trabajo, pestañas y direcciones del navegador; las sesiones de agentes que estaban en marcha continúan con `--resume`.
- Mantener despierto: mientras un agente está en marcha, cozzle evita que el equipo entre en reposo (`caffeinate` en macOS, `systemd-inhibit` en Linux). Se puede desactivar.
- Omitir confirmaciones de permisos: un interruptor que inicia Claude Code con `--permission-mode bypassPermissions` y Codex con `--dangerously-bypass-approvals-and-sandbox`. **Está desactivado por defecto**; puedes activarlo en Ajustes. Solo se aplica a los comandos que escribes en una terminal (consulta [Por qué las empresas pueden confiar en cozzle](#enterprise)).

## CLI de cozzle para agentes

Dentro de una terminal de cozzle, el comando `cozzle` controla la aplicación. Los agentes reciben la guía completa automáticamente ([`src/agent_guide.md`](src/agent_guide.md)); puedes mostrarla con `cozzle guide`.

```sh
cozzle browser open http://localhost:3000   # abre en la pestaña de navegador compartida y espera a que cargue
cozzle browser snapshot                     # elementos clicables con refs (e1, e2, ...)
cozzle browser click e3
cozzle browser fill e5 "hello@example.com"
cozzle browser draw box e7 --label "Este botón se desborda"
cozzle browser console                      # salida de consola y errores de JS
cozzle tab new terminal --name dev --run "pnpm dev"
cozzle tab read 4 --lines 40
cozzle open src/main.rs --line 42           # muestra un archivo en una pestaña de edición
cozzle notify "Listo" "Las pruebas pasan"
```

La salida usa [TOON](https://github.com/toon-format/toon), una notación compacta de JSON que ahorra tokens. Los errores van a stderr con código de salida 1. Por ejemplo, `cozzle tab list` imprime:

```
[2]{id,workspace,kind,title,cwd,active}:
  3,1,terminal,zsh,/Users/me/app,true
  4,1,browser,"localhost:3000",/Users/me/app,false
```

## Atajos de teclado

| Acción | macOS |
|---|---|
| Paleta de comandos | `⇧⌘P` |
| Nueva pestaña de terminal / navegador / grafo de Git | `⌘T` / `⇧⌘B` / `⇧⌘H` |
| Cerrar / duplicar / renombrar pestaña | `⌘W` / `⇧⌘D` / `F2` |
| Pestaña siguiente / anterior | `⇧⌘]` / `⇧⌘[` (también `⌃⇥` / `⌃⇧⇥`) |
| Ir a la pestaña 1–10 / espacio de trabajo 1–10 | `⌘1`…`⌘0` / `⌥1`…`⌥0` |
| Nuevo espacio de trabajo / cerrarlo | `⌘N` / `⇧⌘W` |
| Mostrar u ocultar barra lateral izquierda / panel derecho | `⌘B` / `⌥⌘B` |
| Archivos / Control de código fuente / Búsqueda / Agente | `⇧⌘E` / `⇧⌘G` / `⇧⌘F` / `⇧⌘S` |
| Notificaciones / borrar todas | `⇧⌘N` / `⌥⌘K` |
| Ajustes | `⌘,` |
| Commit / push | `⌘↩` / `⌥⌘P` |
| Navegador: barra de direcciones / recargar / atrás / adelante | `⌘L` / `⌘R` / `⌘[` / `⌘]` |
| Navegador: cambiar tamaño de pantalla | `⇧⌘M` |
| Guardar archivo | `⌘S` |

En Linux y Windows, `⌘` pasa a ser `Ctrl`, y las teclas de letra llevan un modificador extra para que atajos de la shell como `Ctrl+W` y `Ctrl+L` sigan funcionando. El panel de Ajustes muestra las teclas exactas de tu sistema.

<a id="enterprise"></a>
## Por qué las empresas pueden confiar en cozzle

**Local primero.** cozzle se ejecuta por completo en tu equipo. No hay cuenta de cozzle ni servidor de cozzle, y no sube tu código, archivos, salida de terminal ni prompts a ningún sitio. Lo que tus agentes envían a sus propios proveedores queda entre tú y esas herramientas; cozzle no lo intermedia ni lo registra.

**Sin telemetría.** El código de cozzle no contiene analítica, seguimiento de uso ni informes de fallos. Puedes comprobarlo tú mismo: todas las peticiones salientes están listadas abajo.

<a id="network-access"></a>
**Acceso a la red, al completo.** Aparte de las páginas que tú (o un agente) abráis en una pestaña de navegador, cozzle solo hace estas peticiones:

| Cuándo | Petición | Qué se envía |
|---|---|---|
| Una pestaña de grafo de Git muestra autores de commits | Imagen de avatar de Gravatar (`gravatar.com/avatar/<md5>`). Para direcciones `users.noreply.github.com`, de GitHub (`avatars.githubusercontent.com`, `github.com`). Si el `origin` del repositorio está en github.com, primero `GET https://api.github.com/repos/<owner>/<repo>/commits` para encontrar el avatar de GitHub del autor | Gravatar: solo el hash MD5 del correo del autor. Noreply de GitHub: el id de usuario o login que ya es público en la dirección. API de GitHub: el nombre del repositorio y los hashes de commit, nunca el correo ni un token de sesión. Las imágenes se guardan en caché en `~/.cache/cozzle/avatars`. Un "sin imagen" se recuerda durante un día; los errores de red no se recuerdan. |
| Escribes en la barra de direcciones algo que no es una dirección | Búsqueda en el motor elegido en Ajustes → Navegador → Motor de búsqueda: Google (predeterminado), Bing, DuckDuckGo, Naver, Daum, Nate, Yahoo! JAPAN, Baidu, Qwant, WEB.DE o UOL | Solo el texto que escribiste |
| cozzle busca una versión nueva: 10 segundos después de arrancar, luego cada 6 horas, y cuando eliges "업데이트 확인…" (Buscar actualizaciones) en el menú | `GET https://api.github.com/repos/teamBuzzle/cozzle/releases/latest`. **Actualizar ahora** descarga después el zip de la versión y `SHA256SUMS.txt` desde `github.com`, `release-assets.githubusercontent.com` y `objects.githubusercontent.com`. En una compilación desde el código fuente, **Instalar** ejecuta en su lugar `curl -fsSL https://raw.githubusercontent.com/teamBuzzle/cozzle/main/scripts/install.sh \| sh` en una pestaña de terminal visible, que descarga el script de `raw.githubusercontent.com` y luego los archivos de la versión indicados arriba. | Nada. Sin credenciales, solo la cabecera `User-Agent: cozzle/<versión>`. Para detener la comprobación automática, desactiva Ajustes → General → "업데이트 자동 확인" (Buscar actualizaciones automáticamente), o pon `"updateCheck": false` en `~/.config/cozzle/settings.json`. Un archivo de ajustes del espacio de trabajo no puede activarla ni desactivarla. |

**El uso de Claude no necesita red.** cozzle no lee tu token de inicio de sesión de Claude Code ni el Llavero, y no llama a ninguna API de uso. Cuando ejecutas `claude` en una terminal de cozzle, cozzle añade `--settings` para que el comando de la línea de estado sea `cozzle-cli statusline`. Ese comando guarda el JSON de la línea de estado que envía Claude Code (modelo, contexto, límites del plan) en `${XDG_STATE_HOME:-~/.local/state}/cozzle/agents/<session_id>.json` (modo 0600; los archivos con más de 7 días se borran). Después ejecuta tu propio comando de línea de estado, pero solo uno definido en la política gestionada o en tu `~/.claude/settings.json`, nunca uno del `.claude/settings*.json` de un proyecto. El uso de Codex se lee del registro de sesión de Codex.

**La CLI es local y acotada.** Al arrancar, cozzle escucha solo en `127.0.0.1`, en un puerto libre aleatorio, y genera un token aleatorio de 48 caracteres a partir de la fuente de aleatoriedad del sistema. La dirección y el token se entregan únicamente a las terminales que abre cozzle, mediante variables de entorno. Las peticiones sin el token correcto se rechazan y el tamaño de las peticiones está limitado. El enlace `cozzle` vive en un directorio propio del usuario con permisos `0700`, no en una carpeta temporal compartida.

**Lo que cozzle guarda en disco.** Los ajustes y el estado para restaurar están en `~/.config/cozzle/` (`settings.json`, `session.json`, extensiones y scripts de usuario instalados). cozzle nunca escribe tus tokens de Claude o Codex ni claves. De los inicios de sesión guardados en el navegador, solo el sitio, el usuario y la nota van a `~/.config/cozzle/logins.json`; las contraseñas y los secretos de verificación en dos pasos van únicamente al Llavero de macOS, como elementos propios de cozzle con el nombre de servicio `Cozzle Browser Login`. Como cualquier navegador, la pestaña de navegador conserva cookies y datos de los sitios para mantener la sesión iniciada: en el almacén del web view del sistema operativo y, solo para las cookies de sesión, en `~/.config/cozzle/browser-session-cookies.plist` (legible solo por ti, modo 600). Ajustes → Navegador → Avanzado → Datos de sitios → "Borrar…" elimina ambos. Los avatares se guardan en caché en `~/.cache/cozzle/avatars`.

**Tú controlas los permisos de los agentes.** Omitir las confirmaciones de permisos está desactivado por defecto. Para omitir las aprobaciones, activa el interruptor en Ajustes o pon `"bypassPermissions": true` en `~/.config/cozzle/settings.json`. Se aplica desde el próximo inicio de Claude Code o Codex, y solo a los comandos escritos en una terminal (no a `claude -p` ni `codex exec` que ejecute un agente). Las opciones que pases tú mismo siempre tienen prioridad.

**Acciones de Git prudentes.** El grafo de Git pide confirmación antes de un reset hard, un push forzado y cualquier borrado de rama o etiqueta. El push forzado usa solo `--force-with-lease`, y al borrar una rama sin fusionar avisa de que se perderán sus commits. Los nombres de rama, etiqueta o los introducidos a mano que empiezan por `-` se rechazan, para que Git no los interprete como opciones.

**Código abierto y auditable.** cozzle tiene licencia MIT. Toda la aplicación es un único código base en Rust que puedes leer, compilar y auditar por tu cuenta.

**Licencia permisiva, sin ataduras para uso empresarial.** cozzle se publica bajo la [licencia MIT](LICENSE). Las empresas pueden usarlo de forma interna o comercial, modificarlo y redistribuirlo sin pagos, registros ni límites de usuarios. No hay copyleft: usar cozzle o adaptarlo para tu equipo nunca te obliga a publicar tu propio código. La única condición es conservar el aviso de copyright y de licencia en las copias de cozzle. Como todo software MIT, se ofrece tal cual, sin garantía. Las dependencias de Rust también usan licencias permisivas (MIT, Apache-2.0, BSD, ISC, Zlib y similares); unas pocas usan MPL-2.0, que solo aplica a cambios en esos archivos, y ninguna es solo GPL. Puedes listarlas con `cargo metadata`.

## Compilar desde el código fuente

Necesitas una versión estable reciente de la toolchain de Rust (edition 2024).

```sh
git clone https://github.com/teamBuzzle/cozzle.git
cd cozzle
cargo build --release                        # genera target/release/cozzle y target/release/cozzle-cli
./target/release/cozzle <folder> [<folder> ...]   # abre carpetas como espacios de trabajo; sin argumentos restaura la última sesión
```

Paquete de aplicación para macOS:

```sh
cargo install cargo-bundle
cargo bundle --release                       # target/release/bundle/osx/cozzle.app
cp target/release/cozzle-cli target/release/bundle/osx/cozzle.app/Contents/MacOS/
```

La CLI `cozzle` solo está disponible en las terminales de cozzle cuando `cozzle-cli` está junto al ejecutable de la aplicación; de ahí el paso de copia.

## Plataformas compatibles

- **macOS**: la plataforma principal. cozzle se desarrolla y se usa a diario en macOS.
- **Linux y Windows**: las versiones publicadas incluyen un tarball para Linux (x86_64, aarch64) y un zip para Windows (x86_64), pero estas compilaciones todavía no se prueban con regularidad y algunas funciones son solo de macOS (por ejemplo, rellenar inicios de sesión guardados del navegador o reemplazar la app al actualizar). La integración con agentes requiere zsh, bash o sh.
- La interfaz está disponible en español, inglés, coreano, japonés, chino simplificado, portugués de Brasil, alemán y francés. Se elige en Ajustes → General → Idioma; por defecto sigue el idioma del sistema.

## Contribuir / Comentarios

cozzle lo desarrolla el equipo de Buzzle y no se aceptan pull requests de fuera del equipo (se cierran automáticamente). La forma de ayudar son los issues: [abre uno](https://github.com/teamBuzzle/cozzle/issues/new/choose) como informe de error, solicitud de función o pregunta. Las preguntas se pueden escribir en cualquier idioma. Las guías de uso están en la [wiki](https://github.com/teamBuzzle/cozzle/wiki).

Informa de las vulnerabilidades de seguridad de forma privada mediante un [aviso de seguridad](https://github.com/teamBuzzle/cozzle/security/advisories/new), no en un issue público. Consulta [SECURITY.md](SECURITY.md) y [CONTRIBUTING.md](CONTRIBUTING.md).

## Licencia

MIT. Consulta [LICENSE](LICENSE).
