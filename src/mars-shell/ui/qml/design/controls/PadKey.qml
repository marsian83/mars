pragma ComponentBehavior: Bound
import QtQuick

Nudge {
    id: key

    property string kind: "function"
    property string text
    property string second
    property bool secondLine: second !== ""
    property bool more: false
    property bool shifted: false
    property bool on: false
    property bool locked: false
    property bool lit: false
    signal activated()
    signal held()

    readonly property bool isDigit: kind === "digit"
    readonly property bool isEquals: kind === "equals"
    readonly property bool glyphLabel: Tokens.isGlyph(text)
    readonly property bool accentGround: isEquals || locked
    readonly property bool secondShown: shifted && second !== ""
    readonly property point pressedAt: tap.point.position
    readonly property bool down: tap.pressed && pressedAt.x >= 0 && pressedAt.y >= 0
                                 && pressedAt.x <= key.width && pressedAt.y <= key.height
    readonly property real room: Math.max(0, key.width - 2 * Tokens.padKeyInset)
    readonly property real labelRoom: Math.max(0, key.height - 2 * Tokens.padKeyInset
                                               - (secondLine ? secondLabel.height + Tokens.padKeySecondGap : 0))
    readonly property real labelSize: isEquals ? Tokens.padKeyEqualsText
                                    : isDigit || kind === "operator" || glyphLabel ? Tokens.padKeyText
                                    : Tokens.title
    readonly property real restFill: isDigit ? Tokens.padKeyDigitFill : Tokens.padKeyFill
    readonly property real hoverFill: isDigit ? Tokens.padKeyDigitFillHover : Tokens.padKeyFillHover

    pressed: down && !Tokens.reducedMotion
    implicitWidth: Tokens.padKeyLeast
    implicitHeight: Tokens.padKeyLeast
    Accessible.role: Accessible.Button
    Accessible.name: key.text
    Accessible.onPressAction: key.activated()

    Tint {
        width: key.width
        height: key.height
        Concentric.minimum: Tokens.controlCorner(height)
        radius: Concentric.largest
        level: key.accentGround ? 0 : hover.hovered ? key.hoverFill : key.restFill
        firm: !key.accentGround && (key.down || key.lit) ? Tokens.padKeyFillPressed : 0
    }

    RoundedBox {
        visible: key.accentGround
        width: key.width
        height: key.height
        Concentric.minimum: Tokens.controlCorner(height)
        radius: Concentric.largest
        color: key.locked ? Theme.alpha(Theme.accent, Tokens.padKeyLockedFill)
             : hover.hovered ? Theme.shade(Theme.accent, Tokens.padKeyEqualsHover)
             : Theme.accent
        Behavior on color { ColorAnimation { duration: Tokens.stateMs } }
    }

    Column {
        anchors.centerIn: parent
        spacing: Tokens.padKeySecondGap

        Txt {
            id: secondLabel
            visible: key.secondLine
            width: key.room
            horizontalAlignment: Text.AlignHCenter
            elide: Text.ElideRight
            text: key.second
            size: Tokens.padKeySecondText
            color: key.secondShown ? Theme.accent : Theme.alpha(Theme.fg, Tokens.tertiaryAlpha)
            Behavior on color { ColorAnimation { duration: Tokens.stateMs } }
        }

        Item {
            width: key.room
            height: Math.min(Math.ceil(labelLine.height), key.labelRoom)
            opacity: key.secondShown ? Tokens.tertiaryAlpha : 1

            Txt {
                id: label
                width: parent.width - (moreMark.visible ? moreMark.implicitWidth : 0)
                height: parent.height
                horizontalAlignment: Text.AlignHCenter
                fontSizeMode: Text.Fit
                minimumPixelSize: Tokens.caption
                text: key.text
                size: key.labelSize
                num: key.isDigit
                font.family: key.glyphLabel ? Tokens.glyphFamily(key.text) : Tokens.fontText
                font.weight: key.isEquals ? Font.Medium : Tokens.weight
                color: key.isEquals ? Theme.bg : key.on ? Theme.accent : Theme.fg
            }

            Txt {
                id: moreMark
                visible: key.more
                x: (label.width + label.contentWidth) / 2
                anchors.baseline: label.baseline
                role: "caption"
                text: "…"
            }

            FontMetrics { id: labelLine; font: label.font }
        }
    }

    HoverHandler { id: hover; parent: key.hits }
    TapHandler {
        id: tap
        parent: key.hits
        gesturePolicy: TapHandler.ReleaseWithinBounds
        longPressThreshold: key.second !== "" ? Application.styleHints.mousePressAndHoldInterval / 1000 : 0
        onTapped: key.activated()
        onLongPressed: if (key.down) key.held()
    }
}
