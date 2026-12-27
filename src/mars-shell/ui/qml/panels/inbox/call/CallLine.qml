pragma ComponentBehavior: Bound
import QtQuick

QtObject {
    id: line

    required property var call
    required property var cameraNote
    required property real now
    required property string service
    property string problem: ""
    readonly property bool group: !!call.group
    readonly property bool phone: !!call.phone
    readonly property string number: phone ? (call.line ?? "") : ""
    readonly property bool here: phone && !!call.here
    readonly property string place: here ? "on this laptop" : phone && service !== "" ? `on ${service}` : service
    readonly property string kind: phone ? "Call" : group ? (call.video ? "Group video call" : "Group voice call") : (call.video ? "Video call" : "Voice call")
    readonly property string hint: !phone ? "" : call.taking ? "Answering…" : call.ending ? "Declining…" : call.answer ? "" : "Answer on your phone"
    readonly property string brief: call.state === "active" ? Format.clock(now - (call.since ?? now)) : stateWords()
    readonly property bool ended: call.state === "ended"
    readonly property string text: [stateWords(), call.state === "active" && call.muted ? "muted" : "", cameraNote?.line ?? "", phone && !ended ? (call.note ?? "") : ""].filter(part => part !== "").join(" · ")

    function inCall(): string {
        const others = (call.people ?? []).filter(person => person[2] === "connected").length
        return call.people ? `${1 + others} in the call` : ""
    }
    function stateWords(): string {
        if (call.state === "ringing")
            return [`Incoming ${kind.toLowerCase()}`, number, hint === "" ? place : "", hint].filter(part => part !== "").join(" · ")
        if (call.state === "calling" && phone)
            return (call.alerting ? ["Ringing", number, place] : ["Calling…", number, call.sim ?? ""]).filter(part => part !== "").join(" · ")
        if (call.state === "calling")
            return "Calling…"
        if (ended)
            return [problem || call.note || "Call ended", number].filter(part => part !== "").join(" · ")
        if (call.state === "connecting")
            return "Connecting…"
        const elapsed = Format.clock(now - (call.since ?? now))
        if (phone)
            return [call.ending ? "Hanging up…" : call.taking ? "Bringing the call here…" : (call.status ?? kind), number, place, elapsed].filter(part => part !== "").join(" · ")
        return [kind, group ? inCall() : "", elapsed].filter(part => part !== "").join(" · ")
    }
}
