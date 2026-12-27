pragma ComponentBehavior: Bound
import QtQuick

QtObject {
    id: told

    required property var notify
    readonly property string manual: "dnd"
    readonly property string hold: (notify.quiet?.holds ?? []).find(hold => hold !== manual) ?? ""
    readonly property bool othersSee: (notify.quiet?.holds ?? []).some(hold => ["sharing", "recording", "mirroring"].includes(hold))
    readonly property real nightEnds: notify.quiet?.night_ends ?? 0
    readonly property int waiting: notify.quiet?.waiting ?? 0
    readonly property string missedWords: notify.missed?.text ?? ""
    readonly property string waitingWords: waiting === 0 ? "" : `${Format.count(waiting, "notification is", "notifications are")} waiting`
    readonly property string why: {
        switch (hold) {
        case "sharing":
            return "Quiet while you share your screen"
        case "recording":
            return "Quiet while you record your screen"
        case "mirroring":
            return "Quiet while you mirror your screen"
        case "game":
            return "Quiet while you play"
        case "night":
            return nightEnds > 0 ? `Quiet at night, until ${Format.until(nightEnds)}` : "Quiet at night"
        default:
            return ""
        }
    }
}
