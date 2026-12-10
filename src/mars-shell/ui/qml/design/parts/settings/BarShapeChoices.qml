pragma ComponentBehavior: Bound
import QtQuick

SampleChoices {
    id: choices

    required property var wallpaper
    property var look: null
    property bool solid: false

    options: [
        { key: "full", name: "Full bar" },
        { key: "islands", name: "Islands" },
        { key: "floating", name: "Floating" }
    ]
    sample: Component {
        WallpaperSample {
            id: backdrop
            property string key
            property real corner
            radius: backdrop.corner
            wallpaper: choices.wallpaper

            BarShapeSample {
                anchors.fill: parent
                behind: backdrop.picture
                shape: backdrop.key
                look: choices.look
                solid: choices.solid
            }
        }
    }
}
