pragma ComponentBehavior: Bound
import QtQuick

Appear {
    id: bar

    required property Lens lens
    readonly property int closeSide: 44
    readonly property int hintHeight: 36
    readonly property int hintPad: 16
    readonly property int hintGap: 10

    shrink: 1

    Item {
        width: bar.width
        height: Math.max(closeGlass.height, hintGlass.height)

        Glass {
            id: closeGlass
            pill: true
            blurred: false
            ground: 1
            GlyphButton {
                objectName: "lens.close"
                activeFocusOnTab: false
                width: bar.closeSide
                height: bar.closeSide
                glyph: Tokens.glyphClose
                glyphAlpha: Tokens.glyphAlpha
                tip: "Close (Esc)"
                onClicked: bar.lens.close()
            }
        }

        Glass {
            id: hintGlass
            anchors.right: parent.right
            pill: true
            blurred: false
            ground: 1
            Item {
                implicitWidth: hints.implicitWidth + 2 * bar.hintPad
                implicitHeight: Math.max(bar.hintHeight, hints.implicitHeight)
                Row {
                    id: hints
                    anchors.centerIn: parent
                    spacing: bar.hintGap
                    Keycap { text: "tab"; anchors.verticalCenter: parent.verticalCenter }
                    Txt { text: "text"; role: "meta"; anchors.verticalCenter: parent.verticalCenter }
                    Keycap { text: "esc"; anchors.verticalCenter: parent.verticalCenter }
                    Txt { text: "close"; role: "meta"; anchors.verticalCenter: parent.verticalCenter }
                }
            }
        }
    }
}
