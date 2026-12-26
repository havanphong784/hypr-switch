# hypr-switch

Hyprland window switcher with a Quickshell overlay. The QML frontend uses Ryogami’s own `CardField` renderer, slice shaders and `CardOverlay` captions. Window selection stays in hypr-switch.

## Build the QML frontend

On Ryoku, install Quickshell, Ryogami, the Ryoku QML modules, Qt 6 Quick development files, pkg-config and a C++20 compiler. From the repository root run

```sh
./qml/build.sh
```

The launcher automatically prefers the compiled module in `target/qml/WindowSource`. It falls back to GTK when the module, Quickshell or Ryogami is absent. Rebuild after updating Ryogami. The bridge uses the private [CardSource interface at 5c8db9c](https://github.com/Ryoku-dev/ryoku/blob/5c8db9c/ryoku/shell/ryogami/picker/src/scene/cardsource.h). Check for interface changes before upgrading. The QML integration is GPL-3.0-or-later, see [NOTICE](qml/NOTICE) and [LICENSE](qml/LICENSE).

The overlay uses the selected monitor’s layer-shell overlay plane and releases keyboard and pointer input before folding away. Quickshell collects per-window thumbnails and refreshes the selected preview. The renderer reads images from a private temporary directory in `XDG_RUNTIME_DIR`, removed on normal exit. If the compositor cannot capture a window, its application name and icon remain visible.

## Alt+Tab session

```sh
./hypr-switch cycle   # advance selection in this monitor's MRU order; do not focus yet
./hypr-switch cycle --reverse  # step backwards
./hypr-switch commit  # focus selected window (bind this to Alt release)
./hypr-switch cancel  # dismiss without changing focus
```

The switcher lists windows on the focused monitor in recent focus order, including windows on the same workspace. The carousel centers the selection and wraps without pagination. While the overlay has keyboard focus, use the arrow keys to move, Enter to select, or Escape to cancel. Click a preview to select it immediately. The Python fallback displays application names in place of live previews.

## Hyprland Lua binds

Add this to `~/.config/hypr/user.lua` and adjust the executable path if needed:

```lua
local switcher = "/home/phongha/Code/hypr-switch/hypr-switch"
local cycle = hl.dsp.exec_cmd(switcher .. " cycle")
local commit = hl.dsp.exec_cmd(switcher .. " commit")

-- Replace the exact Alt+Tab bind used by Ryoku's base configuration.
pcall(hl.unbind, "ALT + Tab")

-- Each Tab press advances the window selection while Alt stays held.
hl.bind("ALT + Tab", cycle, { repeating = true })
hl.bind("ALT + SHIFT + Tab", hl.dsp.exec_cmd(switcher .. " cycle --reverse"), { repeating = true })

-- Commit on either Alt key release. Match the keysym regardless of the
-- modifier mask, and let the release pass through to the focused app.
for _, key in ipairs({ "Alt_L", "Alt_R" }) do
  hl.bind(key, commit, {
    release = true,
    transparent = true,
    non_consuming = true,
    ignore_mods = true,
  })
end

-- Hyprshell also watches Tab release: some keyboards report Alt-up before
-- Tab-up. Commit only when neither Alt key is still held.
hl.bind("Tab", function()
  if not hl.is_key_down("Alt_L") and not hl.is_key_down("Alt_R") then
    hl.dispatch(commit)
  end
end, {
  release = true,
  transparent = true,
  non_consuming = true,
  ignore_mods = true,
})
```

Alt+Tab starts on the previous window. Alt+Shift+Tab starts at the other end. Release Alt to switch. The Tab-release fallback commits only after both Alt keys are up, covering keyboards that report the releases in the opposite order. If both release handlers run, `commit` is safe to repeat: after the first call removes the session, the next call does nothing.

Reload with `ryoku wm act config.reload`. Hyprland starts the session. The QML overlay handles navigation and Alt release while it holds exclusive keyboard focus. The CLI release binding also covers quick taps before the overlay maps. To install this in the live config, first check ownership with `ryoku owner ~/.config/hypr/user.lua`, append the Lua block there, validate with `luac -p ~/.config/hypr/user.lua`, then reload.

## Other commands

```sh
./hypr-switch next
./hypr-switch previous
./hypr-switch cleanup                 # report only
./hypr-switch cleanup --compact       # print positive-ID mapping only
HYPR_SWITCH_CONFIRM=yes ./hypr-switch cleanup --compact --apply
```

`next`/`previous`, picker selection, and compact-ID changes use Hyprland 0.57 Lua dispatch expressions through `hyprctl dispatch`. Cleanup changes numeric IDs only, never moves workspaces between monitors, and applies from larger IDs down to smaller IDs. Review its plan before opting into `--apply`.
