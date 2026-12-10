#pragma once

#include <QObject>
#include <QPointer>
#include <QProcess>
#include <QStringList>
#include <QtQml/qqmlregistration.h>

class QJSEngine;
class QQmlEngine;

class RepairTerminal : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    QML_SINGLETON
    Q_PROPERTY(bool running READ running NOTIFY runningChanged)
public:
    static RepairTerminal *create(QQmlEngine *, QJSEngine *);

    bool running() const { return m_terminal != nullptr; }

    Q_INVOKABLE void run(const QStringList &command);

Q_SIGNALS:
    void runningChanged();
    void failedToStart();

private:
    explicit RepairTerminal(QObject *parent = nullptr);
    void ended(QProcess *terminal, bool started);

    QPointer<QProcess> m_terminal;
};
