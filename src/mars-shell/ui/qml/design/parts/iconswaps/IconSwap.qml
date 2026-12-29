pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: icon

    required property SwapGlyph owner
    default property alias drawing: units.data
    readonly property real at: progress.value
    readonly property real after: follow.value
    readonly property real pace: progress.feel.x / Feels.swap.x
    readonly property real speed: progress.speed * pace
    readonly property real unit: owner.font.pixelSize / em
    readonly property color ink: Qt.rgba(owner.color.r, owner.color.g, owner.color.b, 1)
    readonly property real strength: owner.color.a
    readonly property real density: Screen.devicePixelRatio
    readonly property int em: 24
    readonly property int reach: 36
    readonly property real followsSooner: 0.7
    readonly property real followsCalmer: 1.15
    readonly property bool arriving: placed && (progress.running || follow.running)
    readonly property bool lands: owner.mark !== IconSwaps.spinner
    readonly property bool moving: arriving || lands && landing.value < 1
    readonly property real landed: lands && !arriving ? landing.value : 0
    property bool placed: false

    function mix(from: real, to: real, share: real): real { return from + (to - from) * share }
    function part(share: real, from: real, to: real): real { return Tokens.unit((share - from) / (to - from)) }
    function within(value: real, most: real): real { return Math.max(-most, Math.min(most, value)) }

    x: (owner.width - width) / 2
    y: (owner.height - height) / 2
    width: reach * unit
    height: width
    onArrivingChanged: {
        if (arriving)
            landing.jump(0)
        if (owner.face === icon)
            owner.arrived = !arriving
    }
    onMovingChanged: if (owner.face === icon) owner.moving = moving
    Component.onCompleted: {
        follow.jump(progress.value)
        landing.jump(1)
        placed = true
    }

    Spring {
        id: progress
        feel: Tokens.reducedMotion ? Feels.fade : icon.owner.swap.feel
        target: icon.owner.atSecond ? 1 : 0
    }
    Spring {
        id: follow
        feel: Tokens.reducedMotion ? Feels.fade
                                   : Qt.point(progress.feel.x * icon.followsSooner, Math.min(1, progress.feel.y * icon.followsCalmer))
        target: progress.value
    }

    Spring {
        id: landing
        feel: Qt.point(Feels.fade.x * icon.pace, Feels.fade.y)
        target: icon.lands && !icon.arriving ? 1 : 0
    }

    Item {
        id: picture
        anchors.fill: parent
        visible: icon.landed < 1
        opacity: visible ? icon.strength * (1 - icon.landed) / (1 - icon.strength * icon.landed) : 0
        layer.enabled: true
        layer.smooth: true
        PixelSnap.active: true
        Item {
            id: units
            x: icon.width / 2
            y: icon.height / 2 + icon.owner.baselineOffset - IconSwaps.middleOverBaseline * icon.owner.font.pixelSize - icon.owner.height / 2
            scale: icon.unit
            transformOrigin: Item.TopLeft
        }
    }
    Glyph {
        x: -icon.x
        y: -icon.y
        width: icon.owner.width
        visible: icon.landed > 0
        text: visible ? icon.owner.mark : ""
        font.pixelSize: icon.owner.font.pixelSize
        color: Theme.alpha(icon.ink, icon.strength * icon.landed)
    }
}
