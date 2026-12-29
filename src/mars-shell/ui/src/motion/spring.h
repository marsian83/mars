#pragma once

#include "springmath.h"

#include <QObject>
#include <QPointF>
#include <QPointer>
#include <QQmlParserStatus>
#include <QTimer>
#include <QtQml/qqmlregistration.h>
#include <atomic>
#include <vector>

class QQuickWindow;

class Animated
{
public:
    virtual ~Animated() = default;
    virtual bool advance(double dt) = 0;
    virtual bool finish() = 0;
};

class FrameClock : public QObject
{
    Q_OBJECT
public:
    static constexpr const char *kDrawnOffscreen = "drawnOffscreen";
    static FrameClock *of(QQuickWindow *window);
    static void attach(QQuickWindow *window);
    static bool busy(QQuickWindow *window);
    static bool springsMoving(QQuickWindow *window);
    void add(Animated *animated);
    void remove(Animated *animated);

private:
    explicit FrameClock(QQuickWindow *window);
    void tick();
    void visibilityChanged(bool visible);
    void frameSwapped();
    bool idle() const;
    double secondsSinceLastFrame(double now) const;

    QQuickWindow *m_window;
    std::vector<Animated *> m_items;
    double m_lastTick = -1;
    bool m_ticking = false;
    std::atomic<bool> m_awaitingFirstFrame = false;
    std::atomic<double> m_firstFrameAt = 0;
};

QQuickWindow *windowOf(QObject *object);
bool presenting(QQuickWindow *window);
double monotonicNow();

class Spring : public QObject, public QQmlParserStatus, public Animated
{
    Q_OBJECT
    QML_ELEMENT
    Q_INTERFACES(QQmlParserStatus)
    Q_PROPERTY(double value READ value WRITE setValue NOTIFY valueChanged)
    Q_PROPERTY(double target READ target WRITE setTarget NOTIFY targetChanged)
    Q_PROPERTY(double speed READ speed WRITE setSpeed NOTIFY valueChanged)
    Q_PROPERTY(QPointF feel READ feel WRITE setFeel NOTIFY feelChanged)
    Q_PROPERTY(double precision READ precision WRITE setPrecision NOTIFY precisionChanged)
    Q_PROPERTY(bool essential MEMBER m_essential NOTIFY essentialChanged)
    Q_PROPERTY(bool running READ running NOTIFY runningChanged)
public:
    explicit Spring(QObject *parent = nullptr);
    ~Spring() override;

    double value() const { return m_value; }
    double target() const { return m_target; }
    double speed() const { return m_speed; }
    QPointF feel() const { return m_feel; }
    double precision() const { return m_precision; }
    bool running() const { return m_running; }
    void setValue(double value);
    void setTarget(double target);
    void setSpeed(double speed);
    void setFeel(QPointF feel);
    void setPrecision(double precision);
    Q_INVOKABLE void jump(double value);
    Q_INVOKABLE void stop();
    Q_INVOKABLE double speedPeakingAt(double distance) const;

    void classBegin() override {}
    void componentComplete() override;
    bool advance(double dt) override;
    bool finish() override;

Q_SIGNALS:
    void valueChanged();
    void targetChanged();
    void feelChanged();
    void precisionChanged();
    void essentialChanged();
    void runningChanged();
    void settled();

private:
    void start();
    bool arrive();
    bool advanceReduced(double dt);
    void land();
    bool atRest() const { return m_value == m_target && m_speed == 0; }

    double m_value = 0, m_speed = 0, m_target = 0, m_k = 0, m_c = 0;
    double m_precision = motion::kSettledDistance;
    QPointF m_feel;
    bool m_running = false, m_complete = false, m_valueSet = false;
    bool m_essential = false;
    QPointer<FrameClock> m_clock;
};

class Envelope : public QObject, public Animated
{
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(double value READ value NOTIFY valueChanged)
    Q_PROPERTY(double target READ target WRITE setTarget NOTIFY targetChanged)
    Q_PROPERTY(QPointF feel MEMBER m_feel NOTIFY feelChanged)
public:
    explicit Envelope(QObject *parent = nullptr) : QObject(parent) {}
    ~Envelope() override;
    double value() const { return m_value; }
    double target() const { return m_target; }
    void setTarget(double target);
    Q_INVOKABLE void jump(double value);
    bool advance(double dt) override;
    bool finish() override;

Q_SIGNALS:
    void valueChanged();
    void targetChanged();
    void feelChanged();

private:
    double m_value = 0, m_target = 0;
    QPointF m_feel{0.025, 0.22};
    bool m_running = false;
    QPointer<FrameClock> m_clock;
};

class FrameTicker : public QObject, public QQmlParserStatus, public Animated
{
    Q_OBJECT
    QML_ELEMENT
    Q_INTERFACES(QQmlParserStatus)
    Q_PROPERTY(bool running READ running WRITE setRunning NOTIFY runningChanged)
    Q_PROPERTY(int interval READ interval WRITE setInterval NOTIFY intervalChanged)
public:
    explicit FrameTicker(QObject *parent = nullptr);
    ~FrameTicker() override;
    bool running() const { return m_running; }
    void setRunning(bool running);
    int interval() const { return m_interval; }
    void setInterval(int interval);
    void classBegin() override {}
    void componentComplete() override;
    bool advance(double dt) override;
    bool finish() override { return false; }

Q_SIGNALS:
    void runningChanged();
    void intervalChanged();
    void tick(double dt);

private:
    void followWindow();
    bool m_running = false, m_complete = false;
    int m_interval = 0;
    double m_lastTickAt = -1;
    QTimer m_wake;
    QPointer<FrameClock> m_clock;
};

class Feels : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    QML_SINGLETON
#define MARS_FEEL(name, key)                                                                       \
    Q_PROPERTY(QPointF name READ name CONSTANT)                                                    \
public:                                                                                            \
    static QPointF name()                                                                          \
    {                                                                                              \
        return spring(QStringLiteral(key));                                                        \
    }                                                                                              \
                                                                                                   \
private:
    MARS_FEEL(enter, "ENTER")
    MARS_FEEL(leave, "LEAVE")
    MARS_FEEL(fade, "FADE")
    MARS_FEEL(glide, "GLIDE")
    MARS_FEEL(drift, "DRIFT")
    MARS_FEEL(unfold, "UNFOLD")
    MARS_FEEL(arrive, "ARRIVE")
    MARS_FEEL(fit, "FIT")
    MARS_FEEL(snap, "SNAP")
    MARS_FEEL(pop, "POP")
    MARS_FEEL(swap, "SWAP")
    MARS_FEEL(wobble, "WOBBLE")
    MARS_FEEL(press, "PRESS")
    MARS_FEEL(stretch, "STRETCH")
    MARS_FEEL(track, "TRACK")
    MARS_FEEL(page, "PAGE")
    MARS_FEEL(cover, "COVER")
    MARS_FEEL(melt, "MELT")
    MARS_FEEL(sweep, "SWEEP")
    MARS_FEEL(lead, "LEAD")
    MARS_FEEL(trail, "TRAIL")
    MARS_FEEL(leap, "LEAP")
    MARS_FEEL(gather, "GATHER")
    MARS_FEEL(reveal, "REVEAL")
    MARS_FEEL(thrown, "THROW")
    MARS_FEEL(slide, "SLIDE")
    MARS_FEEL(rigid, "RIGID")
    MARS_FEEL(coast, "COAST")
    MARS_FEEL(breath, "BREATH")
#undef MARS_FEEL
#define MARS_ENVELOPE(name, key)                                                                   \
    Q_PROPERTY(QPointF name READ name CONSTANT)                                                    \
public:                                                                                            \
    static QPointF name()                                                                          \
    {                                                                                              \
        return envelope(QStringLiteral(key));                                                      \
    }                                                                                              \
                                                                                                   \
private:
    MARS_ENVELOPE(voice, "VOICE")
    MARS_ENVELOPE(aura, "AURA")
    MARS_ENVELOPE(syllable, "SYLLABLE")
    MARS_ENVELOPE(wash, "WASH")
    MARS_ENVELOPE(shade, "SHADE")
    MARS_ENVELOPE(shift, "SHIFT")
    MARS_ENVELOPE(ink, "INK")
#undef MARS_ENVELOPE
    Q_PROPERTY(int leaveLimitMs READ leaveLimitMs CONSTANT)
    Q_PROPERTY(double pressScale READ pressScale CONSTANT)
    Q_PROPERTY(double tripShrink READ tripShrink CONSTANT)
public:
    explicit Feels(QObject *parent = nullptr) : QObject(parent) {}
    static int leaveLimitMs() { return int(number(QStringLiteral("LEAVE_LIMIT_MS"))); }
    static double pressScale() { return number(QStringLiteral("PRESS_SCALE")); }
    static double tripShrink() { return number(QStringLiteral("TRIP_SHRINK")); }
    static void load();

private:
    static QPointF spring(const QString &name);
    static QPointF envelope(const QString &name);
    static double number(const QString &name);
};
