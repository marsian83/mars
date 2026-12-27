pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: mark

    required property string heading
    required property string text
    property Component demo: null

    readonly property bool wanted: hover.hovered || mark.activeFocus
    readonly property real side: Tokens.explainerMark
    readonly property alias opened: card.opened

    implicitWidth: side
    implicitHeight: side
    activeFocusOnTab: true
    Accessible.role: Accessible.StaticText
    Accessible.name: mark.heading
    Accessible.description: mark.text
    Keys.onEscapePressed: event => {
        event.accepted = mark.opened
        card.dismiss()
    }

    HoverHandler {
        id: hover
        cursorShape: Qt.WhatsThisCursor
    }

    RoundedBox {
        anchors.fill: parent
        radius: width / 2
        color: hover.hovered || mark.opened ? Theme.alpha(Theme.fg, Tokens.hoverBare) : "transparent"
        Behavior on color { ColorAnimation { duration: Tokens.stateMs } }
    }
    Glyph {
        anchors.centerIn: parent
        text: Tokens.glyphInfo
        font.pixelSize: Tokens.explainerGlyph
        color: Theme.alpha(Theme.fg, hover.hovered || mark.opened ? 1 : Tokens.glyphAlpha)
        Behavior on color { ColorAnimation { duration: Tokens.stateMs } }
    }
    FocusRing {
        visible: mark.activeFocus
        around: mark
        cornerRadius: mark.width / 2
    }

    ExplainerCard {
        id: card
        explained: mark
        wanted: mark.wanted
        heading: mark.heading
        text: mark.text
        demo: mark.demo
    }
}
