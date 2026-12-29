pragma ComponentBehavior: Bound
import QtQuick

Glyph {
    id: swapping

    property string glyph
    property GlyphSwap swap: null
    property string first
    property string second
    property bool atSecond: false
    property bool moving: false
    property bool arrived: false
    property Item face: null
    readonly property string wanted: swap !== null && swap.busy ? IconSwaps.spinner : glyph
    readonly property string mark: atSecond ? second : first

    function draw(component: Component): void {
        const left = face
        arrived = false
        face = component !== null ? component.createObject(swapping, { owner: swapping }) : null
        if (left !== null) {
            left.visible = false
            left.destroy()
        }
    }
    function settle(): void {
        const spins = wanted === IconSwaps.spinner
        moving = false
        first = spins ? "" : wanted
        second = spins ? wanted : ""
        atSecond = spins
        draw(spins ? IconSwaps.between("", wanted, null).drawing : null)
    }
    function turn(): void {
        if (wanted === mark)
            return
        const turnsRound = face !== null && (!arrived || mark === IconSwaps.spinner)
        if (turnsRound && wanted !== "" && wanted === (atSecond ? first : second)) {
            atSecond = !atSecond
            return
        }
        const left = mark
        if (!visible || swap === null || left === "" || wanted === "") {
            settle()
            return
        }
        const pair = IconSwaps.between(left, wanted, swap.drawing)
        moving = false
        first = pair.first
        second = pair.second
        atSecond = pair.second === left
        draw(pair.drawing)
        atSecond = !atSecond
        rest()
    }
    function rest(): void {
        if (!moving && mark !== IconSwaps.spinner)
            settle()
    }

    width: swap !== null ? IconSwaps.widest([glyph, ...swap.among], font.pixelSize) : implicitWidth
    text: face !== null ? "" : mark
    onWantedChanged: turn()
    onMovingChanged: Qt.callLater(rest)
    Component.onCompleted: settle()
}
