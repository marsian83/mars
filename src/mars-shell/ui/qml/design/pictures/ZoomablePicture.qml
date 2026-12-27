pragma ComponentBehavior: Bound
import QtQuick

Zoomable {
    id: zoomable

    required property var file
    property bool live: true
    property alias size: picture.size
    property alias nearby: picture.nearby
    property alias shared: picture.shared
    property alias marksMissing: picture.marksMissing
    property alias waitsForClick: picture.waitsForClick
    property alias drawsPicture: picture.visible
    readonly property alias loading: picture.loading
    readonly property alias pictureFitted: picture.painted
    property bool deep: false
    property int settledSize: 0
    readonly property int wantedSize: Math.max(width, height)
    readonly property int resizeRestMs: 150
    readonly property string path: file?.path ?? ""

    fitted: pictureFitted
    onPathChanged: {
        fit()
        deep = false
    }
    onZoomChanged: if (zoom > 1) deep = file?.animated !== true
    onWantedSizeChanged: settledSize > 0 ? resized.restart() : settle()

    function settle(): void {
        settledSize = wantedSize
    }

    Timer { id: resized; interval: zoomable.resizeRestMs; onTriggered: zoomable.settle() }

    FilePicture {
        id: picture
        anchors.fill: parent
        file: zoomable.file
        size: zoomable.settledSize
        large: true
        depth: zoomable.deep ? Tokens.viewerDeepest : 1
        plays: zoomable.live
        marksMissing: false
    }
}
