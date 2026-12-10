pragma ComponentBehavior: Bound
import QtQuick

SampleChoices {
    id: choices

    required property var wallpaper
    required property var presets
    property bool followsWindows: false
    property string barShape: ""
    property bool solidBar: false

    readonly property var ownLooks: [
        { key: "solid", name: "Solid" },
        { key: "frosted", name: "Frosted" },
        { key: "clear", name: "Clear" },
        { key: "custom", name: "Custom" }
    ]
    options: followsWindows ? [{ key: "follow", name: "Follow windows" }].concat(ownLooks) : ownLooks

    sample: Component {
        GlassSample {
            id: drawn
            property string key
            wallpaper: choices.wallpaper
            look: choices.presets[drawn.key] ?? null
            custom: drawn.key === "custom"
            barShape: choices.barShape
            solidBar: choices.solidBar
        }
    }
}
