#pragma once

#include <QObject>
#include <QPointer>
#include <QProcess>
#include <QString>
#include <QThreadPool>
#include <QtQml/qqmlregistration.h>

class QJSEngine;
class QQmlEngine;

class LiveKeyboard : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    QML_SINGLETON
    Q_PROPERTY(QString copilotDevice READ copilotDevice NOTIFY copilotDeviceChanged)
public:
    static LiveKeyboard *create(QQmlEngine *, QJSEngine *);

    QString copilotDevice() const { return m_copilotDevice; }

    Q_INVOKABLE void use(const QString &layout, const QString &variant);

Q_SIGNALS:
    void copilotDeviceChanged();

private:
    struct Layout {
        QString layout;
        QString variant;
        bool operator==(const Layout &) const = default;
    };

    explicit LiveKeyboard(QObject *parent = nullptr);
    void switchToWanted();
    void setCopilotDevice(const QString &device);

    Layout m_wanted;
    Layout m_applied;
    QPointer<QProcess> m_switcher;
    QString m_copilotDevice;
    QThreadPool m_reader;
};
