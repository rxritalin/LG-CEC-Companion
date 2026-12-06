# LG-CEC-Companion

A cross-platform desktop utility (**Windows**, **Linux**, and **macOS**) that synchronizes your computer's power and display state with an **HDTV** over **HDMI-CEC** using an **SMLIGHT SLWF-08** ESP8266 controller.

For those that use an HDTV as a computer monitor, this allows for standard monitor like control of the HDTV's power state. 
For uses of LG TV's this allows you to cut off LG's invasive snooping by completely disconnecting the TV from your network while still being able to control the TVs power state. This is accomplished by moving control from LG's built-in network API to an external HDMI-CEC dongle, you can **completely disconnect your LG TV from Wi-Fi and Ethernet** while keeping automatic PC wake/sleep behavior and OLED-safe standby (allowing pixel-refresh cycles to run normally).

---

## Attribution & Inspiration

This project is heavily inspired by **[LGTVCompanion](https://github.com/JPersson77/LGTVCompanion)** by **JPersson77**.  
LGTVCompanion pioneered seamless Windows power/display synchronization and OLED-friendly standby management for LG TVs used as desktop monitors. **LG-CEC-Companion** adapts that core workflow to communicate over HDMI-CEC via an ESPHome-powered SLWF-08 instead of webOS over the network.

---

## Features

- **Automatic TV Power Sync:**
  - Wakes your TV when your PC boots, resumes from sleep, or wakes its display.
  - Puts your TV into proper **OLED Standby** (`0x36`) when Windows/Linux/macOS turns off the display, sleeps, or shuts down.
  - Optional session lock/unlock and custom idle timeout triggers.
- **Built-in USB Stick Flasher:**
  - Plug the SLWF-08 into your computer via USB-C, enter your Wi-Fi details in the **Setup & Flash Stick** tab, and program it in one click—no terminal or Home Assistant required.
- **Optional Home Assistant Support:**
  - The SLWF-08 firmware also exposes ESPHome's native API, so Home Assistant can auto-discover the TV for bonus automations while your PC still controls the TV directly over LAN HTTP.

---

## Quick Start

### 1. Hardware & TV Preparation
1. Enable **SIMPLINK (HDMI-CEC)** on your LG TV:  
   **Settings → All Settings → General → External Devices → HDMI Settings → SIMPLINK (HDMI-CEC) → ON**
   **The app utilizes standard HDMI-CEC specification opcodes, and should function on all CEC enabled TVs. Just ensure that CEC is enabled on your device.**
2. Disconnect your LG TV from Wi-Fi and unplug Ethernet. (Optional)

### 2. Program Your SLWF-08
1. Plug the **SLWF-08** into your computer via USB-C.
2. Open **LG-CEC-Companion** and go to the **Setup & Flash Stick** tab.
3. Select the detected USB serial port, enter your **2.4 GHz Wi-Fi name and password**, choose which HDMI port your PC/TV uses, and click **Program SLWF-08**.

  - *The app is designed to automatically put your device in to Flash Boot Mode, but if you receive an error communicating with the SLWF-08, you might need to do the following: **Unplug the device's USB → Hold the FLH button on the device → Plug in the USB → Release the FLH button 1~2 seconds after reconnecting → Click the Program button again.***

### 3. Connect to Your LG TV
1. Unplug the SLWF-08 from your computer and plug it into an HDMI port on your LG TV.
2. Power the SLWF-08's USB-C port using an **external 5V USB wall charger** *(For LG OLED TV's do not use the TV's USB port, LG OLEDs cut USB power in standby and will prevent wake commands)*.
3. Use **Test Connection** in the **SLWF-08 Connection** tab to verify communication.
