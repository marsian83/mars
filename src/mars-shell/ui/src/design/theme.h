#pragma once

#include <QColor>
#include <QElapsedTimer>
#include <QHash>
#include <QObject>
#include <QPointer>
#include <QTimer>
#include <QtQml/qqmlregistration.h>

class QJSEngine;
class QQmlEngine;
class TopicData;

class Theme : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    QML_SINGLETON
    Q_PROPERTY(QColor bg READ bg NOTIFY changed)
    Q_PROPERTY(QColor bgAlt READ bgAlt NOTIFY changed)
    Q_PROPERTY(QColor surface READ surface NOTIFY changed)
    Q_PROPERTY(QColor overlay READ overlay NOTIFY changed)
    Q_PROPERTY(QColor fg READ fg NOTIFY changed)
    Q_PROPERTY(QColor fgAlt READ fgAlt NOTIFY changed)
    Q_PROPERTY(QColor fgBright READ fgBright NOTIFY changed)
    Q_PROPERTY(QColor teal READ teal NOTIFY changed)
    Q_PROPERTY(QColor accent READ accent NOTIFY changed)
    Q_PROPERTY(QColor accentAlt READ accentAlt NOTIFY changed)
    Q_PROPERTY(QColor accentDim READ accentDim NOTIFY changed)
    Q_PROPERTY(QColor red READ red NOTIFY changed)
    Q_PROPERTY(QColor orange READ orange NOTIFY changed)
    Q_PROPERTY(QColor yellow READ yellow NOTIFY changed)
    Q_PROPERTY(QColor green READ green NOTIFY changed)
    Q_PROPERTY(QColor purple READ purple NOTIFY changed)
    Q_PROPERTY(QColor borderGlow READ borderGlow NOTIFY changed)
    Q_PROPERTY(bool dark READ dark NOTIFY changed)
    Q_PROPERTY(bool ready READ ready NOTIFY changed)
public:
    static Theme *instance();
    static Theme *create(QQmlEngine *, QJSEngine *);

    QColor bg() const { return color(u"bg"); }
    QColor bgAlt() const { return color(u"bg_alt"); }
    QColor surface() const { return color(u"surface"); }
    QColor overlay() const { return color(u"overlay"); }
    QColor fg() const { return color(u"fg"); }
    QColor fgAlt() const { return color(u"fg_alt"); }
    QColor fgBright() const { return color(u"fg_bright"); }
    QColor teal() const { return color(u"teal"); }
    QColor accent() const { return color(u"accent"); }
    QColor accentAlt() const { return color(u"accent_alt"); }
    QColor accentDim() const { return color(u"accent_dim"); }
    QColor red() const { return color(u"red"); }
    QColor orange() const { return color(u"orange"); }
    QColor yellow() const { return color(u"yellow"); }
    QColor green() const { return color(u"green"); }
    QColor purple() const { return color(u"purple"); }
    QColor borderGlow() const { return color(u"border_glow"); }
    bool dark() const;
    bool ready() const;

    QColor color(QStringView name) const;
    Q_INVOKABLE QColor role(const QString &name) const { return color(name); }
    Q_INVOKABLE static QColor alpha(const QColor &c, double a);
    Q_INVOKABLE static QColor shade(const QColor &c, double f);
    Q_INVOKABLE static QColor mix(const QColor &a, const QColor &b, double t);
    Q_INVOKABLE static QColor mixEvenly(const QColor &a, const QColor &b, double t);
    static QColor parse(const QString &css);

Q_SIGNALS:
    void changed();

private:
    Theme(const QString &part, QObject *parent);
    void reload();
    void show(const QHash<QString, QColor> &colors, bool dark);
    static QHash<QString, QColor> paletteFrom(const QVariantMap &given);
    void blendTo(const QHash<QString, QColor> &target);
    void blendStep();

    QString m_part;
    QPointer<TopicData> m_topic;
    QHash<QString, QColor> m_colors;
    bool m_dark;
    QHash<QString, QColor> m_blendFrom, m_blendTo;
    QTimer m_blendTimer;
    QElapsedTimer m_blendClock;
    double m_blendDone = 1, m_blendSpeed = 0;
    bool m_loaded = false;
};
