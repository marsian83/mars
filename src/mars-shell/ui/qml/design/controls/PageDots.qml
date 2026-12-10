pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: dots

    property int count: 0
    property int current: 0
    property real slotWidth: Tokens.pageDotSlot
    signal picked(int index)

    readonly property real currentWidth: Math.min(Tokens.pageDotCurrent, 2 * slotWidth - Tokens.pageDot - 2 * Tokens.pageDotLeastGap)
    readonly property real currentLeft: current * slotWidth + (slotWidth - currentWidth) / 2
    readonly property bool mapped: visible && Window.window !== null && Window.window.visible

    implicitWidth: count * slotWidth
    implicitHeight: Tokens.pageDotHeight
    Accessible.role: Accessible.PageTabList
    Accessible.name: `Page ${current + 1} of ${count}`

    function place(): void {
        if (mapped)
            edges.slideTo(currentLeft, currentLeft + currentWidth)
        else
            edges.jumpTo(currentLeft, currentLeft + currentWidth)
    }
    onCurrentLeftChanged: place()
    onCurrentWidthChanged: place()
    onMappedChanged: if (!mapped) place()
    Component.onCompleted: place()

    PillEdges { id: edges }

    Repeater {
        model: dots.count
        Item {
            id: slot
            required property int index
            readonly property bool chosen: index === dots.current
            x: index * dots.slotWidth
            width: dots.slotWidth
            height: dots.height
            Accessible.role: Accessible.PageTab
            Accessible.name: `Page ${index + 1}`
            Accessible.selected: chosen
            Accessible.onPressAction: dots.picked(slot.index)

            RoundedBox {
                anchors.centerIn: parent
                width: Tokens.pageDot
                height: Tokens.pageDot
                radius: Tokens.pageDot / 2
                color: Theme.alpha(Theme.fg, hover.hovered && !slot.chosen ? Tokens.pageDotHoverAlpha : Tokens.pageDotAlpha)
                Behavior on color { ColorAnimation { duration: Tokens.stateMs } }
            }
            HoverHandler { id: hover; cursorShape: Qt.PointingHandCursor }
            TapHandler {
                gesturePolicy: TapHandler.ReleaseWithinBounds
                onTapped: if (!slot.chosen) dots.picked(slot.index)
            }
        }
    }

    RoundedBox {
        x: edges.left
        y: (dots.height - Tokens.pageDot) / 2
        width: edges.right - edges.left
        height: Tokens.pageDot
        radius: Tokens.pageDot / 2
        color: Theme.fg
    }
}
