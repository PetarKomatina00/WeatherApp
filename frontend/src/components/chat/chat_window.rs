use crate::{
    api::chat::send_chat_message,
    assets::{config::AppConfig, markdown::markdown_to_html},
};
use shared::{ClaudeResponse, WeatherData};
use time::Duration;
use wasm_bindgen_futures::spawn_local;
use web_sys::HtmlInputElement;
use yew::{
    function_component, html, use_context, use_state, Callback, Event, Html, InputEvent,
    KeyboardEvent, Properties, SubmitEvent, TargetCast,
};
use yew_notifications::{use_notification, Notification, NotificationType};

#[derive(Properties, PartialEq)]
pub struct Props {
    pub weather_data: Option<WeatherData>,
}
#[function_component(ChatWindow)]
pub fn chat_window(props: &Props) -> Html {
    let config = use_context::<AppConfig>().expect("Could not load config.json");
    let backend_url = config.backend_url;
    let question = use_state(String::new);
    let response = use_state(|| ClaudeResponse::default());
    let is_claude_loading = use_state(|| false);
    let is_open = use_state(|| false);
    let submitted_question = use_state(String::new);
    let use_mcp_weather = use_state(|| false);

    let notifications_manager = use_notification::<Notification>();

    let on_use_mcp_weather_change = {
        let use_mcp_weather = use_mcp_weather.clone();

        Callback::from(move |e: Event| {
            let input: HtmlInputElement = e.target_unchecked_into();

            use_mcp_weather.set(input.checked());
        })
    };
    let on_input = {
        let question = question.clone();
        Callback::from(move |event: InputEvent| {
            let input: HtmlInputElement = event.target_unchecked_into();
            question.set(input.value());
        })
    };
    let toggle = {
        let is_open = is_open.clone();
        Callback::from(move |_| is_open.set(!*is_open))
    };
    let on_keydown = {
        let is_open = is_open.clone();
        Callback::from(move |event: KeyboardEvent| {
            if event.key() == "Escape" {
                is_open.set(false);
            }
        })
    };

    let on_send = {
        let submitted_question = submitted_question.clone();
        let question = question.clone();
        let response = response.clone();
        let is_claude_loading = is_claude_loading.clone();
        let weather_data = props.weather_data.clone();
        let notifications_manager = notifications_manager.clone();
        let use_mcp_weather = use_mcp_weather.clone();
        let backend_url = backend_url.clone();
        Callback::from(move |e: SubmitEvent| {
            e.prevent_default();
            if *is_claude_loading || question.trim().is_empty() {
                return;
            }
            submitted_question.set(question.trim().to_owned());
            // A previous answer must not appear to answer the new question on failure.
            response.set(ClaudeResponse::default());
            let question = question.clone();
            let response = response.clone();
            let is_claude_loading = is_claude_loading.clone();
            let weather_data = weather_data.clone();
            let notifications_manager = notifications_manager.clone();
            let use_mcp_weather = use_mcp_weather.clone();
            let backend_url = backend_url.clone();

            is_claude_loading.set(true);
            spawn_local(async move {
                notifications_manager.spawn(Notification::new(
                    NotificationType::Info,
                    String::from("Zahtev Claude-u"),
                    String::from("Uspesno poslat"),
                    Duration::seconds(5),
                ));
                let question_string = (*question).clone();
                let result = send_chat_message(
                    &question_string,
                    (*use_mcp_weather).clone(),
                    weather_data,
                    backend_url,
                )
                .await;

                match result {
                    Ok(claude_response) => {
                        response.set(claude_response);
                        is_claude_loading.set(false);
                        question.set(String::new())
                    }
                    Err(e) => {
                        is_claude_loading.set(false);
                        notifications_manager.spawn(Notification::new(
                            NotificationType::Error,
                            String::from("Zahtev zavrsen"),
                            String::from(format!("{}", e)),
                            Duration::seconds(5),
                        ));
                    }
                }
            });
        })
    };
    html! {
        <aside class="claude-widget" aria-label="Claude assistant" onkeydown={on_keydown}>
            <section id="claude-chat-panel" class="claude-panel" hidden={!*is_open} aria-label="Claude Chat">
                <header class="claude-header">
                    <div class="claude-avatar" aria-hidden="true">{"✳"}</div>
                    <div class="claude-title"><h2>{"Claude"}</h2><span>{"Your weather companion"}</span></div>
                    <button type="button" class="claude-close" onclick={toggle.clone()} aria-label="Close Claude chat">{"×"}</button>
                </header>
                <div class="claude-conversation" role="log" aria-live="polite" aria-busy={is_claude_loading.to_string()}>
                    if submitted_question.is_empty() {
                        <div class="claude-welcome"><span aria-hidden="true">{"☀"}</span><h3>{"A little clarity, rain or shine."}</h3><p>{"Ask about the weather, plan your day, or explore with MCP tools."}</p></div>
                    } else {
                        <div class="claude-user-message">{(*submitted_question).clone()}</div>
                    }
                    if *is_claude_loading {
                        <div class="claude-thinking" role="status"><span class="claude-dots" aria-hidden="true">{"•••"}</span>{"Claude is thinking…"}</div>
                    } else if !response.answer.is_empty() {
                        <div class="claude-answer">{markdown_to_html(&response.answer)}</div>
                    }
                </div>
                <div class="claude-compose">
                    <label class="claude-mcp" for="mcp-weather-toggle">
                        <input id="mcp-weather-toggle" type="checkbox" checked={*use_mcp_weather} onchange={on_use_mcp_weather_change}/>
                        <span class="claude-switch" aria-hidden="true"></span>
                        <span>{"MCP tools"}</span>
                        <span class="claude-mcp-state">{if *use_mcp_weather {"On"} else {"Off"}}</span>
                    </label>
                    <form onsubmit={on_send} class="claude-form">
                        <input type="text" aria-label="Message Claude" value={(*question).clone()} oninput={on_input} placeholder="Ask Claude anything…" disabled={*is_claude_loading}/>
                        <button type="submit" aria-label="Send message" disabled={*is_claude_loading || question.trim().is_empty()}>{"↑"}</button>
                    </form>
                    <p class="claude-context">{if props.weather_data.is_some() {"Current weather is included in your question."} else {"Search a city to add weather context."}}</p>
                </div>
            </section>
            <button type="button" class="claude-launcher" onclick={toggle} aria-expanded={is_open.to_string()} aria-controls="claude-chat-panel" aria-label={if *is_open {"Minimize Claude chat"} else {"Open Claude chat"}}>
                <span class="claude-launcher-icon" aria-hidden="true">{if *is_open {"−"} else {"✳"}}</span><span>{"Ask Claude"}</span><span class="claude-online" aria-hidden="true"></span>
            </button>
        </aside>
    }
}
