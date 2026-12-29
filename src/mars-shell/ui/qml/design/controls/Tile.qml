pragma ComponentBehavior: Bound
import QtQuick

Nudge {
    id: tile

    property string glyph
    property GlyphSwap swap: null
    property string text
    property bool chosen: false
    property int padTop: 10
    property int padBottom: 8
    property bool sinks: false
    property int glyphSize: Tokens.glyph
    property string tip
    property string blocked
    readonly property bool usable: blocked === ""
    readonly property string shownTip: usable ? tip : blocked
    signal clicked()

    pressed: sinks && usable && tap.pressed
    opacity: usable ? 1 : Tokens.disabledAlpha
    layer.enabled: !usable
    PixelSnap.active: layer.enabled
    activeFocusOnTab: true
    Keys.onPressed: event => {
        if (ListKeys.activates(event)) {
            event.accepted = true
            if (tile.usable)
                tile.clicked()
        }
    }
    readonly property real minSide: 64
    readonly property real padX: 10
    implicitWidth: Math.max(minSide, col.implicitWidth + 2 * padX)
    implicitHeight: col.implicitHeight + padTop + padBottom

    RoundedBox {
        id: ground
        width: tile.width
        height: tile.height
        Concentric.minimum: Tokens.control
        radius: Concentric.largest
        color: Theme.alpha(Theme.fg, Tokens.hover * (hover.hovered && tile.usable ? 2 : 1))
        Behavior on color { ColorAnimation { duration: Tokens.stateMs } }

        RoundedBox {
            anchors.fill: parent
            Concentric.minimum: Tokens.control
            visible: tile.chosen
            color: Theme.fg
        }

        Column {
            id: col
            anchors.horizontalCenter: parent.horizontalCenter
            y: tile.padTop + (parent.height - tile.padTop - tile.padBottom - implicitHeight) / 2
            spacing: 2
            SwapGlyph {
                visible: wanted !== ""
                anchors.horizontalCenter: parent.horizontalCenter
                glyph: tile.glyph
                swap: tile.swap
                font.pixelSize: tile.glyphSize
                color: tile.chosen ? Theme.bg : Theme.fg
            }
            Txt {
                visible: tile.text !== ""
                anchors.horizontalCenter: parent.horizontalCenter
                text: tile.text
                size: Tokens.caption
                color: tile.chosen ? Theme.bg : Theme.fg
            }
        }
        TipHover {
            id: hover
            parent: tile.hits
            text: tile.shownTip
            pinned: !tile.usable && tile.activeFocus
            cursorShape: tile.usable ? Qt.PointingHandCursor : Qt.ArrowCursor
        }
        TapHandler { id: tap; parent: tile.hits; gesturePolicy: TapHandler.ReleaseWithinBounds; onTapped: if (tile.usable) tile.clicked() }
    }

    FocusRing {
        visible: tile.activeFocus
        around: ground
        cornerRadius: ground.radius
    }
}
