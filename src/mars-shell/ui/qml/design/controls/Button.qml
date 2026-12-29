pragma ComponentBehavior: Bound
import QtQuick

Nudge {
    id: button

    property string kind: "plain"
    property string tone: ""
    property string text
    property string glyph
    property GlyphSwap swap: null
    property string tip
    property bool filled: false
    property bool sinks: false
    property bool checked: false
    property bool rounded: false
    property color glyphColor: "transparent"
    property color ink: Theme.fg
    property int glyphSize: 0
    property real most: 0
    readonly property bool down: tap.pressed
    readonly property bool hovering: hover.hovered
    signal clicked()

    pressed: sinks && tap.pressed
    hovered: hover.hovered
    opacity: enabled ? 1 : (kind === "primary" ? Tokens.disabledAlpha : 0.5)
    layer.enabled: !enabled
    PixelSnap.active: layer.enabled
    activeFocusOnTab: true
    Keys.onPressed: event => {
        if (ListKeys.activates(event)) {
            event.accepted = true
            button.clicked()
        }
    }
    Accessible.role: Accessible.Button
    Accessible.name: button.text !== "" ? button.text : button.tip
    Accessible.onPressAction: if (button.enabled) button.clicked()
    readonly property real naturalWidth: isIcon ? Math.max(Tokens.iconButton, row.implicitWidth)
                                                : row.implicitWidth + 2 * padX
    readonly property real naturalHeight: isIcon ? Tokens.iconButton
                                                 : isLink ? row.implicitHeight + 2 * plainPadY
                                                 : Math.max(Tokens.buttonHeight, row.implicitHeight + 2 * (rounded ? roundedPadY : plainPadY))
    implicitWidth: most > 0 ? Math.min(naturalWidth, most) : naturalWidth
    readonly property real padX: isPrimary ? primaryPadX : isLink ? 0 : rounded ? roundedPadX : plainPadX
    implicitHeight: naturalHeight

    readonly property bool isIcon: kind === "icon"
    readonly property bool isPrimary: kind === "primary"
    readonly property bool isLink: kind === "link"
    readonly property bool cornered: !rounded && !isIcon
    readonly property bool danger: tone === "danger"
    readonly property color primaryFill: danger ? Theme.red : Theme.accent
    readonly property real primaryPadX: 14
    readonly property real plainPadX: 8
    readonly property real plainPadY: 4
    readonly property real roundedPadX: 14
    readonly property real roundedPadY: 6

    RoundedBox {
        id: body
        width: Math.max(button.naturalWidth, button.width)
        height: button.height > 0 ? button.height : button.naturalHeight
        Concentric.minimum: button.cornered ? Tokens.controlCorner(height) : -1
        radius: button.rounded ? Tokens.pillCorner(height) : button.isIcon ? Tokens.pill : Concentric.largest
        color: button.isPrimary ? (hover.hovered ? Theme.shade(button.primaryFill, 1.08) : button.primaryFill)
             : button.isLink ? Theme.alpha(Theme.fg, 0)
             : (tap.pressed || button.checked) && !button.isIcon ? Theme.alpha(button.ink, Tokens.selected)
             : button.filled ? Theme.alpha(button.ink, Tokens.fill + (hover.hovered ? Tokens.hover : 0))
             : hover.hovered ? Theme.alpha(button.ink, Tokens.hoverBare)
             : Theme.alpha(button.ink, 0)
        Behavior on color { ColorAnimation { duration: Tokens.stateMs } }

        Row {
            id: row
            anchors.centerIn: parent
            spacing: Tokens.controlGap
            SwapGlyph {
                id: glyphItem
                visible: wanted !== ""
                anchors.verticalCenter: parent.verticalCenter
                glyph: button.glyph
                swap: button.swap
                font.pixelSize: button.glyphSize > 0 ? button.glyphSize : button.isIcon ? Tokens.secondary : Tokens.body
                color: button.glyphColor.a > 0 ? button.glyphColor
                     : button.isPrimary ? Theme.bg
                     : button.isIcon ? Theme.alpha(button.ink, Tokens.buttonGlyphAlpha) : button.ink
            }
            Txt {
                visible: button.text !== ""
                anchors.verticalCenter: parent.verticalCenter
                text: button.text
                elide: Text.ElideMiddle
                width: button.most > 0 ? Math.min(implicitWidth, Math.max(0, button.most - 2 * button.padX - (glyphItem.visible ? glyphItem.width + Tokens.controlGap : 0))) : implicitWidth
                font.weight: button.isPrimary ? Font.DemiBold : Tokens.weight
                font.underline: button.isLink && hover.hovered
                color: button.isPrimary ? Theme.bg : button.isLink ? Theme.accent : button.danger ? Theme.red : button.ink
            }
        }

        TipHover { id: hover; parent: button.hits; text: button.tip; cursorShape: Qt.PointingHandCursor }
        TapHandler {
            id: tap
            parent: button.hits
            gesturePolicy: TapHandler.ReleaseWithinBounds
            onTapped: button.clicked()
        }
    }

    FocusRing {
        visible: button.activeFocus
        around: body
        cornerRadius: body.radius
    }
}
