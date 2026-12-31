[English](README.md) | [한국어](README.ko.md) | [日本語](README.ja.md) | [简体中文](README.zh-CN.md) | **Español** | [Français](README.fr.md) | [Deutsch](README.de.md) | [Português (Brasil)](README.pt-BR.md)

<h1 align="center"><img src="assets/icon/cozzle-512.png" width="56" height="56" alt="" align="absmiddle"> cozzle</h1>

<h3 align="center">El ADE para desarrolladores web</h3>

<p align="center">
  <a href="https://github.com/teamBuzzle/cozzle/actions/workflows/ci.yml"><img src="https://github.com/teamBuzzle/cozzle/actions/workflows/ci.yml/badge.svg?branch=main" alt="CI"></a>
  <a href="https://scorecard.dev/viewer/?uri=github.com/teamBuzzle/cozzle"><img src="https://raw.githubusercontent.com/teamBuzzle/cozzle/badges/scorecard.svg" alt="OpenSSF Scorecard"></a>
  <a href="https://www.bestpractices.dev/projects/17648"><img src="https://www.bestpractices.dev/projects/17648/badge" alt="OpenSSF Best Practices"></a>
  <a href="https://codecov.io/gh/teamBuzzle/cozzle"><img src="https://codecov.io/gh/teamBuzzle/cozzle/graph/badge.svg" alt="Test coverage"></a>
  <a href="https://api.reuse.software/info/github.com/teamBuzzle/cozzle"><img src="https://api.reuse.software/badge/github.com/teamBuzzle/cozzle" alt="REUSE compliant"></a>
  <a href="https://slsa.dev"><img src="https://slsa.dev/images/gh-badge-level3.svg" alt="SLSA Build Level 3"></a>
  <a href="https://github.com/teamBuzzle/cozzle/releases"><img src="https://raw.githubusercontent.com/teamBuzzle/cozzle/badges/downloads.svg" alt="Downloads"></a>
  <img src="https://img.shields.io/badge/platform-macOS%20%7C%20Windows%20%7C%20Linux-blue" alt="Platforms: macOS, Windows and Linux">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue.svg" alt="License: MIT"></a>
</p>

<p align="center">Cuando tu agente arregla una interfaz web, comprueba el resultado él mismo en la misma pestaña del navegador que estás mirando. Tu terminal, tu navegador y Git están en una sola ventana. El agente trabaja también en los sitios donde ya iniciaste sesión y nunca ve tus contraseñas.</p>

<p align="center"><img src="assets/screenshots/agent-demo-v2.gif" alt="Un agente marca un botón desbordado en la página, lo corrige y lo comprueba; varios agentes muestran su estado lado a lado; una solicitud de permiso se responde desde una tarjeta"></p>

<a id="install"></a>
## Instalación

**macOS** (Apple silicon e Intel). Ejecuta esto en una terminal:

```sh
curl -fsSL https://raw.githubusercontent.com/teamBuzzle/cozzle/main/scripts/install.sh | sh
```

El script descarga la última versión, la comprueba con `SHA256SUMS.txt` y coloca `cozzle.app` en `/Applications` (o `~/Applications`). Cuando sale una versión nueva, cozzle muestra **Actualizar ahora** y se actualiza de la misma forma.

O con Homebrew:

```sh
brew install --cask teambuzzle/cozzle/cozzle
```

También puedes descargar el `.dmg` desde [Releases](https://github.com/teamBuzzle/cozzle/releases). La app no está firmada con un Apple Developer ID, así que macOS bloquea el primer inicio, y desde macOS 15 clic derecho → Abrir ya no lo evita. El comando de instalación y Homebrew no tienen este problema porque quitan el atributo de cuarentena de la descarga. Con el `.dmg`, intenta abrir cozzle una vez, luego ve a Ajustes del Sistema → Privacidad y seguridad y haz clic en **Abrir igualmente**, o ejecuta `xattr -dr com.apple.quarantine /Applications/cozzle.app`.

**Linux** (x86_64 y aarch64; glibc 2.39 o posterior, como Ubuntu 24.04, con WebKitGTK 4.1). El mismo comando instala `cozzle` y `cozzle-cli` en `~/.local/bin` y una entrada de menú en `~/.local/share/applications`. Para actualizar, ejecútalo de nuevo o haz clic en **Actualizar ahora** en la tarjeta de actualización, que reemplaza ambos archivos en su sitio. Para instalarlo para todos los usuarios y actualizarlo con tu gestor de paquetes, añade una vez el repositorio firmado de cozzle ([pasos](docs/wiki/Getting-Started.md#install-with-apt-or-dnf-linux)) y ejecuta `sudo apt install cozzle` (Ubuntu 24.04 o posterior, Debian 13) o `sudo dnf install cozzle` (Fedora 44 o posterior). Su clave de firma es `8860E4F23953A5690FEEE3F724467D7DF2CC1F4B`, válida hasta el 2031-12-26.

**Windows** (x86_64). Descarga `cozzle-v<versión>-windows-x86_64.zip` desde [Releases](https://github.com/teamBuzzle/cozzle/releases), descomprímelo y ejecuta `cozzle.exe`. Los binarios no tienen firma de código, así que SmartScreen puede avisar en el primer inicio (Más información → Ejecutar de todas formas).

**Con un prompt** (macOS, Linux y Windows). Si ya usas un agente de programación como Claude Code, Codex o Gemini CLI, pégale este texto. Le pide que instale cozzle y que te responda en tu idioma:

```text
Install cozzle (https://github.com/teamBuzzle/cozzle) on this computer.
Download https://raw.githubusercontent.com/teamBuzzle/cozzle/main/docs/AGENT_INSTALL.md with curl, read all of it, then follow it.
Ask me before anything that needs my password or replaces an installed cozzle.
Answer in my language.
```

El agente sigue los [pasos de instalación para agentes](docs/AGENT_INSTALL.md). Comprueba la descarga con `SHA256SUMS.txt` y te pregunta antes de reemplazar un cozzle ya instalado. Al final te dice la versión, dónde está cozzle y cómo quitarlo. Los archivos son los mismos de arriba, así que lo dicho sobre la falta de firma también vale aquí.

Detalles y solución de problemas: [Getting started](docs/wiki/Getting-Started.md#1-install).

Funciona con Claude Code, Codex y otros agentes de terminal. ADE significa entorno de desarrollo agéntico (Agentic Development Environment). El equipo de Buzzle lo construye en Rust con [gpui](https://www.gpui.rs/) y lo usa cada día para desarrollar Buzzle.

Todo se ejecuta en tu equipo. La app cozzle funciona en local, y los agentes que conectas hablan con las API de sus propios proveedores.

## Lo más destacado

- **Agent Browser Point: Tu agente señala en la página.** En lugar de describir un problema con palabras, dibuja un recuadro, una flecha y una etiqueta en el punto exacto de la pestaña del navegador que estás mirando. No hace falta que se lo pidas.
- **Mira la página mientras tu agente la construye.** Tu agente escribe el código y prueba la página en la pestaña del navegador que tienes delante. Ves cada clic, y el agente puede dibujar un recuadro alrededor de lo que quiere señalar. Si algo falla, lo arregla y vuelve a comprobarlo.
- **Revisa los cambios antes de quedártelos.** cozzle guarda los archivos antes de cada turno de Claude Code, lista los que un agente está editando en ese momento y te deja comentar líneas de su diff para el agente.
- **Sabes qué agente te necesita.** La pestaña que te espera se pone amarilla en la barra lateral, y las solicitudes de permiso llegan como una tarjeta que respondes sin ir a buscar la terminal.
- **Da una tarea a varios agentes y quédate con el mejor resultado.** Cada agente tiene su propio git worktree, así que los intentos no chocan. Compáralos lado a lado, fusiona el que te guste y cierra el resto.
- **Sigue donde lo dejaste.** Las terminales siguen en marcha cuando cozzle se reinicia o se actualiza. Vuelven los espacios de trabajo, las pestañas y las páginas del navegador, y los agentes continúan su sesión.
- **Tu código no sale de tu equipo.** Sin cuenta, sin servidor de cozzle y sin telemetría. La licencia es MIT.

## Funciones

<table>
  <tr>
    <td width="50%" valign="top">
      <h3>Agent Browser Point</h3>
      <p>Tu agente te muestra a qué se refiere, directamente en la página. Dibuja recuadros, flechas y etiquetas en la pestaña del navegador que estás mirando, así no tienes que adivinar de qué botón habla.</p>
      <ul>
        <li>Sirve para explicar errores, comentar el diseño y hacer revisiones: la marca está sobre el propio elemento, con una explicación de una línea.</li>
        <li>Responde en la propia marca. Tu agente puede preguntar ahí «¿este botón o el otro?», y tú puedes quitar las marcas que no necesites.</li>
        <li>Las marcas siguen el desplazamiento de la página y nunca bloquean tus clics.</li>
        <li>Se mantienen al recargar o reiniciar, hasta que la pestaña va a otra dirección o el agente las borra.</li>
      </ul>
      <p><a href="docs/wiki/Browser.md#agent-browser-point">Más →</a></p>
    </td>
    <td width="50%" valign="top"><img src="assets/screenshots/features/browser.gif" width="480" alt="Un agente marca con un recuadro rojo y una etiqueta un botón que se sale de su tarjeta, lo corrige y lo marca en verde"></td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <h3>Agentes lado a lado</h3>
      <p>Inicia cualquier agente de programación compatible que tengas instalado, o una terminal sin más, en su propio git worktree y su propia rama, directamente desde el menú contextual de un repositorio. <b>Probar con varios agentes…</b> da la misma tarea a hasta cuatro agentes a la vez. Cuando terminan, <b>Comparar lado a lado</b> muestra una columna por intento con sus cambios y una vista previa de su página, y <b>Fusionar este y cerrar los demás</b> se queda con el ganador.</p>
      <ul>
        <li><b>Tomar este archivo</b> copia un solo archivo de otro intento.</li>
        <li><b>Fusionar y cerrar worktree</b> trae la rama de vuelta y limpia; <b>Cerrar worktree</b> conserva la rama. Una carpeta con archivos que Git ignora, como <code>.env</code>, va a la papelera.</li>
        <li>Si hay un conflicto, todo se detiene y se abre el grafo de Git. El trabajo sin confirmar nunca se descarta sin preguntarte.</li>
        <li>Los agentes pueden crear y fusionar worktrees por su cuenta con la CLI de cozzle.</li>
      </ul>
      <p><a href="docs/wiki/Workspaces-and-Tabs.md#worktree-per-agent">Más →</a></p>
    </td>
    <td width="50%" valign="top"><img src="assets/screenshots/features/agents.gif" width="480" alt="Tres agentes trabajan en la misma tarea en worktrees separados y sus resultados se comparan en columnas"></td>
  </tr>
  <tr>
    <td valign="top">
      <h3>Navegador integrado</h3>
      <p>Las pestañas del navegador usan la vista web del sistema, y los agentes manejan la misma pestaña que estás mirando. Abren páginas, hacen clic, escriben, leen la consola y la red, y dibujan recuadros, flechas y etiquetas para mostrarte a qué se refieren. Inicia sesión una vez y todas las pestañas la conservan, incluso tras reiniciar. En un Mac con chip de Apple, las pestañas también pueden usar Chromium, una descarga opcional con sus propios inicios de sesión.</p>
      <ul>
        <li><b>Modo diseño</b>: haz clic en un elemento y describe el cambio; tu agente recibe su selector, sus estilos y una captura.</li>
        <li>Tamaños de dispositivo para móvil, tableta, PC y TV, y herramientas de página (WebMCP) cuando un sitio las ofrece a los agentes, con una insignia WebMCP en la barra de direcciones que las muestra.</li>
        <li>Los formularios que un sitio marca para agentes también son herramientas de página: el agente rellena el formulario y tú lo revisas y lo envías, salvo que el sitio permita enviarlo. Si las herramientas de página de un sitio están mal configuradas, cozzle muestra los problemas al agente y en la consola de la página.</li>
        <li>Los inicios de sesión guardados se quedan en el Llavero de macOS, o en un almacén cifrado en Linux y Windows. Los agentes pueden rellenarlos en el sitio exacto pero nunca los ven, y cuando inicias sesión o te registras a mano una barra te ofrece guardar la contraseña.</li>
        <li>Solo tú puedes iniciar una solicitud de llave de acceso, nunca un agente. En macOS hace falta una compilación con el permiso de llaves de acceso de Apple, que las versiones actuales no tienen.</li>
        <li>Cuando un agente necesita que inicies sesión, escribas un código o resuelvas un captcha, la pestaña del navegador lo indica en una barra sobre la página, con los botones Ahora no y Ya está, el icono de la pestaña convertido en una mano y una notificación con sonido.</li>
        <li>Un agente que prueba con otra cuenta abre el sitio en una sesión aparte (<code>browser open --session qa</code>), con sus propias cookies y almacenamiento, así que tus inicios de sesión siguen intactos. La pestaña muestra un icono de cookie, y la barra lateral añade <b>Sesión aparte</b> y el nombre de la sesión.</li>
        <li>Una ventana emergente de inicio de sesión se abre sobre la página que la pidió y le devuelve el resultado, como en un navegador común. Arriba siempre se ve la dirección real, y los agentes la manejan como cualquier otra pestaña.</li>
        <li>La barra de direcciones abre direcciones y archivos locales, y busca con el motor que elijas. Las descargas van a tu carpeta Descargas.</li>
        <li>Extensiones (macOS 15.4 o posterior, Windows) y scripts de usuario que solo instalas tú, inspector web, zoom, página de inicio, impresión en macOS y diálogos de página como tarjeta en su propia pestaña, para que las demás sigan utilizables.</li>
      </ul>
      <p><a href="docs/wiki/Browser.md">Más →</a></p>
    </td>
    <td valign="top"><img src="assets/screenshots/features/browser.png" width="480" alt="Un agente trabaja en la terminal y recarga una página local en la pestaña del navegador de al lado"><br><br><img src="assets/screenshots/features/webmcp-badge.png" width="480" alt="La insignia WebMCP de la barra de direcciones, abierta con la lista de dos herramientas que ofrece la página: search_flights y book_flight"></td>
  </tr>
  <tr>
    <td valign="top">
      <h3>Grafo de Git</h3>
      <p>La pestaña del grafo de Git muestra los carriles de commits, las etiquetas de ramas y tags, los avatares de los autores y los archivos que cambió cada commit. Hace fetch en segundo plano, así que se mantiene al día mientras los agentes hacen push. Lo habitual está a un clic derecho, y todo lo que puede perder trabajo pregunta antes.</p>
      <ul>
        <li>Checkout, ramas, tags, cherry-pick, revert, merge, rebase, reset, squash, eliminar un commit, editar un mensaje, comparar commits y abrir en el host de código.</li>
        <li>Barra de herramientas con fetch, pull, push, publicar, nueva rama y stash; los stashes aparecen en el grafo.</li>
        <li>Una barra de conflictos con <b>Aceptar actual</b>, <b>Aceptar entrante</b> y <b>Aceptar ambos</b>. Los conflictos con una respuesta segura se resuelven solos, y una resolución que hiciste una vez se reutiliza.</li>
        <li>Antes de que Git reemplace un archivo que ignora, como un <code>.env</code> local, cozzle se detiene y te dice cuál es.</li>
        <li>Búsqueda y columnas que se redimensionan arrastrando; en una pestaña estrecha todo se desplaza en horizontal.</li>
      </ul>
      <p><a href="docs/wiki/Git-Graph.md">Más →</a></p>
    </td>
    <td valign="top"><img src="assets/screenshots/features/git-graph.gif" width="480" alt="La pestaña del grafo de Git con carriles de ramas, los detalles de un commit y el menú contextual"></td>
  </tr>
  <tr>
    <td valign="top">
      <h3>Editor de archivos</h3>
      <p>Abre un archivo desde el árbol y edítalo junto a tus agentes, con resaltado de sintaxis para 35 lenguajes y servidores de lenguaje para autocompletar, ir a la definición, referencias, renombrar y formatear. Los problemas aparecen en la propia línea, y <b>Corregir con agente</b> le pasa uno a tu agente. Selecciona unas líneas y usa <b>Preguntar al agente</b>; un cambio propuesto aparece como un diff que puedes <b>Aplicar</b> o <b>Descartar</b>.</p>
      <ul>
        <li>Un árbol de archivos con colores de estado de Git que crea, renombra, mueve, copia y elimina (a la Papelera).</li>
        <li>Varios cursores, selección en columna, ampliar la selección por sintaxis, ir al archivo o al símbolo, atrás y adelante, y barras de cambios respecto al último commit con <b>Revertir cambio</b>.</li>
        <li>Los servidores de lenguaje también dan tarjetas de tipos y de firma, implementaciones, renombrado con vista previa, formato al guardar y símbolos del espacio de trabajo. Los avisos ofrecen <b>Confiar</b>, <b>Instalar</b> o <b>Reintentar</b> con un clic.</li>
        <li>Un contador de problemas en la esquina, <code>F8</code> y <code>⇧F8</code> para recorrerlos, y correcciones rápidas desde la tarjeta o el teclado.</li>
        <li>ESLint, Biome y Ruff se ejecutan junto al servidor de lenguaje cuando el proyecto tiene su configuración; sus problemas y correcciones rápidas aparecen en el mismo lugar.</li>
        <li>Cuando el proyecto tiene configuración de formateador, guardar formatea el archivo con él (Prettier, Biome, Ruff, rustfmt; gofmt para Go), en carpetas de confianza.</li>
        <li>Un panel <b>Problemas</b> lista los problemas de los archivos abiertos por archivo; un clic lleva allí y <b>Corregir con agente</b> se lo pasa a tu agente.</li>
        <li>Teclas de Vim opcionales y un depurador para Python y para C, C++, Rust y Swift.</li>
        <li>Quién cambió la línea del cursor, cuándo y en qué commit.</li>
        <li>Se editan archivos de hasta 20 MB y se abren en solo lectura hasta 50 MB; el ajuste de líneas largas y los servidores de lenguaje se apagan donde ralentizarían la escritura.</li>
        <li>Los errores llegan en lenguaje llano y con una salida: <b>Recargar del disco</b> o <b>Conservar mis cambios</b> si un archivo cambió en el disco, <b>Reintentar</b> si falla un guardado. Las pestañas sin guardar quedan marcadas y preguntan antes de cerrarse.</li>
      </ul>
      <p><a href="docs/wiki/File-Editor.md">Más →</a></p>
    </td>
    <td valign="top"><img src="assets/screenshots/features/editor.gif" width="480" alt="El editor de archivos muestra un problema en la línea y Corregir con agente se lo envía al agente"></td>
  </tr>
  <tr>
    <td valign="top">
      <h3>Imágenes y vídeos</h3>
      <p>Mira una imagen o un vídeo sin salir de cozzle. Las imágenes se abren en un visor con zoom, animación y sus detalles: dimensiones, color, cámara, fecha y lugar.</p>
      <ul>
        <li>Deja el puntero sobre la ruta de una imagen en el terminal para verla al lado, y haz ⌘-clic para abrirla en el visor.</li>
        <li>Un SVG alterna entre imagen y texto.</li>
        <li>Las imágenes que adjuntas a Claude Code, las que lee y las que dibujan sus mods también se ven en el terminal.</li>
        <li>Los vídeos (MP4, MOV, WebM) se reproducen en el mismo visor, con duración, códec, fotogramas por segundo y tasa de bits. <code>cozzle media</code> cambia el título, el autor, las palabras clave y la fecha, o elimina la ubicación.</li>
      </ul>
      <p><a href="docs/wiki/File-Editor.md#view-an-image">Más →</a></p>
    </td>
    <td valign="top"><img src="assets/screenshots/features/images.png" width="480" alt="En el terminal, un script enumera las capturas que guardó y la vista previa de una página de tienda aparece debajo de la última ruta; al lado, el visor muestra una imagen de montañas al atardecer con su tamaño, fecha de captura y cámara"></td>
  </tr>
  <tr>
    <td valign="top">
      <h3>Terminales, pestañas y paneles</h3>
      <p>Las pestañas de terminal funcionan con el motor Ghostty y pueden usar tu tipografía y tus colores de Ghostty. Siguen en marcha cuando cozzle se reinicia o se actualiza, y cada pestaña toma el nombre de lo que se ejecuta en ella, como Claude Code o <code>npm run dev</code>. Divide la vista en paneles, arrastra pestañas entre ellos y ten varios proyectos abiertos como espacios de trabajo.</p>
      <ul>
        <li>Busca en el historial de salida, abre un enlace en el navegador de cozzle o en el predeterminado, y pega una imagen para que la lea el agente. Los archivos que pegas o sueltas en una terminal entran como rutas, y un pegado de varias líneas pregunta antes.</li>
        <li>Un menú contextual para copiar, pegar, limpiar, dividir o abrir una terminal en la misma carpeta; teclas de edición de línea de macOS como <code>⌘←</code> y <code>⌥⌫</code>; ajustes de tipografía, tema, cursor, campana, desplazamiento e historial.</li>
        <li>Cerrar una pestaña con un programa en marcha pregunta antes. Si sales con algo ejecutándose, eliges <b>Terminar todo y salir</b> o <b>Seguir en segundo plano</b>.</li>
        <li>Cuatro tipos de pestaña: terminal, navegador, grafo de Git y editor de archivos. Renómbralas, reordénalas, duplícalas y ciérralas; el icono muestra qué se ejecuta en cada una. Cambia el ancho de las dos barras laterales u ocúltalas.</li>
        <li>Los <b>subespacios de trabajo</b> reúnen las pestañas de una tarea bajo un nombre en la barra lateral. Haz clic en el nombre para ver solo sus pestañas, contráelo o filtra las notificaciones. La pestaña que abre un agente entra en el grupo de su terminal.</li>
        <li><b>Copiar ID de pestaña</b> copia una línea para pegar a un agente, con la pestaña y el comando para manejarla.</li>
        <li>Haz clic derecho en una pestaña para ver qué agente trabaja en ella e ir a ese agente.</li>
        <li>Una paleta de comandos con todas las acciones, y los atajos a la vista mientras mantienes pulsada <code>⌘</code>.</li>
      </ul>
      <p><a href="docs/wiki/Terminal.md">Más →</a></p>
    </td>
    <td valign="top"><img src="assets/screenshots/features/terminal.gif" width="480" alt="Pestañas de terminal divididas en paneles, con una pestaña arrastrada a un panel nuevo"></td>
  </tr>
  <tr>
    <td valign="top">
      <h3>Revisa lo que cambiaron los agentes</h3>
      <p><b>Editando la IA</b>, bajo el árbol de archivos, lista los archivos que un agente está editando en ese momento, con el nombre del agente. Antes de cada turno de Claude Code, Gemini CLI, Qwen Code y GitHub Copilot CLI, cozzle guarda un punto de control de los archivos del espacio de trabajo aparte de tu historial de Git, así que puedes ver qué cambió en un turno y devolver los archivos a cualquier turno anterior. En el panel Cambios puedes comentar líneas de un cambio y enviar los comentarios al agente que editó el archivo por última vez.</p>
      <ul>
        <li>Stage, unstage, descartar, commit, enmendar, <b>Commit y subir</b> y <b>Commit y sincronizar</b> por repositorio.</li>
        <li>La tarjeta del pull request muestra los checks, la decisión de revisión y los comentarios abiertos, y con un clic envía al agente el log de un check fallido o los comentarios.</li>
      </ul>
      <p><a href="docs/wiki/Side-Panels.md#checkpoints">Más →</a></p>
    </td>
    <td valign="top"><img src="assets/screenshots/features/review.gif" width="480" alt="Los puntos de control listan los archivos que cambió un turno del agente y los restauran a ese punto"></td>
  </tr>
  <tr>
    <td valign="top">
      <h3>Lo que carga cada agente</h3>
      <p>El panel Agente tiene una pestaña por cada agente encontrado en tu equipo o en el proyecto, para que veas con qué trabaja antes de pedirle algo.</p>
      <ul>
        <li>Sus instrucciones, reglas, skills, subagentes, comandos, servidores MCP y hooks, con el archivo del que sale cada uno.</li>
        <li><b>Sesiones</b> lista las sesiones anteriores, y un clic reanuda una.</li>
      </ul>
      <p><a href="docs/wiki/Side-Panels.md#agent">Más →</a></p>
    </td>
    <td valign="top"><img src="assets/screenshots/features/agent-panel.png" width="480" alt="El panel Agente con una pestaña para cada uno de cinco agentes, mostrando las skills que Claude Code carga en el proyecto"></td>
  </tr>
</table>

### Y además

**Agentes y avisos** ([detalles](docs/wiki/AI-Agents.md))
- Ejecuta `claude` o `codex` en una terminal de cozzle como siempre. cozzle le explica al agente cómo usar el navegador, las terminales y el editor; no hay nada que configurar.
- La pestaña de cada agente muestra su rama y una insignia **Trabajando**, **Esperando respuesta** o **Listo**. Las pestañas cuentan las notificaciones sin leer, y **Pendiente** reúne arriba en Notificaciones todas las solicitudes abiertas.
- Las solicitudes de permiso, las preguntas y las aprobaciones de planes llegan como una tarjeta con **Permitir**, **Permitir en la sesión**, **Denegar** o las opciones, e **Ir a la terminal** te lleva a la pestaña que preguntó. Con un plan, eliges si Claude Code sigue por su cuenta o pregunta en cada edición, y el botón indica en qué modo sigue. La tarjeta muestra la solicitud entera, y en macOS, Linux y Windows la notificación del sistema trae **Denegar** ([detalles](docs/wiki/AI-Agents.md#answer-permissions-and-questions-from-cozzle)).
- Mientras la pregunta del agente no está visible en su terminal, los botones de la tarjeta se desactivan y aparece **Responde en el terminal**. Vuelven a activarse cuando la pregunta aparece.
- Notificaciones del sistema para turnos terminados, solicitudes y fallos; cada tipo y su sonido se pueden desactivar ([detalles](docs/wiki/Settings.md#general)). Si varias pestañas reanudan la misma sesión de Claude Code, solo avisa la más reciente. En macOS se agrupan por espacio de trabajo, por pestaña o todas juntas.
- Los subagentes aparecen bajo la pestaña que los inició, con su estado, y un clic te lleva a un subagente de Claude Code en marcha en la terminal de su agente, donde puedes escribirle; los demás muestran su registro junto al principal ([detalles](docs/wiki/AI-Agents.md#subagents)). También aparecen ahí los comandos y monitores que Claude Code deja en marcha tras un turno. Los compañeros de un equipo de agentes se abren como pestañas junto a su líder y aparecen bajo la pestaña de este, donde un clic cierra los que han terminado.
- Las sesiones de Claude Code que envías a segundo plano aparecen en la barra lateral con su estado. Haz clic para abrirlas en una pestaña y recibe un aviso cuando te necesiten ([detalles](docs/wiki/AI-Agents.md#see-background-sessions)). En macOS y Linux.
- Los agentes controlan cualquier pestaña por su ID: escriben, envían teclas como Ctrl+C, esperan una salida, leen el texto sin guardar de un editor, y guardan, recargan o mueven pestañas. Antes de que uno escriba en una terminal que no abrió, eliges **Permitir**, **Permitir en esta pestaña** o **Denegar** ([detalles](docs/wiki/Cozzle-CLI.md#typing-into-other-tabs)). **Permitir en esta pestaña** sigue valiendo después de reiniciar cozzle.
- Los agentes hacen commits, push y abren pull requests con `cozzle git` y `cozzle pr`; cada cambio espera antes tu permiso ([detalles](docs/wiki/Cozzle-CLI.md)).
- Los agentes aprovechan una pestaña que dejaron inactiva antes de abrir otra. Las que tú abriste, miras o tocaste siguen siendo tuyas ([detalles](docs/wiki/Cozzle-CLI.md#reused-tabs)).
- Los agentes cambian ajustes con `cozzle settings set`. Un cambio que debilita una protección, como el aviso al pegar, espera a que elijas **Permitir** ([detalles](docs/wiki/Cozzle-CLI.md#change-settings)).
- Los agentes pueden usar lo mismo que tú: acciones de Git, archivos, pull requests, puntos de interrupción, servidores de lenguaje e inicios de sesión guardados. Lo que borra, publica o instala algo espera tu permiso ([detalles](docs/wiki/Cozzle-CLI.md#other-commands)).
- La barra de estado muestra, para cada agente en marcha, el modelo, el contexto restante y los límites del plan: 5 horas, semanal, semanal por modelo y uso adicional.
- El equipo no entra en reposo mientras un agente trabaja. Omitir las confirmaciones de permisos es un interruptor opcional, desactivado por defecto.
- Escribe reglas una vez en Ajustes, para todos los espacios de trabajo o solo uno, y cada agente que inicies en cozzle las recibe.

**Pull requests e issues** ([detalles](docs/wiki/GitHub.md))
- El panel Cambios muestra el pull request de la rama a través de tu `gh` con sesión iniciada, con **Crear PR** y **Fusionar** (con confirmación en línea).
- **Issues** lista los issues abiertos; **Iniciar** crea un worktree, abre una pestaña `#123` y pone a tu agente con el issue. Los que superan el límite de agentes esperan en una cola.
- GitLab (gitlab.com y autoalojado) funciona igual con `glab`, y Gitea y Forgejo con `tea`, sin comentarios de revisión ni logs. Bitbucket solo tiene enlaces. Un servidor autoalojado se indica en el ajuste `gitHosts`; cualquier otro remoto es git normal.

**Carpetas remotas y contenedores**
- Arrastra los espacios de trabajo en la barra lateral para reordenarlos; los worktrees se mueven con su repositorio.
- Al cerrar un worktree no se pierden commits sin avisar: si no están en ninguna rama, cozzle pregunta y puede guardarlos en una nueva.
- **Abrir carpeta remota…** abre `usuario@host:/ruta` con el `ssh` de tu sistema. Las terminales y los agentes se ejecutan en ese host y se reconectan tras un reinicio, y los paneles Archivos, Búsqueda y Cambios, el editor y el grafo de Git trabajan en el servidor por la misma conexión ([detalles](docs/wiki/Workspaces-and-Tabs.md#remote-folders-over-ssh)).
- **Inicios de sesión SSH** (Ajustes → Terminal) entran en tus servidores sin escribir, en terminales y para archivos. **Probar** te dice si el servidor permite shell, SFTP o ambos. La pestaña Archivos sube y descarga por SFTP: suelta archivos, mira el progreso y elige qué pasa si el nombre ya existe. Las contraseñas y frases de paso se quedan en el llavero de macOS o en el almacén cifrado, y los agentes necesitan tu aprobación ([detalles](docs/wiki/Security-and-Privacy.md#saved-ssh-logins)).
- **Nuevo agente en contenedor** ejecuta Claude Code o Codex en `docker` o `podman` con solo la carpeta del espacio de trabajo montada: sin carpeta personal, claves SSH ni otros repositorios, sin ninguna capability del sistema, y el inicio de sesión guardado en un volumen ([detalles](docs/wiki/Agent-Containers.md)).
- **Uso del ordenador** (macOS, experimental en Linux con X11 y en Windows, desactivado por defecto) permite que un agente vea y use otra app, como notas o correo. Confirmas cada app, una barra muestra lo que hace el agente y `⌃⌥Esc` lo detiene. En macOS los agentes también pueden marcar cosas en la app y preguntarte ahí mismo ([detalles](docs/wiki/Computer-Use.md)).

**Búsqueda** ([detalles](docs/wiki/Side-Panels.md#search))
- Busca en todo el espacio de trabajo mientras escribes, con coincidencia de mayúsculas, palabra completa, expresiones regulares y filtros para incluir o excluir. Reemplaza una coincidencia, un archivo o todo.

**Ajustes, actualizaciones e informes** ([detalles](docs/wiki/Settings.md))
- Guarda cada ajuste para todos los proyectos o en un archivo del proyecto que tu equipo puede compartir. Los ajustes se pueden buscar, todos los atajos están listados y macOS tiene una barra de menús completa.
- La interfaz está en 8 idiomas y sigue el idioma del sistema. Las animaciones se desactivan cuando el sistema tiene activado reducir movimiento.
- **Permisos** muestra lo que cozzle puede usar en macOS; **Cámara** y **Micrófono** piden acceso a macOS primero, para los sitios web que los necesitan.
- **Actualizar ahora** descarga la versión nueva, comprueba su firma y su suma de verificación, y reinicia donde estabas, con las terminales aún en marcha ([detalles](docs/wiki/Security-and-Privacy.md#update-signatures)).
- cozzle busca una versión nueva al iniciarse y cada 6 horas. En Ajustes → General, **Hora de la búsqueda automática** la pasa a una hora concreta del día, y **Buscar actualizaciones automáticamente** la desactiva.
- Si cozzle se cierra inesperadamente o se cuelga, guarda un informe en tu equipo, no envía nada y te ofrece el archivo en el siguiente inicio para que puedas adjuntarlo a un issue ([detalles](docs/wiki/Feedback-and-Issues.md#crash-and-hang-reports)).

Cada petición de red que hace cozzle está listada en [Seguridad y verificación de versiones](#security).

## Agentes compatibles

cozzle reconoce estos agentes cuando los ejecutas en una terminal de cozzle; la instalación y el inicio de sesión corren por tu cuenta. Todos reciben su nombre en la pestaña, la insignia **Trabajando**, el equipo despierto mientras trabajan y **Esperando respuesta** cuando te piden algo mediante sus hooks, una notificación o la campana de la terminal. La tabla muestra qué más hace cozzle con cada uno, según lo que documenta el agente.

| Agente | Comando | Trabajando / Esperando respuesta según | Solicitudes de permiso | Barra de estado | Tras un reinicio | Conoce los comandos de cozzle |
|---|---|---|---|---|---|---|
| **Claude Code** | `claude` | Su propio estado y sus hooks | Tarjeta: permitir, denegar o elegir una opción | Modelo, contexto, límites del plan | La misma sesión | Sí |
| **Codex** | `codex` | Su propio estado y sus notificaciones | En la terminal | Modelo, contexto, límites | La misma sesión | Sí |
| **Gemini CLI** | `gemini` | Hooks | En la terminal | Modelo, contexto | La misma sesión | Con la extensión desde Ajustes |
| **Qwen Code** | `qwen` | Su propio estado y sus hooks | Tarjeta: permitir o denegar | Contexto | La misma sesión | Una nota breve y el skill al arrancar |
| **GitHub Copilot CLI** | `copilot` | Hooks | Tarjeta: permitir o denegar (modo predeterminado) | — | La misma sesión | Skill de cozzle al iniciar |
| **OpenCode** | `opencode` | Plugin (1.x) | Tarjeta: permitir o denegar | Modelo, contexto | La misma sesión | — |
| **Goose** | `goose` | Su propio estado y la campana | En la terminal | — | La última sesión | Una nota breve al arrancar |
| **Amp** | `amp` | La salida y la campana | En la terminal | — | La última sesión | — |
| **Aider** | `aider` | La salida y la campana | En la terminal | — | La última sesión | — |
| **Cursor CLI** | `cursor-agent` | La salida, y las notificaciones si las activas | En la terminal | — | La última sesión | — |
| **Kiro CLI** | `kiro-cli` | La salida, y las notificaciones si las activas | En la terminal | — | La última sesión | — |
| **Crush** | `crush` | La salida, y las notificaciones si las activas | En la terminal | — | La última sesión | — |

Los subagentes en la barra lateral se muestran para Claude Code, Codex, Gemini CLI, Qwen Code, GitHub Copilot CLI y OpenCode. cozzle pasa sus hooks solo mediante archivos propios al arrancar y nunca toca la configuración de tu agente ni el repositorio. Cómo se conecta cada uno: [Agent support levels](docs/wiki/AI-Agents.md#agent-support-levels).

## CLI de cozzle para agentes

`cozzle` es un comando que controla la app desde dentro de una terminal de cozzle: pestañas, navegador, archivos, worktrees y notificaciones. Los agentes lo reciben, junto con su guía, en cuanto inicias `claude` o `codex` en una terminal de cozzle. Por ejemplo, `cozzle browser open http://localhost:3000` abre una página en la pestaña del navegador que tú ves.

Todos los comandos están en la página [cozzle CLI](docs/wiki/Cozzle-CLI.md) de la wiki.

## Atajos de teclado

| Acción | macOS |
|---|---|
| Paleta de comandos | `⇧⌘P` |
| Nueva pestaña de terminal / navegador / grafo de Git | `⌘T` / `⇧⌘B` / `⇧⌘H` |
| Dividir a la derecha / abajo con una terminal nueva | `⌘D` / `⇧⌘D` |
| Pestaña siguiente / anterior | `⇧⌘]` / `⇧⌘[` |
| Ir a la pestaña 1–10 / al espacio de trabajo 1–10 | `⌘1`…`⌘0` / `⌥1`…`⌥0` |
| Archivos / Cambios / Buscar / Agente | `⇧⌘E` / `⇧⌘G` / `⇧⌘F` / `⇧⌘S` |
| Preguntar al agente (en el editor) | `⇧⌘I` |
| Ajustes | `⌘,` |

Todos los atajos, con las teclas para Linux y Windows, están en [Keyboard shortcuts](docs/wiki/Keyboard-Shortcuts.md).

<a id="security"></a>
<a id="enterprise"></a>
## Seguridad y verificación de versiones

**Local primero.** cozzle se ejecuta por completo en tu equipo. No hay cuenta ni servidor de cozzle, y no sube nada de tu código, archivos, salida de terminal ni prompts. Lo que tus agentes envían a sus propios proveedores queda entre tú y esas herramientas; cozzle no hace de intermediario ni lo registra.

**Sin telemetría.** El código no contiene analítica, seguimiento de uso ni informes de fallos. Todas las peticiones salientes están listadas abajo, así que puedes comprobarlo.

<a id="network-access"></a>
**Acceso a la red, al completo.** Aparte de las páginas que tú (o un agente) abran en una pestaña de navegador, cozzle solo hace estas peticiones:

| Cuándo | Petición | Qué se envía |
|---|---|---|
| Una pestaña de grafo de Git muestra autores de commits | Imagen de avatar de Gravatar (`gravatar.com/avatar/<md5>`). Para direcciones `users.noreply.github.com`, de GitHub (`avatars.githubusercontent.com`, `github.com`). Si el `origin` del repositorio está en github.com, primero `GET https://api.github.com/repos/<owner>/<repo>/commits` para encontrar el avatar de GitHub del autor | Gravatar: solo el hash MD5 del correo del autor. Noreply de GitHub: el id de usuario o login que ya es público en la dirección. API de GitHub: el nombre del repositorio y los hashes de commit, nunca el correo ni un token de sesión. Las imágenes se guardan en caché en `~/.cache/cozzle/avatars-v2`. Un "sin imagen" se recuerda durante un día; los errores de red no se recuerdan. |
| Escribes en la barra de direcciones algo que no es una dirección | Una búsqueda en el motor elegido en Ajustes → Navegador → Motor de búsqueda: Google (predeterminado), Bing, DuckDuckGo, Naver, Daum, Nate, Yahoo! JAPAN, Baidu, Qwant, WEB.DE o UOL | Solo el texto que escribiste. |
| cozzle busca una versión nueva: 10 segundos después de arrancar, luego cada 6 horas, y cuando eliges Buscar actualizaciones… en el menú | `GET https://api.github.com/repos/teamBuzzle/cozzle/releases/latest`. Después, **Actualizar ahora** descarga el zip de la versión y `SHA256SUMS.txt` desde `github.com`, `release-assets.githubusercontent.com` y `objects.githubusercontent.com`. En una compilación desde el código fuente, **Instalar** ejecuta en su lugar `curl -fsSL https://raw.githubusercontent.com/teamBuzzle/cozzle/main/scripts/install.sh \| sh` en una pestaña de terminal visible, que descarga el script de `raw.githubusercontent.com` y luego los archivos de la versión indicados arriba. | Nada. Sin credenciales, solo la cabecera `User-Agent: cozzle/<versión>`. Para detener la comprobación automática, desactiva Ajustes → General → Buscar actualizaciones automáticamente, o pon `"updateCheck": false` en `~/.config/cozzle/settings.json`. Un archivo de ajustes del espacio de trabajo no puede activarla ni desactivarla. Para comprobar a una hora fija, elige una hora en Ajustes → General → Hora de la búsqueda automática (`"updateHour": 3`). |

**El uso de Claude no necesita red.** cozzle no lee tu token de inicio de sesión de Claude Code ni el Llavero, y no llama a ninguna API de uso. El modelo, el contexto y los límites del plan salen de la propia línea de estado de Claude Code en tu equipo, y el uso de Codex, de su registro de sesión. ([cómo funciona](docs/wiki/Security-and-Privacy.md#how-cozzle-gets-claude-usage))

**La CLI es local y acotada.** El comando `cozzle` llega a la app solo desde este equipo, con un token aleatorio que reciben únicamente las terminales que abre cozzle. Otros equipos no pueden alcanzarla, y las peticiones sin el token se rechazan. ([detalles](docs/wiki/Security-and-Privacy.md#the-cozzle-cli-channel))

**Sin control remoto desde el móvil, a propósito.** cozzle no tiene app móvil, servidor de retransmisión ni emparejamiento para manejar tus agentes desde un teléfono u otra red. Algo así necesitaría un relé en la nube o un puerto abierto capaz de escribir en terminales que guardan tu código y tus credenciales, así que cozzle lo deja fuera. Todo se maneja desde el equipo donde se ejecuta.

**Las actualizaciones están firmadas.** El archivo de sumas de cada versión se firma con la clave propia del equipo, y cozzle rechaza una actualización cuya firma o suma no coincida. ([detalles](docs/wiki/Security-and-Privacy.md#update-signatures))

**Lo que cozzle guarda en disco.** Los ajustes, el estado para restaurar, y las cookies y los datos de sitios del navegador para que sigas con la sesión iniciada. cozzle nunca guarda tokens ni claves de Claude o Codex. Ajustes → Navegador → Avanzado → Datos de sitios → **Borrar…** elimina los datos del navegador. ([todos los archivos](docs/wiki/Security-and-Privacy.md#what-stays-on-disk))

**cozzle nunca entrega las contraseñas guardadas a los agentes.** En macOS, las contraseñas se quedan en el Llavero, donde cada elemento pertenece a la app que lo guardó. En Linux y Windows, cualquier programa que se ejecute con el mismo usuario puede leer el almacén de contraseñas del sistema, así que cozzle guarda los inicios de sesión en su propio almacén, cifrado y desbloqueado con una contraseña maestra. Los agentes pueden rellenar un inicio de sesión en el sitio exacto, pero no reciben la contraseña, y solo tú puedes iniciar una solicitud de llave de acceso. Una extensión o un script de usuario que hayas permitido puede leer lo que se rellena en sus páginas, también si fue un agente quien te pidió añadirlo. ([detalles](docs/wiki/Browser.md#saved-logins))

**Tú controlas los permisos de los agentes.** Omitir las confirmaciones de permisos está desactivado por defecto y solo tú puedes activarlo, en Ajustes. Un archivo de ajustes que viene con un proyecto puede desactivarlo, pero nunca activarlo. ([detalles](docs/wiki/AI-Agents.md#skip-permission-prompts)) Mientras un agente funciona así, cozzle no vuelve a preguntar por el trabajo con archivos, Git y pull requests que su propia shell ya podría hacer, y anota cada uno en Notificaciones. También permite al instante la mayoría de las solicitudes que Claude Code sigue haciendo en ese modo. Las solicitudes con una pregunta, un plan o un comando que borra archivos esperan tu respuesta, salvo los borrados inequívocos dentro de la carpeta de trabajo. Estos borrados no pasan por la papelera, así que los archivos sin commit no se pueden recuperar. En Ajustes eliges cuáles pasan. Los ajustes, los inicios de sesión guardados y los datos del navegador siguen preguntando. ([detalles](docs/wiki/AI-Agents.md#skip-cozzles-cards-in-that-mode))

**El contenido que leen los agentes se trata como datos.** Las páginas web, los archivos, la salida de la terminal y la de otros agentes pueden contener texto escrito para dirigir a un agente. La guía de cozzle indica a los agentes que acepten instrucciones solo de ti y que pregunten antes de actuar sobre una petición que vino del contenido. ([detalles](docs/wiki/Security-and-Privacy.md#content-that-agents-read))

**Límites para los agentes que inician agentes.** Una petición inicia como máximo 4 agentes, un repositorio admite como máximo 8 worktrees de este tipo, y recibes una notificación cada vez que un agente inicia otros. La tarea se pasa como datos y nunca se ejecuta como un comando. ([detalles](docs/wiki/Security-and-Privacy.md#agents-started-on-a-task))

**Corregir con agente y Preguntar al agente envían código solo cuando haces clic.** Una respuesta puntual puede leer archivos, pero no ejecutar comandos ni cambiarlos; se detiene a los 3 minutos por defecto, y un cambio propuesto se aplica solo cuando haces clic en **Aplicar**. ([detalles](docs/wiki/Security-and-Privacy.md#fix-with-agent-and-ask-agent))

**Los archivos de un proyecto no pueden ejecutar código.** Un archivo de ajustes que viene con un repositorio solo puede cambiar ajustes de apariencia y comodidad, y los servidores de lenguaje se inician solo en las carpetas en las que confías. ([detalles](docs/wiki/Security-and-Privacy.md#workspace-settings-file))

**Acciones de Git prudentes.** El grafo de Git pregunta antes de un hard reset, de un push forzado y de cada borrado de rama o tag. El push forzado usa solo la forma segura, que se niega a sobrescribir commits remotos que aún no has traído. ([detalles](docs/wiki/Security-and-Privacy.md#git-graph))

**Código abierto, con licencia permisiva.** cozzle es una única base de código en Rust bajo la [licencia MIT](LICENSE) que puedes leer, compilar y auditar tú mismo. Las empresas pueden usarlo de forma interna o comercial, modificarlo y redistribuirlo sin tarifas, registros ni recuento de puestos, y nunca tienen que publicar su propio código. La única condición es conservar el aviso de copyright y de licencia en las copias; se ofrece tal cual, sin garantía. Ninguna dependencia es solo GPL. ([detalles](docs/wiki/Security-and-Privacy.md#license))

## Cómo se comprueba cozzle

- **Con cada push y cada pull request** se compila y se prueba cozzle en macOS, Linux y Windows, y se ejecuta Clippy tratando las advertencias como errores.
- **Las dependencias** vienen solo de crates.io y se comprueban con cargo-deny contra la base de avisos de RustSec y una lista de licencias compatibles con MIT. Dependabot propone actualizaciones cada semana.
- **El análisis estático** corre con CodeQL, y OpenSSF Scorecard puntúa cada semana las prácticas de seguridad del repositorio (insignia de arriba).
- **Las pruebas de propiedades y el fuzzing** lanzan entradas aleatorias contra los analizadores que leen datos externos (salida de Git, respuestas de servidores, URL remotas, fragmentos). Así se detectan los fallos por entradas malformadas antes de publicar una versión. El fuzzing se ejecuta en cada pull request a `main` y una vez por semana.
- **Las versiones** salen del flujo de publicación con sumas de verificación firmadas, una firma Sigstore, procedencia SLSA Build Level 3 y un SBOM CycloneDX.

Detalles: [Reliability and supply chain](docs/wiki/Reliability-and-Supply-Chain.md).

## Para organizaciones

- **Ajustes que fija tu equipo de TI.** Un perfil de configuración de macOS distribuido por tu MDM, una clave del registro de Windows o un archivo en Linux pueden desactivar la omisión de permisos, las extensiones, los scripts de usuario, los inicios de sesión guardados, la búsqueda de actualizaciones, Corregir con agente / Preguntar al agente, las carpetas remotas y el modo diseño; dejar siempre activado **Preguntar antes de que los agentes usen inicios de sesión guardados**, y limitar con qué agentes trabaja cozzle y cuántos se inician a la vez. También pueden impedir que los agentes escriban en otras pestañas, hacer que los agentes se ejecuten solo en contenedores o desactivar los contenedores de agentes, y fijar la hora de la búsqueda automática de actualizaciones. Esas filas muestran **Administrado por tu organización** y los usuarios no pueden cambiarlas.
- **Descargas verificables.** Cada archivo de la versión lleva la procedencia de compilación de GitHub (`gh attestation verify <archivo> -R teamBuzzle/cozzle`) y una suma de verificación firmada, para que un equipo de seguridad pueda aprobar cozzle antes de que tenga firma de código de la plataforma ([detalles](docs/wiki/Security-and-Privacy.md#update-signatures)).
- **Un registro de auditoría local.** Una línea por cada acción de un agente (comandos, páginas abiertas, respuestas a permisos, inicios de sesión rellenados, fusiones de worktree) en un archivo que no sale de este equipo. Nunca se escriben contraseñas ni texto tecleado. Una política puede dejarlo siempre activado y fijar dónde se escribe.
- **Funciona detrás de un proxy de empresa.** Las terminales conservan tu configuración de proxy y certificados, y la búsqueda de actualizaciones de cozzle sigue el proxy del sistema.

Cómo configurarlo, con archivos de ejemplo: [For organizations](docs/wiki/For-Organizations.md). Para un cuestionario de seguridad: [Enterprise and security review](docs/wiki/Enterprise-and-Security-Review.md).

## Compilar desde el código fuente

Necesitas una toolchain estable y reciente de Rust (edition 2024).

```sh
git clone https://github.com/teamBuzzle/cozzle.git
cd cozzle
cargo build --release                        # genera target/release/cozzle y target/release/cozzle-cli
./target/release/cozzle <folder> [<folder> ...]   # abre carpetas como espacios de trabajo; sin argumentos restaura la última sesión
```

En macOS, `scripts/bundle-dev.sh release` compila y abre una `cozzle.app` de desarrollo. Requisitos y detalles: [Getting started](docs/wiki/Getting-Started.md#build-from-source).

## Plataformas compatibles

- **macOS** es la plataforma principal; el equipo desarrolla en ella y la usa a diario.
- **Linux** (x86_64, aarch64) **y Windows** (x86_64) tienen soporte completo: CI los compila y los prueba con cada push a `main`, en los pull requests y cada semana. Las terminales, los agentes, Git, los archivos, el navegador, **Actualizar ahora** (en su sitio, con firma comprobada), mantener despierto, las notificaciones y los inicios de sesión guardados funcionan igual que en macOS.
- **Solo en macOS y Windows:** las extensiones del navegador. **Solo en macOS:** la barra de menús y abrir la ventana emergente de la barra de herramientas de una extensión. En Windows, las terminales que sobreviven a un reinicio requieren Windows 10 versión 1803 o posterior.
- La integración con agentes requiere zsh, bash o sh. La interfaz está en inglés, coreano, japonés, chino simplificado, español, portugués de Brasil, alemán y francés; elige uno en Ajustes → General → Idioma.

Tabla completa: [Platform support](docs/wiki/Platform-Support.md).

## Contribuir y comentarios

cozzle lo desarrolla el equipo de Buzzle, y los pull requests de cualquier persona son bienvenidos. Para un cambio grande, abre primero un issue para acordar el enfoque y luego sigue los [pasos para pull requests](CONTRIBUTING.md#pull-requests). También puedes [abrir un issue](https://github.com/teamBuzzle/cozzle/issues/new/choose) para un error, una petición de función o una pregunta, en cualquier idioma. Las guías de uso están en la [wiki](https://github.com/teamBuzzle/cozzle/wiki).

cozzle se ejecuta junto a tus terminales, tus sesiones del navegador y tus credenciales, así que un miembro del equipo revisa cada línea de un pull request externo, y solo el equipo fusiona. Así cada cambio se revisa antes de publicarse y las promesas de privacidad se pueden comprobar, mientras la licencia MIT te sigue permitiendo auditar, hacer fork y cambiarlo todo. [Más información](CONTRIBUTING.md#why-cozzle-works-this-way).

El equipo de Buzzle desarrolla y opera Buzzle sin interrupción desde febrero de 2022, y cozzle es la herramienta que usa cada día para hacerlo. Se mantiene porque el equipo depende de él: versiones firmadas frecuentes, revisión semanal de dependencias y de cambios upstream, y una licencia que permite a tu organización compilar y firmar su propia copia en cualquier momento. [Detalles](SECURITY.md#who-maintains-cozzle-and-for-how-long).

Informa de las vulnerabilidades de seguridad en privado mediante un [aviso de seguridad](https://github.com/teamBuzzle/cozzle/security/advisories/new), no en un issue público. Consulta [SECURITY.md](SECURITY.md) y [CONTRIBUTING.md](CONTRIBUTING.md).

Documentos del proyecto: [Gobernanza](GOVERNANCE.md), [Código de conducta](CODE_OF_CONDUCT.md), [Hoja de ruta](ROADMAP.md), [Arquitectura](docs/ARCHITECTURE.md), [Caso de aseguramiento](docs/ASSURANCE_CASE.md).

## Licencia

MIT. Consulta [LICENSE](LICENSE). Cada descarga incluye también las licencias del software de código abierto que contiene cozzle (`THIRD-PARTY-NOTICES.txt`).

Claude Code, Codex y otros nombres de productos son marcas de sus propietarios. cozzle no está afiliado a ellos.
