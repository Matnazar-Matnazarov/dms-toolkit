pragma ComponentBehavior: Bound

import QtQuick
import Quickshell
import qs.Common
import qs.DCommon.Widgets
import qs.Modules.Plugins
import qs.Modules.DDash
import qs.Modules.DDash as DDash

// The built-in wallpaper grid, once per section. Each section pins the grid to its
// own folder; everything else (keys, paging, search, sort, setting the wallpaper)
// is the stock tab, so it looks and behaves exactly like the original.
DashTabComponent {
    id: root

    // Injected by the dash host when present (see DashTabHost.inject).
    property bool active: false
    property var parentPopout: null
    property var targetScreen: null
    property Item keyForwardTarget: null

    readonly property string home: Quickshell.env("HOME") || ""
    readonly property var defaultSections: [
        { name: "Wallpapers", dir: "~/Pictures/Wallpapers" },
        { name: "Rose", dir: "~/Pictures/Rose" }
    ]
    readonly property var sections: {
        const s = pluginData.sections;
        return Array.isArray(s) && s.length > 0 ? s : defaultSections;
    }
    property int current: 0
    readonly property int safeCurrent: Math.max(0, Math.min(current, sections.length - 1))
    readonly property Item grid: gridLoader.item

    function expand(p) {
        return String(p || "").replace(/^~(?=\/|$)/, home).replace(/\/+$/, "");
    }

    function select(i) {
        const n = sections.length;
        current = ((i % n) + n) % n;
        pluginService?.savePluginState(pluginId, "section", current);
    }

    onPluginIdChanged: if (pluginService && pluginId) current = pluginService.loadPluginState(pluginId, "section", 0) || 0
    onPluginServiceChanged: if (pluginService && pluginId) current = pluginService.loadPluginState(pluginId, "section", 0) || 0

    // Open the section that holds the current wallpaper, when there is one.
    onActiveChanged: {
        if (!active)
            return;
        const wp = SessionData.wallpaperPath || "";
        const dir = wp.substring(0, wp.lastIndexOf("/"));
        for (let i = 0; i < sections.length; i++) {
            if (expand(sections[i].dir) === dir) {
                current = i;
                return;
            }
        }
    }

    // Forwarded to the grid so the dash keyboard model keeps working.
    focusTarget: grid?.focusTarget ?? null
    readonly property Item previousFocusTarget: grid?.previousFocusTarget ?? null
    blocksTabNavigation: grid?.blocksTabNavigation ?? false

    function moveCardFocus(direction) {
        return grid?.moveCardFocus?.(direction) ?? false;
    }

    function handleKeyEvent(event) {
        const ctrl = (event.modifiers & Qt.ControlModifier) !== 0;
        if (ctrl && sections.length > 1) {
            if (event.key === Qt.Key_Right || event.key === Qt.Key_BracketRight) {
                select(safeCurrent + 1);
                return true;
            }
            if (event.key === Qt.Key_Left || event.key === Qt.Key_BracketLeft) {
                select(safeCurrent - 1);
                return true;
            }
            if (event.key >= Qt.Key_1 && event.key <= Qt.Key_9 && event.key - Qt.Key_1 < sections.length) {
                select(event.key - Qt.Key_1);
                return true;
            }
        }
        return grid?.handleKeyEvent?.(event) ?? false;
    }

    implicitWidth: grid?.implicitWidth ?? DashMetrics.contentWidthFor(SettingsData.showWeekNumber)
    implicitHeight: sectionBar.height + Theme.spacingS + (grid?.implicitHeight ?? DashMetrics.tabMinHeight)

    component SectionGrid: DDash.WallpaperTab {
        property string sectionDir: ""

        function loadWallpaperDirectory() {
            wallpaperDir = sectionDir;
        }
        onSectionDirChanged: wallpaperDir = sectionDir
        // The stock tab re-derives its folder from the current wallpaper; keep ours.
        onWallpaperDirChanged: if (sectionDir !== "" && wallpaperDir !== sectionDir) wallpaperDir = sectionDir
    }

    Row {
        id: sectionBar

        anchors.horizontalCenter: parent.horizontalCenter
        anchors.top: parent.top
        spacing: Theme.spacingXS
        visible: root.sections.length > 1
        height: visible ? 34 : 0

        Repeater {
            model: root.sections

            delegate: Rectangle {
                id: chip

                required property var modelData
                required property int index
                readonly property bool selected: index === root.safeCurrent

                width: label.implicitWidth + Theme.spacingL * 2
                height: 30
                radius: height / 2
                color: selected ? Theme.primary : (hover.hovered ? Theme.surfaceContainerHighest : Theme.surfaceContainerHigh)

                Behavior on color {
                    ColorAnimation { duration: Theme.shortDuration }
                }

                StyledText {
                    id: label
                    anchors.centerIn: parent
                    text: chip.modelData.name
                    font.pixelSize: Theme.fontSizeSmall
                    font.weight: chip.selected ? Font.DemiBold : Font.Medium
                    color: chip.selected ? Theme.primaryText : Theme.surfaceText
                }

                HoverHandler {
                    id: hover
                    cursorShape: Qt.PointingHandCursor
                }
                TapHandler {
                    onTapped: root.select(chip.index)
                }
            }
        }
    }

    Loader {
        id: gridLoader

        anchors.top: sectionBar.bottom
        anchors.topMargin: sectionBar.visible ? Theme.spacingS : 0
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.bottom: parent.bottom
        focus: true

        // Recreated on section change: each section starts from its own folder and
        // only one grid of thumbnails is alive at a time.
        sourceComponent: SectionGrid {
            entryId: "wallpaper"
            sectionDir: root.expand(root.sections[root.safeCurrent]?.dir)
            active: root.active
            parentPopout: root.parentPopout
            targetScreen: root.targetScreen
            keyForwardTarget: root.keyForwardTarget
            transientSurfaceTracker: root.transientSurfaceTracker
        }
        // Force a fresh grid when the section changes.
        property int section: root.safeCurrent
        onSectionChanged: {
            active = false;
            active = true;
        }
    }
}
