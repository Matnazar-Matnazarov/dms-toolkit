# dms-toolkit

<p align="center"><img src="docs/disk-guardian.png" width="380" alt="Disk Guardian panel with free space per disk and one-click safe cleaning"></p>

Small, fast tools and plugins for a [DankMaterialShell](https://github.com/AvengeMedia/DankMaterialShell) desktop on niri. Rust for the work and QML for the UI. Each tool is a few hundred KB, uses no daemon unless it says so, and takes nothing extra from the shell.

| Part | What it does |
|------|--------------|
| `dms-clean` | Finds reclaimable space (language caches, Docker leftovers, old packages, journal, trash) and frees it. Cache targets are marked *safe*; targets that hold *your data* (trash, stopped containers) only run when named. |
| **Disk Guardian** plugin | Disk usage in the bar, amber at 90% and red at 95%, with one notification per level per day. The popout frees space in one click or per item. |
| `dms-webapp` | Installs websites as desktop apps (frameless Chromium window, own icon, own window class). The icon comes from the site itself, so no third-party icon service is used. |
| `dms-focus` | Focus sessions: do-not-disturb, distracting apps parked on an empty workspace, automatic end, windows returned. |
| **Actions** launcher plugin | Type `>` in the launcher: focus, cleanup, web apps, wallpaper, theme, night light, WARP, screenshots, power… one search, recently used first. `> app <Name> <url>` installs a web app. |
| **Wallpaper Picker** launcher plugin | Type `wp`: a grid of wallpaper previews; picking one also recolors the theme. |
| `dms-extras` | Wi-Fi QR code for phones, internet speed test, text from the screen (OCR, needs `tesseract`), stop screen sharing. All reachable from the Actions launcher. |
| **Wallpapers** dash tab | The dash wallpaper grid split into sections, one folder each (for example *Wallpapers* and *Rose*). It reuses the stock grid, so keys, paging, search and sorting behave as before. Switch sections with the chips or Ctrl+←/→. Configure sections in the plugin settings. |
| `dms-shot` | Screenshot through DMS with a notification whose Open, Folder and Delete actions work (needs `jq`). |
| `dms-wallfit` | Fits photos to the screen: wide ones are cropped, tall ones sit whole on a blurred copy of themselves. Subjects are never altered. `dms-wallfit -o ~/Pictures/Rose *.jpg` |
| `dms-doctor` | Health report: shell memory and its growth per hour, Quickshell/Qt build match, failed services, disks, daemons, pending updates. A timer records shell memory every 10 minutes. |

Network speed, history, per-app traffic and the data-saver hooks live in the companion plugin [dms-netmon](https://github.com/Matnazar-Matnazarov/dms-netmon) (with its `dms-netd` daemon).

## Install

```bash
git clone https://github.com/Matnazar-Matnazarov/dms-toolkit.git
cd dms-toolkit && ./install.sh
```

Then add **Disk Guardian** to the bar in DMS Settings → Widgets.

## Use

```bash
dms-clean scan --human            # what can be freed
dms-clean clean --safe            # free every safe cache (no password)
dms-clean clean pacman journal    # these ask for your password (pkexec)

dms-webapp add ChatGPT chatgpt.com
dms-webapp list
dms-webapp remove chatgpt

dms-focus on 50                   # or: off, toggle, status
dms-doctor                        # health report
```

`dms-focus` config, optional, `~/.config/dms-toolkit/focus.json`:

```json
{ "minutes": 50, "park": ["org.telegram.desktop", "discord"] }
```

## Quickshell built against an older Qt

When Arch updates Qt before Quickshell is rebuilt, the shell logs a warning and may crash; `dms-doctor` reports it. Rebuild Quickshell locally:

```bash
pkgctl repo clone --protocol=https quickshell && cd quickshell
makepkg -si
```

## License

MIT

## Companion plugins

Separate repos, each installable on its own:

| Repo | What |
|---|---|
| [dms-warp](https://github.com/Matnazar-Matnazarov/dms-warp) | Cloudflare WARP: live status, modes, Families filter |
| [dms-sysmon](https://github.com/Matnazar-Matnazarov/dms-sysmon) | CPU, temperature, RAM, GPU pill with graphs and top processes |
| [dms-docker](https://github.com/Matnazar-Matnazarov/dms-docker) | Containers and compose projects over the engine socket (Rust helper) |
| [dms-claude-usage](https://github.com/Matnazar-Matnazarov/dms-claude-usage) | Claude Code plan limits, pace and token cost (Rust helper) |
| [dms-netmon](https://github.com/Matnazar-Matnazarov/dms-netmon) | Network speed and daily traffic with the `dms-netd` daemon |
