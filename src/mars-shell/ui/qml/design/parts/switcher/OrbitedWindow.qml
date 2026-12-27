pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: orbited

    required property LiveCapture capture
    required property var window
    required property WindowStill still
    required property int stepsAhead
    required property int count
    required property size radii
    required property size centreRoom
    required property size moonRoom
    property bool hovered: false
    readonly property bool picked: stepsAhead === 0
    readonly property real quarter: Math.PI / 2
    readonly property real apart: 2 * Math.PI / Math.max(1, count - 1)
    readonly property real restingAngle: picked ? quarter : quarter - apart * (stepsAhead - 0.5)
    readonly property real depth: 1 + Tokens.switcherOrbitDepth * Math.sin(angle.value)
    readonly property size centreSize: fitted(centreRoom, 1)
    readonly property size moonSize: fitted(moonRoom, depth)
    readonly property size drawn: Qt.size(moonSize.width + (centreSize.width - moonSize.width) * (1 - away.value),
                                          moonSize.height + (centreSize.height - moonSize.height) * (1 - away.value))

    function fitted(room: size, scale: real): size {
        const share = Math.min(room.width / Math.max(window.w, 1), room.height / Math.max(window.h, 1), 1) * scale
        return Qt.size(window.w * share, window.h * share)
    }

    function nearestTurn(wanted: real, now: real): real {
        const whole = 2 * Math.PI
        return wanted + whole * Math.round((now - wanted) / whole)
    }

    function turn(): void {
        const wanted = nearestTurn(restingAngle, angle.target)
        const out = picked ? 0 : 1
        if (Tokens.reducedMotion) {
            angle.jump(wanted)
            away.jump(out)
            return
        }
        angle.target = wanted
        away.target = out
    }

    x: Math.cos(angle.value) * away.value * radii.width - width / 2
    y: Math.sin(angle.value) * away.value * radii.height - height / 2
    z: picked ? 1 : 0
    width: drawn.width
    height: drawn.height
    onRestingAngleChanged: turn()
    onPickedChanged: turn()
    Component.onCompleted: {
        angle.jump(restingAngle)
        away.jump(picked ? 0 : 1)
    }

    Spring { id: angle; feel: Tokens.springy(Feels.fit) }
    Spring { id: away; feel: Tokens.springy(Feels.fit) }
    Spring {
        id: shade
        feel: Feels.fade
        target: orbited.picked || orbited.hovered ? 0 : orbited.window.minimized ? Tokens.switcherMinimizedShade : Tokens.switcherMoonShade
    }
    Spring {
        id: badge
        feel: Feels.fade
        target: orbited.picked ? 0 : 1
    }

    Shadow {
        card: orbited
        radius: picture.radius
        layers: Tokens.shadowLifted
        room: Tokens.shadowLiftedRoom
    }
    WindowPicture {
        id: picture
        anchors.fill: parent
        capture: orbited.capture
        window: orbited.window
        still: orbited.still
        showsIcon: orbited.picked
        solid: true
    }
    RoundedBox {
        anchors.fill: parent
        radius: picture.radius
        color: Qt.rgba(0, 0, 0, shade.value)
        border.width: Tokens.switcherOrbitLine
        border.color: Theme.alpha(Theme.fg, Tokens.switcherOrbitLineAlpha)
    }
    AppIcon {
        anchors.horizontalCenter: parent.horizontalCenter
        y: parent.height - height * (1 - Tokens.switcherMoonIconBelow)
        opacity: badge.value
        visible: opacity > 0
        size: Tokens.dockIcon
        names: orbited.window.icon !== "" ? [orbited.window.icon] : null
    }
}
