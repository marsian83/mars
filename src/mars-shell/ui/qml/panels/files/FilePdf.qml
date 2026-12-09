pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: filePdf

    required property string path
    property string standIn: ""
    readonly property alias document: opened
    readonly property alias pages: pages
    readonly property real ratio: document.widestPage.height > 0 ? document.widestPage.width / document.widestPage.height : 0

    PdfDocument {
        id: opened
        path: filePdf.path
    }
    PdfPages {
        id: pages
        anchors.fill: parent
        document: opened
        standIn: filePdf.standIn
        zooms: false
        side: Tokens.pdfRailInset * 2 + Tokens.pdfRailDot
    }
    PdfRail {
        anchors.right: parent.right
        anchors.rightMargin: Tokens.pdfRailInset
        anchors.verticalCenter: parent.verticalCenter
        count: opened.count
        current: pages.current
    }
}
