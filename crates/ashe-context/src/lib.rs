//! The source a reader needs around one declaration, within a byte budget
//! (AI-3, delivery 3b; `docs/AI_NATIVE_AI3_DESIGN.md`).
//!
//! `ashe-query` states what a declaration names and who uses it. This crate
//! only orders those declarations, takes their text from the analyzed sources
//! and measures it. It parses, resolves and types nothing, and uses no model.

use std::collections::{BTreeMap, BTreeSet};

pub use ashe_ast::{Span, Visibility};
use ashe_query::{
    DeclarationQuery, Declared, Facts, Kind, Neighborhood, Origin, QueryError, Snapshot, User,
};

/// What a [`Snapshot`] must record for [`select`].
pub const FACTS: Facts = Facts {
    types: false,
    references: true,
    bindings: false,
};

/// Why a declaration is in the answer. Items are taken in this order.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Tier {
    /// The declaration asked about.
    Target,
    /// A type or protocol the target names.
    Type,
    /// A function the target calls or names.
    Callee,
    /// A declaration of the root package that uses the target.
    User,
}

impl Tier {
    /// The number the design and the response use.
    pub fn number(self) -> u8 {
        match self {
            Self::Target => 0,
            Self::Type => 1,
            Self::Callee => 2,
            Self::User => 3,
        }
    }
}

/// What the text of an item is.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Form {
    /// Exactly the declaration's range of the analyzed file. Comments inside it
    /// stay; comments, visibility and attributes before it are not part of it.
    Source,
    /// The signature `ashe symbols` renders from the syntax tree.
    Signature,
}

impl Form {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Source => "source",
            Self::Signature => "signature",
        }
    }
}

/// One included declaration.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Item {
    pub id: String,
    pub tier: Tier,
    pub form: Form,
    pub text: String,
    pub file: String,
    /// The declaration's bytes in `file`, whatever the form.
    pub range: Span,
    pub origin: Origin,
    /// `None` for foreign functions.
    pub visibility: Option<Visibility>,
    /// Where it names the target, as ranges of `file`.
    pub uses: Vec<Span>,
}

/// A declaration the budget left out.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Omitted {
    pub id: String,
    pub tier: Tier,
    /// The UTF-8 bytes its text would have taken.
    pub bytes: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Context {
    pub target: String,
    /// The UTF-8 bytes of the included texts; never over the budget.
    pub used: usize,
    pub items: Vec<Item>,
    /// Not empty exactly when the answer is truncated.
    pub omitted: Vec<Omitted>,
    /// `(file, sha256)` of every file of an item.
    pub files: Vec<(String, String)>,
}

pub enum ContextError {
    Query(QueryError),
    /// The target alone takes `needed` bytes.
    BudgetTooSmall {
        needed: usize,
    },
}

/// The context of one declaration within `budget` UTF-8 bytes of source text.
///
/// Items are a prefix of one order, `(tier, package, module, file, start)`, so
/// a larger budget only adds items. Nothing is cut in the middle.
pub fn select(
    snapshot: &Snapshot,
    query: &DeclarationQuery,
    budget: usize,
) -> Result<Context, ContextError> {
    let around = snapshot.neighborhood(query).map_err(ContextError::Query)?;
    let mut candidates = candidates(snapshot, around);
    let target = candidates.remove(0);
    if target.text.len() > budget {
        return Err(ContextError::BudgetTooSmall {
            needed: target.text.len(),
        });
    }
    let id = target.id.clone();
    let mut used = target.text.len();
    let mut items = vec![target];
    let mut omitted = Vec::new();
    for item in candidates {
        // After the first that does not fit, everything is left out.
        if omitted.is_empty() && item.text.len() <= budget - used {
            used += item.text.len();
            items.push(item);
        } else {
            omitted.push(Omitted {
                bytes: item.text.len(),
                id: item.id,
                tier: item.tier,
            });
        }
    }
    let files = items
        .iter()
        .map(|item| item.file.as_str())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .map(|file| {
            let digest = snapshot.digest(file).expect("an item's file was loaded");
            (file.to_owned(), digest)
        })
        .collect();
    Ok(Context {
        target: id,
        used,
        items,
        omitted,
        files,
    })
}

/// Every candidate once, at its lowest tier, in order. The target comes first.
fn candidates(snapshot: &Snapshot, around: Neighborhood) -> Vec<Item> {
    let target = around.target.record.id.canonical();
    let mut found = vec![(Tier::Target, around.target, Vec::new())];
    let mut users: BTreeMap<String, User> = around
        .users
        .into_iter()
        .map(|user| (user.declared.record.id.canonical(), user))
        .collect();
    for declared in around.names {
        let tier = match declared.record.id.kind {
            Kind::Function | Kind::ForeignFunction => Tier::Callee,
            Kind::Struct | Kind::Enum | Kind::TypeAlias | Kind::Protocol => Tier::Type,
        };
        // One it names may also use it: listed once, with its places of use.
        let uses = users
            .remove(&declared.record.id.canonical())
            .map(|user| user.uses)
            .unwrap_or_default();
        found.push((tier, declared, uses));
    }
    found.extend(
        users
            .into_values()
            .map(|user| (Tier::User, user.declared, user.uses)),
    );
    found.sort_by_cached_key(|(tier, declared, _)| {
        let record = &declared.record;
        (
            *tier,
            record.id.package.clone(),
            record.id.module_text(),
            record.file.clone(),
            record.range.start,
        )
    });
    debug_assert_eq!(found[0].1.record.id.canonical(), target);
    found
        .into_iter()
        .map(|(tier, declared, uses)| item(snapshot, tier, declared, uses))
        .collect()
}

fn item(snapshot: &Snapshot, tier: Tier, declared: Declared, uses: Vec<Span>) -> Item {
    let Declared { record, origin } = declared;
    // Functions are shown by their signature where the body is not what was
    // asked for, and always when generated, as that body is a placeholder.
    // Types have no signature and are shown whole.
    let brief = tier != Tier::Target || origin == Origin::Generated;
    let (form, text) = match record.signature.filter(|_| brief) {
        Some(signature) => (Form::Signature, signature),
        None => {
            let text = snapshot
                .text(&record.file, record.range)
                .expect("a declaration's range lies in its file");
            (Form::Source, text.to_owned())
        }
    };
    Item {
        id: record.id.canonical(),
        tier,
        form,
        text,
        file: record.file,
        range: record.range,
        origin,
        visibility: record.visibility,
        uses,
    }
}
