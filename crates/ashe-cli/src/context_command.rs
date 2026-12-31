//! `ashe context --format json <root> (--symbol <id> | --file <path> --offset
//! <byte>) --budget <bytes>`: the source around one declaration (AI-3). The
//! selection lives in `ashe-context`; this module parses arguments and renders
//! the JSON schema.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use ashe_context::{Context, ContextError, FACTS, Item, select};
use ashe_query::{DeclarationQuery, QueryError, Snapshot, visibility_text};
use serde_json::{Value, json};

use crate::response::{self, Format, RESPONSE_UNIT, fill, pretty};
use crate::{diagnostics, module_loader, report_external_error, report_json, usage_error};

const COMMAND: &str = "context";

struct Request {
    root: PathBuf,
    query: DeclarationQuery,
    budget: usize,
    format: Format,
    max_response: Option<usize>,
}

pub(crate) fn run(arguments: &[OsString]) -> ExitCode {
    let Some(request) = parse(arguments) else {
        return usage_error();
    };
    if !request.root.join("Package.ashe").is_file() {
        return usage_error();
    }
    let answer = Snapshot::load(
        &request.root,
        &module_loader::discover_generated_modules,
        FACTS,
    )
    .map_err(ContextError::Query)
    .and_then(|snapshot| select(&snapshot, &request.query, request.budget));
    match answer {
        Ok(context) => match respond(&context, &request) {
            Ok(text) => {
                response::print(&text);
                ExitCode::SUCCESS
            }
            Err(needed) => {
                report_external_error(
                    &request.root,
                    COMMAND,
                    true,
                    "context.response_budget_too_small",
                    format!(
                        "the smallest response takes {needed} bytes and `--max-response` is {}",
                        request.max_response.unwrap_or_default()
                    ),
                );
                ExitCode::FAILURE
            }
        },
        Err(ContextError::BudgetTooSmall { needed }) => {
            report_external_error(
                &request.root,
                COMMAND,
                true,
                "context.budget_too_small",
                format!(
                    "the target alone takes {needed} bytes of source and `--budget` is {}",
                    request.budget
                ),
            );
            ExitCode::FAILURE
        }
        Err(ContextError::Query(error)) => {
            report(&request.root, error);
            ExitCode::FAILURE
        }
    }
}

fn report(root: &Path, error: QueryError) {
    let external = |code, message| report_external_error(root, COMMAND, true, code, message);
    match error {
        QueryError::Load(error) => module_loader::report_load_error(error, COMMAND, true),
        QueryError::Semantic { errors, files } => {
            report_json(COMMAND, diagnostics::semantics_from_files(&errors, &files));
        }
        QueryError::UnknownSymbol(id) => external(
            "query.unknown_symbol",
            format!("no declaration has the id `{id}`"),
        ),
        QueryError::UnknownFile(file) => external(
            "query.unknown_file",
            format!("`{file}` is not a source file of the package"),
        ),
        QueryError::NotTopLevel(id) => external(
            "context.unsupported_target",
            format!("`{id}` is not a top-level declaration"),
        ),
        QueryError::NoDeclarationAtPosition { file, offset } => external(
            "context.no_declaration_at_position",
            format!("no declaration holds byte {offset} of `{file}`"),
        ),
        QueryError::NoSymbolAtPosition { .. }
        | QueryError::AmbiguousPosition { .. }
        | QueryError::NoTypeAtPosition { .. }
        | QueryError::NotRecorded(_) => {
            unreachable!("`context` asks for a declaration, and records what it asks")
        }
    }
}

/// `--format json`, the root, one selector and `--budget`, in any order.
fn parse(arguments: &[OsString]) -> Option<Request> {
    let (mut root, mut format, mut symbol) = (None, None, None);
    let (mut file, mut offset, mut budget) = (None, None, None);
    let mut max_response = None;
    let mut rest = arguments.iter();
    while let Some(argument) = rest.next() {
        let slot = match argument.to_str() {
            Some("--format") => &mut format,
            Some("--symbol") => &mut symbol,
            Some("--file") => &mut file,
            Some("--offset") => &mut offset,
            Some("--budget") => &mut budget,
            Some("--max-response") => &mut max_response,
            Some(flag) if flag.starts_with("--") => return None,
            _ if root.is_none() => {
                root = Some(PathBuf::from(argument));
                continue;
            }
            _ => return None,
        };
        if slot.replace(rest.next()?.to_str()?.to_owned()).is_some() {
            return None;
        }
    }
    let format = Format::parse(format.as_deref()?)?;
    let max_response = match max_response {
        Some(bytes) => Some(bytes.parse().ok()?),
        None => None,
    };
    let query = match (symbol, file, offset) {
        (Some(id), None, None) => DeclarationQuery::Symbol(id),
        (None, Some(file), Some(offset)) => DeclarationQuery::Position {
            file,
            offset: offset.parse().ok()?,
        },
        _ => return None,
    };
    Some(Request {
        root: root?,
        query,
        budget: budget?.parse().ok()?,
        format,
        max_response,
    })
}

/// What one response holds: the whole selection, or its start under
/// `--max-response`.
struct View<'a> {
    context: &'a Context,
    budget: usize,
    /// Items returned; the rest of the selected ones count as omitted.
    items: usize,
    /// Omitted declarations named; `omittedCount` counts them all.
    listed: usize,
    max_response: Option<usize>,
}

impl View<'_> {
    fn omitted_count(&self) -> usize {
        self.context.items.len() - self.items + self.context.omitted.len()
    }

    fn render(&self) -> String {
        let context = self.context;
        let items = &context.items[..self.items];
        let used: usize = items.iter().map(|item| item.text.len()).sum();
        let mut document = json!({
            "schemaVersion": 1,
            "command": COMMAND,
            "success": true,
            "budget": { "unit": "utf8CodeBytes", "limit": self.budget, "used": used },
            "target": context.target,
            "truncated": self.omitted_count() > 0,
            "items": [],
            "omitted": [],
            "files": context
                .files
                .iter()
                .filter(|(file, _)| items.iter().any(|item| item.file == *file))
                .map(|(file, sha256)| json!({ "file": file, "sha256": sha256 }))
                .collect::<Vec<_>>(),
        });
        if let Some(limit) = self.max_response {
            document["responseBudget"] = json!({ "unit": RESPONSE_UNIT, "limit": limit });
            document["omittedCount"] = self.omitted_count().into();
        }
        let out = fill(
            &pretty(&document),
            "items",
            items.iter().map(|item| pretty(&item_value(item))),
        );
        let dropped = context.items[self.items..]
            .iter()
            .map(|item| (&item.id, item.tier, item.text.len()));
        let left_out = context
            .omitted
            .iter()
            .map(|omitted| (&omitted.id, omitted.tier, omitted.bytes));
        fill(
            &out,
            "omitted",
            dropped
                .chain(left_out)
                .take(self.listed)
                .map(|(id, tier, bytes)| {
                    pretty(&json!({ "id": id, "tier": tier.number(), "bytes": bytes }))
                }),
        )
    }
}

fn item_value(item: &Item) -> Value {
    let range = |span: &ashe_context::Span| json!({ "start": span.start, "end": span.end });
    json!({
        "id": item.id,
        "tier": item.tier.number(),
        "form": item.form.as_str(),
        "text": item.text,
        "file": item.file,
        "range": range(&item.range),
        "origin": item.origin.as_str(),
        "visibility": item.visibility.map(visibility_text),
        "uses": item.uses.iter().map(range).collect::<Vec<_>>(),
    })
}

/// The response, or the bytes the smallest one needs.
fn respond(context: &Context, request: &Request) -> Result<String, usize> {
    let view = |items, listed, max_response| View {
        context,
        budget: request.budget,
        items,
        listed,
        max_response,
    };
    let format = request.format;
    let render = |items, listed, limit| format.apply(view(items, listed, limit).render());
    let all = context.items.len();
    let Some(limit) = request.max_response else {
        return Ok(render(all, context.omitted.len(), None));
    };
    // Items first, then as many of the omitted ids as still fit.
    let Some(items) = response::largest_fitting(1, all, limit, |n| render(n, 0, Some(limit)))
    else {
        return Err(response::needed(|limit| render(1, 0, Some(limit))));
    };
    let count = view(items, 0, None).omitted_count();
    let listed = response::largest_fitting(0, count, limit, |n| render(items, n, Some(limit)))
        .expect("none listed fits");
    Ok(render(items, listed, Some(limit)))
}
