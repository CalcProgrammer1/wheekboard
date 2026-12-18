*🐹 wheekboard 🐹* - a Wayland on-screen keyboard
========================================

*Wheekboard* is an on-screen keyboard for Wayland, primarily designed for smartphones, tablets, handhelds, and other devices with touchscreens.

As it is a fork of squeekboard, it still squeaks because some Rust got inside, but it's a different kind of squeak.

Wheekboard is focused on expanding squeekboard's capabilities.  It aims to work across all Wayland environments, not just Phosh.  It is mainly being optimized to work on KDE Plasma Wayland.  I'd like it to be a viable input method for devices running SteamOS and SteamOS-like distros, as KDE's included OSK is very limited.  Wheekboard allows all modifiers and functional keys, and being build on top of squeekboard, supports custom layouts defined in yaml files.

This project has been developed with the assistance of free AI tools (primarily beam-free and laguna-s-2.1-free).  I'm not well versed in Rust but Squeekboard
was my favorite OSK in Linux and it's been sitting relatively abandoned for a while.  I'd rather put free AI tools to work to get what I want than live with
Squeekboard's flaws.  After each round of AI changes I've gone through manually and cleaned up unnecessary changes and done a sanity check.

Features
--------

### Existing Squeekboard Features

- GTK3
- Custom keyboard layouts defined in yaml
- Input purpose dependent keyboard layouts
- DBus interface to show and hide
- Use Wayland input method protocol to submit text
- Use Wayland virtual keyboard protocol

### New Wheekboard Features

- Split input event backend into an abstraction layer with the following backends
  - Wayland input-method-v2 (existing Squeekboard backend)
  - Wayland input-method-v1
  - UInput
- Proper Wayland fractional scaling support
- Cleaner scaling settings, based on percentage of screen height
- Allow custom filenames for .yaml layouts rather than just the existing layout names
- Settings window
- Tray icon for toggling keyboard and accessing settings while hidden

Creating layouts
-------------------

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

### What the compositor has to support

A compatible compositor has to support the protocols:

- layer-shell
- virtual-keyboard-v1

It's strongly recommended to support:

- input-method-v2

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
