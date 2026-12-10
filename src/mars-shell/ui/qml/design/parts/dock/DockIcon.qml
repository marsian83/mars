pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: dockIcon

    required property string icon
    required property var windows
    property bool pressed: false
    readonly property real glyphShare: 0.5
    readonly property real tileCorner: 0.22

    implicitWidth: Tokens.dockIcon
    implicitHeight: Tokens.dockIcon

    function launched(): void { hop.play() }

    onPressedChanged: {
        sink.feel = pressed ? Feels.press : Tokens.springy(Feels.snap)
        sink.target = pressed ? Tokens.dockPressScale : 1
    }

    Spring { id: sink; feel: Feels.press; target: 1 }

    Hop {
        id: hop
        width: dockIcon.width
        height: dockIcon.height
        rise: Tokens.dockHop

        Item {
            width: dockIcon.width
            height: dockIcon.height
            transform: Scale {
                origin.x: dockIcon.width / 2
                origin.y: dockIcon.height / 2
                xScale: sink.value
                yScale: sink.value
            }

            Icon {
                id: picture
                anchors.fill: parent
                visible: !missing
                symbolic: false
                size: Tokens.dockIcon
                names: dockIcon.icon !== "" ? [dockIcon.icon] : null
            }
            RoundedBox {
                anchors.fill: parent
                visible: picture.missing
                radius: Math.round(dockIcon.width * dockIcon.tileCorner)
                color: Theme.alpha(Theme.fg, Tokens.fill)

                Glyph {
                    anchors.centerIn: parent
                    text: Tokens.glyphApps
                    font.pixelSize: Math.round(dockIcon.width * dockIcon.glyphShare)
                    color: Theme.alpha(Theme.fg, Tokens.secondaryAlpha)
                }
            }
        }
    }

    DockMarks {
        anchors.horizontalCenter: parent.horizontalCenter
        y: dockIcon.height + Tokens.dockMarkBelow
        windows: dockIcon.windows
    }
}
