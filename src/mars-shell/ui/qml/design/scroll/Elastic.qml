pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: elastic

    property Flickable flickable
    default property alias content: holder.data
    readonly property real bounceMax: 0.06
    readonly property real flingFor: 2.0
    readonly property real maxShare: 0.95
    readonly property real edgeSlack: 0.5
    readonly property int letGoMs: 200
    property real pull: 0
    property bool held: false
    property bool touching: false
    property bool scrolling: false
    property bool steering: false
    property real steeredY: 0
    property real flingUntil: 0
    property real reach: 0

    signal startReached()
    signal endReached()

    clip: offset.value !== 0

    function firstY(): real { return flickable.originY - flickable.topMargin }
    function lastY(): real {
        const f = flickable
        return firstY() + Math.max(0, f.topMargin + f.contentHeight + f.bottomMargin - f.height)
    }

    function stretch(p: real): real {
        return Tokens.resisted(p, Math.max(1, height))
    }
    function unstretch(o: real): real {
        return Tokens.unresisted(o, Math.max(1, height), maxShare)
    }
    function letGo(): void {
        held = false
        pull = 0
        offset.target = 0
    }
    function settle(): void {
        silence.stop()
        coast.stop()
        touching = false
        held = false
        pull = 0
        offset.jump(0)
        endMovement()
    }

    function steer(y: real): bool {
        const kept = Math.max(firstY(), Math.min(y, lastY()))
        steering = true
        flickable.contentY = kept
        steeredY = kept
        steering = false
        return kept === y
    }
    function moveKeepingSpeed(move: var): void {
        const before = flickable.contentY
        steering = true
        move()
        steering = false
        steeredY = flickable.contentY
        coast.shift(flickable.contentY - before)
    }
    function lookAhead(): void {
        const headed = coast.running ? coast.rest() : flickable.contentY
        if (headed - firstY() < reach)
            startReached()
        if (lastY() - headed < reach)
            endReached()
    }
    function scrollContent(travel: real): void {
        if (!scrolling && travel !== 0) {
            scrolling = true
            flickable.movementStarted()
        }
        steer(flickable.contentY + travel)
    }
    function endMovement(): void {
        if (!scrolling)
            return
        scrolling = false
        flickable.movementEnded()
    }

    function touch(): void {
        if (touching)
            return
        touching = true
        flickable.cancelFlick()
        coast.grab()
    }
    function scrollBy(fingerTravel: real): void {
        touch()
        silence.restart()
        flingUntil = 0
        if (pull === 0) {
            const y = flickable.contentY
            const outward = (fingerTravel < 0 && y <= firstY() + edgeSlack) || (fingerTravel > 0 && y >= lastY() - edgeSlack)
            if (!outward) {
                scrollContent(coast.follow(fingerTravel))
                return
            }
            pull = unstretch(offset.value)
        }
        pullBy(fingerTravel)
    }
    function pullBy(fingerTravel: real): void {
        const before = pull
        pull -= fingerTravel
        if (before && (pull > 0) !== (before > 0))
            pull = 0
        held = true
        offset.jump(stretch(pull))
    }
    function lift(): void {
        silence.stop()
        touching = false
        if (held) {
            letGo()
            endMovement()
            return
        }
        coast.release(flickable.contentY)
        if (!coast.running)
            endMovement()
    }
    function coasted(): void {
        if (steer(coast.value))
            return
        const speed = coast.speed
        coast.stop()
        kick(speed)
    }
    function kick(speed: real): void {
        const cap = offset.speedPeakingAt(bounceMax * height)
        offset.speed = -Math.max(-cap, Math.min(cap, speed))
        offset.target = 0
    }

    Spring { id: offset; essential: true; feel: Feels.glide }
    Timer { id: silence; interval: elastic.letGoMs; onTriggered: elastic.lift() }
    Coast {
        id: coast
        onValueChanged: if (running) elastic.coasted()
        onRunningChanged: if (!running) elastic.endMovement()
    }

    function wheeled(fingerTravel: real, phase: int): bool {
        if (phase === Qt.NoScrollPhase)
            return false
        if (phase === Qt.ScrollBegin)
            touch()
        else if (phase === Qt.ScrollEnd)
            lift()
        else
            scrollBy(fingerTravel)
        return true
    }

    MouseArea {
        parent: elastic.flickable ? elastic.flickable.contentItem : null
        z: -1
        x: elastic.flickable ? elastic.flickable.contentX : 0
        y: elastic.flickable ? elastic.flickable.contentY : 0
        width: elastic.flickable ? elastic.flickable.width : 0
        height: elastic.flickable ? elastic.flickable.height : 0
        acceptedButtons: Qt.NoButton
        onWheel: event => event.accepted = elastic.wheeled(-event.pixelDelta.y, event.phase)
    }

    Connections {
        target: elastic.flickable
        function onContentYChanged() {
            if (!elastic.steering && coast.running && Math.abs(elastic.flickable.contentY - elastic.steeredY) >= 1)
                coast.stop()
            elastic.lookAhead()
        }
        function onFlickEnded() { elastic.flingUntil = Clock.monotonic() + elastic.flingFor }
        function onFlickStarted() { elastic.flingUntil = Clock.monotonic() + elastic.flingFor }
        function onAtYBeginningChanged() { elastic.bounce(true) }
        function onAtYEndChanged() { elastic.bounce(false) }
    }
    function bounce(top: bool): void {
        const f = flickable
        if (held || Clock.monotonic() > flingUntil || !(top ? f.atYBeginning : f.atYEnd))
            return
        flingUntil = 0
        kick(f.verticalVelocity)
    }

    onVisibleChanged: if (!visible) settle()

    Item {
        id: holder
        width: elastic.width
        height: elastic.height
        y: offset.value
    }
}
