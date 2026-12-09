pragma ComponentBehavior: Bound
import QtQuick

Flickable {
    id: pills
    property var choices: []
    property var chosen: null
    property var act: null
    property bool reorderable: false
    property bool unchosenShowsNone: false
    property var laid: []
    property real pressedAt: 0
    property real pointerAt: 0
    readonly property int edgePx: 24
    readonly property real disabledOpacity: 0.5
    readonly property var asked: hold.shown
    readonly property var shown: unchosenShowsNone && asked === null ? null
        : !choices.length || choices.some(c => c.key === asked) ? asked : choices[0].key
    signal picked(var key)
    signal moved(int from, int to)

    implicitWidth: row.implicitWidth
    implicitHeight: row.implicitHeight
    contentWidth: row.implicitWidth
    flickableDirection: Flickable.HorizontalFlick
    boundsBehavior: Flickable.StopAtBounds
    clip: true
    opacity: enabled ? 1 : disabledOpacity
    layer.enabled: !enabled
    PixelSnap.active: layer.enabled

    onChoicesChanged: lay()
    function pick(key: var): void {
        picked(key)
        hold.choose(key, act)
    }
    function choose(key: var): void { chosen = key }

    function movedAsAsked(): bool {
        const keys = laid.map(c => c.key)
        keys.splice(reorder.to, 0, keys.splice(reorder.from, 1)[0])
        return choices.length === keys.length && choices.every((c, i) => c.key === keys[i])
    }
    function lay(): void {
        const left = reorder.settling && movedAsAsked() ? reorder.leftovers() : null
        if (reorder.from < 0)
            laid = choices
        if (left)
            reorder.carryOn(left)
    }
    function lift(index: int): void {
        reorder.spans = laid.map((c, i) => shownPills.itemAt(i).width + row.spacing)
        reorder.begin(index, laid.length)
    }
    function follow(viewX: real): void {
        pointerAt = viewX
        reorder.drag(viewX + contentX - pressedAt)
        const most = Math.max(0, contentWidth - width)
        const wanted = viewX < edgePx ? 0 : viewX > width - edgePx ? most : contentX
        if (wanted === contentX) {
            scroll.stop()
            return
        }
        if (!scroll.running)
            scroll.jump(contentX)
        scroll.target = wanted
    }
    function drop(): void {
        scroll.stop()
        reorder.release()
    }

    HeldPick { id: hold; inEffect: pills.chosen }
    WheelSideways { flickable: pills }
    Reorder {
        id: reorder
        onMoved: (from, to) => pills.moved(from, to)
        onFromChanged: pills.lay()
    }
    Spring {
        id: scroll
        feel: Feels.glide
        onValueChanged: {
            if (!running)
                return
            pills.contentX = value
            reorder.drag(pills.pointerAt + value - pills.pressedAt)
        }
    }

    Row {
        id: row
        spacing: 6
        Repeater {
            id: shownPills
            model: pills.laid
            delegate: PillButton {
                id: pill
                required property var modelData
                required property int index
                text: modelData.name
                count: modelData.count ?? 0
                active: modelData.key === pills.shown
                z: reorder.from === index ? 1 : 0
                transform: Reordered { order: reorder; index: pill.index; sideways: true }
                onClicked: pills.pick(modelData.key)

                Binding {
                    target: pill
                    property: "pressed"
                    value: grip.pressed
                    when: pills.reorderable
                }
                MouseArea {
                    id: grip
                    anchors.fill: parent
                    enabled: pills.reorderable
                    preventStealing: true
                    function viewX(mouse: var): real {
                        return mapToItem(pills, mouse.x, mouse.y).x
                    }
                    onPressed: mouse => pills.pressedAt = viewX(mouse) + pills.contentX
                    onPositionChanged: mouse => {
                        const x = viewX(mouse)
                        if (!reorder.held(pill.index)) {
                            if (reorder.settling || Math.abs(x + pills.contentX - pills.pressedAt) < reorder.movePx)
                                return
                            pills.lift(pill.index)
                        }
                        pills.follow(x)
                    }
                    onReleased: {
                        if (reorder.held(pill.index))
                            pills.drop()
                        else if (containsMouse)
                            pills.pick(pill.modelData.key)
                    }
                    onCanceled: {
                        scroll.stop()
                        reorder.clear()
                    }
                }
            }
        }
    }
}
