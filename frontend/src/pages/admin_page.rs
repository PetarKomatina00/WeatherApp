use gloo_net::http::Request;
use gloo_timers::callback::Timeout;
use wasm_bindgen_futures::spawn_local;
use yew::prelude::*;
use yew_router::hooks::use_navigator;

use crate::{
    assets::{config::AppConfig, utility::Route},
    components::spinner::Spinner,
    models::ApiLogs,
};

#[function_component(AdminPage)]
pub fn admin_page() -> Html {
    let config = use_context::<AppConfig>().expect("Could not load config.json");
    let backend_url = config.backend_url;

    let navigator = use_navigator().unwrap();
    let api_logs: UseStateHandle<Vec<ApiLogs>> = use_state(|| Vec::new());

    let api_logs_handle = api_logs.clone();

    let is_loading = use_state(|| false);
    let is_loading_handle = is_loading.clone();

    let took_to_long = use_state(|| false);
    let access_error = use_state(|| None::<String>);
    let took_to_long_handle = took_to_long.clone();
    let access_error_handle = access_error.clone();
    use_effect_with((), move |_| {
        let access_error = access_error_handle.clone();
        let api_logs_handle = api_logs_handle.clone();
        let is_loading_handle = is_loading_handle.clone();

        let timeout = Timeout::new(10_000, move || {
            took_to_long_handle.set(true);
        });

        spawn_local(async move {
            let api_logs_handle = api_logs_handle.clone();
            let is_loading_handle = is_loading_handle.clone();
            is_loading_handle.set(true);
            let url = format!("{}/api/logs?limit=100", backend_url);
            let response = Request::get(&url)
                .header("Accept", "application/json")
                .credentials(web_sys::RequestCredentials::Include)
                .send()
                .await;

            match response {
                Ok(r) if r.ok() => {
                    match r.json::<Vec<ApiLogs>>().await {
                        Ok(logs) => api_logs_handle.set(logs),
                        Err(_) => access_error.set(Some("API logs are temporarily unavailable.".into())),
                    }
                }
                Ok(r) if matches!(r.status(), 401 | 403) => access_error.set(Some("Administrator access is required to view API logs.".into())),
                _ => access_error.set(Some("API logs are temporarily unavailable.".into())),
            }
            is_loading_handle.set(false);
        });
        || drop(timeout)
    });

    let move_to_home = Callback::from(move |_| {
        navigator.push(&Route::Home);
    });
    //Fetch the data
    html! {
        <>
        if let Some(error) = &*access_error {
            <div class="empty-state" role="alert"><p>{error}</p><button class="apple-button" onclick={move_to_home.clone()}>{"Back to home"}</button></div>
        } else if *is_loading{
            if *took_to_long{
                <div class="empty-state">
                    <strong>{ "No results yet." }</strong>
                    <p>{ "Looks like there's nothing here. Try adjusting your filters or check back later." }</p>
                </div>
            }
            else{

            }
            <Spinner/>
        }
        else{
             if !api_logs.is_empty(){
                <button class="apple-button mt-2 mb-2" id="admin-button" onclick = {move_to_home}>{"Back to home"}</button>
                <div class="table-responsive">
                    <table class="table table-striped table-hover">
                        <thead class="table-dark">
                            <tr>
                                <th>{"trace_id"}</th>
                                <th>{"func_call"}</th>
                                <th>{"Created at"}</th>
                                <th>{"Status"}</th>
                                <th>{"Location"}</th>
                                <th>{"Error message"}</th>
                            </tr>
                        </thead>
                        <tbody>
                            { for (*api_logs).iter().map(|log| html! {
                                <tr>
                                    <td>{ &log.trace_id }</td>
                                    <td>{ &log.func_call }</td>
                                    <td>{ {format!("{}", log.created_at)} }</td>
                                    <td>{ &log.status }</td>
                                    <td>{ &log.location }</td>
                                    <td>{ &log.error_message }</td>
                                </tr>
                            }) }
                        </tbody>
                    </table>
                </div>
            }
        }

        </>
    }
}
