pragma ComponentBehavior: Bound
import QtQuick

QtObject {
    id: enrolment

    property var enrol: null
    property bool swipes: false
    property real share: 0
    readonly property string phase: enrol?.phase ?? ""
    readonly property bool failed: phase === "failed"
    readonly property bool naming: phase === "naming"
    readonly property string defaultName: enrol?.default_name ?? ""
    readonly property bool atEdges: phase === "scanning" && share >= Tokens.ringEdgeShare
    readonly property string heading: headingNow()
    readonly property string message: messageNow()
    readonly property Pending gettingReady: Pending { active: enrolment.phase === "starting" }

    function save(typed: string, answered: var): void {
        Core.call("fingerprint.name", { slot: enrol?.slot ?? "", name: typed.trim() }, answered)
    }
    function finishByDefault(answered: var): void {
        save("", answered)
    }
    function headingNow(): string {
        if (phase === "starting")
            return gettingReady.shown ? "Getting the reader ready" : ""
        if (phase === "authorizing")
            return "Enter your password"
        if (failed)
            return enrol?.failure?.title ?? ""
        if (naming)
            return "Fingerprint ready"
        if (atEdges)
            return "Adjust your grip"
        return swipes ? "Swipe your finger" : "Place your finger"
    }
    function messageNow(): string {
        if (phase === "starting" || naming)
            return ""
        if (phase === "authorizing")
            return "Adding a fingerprint needs your password."
        if (failed)
            return enrol?.failure?.detail ?? ""
        if (enrol?.hint)
            return enrol.hint
        if (atEdges)
            return swipes ? "Swipe a little to the left or right of centre" : "Now rest the edges of your fingertip"
        if ((enrol?.done ?? 0) === 0)
            return swipes ? "Swipe down the reader, from the crease to the tip" : "Rest your finger on the reader, then lift it"
        return swipes ? "Lift and swipe again, the same way" : "Lift your finger, then rest it on the reader again"
    }
}
