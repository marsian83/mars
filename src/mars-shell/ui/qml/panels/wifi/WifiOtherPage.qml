pragma ComponentBehavior: Bound
import QtQuick

Page {
    id: page
    required property WifiCard panel
    name: "other"
    title: "Other Network"

    readonly property string note: "For a network that doesn't show its name. It's saved as hidden, so it joins again by itself."
    readonly property string wpsNote: "Press the router's WPS button, then this"
    property bool joining: false
    property string message: note
    property bool failed: false
    property bool wpsOn: false
    property string wpsError: ""

    function reset(): void {
        hiddenName.clear()
        hiddenPass.clear()
        message = note
        failed = false
        wpsError = ""
    }
    function focusName(): void { hiddenName.focusField() }
    function join(): void {
        const name = hiddenName.text.trim()
        if (name === "" || joining)
            return
        joining = true
        failed = false
        message = `Looking for “${name}”…`
        Core.call("wifi.join_hidden", { name: name, password: hiddenPass.text }, (ok, r) => {
            page.joining = false
            if (ok) {
                page.reset()
                page.message = ""
                if (page.pages.current === "other")
                    page.pages.home()
                return
            }
            Core.logged("wifi: join_hidden")(ok, r)
            page.failed = true
            page.message = r.msg || "Couldn't join"
        })
    }
    function wps(): void {
        if (wpsOn) {
            Core.call("wifi.wps", { on: false }, page.panel.reply("wps", null))
            return
        }
        wpsOn = true
        wpsError = ""
        Core.call("wifi.wps", { on: true }, (ok, r) => {
            page.wpsOn = false
            if (ok) {
                if (page.pages.current === "other")
                    page.pages.home()
                return
            }
            Core.logged("wifi: wps")(ok, r)
            if (r.code === "failed") {
                page.wpsError = r.msg
                page.panel.fail(r.msg)
            }
        })
    }

    Column {
        width: parent.width
        spacing: Tokens.fieldGap
        Field {
            id: hiddenName
            objectName: "wifi.hidden.name"
            width: parent.width
            placeholder: "Network name"
            onAccepted: hiddenPass.focusField()
        }
        Field {
            id: hiddenPass
            objectName: "wifi.hidden.password"
            width: parent.width
            password: true
            placeholder: "Password (none if open)"
            onAccepted: page.join()
        }
        Column {
            width: parent.width
            Button {
                objectName: "wifi.hidden.join"
                width: parent.width
                kind: "primary"
                text: page.joining ? "Joining…" : "Join"
                enabled: !page.joining && hiddenName.text.trim() !== ""
                onClicked: page.join()
            }
            Footer {
                visible: page.message !== ""
                tone: page.failed ? "danger" : "note"
                text: page.message
            }
            Header { text: "WPS" }
            Group {
                width: parent.width
                SettingsRow {
                    objectName: "wifi.wps"
                    title: "Push Button"
                    sub: page.wpsOn ? "Waiting for the router… click to stop" : page.wpsError !== "" ? page.wpsError : page.wpsNote
                    subTone: !page.wpsOn && page.wpsError !== "" ? "danger" : ""
                    clickable: true
                    onClicked: page.wps()
                }
            }
        }
    }
}
