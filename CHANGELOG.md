# Changelog

## v0.1.0-beta.9 (2026-12-16)
- **Windows Lock-to-Display-Sleep Sync:** Added optional **"Put Windows displays to sleep when Session is Locked (2s delay)"** setting in **Power & Triggers** (`SC_MONITORPOWER = 2` from the user-session Tray app, even when `LGCECCompanionService` is running) so locking Windows puts all displays into official `DisplayOff` state and moving the mouse/tapping a key reliably triggers `DisplayOn` to wake the TV.

## v0.1.0-beta.8 (2026-12-16)
- **Windows Service Display Wake Hardening:** Registered both `GUID_CONSOLE_DISPLAY_STATE` and `GUID_MONITOR_POWER_ON` in `LGCECCompanionService`, added automatic 1.5s retry on Wake network errors (for PC resume), and added service diagnostic logging (`C:\ProgramData\LG-CEC-Companion\service.log`).
- **Linux `systemd` System Service:** Added `lg-cec-companion.service` (`src/platform/linux_service.rs`) with one-click **Install & Start Service** / **Uninstall Service** in **Power & Triggers** (via `pkexec`), supporting both `.deb` (`/usr/bin/lg-cec-companion`) and `.AppImage` (Arch, Fedora, Ubuntu, Zorin OS) for pre-login cold-boot wake, suspend/resume, and shutdown.
- **Linux Lock-Screen Display Wake (DPMS):** Added `org.gnome.Mutter.DisplayConfig` (`PowerSaveMode`) monitoring in `src/platform/linux.rs` so moving the mouse or tapping a key on the Lock Screen wakes the TV immediately before unlocking, plus `org.freedesktop.ScreenSaver` for KDE/XFCE/Cinnamon distros.

## v0.1.0-beta.7 (2026-12-16)
- **Multi-Stick Support (`esp-cec-######.local` & Auto-IP):** Renamed firmware hostname to `esp-cec` with `name_add_mac_suffix: true` so every SLWF-08 gets a unique mDNS hostname (`esp-cec-######.local`) and unique Home Assistant device identity.
- **Auto-Detect Stick IP via Improv:** Parsed the stick's exact IP address from the Improv Wi-Fi `RPC_RESULT` response (`improv.rs`) and automatically saved that stick's IP in `SLWF-08 Host / IP` after flashing (`ui.rs`) so multiple PCs/TVs never collide.
- **Linux `.deb` & `.AppImage` Self-Updater Fix:** Downloads updates to `/tmp` instead of `/usr/bin` and uses `pkexec dpkg -i` when installed via `.deb` (avoiding `Permission denied` on `/usr/bin/lg-cec-companion`).

## v0.1.0-beta.6 (2026-12-15)
- **Linux USB Serial Permissions:** Added `udev` rules (`assets/99-slwf08-usb.rules`) and `debian/postinst` to the `.deb` package so CH340/CH9102/CP210x/FTDI USB serial ports work without `dialout` group setup, plus a **Fix USB Permission** (`pkexec chmod 0666`) button in **Setup & Flash Stick** for `.AppImage` users.

## v0.1.0-beta.5 (2026-12-15)
- **Linux `.deb` & `.AppImage` Releases:** Added `cargo-deb` packaging (`LG-CEC-Companion-Linux-x86_64.deb` for Zorin OS/Ubuntu/Debian) and universal `.AppImage` packaging (`LG-CEC-Companion-Linux-x86_64.AppImage`), plus `.desktop` launcher (`assets/lg-cec-companion.desktop`).
- **Linux `glibc` & GTK Tray Fixes:** Switched the Linux CI build to `ubuntu-22.04` (`glibc 2.35` compatibility for Zorin OS 17), added `gtk::init()` in `tray.rs`, and pumped GTK events in `ui.rs` so the system tray works properly on Linux.

## v0.1.0-beta.4 (2026-12-06)
- **Windows Service Display Wake Fix:** Registered `GUID_CONSOLE_DISPLAY_STATE` via `RegisterPowerSettingNotification(..., DEVICE_NOTIFY_SERVICE_HANDLE)` inside `LGCECCompanionService` so the service reliably receives Windows monitor sleep/wake events.
- **Shared Config Permissions:** Granted `Users` Modify permissions on `C:\ProgramData\LG-CEC-Companion` during service installation so non-admin GUI saves always sync to the service config.
- **Reliable Wake & Fallback:** Always send CEC Wake on `DisplayOn` / `Resume` events (avoiding skipped wakes from stale sensor state), and fall back to the GUI/tray power listener if the Windows Service is stopped.

## v0.1.0-beta.3 (2026-12-06)
- **In-App OTA Firmware Updater:** Added **Update Stick Firmware (OTA)** in the **SLWF-08 Connection** tab to upload the embedded universal firmware directly to the SLWF-08 over Wi-Fi (`POST /update`), plus **Export Firmware (.bin)** to save `slwf-08-universal.bin` to `Downloads`.

## v0.1.0-beta.2 (2026-12-06)
- **Native Windows Service Installer:** Replaced `sc.exe` subprocesses with native Win32 `ServiceManager` APIs (`CreateServiceW` / `StartServiceW` / `DeleteService`) so installing `LGCECCompanionService` works reliably from any folder with zero console window flashes.
- **First-Launch Install / Portable Prompt:** Added an installer prompt on first launch from a download/temporary folder (`installer.rs`) suggesting `%LOCALAPPDATA%\Programs\LG-CEC-Companion\`, clearing the Windows Mark of the Web, and creating a Start Menu shortcut (or allowing portable mode).
- **In-App Self-Updater:** Added GitHub Releases update checking and one-click self-update (`updater.rs`) in **Power & Triggers**, automatically stopping/restarting `LGCECCompanionService` if installed.
- **Custom App & Tray Icon:** Added a custom monitor icon with stacked `ESP` / `CEC` text (`assets/icon.ico`, `assets/icon_32.rgba`) embedded in the Windows `.exe`, window titlebar, Start Menu shortcut, and system tray.

## v0.1.0-beta.1 (2026-12-06)
- **Rust Rewrite:** Rebuilt the desktop companion app in Rust (`eframe`/`egui` + `tray-icon`), producing a single ~7.7 MB standalone executable with no Python runtime dependency.
- **Embedded ESP8266 Flasher & Improv Wi-Fi:** Added a pure-Rust ESP8266 ROM bootloader flasher (`esp8266_flash.rs`), embedded `slwf-08-universal.bin` at compile time (`build.rs`), and fixed Improv Wi-Fi Serial packet framing (`improv.rs`).
- **Windows Service (Pre-Login Wake):** Added `LGCECCompanionService` (`--service`, `--install-service`, `--uninstall-service`) with shared `ProgramData` config so the TV wakes at the Windows Login Screen before any user logs in.
- **ESPHome 2026 Compatibility:** Updated `esphome_client.rs` and `config.rs` to use URL-encoded entity names (`LG TV Power`, `TV Power On`, `TV Standby`, `TV Input HDMI 1-4`).
- **Expanded HDMI-CEC Remote & Home Assistant Controls:** Added Volume Up/Down/Mute, Back, Select/OK, D-Pad (Up/Down/Left/Right), Menu/Settings, TV Input Select, Info, Channel Up/Down/Previous, Number Keys 0–9, Media Playback (Play/Pause/Stop/Rewind/FF/Next/Prev), Color buttons, Broadcast Standby All, **5 persistent Favorite Channel slots**, and Home Assistant `api` actions (`tune_channel`, `send_cec_key`, `send_raw_cec`)—keeping ESP8266 usage at 40.9% RAM / 41.3% Flash.
- **UI & Tray Fixes:** Fixed system tray menu handling on a dedicated background thread, added Win32 window restore (`ShowWindow`/`SetForegroundWindow`), and fixed UI freezing in the **Power & Triggers** tab by querying service status asynchronously via native Win32 SCM APIs.
