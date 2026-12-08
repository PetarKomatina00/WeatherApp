use crate::assets::config::AppConfig;
use wasm_bindgen::prelude::*;
use yew::prelude::*;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = window, js_name = mountCampingPlanner)]
    fn mount(host: &web_sys::Element, backend: &str, cities: &str);
    #[wasm_bindgen(js_namespace = window, js_name = unmountCampingPlanner)]
    fn unmount(host: &web_sys::Element);
}
/// Leaflet owns only this widget's DOM; Yew owns mounting and cleanup.
#[function_component(CampingPlanner)]
pub fn camping_planner() -> Html {
    let config = use_context::<AppConfig>().expect("App config");
    let host = use_node_ref();
    {
        let host = host.clone();
        use_effect_with(config.backend_url, move |backend| {
            let element = host.cast::<web_sys::Element>();
            if let Some(element) = &element {
                mount(
                    element,
                    backend,
                    include_str!("../../../backend/data/serbian-cities.json"),
                );
            }
            move || {
                if let Some(element) = element {
                    unmount(&element);
                }
            }
        });
    }
    html! { <section ref={host} class="camping-planner" aria-label="Pretraga kampova" /> }
}
