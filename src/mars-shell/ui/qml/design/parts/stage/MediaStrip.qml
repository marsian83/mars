pragma ComponentBehavior: Bound
import QtQuick

ListView {
    id: strip

    property list<string> stills: []
    property int at: -1
    property real towardNext: 0
    property bool placed: false
    property bool waits: false
    signal picked(int index)

    readonly property real pitch: Tokens.viewerStripThumb + spacing

    function look(by: real): void {
        middle.target = Math.max(0, Math.min(count - 1, middle.target + by))
    }
    function wheeled(pixels: point, angle: point): void {
        if (pixels.x !== 0 || pixels.y !== 0)
            look(-(pixels.x + pixels.y) / pitch)
        else
            look(-(angle.x + angle.y) / Tokens.wheelNotch * Tokens.viewerStripPerNotch)
    }
    function place(): void {
        contentX = originX - leftMargin + middle.value * pitch
    }

    visible: stills.length > 1
    orientation: ListView.Horizontal
    interactive: false
    height: Tokens.viewerStripThumb + 2 * Tokens.pad
    spacing: Tokens.viewerStripGap
    model: stills
    leftMargin: (width - Tokens.viewerStripThumb) / 2
    rightMargin: leftMargin

    onAtChanged: {
        if (at < 0) {
            placed = false
        } else if (placed) {
            middle.target = at
        } else {
            placed = true
            middle.jump(at)
        }
    }
    onTowardNextChanged: if (at >= 0) middle.jump(at + towardNext)
    onModelChanged: place()
    onWidthChanged: place()
    onOriginXChanged: place()

    Spring {
        id: middle
        feel: Feels.glide
        onValueChanged: strip.place()
    }

    WheelHandler {
        target: null
        orientation: Qt.Horizontal | Qt.Vertical
        acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad
        onWheel: event => strip.wheeled(event.pixelDelta, event.angleDelta)
    }

    delegate: Item {
        id: cell
        required property string modelData
        required property int index
        property bool arrived: false
        width: Tokens.viewerStripThumb
        height: strip.height
        opacity: index === strip.at ? 1 : hover.hovered ? Tokens.viewerStripHovered : Tokens.viewerStripAside
        Item {
            y: Tokens.pad
            width: Tokens.viewerStripThumb
            height: Tokens.viewerStripThumb
            RoundedBox {
                anchors.fill: parent
                radius: Tokens.small
                color: Qt.rgba(1, 1, 1, Tokens.viewerStripBlank)
            }
            RoundImage {
                id: thumbImage
                anchors.fill: parent
                radius: Tokens.small
                source: strip.waits && !cell.arrived ? "" : Shell.fileUrl(cell.modelData)
                onStatusChanged: if (status === Image.Ready) cell.arrived = true
            }
            FocusRing {
                visible: cell.index === strip.at
                around: thumbImage
                cornerRadius: Tokens.small
            }
            HoverHandler { id: hover; cursorShape: Qt.PointingHandCursor }
            TapHandler {
                gesturePolicy: TapHandler.ReleaseWithinBounds
                onTapped: strip.picked(cell.index)
            }
        }
    }
}
