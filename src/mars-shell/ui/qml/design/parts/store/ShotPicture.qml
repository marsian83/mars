pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: shotPicture

    property string path
    property string blurhash
    Concentric.minimum: Tokens.small
    property real radius: Concentric.largest
    property color ground: "transparent"
    property bool decoding: false
    readonly property bool arrived: arrival.value >= 1
    readonly property bool landing: arrival.running

    function follow(status: int): void {
        const waited = decoding
        decoding = status === Image.Loading
        if (status !== Image.Ready || !waited)
            arrival.jump(status === Image.Ready ? 1 : 0)
    }

    RoundedBox {
        anchors.fill: parent
        radius: shotPicture.radius
        color: shotPicture.ground
        opacity: 1 - arrival.value
    }

    RoundImage {
        anchors.fill: parent
        radius: shotPicture.radius
        asynchronous: false
        opacity: 1 - arrival.value
        source: shotPicture.blurhash !== "" ? "image://blurhash/" + encodeURIComponent(shotPicture.blurhash) : ""
    }

    RoundImage {
        id: picture
        anchors.fill: parent
        radius: shotPicture.radius
        opacity: arrival.value
        sourceSize: Qt.size(0, Math.ceil(Tokens.storeShotDecodeHeight * Shell.devicePixelRatio(shotPicture)))
        source: shotPicture.path !== "" ? "file://" + shotPicture.path : ""
        onStatusChanged: shotPicture.follow(picture.status)
    }

    Spring {
        id: arrival
        feel: Feels.fade
        target: picture.status === Image.Ready ? 1 : 0
    }
}
