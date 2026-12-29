# Roadmap

Ideas for making NS2Bench more useful, roughly by value. Suggestions and hardware reports
are welcome on [GitHub](https://github.com/phantomptr/ns2bench/issues/new/choose) or
[UndefinedLab Discord](https://discord.gg/fzK3xddtrM).

## Next

- **Wake from sleep without extra hardware.** Keep the Bridge powered when the console sleeps
  (separately powered board, no back-feeding) and test waking with a HOME press. Today it takes
  a USB-CEC adapter or a power-button presser.
- **An HTML report** of a night's scheduled tests, to share.
- **Go to this text on Windows and Linux.** Their text recognition isn't steady enough yet.
- **More console profiles.** Screens and routes for System Settings sub-pages, eShop-free
  areas and common homebrew menus, shared as JSON profiles.

## Agents

- **A learned menu map.** Places remember one way each; a map would find ways nobody has shown it.
- **Safety rails.** Per-agent allow-lists of buttons and routes, rate limits, and a time box
  after which agent input stops automatically.

## Hardware

- **More Bridges.** Verified guides for Raspberry Pi Zero 2 W and Pi 4/5, an ESP32-S3 USB
  firmware, and a Pico W over Wi-Fi so the Pico needs no UART adapter.
- **The console plugin, proven further.** Sleep and waking, starting with the console, and long sessions in real
  games; then a keyboard and a mouse through it.
- **Pro mode on more devices.** The Switch 2 Pro Controller identity on the Pico.
- **Several controllers at once,** and consoles that share one capture card through an HDMI switch.

## Everyday use

- **A quicker phone view.** Hardware video (WebRTC) instead of single pictures, over an encrypted connection.
- **Accessibility.** One-switch scanning, so anyone can play with the input they have.

## Project

- Signed and notarized builds (no first-launch warnings).
- Hardware-in-the-loop CI on a real console for each release.
