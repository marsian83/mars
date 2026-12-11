pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: viewerPdf

    required property var row
    property bool chromeShown: true
    property bool listShown: false
    readonly property alias pages: pages
    readonly property alias document: opened
    readonly property bool listable: document.count > 1
    readonly property string trouble: document.status === PdfDocument.Locked ? "This PDF is locked with a password"
                                    : document.status === PdfDocument.Failed ? "This PDF can't be opened" : ""

    PdfDocument {
        id: opened
        path: viewerPdf.row.path ?? ""
    }
    PdfPages {
        id: pages
        anchors.fill: parent
        document: opened
        standIn: viewerPdf.row.thumb ?? ""
    }
    Txt {
        anchors.centerIn: parent
        visible: viewerPdf.trouble !== ""
        role: "empty"
        text: viewerPdf.trouble
    }
    Glass {
        anchors.right: parent.right
        anchors.top: parent.top
        anchors.bottom: parent.bottom
        anchors.margins: Tokens.pad
        width: Tokens.pdfListWidth
        visible: opacity > 0
        opacity: viewerPdf.listShown && viewerPdf.listable ? 1 : 0
        Behavior on opacity { NumberAnimation { duration: Tokens.stateMs } }
        Loader {
            width: Tokens.pdfListWidth
            height: parent.height
            active: parent.visible
            sourceComponent: PdfPageList {
                document: opened
                current: pages.current
                onPicked: index => pages.toPage(index, true)
            }
        }
    }
    PdfControls {
        anchors.horizontalCenter: pages.horizontalCenter
        anchors.bottom: parent.bottom
        anchors.bottomMargin: Tokens.pad
        visible: opacity > 0 && opened.status === PdfDocument.Ready
        opacity: viewerPdf.chromeShown ? 1 : 0
        Behavior on opacity { NumberAnimation { duration: Tokens.stateMs } }
        zoom: pages.zoom
        current: pages.current
        count: opened.count
        listShown: viewerPdf.listShown
        onZoomedBy: steps => pages.zoomBy(steps, pages.width / 2, pages.height / 2)
        onFitted: pages.fit()
        onListToggled: viewerPdf.listShown = !viewerPdf.listShown
    }
}
