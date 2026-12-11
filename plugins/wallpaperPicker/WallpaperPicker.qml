import QtQuick
import Quickshell
import Quickshell.Io
import qs.Common
import qs.Services

// Launcher plugin: "wp" shows the wallpapers in the current wallpaper's folder as tiles.
// Choosing one sets it through DMS, which also regenerates the color theme.
//
// The launcher creates this object on the first query and does not listen to
// itemsChanged, so the list must be available synchronously: it is kept in a cache
// file read with blockLoading, and refreshed in the background for the next query.
QtObject {
    id: root

    property var pluginService: null
    property string trigger: "wp"
    signal itemsChanged

    readonly property string cacheFile: (Quickshell.env("XDG_CACHE_HOME") || (Quickshell.env("HOME") + "/.cache")) + "/dms-toolkit/wallpapers.txt"
    readonly property string current: SessionData.wallpaperPath || ""
    property var files: []
    property real listedAt: 0

    property FileView cache: FileView {
        path: root.cacheFile
        blockLoading: true
        printErrors: false
    }

    function parse(text) {
        return (text || "").split("\n").filter(l => l.length > 0);
    }

    function refresh() {
        if (lister.running) return;
        root.listedAt = Date.now();
        lister.running = true;
    }

    property Process lister: Process {
        environment: ({ "WP_DIR": root.current ? root.current.substring(0, root.current.lastIndexOf("/")) : "", "WP_CACHE": root.cacheFile })
        command: ["sh", "-c",
            "dir=\"$WP_DIR\"; [ -d \"$dir\" ] || dir=\"$HOME/Pictures/Wallpapers\"; mkdir -p \"$(dirname \"$WP_CACHE\")\"; " +
            "find \"$dir\" -maxdepth 2 -type f \\( -iname '*.jpg' -o -iname '*.jpeg' -o -iname '*.png' -o -iname '*.webp' \\) -printf '%T@ %p\\n' " +
            "| sort -rn | cut -d' ' -f2- > \"$WP_CACHE.tmp\" && mv \"$WP_CACHE.tmp\" \"$WP_CACHE\" && cat \"$WP_CACHE\""]
        stdout: StdioCollector {
            onStreamFinished: {
                root.files = root.parse(text);
                root.itemsChanged();
            }
        }
    }

    Component.onCompleted: {
        root.files = root.parse(cache.text());
        refresh();
    }

    function baseName(p) {
        var n = p.substring(p.lastIndexOf("/") + 1);
        return n.substring(0, n.lastIndexOf(".")) || n;
    }

    function getItems(query) {
        if (Date.now() - root.listedAt > 30000) refresh();
        if (root.files.length === 0) {
            return [{
                name: "Looking for wallpapers…",
                comment: "Type a letter to refresh",
                icon: "material:hourglass_empty",
                action: "none:",
                categories: ["Wallpapers"]
            }];
        }
        var q = (query || "").trim().toLowerCase();
        return root.files
            .filter(f => !q || f.toLowerCase().indexOf(q) !== -1)
            .slice(0, 150)
            .map((f, i) => ({
                name: baseName(f) + (f === root.current ? "  ✓" : ""),
                comment: f,
                icon: "material:wallpaper",
                imageUrl: "file://" + f,
                action: "set:" + f,
                categories: ["Wallpapers"],
                _preScored: 1000 - i
            }));
    }

    function executeItem(item) {
        if (!item || !item.action || item.action.indexOf("set:") !== 0) return;
        Quickshell.execDetached(["dms", "ipc", "call", "wallpaper", "set", item.action.substring(4)]);
    }

    function getContextMenuActions(item) {
        if (!item || !item.action || item.action.indexOf("set:") !== 0) return [];
        var path = item.action.substring(4);
        return [
            { icon: "folder_open", text: "Show in folder", action: () => Quickshell.execDetached(["xdg-open", path.substring(0, path.lastIndexOf("/"))]) },
            { icon: "content_copy", text: "Copy path", action: () => Quickshell.execDetached(["dms", "cl", "copy", path]) }
        ];
    }
}
