pragma ComponentBehavior: Bound
import QtQuick
import Mars.Kit

BarCard {
    id: popup

    extension: ext
    up: rows.length > 0

    readonly property var p: pop.data
    readonly property var ids: p.rows ?? []
    readonly property var rows: ids.map(id => sessions.list.find(s => s.id === id)).filter(s => !!s)
    property string missed: ""
    property int seen: Kit.tokens.noSeq

    function go(s: var): void {
        ext.call("jump", { id: s.id }, (ok, r) => {
            if (ok && !r.found) {
                popup.missed = s.id
                missedTimer.restart()
            }
        })
    }
    function later(): void {
        ext.call("later")
    }

    onCameUp: waveTimer.restart()
    onUpChanged: if (!up) waveTimer.stop()
    onIdsChanged: {
        if (up && (p.seq ?? 0) !== seen && seen !== Kit.tokens.noSeq && !waveTimer.running)
            clawd.wave()
        seen = p.seq ?? 0
    }

    Extension { id: ext }
    Look { id: look }
    Timer { id: waveTimer; interval: look.waveAfterMs; onTriggered: clawd.wave() }
    Timer { id: missedTimer; interval: look.windowMissedMs; onTriggered: popup.missed = "" }
    Topic { id: pop; name: ext.topic("popup") }
    Topic { id: sessions; name: popup.ids.length ? ext.topic("sessions") : "" }

    ClawdHero {
        id: clawd
        compact: true
        mode: "needs"
        summary: popup.p.summary ?? ""
    }
    Group {
        width: parent.width
        Repeater {
            model: popup.rows
            SettingsRow {
                required property var modelData
                size: "tall"
                indent: true
                iconNames: modelData.icons ?? null
                title: modelData.title ?? ""
                sub: popup.missed === modelData.id ? (modelData.from_afar ? "Couldn't open it in your browser" : "Its window wasn't found") : (modelData.short ?? "")
                subTone: "attention"
                clickable: true
                onClicked: popup.go(modelData)
            }
        }
    }
    ActionPills {
        width: parent.width
        PillButton { text: "Later"; tip: "Clawd stays orange until it's answered"; onClicked: popup.later() }
        PillButton { text: "Open"; onClicked: if (popup.rows.length) popup.go(popup.rows[0]) }
    }
}
