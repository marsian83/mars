#pragma once

#include <QHash>
#include <QList>
#include <QObject>
#include <QPointer>
#include <QStringList>
#include <QtQml/qqmlregistration.h>
#include <optional>

class QQuickItem;
class QQuickShaderEffectSource;
class QQuickWindow;
class QSGTexture;

class LiveCapture : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(int tickRate READ tickRate WRITE setTickRate NOTIFY tickRateChanged)
    Q_PROPERTY(int beat READ beat NOTIFY beaten)
    Q_PROPERTY(QStringList framed READ framed NOTIFY framedChanged)
    Q_PROPERTY(QStringList gone READ gone NOTIFY goneChanged)
    Q_PROPERTY(bool running READ running NOTIFY runningChanged)
public:
    explicit LiveCapture(QObject *parent = nullptr);
    ~LiveCapture() override;

    int tickRate() const { return m_tickRate; }
    void setTickRate(int fps);
    int beat() const { return m_beat; }
    QStringList framed() const { return m_framed; }
    QStringList gone() const { return m_gone; }
    bool running() const { return m_running; }

    Q_INVOKABLE void start(const QString &screen);
    Q_INVOKABLE void watch(const QStringList &identifiers, int fps);
    Q_INVOKABLE void stop();

    QSGTexture *texture(const QString &key, QQuickWindow *window);
    void use(quint32) {}
    void unuse(const QString &, quint32) {}
    std::optional<quint32> shownBuffer(const QString &) const { return std::nullopt; }

Q_SIGNALS:
    void tickRateChanged();
    void beaten();
    void framedChanged();
    void goneChanged();
    void runningChanged();
    void screenReady();
    void pictureChanged(const QString &key);

private:
    void capture(const QString &key, QQuickItem *item);
    void arrived(const QString &key);
    void showSpace(QQuickItem *space);
    void restoreSpaces();

    QHash<QString, QPointer<QQuickShaderEffectSource>> m_sources;
    QList<QPointer<QQuickItem>> m_shownSpaces;
    QStringList m_framed;
    QStringList m_gone;
    int m_tickRate = 30;
    int m_beat = 0;
    int m_round = 0;
    bool m_running = false;
};
