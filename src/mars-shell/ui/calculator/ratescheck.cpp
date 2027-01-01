#include <QDateTime>
#include <QFile>
#include <QLocale>
#include <QNetworkProxy>
#include <QSignalSpy>
#include <QSslCertificate>
#include <QSslConfiguration>
#include <QSslKey>
#include <QSslSocket>
#include <QTcpServer>
#include <QTest>

#include "enginecheck.h"

using namespace Qt::StringLiterals;

namespace {

constexpr std::chrono::milliseconds kQuietWait = 300ms;
constexpr QByteArrayView kHeaderEnd = "\r\n\r\n";

constexpr QByteArrayView kTunnelKey = R"(-----BEGIN EC PRIVATE KEY-----
MHcCAQEEIJvgVpXUVirC6k1398rd/EuIW7O96ot0BbqKWRupmKXFoAoGCCqGSM49
AwEHoUQDQgAEN5Z5he5yites7pej6OfEtCnsWk8wWk2+0SSw7e6VCPhjJlcZm7+j
HB2jf0S2OQQHCu4pwcujqY/L3mQoQ5g4OQ==
-----END EC PRIVATE KEY-----
)";

constexpr QByteArrayView kTunnelCertificate = R"(-----BEGIN CERTIFICATE-----
MIIBYDCCAQagAwIBAgIUM75T/5Iw2ZQXX6vmIxoMtskW+H0wCgYIKoZIzj0EAwIw
FTETMBEGA1UEAwwKcmF0ZXMudGVzdDAgFw0yNjEyMDExNzExNDdaGA8yMTI2MTEw
NzE3MTE0N1owFTETMBEGA1UEAwwKcmF0ZXMudGVzdDBZMBMGByqGSM49AgEGCCqG
SM49AwEHA0IABDeWeYXucorXrO6Xo+jnxLQp7FpPMFpNvtEksO3ulQj4YyZXGZu/
oxwdo39EtjkEBwruKcHLo6mPy95kKEOYODmjMjAwMB0GA1UdDgQWBBTI50ni+Usw
wCAxDE0UN5fwj+zmrzAPBgNVHRMBAf8EBTADAQH/MAoGCCqGSM49BAMCA0gAMEUC
IBxwqZmxss51BMxaWGwAtRe0gyydWebKt+EYmrD374rtAiEAl6bu8eMPkxD3hCBd
8FfwGygYoh4mJ5ybaUfGiDXPIGk=
-----END CERTIFICATE-----
)";

const QByteArray kEcb = "www.ecb.europa.eu"_ba;
const QByteArray kCoinbase = "api.coinbase.com"_ba;
const QByteArray kJsdelivr = "cdn.jsdelivr.net"_ba;
const QByteArray kPagesDev = "latest.currency-api.pages.dev"_ba;
const QByteArray kMyCurrency = "www.mycurrency.net"_ba;
const QByteArray kFloatRates = "www.floatrates.com"_ba;

const QByteArray kEuroAtTwoDollars =
    "<Envelope><Cube><Cube><Cube currency='USD' rate='2'/></Cube></Cube></Envelope>"_ba;
const QByteArray kEuroAtFourDollars =
    "<Envelope><Cube><Cube><Cube currency='USD' rate='4'/></Cube></Cube></Envelope>"_ba;
const QByteArray kEuroAtFiveHundredPesos =
    R"({"date":"2026-12-01","eur":{"ars":500,"eur":1,"usd":2}})"_ba;
const QByteArray kMaintenancePage = "<html><body>Back soon</body></html>"_ba;
const QByteArray kRateLimited = R"({"message":"rate limited"})"_ba;

struct SiteReply
{
    QByteArray body;
    QDateTime lastModified;
};

QByteArray httpDate(const QDateTime &time)
{
    return QLocale::c().toString(time.toUTC(), u"ddd, dd MMM yyyy hh:mm:ss 'GMT'"_s).toLatin1();
}

QByteArray hostAsked(const QByteArray &tunnelAsk)
{
    return tunnelAsk.split(' ').value(1).split(':').value(0);
}

QByteArray fileBytes(const QString &path)
{
    QFile file(path);
    return file.open(QIODevice::ReadOnly) ? file.readAll() : QByteArray();
}

QString ecbFilePath()
{
    return qEnvironmentVariable("XDG_DATA_HOME") + u"/qalculate/eurofxref-daily.xml"_s;
}

class RatesProxy : public QTcpServer
{
public:
    void reset()
    {
        m_replies.clear();
        m_held.clear();
        m_asked.clear();
    }

    void hold(const QByteArray &host) { m_held.insert(host, {}); }

    void serve(const QByteArray &host, const SiteReply &reply)
    {
        m_replies.insert(host, reply);
        for (QSslSocket *socket : m_held.take(host))
            openTunnel(socket);
    }

    int asked(const QByteArray &host) const { return m_asked.value(host); }

protected:
    void incomingConnection(qintptr descriptor) override
    {
        auto *socket = new QSslSocket(this);
        socket->setSocketDescriptor(descriptor);
        connect(socket, &QSslSocket::readyRead, this, [this, socket] {
            if (!socket->peek(socket->bytesAvailable()).contains(kHeaderEnd))
                return;
            const QByteArray request = socket->readAll();
            if (socket->isEncrypted())
                answerThroughTunnel(socket);
            else
                takeTunnelAsk(socket, hostAsked(request));
        });
    }

private:
    void takeTunnelAsk(QSslSocket *socket, const QByteArray &host)
    {
        ++m_asked[host];
        m_hostOf.insert(socket, host);
        if (m_held.contains(host))
            m_held[host].append(socket);
        else if (m_replies.contains(host))
            openTunnel(socket);
        else
            refuseTunnel(socket);
    }

    static void openTunnel(QSslSocket *socket)
    {
        socket->write("HTTP/1.1 200 Connection established\r\n\r\n");
        socket->setPrivateKey(QSslKey(kTunnelKey.toByteArray(), QSsl::Ec));
        socket->setLocalCertificate(QSslCertificate(kTunnelCertificate.toByteArray()));
        socket->startServerEncryption();
    }

    static void refuseTunnel(QSslSocket *socket)
    {
        socket->write("HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\n\r\n");
        socket->disconnectFromHost();
    }

    void answerThroughTunnel(QSslSocket *socket)
    {
        const SiteReply reply = m_replies.value(m_hostOf.value(socket));
        QByteArray head = "HTTP/1.1 200 OK\r\nContent-Length: "_ba +
                          QByteArray::number(reply.body.size()) + "\r\n"_ba;
        if (reply.lastModified.isValid())
            head += "Last-Modified: "_ba + httpDate(reply.lastModified) + "\r\n"_ba;
        socket->write(head + "Connection: close\r\n\r\n"_ba + reply.body);
        socket->disconnectFromHost();
    }

    QHash<QByteArray, SiteReply> m_replies;
    QHash<QByteArray, QList<QSslSocket *>> m_held;
    QHash<QByteArray, int> m_asked;
    QHash<QSslSocket *, QByteArray> m_hostOf;
};

}

class RatesCheck : public EngineCheck
{
    Q_OBJECT
public:
    using EngineCheck::EngineCheck;

private Q_SLOTS:
    void initTestCase();
    void init();
    void cleanupTestCase();
    void answersKeepComingAndTheCommitIsRenewed();
    void aFailedSourceIsNotTriedAgain();
    void aJunkBodyKeepsTheFileAndTheNextSiteIsTried();

private:
    RatesProxy m_proxy;
    const QSslConfiguration m_tls = QSslConfiguration::defaultConfiguration();
};

void RatesCheck::initTestCase()
{
    QVERIFY(m_proxy.listen(QHostAddress::LocalHost));
    QNetworkProxy::setApplicationProxy(
        QNetworkProxy(QNetworkProxy::HttpProxy, u"127.0.0.1"_s, m_proxy.serverPort()));
    QSslConfiguration trustingTheTunnel = m_tls;
    trustingTheTunnel.setPeerVerifyMode(QSslSocket::VerifyNone);
    QSslConfiguration::setDefaultConfiguration(trustingTheTunnel);
    m_engine.setFetchesRates(true);
}

void RatesCheck::init()
{
    m_proxy.reset();
}

void RatesCheck::cleanupTestCase()
{
    m_engine.setFetchesRates(false);
    QNetworkProxy::setApplicationProxy(QNetworkProxy::NoProxy);
    QSslConfiguration::setDefaultConfiguration(m_tls);
}

void RatesCheck::answersKeepComingAndTheCommitIsRenewed()
{
    const QDateTime published = QDateTime::currentDateTimeUtc().addDays(-3);
    m_proxy.hold(kEcb);
    QSignalSpy commits(&m_engine, &Engine::committed);
    QSignalSpy renewals(&m_engine, &Engine::commitRenewed);
    QCOMPARE(committed(u"100 EUR to USD"_s).error, QString());
    QVERIFY(QTest::qWaitFor([&] { return m_proxy.asked(kEcb) == 1; }, kAnswerWait));
    QCOMPARE(live(u"2+3"_s).result, u"5"_s);
    QCOMPARE(committed(u"6*7"_s).result, u"42"_s);
    QCOMPARE(committed(u"1 BTC to EUR"_s).error, QString());
    QCOMPARE(committed(u"50"_s).result, u"50"_s);
    const Answer before = committed(u"Ans*2 EUR to USD"_s);
    QCOMPARE(before.error, QString());
    m_proxy.serve(kEcb, {.body = kEuroAtTwoDollars, .lastModified = published});
    QVERIFY(renewals.wait(kAnswerWait));
    const Answer renewed = renewals.takeFirst().at(0).value<Answer>();
    QCOMPARE(renewed.expression, before.expression);
    QCOMPARE(renewed.result, u"$200.00"_s);
    QCOMPARE(renewed.ratesDate, published.toLocalTime().date());
    QCOMPARE(commits.count(), 5);
    QCOMPARE(m_proxy.asked(kEcb), 1);
    QCOMPARE(m_proxy.asked(kCoinbase), 0);
    QCOMPARE(committed(u"Ans to USD"_s).result, u"$200.00"_s);
}

void RatesCheck::aFailedSourceIsNotTriedAgain()
{
    m_proxy.serve(kEcb, {.body = kEuroAtFourDollars,
                         .lastModified = QDateTime::currentDateTimeUtc().addDays(-2)});
    QSignalSpy renewals(&m_engine, &Engine::commitRenewed);
    QCOMPARE(committed(u"1 BTC to EUR"_s).error, QString());
    QVERIFY(renewals.wait(kAnswerWait));
    QCOMPARE(m_proxy.asked(kCoinbase), 1);
    QCOMPARE(committed(u"2 BTC to EUR"_s).error, QString());
    QVERIFY(!renewals.wait(kQuietWait));
    QCOMPARE(m_proxy.asked(kCoinbase), 1);
    QCOMPARE(m_proxy.asked(kEcb), 1);
}

void RatesCheck::aJunkBodyKeepsTheFileAndTheNextSiteIsTried()
{
    const QByteArray ecbBefore = fileBytes(ecbFilePath());
    m_proxy.serve(kEcb, {.body = kMaintenancePage});
    m_proxy.serve(kJsdelivr, {.body = kRateLimited});
    m_proxy.serve(kPagesDev, {.body = kEuroAtFiveHundredPesos});
    QSignalSpy renewals(&m_engine, &Engine::commitRenewed);
    QCOMPARE(committed(u"1000 ARS to EUR"_s).error, QString());
    QVERIFY(renewals.wait(kAnswerWait));
    QCOMPARE(renewals.takeFirst().at(0).value<Answer>().result, u"€2.00"_s);
    QCOMPARE(fileBytes(ecbFilePath()), ecbBefore);
    QCOMPARE(m_proxy.asked(kJsdelivr), 1);
    QCOMPARE(m_proxy.asked(kPagesDev), 1);
    QCOMPARE(m_proxy.asked(kMyCurrency), 0);
    QCOMPARE(m_proxy.asked(kFloatRates), 0);
}

std::unique_ptr<QObject> ratesCheck(Engine &engine)
{
    return std::make_unique<RatesCheck>(engine);
}

#include "ratescheck.moc"
