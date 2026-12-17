# LG-CEC-Companion

A cross-platform desktop utility (**Windows**, **Linux**, and **macOS**) that synchronizes your computer's power and display state with an **HDTV** over **HDMI-CEC** using an **SMLIGHT SLWF-08** ESP8266 controller.

For those that use an HDTV as a computer monitor, this allows for standard monitor like control of the HDTV's power state. 
For uses of LG TV's this allows you to cut off LG's invasive snooping by completely disconnecting the TV from your network while still being able to control the TVs power state. This is accomplished by moving control from LG's built-in network API to an external HDMI-CEC dongle, you can **completely disconnect your LG TV from Wi-Fi and Ethernet** while keeping automatic PC wake/sleep behavior and OLED-safe standby (allowing pixel-refresh cycles to run normally).

---

## Platform Status

- **Windows:** Tested and working (includes standalone single-file `.exe`, embedded firmware flasher, System Tray, and **Windows Service** for waking the TV at the login screen).
- **Linux (Zorin OS / Ubuntu / Arch / Fedora):** Tested on Zorin OS! Packaged as **`.deb`** (1-click GUI install with automatic `udev` USB serial rules) and **`.AppImage`** (universal across distros), with **`systemd` system service** support for pre-login boot wake and GNOME `Mutter.DisplayConfig` lock-screen display wake.
- **macOS:** Implemented via `ioreg`/LaunchAgents, **not yet tested** on live hardware.

---

## Attribution & Inspiration

This project is heavily inspired by **[LGTVCompanion](https://github.com/JPersson77/LGTVCompanion)** by **JPersson77**.  
LGTVCompanion pioneered seamless Windows power/display synchronization and OLED-friendly standby management for LG TVs used as desktop monitors. **LG-CEC-Companion** adapts that core workflow to communicate over HDMI-CEC via an ESPHome-powered SLWF-08 instead of webOS over the network.

---

## Features

- **Single-File Native App (Rust):** No Python or external runtime required.
- **Windows Service (Pre-Login Boot Wake):** Install `LGCECCompanionService` from the **Power & Triggers** tab so your TV wakes up before Windows login, and handles sleep/wake/display/lock events automatically.
- **Automatic TV Power Sync:**
  - Wakes your TV when your PC boots, resumes from sleep, or wakes its display.
  - Puts your TV into proper **OLED Standby** (`0x36`) when Windows/Linux/macOS turns off the display, sleeps, or shuts down.
  - Optional session lock/unlock, custom idle timeout, and automatic HDMI input switching on wake.
- **Built-in USB Stick Flasher (Zero-Compile):**
  - Pre-compiled ESPHome firmware is embedded directly in the app. Plug the SLWF-08 into USB-C, enter your 2.4 GHz Wi-Fi details in the **Setup & Flash Stick** tab, and program it in one click via native ESP8266 flashing + Improv Wi-Fi Serial.
- **Optional Home Assistant Support:**
  - The SLWF-08 firmware also exposes ESPHome's native API, so Home Assistant can auto-discover the TV for bonus automations while your PC still controls the TV directly over LAN HTTP.
  - Includes full HDMI-CEC remote controls (Volume Up/Down/Mute, D-Pad, Select, Back, Menu/Settings, Input Select, Channel Up/Down, Number Keys 0–9, Media Playback, Color keys, Broadcast Standby), **5 configurable Favorite Channel slots**, and `tune_channel` / `send_cec_key` / `send_raw_cec` Home Assistant actions.

---

## Quick Start

### 1. Hardware & TV Preparation
1. Enable **SIMPLINK (HDMI-CEC)** on your LG TV:  
   **Settings → All Settings → General → External Devices → HDMI Settings → SIMPLINK (HDMI-CEC) → ON**
   **The app utilizes standard HDMI-CEC specification opcodes, and should function on all CEC enabled TVs. Just ensure that CEC is enabled on your device.**
2. Disconnect your LG TV from Wi-Fi and unplug Ethernet. (Optional)

### 2. Program Your SLWF-08
1. Hold the **`FLH`** button on the SLWF-08 while plugging it into your computer via USB-C, then release.
2. Open **LG-CEC-Companion** and go to the **Setup & Flash Stick** tab.
3. Click **Refresh**, select the USB serial port, enter your **2.4 GHz Wi-Fi name and password**, choose which HDMI port your PC is plugged into, and click **Program SLWF-08**.

  - *The app is designed to automatically put your device into Flash Boot Mode, but if you receive an error communicating with the SLWF-08, try: **Unplug the device's USB → Hold the `FLH` button on the device → Plug in the USB → Release the `FLH` button 1–2 seconds after reconnecting → Click Program SLWF-08 again.***

### 3. Connect to Your TV & Enable Service
1. Unplug the SLWF-08 from your computer and plug it into any HDMI port on your TV.
2. Power the SLWF-08's USB-C port using an **external 5V USB wall charger** *(For LG OLED TVs, do not use the TV's USB port, as LG OLEDs cut USB power in standby and will prevent wake commands)*.
3. In **SLWF-08 Connection**, verify the IP/hostname (`slwf-08-lg-cec.local` or static IP from your router) and click **Test Connection** → **Save Settings**.
4. *(Windows)* In **Power & Triggers**, click **Install & Start Service (Recommended)** so your TV wakes at the Windows Login Screen on boot.
