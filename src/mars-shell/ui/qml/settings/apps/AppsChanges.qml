pragma ComponentBehavior: Bound
import QtQuick

QtObject {
    id: changes

    required property SettingsPage host
    required property AppsFacts facts

    function setRole(role: string, app: string, done: var): void {
        host.runFor(`default.${role}`, "handlers.set_role", { role: role, app: app }, done)
    }
    function setEntry(id: string, on: bool, done: var): void {
        host.runFor(`startup.${id}`, "startup.set", { id: id, on: on }, done)
    }
    function removeEntry(id: string): void {
        host.runFor(`startup.${id}`, "startup.remove", { id: id }, null)
    }
    function setAtLogin(app: var, on: bool, done: var): void {
        host.runFor(`startup.${app.id}`, "startup.set_app", { app: app.id, on: on }, done)
    }
    function setInDock(app: var, on: bool, done: var): void {
        host.runFor("dock.pin", on ? "dock.pin" : "dock.unpin", { app: facts.dockName(app) }, done)
    }
    function setSolid(classes: list<string>, done: var): void {
        host.runFor("solid", "windows.set", { solid_apps: classes }, done)
    }
    function setBrowser(change: var, done: var): void {
        host.run("apps.browser", change, done)
    }
    function setScrollToTop(place: string, done: var): void {
        host.run("apps.scroll_to_top", { place: place }, done)
    }
    function removeWebApp(app: var): void {
        host.runFor(`app.${app.id}`, "apps.remove_web_app", { id: app.id }, null)
    }
    function open(app: var): void {
        host.launch("spawn.app", { desktop_id: app.id }, null)
    }
    function openPage(page: string, row: string): void {
        host.run("settings.open", row === "" ? { page: page } : { page: page, row: row }, null)
    }
    function openStore(app: var): void {
        host.run("store.open", { page: `app:pkg:${app.package}` }, null)
    }
}
