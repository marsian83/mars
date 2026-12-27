pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: row

    required property var message
    required property real alpha
    required property real pillWidth
    required property real pillHeight
    required property real inset
    readonly property bool hasChip: !!message && !!message.chip
    readonly property int icon: 18
    readonly property int iconGap: 9
    readonly property int chipHeight: 26
    readonly property int chipInset: 7
    readonly property int chipPadding: 11
    readonly property int chipGap: 12
    readonly property int tailPadding: 4
    readonly property real chipWidth: chipMetrics.advanceWidth + 2 * chipPadding
    readonly property real wantedWidth: {
        const w = inset + icon + iconGap + textMetrics.advanceWidth
        return hasChip ? w + chipGap + chipWidth + chipInset : w + inset + tailPadding
    }
    signal undoTapped()

    function calm(): void { hover.jump(0) }

    visible: !!message && alpha > 0.01
    width: pillWidth
    height: pillHeight
    opacity: Tokens.unit(alpha)

    Spring { id: hover; essential: true; feel: Feels.glide }

    TextMetrics { id: textMetrics; font: messageText.font; text: row.message ? row.message.text : "" }
    TextMetrics { id: chipMetrics; font: messageText.font; text: row.hasChip ? row.message.chip : "" }

    Icon {
        x: row.inset
        y: (row.pillHeight - row.icon) / 2
        size: row.icon
        name: row.message ? row.message.icon : ""
        color: row.message ? Theme.role(row.message.role) : Theme.fg
    }
    Txt {
        id: messageText
        x: row.inset + row.icon + row.iconGap
        height: row.pillHeight
        text: row.message ? row.message.text : ""
        font.weight: Font.DemiBold
        color: Theme.alpha(Theme.fg, 0.9)
    }
    RoundedBox {
        objectName: "dictate.chip"
        visible: row.hasChip
        width: row.chipWidth
        height: row.chipHeight
        x: row.pillWidth - row.chipInset - width
        y: (row.pillHeight - height) / 2
        radius: height / 2
        color: Theme.alpha(Theme.accent, 0.16 + 0.1 * Tokens.unit(hover.value))
        Txt {
            anchors.centerIn: parent
            text: row.hasChip ? row.message.chip : ""
            font.weight: Font.DemiBold
            color: Theme.accent
        }
        HoverHandler {
            cursorShape: Qt.PointingHandCursor
            onHoveredChanged: hover.target = hovered ? 1 : 0
        }
        TapHandler { gesturePolicy: TapHandler.ReleaseWithinBounds; onTapped: row.undoTapped() }
    }
}
