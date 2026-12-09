use crate::assets::config::AppConfig;
use crate::assets::utility::Route;
use crate::components::chat::chat_window::ChatWindow;
use crate::components::front_image::FrontImage;
use crate::components::login_button::{Auth0Action, LoginButton};
use crate::components::login_modal::LoginModal;
use crate::components::spinner::Spinner;
// use crate::components::weather_card::_Props::weather_data;
use crate::api::api::{fetch_weather_data, ButtonContent};
use crate::components::weather_card::WeatherCard;
use crate::models::Profile;
use gloo::console::log;
use reqwasm::http::Request;
use shared::WeatherData;
use wasm_bindgen_futures::spawn_local;
use yew::prelude::*;
use yew_router::hooks::use_navigator;

#[function_component(Home)]
pub fn home() -> Html {
    //fetch_weather_data
    let config = use_context::<AppConfig>().expect("Could not load config.json");
    let backend_url = config.backend_url;
    let navigator = use_navigator().unwrap();
    let input_value = use_state(|| String::new());
    let weather_data: UseStateHandle<Option<WeatherData>> = use_state(|| None::<WeatherData>);
    let is_login_modal_open = use_state(|| false);
    {
        let is_login_modal_open = is_login_modal_open.clone();
        use_effect_with((), move |_| {
            let listener = gloo::events::EventListener::new(
                &gloo::utils::window(),
                "camping-login-required",
                move |_| is_login_modal_open.set(true),
            );
            move || drop(listener)
        });
    }
    let user_profile: UseStateHandle<Option<Profile>> = use_state(|| None::<Profile>);
    let is_logged_in = use_state(|| false);

    let is_logged_in_handle = is_logged_in.clone();
    let user_profile_handle = user_profile.clone();
    let is_admin_logged = use_state(|| false);
    let is_loading = use_state(|| false);
    let backend_url_copy = backend_url.clone();
    use_effect_with((), move |_| {
        let backend_url = backend_url_copy.clone();
        spawn_local(async move {
            let url = format!("{}/whoami", backend_url);
            let response = Request::get(&url)
                .header("Accept", "application/json")
                .credentials(web_sys::RequestCredentials::Include)
                .send()
                .await;

            match response {
                Ok(r) if r.ok() => {
                    let profile: Profile =
                        r.json().await.expect("Error converting JSON to Profile");
                    user_profile_handle.set(Some(profile));
                    is_logged_in_handle.set(true);
                }
                _ => {
                    log!("Error");
                }
            }
        });
        || ()
    });

    let is_admin_logged_handle = is_admin_logged.clone();
    let backend_url_copy = backend_url.clone();
    use_effect_with(*is_logged_in, move |logged_in| {
        let logged_in = *logged_in;
        let is_admin_logged_handle = is_admin_logged_handle.clone();
        let backend_url = backend_url_copy.clone();
        spawn_local(async move {
            let is_admin_logged_handle = is_admin_logged_handle.clone();
            if !logged_in { is_admin_logged_handle.set(false); return; }
            let url = format!("{}/get/user/claim", backend_url);
            let response = Request::get(&url)
                .header("Accept", "application/json")
                .credentials(web_sys::RequestCredentials::Include)
                .send()
                .await;

            match response {
                Ok(r) if r.ok() => {
                    let admin = r.json::<serde_json::Value>().await.ok()
                        .and_then(|claims| claims["is_admin"].as_bool()).unwrap_or(false);
                    is_admin_logged_handle.set(admin);
                }
                _ => {
                    is_admin_logged_handle.set(false);
                    log!("Admin is not logged in");
                }
            }
        });
        || ()
    });

    let input_value_handle = input_value.clone();
    let is_loading_handle = is_loading.clone();
    let backend_url = backend_url.clone();
    let on_submit: Callback<ButtonContent> = {
        //web_sys::console::log_1(&format!("Prikaz").into());
        let weather_data_handle = weather_data.clone(); // keep one handle in the closure’s env
        let is_login_modal_open_handle = is_login_modal_open.clone();
        let is_loading_handle = is_loading_handle.clone();
        let input_value_handle = input_value_handle.clone();
        let backend_url = backend_url.clone();
        Callback::from(move |btn: ButtonContent| {
            let state = weather_data_handle.clone(); // clone for this invocation
            let is_login_modal_open = is_login_modal_open_handle.clone();
            let is_loading_handle = is_loading_handle.clone();
            let input_value_handle = input_value_handle.clone();
            let backend_url = backend_url.clone();
            spawn_local(async move {
                is_loading_handle.set(true);
                println!("Content: {}", btn.content);
                match fetch_weather_data(&btn, backend_url).await {
                    Ok(resp) => {
                        //log!(&format!("Response: {:?}", resp));
                        input_value_handle.set(btn.content);
                        is_loading_handle.set(false);
                        if let Ok(parsed) = resp.json::<WeatherData>().await {
                            is_login_modal_open.set(false);
                            //log!(&format!("WeatherData: {:?}", parsed));
                            state.set(Some(parsed));
                        }
                    }
                    Err(_err) => {
                        //log!(&format!("You are not logged in"));
                        is_login_modal_open.set(true);
                    }
                }
            });
        })
    };

    let move_to_dashboard = Callback::from(move |_e: MouseEvent| {
        navigator.push(&Route::AdminPage);
    });
    let data: Option<WeatherData> = (*weather_data).clone();
    html! {
    <>
    // if !input_value.is_empty(){
    //     {(*input_value).clone()}
    // }
        <nav class="navbar navbar-expand-md navbar-light bg-light px-3">
            if *is_admin_logged {
                <yew_router::prelude::Link<Route> to={Route::LoadBalancerLab} classes="apple-button lab-nav-link">{"Load Balancer Lab"}</yew_router::prelude::Link<Route>>
            }
            <button class="navbar-toggler" type="button" data-bs-toggle="collapse" data-bs-target="#navbarContent"
                aria-controls="navbarContent" aria-expanded="false" aria-label="Toggle navigation">
                <span class="navbar-toggler-icon"></span>
            </button>
            <div class="collapse navbar-collapse d-md-none" id="navbarContent">
                <ul class="navbar-nav me-auto mb-2 mb-lg-0 d-flex gap-2">
                    if *is_admin_logged{
                        <li class="nav-item">
                            <button class="apple-button" id="admin-button" onclick = {move_to_dashboard}>{"View API Logs"}</button>
                        </li>
                    }
                    if *is_logged_in{
                        <li class="nav-item">
                            <LoginButton action = {Auth0Action::Logout} onclick = {Callback::from(move |_| {})}/>
                        </li>
                    }
                    else{
                        <li>
                            <LoginButton action = {Auth0Action::Login} onclick = {Callback::from(move |_| {})}/>
                        </li>
                    }

                </ul>
                <span class="navbar-text text-center w-md-auto">
                    <div class = ""><h3 class = "welcome-message">{format!("Hello {}", user_profile.as_ref().map(|p| &p.name).unwrap_or(&format!("Guest"))) }</h3></div>
                </span>
            </div>
        </nav>
        if *is_login_modal_open{
            {"Not Logged in"}
            <LoginModal login_model_open = {
                let is_login_modal_open = is_login_modal_open.clone();
                Callback::from(move |_| is_login_modal_open.set(false))
            }/>
        }
        <div class="background-image-section">
            if *is_loading_handle{

            }
            <FrontImage data = {on_submit} is_loading = {*is_loading_handle} is_logged_in = {*is_logged_in}/>

            if *is_loading && *is_logged_in{
                <Spinner/>
            }
            else{
                if let Some(data) = data{
                    <WeatherCard weather_data = {data}/>
                }
            }

            // <LoginButton/>
        </div>


        <crate::components::camping_planner::CampingPlanner />

        if *is_logged_in{
            <ChatWindow weather_data = {(*weather_data).clone()}/>
        }

    </>
    }
}
