pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: canvas

    required property Lens lens
    required property Choice choice
    property real panTarget: 0
    property real openAmount: 0
    property real spin: 0
    readonly property real cardScale: 0.965
    readonly property int codeRoom: 6
    readonly property real shadeAlpha: 0.62
    readonly property real dimAlpha: 0.22
    readonly property real backdropDark: 0.6
    readonly property real spinPerSecond: 140
    readonly property real hidden: 0.002
    readonly property color backdrop: Theme.mix(Theme.bg, "black", backdropDark)
    readonly property real k: 1 - (1 - cardScale) * pose.at
    readonly property real ox: width * (1 - k) / 2
    readonly property real oy: height * (1 - k) / 2 + (pose.travels ? pan.value : panTarget)
    readonly property alias ink: stroke
    readonly property alias inkAmount: inked
    readonly property real markArm: areaMarks.arm

    function toDoc(x: real, y: real): point {
        return Qt.point((x - ox) / k, (y - oy) / k)
    }
    function toView(r: rect): rect {
        return Qt.rect(r.x * k + ox, r.y * k + oy, r.width * k, r.height * k)
    }
    function freeze(): void {
        openAmount = 0
        washed.jump(1)
        shaded.jump(0)
        texted.jump(0)
        laid.jump(0)
        inked.jump(0)
        pan.jump(0)
        stroke.clear()
        opening.restart()
    }

    opacity: pose.opacity
    layer.enabled: pose.fading

    CoverPose { id: pose; progress: canvas.openAmount }
    NumberAnimation {
        id: opening
        target: canvas
        property: "openAmount"
        from: 0
        to: 1
        duration: Tokens.freezeMs
        easing.type: Easing.OutCubic
    }

    Envelope { id: washed; feel: Feels.wash; target: canvas.choice.chosen ? 0 : 1 }
    Envelope { id: shaded; feel: Feels.shade; target: canvas.choice.boxed ? 1 : 0 }
    Envelope { id: texted; feel: Feels.shade; target: canvas.choice.picked ? 1 : 0 }
    Envelope { id: laid; feel: Feels.shift; target: canvas.lens.laidOver.length > 0 ? 1 : 0 }
    Envelope { id: inked; feel: Feels.ink; target: 0 }
    Envelope { id: pan; feel: Feels.shift; target: canvas.panTarget }

    FrameTicker {
        running: pose.travels && canvas.lens.busy && shaded.value > canvas.hidden
        onTick: dt => canvas.spin = (canvas.spin + dt * canvas.spinPerSecond) % 360
    }

    Rectangle {
        anchors.fill: parent
        color: canvas.backdrop
    }

    Item {
        id: card
        width: canvas.lens.shotWidth
        height: canvas.lens.shotHeight
        transform: [
            Scale { xScale: canvas.k; yScale: canvas.k },
            Translate { x: canvas.ox; y: canvas.oy }
        ]

        Image {
            id: frozen
            anchors.fill: parent
            source: canvas.lens.shotPath === "" ? "" : "file://" + canvas.lens.shotPath
            asynchronous: true
            cache: false
            smooth: true
            onStatusChanged: {
                if (status === Image.Ready)
                    canvas.lens.frozenReady()
                else if (status === Image.Error)
                    canvas.lens.close()
            }
        }

        Repeater {
            model: canvas.lens.laidOver
            TextOverPicture {
                required property var modelData
                x: modelData.x
                y: modelData.y
                width: modelData.w
                height: modelData.h
                text: modelData.text
                ground: modelData.ground
                ink: modelData.ink
                size: modelData.size
                opacity: laid.value
                visible: laid.value > canvas.hidden
            }
        }

        Rectangle {
            anchors.fill: parent
            color: Theme.alpha("black", canvas.dimAlpha * texted.value)
            visible: texted.value > canvas.hidden
        }

        Spotlight {
            anchors.fill: parent
            visible: shaded.value > canvas.hidden
            hole: canvas.choice.boxShown
            radius: Tokens.control
            shade: Theme.alpha("black", canvas.shadeAlpha * shaded.value)
            aura: shaded.value
            spin: canvas.spin
        }

        CornerMarks {
            id: areaMarks
            visible: shaded.value > canvas.hidden
            area: canvas.choice.boxShown
            color: Theme.alpha(Theme.fgBright, shaded.value)
        }

        Repeater {
            model: canvas.lens.codes
            CornerMarks {
                required property var modelData
                visible: !canvas.choice.chosen
                area: Qt.rect(modelData.x - canvas.codeRoom, modelData.y - canvas.codeRoom,
                              modelData.w + 2 * canvas.codeRoom, modelData.h + 2 * canvas.codeRoom)
                color: Theme.alpha(Theme.fgBright, pose.at)
            }
        }

        TextMarks {
            anchors.fill: parent
            words: canvas.lens.words
            first: canvas.choice.first
            last: canvas.choice.last
            strength: texted.value
        }

        Spotlight {
            anchors.fill: parent
            hole: Qt.rect(0, 0, width, height)
            radius: Tokens.card * pose.at / canvas.k
            shade: canvas.backdrop
        }

        InkStroke {
            id: stroke
            anchors.fill: parent
            opacity: inked.value
            visible: inked.value > canvas.hidden
            tail: Theme.accent
            head: Theme.fgBright
        }
    }

    ScreenWash {
        anchors.fill: parent
        strength: washed.value * pose.at
    }
}
