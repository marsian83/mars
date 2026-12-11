pragma ComponentBehavior: Bound
import QtQuick

Txt {
    id: line

    required property var request
    required property bool touching
    required property bool mismatched
    required property string mismatch
    required property string refusal
    readonly property bool warns: touching ? refusal !== "" || !!request?.error
                                           : mismatched || (!!request && request.phase !== "checking" && !!request.error)

    function said(): string {
        if (!request)
            return ""
        if (touching)
            return refusal || request.error || "Touch the fingerprint reader"
        if (request.phase === "checking")
            return "Checking…"
        if (mismatched)
            return mismatch
        return request.error ?? request.info ?? ""
    }

    height: Math.max(Tokens.authStatusHeight, implicitHeight)
    role: warns ? "danger" : touching ? "meta" : "caption"
    wrapMode: Text.Wrap
    horizontalAlignment: Text.AlignHCenter
    text: said()
}
