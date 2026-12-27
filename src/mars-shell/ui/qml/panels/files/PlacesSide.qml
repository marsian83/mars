pragma ComponentBehavior: Bound
import QtQuick

RowGroup {
    id: side

    required property FileBrowser browser
    property var sections: []
    property list<string> skipped: []
    default property alias tail: tailHolder.data
    property alias foot: bottomHolder.data
    readonly property real rowWidth: width - 2 * Tokens.pad

    onMoved: row => {
        if (!ListKeys.holds(scroll, row))
            return
        scroll.reveal(row, false)
    }

    ScrollBox {
        id: scroll
        anchors.fill: parent
        anchors.margins: Tokens.pad
        anchors.bottomMargin: Tokens.pad + bottomHolder.height

        Item {
            visible: asking.name !== ""
            width: asking.width
            height: asking.height + Tokens.pad
            AskingAppLine {
                id: asking
                most: side.width - 2 * Tokens.pad
                name: side.browser.asker.name ?? ""
                icon: side.browser.asker.icon ?? ""
                title: side.browser.asker.title ?? ""
            }
        }

        Repeater {
            model: side.sections.filter(section => side.skipped.indexOf(section.kind) < 0)
            Item {
                id: section
                required property var modelData
                required property int index
                readonly property bool pinned: modelData.kind === "pinned"
                readonly property bool hintShown: pinned && modelData.places.length === 0
                width: side.rowWidth
                height: rows.height

                DropZone {
                    anchors.fill: parent
                    bare: true
                    enabled: section.pinned
                    onDropped: path => {
                        side.browser.pin(path)
                        side.browser.dragPeek.end(true)
                    }
                }
                Column {
                    id: rows
                    width: section.width

                    Header {
                        visible: section.modelData.title !== "" && (section.modelData.places.length > 0 || section.hintShown)
                        height: visible ? implicitHeight : 0
                        first: section.index === 0
                        inset: Tokens.relatedGap
                        text: section.modelData.title
                    }
                    Repeater {
                        model: section.modelData.places
                        PlaceRow {
                            required property var modelData
                            browser: side.browser
                            name: modelData.name
                            glyph: modelData.glyph
                            path: modelData.path ?? ""
                            choices: section.pinned ? [["Unpin", () => side.browser.unpin(path)]] : []
                            onClicked: side.browser.goTo(path)
                        }
                    }
                    Txt {
                        visible: section.hintShown
                        width: section.width
                        leftPadding: Tokens.relatedGap
                        rightPadding: Tokens.relatedGap
                        horizontalAlignment: Text.AlignLeft
                        wrapMode: Text.Wrap
                        role: "caption"
                        text: "Drag a folder here, or right-click one and choose Pin to the sidebar"
                    }
                }
            }
        }
        Column {
            id: tailHolder
            width: side.rowWidth
        }
    }
    Item {
        id: bottomHolder
        anchors.bottom: parent.bottom
        anchors.bottomMargin: Tokens.pad
        x: Tokens.pad
        width: side.rowWidth
        height: childrenRect.height
    }
}
