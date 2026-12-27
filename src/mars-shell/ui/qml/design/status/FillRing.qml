pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: ring

    property real level: 0
    property bool hot: false
    property string text
    property bool seeded: false

    readonly property int size: 58
    readonly property real line: 5

    implicitWidth: size
    implicitHeight: size

    onLevelChanged: {
        if (seeded)
            return
        seeded = true
        fill.jump(Tokens.unit(level))
    }

    Spring { id: fill; essential: true; feel: Feels.glide; target: Tokens.unit(ring.level) }

    Arc {
        anchors.fill: parent
        color: Theme.alpha(Theme.fg, Tokens.trackAlpha)
        line: ring.line
        sweep: 1
    }
    Arc {
        anchors.fill: parent
        rotation: -90
        color: ring.hot ? Theme.orange : Theme.accent
        line: ring.line
        sweep: Tokens.unit(fill.value)
        Behavior on color { ColorAnimation { duration: Tokens.stateMs } }
    }
    Txt {
        anchors.centerIn: parent
        role: "title"
        num: true
        text: ring.text
    }
}
