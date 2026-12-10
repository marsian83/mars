pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: grid
    property var view: null
    property var marks: ({})
    property string today
    property string selected
    signal picked(string day)

    readonly property var weekdays: ["M", "T", "W", "T", "F", "S", "S"]
    readonly property real cellW: width / 7

    readonly property int cellH: 47
    implicitHeight: 22 + 6 * cellH

    Repeater {
        model: 7
        Txt {
            required property int index
            x: index * grid.cellW
            width: grid.cellW
            height: 22
            horizontalAlignment: Text.AlignHCenter
            role: "caption"
            text: grid.weekdays[index]
        }
    }

    Repeater {
        model: grid.view ? grid.view.days : []
        Item {
            id: cell
            required property int index
            required property string modelData
            readonly property int dayNumber: Number(modelData.slice(8, 10))
            readonly property bool other: grid.view && Number(modelData.slice(5, 7)) !== grid.view.month
            readonly property bool isToday: modelData === grid.today
            readonly property bool chosen: modelData === grid.selected && !isToday
            objectName: "calendar.day." + modelData
            x: (index % 7) * grid.cellW
            y: 22 + Math.floor(index / 7) * grid.cellH
            width: grid.cellW
            height: grid.cellH

            Tint {
                anchors.fill: parent
                Concentric.minimum: Tokens.control
                radius: Concentric.largest
                level: hover.hovered ? Tokens.hoverBare : 0
                firm: cell.chosen ? Tokens.selected : 0
            }
            RoundedBox {
                id: number
                anchors.horizontalCenter: parent.horizontalCenter
                y: 3
                width: 24
                height: 24
                radius: Tokens.small
                color: cell.isToday ? Theme.fg : Theme.alpha(Theme.fg, 0)
                Txt {
                    anchors.fill: parent
                    horizontalAlignment: Text.AlignHCenter
                    num: true
                    role: cell.isToday ? "strong" : ""
                    text: cell.dayNumber
                    color: cell.isToday ? Theme.bg : cell.other ? Theme.alpha(Theme.fg, Tokens.tertiaryAlpha) : Theme.fg
                }
            }
            Column {
                anchors.horizontalCenter: parent.horizontalCenter
                y: number.y + number.height + 3
                spacing: 2
                opacity: cell.other ? 0.45 : 1
                Repeater {
                    model: (grid.marks[cell.modelData] ?? []).slice(0, 3)
                    RoundedBox {
                        required property string modelData
                        width: 18
                        height: 3
                        radius: 2
                        color: Theme.role(modelData)
                    }
                }
            }
            HoverHandler { id: hover }
            TapHandler { gesturePolicy: TapHandler.ReleaseWithinBounds; onTapped: grid.picked(cell.modelData) }
        }
    }
}
