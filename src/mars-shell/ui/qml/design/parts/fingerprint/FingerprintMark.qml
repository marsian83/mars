pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: mark

    required property real size
    property bool shown: true
    property bool reading: false
    property bool matched: false
    readonly property real restingAlpha: !shown ? 0 : reading || matched ? 1 : Tokens.markRestAlpha
    readonly property real restingScale: !shown ? Tokens.markFrom : reading && !matched ? Tokens.markReadingScale : 1
    property bool entering: false
    readonly property point scaleFeel: !shown ? Feels.leave : entering ? Tokens.springy(Feels.enter) : Feels.press

    function refuse(): void {
        shake.play()
    }

    implicitWidth: size
    implicitHeight: size
    opacity: alpha.value
    visible: opacity > 0
    Accessible.ignored: true

    onShownChanged: entering = shown
    onReadingChanged: entering = false
    onMatchedChanged: {
        if (!matched)
            return
        pop.jump(1)
        pop.speed = Tokens.printKick
    }

    Spring { id: alpha; feel: Feels.fade; target: mark.restingAlpha }
    Spring { id: grow; feel: mark.scaleFeel; target: mark.restingScale }
    Spring { id: pop; feel: Tokens.springy(Feels.pop); target: 1 }
    Shake { id: shake; around: mark; corner: mark.size / 2 }

    FingerprintPrint {
        id: drawing
        anchors.fill: parent
        lit: 1
        accent: mark.matched ? Theme.accent : Theme.fg
        textureSize: mark.matched ? Qt.size(Math.ceil(width * Tokens.markPopRoom), Math.ceil(height * Tokens.markPopRoom)) : Qt.size(0, 0)
        Behavior on accent { ColorAnimation { duration: Tokens.stateMs } }
        transform: [
            Scale {
                origin.x: drawing.width / 2
                origin.y: drawing.height / 2
                xScale: grow.value * pop.value
                yScale: grow.value * pop.value
            },
            Translate { x: shake.offset }
        ]
    }
}
