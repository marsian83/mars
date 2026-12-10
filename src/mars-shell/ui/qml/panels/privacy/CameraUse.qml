pragma ComponentBehavior: Bound
import QtQuick

Column {
    id: use

    required property var apps
    required property bool off
    required property bool panelShown
    readonly property var watched: off ? null : apps.find(app => app.live) ?? null
    readonly property string watchedCamera: watched?.cameras?.[0] ?? ""
    readonly property var choices: cameraTopic.data
    readonly property bool choicesAreItsOwn: watchedCamera !== "" && choices.selected === watchedCamera
    readonly property bool effectsOn: !!choices.flags?.effects
    readonly property bool framingMissing: (choices.cameras ?? []).some(camera => camera.key === watchedCamera && camera.framing === "unavailable")
    property string refusal: ""
    signal settingsAsked()

    function run(verb: string, args: var, done: var): void {
        refusal = ""
        Core.call(verb, args, (ok, reply) => {
            if (!ok)
                use.refusal = Format.failure(reply)
            done(ok, reply)
        })
    }

    spacing: Tokens.groupGap

    Topic { id: cameraTopic; name: use.panelShown ? "camera" : "" }

    CameraPreview {
        visible: use.watchedCamera !== ""
        width: use.width
        source: use.panelShown && use.watchedCamera !== "" ? `camera:${use.watchedCamera}` : ""
    }
    Group {
        visible: use.apps.length > 0
        width: use.width
        Repeater {
            model: use.apps
            InUseRow {
                required property var modelData
                app: modelData
                doing: Format.cameraDoing(modelData)
                glyph: Tokens.glyphCamera
            }
        }
    }
    Group {
        width: use.width
        SettingsRow {
            title: "Camera"
            sub: use.off ? "Off for every app" : ""
            trail: Component {
                Switch {
                    objectName: "privacy.camera"
                    Accessible.name: "Camera"
                    checked: !use.off
                    act: (on, done) => use.run("camera.switch", { on: on }, done)
                }
            }
        }
        SettingsRow {
            visible: use.choicesAreItsOwn
            title: "Effects"
            trail: Component {
                Switch {
                    checked: use.effectsOn
                    act: (on, done) => use.run("camera.set", { effects: on }, done)
                }
            }
        }
        SettingsRow {
            visible: use.choicesAreItsOwn && !use.framingMissing
            enabled: use.effectsOn
            title: "Auto framing"
            trail: Component {
                Switch {
                    checked: !!use.choices.flags?.framing
                    act: (on, done) => use.run("camera.set", { framing: on }, done)
                }
            }
        }
        SettingsRow {
            title: "Camera Settings…"
            clickable: true
            chevron: true
            onClicked: use.settingsAsked()
        }
    }
    Txt {
        visible: use.refusal !== ""
        width: use.width
        role: "danger"
        wrapMode: Text.Wrap
        text: use.refusal
    }
}
