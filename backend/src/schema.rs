// @generated automatically by Diesel CLI.

diesel::table! {
    api_logs (logs_id) {
        logs_id -> Uuid,
        trace_id -> Text,
        func_call -> Text,
        created_at -> Timestamp,
        status -> Text,
        location -> Nullable<Text>,
        error_message -> Nullable<Text>,
    }
}

diesel::table! {
    campsite_amenities (campsite_id) {
        campsite_id -> Uuid,
        has_toilet -> Nullable<Bool>,
        has_shower -> Nullable<Bool>,
        has_parking -> Nullable<Bool>,
        has_electricity -> Nullable<Bool>,
        has_wifi -> Nullable<Bool>,
        has_refrigerator -> Nullable<Bool>,
        has_drinking_water -> Nullable<Bool>,
        is_pet_friendly -> Nullable<Bool>,
    }
}

diesel::table! {
    campsite_contacts (id) {
        id -> Uuid,
        campsite_id -> Uuid,
        contact_type -> Text,
        value -> Text,
        label -> Nullable<Text>,
        source_id -> Uuid,
    }
}

diesel::table! {
    campsite_enrichments (campsite_id, provider) {
        campsite_id -> Uuid,
        provider -> Text,
        document -> Jsonb,
        updated_at -> Timestamptz,
    }
}

diesel::table! {
    campsite_forecast_snapshots (id) {
        id -> Uuid,
        campsite_id -> Uuid,
        fetched_at -> Timestamptz,
        provider -> Text,
        document -> Jsonb,
    }
}

diesel::table! {
    campsite_prices (id) {
        id -> Uuid,
        campsite_id -> Uuid,
        description -> Text,
        amount -> Nullable<Numeric>,
        currency -> Nullable<Text>,
        charging_unit -> Nullable<Text>,
        valid_from -> Nullable<Date>,
        valid_until -> Nullable<Date>,
        source_id -> Uuid,
    }
}

diesel::table! {
    campsite_rentals (id) {
        id -> Uuid,
        campsite_id -> Uuid,
        equipment_type -> Text,
        available -> Nullable<Bool>,
        description -> Nullable<Text>,
        source_id -> Uuid,
    }
}

diesel::table! {
    campsite_sources (id) {
        id -> Uuid,
        campsite_id -> Uuid,
        source -> Text,
        external_id -> Text,
        source_url -> Text,
        field_provenance -> Jsonb,
        checked_at -> Timestamptz,
        raw_element -> Nullable<Jsonb>,
    }
}

diesel::table! {
    campsites (id) {
        id -> Uuid,
        name -> Nullable<Text>,
        city -> Nullable<Text>,
        region -> Nullable<Text>,
        latitude -> Float8,
        longitude -> Float8,
        description -> Nullable<Text>,
        website -> Nullable<Text>,
        created_at -> Timestamptz,
        updated_at -> Timestamptz,
    }
}

diesel::joinable!(campsite_amenities -> campsites (campsite_id));
diesel::joinable!(campsite_contacts -> campsite_sources (source_id));
diesel::joinable!(campsite_contacts -> campsites (campsite_id));
diesel::joinable!(campsite_enrichments -> campsites (campsite_id));
diesel::joinable!(campsite_forecast_snapshots -> campsites (campsite_id));
diesel::joinable!(campsite_prices -> campsite_sources (source_id));
diesel::joinable!(campsite_prices -> campsites (campsite_id));
diesel::joinable!(campsite_rentals -> campsite_sources (source_id));
diesel::joinable!(campsite_rentals -> campsites (campsite_id));
diesel::joinable!(campsite_sources -> campsites (campsite_id));

diesel::allow_tables_to_appear_in_same_query!(
    api_logs,
    campsite_amenities,
    campsite_contacts,
    campsite_enrichments,
    campsite_forecast_snapshots,
    campsite_prices,
    campsite_rentals,
    campsite_sources,
    campsites,
);
