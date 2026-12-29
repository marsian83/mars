pragma ComponentBehavior: Bound
import QtQuick

RoundedBox {
    id: mark

    property real progress: -1
    signal stopAsked()

    readonly property real glyphSize: 22 * TextZoom.factor
    readonly property real wordsSize: Tokens.body
    readonly property real groundAlpha: 0.45
    readonly property real ringInset: 3
    readonly property bool stoppable: progress >= 0
    readonly property bool showsStop: stoppable && hover.hovered

    implicitWidth: 46 * TextZoom.factor
    implicitHeight: 46 * TextZoom.factor
    radius: width / 2
    color: Qt.rgba(0, 0, 0, groundAlpha)

    ProgressRing {
        anchors.fill: parent
        anchors.margins: mark.ringInset
        progress: mark.progress
    }
    SwapGlyph {
        anchors.centerIn: parent
        visible: !mark.stoppable || mark.showsStop
        glyph: mark.showsStop ? Tokens.glyphClose : Tokens.glyphPlay
        swap: GlyphSwap { among: [Tokens.glyphPlay, Tokens.glyphClose] }
        color: "white"
        font.pixelSize: mark.glyphSize
    }
    Txt {
        anchors.centerIn: parent
        visible: mark.stoppable && !mark.showsStop
        num: true
        text: `${Math.round(mark.progress * 100)}%`
        color: "white"
        size: mark.wordsSize
        font.weight: Font.DemiBold
    }
    HoverHandler {
        id: hover
        enabled: mark.stoppable
        cursorShape: Qt.PointingHandCursor
    }
    TapHandler {
        enabled: mark.stoppable
        gesturePolicy: TapHandler.ReleaseWithinBounds
        onTapped: mark.stopAsked()
    }
}
