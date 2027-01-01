pragma ComponentBehavior: Bound
import QtQuick

Column {
    id: join

    required property ScrollBox scroller
    property var rows: []
    property bool shown: false
    readonly property bool up: shown && rows.length > 0
    signal tapped(Item tile)

    function comeIntoView(): void {
        if (up)
            scroller.reveal(join, true)
    }

    visible: up
    topPadding: Tokens.qrAbove
    onUpChanged: if (up) Qt.callLater(join.comeIntoView)

    QrTile {
        id: tile
        anchors.horizontalCenter: parent.horizontalCenter
        rows: join.rows
        clickable: true
        onClicked: join.tapped(tile)
    }
    Footer { horizontalAlignment: Text.AlignHCenter; topPadding: Tokens.qrCaptionGap; text: "Scan to join" }
}
