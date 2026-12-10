pragma ComponentBehavior: Bound
import QtQuick

Column {
    id: use

    required property var apps
    required property bool muted
    property string refusal: ""

    function hear(on: bool, done: var): void {
        refusal = ""
        Core.call("audio.microphones", { mute: !on }, (ok, reply) => {
            if (!ok)
                use.refusal = Format.failure(reply)
            done(ok, reply)
        })
    }

    spacing: Tokens.groupGap

    Group {
        visible: use.apps.length > 0
        width: use.width
        Repeater {
            model: use.apps
            InUseRow {
                required property var modelData
                app: modelData
                doing: Format.microphoneDoing(modelData)
                glyph: Tokens.glyphMic
            }
        }
    }
    Group {
        width: use.width
        SettingsRow {
            title: "Microphone"
            sub: use.muted ? "Muted for every app" : ""
            trail: Component {
                Switch {
                    objectName: "privacy.microphone"
                    Accessible.name: "Microphone"
                    checked: !use.muted
                    act: (on, done) => use.hear(on, done)
                }
            }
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
