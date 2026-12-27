import QtQuick

QtObject {
    id: removal

    required property SettingsPage host
    required property ConfirmDialog confirm
    required property bool followed
    required property StorageFacts facts
    required property StorageWords words
    property string trashPath
    property int trashed: 0
    property bool emptying: false
    property string trashTrouble
    readonly property Topic told: Topic { name: removal.followed ? "storage.removing" : "" }
    readonly property DeleteForever forever: DeleteForever { confirm: removal.confirm }
    readonly property JobEnds ends: JobEnds {}
    readonly property Timer settling: Timer { interval: 500 }

    function offers(key: string): bool {
        return key === "trash" ? trashPath !== "" : facts.row(key).removable === true
    }
    function job(key: string): var {
        return told.list.find(job => job.id === key) ?? null
    }
    function busy(key: string): bool {
        return key === "trash" ? emptying : ["waiting", "removing"].includes(job(key)?.state)
    }
    function rowsMoved(): void {
        settling.restart()
    }
    function remove(key: string): void {
        if (settling.running)
            return
        const row = facts.row(key)
        if (key === "trash")
            forever.askToEmptyTrash(trashed, emptyTrash)
        else if (row.asks_first)
            confirm.ask(words.askHeading(row), words.askWhy(row), "Remove", () => start(key, { confirmed: row.asked_about }))
        else
            start(key, {})
    }
    function start(key: string, agreed: var): void {
        host.runFor(`storage.remove/${key}`, "storage.remove", Object.assign({ row: key }, agreed), null)
    }
    function emptyTrash(): void {
        emptying = true
        trashTrouble = ""
        host.run("fileops.purge", { trash: trashPath }, (ok, started) => {
            if (ok)
                ends.follow(started.job, row => {
                    trashTrouble = ends.trouble(row, "")
                    emptying = trashTrouble === "" && trashed > 0
                })
            else
                emptying = false
        })
    }
}
