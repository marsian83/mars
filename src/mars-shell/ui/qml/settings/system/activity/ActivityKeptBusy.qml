pragma ComponentBehavior: Bound
import QtQuick

Grow {
    id: line

    required property ActivityView page
    readonly property var kept: page.fresh ? page.activity.kept_busy ?? null : null
    readonly property var keptRow: kept ? page.rowWithId(kept.id) : null
    readonly property bool atTop: page.scroller.viewTop <= 0
    readonly property bool mayMove: atTop && !pointerMoved.running
    readonly property int stillAfterMs: 1000
    readonly property int aMinute: 60
    property var named: null
    property int seconds: 0

    open: false
    feel: Feels.fit
    onKeptRowChanged: follow()
    onMayMoveChanged: follow()
    onFoldedChanged: follow()

    function follow(): void {
        if (keptRow !== null && (folded || keptRow.id === named?.id)) {
            named = keptRow
            seconds = kept.seconds
        }
        if (mayMove)
            open = keptRow !== null && keptRow.id === named?.id
    }
    function timeWords(seconds: int): string {
        const minutes = Math.floor(seconds / aMinute)
        return minutes < 1 ? "For less than a minute" : `For ${Format.duration(minutes * aMinute)}`
    }

    HoverHandler {
        parent: line.page
        onPointChanged: pointerMoved.restart()
    }
    Timer {
        id: pointerMoved
        interval: line.stillAfterMs
    }
    Column {
        width: line.width
        visible: !line.folded
        bottomPadding: Tokens.groupGap
        SettingsGroup {
            SettingsRow {
                readonly property bool quitting: line.named?.pending === "quitting"
                title: `${line.named?.name ?? ""} is keeping the processor busy`
                titleLines: 2
                sub: line.timeWords(line.seconds)
                lead: line.named ? line.page.format.glyphOf(line.named) : ""
                iconNames: (line.named?.icon ?? "") !== "" ? [line.named.icon] : null
                busy: quitting
                trail: quitting ? null : quitButton
            }
        }
    }
    Component {
        id: quitButton
        Button {
            filled: true
            text: "Quit"
            Accessible.name: `Quit ${line.named?.name ?? ""}`
            onClicked: line.page.run("activity.quit", { id: line.named.id }, null)
        }
    }
}
