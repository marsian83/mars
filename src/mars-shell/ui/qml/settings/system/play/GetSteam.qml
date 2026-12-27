pragma ComponentBehavior: Bound
import QtQuick

EmptyState {
    id: empty

    required property PlayChanges changes
    readonly property bool gets: changes.installTurns && changes.installsFor(null, "steam")
    readonly property bool couldNot: changes.failedFor(null, "steam")

    glyph: Tokens.glyphGame
    heading: "Steam isn’t installed"
    tone: couldNot ? "danger" : "empty"
    text: gets ? changes.installWords : couldNot ? changes.failed.error.msg ?? "" : "Get Steam to choose settings for your games."
    actions: ProgressButton {
        label: "Get Steam"
        primary: true
        busy: empty.gets
        progress: empty.changes.installShare
        cancellable: empty.changes.installCancels
        onClicked: empty.changes.getSteam()
        onCancelled: empty.changes.cancelInstall()
    }
}
