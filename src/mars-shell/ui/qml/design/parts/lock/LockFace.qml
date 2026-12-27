pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: face

    required property var wallpaper
    required property LockNotes notes
    property string output: ""
    property rect barTime
    property real startAt: 0
    property string failure
    property string secret
    property bool checking: false
    property bool takesTyping: false
    property bool leaving: false
    property list<var> others: []
    property string who: ""
    property int pendingPerson: -1
    property int pickedPerson: -1
    property bool opening: false
    readonly property var picked: others.find(person => person.uid === pickedPerson) ?? ({})
    property real musicTop: 0
    property real musicOpened: 0
    readonly property bool hasCompany: others.length > 0 && who !== ""
    property bool music: false
    property bool cameraInUse: false
    property bool microphoneInUse: false
    property bool microphoneMuted: false
    property bool screenInUse: false
    property string privacyRefused: ""
    property bool fingerWaiting: false
    property bool fingerReading: false
    property bool fingerMatched: false
    default property alias musicSlot: musicHolder.data
    readonly property alias coverValue: cover.value
    readonly property alias coverTarget: cover.target
    readonly property alias pose: coverPose
    readonly property real amount: Math.min(1, Math.max(0, pose.at))
    readonly property real opaqueAt: 0.6
    readonly property real shown: Math.min(1, amount / opaqueAt)
    readonly property real zoomMost: 0.04
    readonly property real solidFade: 1.35
    readonly property real copyFade: 0.05
    readonly property real clockFadeFrom: 0.03
    readonly property real clockFade: 0.1
    readonly property real settledAt: 0.99
    readonly property real dateAlpha: 0.72
    readonly property real lineAlpha: 0.62
    readonly property real liftDepth: 0.32
    readonly property real failureAlpha: 0.86
    readonly property size vignetteReach: Qt.size(1.2, 0.95)
    readonly property point vignetteCenter: Qt.point(0.5, 0.46)
    readonly property real vignetteClear: 0.36
    readonly property real vignetteEdge: 0.62
    readonly property real vignetteUpper: 0.26
    readonly property real vignetteLower: 0.42
    readonly property real riseFrom: height * Tokens.lockRiseShare
    readonly property real dot: height * Tokens.lockDotShare
    readonly property bool fromBar: pose.travels && barTime.width > 0
    readonly property real barScale: fromBar ? barZero.tightBoundingRect.height / Math.max(1, clock.digitHeight) : 0.9
    readonly property real flight: fromBar ? cover.value : 1
    readonly property real clockScale: barScale + (1 - barScale) * flight
    readonly property point clockHome: Qt.point((width - clock.implicitWidth) / 2,
                                                height * Tokens.lockClockMiddle - clock.implicitHeight / 2)
    readonly property point clockStart: fromBar
        ? Qt.point(barTime.x + barTime.width / 2 - (clock.pad + (clock.implicitWidth - 2 * clock.pad) / 2) * barScale,
                   barDigitTop - clock.pad * barScale)
        : Qt.point(clockHome.x + clock.implicitWidth * (1 - barScale) / 2, clockHome.y + clock.implicitHeight * (1 - barScale) / 2)
    readonly property real barDigitTop: barTime.y + (barTime.height - barMetrics.height) / 2 + barMetrics.ascent
                                        - barZero.tightBoundingRect.height
    readonly property point clockAt: Qt.point(clockStart.x + (clockHome.x - clockStart.x) * flight,
                                              clockStart.y + (clockHome.y - clockStart.y) * flight)
    readonly property real zoom: 1 + zoomMost * amount

    signal entered(string secret)
    signal edited(string secret)
    signal cameraTurnedOff()
    signal microphoneMuteAsked()
    signal personPicked(int uid)
    signal covered()
    signal uncovered()

    function follow(progress: real): void { cover.jump(progress) }
    function release(target: real, speed: real): void {
        if (cover.value === target && speed === 0 && !cover.running) {
            cover.jump(target)
            arrived()
            return
        }
        cover.target = target
        cover.speed = speed
    }
    function arrived(): void {
        if (cover.target >= 1)
            covered()
        else if (cover.target <= 0)
            uncovered()
    }
    function shake(): void { wobble.play() }

    Spring {
        id: cover
        feel: face.pose.travels ? Feels.cover : Feels.fade
        value: face.startAt
        target: face.startAt
        onSettled: face.arrived()
    }
    CoverPose { id: coverPose; progress: cover.value }
    Shake { id: wobble }
    Spring {
        id: clear
        feel: Feels.fade
        value: 1
        target: face.opening ? 0 : 1
    }

    FontMetrics { id: barMetrics; font: barCopy.font }
    TextMetrics { id: barZero; font: barCopy.font; text: "0" }

    LockBackdrop {
        id: backdrop
        anchors.fill: parent
        wallpaper: face.wallpaper
        output: face.output
        zoom: face.zoom
        opacity: face.shown
    }

    ShaderEffect {
        anchors.fill: parent
        opacity: face.shown
        property size reach: face.vignetteReach
        property point center: face.vignetteCenter
        property real clear: face.vignetteClear
        property real edge: face.vignetteEdge
        property real upper: face.vignetteUpper
        property real lower: face.vignetteLower
        fragmentShader: "qrc:/shaders/vignette.frag.qsb"
    }

    component Extra: Item {
        id: extra

        required property real from
        property bool wanted: true
        property bool staysWhileOpening: false
        readonly property bool present: wanted && (staysWhileOpening || !face.opening) && (!face.pose.travels || face.coverTarget >= from) && face.pose.at >= from

        opacity: fade.value
        transform: Translate { y: (1 - rise.value) * face.riseFrom }

        Spring {
            id: fade
            feel: Feels.fade
            value: extra.wanted && face.startAt >= extra.from ? 1 : 0
            target: extra.present ? 1 : 0
        }
        Spring {
            id: rise
            feel: extra.present ? Feels.enter : Feels.leave
            value: extra.wanted && face.startAt >= extra.from ? 1 : 0
            target: extra.present ? 1 : 0
        }
    }

    Extra {
        from: Tokens.lockDateFrom
        x: (face.width - width) / 2
        y: face.height * Tokens.lockDateTop
        width: date.implicitWidth
        height: date.implicitHeight

        Lift {
            anchors.fill: parent
            depth: face.liftDepth
            Txt {
                id: date
                text: Clock.format(Format.clockWeekdayPattern, Clock.minute)
                color: Theme.alpha("white", face.dateAlpha)
                size: face.height * Tokens.lockDateShare
            }
        }
    }

    Txt {
        id: barCopy
        visible: face.fromBar && opacity > 0
        x: face.clockAt.x + (face.barTime.x - face.clockStart.x) * face.clockScale / face.barScale
        y: face.clockAt.y + (face.barTime.y - face.clockStart.y) * face.clockScale / face.barScale
        height: face.barTime.height
        transformOrigin: Item.TopLeft
        scale: face.clockScale / face.barScale
        opacity: Math.max(0, 1 - face.amount / face.copyFade)
        size: Tokens.secondary
        num: true
        text: Format.barClock(Clock.minute)
    }

    GlassClock {
        id: clock
        x: face.clockAt.x
        y: face.clockAt.y
        transformOrigin: Item.TopLeft
        scale: face.clockScale
        opacity: clear.value * (face.fromBar ? Math.min(1, Math.max(0, face.amount - face.clockFadeFrom) / face.clockFade) : face.shown)
        size: face.height * Tokens.lockClockShare
        wall: backdrop.texture
        morphs: face.coverValue > face.settledAt && face.coverTarget >= 1
        solid: Math.max(0, 1 - face.amount * face.solidFade)
        wallRect: Qt.rect(((x - face.width / 2) / face.zoom + face.width / 2) / face.width,
                          ((y - face.height / 2) / face.zoom + face.height / 2) / face.height,
                          implicitWidth * scale / face.zoom / face.width,
                          implicitHeight * scale / face.zoom / face.height)
    }

    Extra {
        from: Tokens.lockLineFrom
        wanted: face.hasCompany
        x: (face.width - width) / 2
        y: face.height * Tokens.lockNameTop
        width: nameText.width
        height: nameText.implicitHeight

        Lift {
            anchors.fill: parent
            depth: face.liftDepth
            Txt {
                id: nameText
                objectName: "lock.who"
                width: Math.min(implicitWidth, face.width * Tokens.lockNameWidest)
                elide: Text.ElideRight
                text: face.who
                color: "white"
                size: face.height * Tokens.lockNameShare
                font.weight: Font.Medium
            }
        }
    }

    Extra {
        from: Tokens.lockLineFrom
        wanted: face.notes.hasLine
        x: (face.width - width) / 2
        y: face.height * (face.hasCompany ? Tokens.lockLineUnderName : Tokens.lockLineTop)
        width: line.implicitWidth
        height: line.implicitHeight

        Lift {
            anchors.fill: parent
            depth: face.liftDepth
            LockLine {
                id: line
                opacity: face.lineAlpha
                notes: face.notes
                textSize: face.height * Tokens.lockLineShare
                widest: face.width * Tokens.lockLineWidest
            }
        }
    }

    Extra {
        from: Tokens.lockLineFrom
        wanted: face.notes.ownText !== ""
        x: (face.width - width) / 2
        y: face.height * Tokens.lockOwnTop
        width: ownText.width
        height: ownText.implicitHeight

        Lift {
            anchors.fill: parent
            depth: face.liftDepth
            Txt {
                id: ownText
                width: Math.min(implicitWidth, face.width * Tokens.lockLineWidest)
                elide: Text.ElideRight
                text: face.notes.ownText
                color: Theme.alpha("white", face.dateAlpha)
                size: face.height * Tokens.lockOwnShare
            }
        }
    }

    Extra {
        id: fieldSlot
        from: Tokens.lockLineFrom
        wanted: face.takesTyping && !face.leaving && (field.text !== "" || face.checking)
        x: wobble.offset
        y: face.height * Tokens.lockFieldMiddle - height / 2
        width: face.width
        height: field.implicitHeight

        LockField {
            id: field
            objectName: "lockField"
            anchors.fill: parent
            dot: face.dot
            checking: face.checking
            closed: face.pendingPerson >= 0
            secret: face.secret
            enabled: face.takesTyping
            focus: face.takesTyping
            onEntered: secret => face.entered(secret)
            onEdited: secret => face.edited(secret)
        }
    }

    Lift {
        visible: face.takesTyping && mark.opacity > 0
        x: (face.width - width) / 2 + wobble.offset
        y: face.height * Tokens.lockFieldMiddle - height / 2
        width: mark.size
        height: mark.size
        sigma: face.dot * field.shadeShare
        drop: face.dot * field.dropShare

        FingerprintMark {
            id: mark
            size: Math.round(face.height * Tokens.lockMark)
            shown: face.fingerMatched || (face.fingerWaiting && !face.leaving && !face.opening && field.text === "" && !face.checking)
            reading: face.fingerReading
            matched: face.fingerMatched
        }
    }

    Extra {
        from: Tokens.lockLineFrom
        wanted: face.takesTyping && !face.leaving && face.failure !== ""
        x: (face.width - width) / 2
        y: face.height * Tokens.lockFailureTop
        width: failureText.implicitWidth
        height: failureText.implicitHeight

        Lift {
            anchors.fill: parent
            Txt {
                id: failureText
                text: face.failure
                color: Theme.alpha("white", face.failureAlpha)
                size: face.height * Tokens.lockFailureShare
                font.weight: Font.Medium
            }
        }
    }

    Extra {
        from: Tokens.lockLineFrom
        wanted: face.cameraInUse || face.microphoneInUse || face.screenInUse
        staysWhileOpening: true
        x: face.width - width - Tokens.lockCornerInset
        y: Tokens.lockCornerInset
        width: privacy.width
        height: privacy.height

        LockPrivacy {
            id: privacy
            camera: face.cameraInUse
            microphone: face.microphoneInUse
            microphoneMuted: face.microphoneMuted
            screen: face.screenInUse
            refused: face.privacyRefused
            onCameraTurnedOff: face.cameraTurnedOff()
            onMicrophoneMuteAsked: face.microphoneMuteAsked()
        }
    }

    Extra {
        from: Tokens.lockMusicFrom
        wanted: face.music
        width: face.width
        height: face.height

        Item {
            id: musicHolder
            anchors.fill: parent
        }
    }

    Extra {
        from: Tokens.lockMusicFrom
        wanted: face.hasCompany && !face.leaving
        x: (face.width - width) / 2
        y: face.height - height - (face.music ? face.musicTop + face.height * Tokens.lockPeopleAboveMusic
                                              : face.height * Tokens.lockPeopleBottom)
        width: people.implicitWidth
        height: people.implicitHeight

        LockPeople {
            id: people
            anchors.fill: parent
            opacity: 1 - face.musicOpened
            visible: opacity > 0
            enabled: face.takesTyping && face.musicOpened === 0 && !face.opening
            others: face.others
            unit: face.height * Tokens.lockPeopleShare
            widest: face.width * Tokens.lockPeopleWidest
            onPicked: uid => face.personPicked(uid)
            onDismissed: field.take()
            onTyped: text => field.takeTyped(text)
        }
    }

    Extra {
        from: Tokens.lockLineFrom
        wanted: face.opening
        staysWhileOpening: true
        x: (face.width - width) / 2
        y: face.height * Tokens.lockOpeningTop
        width: opened.implicitWidth
        height: opened.implicitHeight

        LockOpening {
            id: opened
            anchors.fill: parent
            who: Format.personName(face.picked)
            picture: face.picked.picture ?? ""
            unit: face.height
            widest: face.width * Tokens.lockNameWidest
            shown: face.opening
        }
    }
}
