pragma ComponentBehavior: Bound
import QtQuick
import "ShortcutScripts.js" as Scripts

Item {
    id: demo

    required property var binding
    property bool inputs: true

    readonly property var shownCombos: binding.combos.length > 0 ? binding.combos : (binding.defaults ?? [])
    readonly property list<string> caps: shownCombos.length > 0 ? Array.from(shownCombos[0]) : []
    readonly property int fingersAt: caps.findIndex(cap => cap.endsWith(" fingers"))
    readonly property bool gesture: fingersAt >= 0
    readonly property list<string> keyCaps: gesture ? caps.slice(0, fingersAt) : caps
    readonly property int mods: gesture ? keyCaps.length : Math.max(0, caps.length - 1)
    readonly property var script: Scripts.script(binding.demo ?? "")
    readonly property bool playing: OnScreen.shown
    readonly property bool still: Tokens.reducedMotion

    property var scene: Scripts.start(script)
    property var steps: []
    property int next: 0
    property list<bool> down: []
    property string pressedText
    property var touch: ({ n: 0, x: 0.5, y: 0.5, spread: 0, down: false })
    property bool ending: false

    implicitHeight: Tokens.demoHeight + 2 * Tokens.pad

    function begin(): void {
        const key = caps[caps.length - 1] ?? ""
        scene = still ? Scripts.stillScene(script, mods, key) : Scripts.start(script)
        steps = Scripts.steps(script, mods, key)
        next = 0
        down = keyCaps.map(() => false)
        pressedText = steps.find(step => step.key)?.key ?? ""
        touch = { n: parseInt(caps[fingersAt] ?? "0") || 0, x: 0.5, y: 0.5, spread: 0, down: false }
        ending = false
        zooming.jump(scene.zoom)
        scenery.active = false
        scenery.active = true
        veil.target = 1
        if (still)
            clock.stop()
        else
            schedule()
    }
    function schedule(): void {
        clock.interval = next < steps.length ? steps[next].wait : Tokens.demoVeilMs
        clock.restart()
    }
    function advance(): void {
        if (ending) {
            begin()
            return
        }
        if (next >= steps.length) {
            ending = true
            veil.target = 0
            schedule()
            return
        }
        perform(steps[next])
        next += 1
        schedule()
    }
    function perform(step: var): void {
        const pressed = Array.from(down)
        if (step.hold !== undefined)
            pressed[step.hold] = true
        if (step.key !== undefined) {
            pressedText = step.key ?? pressedText
            pressed[pressed.length - 1] = true
        }
        if (step.lift)
            pressed[pressed.length - 1] = false
        down = step.release ? pressed.map(() => false) : pressed
        if (step.touch || step.slide || step.untouch)
            touch = Object.assign({}, touch, step.touch ?? step.slide ?? {}, { down: !step.untouch })
        if (step.set)
            scene = Scripts.merged(scene, step.set)
    }

    onPlayingChanged: playing ? begin() : clock.stop()
    onStillChanged: if (playing) begin()
    Component.onCompleted: if (playing) begin()

    Timer { id: clock; onTriggered: demo.advance() }
    Spring { id: veil; feel: Feels.fade; target: 1 }
    Spring { id: zooming; feel: Feels.glide; target: demo.scene.zoom }

    Column {
        visible: demo.inputs
        x: Tokens.pad
        width: stage.x - 2 * Tokens.pad
        anchors.verticalCenter: stage.verticalCenter
        spacing: Tokens.demoInputGap

        DemoKeys {
            visible: demo.keyCaps.length > 0
            anchors.horizontalCenter: parent.horizontalCenter
            caps: demo.keyCaps
            down: demo.down
            pressedText: demo.pressedText
        }
        DemoTouchpad {
            visible: demo.gesture
            anchors.horizontalCenter: parent.horizontalCenter
            fingers: demo.touch.n
            at: Qt.point(demo.touch.x, demo.touch.y)
            spread: demo.touch.spread
            touching: demo.touch.down
        }
        Txt {
            width: parent.width
            horizontalAlignment: Text.AlignHCenter
            wrapMode: Text.Wrap
            role: "sub"
            text: demo.inputs ? Scripts.said(demo.script, demo.caps) : ""
        }
    }

    DemoStage {
        id: stage
        x: demo.inputs ? demo.width - width - Tokens.pad : 0
        y: demo.inputs ? Tokens.pad : 0
        width: demo.inputs ? Tokens.demoWidth : demo.width
        height: demo.inputs ? Tokens.demoHeight : demo.height
        zoom: zooming.value
        zoomOrigin: scenery.item ? (scenery.item as DemoScreen).zoomOrigin : Qt.point(0, 0)

        Loader {
            id: scenery
            anchors.fill: parent
            opacity: Math.max(0, veil.value)
            active: false
            sourceComponent: DemoScreen {
                scene: demo.scene
            }
        }
    }
}
