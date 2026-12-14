//! The root page: the node's status and the API documentation (`docs/api.md` § Root page).
//!
//! Self-contained HTML, no external asset. Endpoint summaries and view fields are read from the
//! OpenAPI contract, so the page cannot drift from it; every example is a relative link built from
//! this node's own data, so it works behind a reverse proxy that mounts the node under a prefix.

use std::collections::HashSet;
use std::fmt::Write;
use std::sync::OnceLock;
use std::time::Duration;

use serde_json::Value;

use crate::catalog::Class;
use crate::grants::Part;
use crate::metrics::Selection;
use crate::openapi;
use crate::query::Tables;
use crate::routes::AppState;
use crate::traceability::Traceability;

pub fn render(state: &AppState, trace: &Traceability) -> String {
    let examples = Examples::of(state);
    let mut html = String::with_capacity(64 * 1024);
    html.push_str(HEAD);
    header(&mut html, state.started.elapsed());
    run(&mut html, trace);
    warnings(&mut html, &trace.warnings);
    tables(&mut html, state);
    endpoints(&mut html, &examples);
    grammar(&mut html, &examples);
    html.push_str("</main>\n</body>\n</html>\n");
    html
}

/// Values of this node's data the examples are built from.
struct Examples {
    fund_id: Option<i64>,
    banking_group: Result<String, String>,
    fund_group: Result<String, String>,
    company: Option<String>,
    list: Option<String>,
    additional_table: Option<String>,
    run: bool,
    replay: bool,
    additional_info: bool,
    /// The first part whose grants the node serves.
    grants: Option<&'static str>,
    /// A word of a held company's name, for the `ilike` example.
    word: Option<String>,
}

impl Examples {
    fn of(state: &AppState) -> Self {
        let model = &state.model;
        let selection = Selection::new(model, model.target_lists.clone());
        let company = model
            .holdings
            .iter()
            .filter(|h| selection.listed(h))
            .find_map(|h| h.investee.clone());
        let word = company.as_deref().and_then(|c| {
            c.split(|ch: char| !ch.is_alphanumeric())
                .find(|w| w.chars().count() >= 3)
                .map(str::to_lowercase)
        });
        let group = |groups: &Option<Vec<crate::model::Group>>, file: &str| match groups {
            None => Err(format!("`{file}` is not in the additional source")),
            Some(groups) => groups
                .first()
                .map(|g| g.name.clone())
                .ok_or_else(|| format!("`{file}` names no group")),
        };
        Self {
            fund_id: model.funds.first().map(|f| f.id),
            banking_group: group(&model.banking_groups, "banking_groups_to_funds.csv"),
            fund_group: group(&model.fund_groups, "fund_grouping.csv"),
            company,
            list: model.target_lists.first().cloned(),
            additional_table: state
                .dataset
                .names(Class::Additional)
                .first()
                .map(|n| (*n).to_owned()),
            run: state.dataset.run_document.is_some(),
            replay: state.dataset.replay_document.is_some(),
            additional_info: state.dataset.additional_document.is_some(),
            grants: state.dataset.grants.first().map(|g| g.part.name()),
            word,
        }
    }

    /// A live link for the route `template` of the contract, or why there is none on this node.
    fn link(&self, template: &str) -> Result<Link, String> {
        let unavailable = |what: &str| format!("not on this node: {what}");
        Ok(match template {
            "/" => Link::new("./", ""),
            "/funds/{fund_id}" | "/funds/{fund_id}/holdings" => {
                let id = self
                    .fund_id
                    .ok_or_else(|| unavailable("the output has no fund"))?;
                Link::path(&template.replace("{fund_id}", &id.to_string()))
            }
            "/banking-groups" => {
                self.banking_group.as_ref().map_err(|e| unavailable(e))?;
                Link::path(template)
            }
            "/banking-groups/{name}" => Link::segments(&[
                "banking-groups",
                self.banking_group.as_ref().map_err(|e| unavailable(e))?,
            ]),
            "/fund-groups" => {
                self.fund_group.as_ref().map_err(|e| unavailable(e))?;
                Link::path(template)
            }
            "/fund-groups/{name}" => Link::segments(&[
                "fund-groups",
                self.fund_group.as_ref().map_err(|e| unavailable(e))?,
            ]),
            "/companies/{name}" => Link::segments(&[
                "companies",
                self.company
                    .as_deref()
                    .ok_or_else(|| unavailable("no listed company is held"))?,
            ]),
            "/data/output/{table}" => Link::query("data/output/investments", &[("limit", "20")]),
            "/data/input-db/{table}" => Link::path("/data/input-db/lists"),
            "/data/additional/{table}" => Link::query(
                &format!(
                    "data/additional/{}",
                    self.additional_table
                        .as_deref()
                        .ok_or_else(|| unavailable("the additional source has no table"))?
                ),
                &[("limit", "20")],
            ),
            "/grants/{part}" => Link::segments(&[
                "grants",
                self.grants
                    .ok_or_else(|| unavailable("the additional source has no grants"))?,
            ]),
            "/data/output/run" if !self.run => {
                return Err(unavailable("`run.json` is not in the output source"));
            }
            "/data/output/replay" if !self.replay => {
                return Err(unavailable("`replay.json` is not in the output source"));
            }
            "/data/additional/additional" if !self.additional_info => {
                return Err(unavailable(
                    "`additional.json` is not in the additional source",
                ));
            }
            _ => Link::path(template),
        })
    }

    /// The examples of the query grammar, as (purpose, link).
    fn queries(&self) -> Vec<(String, Link)> {
        let mut out = Vec::new();
        let investments = "data/output/investments";
        if let Some(id) = self.fund_id {
            out.push((
                "holdings of one fund, largest first".into(),
                Link::query(
                    investments,
                    &[
                        ("fund_id", &format!("eq.{id}")),
                        ("order", "market_value.desc"),
                    ],
                ),
            ));
        }
        out.push((
            "total market value and number of holdings per fund and currency".into(),
            Link::query(
                investments,
                &[(
                    "select",
                    "fund_id,currency,total:market_value.sum(),count()",
                )],
            ),
        ));
        if let Some(list) = &self.list {
            out.push((
                "companies of a list".into(),
                Link::query(
                    "data/input-db/company_to_list",
                    &[
                        ("list_name", &format!("eq.{list}")),
                        ("select", "company_name"),
                    ],
                ),
            ));
        }
        out.push((
            "holdings with their fund name".into(),
            Link::query(
                investments,
                &[
                    ("join", "output/funds:fund_id=id"),
                    ("select", "investee,fund:name,market_value"),
                    ("limit", "20"),
                ],
            ),
        ));
        if let Some(list) = &self.list {
            out.push((
                "holdings of the companies in a list".into(),
                Link::query(
                    investments,
                    &[
                        ("join", "input-db/company_to_list:investee=company_name"),
                        ("list_name", &format!("eq.{list}")),
                        ("limit", "20"),
                    ],
                ),
            ));
        }
        if let Some(word) = &self.word {
            out.push((
                format!(
                    "a page of holdings whose investee mentions “{word}”, case-insensitively \
                     (in CSV with the header `Accept: text/csv`)"
                ),
                Link::query(
                    investments,
                    &[("investee", &format!("ilike.*{word}*")), ("limit", "20")],
                ),
            ));
        }
        out
    }
}

/// A relative link: `href` is percent-encoded, `text` is what a client would write.
struct Link {
    href: String,
    text: String,
}

impl Link {
    fn new(href: &str, text: &str) -> Self {
        Self {
            href: href.into(),
            text: text.into(),
        }
    }

    /// A path without parameters or values to encode.
    fn path(path: &str) -> Self {
        Self::new(path.trim_start_matches('/'), path)
    }

    fn segments(segments: &[&str]) -> Self {
        Self {
            href: segments
                .iter()
                .map(|s| encode(s, b""))
                .collect::<Vec<_>>()
                .join("/"),
            text: format!("/{}", segments.join("/")),
        }
    }

    fn query(path: &str, parameters: &[(&str, &str)]) -> Self {
        let encoded: Vec<String> = parameters
            .iter()
            .map(|(k, v)| format!("{}={}", encode(k, QUERY_SAFE), encode(v, QUERY_SAFE)))
            .collect();
        let written: Vec<String> = parameters.iter().map(|(k, v)| format!("{k}={v}")).collect();
        Self {
            href: format!("{path}?{}", encoded.join("&")),
            text: format!("/{path}?{}", written.join("&")),
        }
    }

    fn html(&self) -> String {
        let text = if self.text.is_empty() {
            "/"
        } else {
            &self.text
        };
        format!(
            "<a href=\"{}\"><code>{}</code></a>",
            escape(&self.href),
            escape(text)
        )
    }
}

/// Characters a query value may keep as they are, for readable links; `&`, `=`, `+`, `#` and
/// `%` are always encoded.
const QUERY_SAFE: &[u8] = b",():*!/@";

fn encode(text: &str, safe: &[u8]) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) || safe.contains(&byte) {
            out.push(byte as char);
        } else {
            write!(out, "%{byte:02X}").expect("writing to a String");
        }
    }
    out
}

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Backquoted spans of a message as `<code>`, everything escaped.
fn prose(text: &str) -> String {
    let mut out = String::new();
    for (i, part) in text.split('`').enumerate() {
        if i % 2 == 1 {
            write!(out, "<code>{}</code>", escape(part)).expect("writing to a String");
        } else {
            out.push_str(&escape(part));
        }
    }
    out
}

fn uptime(elapsed: Duration) -> String {
    let s = elapsed.as_secs();
    let (d, h, m) = (s / 86_400, s / 3_600 % 24, s / 60 % 60);
    match (d, h, m) {
        (0, 0, 0) => format!("{s} s"),
        (0, 0, m) => format!("{m} min"),
        (0, h, m) => format!("{h} h {m} min"),
        (d, h, _) => format!("{d} d {h} h"),
    }
}

fn header(html: &mut String, elapsed: Duration) {
    write!(
        html,
        "<header>\n<h1>freeports-backend <small>{version}</small></h1>\n<p>Up for {uptime} · \
         <a href=\"health\">health</a> · <a href=\"traceability\">traceability</a> · \
         <a href=\"openapi.json\">openapi.json</a> · <a href=\"data\">data index</a></p>\n\
         </header>\n<main>\n",
        version = env!("CARGO_PKG_VERSION"),
        uptime = uptime(elapsed),
    )
    .expect("writing to a String");
}

fn or_dash(value: Option<&str>) -> String {
    value.map_or_else(|| "—".to_owned(), escape)
}

fn run(html: &mut String, t: &Traceability) {
    html.push_str("<section id=\"run\">\n<h2>Run</h2>\n");
    if !t.recorded {
        html.push_str(
            "<p class=\"note\">No <code>run.json</code> in the output: what produced it is not \
             recorded, and every list of the input database counts as a target list.</p>\n",
        );
    }
    html.push_str("<dl>\n");
    let lists: Vec<String> = t
        .target_lists
        .iter()
        .map(|l| {
            let about: Vec<&str> = [l.institution.as_deref(), l.date.as_deref()]
                .into_iter()
                .flatten()
                .collect();
            if about.is_empty() {
                format!("<code>{}</code>", escape(&l.name))
            } else {
                format!(
                    "<code>{}</code> ({})",
                    escape(&l.name),
                    escape(&about.join(", "))
                )
            }
        })
        .collect();
    let mut row = |term: &str, value: String| {
        writeln!(html, "<dt>{term}</dt><dd>{value}</dd>").expect("writing to a String");
    };
    row("Target lists", lists.join(", "));
    row(
        "Market values",
        t.market_values.as_ref().map_or_else(
            || "—".to_owned(),
            |m| format!("{}, {}", escape(&m.currency), escape(&m.date)),
        ),
    );
    row(
        "Engine",
        t.engine.as_ref().map_or_else(
            || "—".to_owned(),
            |e| {
                let areas: String = e
                    .versions
                    .iter()
                    .map(|(area, version)| format!(", {} {}", escape(area), escape(version)))
                    .collect();
                format!(
                    "freeports {}{areas}{}",
                    escape(&e.version),
                    if e.modified { " (modified)" } else { "" }
                )
            },
        ),
    );
    row(
        "Format repository",
        t.formats_repo.as_ref().map_or_else(
            || "—".to_owned(),
            |r| {
                let name = [r.description.as_deref(), r.version.as_deref()]
                    .into_iter()
                    .flatten()
                    .map(escape)
                    .collect::<Vec<_>>()
                    .join(" ");
                let name = if name.is_empty() { "—".into() } else { name };
                let name = match &r.url {
                    Some(url) => format!("<a href=\"{}\">{name}</a>", escape(url)),
                    None => name,
                };
                if r.modified == Some(true) {
                    format!("{name} (modified)")
                } else {
                    name
                }
            },
        ),
    );
    let db = &t.input_db;
    let consistency = match db.consistency {
        Some("verified") => "the one the run used, verified by its files",
        Some(_) => "the one the run used by its declaration, not verified",
        None => "the run does not record which one it used",
    };
    row(
        "Input database",
        format!(
            "{} {} — {consistency}",
            or_dash(db.description.as_deref()),
            escape(&db.version)
        ),
    );
    row(
        "Output",
        if t.recorded {
            format!(
                "{} files identical to the ones the run wrote · <a href=\"data/output/run\">\
                 run.json</a>",
                t.outputs_verified.len()
            )
        } else {
            "not checked".to_owned()
        },
    );
    let signatures: Vec<String> = t
        .signatures
        .iter()
        .map(|s| {
            format!(
                "{} by {} &lt;{}&gt;{}",
                escape(&s.role),
                escape(&s.signer.name),
                escape(&s.signer.email),
                s.verdict
                    .as_deref()
                    .map_or_else(String::new, |v| format!(" ({})", escape(v)))
            )
        })
        .collect();
    row(
        "Signatures",
        if signatures.is_empty() {
            "—".to_owned()
        } else {
            format!(
                "{} <span class=\"note\">(as recorded, not verified by this node)</span>",
                signatures.join("; ")
            )
        },
    );
    let grants: Vec<String> = t
        .grants
        .iter()
        .map(|g| {
            let consistency = match g.consistency {
                Some("verified") if g.part == Part::Output => {
                    "those of the documents the run.json served carries"
                }
                Some("verified") => "the run's, verified by the files they cover",
                Some(_) => "the run's by their declared version, not verified",
                None => "not tied to a run",
            };
            format!(
                "<a href=\"grants/{part}\"><code>{part}</code></a>{version}: {grants} grants by \
                 {contributors} contributors, {not_holding} not holding, collected {at} — \
                 {consistency}",
                part = g.part,
                version = g
                    .version
                    .as_deref()
                    .map_or_else(String::new, |v| format!(" {}", escape(v))),
                grants = g.totals.grants,
                contributors = g.totals.contributors,
                not_holding = g.not_holding,
                at = escape(&g.collected_at),
            )
        })
        .collect();
    row(
        "Grants",
        if grants.is_empty() {
            "—".to_owned()
        } else {
            format!(
                "{} <span class=\"note\">(states and signatures as collected, not verified by \
                 this node)</span>",
                grants.join("; ")
            )
        },
    );
    row("Generated at", or_dash(t.generated_at.as_deref()));
    row("Output source", escape(&t.sources.output));
    row(
        "Additional source",
        t.sources
            .additional
            .as_deref()
            .map_or_else(|| "none".to_owned(), escape),
    );
    row("Input-db source", escape(&t.sources.input_db));
    let files: Vec<String> = t
        .additional_files
        .iter()
        .map(|(file, present)| {
            let class = if present == true { "yes" } else { "no" };
            format!(
                "<span class=\"{class}\"><code>{}</code></span>",
                escape(file)
            )
        })
        .collect();
    row("Additional files", files.join(" "));
    html.push_str("</dl>\n</section>\n");
}

fn warnings(html: &mut String, warnings: &[String]) {
    write!(
        html,
        "<section id=\"warnings\">\n<h2>Warnings ({})</h2>\n",
        warnings.len()
    )
    .expect("writing to a String");
    if warnings.is_empty() {
        html.push_str("<p>None: the data loaded without anything to report.</p>\n");
    } else {
        html.push_str("<ul>\n");
        for warning in warnings {
            writeln!(html, "<li>{}</li>", prose(warning)).expect("writing to a String");
        }
        html.push_str("</ul>\n");
    }
    html.push_str("</section>\n");
}

fn tables(html: &mut String, state: &AppState) {
    html.push_str(
        "<section id=\"tables\">\n<h2>Tables</h2>\n<div class=\"scroll\"><table>\n\
         <tr><th>Table</th><th class=\"n\">Rows</th><th class=\"n\">Columns</th><th>Source</th></tr>\n",
    );
    for ((class, name), table) in &state.dataset.tables {
        let link = Link::query(
            &format!("data/{}/{name}", class.segment()),
            &[("limit", "20")],
        );
        writeln!(
            html,
            "<tr><td><a href=\"{}\"><code>{}/{name}</code></a></td><td class=\"n\">{}</td>\
             <td class=\"n\">{}</td><td><code>{}</code></td></tr>",
            escape(&link.href),
            class.segment(),
            table.frame.height(),
            table.frame.width(),
            escape(&table.location),
        )
        .expect("writing to a String");
    }
    html.push_str("</table></div>\n</section>\n");
}

fn contract() -> &'static Value {
    static JSON: OnceLock<Value> = OnceLock::new();
    JSON.get_or_init(|| serde_json::to_value(openapi::document()).expect("the contract is JSON"))
}

fn endpoints(html: &mut String, examples: &Examples) {
    let doc = contract();
    html.push_str(
        "<section id=\"endpoints\">\n<h2>Endpoints</h2>\n<p>Every endpoint answers <code>GET</code> \
         (and <code>HEAD</code>), JSON unless stated otherwise. Errors are \
         <code>{\"error\": \"…\"}</code> with status 400, 404 or 503. The views take one \
         parameter, <code>lists=&lt;name&gt;,&lt;name&gt;,…</code>, which restricts \
         “listed” to the companies of those target lists",
    );
    if let Some(list) = &examples.list {
        write!(
            html,
            " ({})",
            Link::query("funds", &[("lists", list)]).html()
        )
        .expect("writing to a String");
    }
    html.push_str(
        "; to filter or sort, query the tables under <code>/data</code> (see the query \
         grammar below).</p>\n",
    );
    let mut shown = HashSet::new();
    envelope(html, doc, &mut shown);
    for (template, item) in doc["paths"].as_object().into_iter().flatten() {
        let operation = &item["get"];
        write!(
            html,
            "<article>\n<h3><code>{}</code></h3>\n<p>{}</p>\n",
            escape(template),
            prose(operation["summary"].as_str().unwrap_or_default())
        )
        .expect("writing to a String");
        match examples.link(template) {
            Ok(link) => writeln!(html, "<p class=\"try\">Try {}</p>", link.html()),
            Err(why) => writeln!(html, "<p class=\"note\">{}</p>", prose(&why)),
        }
        .expect("writing to a String");
        if let Some(schema) = element(doc, operation) {
            let mut rows = Vec::new();
            expand(doc, schema, &mut shown, &mut rows);
            if !rows.is_empty() {
                let what = match data_type(doc, operation) {
                    Some("array") => "Fields of one element of <code>data</code>",
                    Some(_) => "Fields of <code>data</code>",
                    None => "Fields",
                };
                writeln!(html, "<details><summary>{what}</summary>").expect("writing to a String");
                field_table(html, &rows);
                html.push_str("</details>\n");
            }
        }
        html.push_str("</article>\n");
    }
    html.push_str("</section>\n");
}

/// The fields every view answers around `data`, from the first view of the contract.
fn envelope(html: &mut String, doc: &Value, shown: &mut HashSet<String>) {
    let Some(schema) = doc["paths"]
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(_, item)| answer(doc, &item["get"]))
        // `/grants` also answers a `data`, without the envelope around it.
        .find(|s| s["properties"]["data"].is_object() && s["properties"]["coverage"].is_object())
    else {
        return;
    };
    let mut rows = Vec::new();
    let mut without_data = schema.clone();
    if let Some(properties) = without_data["properties"].as_object_mut() {
        properties.shift_remove("data");
    }
    fields(doc, &without_data, 0, shown, &mut rows);
    html.push_str("<p>Every view answers an object: <code>data</code>, and around it</p>\n");
    field_table(html, &rows);
}

fn field_table(html: &mut String, rows: &[Row]) {
    html.push_str(
        "<div class=\"scroll\"><table class=\"fields\">\n\
         <tr><th>Field</th><th>Type</th><th>Meaning</th></tr>\n",
    );
    for row in rows {
        writeln!(
            html,
            "<tr><td class=\"d{}\"><code>{}</code></td><td>{}</td><td>{}</td></tr>",
            row.depth.min(3),
            escape(&row.name),
            escape(&row.kind),
            prose(&row.description)
        )
        .expect("writing to a String");
    }
    html.push_str("</table></div>\n");
}

fn resolve<'a>(doc: &'a Value, schema: &'a Value) -> &'a Value {
    match schema["$ref"].as_str() {
        Some(reference) => {
            let name = reference.rsplit('/').next().unwrap_or_default();
            &doc["components"]["schemas"][name]
        }
        None => schema,
    }
}

fn answer<'a>(doc: &'a Value, operation: &'a Value) -> Option<&'a Value> {
    let schema = &operation["responses"]["200"]["content"]["application/json"]["schema"];
    (!schema.is_null()).then(|| resolve(doc, schema))
}

/// For a view, the type of its `data`: `array` or `object`.
fn data_type<'a>(doc: &'a Value, operation: &'a Value) -> Option<&'a str> {
    let data = answer(doc, operation)?["properties"].get("data")?;
    Some(resolve(doc, data)["type"].as_str().unwrap_or("object"))
}

/// The schema of what the page documents for an operation, unresolved so that its name shows:
/// one element of `data` for a view, the whole answer otherwise.
fn element<'a>(doc: &'a Value, operation: &'a Value) -> Option<&'a Value> {
    let raw = &operation["responses"]["200"]["content"]["application/json"]["schema"];
    if raw.is_null() {
        return None;
    }
    let node = match resolve(doc, raw)["properties"].get("data") {
        Some(data) => data,
        None => raw,
    };
    Some(match resolve(doc, node)["type"].as_str() {
        Some("array") => &resolve(doc, node)["items"],
        _ => node,
    })
}

/// The fields of `node`, or one row naming it when the page has already shown them.
fn expand(doc: &Value, node: &Value, shown: &mut HashSet<String>, rows: &mut Vec<Row>) {
    match reference_name(node) {
        Some(name) if shown.contains(name) => rows.push(Row {
            name: "…".into(),
            kind: name.into(),
            description: format!("every field of `{name}`, as above"),
            depth: 0,
        }),
        Some(name) => {
            shown.insert(name.to_owned());
            fields(doc, resolve(doc, node), 0, shown, rows);
        }
        None => fields(doc, node, 0, shown, rows),
    }
}

struct Row {
    name: String,
    kind: String,
    description: String,
    depth: usize,
}

fn reference_name(schema: &Value) -> Option<&str> {
    schema["$ref"].as_str().and_then(|r| r.rsplit('/').next())
}

/// `oneOf: [{type: null}, X]`, the form utoipa gives an optional object, as `(X, true)`.
fn nullable(schema: &Value) -> (&Value, bool) {
    match schema["oneOf"].as_array().map(Vec::as_slice) {
        Some([null, other]) if null["type"] == "null" => (other, true),
        _ => (schema, false),
    }
}

/// The type of a schema in words: `integer`, `string or null`, `array of FundView`, …
fn kind(schema: &Value) -> String {
    if let (inner, true) = nullable(schema) {
        return format!("{} or null", kind(inner));
    }
    if let Some(name) = reference_name(schema) {
        return name.to_owned();
    }
    let types: Vec<&str> = match &schema["type"] {
        Value::String(t) => vec![t.as_str()],
        Value::Array(ts) => ts.iter().filter_map(Value::as_str).collect(),
        _ => vec![],
    };
    let nullable = types.contains(&"null");
    let base = match types.iter().find(|t| **t != "null") {
        Some(&"array") => format!("array of {}", kind(&schema["items"])),
        Some(&"object") if schema["additionalProperties"]["properties"].is_object() => {
            "object of objects (below)".into()
        }
        Some(&"object") if schema["additionalProperties"].is_object() => {
            format!("object of {}", kind(&schema["additionalProperties"]))
        }
        Some(&"object") if schema["properties"].is_object() => "object (below)".into(),
        Some(other) => (*other).to_owned(),
        None if schema["allOf"].is_array() => "object (below)".into(),
        None => "any".into(),
    };
    if nullable {
        format!("{base} or null")
    } else {
        base
    }
}

/// The fields of `schema`, nested ones indented. A named schema is expanded the first time the
/// page meets it; afterwards its name is enough.
fn fields(
    doc: &Value,
    schema: &Value,
    depth: usize,
    shown: &mut HashSet<String>,
    rows: &mut Vec<Row>,
) {
    if let Some(parts) = schema["allOf"].as_array() {
        for part in parts {
            match reference_name(part) {
                Some(name) if shown.contains(name) => rows.push(Row {
                    name: "…".into(),
                    kind: name.into(),
                    description: format!("every field of `{name}`, as above"),
                    depth,
                }),
                Some(name) => {
                    shown.insert(name.to_owned());
                    fields(doc, resolve(doc, part), depth, shown, rows);
                }
                None => fields(doc, part, depth, shown, rows),
            }
        }
        return;
    }
    for (name, property) in schema["properties"].as_object().into_iter().flatten() {
        let description = property["description"]
            .as_str()
            .or_else(|| nullable(property).0["description"].as_str());
        rows.push(Row {
            name: name.clone(),
            kind: kind(property),
            description: description.unwrap_or_default().replace('\n', " "),
            depth,
        });
        nested(doc, property, depth + 1, shown, rows);
    }
}

/// The fields of what a property holds, if it is an object: directly, in an array, or as the
/// values of a map.
fn nested(
    doc: &Value,
    property: &Value,
    depth: usize,
    shown: &mut HashSet<String>,
    rows: &mut Vec<Row>,
) {
    let (property, _) = nullable(property);
    let inner = if property["items"].is_object() {
        &property["items"]
    } else if property["additionalProperties"].is_object() {
        &property["additionalProperties"]
    } else {
        property
    };
    match reference_name(inner) {
        Some(name) if shown.contains(name) => {}
        Some(name) => {
            shown.insert(name.to_owned());
            fields(doc, resolve(doc, inner), depth, shown, rows);
        }
        None if inner["properties"].is_object() || inner["allOf"].is_array() => {
            fields(doc, inner, depth, shown, rows);
        }
        None => {}
    }
}

fn grammar(html: &mut String, examples: &Examples) {
    html.push_str(GRAMMAR);
    html.push_str("<h3>Examples on this node</h3>\n<ul class=\"examples\">\n");
    for (purpose, link) in examples.queries() {
        writeln!(html, "<li>{}<br>{}</li>", prose(&purpose), link.html())
            .expect("writing to a String");
    }
    html.push_str("</ul>\n</section>\n");
}

const HEAD: &str = r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>freeports-backend</title>
<style>
:root { --bg: #fdfdfc; --fg: #1d1f21; --muted: #5f6368; --line: #e1e3e6; --accent: #1a5fb4;
  --code: #f2f3f5; --yes: #1e7b34; --no: #a8341c; }
@media (prefers-color-scheme: dark) {
  :root { --bg: #16181b; --fg: #e4e6e8; --muted: #9aa0a6; --line: #2e3238; --accent: #78aeed;
    --code: #23262b; --yes: #6fcf87; --no: #f0866b; }
}
* { box-sizing: border-box; }
body { margin: 0; background: var(--bg); color: var(--fg);
  font: 15px/1.55 system-ui, -apple-system, "Segoe UI", sans-serif; }
header, main { max-width: 64rem; margin: 0 auto; padding: 0 16px; }
header { padding-top: 1.5rem; border-bottom: 1px solid var(--line); }
h1 { margin: 0 0 .25rem; font-size: 1.6rem; }
h1 small { color: var(--muted); font-weight: normal; font-size: 1rem; }
h2 { margin: 2rem 0 .75rem; font-size: 1.25rem; border-bottom: 1px solid var(--line); }
h3 { margin: 1.25rem 0 .25rem; font-size: 1rem; }
a { color: var(--accent); }
code { background: var(--code); padding: 0 .25em; border-radius: 3px; font-size: .9em;
  overflow-wrap: anywhere; }
dl { display: grid; grid-template-columns: max-content 1fr; gap: .25rem 1rem; }
dt { color: var(--muted); }
dd { margin: 0; overflow-wrap: anywhere; }
@media (max-width: 40rem) { dl { grid-template-columns: 1fr; } dd { margin-bottom: .5rem; } }
.scroll { overflow-x: auto; }
table { border-collapse: collapse; width: 100%; font-size: .9rem; }
th, td { text-align: left; padding: .3rem .5rem; border-bottom: 1px solid var(--line);
  vertical-align: top; }
th { color: var(--muted); font-weight: 600; }
td.n, th.n { text-align: right; font-variant-numeric: tabular-nums; }
td.d1 { padding-left: 1.5rem; } td.d2 { padding-left: 2.5rem; } td.d3 { padding-left: 3.5rem; }
.yes code { color: var(--yes); } .no code { color: var(--no); text-decoration: line-through; }
.note { color: var(--muted); font-style: italic; }
.try { margin: .25rem 0; }
details { margin: .25rem 0 .75rem; } summary { cursor: pointer; color: var(--muted); }
article { border-bottom: 1px dashed var(--line); padding-bottom: .5rem; }
ul.examples li { margin-bottom: .5rem; }
</style>
</head>
<body>
"#;

const GRAMMAR: &str = r#"<section id="grammar">
<h2>Query grammar</h2>
<p>The tables under <code>/data</code> take
<a href="https://postgrest.org/en/stable/references/api/tables_views.html">PostgREST</a>'s
grammar, plus <code>join</code>. Spaces in column names are written as such; a client encodes
them as <code>%20</code>.</p>
<div class="scroll"><table>
<tr><th>Parameter</th><th>Form</th></tr>
<tr><td><em>any column</em></td><td><code>&lt;column&gt;=[not.]&lt;op&gt;.&lt;value&gt;</code>, all ANDed; <code>op</code>: <code>eq</code>, <code>neq</code>, <code>gt</code>, <code>gte</code>, <code>lt</code>, <code>lte</code>, <code>like</code>, <code>ilike</code> (<code>*</code> matches any text, the whole value must match), <code>in.(a,"b,c")</code>, <code>is.null</code></td></tr>
<tr><td><code>select</code></td><td><code>[&lt;alias&gt;:]&lt;column&gt;</code> or <code>[&lt;alias&gt;:][&lt;column&gt;.]&lt;fn&gt;()</code>, comma-separated; <code>fn</code>: <code>sum</code>, <code>avg</code>, <code>min</code>, <code>max</code>, <code>count</code>; the plain columns beside an aggregate are the groups</td></tr>
<tr><td><code>order</code></td><td><code>&lt;column&gt;[.asc|.desc][.nullsfirst|.nullslast]</code>, comma-separated; empty cells last ascending, first descending</td></tr>
<tr><td><code>limit</code>, <code>offset</code></td><td>whole numbers; <code>Content-Range</code> gives the total</td></tr>
<tr><td><code>join</code></td><td><code>&lt;class&gt;/&lt;table&gt;:&lt;left column&gt;=&lt;right column&gt;</code>, repeatable; a clashing column becomes <code>&lt;table&gt;.&lt;name&gt;</code></td></tr>
<tr><td><code>join_how</code></td><td><code>inner</code> (default) or <code>left</code></td></tr>
</table></div>
<p>Order of application: join → filters → select → order → offset/limit. An empty cell matches
no comparison; only <code>is.null</code> finds it. With <code>Accept: text/csv</code> the answer
is CSV.</p>
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encoding_keeps_the_grammar_readable_and_escapes_the_rest() {
        assert_eq!(encode("Fund ID", QUERY_SAFE), "Fund%20ID");
        assert_eq!(
            encode("Fund ID,total:Market value.sum()", QUERY_SAFE),
            "Fund%20ID,total:Market%20value.sum()"
        );
        assert_eq!(encode("a&b=c+d#e%", QUERY_SAFE), "a%26b%3Dc%2Bd%23e%25");
        assert_eq!(encode("Bank/X", b""), "Bank%2FX");
        assert_eq!(encode("Société", b""), "Soci%C3%A9t%C3%A9");
    }

    #[test]
    fn escaping() {
        assert_eq!(
            escape(r#"<a href="x">&'"#),
            "&lt;a href=&quot;x&quot;&gt;&amp;&#39;"
        );
        assert_eq!(prose("`a<b` is <c>"), "<code>a&lt;b</code> is &lt;c&gt;");
    }

    #[test]
    fn uptime_in_words() {
        assert_eq!(uptime(Duration::from_secs(42)), "42 s");
        assert_eq!(uptime(Duration::from_secs(5 * 60 + 3)), "5 min");
        assert_eq!(
            uptime(Duration::from_secs(3 * 3600 + 12 * 60)),
            "3 h 12 min"
        );
        assert_eq!(
            uptime(Duration::from_secs(2 * 86_400 + 5 * 3600)),
            "2 d 5 h"
        );
    }

    #[test]
    fn query_links_encode_the_href_and_show_the_text() {
        let link = Link::query("data/output/investments", &[("Fund ID", "eq.4")]);
        assert_eq!(link.href, "data/output/investments?Fund%20ID=eq.4");
        assert_eq!(link.text, "/data/output/investments?Fund ID=eq.4");
        assert!(link.html().contains("Fund%20ID=eq.4"));
    }

    #[test]
    fn kinds_in_words() {
        let k = |v: serde_json::Value| kind(&v);
        assert_eq!(k(serde_json::json!({"type": "integer"})), "integer");
        assert_eq!(
            k(serde_json::json!({"type": ["string", "null"]})),
            "string or null"
        );
        assert_eq!(
            k(
                serde_json::json!({"type": "array", "items": {"$ref": "#/components/schemas/FundView"}})
            ),
            "array of FundView"
        );
        assert_eq!(
            k(serde_json::json!({"type": "object", "additionalProperties": {"type": "boolean"}})),
            "object of boolean"
        );
    }
}
