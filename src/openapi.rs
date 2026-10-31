//! `/openapi.json`: the machine-readable contract of every route (`docs/api.md`).
//!
//! The operations are annotated on their handlers; this module gathers them. `tests/node_api.rs`
//! checks the contract against the tree of `docs/api.md` and against the routes the node answers.
//! Summaries and field descriptions also feed the root page.

use std::sync::OnceLock;

use utoipa::openapi::schema::{AdditionalProperties, ArrayItems, Schema};
use utoipa::openapi::{OpenApi as Document, RefOr};
use utoipa::{Modify, OpenApi};

use crate::error::ErrorBody;
use crate::routes::{data, grants, node, views};

#[derive(OpenApi)]
#[openapi(
    info(
        title = "freeports-backend",
        description = "A read-only node serving one run of freeports: the views the frontends \
                       call, and every table as read, with PostgREST's query grammar."
    ),
    paths(
        node::root,
        node::health,
        node::openapi,
        node::traceability,
        grants::index,
        grants::part,
        views::lists,
        views::reports,
        views::funds,
        views::fund,
        views::fund_holdings,
        views::banking_groups,
        views::banking_group,
        views::fund_groups,
        views::fund_group,
        views::companies,
        views::company,
        data::index,
        data::output_table,
        data::additional_table,
        data::input_db_table,
        data::run_document,
        data::replay_document,
        data::additional_document,
        data::metadata_document,
    ),
    components(schemas(ErrorBody)),
    modifiers(&EveryFieldIsPresent, &NamedData),
    tags(
        (name = "node", description = "The node itself"),
        (name = "views", description = "Figures computed with the formulas of `docs/metrics.md`"),
        (name = "data", description = "Tables and documents exactly as read"),
    )
)]
struct Contract;

/// The contract, built once.
pub fn document() -> &'static Document {
    static DOCUMENT: OnceLock<Document> = OnceLock::new();
    DOCUMENT.get_or_init(Contract::openapi)
}

/// The fields a view may leave out; every other field is always present. Matched by name, because
/// utoipa copies a schema into each generic envelope that holds it.
const MAY_BE_ABSENT: [&str; 1] = [
    // `GroupView`: absent from fund groups.
    "details",
];

/// An unknown value is `null`, never a missing field (`docs/api.md` § Views), so every field is
/// required — utoipa would leave the `Option` ones out of `required`.
struct EveryFieldIsPresent;

impl Modify for EveryFieldIsPresent {
    fn modify(&self, openapi: &mut Document) {
        if let Some(components) = openapi.components.as_mut() {
            for schema in components.schemas.values_mut() {
                require_every_field(schema);
            }
        }
    }
}

/// utoipa writes the `T` of `Envelope<T>` out in full inside each envelope; a client is better
/// served by the name of the schema, so a copy of a named schema becomes a reference to it.
struct NamedData;

impl Modify for NamedData {
    fn modify(&self, openapi: &mut Document) {
        let Some(components) = openapi.components.as_mut() else {
            return;
        };
        let named: Vec<(String, serde_json::Value)> = components
            .schemas
            .iter()
            .filter(|(name, _)| !name.starts_with("Envelope_"))
            .map(|(name, schema)| (name.clone(), json(schema)))
            .collect();
        let as_reference = |schema: &mut RefOr<Schema>| {
            let value = json(schema);
            if let Some((name, _)) = named.iter().find(|(_, s)| *s == value) {
                *schema = RefOr::Ref(utoipa::openapi::Ref::from_schema_name(name));
            }
        };
        for (name, envelope) in components.schemas.iter_mut() {
            if !name.starts_with("Envelope_") {
                continue;
            }
            let RefOr::T(Schema::Object(envelope)) = envelope else {
                continue;
            };
            let Some(data) = envelope.properties.get_mut("data") else {
                continue;
            };
            match data {
                RefOr::T(Schema::Array(array)) => {
                    if let ArrayItems::RefOrSchema(items) = &mut array.items {
                        as_reference(items);
                    }
                }
                data => as_reference(data),
            }
        }
    }
}

fn json(schema: &RefOr<Schema>) -> serde_json::Value {
    serde_json::to_value(schema).expect("a schema is JSON")
}

fn require_every_field(schema: &mut RefOr<Schema>) {
    let RefOr::T(schema) = schema else {
        return;
    };
    match schema {
        Schema::Object(object) => {
            object.required = object
                .properties
                .keys()
                .filter(|k| !MAY_BE_ABSENT.contains(&k.as_str()))
                .cloned()
                .collect();
            for property in object.properties.values_mut() {
                require_every_field(property);
            }
            if let Some(values) = object.additional_properties.as_deref_mut()
                && let AdditionalProperties::RefOr(values) = values
            {
                require_every_field(values);
            }
        }
        Schema::Array(array) => {
            if let ArrayItems::RefOrSchema(items) = &mut array.items {
                require_every_field(items);
            }
        }
        Schema::AllOf(all) => {
            for part in &mut all.items {
                require_every_field(part);
            }
        }
        _ => {}
    }
}
