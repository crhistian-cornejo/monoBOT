# Tareas, calendario y Captains con ideas de Yoji

Plan del 2026-12-01. Se tomaron ideas de Yoji (`github.com/firecrawl/yoji`):
tareas con sesiones planificadas en el calendario, el «Now & Next» de la
barra de menús, las tarjetas de los Captains y la lista «In flight» de lo que
está en marcha. Como pide `CLAUDE.md`, Yoji sirvió para decidir qué hacer, no
cómo debe verse: no se copió código ni recursos, y todo usa los componentes y
la paleta de monoBOT (`theme.rs`, `settings/palettes.rs`). Los Captains son
los agentes personales; ver `capy-ui.md`.

## Lo que ya está hecho

| Pieza | Dónde |
| --- | --- |
| Tarjetas de **decisión** y de **ship** en el chat de un Captain. La decisión trae título, contexto, de 2 a 4 opciones con detalle y la recomendada marcada; lo que el usuario elige vuelve como esa etiqueta. La de ship muestra un PR con su resumen y sus checks, y la aprobación vuelve como «Approved: ship owner/name#number». El CLI (`app chat.card`) acepta sus campos, y un `id` que da el Captain se conserva para que pueda referirse a la tarjeta | `monocode-core/src/mono/cards.rs` (`decision`, `ship`, `card_id`), `mono/api.rs` (lista de campos de `chat.card`), `mono/bridge.rs` (ayuda), `monos/cards.rs`, `monos/host.rs` (`chat.card`) |
| Tarjeta «inset» (un escalón de luminosidad en OKLCH sobre el fondo, con la línea fina del 4 %), insignias de estado y shimmer en el Captain que trabaja. Con movimiento reducido el shimmer no se dibuja | `theme.rs` (`oklch_step`, `inset_card`, `inset_card_fill`), `monos/cards.rs`, `monos/mod.rs`, `activity.rs` (`shimmer`) |
| **In flight**: una lista con lo que siguen los Captains ahora mismo. Incluye las sesiones que lanzaron y siguen trabajando o esperan al usuario, sus PR y tarjetas de ship abiertos, las peticiones a otros agentes que aún esperan respuesta y los hábitos en marcha. Es una pestaña del panel derecho (`RightTab::InFlight`) y también una sección o un botón con popover, según dónde se ancle | `monocode-core/src/mono/in_flight.rs` (`build`, puro), `desktop_preferences/in_flight_dock.rs`, `monos/in_flight.rs`, `right_panel.rs` |
| **Tasks**: una página propia (`AppView::Tasks`) con un campo de alta rápida, la vista List agrupada por estado y la vista Board con una columna por estado. El alta rápida entiende fecha, hora, duración, prioridad, `#etiqueta`, `+proyecto`, `@Captain` y enlaces, en inglés y en español básico («Fix login tomorrow 3pm 45m #auth !high @Ivy»). Una tarea dada a un Captain va a su chat. Las tareas se guardan en `tasks.json`, que se escribe de forma atómica fuera del hilo de la interfaz | `monocode-core/src/tasks.rs`, `tasks/quick_add.rs`, `monocode-gpui/src/tasks.rs`, `tasks/view.rs`, `shell/app_views.rs` (`open_tasks`) |
| Calendario con rejilla de **día** y de **semana**: una columna por día y una fila por hora. Los eventos que se solapan se reparten el ancho (`layout_together`), los de día entero van arriba y hay una línea para la hora actual. Encima van dos capas: los **hábitos** de los Captains (se activan desde la barra) y los **bloques planificados** de las tareas que tienen hora y duración. Todo se lee en segundo plano | `monocode-core/src/inbox/workspace/calendar/grid.rs` (`layout_together`, `planned_blocks`), `inbox/workspace/calendar.rs`, `mono/habits.rs` (ocurrencias en un rango), `inbox/workspace/time_grid.rs`, `inbox/workspace.rs` (`load_agenda`) |
| **Now & Next** en la barra de menús (macOS) o en la bandeja (Windows): el evento actual y el siguiente del calendario. Se elige en Ajustes › Monos o en el menú del icono | `monocode-core/src/menu_bar.rs` (`calendar`), `menu_bar/calendar.rs`, `menu_bar/mod.rs`, `settings/pages/monos.rs` |
| **Ocultar el notch**: se oculta desde su menú, sus ajustes o Ajustes › General («Show notch»). Ocultarlo cierra su ventana y deja de vigilar lo que vigila; mostrarlo la abre otra vez sin reiniciar. «Open Notch», en el menú del icono, lo vuelve a mostrar, y la barra de menús busca la ventana nueva | `notch/mod.rs` (`Shown`, `shown`, `set_shown`), `notch/menus.rs`, `notch/settings.rs`, `shell/notch.rs` (`apply_notch_switch`), `menu_bar/mod.rs`, `monos/mod.rs` (`run_status`), `settings/pages/general.rs`, `monocode-core/src/notch/system.rs` |
| **Enlaces nativos** de los Captains. Al pulsar un enlace se clasifica: una página se abre en el visor de la app, un vídeo en su reproductor, una imagen en el lightbox, un PDF en el lector de papers y una ruta en el editor. «Open in Browser» la sigue mandando al sistema. Funciona en el Markdown, en la tarjeta de vista previa bajo los mensajes del usuario y en los enlaces de los Workstreams | `monocode-core/src/user_links.rs` (`classify_link`), `markdown.rs` (`open_link`), `monos/html.rs` (visor), `transcript/user_links.rs`, `transcript/links.rs`, `monos/workstreams.rs` |
| **Teclado y accesibilidad del panel derecho**: Ctrl+Tab y ⌘⇧] / ⌘⇧[ (Ctrl en Windows y Linux) cambian de pestaña con el foco en el panel. En la tira de pestañas funcionan las flechas, Inicio y Fin, y Enter, Espacio o ↓ llevan el foco al contenido. Las pestañas tienen el rol Tab con su estado de selección | `right_panel.rs` (`bind`, llamado en `main.rs`), `project_tabs.rs` (`tab_button`) |

## Lo que falta

- **Tasks**: en la interfaz no se editan los campos de una tarea (notas, fecha, duración, prioridad) ni sus subtareas. El modelo ya los guarda, pero hoy solo se crean con el alta rápida y se cambian de estado.
- Las tareas dadas a un **bot** personal no se cierran solas cuando responde: la respuesta no se enlaza con la tarea como pasa con los monos de código.
- La **rejilla del calendario** es de solo lectura: no se crea ni se mueve un evento o un bloque arrastrando. Los hábitos se dibujan sin duración, como una marca en su hora, porque un hábito no dice cuánto dura.
- **In flight** no aparece en la barra lateral del layout Classic. Además, solo ve las peticiones a otros agentes que ya están en memoria: las que se cargan perezosamente la primera vez que se usan los agentes. Tampoco parsea más tarjetas que las de los chats abiertos.
- El **visor de enlaces** de la app solo existe en macOS; en Windows y Linux los enlaces se abren en el navegador del sistema. No guarda sesiones iniciadas entre aperturas, y los vídeos no se han probado con red real (YouTube, Vimeo, archivos remotos).
- El visor se abre en su propia ventana, no dentro del panel lateral del Captain.
- Las pestañas del panel derecho no tienen atajo propio, así que su tooltip no muestra ninguno. Solo hay siguiente y anterior.
