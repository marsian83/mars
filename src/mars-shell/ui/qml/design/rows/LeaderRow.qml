pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: leader

    property string label
    property string name
    property string amount
    property string glyph
    property var iconNames: null
    property bool selected: false
    readonly property int rowHeight: 28
    signal clicked()

    width: parent ? parent.width : implicitWidth
    implicitHeight: rowHeight

    ListRow {
        id: row
        x: -row.padX
        width: leader.width + 2 * row.padX
        height: leader.height
        padX: Tokens.gap
        selected: leader.selected
        onClicked: leader.clicked()
        Accessible.name: `${leader.label} ${leader.name} ${leader.amount}`

        Txt {
            id: labelText
            anchors.verticalCenter: parent.verticalCenter
            width: Math.min(implicitWidth, parent.width - who.width - Tokens.controlGap)
            role: "sub"
            elide: Text.ElideRight
            text: leader.label
        }
        Row {
            id: who
            anchors.right: parent.right
            anchors.verticalCenter: parent.verticalCenter
            spacing: Tokens.controlGap
            readonly property real nameRoom: leader.width - labelText.implicitWidth - amountText.implicitWidth - (mark.visible ? mark.width + spacing : 0) - 2 * spacing

            Item {
                id: mark
                anchors.verticalCenter: parent.verticalCenter
                visible: picture.visible || markGlyph.text !== ""
                width: Tokens.iconSize
                height: Tokens.iconSize
                AppIcon {
                    id: picture
                    anchors.fill: parent
                    visible: !!leader.iconNames
                    names: leader.iconNames
                    glyph: leader.glyph
                    size: Tokens.iconSize
                }
                Glyph {
                    id: markGlyph
                    anchors.centerIn: parent
                    visible: !picture.visible
                    font.pixelSize: Tokens.iconSize
                    text: leader.glyph
                }
            }
            Txt {
                anchors.verticalCenter: parent.verticalCenter
                width: Math.max(0, Math.min(implicitWidth, who.nameRoom))
                role: "meta"
                color: leader.name === "" ? Theme.alpha(Theme.fg, Tokens.tertiaryAlpha) : Theme.fg
                elide: Text.ElideRight
                text: leader.name === "" ? "—" : leader.name
            }
            Txt {
                id: amountText
                anchors.verticalCenter: parent.verticalCenter
                visible: text !== ""
                role: "meta"
                num: true
                color: Theme.fg
                text: leader.name === "" ? "" : leader.amount
            }
        }
    }
}
