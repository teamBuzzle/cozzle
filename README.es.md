[English](README.md) | [한국어](README.ko.md) | [日本語](README.ja.md) | [简体中文](README.zh-CN.md) | **Español** | [Français](README.fr.md) | [Deutsch](README.de.md) | [Português (Brasil)](README.pt-BR.md)

<p align="center"><img src="assets/icon/cozzle-512.png" width="96" alt="Icono de cozzle"></p>

# cozzle

cozzle es un entorno de desarrollo agéntico (ADE, Agentic Development Environment): una sola ventana nativa en la que tú y tus agentes de programación (Claude Code y Codex) compartís terminales, un navegador, el historial de Git y los archivos. Lo desarrolla el equipo de Buzzle en Rust con [gpui](https://www.gpui.rs/).

<p align="center"><img src="assets/screenshots/agent-demo.gif" alt="Un agente marca un botón desbordado en la página, lo corrige y lo comprueba"></p>

## Lo más destacado

- **Los agentes usan el navegador que tú ves.** Claude Code y Codex abren páginas, hacen clic, rellenan formularios, leen la consola y la red, y dibujan recuadros y etiquetas sobre la página, todo en la pestaña del navegador que tienes delante.
- **Un git worktree por agente.** Inicia Claude Code, Codex o una terminal en su propio worktree desde la barra lateral y trae el trabajo de vuelta con **Fusionar y cerrar worktree**. Los agentes hacen lo mismo con `cozzle worktree`.
- **Pensado para varios agentes a la vez.** Divide la vista en paneles. La pestaña de un agente que te espera recibe un borde amarillo, las pestañas muestran cuántas notificaciones no leídas tienen y **Pendiente** aparece arriba en Notificaciones.
- **Responde a las solicitudes de permiso sin buscar la terminal.** Las solicitudes de permiso y las preguntas de Claude Code aparecen como una tarjeta; haz clic en **Permitir**, **Denegar** o una opción, o usa los botones de la notificación del sistema.
- **Las sesiones vuelven.** Al reabrir cozzle recuperas tus espacios de trabajo, pestañas, paneles y direcciones del navegador, y los agentes siguen donde se quedaron (`claude --resume`, `codex resume`). Si sales con **Seguir en segundo plano**, las terminales siguen en marcha.
- **Límites del plan y contexto en la barra de estado.** Los límites de 5 horas y semanal y el contexto restante de cada agente en marcha, leídos localmente de la línea de estado de Claude Code.
- **Nativo, local primero, MIT.** Rust + gpui, el motor de terminal Ghostty y la vista web del sistema. Sin cuenta, sin servidor de cozzle, sin telemetría.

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

**Agentes en paralelo** ([detalles](docs/wiki/Workspaces-and-Tabs.md))
- Abre varias carpetas de proyecto como espacios de trabajo. Cada uno tiene sus propias pestañas: terminal, navegador, grafo de Git y editor de archivos.
- Un git worktree por agente: clic derecho en el espacio de trabajo de un repositorio → **Nuevo worktree: Claude Code**, **Nuevo worktree: Codex** o **Nuevo worktree: Terminal**. El worktree se abre como espacio de trabajo bajo su repositorio y muestra su rama y los cambios sin confirmar. **Fusionar y cerrar worktree** fusiona la rama en la rama actual del repositorio, quita el worktree y borra la rama; nunca fuerza nada y, si hay conflictos, se detiene y abre el grafo de Git. Los agentes usan `cozzle worktree new|list|merge|remove`.
- Vista dividida: el centro de cada espacio de trabajo se divide en paneles, cada uno con su propia barra de pestañas. `⌘D` / `⇧⌘D` abren una terminal a la derecha o debajo, `⌥⌘←` / `⌥⌘→` pasan de un panel a otro, `⌘\` divide o une la vista, y arrastrar una pestaña al borde de un panel lo divide por ese lado.
- La paleta de comandos (`⇧⌘P`) ejecuta cualquier acción por su nombre.

**Agentes y avisos** ([detalles](docs/wiki/AI-Agents.md))
- Al ejecutar `claude` o `codex` en una terminal de cozzle (zsh, bash o sh), cozzle le pasa al agente la guía de la CLI de cozzle (una nota breve y un plugin con la skill `cozzle` mediante `--plugin-dir` en Claude Code; una nota breve en `developer_instructions` en Codex, con la skill instalable desde Ajustes), para que sepa que puede manejar el navegador, las terminales y el editor. Los subcomandos como `claude mcp` o `codex login` no se tocan.
- La fila de cada agente en la barra lateral muestra su rama y su estado: **Trabajando**, **Esperando respuesta** o **Listo**. Una pestaña que te espera tiene un borde amarillo hasta que la miras.
- Notificaciones: un turno de Claude Code terminado (con la primera línea de su última respuesta), solicitudes de permiso, notificaciones de la terminal y `cozzle notify` de los agentes. Para las pestañas que no estás mirando, también llegan como notificaciones del sistema. Cada pestaña muestra sus no leídas, y **Pendiente** reúne arriba las solicitudes abiertas.
- Tarjeta de permisos: cuando Claude Code pide un permiso, hace una pregunta o pide aprobar un plan, una tarjeta muestra el comando, el archivo o las opciones. **Permitir**, **Permitir en la sesión**, **Denegar** o una opción se responden por ti en esa terminal. En macOS, la propia notificación tiene **Permitir** y **Denegar**.
- Subagentes y equipos de agentes: los subagentes (la herramienta Agent de Claude Code, `spawn_agent` de Codex) aparecen bajo la pestaña que los inició; haz clic en uno para abrir su registro en vivo, de solo lectura, en un panel junto al agente principal. Los compañeros de un equipo de agentes se abren como pestañas de terminal junto al agente principal en lugar de paneles de tmux.
- La barra de estado muestra el modelo de cada agente en ejecución, el contexto restante y los límites del plan (5 horas, semanal, semanal por modelo y uso adicional).
- El panel Agente muestra la configuración de Claude Code y Codex del espacio de trabajo (CLAUDE.md, AGENTS.md, skills, reglas, comandos, agentes, MCP, plugins) y, en su pestaña Sesiones, las sesiones recientes para reanudarlas.
- Otros agentes de terminal (Gemini CLI, GitHub Copilot CLI, Qwen Code, Goose, Amp, Cursor CLI, Kiro CLI, Aider, Crush, OpenCode) tienen nombre de pestaña, Trabajando y Esperando a partir de sus propias notificaciones o campana, y restauración de sesión cuando la documentan ([detalles](docs/wiki/AI-Agents.md#other-terminal-agents)).
- Restauración de sesión: cierra y vuelve a abrir cozzle y recuperarás tus espacios de trabajo, pestañas, paneles y direcciones del navegador; las sesiones de agentes que estaban en marcha continúan (`claude --resume`, `codex resume`).
- Mantener despierto: mientras un agente trabaja, cozzle evita que el equipo entre en reposo (`caffeinate` en macOS, `systemd-inhibit` en Linux). Se puede desactivar.
- Omitir confirmaciones de permisos: un interruptor que inicia Claude Code con `--permission-mode bypassPermissions` y Codex con `--dangerously-bypass-approvals-and-sandbox`. **Está desactivado por defecto**; puedes activarlo en Ajustes. Solo se aplica a los comandos que escribes en una terminal (consulta [Por qué las empresas pueden confiar en cozzle](#enterprise)).

**Terminal** ([detalles](docs/wiki/Terminal.md))
- Las pestañas de terminal usan el motor de terminal Ghostty (a través de `gpui-cn`) y pueden usar la fuente y los colores de tu configuración de Ghostty.
- Las terminales corren en un pequeño proceso anfitrión en segundo plano, así que las shells y los agentes siguen en marcha cuando cozzle se reinicia para actualizarse. Si sales mientras los agentes trabajan, cozzle pregunta: **Terminar todo y salir** o **Seguir en segundo plano**.
- Buscar en la terminal (`⌘F`), tamaño de letra ajustable y las teclas de edición de línea de macOS (`⌘←`, `⌘→`, `⌘⌫`, `⌥←`, `⌥→`, `⌥⌫`) traducidas a lo que entiende la shell.

**Navegador** ([detalles](docs/wiki/Browser.md))
- Las pestañas de navegador usan la vista web del sistema operativo (WKWebView en macOS). Inicia sesión una vez y todas las pestañas la mantienen.
- La barra de direcciones abre direcciones web, archivos locales (`/ruta`, `~/ruta`, `file:///…`) y búsquedas en el buscador que elijas en Ajustes.
- Tamaños de pantalla predefinidos: ajustar, móvil 390×844, tableta 820×1180, PC 1440×900, TV 1920×1080.
- Inspector web, además de consola, red, almacenamiento, cookies y rendimiento, que los agentes pueden consultar.
- Los agentes pueden dibujar recuadros, resaltados, flechas y etiquetas sobre la página para mostrarte a qué se refieren. Los dibujos no bloquean los clics y siguen el desplazamiento.
- Los inicios de sesión guardados dejan la contraseña solo en el llavero de macOS; los agentes pueden rellenarlos en el sitio exacto, pero nunca la ven. Las extensiones (macOS 15.4 o posterior) y los scripts de usuario solo los instalas tú.

**Git** ([detalles](docs/wiki/Git-Graph.md))
- Pestaña del grafo de Git: carriles de commits, columnas de ramas y etiquetas, búsqueda y detalles del commit. Una barra de herramientas para fetch, pull, push, ramas y stash, y menús contextuales para hacer checkout, crear ramas y etiquetas, cherry-pick, revert, merge, rebase, squash, descartar commits, editar mensajes y comparar commits.
- Conflictos: una barra muestra la operación y los archivos en conflicto, con **Aceptar actual**, **Aceptar entrante** y **Aceptar ambos** por archivo o por conflicto. Las operaciones destructivas (hard reset, push forzado, borrar una rama o etiqueta) piden confirmación antes de ejecutarse.
- Panel de Control de código fuente: cambios por repositorio, preparar, quitar del área de preparación y descartar, commit (`⌘↩`), **Commit y subir**, **Commit y sincronizar** y modificar el último commit.
- Avatares de los autores en el grafo (en [Acceso a la red](#network-access) se detalla exactamente qué se envía).

**Archivos y búsqueda** ([detalles](docs/wiki/Side-Panels.md))
- Árbol de archivos con el estado de Git y un menú contextual para crear, renombrar, mover, copiar y borrar (a la Papelera) dentro del espacio de trabajo.
- **Editando la IA**, bajo el árbol, lista los archivos que Claude Code o Codex acaban de editar.
- Pestañas de editor con resaltado de sintaxis para Rust, TypeScript/TSX, JavaScript, Python, Go, HTML, CSS, JSON, TOML, YAML, Markdown y Bash, y servidores de lenguaje (autocompletado, ir a la definición, marcas de error) en las carpetas en las que confías. Guarda con `⌘S`.
- Panel de búsqueda: mayúsculas, palabra completa y expresiones regulares, globs para incluir y excluir, y reemplazo en todo el espacio de trabajo (archivos con y sin seguimiento, también fuera de Git).

**Privacidad**: todo se ejecuta en tu equipo, sin telemetría. Cada petición de red que hace cozzle aparece en [Por qué las empresas pueden confiar en cozzle](#enterprise).

**Agentes en paralelo con worktrees**
- Haz clic derecho en un repositorio y elige **Probar con varios agentes…** (o ejecuta `cozzle worktree new --agent claude --count 3 --prompt "<tarea>"`): cada agente recibe su propio git worktree y rama y empieza con la misma tarea.
- **Comparar lado a lado** muestra una columna por worktree con sus cambios desde la rama base y una vista previa de su servidor de desarrollo; **Tomar este archivo** copia un solo archivo.
- **Fusionar este y cerrar los demás** conserva el ganador. Hasta 4 agentes por ejecución y 8 por repositorio; nada se fuerza.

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
| Cerrar / renombrar pestaña | `⌘W` / `F2` |
| Dividir a la derecha / abajo con una terminal nueva | `⌘D` / `⇧⌘D` |
| Dividir o unir paneles / panel anterior o siguiente | `⌘\` / `⌥⌘←`, `⌥⌘→` |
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
| Buscar en la terminal / resultado de búsqueda siguiente o anterior | `⌘F` / `F4`, `⇧F4` |

Duplicar pestaña está en la paleta de comandos.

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
