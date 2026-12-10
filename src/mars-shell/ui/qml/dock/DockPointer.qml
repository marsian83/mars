pragma ComponentBehavior: Bound
import QtQuick

QtObject {
    id: pointer

    required property var apps
    property string overApp: ""
    property bool overPopup: false
    property string shownApp: ""
    property string quietApp: ""
    readonly property bool showing: shownApp !== ""

    function windowsOf(id: string): var {
        return apps.find(app => app.id === id)?.windows ?? []
    }

    function entered(id: string, on: bool): void {
        if (on)
            overApp = id
        else if (overApp === id)
            overApp = ""
    }

    function hush(): void {
        quietApp = overApp
        waiting.stop()
        leaving.stop()
        shownApp = ""
    }

    function follow(): void {
        if (overPopup && showing) {
            leaving.stop()
            return
        }
        const wanted = overApp !== "" && overApp !== quietApp && windowsOf(overApp).length > 0
        if (!wanted) {
            waiting.stop()
            if (showing)
                leaving.restart()
            return
        }
        leaving.stop()
        if (showing)
            shownApp = overApp
        else
            waiting.restart()
    }

    onOverAppChanged: {
        if (overApp !== quietApp)
            quietApp = ""
        follow()
    }
    onOverPopupChanged: follow()
    onAppsChanged: {
        if (showing && windowsOf(shownApp).length === 0)
            shownApp = ""
    }

    property Timer waiting: Timer {
        interval: Tokens.dockPopupWaitMs
        onTriggered: pointer.shownApp = pointer.overApp
    }
    property Timer leaving: Timer {
        interval: Tokens.dockPopupLeaveMs
        onTriggered: pointer.shownApp = ""
    }
}
