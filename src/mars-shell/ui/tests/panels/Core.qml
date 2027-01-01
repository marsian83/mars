pragma Singleton
import QtQuick

QtObject {
    property var calls: []

    function call(verb: string, args: var, answered: var): void {
        calls = calls.concat([{ verb: verb, args: args, answered: answered }])
    }
    function logged(what: string): var { return () => {} }
}
