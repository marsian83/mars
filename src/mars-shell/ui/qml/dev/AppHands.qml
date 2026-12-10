pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: hands

    required property Item surface

    Drive {
        id: drive
        main: ({ panels: { app: { contentItem: hands.surface } } })
    }

    Topic {
        name: "core.front"
        onEvent: (name, data) => {
            const words = data?.words ?? []
            if (words[0] === "open" && words[1] === "apphands")
                drive.open(words.slice(2))
        }
    }
}
