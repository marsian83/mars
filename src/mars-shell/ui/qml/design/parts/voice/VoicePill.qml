pragma ComponentBehavior: Bound
import QtQuick

LayerSurface {
    id: voicePill
    layer: LayerSurface.Overlay
    anchors: LayerSurface.AnchorBottom
    keyboard: LayerSurface.KeyboardNone
    exclusiveZone: -1
    marginBottom: bottom - roomBottom
    implicitWidth: maxW + 2 * roomX
    implicitHeight: roomTop + h + roomBottom

    readonly property int bottom: 112
    readonly property int roomX: 90
    readonly property int roomTop: 40
    readonly property int roomBottom: Tokens.shadowRoom[2]
    readonly property int maxW: 480
    readonly property int textMax: 300
    readonly property int h: 40
    readonly property int pad: 16
    readonly property int stopD: 24
    readonly property int stopRoom: stopD + 8
    readonly property int captionGap: 10
    readonly property real rippleS: 1.1
    readonly property int textGap: 12
    readonly property real barsSpan: voiceBars.span
    readonly property real wListen: barsSpan + 2 * pad + 8
    readonly property real wWork: barsSpan + 2 * pad - 4
    readonly property int captionMs: 1800
    readonly property int checkAfterMs: 120
    readonly property var listening: ["listening", "loading", "hands-free"]

    readonly property bool isOpen: shown
    function open(a: var): void {}
    function close(): void {}
    function toggle(a: var): void {}

    required property var pillState
    required property real level
    signal undoAsked(string heard, string meant)
    signal pointerMoved(bool onPill)
    onPillStateChanged: follow()
    onLevelChanged: if (listening.indexOf(mode) >= 0) {
        voice.target = level
        aura.target = level
    }
    property string mode: ""
    property var message: null
    property string words: ""
    property real clock: 0
    property int lastSeq: -1

    Spring { id: width_; feel: Tokens.springy(Feels.enter); Component.onCompleted: jump(voicePill.wListen) }
    Envelope { id: voice; feel: Feels.syllable }
    Envelope { id: aura; feel: Feels.aura }
    Spring { id: armed; essential: true; feel: Feels.glide }
    Spring { id: work; essential: true; feel: Feels.glide }
    Spring { id: stop; feel: Feels.glide }
    Spring { id: caption; feel: Feels.glide }
    Spring { id: barsAlpha; essential: true; feel: Feels.glide; Component.onCompleted: jump(1) }
    Spring { id: textA; essential: true; feel: Feels.glide }
    Spring { id: check; feel: Tokens.springy(Feels.snap) }
    Spring { id: glowS; essential: true; feel: Feels.glide }
    Spring { id: shake; feel: Tokens.springy(Feels.wobble) }
    Spring { id: textW; feel: Tokens.springy(Feels.enter) }
    Spring { id: textX; feel: Feels.track }

    function wanted(): real {
        let w = wListen + (words !== "" ? textW.target + textGap : 0)
        if (mode === "hands-free")
            w += stopRoom + caption.target * (voiceWords.captionAdvance + captionGap)
        return Math.min(maxW, w)
    }
    function reset(): void {
        width_.jump(wListen)
        for (const s of [voice, aura])
            s.jump(0)
        for (const s of [work, stop, caption, textA, check, glowS, shake, armed, textW, textX])
            s.jump(0)
        barsAlpha.feel = Feels.glide
        barsAlpha.jump(1)
        message = null
        voiceBars.clear()
        clock = 0
        words = ""
    }

    function follow(): void {
        const m = pillState.mode ?? null
        const seq = pillState.seq ?? 0
        if (m === null) {
            disappear()
            return
        }
        const fresh = mode === "" || mode === "done" || mode === "message" || seq !== lastSeq
        if (m === "message") {
            if (pillState.message && (mode !== "message" || seq !== lastSeq))
                say(pillState.message, mode === "")
        } else if (m === "done") {
            if (mode !== "done")
                finish()
        } else {
            if (fresh && listening.concat(["working"]).indexOf(mode) < 0)
                reset()
            setState(m)
            setWords(pillState.live ?? "")
        }
        armed.target = pillState.armed ? 1 : 0
        lastSeq = seq
        appear()
    }
    function setState(s: string): void {
        if (s === mode)
            return
        const previous = mode
        mode = s
        if (s === "working") {
            work.target = 1
            stop.target = 0
            caption.target = 0
            voice.target = 0
            aura.target = 0
            glowS.target = 0.55
            width_.target = words !== "" ? Math.min(maxW, wListen + textW.target + textGap) : wWork
        } else {
            work.target = 0
            glowS.target = 1
            if (s === "hands-free") {
                stop.target = 1
                if (previous !== "hands-free") {
                    caption.target = 1
                    captionTimer.restart()
                }
            }
            width_.target = wanted()
        }
    }
    function setWords(t: string): void {
        const w = t.split(/\s+/).filter(x => x).join(" ")
        if (w === words || listening.concat(["working"]).indexOf(mode) < 0)
            return
        words = w
        if (caption.target)
            caption.target = 0
        Qt.callLater(() => {
            const full = voiceWords.wordsAdvance
            textW.target = Math.min(voicePill.textMax, full)
            textX.target = Math.max(0, full - voicePill.textMax)
            width_.target = voicePill.wanted()
        })
    }
    function finish(): void {
        mode = "done"
        barsAlpha.feel = Feels.fade
        barsAlpha.target = 0
        work.target = 1
        stop.target = 0
        caption.target = 0
        width_.target = h
        check.jump(0)
        checkTimer.restart()
        glowS.target = 0
        aura.jump(Math.max(aura.value, 0.6))
    }
    function say(m: var, fromNothing: bool): void {
        if (fromNothing)
            reset()
        mode = "message"
        message = m
        barsAlpha.target = 0
        words = ""
        textW.jump(0)
        textA.jump(0)
        textA.target = 1
        stop.target = 0
        caption.target = 0
        check.target = 0
        glowS.target = 0
        messageRow.calm()
        if (m.shake)
            shake.speed += 260
        Qt.callLater(() => width_.target = Math.min(voicePill.maxW, messageRow.wantedWidth))
    }
    function appear(): void {
        if (shown && !presence.leaving)
            return
        shown = true
        presence.enter()
    }
    function disappear(): void {
        if (mode === "")
            return
        presence.leave(() => {
            if ((voicePill.pillState.mode ?? null) === null) {
                voicePill.shown = false
                voicePill.mode = ""
                voicePill.message = null
                voiceBars.slots = ({})
            }
        })
    }
    readonly property bool clickable: mode === "message" && !!message && !!message.chip
    onClickableChanged: Qt.callLater(region)
    onShownChanged: Qt.callLater(region)
    function region(): void {
        if (clickable)
            setInputItems([hit])
        else
            setInputItems([])
    }

    Timer { id: captionTimer; interval: voicePill.captionMs; onTriggered: { caption.target = 0; if (voicePill.mode === "hands-free") width_.target = voicePill.wanted() } }
    Timer { id: checkTimer; interval: voicePill.checkAfterMs; onTriggered: if (voicePill.mode === "done") check.target = 1 }

    FrameTicker {
        running: voicePill.shown && (voiceBars.drawn || glow.lit)
        onTick: dt => {
            voicePill.clock += dt
            if (voicePill.listening.indexOf(voicePill.mode) >= 0)
                voiceBars.listen(dt, voice.value)
            voiceBars.paint()
        }
    }

    readonly property real pw: Math.max(h, width_.value)
    readonly property real left: pad + Tokens.unit(caption.value) * (voiceWords.captionAdvance + captionGap)
    readonly property real right: pw - Tokens.unit(stop.value) * stopRoom - pad
    readonly property real wordsW: Math.max(0, textW.value)
    readonly property real barsX: left + Math.max(0, (right - left - (barsSpan + Math.min(1, wordsW / textGap) * textGap + wordsW)) / 2)
    readonly property real textAt: barsX + barsSpan + textGap
    readonly property real textShown: Math.min(wordsW, Math.max(0, right - barsX - barsSpan - textGap))

    Presence {
        id: presence
        width: voicePill.width
        height: voicePill.height
        origin: Qt.point(0.5, (voicePill.roomTop + voicePill.h) / voicePill.height)
        lift: 6
        cache: false
        shift: Qt.point(shake.value, 0)

        Item {
            width: voicePill.width
            height: voicePill.height

            VoiceGlow {
                id: glow
                anchors.fill: parent
                mode: voicePill.mode
                clock: voicePill.clock
                auraAmount: aura.value
                glowAmount: glowS.value
                checkAmount: check.value
                ripplePeriod: voicePill.rippleS
                box: Qt.rect(face.x, face.y, face.width, face.height)
                radius: voicePill.h / 2
            }

            Glass {
                id: face
                pill: true
                x: Math.round((parent.width - width) / 2)
                y: voicePill.roomTop
                width: voicePill.pw
                height: voicePill.h

                Item {
                    id: inside
                    x: -1
                    y: -1
                    width: face.width
                    height: face.height
                    layer.enabled: true
                    layer.effect: ShaderEffect {
                        property size size: Qt.size(inside.width, inside.height)
                        property real radius: inside.height / 2
                        fragmentShader: "qrc:/shaders/round.frag.qsb"
                    }

                    VoiceBars {
                        id: voiceBars
                        x: voicePill.barsX
                        clock: voicePill.clock
                        workingAmount: work.value
                        armedAmount: armed.value
                        alpha: barsAlpha.value
                        rowHeight: voicePill.h
                        ripplePeriod: voicePill.rippleS
                    }

                    VoiceWords {
                        id: voiceWords
                        words: voicePill.words
                        wordsX: voicePill.textAt
                        shownWidth: voicePill.textShown
                        slid: textX.value
                        alpha: barsAlpha.value
                        captionAmount: caption.value
                        rowHeight: voicePill.h
                        inset: voicePill.pad
                    }

                    VoiceStop {
                        amount: stop.value
                        diameter: voicePill.stopD
                        x: voicePill.pw - voicePill.pad + 4 - voicePill.stopD / 2
                        y: voicePill.h / 2
                    }

                    VoiceCheck {
                        progress: check.value
                        width: voicePill.pw
                        height: voicePill.h
                    }

                    VoiceMessage {
                        id: messageRow
                        message: voicePill.message
                        alpha: textA.value
                        pillWidth: voicePill.pw
                        pillHeight: voicePill.h
                        inset: voicePill.pad
                        onUndoTapped: {
                            const learned = voicePill.pillState.learned
                            if (learned)
                                voicePill.undoAsked(learned.heard, learned.meant)
                        }
                    }
                }

                Item {
                    id: hit
                    anchors.fill: parent
                    HoverHandler {
                        enabled: voicePill.clickable
                        onHoveredChanged: voicePill.pointerMoved(hovered)
                    }
                }
            }
        }
    }
}
