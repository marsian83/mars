pragma ComponentBehavior: Bound
import QtQuick

QtObject {
    id: dictation

    property var setup: ({})
    property string trouble: ""
    readonly property string setupState: setup.state ?? ""
    readonly property bool installing: setupState === "installing"
    readonly property bool failed: setupState === "failed"
    readonly property real share: setup.share ?? -1
    readonly property bool troubled: failed || trouble !== ""
    readonly property string words: wordsNow()
    readonly property string action: actionNow()

    onSetupStateChanged: trouble = ""

    function act(): void {
        if (installing)
            turnOff()
        else
            turnOn()
    }
    function turnOn(): void {
        trouble = ""
        Core.call("dictate.turn_on", {}, (ok, reply) => {
            Core.logged("dictation: turn on")(ok, reply)
            if (!ok)
                dictation.trouble = Format.failure(reply)
        })
    }
    function turnOff(): void {
        Core.call("dictate.turn_off", {}, Core.logged("dictation: turn off"))
    }
    function wordsNow(): string {
        if (trouble !== "")
            return trouble
        switch (setupState) {
        case "unsupported":
            return setup.message ?? ""
        case "installing":
            return share >= 0 ? "Downloading…" : "Getting it ready…"
        case "failed":
            return setup.message ?? "It stopped before it finished."
        case "ready":
            return "Ready. Hold the Copilot key and talk."
        }
        return "Hold the Copilot key and talk. Let go and it's typed. About 5 GB to download."
    }
    function actionNow(): string {
        switch (setupState) {
        case "off":
            return "Turn on"
        case "installing":
            return "Stop"
        case "failed":
            return "Try again"
        }
        return ""
    }
}
