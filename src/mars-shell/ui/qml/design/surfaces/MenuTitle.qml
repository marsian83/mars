pragma ComponentBehavior: Bound
import QtQuick

RoundedBox {
    id: title
    property string text
    readonly property int padX: 8
    readonly property int padY: 2
    readonly property int chevronSize: Tokens.body
    readonly property real chevronAlpha: 0.45
    signal clicked()

    implicitWidth: words.implicitWidth + 2 * padX
    implicitHeight: words.implicitHeight + 2 * padY
    Concentric.minimum: Tokens.smallCorner(height)
    radius: Concentric.largest
    color: Theme.alpha(Theme.fg, hover.hovered || tap.pressed ? Tokens.hoverBare : 0)
    Behavior on color { ColorAnimation { duration: Tokens.stateMs } }

    Row {
        id: words
        x: title.padX
        y: title.padY
        spacing: Tokens.controlGap
        Txt { role: "headline"; text: title.text }
        Glyph {
            anchors.verticalCenter: parent.verticalCenter
            text: Tokens.glyphDown
            font.pixelSize: title.chevronSize
            color: Theme.alpha(Theme.fg, title.chevronAlpha)
        }
    }
    HoverHandler { id: hover; cursorShape: Qt.PointingHandCursor }
    TapHandler { id: tap; gesturePolicy: TapHandler.ReleaseWithinBounds; onTapped: title.clicked() }
}
