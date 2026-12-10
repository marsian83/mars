pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: tile

    required property LiveCapture capture
    required property var window
    required property string icon
    readonly property real aspect: window.w > 0 && window.h > 0 ? window.w / window.h : Tokens.dockPictureAspect
    readonly property bool live: capture.framed.includes(window.stable_id)
    readonly property bool hovered: hover.hovered
    signal picked()
    signal closing()
    signal minimizing()

    component CornerButton: GlyphButton {
        property bool shown: false
        glyphSize: Tokens.secondary
        filled: true
        opacity: shown ? 1 : 0
        enabled: shown
        Behavior on opacity { NumberAnimation { duration: Tokens.stateMs } }
    }

    implicitWidth: Math.round(Tokens.dockPictureHeight * aspect)
    implicitHeight: words.y + words.implicitHeight

    HoverHandler { id: hover }
    TapHandler {
        gesturePolicy: TapHandler.ReleaseWithinBounds
        onTapped: tile.picked()
    }

    Item {
        id: frame
        width: tile.width
        height: Tokens.dockPictureHeight
        Concentric.minimum: Tokens.small

        Item {
            anchors.fill: parent
            opacity: tile.window.minimized ? Tokens.dockMinimizedAlpha : 1

            RoundedBox {
                anchors.fill: parent
                visible: !tile.live
                radius: frame.Concentric.largest
                color: Theme.alpha(Theme.fg, Tokens.fill)

                Icon {
                    anchors.centerIn: parent
                    symbolic: false
                    size: Tokens.dockIcon
                    names: tile.icon !== "" ? [tile.icon] : null
                }
            }
            LivePicture {
                anchors.fill: parent
                visible: tile.live
                capture: tile.capture
                key: tile.window.stable_id
                radius: frame.Concentric.largest
            }
        }
        ChosenRing {
            corner: frame.Concentric.largest
            chosen: !!tile.window.focused
            hovered: tile.hovered
        }
        Row {
            anchors.right: parent.right
            anchors.top: parent.top
            anchors.margins: Tokens.controlGap
            spacing: Tokens.controlGap

            CornerButton {
                visible: !tile.window.minimized
                shown: tile.hovered
                glyph: Tokens.glyphMinus
                tip: "Minimize"
                onClicked: tile.minimizing()
            }
            CornerButton {
                shown: tile.hovered
                glyph: Tokens.glyphClose
                tip: "Close"
                onClicked: tile.closing()
            }
        }
    }

    Column {
        id: words
        y: frame.height + Tokens.dockTitleGap
        width: tile.width

        Txt {
            width: parent.width
            horizontalAlignment: Text.AlignHCenter
            size: Tokens.secondary
            elide: Text.ElideRight
            text: tile.window.title
        }
        Txt {
            visible: !!tile.window.minimized
            width: parent.width
            horizontalAlignment: Text.AlignHCenter
            role: "caption"
            text: "Minimized"
        }
    }
}
