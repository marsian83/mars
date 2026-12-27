pragma ComponentBehavior: Bound
import QtQuick

Popover {
    id: sound
    name: "sound"
    contentReady: sinkRows.ready && sourceRows.ready && streamRows.ready && recordingRows.ready && (soundsTopic.ready || Core.catalog.indexOf("sounds") < 0)

    readonly property var audioState: audio.data
    readonly property var effectsState: effectsTopic.data ?? ({})
    readonly property var linkNodes: linkSound.data.nodes ?? ({})
    readonly property var together: linkSound.data.together ?? null
    readonly property bool missing: !!audioState.missing
    readonly property var systemSounds: soundsTopic.data
    readonly property bool systemSoundsShown: systemSounds.volumes !== undefined
    readonly property real mainHeight: mainPage.implicitHeight
    property string side: "output"
    property string tuned: ""
    property int stageIndex: -1
    property var severalPicked: []
    property bool severalWanted: false
    readonly property string togetherNode: "mars-link.together"
    readonly property var togetherRow: sinkRows.list.find(row => row.name === togetherNode) ?? null
    property int appNode: -1
    property bool appRecording: false

    onTogetherRowChanged: playSeveralIfReady()

    readonly property bool tunedIsMic: sourceRows.list.some(row => row.name === tuned)
    readonly property var tuning: tuningOf(tuned)
    readonly property var rack: tuning ? tuning.rack : []
    readonly property var stage: stageIndex >= 0 && stageIndex < rack.length ? rack[stageIndex] : null

    function tuningOf(device: string): var {
        return effectsState.devices ? (effectsState.devices[device] ?? null) : null
    }
    function linkNote(node: string): var {
        const note = linkNodes[node]
        return note && note.note !== "" ? note : null
    }
    function playTogether(sinks: var, description: string): void {
        severalWanted = sinks.length >= 2
        Core.call("link.together", { sinks: sinks, description: description }, Core.logged("sound: play on several"))
        playSeveralIfReady()
    }
    function playSeveralIfReady(): void {
        if (!severalWanted || !togetherRow)
            return
        severalWanted = false
        if (!togetherRow["default"])
            pick("sink", togetherNode)
    }
    function clickSeveral(): void {
        if (togetherRow && !togetherRow["default"])
            pick("sink", togetherNode)
        else
            openSeveral()
    }
    function deviceLabel(device: string): string {
        const row = sinkRows.list.concat(sourceRows.list).find(r => r.name === device)
        return row ? row.label : device
    }
    function setVolume(level: var, v: real): void {
        if (!level)
            return
        Core.send("audio.set", level.muted && v > 0 ? { node: level.node, volume: v, mute: false } : { node: level.node, volume: v })
    }
    function soundLevel(group: string): real {
        return systemSounds.volumes?.[group] ?? 0
    }
    function setSoundLevel(group: string, level: real): void {
        Core.send("sounds.volume", { group: group, level: level })
    }
    function previewSounds(group: string): void {
        const event = group === "notifications" ? "message" : "audio-volume-change"
        const source = systemSounds.effective?.[event] ?? "none"
        if (source !== "none")
            Core.call("sounds.preview", { event: event, id: source }, Core.logged("sound: system sound preview"))
    }
    function toggleMute(level: var): void {
        if (level)
            Core.call("audio.set", { node: level.node, mute: !level.muted }, Core.logged("sound: mute"))
    }
    function pick(kind: string, name: string): void {
        Core.call("audio.default", { kind: kind, name: name }, Core.logged("sound: default"))
    }
    function openDevice(device: string): void {
        tuned = device
        pages.enter("device")
    }
    function openTuning(device: string): void {
        tuned = device
        pages.enter("tuning")
    }
    function openSeveral(): void {
        severalPicked = together ? together.sinks : []
        pages.enter("several")
    }
    function openStage(index: int): void {
        stageIndex = index
        pages.enter("effect")
    }
    function openApp(node: int, recording: bool): void {
        appNode = node
        appRecording = recording
        pages.enter("app")
    }
    function setEffect(path: string, value: var): void {
        Core.send("audio.effects.set", { device: tuned, path: path, value: value })
    }
    function editEffects(verb: string, args: var, then: var): void {
        Core.call(verb, Object.assign({ device: tuned }, args), (ok, r) => {
            Core.logged(`sound: ${verb}`)(ok, r)
            if (then)
                then(ok, r)
        })
    }

    onOpening: words => {
        side = words[0] === "input" ? "input" : "output"
        pages.startAt("main")
    }
    onKeyPressed: event => {
        if (event.key === Qt.Key_Escape)
            event.accepted = pages.stepBack()
    }

    Topic { id: audio; name: "audio" }
    Topic { id: sinkRows; name: sound.inUse ? "audio.sinks" : "" }
    Topic { id: sourceRows; name: sound.inUse ? "audio.sources" : "" }
    Topic { id: streamRows; name: sound.inUse ? "audio.streams" : "" }
    Topic { id: recordingRows; name: sound.inUse ? "audio.recording" : "" }
    Topic { id: effectsTopic; name: sound.inUse ? "audio.effects" : "" }
    Topic { id: linkSound; name: sound.inUse ? "link.sound" : "" }
    Topic { id: soundsTopic; name: sound.inUse ? "sounds" : "" }

    SoundNames { id: soundNames }
    Menu { id: sharedMenu }

    PanelCard {
        id: card

        Pages {
            id: pages
            width: card.contentWidth
            mainName: "Sound"

            SoundMainPage { id: mainPage; panel: sound; names: soundNames; sinks: sinkRows; sources: sourceRows; streams: streamRows; recordings: recordingRows }
            SoundDevicePage { panel: sound; names: soundNames }
            SoundTuningPage { panel: sound; names: soundNames; menu: sharedMenu }
            SoundEffectPage { panel: sound; names: soundNames; menu: sharedMenu }
            SoundAddPage { panel: sound; names: soundNames }
            SoundSeveralPage { panel: sound; sinks: sinkRows }
            SoundAppPage { panel: sound; sinks: sinkRows; sources: sourceRows; streams: streamRows; recordings: recordingRows }
        }
    }
}
