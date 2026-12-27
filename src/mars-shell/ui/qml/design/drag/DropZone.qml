pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: zone

    property string glyph
    property string text
    property bool busy: false
    property bool bare: false
    signal clicked()
    signal dropped(string path)

    readonly property bool lit: !bare && hover.hovered || drop.containsDrag
    readonly property real padY: 24

    implicitHeight: bare ? 0 : column.implicitHeight + 2 * padY
    activeFocusOnTab: !bare
    Accessible.role: Accessible.Button
    Accessible.name: zone.text
    Accessible.ignored: zone.bare
    Accessible.onPressAction: zone.clicked()
    Keys.onPressed: event => {
        if (zone.bare || !ListKeys.activates(event))
            return
        event.accepted = true
        zone.clicked()
    }

    RoundedBox {
        id: ground
        anchors.fill: parent
        Concentric.minimum: Tokens.control
        radius: Concentric.largest
        color: zone.lit ? Theme.alpha(Theme.fg, Tokens.hover) : Theme.alpha(Theme.fg, 0)
        Behavior on color { ColorAnimation { duration: Tokens.stateMs } }
    }
    DashedBox {
        anchors.fill: parent
        visible: !zone.bare
        radius: ground.radius
        color: zone.lit ? Theme.accent : Theme.alpha(Theme.fg, restAlpha)
    }
    FocusRing {
        visible: zone.activeFocus
        around: ground
        cornerRadius: ground.radius
    }
    Column {
        id: column
        anchors.centerIn: parent
        visible: !zone.bare
        spacing: Tokens.controlGap
        Glyph {
            anchors.horizontalCenter: parent.horizontalCenter
            visible: zone.glyph !== ""
            font.pixelSize: Tokens.glyphVacant
            color: Theme.accent
            text: zone.glyph
        }
        Txt {
            width: zone.width - 2 * Tokens.pad
            horizontalAlignment: Text.AlignHCenter
            wrapMode: Text.Wrap
            role: "strong"
            text: zone.text
        }
        Spinner {
            anchors.horizontalCenter: parent.horizontalCenter
            visible: zone.busy
            spinning: zone.busy
        }
    }

    DropArea {
        id: drop
        anchors.fill: parent
        keys: ["text/uri-list"]
        onDropped: event => {
            const local = Array.from(event.urls).map(url => Shell.localPath(url)).find(path => path !== "")
            if (local === undefined)
                return
            event.acceptProposedAction()
            zone.dropped(local)
        }
    }
    HoverHandler { id: hover; enabled: !zone.bare; cursorShape: Qt.PointingHandCursor }
    TapHandler { enabled: !zone.bare; gesturePolicy: TapHandler.ReleaseWithinBounds; onTapped: zone.clicked() }
}
