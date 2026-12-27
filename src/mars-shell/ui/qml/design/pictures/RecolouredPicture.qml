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
    property real darken: 0
    property real blur: 0
    readonly property int status: image.status
    readonly property size natural: Qt.size(image.implicitWidth, image.implicitHeight)
    readonly property real ratio: Shell.devicePixelRatio(picture)
    readonly property size decodedPixels: pixelSize.width > 0 ? pixelSize : Qt.size(Math.ceil(width * ratio), Math.ceil(height * ratio))
    readonly property real coverScale: natural.width > 0 && natural.height > 0 ? Math.max(width / natural.width, height / natural.height) : 0
    readonly property size shown: fit || coverScale <= 0 ? Qt.size(1, 1)
        : Qt.size(width / (natural.width * coverScale), height / (natural.height * coverScale))
    readonly property real blurSigma: blurring.value * Tokens.wallpaperBlurMostShare * natural.width * shown.width
    readonly property real blurShrink: Math.min(1, Math.pow(2, -Math.floor(Math.log2(Math.max(1, blurSigma / Tokens.wallpaperBlurTexels)))))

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
    Spring {
        id: darkening
        essential: true
        feel: Tokens.wallpaperFeel
        target: picture.darken
    }
    Spring {
        id: blurring
        essential: true
        feel: Tokens.wallpaperFeel
        target: picture.blur
    }
    Loader {
        id: blurred
        visible: false
        active: image.status === Image.Ready && picture.blurSigma > 0
        sourceComponent: BlurredCopy {
            width: image.implicitWidth
            height: image.implicitHeight
            source: image
            hidesSource: false
            sigma: picture.blurSigma
            shrink: picture.blurShrink
        }
    }
    RecolourEffect {
        anchors.fill: parent
        visible: image.status === Image.Ready
        source: image
        blurredSource: blurred.item ? (blurred.item as BlurredCopy).texture : image
        blurShare: blurred.item ? 1 : 0
        brightness: 1 - darkening.value * (1 - Tokens.wallpaperDarkestBrightness)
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
