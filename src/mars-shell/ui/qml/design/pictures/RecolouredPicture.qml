pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: picture

    property url source
    property bool load: true
    property list<string> colours: []
    property bool recolour: false
    property real strength: Tokens.recolourStrength
    property real from: 0
    property real radius: Concentric.largest
    property bool fit: false
    property bool bare: false
    property bool shared: false
    property DepthPose parallax: null
    property url depthMapSource
    property size pixelSize: Qt.size(0, 0)
    property bool resizes: false
    readonly property int status: image.status
    readonly property size natural: Qt.size(image.implicitWidth, image.implicitHeight)
    readonly property real ratio: Shell.devicePixelRatio(picture)
    readonly property size decodedPixels: pixelSize.width > 0 ? pixelSize : Qt.size(Math.ceil(width * ratio), Math.ceil(height * ratio))
    readonly property real coverScale: natural.width > 0 && natural.height > 0 ? Math.max(width / natural.width, height / natural.height) : 0
    readonly property size shown: fit || coverScale <= 0 ? Qt.size(1, 1)
        : Qt.size(width / (natural.width * coverScale), height / (natural.height * coverScale))

    Concentric.minimum: Tokens.small

    RoundedBox {
        anchors.fill: parent
        radius: picture.radius
        visible: !picture.bare && image.status !== Image.Ready
        color: Theme.alpha(Theme.fg, Tokens.fill)
    }
    Image {
        id: image
        visible: false
        source: picture.load ? picture.source : ""
        sourceSize: Qt.size(picture.decodedPixels.width, picture.fit ? 0 : picture.decodedPixels.height)
        fillMode: picture.fit ? Image.PreserveAspectFit : Image.PreserveAspectCrop
        cache: picture.shared
        asynchronous: true
        smooth: true
        mipmap: picture.resizes
    }
    RecolourEffect {
        anchors.fill: parent
        visible: image.status === Image.Ready
        source: image
        colours: picture.colours
        strength: picture.recolour && picture.colours.length ? picture.strength : 0
        from: picture.from
        radius: picture.radius
        cropOrigin: Qt.point((1 - picture.shown.width) / 2, (1 - picture.shown.height) / 2)
        cropSize: picture.shown
        parallax: picture.parallax
        depthMapSource: picture.depthMapSource
    }
}
