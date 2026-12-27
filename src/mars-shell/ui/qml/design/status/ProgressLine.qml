pragma ComponentBehavior: Bound
import QtQuick

LevelBar {
    id: line

    property real progress: 0

    thick: Tokens.progressLine
    color: Theme.accent
    value: fill.value

    Component.onCompleted: fill.jump(Tokens.unit(progress))

    Spring { id: fill; essential: true; feel: Feels.glide; target: Tokens.unit(line.progress) }
}
