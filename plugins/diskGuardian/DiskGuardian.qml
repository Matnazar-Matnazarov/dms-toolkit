pragma ComponentBehavior: Bound
import QtQuick
import Quickshell
import Quickshell.Io
import qs.Common
import qs.Services
import qs.Widgets
import qs.Modules.Plugins
import qs.DCommon.Widgets

PluginComponent {
    id: root

    layerNamespacePlugin: "disk-guardian"
    popoutWidth: 360

    // ── Settings ──
    readonly property var barMounts: String(pluginData.mounts || "/").split(",").map(s => s.trim()).filter(s => s.length > 0)
    readonly property int warnPercent: pluginData.warnPercent || 90
    readonly property int criticalPercent: pluginData.criticalPercent || 95
    readonly property string cleanBin: (Quickshell.env("HOME") || "") + "/.local/bin/dms-clean"
    readonly property real pillTextSize: root.textSize ?? Theme.barTextSize(root.barThickness, root.barConfig?.fontScale, root.barConfig?.maximizeWidgetText)

    // ── State ──
    property var mounts: []          // [{ mount, size, used, avail, percent }] from df
    property var report: null        // dms-clean scan output
    property real reportAt: 0
    property bool scanning: false
    property string busyId: ""       // target being cleaned ("safe" = all safe targets)
    property string confirmId: ""    // data target waiting for a second click
    property string message: ""
    property string notified: ""     // "yyyy-MM-dd|/:90|/home:95" — what was already notified today

    function human(b) {
        if (b < 1024) return Math.round(b) + " B";
        var u = ["KB", "MB", "GB", "TB"];
        var v = b / 1024;
        var i = 0;
        while (v >= 1024 && i < u.length - 1) { v /= 1024; i++; }
        return (v >= 100 ? v.toFixed(0) : v.toFixed(1)) + " " + u[i];
    }

    function levelColor(p) {
        if (p >= root.criticalPercent) return Theme.error;
        if (p >= root.warnPercent) return Theme.warning;
        return Theme.surfaceText;
    }

    function mountInfo(m) {
        for (var i = 0; i < root.mounts.length; i++)
            if (root.mounts[i].mount === m) return root.mounts[i];
        return null;
    }

    function shortName(m) {
        if (m === "/") return "";
        var parts = m.split("/");
        return parts[parts.length - 1];
    }

    // ── df: cheap, runs every minute for the pill ──
    function parseDf(text) {
        var out = [];
        var lines = (text || "").split("\n");
        for (var i = 1; i < lines.length; i++) {
            var c = lines[i].trim().split(/\s+/);
            if (c.length < 3) continue;
            var used = Number(c[1]);
            var avail = Number(c[2]);
            var size = used + avail;
            if (!(size > 4 * 1024 * 1024 * 1024) || c[0].indexOf("/boot") === 0 || c[0].indexOf("/run") === 0) continue;
            out.push({ mount: c[0], size: size, used: used, avail: avail, percent: Math.round(used * 1000 / size) / 10 });
        }
        root.mounts = out;
        root.checkThresholds();
    }

    Process {
        id: dfProc
        command: ["df", "-B1", "--output=target,used,avail", "-x", "tmpfs", "-x", "devtmpfs", "-x", "efivarfs", "-x", "overlay", "-x", "squashfs"]
        stdout: StdioCollector { onStreamFinished: root.parseDf(text) }
    }

    function refreshDf() {
        if (!dfProc.running) dfProc.running = true;
    }

    Timer {
        interval: 60000
        running: true
        repeat: true
        triggeredOnStart: true
        onTriggered: root.refreshDf()
    }

    // ── Threshold notifications: once per mount, level and day ──
    function checkThresholds() {
        var today = Qt.formatDate(new Date(), "yyyy-MM-dd");
        var seen = root.notified.indexOf(today + "|") === 0 ? root.notified : today + "|";
        var changed = false;
        for (var i = 0; i < root.barMounts.length; i++) {
            var info = root.mountInfo(root.barMounts[i]);
            if (!info) continue;
            var level = info.percent >= root.criticalPercent ? root.criticalPercent : (info.percent >= root.warnPercent ? root.warnPercent : 0);
            if (level === 0) continue;
            var tag = "|" + info.mount + ":" + level;
            if (seen.indexOf(tag) !== -1 || seen.indexOf("|" + info.mount + ":" + root.criticalPercent) !== -1) continue;
            seen += tag.substring(1) + "|";
            changed = true;
            notifyProc.command = ["notify-send", "-a", "Disk Guardian", "-i", "drive-harddisk",
                "-u", level === root.criticalPercent ? "critical" : "normal",
                (info.mount === "/" ? "System disk" : info.mount) + " is " + Math.round(info.percent) + "% full",
                root.human(info.avail) + " free. Open Disk Guardian in the bar to free space."];
            notifyProc.running = true;
        }
        if (changed || seen !== root.notified) {
            root.notified = seen;
            if (pluginService) pluginService.savePluginState(pluginId, "notified", seen);
        }
    }

    Process { id: notifyProc }

    // ── dms-clean scan / clean ──
    function scan(force) {
        if (scanProc.running) return;
        if (!force && root.report && Date.now() - root.reportAt < 120000) return;
        root.scanning = true;
        scanProc.running = true;
    }

    Process {
        id: scanProc
        command: [root.cleanBin, "scan"]
        stdout: StdioCollector {
            onStreamFinished: {
                try {
                    root.report = JSON.parse(text);
                    root.reportAt = Date.now();
                } catch (e) {
                    root.message = "dms-clean is not installed: run install.sh from dms-toolkit";
                }
                root.scanning = false;
            }
        }
        onExited: (code, status) => {
            root.scanning = false;
            if (code !== 0 && !root.report) root.message = "dms-clean is not installed: run install.sh from dms-toolkit";
        }
    }

    function clean(target) {
        if (cleanProc.running) return;
        var id = target ? target.id : "safe";
        if (target && target.risk === "data" && root.confirmId !== id) {
            root.confirmId = id;
            return;
        }
        root.confirmId = "";
        root.busyId = id;
        root.message = "";
        cleanProc.command = target ? [root.cleanBin, "clean", target.id] : [root.cleanBin, "clean", "--safe"];
        cleanProc.running = true;
    }

    Process {
        id: cleanProc
        stdout: StdioCollector { id: cleanOut }
        onExited: (code, status) => {
            var failed = (cleanOut.text || "").split("\n").filter(l => l.indexOf("\tfailed\t") !== -1);
            root.message = code === 0 ? "Done." : (failed.length ? failed[0].split("\t").slice(3).join(" ") : "Cleanup did not finish.");
            root.busyId = "";
            root.refreshDf();
            root.scan(true);
        }
    }

    Component.onCompleted: {
        if (pluginService) root.notified = pluginService.loadPluginState(pluginId, "notified", "");
    }

    // ── Bar pills ──
    horizontalBarPill: Component {
        Row {
            spacing: Theme.spacingS

            Repeater {
                model: root.barMounts

                Row {
                    id: pillItem
                    required property string modelData
                    readonly property var info: root.mountInfo(modelData)
                    spacing: 2
                    anchors.verticalCenter: parent.verticalCenter

                    DIcon {
                        name: "hard_drive"
                        size: root.iconSize
                        color: pillItem.info ? root.levelColor(pillItem.info.percent) : Theme.surfaceVariantText
                        anchors.verticalCenter: parent.verticalCenter
                    }
                    StyledText {
                        text: (root.shortName(pillItem.modelData) ? root.shortName(pillItem.modelData) + " " : "")
                            + (pillItem.info ? Math.round(pillItem.info.percent) + "%" : "--")
                        font.pixelSize: root.pillTextSize
                        font.features: { "tnum": 1 }
                        color: pillItem.info ? root.levelColor(pillItem.info.percent) : Theme.surfaceVariantText
                        anchors.verticalCenter: parent.verticalCenter
                    }
                }
            }
        }
    }

    verticalBarPill: Component {
        Column {
            spacing: Theme.spacingXS

            Repeater {
                model: root.barMounts

                Column {
                    id: vItem
                    required property string modelData
                    readonly property var info: root.mountInfo(modelData)
                    anchors.horizontalCenter: parent.horizontalCenter

                    DIcon {
                        name: "hard_drive"
                        size: root.iconSize
                        color: vItem.info ? root.levelColor(vItem.info.percent) : Theme.surfaceVariantText
                        anchors.horizontalCenter: parent.horizontalCenter
                    }
                    StyledText {
                        text: vItem.info ? Math.round(vItem.info.percent) + "%" : "--"
                        font.pixelSize: root.pillTextSize
                        color: vItem.info ? root.levelColor(vItem.info.percent) : Theme.surfaceVariantText
                        anchors.horizontalCenter: parent.horizontalCenter
                    }
                }
            }
        }
    }

    // ── Popout ──
    popoutContent: Component {
        PopoutComponent {
            showCloseButton: false

            onVisibleChanged: {
                if (visible) {
                    root.confirmId = "";
                    root.refreshDf();
                    root.scan(false);
                }
            }

            Column {
                width: parent.width
                spacing: Theme.spacingM

                StyledText {
                    width: parent.width
                    text: "Disk Guardian"
                    font.pixelSize: Theme.fontSizeLarge
                    font.weight: Font.Bold
                    color: Theme.surfaceText
                    horizontalAlignment: Text.AlignHCenter
                }

                // Mount usage bars
                Repeater {
                    model: root.mounts

                    Column {
                        id: mountRow
                        required property var modelData
                        width: parent.width
                        spacing: Theme.spacingXS

                        Row {
                            width: parent.width
                            StyledText {
                                width: parent.width / 2
                                text: mountRow.modelData.mount
                                font.pixelSize: Theme.fontSizeMedium
                                font.weight: Font.Bold
                                color: Theme.surfaceText
                            }
                            StyledText {
                                width: parent.width / 2
                                horizontalAlignment: Text.AlignRight
                                text: Math.round(mountRow.modelData.percent) + "% · " + root.human(mountRow.modelData.avail) + " free"
                                font.pixelSize: Theme.fontSizeSmall
                                color: root.levelColor(mountRow.modelData.percent)
                            }
                        }

                        StyledRect {
                            width: parent.width
                            height: Theme.spacingS
                            radius: height / 2
                            color: Theme.withAlpha(Theme.surfaceVariantText, 0.15)

                            StyledRect {
                                width: Math.max(height, parent.width * Math.min(1, mountRow.modelData.percent / 100))
                                height: parent.height
                                radius: height / 2
                                color: mountRow.modelData.percent >= root.warnPercent ? root.levelColor(mountRow.modelData.percent) : Theme.primary
                            }
                        }
                    }
                }

                // Free everything safe in one click
                StyledRect {
                    width: parent.width
                    height: safeRow.implicitHeight + Theme.spacingM * 2
                    radius: Theme.cornerRadius
                    color: safeMouse.containsMouse && root.report && root.report.safe_bytes > 0
                        ? Theme.withAlpha(Theme.primary, 0.28)
                        : Theme.withAlpha(Theme.primary, 0.18)
                    opacity: root.report && root.report.safe_bytes > 0 && !cleanProc.running ? 1 : 0.5

                    Row {
                        id: safeRow
                        anchors.centerIn: parent
                        spacing: Theme.spacingS

                        DIcon {
                            name: root.busyId === "safe" ? "hourglass_top" : "cleaning_services"
                            size: Theme.iconSize
                            color: Theme.primary
                            anchors.verticalCenter: parent.verticalCenter
                        }
                        StyledText {
                            text: root.scanning && !root.report ? "Scanning…"
                                : root.busyId === "safe" ? "Cleaning…"
                                : "Free " + root.human(root.report ? root.report.safe_bytes : 0) + " safely"
                            font.pixelSize: Theme.fontSizeMedium
                            font.weight: Font.Bold
                            color: Theme.primary
                            anchors.verticalCenter: parent.verticalCenter
                        }
                    }

                    MouseArea {
                        id: safeMouse
                        anchors.fill: parent
                        hoverEnabled: true
                        cursorShape: Qt.PointingHandCursor
                        enabled: !!root.report && root.report.safe_bytes > 0 && !cleanProc.running
                        onClicked: root.clean(null)
                    }
                }

                StyledText {
                    width: parent.width
                    text: "Caches below are re-created when needed. Items marked “asks password” use pkexec; “your data” items need a second click."
                    wrapMode: Text.WordWrap
                    font.pixelSize: Theme.fontSizeSmall
                    color: Theme.surfaceVariantText
                }

                // Individual targets
                Repeater {
                    model: root.report ? root.report.targets.filter(t => t.available) : []

                    StyledRect {
                        id: targetRow
                        required property var modelData
                        readonly property bool busy: root.busyId === modelData.id
                        readonly property bool confirming: root.confirmId === modelData.id
                        width: parent.width
                        height: targetCol.implicitHeight + Theme.spacingS * 2
                        radius: Theme.cornerRadius / 2
                        color: Theme.withAlpha(Theme.surfaceVariantText, 0.08)

                        Column {
                            id: targetCol
                            anchors.left: parent.left
                            anchors.right: cleanBtn.left
                            anchors.verticalCenter: parent.verticalCenter
                            anchors.leftMargin: Theme.spacingS
                            anchors.rightMargin: Theme.spacingS
                            spacing: 2

                            StyledText {
                                width: parent.width
                                text: targetRow.modelData.label
                                font.pixelSize: Theme.fontSizeSmall
                                font.weight: Font.Bold
                                color: Theme.surfaceText
                                elide: Text.ElideRight
                            }
                            StyledText {
                                width: parent.width
                                text: (targetRow.modelData.upper_bound ? "up to " : "") + root.human(targetRow.modelData.bytes)
                                    + (targetRow.modelData.needs_root ? " · asks password" : "")
                                    + (targetRow.modelData.risk === "data" ? " · your data" : "")
                                font.pixelSize: Theme.fontSizeSmall
                                color: targetRow.modelData.risk === "data" ? Theme.warning : Theme.surfaceVariantText
                                elide: Text.ElideRight
                            }
                        }

                        StyledRect {
                            id: cleanBtn
                            anchors.right: parent.right
                            anchors.rightMargin: Theme.spacingS
                            anchors.verticalCenter: parent.verticalCenter
                            width: btnText.implicitWidth + Theme.spacingM * 2
                            height: btnText.implicitHeight + Theme.spacingS * 2
                            radius: height / 2
                            color: targetRow.confirming ? Theme.withAlpha(Theme.error, 0.25)
                                : btnMouse.containsMouse ? Theme.withAlpha(Theme.primary, 0.25)
                                : Theme.withAlpha(Theme.primary, 0.12)
                            opacity: cleanProc.running && !targetRow.busy ? 0.5 : 1

                            StyledText {
                                id: btnText
                                anchors.centerIn: parent
                                text: targetRow.busy ? "…" : targetRow.confirming ? "Sure?" : "Clean"
                                font.pixelSize: Theme.fontSizeSmall
                                font.weight: Font.Bold
                                color: targetRow.confirming ? Theme.error : Theme.primary
                            }

                            MouseArea {
                                id: btnMouse
                                anchors.fill: parent
                                hoverEnabled: true
                                cursorShape: Qt.PointingHandCursor
                                enabled: !cleanProc.running
                                onClicked: root.clean(targetRow.modelData)
                            }
                        }
                    }
                }

                StyledText {
                    visible: root.message.length > 0
                    width: parent.width
                    text: root.message
                    wrapMode: Text.WordWrap
                    font.pixelSize: Theme.fontSizeSmall
                    color: Theme.surfaceVariantText
                    horizontalAlignment: Text.AlignHCenter
                }
            }
        }
    }
}
