pragma ComponentBehavior: Bound
import QtQuick

RoundedBox {
    id: listCard

    required property string title
    required property var rows
    property string sub
    property int iconSize: Tokens.storeRowIcon
    property bool lines: true
    signal aimed(Item source, list<Item> parts, real corner, string id)
    signal picked(Item source, list<Item> parts, real corner, string id)
    signal installAsked(string id)

    readonly property int padTop: 18
    readonly property int padSide: 14
    readonly property int titleInset: 6
    readonly property int padBottom: 10

    implicitHeight: column.implicitHeight + padTop + padBottom
    Concentric.minimum: Tokens.control
    radius: Concentric.largest
    color: Theme.alpha(Theme.fg, Tokens.fill)

    Column {
        id: column
        x: listCard.padSide
        y: listCard.padTop
        width: listCard.width - 2 * listCard.padSide

        Txt {
            x: listCard.titleInset
            width: parent.width - 2 * listCard.titleInset
            bottomPadding: listCard.sub !== "" ? 0 : Tokens.gap
            role: "headline"
            wrapMode: Text.Wrap
            maximumLineCount: 2
            elide: Text.ElideRight
            text: listCard.title
        }
        Txt {
            x: listCard.titleInset
            width: parent.width - 2 * listCard.titleInset
            visible: listCard.sub !== ""
            bottomPadding: Tokens.gap
            role: "sub"
            wrapMode: Text.Wrap
            text: listCard.sub
        }
        Repeater {
            model: listCard.rows
            AppRow {
                required property var modelData
                width: column.width
                row: modelData
                iconSize: listCard.iconSize
                line: listCard.lines ? modelData.summary ?? "" : ""
                onAimed: (source, parts, corner, id) => listCard.aimed(source, parts, corner, id)
                onPicked: (source, parts, corner, id) => listCard.picked(source, parts, corner, id)
                onInstallAsked: id => listCard.installAsked(id)
            }
        }
    }
}
