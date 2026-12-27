pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: marquee

    property string text
    property real maxWidth: 240
    property bool running: false
    property bool hovered: false
    property color color: Theme.fg
    property alias font: label.font
    property alias num: label.num

    readonly property int pxPerSecond: 28
    readonly property int pauseMs: 2600
    readonly property int hoverMs: 300
    readonly property int passesPerText: 2
    readonly property int loopGap: 24
    readonly property int fadePx: 14
    readonly property int longestLine: 4096

    readonly property real devicePixel: 1 / (Window.window ? Window.window.devicePixelRatio : 1)
    readonly property real textWidth: label.implicitWidth
    readonly property bool overflows: textWidth > maxWidth
    readonly property bool scrolls: overflows && !Tokens.reducedMotion
    readonly property bool mapped: OnScreen.shown
    readonly property real lineWidth: Math.min(Math.ceil(textWidth / devicePixel) * devicePixel, longestLine)
    readonly property real loopLength: lineWidth + Math.round(loopGap / devicePixel) * devicePixel
    readonly property real distanceFromRest: Math.min(offset, loopLength - offset)
    readonly property bool canPass: running && mapped && scrolls
    readonly property bool due: canPass && (passesLeft > 0 || hovered)
    property int passesLeft: passesPerText
    property real offset: 0
    property real _began: 0

    implicitWidth: Math.min(textWidth, maxWidth)
    implicitHeight: label.implicitHeight

    onTextChanged: startOver()
    onMappedChanged: startOver()
    onDueChanged: due ? pauseBeforePass() : pause.stop()

    function startOver(): void {
        stepper.stop()
        pause.stop()
        offset = 0
        passesLeft = passesPerText
        pauseBeforePass()
    }

    function pauseBeforePass(): void {
        if (due && !stepper.running)
            pause.start()
    }

    function beginPass(): void {
        if (stepper.running)
            return
        pause.stop()
        _began = Clock.monotonic()
        stepper.start()
    }

    function endPass(): void {
        stepper.stop()
        offset = 0
        passesLeft = Math.max(0, passesLeft - 1)
        pauseBeforePass()
    }

    Timer {
        id: pause
        interval: marquee.pauseMs
        onTriggered: marquee.beginPass()
    }

    Timer {
        interval: marquee.hoverMs
        running: marquee.hovered && marquee.canPass
        onTriggered: marquee.beginPass()
    }

    Timer {
        id: stepper
        interval: Math.max(1, Math.round(1000 * marquee.devicePixel / marquee.pxPerSecond))
        repeat: true
        onTriggered: {
            const moved = (Clock.monotonic() - marquee._began) * marquee.pxPerSecond
            const snapped = Math.floor(moved / marquee.devicePixel) * marquee.devicePixel
            if (snapped >= marquee.loopLength)
                marquee.endPass()
            else
                marquee.offset = snapped
        }
    }

    Txt {
        id: label
        width: marquee.width
        height: marquee.height
        visible: !marquee.scrolls
        elide: Text.ElideRight
        text: marquee.text
        color: marquee.color
    }

    Loader {
        anchors.fill: parent
        active: marquee.scrolls
        sourceComponent: ShaderEffect {
            readonly property Item source: line
            readonly property real fade: marquee.fadePx
            readonly property real span: marquee.width
            readonly property real fadeLeft: Math.min(1, marquee.distanceFromRest / marquee.fadePx)
            readonly property real slid: marquee.offset
            readonly property real lineSpan: marquee.lineWidth
            readonly property real loop: marquee.loopLength
            PixelSnap.active: true
            fragmentShader: "qrc:/shaders/marquee.frag.qsb"

            Txt {
                id: line
                width: marquee.lineWidth
                height: marquee.height
                visible: false
                layer.enabled: true
                elide: Text.ElideRight
                text: marquee.text
                color: marquee.color
                font: label.font
            }
        }
    }
}
