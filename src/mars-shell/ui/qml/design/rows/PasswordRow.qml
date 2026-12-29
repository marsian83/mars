pragma ComponentBehavior: Bound
import QtQuick

SettingsRow {
    id: row

    property string password
    property bool shown: false
    property bool copyable: false
    property Component editTrail: null
    readonly property string masked: "•".repeat(password !== "" ? Math.min(password.length, Tokens.maskedLength) : Tokens.maskedLength)
    signal eyeClicked()

    title: "Password"
    value: shown ? password : masked
    extra: Component {
        Row {
            leftPadding: Tokens.controlGap
            spacing: Tokens.controlGap
            CopyButton {
                objectName: row.objectName + ".copy"
                visible: row.copyable && row.password !== "" && !row.editing
                text: row.password
                sensitive: true
            }
            Button {
                objectName: row.objectName + ".eye"
                visible: !row.editing
                kind: "icon"
                glyph: row.shown ? Tokens.glyphHidden : Tokens.glyphSeen
                swap: GlyphSwap { among: [Tokens.glyphSeen, Tokens.glyphHidden] }
                tip: row.shown ? "Hide Password" : "Show Password"
                enabled: !row.busy
                onClicked: row.eyeClicked()
            }
            Loader {
                active: row.editing && row.editTrail !== null
                visible: active
                sourceComponent: row.editTrail
            }
        }
    }
}
