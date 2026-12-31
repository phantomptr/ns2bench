# NS2Bench

<p align="center">
  <a href="https://ns2bench.phantomptr.com/"><img src="site/assets/og.jpg" alt="Your Switch 2, on your computer: NS2Bench on a computer and on a phone." width="100%" /></a>
</p>

<h3 align="center">See, hear and play your Nintendo Switch 2 from your computer, by hand or with AI agents.</h3>

<p align="center">
  Free and open source, on macOS, Windows and Linux. Works with any Switch 2, stock or jailbroken. In 11 languages.
</p>

<p align="center">
  <a href="https://github.com/phantomptr/ns2bench/releases/latest"><img alt="Download" height="36" src="https://img.shields.io/badge/⬇_Download-0b72ec?style=for-the-badge&logo=github&logoColor=white" /></a>
  <a href="https://ns2bench.phantomptr.com/"><img alt="Website" height="36" src="https://img.shields.io/badge/Website-ff5c7a?style=for-the-badge&logo=safari&logoColor=white" /></a>
  <a href="https://discord.gg/fzK3xddtrM"><img alt="Discord" height="36" src="https://img.shields.io/badge/Discord-5865F2?style=for-the-badge&logo=discord&logoColor=white" /></a>
  <a href="https://ns2bench.phantomptr.com/faq/"><img alt="Help" height="36" src="https://img.shields.io/badge/Help-8a7dff?style=for-the-badge&logo=readthedocs&logoColor=white" /></a>
  <a href="https://ns2bench.phantomptr.com/setup/"><img alt="Setup guide" height="36" src="https://img.shields.io/badge/Setup_guide-f59e0b?style=for-the-badge&logo=raspberrypi&logoColor=white" /></a>
</p>

<p align="center">
  <a href="https://github.com/phantomptr/ns2bench/releases"><img alt="Latest release" src="https://img.shields.io/github/v/release/phantomptr/ns2bench?display_name=tag&sort=semver&color=blue" /></a>
  <a href="https://github.com/phantomptr/ns2bench/releases"><img alt="Downloads" src="https://img.shields.io/github/downloads/phantomptr/ns2bench/total?color=blue" /></a>
  <a href="https://github.com/phantomptr/ns2bench/stargazers"><img alt="Stars" src="https://img.shields.io/github/stars/phantomptr/ns2bench?color=f5b301" /></a>
  <a href="LICENSE"><img alt="GPL-3.0 license" src="https://img.shields.io/badge/license-GPL--3-green" /></a>
</p>

## What it does

<table>
  <tr>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: light)" srcset="site/assets/shots/main-light.webp" />
        <img src="site/assets/shots/main-dark.webp" alt="NS2Bench with the console on screen, Joy-Con on both sides and the log below." width="100%" />
      </picture>
      <h4>🎮 Play from your desk</h4>
      Live 1080p60 picture and sound, with your keyboard, mouse or your own gamepad.
    </td>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: light)" srcset="site/assets/shots/phone-light.webp" />
        <img src="site/assets/shots/phone-dark.webp" alt="The phone view: the console between two on-screen Joy-Con." width="100%" />
      </picture>
      <h4>📱 Or from your phone</h4>
      Scan a code and play on a phone or tablet in your home network. Nothing to install there.
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: light)" srcset="site/assets/shots/settings-integrations-light.webp" />
        <img src="site/assets/shots/settings-integrations-dark.webp" alt="Settings: the address and commands that connect an AI agent." width="100%" />
      </picture>
      <h4>🤖 Let an AI agent drive</h4>
      Claude Code, Codex and others see the screen and press the buttons. You watch live, and one switch stops them.
    </td>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: light)" srcset="site/assets/shots/tests-light.webp" />
        <img src="site/assets/shots/tests-dark.webp" alt="Tests and clips: a list of test results, two passed and one failed." width="100%" />
      </picture>
      <h4>🧪 Record a test, run it again</h4>
      Press Record and play. If a run fails later, you get a screenshot and a clip of the moments before.
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: light)" srcset="site/assets/shots/check-light.webp" />
        <img src="site/assets/shots/check-dark.webp" alt="Help: the check lists every part, with what to do about two of them." width="100%" />
      </picture>
      <h4>🩺 It says what is wrong</h4>
      One click checks the picture, sound, controller and network, and tells you how to fix them.
    </td>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: light)" srcset="site/assets/shots/network-light.webp" />
        <img src="site/assets/shots/network-dark.webp" alt="Settings: the console network, where internet blocking stays on." width="100%" />
      </picture>
      <h4>🔒 The console stays offline</h4>
      No internet for the console, no contact with Nintendo. An optional local network passes its connection test.
    </td>
  </tr>
</table>

The console's screen in these pictures is a drawn example.

<details>
<summary><b>Everything it does, in detail</b></summary>
<br />

NS2Bench lets you use, develop for and test a Nintendo Switch 2 without touching it. The console sits in its dock; your computer shows its screen, plays its sound and presses its buttons. Anything you could do with the console in your hands, you or a script or an AI agent can do from the computer, and repeat exactly.

It needs nothing from the console but its HDMI and USB ports, and a Switch 2 with [kaiHEN](https://github.com/ouncebrew/kaihen) doesn't even need the USB port: a small plugin on the console takes the button presses over your network. Otherwise NS2Bench is a TV and a wired controller to the console, so it works with a stock console on any system version, and with a jailbroken one too.

Good for:

- **Developers and testers:** drive real hardware from your desk or from CI, with screenshots, clips and logs for every run.
- **Automation:** repeat the same menu path or check a hundred times without picking up a controller.
- **AI agents:** let an agent see the screen and play or test, while you watch and can stop it with one switch.
- **Remote and hands-free use:** a console in another room, an accessibility setup, or a demo you control from a laptop.

- **See and hear the console:** live 1080p60 video and sound from any USB HDMI capture card. Screenshots, 30-second clips, and reading on-screen text (OCR).
- **Drive it:** keyboard, mouse or your own gamepad, sent through a small input device on the console's USB port, or the console plugin on a Switch 2 with kaiHEN. On-screen Joy-Con light up with every press.
- **Your own controls:** change any key or gamepad button, turbo, buttons that stay down, and macros on a key.
- **Several consoles:** a Switch 2 and a Switch 1 side by side, each with its own capture card. They can share one input device, and a console with the plugin needs none.
- **On your phone:** scan a code and see, hear and play the console on a phone or tablet in your home network.
- **Let agents drive it:** an HTTP API and an MCP server (Claude Code, Codex, opencode and others). You watch every agent action live, and one switch blocks agent input.
- **Catch crashes:** when the console shows an error screen, NS2Bench keeps the last 30 seconds, the screen and the last buttons pressed.
- **Test it:** press Record, play, and NS2Bench turns it into a test you can run again. A failed test shows a screenshot and a clip of the moments before. Check text or pictures, compare two runs, and let your tests run by themselves at night. A doctor says which part of the setup is broken.
- **Wakes the console:** HDMI-CEC (a USB-CEC adapter, nothing mechanical) or a power-button presser you set up, so agents and tests recover from Sleep Mode or a crash.
- **Remembers your setup:** theme, text size, language, layout and notification choices are saved on your computer and are the same in the app and in a browser.
- **Know what's going on:** logs with levels, and for known problems what happened and what to do. Desktop notifications when the Bridge or the picture drops, a test finishes or an update is ready. **Help → Run the check** tests every part.
- **Set up the rest from the app:** **Settings → Install** puts the `ns2bench` command on your PATH, flashes a Pico, installs the Bridge on a Linux board over SSH, puts the console plugin on a Switch 2 with kaiHEN, and runs the offline network helper as a service.
- **Keep it offline:** an optional console network with local DHCP and a DNS that answers only the connectivity test. No forwarding, no NAT, no internet.

</details>

## Start in three steps

1. **Connect.** The console's HDMI goes into a USB capture card on your computer, and a small input device goes into the console's USB port. A Switch 2 with kaiHEN can use the console plugin instead of the device. The [setup guide](https://ns2bench.phantomptr.com/setup/) shows which one fits you.
2. **Open NS2Bench.** [Download it](https://github.com/phantomptr/ns2bench/releases/latest), pick your capture card under **Picture & sound** and your input device under **Settings → Devices** (the plugin installs under **Settings → Install**).
3. **Play.** Click the picture and use the keyboard, or plug in a gamepad. Something isn't right? **Help → Run the check** tells you what.

## What it doesn't do

- It doesn't need to modify the console or install anything on it: no jailbreak, mods or homebrew required. If your console is jailbroken, it works the same; the console plugin is an extra you can choose.
- It never gives the console internet access or talks to Nintendo's servers.
- It doesn't bypass any protection. It sees what a TV sees and presses what a controller presses.

## How it connects

<img width="900" alt="Console in its dock: HDMI to a capture card on the computer, an input device on the console's USB port, and NS2Bench on the computer for you and your agents" src="docs/setup/overview.svg" />

You need a **capture card** for video and sound, and one way to press buttons:

| You have | Use | Controller buttons | Keyboard and mouse |
|---|---|---|---|
| A Linux board with a USB device port (Luckfox Pico, Raspberry Pi Zero 2 W, Pi 4/5) | [Network Bridge](docs/setup/README.md) | all (Pro Controller mode adds C, GL, GR) | yes |
| A Raspberry Pi Pico and a 3.3 V USB-to-UART adapter | [Serial Bridge](docs/setup/README.md) | all except C, GL, GR | yes |
| A Switch 2 with kaiHEN, and no device | [Console plugin](docs/setup/README.md#console-plugin-switch-2-with-kaihen) | all, over your network; can't wake a sleeping console | no |
| A CH9329 module | [CH9329](docs/setup/README.md) | no | yes |
| Only a capture card | [View only](docs/setup/README.md) | no | no |

The **[setup guide](docs/setup/README.md)** has a diagram, a parts list and step-by-step instructions for each of these, plus the optional offline console network.

## Install

Download the app for your computer from the **[latest release](https://github.com/phantomptr/ns2bench/releases/latest)**, or from [SourceForge](https://sourceforge.net/projects/phantomptr/files/NS2Bench/) if GitHub doesn't load for you:

| Computer | File |
|---|---|
| Mac with Apple silicon | `NS2Bench-<version>-mac-arm64.dmg` |
| Mac with Intel | `NS2Bench-<version>-mac-x64.dmg` |
| Windows | `NS2Bench-<version>-win-x64-setup.exe` (or `win-arm64` for Snapdragon/ARM PCs) |
| Linux | `NS2Bench-<version>-linux-x64.AppImage` or `.deb` (also `arm64`) |

For the input device: `ns2bench-board-*` (Linux boards, installed with `board/install.sh`) or `ns2bench-pico-*.uf2` (Raspberry Pi Pico). The console plugin is `ns2bench-plugin-*.nro`; the app downloads and installs it for you. Every file is listed in `SHA256SUMS`, and the app checks the checksum of every update it installs.

### First-launch warnings (and why they're there)

NS2Bench isn't signed with paid Apple or Microsoft certificates yet. Gatekeeper (macOS) and SmartScreen (Windows) treat unsigned downloads as suspicious until you allow them once.

**macOS**: "Apple could not verify "NS2Bench-….dmg" is free of malware", "NS2Bench is damaged and can't be opened" or "cannot be opened because Apple cannot check it". NS2Bench is signed, but not notarized by Apple (that needs a paid Apple Developer ID), so macOS blocks it when it comes from a browser. Allow it once:

- **Before opening the .dmg**, in Terminal:
  ```bash
  xattr -dr com.apple.quarantine ~/Downloads/NS2Bench-*.dmg
  ```
  Then open the .dmg and drag NS2Bench to Applications.
- **Already in Applications**:
  ```bash
  xattr -dr com.apple.quarantine /Applications/NS2Bench.app
  ```
- **Without Terminal**: click **Done** on the warning, open **System Settings → Privacy & Security**, scroll down and click **Open Anyway** next to NS2Bench, then open it again. Do this for the .dmg and, if asked, once more for the app.

This removes the *quarantine* flag macOS puts on everything downloaded from a browser, once per download. Updates installed from inside the app (**Settings → Updates**) don't get the flag, so after the first install you won't see this again. Then allow **Camera** (the capture card's picture), **Microphone** (console sound) and **Local Network** (the input device) when asked.

**Windows**: "Windows protected your PC":
- Click **More info** → **Run anyway**. It's shown only until SmartScreen trusts the file.
- If a policy blocks "Run anyway": right-click the installer → **Properties** → tick **Unblock** → **OK**.

**Linux**: no warning. `chmod +x NS2Bench-*.AppImage` and run it, or install the `.deb`.

### System requirements

| | Needs | Install first |
|---|---|---|
| macOS 14+ | nothing else | (optional, for clips) `brew install ffmpeg` |
| Windows 10/11 x64 or arm64 | ffmpeg | `winget install Gyan.FFmpeg`; a USB-UART driver (CH340/CP210x) for serial devices |
| Linux x64/arm64 | ffmpeg, `video`/`dialout` groups | the `.deb` pulls in ffmpeg; `sudo usermod -aG video,dialout $USER` |

Details for each system are in the setup guide's **[Before you start](docs/setup/README.md#before-you-start-your-computer)**. If ffmpeg is missing, NS2Bench says so and shows the command for your system.

## Quick start

1. Connect the console, capture card and input device as shown in the [setup guide](docs/setup/README.md).
2. Open NS2Bench. Under **Picture & sound** pick your capture card.
3. Open **Settings → Devices**, choose your input device and **Apply**. The **Bridge** pill in the top bar turns green when the console sees the controller. For the console plugin, use **Settings → Install → Console plugin** instead; **Buttons go through** in the Controller panel changes between the board and the plugin.
4. Click the video and drive with the keyboard, or plug in a gamepad. If something isn't right, click **Help** in the top bar and **Run the check**: it says which part is broken and how to fix it.

To let an AI agent drive, open **Settings → API & MCP** and click **Add** next to Claude Code, Codex or OpenCode. Or run it yourself:

```sh
claude mcp add --scope user --transport http ns2bench http://127.0.0.1:7630/mcp
```

## Build from source

```sh
cp examples/bench.example.json bench.json      # your capture device and input device (never committed)
make serve                                     # engine + UI: open the link it prints (http://127.0.0.1:7630/?ui=…)
make app                                       # desktop app (needs: cargo install tauri-cli --version '^2')
make test                                      # every Rust test
```

`make` lists every task, including `board`, `board-install BOARD=<ssh-host>`, `pico` and `netd`. You need Rust (stable); Xcode command line tools on macOS (the capture helper is Swift); `ffmpeg` on Linux and Windows.

## Architecture

```text
console HDMI ──> USB capture card ──> computer ── NS2Bench engine ──> UI (you, browser or desktop app)
console USB  <── input device (NS2Bench Bridge) <── network or serial ──┘   └─> HTTP API / MCP (agents)
```

- **Engine** (`native/crates/core`, Rust): capture, input hub, OCR, tests, recorder, HTTP/WebSocket API and MCP.
- **Desktop app** (`native/crates/app`, Tauri 2): the engine and the web UI (`web/`) in one window, with verified updates.
- **NS2Bench Bridge**: `ns2bench-board` (`native/crates/board`), one static Rust binary for Linux USB-gadget boards, or the Pico firmware (`firmware/pico`, embassy).
- **Offline network** (`native/crates/netd`): DHCP, local-only DNS and the connectivity test on one interface.

More detail, the full HTTP API and the test format are in **[docs/REFERENCE.md](docs/REFERENCE.md)**.

## Supported platforms

| | macOS | Windows | Linux |
|---|---|---|---|
| Desktop app | ✅ arm64, x64 | ✅ x64, arm64 | ✅ x64, arm64 |
| Capture | ✅ native, shares the card with OBS | ffmpeg (DirectShow) | ffmpeg (V4L2) |
| Offline console network | ✅ | via a Linux helper or a router | ✅ |

Tested on hardware so far: capture on macOS and on Ubuntu 26.04 (UGREEN 15389, 1080p at 60 fps) and a Luckfox Pico Max board in both controller modes. The Pico firmware, a real CH9329 module and Windows capture are built and tested in software, not yet on hardware. [Hardware reports](https://github.com/phantomptr/ns2bench/issues/new/choose) are very welcome.

## API and AI agents

The engine listens on `127.0.0.1:7630`. The MCP server (45 tools: see, find text, wait for the screen, drive, navigate, test, check health, debug) is part of the engine, at `http://127.0.0.1:7630/mcp`, so you see everything an agent does (`ns2bench mcp` is the same server over stdio). Examples for Claude Code, Codex and opencode, and every HTTP endpoint, are in [docs/REFERENCE.md](docs/REFERENCE.md#agents-mcp-and-http-api).

## Command line

`ns2bench` does everything the API and MCP do, from a terminal or a script. It talks to the running app (or `ns2bench serve`), so you see every action in the window.

```sh
ns2bench health                              # ready to drive? if not, what to fix
ns2bench status                              # video, Bridge, console USB, agents
ns2bench press A --hold-ms 120               # also: hold, release, stick, key, type, mouse, click
ns2bench navigate system_settings            # go somewhere and verify it
ns2bench read --region 0,0,0.5,0.2           # on-screen text
ns2bench find "System Settings"              # where a text is on screen
ns2bench press A && ns2bench wait-screen     # wait for the screen to react (or --stable)
ns2bench wait-text "Airplane Mode" --timeout 10
ns2bench test examples/tests/settings-smoke.json
ns2bench clip --seconds 20                   # also: screenshot, bundle, diagnostics
ns2bench macro jump-twice                    # play a macro; without a name: list them
ns2bench dev app.nro --send "ns2bench send {}" # homebrew: send it after each build, watch for errors
                                             # --netloader: open NetLoader in hbmenu first
ns2bench sd snapshot /Volumes/SD ~/Backups   # an SD card in the computer; also: sd copy, sd clean
ns2bench logs --follow --level warn          # problems only; also: events, doctor --probe
ns2bench input --backend serial --serial-port /dev/ttyACM0 --baud 921600
```

Add `--json` for raw output, `--url` / `--token` (or `NS2BENCH_URL` / `NS2BENCH_TOKEN`) for another engine. `ns2bench --help` lists every command. It ships inside the app: **Settings → Install → Install command line tool** puts it on your PATH. It's also in each release (`ns2bench-cli-<version>-<os>-<arch>`), or build it with `make build`. The desktop app itself also runs `ns2bench-app mcp` (the MCP server) and `ns2bench-app update check|install` (update from a terminal).

## FAQ

Common questions (setup, capture cards, input devices, the offline network, agents, troubleshooting) are answered in **[FAQ.md](FAQ.md)** and on the [website](https://ns2bench.phantomptr.com/faq/).

## Roadmap

What's next (waking from sleep, visual checks, more input devices, multi-console) is in [ROADMAP.md](ROADMAP.md).

## Contributing

Bug reports, hardware reports, translations and code are welcome. See [CONTRIBUTING.md](CONTRIBUTING.md). Found a security problem? [Report it privately](https://github.com/phantomptr/ns2bench/security/advisories/new), not in a public issue; [SECURITY.md](SECURITY.md) explains how.

## Reporting bugs

In the app, click **Help** in the top bar and choose **Save bug report**. It saves a zip with logs, status and a screenshot (tokens are removed) that you can attach to a [GitHub issue](https://github.com/phantomptr/ns2bench/issues/new/choose). **Open an issue on GitHub** fills in your version and OS for you.

## How this project is built

NS2Bench is written with the help of AI coding tools, and reviewed and tested by a person on real hardware. Every release lists what was and wasn't tested on hardware.

## Disclaimer

NS2Bench is an independent project. It is not affiliated with, endorsed by or sponsored by Nintendo. Nintendo Switch is a trademark of Nintendo. Use it with hardware you own, keep the console offline, and follow the terms that apply to your console and software. It is provided as is, without warranty (see [LICENSE](LICENSE)).

## Credits

NS2Bench builds on others' work. **Included** means code or data in this repo derived from the project; **library** means a dependency used at build time; **reference** means documentation we learned from.

**Included:**
* [GP2040-CE](https://github.com/OpenStickCommunity/GP2040-CE) (OpenStickCommunity) — the Switch 2 Pro Controller descriptors, command replies and flash tables in [native/crates/board/src/pro2.rs](native/crates/board/src/pro2.rs). MIT.

**Libraries:**
* [Tauri](https://tauri.app/) — the desktop app.
* [Tokio](https://tokio.rs/) and [axum](https://github.com/tokio-rs/axum) — the engine's runtime and HTTP/WebSocket server.
* [embassy](https://embassy.dev/) (`embassy-rp`, `embassy-usb`) — the Raspberry Pi Pico firmware.
* [image](https://github.com/image-rs/image), [serde](https://serde.rs/), [reqwest](https://github.com/seanmonstar/reqwest) and the other crates listed in `native/Cargo.lock`.

**Used at runtime (not bundled):**
* [FFmpeg](https://ffmpeg.org/) — capture on Windows and Linux, and clips.
* [Tesseract](https://github.com/tesseract-ocr/tesseract) — optional OCR where Apple Vision isn't available.

**References:**
* [ndeadly/switch2_controller_research](https://github.com/ndeadly/switch2_controller_research) — Switch 2 controller protocol notes.

License texts for included code are in [`LICENSES/`](LICENSES/).

## Thanks

Thanks to the console research and homebrew communities whose open documentation makes projects like this possible.

## License

GNU General Public License v3.0 or later (GPL-3.0-or-later). See [LICENSE](LICENSE).

Under GPLv3 section 7, [NOTICE](NOTICE) adds terms for every copy and modified version: keep the attribution **"NS2Bench, created by PhantomPtr"** in the app's About screen and in the documentation, mark modified versions as modified, and don't use the NS2Bench name or logo for them. Derived GP2040-CE material stays under its MIT license ([`LICENSES/`](LICENSES/)). Each release also includes `THIRD-PARTY-LICENSES.txt` with the license and notice texts of every open-source package compiled into the binaries (`node scripts/third-party.mjs` builds it).

## Author

Created and maintained by **PhantomPtr**.

* [Follow me on X (@phantomptr)](https://x.com/phantomptr)

## Support

If NS2Bench is useful to you, you can support its development:

* Join the [UndefinedLab Discord](https://discord.gg/fzK3xddtrM) for help and news.
* [![Support me on Ko-fi](https://storage.ko-fi.com/cdn/kofi3.png?v=3)](https://ko-fi.com/B0B81S0WUA)
* Crypto: see the addresses below.

| Coin | Network | Address |
| --- | --- | --- |
| BTC | Bitcoin | `bc1q36gxkvd3wfxy9azm8hft3rru9m6m9hjvn7u20n` |
| ETH | Ethereum | `0x2e787654db543B69FB011E16995C274dFAfc2286` |
| SOL | Solana | `G1q5XCCn3mePYpcx7uY17CwDsUaAZTcty56huUDvVqjG` |
| XRP | XRP Ledger | `rEVq3si3sm9NuWNuZiUZFKsUtwC3w9SrjR` (no destination tag needed) |

QR codes for each are on [the website](https://ns2bench.phantomptr.com/#thanks).

### Thank you

Thank you to everyone who supports the project. A gift supports every PhantomPtr project, not just one app. That's why each of them thanks the same people.

<!-- supporters:start (scripts/supporters.mjs) -->
aazzawe · AciDFliX · ALi · Andre · Angry Cj · Ayan Bhattacharya · b1ackcoffee · B3aver08 · Bakasur · Beetle · BigPapii420 · broski · Bud · Christian · clincher · cybercho · Dan · David Rabilero · Dennis · DM · Doobey · drsam · f0d · Ferko · Florian · gabuscus · GerardoPTC · giorgen71 · GorFMan · Gr33k420 · Griffdaddy · Heng · here · hernanr1993 · Ice · J. R. Acosta · Jakob Trammell · Jasx316 · JB · Joe Szymkowicz · Joey Lam · John Malpas · Jojo007 · K3n1ch1V · Khairul Hazziq Zufar Che Zulkifly · kheops · Kojo220 · Kornakkel · KreeD · kuttenkop de kutjelikker · LEO · LSSwart · Luc56 · Lucky · maephisto · MagneTo · mais · Man Nguyen · Marc · Marv530e · Matt · Mayankk! · Mehmet · Meylan · mikekay1 · Milan Jana · Moes · Mohd Rahimi Samsuddin · Moleculdoooo · Muucuusss · nebula · Niftyas · Niko · OLEKSII MARTYNOV · Pablo · Pedro Madureira · Peejay571 · peter · PS5FOREVA · Reinyaa · reo · Ronnie K. · Rubén · RunWhiteboyRun · Ry · SailorJill · Saketh · San · Slappula · Snowcone Wizard · Sponge Bob · StrijderNL · thanks · Thanks man · thdork · The One Piece Is Real · TheOnlyDRAGooN (z3rounit) · TheSpielor · Tom · TOPMUSICMAN8 · Turcan Vadim · USER · Waleed · washbear · WordsWorthLess · YouTube: Clawh · Zeiko

…and 13 more who chose to stay anonymous. Thank you too.
<!-- supporters:end -->

Names are shown as you gave them on Ko-fi, and the list grows with each release. Want yours changed or taken off? Just say so on Discord.
