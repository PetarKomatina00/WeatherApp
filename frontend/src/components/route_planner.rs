use crate::api::routing::calculate_car_route;
use crate::assets::config::AppConfig;
use shared::routing::{Coordinates, RouteRequest, RouteResponse};
use wasm_bindgen_futures::spawn_local;
use yew::prelude::*;

fn parse_request(values: &[String; 4]) -> Result<RouteRequest, String> {
    let numbers = values
        .iter()
        .map(|value| value.trim().parse::<f64>())
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| "Enter all four coordinates as decimal numbers.".to_owned())?;
    let request = RouteRequest {
        origin: Coordinates {
            latitude: numbers[0],
            longitude: numbers[1],
        },
        destination: Coordinates {
            latitude: numbers[2],
            longitude: numbers[3],
        },
    };
    if !request.is_valid() {
        return Err("Latitude must be between -90 and 90, longitude between -180 and 180, and locations must differ.".to_owned());
    }
    Ok(request)
}

/// Local equirectangular projection for a schematic preview, not navigation.
fn preview_points(geometry: &[Coordinates]) -> Vec<(f64, f64)> {
    if geometry.is_empty() {
        return Vec::new();
    }
    let latitude = geometry.iter().map(|point| point.latitude).sum::<f64>() / geometry.len() as f64;
    let longitude_scale = latitude.to_radians().cos().abs().max(0.01);
    let projected: Vec<_> = geometry
        .iter()
        .map(|point| (point.longitude * longitude_scale, -point.latitude))
        .collect();
    let min_x = projected
        .iter()
        .map(|point| point.0)
        .fold(f64::INFINITY, f64::min);
    let max_x = projected
        .iter()
        .map(|point| point.0)
        .fold(f64::NEG_INFINITY, f64::max);
    let min_y = projected
        .iter()
        .map(|point| point.1)
        .fold(f64::INFINITY, f64::min);
    let max_y = projected
        .iter()
        .map(|point| point.1)
        .fold(f64::NEG_INFINITY, f64::max);
    let scale = (600.0 / (max_x - min_x).max(1e-9)).min(260.0 / (max_y - min_y).max(1e-9));
    projected
        .iter()
        .map(|(x, y)| {
            (
                320.0 + (x - (min_x + max_x) / 2.0) * scale,
                150.0 + (y - (min_y + max_y) / 2.0) * scale,
            )
        })
        .collect()
}

#[function_component(RoutePlanner)]
pub fn route_planner() -> Html {
    let config = use_context::<AppConfig>().expect("Application configuration is required");
    let values = use_state(|| [String::new(), String::new(), String::new(), String::new()]);
    let loading = use_state(|| false);
    let error = use_state(|| None::<String>);
    let result = use_state(|| None::<RouteResponse>);
    // A synchronous guard also prevents duplicate submits before Yew re-renders.
    let in_flight = use_mut_ref(|| false);
    let onsubmit = {
        let values = values.clone();
        let loading = loading.clone();
        let error = error.clone();
        let result = result.clone();
        let in_flight = in_flight.clone();
        Callback::from(move |event: SubmitEvent| {
            event.prevent_default();
            if *in_flight.borrow() {
                return;
            }
            error.set(None);
            result.set(None);
            let request = match parse_request(&values) {
                Ok(request) => request,
                Err(message) => {
                    error.set(Some(message));
                    return;
                }
            };
            *in_flight.borrow_mut() = true;
            loading.set(true);
            let (loading, error, result, in_flight) = (
                loading.clone(),
                error.clone(),
                result.clone(),
                in_flight.clone(),
            );
            let backend_url = config.backend_url.clone();
            spawn_local(async move {
                match calculate_car_route(&backend_url, &request).await {
                    Ok(route) => result.set(Some(route)),
                    Err(message) => error.set(Some(message)),
                }
                *in_flight.borrow_mut() = false;
                loading.set(false);
            });
        })
    };
    let points = result
        .as_ref()
        .map(|route| preview_points(&route.geometry))
        .unwrap_or_default();
    html! {
        <section class="container my-4 p-4 bg-light rounded text-dark" aria-labelledby="route-planner-title">
            <h2 id="route-planner-title">{"Plan a car route"}</h2>
            <p>{"Enter coordinates in decimal degrees. No login or GPS is required."}</p>
            <form {onsubmit}>
                <fieldset disabled={*loading}>
                    <legend class="fs-6">{"Origin and destination"}</legend>
                    <div class="row g-3">
                        {for ["Origin latitude", "Origin longitude", "Destination latitude", "Destination longitude"].iter().enumerate().map(|(index, label)| {
                            let values = values.clone();
                            let result = result.clone();
                            let error = error.clone();
                            let id = format!("route-coordinate-{index}");
                            let value = values[index].clone();
                            let oninput = Callback::from(move |event: InputEvent| {
                                let input: web_sys::HtmlInputElement = event.target_unchecked_into();
                                let mut updated = (*values).clone();
                                updated[index] = input.value();
                                values.set(updated);
                                result.set(None);
                                error.set(None);
                            });
                            html! {
                                <div class="col-12 col-md-6">
                                    <label class="form-label" for={id.clone()}>{*label}</label>
                                    <input class="form-control" id={id} type="number" step="any" required=true
                                        min={if index % 2 == 0 { "-90" } else { "-180" }}
                                        max={if index % 2 == 0 { "90" } else { "180" }}
                                        {value} {oninput}/>
                                </div>
                            }
                        })}
                    </div>
                    <button class="btn btn-primary mt-3" type="submit">
                        {if *loading { "Calculating…" } else { "Calculate car route" }}
                    </button>
                </fieldset>
            </form>
            <div aria-live="polite" aria-atomic="true">
                if *loading { <p class="mt-3" role="status">{"Calculating the road route…"}</p> }
                if let Some(message) = &*error { <p class="alert alert-danger mt-3" role="alert">{message}</p> }
                if let Some(route) = &*result {
                    <div class="mt-3">
                        <p>{format!("Distance: {:.1} km · Estimated driving time: {:.0} min", route.distance_meters / 1000.0, (route.duration_seconds / 60.0).ceil())}</p>
                        <p>{format!("Provider: {}. Static estimate; live traffic, weather and closures are not evaluated.", route.provider)}</p>
                        <figure>
                            <svg viewBox="0 0 640 300" role="img" aria-label="Schematic road route from origin to destination" style="width:100%;max-height:320px;background:#e9ecef;border-radius:8px;">
                                <polyline points={points.iter().map(|(x, y)| format!("{x:.2},{y:.2}")).collect::<Vec<_>>().join(" ")} fill="none" stroke="#0d6efd" stroke-width="3"/>
                                {for points.first().map(|(x, y)| html! {<circle cx={x.to_string()} cy={y.to_string()} r="6" fill="#198754"><title>{"Origin"}</title></circle>})}
                                {for points.last().map(|(x, y)| html! {<circle cx={x.to_string()} cy={y.to_string()} r="6" fill="#dc3545"><title>{"Destination"}</title></circle>})}
                            </svg>
                            <figcaption>{"Schematic route preview, not a navigation map. Green: origin; red: destination."}</figcaption>
                        </figure>
                    </div>
                }
            </div>
        </section>
    }
}
