[English](README.md) | [한국어](README.ko.md) | [日本語](README.ja.md) | [简体中文](README.zh-CN.md) | **Español** | [Français](README.fr.md) | [Deutsch](README.de.md) | [Português (Brasil)](README.pt-BR.md)

<p align="center"><img src="assets/icon/cozzle-512.png" width="96" alt="Icono de cozzle"></p>

# cozzle

<p align="center">
  <a href="https://github.com/teamBuzzle/cozzle/actions/workflows/ci.yml"><img src="https://github.com/teamBuzzle/cozzle/actions/workflows/ci.yml/badge.svg?branch=main" alt="CI"></a>
  <a href="https://scorecard.dev/viewer/?uri=github.com/teamBuzzle/cozzle"><img src="https://api.scorecard.dev/projects/github.com/teamBuzzle/cozzle/badge" alt="OpenSSF Scorecard"></a>
  <a href="https://www.bestpractices.dev/projects/17648"><img src="https://www.bestpractices.dev/projects/17648/badge" alt="OpenSSF Best Practices"></a>
  <a href="https://codecov.io/gh/teamBuzzle/cozzle"><img src="https://codecov.io/gh/teamBuzzle/cozzle/graph/badge.svg" alt="Test coverage"></a>
  <a href="https://api.reuse.software/info/github.com/teamBuzzle/cozzle"><img src="https://api.reuse.software/badge/github.com/teamBuzzle/cozzle" alt="REUSE compliant"></a>
  <a href="https://slsa.dev"><img src="https://slsa.dev/images/gh-badge-level3.svg" alt="SLSA Build Level 3"></a>
  <a href="https://github.com/teamBuzzle/cozzle/releases"><img src="https://img.shields.io/github/downloads/teamBuzzle/cozzle/total?label=downloads" alt="Downloads"></a>
  <img src="https://img.shields.io/badge/platform-macOS%20%7C%20Windows%20%7C%20Linux-blue" alt="Platforms: macOS, Windows and Linux">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue.svg" alt="License: MIT"></a>
</p>

cozzle es un entorno de desarrollo agéntico (ADE, Agentic Development Environment): una sola ventana nativa en la que tú y tus agentes de programación (Claude Code y Codex) compartís terminales, un navegador, el historial de Git y los archivos. Lo desarrolla el equipo de Buzzle en Rust con [gpui](https://www.gpui.rs/).

<p align="center"><img src="assets/screenshots/agent-demo-v2.gif" alt="Un agente marca un botón desbordado en la página, lo corrige y lo comprueba; varios agentes muestran su estado lado a lado; una solicitud de permiso se responde desde una tarjeta"></p>

## Lo más destacado

- **Los agentes usan el navegador que tú ves.** Claude Code y Codex abren páginas, hacen clic, rellenan formularios, leen la consola y la red, y dibujan recuadros y etiquetas sobre la página, todo en la pestaña del navegador que tienes delante.
- **Prueba una tarea con varios agentes y compara.** Cada agente trabaja en su propio git worktree. **Probar con varios agentes…** los pone a trabajar en la misma tarea, **Comparar lado a lado** muestra los resultados en columnas y **Fusionar este y cerrar los demás** se queda con el mejor.
- **Pensado para varios agentes a la vez.** Divide la vista en paneles. La pestaña de un agente que te espera recibe un punto amarillo, las pestañas muestran cuántas notificaciones no leídas tienen y **Pendiente** aparece arriba en Notificaciones.
- **Responde a las solicitudes de permiso sin buscar la terminal.** Las solicitudes de permiso y las preguntas de Claude Code, y las solicitudes de permiso de Qwen Code, GitHub Copilot CLI y OpenCode, aparecen como una tarjeta; haz clic en **Permitir**, **Denegar** o una opción, ve a la pestaña con **Ir a la terminal**, o usa los botones de la notificación del sistema.
- **Pasa código a un agente desde el editor.** **Corregir con agente** en un problema y **Preguntar al agente** en una selección envían código solo cuando haces clic, y un cambio propuesto se aplica solo cuando lo apruebas.
- **Las sesiones vuelven.** Al reabrir cozzle recuperas tus espacios de trabajo, pestañas, paneles y direcciones del navegador, y los agentes siguen donde se quedaron. Si sales con **Seguir en segundo plano**, las terminales siguen en marcha.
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

Linux (x86_64 y aarch64; glibc 2.39 o posterior, como Ubuntu 24.04, con WebKitGTK 4.1): el mismo comando instala `cozzle` y `cozzle-cli` en `~/.local/bin` y una entrada de menú en `~/.local/share/applications`. Para actualizar, ejecútalo de nuevo; **Actualizar ahora** en la tarjeta de actualización también reemplaza ambos archivos en su lugar.

Windows (x86_64): descarga `cozzle-<versión>-windows-x86_64.zip` desde [Releases](https://github.com/teamBuzzle/cozzle/releases), descomprímelo y ejecuta `cozzle.exe`. Los binarios no tienen firma de código, así que SmartScreen puede avisar en el primer inicio (Más información → Ejecutar de todas formas).

## Funciones

Aquí está cada función en una línea. Los comandos, las opciones y los nombres de los ajustes están en la [wiki](docs/wiki/Home.md).

**Espacios de trabajo, pestañas y paneles** ([detalles](docs/wiki/Workspaces-and-Tabs.md))
- Abre varias carpetas de proyecto como espacios de trabajo, cada uno con sus propias pestañas.
- **Abrir carpeta remota…** abre `usuario@host:/ruta` con el `ssh` del sistema: las terminales y los agentes se ejecutan en ese host y se reconectan tras un reinicio; los paneles de archivos, búsqueda y control de código y el editor trabajan en el servidor por la misma conexión ([detalles](docs/wiki/Workspaces-and-Tabs.md#remote-folders-over-ssh)).
- **Abrir carpeta remota…** abre `usuario@host:/ruta` con el `ssh` del sistema: las terminales y los agentes se ejecutan en ese host y se reconectan tras un reinicio (los paneles de archivos y Git son solo para carpetas locales) ([detalles](docs/wiki/Workspaces-and-Tabs.md#remote-folders-over-ssh)).
- **Nuevo agente en contenedor** ejecuta Claude Code o Codex en `docker` o `podman` viendo solo la carpeta del espacio de trabajo: sin carpeta personal, claves SSH ni otros repositorios, sin capabilities, y la sesión queda en un volumen ([detalles](docs/wiki/Agent-Containers.md)).
- Cuatro tipos de pestaña: terminal, navegador, grafo de Git y editor de archivos.
- Divide la vista en paneles, cada uno con su barra de pestañas; arrastra una pestaña al borde de un panel para dividir ahí y arrastra un borde para cambiar el tamaño.
- Renombra, reordena, duplica y cierra pestañas; el icono de cada pestaña muestra el programa o la página que contiene.
- **Copiar ID de pestaña** en el menú contextual de una pestaña o en la paleta de comandos copia el número que usan los agentes, para decir "controla la pestaña 7"; también aparece en la ayuda de la pestaña.
- La paleta de comandos ejecuta cualquier acción por su nombre.
- Mantén pulsada `⌘` unos segundos para ver los atajos sobre los botones y las pestañas.
- Cambia el ancho de la barra lateral izquierda y del panel derecho, u ocúltalos.
- Restauración de sesión: al reabrir cozzle vuelven tus espacios de trabajo, pestañas, paneles, direcciones del navegador y archivos abiertos.
- Las animaciones se desactivan cuando el sistema tiene activado «Reducir movimiento».

**Agentes en paralelo** ([detalles](docs/wiki/Workspaces-and-Tabs.md#worktree-per-agent))
- Un git worktree por agente: inicia Claude Code, Codex o una terminal en su propio worktree y rama desde el menú contextual de un repositorio.
- El worktree se abre como espacio de trabajo bajo su repositorio y muestra su rama y los cambios sin confirmar.
- **Fusionar y cerrar worktree** trae la rama de vuelta al repositorio y limpia; **Cerrar worktree** conserva la rama.
- **Probar con varios agentes…** da la misma tarea a hasta cuatro agentes, cada uno en su propio worktree.
- **Comparar lado a lado** muestra una columna por intento, con sus cambios y una vista previa de su página.
- **Tomar este archivo** copia un archivo de otro intento.
- **Fusionar este y cerrar los demás** se queda con el intento que elijas.
- Nada se fuerza: un conflicto detiene la operación y abre el grafo de Git, y el trabajo sin confirmar nunca se descarta sin preguntar.
- Los agentes pueden crear y fusionar worktrees por sí mismos con la CLI de cozzle.

**GitHub, GitLab, Gitea, Forgejo, Bitbucket** ([detalles](docs/wiki/GitHub.md))
- El panel de Git muestra el pull request de la rama con sus checks, la decisión de revisión y los comentarios sin resolver, mediante tu `gh` ya autenticado. **Crear PR**, **Fusionar** (con confirmación en línea) y enviar al agente los logs de checks fallidos o los comentarios de revisión con un clic.
- **Issues** lista los issues abiertos del repositorio; **Iniciar** crea un worktree, abre una pestaña `#123` y pone a tu agente con el issue. Los que superan el límite de agentes esperan en una cola.
- Lo mismo funciona en GitLab (gitlab.com y autoalojado) con tu `glab` autenticado, y en Gitea y Forgejo con `tea` (sin comentarios de revisión ni logs). Bitbucket solo tiene enlaces. Los servidores autoalojados se reconocen por el nombre o por el ajuste `gitHosts`; cualquier otro servidor es git normal.

**Agentes y avisos** ([detalles](docs/wiki/AI-Agents.md))
- Ejecuta `claude` o `codex` en una terminal de cozzle como siempre; cozzle le explica al agente cómo usar el navegador, las terminales y el editor, sin configurar nada.
- La fila de la pestaña de cada agente muestra su rama y su estado: **Trabajando** (con pulso), **Esperando respuesta** o **Listo**.
- Notificaciones de turnos terminados, solicitudes de permiso y mensajes de los agentes, en la app y como notificaciones del sistema; haz clic en una para ir a su pestaña.
- Las notificaciones del sistema se pueden desactivar por tipo (**Requiere respuesta**, **Turno terminado**, **Errores**), y también su **Sonido** ([detalles](docs/wiki/Settings.md#general)).
- Cuando varias pestañas reanudan la misma sesión de Claude Code, solo la más reciente recibe su estado y sus notificaciones ([detalles](docs/wiki/AI-Agents.md#subagents)).
- Cada pestaña muestra cuántas no has leído, y **Pendiente** reúne todas las solicitudes abiertas arriba en Notificaciones.
- Tarjeta de permisos: responde a un permiso, una pregunta o la aprobación de un plan con **Permitir**, **Permitir en la sesión**, **Denegar** o una fila de opción (en las de opción múltiple, marca varias y pulsa **Enviar**); **Ir a la terminal** abre la pestaña que preguntó, **×** cierra la tarjeta, y esta desaparece en cuanto la solicitud se responde en cualquier sitio. En macOS y Linux la notificación del sistema también tiene los botones ([detalles](docs/wiki/AI-Agents.md#answer-permissions-and-questions-from-cozzle)).
- Los subagentes aparecen bajo la pestaña que los inició, con su estado: **En ejecución**, **Esperando respuesta**, **Listo**, **Falló**, **Cancelado** o **Desconocido**; haz clic en uno para ver su registro en vivo, de solo lectura, junto al principal ([detalles](docs/wiki/AI-Agents.md#subagents)).
- Los compañeros de un equipo de agentes se abren como pestañas de terminal junto a su líder.
- Los agentes controlan cualquier pestaña por su ID: escriben en terminales, envían teclas como Ctrl+C, esperan una salida, leen el texto sin guardar de un editor, guardan, recargan y mueven pestañas. Antes de escribir en una pestaña de terminal que no creó, una tarjeta te pregunta: **Permitir**, **Permitir en esta pestaña** o **Denegar** ([detalles](docs/wiki/Cozzle-CLI.md#typing-into-other-tabs)).
- La barra de estado muestra el modelo, el contexto restante y los límites del plan de cada agente en marcha (5 horas, semanal, semanal por modelo y uso adicional).
- El panel Agente muestra lo que Claude Code y Codex cargan en el espacio de trabajo: reglas, skills, subagentes, comandos, servidores MCP y hooks.
- La lista de sesiones muestra las sesiones recientes; **Reanudar esta sesión** continúa una.
- Tras un reinicio, los agentes que estaban en marcha continúan su sesión en la misma pestaña.
- Mantener despierto: el equipo no entra en reposo mientras un agente trabaja.
- Omitir las confirmaciones de permisos: un interruptor opcional, desactivado por defecto.
- Otros agentes de terminal: Gemini CLI, Qwen Code, GitHub Copilot CLI y OpenCode informan Trabajando, Esperando y Terminado mediante hooks que cozzle les pasa al arrancar, y Gemini CLI, Qwen Code y OpenCode muestran además su modelo y contexto en la barra de estado. Goose, Amp, Aider, Cursor CLI, Kiro CLI y Crush tienen nombre de pestaña, Trabajando según la salida y Esperando a partir de sus propias notificaciones o campana. Todos tienen restauración de sesión cuando la documentan; las solicitudes de permiso de Qwen Code, GitHub Copilot CLI (en su modo predeterminado) y OpenCode muestran la tarjeta con **Permitir** y **Denegar** y se responden por sus propios hooks, mientras que Gemini CLI, Codex y los demás se responden en la terminal (**Ir a la terminal**) ([detalles](docs/wiki/AI-Agents.md#agent-support-levels)).

**Terminal** ([detalles](docs/wiki/Terminal.md))
- Las pestañas de terminal funcionan con el motor de terminal Ghostty y pueden usar tu tipografía y tus colores de Ghostty.
- Las terminales siguen en marcha cuando cozzle se reinicia o se actualiza.
- Si sales mientras algo se está ejecutando, eliges entre **Terminar todo y salir** y **Seguir en segundo plano**.
- Cada pestaña toma el nombre del programa que se ejecuta en ella, como Claude Code o `npm run dev`.
- Busca texto en la terminal, incluido el historial de salida.
- Haz clic en un enlace para abrirlo en el navegador de cozzle o en tu navegador predeterminado, o para copiarlo.
- Pega una imagen para que Claude Code o Codex la lean; los archivos se pegan como rutas y un pegado de varias líneas pregunta antes.
- Menú contextual: copiar, pegar, limpiar, dividir y abrir una terminal nueva en la misma carpeta.
- Ajustes de tipografía, tamaño, tema de color, cursor, campana, velocidad de desplazamiento e historial ([detalles](docs/wiki/Settings.md#terminal)).
- Las teclas de edición de línea de macOS, como `⌘←` y `⌥⌫`, funcionan como en otras apps.
- Cerrar una pestaña con un programa en marcha pregunta antes.

**Navegador** ([detalles](docs/wiki/Browser.md))
- Las pestañas del navegador usan la vista web del sistema operativo; inicia sesión una vez y todas las pestañas la conservan, también tras reiniciar.
- La barra de direcciones abre direcciones web y archivos locales, y busca con el motor de búsqueda que elijas.
- Tamaños de dispositivo predefinidos: ajustado, móvil, tableta, PC y TV; en un panel estrecho la fila se desplaza en horizontal.
- Los agentes hacen clic, escriben y leen la página, la consola y la red en la pestaña que tú ves.
- Los agentes dibujan recuadros, resaltados, flechas y etiquetas sobre la página para mostrarte a qué se refieren.
- Herramientas de página (WebMCP): cuando un sitio ofrece herramientas para agentes de IA, los agentes las usan en lugar de ir haciendo clic por la página.
- Modo diseño (macOS): haz clic en un elemento de la página y escribe qué debe cambiar; tu agente recibe su selector, sus estilos y una captura ([detalles](docs/wiki/Browser.md#design-mode)).
- Los diálogos de la página (alert, confirm, prompt) aparecen como una tarjeta en su pestaña, así las demás pestañas siguen utilizables (macOS).
- Las descargas van a tu carpeta Descargas.
- Inicios de sesión guardados (macOS): las contraseñas se quedan en el Llavero y los agentes las rellenan en el sitio exacto sin verlas nunca; por defecto, cozzle te pregunta antes; al iniciar sesión a mano, una barra ofrece guardar o actualizar la contraseña ([detalles](docs/wiki/Browser.md#saved-logins)).
- Las llaves de acceso son solo tuyas: solo tú puedes iniciar una solicitud de llave de acceso, nunca un agente (en macOS hace falta una compilación con el permiso de llaves de acceso de Apple, que las versiones actuales no tienen).
- Extensiones (macOS 15.4 o posterior) y scripts de usuario, instalados solo por ti.
- Inspector web, zoom, página de inicio para pestañas nuevas e impresión en macOS.

**Git** ([detalles](docs/wiki/Git-Graph.md))
- Pestaña de grafo de Git: carriles de commits, etiquetas de ramas y tags, avatares de autores, búsqueda, detalles del commit con los archivos cambiados y columnas que se redimensionan arrastrando (en una pestaña estrecha, la tabla y la barra de herramientas se desplazan en horizontal).
- El grafo se mantiene al día con fetch en segundo plano.
- Barra de herramientas: fetch, pull, push, publicar una rama, crear una rama y stash.
- Acciones del grafo desde el menú contextual: checkout, crear ramas y tags, cherry-pick, revert, merge, rebase, reset, squash, eliminar un commit, editar un mensaje, comparar commits y abrir en el host de código (GitHub, GitLab, Bitbucket, Gitea, Forgejo).
- Los stashes aparecen en el grafo: aplícalos, sácalos, míralos, crea una rama a partir de ellos o elimínalos.
- Barra de conflictos: muestra la operación y los archivos en conflicto, con **Aceptar actual**, **Aceptar entrante** y **Aceptar ambos** por archivo o por conflicto.
- Los conflictos con una respuesta segura se resuelven solos, y una resolución que hiciste una vez se reutiliza.
- Las acciones que pierden trabajo (hard reset, push forzado, borrar una rama o un tag) preguntan antes.
- Panel Control de código fuente: ve los cambios por repositorio; stage, unstage, descartar, commit, **Commit y subir**, **Commit y sincronizar**, enmendar, cambiar de rama y stash.
- Comenta líneas de un cambio en ese panel y envía los comentarios con **Enviar** al agente que editó el archivo por última vez ([detalles](docs/wiki/Side-Panels.md#source-control)).

**Archivos y editor** ([detalles](docs/wiki/File-Editor.md))
- Árbol de archivos con colores de estado de Git y un menú contextual para crear, renombrar, mover, copiar y eliminar (a la Papelera).
- **Editando la IA**, bajo el árbol, lista los archivos que un agente está editando o acaba de editar, con el nombre del agente.
- Pestañas de editor con resaltado de sintaxis para 35 lenguajes, entre ellos TypeScript, Python, Go, Rust, Java, Swift, C/C++, Dart, Vue y Dockerfile.
- Teclas de Vim opcionales: modos normal, inserción y visual, operadores con movimientos y objetos de texto, conteos, repetición con `.`, registros y `:w`/`:q` ([detalles](docs/wiki/File-Editor.md#vim-keys)).
- **Puntos de control** bajo el árbol: los archivos de cada turno del agente se guardan aparte del historial de Git; mira qué cambió desde un turno o restaura los archivos a ese punto.
- Edición: varios cursores y selección en columna, ampliar la selección por sintaxis, ir al archivo, ir al símbolo, atrás y adelante, y barras de cambios respecto al último commit con **Revertir cambio**.
- Servidores de lenguaje: autocompletado, tarjetas de tipos y de firma, ir a la definición, buscar referencias e implementaciones, renombrar en varios archivos con vista previa, formatear (también al guardar) y símbolos del espacio de trabajo, todo en el menú contextual y en la paleta de comandos.
- El trabajo más pesado se lo pasas al agente junto al editor: **Preguntar al agente**, **Corregir con agente**, o Claude Code y Codex en una terminal.
- Depurador para Python (debugpy) y C, C++, Rust y Swift (lldb-dap): puntos de interrupción con condiciones, ejecución paso a paso, pila de llamadas, variables, expresiones de inspección y una consola de depuración ([detalles](docs/wiki/File-Editor.md#debugger)).
- Archivos grandes: se editan hasta 20 MB y se abren en solo lectura hasta 50 MB; en archivos grandes se desactivan el ajuste de líneas y los servidores de lenguaje para no ralentizar la escritura ([detalles](docs/wiki/File-Editor.md)).
- Los problemas se muestran en la propia línea, con color según su gravedad y el mensaje al final de la línea.
- Un contador de problemas en la esquina; `F8` y `⇧F8` van al problema siguiente y al anterior.
- Correcciones rápidas para un problema, desde su tarjeta o con el teclado.
- **Corregir con agente** envía un problema a Claude Code o Codex.
- **Preguntar al agente** pregunta sobre las líneas seleccionadas; un cambio propuesto se muestra como un diff que puedes **Aplicar** o **Descartar**.
- Una respuesta puntual se detiene a los 3 minutos por defecto; el límite es un ajuste ([detalles](docs/wiki/File-Editor.md#fix-with-agent-and-ask-agent)).
- Información del commit en la línea del cursor: quién la cambió, cuándo y en qué commit; pasa el puntero para ver los detalles.
- Errores de archivo en lenguaje llano y con acciones: **Recargar del disco** o **Conservar mis cambios** cuando un archivo cambió en el disco, y **Reintentar** cuando falla un guardado.
- Avisos del servidor de lenguaje que se resuelven con un clic: **Confiar** en la carpeta, **Instalar** un servidor que falta o **Reintentar** uno que se detuvo.
- Una pestaña con cambios sin guardar queda marcada, y al cerrarla se pregunta antes.

**Búsqueda** ([detalles](docs/wiki/Side-Panels.md#search))
- Busca en todo el espacio de trabajo mientras escribes, con coincidencia de mayúsculas, palabra completa y expresión regular.
- Limita la búsqueda a los archivos que incluyas o excluyas.
- Reemplaza una coincidencia, un archivo o todo.

**Ajustes y actualizaciones** ([detalles](docs/wiki/Settings.md))
- Guarda los ajustes **para todos** los proyectos o **en el proyecto**, en un archivo que tu equipo puede compartir; lo eliges arriba en Ajustes.
- Busca los ajustes por su nombre.
- La interfaz está en 8 idiomas y sigue el idioma del sistema por defecto.
- **Permisos** muestra lo que cozzle puede usar en macOS; **Cámara** y **Micrófono** piden acceso a macOS primero, para los sitios web que los necesitan ([detalles](docs/wiki/Settings.md)).
- **Actualizar ahora** descarga la versión nueva, comprueba su firma y su suma de verificación, y reinicia donde estabas, con las terminales aún en marcha ([detalles](docs/wiki/Security-and-Privacy.md#update-signatures)).
- Una lista con todos los atajos y, en macOS, una barra de menús completa.
- Si cozzle se cierra inesperadamente o su ventana deja de responder, guarda un informe en tu equipo (no se envía nada) y te avisa en el siguiente inicio; haz clic para ver el archivo y adjúntalo a un issue ([detalles](docs/wiki/Feedback-and-Issues.md#crash-and-hang-reports)).

**Privacidad**: todo se ejecuta en tu equipo, sin telemetría. Cada petición de red que hace cozzle está listada en [Por qué las empresas pueden confiar en cozzle](#enterprise).

## CLI de cozzle para agentes

`cozzle` es un comando que controla la app desde dentro de una terminal de cozzle: pestañas, navegador, archivos, worktrees y notificaciones. Los agentes lo reciben, junto con su guía, automáticamente cuando inicias `claude` o `codex` en una terminal de cozzle, así que no hay nada que configurar. Por ejemplo, `cozzle browser open http://localhost:3000` abre una página en la pestaña del navegador que tú ves.

Todos los comandos están en la página [cozzle CLI](docs/wiki/Cozzle-CLI.md) de la wiki.

## Atajos de teclado

| Acción | macOS |
|---|---|
| Paleta de comandos | `⇧⌘P` |
| Nueva pestaña de terminal / navegador / grafo de Git | `⌘T` / `⇧⌘B` / `⇧⌘H` |
| Dividir a la derecha / abajo con una terminal nueva | `⌘D` / `⇧⌘D` |
| Pestaña siguiente / anterior | `⇧⌘]` / `⇧⌘[` |
| Ir a la pestaña 1–10 / al espacio de trabajo 1–10 | `⌘1`…`⌘0` / `⌥1`…`⌥0` |
| Archivos / Control de código fuente / Buscar / Agente | `⇧⌘E` / `⇧⌘G` / `⇧⌘F` / `⇧⌘S` |
| Preguntar al agente (en el editor) | `⇧⌘I` |
| Ajustes | `⌘,` |

Todos los atajos, y las teclas para Linux y Windows, están en [Keyboard shortcuts](docs/wiki/Keyboard-Shortcuts.md) en la wiki.

<a id="enterprise"></a>
## Por qué las empresas pueden confiar en cozzle

**Local primero.** cozzle se ejecuta por completo en tu equipo. No hay cuenta de cozzle ni servidor de cozzle, y no sube tu código, archivos, salida de terminal ni prompts a ningún sitio. Lo que tus agentes envían a sus propios proveedores queda entre tú y esas herramientas; cozzle no lo intermedia ni lo registra.

**Sin telemetría.** El código de cozzle no contiene analítica, seguimiento de uso ni informes de fallos. Puedes comprobarlo tú mismo: todas las peticiones salientes están listadas abajo.

<a id="network-access"></a>
**Acceso a la red, al completo.** Aparte de las páginas que tú (o un agente) abráis en una pestaña de navegador, cozzle solo hace estas peticiones:

| Cuándo | Petición | Qué se envía |
|---|---|---|
| Una pestaña de grafo de Git muestra autores de commits | Imagen de avatar de Gravatar (`gravatar.com/avatar/<md5>`). Para direcciones `users.noreply.github.com`, de GitHub (`avatars.githubusercontent.com`, `github.com`). Si el `origin` del repositorio está en github.com, primero `GET https://api.github.com/repos/<owner>/<repo>/commits` para encontrar el avatar de GitHub del autor | Gravatar: solo el hash MD5 del correo del autor. Noreply de GitHub: el id de usuario o login que ya es público en la dirección. API de GitHub: el nombre del repositorio y los hashes de commit, nunca el correo ni un token de sesión. Las imágenes se guardan en caché en `~/.cache/cozzle/avatars-v2`. Un "sin imagen" se recuerda durante un día; los errores de red no se recuerdan. |
| Escribes en la barra de direcciones algo que no es una dirección | Búsqueda en el motor elegido en Ajustes → Navegador → Motor de búsqueda: Google (predeterminado), Bing, DuckDuckGo, Naver, Daum, Nate, Yahoo! JAPAN, Baidu, Qwant, WEB.DE o UOL | Solo el texto que escribiste |
| cozzle busca una versión nueva: 10 segundos después de arrancar, luego cada 6 horas, y cuando eliges "업데이트 확인…" (Buscar actualizaciones) en el menú | `GET https://api.github.com/repos/teamBuzzle/cozzle/releases/latest`. **Actualizar ahora** descarga después el zip de la versión y `SHA256SUMS.txt` desde `github.com`, `release-assets.githubusercontent.com` y `objects.githubusercontent.com`. En una compilación desde el código fuente, **Instalar** ejecuta en su lugar `curl -fsSL https://raw.githubusercontent.com/teamBuzzle/cozzle/main/scripts/install.sh \| sh` en una pestaña de terminal visible, que descarga el script de `raw.githubusercontent.com` y luego los archivos de la versión indicados arriba. | Nada. Sin credenciales, solo la cabecera `User-Agent: cozzle/<versión>`. Para detener la comprobación automática, desactiva Ajustes → General → "업데이트 자동 확인" (Buscar actualizaciones automáticamente), o pon `"updateCheck": false` en `~/.config/cozzle/settings.json`. Un archivo de ajustes del espacio de trabajo no puede activarla ni desactivarla. |

**El uso de Claude no necesita red.** cozzle no lee tu token de inicio de sesión de Claude Code ni el Llavero, y no llama a ninguna API de uso. El modelo, el contexto y los límites del plan vienen de la propia línea de estado de Claude Code en tu equipo, y el uso de Codex, de su registro de sesión. ([cómo funciona](docs/wiki/Security-and-Privacy.md#how-cozzle-gets-claude-usage))

**La CLI es local y acotada.** El comando `cozzle` llega a la app solo dentro de este equipo, con un token aleatorio que reciben únicamente las terminales que abre cozzle. Otros equipos no pueden alcanzarla y las peticiones sin el token se rechazan. ([detalles](docs/wiki/Security-and-Privacy.md#the-cozzle-cli-channel))

**Sin control remoto desde el móvil, a propósito.** cozzle no tiene app móvil, servidor de retransmisión ni emparejamiento para manejar tus agentes desde un teléfono u otra red. Eso supondría un relé en la nube o un puerto abierto capaz de escribir en terminales que contienen tu código y tus credenciales, así que cozzle lo deja fuera pensando en el uso empresarial. Todo se maneja desde el equipo donde se ejecuta.

**Las actualizaciones están firmadas.** El archivo de sumas de cada versión se firma con la clave propia del equipo, y cozzle no instala una actualización cuya firma o suma no coincida. ([detalles](docs/wiki/Security-and-Privacy.md#update-signatures))

**Lo que cozzle guarda en disco.** Los ajustes, el estado para restaurar, y las cookies y los datos de sitios del navegador para que sigas con la sesión iniciada. cozzle nunca guarda tokens ni claves de Claude o Codex. Ajustes → Navegador → Avanzado → Datos de sitios → **Borrar…** elimina los datos del navegador. ([todos los archivos](docs/wiki/Security-and-Privacy.md#what-stays-on-disk))

**Los agentes nunca ven las contraseñas guardadas, y los inicios de sesión guardados son solo para macOS.** Las contraseñas se quedan en el Llavero de macOS, donde cada elemento pertenece a la app que lo guardó. En Linux y Windows, cualquier app que se ejecute con el mismo usuario puede leer los almacenes de contraseñas, así que cozzle no guarda inicios de sesión ahí. Los agentes pueden rellenar un inicio de sesión en el sitio exacto pero no leerlo, y solo tú puedes iniciar una solicitud de llave de acceso. ([detalles](docs/wiki/Browser.md#saved-logins))

**Tú controlas los permisos de los agentes.** Omitir las confirmaciones de permisos está desactivado por defecto y solo tú puedes activarlo, en Ajustes. Un archivo de ajustes que viene con un proyecto puede desactivarlo, pero nunca activarlo. ([detalles](docs/wiki/AI-Agents.md#skip-permission-prompts))

**El contenido que leen los agentes se trata como datos.** Las páginas web, los archivos, la salida de la terminal y la salida de otros agentes pueden contener texto escrito para dirigir a un agente. La guía de cozzle indica a los agentes que acepten instrucciones solo de ti y que pregunten antes de actuar ante una petición que vino del contenido. ([detalles](docs/wiki/Security-and-Privacy.md#content-that-agents-read))

**Límites para los agentes que inician agentes.** Una petición inicia como máximo 4 agentes, un repositorio admite como máximo 8 worktrees de este tipo y recibes una notificación cada vez que un agente inicia otros. La tarea se pasa como datos y nunca se ejecuta como un comando. ([detalles](docs/wiki/Security-and-Privacy.md#agents-started-on-a-task))

**Corregir con agente y Preguntar al agente envían código solo cuando haces clic.** Una respuesta puntual puede leer archivos, pero no ejecutar comandos ni cambiar archivos, y un cambio propuesto se aplica solo cuando haces clic en **Aplicar**. ([detalles](docs/wiki/Security-and-Privacy.md#fix-with-agent-and-ask-agent))

**Los archivos de un proyecto no pueden ejecutar código.** Un archivo de ajustes que viene con un repositorio solo puede cambiar ajustes de apariencia y comodidad, y los servidores de lenguaje se inician solo en las carpetas en las que confías. ([detalles](docs/wiki/Security-and-Privacy.md#workspace-settings-file))

**Acciones de Git prudentes.** El grafo de Git pide confirmación antes de un hard reset, un push forzado y cada borrado de rama o tag. El push forzado usa solo la forma segura, que se niega a sobrescribir commits remotos que aún no has traído. ([detalles](docs/wiki/Security-and-Privacy.md#git-graph))

**Código abierto y auditable.** cozzle tiene licencia MIT. Toda la aplicación es un único código Rust que puedes leer, compilar y auditar tú mismo.

**Licencia permisiva, sin ataduras para uso empresarial.** cozzle se publica bajo la [licencia MIT](LICENSE). Las empresas pueden usarlo de forma interna o comercial, modificarlo y redistribuirlo sin tarifas, registros ni recuento de puestos, y nunca tienen que publicar su propio código. La única condición es conservar el aviso de copyright y de licencia en las copias de cozzle; se ofrece tal cual, sin garantía. Ninguna dependencia es solo GPL. ([detalles](docs/wiki/Security-and-Privacy.md#license))

## Cómo se comprueba cozzle

- **Cada push y pull request** compila y prueba cozzle en macOS, Linux y Windows, y ejecuta Clippy tratando las advertencias como errores.
- **Las dependencias** se comprueban con cargo-deny contra la base de avisos de RustSec y una lista de licencias compatibles con MIT, y solo vienen de crates.io. Dependabot propone actualizaciones cada semana.
- **Análisis estático** con CodeQL, y cada semana OpenSSF Scorecard puntúa las prácticas de seguridad del repositorio (insignia de arriba).
- **Pruebas de propiedades y fuzzing** envían entradas aleatorias a los analizadores que leen datos externos (salida de Git, respuestas de servidores, URL remotas, fragmentos), para que una entrada malformada no pueda bloquear la app. El fuzzing se ejecuta en cada pull request y cada semana.
- **Las versiones** las compila el flujo de publicación, con sumas de verificación firmadas, una firma Sigstore, procedencia SLSA Build Level 3 y un SBOM CycloneDX.

Detalles: [Reliability and supply chain](docs/wiki/Reliability-and-Supply-Chain.md).

## Para organizaciones

- **Ajustes que fija tu equipo de TI.** Un perfil de configuración de macOS distribuido por tu MDM, una clave del registro de Windows o un archivo en Linux pueden desactivar la omisión de permisos, las extensiones, los scripts de usuario, los inicios de sesión guardados, la búsqueda de actualizaciones, Arreglar con agente / Preguntar al agente, las carpetas remotas y el modo diseño, dejar siempre activado **Preguntar antes de que los agentes usen inicios de sesión guardados**, y limitar con qué agentes trabaja cozzle y cuántos se inician a la vez. Esas filas muestran **Administrado por tu organización** y nadie puede cambiarlas.
- **Descargas verificables.** Cada archivo de la versión lleva una prueba de compilación de GitHub (`gh attestation verify <archivo> -R teamBuzzle/cozzle`) y una suma de comprobación firmada, para que un equipo de seguridad pueda aprobar cozzle aunque aún no tenga firma de código de la plataforma ([detalles](docs/wiki/Security-and-Privacy.md#update-signatures)).
- **Un registro de auditoría local.** Una línea por cada acción de un agente (comandos, páginas abiertas, respuestas a permisos, inicios de sesión rellenados, fusiones de worktree) en un archivo solo en este equipo. Nunca se escriben contraseñas ni texto escrito.
- **Funciona detrás de un proxy de empresa.** Los terminales conservan tu proxy y tus certificados, y la búsqueda de actualizaciones de cozzle sigue el proxy del sistema.

Cómo configurarlo, con archivos de ejemplo: [For organizations](docs/wiki/For-Organizations.md).

Cuestionario de seguridad: [Enterprise and security review](docs/wiki/Enterprise-and-Security-Review.md).

## Compilar desde el código fuente

Necesitas una versión estable reciente de la toolchain de Rust (edition 2024).

```sh
git clone https://github.com/teamBuzzle/cozzle.git
cd cozzle
cargo build --release                        # genera target/release/cozzle y target/release/cozzle-cli
./target/release/cozzle <folder> [<folder> ...]   # abre carpetas como espacios de trabajo; sin argumentos restaura la última sesión
```

En macOS, `scripts/bundle-dev.sh release` compila y abre una `cozzle.app` de desarrollo. Los requisitos y los detalles están en [Getting started](docs/wiki/Getting-Started.md#build-from-source) en la wiki.

## Plataformas compatibles

- **macOS**: la plataforma principal. cozzle se desarrolla y se usa a diario en macOS.
- **Linux** (x86_64, aarch64) **y Windows** (x86_64) tienen soporte completo: se compilan y prueban en CI con cada push a `main`, en cada pull request y cada semana. Funcionan las terminales, los agentes, Git, los archivos, el navegador, **Actualizar ahora** (en su lugar, con firma comprobada), mantener despierto, las notificaciones y los inicios de sesión guardados, igual que en macOS. Estos se guardan en un almacén cifrado que abres con una contraseña maestra, porque en estos sistemas cualquier programa que ejecutes puede leer el almacén de contraseñas del sistema. Solo en macOS: modo de diseño, extensiones del navegador, tarjetas de diálogo de la página, `browser screenshot`, la barra para guardar contraseñas, la tarjeta de confirmación antes de que los agentes usen inicios de sesión guardados y la barra de menús. En Windows, las terminales terminan al cerrar la app (sin host de terminales). Tabla completa: [Compatibilidad de plataformas](docs/wiki/Platform-Support.md). La integración con agentes requiere zsh, bash o sh.
- La interfaz está disponible en español, inglés, coreano, japonés, chino simplificado, portugués de Brasil, alemán y francés. Se elige en Ajustes → General → Idioma; por defecto sigue el idioma del sistema.

## Contribuir / Comentarios

cozzle lo desarrolla el equipo de Buzzle y se aceptan pull requests de cualquier persona. Para un cambio grande, abre primero un issue para acordar el enfoque y sigue después los [pasos para pull requests](CONTRIBUTING.md#pull-requests). También puedes [abrir un issue](https://github.com/teamBuzzle/cozzle/issues/new/choose) como informe de error, solicitud de función o pregunta. Las preguntas se pueden escribir en cualquier idioma. Las guías de uso están en la [wiki](https://github.com/teamBuzzle/cozzle/wiki).

Por qué: cozzle se ejecuta junto a tus terminales, tus sesiones del navegador y tus credenciales, así que un miembro del equipo revisa cada línea de un pull request externo y solo el equipo puede fusionarlo. Eso mantiene cerrada una vía de ataque a la cadena de suministro y verificables las promesas de privacidad. La licencia MIT te sigue permitiendo auditar, hacer fork y cambiarlo todo. [Más información](CONTRIBUTING.md#why-cozzle-works-this-way).

Quién lo mantiene: el equipo de Buzzle, que desarrolla y opera Buzzle sin interrupción desde febrero de 2022. cozzle es la herramienta que el equipo usa a diario para construir Buzzle, así que se mantiene porque el equipo depende de ella: versiones firmadas frecuentes, revisión semanal de dependencias y cambios de terceros, y una licencia MIT que permite a tu organización compilar y firmar su propia copia en cualquier momento. [Detalles](SECURITY.md#who-maintains-cozzle-and-for-how-long).

Informa de las vulnerabilidades de seguridad de forma privada mediante un [aviso de seguridad](https://github.com/teamBuzzle/cozzle/security/advisories/new), no en un issue público. Consulta [SECURITY.md](SECURITY.md) y [CONTRIBUTING.md](CONTRIBUTING.md).

Documentos del proyecto: [Gobernanza](GOVERNANCE.md), [Código de conducta](CODE_OF_CONDUCT.md), [Hoja de ruta](ROADMAP.md), [Arquitectura](docs/ARCHITECTURE.md), [Caso de aseguramiento](docs/ASSURANCE_CASE.md) (en inglés).

## Licencia

MIT. Consulta [LICENSE](LICENSE).
