#include <QJSValueIterator>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QTest>
#include <memory>

#include "core/rowmodel.h"

using namespace Qt::StringLiterals;

void qml_register_types_Mars();

namespace {

QVariantMap emoji(const QString &base, const QString &glyph, const QString &name,
                  const QStringList &tones)
{
    return {{u"id"_s, base},
            {u"glyph"_s, glyph},
            {u"name"_s, name},
            {u"tones"_s, tones},
            {u"mix"_s, true}};
}

QVariantMap section(const QString &kind, const QVariantList &items)
{
    return {{u"title"_s, kind}, {u"kind"_s, kind}, {u"items"_s, items}};
}

}

class EmojiTableCheck : public QObject
{
    Q_OBJECT

    std::unique_ptr<QQmlEngine> m_engine;
    std::unique_ptr<QObject> m_scene;
    RowModel m_emoji;
    RowModel m_kaomoji;

    QObject *part(const char *name) const { return m_scene->property(name).value<QObject *>(); }

    QVariantList cells(const QVariantList &sections) const
    {
        QVariant built;
        QMetaObject::invokeMethod(m_scene.get(), "build", Q_RETURN_ARG(QVariant, built),
                                  Q_ARG(QVariant, QVariant(sections)));
        return built.toMap().value(u"cells"_s).toList();
    }

private Q_SLOTS:
    void init()
    {
        m_emoji.reset({emoji(u"👋"_s, u"👋🏽"_s, u"waving hand"_s, {u"👋🏻"_s, u"👋🏽"_s}),
                       emoji(u"🧪"_s, u"🧪"_s, u"test tube"_s, {})});
        m_kaomoji.reset({QVariantMap{{u"id"_s, u"(^_^)"_s}, {u"name"_s, u"happy"_s}}});
        m_engine = std::make_unique<QQmlEngine>();
        QQmlComponent component(m_engine.get());
        component.setData(R"(import QtQuick
import Mars
QtObject {
    id: scene
    property RowModel emoji
    property RowModel kaomoji
    property EmojiTable table: EmojiTable {
        table.rows: scene.emoji
        kaomoji.rows: scene.kaomoji
    }
    property EmojiLayout grid: EmojiLayout { panel: Emoji {} }
    function build(sections: var): var {
        return JSON.parse(JSON.stringify(grid.build(sections, table.byBase, table.kaoNames)))
    }
})",
                          {});
        m_scene.reset(component.createWithInitialProperties(
            {{u"emoji"_s, QVariant::fromValue(&m_emoji)},
             {u"kaomoji"_s, QVariant::fromValue(&m_kaomoji)}}));
        QVERIFY2(m_scene, qPrintable(component.errorString()));
        QMetaObject::invokeMethod(part("table"), "index");
        QMetaObject::invokeMethod(part("table"), "indexKao");
    }

    void noEmojiBecomesAPropertyName()
    {
        for (const char *index : {"byBase", "kaoNames"}) {
            const QJSValue known = part("table")->property(index).value<QJSValue>();
            QVERIFY(known.property(u"size"_s).toInt() > 0);
            QVERIFY(!QJSValueIterator(known).hasNext());
        }
    }

    void aCellCarriesWhatTheTableKnows()
    {
        const QVariantList built =
            cells({section(u"emoji"_s, {u"🧪"_s, u"👋"_s}), section(u"kao"_s, {u"(^_^)"_s})});
        QCOMPARE(built.size(), 3);
        const QVariantMap plain = built.at(0).toMap(), toned = built.at(1).toMap(),
                          kao = built.at(2).toMap();
        QCOMPARE(plain.value(u"name"_s), u"test tube"_s);
        QCOMPARE(toned.value(u"key"_s), u"👋"_s);
        QCOMPARE(toned.value(u"text"_s), u"👋🏽"_s);
        QCOMPARE(toned.value(u"tones"_s).toStringList(), QStringList({u"👋🏻"_s, u"👋🏽"_s}));
        QCOMPARE(kao.value(u"name"_s), u"happy"_s);
    }

    void anUnknownEmojiShowsAsItself()
    {
        const QVariantMap unknown = cells({section(u"emoji"_s, {u"🦤"_s})}).at(0).toMap();
        QCOMPARE(unknown.value(u"text"_s), u"🦤"_s);
        QCOMPARE(unknown.value(u"name"_s), QString());
        QVERIFY(unknown.value(u"tones"_s).toList().isEmpty());
    }

    void aChangedTableIsReadAgain()
    {
        m_emoji.reset({emoji(u"👋"_s, u"👋🏻"_s, u"hello"_s, {u"👋🏻"_s})});
        QTRY_COMPARE(cells({section(u"emoji"_s, {u"👋"_s})}).at(0).toMap().value(u"text"_s),
                     u"👋🏻"_s);
    }
};

int main(int argc, char *argv[])
{
    qml_register_types_Mars();
    EmojiTableCheck check;
    QCoreApplication app(argc, argv);
    return QTest::qExec(&check, argc, argv);
}

#include "emojitablecheck.moc"
