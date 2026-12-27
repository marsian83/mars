pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: segmented

    property var choices: []
    property var chosen: null
    property var act: null
    property bool onStage: false
    property int cursor: -1
    property Component face: null
    property Component preview: null
    property int pointedIndex: -1
    signal picked(var key)

    readonly property real inset: 2
    readonly property real padX: 11
    readonly property real padY: 5
    readonly property real stageTrackAlpha: 0.12
    readonly property real stageThumbAlpha: 0.24
    readonly property real stageQuietAlpha: 0.6
    readonly property var shown: hold.shown
    readonly property int chosenIndex: choices.findIndex(choice => choice.key === shown)
    readonly property Item chosenItem: chosenIndex >= 0 && buttons.count > chosenIndex ? buttons.itemAt(chosenIndex) : null
    readonly property real chosenLeft: chosenItem ? row.x + chosenItem.x : 0
    readonly property real chosenRight: chosenItem ? row.x + chosenItem.x + chosenItem.width : 0
    readonly property Item underCursor: cursor >= 0 ? buttons.itemAt(cursor) : null
    readonly property bool mapped: visible && Window.window !== null && Window.window.visible

    activeFocusOnTab: true
    onActiveFocusChanged: cursor = activeFocus ? Math.max(0, chosenIndex) : -1
    Accessible.role: Accessible.Grouping
    Accessible.name: RowAround.titleOf(segmented)
    Keys.onPressed: event => {
        const step = event.key === Qt.Key_Right ? 1 : event.key === Qt.Key_Left ? -1 : 0
        if (step === 0 && !RowAround.activates(segmented, event))
            return
        event.accepted = true
        if (step !== 0)
            cursor = Math.max(0, Math.min(choices.length - 1, cursor + step))
        else if (cursor !== chosenIndex)
            pick(choices[cursor].key)
    }
    opacity: enabled ? 1 : Tokens.disabledAlpha
    implicitWidth: row.implicitWidth + 2 * inset
    implicitHeight: row.implicitHeight + 2 * inset

    function place(): void {
        if (!chosenItem)
            return
        if (!mapped || !edges.placed)
            edges.jumpTo(chosenLeft, chosenRight)
        else
            edges.slideTo(chosenLeft, chosenRight)
    }
    onChosenLeftChanged: place()
    onChosenRightChanged: place()

    function pick(key: var): void {
        picked(key)
        if (act)
            hold.choose(key, act)
    }

    HeldPick { id: hold; inEffect: segmented.chosen }
    PillEdges {
        id: edges
        ahead: Feels.leap
        behind: Feels.gather
    }
    HoverHandler { id: over }
    Loader {
        active: segmented.preview !== null
        sourceComponent: ExplainerCard {
            explained: segmented
            wanted: over.hovered && segmented.pointedIndex >= 0
            heading: choice?.name ?? ""
            text: choice?.says ?? ""
            demo: segmented.preview
            choice: segmented.choices[segmented.pointedIndex] ?? null
        }
    }

    function reveal(item: Item): void {
        if (!item || !strip.interactive)
            return
        const left = row.x + item.x - inset
        const right = row.x + item.x + item.width + inset
        if (left < strip.contentX)
            strip.contentX = left
        else if (right > strip.contentX + strip.width)
            strip.contentX = right - strip.width
    }
    onChosenItemChanged: reveal(chosenItem)
    onUnderCursorChanged: reveal(underCursor)

    Flickable {
        id: strip
        width: segmented.width
        height: segmented.height
        contentWidth: segmented.implicitWidth
        contentHeight: height
        flickableDirection: Flickable.HorizontalFlick
        boundsBehavior: Flickable.StopAtBounds
        interactive: contentWidth > width
        clip: interactive

        RoundedBox {
            id: track
            width: strip.contentWidth
            height: strip.height
            radius: Tokens.controlCorner(height)
            color: segmented.onStage ? Qt.rgba(1, 1, 1, segmented.stageTrackAlpha) : Theme.alpha(Theme.fg, Tokens.fill)
        }
        RoundedBox {
            id: thumb
            visible: segmented.chosenItem !== null
            readonly property real endX: Math.min(edges.right, track.width - segmented.inset)
            x: Math.max(edges.left, segmented.inset)
            y: segmented.inset
            width: endX - x
            height: row.height
            radius: Math.max(Tokens.smallCorner(height), track.radius - segmented.inset)
            color: segmented.onStage ? Qt.rgba(1, 1, 1, segmented.stageThumbAlpha) : Theme.surface
            Shadow {
                card: thumb
                radius: thumb.radius
                layers: [[1, 2, 0.25], [0, 0, 0]]
                room: [3, 2, 4]
            }
        }

        FocusRing {
            visible: segmented.underCursor !== null
            around: ringed
            cornerRadius: thumb.radius - Tokens.focusRingWidth
        }
        Item {
            id: ringed
            x: row.x + (segmented.underCursor?.x ?? 0) + Tokens.focusRingWidth
            y: row.y + Tokens.focusRingWidth
            width: (segmented.underCursor?.width ?? 0) - 2 * Tokens.focusRingWidth
            height: row.height - 2 * Tokens.focusRingWidth
        }
        Row {
            id: row
            x: segmented.inset
            y: segmented.inset
            spacing: segmented.inset
            Repeater {
                id: buttons
                model: segmented.choices
                Item {
                    id: button
                    required property var modelData
                    required property int index
                    readonly property bool on: modelData.key === segmented.shown
                    objectName: "segment." + modelData.key
                    Accessible.role: Accessible.RadioButton
                    Accessible.name: modelData.name
                    Accessible.checkable: true
                    Accessible.checked: on
                    Accessible.onPressAction: segmented.pick(modelData.key)
                    width: (drawing.active ? drawing.implicitWidth : label.implicitWidth) + 2 * segmented.padX
                    height: label.implicitHeight + 2 * segmented.padY
                    Txt {
                        id: label
                        anchors.centerIn: parent
                        visible: !drawing.active
                        text: button.modelData.name
                        font.weight: Font.Medium
                        color: segmented.onStage ? Qt.rgba(1, 1, 1, button.on || hover.hovered ? 1 : segmented.stageQuietAlpha)
                             : button.on || hover.hovered ? Theme.fgBright : Theme.alpha(Theme.fg, Tokens.secondaryAlpha)
                        Behavior on color { ColorAnimation { duration: Tokens.stateMs } }
                    }
                    Loader {
                        id: drawing
                        anchors.centerIn: parent
                        active: segmented.face !== null && button.modelData.drawn === true
                        sourceComponent: segmented.face
                        onLoaded: item.choice = Qt.binding(() => button.modelData)
                    }
                    TipHover { text: drawing.active ? button.modelData.name : "" }
                    HoverHandler {
                        id: hover
                        cursorShape: Qt.PointingHandCursor
                        onHoveredChanged: if (hovered) segmented.pointedIndex = button.index
                    }
                    TapHandler {
                        gesturePolicy: TapHandler.ReleaseWithinBounds
                        onTapped: if (!button.on) segmented.pick(button.modelData.key)
                    }
                }
            }
        }
    }
}
