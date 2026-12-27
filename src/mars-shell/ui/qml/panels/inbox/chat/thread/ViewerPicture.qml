pragma ComponentBehavior: Bound
import QtQuick

ZoomablePicture {
    id: picture

    required property var message
    property bool playing: false

    readonly property MessageMedia media: MessageMedia { message: picture.message }
    readonly property bool loops: media.film && !!message.gif
    readonly property size clipFitted: clipFeed.showing ? fittedInside(clipFeed.frameSize) : Qt.size(0, 0)

    function fittedInside(frame: size): size {
        const scale = Math.min(clipFeed.width / frame.width, clipFeed.height / frame.height)
        return Qt.size(frame.width * scale, frame.height * scale)
    }

    file: ({ path: media.still, thumb: media.thumb, image: true, animated: media.animatedFile })
    live: false
    shared: true
    waitsForClick: false
    drawsPicture: !clipFeed.showing && !(media.film && playing)
    fitted: clipFeed.showing ? clipFitted : pictureFitted

    VideoFeed {
        id: clipFeed
        anchors.fill: parent
        source: picture.live && picture.loops ? picture.message.media ?? "" : ""
    }
}
