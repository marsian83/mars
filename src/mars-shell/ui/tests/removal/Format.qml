pragma Singleton
import QtQuick

QtObject {
    function bytes(count: real): string { return `${count} B` }
    function count(count: int, one: string, many: string): string { return `${count} ${count === 1 ? one : many}` }
    function listed(words: list<string>): string { return words.join(" and ") }
    function names(people: list<string>, count: int): string { return people.join(" and ") }
    function failure(reply: var): string { return reply.msg ?? "" }
}
