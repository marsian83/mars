pragma ComponentBehavior: Bound
import QtQuick

QtObject {
    id: recorder

    property bool listening: false
    property var key: null
    property string mode: Host.dictationFits ? "dictation" : "right_ctrl"
    property var recentKeys: []
    property real downAt: 0
    readonly property var answer: key ? Object.assign({}, key, { default: mode }) : null

    function evdevCode(event: var): int {
        return event.nativeScanCode - Tokens.xkbKeycodeOffset
    }
    function largestGap(keys: var): int {
        let gap = 1
        for (let at = 1; at < keys.length; ++at)
            gap = Math.max(gap, keys[at].at - keys[at - 1].at)
        return gap
    }
    function keyDown(event: var): void {
        if (!listening || event.isAutoRepeat)
            return
        const now = Date.now()
        const code = evdevCode(event)
        recentKeys = recentKeys.filter(pressed => now - pressed.at <= Tokens.installerCopilotBurstMs).concat([{ code: code, at: now }])
        if (code !== Tokens.copilotTriggerCode)
            return
        event.accepted = true
        const trigger = recentKeys[recentKeys.length - 1]
        const burst = recentKeys.filter(pressed => Tokens.keyboardModifierCodes.includes(pressed.code) || pressed === trigger)
        downAt = now
        key = {
            version: Tokens.installerCopilotRecord,
            device: LiveKeyboard.copilotDevice,
            press: burst.map(pressed => pressed.code),
            holds: false,
            burst_ms: largestGap(burst)
        }
    }
    function keyUp(event: var): void {
        if (!listening || event.isAutoRepeat || evdevCode(event) !== Tokens.copilotTriggerCode || !key)
            return
        event.accepted = true
        key = Object.assign({}, key, { holds: Date.now() - downAt > Tokens.installerCopilotHoldMs })
    }
}
