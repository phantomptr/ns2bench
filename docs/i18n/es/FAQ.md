# General

## ¿Qué es NS2Bench?

Un banco de pruebas para una Nintendo Switch 2 en tu escritorio. Muestra la imagen y el sonido de la consola en tu ordenador y te permite, a ti o a un agente de IA, pulsar sus botones. Puedes grabar clips, leer texto en pantalla y ejecutar pruebas repetibles.

## ¿Para quién es?

Para desarrolladores que prueban software en hardware real, personas que automatizan comprobaciones repetitivas, experimentos de accesibilidad y cualquiera que quiera que un agente de IA maneje una consola mientras observa.

## ¿Modifica mi consola?

No. NS2Bench solo hace lo que hacen un televisor y un mando con cable: recibe HDMI y pulsa botones por USB. No se instala nada en la consola. Funciona con cualquier Switch 2 tal como viene de fábrica, con cualquier versión del sistema: no hace falta jailbreak, modificaciones ni homebrew. Una consola con jailbreak también funciona. La única excepción, y solo si tú quieres: en una Switch 2 con kaiHEN puedes instalar el plugin de la consola, un pequeño programa, en lugar de usar un dispositivo de entrada.

## ¿La consola se conecta a internet?

No. NS2Bench nunca da acceso a internet a la consola. La captura y la entrada USB no necesitan ninguna red. La red opcional para la consola solo responde a su prueba de conexión y nunca reenvía tráfico. Consulta [Red sin conexión para la consola](#offline-console-network).

## ¿Es gratis?

Sí. NS2Bench es gratuito y de código abierto con licencia GPL-3.0. Puedes usarlo, modificarlo y compartirlo. Al distribuirlo, modificado o no, conserva el crédito "NS2Bench, created by PhantomPtr" y la licencia; si distribuyes una versión modificada, ofrece su código fuente a quienes la reciban e indica que está modificada (consulta NOTICE). Si te resulta útil, puedes [apoyarlo](README.md#support).

## ¿Está afiliado a Nintendo?

No. NS2Bench es un proyecto independiente. Nintendo Switch es una marca comercial de Nintendo.

# Configuración

## ¿Qué necesito?

Una capturadora para vídeo y sonido (siempre) y un dispositivo de entrada si quieres pulsar botones:

- una placa Linux con puerto USB de dispositivo (Luckfox Pico Pro/Max, Raspberry Pi Zero 2 W, Pi 4/5),
- o una Raspberry Pi Pico con un adaptador USB a UART de 3,3 V,
- o un módulo CH9329 (solo teclado y ratón),
- o, en una Switch 2 con kaiHEN, el plugin de la consola: sin ningún dispositivo de entrada, pero tampoco teclado ni ratón.

La [guía de configuración](docs/setup/README.md) tiene un diagrama y los pasos para cada uno.

## ¿Qué tengo que instalar en mi ordenador?

- **macOS:** nada; solo permite Cámara, Micrófono y Red local. `brew install ffmpeg` si quieres guardar clips.
- **Windows:** ffmpeg (`winget install Gyan.FFmpeg`) y un controlador CH340/CP210x si tu adaptador serie lo necesita.
- **Linux:** ffmpeg (el `.deb` lo instala) y los grupos `video` y `dialout` (`sudo usermod -aG video,dialout $USER`).

Consulta [Antes de empezar](docs/setup/README.md#before-you-start-your-computer).

## ¿Qué dispositivo de entrada elijo?

Si quieres todos los botones, incluidos C, GL y GR, usa una placa Linux: su modo Pro muestra a la consola un Mando Pro de Switch 2 real. Una Pico es la opción de mando más barata (todos los botones excepto C, GL y GR). Un CH9329 solo ofrece teclado y ratón. Puedes empezar solo viendo y añadir un dispositivo de entrada más adelante. En una Switch 2 con kaiHEN puedes prescindir del dispositivo: el plugin de la consola tiene todos los botones del mando, pero no teclado ni ratón, y no puede despertar una consola en reposo.

## ¿Necesito la base?

La consola necesita una forma de sacar HDMI, que normalmente es la base. El dispositivo de entrada se conecta a uno de los puertos USB de la base.

## ¿Puedo usar más de una consola?

Sí. Dale a cada consola su propia capturadora y añádela en **Ajustes → Consolas**. Un clic en su imagen la muestra en grande. Las consolas pueden compartir un dispositivo de entrada: su cable va conectado a una consola cada vez y las pulsaciones solo llegan allí. También funciona una Switch 1. Consulta [Varias consolas](setup.md#several-consoles) en la guía de configuración.

## ¿Puedo usarlo sin dispositivo de entrada?

Sí. Elige **Solo visualización (sin dispositivo de entrada)** en Ajustes → Dispositivos. Puedes ver, escuchar, hacer capturas, guardar clips y leer texto en pantalla. En una Switch 2 con kaiHEN también puedes pulsar los botones sin dispositivo, con el plugin de la consola.

## ¿Dónde configuro la capturadora?

En el panel **Vídeo** a la derecha de la ventana principal. Solo muestra los formatos que ofrece tu capturadora.

## ¿Dónde configuro el dispositivo de entrada?

En **Ajustes → Dispositivos**. Los cambios se aplican sin reiniciar; la conexión anterior suelta primero todos los botones.

## ¿Puede la app instalar Bridge, el firmware de la Pico o el ayudante de red?

Sí, en **Ajustes → Instalar**. **Flashear Pico** pone el firmware de Bridge en una Raspberry Pi Pico (mantén pulsado BOOTSEL mientras la conectas). **Instalar en la placa** instala o actualiza Bridge en una placa Linux por SSH (configura antes el inicio de sesión con clave). **Instalar ayudante** ejecuta el ayudante de red sin conexión como servicio en macOS o Linux. Las descargas vienen de la versión que corresponde a la app y se comprueban antes de usarse. **Instalar en la consola** pone el plugin de la consola en una Switch 2 con kaiHEN.

## ¿Cómo sé que funciona?

La etiqueta **vídeo** de la barra superior se pone verde con la tasa de fotogramas, y la etiqueta **Bridge** se pone verde cuando la consola ha aceptado el dispositivo de entrada. **Diagnóstico** en la barra superior copia un resumen completo del estado.

# Captura y sonido

## ¿Qué capturadoras funcionan?

Cualquier capturadora HDMI USB (UVC). El objetivo es 1080p60. Probada: UGREEN 15389 (MS2130), a 1080p60 y 1440p30.

En Windows también funcionan las capturadoras internas (PCIe), como la Elgato 4K Pro, si aparecen en OBS como **Video Capture Device**. Elige la capturadora en **Vídeo → Dispositivo** y su sonido en **Vídeo → Sonido** (o deja Sonido en automático). NS2Bench pide a la capturadora un tamaño y una frecuencia de fotogramas que ofrezca. Si aun así la rechaza, NS2Bench recurre a la configuración predeterminada de la capturadora, como hace OBS. Si los colores se ven apagados, desactiva el HDR en la consola o la salida HDR en el software de la capturadora.

## ¿Puedo usar OBS a la vez?

En macOS, sí: NS2Bench comparte la capturadora con OBS y nunca se la quita. En Windows y Linux, ffmpeg suele necesitar la capturadora en exclusiva, así que cierra otras apps que la estén usando.

## No hay imagen.

Comprueba que la consola está en la base y encendida, que el cable HDMI va a la **entrada** de la capturadora y que está seleccionada la capturadora correcta en el panel Vídeo. En macOS, permite **Cámara** para NS2Bench en Ajustes del Sistema → Privacidad y seguridad. Ejecuta **Diagnóstico** para ver detalles.

## No hay sonido.

Haz clic en **Sonido desactivado** en la barra superior para activar el sonido. En macOS, permite **Micrófono** para NS2Bench. Si tienes dos capturadoras idénticas, NS2Bench empareja el sonido con la imagen según la posición USB.

## ¿Cuánta CPU usa la captura?

En macOS, alrededor del 12 % de un núcleo a 1080p60 (JPEG y H.264 por hardware). En Linux, las capturadoras MJPEG se transmiten sin recodificar.

# Dispositivos de entrada

## La etiqueta Bridge sigue en rojo.

- **Placa Linux:** comprueba que la placa tiene alimentación y es accesible en la dirección de Ajustes → Dispositivos, y que el archivo de token coincide con el token de la placa.
- **Pico:** comprueba el puerto serie y que la velocidad sea 921600 baudios; TX y RX deben cruzarse (TX del adaptador → GP1 de la Pico, RX del adaptador → GP0 de la Pico) y GND debe estar conectado.
- **CH9329:** usa la misma velocidad que el módulo (normalmente 9600).

Después comprueba que el dispositivo de entrada está conectado al puerto USB de la consola y que la consola está despierta.

## Las pulsaciones no se registran.

La Switch 2 necesita que una pulsación dure al menos unos 50 ms. NS2Bench mantiene cada pulsación al menos 75 ms. Si Bridge está en verde pero no pasa nada, puede que la consola esté en reposo o con la pantalla atenuada: la primera pulsación solo la despierta.

## ¿Cómo consigo C, GL y GR?

GL y GR son los dos botones traseros del Mando Pro de Nintendo Switch 2; los Joy-Con 2 no los tienen. Para usarlos (y C), usa una placa Linux y elige **La consola ve → Mando Pro** en el panel Controlando. La consola verá entonces un Mando Pro de Switch 2. Si no, C funciona como atajo de GameChat. El plugin de la consola también tiene los tres. Lo que hacen GL y GR se ajusta en la consola.

## ¿Puedo usar mi propio mando?

Sí. Conéctalo al ordenador; NS2Bench lo asigna por posición de botón (el botón frontal inferior es B).

## ¿Puedo cambiar las teclas o usar turbo y macros?

Sí, en **Ajustes → Botones**. Haz clic en una tecla o botón del mando y pulsa el nuevo. Un botón también puede pulsarse una y otra vez mientras lo mantienes (turbo) o quedarse pulsado hasta que lo pulses de nuevo. **Grabar una macro** guarda una serie de pulsaciones que se reproduce con una sola tecla.

## ¿Puedo escribir con un teclado?

Elige **Tu teclado envía → Teclado y ratón** en el panel Controlando. La consola ve un teclado USB real. Necesitas una placa Linux, una Pico en modo estándar o un CH9329.

## ¿Puedo jugar en el móvil o la tableta?

Sí. Activa **Vista en el móvil** en **Ajustes → Móvil** y escanea el código con la cámara del móvil. Debe estar en la misma red doméstica y no hay que instalar nada. También puedes permitir solo mirar. Quien tenga el enlace puede usarlo y la conexión no está cifrada, así que actívalo solo en una red de confianza. Se desactiva al cerrar NS2Bench.

## ¿Qué pasa cuando la consola entra en reposo?

Una placa alimentada por el USB de la consola se queda sin corriente y se reinicia cuando la consola despierta. NS2Bench se vuelve a conectar solo. Las pulsaciones hechas mientras Bridge está desconectado se descartan y nunca se repiten después.

## ¿Puede NS2Bench despertar la consola del reposo?

Sí, con un poco de ayuda. Una pantalla atenuada se activa con cualquier pulsación, y eso NS2Bench lo hace solo. El modo de reposo, un bloqueo o la consola apagada necesitan una de estas opciones, configuradas en **Ajustes → Dispositivos → Encendido y activación**:

- **HDMI-CEC (nada mecánico):** un adaptador USB-CEC (por ejemplo, de Pulse-Eight) en el cable HDMI entre la base y la capturadora envía el "encender" que enviaría un televisor. Activa en la consola **Configuración de la consola → Salida de TV → Sincronizar con el estado de encendido del televisor** e instala libcec en el ordenador (`brew install libcec` en un Mac). También puede poner la consola en reposo.
- **Un comando de botón de encendido:** para un pulsador de botones como SwitchBot, un webhook de Home Assistant o un relé. Es la única forma de recuperarla tras un bloqueo o si está apagada.

Después, **Activar la consola** (en la pantalla sin imagen, la búsqueda, la API `POST /api/power`, la herramienta MCP `power` y `ns2bench power wake`) prueba CEC, luego el botón de encendido si lo permites, y luego una pulsación. La Switch 2 no tiene Wake-on-LAN, y una placa alimentada por el puerto USB de la consola se apaga unos 7 segundos después del modo de reposo; vuelve a arrancar cuando la consola despierta, y NS2Bench se reconecta solo en unos 30 segundos.

## ¿Cómo cambio entre mi placa y el plugin de la consola?

En la ventana principal: **Los botones van por** en el panel del mando, **Placa** o **Plugin de la consola**. Aparece con una Switch 2 que tiene puesta su dirección de red. También puedes elegirlo en **Ajustes → Consolas → Mando**. NS2Bench recuerda la elección de cada consola.

## El plugin de la consola no responde.

Lo más habitual es que la consola se haya reiniciado: abre otra vez **NS2Bench console plugin** en hbmenu. Si quieres que se inicie con la consola, pulsa ahí **A**; aún no se ha probado con un reinicio real. Comprueba también que la consola esté despierta, en la misma red que el ordenador y con la dirección IP que pusiste. Si se conecta pero un programa no hace caso a los botones, puede que admita un solo mando: apaga los demás.

# Red sin conexión para la consola

## ¿Necesito una red?

No. La captura y la entrada USB funcionan sin red. La red de la consola es solo para herramientas que hablan con la consola por LAN.

## ¿Cómo doy a la consola una LAN sin internet?

Conecta el Ethernet de la consola (puerto de la base o adaptador USB) a un adaptador Ethernet dedicado de tu Mac u ordenador Linux y ejecuta `ns2bench-netd`. Reparte direcciones y solo responde a la prueba de conexión. O usa un router, una VLAN o una red Wi-Fi con internet bloqueado. Consulta la [guía de configuración](docs/setup/README.md#optional-offline-console-network).

## ¿Puedo desactivar el bloqueo de internet?

No. No es un ajuste. NS2Bench nunca reenvía, hace NAT ni sirve de proxy para el tráfico de la consola, y nunca consulta un servidor DNS externo.

## Uso Windows.

El servicio de red funciona en macOS y Linux. En Windows, ejecútalo en una placa Linux o un PC que gestione el puerto Ethernet de la consola y contrólalo desde la pestaña Red ([asistente remoto](docs/REFERENCE.md#remote-helper-windows-hosts)), o usa un router con internet bloqueado.

# Agentes y API

## ¿Qué agentes funcionan?

Cualquier cliente MCP: Claude Code, Codex, opencode y otros. Ajustes → API y MCP muestra una configuración lista para copiar.

## ¿Puedo detener a un agente?

Sí. **Bloquear agentes (solo manual)** en el panel Controlando detiene la entrada de agentes al instante. Solo tú, desde la ventana de NS2Bench, puedes volver a desactivarlo.

## ¿Es segura la API en mi red?

El motor solo escucha en `127.0.0.1` por defecto. Escuchar en otra dirección requiere un token. Las páginas web de otros sitios no pueden enviarle comandos.

## ¿Dónde está documentada la API?

En [docs/REFERENCE.md](docs/REFERENCE.md#agents-mcp-and-http-api).

# App y actualizaciones

## ¿Cómo funcionan las actualizaciones?

NS2Bench consulta las versiones de GitHub al iniciarse, cada 6 horas y cuando abres Ajustes → Actualizaciones. Descarga la nueva versión en segundo plano y la instala cuando cierras NS2Bench (o al momento con **Reiniciar ahora**). Cada descarga se comprueba con el SHA-256 de la versión, y en macOS con la firma de NS2Bench, antes de instalarse. Cada parte se puede desactivar en Ajustes → Actualizaciones. Si GitHub no responde, NS2Bench obtiene la actualización de SourceForge (desde la 0.0.50); puedes cambiarlo en **Actualizar desde**. El .deb de Linux pide tu contraseña, así que solo se instala cuando haces clic en **Instalar y reiniciar** (desde la 0.0.49).

## macOS dice que la app está dañada o no se puede comprobar.

Mensajes como «Apple no ha podido verificar que “NS2Bench-….dmg” no contenga software malicioso», «NS2Bench está dañado» o «no se puede abrir porque Apple no puede comprobarlo». NS2Bench está firmado, pero no notarizado por Apple (eso requiere un Apple Developer ID de pago), así que macOS lo bloquea cuando se descarga con un navegador. Permítelo una vez:

- Antes de abrir el .dmg, en Terminal: `xattr -dr com.apple.quarantine ~/Downloads/NS2Bench-*.dmg`; luego ábrelo y arrastra NS2Bench a Aplicaciones.
- Si ya está en Aplicaciones: `xattr -dr com.apple.quarantine /Applications/NS2Bench.app`
- Sin Terminal: haz clic en **OK**, abre **Ajustes del Sistema → Privacidad y seguridad**, desplázate hacia abajo, haz clic en **Abrir igualmente** junto a NS2Bench y vuelve a abrirlo (para el .dmg y, si te lo pide, otra vez para la app).

Las actualizaciones desde la propia app (**Ajustes → Actualizaciones**) no provocan esto, así que solo lo haces en la primera instalación.

## Windows dice que ha protegido mi PC.

Elige **Más información → Ejecutar de todas formas**. El instalador aún no está firmado con un certificado de pago.

## Mi móvil no puede abrir la vista en el móvil.

Comprueba que esté en la misma red que el ordenador (no con datos móviles ni en una Wi-Fi de invitados) y que **Ajustes → Móvil** la siga mostrando activada: cada vez que la activas hay un enlace nuevo. Si la página no carga en absoluto, probablemente la bloquea el cortafuegos del ordenador: permite las conexiones entrantes para NS2Bench.

## macOS vuelve a pedir Cámara o Micrófono tras una actualización.

Desde la 0.0.3, todas las versiones de NS2Bench llevan la misma firma, así que macOS pregunta una vez y lo recuerda, también tras reinicios y actualizaciones. Al actualizar desde la 0.0.2 o anterior, pregunta una última vez.

## ¿Cómo cambio el tema o el idioma?

Ajustes → Apariencia. El botón de la luna en la barra superior cambia entre claro y oscuro.

## ¿Dónde están mis clips, capturas y registros?

En `~/.ns2bench/`: clips, informes de pruebas y un archivo de registro por día en `~/.ns2bench/logs` (se guardan 7 días). Las capturas van a tu carpeta Descargas. No se sube nada a ningún sitio.

## ¿Puede NS2Bench avisarme?

Sí. **Ajustes → Notificaciones** activa notificaciones de escritorio para cuando se pierde Bridge o la imagen, terminan pruebas y clips, un agente empieza a controlar o hay una actualización lista. Por defecto solo aparecen mientras NS2Bench está en segundo plano.

## ¿Cómo hago una prueba?

Haz clic en **Pruebas y clips** en la barra superior, pulsa **Grabar una prueba** y juega. NS2Bench anota cada botón y su momento. Después elige **Añadir una comprobación al final**, para que la prueba mire la pantalla, y **Guardar prueba**. Si una ejecución falla, ves el paso, una captura y el vídeo de los momentos previos. En **Ejecutar mis pruebas automáticamente** eliges la hora y los días.

## ¿Cómo instalo la herramienta de línea de comandos?

**Ajustes → Instalar → Instalar la herramienta de línea de comandos** pone `ns2bench` en tu PATH (macOS puede pedir tu contraseña una vez; el `.deb` de Linux ya la instala). Después ejecuta `ns2bench --help`. Puede hacer todo lo que hacen la API y MCP.

# Solución de problemas

## ¿Cómo informo de un error?

Haz clic en **Ayuda** en la barra superior y luego en **Guardar informe** (un zip con registros, estado y una captura; sin tokens), y adjúntalo a un [issue de GitHub](https://github.com/phantomptr/ns2bench/issues/new/choose).

Si NS2Bench se cierra nada más abrirse, crea el informe sin la ventana: ejecuta `ns2bench report` (o `ns2bench-app report`; en Windows, `"%LOCALAPPDATA%\NS2Bench\ns2bench-app.exe" report`). Se guarda en Descargas e incluye informes de fallos (`crash-….txt` en `~/.ns2bench/logs`) y trazas de inicio. Si un dispositivo provoca el cierre, inícialo con `--safe` para que se abra la ventana: sin captura, entrada ni sonido.

## He encontrado un problema de seguridad. ¿Dónde lo comunico?

Comunícalo en privado, no en un issue público: abre **[Informar de un problema de seguridad](https://github.com/phantomptr/ns2bench/security/advisories/new)** en GitHub. Solo tú y PhantomPtr podéis verlo. ¿No tienes cuenta de GitHub? Di en el [Discord de UndefinedLab](https://discord.gg/fzK3xddtrM) que has encontrado un problema de seguridad, sin dar detalles, y recibirás una vía privada para enviarlos.

## ¿Qué significan los colores del registro?

Las líneas azules son actividad normal, las ámbar son avisos que pueden resolverse solos y las rojas necesitan tu atención. Para los problemas que NS2Bench reconoce, un recuadro azul bajo la línea explica qué pasó y qué hacer. **Problemas** en el panel Registros muestra solo avisos y errores; **Todo** añade detalles como cada llamada a la API.

## ¿Qué hace doctor?

**Ayuda → Ejecutar la comprobación** en la app (o `ns2bench doctor`) comprueba el vídeo, la imagen de la consola, el OCR, Bridge, el estado USB, la calibración y el aislamiento de red, y te dice qué parte falla y qué hacer. `--probe` además pulsa RIGHT y LEFT en el menú HOME para probar la entrada de extremo a extremo.

## ¿Dónde puedo pedir ayuda?

En [UndefinedLab Discord](https://discord.gg/fzK3xddtrM).
