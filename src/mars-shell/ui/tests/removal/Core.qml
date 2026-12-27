pragma Singleton
import QtQuick

QtObject {
    property list<string> verbs
    property var waiting: []
    property var job: ({})

    function call(verb: string, args: var, answered: var): void {
        verbs = verbs.concat([verb])
        waiting = waiting.concat([answered])
    }
    function answer(ok: bool, reply: var): void {
        const next = waiting[0]
        waiting = waiting.slice(1)
        next(ok, reply)
    }
    function logged(what: string): var {
        return () => {}
    }
}
