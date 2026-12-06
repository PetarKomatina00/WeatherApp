use crate::assets::config::AppConfig;
use gloo_net::http::Request;
use serde::Deserialize;
use wasm_bindgen_futures::spawn_local;
use web_sys::{window, RequestCredentials};
use yew::prelude::*;

#[derive(Clone, PartialEq)]
pub enum Auth0Action {
    Login,
    Logout,
}
#[derive(Properties, PartialEq)]
pub struct Auth0Props {
    pub action: Auth0Action,
    pub onclick: Callback<MouseEvent>,
}
#[derive(Deserialize)]
struct LogoutResponse {
    redirect_url: String,
}

#[function_component(LoginButton)]
pub fn login_button(props: &Auth0Props) -> Html {
    let config = use_context::<AppConfig>().expect("Could not load config.json");
    let busy = use_state(|| false);
    let error = use_state(|| false);
    let on_click = {
        let action = props.action.clone();
        let backend = config.backend_url.trim_end_matches('/').to_owned();
        let busy = busy.clone();
        let error = error.clone();
        Callback::from(move |_: MouseEvent| {
            if *busy {
                return;
            }
            error.set(false);
            if action == Auth0Action::Login {
                if window()
                    .and_then(|w| {
                        w.location()
                            .set_href(&format!("{backend}/auth0/login"))
                            .ok()
                    })
                    .is_none()
                {
                    error.set(true);
                }
                return;
            }
            busy.set(true);
            let busy = busy.clone();
            let error = error.clone();
            let backend = backend.clone();
            spawn_local(async move {
                let result = async {
                    let response = Request::post(&format!("{backend}/auth0/logout"))
                        .credentials(RequestCredentials::Include)
                        .header("X-Weather-Request", "1")
                        .send()
                        .await
                        .map_err(|_| ())?;
                    if !response.ok() {
                        return Err(());
                    }
                    let body = response.json::<LogoutResponse>().await.map_err(|_| ())?;
                    window()
                        .ok_or(())?
                        .location()
                        .set_href(&body.redirect_url)
                        .map_err(|_| ())
                }
                .await;
                if result.is_err() {
                    busy.set(false);
                    error.set(true);
                }
            });
        })
    };
    html! {<>
        <button class="futuristic-button" onclick={on_click} type="button" disabled={*busy}>{if *busy {"Logging out…"} else if props.action==Auth0Action::Login {"Log in"} else {"Log out"}}</button>
        if *error {<span role="alert">{"Could not complete sign-in or sign-out. Please try again."}</span>}
    </>}
}
