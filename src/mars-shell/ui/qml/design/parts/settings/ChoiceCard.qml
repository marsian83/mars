pragma ComponentBehavior: Bound
import QtQuick

Nudge {
    id: card

    required property Item nameLine
    property bool chosen: false
    property bool busy: false
    property color ground: Theme.alpha(Theme.fg, Tokens.fill)
    property alias spinnerColour: spinner.color
    default property alias faceData: face.data
    signal picked()

    readonly property real padX: 10
    readonly property real nameEnd: waiting.shown ? spinner.x - Tokens.controlGap : width - padX

    pressed: tap.pressed
    activeFocusOnTab: true
    Accessible.role: Accessible.RadioButton
    Accessible.name: (card.nameLine as Txt)?.text ?? ""
    Accessible.checkable: true
    Accessible.checked: card.chosen
    Accessible.onPressAction: card.picked()
    Keys.onPressed: event => {
        if (ListKeys.activates(event)) {
            event.accepted = true
            card.picked()
        }
    }

    CardFace {
        id: face
        width: card.width
        height: card.height
        color: card.ground
        chosen: card.chosen

        Spinner {
            id: spinner
            x: face.width - width - card.padX
            y: card.nameLine.y + (card.nameLine.height - height) / 2
            visible: waiting.shown
            spinning: waiting.shown
        }
    }
    FocusRing {
        visible: card.activeFocus && !card.chosen
        around: face
        cornerRadius: face.radius
    }

    Pending { id: waiting; active: card.busy }
    HoverHandler { parent: card.hits; cursorShape: Qt.PointingHandCursor }
    TapHandler { id: tap; parent: card.hits; gesturePolicy: TapHandler.ReleaseWithinBounds; onTapped: card.picked() }
}
