pragma ComponentBehavior: Bound
import QtQuick

Column {
    id: section

    required property var idle
    required property var act
    required property Menu menu
    readonly property var choices: idle.lock_screen ?? ({})
    readonly property int sampleCount: 3
    readonly property list<string> sampleApps: ["com.marslinux.inbox", "com.marslinux.store"]
    readonly property int messageMost: 60

    function set(change: var, then: var): void {
        act({ lock_screen: change }, then)
    }

    width: parent ? parent.width : 0

    Topic { id: wallpaperTopic; name: "wallpaper" }
    LockNotes {
        id: sample
        ownText: messageRow.text.trim()
        notifications: shows.chosen === "none" ? 0 : section.sampleCount
        apps: shows.chosen === "apps" ? section.sampleApps : []
    }

    SettingsGroup {
        IdleChoiceRow {
            idle: section.idle
            act: section.act
            pickMenu: section.menu
            key: "once_locked"
            title: "Turn the screen off once locked"
            pickOptions: [["After 30 seconds", 30], ["After 1 minute", 60], ["After 5 minutes", 300], ["At the usual time", 0]]
        }
        SavedFieldRow {
            id: messageRow
            objectName: "lock.message"
            title: "Message"
            sub: "For whoever finds it, like a phone number"
            placeholder: "Add a message"
            maxLength: section.messageMost
            saved: section.choices.message ?? ""
            onChanged: text => section.set({ message: text }, ok => messageRow.settle(ok))
        }
        SwitchRow {
            key: "music"
            title: "Show what’s playing"
            values: section.choices
            act: section.set
        }
        LockShowsRow {
            id: shows
            title: "Notifications"
            sub: "Since you locked, and never what they say"
            idle: section.idle
            act: (shows, done) => section.set({ notifications: shows }, done)
        }
    }
    Gap {}
    LockPreview {
        width: parent.width
        wallpaper: wallpaperTopic.data
        notes: sample
        music: !!section.choices.music
    }
}
