pragma Singleton
import QtQuick

QtObject {
    property bool failing: false
    property bool holding: false
    property var held: null
    function answerHeld(): void {
        held(false, {})
        held = null
    }
    function call(command: string, args: var, answered: var): void {
        if (holding)
            held = answered
        else if (failing && answered)
            answered(false, {})
    }
    function logged(what: string): var { return () => {} }
}
