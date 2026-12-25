# hypr-switch

CLI and GTK 4 overlay for Hyprland. Detected target version: **0.57.2**. Workspace state and actions go directly through `hyprctl`; Ryoku is not used. GTK follows the desktop palette and has no private theme picker.

## Alt+Tab session

```sh
./hypr-switch cycle   # advance selection in this monitor's MRU order; do not focus yet
./hypr-switch commit  # focus selected workspace (bind this to Alt release)
./hypr-switch cancel  # dismiss without changing focus
```

The first `cycle` shows the overlay. Repeated calls advance the selected workspace. Only `commit` changes focus. Workspace recency is recorded per monitor after commit in `${XDG_CACHE_HOME:-$HOME/.cache}/hypr-switch/workspace-mru.json`; before the history is populated, the active workspace comes first and remaining workspaces use numeric ID order. Workspaces on other monitors are excluded.

## Hyprland Lua binds

Add this to `~/.config/hypr/user.lua` and adjust the executable path if needed:

```lua
local switcher = "/home/phongha/Code/hypr-switch/hypr-switch"
local cycle = hl.dsp.exec_cmd(switcher .. " cycle")
local commit = hl.dsp.exec_cmd(switcher .. " commit")

-- Replace the exact Alt+Tab bind used by Ryoku's base configuration.
pcall(hl.unbind, "ALT + Tab")

-- Each Tab press advances the workspace preview while Alt stays held.
hl.bind("ALT + Tab", cycle, { repeating = true })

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

The first Tab press previews the most recently used other workspace on the focused monitor. Each repeated press advances to the next workspace in that monitor's MRU order; releasing Alt commits the preview. The Tab-release fallback commits only after both Alt keys are up, covering keyboards that report the releases in the opposite order. If both release handlers run, `commit` is safe to repeat: after the first call removes the session, the next call does nothing.

Reload with `ryoku wm act config.reload`. The GTK overlay does not capture Alt/Tab; Hyprland owns key events and sends CLI actions. To install this in the live config, first check ownership with `ryoku owner ~/.config/hypr/user.lua`, append the Lua block there, validate with `luac -p ~/.config/hypr/user.lua`, then reload.

## Other commands

```sh
./hypr-switch next
./hypr-switch previous
./hypr-switch cleanup                 # report only
./hypr-switch cleanup --compact       # print positive-ID mapping only
HYPR_SWITCH_CONFIRM=yes ./hypr-switch cleanup --compact --apply
```

`next`/`previous`, picker selection, and compact-ID changes use Hyprland 0.57 Lua dispatch expressions through `hyprctl dispatch`. Cleanup changes numeric IDs only, never moves workspaces between monitors, and applies from larger IDs down to smaller IDs. Review its plan before opting into `--apply`.
