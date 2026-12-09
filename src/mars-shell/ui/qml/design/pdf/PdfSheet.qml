pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: sheet

    required property PdfDocument document
    required property int index
    property string standIn: ""
    property real renderWidth: width
    property bool shadowed: true
    readonly property bool drawn: page.status === Image.Ready

    Shadow {
        visible: sheet.shadowed
        card: sheet
        radius: 0
        layers: Tokens.shadowPacked
        room: Tokens.shadowPackedRoom
    }
    Rectangle {
        anchors.fill: parent
        color: Tokens.pdfPaper
    }
    Image {
        anchors.fill: parent
        visible: !sheet.drawn && sheet.standIn !== ""
        source: visible ? Shell.fileUrl(sheet.standIn) : ""
        asynchronous: true
        fillMode: Image.Stretch
    }
    Image {
        id: page
        anchors.fill: parent
        source: sheet.document.status === PdfDocument.Ready ? sheet.document.pageSource(sheet.index) : ""
        sourceSize.width: Math.ceil(sheet.renderWidth * Shell.devicePixelRatio(sheet))
        asynchronous: true
        retainWhileLoading: true
        smooth: true
        mipmap: sheet.renderWidth > sheet.width
    }
}
