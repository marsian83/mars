pragma ComponentBehavior: Bound
import QtQuick

SliderRow {
    id: row

    required property real balance
    signal moved(real balance)

    readonly property real asked: dragging ? BalanceWords.snapped(shownPosition) : BalanceWords.rounded(shownPosition)

    from: -1
    to: 1
    step: 0.02
    position: balance
    value: BalanceWords.said(asked)
    onSlid: at => row.moved(dragging ? BalanceWords.snapped(at) : BalanceWords.rounded(at))
}
