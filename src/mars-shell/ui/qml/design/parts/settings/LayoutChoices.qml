pragma ComponentBehavior: Bound
import QtQuick

SampleChoices {
    id: choices

    required property var wallpaper
    property var look: null

    options: [
        { key: "tiling", name: "Tiling" },
        { key: "scrolling", name: "Scrolling" },
        { key: "floating", name: "Floating" }
    ]
    sample: Component {
        WallpaperSample {
            id: backdrop
            property string key
            property real corner
            radius: backdrop.corner
            wallpaper: choices.wallpaper

            LayoutSample {
                anchors.fill: parent
                behind: backdrop.picture
                layout: backdrop.key
                look: choices.look
            }
        }
    }
}
