pragma ComponentBehavior: Bound
import QtQuick

QtObject {
    id: changes

    required property SettingsPage host

    function setRole(role: string, app: string, done: var): void {
        host.runFor(`default.${role}`, "handlers.set_role", { role: role, app: app }, done)
    }
    function setEntry(id: string, on: bool, done: var): void {
        host.runFor(`startup.${id}`, "startup.set", { id: id, on: on }, done)
    }
    function removeEntry(id: string): void {
        host.runFor(`startup.${id}`, "startup.remove", { id: id }, null)
    }
    function openPage(page: string, row: string): void {
        host.run("settings.open", row === "" ? { page: page } : { page: page, row: row }, null)
    }
}
