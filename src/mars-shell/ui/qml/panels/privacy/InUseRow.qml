pragma ComponentBehavior: Bound
import QtQuick

SettingsRow {
    id: row

    required property var app
    required property string doing
    required property string glyph
    property string refusal: ""
    property bool stopping: false

    function stop(): void {
        refusal = ""
        stopping = true
        Core.call("capture.stop", { key: app.key }, (ok, reply) => {
            row.stopping = false
            if (!ok)
                row.refusal = Format.failure(reply)
        })
    }

    title: Format.inUseName(app)
    iconNames: app.icon ? [app.icon] : null
    lead: app.icon ? "" : glyph
    sub: refusal !== "" ? refusal : doing
    subTone: refusal !== "" ? "danger" : ""
    trail: app.stoppable ? stopButton : null

    Component {
        id: stopButton
        Button {
            objectName: "privacy.stop." + row.app.key
            text: "Stop"
            enabled: !row.stopping
            Accessible.name: `Stop ${Format.inUseName(row.app)}`
            onClicked: row.stop()
        }
    }
}
