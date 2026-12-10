#pragma once

#include <QObject>
#include <QPointer>
#include <QVariantMap>
#include <QtQml/qqmlregistration.h>

class QJSEngine;
class QQmlEngine;
class TopicData;

class InstallerLook : public QObject
{
    Q_OBJECT
    QML_NAMED_ELEMENT(Look)
    QML_SINGLETON
public:
    static InstallerLook *instance();
    static InstallerLook *create(QQmlEngine *, QJSEngine *);

    void seed();
    Q_INVOKABLE void show(const QVariantMap &colors, bool dark);

private:
    explicit InstallerLook(QObject *parent = nullptr);
    static void fill(TopicData *topic, const QVariantMap &state);

    QPointer<TopicData> m_theme;
    QPointer<TopicData> m_corners;
};
