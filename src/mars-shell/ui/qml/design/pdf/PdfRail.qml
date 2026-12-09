pragma ComponentBehavior: Bound
import QtQuick

Column {
    id: rail

    required property int count
    required property int current
    readonly property int shownDots: Math.min(count, Tokens.pdfRailMostDots)
    readonly property int litDot: count <= 1 ? 0 : Math.round(current * (shownDots - 1) / (count - 1))

    visible: count > 1
    spacing: Tokens.pdfRailGap

    Repeater {
        model: rail.shownDots
        delegate: RoundedBox {
            required property int index
            width: Tokens.pdfRailDot
            height: Tokens.pdfRailDot
            radius: width / 2
            color: index === rail.litDot ? Theme.accent : Theme.alpha(Theme.fg, Tokens.scrollbarAlpha)
        }
    }
}
