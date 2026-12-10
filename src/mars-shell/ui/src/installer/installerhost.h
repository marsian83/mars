#pragma once

#include <QObject>
#include <QtQml/qqmlregistration.h>

class QJSEngine;
class QQmlEngine;
class QQuickWindow;

class InstallerHost : public QObject
{
    Q_OBJECT
    QML_NAMED_ELEMENT(Host)
    QML_SINGLETON
    Q_PROPERTY(bool reducedMotion READ reducedMotion CONSTANT)
    Q_PROPERTY(bool softwareRendering READ softwareRendering NOTIFY softwareRenderingChanged)
    Q_PROPERTY(bool dictationFits READ dictationFits CONSTANT)
public:
    static InstallerHost *instance();
    static InstallerHost *create(QQmlEngine *, QJSEngine *);

    void configure(bool reducedMotion);
    bool reducedMotion() const { return m_reducedMotion; }
    bool softwareRendering() const { return m_softwareRendering; }
    bool dictationFits() const { return m_dictationFits; }

    Q_INVOKABLE void watch(QQuickWindow *window);
    Q_INVOKABLE void powerOff();

Q_SIGNALS:
    void softwareRenderingChanged();
    void powerOffRefused();

private:
    explicit InstallerHost(QObject *parent = nullptr);
    void setSoftwareRendering(bool software);

    bool m_reducedMotion = false;
    bool m_softwareRendering = false;
    bool m_dictationFits = false;
};
