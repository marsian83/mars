pragma ComponentBehavior: Bound
import QtQuick

LayerSurface {
    id: callCard
    name: "inbox-call"
    layer: LayerSurface.Overlay
    anchors: LayerSurface.AnchorTop | LayerSurface.AnchorBottom | LayerSurface.AnchorLeft | LayerSurface.AnchorRight
    keyboard: tray.adding || tray.keying ? LayerSurface.KeyboardOnDemand : LayerSurface.KeyboardNone
    exclusiveZone: Tokens.overlaysBar

    readonly property var call: callTopic.data
    readonly property bool up: !!call.on && !call.quiet
    readonly property bool ringing: call.state === "ringing"
    readonly property bool active: call.state === "active"
    readonly property bool ended: call.state === "ended"
    readonly property bool keying: tray.keying
    readonly property bool moving: !!call.video && ["active", "connecting", "calling"].indexOf(call.state) >= 0
    readonly property bool bar: collapsed && !moving
    readonly property var cameraNotes: ({
        off: { words: "Camera key off", line: "camera switched off (Fn+F11)", tip: "Your camera is switched off with Fn+F11: it comes on with the key" },
        silent: { words: "No picture", line: "your camera isn't giving a picture", tip: "Your camera isn't giving a picture" }
    })
    readonly property var cameraNote: cameraNotes[call.camera_note] ?? null
    property bool holding: false
    readonly property bool dialing: dialer.busy
    readonly property string againProblem: dialer.problem
    property bool collapsed: false
    property real chosenWidth: 0
    property real now: Date.now() / 1000

    function send(verb: string, args: var, hold: bool): void {
        if (hold)
            holding = true
        Core.call(verb, args, (ok, reply) => {
            Core.logged(`inbox-call: ${verb}`)(ok, reply)
            if (!ok)
                callCard.holding = false
        })
    }
    function act(verb: string, args: var, hold: bool): void {
        send(verb, Object.assign({ service: call.service }, args), hold)
    }
    function callAgain(): void {
        dialer.dial(call.line ?? "", call.sim_id ?? "")
    }
    function hang(): void {
        const span = Shell.iconSpan(screenName, "inbox")
        const width = entrance.width
        const corner = Qt.point(span.end ? 1 : 0, 0)
        const left = span.width ? Math.round(span.left + span.width / 2 - width / 2) : span.end ? callCard.width - width - Tokens.gap : Tokens.gap
        movable.placeAt(left, Tokens.barReach + Tokens.gap, corner)
        entrance.origin = span.width ? Qt.point(Math.min(1, Math.max(0, (span.aim - entrance.x) / width)), 0) : corner
    }
    function float(who: string, emoji: string): void {
        if (up)
            reactionFloat.createObject(floats, { who: who, emoji: emoji })
    }
    function setCollapsed(next: bool): void {
        tray.close()
        collapsed = next
    }

    onCallChanged: {
        holding = false
        if (tray.keying && !call.keypad)
            tray.close()
    }
    onWidthChanged: if (up && !movable.moved) hang()
    onUpChanged: {
        if (up) {
            collapsed = false
            chosenWidth = 0
            shown = true
            stage.settle()
            hang()
            entrance.enter()
        } else if (shown) {
            tray.close()
            entrance.leave(() => { if (!callCard.up) callCard.shown = false })
        }
    }
    function takeClicksOnCard(): void {
        if (shown)
            setInputItems([frame])
    }
    onShownChanged: Qt.callLater(takeClicksOnCard)

    onEndedChanged: dialer.reset()

    Topic { id: callTopic; name: "inbox.call" }
    CallDialer { id: dialer }
    Topic {
        name: "inbox"
        onEvent: (name, data) => {
            if (name === "inbox.signal" && data.name === "CallReaction" && data.service === callCard.call.service)
                callCard.float(data.args[0] ?? "", data.args[1] ?? "")
        }
    }
    Timer {
        interval: Tokens.callTickMs
        repeat: true
        triggeredOnStart: true
        running: callCard.shown && callCard.active
        onTriggered: callCard.now = Date.now() / 1000
    }

    Movable {
        id: movable
        presence: entrance
        card: frame
        surface: callCard
        resizable: callCard.moving && !callCard.collapsed
        aspect: stage.aspect
        chrome: Qt.size(frame.width - stage.width, frame.height - stage.height)
        minWidth: stage.narrowest
        maxWidth: callCard.width * Tokens.callRoomShare
        onResized: contentWidth => {
            callCard.chosenWidth = contentWidth
            stage.follow(contentWidth)
        }
    }

    Presence {
        id: entrance
        lift: Tokens.lift
        origin: Qt.point(1, 0)
        width: implicitWidth
        height: implicitHeight
        onWidthChanged: Qt.callLater(callCard.takeClicksOnCard)
        onHeightChanged: Qt.callLater(callCard.takeClicksOnCard)
        onXChanged: Qt.callLater(callCard.takeClicksOnCard)
        onYChanged: Qt.callLater(callCard.takeClicksOnCard)
        Glass {
            id: frame
            objectName: "inbox.callcard"
            packed: true
            inset: Tokens.callInset
            Column {
                CallStage {
                    id: stage
                    card: callCard
                    takesPresses: false
                    onTrayAsked: which => tray.toggle(which)
                }
                CallTray {
                    id: tray
                    width: stage.width
                    card: callCard
                }
            }
        }
        Item {
            id: floats
            anchors.fill: frame
        }
    }

    Component {
        id: reactionFloat
        Rise {
            id: rising
            property string who
            property string emoji
            distance: Math.max(Tokens.callReactionTall / 2, floats.height - Tokens.callReactionFrom - Tokens.callReactionTall)
            x: floats.width * (Tokens.callReactionColumn + Tokens.callReactionSpread * (parseInt(Qt.md5(who).slice(0, 2), 16) % 100) / 100)
            y: floats.height - Tokens.callReactionFrom - Tokens.callReactionTall
            onRisen: destroy()
            Column {
                Txt { anchors.horizontalCenter: parent.horizontalCenter; role: "emoji"; text: rising.emoji }
                StageLabel { anchors.horizontalCenter: parent.horizontalCenter; role: "caption"; text: rising.who.split(" ")[0] }
            }
        }
    }
}
