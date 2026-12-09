use std::collections::HashSet;

use gloo_net::http::Request;
use gloo_timers::callback::Timeout;
use shared::lab::{
    request_outcomes, CreateRun, EventKind, LabEvent, LabRun, RequestOutcome, RequestResult,
};
use wasm_bindgen::{closure::Closure, JsCast};
use wasm_bindgen_futures::spawn_local;
use web_sys::{
    EventSource, EventSourceInit, HtmlInputElement, HtmlSelectElement, MessageEvent,
    RequestCredentials,
};
use yew::prelude::*;
use yew_router::prelude::Link;

use crate::assets::{config::AppConfig, utility::Route};

#[derive(Clone, Copy, PartialEq)]
pub enum Algorithm {
    RoundRobin,
    PowerOfTwo,
}

impl Algorithm {
    fn label(self) -> &'static str {
        match self {
            Self::RoundRobin => "Round robin",
            Self::PowerOfTwo => "Power of two choices",
        }
    }
}

pub enum Msg {
    Algorithm(Algorithm),
    Session(Result<bool, String>),
    City(usize, String),
    CityCount(usize),
    Count(u32),
    Start,
    Created(u64, Result<LabRun, String>),
    Event(u64, LabEvent),
    StreamFailed(u64),
    RequestFailed(u64, u32),
}

pub struct LoadBalancerLab {
    backend: String,
    algorithm: Algorithm,
    session: Option<Result<bool, String>>,
    cities: Vec<String>,
    city_count: usize,
    run: Option<LabRun>,
    count: u32,
    generation: u64,
    active: bool,
    events: Vec<LabEvent>,
    message: Option<String>,
    failed_responses: HashSet<u32>,
    source: Option<EventSource>,
    on_message: Option<Closure<dyn FnMut(MessageEvent)>>,
    on_error: Option<Closure<dyn FnMut(web_sys::Event)>>,
    deadline: Option<Timeout>,
}

impl LoadBalancerLab {
    fn close_stream(&mut self) {
        if let Some(source) = self.source.take() {
            source.set_onmessage(None);
            source.set_onerror(None);
            source.close();
        }
        self.on_message = None;
        self.on_error = None;
        self.deadline = None;
    }

    fn terminal_count(&self) -> usize {
        self.events
            .iter()
            .filter(|event| matches!(event.kind, EventKind::Completed | EventKind::Failed))
            .map(|event| event.request_id)
            .collect::<HashSet<_>>()
            .len()
    }
}

impl Component for LoadBalancerLab {
    type Message = Msg;
    type Properties = ();

    fn create(ctx: &Context<Self>) -> Self {
        let (config, _) = ctx
            .link()
            .context::<AppConfig>(Callback::noop())
            .expect("App config");
        let backend = config.backend_url.trim_end_matches('/').to_owned();
        let endpoint = format!("{backend}/lab/session");
        ctx.link().send_future(async move {
            let result = match Request::get(&endpoint)
                .credentials(RequestCredentials::Include)
                .send()
                .await
            {
                Ok(response) if response.status() == 401 => Ok(false),
                Ok(response) if response.status() == 403 => Err("Administrator access is required to use the lab.".to_owned()),
                Ok(response) if response.ok() => Ok(true),
                _ => Err("Could not verify your session. Reload to retry.".to_owned()),
            };
            Msg::Session(result)
        });
        let link = ctx.link().clone();
        let deadline = Some(Timeout::new(10_000, move || {
            link.send_message(Msg::Session(Err(
                "Session check timed out. Reload to retry.".into(),
            )));
        }));
        Self {
            backend,
            algorithm: Algorithm::RoundRobin,
            session: None,
            cities: vec!["Belgrade".into(), "Novi Sad".into(), "Nis".into()],
            city_count: 1,
            run: None,
            count: 10,
            generation: 0,
            active: false,
            events: vec![],
            message: None,
            failed_responses: HashSet::new(),
            source: None,
            on_message: None,
            on_error: None,
            deadline,
        }
    }

    fn update(&mut self, ctx: &Context<Self>, msg: Msg) -> bool {
        match msg {
            Msg::Session(session) if self.session.is_none() => {
                self.deadline = None;
                self.session = Some(session);
            }
            Msg::City(index, city) if !self.active && index < self.city_count => {
                self.cities[index] = city
            }
            Msg::CityCount(count) if !self.active && (1..=3).contains(&count) => {
                self.city_count = count
            }
            Msg::Count(count) if !self.active => self.count = count,
            Msg::Algorithm(algorithm) if !self.active => self.algorithm = algorithm,
            Msg::Start
                if !self.active
                    && self.algorithm == Algorithm::RoundRobin
                    && matches!(self.session, Some(Ok(true))) =>
            {
                if self.cities[..self.city_count]
                    .iter()
                    .any(|city| city.trim().is_empty())
                {
                    self.message = Some("Enter each selected city.".into());
                    return true;
                }
                self.close_stream();
                self.generation += 1;
                let generation = self.generation;
                self.active = true;
                self.events.clear();
                self.run = None;
                self.failed_responses.clear();
                self.message = None;
                let endpoint = format!("{}/lab/runs", self.backend);
                let payload = CreateRun {
                    cities: self.cities[..self.city_count]
                        .iter()
                        .map(|city| city.trim().to_owned())
                        .collect(),
                    requests: if self.city_count == 1 { self.count } else { 60 },
                };
                ctx.link().send_future(async move {
                    let result = async {
                        let response = Request::post(&endpoint)
                            .credentials(RequestCredentials::Include)
                            .header("X-Lab-Request", "1")
                            .json(&payload)
                            .map_err(|_| "Could not encode experiment.".to_owned())?
                            .send()
                            .await
                            .map_err(|_| "Could not create experiment.".to_owned())?;
                        if !response.ok() {
                            return Err(format!(
                                "Experiment rejected (HTTP {}). Check your session or retry later.",
                                response.status()
                            ));
                        }
                        response
                            .json::<LabRun>()
                            .await
                            .map_err(|_| "Invalid experiment response.".to_owned())
                    }
                    .await;
                    Msg::Created(generation, result)
                });
                let link = ctx.link().clone();
                self.deadline = Some(Timeout::new(45_000, move || {
                    link.send_message(Msg::StreamFailed(generation))
                }));
            }
            Msg::Created(generation, result) if generation == self.generation && self.active => {
                let run = match result {
                    Ok(run) => run,
                    Err(error) => {
                        self.message = Some(error);
                        self.active = false;
                        self.close_stream();
                        return true;
                    }
                };
                let options = EventSourceInit::new();
                options.set_with_credentials(true);
                let source = match EventSource::new_with_event_source_init_dict(
                    &format!("{}/lab/runs/{}/events", self.backend, run.id),
                    &options,
                ) {
                    Ok(source) => source,
                    Err(_) => {
                        self.message =
                            Some("Event stream could not start. No requests were sent.".into());
                        self.active = false;
                        self.close_stream();
                        return true;
                    }
                };
                let link = ctx.link().clone();
                let on_message = Closure::wrap(Box::new(move |message: MessageEvent| {
                    if let Some(data) = message.data().as_string() {
                        match serde_json::from_str::<LabEvent>(&data) {
                            Ok(event) => link.send_message(Msg::Event(generation, event)),
                            Err(_) => link.send_message(Msg::StreamFailed(generation)),
                        }
                    }
                }) as Box<dyn FnMut(MessageEvent)>);
                source.set_onmessage(Some(on_message.as_ref().unchecked_ref()));
                let link = ctx.link().clone();
                let on_error = Closure::wrap(Box::new(move |_: web_sys::Event| {
                    link.send_message(Msg::StreamFailed(generation))
                }) as Box<dyn FnMut(web_sys::Event)>);
                source.set_onerror(Some(on_error.as_ref().unchecked_ref()));
                self.source = Some(source);
                self.on_message = Some(on_message);
                self.on_error = Some(on_error);
                self.run = Some(run.clone());
                for index in 1..=run.requests {
                    let endpoint = format!("{}/lab/runs/{}/requests/{index}", self.backend, run.id);
                    let link = ctx.link().clone();
                    spawn_local(async move {
                        let response = Request::post(&endpoint)
                            .credentials(RequestCredentials::Include)
                            .header("X-Lab-Request", "1")
                            .send()
                            .await;
                        if !matches!(response, Ok(response) if response.ok()) {
                            link.send_message(Msg::RequestFailed(generation, index));
                        }
                    });
                }
            }
            Msg::Event(generation, event) if generation == self.generation && self.active => {
                if !self
                    .events
                    .iter()
                    .any(|item| item.sequence == event.sequence)
                {
                    self.events.push(event);
                    self.events.sort_by_key(|item| item.sequence);
                }
                if self
                    .run
                    .as_ref()
                    .is_some_and(|run| self.terminal_count() >= run.requests as usize)
                {
                    self.active = false;
                    self.close_stream();
                    self.message = Some(
                        "Experiment finished. All request terminal events were received.".into(),
                    );
                }
            }
            Msg::StreamFailed(generation) if generation == self.generation && self.active => {
                self.active = false;
                self.close_stream();
                self.message = Some("Telemetry interrupted or timed out. The table is incomplete; requests may still finish on the server. Retry later.".into());
            }
            Msg::RequestFailed(generation, index) if generation == self.generation => {
                self.failed_responses.insert(index);
            }
            _ => return false,
        }
        true
    }

    fn destroy(&mut self, _ctx: &Context<Self>) {
        self.close_stream();
    }

    fn view(&self, ctx: &Context<Self>) -> Html {
        let providers = self
            .events
            .iter()
            .filter(|event| event.kind == EventKind::ProviderStarted)
            .count();
        // HTTP delivery failures are local observations, not fabricated server events.
        let mut outcomes = request_outcomes(&self.events);
        for &index in &self.failed_responses {
            if let Some(row) = outcomes.iter_mut().find(|row| row.request_id == index) {
                row.outcome = RequestResult::Failed;
            } else {
                outcomes.push(RequestOutcome {
                    request_id: index,
                    instance: "Unknown".into(),
                    at_ms: 0,
                    outcome: RequestResult::Failed,
                });
            }
        }
        outcomes.sort_by_key(|row| row.request_id);
        html! {
            <main class="lb-lab">
                <Link<Route> to={Route::Home} classes="lab-back">{"← WeatherApp"}</Link<Route>>
                <header><p class="lab-eyebrow">{"DISTRIBUTED SYSTEMS · LIVE OBSERVABILITY"}</p><h1>{"Load Balancer Lab"}</h1>
                    <p>{"Follow real requests through NGINX, three backend instances and a shared Redis lease."}</p></header>
                {match &self.session {
                    None => html!{<p role="status">{"Checking session…"}</p>},
                    Some(Err(error)) => html!{<p role="alert">{error}</p>},
                    Some(Ok(false)) => html!{<section class="lab-panel"><h2>{"Sign in to use the lab"}</h2><p>{"Experiments are private to your account."}</p><a href={format!("{}/auth0/login", self.backend)}>{"Sign in"}</a></section>},
                    Some(Ok(true)) => html!{<>
                        <section class="lab-panel lab-controls" aria-label="Experiment controls">
                            <fieldset disabled={self.active}><legend>{"Number of cities"}</legend><div class="lab-counts">{for (1..=3).map(|count| html!{<button type="button" aria-pressed={(self.city_count == count).to_string()} onclick={ctx.link().callback(move |_| Msg::CityCount(count))}>{count}</button>})}</div></fieldset>
                            <div class="lab-city-inputs">{for (0..self.city_count).map(|index| html!{<label>{format!("City {}", index + 1)}<input value={self.cities[index].clone()} disabled={self.active} maxlength="80" oninput={ctx.link().callback(move |event: InputEvent| Msg::City(index, event.target_unchecked_into::<HtmlInputElement>().value()))}/></label>})}</div>
                            <div class="lab-algorithm-control"><label>{"Algorithm"}<select value={if self.algorithm == Algorithm::RoundRobin {"round_robin"} else {"power_of_two"}} disabled={self.active} onchange={ctx.link().callback(|event: Event| {
                                let value = event.target_unchecked_into::<HtmlSelectElement>().value();
                                Msg::Algorithm(if value == "power_of_two" { Algorithm::PowerOfTwo } else { Algorithm::RoundRobin })
                            })}><option value="round_robin">{"Round robin"}</option><option value="power_of_two">{"Power of two choices"}</option></select></label>
                            <p class={classes!("lab-algorithm-warning", (self.algorithm == Algorithm::RoundRobin).then_some("lab-warning-hidden"))} role="status">{if self.algorithm == Algorithm::PowerOfTwo {"Not implemented"} else {""}}</p></div>
                            if self.city_count == 1 {
                                <fieldset disabled={self.active}><legend>{"Parallel requests"}</legend><div class="lab-counts">{for [10,20,40,60].into_iter().map(|count| html!{<button type="button" aria-pressed={(self.count == count).to_string()} onclick={ctx.link().callback(move |_| Msg::Count(count))}>{count}</button>})}</div></fieldset>
                            } else {
                                <p class="lab-request-allocation">{format!("{} parallel requests per city · 60 total", 60 / self.city_count)}</p>
                            }
                            <button class="lab-start" disabled={self.active || self.algorithm != Algorithm::RoundRobin} onclick={ctx.link().callback(|_| Msg::Start)}>{if self.active {"Running…"} else {"Run experiment"}}</button>
                        </section>
                        <p class="lab-note">{"The existing city cache is shared. A cache hit makes no OpenWeather call. Concurrent cache misses elect one leader per city; followers wait for its result."}</p>
                        if let Some(message) = &self.message {<p class="lab-notice" role="status">{message}</p>}
                        if !self.failed_responses.is_empty() {<p role="alert">{format!("{} HTTP requests failed. Inspect the recorded events below.", self.failed_responses.len())}</p>}
                        <section class="lab-summary" aria-label="Experiment totals"><div><strong>{self.events.iter().filter(|event| event.kind == EventKind::Received).count()}</strong>{" received"}</div><div><strong>{self.terminal_count()}</strong>{" finished"}</div><div><strong>{providers}</strong>{" provider calls started"}</div><div><strong>{if self.active {"Live"} else {"Idle"}}</strong>{" telemetry"}</div></section>
                        <div class="lab-nginx">{format!("NGINX · {}", self.algorithm.label())}</div>
                        <section class="lab-servers" aria-label="Backend instances">{for (1..=3).map(|index| {
                            let name = format!("backend-{index}");
                            let received = self.events.iter().filter(|event| event.instance == name && event.kind == EventKind::Received).count();
                            let rows: Vec<_> = outcomes.iter().filter(|row| row.instance == name).collect();
                            let waiting = rows.iter().filter(|row| row.outcome == RequestResult::Waiting).count();
                            let cold = rows.iter().filter(|row| row.outcome == RequestResult::ColdCache).count();
                            let cached = rows.iter().filter(|row| row.outcome == RequestResult::CacheHit).count();
                            let provider_requests: Vec<_> = self.events.iter()
                                .filter(|event| event.instance == name && event.kind == EventKind::ProviderStarted)
                                .map(|event| event.request_id).collect();
                            let leader = !provider_requests.is_empty();
                            let mut leader_cities: Vec<_> = provider_requests.iter()
                                .filter_map(|id| self.run.as_ref()?.city_for(*id)).collect();
                            leader_cities.sort_unstable();
                            leader_cities.dedup();
                            let fetching = self.active && provider_requests.iter().any(|request_id| !self.events.iter().any(|event|
                                event.request_id == *request_id && matches!(event.kind, EventKind::ProviderFinished | EventKind::Completed | EventKind::Failed)));
                            html!{<article class={classes!("lab-server", leader.then_some("lab-server-leader"), fetching.then_some("lab-server-fetching"))}><span class="lab-server-icon">{"▤"}</span><h2>{&name}</h2>if leader {<span class="lab-leader-badge">{"Leader"}</span><p class="lab-leader-cities">{format!("Leader for: {}", leader_cities.join(", "))}</p>}if fetching {<p class="lab-provider-status" role="status">{"Calling OpenWeather…"}</p>}<p>{format!("{received} requests received")}</p><p>{format!("{waiting} currently waiting")}</p><span class="lab-state">{format!("{cold} cold cache · {cached} cache hit")}</span></article>}
                        })}</section>
                        <p class="lab-infrastructure">{"Shared Redis cache + lease → OpenWeather API"}</p>
                        <section class="lab-panel"><h2>{"Recorded events"}</h2><p>{"One current result per request. Cold cache means this request called the provider; cache hit includes followers that received the published result. Times are relative to experiment creation."}</p>
                            <div class="lab-table-wrap"><table><thead><tr><th>{"Time"}</th><th>{"Request"}</th><th>{"City"}</th><th>{"Instance"}</th><th>{"Result"}</th></tr></thead><tbody>
                                {for outcomes.iter().map(|row| html!{<tr class={classes!((row.outcome == RequestResult::Failed).then_some("lab-request-failed"))}><td>{if row.instance == "Unknown" {"—".into()} else {format!("{:.3} s", row.at_ms as f64 / 1000.0)}}</td><td>{format!("#{}", row.request_id)}</td><td>{self.run.as_ref().and_then(|run| run.city_for(row.request_id)).unwrap_or("Unknown")}</td><td>{&row.instance}</td><td>{result_label(row.outcome)}</td></tr>})}
                                if self.events.is_empty() {<tr><td colspan="5">{"Start an experiment to see real events."}</td></tr>}
                            </tbody></table></div>
                        </section>
                    </>},
                }}
            </main>
        }
    }
}

fn result_label(result: RequestResult) -> &'static str {
    match result {
        RequestResult::ColdCache => "Cold cache",
        RequestResult::CacheHit => "Cache hit",
        RequestResult::Failed => "Failed",
        RequestResult::Waiting => "Waiting for result",
        RequestResult::Processing => "Processing",
    }
}
