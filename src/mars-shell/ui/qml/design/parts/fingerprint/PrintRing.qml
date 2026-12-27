pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: ring

    required property real size
    property int touches: 0
    property int done: 0
    property string phase: ""
    property bool reading: false
    readonly property bool complete: phase === "naming"
    readonly property bool failed: phase === "failed"
    readonly property bool counted: touches > 0
    readonly property int shownDone: complete ? touches : Math.min(done, touches)
    readonly property real litShare: complete ? 1
                                   : counted ? shownDone / touches
                                   : 1 - Math.pow(1 - Tokens.printStepShare, done)
    readonly property real line: Math.max(1, size * Tokens.printRingLine)
    readonly property real segmentGap: touches > 0 ? Math.min(Tokens.ringGapMost, Tokens.ringGapsShare / touches) : 0
    readonly property real segmentDegrees: touches > 0 ? 360 / touches : 0
    property string lastTouch: ""
    readonly property string progressWords: complete ? "Done"
                                          : counted ? `${shownDone} of ${touches}`
                                          : `${Math.round(litShare * 100)}%`

    function good(): void {
        lastTouch = ""
        kick.speed = kick.speed - Tokens.printKick
    }
    function bad(): void {
        lastTouch = "That touch wasn’t read. "
        shake.play()
    }
    function settle(): void {
        litLevel.jump(litShare)
        for (const spring of [litFade, gone, fullRing, checkAlpha, sink, ridges])
            spring.jump(spring.target)
        kick.jump(1)
        check.jump(complete ? 1 : Tokens.printCheckFrom)
        for (let i = 0; i < segments.count; ++i)
            (segments.itemAt(i) as RingSegment).settle()
    }

    implicitWidth: size
    implicitHeight: size
    Accessible.role: Accessible.ProgressBar
    Accessible.name: "Fingerprint"
    Accessible.description: lastTouch + progressWords

    onLitShareChanged: {
        if (litShare < litLevel.target)
            litLevel.jump(litShare)
        else
            litLevel.target = litShare
    }
    onDoneChanged: lastTouch = ""
    onCompleteChanged: {
        if (!complete)
            return
        check.jump(Tokens.printCheckFrom)
        check.target = 1
    }
    Component.onCompleted: litLevel.jump(litShare)

    Spring { id: litLevel; essential: true; feel: Feels.glide }
    Spring { id: litFade; feel: Feels.fade; target: ring.failed ? 0 : 1 }
    Spring { id: kick; feel: Tokens.springy(Feels.pop); target: 1 }
    Spring { id: gone; essential: true; feel: ring.complete ? Feels.leave : Feels.fade; target: ring.complete ? 1 : 0 }
    Spring { id: fullRing; feel: Feels.fade; target: ring.complete ? 1 : 0 }
    Spring { id: check; feel: Tokens.springy(Feels.pop); target: Tokens.printCheckFrom }
    Spring { id: checkAlpha; feel: Feels.fade; target: ring.complete ? 1 : 0 }
    Spring { id: sink; feel: Feels.press; target: ring.reading && !ring.complete ? Tokens.markReadingScale : 1 }
    Spring { id: ridges; feel: Feels.fade; target: ring.reading && !ring.complete ? Tokens.markRestAlpha : Tokens.ridgeAlpha }
    Shake { id: shake; around: face; corner: ring.size / 2 }

    Item {
        id: face
        width: ring.size
        height: ring.size
        transform: [
            Scale {
                origin.x: ring.size / 2
                origin.y: ring.size / 2
                xScale: kick.value
                yScale: kick.value
            },
            Translate { x: shake.offset }
        ]

        Arc {
            anchors.fill: parent
            visible: !ring.counted
            color: Theme.alpha(Theme.fg, Tokens.trackAlpha)
            line: ring.line
            sweep: 1
        }
        Repeater {
            id: segments
            model: ring.touches
            RingSegment {
                size: ring.size
                line: ring.line
                degrees: ring.segmentDegrees
                gap: ring.segmentGap
                lit: index < ring.shownDone
                litAlpha: litFade.value
            }
        }

        Arc {
            anchors.fill: parent
            color: Theme.accent
            line: ring.line
            sweep: 1
            opacity: fullRing.value
            visible: opacity > 0
        }

        Item {
            id: printBox
            readonly property real side: Math.round(ring.size * Tokens.printInRing)
            x: (ring.size - side) / 2
            y: (ring.size - side) / 2
            width: side
            height: side
            opacity: 1 - gone.value
            visible: opacity > 0
            transform: Scale {
                origin.x: printBox.side / 2
                origin.y: printBox.side / 2
                xScale: (1 - (1 - Tokens.printGone) * gone.value) * sink.value
                yScale: (1 - (1 - Tokens.printGone) * gone.value) * sink.value
            }

            FingerprintPrint {
                anchors.fill: parent
                lit: 0
                ink: Theme.fg
                opacity: ridges.value
            }
            FingerprintPrint {
                anchors.fill: parent
                lit: litLevel.value
                ink: "transparent"
                accent: Theme.accent
                opacity: litFade.value
                visible: opacity > 0
            }
        }
    }

    Glyph {
        anchors.centerIn: parent
        text: Tokens.glyphCheck
        color: Theme.accent
        font.pixelSize: Math.round(ring.size * Tokens.printCheckShare)
        renderType: Text.QtRendering
        opacity: checkAlpha.value
        visible: opacity > 0
        scale: check.value
    }
}
