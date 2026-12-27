pragma ComponentBehavior: Bound
import QtQuick

Elastic {
    id: box

    property real maxHeight: 1e6
    property bool followsFocus: false
    property real coveredAbove: 0
    property real coveredBelow: 0
    property alias spacing: column.spacing
    property alias flick: scroller
    default property alias rows: column.data
    readonly property real contentHeight: column.implicitHeight
    readonly property real indicatorRoom: indicator.room
    readonly property bool gliding: glide.running
    readonly property real viewTop: scroller.contentY
    readonly property real viewBottom: scroller.contentY + scroller.height

    implicitWidth: column.implicitWidth
    implicitHeight: Math.min(column.implicitHeight, maxHeight)
    flickable: scroller

    function topOf(item: Item): real {
        let top = 0
        for (let at = item; at !== null && at !== column; at = at.parent)
            top += at.y
        return top
    }
    function intoView(top: real, bottom: real, animate: bool): void { glide.intoView(top, bottom, animate) }
    function layOutAround(item: Item): void {
        for (let at = item; at !== null && at !== column; at = at.parent)
            (at as Column)?.forceLayout()
        column.forceLayout()
    }
    function reveal(item: Item, animate: bool): void {
        layOutAround(item)
        showWhole(item, animate)
        revealing.item = item
        revealing.atEnd = false
        revealing.animate = animate
        revealing.restart()
    }
    function toEnd(animate: bool): void {
        column.forceLayout()
        showEnd(animate)
        revealing.item = null
        revealing.atEnd = true
        revealing.animate = animate
        revealing.restart()
    }
    function showEnd(animate: bool): void { intoView(contentHeight, contentHeight, animate) }
    function showWhole(item: Item, animate: bool): void {
        const top = topOf(item)
        intoView(top, top + item.height, animate)
    }
    function showFocused(item: Item): void {
        if (!ListKeys.holds(column, item))
            return
        layOutAround(item)
        const top = topOf(item) - coveredAbove
        const bottom = topOf(item) + item.height + coveredBelow
        const isTall = bottom - top > scroller.height
        const isHidden = isTall ? bottom <= viewTop || top >= viewBottom : top < viewTop || bottom > viewBottom
        if (isHidden)
            intoView(top - Tokens.roomyRow, isTall ? top + scroller.height - Tokens.roomyRow : bottom, false)
    }
    function followRevealed(): void {
        if (revealing.atEnd) {
            showEnd(revealing.animate)
            revealing.restart()
            return
        }
        if (!revealing.item || !revealing.item.visible) {
            stopRevealing()
            return
        }
        showWhole(revealing.item, revealing.animate)
        revealing.restart()
    }
    function stopRevealing(): void {
        revealing.stop()
        revealing.item = null
        revealing.atEnd = false
    }
    function toTop(): void { stopRevealing(); glide.stop(); scroller.contentY = 0 }
    function toOffset(top: real): void {
        stopRevealing()
        glide.stop()
        column.forceLayout()
        scroller.contentY = glide.within(top)
    }

    onTouchingChanged: if (touching) stopRevealing()

    Timer {
        id: revealing
        property Item item: null
        property bool atEnd: false
        property bool animate: true
        interval: Tokens.revealSteadyMs
        onTriggered: {
            revealing.item = null
            revealing.atEnd = false
        }
    }
    Connections {
        target: column
        enabled: revealing.running
        function onImplicitHeightChanged(): void { box.followRevealed() }
    }

    Connections {
        target: box.Window.window
        enabled: box.followsFocus
        function onActiveFocusItemChanged(): void { box.showFocused(box.Window.window.activeFocusItem) }
    }

    Glide {
        id: glide
        flickable: scroller
    }

    Flickable {
        id: scroller
        width: box.width
        height: box.height
        contentWidth: width
        contentHeight: column.implicitHeight
        boundsBehavior: Flickable.StopAtBounds
        interactive: contentHeight > height
        clip: contentHeight > height
        onMovementStarted: {
            glide.stop()
            box.stopRevealing()
        }

        Column {
            id: column
            width: scroller.width
        }
    }

    ScrollIndicator {
        id: indicator
        flickable: scroller
    }
}
