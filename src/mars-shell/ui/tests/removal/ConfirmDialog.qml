import QtQuick

QtObject {
    readonly property string kind: "holds"
    property var whenAnswered: null

    function askWithAnswer(heading: string, words: string, action: string, answered: var): void {
        whenAnswered = answered
    }
    function finish(confirmed: bool): void {
        const answered = whenAnswered
        whenAnswered = null
        answered(confirmed)
    }
}
