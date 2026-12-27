pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: nudge

    property point feel: Feels.glide
    property real lift: 1.0
    property bool pressed: false
    property bool hovered: false
    property real hitHeight: height
    readonly property Item hits: still
    default property alias content: inner.data

    implicitWidth: inner.childrenRect.width
    implicitHeight: inner.childrenRect.height

    function pop(start: real): void {
        size.feel = Feels.glide
        size.jump(start)
        size.target = 1.0
    }
    function shove(speed: real): void {
        side.speed = side.speed + speed
    }
    function dart(direction: int, px: real): void {
        shove(direction * side.speedPeakingAt(px))
    }
    function setScale(s: real, animate: bool, feel: point): void {
        if (!animate) {
            size.jump(s)
            return
        }
        size.feel = feel
        size.target = s
    }
    function setAngle(deg: real, animate: bool): void {
        if (!animate)
            turn.jump(deg)
        else
            turn.target = deg
    }
    function settle(): void {
        side.jump(0)
        size.jump(size.target)
        turn.jump(turn.target)
    }

    onPressedChanged: setScale((hovered ? lift : 1.0) * (pressed ? Feels.pressScale : 1.0), true, Feels.press)
    onHoveredChanged: if (lift !== 1.0)
        setScale(hovered ? lift : 1.0, true, hovered ? Tokens.springy(Feels.snap) : Feels.glide)

    Spring { id: side; feel: nudge.feel; target: 0 }
    Spring { id: size; feel: Feels.glide; target: 1 }
    Spring { id: turn; feel: Feels.glide; target: 0 }

    Item {
        id: still
        width: nudge.width
        height: nudge.hitHeight
    }

    Item {
        id: inner
        width: nudge.width
        height: nudge.height
        transform: [
            Scale {
                origin.x: nudge.width / 2
                origin.y: nudge.height / 2
                xScale: Tokens.reducedMotion ? 1 : size.value
                yScale: Tokens.reducedMotion ? 1 : size.value
            },
            Rotation {
                origin.x: nudge.width / 2
                origin.y: nudge.height / 2
                angle: turn.value
            },
            Translate { x: side.value }
        ]
    }
}
