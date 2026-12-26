use std::collections::BTreeMap;
use std::io;
use std::io::BufReader;
use std::io::Stdout;
use std::io::Write;
use std::mem;
use std::sync::Arc;
use std::sync::mpsc;
use std::sync::mpsc::Receiver;
use std::sync::mpsc::RecvTimeoutError;
use std::sync::mpsc::Sender;
use std::thread;
use std::time::Duration;
use std::time::Instant;

use mars_core_proto::child::Down;
use mars_core_proto::child::Up;
use mars_core_proto::line;
use mars_core_proto::topic;
use mars_store_catalog::Catalog;
use mars_store_catalog::CatalogError;
use serde_json::Value;
use serde_json::json;

use crate::aur::AurLookups;
use crate::aur::Landed;
use crate::aur::vaur::Filter;
use crate::cached_icons::CachedIcons;
use crate::catalog_file::CatalogFile;
use crate::catalog_file::RefreshError;
use crate::firmware::Firmware;
use crate::firmware::FirmwareNews;
use crate::firmware::FirmwareWaiting;
use crate::firmware::FirmwareWatch;
use crate::firmware::install;
use crate::firmware::install::InstallTarget;
use crate::image_queue::Failure;
use crate::image_queue::Image;
use crate::image_queue::Waiter;
use crate::images::Fetched;
use crate::images::Images;
use crate::images::ShotAnswer;
use crate::installed::AurNews;
use crate::installed::AurWatch;
use crate::installed::WaitingAurApp;
use crate::job;
use crate::job::After;
use crate::job::CancelSwitch;
use crate::job::FIRMWARE_KIND;
use crate::job::HelperCall;
use crate::job::Progress;
use crate::job::Report;
use crate::live;
use crate::live::Live;
use crate::pacman::PackageDbsError;
use crate::pages;
use crate::pages::InstallPick;
use crate::pages::PACKAGE_ID_PREFIX;
use crate::pages::Pages;
use crate::plan;
use crate::plan::AurChoice;
use crate::plan::AurOffer;
use crate::plan::Change;
use crate::plan::ChoiceError;
use crate::plan::KeptPlan;
use crate::plan::KeptPlans;
use crate::plan::Planned;
use crate::plan::Planner;
use crate::search::Found;
use crate::search::Query;
use crate::search::Searcher;
use crate::web_retry::WebRetry;

const STATE: &str = "store";
const CATEGORIES: &str = "store.categories";
const TODAY: &str = "store.today";
const RECENT: &str = "store.recent";
const EXTENSIONS: &str = "store.extensions";
const RESULTS: &str = "store.results";
const INSTALLED: &str = "store.installed";
const INSTALLED_ROWS: &str = "store.installed.rows";
const INSTALLED_SYSTEM: &str = "store.installed.system";
const INSTALLED_FIRMWARE: &str = "store.installed.firmware";
const CATEGORY_FAMILY: &str = "store.category";
const APP_FAMILY: &str = "store.app";
const JOB: &str = "store.job";

enum Event {
    Line(Vec<u8>),
    InputEnded,
    Refreshed(Result<Arc<Catalog>, RefreshError>),
    Found(Found),
    Fetched(Fetched),
    LiveRead(Result<Live, PackageDbsError>),
    Planned(Planned),
    Aur(Landed),
    AurUpdates(AurNews),
    Job(Report),
    Firmware { watch: u64, news: FirmwareNews },
}

enum Push {
    Snap(Value),
    Merge(Value),
    List(Vec<Value>),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Refresh {
    Idle,
    Downloading,
    Failed,
}

struct Server {
    out: Stdout,
    events: Sender<Event>,
    file: Arc<CatalogFile>,
    catalog: Option<Arc<Catalog>>,
    refresh: Refresh,
    icons: CachedIcons,
    images: Images,
    live: Option<Arc<Live>>,
    network: Network,
    catalog_wanted: bool,
    follow: Option<u64>,
    families: BTreeMap<String, Vec<String>>,
    searcher: Option<Searcher>,
    latest_query: u64,
    latest_text: Option<String>,
    latest_filter: Filter,
    last_found: Option<Found>,
    planner: Option<Planner>,
    plans: KeptPlans,
    plans_made: u64,
    aur_check: Option<AurCheck>,
    aur: Option<AurLookups>,
    aur_rows: AurRows,
    waiting_plans: Vec<(u64, Value)>,
    job: Option<RunningJob>,
    jobs_made: u64,
    runner_running: bool,
    core_listening: bool,
    firmware_watch: Option<FirmwareWatch>,
    firmware_watches_started: u64,
    firmware: Option<Firmware>,
    firmware_read_by_watch: u64,
}

struct Network {
    online: bool,
    catalog_retry: WebRetry,
    aur_retry: WebRetry,
}

impl Network {
    fn new(online: bool) -> Network {
        Network {
            online,
            catalog_retry: WebRetry::default(),
            aur_retry: WebRetry::default(),
        }
    }
}

#[derive(Default)]
struct AurRows {
    watch: Option<AurWatch>,
    followed: bool,
}

struct AurCheck {
    call: u64,
    plan: String,
}

struct RunningJob {
    id: String,
    cancel: CancelSwitch,
    shown: Value,
}

impl RunningJob {
    fn has_ended(&self) -> bool {
        !self.shown["ended"].is_null()
    }
}

pub(crate) fn run() -> io::Result<()> {
    let (events, inbox) = mpsc::channel();
    read_input(events.clone())?;
    let packages_read = events.clone();
    live::read_now_and_after_each_change(move |read| {
        packages_read.send(Event::LiveRead(read)).is_ok()
    })?;
    let mut server = Server::new(events);
    while let Some(event) = next_event(&inbox, &mut server)? {
        match event {
            Event::Line(bytes) => server.answer(&bytes)?,
            Event::Refreshed(outcome) => server.refreshed(outcome)?,
            Event::Found(found) => server.found(found)?,
            Event::Fetched(fetched) => server.fetched(&fetched)?,
            Event::LiveRead(read) => server.live_read(read)?,
            Event::Planned(planned) => server.planned(planned)?,
            Event::Aur(landed) => server.aur_landed(landed)?,
            Event::AurUpdates(news) => server.aur_updates_heard(news)?,
            Event::Job(report) => server.job_reported(report)?,
            Event::Firmware { watch, news } => server.firmware_news(watch, news)?,
            Event::InputEnded => server.core_gone(),
        }
        if server.may_exit() {
            break;
        }
    }
    Ok(())
}

fn next_event(inbox: &Receiver<Event>, server: &mut Server) -> io::Result<Option<Event>> {
    loop {
        let Some(wait) = server.wakes_in() else {
            return Ok(inbox.recv().ok());
        };
        match inbox.recv_timeout(wait) {
            Ok(event) => return Ok(Some(event)),
            Err(RecvTimeoutError::Timeout) => server.woken()?,
            Err(RecvTimeoutError::Disconnected) => return Ok(None),
        }
    }
}

fn read_input(events: Sender<Event>) -> io::Result<()> {
    thread::Builder::new()
        .name("input".to_string())
        .spawn(move || {
            let mut input = BufReader::new(io::stdin().lock());
            let mut bytes = Vec::new();
            while let Ok(true) = line::read_line(&mut input, &mut bytes) {
                if events.send(Event::Line(mem::take(&mut bytes))).is_err() {
                    return;
                }
            }
            events.send(Event::InputEnded).ok();
        })
        .map(drop)
}

fn is_app_page(name: &str) -> bool {
    topic::split(name).is_some_and(|(family, _)| family == APP_FAMILY)
}

impl Server {
    fn new(events: Sender<Event>) -> Server {
        let file = CatalogFile::in_cache();
        let catalog = file
            .opened()
            .inspect_err(|error| log::info!("no catalog yet: {error}"))
            .ok()
            .map(Arc::new);
        let image_folder = file.image_folder();
        let landed = events.clone();
        Server {
            out: io::stdout(),
            events,
            icons: CachedIcons::scanned(&image_folder),
            images: Images::new(image_folder, move |fetched| {
                landed.send(Event::Fetched(fetched)).ok();
            }),
            file: Arc::new(file),
            catalog,
            refresh: Refresh::Idle,
            live: None,
            network: Network::new(true),
            catalog_wanted: false,
            follow: None,
            families: BTreeMap::new(),
            searcher: None,
            latest_query: 0,
            latest_text: None,
            latest_filter: Filter::All,
            last_found: None,
            planner: None,
            plans: KeptPlans::default(),
            plans_made: 0,
            aur_check: None,
            aur: None,
            aur_rows: AurRows::default(),
            waiting_plans: Vec::new(),
            job: None,
            jobs_made: 0,
            runner_running: false,
            core_listening: true,
            firmware_watch: None,
            firmware_watches_started: 0,
            firmware: None,
            firmware_read_by_watch: 0,
        }
    }

    fn network_now(&mut self, args: &Value) -> io::Result<()> {
        let online = args.get("online").and_then(Value::as_bool).unwrap_or(true);
        if self.network.online == online {
            return Ok(());
        }
        self.network = Network::new(online);
        if online {
            self.look_for_aur_updates();
            self.look_up_failed_again();
            if self.latest_filter == Filter::Vaur {
                self.search_latest()?;
            }
            if self.catalog_wanted {
                self.refresh_if_stale()?;
            }
        }
        self.publish_all()
    }

    fn look_up_failed_again(&mut self) {
        let Some(aur) = &mut self.aur else {
            return;
        };
        aur.forget_failed();
        self.want_open_apps();
    }

    fn want_open_apps(&mut self) {
        let open_apps: Vec<String> = self
            .families
            .iter()
            .filter(|(name, _)| is_app_page(name))
            .filter_map(|(_, args)| args.first().cloned())
            .collect();
        for id in open_apps {
            self.want_aur(&id);
        }
    }

    fn wakes_in(&self) -> Option<Duration> {
        let now = Instant::now();
        [
            self.images.republish_in(),
            self.network.catalog_retry.due_in(now),
            self.network.aur_retry.due_in(now),
            self.aur_updates_due_in(now),
        ]
        .into_iter()
        .flatten()
        .min()
    }

    fn woken(&mut self) -> io::Result<()> {
        if self
            .images
            .republish_in()
            .is_some_and(|wait| wait.is_zero())
        {
            self.republish_stale()?;
        }
        if self.network.catalog_retry.take_due(Instant::now()) {
            self.refresh_if_stale()?;
        }
        if self.network.aur_retry.take_due(Instant::now()) {
            self.look_up_failed_again();
        }
        let aur_updates_due = self.network.online
            && self.aur_rows.followed
            && self
                .aur_rows
                .watch
                .as_mut()
                .is_some_and(|watch| watch.take_due(Instant::now()));
        if aur_updates_due {
            self.look_for_aur_updates();
        }
        Ok(())
    }

    fn aur_updates_due_in(&self, now: Instant) -> Option<Duration> {
        let looks_again = self.network.online && self.aur_rows.followed;
        let watch = self.aur_rows.watch.as_ref().filter(|_| looks_again)?;
        watch.due_in(now)
    }

    fn want_current_aur_updates(&mut self) {
        let events = self.events.clone();
        let watch = self.aur_rows.watch.get_or_insert_with(|| {
            AurWatch::started(move |news| {
                events.send(Event::AurUpdates(news)).ok();
            })
        });
        if let Some(live) = &self.live {
            watch.look_unless_current(live, Instant::now());
        }
    }

    fn look_for_aur_updates(&mut self) {
        if let (Some(watch), Some(live)) = (&mut self.aur_rows.watch, &self.live) {
            watch.look(live);
        }
    }

    fn aur_updates_heard(&mut self, news: AurNews) -> io::Result<()> {
        let (Some(watch), Some(live)) = (&mut self.aur_rows.watch, &self.live) else {
            return Ok(());
        };
        let before = watch.apps().to_vec();
        watch.heard(news, live);
        if watch.apps() != before {
            self.publish_topic(INSTALLED)?;
            self.publish_topic(INSTALLED_ROWS)?;
        }
        self.answer_aur_check()
    }

    fn aur_offer(&self) -> Option<Arc<AurOffer>> {
        let answer = self.aur_rows.watch.as_ref()?.answer()?;
        let live = self.live.as_deref()?;
        let offer = AurOffer::made(&answer, &live.packages, self.pages().as_ref());
        Some(Arc::new(offer))
    }

    fn check_aur(&mut self, id: u64, args: &Value) -> io::Result<()> {
        let kept = match plan::kept_update_all(args, &self.plans) {
            Ok(kept) => kept,
            Err(error) => return self.choice_refused(id, &error),
        };
        if kept.offer.is_some() {
            let body = json!({"plan": &kept.plan});
            return self.send(&Up::Done { id, body });
        }
        let plan = args["plan"].as_str().unwrap_or_default().to_string();
        let newest = AurCheck { call: id, plan };
        if let Some(older) = self.aur_check.replace(newest) {
            self.choice_refused(older.call, &ChoiceError::Superseded)?;
        }
        self.answer_aur_check()
    }

    fn answer_aur_check(&mut self) -> io::Result<()> {
        if self.aur_check.is_none() {
            return Ok(());
        }
        let Some(offer) = self.aur_offer() else {
            return Ok(());
        };
        let Some(AurCheck { call, plan }) = self.aur_check.take() else {
            return Ok(());
        };
        let Some(kept) = self.plans.kept(&plan) else {
            return self.choice_refused(call, &ChoiceError::PlanGone);
        };
        let mut plan = kept.plan.clone();
        offer.put_into(&mut plan);
        self.plan_answered(call, plan, Some(offer))
    }

    fn choice_refused(&mut self, id: u64, error: &ChoiceError) -> io::Result<()> {
        self.send(&Up::Failed {
            id,
            code: error.code().to_string(),
            msg: error.to_string(),
        })
    }

    fn waiting_aur_apps(&self) -> &[WaitingAurApp] {
        self.aur_rows.watch.as_ref().map_or(&[], AurWatch::apps)
    }

    fn refresh_if_stale(&mut self) -> io::Result<()> {
        if self.refresh == Refresh::Downloading || (self.catalog.is_some() && !self.file.is_stale())
        {
            return Ok(());
        }
        let file = Arc::clone(&self.file);
        let events = self.events.clone();
        thread::Builder::new()
            .name("catalog".to_string())
            .spawn(move || {
                events
                    .send(Event::Refreshed(file.refreshed().map(Arc::new)))
                    .ok();
            })?;
        self.refresh = Refresh::Downloading;
        self.publish_state()
    }

    fn refreshed(&mut self, outcome: Result<Arc<Catalog>, RefreshError>) -> io::Result<()> {
        match outcome {
            Ok(catalog) => {
                self.refresh = Refresh::Idle;
                self.network.catalog_retry.forget();
                self.catalog = Some(catalog);
                self.want_open_apps();
                self.last_found = None;
                self.publish_all()?;
                return self.search_latest();
            }
            Err(error) => {
                self.refresh = Refresh::Failed;
                log::info!("keeping the old catalog: {error}");
                if self.network.online && error.is_unanswered() {
                    self.network.catalog_retry.unreached(Instant::now());
                } else {
                    self.network.catalog_retry.forget();
                }
            }
        }
        self.publish_state()
    }

    fn done(&mut self, id: u64) -> io::Result<()> {
        self.send(&Up::Done {
            id,
            body: json!({}),
        })
    }

    fn answer(&mut self, bytes: &[u8]) -> io::Result<()> {
        let Some(Down::Call { id, op, args }) = Down::decode(bytes) else {
            return Ok(());
        };
        match op.as_str() {
            "follow" => {
                self.follow = Some(id);
                self.publish_all()
            }
            "open" => {
                let opened = self.opened_family(&args);
                self.done(id)?;
                opened
            }
            "close" => {
                if let Some(name) = args.get("topic").and_then(Value::as_str) {
                    self.families.remove(name);
                    self.cancel_shots_of(name)?;
                }
                self.done(id)
            }
            "network" => {
                self.network_now(&args)?;
                self.done(id)
            }
            "catalog" => {
                self.catalog_wanted = true;
                self.refresh_if_stale()?;
                self.done(id)
            }
            "watch_firmware" => {
                self.watch_firmware()?;
                self.done(id)
            }
            "watch_aur" => {
                self.aur_rows.followed = true;
                self.want_current_aur_updates();
                self.done(id)
            }
            "query" => {
                self.query(&args)?;
                self.done(id)
            }
            "shot" => self.shot(id, &args),
            "plan" => self.plan(id, &args),
            "check_aur" => self.check_aur(id, &args),
            "choose_aur" => self.choose_aur(id, &args),
            "script" => self.script(id, &args),
            "news_read" => self.news_read(id, &args),
            "run" => self.run_plan(id, &args),
            "cancel" => self.cancel_job(id, &args),
            "dismiss" => self.dismiss_job(id, &args),
            _ => self.send(&Up::Failed {
                id,
                code: "unknown".to_string(),
                msg: format!("the Store has no command {op}"),
            }),
        }
    }

    fn plan(&mut self, id: u64, args: &Value) -> io::Result<()> {
        let change = match Change::asked(args, self.catalog.as_deref()) {
            Ok(change) => change,
            Err(error) => {
                return self.send(&Up::Failed {
                    id,
                    code: error.code().to_string(),
                    msg: error.to_string(),
                });
            }
        };
        let change = match self.install_pick(change) {
            Picked::Ready(change) => change,
            Picked::Waiting => {
                self.waiting_plans.push((id, args.clone()));
                return Ok(());
            }
            Picked::Refused { code, msg } => {
                return self.send(&Up::Failed {
                    id,
                    code: code.to_string(),
                    msg: msg.to_string(),
                });
            }
        };
        if matches!(change, Change::UpdateAll) {
            self.want_current_aur_updates();
        }
        self.planner().plan(id, change, Filter::asked(args));
        Ok(())
    }

    fn choose_aur(&mut self, id: u64, args: &Value) -> io::Result<()> {
        self.plans
            .mark_used(args["plan"].as_str().unwrap_or_default());
        let asked = AurChoice::asked(args, &self.plans);
        match asked {
            Ok(choice) => {
                self.planner().choose_aur(id, choice);
                Ok(())
            }
            Err(error) => self.choice_refused(id, &error),
        }
    }

    fn planner(&mut self) -> &mut Planner {
        let events = self.events.clone();
        self.planner.get_or_insert_with(|| {
            Planner::started(move |planned| {
                events.send(Event::Planned(planned)).ok();
            })
        })
    }

    fn install_pick(&mut self, change: Change) -> Picked {
        let Some(package) = change.aur_install().map(String::from) else {
            return Picked::Ready(change);
        };
        let Some(pages) = self.pages() else {
            return Picked::Ready(change);
        };
        let id = change.app_id().to_string();
        match pages.install_pick(&id) {
            Ok(InstallPick::Picked(pick)) => Picked::Ready(change.installing(pick)),
            Ok(InstallPick::Checking) => {
                self.aur_lookups().want(&package);
                Picked::Waiting
            }
            Ok(InstallPick::Unreachable) => {
                self.aur_lookups().want(&package);
                Picked::Refused {
                    code: "unreachable",
                    msg: "Can't reach the AUR right now.",
                }
            }
            Ok(InstallPick::Refused) => Picked::Refused {
                code: "not_found",
                msg: "This app's AUR package no longer matches it, so the Store won't install it.",
            },
            Err(error) => {
                log::warn!("picking what to install for {id}: {error}");
                Picked::Refused {
                    code: "failed",
                    msg: "Couldn't read the catalog.",
                }
            }
        }
    }

    fn script(&mut self, id: u64, args: &Value) -> io::Result<()> {
        let Some(package) = args.get("package").and_then(Value::as_str) else {
            return self.send(&Up::Failed {
                id,
                code: "bad_request".to_string(),
                msg: "store.script needs a package".to_string(),
            });
        };
        let package = package.to_string();
        self.aur_lookups().want_script(id, &package);
        Ok(())
    }

    fn aur_lookups(&mut self) -> &mut AurLookups {
        let events = self.events.clone();
        self.aur.get_or_insert_with(|| {
            AurLookups::started(move |landed| {
                events.send(Event::Aur(landed)).ok();
            })
        })
    }

    fn want_aur(&mut self, id: &str) {
        let package = match id.strip_prefix(PACKAGE_ID_PREFIX) {
            Some(package) => {
                let in_repo = self
                    .live
                    .as_ref()
                    .is_some_and(|live| live.packages.available(package).is_some());
                (!in_repo).then(|| package.to_string())
            }
            None => self.catalog.as_deref().and_then(|catalog| {
                let index = catalog.find_app(id).ok()??;
                Some(catalog.app(index).ok()?.package.to_string())
            }),
        };
        if let Some(package) = package {
            self.aur_lookups().want(&package);
        }
    }

    fn aur_landed(&mut self, landed: Landed) -> io::Result<()> {
        match landed {
            Landed::Lookup { package, found } => {
                if self.network.online && found.is_none() {
                    self.network.aur_retry.unreached(Instant::now());
                } else {
                    self.network.aur_retry.forget();
                }
                self.aur_lookups().landed(package, found);
                let open_pages: Vec<String> = self
                    .families
                    .keys()
                    .filter(|name| is_app_page(name))
                    .cloned()
                    .collect();
                for name in open_pages {
                    self.publish_topic(&name)?;
                }
                if self.last_found.is_some() {
                    self.publish_topic(RESULTS)?;
                }
                for (id, args) in mem::take(&mut self.waiting_plans) {
                    self.plan(id, &args)?;
                }
                Ok(())
            }
            Landed::Script { call, script } => match script {
                Ok(script) => {
                    let files: Vec<Value> = script
                        .files
                        .iter()
                        .map(|file| json!({"name": file.name, "text": file.text}))
                        .collect();
                    self.send(&Up::Done {
                        id: call,
                        body: json!({"commit": script.commit, "files": files}),
                    })
                }
                Err(error) => self.send(&Up::Failed {
                    id: call,
                    code: error.code().to_string(),
                    msg: error.message(),
                }),
            },
        }
    }

    fn planned(&mut self, planned: Planned) -> io::Result<()> {
        let mut plan = match planned.plan {
            Ok(plan) => plan,
            Err(error) => {
                log::warn!("planning: {error}");
                return self.send(&Up::Failed {
                    id: planned.call,
                    code: error.code().to_string(),
                    msg: error.message(),
                });
            }
        };
        let mut offer = planned.offer;
        if plan::removes_blockers(&plan) {
            let waits = self.aur_offer().is_some_and(|offer| offer.has_updates());
            plan["aur_waits"] = json!(waits);
        } else if offer.is_none() && plan::is_update_all(&plan) {
            offer = self.aur_offer();
            match &offer {
                Some(offer) => offer.put_into(&mut plan),
                None => plan["aur_checking"] = json!(true),
            }
        }
        self.plan_answered(planned.call, plan, offer)
    }

    fn plan_answered(
        &mut self,
        call: u64,
        mut plan: Value,
        offer: Option<Arc<AurOffer>>,
    ) -> io::Result<()> {
        self.plans_made += 1;
        plan["id"] = json!(format!("plan-{}", self.plans_made));
        self.send(&Up::Done {
            id: call,
            body: json!({"plan": &plan}),
        })?;
        self.plans.keep(KeptPlan { plan, offer });
        Ok(())
    }

    fn run_plan(&mut self, id: u64, args: &Value) -> io::Result<()> {
        if self.runner_running {
            return self.send(&Up::Failed {
                id,
                code: "busy".to_string(),
                msg: "The Store is already changing software. Try again when it's done."
                    .to_string(),
            });
        }
        if args.get("kind").and_then(Value::as_str) == Some(FIRMWARE_KIND) {
            return self.run_firmware(id, args);
        }
        let plan_id = args.get("plan").and_then(Value::as_str).unwrap_or_default();
        let Some(KeptPlan { plan, .. }) = self.plans.kept(plan_id) else {
            return self.send(&Up::Failed {
                id,
                code: "not_found".to_string(),
                msg: format!("the Store no longer keeps plan {plan_id:?}"),
            });
        };
        let call = match HelperCall::for_plan(plan) {
            Ok(call) => call,
            Err(error) => {
                return self.send(&Up::Failed {
                    id,
                    code: "bad_request".to_string(),
                    msg: error.to_string(),
                });
            }
        };
        let job_id = next_job_id(&mut self.jobs_made);
        let progress = Progress::for_plan(job_id.clone(), plan);
        let shown = progress.to_json();
        let events = self.events.clone();
        let started = job::started(progress, call, move |report| {
            events.send(Event::Job(report)).ok();
        });
        self.job_started(id, job_id, shown, started)
    }

    fn run_firmware(&mut self, id: u64, args: &Value) -> io::Result<()> {
        let runnable = self
            .firmware
            .as_ref()
            .filter(|_| self.firmware_read_by_watch == self.firmware_watches_started);
        let target = match InstallTarget::asked(args, runnable) {
            Ok(target) => target,
            Err(refused) => {
                return self.send(&Up::Failed {
                    id,
                    code: refused.code.to_string(),
                    msg: refused.msg,
                });
            }
        };
        let job_id = next_job_id(&mut self.jobs_made);
        let progress = target.progress(job_id.clone());
        let shown = progress.to_json();
        let events = self.events.clone();
        let started = install::started(target, progress, move |report| {
            events.send(Event::Job(report)).ok();
        });
        self.job_started(id, job_id, shown, started)
    }

    fn job_started(
        &mut self,
        id: u64,
        job_id: String,
        shown: Value,
        started: io::Result<CancelSwitch>,
    ) -> io::Result<()> {
        let cancel = match started {
            Ok(cancel) => cancel,
            Err(error) => {
                return self.send(&Up::Failed {
                    id,
                    code: "failed".to_string(),
                    msg: format!("starting the job: {error}"),
                });
            }
        };
        let body = json!({"job": &job_id});
        self.job = Some(RunningJob {
            id: job_id,
            cancel,
            shown: shown.clone(),
        });
        self.runner_running = true;
        self.note(JOB, Push::Snap(shown))?;
        self.send(&Up::Done { id, body })
    }

    fn cancel_job(&mut self, id: u64, args: &Value) -> io::Result<()> {
        let asked = args.get("job").and_then(Value::as_str);
        let Some(job) = self
            .job
            .as_ref()
            .filter(|job| Some(job.id.as_str()) == asked)
        else {
            return self.send(&Up::Failed {
                id,
                code: "not_found".to_string(),
                msg: "the Store has no such job".to_string(),
            });
        };
        job.cancel.pull_if_running();
        self.send(&Up::Done {
            id,
            body: json!({}),
        })
    }

    fn dismiss_job(&mut self, id: u64, args: &Value) -> io::Result<()> {
        let asked = args.get("job").and_then(Value::as_str);
        let named = self
            .job
            .as_ref()
            .filter(|job| Some(job.id.as_str()) == asked);
        if named.is_some_and(|job| !job.has_ended()) {
            return self.send(&Up::Failed {
                id,
                code: "busy".to_string(),
                msg: "the job is still running".to_string(),
            });
        }
        if named.is_some() {
            self.job = None;
            self.note(JOB, Push::Snap(json!({})))?;
        }
        self.send(&Up::Done {
            id,
            body: json!({}),
        })
    }

    fn job_reported(&mut self, report: Report) -> io::Result<()> {
        let shown = match report {
            Report::Progress(shown) => shown,
            Report::Ended { job, after } => {
                self.runner_running = false;
                match after {
                    After::RereadPackages(read) => {
                        self.live_read(*read)?;
                        self.look_for_aur_updates();
                    }
                    After::RereadFirmware => self.read_firmware_again()?,
                    After::Nothing => {}
                }
                job
            }
        };
        let Some(job) = self
            .job
            .as_mut()
            .filter(|job| job.shown["id"] == shown["id"] && job.shown != shown)
        else {
            return Ok(());
        };
        job.shown = shown.clone();
        self.note(JOB, Push::Snap(shown))
    }

    fn core_gone(&mut self) {
        self.core_listening = false;
        self.follow = None;
        self.firmware_watch = None;
        self.aur_rows.watch = None;
    }

    fn watch_firmware(&mut self) -> io::Result<()> {
        if self.firmware_watch.is_some() {
            return Ok(());
        }
        self.firmware_watches_started += 1;
        let watch = self.firmware_watches_started;
        let events = self.events.clone();
        let started = FirmwareWatch::started(move |news| {
            events.send(Event::Firmware { watch, news }).is_ok()
        })?;
        self.firmware_watch = Some(started);
        Ok(())
    }

    fn read_firmware_again(&mut self) -> io::Result<()> {
        self.firmware_watch = None;
        self.watch_firmware()
    }

    fn firmware_news(&mut self, watch: u64, news: FirmwareNews) -> io::Result<()> {
        if watch != self.firmware_watches_started {
            return Ok(());
        }
        match news {
            FirmwareNews::Read(firmware) => self.firmware_read(watch, firmware),
            FirmwareNews::WatchEnded => {
                self.firmware_watch = None;
                Ok(())
            }
        }
    }

    fn firmware_read(&mut self, watch: u64, firmware: Firmware) -> io::Result<()> {
        self.firmware_read_by_watch = watch;
        if self.firmware.as_ref() == Some(&firmware) {
            return Ok(());
        }
        let summary = json!({"firmware": firmware.summary});
        self.firmware = Some(firmware);
        self.publish_topic(INSTALLED_FIRMWARE)?;
        if self.pages().is_some() {
            return self.publish_topic(INSTALLED);
        }
        self.note(INSTALLED, Push::Merge(summary))
    }

    fn may_exit(&self) -> bool {
        !self.core_listening && !self.runner_running
    }

    fn news_read(&mut self, id: u64, args: &Value) -> io::Result<()> {
        let news_id = args.get("id").and_then(Value::as_str).unwrap_or_default();
        match plan::mark_read(news_id) {
            Ok(()) => self.send(&Up::Done {
                id,
                body: json!({}),
            }),
            Err(error) => self.send(&Up::Failed {
                id,
                code: if error.kind() == io::ErrorKind::InvalidInput {
                    "bad_request"
                } else {
                    "failed"
                }
                .to_string(),
                msg: format!("recording the opened news: {error}"),
            }),
        }
    }

    fn opened_family(&mut self, args: &Value) -> io::Result<()> {
        let Some(name) = args.get("topic").and_then(Value::as_str) else {
            return Ok(());
        };
        let family_args: Vec<String> = args
            .get("args")
            .and_then(Value::as_array)
            .map(|listed| {
                listed
                    .iter()
                    .filter_map(Value::as_str)
                    .map(String::from)
                    .collect()
            })
            .unwrap_or_default();
        let opened_app = topic::split(name)
            .filter(|(family, _)| *family == APP_FAMILY)
            .and_then(|_| family_args.first().cloned());
        self.families.insert(name.to_string(), family_args);
        if let Some(id) = opened_app {
            self.want_aur(&id);
        }
        self.publish_topic(name)
    }

    fn query(&mut self, args: &Value) -> io::Result<()> {
        let generation = args.get("gen").and_then(Value::as_u64).unwrap_or_default();
        let text = args.get("text").and_then(Value::as_str).unwrap_or_default();
        self.latest_query = generation;
        self.latest_filter = Filter::asked(args);
        self.last_found = None;
        if text.is_empty() {
            self.latest_text = None;
            self.searcher = None;
            return self.empty_results();
        }
        self.latest_text = Some(text.to_string());
        self.search_latest()
    }

    fn empty_results(&mut self) -> io::Result<()> {
        let mut empty = json!({
            "gen": self.latest_query,
            "text": self.latest_text.as_deref().unwrap_or_default(),
            "apps": [],
            "packages": [],
            "packages_first": false,
            "more": false,
        });
        if self.latest_filter == Filter::Vaur {
            empty["vaur"] = json!(true);
        }
        self.note(RESULTS, Push::Snap(empty))
    }

    fn search_latest(&mut self) -> io::Result<()> {
        let Some(text) = &self.latest_text else {
            return Ok(());
        };
        let generation = self.latest_query;
        let Some(catalog) = &self.catalog else {
            return self.empty_results();
        };
        let Some(live) = &self.live else {
            return Ok(());
        };
        let query = Query {
            generation,
            text: text.clone(),
            filter: self.latest_filter,
            catalog: Arc::clone(catalog),
            live: Arc::clone(live),
        };
        let events = self.events.clone();
        self.searcher
            .get_or_insert_with(|| {
                Searcher::started(move |found| {
                    events.send(Event::Found(found)).ok();
                })
            })
            .ask(query);
        Ok(())
    }

    fn found(&mut self, found: Found) -> io::Result<()> {
        if found.generation != self.latest_query
            || self.latest_text.as_ref() != Some(&found.text)
            || self.latest_filter != found.filter()
            || !self
                .catalog
                .as_ref()
                .is_some_and(|catalog| Arc::ptr_eq(catalog, &found.catalog))
        {
            return Ok(());
        }
        self.last_found = Some(found);
        self.publish_topic(RESULTS)
    }

    fn shot(&mut self, id: u64, args: &Value) -> io::Result<()> {
        let Some(url) = args.get("url").and_then(Value::as_str) else {
            return self.send(&Up::Failed {
                id,
                code: "bad_request".to_string(),
                msg: "store.shot needs a url".to_string(),
            });
        };
        if let Some(path) = self.images.cached_shot(url) {
            return self.answer_shot(ShotAnswer { id, path: Ok(path) });
        }
        let page = self.app_page_showing(url);
        self.images.want_shot(url, Waiter::Call { id, page });
        Ok(())
    }

    fn app_page_showing(&self, url: &str) -> Option<String> {
        let catalog = self.catalog.as_deref()?;
        self.families.iter().find_map(|(name, family_args)| {
            let (family, _) = topic::split(name)?;
            let id = family_args.first().filter(|_| family == APP_FAMILY)?;
            let index = catalog.find_app(id).ok()??;
            let details = catalog.details(index).ok()?;
            let shows = details.screenshots.iter().any(|shot| shot.url == url);
            shows.then(|| name.clone())
        })
    }

    fn fetched(&mut self, fetched: &Fetched) -> io::Result<()> {
        if let (Image::Icon(icon), Ok(())) = (&fetched.image, fetched.saved) {
            self.icons.landed(*icon);
        }
        for answer in self.images.landed(fetched) {
            self.answer_shot(answer)?;
        }
        Ok(())
    }

    fn answer_shot(&mut self, answer: ShotAnswer) -> io::Result<()> {
        let id = answer.id;
        match answer.path {
            Ok(path) => self.send(&Up::Done {
                id,
                body: json!({"path": path.display().to_string()}),
            }),
            Err(failure) => self.send(&Up::Failed {
                id,
                code: shot_failure_code(failure).to_string(),
                msg: "Couldn't load the screenshot".to_string(),
            }),
        }
    }

    fn cancel_shots_of(&mut self, page: &str) -> io::Result<()> {
        for id in self.images.forget(page) {
            self.send(&Up::Failed {
                id,
                code: "canceled".to_string(),
                msg: "the page closed".to_string(),
            })?;
        }
        Ok(())
    }

    fn republish_stale(&mut self) -> io::Result<()> {
        for name in self.images.take_stale_topics() {
            self.publish_topic(&name)?;
        }
        Ok(())
    }

    fn live_read(&mut self, read: Result<Live, PackageDbsError>) -> io::Result<()> {
        let is_first = self.live.is_none();
        match read {
            Ok(live) => self.live = Some(Arc::new(live)),
            Err(error) => {
                log::warn!("reading pacman's databases: {error}");
                if self.live.is_some() {
                    return Ok(());
                }
                self.live = Some(Arc::new(Live::default()));
            }
        }
        if is_first {
            self.look_for_aur_updates();
        }
        self.publish_pages()?;
        self.search_latest()
    }

    fn publish_all(&mut self) -> io::Result<()> {
        self.publish_state()?;
        let job = self
            .job
            .as_ref()
            .map_or_else(|| json!({}), |job| job.shown.clone());
        self.note(JOB, Push::Snap(job))?;
        self.publish_pages()
    }

    fn publish_pages(&mut self) -> io::Result<()> {
        let fixed = [
            CATEGORIES,
            TODAY,
            RECENT,
            EXTENSIONS,
            INSTALLED,
            INSTALLED_ROWS,
            INSTALLED_SYSTEM,
            INSTALLED_FIRMWARE,
        ]
        .map(String::from);
        let open: Vec<String> = self.families.keys().cloned().collect();
        for name in fixed.into_iter().chain(open) {
            self.publish_topic(&name)?;
        }
        Ok(())
    }

    fn publish_topic(&mut self, name: &str) -> io::Result<()> {
        let built = self.built(name);
        let missing = self.icons.take_missing();
        self.images.want_icons(name, &missing);
        self.pushed(name, built)
    }

    fn built(&self, name: &str) -> Option<Result<Push, CatalogError>> {
        if name == INSTALLED_FIRMWARE {
            return self
                .firmware
                .as_ref()
                .map(|firmware| Ok(Push::List(firmware.rows.clone())));
        }
        let pages = self.pages()?;
        match name {
            CATEGORIES => Some(pages.categories().map(Push::Snap)),
            TODAY => Some(pages.today().map(Push::Snap)),
            RECENT => Some(pages.recent().map(Push::List)),
            EXTENSIONS => Some(pages.extensions().map(Push::List)),
            INSTALLED => Some(
                pages
                    .installed(&self.firmware_waiting(), self.waiting_aur_apps())
                    .map(|page| Push::Snap(self.with_firmware_summary(page.state))),
            ),
            INSTALLED_ROWS => Some(
                pages
                    .installed(&self.firmware_waiting(), self.waiting_aur_apps())
                    .map(|page| Push::List(page.rows)),
            ),
            INSTALLED_SYSTEM => Some(
                pages
                    .installed(&self.firmware_waiting(), self.waiting_aur_apps())
                    .map(|page| Push::List(page.system)),
            ),
            RESULTS => self
                .last_found
                .as_ref()
                .map(|found| results(&pages, found).map(Push::Snap)),
            _ => self.family_built(&pages, name),
        }
    }

    fn firmware_waiting(&self) -> FirmwareWaiting {
        self.firmware
            .as_ref()
            .map(Firmware::waiting)
            .unwrap_or_default()
    }

    fn with_firmware_summary(&self, mut state: Value) -> Value {
        let summary = self.firmware.as_ref().map_or_else(
            || Firmware::reading().summary,
            |firmware| firmware.summary.clone(),
        );
        if let Some(fields) = state.as_object_mut() {
            fields.insert("firmware".to_string(), summary);
        }
        state
    }

    fn publish_state(&mut self) -> io::Result<()> {
        let refreshing = self.refresh == Refresh::Downloading;
        let unreached = self.network.catalog_retry.is_unreached();
        let failed = self.refresh == Refresh::Failed;
        let catalog = self.catalog.as_ref().map_or_else(
            || json!({"ready": false, "built": null, "refreshing": refreshing, "unreached": unreached, "failed": failed}),
            |catalog| {
                json!({
                    "ready": true,
                    "built": pages::unix_seconds(catalog.built()),
                    "refreshing": refreshing,
                    "unreached": unreached,
                    "failed": failed,
                })
            },
        );
        let state = json!({
            "backend": "ready",
            "online": self.network.online,
            "catalog": catalog,
            "other_pm": false,
            "half_done": false,
            "news_blocking": false,
        });
        self.note(STATE, Push::Snap(state))
    }

    fn family_built(&self, pages: &Pages<'_>, name: &str) -> Option<Result<Push, CatalogError>> {
        let family_args = self.families.get(name)?;
        let (family, _) = topic::split(name)?;
        match family {
            CATEGORY_FAMILY => Some(pages.category(family_args).map(Push::List)),
            APP_FAMILY => family_args
                .first()
                .map(|id| pages.app_page(id).map(Push::Snap)),
            _ => None,
        }
    }

    fn pages(&self) -> Option<Pages<'_>> {
        Some(Pages {
            catalog: self.catalog.as_deref()?,
            live: self.live.as_deref()?,
            icons: &self.icons,
            online: self.network.online,
            aur: self.aur.as_ref(),
        })
    }

    fn pushed(&mut self, name: &str, built: Option<Result<Push, CatalogError>>) -> io::Result<()> {
        match built {
            Some(Ok(push)) => self.note(name, push),
            Some(Err(error)) => {
                log::warn!("building {name}: {error}");
                Ok(())
            }
            None => Ok(()),
        }
    }

    fn note(&mut self, name: &str, push: Push) -> io::Result<()> {
        let Some(id) = self.follow else {
            return Ok(());
        };
        let body = match push {
            Push::Snap(value) => json!({"topic": name, "snap": value}),
            Push::Merge(change) => json!({"topic": name, "set": change}),
            Push::List(rows) => json!({"topic": name, "list": rows}),
        };
        self.send(&Up::Note { id, body })
    }

    fn send(&mut self, message: &Up) -> io::Result<()> {
        if !self.core_listening {
            return Ok(());
        }
        let mut out = self.out.lock();
        out.write_all(&message.encode())?;
        out.flush()
    }
}

#[expect(
    clippy::large_enum_variant,
    reason = "made once per publish and matched at once; boxing only adds an allocation"
)]
enum Picked {
    Ready(Change),
    Waiting,
    Refused {
        code: &'static str,
        msg: &'static str,
    },
}

fn next_job_id(jobs_made: &mut u64) -> String {
    *jobs_made += 1;
    format!("job-{jobs_made}")
}

fn shot_failure_code(failure: Failure) -> &'static str {
    match failure {
        Failure::Unreachable => "unreachable",
        Failure::Refused => "failed",
    }
}

#[derive(Default)]
struct SearchRows {
    rows: Vec<Value>,
    best: Option<f64>,
}

impl SearchRows {
    fn push(&mut self, found: &Found, mut row: Value, score: f64) {
        if found.include(&mut row) {
            self.rows.push(row);
            self.best = Some(self.best.map_or(score, |best| best.max(score)));
        }
    }
}

fn results(pages: &Pages<'_>, found: &Found) -> Result<Value, CatalogError> {
    let mut apps = SearchRows::default();
    let mut packages = SearchRows::default();
    for &(index, score) in &found.apps {
        if pages.is_unlinked(index)? {
            let name = pages.catalog.app(index)?.package;
            packages.push(found, pages.package_row(name)?, score);
        } else {
            apps.push(found, pages.app_row(index)?, score);
        }
    }
    for (name, score) in &found.packages {
        packages.push(found, pages.package_row(name)?, *score);
    }
    let mut result = json!({
        "gen": found.generation,
        "text": found.text,
        "apps": apps.rows,
        "packages": packages.rows,
        "packages_first": packages.best > apps.best,
        "more": found.more,
    });
    found.note_reviews(&mut result);
    Ok(result)
}
