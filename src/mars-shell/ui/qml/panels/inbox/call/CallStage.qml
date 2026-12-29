pragma ComponentBehavior: Bound
import QtQuick

DarkStage {
    id: stage

    required property CallCard card
    readonly property var call: card.call
    signal trayAsked(string which)

    readonly property bool video: card.moving
    readonly property bool voice: !video
    readonly property bool bar: card.bar
    readonly property bool group: !!call.group
    readonly property bool theirsShown: video && !group && !!call.their_video && !!call.video_in
    readonly property bool tiled: video && group && pictures.count > 0
    readonly property bool faceShown: !theirsShown && !tiled
    readonly property bool oursOn: (!!call.camera || !!call.sharing) && !!call.video_out
    readonly property real aspect: tiled ? Tokens.callGroupAspect : theirsShown && pictures.theirFrame.width > 0
        ? Math.max(Tokens.callAspectMin, Math.min(Tokens.callAspectMax, pictures.theirFrame.width / pictures.theirFrame.height))
        : Tokens.callWideAspect
    readonly property real narrowest: Math.max(Tokens.callMinWidth, actions.implicitWidth + 2 * Tokens.callStagePad)
    readonly property real expandedWidth: card.chosenWidth > 0 ? card.chosenWidth : aspect < 1 ? Tokens.callTallWidth : Tokens.callVideoWidth
    readonly property real barWidth: 2 * Tokens.callStagePad + 2 * Tokens.roundControlCompact + Tokens.callBarWords
                                     + actions.implicitWidth + 2 * Tokens.gap + Tokens.controlGap
    readonly property real voiceWidth: Math.max(Tokens.callVoiceWidth, actions.implicitWidth + 2 * Tokens.callStagePad)
    readonly property real targetWidth: bar ? barWidth
                                      : !video ? voiceWidth
                                      : card.collapsed ? Tokens.callCompactWidth : Math.max(narrowest, expandedWidth)
    readonly property real targetHeight: video ? targetWidth / aspect
                                       : bar ? Tokens.roundControlCompact + 2 * Tokens.callStagePad
                                       : voiceFaceHeight + actions.fullHeight + 3 * Tokens.callStagePad
    readonly property real controlsTop: height - Tokens.callStagePad - mix(actions.fullHeight, Tokens.roundControlCompact, toSmall.value)
    readonly property bool wordsReachSelf: selfSpot.current && (width + face.wordsWidth) / 2 > selfSpot.x - Tokens.gap

    readonly property bool crowded: group && (call.people ?? []).length > 0
    readonly property real wordsRoom: voiceWidth - 2 * Tokens.callStagePad
    readonly property real topHeight: crowded ? crowd.implicitHeight : Tokens.faceXL
    readonly property real fullNameTop: Tokens.callStagePad + topHeight + Tokens.controlGap + 2 * Tokens.callNameGap
    readonly property real voiceFaceHeight: topHeight + Tokens.controlGap + 3 * Tokens.callNameGap + name.height + fullLine.height
    readonly property real barWordsLeft: Tokens.callStagePad + Tokens.roundControlCompact + Tokens.gap
    readonly property real barNameTop: (height - name.height - Tokens.callNameGap - briefLine.height) / 2
    readonly property real lineTop: Math.round(mix(fullNameTop, barNameTop, toBar.value) + name.height + Tokens.callNameGap)

    function mix(full: real, small: real, share: real): real {
        return full + (small - full) * share
    }
    function wordsLeft(fullWidth: real): real {
        return Math.round(mix((width - fullWidth) / 2, barWordsLeft, toBar.value))
    }
    function settle(): void {
        wide.jump(targetWidth)
        tall.jump(targetHeight)
        toBar.jump(toBar.target)
        toSmall.jump(toSmall.target)
    }
    function follow(contentWidth: real): void {
        wide.jump(contentWidth)
        tall.jump(contentWidth / aspect)
    }

    width: Math.round(wide.value)
    height: Math.round(tall.value)
    Concentric.minimum: Tokens.control
    radius: Concentric.largest

    Spring { id: wide; feel: Feels.fit; target: stage.targetWidth }
    Spring { id: tall; feel: Feels.fit; target: stage.targetHeight }
    Spring { id: toBar; feel: Feels.fit; target: stage.bar ? 1 : 0 }
    Spring { id: toSmall; feel: Feels.fit; target: stage.card.collapsed ? 1 : 0 }

    PhotoBackdrop {
        anchors.fill: parent
        visible: stage.faceShown
        corner: stage.radius
        picture: stage.call.picture ?? ""
    }
    CallPictures {
        id: pictures
        anchors.fill: parent
        call: stage.call
        corner: stage.radius
        theirs: stage.theirsShown
        tiles: stage.video && stage.group
        tilesTop: stage.card.collapsed ? Tokens.callTileGap : head.y + head.height + Tokens.callStagePad
        tilesBottom: stage.card.collapsed ? stage.height - Tokens.callTileGap : stage.controlsTop - Tokens.callStagePad
        tilesSide: stage.radius - Tokens.control
    }
    Scrim {
        anchors.left: parent.left
        anchors.right: parent.right
        height: Tokens.roundControl * 2
        radius: stage.radius
        visible: stage.theirsShown
    }
    Scrim {
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.bottom: parent.bottom
        height: stage.height - stage.controlsTop + Tokens.roundControl
        radius: stage.radius
        fromBottom: true
        visible: stage.theirsShown || (stage.tiled && stage.card.collapsed)
    }
    Fade {
        readonly property real centred: (stage.controlsTop - height) / 2
        readonly property real clearOfSelf: selfSpot.y - Tokens.callStagePad - height
        x: Tokens.callStagePad
        y: Math.max(Tokens.callStagePad, stage.wordsReachSelf ? Math.min(centred, clearOfSelf) : centred)
        width: stage.width - 2 * Tokens.callStagePad
        height: face.implicitHeight
        current: stage.faceShown && stage.video
        CallFace {
            id: face
            width: parent.width
            call: stage.call
            line: lineWords.text
            small: stage.card.collapsed
        }
    }
    Fade {
        x: Tokens.callStagePad
        y: Tokens.callStagePad
        width: stage.width - 2 * Tokens.callStagePad
        height: crowd.implicitHeight
        current: stage.voice && stage.crowded && !stage.bar
        CallCrowd {
            id: crowd
            anchors.horizontalCenter: parent.horizontalCenter
            call: stage.call
            room: stage.wordsRoom - 2 * Tokens.roundControlCompact
        }
    }
    Morph {
        id: portrait
        at: toBar.value
        moving: toBar.running
        first: Qt.rect((stage.width - Tokens.faceXL) / 2, Tokens.callStagePad, Tokens.faceXL, Tokens.faceXL)
        second: Qt.rect(Tokens.callStagePad, Tokens.callStagePad, Tokens.roundControlCompact, Tokens.roundControlCompact)
        Fade {
            anchors.fill: parent
            current: stage.voice && (stage.bar || !stage.crowded)
            Avatar {
                size: portrait.bodyWidth
                ink: "white"
                name: stage.call.name ?? ""
                picture: stage.call.picture ?? ""
            }
        }
    }
    Fade {
        readonly property real fullWidth: Math.min(name.implicitWidth, stage.wordsRoom)
        x: stage.wordsLeft(fullWidth)
        y: Math.round(stage.mix(stage.fullNameTop, stage.barNameTop, toBar.value))
        width: name.width
        height: name.height
        current: stage.voice
        StageLabel {
            id: name
            width: Math.min(implicitWidth, stage.bar ? Tokens.callBarWords : stage.wordsRoom)
            horizontalAlignment: Text.AlignHCenter
            role: "title"
            wrapMode: stage.bar ? Text.NoWrap : Text.Wrap
            maximumLineCount: stage.bar ? 1 : 2
            text: stage.call.name ?? ""
        }
    }
    component VoiceLine: Fade {
        id: voiceLine
        property alias text: words.text
        property real room
        width: Math.min(words.implicitWidth, room)
        height: words.implicitHeight
        StageLabel {
            id: words
            width: voiceLine.width
            role: "sub"
            quiet: true
            num: true
        }
    }
    VoiceLine {
        id: fullLine
        x: stage.wordsLeft(width)
        y: stage.lineTop
        current: stage.voice && !stage.bar
        room: stage.wordsRoom
        text: lineWords.text
    }
    VoiceLine {
        id: briefLine
        x: stage.wordsLeft(width)
        y: stage.lineTop
        current: stage.bar
        room: Tokens.callBarWords
        text: lineWords.brief
    }
    CallHead {
        id: head
        x: Tokens.callStagePad
        y: Tokens.callStagePad
        width: stage.width - 3 * Tokens.callStagePad - Tokens.roundControlCompact
        current: stage.video && !stage.faceShown && !stage.card.collapsed
        name: stage.call.name ?? ""
        line: lineWords.text
    }
    Fade {
        id: sizingSpot
        anchors.right: parent.right
        anchors.top: parent.top
        anchors.margins: Tokens.callStagePad
        width: sizing.width
        height: sizing.height
        current: !stage.card.ringing
        RoundControl {
            id: sizing
            objectName: "inbox.call.size"
            compact: true
            captioned: false
            glyph: stage.card.collapsed ? Tokens.glyphExpand : Tokens.glyphCollapse
            swap: GlyphSwap { among: [Tokens.glyphExpand, Tokens.glyphCollapse] }
            tip: stage.card.collapsed ? "Make the call bigger" : "Make the call small"
            onClicked: stage.card.setCollapsed(!stage.card.collapsed)
        }
    }
    Fade {
        id: selfSpot
        readonly property real across: Math.max(Tokens.callSelfMin, stage.width * Tokens.callSelfShare)
        x: stage.width - width - Tokens.callStagePad
        y: stage.controlsTop - height - Tokens.callStagePad
        width: across
        height: Math.round(across / (stage.aspect < 1 ? 1 / Tokens.callWideAspect : Tokens.callWideAspect))
        current: stage.video && !stage.card.collapsed
        SelfView {
            anchors.fill: parent
            source: stage.video && stage.oursOn ? stage.call.video_out : ""
            mirror: !stage.call.sharing
            offWords: stage.card.cameraNote?.words ?? "Camera off"
            tip: stage.card.cameraNote?.tip ?? ""
        }
    }
    CallActions {
        id: actions
        x: Math.round(stage.mix((stage.width - drawnWidth) / 2, stage.width - Tokens.callStagePad - sizing.width - Tokens.controlGap - drawnWidth, toBar.value))
        y: Math.round(stage.controlsTop)
        card: stage.card
        onTrayAsked: which => stage.trayAsked(which)
    }
    CallLine {
        id: lineWords
        call: stage.call
        cameraNote: stage.card.cameraNote
        now: stage.card.now
        problem: stage.card.againProblem
        service: stage.call.service_name ?? ""
    }
}
