pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: pages

    required property PdfDocument document
    property string standIn: ""
    property real zoom: 1
    property bool zooms: true
    property real side: Tokens.pdfSide
    property real gap: Tokens.pdfPageGap
    readonly property int count: document.count
    readonly property int current: Math.max(0, list.indexAt(list.width / 2, list.contentY + list.height / 3))
    readonly property real fitWidth: Math.max(1, width - 2 * side)
    readonly property real widestPoints: Math.max(1, document.widestPage.width)
    readonly property real renderZoom: Math.pow(Tokens.viewerZoomStep, Math.ceil(Math.log(zoom) / Math.log(Tokens.viewerZoomStep) - 0.01))
    readonly property real wheelNotch: 120
    readonly property real touchpadPxPerStep: 20
    readonly property real contentWide: fitWidth * zoom + 2 * side

    function sizeOf(index: int): size {
        const points = document.pageSizes[index] ?? Qt.size(widestPoints, widestPoints)
        const width = fitWidth * zoom * points.width / widestPoints
        return Qt.size(width, width * points.height / Math.max(1, points.width))
    }
    function toPage(index: int, animate: bool): void {
        const item = list.itemAtIndex(index)
        if (!item) {
            list.positionViewAtIndex(index, ListView.Beginning)
            return
        }
        glide.to(item.y - gap, animate)
    }
    function pageBy(steps: int): void {
        toPage(Math.max(0, Math.min(count - 1, current + steps)), true)
    }
    function scrollBy(pixels: real): void {
        glide.to(list.contentY + pixels, true)
    }
    function toEnd(last: bool): void {
        glide.to(last ? list.contentHeight + list.originY : list.originY, true)
    }
    function zoomAt(wanted: real, x: real, y: real): void {
        const next = Math.max(Tokens.pdfLeastZoom, Math.min(Tokens.pdfMostZoom, wanted))
        const index = list.indexAt(list.contentX + x, list.contentY + y)
        const before = list.itemAtIndex(index)
        const share = before ? (list.contentY + y - before.y) / Math.max(1, before.height) : 0
        const across = (list.contentX + x) / Math.max(1, list.contentWidth)
        glide.stop()
        zoom = next
        list.forceLayout()
        const after = list.itemAtIndex(index)
        if (after)
            list.contentY = after.y + share * after.height - y
        list.contentX = Math.max(0, Math.min(list.contentWidth - list.width, across * list.contentWidth - x))
    }
    function zoomBy(steps: real, x: real, y: real): void {
        zoomAt(zoom * Math.pow(Tokens.viewerZoomStep, steps), x, y)
    }
    function scrolled(pixels: point, angle: point, phased: bool, at: point, zooms: bool): void {
        if (zooms && pages.zooms)
            zoomBy(pixels.y !== 0 ? pixels.y / touchpadPxPerStep : angle.y / wheelNotch, at.x, at.y)
        else if (phased || pixels.y !== 0 || pixels.x !== 0)
            moveBy(-pixels.x, -pixels.y)
        else
            scrollBy(-angle.y / wheelNotch * Tokens.pdfLineStep)
    }
    function moveBy(across: real, down: real): void {
        glide.stop()
        elastic.scrollBy(down)
        list.contentX = Math.max(0, Math.min(list.contentWidth - list.width, list.contentX + across))
    }
    function lifted(): void {
        elastic.lift()
    }
    function fit(): void {
        zoomAt(1, list.width / 2, 0)
    }
    function zoomedByKey(event: KeyEvent): bool {
        if (!zooms)
            return false
        if (event.key === Qt.Key_Plus || event.key === Qt.Key_Equal)
            zoomBy(1, width / 2, height / 2)
        else if (event.key === Qt.Key_Minus)
            zoomBy(-1, width / 2, height / 2)
        else if (event.key === Qt.Key_0)
            fit()
        else
            return false
        return true
    }

    Elastic {
        id: elastic
        anchors.fill: parent
        flickable: list
        ListView {
            id: list
            width: pages.width
            height: pages.height
            clip: true
            model: pages.document.count
            spacing: pages.gap
            topMargin: pages.gap
            bottomMargin: pages.gap
            contentWidth: Math.max(width, pages.contentWide)
            flickableDirection: Flickable.AutoFlickIfNeeded
            boundsBehavior: Flickable.StopAtBounds
            keyNavigationEnabled: false
            cacheBuffer: Math.max(0, height)
            onContentWidthChanged: returnToBounds()
            onWidthChanged: returnToBounds()
            delegate: Item {
                id: row
                required property int index
                readonly property size shown: pages.sizeOf(index)
                width: list.contentWidth
                height: shown.height
                PdfSheet {
                    anchors.horizontalCenter: parent.horizontalCenter
                    width: row.shown.width
                    height: row.shown.height
                    index: row.index
                    document: pages.document
                    renderWidth: width * pages.renderZoom / pages.zoom
                    standIn: row.index === 0 ? pages.standIn : ""
                }
            }
        }
    }
    Glide {
        id: glide
        flickable: list
    }
    ScrollIndicator {
        flickable: list
    }
    WheelHandler {
        id: wheelZoom
        target: null
        enabled: pages.zooms
        acceptedModifiers: Qt.ControlModifier
        onWheel: event => pages.zoomBy(event.angleDelta.y / pages.wheelNotch, wheelZoom.point.position.x, wheelZoom.point.position.y)
    }
    PinchHandler {
        id: pinch
        enabled: pages.zooms
        target: null
        property real pinchedFrom: 1
        onActiveChanged: if (active) pinchedFrom = pages.zoom
        onActiveScaleChanged: if (active) pages.zoomAt(pinchedFrom * activeScale, centroid.position.x, centroid.position.y)
    }
}
