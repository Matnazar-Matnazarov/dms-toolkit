import QtQuick
import Quickshell
import Quickshell.Io
import qs.Services

// Launcher plugin: type ">" then search. Recently used actions come first.
// Web apps: "> app <Name> <url>" installs one; installed ones can be opened or removed.
QtObject {
    id: root

    property var pluginService: null
    property string trigger: ">"
    signal itemsChanged

    readonly property string bin: (Quickshell.env("HOME") || "") + "/.local/bin/"
    property var recent: []
    property var webapps: []   // [{ id, name, url }]

    function dms(args) { return ["dms", "ipc", "call"].concat(args); }
    function sh(script) { return ["sh", "-c", script]; }
    function notifyDone(title, cmd) {
        // Runs cmd and reports its last line as a notification.
        return sh(cmd + " 2>&1 | tail -n 3 | { r=$(cat); notify-send -a Actions '" + title + "' \"$r\"; }");
    }

    readonly property var actions: [
        { id: "focus-25", name: "Focus for 25 minutes", icon: "timer", keys: "pomodoro dnd do not disturb", cmd: [bin + "dms-focus", "on", "25"] },
        { id: "focus-50", name: "Focus for 50 minutes", icon: "timer", keys: "deep work dnd do not disturb", cmd: [bin + "dms-focus", "on", "50"] },
        { id: "focus-open", name: "Focus until I stop it", icon: "do_not_disturb_on", keys: "dnd do not disturb", cmd: [bin + "dms-focus", "on", "0"] },
        { id: "focus-off", name: "End focus", icon: "do_not_disturb_off", keys: "dnd notifications back", cmd: [bin + "dms-focus", "off"] },
        { id: "dnd", name: "Toggle do not disturb", icon: "notifications_paused", keys: "dnd notifications", cmd: dms(["notifications", "toggleDoNotDisturb"]) },
        { id: "notif-clear", name: "Clear all notifications", icon: "clear_all", keys: "notifications", cmd: dms(["notifications", "clearAll"]) },

        { id: "clean-safe", name: "Free disk space (safe caches)", icon: "cleaning_services", keys: "disk clean cache storage full", cmd: notifyDone("Disk cleanup", bin + "dms-clean clean --safe") },
        { id: "disk", name: "Disk usage and cleanup…", icon: "hard_drive", keys: "storage space guardian", cmd: dms(["widget", "toggle", "diskGuardian"]) },
        { id: "docker-build", name: "Docker: remove build cache", icon: "deployed_code", keys: "docker prune clean disk", cmd: notifyDone("Docker", bin + "dms-clean clean docker-build") },
        { id: "net", name: "Network usage and apps…", icon: "speed", keys: "data traffic bandwidth internet", cmd: dms(["widget", "toggle", "networkIndicator"]) },
        { id: "warp-on", name: "WARP: connect", icon: "vpn_lock", keys: "vpn cloudflare", cmd: notifyDone("WARP", "warp-cli connect") },
        { id: "warp-off", name: "WARP: disconnect", icon: "vpn_key_off", keys: "vpn cloudflare", cmd: notifyDone("WARP", "warp-cli disconnect") },

        { id: "speedtest", name: "Internet speed test", icon: "network_check", keys: "bandwidth mbps ping latency", cmd: [bin + "dms-extras", "speedtest"] },
        { id: "wifi-qr", name: "Share Wi-Fi (QR code)", icon: "qr_code_2", keys: "wifi password phone guest", cmd: [bin + "dms-extras", "wifi-qr"] },
        { id: "stop-cast", name: "Stop screen sharing", icon: "stop_screen_share", keys: "screencast record privacy", cmd: [bin + "dms-extras", "stop-cast"] },

        { id: "wp-pick", name: "Choose wallpaper…", icon: "wallpaper", keys: "background theme picture", cmd: dms(["launcher", "openQuery", "wp "]) },
        { id: "wp-next", name: "Next wallpaper", icon: "skip_next", keys: "background", cmd: dms(["wallpaper", "next"]) },
        { id: "wp-prev", name: "Previous wallpaper", icon: "skip_previous", keys: "background", cmd: dms(["wallpaper", "prev"]) },
        { id: "theme", name: "Toggle dark / light theme", icon: "contrast", keys: "dark mode light mode appearance", cmd: dms(["theme", "toggle"]) },
        { id: "night", name: "Toggle night light", icon: "nightlight", keys: "blue light warm screen", cmd: dms(["night", "toggle"]) },
        { id: "inhibit", name: "Keep screen awake (toggle)", icon: "coffee", keys: "caffeine idle inhibit sleep", cmd: dms(["inhibit", "toggle"]) },

        { id: "shot", name: "Screenshot: region", icon: "screenshot_region", keys: "capture print", cmd: [bin + "dms-shot"] },
        { id: "shot-window", name: "Screenshot: window", icon: "screenshot_monitor", keys: "capture print", cmd: [bin + "dms-shot", "window"] },
        { id: "ocr", name: "Copy text from screen (OCR)", icon: "document_scanner", keys: "ocr text recognize scan", cmd: [bin + "dms-extras", "ocr"] },
        { id: "color", name: "Pick a color from the screen", icon: "colorize", keys: "eyedropper hex", cmd: dms(["color-picker", "toggle"]) },
        { id: "clipboard", name: "Clipboard history", icon: "content_paste", keys: "copy paste", cmd: dms(["clipboard", "toggle"]) },
        { id: "notepad", name: "Notepad", icon: "edit_note", keys: "notes scratch", cmd: dms(["notepad", "toggle"]) },
        { id: "keys", name: "Keyboard shortcuts", icon: "keyboard", keys: "keybinds cheatsheet hotkeys help", cmd: dms(["keybinds", "toggle", "niri"]) },
        { id: "procs", name: "Processes and resources", icon: "monitoring", keys: "task manager cpu ram kill", cmd: dms(["processlist", "toggle"]) },

        { id: "settings", name: "Settings", icon: "settings", keys: "preferences dms", cmd: dms(["settings", "toggle"]) },
        { id: "cc", name: "Control center", icon: "tune", keys: "wifi bluetooth audio", cmd: dms(["control-center", "toggle"]) },
        { id: "restart-shell", name: "Restart the shell (DMS)", icon: "restart_alt", keys: "reload bar fix", cmd: ["dms", "restart"] },
        { id: "lock", name: "Lock screen", icon: "lock", keys: "power away", cmd: dms(["lock", "lock"]) },
        { id: "suspend", name: "Suspend", icon: "bedtime", keys: "sleep power", cmd: ["systemctl", "suspend"] },
        { id: "power", name: "Power menu…", icon: "power_settings_new", keys: "shutdown reboot restart logout", cmd: dms(["powermenu", "toggle"]) },
        { id: "webapp-help", name: "Install a website as an app", icon: "add_to_home_screen", keys: "webapp web app pwa", hint: "Type: > app <Name> <url>", cmd: [] }
    ]

    // ── Recently used ──
    function remember(id) {
        var r = root.recent.filter(x => x !== id);
        r.unshift(id);
        root.recent = r.slice(0, 8);
        if (pluginService) pluginService.savePluginState("dmsActions", "recent", root.recent);
    }

    Component.onCompleted: {
        if (pluginService) root.recent = pluginService.loadPluginState("dmsActions", "recent", []) || [];
        root.webapps = root.parseWebapps(webappFile.text());
        listWebapps.running = true;
    }

    // ── Installed web apps ──
    // The launcher does not listen to itemsChanged, so the list is read synchronously
    // from a cache that the background refresh keeps current.
    readonly property string webappCache: (Quickshell.env("XDG_CACHE_HOME") || (Quickshell.env("HOME") + "/.cache")) + "/dms-toolkit/webapps.txt"
    property FileView webappFile: FileView {
        path: root.webappCache
        blockLoading: true
        printErrors: false
    }

    function parseWebapps(text) {
        return (text || "").split("\n").filter(l => l.trim()).map(l => {
            var parts = l.trim().split(/\s{2,}/);
            return { id: parts[0], name: parts[1] || parts[0], url: parts[2] || "" };
        });
    }

    property Process listWebapps: Process {
        environment: ({ "WA_CACHE": root.webappCache, "WA_BIN": root.bin + "dms-webapp" })
        command: ["sh", "-c", "mkdir -p \"$(dirname \"$WA_CACHE\")\"; \"$WA_BIN\" list > \"$WA_CACHE.tmp\" && mv \"$WA_CACHE.tmp\" \"$WA_CACHE\"; cat \"$WA_CACHE\""]
        stdout: StdioCollector {
            onStreamFinished: {
                root.webapps = root.parseWebapps(text);
                root.itemsChanged();
            }
        }
    }

    function score(hay, tokens, full) {
        var s = 0;
        for (var i = 0; i < tokens.length; i++) {
            var at = hay.indexOf(tokens[i]);
            if (at === -1) return 0;
            s += at === 0 ? 30 : (hay.charAt(at - 1) === " " ? 20 : 5);
        }
        return s + (hay.indexOf(full) === 0 ? 50 : 0);
    }

    function toItem(a, extra) {
        return {
            name: a.name,
            comment: a.hint || a.comment || "",
            icon: "material:" + a.icon,
            action: "act:" + a.id,
            categories: ["Actions"],
            _preScored: extra
        };
    }

    function getItems(query) {
        var q = (query || "").trim();
        var lower = q.toLowerCase();

        // "> app <Name> <url>": offer to install
        var m = q.match(/^(?:app|webapp)\s+(.+?)\s+(\S+\.\S+)$/i);
        if (m) {
            return [{
                name: "Install “" + m[1] + "” as an app",
                comment: m[2],
                icon: "material:add_to_home_screen",
                action: "webapp-add:" + JSON.stringify([m[1], m[2]]),
                categories: ["Actions"]
            }];
        }

        var all = root.actions.slice();
        root.webapps.forEach(w => {
            all.push({ id: "wa-open:" + w.id, name: w.name, comment: "Web app · " + w.url, icon: "public", keys: "webapp web app " + w.url, cmd: ["gtk-launch", "webapp-" + w.id] });
            all.push({ id: "wa-rm:" + w.id, name: "Remove web app: " + w.name, comment: w.url, icon: "delete", keys: "webapp uninstall", cmd: [root.bin + "dms-webapp", "remove", w.id] });
        });
        root._index = {};
        all.forEach(a => root._index[a.id] = a);

        if (!lower) {
            // Recent first, then the rest in their natural order
            var rec = root.recent.map(id => root._index[id]).filter(a => a);
            var rest = all.filter(a => root.recent.indexOf(a.id) === -1 && a.id.indexOf("wa-rm:") !== 0);
            return rec.concat(rest).map((a, i) => root.toItem(a, 1000 - i));
        }
        var tokens = lower.split(/\s+/);
        var scored = [];
        all.forEach(a => {
            var s = root.score((a.name + " " + (a.keys || "")).toLowerCase(), tokens, lower);
            if (s > 0) {
                var r = root.recent.indexOf(a.id);
                scored.push({ a: a, s: s + (r === -1 ? 0 : 40 - r * 4) });
            }
        });
        scored.sort((x, y) => y.s - x.s);
        return scored.slice(0, 30).map(x => root.toItem(x.a, x.s));
    }

    property var _index: ({})

    function executeItem(item) {
        if (!item || !item.action) return;
        if (item.action.indexOf("webapp-add:") === 0) {
            var args = JSON.parse(item.action.substring(11));
            Quickshell.execDetached(root.notifyDone("Web app", "'" + root.bin + "dms-webapp' add " + root.shellQuote(args[0]) + " " + root.shellQuote(args[1])));
            refreshLater.restart();
            return;
        }
        var id = item.action.substring(4);
        var a = root._index[id];
        if (!a || !a.cmd || a.cmd.length === 0) return;
        root.remember(id);
        Quickshell.execDetached(a.cmd);
        if (id.indexOf("wa-rm:") === 0) refreshLater.restart();
    }

    function shellQuote(s) { return "'" + String(s).replace(/'/g, "'\\''") + "'"; }

    property Timer refreshLater: Timer {
        interval: 4000
        onTriggered: root.listWebapps.running = true
    }
}
