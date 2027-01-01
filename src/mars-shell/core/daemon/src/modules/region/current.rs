use std::future;

use serde::Deserialize;
use serde_json::Value;
use serde_json::json;
use tokio::task;
use tokio::task::JoinError;
use tokio::task::JoinSet;

use super::change;
use super::change::Change;
use super::change::ClockEntry;
use super::change::Settled;
use super::change::SystemChange;
use super::page;
use super::page::Page;
use super::page::Standing;
use super::shown_locale::ShownLocale;
use super::time_date;
use super::time_date::TimeDate;
use super::weekday_names;
use crate::mailbox::Cmd;
use crate::mailbox::CmdError;
use crate::module::Ctx;
use crate::modules::theme::settings_file::CLOCK;
use crate::modules::theme::settings_file::ClockSetting;
use crate::modules::theme::trial::Mode;
use crate::modules::theme::trial::SettingsFiles;
use crate::util::date_words;

pub(super) const TOPIC: &str = "region";
pub(super) const PAGE: &str = "region.page";
const FAILED: &str = "failed";
const BUSY: &str = "busy";

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Search {
    #[serde(default)]
    query: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Spot {
    latitude: f32,
    longitude: f32,
}

pub(super) enum Heard {
    RegionSet(Result<Box<Settled>, JoinError>),
    TimeChanged,
    TimeNewsEnded,
}

pub(super) struct Current {
    files: SettingsFiles,
    clock: ClockSetting,
    locale: ShownLocale,
    time_zone: String,
    page_followed: bool,
    page: Page,
    time_date: Option<TimeDate>,
    region_setting: JoinSet<Settled>,
}

impl Current {
    pub(super) async fn start(ctx: &Ctx) -> Result<Current, JoinError> {
        let files = SettingsFiles::of(&ctx.opts.dir);
        let read = files.clone();
        let (clock, locale) =
            task::spawn_blocking(move || (read.in_effect_or_default().clock, ShownLocale::read()))
                .await?;
        let current = Current {
            files,
            clock,
            locale,
            time_zone: time_date::local_time_zone().await.unwrap_or_default(),
            page_followed: false,
            page: Page::default(),
            time_date: None,
            region_setting: JoinSet::new(),
        };
        current.publish(ctx);
        Ok(current)
    }

    fn standing(&self) -> Standing<'_> {
        Standing {
            time_zone: &self.time_zone,
            city: self.clock.city.as_deref(),
            locale: &self.locale,
        }
    }

    fn publish(&self, ctx: &Ctx) {
        let chosen = self
            .clock
            .week_start
            .as_deref()
            .and_then(weekday_names::weekday_called);
        let week_start = chosen.unwrap_or_else(|| self.locale.first_weekday());
        date_words::write_month_first(self.locale.month_first());
        date_words::write_hours24(self.clock.hours24);
        ctx.state(
            TOPIC,
            json!({
                "time_zone": self.time_zone,
                "time_zone_city": time_date::city_in(&self.time_zone),
                "hours24": self.clock.hours24,
                "week_start": weekday_names::name_of(week_start),
                "month_first": self.locale.month_first(),
            }),
        );
        if self.page_followed {
            ctx.state(PAGE, self.page.shown(&self.standing()));
        }
    }

    pub(super) async fn page_followed(&mut self, ctx: &Ctx, followed: bool) {
        self.page_followed = followed;
        if !followed {
            self.page.close();
            self.time_date = None;
            return;
        }
        let time_date = match self.time_date().await {
            Ok(time_date) => Some(time_date),
            Err(error) => {
                log::warn!("region: {}", error.msg);
                None
            }
        };
        self.page.open(time_date.as_ref()).await;
        self.take_time_settings();
        self.publish(ctx);
    }

    pub(super) async fn heard(&mut self) -> Heard {
        let time_news = async {
            match &mut self.page.news {
                Some(news) => news.next().await,
                None => future::pending().await,
            }
        };
        tokio::select! {
            Some(done) = self.region_setting.join_next() => Heard::RegionSet(done.map(Box::new)),
            news = time_news => news.map_or(Heard::TimeNewsEnded, |()| Heard::TimeChanged),
        }
    }

    pub(super) async fn take(&mut self, ctx: &Ctx, heard: Heard) {
        match heard {
            Heard::RegionSet(done) => self.region_settled(ctx, done).await,
            Heard::TimeNewsEnded => self.page.news = None,
            Heard::TimeChanged => {
                if let Some(time_date) = &self.time_date {
                    self.page.reread(time_date).await;
                    self.take_time_settings();
                    if self.region_setting.is_empty() {
                        self.publish(ctx);
                    }
                }
            }
        }
    }

    fn take_time_settings(&mut self) {
        if let Some(settings) = &self.page.time_settings {
            self.time_zone.clone_from(&settings.time_zone);
        }
    }

    async fn time_date(&mut self) -> Result<TimeDate, CmdError> {
        let time_date = match self.time_date.take() {
            Some(connected) => connected,
            None => TimeDate::connect()
                .await
                .map_err(|error| CmdError::unavailable(format!("the system bus: {error}")))?,
        };
        Ok(self.time_date.insert(time_date).clone())
    }

    pub(super) async fn answer(&mut self, ctx: &Ctx, cmd: Cmd) {
        if cmd.verb == "region.set" {
            return self.set(ctx, cmd).await;
        }
        let answer = self.looked_up(&cmd).await;
        if !self.page_followed {
            self.page.close();
        }
        cmd.reply.send(answer);
    }

    async fn looked_up(&mut self, cmd: &Cmd) -> Result<Value, CmdError> {
        let standing = Standing {
            time_zone: &self.time_zone,
            city: self.clock.city.as_deref(),
            locale: &self.locale,
        };
        let found = match cmd.verb.as_str() {
            "region.cities" => {
                let search: Search = change::asked(&cmd.args)?;
                self.page.cities(search.query, &standing).await
            }
            "region.city_at" => {
                let spot: Spot = change::asked(&cmd.args)?;
                self.page
                    .city_at(spot.latitude, spot.longitude, &standing)
                    .await
            }
            "region.languages" => {
                let search: Search = change::asked(&cmd.args)?;
                self.page.languages_named(&search.query, &standing).await
            }
            "region.countries" => {
                let search: Search = change::asked(&cmd.args)?;
                self.page.countries_named(&search.query, &standing).await
            }
            verb => return Err(CmdError::unknown(format!("no command {verb}"))),
        };
        found.ok_or_else(page::unreadable)
    }

    async fn set(&mut self, ctx: &Ctx, cmd: Cmd) {
        match self.split(ctx, &cmd.args).await {
            Err(error) => cmd.reply.err(error),
            Ok((system, entries)) if system.is_empty() => {
                let saved = self.saved(entries).await;
                self.publish(ctx);
                cmd.reply.send(saved.map(|()| json!({})));
            }
            Ok((system, entries)) => match self.time_date_to_change().await {
                Ok(time_date) => {
                    self.region_setting
                        .spawn(system.applied(time_date, entries, cmd.reply));
                }
                Err(error) => cmd.reply.err(error),
            },
        }
        if !self.page_followed {
            self.page.close();
        }
    }

    async fn split(
        &mut self,
        ctx: &Ctx,
        args: &Value,
    ) -> Result<(SystemChange, Vec<ClockEntry>), CmdError> {
        ctx.acting()?;
        let change: Change = change::asked(args)?;
        let places = if change.names_a_city() {
            self.page.places().await
        } else {
            None
        };
        change.split(&self.time_zone, &self.locale.chosen, places.as_deref())
    }

    async fn time_date_to_change(&mut self) -> Result<TimeDate, CmdError> {
        if !self.region_setting.is_empty() {
            return Err(CmdError::new(BUSY, "the region is still being set".into()));
        }
        self.time_date().await
    }

    async fn region_settled(&mut self, ctx: &Ctx, done: Result<Box<Settled>, JoinError>) {
        let settled = match done {
            Ok(settled) => settled,
            Err(error) => {
                log::warn!("region: setting the region stopped: {error}");
                return;
            }
        };
        if let Some(settings) = settled.time_settings {
            self.time_zone.clone_from(&settings.time_zone);
            self.page.time_settings = Some(settings);
        }
        if let Some(locale) = settled.locale {
            self.locale = locale;
        }
        let answer = match settled.answer {
            Ok(answer) => self.saved(settled.entries).await.map(|()| answer),
            Err(error) => Err(error),
        };
        self.publish(ctx);
        settled.reply.send(answer);
    }

    async fn saved(&mut self, entries: Vec<ClockEntry>) -> Result<(), CmdError> {
        if entries.is_empty() {
            return Ok(());
        }
        let files = self.files.clone();
        let settings = task::spawn_blocking(move || files.written(Mode::Save, CLOCK, &entries))
            .await
            .map_err(|error| change::internal(&error))?
            .map_err(|error| CmdError::new(FAILED, error.to_string()))?;
        self.clock = settings.clock;
        Ok(())
    }
}
