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
use crate::cached_icons::CachedIcons;
use crate::catalog_file::CatalogFile;
use crate::catalog_file::RefreshError;
use crate::image_queue::Failure;
use crate::image_queue::Image;
use crate::image_queue::Waiter;
use crate::images::Fetched;
use crate::images::Images;
use crate::images::ShotAnswer;
use crate::job;
use crate::job::CancelSwitch;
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
use crate::plan::Change;
use crate::plan::KeptPlans;
use crate::plan::Planned;
use crate::plan::Planner;
use crate::search::Found;
use crate::search::Query;
use crate::search::Searcher;

const STATE: &str = "store";
const CATEGORIES: &str = "store.categories";
const TODAY: &str = "store.today";
const RECENT: &str = "store.recent";
const RESULTS: &str = "store.results";
const INSTALLED: &str = "store.installed";
const INSTALLED_ROWS: &str = "store.installed.rows";
const INSTALLED_SYSTEM: &str = "store.installed.system";
const CATEGORY_FAMILY: &str = "store.category";
const APP_FAMILY: &str = "store.app";
const JOB: &str = "store.job";

enum Event {
    Line(Vec<u8>),
    InputEnded,
    Refreshed(Result<(), RefreshError>),
    Found(Found),
    Fetched(Fetched),
    LiveRead(Result<Live, PackageDbsError>),
    Planned(Planned),
    Aur(Landed),
    Job(Report),
}

enum Push {
    Snap(Value),
    List(Vec<Value>),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Refresh {
    Idle,
    Downloading,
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
    online: bool,
    follow: Option<u64>,
    families: BTreeMap<String, Vec<String>>,
    searcher: Option<Searcher>,
    latest_query: u64,
    latest_text: Option<String>,
    last_found: Option<Found>,
    planner: Option<Planner>,
    plans: KeptPlans,
    aur: Option<AurLookups>,
    waiting_plans: Vec<(u64, Value)>,
    job: Option<RunningJob>,
    jobs_made: u64,
    runner_running: bool,
    core_listening: bool,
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
    live::read_now_and_after_each_transaction(move |read| {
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
            Event::Job(report) => server.job_reported(report)?,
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
        let Some(wait) = server.images.republish_in() else {
            return Ok(inbox.recv().ok());
        };
        match inbox.recv_timeout(wait) {
            Ok(event) => return Ok(Some(event)),
            Err(RecvTimeoutError::Timeout) => server.republish_stale()?,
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
            online: true,
            follow: None,
            families: BTreeMap::new(),
            searcher: None,
            latest_query: 0,
            latest_text: None,
            last_found: None,
            planner: None,
            plans: KeptPlans::default(),
            aur: None,
            waiting_plans: Vec::new(),
            job: None,
            jobs_made: 0,
            runner_running: false,
            core_listening: true,
        }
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
                events.send(Event::Refreshed(file.refreshed())).ok();
            })?;
        self.refresh = Refresh::Downloading;
        self.publish_state()
    }

    fn refreshed(&mut self, outcome: Result<(), RefreshError>) -> io::Result<()> {
        self.refresh = Refresh::Idle;
        match outcome {
            Ok(()) => match self.file.opened() {
                Ok(catalog) => {
                    self.catalog = Some(Arc::new(catalog));
                    self.online = true;
                    return self.publish_all();
                }
                Err(error) => log::warn!("opening the new catalog: {error}"),
            },
            Err(error) => {
                log::info!("keeping the old catalog: {error}");
                self.online = !error.is_offline();
            }
        }
        self.publish_state()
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
                self.send(&Up::Done {
                    id,
                    body: json!({}),
                })?;
                opened
            }
            "close" => {
                if let Some(name) = args.get("topic").and_then(Value::as_str) {
                    self.families.remove(name);
                    self.cancel_shots_of(name)?;
                }
                self.send(&Up::Done {
                    id,
                    body: json!({}),
                })
            }
            "catalog" => {
                self.refresh_if_stale()?;
                self.send(&Up::Done {
                    id,
                    body: json!({}),
                })
            }
            "query" => {
                self.query(&args)?;
                self.send(&Up::Done {
                    id,
                    body: json!({}),
                })
            }
            "shot" => self.shot(id, &args),
            "plan" => self.plan(id, &args),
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
        let events = self.events.clone();
        self.planner
            .get_or_insert_with(|| {
                Planner::started(move |planned| {
                    events.send(Event::Planned(planned)).ok();
                })
            })
            .ask(id, change);
        Ok(())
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
                    code: "unavailable",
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
                self.aur_lookups().landed(package, found);
                let open_pages: Vec<String> = self
                    .families
                    .keys()
                    .filter(|name| {
                        topic::split(name).is_some_and(|(family, _)| family == APP_FAMILY)
                    })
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
                    msg: format!("Couldn't fetch the build script: {error}"),
                }),
            },
        }
    }

    fn planned(&mut self, planned: Planned) -> io::Result<()> {
        let plan = match planned.plan {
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
        self.send(&Up::Done {
            id: planned.call,
            body: json!({"plan": &plan}),
        })?;
        self.plans.keep(plan);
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
        let plan_id = args.get("plan").and_then(Value::as_str).unwrap_or_default();
        let Some(plan) = self.plans.plan(plan_id) else {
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
        self.jobs_made += 1;
        let job_id = format!("job-{}", self.jobs_made);
        let progress = Progress::for_plan(job_id.clone(), plan);
        let shown = progress.to_json();
        let events = self.events.clone();
        let started = job::started(progress, call, move |report| {
            events.send(Event::Job(report)).ok();
        });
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
        self.job = Some(RunningJob {
            id: job_id.clone(),
            cancel,
            shown: shown.clone(),
        });
        self.runner_running = true;
        self.note(JOB, Push::Snap(shown))?;
        self.send(&Up::Done {
            id,
            body: json!({"job": job_id}),
        })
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
            Report::Ended { job, live } => {
                self.runner_running = false;
                if let Some(read) = live {
                    self.live_read(*read)?;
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
        self.latest_text = Some(text.to_string());
        self.search_latest()
    }

    fn search_latest(&mut self) -> io::Result<()> {
        let Some(text) = &self.latest_text else {
            return Ok(());
        };
        let generation = self.latest_query;
        let Some(catalog) = &self.catalog else {
            let empty = json!({
                "gen": generation,
                "text": text,
                "apps": [],
                "packages": [],
                "more": false,
            });
            return self.note(RESULTS, Push::Snap(empty));
        };
        let Some(live) = &self.live else {
            return Ok(());
        };
        let query = Query {
            generation,
            text: text.clone(),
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
        if found.generation != self.latest_query {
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
            INSTALLED,
            INSTALLED_ROWS,
            INSTALLED_SYSTEM,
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
        let pages = self.pages()?;
        match name {
            CATEGORIES => Some(pages.categories().map(Push::Snap)),
            TODAY => Some(pages.today().map(Push::Snap)),
            RECENT => Some(pages.recent().map(Push::List)),
            INSTALLED => Some(pages.installed().map(|page| Push::Snap(page.state))),
            INSTALLED_ROWS => Some(pages.installed().map(|page| Push::List(page.rows))),
            INSTALLED_SYSTEM => Some(pages.installed().map(|page| Push::List(page.system))),
            RESULTS => self
                .last_found
                .as_ref()
                .map(|found| results(&pages, found).map(Push::Snap)),
            _ => self.family_built(&pages, name),
        }
    }

    fn publish_state(&mut self) -> io::Result<()> {
        let refreshing = self.refresh == Refresh::Downloading;
        let catalog = self.catalog.as_ref().map_or_else(
            || json!({"ready": false, "built": null, "refreshing": refreshing}),
            |catalog| {
                json!({
                    "ready": true,
                    "built": pages::unix_seconds(catalog.built()),
                    "refreshing": refreshing,
                })
            },
        );
        let state = json!({
            "backend": "ready",
            "online": self.online,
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
            online: self.online,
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

fn shot_failure_code(failure: Failure) -> &'static str {
    match failure {
        Failure::Unreachable => "unavailable",
        Failure::Refused => "failed",
    }
}

fn results(pages: &Pages<'_>, found: &Found) -> Result<Value, CatalogError> {
    let mut apps = Vec::new();
    let mut unlinked = Vec::new();
    for &index in &found.apps {
        if pages.is_unlinked(index)? {
            unlinked.push(pages.package_row(pages.catalog.app(index)?.package)?);
        } else {
            apps.push(pages.app_row(index)?);
        }
    }
    let mut packages = unlinked;
    for name in &found.packages {
        packages.push(pages.package_row(name)?);
    }
    Ok(json!({
        "gen": found.generation,
        "text": found.text,
        "apps": apps,
        "packages": packages,
        "more": found.more,
    }))
}
