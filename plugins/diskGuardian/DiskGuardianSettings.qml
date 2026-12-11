import QtQuick
import qs.Common
import qs.Modules.Plugins
import qs.Widgets

PluginSettings {
    id: root
    pluginId: "diskGuardian"

    StringSetting {
        settingKey: "mounts"
        label: "Mounts in the Bar"
        description: "Comma-separated mount points to show, e.g. / or /,/home"
        defaultValue: "/"
    }

    SliderSetting {
        settingKey: "warnPercent"
        label: "Warning Threshold"
        description: "Notify and turn the pill amber at this usage"
        defaultValue: 90
        minimum: 50
        maximum: 99
        unit: "%"
    }

    SliderSetting {
        settingKey: "criticalPercent"
        label: "Critical Threshold"
        description: "Notify and turn the pill red at this usage"
        defaultValue: 95
        minimum: 50
        maximum: 99
        unit: "%"
    }
}
