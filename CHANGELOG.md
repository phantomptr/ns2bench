# Changelog

What's new in NS2Bench, written for humans.

---

## Unreleased

## 0.0.51

**Thank you**

- **Everyone who supported the project, as a heart of stars:** in **Settings → About**, and on the website.

**Linux**

- Security: the library NS2Bench uses to talk to the desktop is updated. In the old one, another program could make an app stop answering (RUSTSEC-2026-0752).

## 0.0.50

**Updates**

- **Updates arrive even where GitHub doesn't load.** NS2Bench asks GitHub first, as before. If GitHub doesn't answer, it gets the update from SourceForge by itself. The same goes for the files under **Settings → Install** (Bridge, Pico firmware, console plugin, network helper).
- **You can choose where updates come from:** **Settings → Updates → Update from**. Every file is checked against NS2Bench's signature, wherever it comes from.
- If a download breaks off or gets very slow, NS2Bench tries the next place.

**Linux**

- Security: a message from another program can no longer use up NS2Bench's memory or cut it off from the desktop's notifications (RUSTSEC-2026-0740, RUSTSEC-2026-0741).

## 0.0.49

**Updates**

- **One button that fits the moment.** **Settings → Updates** now says in one line where the update stands, and shows only what you can do next: for example **Download update**, **Restart now** or **Try again**.
- **The Linux .deb updates from inside the app too.** Click **Install and restart**: Ubuntu asks for your password, then NS2Bench installs the new version and opens again. Until now you had to download each new .deb yourself. This works from this version on, so get this one by hand once more.
- **If an update doesn't install, NS2Bench says so and why.** You keep the version you have, and it isn't tried again on every quit: choose **Try again**, or get the file from the download page.
- **Cancel** stops a download, and **Skip this version** stops NS2Bench from offering it until a newer one comes out.
- If you close NS2Bench to the tray while an update waits for you to quit, it tells you once.
- After a failed check or download, NS2Bench tries again in 15 minutes instead of 6 hours.

## 0.0.48

**Console plugin**

- **Switch between board and plugin in the main window.** The **Controller** panel has a new choice, **Buttons go through**: **Board** or **Console plugin**. It appears for a Switch 2 whose network address is set. Until now this was only in Settings.
- **It can start with the console.** Open **NS2Bench console plugin** in hbmenu and press **A**. If it ends within a minute of its start twice in a row, it switches this off again by itself. Updates keep your choice. This is off unless you turn it on, and hasn't been tried with a real restart yet.
- **It says when the console takes no presses.** A program that allows only one controller sends the plugin's away. NS2Bench went on saying "connected"; now the Controller panel tells you, and the press itself fails with the reason.
- When the plugin doesn't answer, the Controller panel now says what to do: start it again in hbmenu. It used to tell you to check the board's cable.
- Installing the plugin no longer leaves "a login was refused" in the log.

**Linux**

- Security: a faulty message from another program can no longer cut NS2Bench off from the desktop's notifications (RUSTSEC-2026-0724).

**Help**

- "What's new" shows commands in bold text properly, without backticks around them.

## 0.0.47

**Console plugin (first test version)**

- **A controller inside your Switch 2, without a board or cable.** For consoles with kaiHEN: NS2Bench presses buttons over your network, behind games and other apps. **Settings → Install → Console plugin** puts it on the console. You still need the capture card for the picture. It can't wake a sleeping console, and after a restart of the console you start it again. With several consoles, each can have its own controller: pick a console and the buttons go there, no cable to move. Tried on one Switch 2 so far: [how to set it up](docs/setup/README.md#console-plugin-switch-2-with-kaihen).

**Homebrew**

- **`ns2bench send app.nro`** sends a program to hbmenu's NetLoader, so you no longer need nxlink for it.

**Several consoles**

- **Presses no longer go to the wrong console.** Looking at another console could make NS2Bench think the controller had moved there, right after adding a second console, while the first one slept, or after a short network dropout. Presses then arrived in the console the cable was still in. Now the controller only moves when its cable is seen to move, or when you click **The controller is plugged in here**.
- With a CH9329, which can't show its cable moving, that click is always needed after you move the cable.
- **A sound device that is gone is called that** in the log, instead of "Input/output error" (Linux).

**Linux**

- **NS2Bench no longer fills up the computer's memory.** On a computer with many processor cores it could reach more than 10 GB after a day. It now stays level.

**Help**

- Found a security problem? **Help → Report a security problem (private)** opens a report that only you and PhantomPtr can see.

## 0.0.46

**Menus**

- **Routes start sooner on a real console.** 0.0.45 could wait about 5 seconds before the first press: it reads a row of icons differently each time, and took that for a moving picture. For the same reason it now notices a late picture better.

## 0.0.45

**Menus**

- **Routes no longer open the wrong item when the picture comes late,** for example on a busy computer. Before NS2Bench presses A, it now checks that the item is still the chosen one, and goes back if it was passed. It also waits for the picture to stand still before it starts, which makes a route about a second slower.

## 0.0.44

**Homebrew**

- **NetLoader opens by itself.** With hbmenu on screen, `ns2bench navigate netloader` opens NetLoader and checks that it is waiting. `ns2bench dev --netloader` does it before each send. If hbmenu isn't on screen, nothing is pressed or sent. Switch 2 only for now.

**Network helper on Linux**

- **Ubuntu's firewall can block the consoles** from the network helper on a shared home network. Installing the helper and `ns2bench doctor` now say so, with the commands that let only your consoles in.

**Picture**

- **Less delay with capture cards that only send raw video,** where NS2Bench makes the pictures itself: about 50 ms less on a computer with many cores.

**Keyboard**

- **A quick key press is no longer lost** when the computer is too busy to draw the page at that moment.

**The app on Linux**

- **Logging out while NS2Bench is open is no longer taken for a crash.** The AppImage said "ended unexpectedly" at its next start.

## 0.0.43

This release is about Linux: NS2Bench was gone through on Ubuntu 26.04, and what didn't work there was fixed.

**Capture cards on Linux**

- **Each console keeps its own card.** Cards are known by their USB port now. Before, after a restart or replug two consoles could swap pictures. Your setup is moved over by itself.
- **A card moved to another USB port is found again,** as long as there is no doubt which one it is.
- **Two cards of the same model** can be told apart in Settings → Consoles.
- **An unplugged or busy card is called that.** NS2Bench said ffmpeg wasn't installed.
- When sound stops, the log says why.

**The app on Linux**

- **AppImage:** the window has its minimize and maximize buttons on Ubuntu, and follows your desktop's button setting.
- **AppImage:** power-button commands (such as `curl`), the browser, ssh and other programs that NS2Bench starts no longer fail because of the AppImage's own files.
- **AppImage:** Settings no longer says the `ns2bench` command is installed when it isn't. In a folder NS2Bench can't change, it says so instead of downloading an update it can't install.
- **Stopping NS2Bench from outside** (`kill`, a service, Ctrl+C) quits properly: buttons are let go, and the next start doesn't report a crash.
- "Minimize to the system tray" is hidden on Wayland, where it can't work.

**Better answers**

- **Text reading starts by itself** once you install tesseract, without a restart, and the advice fits your system.
- **The network helper says why it won't run,** in the Logs and in the check. Docker is the usual reason.
- **Serial ports:** a port you may not open is named, with the command that fixes it. Advice also works on desktops in other languages.
- **Bug reports on Linux** include what matters there (desktop, permissions) and go to your Downloads folder in any language. `ns2bench report -o` works with folders that have a dot in their name.
- HDMI-CEC is no longer offered on computers that can't do it.

**Everywhere**

- **Light theme:** the buttons under "No picture from the console" are readable.

## 0.0.42

**New: your own controls**

- **Change keys and buttons.** Settings → Buttons: click a key or gamepad button, press the new one. The drawn Joy-Con and the keyboard map show your keys.
- **Turbo and "stays down".** A button can press again and again while you hold it, or stay down until you press it once more.
- **Macros.** Record a row of presses and play it with one key or gamepad button: once, several times, or until you stop it. Agents can play your macros, but not change them.

**New: phone view**

- **See and play the console on a phone or tablet** in your home network. Settings → Phone shows a code to scan; nothing to install. It is off until you turn it on, needs the link, and can be set to watching only. The connection isn't encrypted, so use it only in a network you trust.

**New: testing**

- **Picture checks.** A test can compare the screen, or a part you draw, with a picture. This also works on screens without text.
- **Compare two results.** Open a result and pick another run: what changed comes first, with both pictures side by side. Good for before and after an update.
- **Tests that run by themselves** at a set time, on the days you pick. They can wake the console first, and they wait while you are playing.
- **Places.** Go to a screen, press Remember this screen, and NS2Bench finds its way back later. *(Needs text recognition, and the console set to English.)*
- **Smoothness.** Picture & sound → Measure smoothness counts the game's new pictures a second and finds stutters.
- **The buttons in the clip.** Clips of failed tests and crashes show what was pressed under the picture. Turn it on for your own clips under Tests & clips → Clips. After saving a clip, Watch plays it right away.

**New: for homebrew makers** (command line)

- `ns2bench dev app.nro --send "nxlink {}" --test my-test` sends your app each time you build it, runs a test, and tells you when the console shows an error.
- `ns2bench sd` works on an SD card in the computer: `snapshot` notes your apps' versions and copies exported saves, `copy` copies a big file and checks it, `clean` removes the files macOS leaves behind.

**Tested** with a simulated console, Bridge and phone on macOS, Windows and Linux. **Not tested yet** on a real Switch or a real phone.

## 0.0.41

**New**

- **New: Tests & clips.** A button at the top opens your tests, their results and your saved clips in one place. Three example tests are included.
- **Record a test by playing.** Press Record a test and play: every button, stick, key and mouse move is noted with its timing. Press Check this screen to have the test look for the text that is showing. Save it, and run it again whenever you like.
- **See why a test failed.** The result shows the step that failed, a screenshot and the video of the moments before it. You can stop a running test at any time.
- **Watch, save and delete clips in the app**, instead of looking for the files.
- **Agents** can list and run your saved tests. Only you can record, save or delete them.
- **Go to this text.** Agents, tests and the command line can say "Controllers", and NS2Bench moves there by reading the screen. It works in any language and in lists that scroll, and saves agents dozens of single presses. *(On a Mac for now.)*
- **Turn an agent's run into a test.** Let an agent do something once, then press Make a test of what the agent did. The test repeats it without the agent.
- **Catch crashes.** When the console shows an error screen, NS2Bench saves the last 30 seconds, the screen and the last buttons under Results. It also tells you when a game no longer reacts. You can turn it off there.
- **Volume slider** for the console's sound, under Picture & sound.
- **Run all my tests** with one button. For CI systems, `ns2bench test` can write a JUnit file.

**Fixed**

- **Large text:** at 110% and more, the bottom of the page was cut off.
- **Block agents** stays on after a restart or an update.
- **Your own test** is no longer disturbed by agents. They wait until it is over.
- **Installing updates while idle** no longer interrupts a recording, an unsaved test or a game played with a gamepad.
- **Bridge:** the first install on a board with another address now works, and the app says so if the Bridge doesn't answer. The address is kept when the board loses power. *(Tested in a simulated board only.)*
- **Private things:** passwords inside video addresses stay out of logs and bug reports, and so do single letters pressed one by one.
- **API token:** a token written without quotes counts. If the settings file can't be read, the API stays closed instead of open.
- **Test results** are kept when the disk is full or NS2Bench quits in the middle. The oldest are deleted after 500 results or 5 GB.
- **Reading text on Linux and Windows** no longer uses every processor core.
- **Clips and sound** keep working when the computer's clock is changed.

**Tested** with a simulated console, Bridge and gamepad on macOS, Windows and Linux. **Not tested yet on a real Switch:** recording and replaying, Go to this text, and catching crashes. Replays come close to your timing but are not frame-perfect. Keys you type while recording are saved in the test, so don't type a password.

## 0.0.40

Never published: everything in it is part of 0.0.41.

## 0.0.39

- **Mac: NS2Bench keeps working when its window is hidden.** macOS was freezing the app in the background, for up to an hour at a time. The Bridge then let go every few minutes, the log filled with "No picture" and "heartbeat timed out", and a console that woke up wasn't noticed. Your Mac can still go to sleep as usual.
- **A console that sleeps for long uses much less of your Mac.** After ten more minutes of sleep with nobody watching, NS2Bench closes its capture card and only takes a short look once a minute. Opening the page, pressing something or an agent asking for a picture opens it at once (about a second). If you wake the console by hand while nobody is watching, it can take about a minute to notice.
- **No more false alarms after a pause.** When the computer sleeps, NS2Bench no longer says that the picture or the Bridge failed. A card that stops sending is no longer blamed on a missing camera permission.
- **Clicks and keys that got lost:**
  - The buttons on the "No picture" screen work with the keyboard and in Keyboard & mouse mode, and a key held there no longer gets stuck on the console.
  - Log filters and console tiles no longer lose a click when the list updates at that moment.
  - A console you dragged to a new place stays there.
- **"Let go of everything" really does:** buttons held by an agent are released too. Quitting NS2Bench also lets go of everything.
- **Old presses are no longer played back** when the Bridge returns after losing its connection.
- **Settings:** changing one video setting no longer overwrites what you changed in another window, a console name you are typing is no longer saved half-finished, and a rejected change no longer leaves a console half renamed.
- **Bridge:** repairs itself when a controller-mode switch was cut short or the Pro Controller program stopped. A Switch 1 keeps its controller when NS2Bench reconnects. Update the Bridge in Settings → Install to get this. *(Tested on this computer; not yet on a board.)*
- **Agents:** `ns2bench --url … --console … mcp` now uses those options, a press is no longer reported as failed just because there was no picture to show, and a sleeping console is reported as asleep.
- **Tests and agents do what they were told, or say why not:**
  - A button sent as `"A"` instead of `["A"]` is pressed. Before, nothing was pressed and the answer was "ok"; on a release, everything was let go.
  - A step with a press and a wait does both. Before, it only waited.
  - A sequence or test is checked before its first press, so a typo is told right away. A search pattern with a mistake is reported as one, not as "not found".
  - An optional step that fails no longer fails the test.
  - One test runs at a time. Before, two would mix their presses.
  - An agent that goes away no longer holds a button for good: it is let go after 2 minutes without a request.
  - Agent apps can now tell the tools that only look from the ones that press something.
- **Each console has its own wake settings.** With two consoles, waking one can no longer press the other's power button, and a console with HDMI-CEC or a power button can be woken even when the controller is in another one. If you already had these settings with several consoles, save them once for the right console.
- **Smaller fixes:**
  - "Console may be online" is shown even if the network helper was down before.
  - The Wake button says why it couldn't wake the console.
  - Linux AppImage: the command line tool can be updated and removed after an app update.
  - Windows: your PATH is left alone if it can't be read.
  - Claude Code: NS2Bench can be removed from it wherever it was added.
  - `ns2bench serve` stops with Ctrl+C while a page is open.
  - Pico: reconnects without a five-second wait, and old mouse movement no longer jumps. *(Not tested on a Pico.)*
- **Updated parts:** the desktop app framework (Tauri 2.13), network, date and picture-decoding libraries, Pico firmware libraries, and the tools NS2Bench is built and tested with (Node 26 LTS, the newest Ubuntu LTS, macOS and Windows build machines).

## 0.0.38

- **No more notifications while the console sleeps.** A sleeping Switch turns its USB port on and off all day, and each time you could get "Bridge connected", "No picture" or "Picture is back". Now you are told the Bridge is back only if you were told it was gone, and a sleeping console's picture is left alone. "Bridge not answering" no longer appears because *another* console is on, and the Bridge switch in Settings → Notifications now covers it.
- **NS2Bench rests while the console sleeps.** After a minute with a dark, unchanging picture, no sound and no input, it looks at the picture twice a second instead of 60 times, stops making the live video, and closes the capture card's sound device (which also kept the computer from going to sleep). Wake the console or press something and it is back at full speed in about half a second; sound can take a moment longer. *(Standby tested with two real capture cards; waking only with a simulated console so far.)*
- **Less work when nobody is looking.** The live video is made only for the console on screen, and not while the window is hidden.
- **A much quieter log.** A console stays "asleep" when its capture card stutters, instead of falling asleep again hundreds of times a day. A capture card that is unplugged for long no longer fills the log.

## 0.0.37

- **Keep the console awake.** New switch under Settings → Consoles → Shared controller, off by default. After 4 minutes without input, the console the controller is plugged into gets a tiny left-stick nudge, too small to move anything. A console that is already asleep is left asleep. The simplest way is still the console's own setting: System Settings → Sleep Mode → Auto-Sleep → Never. *(Not tested on a console yet.)*
- **A display choice made right before reloading the page is no longer undone** (it could come back as the earlier value).
- **Dragging a console tile to reorder no longer gets lost** when the console's status changes mid-drag.
- **Updated parts:** the JSON library (fixes a crash on deeply nested input), Windows system libraries, checksums and the release tools.

## 0.0.36

- **The Bridge no longer locks the bench out after an interrupted controller-mode switch.** Before, it refused every connection until it was restarted. Now it lets the bench in and rebuilds the controller by itself. A switch that is still running when the bench disconnects now finishes. A switch that gets stuck no longer leaves a second one running alongside it; the Bridge tells you to restart the board instead. *(Tested on this computer; not yet on a board.)*
- **Console tiles now say "asleep"**, not only the side panel and the status pills.
- **A Bridge that keeps dropping while the console is on now warns you on the first drop**, not only after a long connection. A console that slept earlier no longer hides later real drops.
- **Picking a console on screen no longer moves the controller just because the other console slept and woke.** The controller only switches over when its cable really moves.
- **After the engine restarts, the Logs panel loads the new lines** instead of showing nothing new. The ↻ button reconnects right away while the engine is away.
- **Sound keeps playing when the console on screen changes by itself**, for example when the controller moves (Mac app).
- **Capture never changes a card's format while another app (like OBS) is using it**, whatever size that app picked.
- **Bug reports also hide console network names** in the form the network helper logs them.
- **Smaller fixes:**
  - The network settings no longer briefly show an old state after you stop the shared network.
  - The Network pane no longer fails when a helper on another computer sends partial data.
  - Your display choices are saved even if the engine was away when the page opened.
  - Windows: a card whose MJPEG pass-through fails now falls back to raw video.
  - Closed video and sound connections are cleaned up.
  - Mouse movement no longer piles up and jumps when the console catches up.
  - The Bridge installer checks its scripts correctly and rolls all of them back on failure.
- **Updated parts:** the security scanner, the web address library (fixes a crash on crafted addresses), cookies and other libraries.

## 0.0.35

- **Updated parts:** the desktop app framework (Tauri 2.12.7), compression, regex and other libraries, the Pico firmware's buffer library (fixes a possible overflow when adding data), and the security scanner.

## 0.0.34

- **NS2Bench knows when a console is asleep.** It tells from the picture: a sleeping console sends none, and the capture card shows its own "No Signal" screen. The console's tile, the right panel and the status pills then say *asleep*.
- **No more Bridge warnings while the console sleeps.** The Bridge powers from the console, so it goes off when the console sleeps. That is now one plain line a sleep ("off while Switch 2 sleeps; back when it wakes"), not a warning each time.
- **A real Bridge problem now stands out.** If the Bridge drops while the console is on and showing a picture, you get a warning that says so, with what to check (its USB cable and hub, its network cable).

## 0.0.33

- **Stop using the shared home network from Settings.** Settings → Network → *Stop using the shared network*. Your settings are backed up first, and nothing is ever handed out on your home network.
- **Your bug reports no longer carry personal details.** Your user name, this computer's name, the full network hardware addresses and the consoles' network names are taken out before the report is saved.
- **Linux: pick the sound device, or let NS2Bench find it.** Picture & sound now lists the recording devices, and each capture card's own sound is found by itself (even with two identical cards).
- **Windows: two identical capture cards work side by side.** Each is told apart by its device path, shown as *(1)* and *(2)*, and gets its own sound. A card that sends its own MJPEG picture is passed through untouched, which saves roughly a core per console at 1080p60.
- **Picking a console on screen while the controller is still plugged into another one** no longer moves it there by mistake. NS2Bench now knows when the cable can't have moved, says so, and switches over by itself as soon as you move the cable.
- **Long labels in the controller card wrap onto two lines** instead of being cut off (German, Russian, Japanese).
- **The console strip can be dragged to reorder in every browser**, also with pictures hidden, and its tiles work from the keyboard.

## 0.0.32

A deep review of the whole app, in several rounds. Fixed so far:

- **Mouse capture in the Mac app works.** Capturing the mouse for aiming was always refused by the app itself.
- **A held gamepad button could reach the wrong console.** With the controller on one console and the page showing another, the press was refused, then sent anyway a second later.
- **Picture settings changed right after switching console went to the wrong console.**
- **Pico and CH9329 users: no more 15 seconds of refused presses after each connect.** NS2Bench asked those boards to change a mode they don't have.
- **One console left after removing another** now gets its controller mode and settings applied again.
- **Two button changes sent at the same moment could arrive in the wrong order,** leaving a button held on the console.
- **Bridge board:** no more full-speed spinning in Switch 1 mode when the console stops reading; a short press is no longer lost while the Pro Controller part restarts; a mode switch that hangs is stopped after 25 seconds; the board waits for its network address at start instead of giving up; a rebuild of the USB side by hand is followed by the Bridge.
- **Board start-up script:** one build at a time (boot, the bench and a run by hand can't take the USB side apart under each other), less waiting at boot, and the start-up history is no longer rewritten on every boot.
- **Linux:** capture cards without MJPEG output (raw only) now work; system tools started from the AppImage use the system's libraries; the tray is only offered when the desktop can show one.
- **Windows:** the command line tool is found when the user folder has non-English letters; the settings folder is the same however the app is started.
- **If the engine can't start,** the window says why instead of staying blank. An unreadable settings file is kept aside and reported.
- **Old downloaded installers are removed** (about 100 MB per update stayed on disk).
- **The page:** the right panel no longer rebuilds its buttons every second (focus and clicks were lost), switching console no longer drops the control connection, the "no capture card" note shows for a console that never had a picture, clicking the word "Colour" no longer picks red, double clicks can't save twice, refused changes are put back and say why, changing language updates every text, and many sentences now translate as a whole.
- **60 frames a second with two capture cards on a Mac.** Two fixes, measured on two 1080p60 cards sharing one USB hub: about 43 before, 60 after. The capture helper dropped a frame whenever the one before arrived a few milliseconds late, and it asked the cards for a heavier picture format than it needed. When a card itself sends too few pictures, the log now says so and what to check.
- **The live picture comes back faster** after connecting or switching console (the first full frame was thrown away), and a brief hiccup no longer freezes it for up to a second.
- **Sound no longer stays a third of a second behind** after a stall. On Windows it arrives in small pieces instead of half-second bursts.
- **Settings:** saving the power settings no longer erases the power-button command; switching the input device to "none" and back keeps the Bridge's address; "Run the check" works with several consoles; a reopened Settings window shows the open tab afresh.
- **Updates:** a downloaded update is no longer downloaded again on every start, and one whose file was deleted can be downloaded again. On Linux the updater makes sure the AppImage it replaces is NS2Bench's own.
- **Command line tool:** `--console` picks the console a command is about, `usb-mode` knows all four modes, and piping into `head` no longer counts as a crash.
- **No more "Bridge connected" notification every minute while the console sleeps.** Only a real return notifies; the short visits are log lines.
- **A controller choice made while the board was still changing mode is no longer lost.** The board is checked again when the change finishes.
- **A console without a capture card no longer shows another console's picture** (Mac), and "no card" stays saved as such. NS2Bench never picks this computer's own camera as a capture card.
- **Two consoles:** adding a second console, or removing one, no longer makes NS2Bench forget where the controller is. A Switch 2 that has started the controller settles where it is, also after an hour asleep. Clicking the console again after moving the cable works, as the message says.
- **A wrong Bridge token says so** (it looked like a network problem) and is retried every 10 seconds, not twice a second.
- **A capture card that is gone** is reported once, not every 15 seconds.
- **Windows:** a power-button command with several quoted parts runs as typed.
- **Releases:** the installer for the right version is always the one published, the release key is checked against the app before publishing, and the tag push is retried.

## 0.0.31

- **The Bridge board starts more reliably.** Backup copies of two start-up scripts were kept in the board's start-up folder, where the board ran them too, as a second start racing the real one. About one start in ten failed its first try and had to recover. Installing the Bridge (Settings → Install → Bridge board) now moves those copies out.
- **No more wall of warnings while the console sleeps.** A sleeping console powers its USB port in short bursts, so the board connects and drops again and again. The first drop is still a warning; the repeats are ordinary log lines.
- **Board log lines carry the right date.** Lines from the first seconds after the board started were dated 1972 and landed in their own log files.

## 0.0.30

A full review of everything since 0.0.20. Fixed:

- **Settings → Install → Bridge board works again.** It stopped at a file it never uploaded (nothing was changed on the board). It now also checks the files on the board after installing.
- **The console you pick stays picked.** A console picked by hand, or found by NS2Bench, could be replaced by an older pick after the board restarted. A pick that was refused ("still plugged into the Switch 2") is no longer remembered.
- **Presses are no longer lost while the controller changes mode.** They're refused with "try again in a moment" for those few seconds, instead of being accepted and dropped.
- **Switch 1 Pro Controller:** short presses arrive on time (reports go out every 8 ms; they could wait 50 ms), and the sticks reach exactly full tilt.
- **NS2Bench never guesses where the controller is.** Two shortcuts that could pick the wrong console are gone; it decides only from what the console does.
- **Changing a console's type in Settings now saves** (it re-sent the old type), and a refused change says why.
- **Dragging a console one place to the right** now works.
- **Picture & sound changes can't land on another console** if you switch consoles right after changing them.
- **The mouse is always given back** when the picture loses focus, and Esc releases it from anywhere.
- **An AI agent switching the controller mode** no longer changes a console's saved controller choice. Agents can use the Switch 1 Pro mode.
- Smaller: the board's start-up can't fail on a full disk, a console's controller mode is set when NS2Bench starts, keyboard focus stays on a console tile when the strip redraws, the health check matches consoles by address, the setup guide describes the current behaviour (all languages).

## 0.0.29

- **The drawn console looks like one device:** the Joy-Cons sit flush against the screen with a thin dark seam, with no light stripes between the parts, and the thin coloured rail stays on the Joy-Con edges.

- **Two clear controller choices per console:** **Pro Controller** (that console type's own: the Switch 1 Pro Controller on a Switch 1, the Switch 2 Pro Controller on a Switch 2) or **Controller + keyboard**. Each console keeps its own choice (**Settings → Consoles → Controller**), and moving the controller applies it. A Switch 1 is never offered the Switch 2 Pro Controller.

## 0.0.28

- **The controller goes to the console you pick.** With several consoles, NS2Bench treats the console you last picked under the picture as where the controller is. It no longer asks "which console?" after the board restarts or when NS2Bench starts. A Switch 2 that starts the board as its Pro Controller still overrides that, and NS2Bench tells you.
- **Reorder consoles:** drag their pictures in the strip, or use ↑ ↓ in **Settings → Consoles**.
- **Fixed: Settings → Consoles sometimes stayed empty** when NS2Bench didn't answer for a moment (for example right after an update). It now says it's waiting and tries again.

## 0.0.27

- **New controller mode: Switch 1 Pro Controller** (Luckfox and other Linux boards). The board can now act as the original Pro Controller: HOME, Capture and every Switch 1 button. A Switch 2 takes it too, without C, GL or GR. Pick **Switch 1 Pro** under **The console sees**. A Switch 1 can use it or the standard controller, and NS2Bench won't switch you away from either.

## 0.0.26

- **Fixed: a board update could leave the Luckfox's files empty.** The board keeps recently written files in memory for a while, and a console going to sleep cuts its power. An update just before that could leave its scripts empty, so the controller and Bridge stopped working. The installer now writes everything to storage and checks every file on the board before it says it's done. A start-up that can't build the controller no longer switches controller mode off (it tries again at the next start), and the board keeps a start-up history (`/opt/ns2bench/boot-history.log`).

- **Fixed: the Luckfox could switch controller mode off on a slow start-up.** The early start and the usual start at the end of boot could build the controller at the same time; the second failed, and a failed start turns controller mode off. The end-of-boot start now waits for the early one, and the early start writes to a log (`/tmp/ns2bench-boot.log` on the board). Install the board update from **Settings → Install → Bridge board**.

## 0.0.25

- **Fixed: the board could fall out of controller mode after a power cut.** If the console cut the board's power while it was saving its start-up mode, the file was left empty, the board's start-up failed and controller mode was switched off. Now an unreadable start-up mode just means "start as standard", and the file is saved in a way a power cut can't empty. Install the board update from **Settings → Install → Bridge board**.
- **Fixed: NS2Bench trusted an old answer about where the controller is.** A console picked while the board was away now only counts if the board comes back within a minute; otherwise NS2Bench finds out again.
- **The board's own word wins:** when a Switch 2 starts the board as its Pro Controller, NS2Bench knows the controller is in that Switch 2, corrects itself if it thought otherwise, and tells you.

## 0.0.24

- **The Luckfox is ready much sooner after power-up:** usable as a Pro Controller about **5.4 s** after power-on (it was 13 s). Its controller set-up runs early in boot, the vendor's unused USB setup is skipped, and it starts in the mode the console it was last on needs, Switch 1 or Switch 2. Install the board update from **Settings → Install → Bridge board**.
- **Switching the controller's mode no longer drops the board's connection.** Only the console sees the controller change, about 1 s on the board. There's no "Board ✗", no reconnecting and no "which console?" question afterwards.
- **NS2Bench notices the board coming back sooner** after a console wakes up (it checks every half second).
- **Fewer "Bridge disconnected" notifications.** A console going to sleep turns the board off, which is normal, so that's only logged now. You're notified when the board stays away for 20 s while a console is on.
- **Mouse capture works in the Mac app,** like ps5upload's play mode. Click the picture (or Shift+click with controller buttons) and the mouse goes to the console, with a faint note on how to release it. Esc, leaving the window or hiding it always gives the cursor back.
- **Sleep is greyed out without HDMI-CEC,** and says how to set it up. Wake works through the controller.
- **The health check understands the shared home network.** It looks for each console on the network instead of warning about missing DHCP leases. The greyed-out DHCP switch explains why it's off.
- **Settings → Install** makes clear the Raspberry Pi Pico firmware isn't for a Luckfox, and how a Pico connects.
- **Thank you** moved to the far right of the top bar.

## 0.0.23

- **The shared controller follows the console you switch to.** Click a console and the controller (and the mode that console's type needs) goes with it. Move its cable to that console. If the board shows it's still plugged into the Switch 2, NS2Bench says so instead of switching. Turn it off, or leave a console out, in **Settings → Consoles**.
- **Console type, spelled out.** Each console's type says what the controller does there: a Switch 2 Pro Controller, or a wired controller + keyboard for a Switch 1. NS2Bench also notices when a console's network traffic says it's the other type, and offers to fix it.
- **Settings save themselves.** Picture & sound and every console's settings save the moment you change them, for that console, with no Apply or Save buttons.
- **Hide the console pictures:** "Hide pictures" turns the strip into small name chips, still one click to switch.
- **Finding the controller's console after a console wakes is faster:** the console that just woke up runs its connection test, and NS2Bench uses that instead of switching the board's mode to check. The quick check no longer becomes the board's start-up mode.
- **Fixed:**
  - Settings → Consoles listed no capture cards on Mac, only the saved one marked "not connected". Automatic card picks found no cards on Mac either.
  - Two consoles left on the same capture card now get sorted out when NS2Bench starts.
  - Thumbnails no longer go blank when the strip updates.
  - The Bridge restarting for a mode change, or because a console went to sleep, is no longer reported as an error.
  - Every console network lookup no longer fills the log.
- **Smoother:** less work on every screen refresh (the controller drawing only redraws when something changes, no blur on the top bar, the ❤️ stops after a few beats) and thumbnails refresh every 2 seconds, only for consoles with a picture.

## 0.0.22

- **NS2Bench finds which console the controller is plugged into by itself** (one Switch 2 and one other console). Only a Switch 2 starts the board as a Pro Controller, so NS2Bench checks for that, briefly switching the board's mode if needed. It never presses a button to find out. You can still pick the console yourself at any time. Needs the updated board software: **Settings → Install → Bridge board**.
- **Fixed: keys did nothing after the board restarted in Pro mode.** When Pro mode failed to start, the board quietly ran as the standard controller but still sent presses to the Pro Controller. It now reports and uses the mode that's really running. Pro mode is also more reliable at boot: the vendor's USB helper can no longer take over the board while it starts.
- **When keys are paused, the Controller card says so,** with a button for each console. Before, it showed all green while every key was being held back.
- **Fixed: the Picture & sound panel showed the first console's settings** after you switched to another console. Pressing Apply then tried to give the second console the first one's capture card.

- **Moving the controller between consoles is smoother:**
  - Switching the board's mode no longer makes NS2Bench ask "which console?" a second time.
  - If you say where the controller is while the board is still restarting, NS2Bench remembers it and sets the right mode when the board is back.

## 0.0.21

- **A new right panel that follows the console you watch:**
  - **Console:** its name and model, where the controller is, and Edit, Wake and Sleep.
  - **Controller:** shows each link (computer → board → console) and says what to do when one is down. For example: "the board has power but Switch 1 hasn't connected to it".
  - **Controller mode:** says which mode the console needs, with one click to switch when it's wrong. **Let go of everything** and **Run the check** are here too.
  - **Picture & sound:** sound, screenshot and "save last 30 s" next to the capture card. Resolution, FPS and quality are folded away.
  - **Network:** whether the console is protected, how many Nintendo names it was refused, when it last ran the connection test, and whether the helper is running.
- **A console needs only a name.** Its capture card, network address and colour can come later. Until it has a card, the page says so with a **Set up** button.
- **Edit a console from the main page:** the ✎ on its picture opens its settings.
- **A console's saved capture card is kept while unplugged.** Before, Settings showed "Pick automatically" for an offline card, and saving would forget it.
- **Colours are dots to click** (plus a custom colour). The old colour box showed as an empty bar.
- **Adding a console is easy to find:** the console strip under the picture now shows from the first console, with **+ Add console** next to it. Clicking it opens the form, ready to type the name.
- The network helper walks the computer's adapter list in a way GitHub's code scanning can check (no change in behaviour).

## 0.0.20

- **Several consoles, safer:**
  - When NS2Bench starts with several consoles, it asks which one the controller is plugged into, since the cable may have moved while it was closed.
  - Every action that can press a button (power, the health check, tests, sequences) only goes to the console the controller is on.
  - A test or sequence stops if the controller is moved while it runs.
  - The cable-move check no longer goes off when a console just sleeps and wakes, and notices when the board itself restarts.
  - Removing a console stops its sound and recording, so its capture card is free again.
  - Console names with accents work from agents.
  - Two consoles no longer share a capture-format fallback.
  - A damaged consoles file is kept aside instead of being overwritten.
- **Console strip and settings:**
  - The picture follows the console you watch, also when the controller moves.
  - Changing a console's capture card reconnects its picture.
  - One stuck card no longer freezes all the thumbnails.
  - A failed save in Settings → Consoles shows what was really saved.
- **Keyboard focus** on ZL and ZR is fully visible again.
- **Security fix:** the network helper reads the computer's network adapters more carefully (a macOS netmask record can be shorter than a full address; it was read past its end). Flagged by GitHub code scanning.

## 0.0.19

- Not published: it was stopped for one more review. Its security fix and everything that review found are in 0.0.20.

## 0.0.18

- **Several consoles, now as live pictures.** Under the console, each console has a small live picture with its name and colour, and 🎮 on the one the controller is plugged into. Click one to watch it big, or **+ Add console**.
- **New top buttons.** ZL, L, R and ZR are spread evenly along the top and reach halfway over the screen. Prefer them meeting in the middle? **Settings → Appearance → Top buttons → Full span**. Nothing covers the screen any more.
- **Setup guide: how input devices connect.** What a Linux board, a Pico and a CH9329 each need to reach the console and the computer, and why a Linux board like the Luckfox is the recommended one.

## 0.0.17

- **Several consoles on one bench.** Give each console a name, a model (Switch 2 or Switch 1), its own capture card and network address. All their pictures run at once.
  - A **console bar** above the picture switches between them. Screenshots, clips, screen reading and tests work on the console you're watching.
  - They can share one controller: 🎮 shows which console it's plugged into, and buttons only ever go there. Move its cable and click **I moved the controller to …**. If NS2Bench sees the cable move without being told, it pauses input and asks.
  - The board switches to the right controller mode for each model (Switch 2: Pro Controller; Switch 1: standard).
  - Set it up in **Settings → Consoles**. Agents name a console with `console` (MCP) or `?console=` (API), and `list_consoles` lists them. A single console works exactly as before.
- **Safer offline network.** NS2Bench can no longer hand out addresses on your home network, even if a settings file goes missing. The leak watch keeps checking while the network helper is stopped, and says so.
- **Signed downloads for the board, Pico and network helper**, like app updates.
- **Fixes:**
  - A mouse button no longer stays held after the controller disconnects mid-click.
  - With the app and a browser tab both open, one no longer lets go of buttons the other holds.
  - Windows: serial input no longer stutters, and flow-control settings left by other programs are cleared.
  - A hardware video encoder that doesn't work on this computer no longer stops the picture.
  - The × on messages works again while Settings is open.
  - The shared network setup picks the right network adapter by itself.
  - Pro Controller mode no longer reports success when the board couldn't set it up.
- The controller drawing's L/ZL and R/ZR buttons are wider and sit closer to the middle.

## 0.0.16

- **Keep consoles offline on your home Wi-Fi, with no extra hardware.** New in Settings → Network: **Shared home network**.
  - Pick your computer's network adapter from a list, enter the consoles' addresses, and NS2Bench shows exactly what to type on each console.
  - Each console's gateway is its own address, so nothing leaves your network, by name or by IP address.
  - NS2Bench answers only the connection test, so consoles say they're connected. Every other name is refused, Nintendo's included, and only the consoles you list get any answer.
  - **Leak watch:** if a console is on your network but stops using NS2Bench (for example after a reset put it back on automatic settings), NS2Bench warns you.
  - Step-by-step guide with a diagram: setup guide, section D.

## 0.0.15

- **Windows: NS2Bench closing by itself.** Some people saw NS2Bench find the capture card and then close with no message.
  - It now has more room to run on Windows.
  - If it still closes, it leaves a crash file saying why, and the diagnostics report includes it. Please send us that report.
- **Updates are signed.** Every update is now signed by NS2Bench's release key, and the app installs nothing whose signature doesn't match. It also refuses an older version offered under a newer number.
- **No more stuck buttons:**
  - If the page goes quiet while you hold a button (a laptop going to sleep, Wi-Fi dropping), NS2Bench lets go within a few seconds.
  - "Release everything" also lets go of mouse buttons.
  - A test or sequence that stops partway releases what it was holding.
  - Two fingers on the same on-screen button no longer release it early.
- **Live view:**
  - Smoother and lighter: no extra work after reconnecting, and no decoding while the tab is hidden.
  - The first frame after connecting is no longer dropped.
  - Reconnecting slows down while the engine is away instead of retrying every second.
- **Sound** comes back after a dropped connection on macOS and Safari instead of staying silent.
- **Faster and steadier capture:**
  - Frames are handled with less copying and less scanning.
  - Changing video settings waits for the card to be released, so Windows no longer reports it as busy.
  - Screen-change checks are about 40% faster on 4K.
- **Reading the screen (OCR)** gives up after 30 s instead of waiting forever, and finds Tesseract on Windows even when it isn't on PATH.
- **Board (NS2Bench Bridge):**
  - Pro Controller mode stays on while the console is asleep. It no longer switches back to the standard controller, or saves that switch, without asking.
  - Restarting the Bridge no longer leaves two copies running.
  - Slow replies no longer hold up the controller.
  - The recovery script keeps going when you run it over ADB.
- **Serial and CH9329:**
  - Windows sets fast serial speeds such as 921600 properly.
  - The CH9329 pointer no longer lags behind fast mouse moves.
  - A stuck CH9329 adapter no longer freezes input.
- **Privacy:** text typed by an agent is no longer written to logs or test reports, only its length.
- **Other fixes:**
  - Adding NS2Bench to an agent no longer removes your existing setup if the add fails.
  - A failed clip no longer leaves a broken video in the list.
  - The offline network helper works on Linux with IPv6 turned off.
  - On macOS, an interrupted update no longer blocks the next one.
  - The diagnostics report no longer stalls on long program output.

## 0.0.14

- **Updates now find, download and install themselves.**
  - NS2Bench checks at start, every 6 hours, and whenever you open Settings → Updates (before, it checked once a day and the Updates page showed an old answer).
  - New versions download in the background and install when you quit NS2Bench, or right away with **Restart now**.
  - Each part can be turned off in Settings → Updates.
- **Close to the menu bar / system tray.** Closing the window keeps NS2Bench running in the menu bar (macOS) or system tray (Windows, Linux), so agents, tests and the engine keep working. The icon brings the window back and has Quit. Minimizing to the tray is a separate option (Windows, Linux). Settings → Appearance → Window. Opening NS2Bench again brings back the running window instead of starting a second copy.
- macOS install help: the README, FAQ, setup guide, website download cards and each release page explain the "Apple could not verify… is free of malware" message and how to allow NS2Bench once.
- Fixes from an audit:
  - "Restart now" no longer runs the installer twice, and checking again no longer throws away a finished download.
  - Windows asks the capture card for its exact frame rate (59.94), opens serial ports COM10 and up, and finds cards that also carry sound.
  - A card picked automatically is kept, so its sound pairs with it, and virtual cameras (OBS, webcam apps) are skipped.
  - Wake presses the power button only after 6 seconds of no signal, never during a dark loading screen.
  - Reports never include a `--token` value.
  - Opening NS2Bench a second time no longer reports that the last run "ended unexpectedly".

## 0.0.13

- **Reports that help fix problems:**
  - **Help → Save bug report** now holds everything needed in one zip:
    - the system (OS version, WebView2 on Windows, ffmpeg and the other parts NS2Bench uses);
    - the capture cards, sound devices and serial ports NS2Bench sees;
    - the check;
    - the last two days of logs, startup traces and crash reports;
    - settings with secrets removed.
  - **When the window won't open:** `ns2bench report` or `ns2bench-app report` saves the same report to Downloads.
  - **Crash files:** if NS2Bench stops unexpectedly, it saves the reason in `~/.ns2bench/logs/crash-….txt`. On Windows it also says where the file is.
  - **After an unexpected close:** the next start offers to save a report.
  - **Safe mode:** `ns2bench-app --safe` starts without capture, input or sound, for when a device makes NS2Bench crash.
  - **Help → Open logs folder** opens the logs folder.
- **Windows:**
  - when no capture card is chosen, NS2Bench uses the first one it finds instead of failing;
  - cards that don't report their sizes still appear in the Video panel;
  - ffmpeg no longer opens console windows.

## 0.0.12

- The Discord link in the app (Help and About), README and website now says **UndefinedLab Discord**, the PhantomPtr server, and uses a permanent invite.

## 0.0.11

- **Windows: capture cards show up by name.** The Video panel lists every DirectShow capture card (internal PCIe cards such as the **Elgato 4K Pro** included) with the sizes and frame rates it offers. Before, Windows showed only a raw list you couldn't pick from. Linux lists its /dev/video cards the same way.
- **Windows: cards that don't offer exactly 1080p60 start anyway.** NS2Bench asks for a size and frame rate the card offers, and if the card still refuses, uses the card's own default (as OBS does).
- **Windows: the card's sound is found by name** ("Game Capture 4K Pro" and similar), and the Video panel has a **Sound** picker on Windows and Linux.

## 0.0.10

- **Network helper (macOS):** it now takes requests only from the console's adapter. Before, it also heard other adapters' broadcasts, for example your home router's address requests, and answered them on the console network. Its answers never left the console adapter, but it shouldn't listen anywhere else. After updating, click **Settings → Install → Network helper → Update helper**.

## 0.0.9

- **Update progress:** Settings → Updates shows a progress bar (MB and percent) while an update downloads, and offers **Install and restart** when it's ready.
- **Windows:** a serial input device (Pico, CH9329) that is plugged in but never answers no longer ties up a thread for good, as on macOS and Linux.
- Waking is safer:
  - the console counts as awake only when the picture shows something (not a black or "No Signal" screen);
  - the power button is never pressed when there's no picture to judge by, or while the console's USB shows it is on;
  - one power action runs at a time.
- The saved power-button command (which may hold a webhook address) is shown only in the app window, kept private on disk, and kept out of the logs.
- HDMI-CEC finds libcec where Homebrew and the Pulse-Eight installer put it, and works with every console address.
- Fixed: the Reconnect button restarted the sound in a loop when sound was on.
- Fixed: messages in the corner showed behind the Settings window.
- Fixed: shortcuts fired while a dialog was open, and repeated while a key was held.
- Preferences: choices made in two windows no longer undo each other, a watch-only browser tab keeps its own choices, and What's new no longer comes back after it was shown.
- One-click agent setup says why it can't add NS2Bench when the engine asks for an API token, instead of adding an entry that can't connect.

## 0.0.8

- The README, FAQ and website now say it plainly: no jailbreak needed, and a jailbroken Switch 2 works too.

- **Wake the console from Sleep Mode or a crash.** Settings → Devices → **Power and wake**: HDMI-CEC through a USB-CEC adapter (nothing mechanical; the console's Match TV Power State must be on), and a power-button command for a SwitchBot-style presser, a Home Assistant webhook or a relay. **Wake the console** is on the no-picture screen, in the Ctrl+K search, in the API (`POST /api/power`), as the `power` MCP tool and as `ns2bench power wake|sleep|button`. Only you can set the command; agents can only ask for a wake or a press. Run the check says whether a way to wake is set up.

## 0.0.7

- Easier to find your way:
  - a red bar says at once when the app loses its engine, with **Reconnect now**
  - with no picture, the screen itself says why and what to check, with buttons to the Video settings and the check
  - results show as short messages in the corner (screenshot saved, clip saved, errors)
  - NS2Bench asks before anything that interrupts the console or removes something (installing on the board, flashing a Pico, installing an update, removing the helper, the command or an agent)
  - **Ctrl+K / ⌘K** searches every action and setting; **?** lists the keyboard shortcuts (F fullscreen, S screenshot, M sound, "," settings)
  - **What's new** appears once after an update, and Settings → Updates shows release notes formatted
- Settings → Devices: a **Calibrate** button (Help pointed at one that didn't exist); after Apply it says right there whether the Bridge connected and the console accepted it; a pasted `address:port` is split into the two fields; serial ports are suggested.
- Help: **Run the check** has a button next to each problem that goes where it is fixed. **Show getting started** brings the Get started card back; each of its steps is a link, with what is still wrong under it, and a fourth step to connect an agent.
- Appearance: **Reset appearance and layout**. About: copy buttons on the support addresses.
- Fixed: the page saved its preferences again every second, and a browser tab without the app's key kept retrying and filled the log with refused requests.

- **Connect an agent in one click.** Settings → API & MCP shows the MCP address and a card each for Claude Code, Codex and OpenCode: whether it has NS2Bench, an Add or Remove button, and the command to run yourself. Agents now connect to the running app by address (`http://127.0.0.1:7630/mcp`), with nothing to install or point at.
- Settings → API & MCP is split into Connect an agent, Agent tools and API, with copy buttons on every command.

## 0.0.6

- `ns2bench serve` now prints a link ending in `?ui=…`. Open that link to drive from your browser. A page opened without it can watch but not drive, so other programs on the computer can no longer pose as you. The desktop app is unchanged.
- Fixed: a serial input device (Pico, CH9329) that was plugged in but never answered slowly used up the engine's threads on macOS and Linux. The port is also set up more reliably on macOS.
- Keyboard & mouse mode: Ctrl+Alt+U gives the keyboard back to the app, so you can leave the picture without a mouse.
- Joy-Con tooltips appear in the right place at every Text size.
- More of the interface is translated: Joy-Con button names, input warnings, update status and a few short messages.

## 0.0.5

- New round buttons in the top bar: reconnect the picture, sound and status; open Updates (a dot shows when one is ready); a bell that lists recent notifications with an unread count; and the light/dark switch.
- Your choices are remembered: theme, text size, language, layout and notification settings are saved in `~/.ns2bench/ui.json`, so they are the same in the app and in a browser and survive a cleared browser.
- The version is shown under the NS2Bench name in the top bar.
- A **Thank you** button in the top bar and in Help, for anyone who wants to support NS2Bench.
- The on-screen ZL and ZR now wrap around the Joy-Con's corner with no gap, and L and R are longer.

## 0.0.4

- Fixed: with **Block agents** on, the app's own window was refused too. Switching the USB mode, changing video or input settings, saving a clip and the screen-text log now work for the person at the window while agents stay blocked.
- Fixed inputs that could stay held:
  - a keyboard key tapped very briefly
  - a key pressed together with Command on macOS
  - a mouse button held by an agent when Block agents was turned on, or held when the window closed
  - an on-screen button that was right-clicked
- Fixed: a hold or stick move sent while the Bridge was offline no longer takes effect later when it reconnects.
- Security: an agent can no longer change the Bridge address or token file, which could have sent the Bridge token to another computer. Only the person at the app window can.
- A browser tab opened next to the desktop app now says it can watch but not drive, instead of silently ignoring input.
- Fullscreen fits the screen at every Text size.
- Logs catch up after a reconnect, and the live picture keeps trying to reconnect after the engine restarts.
- Tests stop when Block agents is turned on, are limited to 500 steps and save one failure clip per run.
- Windows: installing the command line tool keeps entries like `%USERPROFILE%` in your PATH as they were, and no console windows flash up.
- Linux: a `.deb` install is told where to get the new `.deb`, instead of downloading an update it can't install. The network helper also refuses to run when any single interface has forwarding on.
- "Install command line tool" no longer replaces an `ns2bench` that something else put there.
- A Bridge board install that fails to start puts the previous version back.
- MCP: `run_test` with a file path works, and `wait_for_screen` with a screenshot also says whether the screen changed.
- The website's download buttons always point at the latest published release.

## 0.0.3

- macOS remembers Camera and Microphone permission. The app now has a fixed signature, so it asks once instead of after every update. Updating from 0.0.2 asks one last time.
- New Settings → Install tab:
  - Install the `ns2bench` command line tool, which now ships inside the app.
  - Flash a Raspberry Pi Pico with the Bridge firmware.
  - Install or update the Bridge on a Linux board over SSH.
  - Install the offline network helper as a service on macOS or Linux.
- The on-screen Switch 2 looks like the real console: one device with a bezelled screen, Joy-Con attached with coloured rails, and shoulder buttons on the top edge.
- Settings has a sidebar, and a new Appearance section. It has theme cards, a Text size setting (70–140%) and Accessibility options: Motion, Reduce transparency, High contrast and a dyslexia-friendly font.
- Logs have levels: Everything, Info, Problems and Errors. Each level has an icon, and known problems now explain what happened and what to do. Logs are also saved to `~/.ns2bench/logs` (7 days). More things are logged: API calls, refused requests, the picture stopping or running slow, sound problems, and settings changes.
- Desktop notifications: when the Bridge or the picture drops, when tests and clips finish, when an agent starts driving, and when an update is ready (Settings → Notifications).
- Agents and scripts can do more, in the API, MCP and the command line alike:
  - wait for the screen to change or settle
  - find text and where it is
  - take cropped screenshots
  - get a one-call health check with fixes
  - read events, clips, test reports and video info
  - filter logs by level
- Fixed: agents could switch the USB mode or video settings while Block agents was on. Probes now appear in the input log, and `type` no longer types at half speed.
- **Help** in the top bar: run a check of every part, read short answers to common problems, or save a bug report. The status pills now say what's wrong and what clicking them does.
- Security:
  - When the app runs its own engine, only its own window counts as the person at the bench. A script can no longer pose as the window to turn Block agents off.
  - Block agents now also stops agents from changing the input device, the console network, the screen log and clips. Typing stops mid-text when you turn it on.
  - Input token files must be `.token` files in `~/.ns2bench`, so other files can't be sent to the Bridge host.
  - On macOS, updates must be signed with NS2Bench's own certificate.
  - Weekly CodeQL and RustSec scans.
- Fixes:
  - Sound follows when you switch capture cards.
  - Clips are saved as MP4 when ffmpeg was installed with Homebrew and the app was opened from Finder.
  - The serial baud rate is now set on Windows.
  - The live view no longer smears after it falls behind.
  - The Bridge board no longer spins its CPU in Pro mode while its controller helper restarts.
  - The macOS network helper no longer writes an ever-growing output file.
- Windows on ARM: a native `win-arm64` installer and command line tool.

## 0.0.2

- **Languages:** the Network settings status (service state, interface, DHCP/DNS/connectivity
  switches, helper errors) is now translated in every language.
- **FAQ:** the answer about sleep now says, in every language, that the input board boots and
  NS2Bench reconnects by itself within about 30 seconds after you wake the console (tested).

## 0.0.1

The first public release. NS2Bench lets you see, hear and drive a Nintendo Switch 2 from
your computer, by hand or through AI agents, while the console stays offline.

- **See and hear:** live 1080p60 video and sound from an HDMI capture card, with
  screenshots, 30-second clips and on-screen text reading (OCR). On macOS it shares the
  card with OBS.
- **Drive:** keyboard, mouse or your own gamepad, sent through an input device on the
  console's USB port: a Linux USB-gadget board, a Raspberry Pi Pico, or a CH9329 module
  (keyboard and mouse only). A board can also act as a Switch 2 Pro Controller with C,
  GL and GR.
- **Agents:** an HTTP API and an MCP server with 23 tools. A manual-only switch blocks
  agent input whenever you want the controls to yourself.
- **Tests:** repeatable JSON tests with screenshots and a clip when a step fails,
  navigation routes, calibration and a doctor that says which part is broken.
- **Offline console network (optional):** local DHCP, a DNS that answers only the
  connectivity test, and no forwarding, NAT or proxy. Windows can control a Linux helper.
- **Desktop app:** for macOS, Windows and Linux, with verified updates, a getting-started
  checklist, a fullscreen toolbar, a one-click bug report, Light, Peach, Dark and OLED
  themes, and 11 interface languages.

Tested on hardware: macOS capture and a Luckfox Linux board. Not yet tested on hardware:
the Raspberry Pi Pico firmware, a real CH9329 module, and capture on Windows and Linux.
