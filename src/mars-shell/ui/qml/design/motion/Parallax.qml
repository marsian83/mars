pragma ComponentBehavior: Bound
import QtQuick

DepthPose {
    id: parallax

    enum Motion { Resting, Nudge, Swipe, SteppedBack, Settle }

    readonly property real reach: 0.015
    readonly property real nudgeSeconds: 1.0
    readonly property real nudgeSize: 0.6
    readonly property real settleSeconds: 1.2
    readonly property real nudgePeakAt: 1 / 3
    readonly property real inPlacePx: 0.5
    readonly property real inPlaceReach: inPlacePx / (reach * width)
    readonly property real inPlaceGrowth: 2 * inPlacePx / (stepBackGrowth * width)

    offset: Qt.vector2d(across.value * reach, 0)
    back: forward.value

    property real restDepth: 0
    property int motion: Parallax.Resting
    property bool fingersOn: false
    property real pathAt: 0
    property int nudgeSide: 0
    property real settleDepth: 0

    function travelled(direction: int): void {
        if (!moves || motion === Parallax.Swipe || motion === Parallax.SteppedBack || motion === Parallax.Settle)
            return
        nudgeSide = -direction
        trace(Parallax.Nudge)
    }

    function follow(shift: real): void {
        if (!moves)
            return
        motion = Parallax.Swipe
        fingersOn = true
        tracer.running = false
        across.feel = Feels.track
        forward.feel = Feels.track
        across.target = -shift
        forward.target = restDepth
    }

    function letGo(): void {
        if (!fingersOn)
            return
        fingersOn = false
        across.feel = Feels.slide
        forward.feel = Feels.slide
        across.target = 0
        forward.target = restDepth
        restWhenStill()
    }

    function stepBack(depth: real): void {
        if (!moves || depth <= 0) {
            rest()
            return
        }
        fingersOn = false
        tracer.running = false
        across.jump(0)
        forward.jump(depth)
        motion = Parallax.SteppedBack
    }

    function settle(): void {
        if (motion !== Parallax.SteppedBack)
            return
        settleDepth = forward.value
        trace(Parallax.Settle)
    }

    function easeToRest(): void {
        if (!moves || motion === Parallax.SteppedBack || motion === Parallax.Settle)
            return
        forward.feel = Feels.slide
        forward.target = restDepth
    }

    function trace(path: int): void {
        motion = path
        across.feel = Feels.track
        if (path === Parallax.Settle)
            forward.feel = Feels.track
        pathAt = 0
        tracer.running = true
    }

    function nudgedBy(at: real): real {
        return Math.pow(at / nudgePeakAt, 2) * Math.pow((1 - at) / (1 - nudgePeakAt), 4)
    }

    function settledFrom(at: real): real {
        return Math.pow(1 - at, 3) * (1 + 3 * at)
    }

    function advancePath(dt: real): void {
        const seconds = motion === Parallax.Nudge ? nudgeSeconds : settleSeconds
        pathAt = Math.min(1, pathAt + dt / seconds)
        if (pathAt === 1) {
            tracer.running = false
            across.target = 0
            forward.target = restDepth
            restWhenStill()
            return
        }
        if (motion === Parallax.Nudge)
            across.target = nudgeSide * nudgeSize * nudgedBy(pathAt)
        else
            forward.target = restDepth + (settleDepth - restDepth) * settledFrom(pathAt)
    }

    function restWhenStill(): void {
        if (fingersOn || tracer.running || across.running || forward.running)
            return
        motion = Parallax.Resting
    }

    function rest(): void {
        fingersOn = false
        tracer.running = false
        across.jump(0)
        forward.jump(0)
        motion = Parallax.Resting
    }

    onMovesChanged: {
        if (moves)
            easeToRest()
        else
            rest()
    }
    onRestDepthChanged: easeToRest()

    Spring { id: across; target: 0; precision: parallax.inPlaceReach; onSettled: parallax.restWhenStill() }
    Spring { id: forward; target: 0; precision: parallax.inPlaceGrowth; onSettled: parallax.restWhenStill() }
    FrameTicker { id: tracer; onTick: dt => parallax.advancePath(dt) }
}
