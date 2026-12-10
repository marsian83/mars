pragma ComponentBehavior: Bound
import QtQuick

QtObject {
    id: repairs

    required property InstallerFlow flow
    readonly property var repair: flow.state.repair ?? null
    readonly property string taskState: repair?.task?.status?.state ?? ""
    readonly property bool terminalOpen: repair?.terminal?.open === true
    readonly property var terminalFailure: repair?.terminal?.failed ?? null
    property string restart: ""
    readonly property bool restarting: (restart !== "" && taskState === "done") || flow.busyWith === "power"
    property string disk: ""
    readonly property var mars: (repair?.found ?? []).find(mars => mars.disk === (repair?.unlocked?.disk ?? disk)) ?? null
    readonly property string backTo: flow.step === "repair" ? (repair?.looking ? "" : "leave")
        : flow.step === "repairUnlock" ? "repair"
        : flow.step === "repairUndo" || flow.step === "repairReinstall" ? "repairActions"
        : flow.step === "repairTask" && taskState !== "running" && !restarting ? "repairActions"
        : ""

    function send(action: var, to: string): void {
        flow.request(flow.step, "repair", { action: action }, to)
    }
    function start(): void {
        restart = ""
        send({ kind: "start" }, "")
    }
    function leave(): void {
        send({ kind: "leave" }, "")
    }
    function order(action: var): void {
        restart = action.when === "now" ? "itself" : ""
        send(action, "repairTask")
    }
    function closeTerminal(): void {
        send({ kind: "close_terminal" }, "")
    }
    function askRestart(): void {
        restart = "asked"
        Engine.send("restart", {}, (ok, reply) => {
            if (ok)
                return
            repairs.restart = ""
            repairs.flow.toast.offer(InstallerCodeWords.replyWords(reply))
        })
    }
    function place(): string {
        return repair?.task ? "repairTask" : repair?.unlocked ? "repairActions" : "repair"
    }
}
