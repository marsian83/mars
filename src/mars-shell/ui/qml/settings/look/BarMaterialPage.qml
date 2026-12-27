pragma ComponentBehavior: Bound
import QtQuick

SettingsSubpage {
    id: material

    required property var wallpaper
    required property var presets
    required property string chosen
    required property string shape
    required property bool solidBar
    required property bool transparencyReduced
    required property var setGlass
    required property var runFor

    name: "material"
    title: "Material"

    SettingsGroup {
        GlassRow {
            title: "Glass"
            wallpaper: material.wallpaper
            presets: material.presets
            chosen: material.chosen
            followsWindows: true
            barShape: material.shape
            solidBar: material.solidBar
            transparencyReduced: material.transparencyReduced
            act: (key, done) => material.setGlass({ panel_glass: key }, done)
        }
    }
    Gap { visible: material.chosen === "custom" }
    SettingsGroup {
        visible: material.chosen === "custom"
        SettingsRow {
            title: "Custom look"
            sub: "Opacity, darken, bend and edge light."
            chevron: true
            clickable: true
            onClicked: material.settings.enter("custom")
        }
    }
    Gap { visible: material.chosen !== "solid" }
    SettingsGroup {
        visible: material.chosen !== "solid"
        SettingsRow {
            title: "Solid bar"
            sub: material.solidBar ? "The bar stays solid. Panels keep the material." : "The bar uses the material too."
            trail: Component {
                Switch {
                    checked: material.solidBar
                    act: (on, done) => material.runFor("bar.solid", "bar.set", { solid: on }, done)
                }
            }
        }
    }
}
