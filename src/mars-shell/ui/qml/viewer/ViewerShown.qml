pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: shown

    required property var row
    property bool live: false
    property bool animated: false
    property real gutter: 0
    property bool chromeShown: true
    readonly property bool isPdf: (row.kind ?? "") === "pdf"
    readonly property ZoomablePicture picture: content.item as ZoomablePicture
    readonly property ViewerPdf pdf: content.item as ViewerPdf
    readonly property rect shownRect: picture ? picture.shownRect : Qt.rect(0, 0, width, height)
    readonly property bool loading: picture?.loading ?? false
    readonly property bool zoomedIn: picture ? picture.zoom > 1 : false

    function scrolled(pixels: point, angle: point, phased: bool, at: point, zooms: bool): void {
        if (pdf)
            pdf.pages.scrolled(pixels, angle, phased, at, zooms)
        else if (picture)
            picture.scrolled(pixels, angle, phased, at)
    }
    function lifted(): void {
        if (pdf)
            pdf.pages.lifted()
    }
    function zoomedByKey(event: KeyEvent): bool {
        return pdf ? pdf.pages.zoomedByKey(event) : picture ? picture.zoomedByKey(event) : false
    }

    Loader {
        id: content
        anchors.fill: parent
        sourceComponent: shown.row.path === undefined ? null : shown.isPdf ? pdfShown : pictureShown
    }
    Component {
        id: pictureShown
        ZoomablePicture {
            gutter: shown.gutter
            file: Object.assign({}, shown.row, { image: true, animated: shown.animated })
            live: shown.live
            waitsForClick: false
        }
    }
    Component {
        id: pdfShown
        ViewerPdf {
            row: shown.row
            chromeShown: shown.chromeShown
        }
    }
}
