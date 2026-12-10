pragma ComponentBehavior: Bound
import QtQuick

Nudge {
    id: pill
    property string text
    property bool active: false
    property bool large: false
    property string kind: ""
    property string glyph
    property bool action: false
    property int count: 0
    property bool enabledPill: true
    property string tip
    property string keycap
    signal clicked()
    signal secondaryClicked()

    pressed: tap.pressed
    opacity: enabledPill ? 1 : 0.35
    implicitWidth: box.width
    implicitHeight: box.height

    RoundedBox {
        id: box
        readonly property color filled: pill.kind === "go" ? Theme.accent : pill.kind === "stop" ? Theme.red : Theme.fg
        width: inner.implicitWidth + (pill.large || pill.action ? 24 : 20) + 2
        height: inner.implicitHeight + (pill.large ? 10 : pill.action ? 4 : 2) + 2
        radius: Tokens.pillCorner(height)
        border.width: 1
        border.color: pill.kind !== "" ? filled : pill.active ? Theme.fg : Theme.alpha(Theme.fg, 0.22)
        color: pill.kind !== "" ? (hover.hovered ? Theme.shade(filled, 1.08) : filled)
             : pill.active ? Theme.fg
             : hover.hovered ? Theme.alpha(Theme.fg, Tokens.hoverBare) : Theme.alpha(Theme.fg, 0)
        Behavior on color { ColorAnimation { duration: Tokens.stateMs } }
        Row {
            id: inner
            anchors.centerIn: parent
            spacing: 6
            Glyph {
                visible: pill.glyph !== ""
                text: pill.glyph
                rightPadding: -1
                font.pixelSize: pill.large ? Tokens.body : Tokens.caption
                color: pill.kind !== "" || pill.active ? Theme.bg : Theme.fg
                anchors.verticalCenter: parent.verticalCenter
            }
            Txt {
                text: pill.text
                size: pill.large ? Tokens.body : Tokens.caption
                font.weight: pill.kind !== "" ? Font.DemiBold : Tokens.weight
                color: pill.kind !== "" || pill.active ? Theme.bg : Theme.fg
            }
            Keycap {
                visible: pill.keycap !== ""
                text: pill.keycap
                anchors.verticalCenter: parent.verticalCenter
            }
            Count {
                visible: pill.count > 0
                value: pill.count
                anchors.verticalCenter: parent.verticalCenter
            }
        }
        TipHover {
            id: hover
            parent: pill.hits
            enabled: pill.enabledPill
            text: pill.tip
            cursorShape: Qt.PointingHandCursor
        }
        TapHandler { id: tap; parent: pill.hits; enabled: pill.enabledPill; gesturePolicy: TapHandler.ReleaseWithinBounds; onTapped: pill.clicked() }
        SecondaryTap { parent: pill.hits; enabled: pill.enabledPill; onAsked: pill.secondaryClicked() }
    }
}
