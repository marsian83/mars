pragma Singleton
import QtQuick

QtObject {
    function fileUrl(path: string): url {
        return path === "" ? "" : "file://" + path.split("/").map(encodeURIComponent).join("/")
    }
    function localPath(url: url): string {
        const path = url.toString().match(/^file:\/\/(?:localhost)?(\/.*)$/)
        return path ? decodeURIComponent(path[1]) : ""
    }
}
