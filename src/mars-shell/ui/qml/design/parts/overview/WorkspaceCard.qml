pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: card

    required property LiveCapture capture
    required property var workspace
    required property rect place
    required property real zoom
    required property real lens
    required property size monitor
    required property var wallpaper
    required property size wallpaperPixels
    property real steppedBack: 0
    property real barStrip: 0
    property real rounding: 0
    property bool current: false
    property bool shotShown: false
    property bool covered: false
    property string hoverWindow: ""
    property string dragged: ""
    property bool picked: false
    property real slide: 0
    property bool scrollable: false
    property int litBadge: 0
    property int badgeInset: 0
    readonly property var hidden: workspace.hidden
    readonly property real shrink: place.width / Math.max(1, monitor.width)
    Concentric.minimum: Tokens.control
    readonly property real corner: Concentric.largest * zoom * lens
    readonly property real strip: barStrip * shrink
    readonly property var windows: workspace.windows ?? []
    readonly property var framed: capture.framed
    readonly property bool settled: zoom >= 0.999
    readonly property var hovered: settled ? windows.find(w => w.address === hoverWindow) ?? null : null
    readonly property real hoverTint: 0.10
    readonly property int labelDrop: 2
    readonly property real hoverEdge: 0.7
    readonly property real hoverEdgeWidth: 1.5
    readonly property real newDim: 0.55
    readonly property real newMark: 0.8
    readonly property int newMarkSize: 28
    readonly property real nameAlpha: 0.7
    readonly property int nameLeast: 8
    readonly property int nameShare: 12
    readonly property var edgeWidth: ({ current: 2.5, picked: 2, plain: 1 })
    readonly property var edgeAlpha: ({ current: 1, picked: 0.55, plain: 0.12 })
    readonly property string edge: current ? "current" : picked ? "picked" : "plain"

    x: place.x
    y: place.y
    width: place.width
    height: place.height

    function slideOf(w: var): real {
        return w.floating || w.fullscreen ? 0 : slide
    }

    DepthPose {
        id: wallpaperDepth
        hasDepthMap: wallpaperPicture.depthMapSource.toString() !== ""
        back: card.steppedBack
    }
    RoundedBox {
        anchors.fill: parent
        visible: wallpaperPicture.status !== Image.Ready
        radius: card.corner
        color: Theme.bgAlt
    }
    RecolouredPicture {
        id: wallpaperPicture
        anchors.fill: parent
        source: Tokens.wallpaperUrl(card.wallpaper)
        depthMapSource: Tokens.depthMapUrl(card.wallpaper)
        pixelSize: card.wallpaperPixels
        load: card.wallpaperPixels.width > 0
        resizes: true
        radius: card.corner
        bare: true
        shared: true
        parallax: wallpaperDepth
    }
    Item {
        anchors.fill: parent
        clip: true
        Repeater {
            model: card.windows
            Item {
                id: shown
                required property var modelData
                readonly property bool framed: card.framed.includes(modelData.stable_id)
                x: (modelData.x + card.slideOf(modelData)) * card.shrink
                y: modelData.y * card.shrink
                width: modelData.w * card.shrink
                height: modelData.h * card.shrink
                visible: modelData.address !== card.dragged

                RoundedBox {
                    anchors.fill: parent
                    visible: !shown.framed
                    radius: card.rounding * card.shrink
                    color: Theme.bgAlt
                    Text {
                        anchors.centerIn: parent
                        text: shown.modelData.class
                        color: Theme.alpha(Theme.fg, card.nameAlpha)
                        font.family: Tokens.fontText
                        font.pixelSize: Math.max(card.nameLeast, Math.min(Tokens.title, shown.width / card.nameShare))
                        renderType: Text.QtRendering
                    }
                }
                LivePicture {
                    anchors.fill: parent
                    opacity: shown.modelData.opacity
                    capture: card.capture
                    key: shown.modelData.stable_id
                    radius: card.rounding * card.shrink
                    clipRect: Qt.rect(-shown.x, -shown.y, card.width, card.height)
                    clipRadius: card.corner
                    tint: card.hovered === shown.modelData ? Theme.alpha(Theme.fg, card.hoverTint) : "transparent"
                }
            }
        }
    }
    LivePicture {
        anchors.fill: parent
        visible: card.covered
        capture: card.capture
        key: "screen"
        radius: card.corner
        bandTop: card.strip
    }
    LivePicture {
        anchors.fill: parent
        visible: card.current && card.shotShown && card.strip > 0 && card.zoom < 1
        opacity: 1 - card.zoom
        capture: card.capture
        key: "screen"
        radius: card.corner
        bandBottom: card.strip
    }
    RoundedBox {
        anchors.fill: parent
        visible: card.workspace.new === true
        radius: card.corner
        color: Theme.alpha(Theme.bg, card.newDim * card.zoom)
        Text {
            anchors.centerIn: parent
            text: "+"
            color: Theme.alpha(Theme.fg, card.newMark * card.zoom)
            font.family: Tokens.fontGlyph
            font.pixelSize: card.newMarkSize
            renderType: Text.QtRendering
        }
    }
    RingEdge {
        visible: card.hovered !== null
        x: card.hovered ? (card.hovered.x + card.slideOf(card.hovered)) * card.shrink : 0
        y: card.hovered ? card.hovered.y * card.shrink : 0
        width: card.hovered ? card.hovered.w * card.shrink : 0
        height: card.hovered ? card.hovered.h * card.shrink : 0
        radius: card.rounding * card.shrink
        thickness: card.hoverEdgeWidth
        color: Theme.alpha(Theme.fg, card.hoverEdge)
    }
    RingEdge {
        anchors.fill: parent
        radius: card.corner
        thickness: card.edgeWidth[card.edge]
        color: Theme.alpha(Theme.fg, card.edgeAlpha[card.edge] * card.zoom)
    }
    StripBadge {
        x: card.badgeInset * card.lens
        y: card.height / 2
        scale: card.lens
        count: card.hidden.before
        strength: card.zoom
        acts: card.scrollable
        lit: card.litBadge < 0
    }
    StripBadge {
        x: card.width - card.badgeInset * card.lens
        y: card.height / 2
        scale: card.lens
        after: true
        count: card.hidden.after
        strength: card.zoom
        acts: card.scrollable
        lit: card.litBadge > 0
    }
    CardLabel {
        visible: card.zoom > 0.01
        x: card.width / 2
        y: card.height + (PinchMath.label / 2 + card.labelDrop) * card.lens
        scale: card.lens
        text: card.workspace.new ? "new" : card.workspace.label
        filled: card.current
        strong: card.picked
        strength: card.zoom
    }
}
