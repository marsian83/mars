#pragma once

#include <QLatin1StringView>
#include <QObject>
#include <QSize>
#include <QString>

class VideoStream : public QObject
{
    Q_OBJECT
public:
    enum class Direction { Upright, TurnedLeft, UpsideDown, TurnedRight, Mirrored };
    static constexpr QLatin1StringView kCameraSource{"camera"};

    explicit VideoStream(QObject *parent = nullptr) : QObject(parent) {}
    void play(const QString &) {}
    void stop() {}
    void setPaused(bool) {}
    void setDirection(Direction) {}

Q_SIGNALS:
    void frameArrived(QSize size);
};
