# NS2Bench reference

Hardware details, the HTTP API, tests, calibration, logs and the offline network.
Start with the [README](../README.md) and the [setup guide](setup/README.md).

## Hardware

### Capture (eyes)

Any USB (UVC) HDMI capture card. Tested: UGREEN 15389 (MS2130) — 1080p60, 1440p30.

| OS | Backend | Notes |
|---|---|---|
| macOS | native helper (`avf`) | never steals the card from OBS; applies your format when it is free; hardware JPEG (1080p60 ≈ 12% of one core) |
| Linux | ffmpeg `v4l2` | MJPEG passthrough, no re-encode; set `h264_encoder` (e.g. `h264_vaapi`, `h264_nvenc`, `libx264`) for the H.264 live view |
| Windows | ffmpeg `dshow` | `device` is the DirectShow name; `h264_encoder` e.g. `h264_mf`, `h264_nvenc`, `h264_qsv` |
| anything else | `ffmpeg_input` | your own ffmpeg input arguments |

Pick device, resolution, fps and quality in the UI's **Video** card (lists only what the card offers), or in `bench.json`.

### Input (hands)

| Hardware | Controller | Keyboard | Mouse | Status |
|---|---|---|---|---|
| **Luckfox Pico Pro/Max** (Linux, USB OTG) | yes (HORI or **Switch 2 Pro**) | yes | yes | **tested on Switch 2** (both modes) |
| Raspberry Pi Zero 2 W / Pi 4 / Pi 5 (USB OTG) | yes | yes | yes | same daemon, gadget and FunctionFS code; untested |
| Other Linux boards with USB device mode (configfs) | yes | yes | yes | same code; untested |
| Raspberry Pi Pico (RP2040) | yes | yes | yes | `firmware/pico` (Rust); host link over UART; standard mode only; built, not yet run on hardware |
| Console plugin (`console/`, a Switch 2 with kaiHEN) | yes (Switch 2 Pro) | no | no | over the network, no board; **tested on Switch 2** in homebrew, the HOME menu and a game's title screen; sleep is not; chosen per console: Settings → Consoles → Controller |
| CH9329 serial-to-HID module | no | yes | yes | keyboard + mouse only; `"backend": "ch9329"` |

Any Linux OTG board runs **NS2Bench Bridge** (`ns2bench-board`), one static binary (~650 KB, no Python or libc needed; Rust, `native/crates/board`), with `board/gadget.sh` building the USB device in one of two **controller modes** (switch from the Controller panel's *The console sees*, `POST /api/control {"usb_mode": "pro"}`, ~8 s):

| Mode | The console sees | Buttons | Keyboard + mouse |
|---|---|---|---|
| **standard** (boot default) | HORI-style controller (`0f0d:0092`) + USB keyboard + USB mouse | all except C, GL, GR (C works as a GameChat shortcut) | yes |
| **pro** | a **Switch 2 Pro Controller** (`057e:2069`, wired protocol via FunctionFS, `ns2bench-board pro2`) | **all, incl. C, GL, GR** | no |

Pro mode follows GP2040-CE's Switch 2 Pro driver (MIT): the two-interface layout at full speed, report `0x09`, the bulk command protocol including pairing (AES-128), firmware updates ignored, a stable identity. Verified on hardware: handshake + pairing, player 1 LED, all 18 test-screen buttons incl. GL/GR, C opens GameChat. (A Pro Controller with extra keyboard/mouse interfaces enumerates, but the console never reads the extras, so keyboard/mouse live in standard mode.) The Switch 2 polls the USB mouse in standard mode; whether a cursor appears depends on the software (the HOME menu shows none).

Easiest: in the app, **Settings → Install → Bridge board**: enter the board's SSH host (key sign-in), click *Install on board*. It downloads the board binary for this app version (checked against the release's `SHA256SUMS`), uploads the matching scripts, keeps the current files as `*.bak`, and restarts the daemon. From a source checkout:

```sh
make board-install BOARD=<ssh-host>          # cross-build, upload, syntax-check, keep *.bak, restart
make board-install BOARD=<ssh-host> BOARD_TARGET=aarch64-unknown-linux-musl   # 64-bit Raspberry Pi
ssh <ssh-host> /opt/ns2bench/ns2bench-hidd.sh start --bind <board-ip>
```

The scripts require `/opt/ns2bench/ns2bench-board` and refuse a USB mode change if the binary is missing. Golden fixtures preserve compatibility with the original protocol. Measured on the Luckfox: 0.7 MB resident, host round trip 1.6 ms.

### Raspberry Pi Pico

The Pico's USB port goes to the console and shows exactly what the Linux boards show in standard mode (HORI-style controller + keyboard + mouse, same descriptors). The computer talks to it over UART0 through any USB-serial adapter (CP2102, CH340, FTDI): adapter TX → GP1, adapter RX → GP0, GND → GND. Same protocol and watchdog as the Linux daemon.

Easiest: in the app, **Settings → Install → Flash Pico**, then hold BOOTSEL while you plug the Pico into the computer; the app finds the `RPI-RP2` drive and copies the release firmware. From source:

```sh
make pico                                    # -> firmware/pico/ns2bench-pico.uf2
# hold BOOTSEL while plugging the Pico into the computer, copy the .uf2 onto the RPI-RP2 drive,
# then plug the Pico into the console
```

```json
"input": {"backend": "serial", "serial_port": "/dev/cu.usbserial-XXXX", "baud": 921600}
```

Optional build settings: `NS2BENCH_TOKEN=... make pico` makes the Pico require that token in the hello (set the same `token_file` on the host); `NS2BENCH_BAUD=115200` for slow adapters.

### CH9329

A CH9329 module (serial in, USB keyboard + mouse out) gives the console a keyboard and mouse but no controller. Wire it like the Pico (adapter TX → CH9329 RX) and set:

```json
"input": {"backend": "ch9329", "serial_port": "/dev/cu.usbserial-XXXX", "baud": 9600}
```

**Board housekeeping:** `make board-install` also installs `swap.sh` (turns on an SD-card swap partition at boot through `/etc/init.d/S98ns2bench-swap`, an out-of-memory safety net for low-RAM boards) and `restore-default-gadget.sh` (recovery: gives the board its vendor USB gadget back, e.g. RNDIS + ADB on the Luckfox).

The NS2Bench Bridge network connection uses an IP and port: use any network adapter or USB networking you like.

**NS2Bench Bridge** is the input software running on your device: the `ns2bench-board`
Rust daemon on Linux boards, or NS2Bench Bridge firmware on a Raspberry Pi Pico.
It receives controls from NS2Bench and presents USB input devices to the console.
Existing executable names, paths and configuration values such as `ns2bench-board`
and `hidd` remain unchanged for compatibility.
The UI warns when you attempt input while the Bridge or console USB is unavailable;
those attempts are discarded rather than queued for reconnection.

### Recovering after console sleep

If console USB power disappears, a Linux input board must boot again when power returns.
Its boot setup must restore the saved USB gadget, management address and HID daemon.
`board/install.sh` installs the daemon, `gadget.sh` and an SD-swap boot hook, but not a boot
script that starts the gadget and daemon: add one for your board's init system that runs
`/opt/ns2bench/gadget.sh` and then `/opt/ns2bench/ns2bench-hidd.sh start`. Keep NS2Bench running: it reconnects
automatically, detects three seconds without heartbeat replies, bounds blocked writes to
two seconds, and retries failed connections with a one-to-two-second backoff. Connection
attempts can take up to five seconds. Input is available once the board is reachable and
the console has configured USB; a network connection alone does not prove USB readiness.
Boot and console enumeration time are additional to these host retry intervals.

Continuous independent board power avoids the boot delay, but use a board-approved power
arrangement that prevents USB backfeeding. A physical sleep/wake cycle is required to
validate recovery for each board, dock and power arrangement.

## Driving by hand

- **Gamepad:** plug any controller into the computer; the browser Gamepad API maps it by position (bottom face = B).
- **Your keyboard sends → Controller buttons:** click the screen. WASD left stick, TFGH right stick, arrows D-pad, I J K L = X Y B A, Q/E = L/R, 1/3 = ZL/ZR, Enter/Backspace = +/−, ` = HOME, P = Capture, V/N = stick clicks; in Pro mode C = C, Z/X = GL/GR. Shift+click locks the mouse to aim the right stick. "Show key labels on Joy-Con" prints each key inside its button.
- **Your keyboard sends → Keyboard & mouse:** sends a real USB keyboard (and mouse) to the console. The Switch 2 takes a USB keyboard (System Settings → Controllers & Accessories → USB Keyboard).
- **On-screen Joy-Con 2:** click any button; drag a stick; tap a stick to click it. Your presses light up in the side's colour, agent presses in purple, and a trail under the screen lists the last inputs and who made them.

### Your own keys, turbo and macros

**Settings → Buttons** has every button and stick direction with its key and its gamepad button. Click one, press the new one; Esc cancels, × leaves it without. A key does one thing: what had it before says so and is free again.

- **Turbo** presses 4, 6 or 7.5 times a second while you hold the button (the console misses anything much faster). **Stays down** holds until the next press; **Let go of everything** and leaving the picture let go too.
- **Macros:** *Record a macro*, play, *Finish*. Change the pauses, choose once, several times or until stopped, and give it a key. The same key stops it. A macro is a file in `~/.ns2bench/macros/`, with the steps of a test but no checks: `press/hold/release/stick/key/type/mouse/click/wait_ms`, `wait_screen`, `select`, `navigate`. One macro or test plays at a time.
- Keys work after a click on the picture with *Controller buttons* picked; a gamepad works whenever the page is in front.

### Phone view

**Settings → Phone** opens a second address on your home network (port 7640: the engine's own + 10) and shows its link as a code. The phone gets the picture (960 pixels wide, to go easy on the Wi-Fi), the drawn controller, a connected gamepad, sound, your macros and *Wake*. Everything else (settings, tests, logs, the API) answers `403` there.

- Off until you turn it on, and off again when NS2Bench closes. Each time there is a new link; nobody gets in without it. *It may press buttons* off means watching only.
- It is plain HTTP: anyone who can listen on your network could read along. Don't use it on a public Wi-Fi.
- It listens on this computer's home network address only, not on the console's own link. If the phone can't connect, allow NS2Bench in the computer's firewall. Config: `"server": {"phone_port": 7640, "phone_host": "192.168.1.5"}`.

## Agents: MCP and HTTP API

Open NS2Bench (or run `ns2bench serve`), then add its MCP address to your agent. In the desktop app, **Settings → API & MCP → Connect an agent** does it with one click for Claude Code, Codex and OpenCode, shows whether each one has it, and can remove it again. Or run the command yourself:

```sh
claude mcp add --scope user --transport http ns2bench http://127.0.0.1:7630/mcp   # Claude Code
codex mcp add ns2bench --url http://127.0.0.1:7630/mcp                             # Codex
opencode mcp add ns2bench --url http://127.0.0.1:7630/mcp                          # OpenCode
```

The MCP server is part of the running engine, so keep NS2Bench open while the agent works. Whoever watches the UI sees every agent action and can block agent input. Nothing needs redoing after an update. If the engine uses `server.token`, give the agent the same token as an `Authorization: Bearer` header.

Clients that start the server themselves can use the stdio form instead (the same `ns2bench` binary, also inside the desktop app): `ns2bench mcp`, for example `claude mcp add ns2bench -- /path/to/ns2bench mcp`.

Tools (45):
- **See:** `screenshot` (with `region` to crop/zoom), `read_screen` (OCR with positions), `find_text` (every match with its box), `wait_for_text`, `wait_for_screen` (until the screen changes, or until it settles), `where_am_i`, `wait`
- **Drive:** `press`, `hold`, `release`, `stick`, `key`, `type_text`, `mouse_move` (with `buttons` to drag), `mouse_click`, `scroll`, `sequence`, `navigate`, `go_to_text` (move to a menu item by what it says; Mac only for now), `list_routes`, `usb_mode`, `probe` (press and measure the reaction)
- **Check and debug:** `health` (ready to drive? what to fix), `status`, `doctor`, `logs` (with `level` and `after`), `events` (who pressed what), `diagnostics`, `video_info`
- **Record and test:** `save_clip`, `list_clips`, `list_tests`, `run_test`, `stop_test`, `list_reports`, `read_report`, `compare_results` (what is different between two runs), `measure_smoothness` (frame rate and stutters)
- **Macros and places:** `list_macros`, `play_macro`, `remember_place` (then `navigate` goes there)
- **Control:** `block_agents` (only the person at the bench can undo it), `screen_log`, `power` (wake, sleep, power button)
- **Consoles:** `list_consoles` (names, models, pictures, where the controller is). Every other tool takes an optional `console` (id or name)

Tools that only look are marked read-only, so an agent app can allow them without asking. What an agent holds (`hold`, a stick left tilted) is let go when it has asked for nothing for 2 minutes.

Most action tools take `look_after_ms` to return a screenshot taken after the action. A good loop: act, then `wait_for_screen` (`until: "change"`), then `screenshot` or `find_text`.

The command line has the same abilities (`ns2bench --help`; `--json` for machine-readable output). Install it from the app: **Settings → Install → Command line tool**.

**Several consoles** (see *Several consoles* in the setup guide): name the console with `?console=<id or name>` or an `X-NS2Bench-Console` header on any request, the live view (`/stream.mjpg`, `/video`, `/audio`) included. Without it, a request is about the console the controller is plugged into. Input (press, hold, stick, key, type, mouse, click, sequence, probe, calibrate, navigate, test) for a console the controller isn't plugged into is refused with `409` and says where it is; so is any input while that isn't known (after its cable was seen moving). Only the person at the page says where the controller is.

HTTP (JSON, `127.0.0.1:7630`; binding elsewhere requires `server.token`):

| | |
|---|---|
| `GET /api/status` | video fps, input link, USB state, calibration |
| `GET /api/power` · `POST /api/power {"action": "wake"\|"sleep"\|"button"}` | wake the console (HDMI-CEC, then the power-button command if allowed, then a press), sleep over HDMI-CEC, or press the power button; each console has its own settings, via `POST /api/power/settings` (the page only) |
| `GET /api/changelog` · `GET /api/serial_ports` | the changelog (Markdown) for What's new; serial ports an input board could be on |
| `GET /api/prefs` | the page's saved preferences (theme, text size, language…), kept in `~/.ns2bench/ui.json`; only the page can change them |
| `GET /api/health` | ready to drive? `{ok, video, input, agents_allowed, problems: [{area, problem, fix}]}` |
| `GET /api/screenshot?format=png&max_width=1280&region=0,0.8,1,0.2` | latest frame (optionally cropped); headers `X-Frame-Seq`, `X-Frame-Age-Ms` |
| `GET /stream.mjpg` | live MJPEG |
| `POST /api/press` `{"buttons":["A"],"hold_ms":100}` | also `hold`, `release`, `stick`, `key`, `type`, `mouse`, `click` |
| `POST /api/sequence` `{"steps":[{"press":["DOWN"]},{"wait_ms":300},{"press":["A"]}]}` | several steps, one call |
| `POST /api/wait_screen` `{"until":"change"\|"stable","timeout_ms":5000,"stable_ms":500,"region":[x,y,w,h]}` | wait for the picture to react, or to stop moving |
| `POST /api/probe` `{"buttons":["RIGHT"],"hold_ms":100,"timeout_ms":1500}` | press and watch the video: did it register, how fast |
| `POST /api/calibrate` | sweep press lengths, save the minimum |
| `GET /api/logs?source=kernel&level=warn&after=SEQ&limit=200&contains=usb` | bench, api, board, kernel, network, screen, your files; levels and hints (see *Logs*) |
| `GET /api/events?source=mcp&limit=30` | who pressed what (ui, api, mcp) |
| `GET/POST /api/video` | devices/formats; change capture settings (for the named console; `in_use` lists cards other consoles have) |
| `GET /api/consoles` · `POST /api/consoles {"action": "add"\|"update"\|"remove"\|"controller", ...}` | the consoles (id, name, model, colour, network address, capture settings, picture state) and `controller_on`; changes from the page only |
| `GET /api/ocr?region=x,y,w,h&fast=1` · `GET /api/find_text?text=Settings` · `POST /api/wait_text` | read screen text; where a text is; wait for text to appear or go |
| `GET /api/where` · `GET /api/routes` · `POST /api/navigate` | which screen; known routes; go somewhere and verify |
| `POST /api/select` `{"text": "Controllers", "then": "A"}` | move the highlight to the item that says this, by reading the screen, then press a button (`then`, optional). On a Mac only for now: other systems' text recognition isn't steady enough. Also `regex`, `direction` (where to look first) and `max` moves. Answers `found`, `sure`, `moves` |
| `POST /api/test` `{"id": "…"}` or `{"test": {…}}` · `POST /api/test/stop` | run a saved test, or the one sent; stop the running one (see *Testing the console*) |
| `GET /api/tests` · `GET /api/tests/{id}` | the saved tests and the examples; one test (what was typed in it is hidden from everyone but the page). Saving, deleting and recording (`POST /api/tests`, `/api/tests/delete`, `/api/record`) are for the page only |
| `GET /api/macros` · `POST /api/macros/play {"id": "…", "repeat": 3}` | the saved macros; play one (saving and deleting: the page only) |
| `POST /api/places {"name": "Themes"}` | remember the screen that is showing and the way to it from HOME; `POST /api/navigate {"route": "Themes"}` goes there, `GET /api/routes` lists them |
| `GET /api/compare?a=RESULT&b=RESULT` | what is different between two test results: steps and pictures |
| `POST /api/smoothness {"seconds": 10}` | frame rate, slowest moments and stutters, told from the picture |
| `GET /api/schedule` · `GET /api/phone` | when the tests run by themselves; whether the phone view is on (both changed on the page only) |
| `POST /api/clip` (`"buttons": true` draws what was pressed under the picture) · `GET /api/clips` · `GET /clips/{name}` · `GET /api/reports` | save the last N seconds of video; list and download clips; list test reports. `GET /api/reports/{name}` is one report, `GET /reports/{name}/{file}` its screenshots, clip and log; deleting is for the page only |
| `GET /api/doctor` · `POST /api/doctor {"probe":true}` | end-to-end health check (the probe presses RIGHT/LEFT on HOME) |
| `GET /api/diagnostics?lines=40` · `GET /api/bundle` | Markdown summary; zip of logs, status, screenshot, config |
| `GET/POST /api/input` · `GET/POST /api/network` · `GET /api/integrations` | input device, console network, MCP/API setup |
| `POST /api/control` | `{"usb_mode": "standard\|hori\|pro"}`, `{"manual_only": true}`, `{"screen_log": true}` |

While **Block agents** (manual-only) is on, agent requests that press, type, click, run tests, probes or calibration, wake or power the console, save a clip, switch the USB mode, or change video, input, network or screen-log settings get `409`. Only the NS2Bench page can turn it off (`403` for anyone else), and only the page can change the Bridge address or token file (`403`). Requests from other web pages are refused (`403`) and logged.

The desktop app proves which requests come from its own window with a key it creates at each launch. `ns2bench serve` prints a link ending in `?ui=…` when it starts; a browser opened with that link is the person at the bench (it can drive and turn Block agents off), and any other page or program can watch and use the API as an agent. Set `NS2BENCH_UI_KEY` to choose the key yourself. Use `server.token` as well if other users or untrusted programs share the computer.

Buttons: `A B X Y L R ZL ZR PLUS MINUS HOME CAPTURE LSTICK RSTICK UP DOWN LEFT RIGHT`, plus `C GL GR` in Pro mode.

## Testing the console

**Tests & clips** (the button at the top of the page) does all of this without writing a file:

- **Record a test:** play, and NS2Bench notes every button, stick, key and mouse move with its timing (up to five minutes). **Check this screen** notes the text on the screen at that moment; when you finish, you pick the line the test should look for. Remove steps, add checks, or edit the steps as JSON before saving. Keys you type are saved as they are, so don't type a password while recording.
- **Check a picture:** a check can look for the whole picture instead of a line of text. Draw a box on it to compare only that part, and choose how alike it has to be. *Check the screen as it is now* adds one in the editor.
- **Compare two runs:** open a result and pick another run of the same test. Every check and the end of a passed test keep a picture, so there is something to compare.
- **Run my tests by themselves:** all your saved tests, at a set time on the days you pick. The computer has to be awake with NS2Bench open. They wait until the console was left alone for 10 minutes, for up to 2 hours.
- **Places:** press HOME, go to a screen with single presses, and remember it under a name. Going there presses the same way again and checks the text at the end. A stick, the keyboard, the mouse or a held button on the way can't be repeated, and NS2Bench says so.
- **Run, stop and look:** a bar above the picture shows the step it is at. Each result has the failed step, its screenshot and the clip of the moments before.
- **Replaying is not exact to the frame.** Presses come very close to their recorded timing, and a stick's path is noted about ten times a second: good for menus and most apps, not for frame-perfect play. Checks make a test wait for a slow screen.
- **Make a test of what the agent did** turns the last run of an agent into a test: the same steps, without the agent. Between steps it waits for the picture to come to rest.
- **Catch crashes** (on by default, under Results) watches for error screens: an error code like 2168-0002, or an English message that the software closed. It saves the last 30 seconds, the screen, its text and the last inputs as a result, and tells you when buttons are pressed but nothing moves or sounds for 20 seconds. It needs text recognition.
- NS2Bench keeps the newest 500 results, at most 5 GB; older ones are deleted. Clips you saved are never deleted by itself.
- Your own test has the controller to itself: agents wait until it is over, and **Block agents** is not about it.
- Saved tests are files in `~/.ns2bench/tests/`; **Export** and **Import a file** move them between computers, and agents run them with `list_tests` and `run_test {"id": …}`.

A test is a JSON file of steps; the bench runs it and writes a report (pass/fail per step, screenshots, the screen text and a video clip of the moments before any failure, plus every log line from the run) to `~/.ns2bench/reports/`:

```json
{"name": "System Settings smoke",
 "steps": [{"navigate": "system_settings"}, {"expect_text": "Airplane Mode"},
           {"screenshot": "settings"}, {"navigate": "home"}, {"probe": ["RIGHT"]}]}
```

```sh
ns2bench test examples/tests/settings-smoke.json             # also POST /api/test, MCP run_test
ns2bench test tests/*.json --junit results.xml               # for CI systems
ns2bench goto "Controllers" --press A                        # also POST /api/select, MCP go_to_text
ns2bench compare 20261222-030000-boot 20261223-030000-boot    # 0: the same, 1: different
ns2bench smoothness --seconds 20
ns2bench remember Themes && ns2bench navigate Themes
```

Steps: `press/hold/release/stick/key/type/mouse/click/wait_ms`, `navigate`, `ensure`, `expect_screen`, `expect_text` (`"regex": true`), `wait_text`, `expect_gone`, `expect_picture` (a small JPEG as a data address, taken on the page; `"region": [x,y,w,h]`, `"tolerance": 12` of 255), `select` (go to the item that says this, Mac only for now; `"then": "A"` presses it), `wait_screen` (`"stable"` or `"change"`), `screenshot`, `probe`, `note`, and `key_down`/`key_up` to hold a key. A wait is at most 5 minutes, a press at most 10 seconds (longer: `hold`, `wait_ms`, `release`). A step does one thing; add `"wait_ms"` to wait after it, and `"optional": true` if it may fail without failing the test. The whole test is checked before anything is pressed, and one test runs at a time (`409` for a second one). Screens and routes come from a **console profile** (`profiles/switch2.json`, overridable in `~/.ns2bench/profiles/`): routes find HOME icons by their label, start by waking the screen, and verify where they land. They read the screen, so they need the console's language set to English; presses, screenshots and your own text checks work in any language.

### Homebrew loop (`ns2bench dev`)

```sh
ns2bench dev build/app.nro --send "ns2bench send {}" --test boots.json
```

Watches the file. Each time your build has finished writing it, NS2Bench runs your `--send` command (`{}` is the file) and lets it finish, waits `--settle` seconds (8), runs the test, and says whether it passed and whether the console showed an error screen. Without `--test` it only watches for errors. `ns2bench send FILE [--to ADDRESS] [WORDS]` does what `nxlink` does, without devkitPro; `nxlink {}` works too. A sender that stays open, like `nxlink -s`, needs `--stays`. `--once` does one round and exits with 1 if something failed, for scripts. With `--netloader`, NS2Bench opens hbmenu's NetLoader before each send. hbmenu's list of apps has to be on screen (NetLoader already waiting is fine too); anywhere else it presses nothing, sends nothing and says so, so close your app before the next build. `ns2bench navigate netloader` does the same step alone. Switch 2 profile only for now, and it reads hbmenu in English. NS2Bench itself never connects to the console's loader; only your command does.

## Recorder and doctor

- The bench always keeps the last ~30 s of video (100 MB cap). **Save clip** (header button, `POST /api/clip`, MCP `save_clip`) writes an MP4; failing test steps get one automatically. Those, and clips of crashes, show the pressed buttons under the picture; for your own clips it is a choice under Tests & clips → Clips.
- `ns2bench doctor --probe` checks video, the console picture ("No Signal"), OCR, the Bridge connection, USB state, a real press on HOME, calibration, network isolation and the console's lease, and says what to fix.

## Calibration (measured on Switch 2)

`POST /api/calibrate` presses RIGHT/LEFT on a menu with growing hold times and watches the screen.

| press | 8 ms | 16 ms | 24 ms | 33 ms | 50 ms | 66 ms | 100 ms |
|---|---|---|---|---|---|---|---|
| registered | 0/4 | 0/4 | 1/4 | 3/4 | 4/4 | 4/4 | 4/4 |

So every press is held at least **75 ms** (1.5× the shortest reliable press), including quick taps from the browser. Input-to-screen latency, as the bench sees it (console render + capture card): **126 ms median**. The input path itself (computer → board) is ~3 ms of that. Menus react to the left stick from ~70% tilt.

## Logs

The Logs panel (and `GET /api/logs`, MCP `logs`, `ns2bench logs`) collects: **bench** (every human/agent action, errors, reconnects, the picture stopping or running slow), **api** (each API call at *debug*, refused and failed requests at *warn*), **board** (daemon), **kernel** (board kernel log: USB enumeration, gadget errors), **network** (the offline Switch network's DHCP/DNS), **screen** (new on-screen text, when the screen log is on), and any files listed under `"logs"` in the config.

Each line has a level: `debug` (detail such as API calls and page connections), `info`, `warn` (something to look at that may fix itself) and `error` (needs you). For problems NS2Bench recognises, a line also carries a `hint`: what happened and what to do. Lines from files and the board are levelled by their words. Filter with `level=warn` (warnings and errors).

Every line is also written to `~/.ns2bench/logs/ns2bench-YYYY-MM-DD.log` (kept 7 days; `"log_files": false` in the config turns this off). Lines marked `notify` become desktop notifications in the app (Settings → Notifications).

## Offline console network (optional)

`ns2bench-netd` (`native/crates/netd`) serves DHCP, a DNS that answers nothing but the console's connectivity test, and the local test reply, on one interface with no forwarding. The Switch gets a LAN for homebrew loaders without any internet or Nintendo access; every lookup it tries is logged (the *network* log).

| OS | How |
|---|---|
| macOS | **Settings → Install → Network helper** (a user LaunchAgent, no root), or by hand: `launchd/ns2bench-netd.plist.template` (replace `__REPO__`/`__HOME__`, copy to `~/Library/LaunchAgents/`) |
| Linux | **Settings → Install → Network helper** (asks for an administrator password once; runs as you with only `CAP_NET_RAW` + `CAP_NET_BIND_SERVICE`), or the systemd unit `launchd/ns2bench-netd.service` |
| Windows | run netd on a Linux machine or board that owns the console's Ethernet port, and control it remotely (below) |

Build with `make netd`. Validate without opening service ports with `native/target/release/ns2bench-netd --check bench.json`, then run the same command without `--check` to serve. On macOS, copy the binary to `~/.ns2bench/bin/ns2bench-netd` before loading the LaunchAgent template. On Linux, install it at the unit’s `/opt/ns2bench/ns2bench-netd` path; its default state directory is `/var/lib/ns2bench/.ns2bench` (keep any explicit `state_dir` inside `/var/lib/ns2bench`).

The daemon pins every socket to the configured interface, binds DNS/HTTP to its private address on Linux (macOS requires a wildcard address for unprivileged low ports; interface pinning still restricts traffic), and refuses service if IPv4 or IPv6 forwarding is enabled or cannot be verified. It never changes routes, DNS settings, firewall rules or forwarding. Unknown DNS names receive NXDOMAIN locally. Network configuration must already exist; the daemon does not configure the interface.

### Remote helper (Windows hosts)

A host that cannot run netd (Windows) can still use the Network tab: run netd on a Linux machine or board and give it a management port. On the helper, add to its config:

```json
"network": { "...": "...", "control": { "listen": "192.168.79.1:7632", "token_file": "~/.ns2bench/netd-control.token" } }
```

`listen` must be one specific management address that is not on the console network (netd refuses `0.0.0.0` and console-side addresses). The token file holds a random secret of at least 16 characters (`openssl rand -hex 16`). On the host, point the engine at it:

```json
"network": { "helper": { "url": "http://192.168.79.1:7632", "token_file": "~/.ns2bench/netd-control.token" } }
```

The helper accepts only `GET /status` and `POST /controls` with that bearer token, and only the same DHCP/DNS/connectivity switches as the local service; isolation is not a setting. Traffic is plain HTTP, so keep the management link private (a direct cable or the board's USB network).

### Offline SD maintenance (CLI)

- `ns2bench sd snapshot /Volumes/Untitled ~/Downloads/Switch2-backups` checks the root hbmenu NRO header, records each installed NRO's NACP display version and SHA-256 hash, and copies exported saves from supported folders (Checkpoint, JKSV, Hozon backups, RetroArch, Civ-Autoloader-S2 and nx2-flow/relink save slots). Each run creates a new timestamped folder. Check `latest.json` for new, changed or removed apps. Missing or malformed hbmenu returns failure even when the snapshot succeeds. No console internal storage is read. Export current saves first. Keep the archive private and monitor disk space. macOS metadata and AppleDouble files are ignored.
- `ns2bench sd copy SOURCE DESTINATION` copies a single local file to a new path, including on a mounted SD card. Create the parent directory first. Repeat after interruption to verify and resume the partial file. A different existing destination or mismatched partial stops the copy. The final file is published after SHA-256 readback. This command does not use FTP.
- `ns2bench sd clean /Volumes/Untitled` removes macOS metadata from an offline SD card: `.DS_Store`, verified AppleDouble `._*` files, Spotlight/FSEvents directories, `.Trashes`, temporary items, `.apdisk`, `.metadata_never_index` and Time Machine markers. A `._*` file without the AppleDouble magic is kept and reported. Switch files and saves are left intact. Protected entries that cannot be removed are listed in `failed` and make the command return failure after attempting every entry.

Add `--json` to any `sd` subcommand for machine-readable output.
Pass `--no-saves` to `snapshot` to refresh app versions and integrity without copying saves again.
