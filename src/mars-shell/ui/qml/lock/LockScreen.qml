pragma ComponentBehavior: Bound
import QtQuick

QtObject {
    id: lock

    readonly property string name: "lock"
    readonly property bool held: SessionLock.held
    property list<LockSurface> surfaces: []
    property list<LockFace> veilFaces: []
    property list<LockFace> drawnVeilFaces: []
    property bool veiled: false
    property bool following: false
    property bool covering: false
    property real grabbedAt: 0
    property bool leaving: false
    property string failure: ""
    property string secret: ""
    property int failures: 0
    property bool checking: false
    property bool fingerMatched: false
    property int pendingPerson: -1
    property int pickedPerson: -1
    property int visit: 0
    property bool handedOver: false
    readonly property bool fingerUnlocks: held && !behind && !handedOver
    readonly property bool opening: pendingPerson >= 0 || handedOver
    readonly property bool leavable: !behind && pendingPerson < 0
    readonly property bool behind: sessionTopic.data.behind === true
    readonly property list<var> others: (usersTopic.data.others ?? []).filter(person => person.signs_in)
    readonly property string who: usersTopic.data.me ? Format.personName(usersTopic.data.me) : ""
    readonly property bool fingerWaiting: unlockTopic.data.state === "waiting"
    readonly property bool fingerReading: fingerWaiting && unlockTopic.data.reading === true
    readonly property real stretchGive: 0.55
    readonly property bool barTimeAway: veiled && drawnVeilFaces.some(face => face.pose.travels)
    readonly property bool compositorLocked: !!sessionTopic.data.compositor_locked
    readonly property bool musicPlaying: notes.showsMusic && (nowTopic.data.title ?? "") !== ""
                                         && (nowTopic.data.status === "Playing" || nowTopic.data.status === "Paused")

    readonly property bool cameraInUse: (cameraTopic.data.apps ?? []).some(app => app.live)
    readonly property bool microphoneInUse: (microphoneTopic.data.apps ?? []).some(app => app.live)
    readonly property bool microphoneMuted: microphoneTopic.data.muted ?? false
    readonly property bool screenInUse: (captureTopic.data.apps ?? []).some(app => app.live)
    property string privacyRefused: ""

    signal refused()

    function make(): void {}
    function open(args: var): void {
        if (args.indexOf("now") >= 0)
            lockNow()
        else
            cover()
    }
    function toggle(args: var): void { cover() }
    function close(): void {}

    function cover(): void {
        if (held || leaving)
            return
        if (!SessionLock.allowed) {
            SessionLock.lock()
            return
        }
        following = false
        showVeils(0)
        covering = true
        coverOnceDrawn()
    }

    function coverOnceDrawn(): void {
        if (!covering || !everyVeilDrawn())
            return
        for (const face of veilFaces)
            face.release(1, 0)
        if (veilFaces.length === 0)
            veilCovered()
    }

    function everyVeilDrawn(): bool {
        return veilFaces.every(face => drawnVeilFaces.includes(face))
    }

    function lockNow(): void {
        if (held)
            return
        following = false
        covering = false
        leaving = false
        SessionLock.lock()
    }

    function uncover(): void {
        following = false
        covering = false
        for (const face of veilFaces)
            face.release(0, 0)
        if (veilFaces.length === 0)
            veilUncovered()
    }

    function showVeils(at: real): void {
        if (veiled)
            return
        for (const face of veilFaces)
            face.follow(at)
        drawnVeilFaces = []
        veiled = true
    }

    function barTimeOn(output: string): rect {
        const span = Shell.iconSpan(output, "calendar")
        if (span.width === undefined)
            return Qt.rect(0, 0, 0, 0)
        const right = span.left + span.width - Tokens.barTextInset
        return Qt.rect(right - barText.advanceWidth, Tokens.barTop + (Tokens.barHeight - Tokens.barModuleHeight) / 2,
                       barDigits.advanceWidth, Tokens.barModuleHeight)
    }

    function stretched(progress: real): real {
        if (progress <= 1)
            return Math.max(0, progress)
        const give = Tokens.lockStretch
        const past = progress - 1
        return 1 + give * (1 - 1 / (past * stretchGive / give + 1))
    }

    function fingersMoved(fingers: var): void {
        if (!fingers)
            return
        const progress = stretched(grabbedAt - fingers.travel / Tokens.lockTravelMm)
        if (fingers.phase === "end") {
            const tracked = following
            following = false
            if (tracked)
                letGo(progress, -(fingers.speed ?? 0))
            return
        }
        if (!following && !swipeLocks(fingers))
            return
        if (!following) {
            following = true
            covering = false
            grabbedAt = veiled && veilFaces.length > 0 ? veilFaces[0].coverValue : 0
            showVeils(0)
        }
        for (const face of veilFaces)
            face.follow(stretched(grabbedAt - fingers.travel / Tokens.lockTravelMm))
    }

    function swipeLocks(fingers: var): bool {
        return fingers.fingers === 4 && fingers.super === true && fingers.travel < 0 && !held && !leaving
    }

    function letGo(progress: real, downSpeed: real): void {
        const flick = Tokens.lockFlickMmS
        const commits = downSpeed > flick || (progress >= Tokens.lockCommitAt && downSpeed > -flick)
        covering = commits
        for (const face of veilFaces)
            face.release(commits ? 1 : 0, downSpeed / Tokens.lockTravelMm)
    }

    function veilCovered(): void {
        if (held || leaving || following)
            return
        covering = false
        SessionLock.lock()
    }

    function veilUncovered(): void {
        if (following)
            return
        veiled = false
        leaving = false
    }

    function veilDrawn(face: LockFace): void {
        drawnVeilFaces.push(face)
        coverOnceDrawn()
        unlockIfReady()
    }

    function veilMade(face: LockFace): void {
        veilFaces.push(face)
        if (held)
            face.follow(1)
        Qt.callLater(resumeVeils)
    }

    function veilGone(face: LockFace): void {
        veilFaces = Array.from(veilFaces).filter(f => f !== face)
        drawnVeilFaces = Array.from(drawnVeilFaces).filter(f => f !== face)
        Qt.callLater(resumeVeils)
    }

    function resumeVeils(): void {
        if (!veiled || following)
            return
        if (held)
            unlockIfReady()
        else if (covering)
            coverOnceDrawn()
        else
            uncover()
    }

    function unlockIfReady(): void {
        if (leaving && SessionLock.stage === SessionLock.Locked && everyVeilDrawn())
            SessionLock.unlock()
    }

    function leave(): void {
        if (leaving || !held)
            return
        leaving = true
        if (veiled)
            coverAtOnce()
        else
            showVeils(1)
        unlockIfReady()
    }

    function coverAtOnce(): void {
        following = false
        covering = false
        const short = Array.from(veilFaces).filter(face => face.coverValue < 1)
        for (const face of short)
            face.follow(1)
        drawnVeilFaces = Array.from(drawnVeilFaces).filter(face => !short.includes(face))
    }

    function stageMoved(): void {
        if (SessionLock.stage === SessionLock.Locked && !leaving)
            veiled = false
        unlockIfReady()
        if (!held && leaving)
            uncover()
    }

    function check(password: string): void {
        if (!leavable)
            return
        handedOver = false
        const asked = visit
        checking = true
        Core.call("lock.check", { secret: password }, (ok, data) => {
            if (asked !== visit)
                return
            checking = false
            if (ok) {
                leave()
                return
            }
            missed(data?.msg ?? qsTr("Authentication failed"))
            secret = ""
        })
    }

    function typed(text: string): void {
        handedOver = false
        secret = text
    }

    function turnCameraOff(): void {
        privacyRefused = ""
        Core.call("camera.switch", { on: false }, (ok, reply) => {
            Core.logged("lock: turn the camera off")(ok, reply)
            if (!ok)
                lock.privacyRefused = "camera"
        })
    }

    function muteMicrophone(): void {
        privacyRefused = ""
        Core.call("audio.microphones", { mute: true }, (ok, reply) => {
            Core.logged("lock: mute the microphone")(ok, reply)
            if (!ok)
                lock.privacyRefused = "microphone"
        })
    }

    function showPerson(uid: int): void {
        if (pendingPerson >= 0 || checking || leaving)
            return
        pickedPerson = uid
        pendingPerson = uid
        failure = ""
        secret = ""
        const asked = visit
        Core.call("users.show", { uid: uid }, (ok, reply) => {
            Core.logged("lock: show another person's desktop")(ok, reply)
            handedOver = ok && asked === visit && held
            pendingPerson = -1
            if (!ok)
                failure = qsTr("That desktop couldn’t be shown")
        })
    }

    function stay(): void {
        visit += 1
        checking = false
        fingerMatched = false
        secret = ""
        failure = ""
        handedOver = false
        if (leaving && held) {
            leaving = false
            veiled = false
        }
    }

    function missed(message: string): void {
        failures += 1
        failure = qsTr("%1 (%2)").arg(message).arg(failures)
        refused()
    }

    onHeldChanged: {
        Shell.setShown("lock", held)
        secret = ""
        failure = ""
        failures = 0
        checking = false
        fingerMatched = false
        privacyRefused = ""
        pendingPerson = -1
        handedOver = false
    }
    onBehindChanged: if (behind) stay()
    onFingerUnlocksChanged: Shell.setShown("unlock", fingerUnlocks)
    onBarTimeAwayChanged: Shell.setShown("lockveil", barTimeAway)
    onCompositorLockedChanged: if (compositorLocked && !held) lockNow()

    property Timer handingOver: Timer {
        interval: Tokens.lockHandOverMs
        running: lock.handedOver
        onTriggered: lock.handedOver = false
    }

    property TextMetrics barDigits: TextMetrics {
        font.family: Tokens.fontText
        font.pixelSize: Tokens.barText
        font.weight: Tokens.weight
        font.features: { "tnum": 1 }
        text: Clock.format(Format.clockPattern, Clock.minute)
    }
    property TextMetrics barText: TextMetrics {
        font: lock.barDigits.font
        text: Format.barClock(Clock.minute)
    }

    property Connections stages: Connections {
        target: SessionLock
        function onStageChanged() { lock.stageMoved() }
        function onRefused() { lock.uncover() }
    }

    property Topic rise: Topic { name: SessionLock.allowed && Core.catalog.indexOf("hypr.rise") >= 0 ? "hypr.rise" : "" }
    property Connections rising: Connections {
        target: lock.rise
        function onChanged() { lock.fingersMoved(lock.rise.value) }
    }

    property Topic sessionTopic: Topic { name: "session" }
    property Topic wallpaperTopic: Topic { name: "wallpaper" }
    property LockTold notes: LockTold { following: lock.held || lock.veiled }
    property FlashTold flashes: FlashTold { following: lock.held }
    property Topic nowTopic: Topic { name: lock.held || lock.veiled ? "media.now" : "" }
    property Topic cameraTopic: Topic { name: (lock.held || lock.veiled) && Core.catalog.indexOf("camera.in_use") >= 0 ? "camera.in_use" : "" }
    property Topic microphoneTopic: Topic { name: (lock.held || lock.veiled) && Core.catalog.indexOf("audio.in_use") >= 0 ? "audio.in_use" : "" }
    property Topic captureTopic: Topic { name: (lock.held || lock.veiled) && Core.catalog.indexOf("capture") >= 0 ? "capture" : "" }
    property Topic usersTopic: Topic { name: (lock.held || lock.veiled) && Core.catalog.indexOf("users/*") >= 0 ? "users/lock" : "" }
    property Topic unlockTopic: Topic { name: lock.fingerUnlocks ? "fingerprint.unlock" : "" }
    property Topic fingerEvents: Topic {
        name: lock.fingerUnlocks ? "fingerprint.events" : ""
        onEvent: (name, data) => {
            if (!lock.leavable || !lock.fingerUnlocks)
                return
            if (name === "fingerprint.matched") {
                lock.fingerMatched = true
                lock.leave()
            } else if (name === "fingerprint.missed") {
                lock.missed(data?.message ?? "")
            }
        }
    }

    property Instantiator faces: Instantiator {
        model: Shell.outputs
        delegate: LockSurface {
            id: surface

            required property string modelData
            required property int index
            output: modelData

            LockFace {
                id: face
                width: surface.width
                height: surface.height
                output: surface.modelData
                startAt: 1
                takesTyping: true
                leaving: lock.leaving
                wallpaper: lock.wallpaperTopic.data
                notes: lock.notes
                failure: lock.failure
                secret: lock.secret
                checking: lock.checking
                fingerWaiting: lock.fingerWaiting
                fingerReading: lock.fingerReading
                fingerMatched: lock.fingerMatched
                music: surface.index === 0 && lock.musicPlaying
                musicTop: nowBar.pillTop
                musicOpened: nowBar.opened
                others: lock.others
                who: lock.who
                pendingPerson: lock.pendingPerson
                pickedPerson: lock.pickedPerson
                opening: lock.opening
                onPersonPicked: uid => lock.showPerson(uid)
                cameraInUse: lock.cameraInUse
                microphoneInUse: lock.microphoneInUse
                microphoneMuted: lock.microphoneMuted
                screenInUse: lock.screenInUse
                privacyRefused: lock.privacyRefused
                onCameraTurnedOff: lock.turnCameraOff()
                onMicrophoneMuteAsked: lock.muteMicrophone()
                onEntered: secret => lock.check(secret)
                onEdited: typed => lock.typed(typed)

                LockNowBar {
                    id: nowBar
                    active: face.music
                    width: surface.width
                    height: surface.height
                }

                Connections {
                    target: lock
                    function onRefused() { face.shake() }
                }
            }
            Loader {
                anchors.fill: parent
                active: lock.flashes.wash.showing
                sourceComponent: ScreenFlash { colour: lock.flashes.colour; wash: lock.flashes.wash }
                onLoaded: lock.flashes.wash.begin()
            }
        }
        onObjectAdded: (index, object) => lock.surfaces.push(object as LockSurface)
        onObjectRemoved: (index, object) => lock.surfaces = Array.from(lock.surfaces).filter(s => s !== object)
    }

    property Instantiator bareCovers: Instantiator {
        model: Shell.bareOutputs
        delegate: LockSurface {
            required property string modelData
            output: modelData
        }
    }

    property Instantiator veils: Instantiator {
        model: Shell.outputs
        delegate: LayerSurface {
            id: veil

            required property string modelData
            required property int index

            name: "lockveil"
            output: modelData
            layer: LayerSurface.Overlay
            anchors: LayerSurface.AnchorTop | LayerSurface.AnchorBottom | LayerSurface.AnchorLeft | LayerSurface.AnchorRight
            exclusiveZone: -1
            keyboard: LayerSurface.KeyboardNone
            inputTransparent: true
            shown: lock.veiled
            onShownChanged: {
                if (shown)
                    veilFace.barTime = lock.barTimeOn(veil.modelData)
            }

            LockFace {
                id: veilFace
                opacity: pose.opacity
                layer.enabled: pose.fading
                output: veil.modelData
                width: veil.width
                height: veil.height
                wallpaper: lock.wallpaperTopic.data
                notes: lock.notes
                music: veil.index === 0 && lock.musicPlaying
                musicTop: veilNowBar.pillTop
                others: lock.others
                who: lock.who
                cameraInUse: lock.cameraInUse
                microphoneInUse: lock.microphoneInUse
                microphoneMuted: lock.microphoneMuted
                screenInUse: lock.screenInUse
                privacyRefused: lock.privacyRefused
                onCameraTurnedOff: lock.turnCameraOff()
                onMicrophoneMuteAsked: lock.muteMicrophone()
                onCovered: lock.veilCovered()
                onUncovered: lock.veilUncovered()
                Component.onCompleted: lock.veilMade(veilFace)
                Component.onDestruction: lock.veilGone(veilFace)

                LockNowBar {
                    id: veilNowBar
                    active: veilFace.music
                    width: veil.width
                    height: veil.height
                }
            }

            property Connections swaps: Connections {
                target: veil.window
                enabled: veil.shown && !lock.drawnVeilFaces.includes(veilFace)
                function onFrameSwapped() { lock.veilDrawn(veilFace) }
            }
        }
    }
}
