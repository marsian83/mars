pragma ComponentBehavior: Bound
import QtQuick

ShaderEffect {
    id: planet

    property bool live: false
    property bool turning: true
    required property string folder
    readonly property bool ready: albedoMap.status === Image.Ready && reliefMap.status === Image.Ready
    readonly property bool loads: live || shown.value > 0
    readonly property bool turns: live && turning && ready && OnScreen.shown && !Tokens.reducedMotion
    readonly property real domeRadius: width * Tokens.planetDomeShare
    readonly property real coastSeconds: Feels.coast.x / (2 * Math.PI)
    readonly property real fullTurn: 2 * Math.PI
    property bool held: false
    property real grabX: 0
    property real grabAngle: 0
    property var samples: []

    property size size: Qt.size(width, height)
    property vector3d dome: Qt.vector3d(width / 2, height / 2 + domeRadius, domeRadius)
    property vector3d sun: Tokens.planetSun
    property real turn: 0
    property real spin: coast.value
    property real bump: Tokens.planetBump
    property real soft: Tokens.planetSoft
    Concentric.minimum: Tokens.control
    property real radius: Concentric.largest
    readonly property Item albedo: albedoMap
    readonly property Item relief: reliefMap

    function onDome(x: real, y: real): bool {
        return y < height && Math.hypot(x - dome.x, y - dome.y) < domeRadius
    }
    function follow(x: real): void {
        const now = Clock.monotonic()
        const angle = grabAngle - (x - grabX) / domeRadius
        samples = samples.filter(sample => now - sample[0] < Tokens.planetSpeedMs / 1000).concat([[now, angle]])
        coast.jump(angle)
    }
    function speedNow(): real {
        const now = Clock.monotonic()
        if (samples.length < 2 || now - samples[samples.length - 1][0] >= Tokens.planetSpeedMs / 1000)
            return 0
        const first = samples[0]
        const last = samples[samples.length - 1]
        return (last[1] - first[1]) / Math.max(last[0] - first[0], 1e-3)
    }
    function letGo(): void {
        if (!held)
            return
        held = false
        const fastest = Tokens.planetFastestTurn
        const speed = Tokens.reducedMotion ? 0 : Math.max(-fastest, Math.min(fastest, speedNow()))
        samples = []
        coast.target = coast.value + speed * coastSeconds
        coast.speed = speed
    }

    fragmentShader: "qrc:/shaders/planet.frag.qsb"
    opacity: shown.value
    visible: opacity > 0
    Component.onCompleted: coast.jump(Tokens.planetFacing)

    Spring { id: shown; feel: Feels.fade; target: planet.live && planet.ready ? 1 : 0 }
    Spring { id: coast; feel: Feels.coast }

    Image {
        id: albedoMap
        visible: false
        asynchronous: true
        cache: false
        mipmap: true
        source: planet.loads ? planet.folder + "mars-albedo.webp" : ""
    }
    Image {
        id: reliefMap
        visible: false
        asynchronous: true
        cache: false
        mipmap: true
        source: planet.loads ? planet.folder + "mars-relief.webp" : ""
    }

    UniformAnimator {
        target: planet
        uniform: "turn"
        from: planet.turn
        to: planet.turn - planet.fullTurn
        duration: Tokens.planetTurnMs
        loops: Animation.Infinite
        running: planet.turns
    }

    MouseArea {
        anchors.fill: parent
        enabled: planet.live && planet.ready
        hoverEnabled: true
        preventStealing: true
        cursorShape: planet.held ? Qt.ClosedHandCursor : containsMouse && planet.onDome(mouseX, mouseY) ? Qt.OpenHandCursor : Qt.ArrowCursor
        onPressed: mouse => {
            if (mouse.button !== Qt.LeftButton || !planet.onDome(mouse.x, mouse.y)) {
                mouse.accepted = false
                return
            }
            planet.held = true
            planet.grabX = mouse.x
            planet.grabAngle = coast.value
            planet.samples = []
            planet.follow(mouse.x)
        }
        onPositionChanged: mouse => {
            if (planet.held)
                planet.follow(mouse.x)
        }
        onReleased: planet.letGo()
        onCanceled: planet.letGo()
    }
}
