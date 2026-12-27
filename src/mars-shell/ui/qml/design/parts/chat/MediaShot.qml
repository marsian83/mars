pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: shot

    readonly property real corner: Concentric.largest

    Concentric.minimum: Tokens.small

    property string source
    property string thumb
    property string loopFile
    property bool sticker: false
    property bool playMark: false
    property string badge
    property real progress: -1
    property string more
    property bool clickable: true
    property bool moving: false
    property bool animatedFile: false
    property bool started: false
    readonly property bool waitsForClick: Tokens.reducedMotion && !started
    readonly property bool plays: moving && !waitsForClick
    signal clicked()
    signal stopAsked()

    readonly property real reach: 6 * TextZoom.factor
    readonly property real above: 2 * TextZoom.factor
    readonly property real below: 4 * TextZoom.factor
    readonly property real groundAlpha: 0.06
    readonly property real thumbShare: 0.25
    readonly property real badgeMargin: 6
    readonly property real badgePadX: 7
    readonly property real badgePadY: 1
    readonly property real badgeAlpha: 0.5
    readonly property real moreText: 26
    readonly property bool shown: full.status === Image.Ready

    onMovingChanged: if (!moving) started = false

    RoundedBox {
        anchors.fill: parent
        radius: shot.corner
        visible: !shot.sticker && !shot.shown
        color: Theme.alpha(Theme.fg, shot.groundAlpha)
    }
    Image {
        anchors.fill: parent
        visible: shot.sticker && !shot.shown && shot.thumb !== ""
        source: visible ? "file://" + shot.thumb : ""
        fillMode: Image.PreserveAspectFit
        asynchronous: true
        smooth: true
    }
    RoundImage {
        anchors.fill: parent
        visible: !shot.sticker && !shot.shown && shot.thumb !== ""
        source: visible ? "file://" + shot.thumb : ""
    }
    AnimatedImage {
        id: full
        anchors.fill: parent
        visible: shot.sticker
        source: shot.source !== "" && shot.sticker ? "file://" + shot.source : ""
        fillMode: Image.PreserveAspectFit
        playing: shot.plays && visible
        asynchronous: true
        smooth: true
    }
    RoundImage {
        anchors.fill: parent
        visible: !shot.sticker && shot.source !== ""
        source: visible ? "file://" + shot.source : ""
        animated: shot.animatedFile
        playing: shot.plays
    }
    VideoFeed {
        anchors.fill: parent
        visible: shot.loopFile !== ""
        source: shot.loopFile
        paused: !shot.plays
        fill: true
        radius: shot.corner
    }
    MediaMark {
        id: mark
        visible: shot.playMark || mark.stoppable
        anchors.centerIn: parent
        progress: shot.progress
        onStopAsked: shot.stopAsked()
    }
    RoundedBox {
        visible: shot.badge !== ""
        x: shot.badgeMargin
        y: shot.height - height - shot.badgeMargin
        width: badgeWords.implicitWidth + 2 * shot.badgePadX
        height: badgeWords.implicitHeight + 2 * shot.badgePadY
        radius: height / 2
        color: Qt.rgba(0, 0, 0, shot.badgeAlpha)
        Txt {
            id: badgeWords
            anchors.centerIn: parent
            role: "caption"
            num: true
            text: shot.badge
            color: "white"
        }
    }
    RoundedBox {
        visible: shot.more !== ""
        anchors.fill: parent
        radius: shot.corner
        color: Qt.rgba(0, 0, 0, mark.groundAlpha)
        Txt {
            anchors.centerIn: parent
            text: shot.more
            color: "white"
            size: shot.moreText
            font.weight: Font.DemiBold
        }
    }
    HoverHandler {
        enabled: shot.clickable || startsSticker.enabled
        cursorShape: Qt.PointingHandCursor
    }
    TapHandler {
        enabled: shot.clickable
        gesturePolicy: TapHandler.ReleaseWithinBounds
        onTapped: shot.clicked()
    }
    TapHandler {
        id: startsSticker
        enabled: shot.sticker && shot.moving && Tokens.reducedMotion
        gesturePolicy: TapHandler.ReleaseWithinBounds
        onTapped: shot.started = !shot.started
    }
}
