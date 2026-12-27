pragma ComponentBehavior: Bound
import QtQuick

Translate {
    id: glide

    required property Item item
    required property int index
    property real lastY: 0
    property bool moved: false

    y: offset.value

    onIndexChanged: moved = true
    Component.onCompleted: {
        lastY = item.y
        moved = false
    }

    readonly property Spring offset: Spring { feel: Feels.glide; target: 0 }
    readonly property Connections place: Connections {
        target: glide.item
        function onYChanged(): void {
            if (glide.moved)
                glide.offset.value = glide.offset.value + glide.lastY - glide.item.y
            glide.moved = false
            glide.lastY = glide.item.y
        }
    }
}
