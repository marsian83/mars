pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: pageList

    required property PdfDocument document
    required property int current
    signal picked(int index)

    readonly property real thumbWidth: width - 2 * Tokens.pdfListGap
    readonly property real widestPoints: Math.max(1, document.widestPage.width)

    onCurrentChanged: list.positionViewAtIndex(current, ListView.Contain)

    MouseArea {
        anchors.fill: parent
        acceptedButtons: Qt.AllButtons
        hoverEnabled: true
    }
    ListView {
        id: list
        anchors.fill: parent
        clip: true
        model: pageList.document.count
        spacing: Tokens.pdfListGap
        topMargin: Tokens.pdfListGap
        bottomMargin: Tokens.pdfListGap
        boundsBehavior: Flickable.StopAtBounds
        keyNavigationEnabled: false
        cacheBuffer: Math.max(0, height)
        delegate: Column {
            id: entry
            required property int index
            readonly property size points: pageList.document.pageSizes[index] ?? Qt.size(1, 1)
            readonly property bool here: index === pageList.current
            x: Tokens.pdfListGap
            width: pageList.thumbWidth
            spacing: Tokens.iconGap
            Item {
                width: parent.width
                height: thumb.height
                RoundedBox {
                    visible: entry.here
                    anchors.centerIn: thumb
                    width: thumb.width + 2 * Tokens.focusRingWidth
                    height: thumb.height + 2 * Tokens.focusRingWidth
                    radius: Tokens.focusRingWidth
                    color: Theme.accent
                }
                PdfSheet {
                    id: thumb
                    anchors.horizontalCenter: parent.horizontalCenter
                    width: entry.width * entry.points.width / pageList.widestPoints
                    height: width * entry.points.height / Math.max(1, entry.points.width)
                    document: pageList.document
                    index: entry.index
                    shadowed: false
                }
                TapHandler {
                    gesturePolicy: TapHandler.ReleaseWithinBounds
                    cursorShape: Qt.PointingHandCursor
                    onTapped: pageList.picked(entry.index)
                }
            }
            Txt {
                width: parent.width
                role: entry.here ? "strong" : "sub"
                num: true
                horizontalAlignment: Text.AlignHCenter
                text: entry.index + 1
            }
        }
    }
}
