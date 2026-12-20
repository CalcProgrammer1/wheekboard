*🐹 Wheekboard 🐹*
==================

Wheekboard is an on-screen keyboard for Wayland, primarily designed for smartphones, tablets, handhelds, and other devices with touchscreens.  It is a fork
of Squeekboard.  It aims to expand the capabilities that squeekboard provides to more environments and hardware devices.

The focus of Wheekboard's development has been to create a full-function on-screen keyboard for KDE Plasma, among other environments.  Squeekboard provides an
excellent starting point as it already supports custom layouts with modifiers, functional keys, and everything needed for both keyboard shortcuts and terminal
usage.  Wheekboard expands squeekboard's support to more platforms including Plasma by implementing the input_method_v1 protocol as well as uinput backends.  It
also adds two new layout overlays, Full and Full Compact, which have all of these additional keys available.  It has been designed for use on gaming handhelds
including the Steam Deck, AYN Thor, Retroid devices, and others.  On dual-screen handhelds like the Thor, Wheekboard allows pinning the keyboard to a specific
display, allowing the keyboard to always show on the bottom screen.  Wheekboard also expands the haptic support, which originally required feedbackd and was
targeted at phones and tablets only, to additionally provide a direct evdev haptics backend for gaming handhelds.  Finally, multitouch support has been improved,
allowing holding down modifiers like Shift, Ctrl, Alt while touching other keys.  Depending on backend, holding multiple keys at once is also possible.

Note: This project has been developed with the assistance of a combination of free and local AI tools.

Features
--------

### Existing Squeekboard Features

- GTK3
- Custom keyboard layouts defined in yaml
- Input purpose dependent keyboard layouts
- DBus interface to show and hide
- Use Wayland input method v2 protocol to submit text
- Use Wayland virtual keyboard protocol
- Use feedbackd for haptics

### New Wheekboard Features

- Split input event backend into an abstraction layer with the following backends
  - Wayland input-method-v2 (existing Squeekboard backend)
  - Wayland input-method-v1
  - UInput
- Proper Wayland fractional scaling support
- Cleaner scaling settings, based on percentage of screen height
- Pinning the keyboard to a specific display
- Additional Full and Full Compact layouts
- Allow custom filenames for .yaml layouts rather than just the existing layout names
- Settings window
- Tray icon for toggling keyboard and accessing settings while hidden
- Selected layout saved across sessions
- Multitouch support for holding modifiers
- Haptics support with or without feedbackd
- Optional Steam-inspired theme

Tested Devices and Operating Systems
------------------------------------

- Nura (formerly postmarketOS)
  - OnePlus 6 (Phosh)
  - OnePlus 6T (Phosh)
  - Xiaomi Pad 5 Pro (KDE Plasma)
- ArmadaOS
  - AYN Thor (KDE Plasma)
  - Retroid Pocket Nova (KDE Plasma)
- SteamOS
  - Steam Deck OLED (KDE Plasma)

Available Packages
------------------

Wheekboard build are available for the following platforms:

- AppImage
  - Universal support, good for immutable distributions
  - Tested on SteamOS and ArmadaOS
- Debian
- Fedora
  - Tested on ArmadaOS with rpm-ostree
- Alpine
  - Tested on Nura (formerly postmarketOS)

Creating Layouts
----------------

If you want to work on layouts, check out the [guide](doc/tutorial.md).

Building
--------

### Dependencies

See `.gitlab-ci.yml` or run `apt-get build-dep .`

### Build from git repo

```sh
$ git clone https://gitlab.com/CalcProgrammer1/wheekboard.git
$ cd wheekboard
$ mkdir _build
$ meson setup _build/
$ cd _build
$ ninja
```

To run tests use `ninja test`. To install wheekboard run `ninja install`.

If you want to build a portable AppImage, run the `build-appimage.sh` script.

Running
-------

```sh
$ cd ../build/
$ src/wheekboard
```
Wheekboard's panel will appear whenever a compatible application requests an input method. Click a text field in any GTK application, like `python3 ./tools/entry.py`.

Wheekboard honors the gnome "screen-keyboard-enabled" setting. Either enable this through gnome-settings under accessibility or run:

```sh
$ gsettings set org.gnome.desktop.a11y.applications screen-keyboard-enabled true
```

Alternatively, force panel visibility manually with:

```sh
$ busctl call --user sm.puri.OSK0 /sm/puri/OSK0 sm.puri.OSK0 SetVisible b true
```

or by using the environment-variable `WHEEKBOARD_DEBUG=force_show`.

Alternatively, pass `--force-show` (or `-f`) on the command line:

```sh
$ src/wheekboard --force-show
```

This is useful when no D-Bus service is available to request the keyboard, so it
starts visible instead of hidden with no way to show it.

The AppImage can be run with the `--setup` argument to register Wheekboard desktop entries, including as an option in the KDE Virtual Keyboards list.

Settings
--------

You can set the height of the keyboard panel as a percentage of the screen height:

```sh
$ gsettings set com.gitlab.CalcProgrammer1.Wheekboard scale-in-horizontal-screen-orientation 50
$ gsettings set com.gitlab.CalcProgrammer1.Wheekboard scale-in-vertical-screen-orientation 50
```
and whether layouts will stretch to fit the panel with:

```sh
$ gsettings set com.gitlab.CalcProgrammer1.Wheekboard layout-shape-changes-to-fit-panel true
$ gsettings set com.gitlab.CalcProgrammer1.Wheekboard layout-shape-changes-to-fit-panel false
```

You can set a preferred display for the keyboard with:

```sh
$ gsettings set com.gitlab.CalcProgrammer1.Wheekboard preferred-display "DP-1"
```

The `preferred-display` setting can be set to:
- A display name (e.g., "DP-1", "HDMI-A-0")
- A numerical index (e.g., "0", "1") referring to the position in the list of outputs

If the specified display is not found, the keyboard falls back to the default behavior.
To reset the setting to default (empty string), use:

```sh
$ gsettings reset com.gitlab.CalcProgrammer1.Wheekboard preferred-display
```

Note: If the keyboard is open when the settings are changed, the changes will not be visible until the keyboard is opened again, or the layout is changed.
While using Phosh, you can long-click/long-tap the home-bar at the bottom, to open and close the keyboard.

You can override the automatic show/hide behavior of the keyboard panel with:

```sh
$ gsettings set com.gitlab.CalcProgrammer1.Wheekboard visibility Show
$ gsettings set com.gitlab.CalcProgrammer1.Wheekboard visibility Hide
$ gsettings set com.gitlab.CalcProgrammer1.Wheekboard visibility Auto
```

`Auto` (the default) keeps the current behavior, showing the panel when an
input field requests it. `Show` forces the panel to stay visible and `Hide`
forces it to stay hidden.

By default, wheekboard will automatically open even if a physical keyboard
is detected. This is useful on devices without physical keyboards, or when
you want the virtual keyboard to appear alongside a physical keyboard.
To prevent wheekboard from opening when a physical keyboard is present,
set this to `false`:

```sh
$ gsettings set com.gitlab.CalcProgrammer1.Wheekboard ignore-physical-keyboard false
```

All of these settings are also available through the "Keyboard Settings" entry
in the keyboard's popover menu, which opens a settings dialog.

To reset all settings to default, you can use:

```sh
$ gsettings reset-recursively com.gitlab.CalcProgrammer1.Wheekboard
```
