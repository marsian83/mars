pragma ComponentBehavior: Bound
import QtQuick
import QtMultimedia

PagerPage {
    id: messagePage

    property real gutter: 0
    property bool live: true
    property bool film: false
    property bool playing: false
    readonly property alias picture: shownMessage
    readonly property alias output: videoOutput

    onCurrentChanged: if (!current) shownMessage.fit()

    ViewerPicture {
        id: shownMessage
        anchors.fill: parent
        gutter: messagePage.gutter
        message: messagePage.entry ?? ({})
        live: messagePage.current && messagePage.live
        playing: messagePage.current && messagePage.playing
        VideoOutput {
            id: videoOutput
            anchors.fill: parent
            visible: messagePage.current && messagePage.film
        }
    }
}
