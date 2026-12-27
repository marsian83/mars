pragma ComponentBehavior: Bound
import QtQuick

Page {
    id: page
    required property Sound panel
    required property SoundNames names
    required property Topic sinks
    required property Topic sources
    required property Topic streams
    required property Topic recordings
    name: "main"

    readonly property int appsMax: 260
    readonly property int severalMin: 2
    readonly property bool output: panel.side === "output"
    readonly property int nStreams: streams.rows ? streams.rows.count : 0
    readonly property int nRecordings: recordings.rows ? recordings.rows.count : 0
    readonly property var sink: panel.audioState.sink ?? null
    readonly property var sinkTuning: sink ? panel.tuningOf(sink.name) : null

    function tuningLine(device: string, mic: bool): string {
        const tuning = panel.tuningOf(device)
        if (!tuning || (tuning.preset === "flat" && !tuning.edited))
            return mic ? "No voice effects" : "No tuning"
        const preset = tuning.preset === null ? "Custom" : names.presets[tuning.preset] ?? tuning.preset
        return tuning.edited && tuning.preset !== null ? preset + ", Edited" : preset
    }

    component Level: VolumeRow {
        id: lv
        required property var level
        property string objectPrefix
        objectName: objectPrefix
        enabled: level !== null && level !== undefined && level.listed !== false
        opacity: enabled ? 1 : mutedOpacity
        name: level ? level.label : ""
        glyph: level ? level.glyph : ""
        muted: !level || level.muted
        amount: lv.level ? lv.level.volume : 0
        shown: lv.level ? lv.level.percent : ""
        onMuteClicked: page.panel.toggleMute(lv.level)
        onMoved: v => page.panel.setVolume(lv.level, v)
    }

    component SoundsLevel: LevelRow {
        id: soundsLevel
        required property string group
        required property string glyph
        required property string mutedGlyph
        readonly property real level: page.panel.soundLevel(group)
        objectName: "sound.sounds." + group
        lead: level > 0 ? glyph : mutedGlyph
        leadClass: level > 0 ? "badge on" : "badge"
        amount: level
        muted: level <= 0
        value: `${Math.round(level * 100)}%`
        onMoved: v => page.panel.setSoundLevel(soundsLevel.group, v)
        onReleased: page.panel.previewSounds(soundsLevel.group)
    }

    component Devices: Repeater {
        id: devices
        required property string kind
        SettingsRow {
            id: deviceRow
            required property var row
            required property int index
            objectName: "sound." + devices.kind + "." + index
            visible: row.name !== page.panel.togetherNode
            title: row.label
            readonly property var linkNote: page.panel.linkNote(row.name)
            sub: linkNote ? linkNote.note : page.tuningLine(row.name, devices.kind === "source")
            subTone: !!linkNote && linkNote.trouble ? "danger" : ""
            lead: row.glyph
            check: row["default"]
            clickable: true
            indent: index > 0
            onClicked: deviceRow.row["default"] ? page.panel.openDevice(deviceRow.row.name) : page.panel.pick(devices.kind, deviceRow.row.name)
            trail: settingsButton
            Component {
                id: settingsButton
                RowButton {
                    objectName: "sound." + devices.kind + ".open." + deviceRow.index
                    glyph: Tokens.glyphNext
                    tip: "Settings"
                    onClicked: page.panel.openDevice(deviceRow.row.name)
                }
            }
        }
    }

    component Apps: ScrollBox {
        id: apps
        required property Topic topic
        required property bool recording
        width: parent ? parent.width : 0
        maxHeight: page.appsMax
        Group {
            width: parent.width
            Repeater {
                model: apps.topic.rows
                AppLevel {
                    required property var row
                    required property int index
                    objectName: (apps.recording ? "sound.listening." : "sound.app.") + index
                    stream: row
                    playsOn: row.target ? page.panel.deviceLabel(row.target) : ""
                    onMoved: v => page.panel.setVolume(row, v)
                    onOpened: page.panel.openApp(row.node, apps.recording)
                }
            }
        }
    }

    Column {
        width: parent.width

        PillRow {
            objectName: "sound.side"
            choices: [{ key: "output", name: "Output" }, { key: "input", name: page.nRecordings > 0 ? "Input · In Use" : "Input" }]
            chosen: page.panel.side
            onPicked: key => page.panel.side = key
        }
        Gap { wide: false }

        Group {
            width: parent.width
            visible: page.output && page.sinks.rows !== null && page.sinks.rows.count > 0
            Level {
                level: page.sink
                loudest: page.sinkTuning ? page.sinkTuning.loudest : 1
                objectPrefix: "sound.sink"
            }
            Devices { kind: "sink"; model: page.sinks.rows }
            SettingsRow {
                objectName: "sound.several"
                visible: page.sinks.rows !== null && page.sinks.rows.count >= page.severalMin
                title: "Play on Several…"
                sub: page.panel.together ? page.panel.together.description : ""
                lead: Tokens.glyphSound
                check: !!page.panel.togetherRow && page.panel.togetherRow["default"]
                indent: true
                clickable: true
                onClicked: page.panel.clickSeveral()
                trail: Component {
                    RowButton {
                        objectName: "sound.several.open"
                        glyph: Tokens.glyphNext
                        tip: "Choose Outputs"
                        onClicked: page.panel.openSeveral()
                    }
                }
            }
        }
        Header { text: "System sounds"; visible: page.output && page.panel.systemSoundsShown }
        Group {
            width: parent.width
            visible: page.output && page.panel.systemSoundsShown
            SoundsLevel { group: "notifications"; title: "Notifications"; glyph: Tokens.glyphBell; mutedGlyph: Tokens.glyphMuted }
            SoundsLevel { group: "system"; title: "System"; glyph: Tokens.glyphSoundLow; mutedGlyph: Tokens.glyphSoundOff }
        }
        Group {
            width: parent.width
            visible: !page.output && page.sources.rows !== null && page.sources.rows.count > 0
            Level { level: page.panel.audioState.source ?? null; objectPrefix: "sound.source" }
            Devices { kind: "source"; model: page.sources.rows }
        }

        Header { text: "Apps"; visible: page.output && page.nStreams > 0 }
        Apps { topic: page.streams; recording: false; visible: page.output && page.nStreams > 0 }

        Header { text: "Apps Listening"; visible: !page.output }
        Apps { topic: page.recordings; recording: true; visible: !page.output && page.nRecordings > 0 }
        EmptyState {
            visible: !page.output && page.nRecordings === 0
            text: "Nothing is using the microphone"
        }

        EmptyState {
            visible: page.panel.missing
            tone: "danger"
            text: "Sound isn't available: PipeWire or WirePlumber isn't running."
        }
    }
}
