#pragma once

#include <QObject>
#include <QPointer>
#include <QtQml/qqmlregistration.h>
#include <vector>

#include "spring.h"

class Coast : public QObject, public Animated
{
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(double value READ value NOTIFY valueChanged)
    Q_PROPERTY(double speed READ speed NOTIFY valueChanged)
    Q_PROPERTY(bool running READ running NOTIFY runningChanged)
public:
    explicit Coast(QObject *parent = nullptr) : QObject(parent) {}
    ~Coast() override;

    double value() const { return m_value; }
    double speed() const { return m_speed; }
    bool running() const { return m_running; }

    Q_INVOKABLE void grab();
    Q_INVOKABLE double follow(double fingerTravel);
    Q_INVOKABLE void release(double from);
    Q_INVOKABLE void shift(double by);
    Q_INVOKABLE double rest() const;
    Q_INVOKABLE void stop();

    bool advance(double dt) override;
    bool finish() override;

Q_SIGNALS:
    void valueChanged();
    void runningChanged();

private:
    struct Stroke
    {
        double travel;
        double at;
    };

    void remember(double travel);
    double strokeSpeed() const;
    double boosted(double speed) const;
    void halt(double keptSpeed);

    std::vector<Stroke> m_strokes;
    double m_from = 0, m_launchSpeed = 0, m_elapsed = 0, m_friction = 0;
    double m_value = 0, m_speed = 0, m_caughtSpeed = 0;
    bool m_running = false;
    QPointer<FrameClock> m_clock;
};
