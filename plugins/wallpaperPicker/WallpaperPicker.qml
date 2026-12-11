import QtQuick
import Quickshell
import Quickshell.Io
import qs.Services

// Launcher plugin: "wp" shows the wallpapers next to the current one as tiles.
// Choosing one sets it through DMS, which also regenerates the color theme.
QtObject {
    id: root

    property var pluginService: null
    property string trigger: "wp"
    signal itemsChanged

    property var files: []
    property string current: ""
    property real listedAt: 0

    function refresh() {
        if (!lister.running) lister.running = true;
    }

    property Process lister: Process {
        // The folder of the current wallpaper; images sorted newest first.
        command: ["sh", "-c",
            "cur=$(dms ipc call wallpaper get 2>/dev/null); dir=$(dirname \"$cur\"); " +
            "[ -d \"$dir\" ] || dir=\"$HOME/Pictures/Wallpapers\"; echo \"$cur\"; " +
            "find \"$dir\" -maxdepth 2 -type f \\( -iname '*.jpg' -o -iname '*.jpeg' -o -iname '*.png' -o -iname '*.webp' \\) -printf '%T@ %p\\n' | sort -rn | cut -d' ' -f2-"]
        stdout: StdioCollector {
            onStreamFinished: {
                var lines = text.split("\n").filter(l => l.length > 0);
                root.current = lines.length ? lines[0] : "";
                root.files = lines.slice(1);
                root.listedAt = Date.now();
                root.itemsChanged();
            }
        }
    }

    Component.onCompleted: refresh()

    function baseName(p) {
        var n = p.substring(p.lastIndexOf("/") + 1);
        return n.substring(0, n.lastIndexOf(".")) || n;
    }

    function getItems(query) {
        if (Date.now() - root.listedAt > 30000) refresh();
        var q = (query || "").trim().toLowerCase();
        return root.files
            .filter(f => !q || f.toLowerCase().indexOf(q) !== -1)
            .slice(0, 120)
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
        var path = item.action.substring(4);
        Quickshell.execDetached(["dms", "ipc", "call", "wallpaper", "set", path]);
        root.current = path;
    }

    function getContextMenuActions(item) {
        if (!item || !item.action) return [];
        var path = item.action.substring(4);
        return [
            { icon: "folder_open", text: "Show in folder", action: () => Quickshell.execDetached(["xdg-open", path.substring(0, path.lastIndexOf("/"))]) },
            { icon: "content_copy", text: "Copy path", action: () => Quickshell.execDetached(["dms", "cl", "copy", path]) }
        ];
    }
}
