import QtQuick
import qs.Common
import qs.Modules.Plugins
import qs.Widgets

PluginSettings {
    id: root
    pluginId: "wallpaperSections"

    StyledText {
        width: parent.width
        text: "Sections"
        font.pixelSize: Theme.fontSizeLarge
        font.weight: Font.Medium
        color: Theme.surfaceText
    }

    StyledText {
        width: parent.width
        wrapMode: Text.WordWrap
        color: Theme.surfaceVariantText
        font.pixelSize: Theme.fontSizeSmall
        text: "One line per section: Name = folder. Switch sections with the chips or Ctrl+←/→ (Ctrl+1…9)."
    }

    StringSetting {
        settingKey: "sectionsText"
        label: "Sections"
        description: "Example: Wallpapers = ~/Pictures/Wallpapers; Rose = ~/Pictures/Rose"
        placeholder: "Wallpapers = ~/Pictures/Wallpapers; Rose = ~/Pictures/Rose"
        defaultValue: ""
        onValueChanged: {
            const parts = String(value || "").split(/[;\n]/).map(s => s.trim()).filter(s => s.indexOf("=") > 0);
            const sections = parts.map(s => ({ name: s.split("=")[0].trim(), dir: s.substring(s.indexOf("=") + 1).trim() }));
            root.saveValue("sections", sections.length ? sections : null);
        }
    }
}
