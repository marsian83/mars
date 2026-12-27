pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: backdrop

    property url cover
    property bool flowing: false
    property real corner: Tokens.card
    property bool frontIsFirst: true
    property real clock: 0

    readonly property real strength: 0.6
    readonly property real blurSigma: 15
    readonly property CoverWash front: frontIsFirst ? first : second
    readonly property CoverWash back: frontIsFirst ? second : first
    readonly property Spring frontAlpha: frontIsFirst ? firstAlpha : secondAlpha
    readonly property Spring backAlpha: frontIsFirst ? secondAlpha : firstAlpha
    readonly property bool blending: firstAlpha.running || secondAlpha.running

    function show(url: url, fade: bool): void {
        if (url === front.source)
            return
        frontIsFirst = !frontIsFirst
        front.source = url
        frontAlpha.jump(fade ? 0 : 1)
        frontAlpha.target = 1
        if (!fade || url.toString() === "") {
            backAlpha.target = 0
            if (!fade)
                backAlpha.jump(0)
        }
    }
    function settle(): void {
        rate.jump(rate.target)
        firstAlpha.jump(firstAlpha.target)
        secondAlpha.jump(secondAlpha.target)
    }
    function release(): void {
        first.source = ""
        second.source = ""
        clock = 0
    }

    Spring { id: rate; feel: Feels.drift; target: backdrop.flowing && !Tokens.reducedMotion ? 1 : 0 }
    Spring {
        id: firstAlpha
        essential: true
        feel: Feels.drift
        onSettled: if (backdrop.frontIsFirst && value >= 1) secondAlpha.jump(0)
    }
    Spring {
        id: secondAlpha
        essential: true
        feel: Feels.drift
        onSettled: if (!backdrop.frontIsFirst && value >= 1) firstAlpha.jump(0)
    }

    FrameTicker {
        running: rate.value > 1e-3 || rate.running
        onTick: dt => backdrop.clock += rate.value * dt
    }

    BlurredCopy {
        id: blurred
        anchors.fill: parent
        source: washes
        sigma: backdrop.blurSigma
        opacity: backdrop.strength
        visible: (first.ready && firstAlpha.value > 1e-3) || (second.ready && secondAlpha.value > 1e-3)
        layer.enabled: visible
        layer.effect: ShaderEffect {
            property size size: Qt.size(blurred.width, blurred.height)
            property real radius: backdrop.corner
            fragmentShader: "qrc:/shaders/round.frag.qsb"
        }
    }

    Item {
        id: washes
        anchors.fill: parent
        visible: blurred.visible
        CoverWash {
            id: first
            anchors.fill: parent
            clock: backdrop.clock
            opacity: firstAlpha.value
            visible: opacity > 1e-3
            z: backdrop.frontIsFirst ? 1 : 0
        }
        CoverWash {
            id: second
            anchors.fill: parent
            clock: backdrop.clock
            opacity: secondAlpha.value
            visible: opacity > 1e-3
            z: backdrop.frontIsFirst ? 0 : 1
        }
    }
}
