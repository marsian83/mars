pragma ComponentBehavior: Bound
import QtQuick

PagerPage {
    id: shotPage

    property real gutter: 0
    readonly property alias picture: zoomableShot

    onCurrentChanged: if (!current) zoomableShot.fit()

    ZoomableShot {
        id: zoomableShot
        anchors.fill: parent
        gutter: shotPage.gutter
        shot: shotPage.entry ?? ({})
        shotPath: StoreShots.pathOf(shotPage.entry?.url ?? "")
    }
}
