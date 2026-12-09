pragma ComponentBehavior: Bound
import QtQuick

QtObject {
    id: history

    property var told: ({})
    readonly property bool known: told.points !== undefined
    readonly property var undoing: told.undoing ?? null
    readonly property bool armed: undoing !== null
    readonly property string blocked: told.blocked ?? ""
    readonly property bool offersActions: known && !armed && blocked === ""
    readonly property var points: (told.points ?? []).filter(point => !armed || point.n !== undoing.before)
    readonly property list<string> pointKeys: points.map(point => String(point.n))
    readonly property var armedPoint: armed ? (told.points ?? []).find(point => point.n === undoing.n) ?? null : null
    readonly property bool redoing: armedPoint?.kind === "undid"
    readonly property string updatedWords: told.updated ? `Updated ${Format.longDate(at(told.updated))}` : ""
    readonly property string armedWords: armedWordsNow()
    readonly property string blockedWords: blockedWordsNow()
    readonly property string keepAction: redoing ? "Don't Redo" : "Don't Undo"

    function at(seconds: real): date {
        return new Date(seconds * 1000)
    }
    function title(point: var): string {
        switch (point.kind) {
        case "install":
            return `Before installing ${point.changes_summary}`
        case "remove":
            return `Before removing ${point.changes_summary}`
        case "undid":
            return `Before you undid it, ${Format.longDate(at(point.when))}`
        }
        return `Before the update of ${Format.longDateTime(at(point.when))}`
    }
    function sub(point: var): string {
        switch (point.kind) {
        case "install":
        case "remove":
            return Format.longDateTime(at(point.when))
        }
        return point.changes_summary ?? ""
    }
    function pointFor(key: string): var {
        return points.find(point => String(point.n) === key) ?? null
    }
    function offersRedo(point: var): bool {
        return point.kind === "undid"
    }
    function action(point: var): string {
        if (offersRedo(point))
            return point.redoes <= 1 ? "Redo Update…" : `Redo ${point.redoes} Updates…`
        if (point.undoes !== 1)
            return `Undo ${point.undoes} Updates…`
        switch (point.kind) {
        case "install":
            return `Undo Installing ${point.changes_summary}…`
        case "remove":
            return `Undo Removing ${point.changes_summary}…`
        }
        return "Undo This Update…"
    }
    function question(point: var): string {
        if (offersRedo(point))
            return point.redoes <= 1 ? "Redo this update?" : `Redo ${point.redoes} updates?`
        if (point.undoes !== 1)
            return `Undo ${point.undoes} updates?`
        switch (point.kind) {
        case "install":
            return `Undo installing ${point.changes_summary}?`
        case "remove":
            return `Undo removing ${point.changes_summary}?`
        }
        return "Undo this update?"
    }
    function questionWords(point: var): string {
        const count = Math.max(1, offersRedo(point) ? point.redoes : point.undoes)
        const them = count === 1 ? "it" : "them"
        const day = Format.longDate(at(point.when))
        const returning = offersRedo(point)
            ? `${count === 1 ? "The update you undid comes" : `The ${count} updates you undid come`} back: apps and system settings return to how they were before you undid ${them} on ${day}.`
            : `Apps and system settings return to how they were on ${day}.`
        const again = offersRedo(point) ? `You can undo ${them} again afterwards.` : `You can redo ${them} afterwards.`
        return `${returning} Wi-Fi networks, Bluetooth devices, fingerprints, users and passwords added or changed since go back too. Your files and app data in your home folder stay as they are. ${again} ${restartAction(point)} closes every app. Save your work first.`
    }
    function restartAction(point: var): string {
        return offersRedo(point) ? "Redo and Restart" : "Undo and Restart"
    }
    function armedWordsNow(): string {
        if (!armed)
            return ""
        if (armedPoint === null)
            return "Updates will be undone when you restart"
        const day = Format.longDate(at(armedPoint.when))
        return redoing ? `Updates undone on ${day} will be redone when you restart`
                       : `Updates since ${day} will be undone when you restart`
    }
    function blockedWordsNow(): string {
        switch (blocked) {
        case "counted":
            return "Available once this start has been checked"
        case "trouble":
            return "Available once the trouble with this start is dealt with"
        case "undo-pending":
            return "Available once the last undo has finished"
        case "busy":
            return "Available once the install or update under way has finished"
        case "old-system":
            return "Available after the next update"
        }
        return ""
    }
}
