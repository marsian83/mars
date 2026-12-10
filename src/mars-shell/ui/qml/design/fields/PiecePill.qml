pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: pill

    property string text
    property bool held: false
    signal tapped()

    readonly property int padLeft: 8
    readonly property int padRight: 5
    readonly property int chevronGap: 3
    readonly property real restAlpha: 0.17
    readonly property real hoverAlpha: 0.26
    readonly property real heldAlpha: 0.36

    implicitWidth: padLeft + words.implicitWidth + chevronGap + chevron.implicitWidth + padRight
    implicitHeight: Tokens.chipHeight
    Accessible.role: Accessible.Button
    Accessible.name: pill.text
    Accessible.onPressAction: pill.tapped()

    RoundedBox {
        anchors.fill: parent
        radius: Tokens.pillCorner(height)
        color: Theme.alpha(Theme.accent, pill.held ? pill.heldAlpha : hover.hovered ? pill.hoverAlpha : pill.restAlpha)
        Behavior on color { ColorAnimation { duration: Tokens.stateMs } }
    }
    Txt {
        id: words
        x: pill.padLeft
        anchors.verticalCenter: parent.verticalCenter
        text: pill.text
        size: Tokens.secondary
        font.weight: Font.Medium
    }
    Glyph {
        id: chevron
        x: words.x + words.width + pill.chevronGap
        anchors.verticalCenter: parent.verticalCenter
        text: Tokens.glyphDown
        font.pixelSize: Tokens.caption
        color: Theme.alpha(Theme.fg, Tokens.secondaryAlpha)
    }
    HoverHandler { id: hover; cursorShape: Qt.PointingHandCursor }
    TapHandler {
        gesturePolicy: TapHandler.ReleaseWithinBounds
        onTapped: pill.tapped()
    }
}
