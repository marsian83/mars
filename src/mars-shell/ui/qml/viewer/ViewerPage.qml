pragma ComponentBehavior: Bound
import QtQuick

PagerPage {
    id: viewerPage

    property real gutter: 0
    property bool chromeShown: true
    property bool animated: false
    readonly property alias shown: shownFile

    onCurrentChanged: if (!current) shownFile.picture?.fit()

    ViewerShown {
        id: shownFile
        anchors.fill: parent
        gutter: viewerPage.gutter
        row: viewerPage.entry ?? ({})
        animated: viewerPage.current && viewerPage.animated
        live: viewerPage.current
        chromeShown: viewerPage.chromeShown
    }
}
