//! Reference and rename answers of the language server.
//!
//! Both read the sites that `semaprax references` reports. A rename edits the
//! sites that have the declared name, builds the result and compares every site
//! before and after, so no use is moved, lost or captured.
use super::{callables, invalid, inventory, locals, members, nominal};
use super::{Inventory, Result, Selector, Site};
use crate::diagnostic::Diagnostic;
use crate::editor_sites::reference::{local_sites, LocalSite};
use crate::hir;
use crate::lexer::TokenKind;
use crate::project::{candidate, ProjectRevision};
use std::collections::BTreeMap;
use std::ops::Range;
use std::path::Path;
use std::sync::Arc;

const MAX_NAME: usize = 128;
/// The name of a file that is checked alone.
const FILE: &str = "editor.spx";

/// One name of a declaration in a listed source.
pub struct Place {
    pub path: String,
    pub range: Range<usize>,
    /// The declaration itself or the alias of an import.
    pub declares: bool,
}

/// The edits of a rename. `path` has the complete new text of a source and the
/// replacements that lead to it, in source order.
pub struct RenamedSource {
    pub path: String,
    pub text: String,
    pub edits: Vec<(Range<usize>, String)>,
}

struct Selected<'a> {
    sites: Vec<Site<'a>>,
    /// The site at the position.
    at: usize,
}

impl<'a> Selected<'a> {
    fn site(&self) -> &Site<'a> {
        &self.sites[self.at]
    }

    fn named(&self) -> impl Iterator<Item = &Site<'a>> {
        let target = &self.site().target;
        self.sites
            .iter()
            .filter(move |site| site.target == *target && !quoted(site))
    }
}

/// A persistent ID selects its declaration but is not one of its names.
fn quoted(site: &Site) -> bool {
    matches!(
        site.kind,
        "declaration_id" | "import_id" | "law_subject" | "agent_id"
    )
}

fn text<'a>(site: &Site<'a>) -> &'a str {
    &site.source.source()[site.span.start..site.span.end]
}

fn listed(revision: &ProjectRevision, path: &str) -> bool {
    revision.manifest().sources().iter().any(|own| own == path)
}

fn functions(revision: &ProjectRevision) -> Option<Vec<Site<'_>>> {
    inventory(revision).map(|Inventory { sites, .. }| sites)
}

/// The site around `offset`, or the one that ends there.
fn select<'a>(revision: &'a ProjectRevision, path: &str, offset: usize) -> Result<Selected<'a>> {
    let find = |sites: &[Site]| {
        let near = |site: &Site| {
            site.source.path() == path && (site.span.start..=site.span.end).contains(&offset)
        };
        let inside = sites
            .iter()
            .position(|site| near(site) && offset < site.span.end);
        inside.or_else(|| sites.iter().position(near))
    };
    let functions = functions(revision);
    let complete = functions.is_some();
    if let Some(sites) = functions {
        if let Some(at) = find(&sites) {
            return Ok(Selected { sites, at });
        }
    }
    let selector = Selector::At {
        path: path.to_owned(),
        offset,
    };
    let sites = nominal::sites(revision, &selector)?;
    match find(&sites) {
        Some(at) => Ok(Selected { sites, at }),
        None => Err(invalid(super::missing(&selector, complete))),
    }
}

/// The source and the sites of the parameter or local name at a position.
fn local<'a>(
    revision: &'a ProjectRevision,
    path: &str,
    offset: usize,
) -> Option<(&'a str, Vec<LocalSite>)> {
    let source = revision.sources().iter().find(|source| {
        source.path() == path
            && listed(revision, path)
            && source.source_graph_schema() != members::LAW_SCHEMA
    })?;
    Some((source.source(), locals_of(source.source(), path, offset)?))
}

fn locals_of(source: &str, path: &str, offset: usize) -> Option<Vec<LocalSite>> {
    let (program, tokens) = crate::parse_with_tokens(source, Path::new(path)).ok()?;
    local_sites(&program, &tokens, offset)
}

/// The site of a local name at the position. `self` has a fixed name.
fn local_name(source: &str, sites: &[LocalSite], offset: usize) -> Result<Range<usize>> {
    let site = sites
        .iter()
        .find(|site| (site.start..=site.end).contains(&offset))
        .ok_or_else(|| invalid("this local name has no position"))?;
    match &source[site.start..site.end] {
        "self" => Err(invalid("`self` cannot be renamed")),
        _ => Ok(site.start..site.end),
    }
}

/// `{ name }` is a field and a local value; only the local value is renamed.
fn local_edits(source: &str, sites: &[LocalSite], name: &str) -> Vec<(Range<usize>, String)> {
    let edits = sites.iter().map(|site| {
        let new = match site.shorthand {
            true => format!("{}: {name}", &source[site.start..site.end]),
            false => name.to_owned(),
        };
        (site.start..site.end, new)
    });
    edits.collect()
}

fn check_name(name: &str) -> Result<()> {
    let word = name.len() <= MAX_NAME
        && crate::lexer::lex(name, "name").is_ok_and(|tokens| {
            matches!(tokens.as_slice(), [first, end]
                if matches!(&first.kind, TokenKind::Ident(word) if word == name)
                    && end.kind == TokenKind::Eof)
        });
    if word && name != "self" {
        return Ok(());
    }
    Err(invalid(
        "a new name must be one identifier of at most 128 bytes and no keyword",
    ))
}

/// The places of a parameter or local name in a file outside a Project. The
/// first one declares it.
pub fn file_local(source: &str, offset: usize) -> Option<Vec<Range<usize>>> {
    let sites = locals_of(source, FILE, offset)?;
    Some(sites.iter().map(|site| site.start..site.end).collect())
}

/// Rename a parameter or local name in a file outside a Project. The result is
/// checked, and every expression must refer to what it did before. `None` when
/// the position has no such name.
pub fn rename_file_local(
    source: &str,
    offset: usize,
    name: &str,
) -> Option<Result<Vec<(Range<usize>, String)>>> {
    let sites = locals_of(source, FILE, offset)?;
    Some(rename_local_text(source, &sites, offset, name))
}

fn rename_local_text(
    source: &str,
    sites: &[LocalSite],
    offset: usize,
    name: &str,
) -> Result<Vec<(Range<usize>, String)>> {
    check_name(name)?;
    let old = local_name(source, sites, offset)?;
    if &source[old] == name {
        return Ok(Vec::new());
    }
    let edits = local_edits(source, sites, name);
    let resolve = |text: &str| hir::resolve(&crate::check(text, FILE)?);
    let before = resolve(source)?;
    let after = resolve(&edited_text(source, &edits))?;
    if locals::of_program(&before) != locals::of_program(&after) {
        return Err(differs());
    }
    Ok(edits)
}

/// Every name of the function, type, member or local value at a position,
/// declarations and uses, in the sources that the manifest lists.
pub fn places(revision: &ProjectRevision, path: &str, offset: usize) -> Result<Vec<Place>> {
    if let Some((_, sites)) = local(revision, path, offset) {
        let places = sites.iter().enumerate().map(|(index, site)| Place {
            path: path.to_owned(),
            range: site.start..site.end,
            declares: index == 0,
        });
        return Ok(places.collect());
    }
    let selected = select(revision, path, offset)?;
    let places = selected
        .named()
        .filter(|site| listed(revision, site.source.path()))
        .map(|site| Place {
            path: site.source.path().to_owned(),
            range: site.span.start..site.span.end,
            declares: matches!(site.kind, "declaration" | "alias"),
        });
    Ok(places.collect())
}

/// The sites that a rename at the selected one edits.
fn edited<'s, 'a>(
    revision: &ProjectRevision,
    selected: &'s Selected<'a>,
) -> Result<Vec<&'s Site<'a>>> {
    let site = selected.site();
    if quoted(site) {
        return Err(invalid(
            "a persistent ID is no name; place the cursor on the name of the declaration",
        ));
    }
    let declaration = selected
        .named()
        .find(|site| site.kind == "declaration")
        .ok_or_else(|| invalid("the declaration of this name has no position"))?;
    let (old, declared) = (text(site), text(declaration));
    let is_function = revision
        .semantic
        .image_modules()
        .iter()
        .flat_map(callables)
        .any(|function| function.id == site.target);
    if is_function && declared == "main" {
        return Err(invalid("the entry function `main` cannot be renamed"));
    }
    let own = listed(revision, declaration.source.path());
    if own && old == declared {
        let everywhere = selected
            .named()
            .filter(|site| listed(revision, site.source.path()) && text(site) == declared);
        return Ok(everywhere.collect());
    }
    // Another spelling is the alias of one import, and a package is not edited.
    let path = site.source.path();
    let here = selected
        .named()
        .filter(|site| site.source.path() == path && text(site) == old)
        .collect::<Vec<_>>();
    if !here.iter().any(|site| site.kind == "alias") {
        return Err(invalid(
            "this name is declared in a package, which a rename does not edit",
        ));
    }
    Ok(here)
}

/// The range of the name that a rename at this position replaces.
pub fn renamable(revision: &ProjectRevision, path: &str, offset: usize) -> Result<Range<usize>> {
    if let Some((source, sites)) = local(revision, path, offset) {
        return local_name(source, &sites, offset);
    }
    let selected = select(revision, path, offset)?;
    edited(revision, &selected)?;
    let span = selected.site().span;
    Ok(span.start..span.end)
}

/// Rename the declaration or local value at a position, or the alias of an
/// import that has a spelling of its own. `build` checks the Project with new texts for some of
/// its listed sources. The result is refused unless every use of every
/// declaration stays what it was.
pub fn rename(
    revision: &ProjectRevision,
    path: &str,
    offset: usize,
    name: &str,
    build: impl FnOnce(&[RenamedSource]) -> Result<Arc<ProjectRevision>>,
) -> Result<Vec<RenamedSource>> {
    check_name(name)?;
    if let Some((source, sites)) = local(revision, path, offset) {
        if &source[local_name(source, &sites, offset)?] == name {
            return Ok(Vec::new());
        }
        let edits = local_edits(source, &sites, name);
        let renamed = vec![renamed_source(path, source, edits)?];
        let built = build(&renamed)?;
        same_uses(revision, &built)?;
        return Ok(renamed);
    }
    let selected = select(revision, path, offset)?;
    let sites = edited(revision, &selected)?;
    if text(selected.site()) == name {
        return Ok(Vec::new());
    }
    if sites.iter().any(|site| site.kind == "declaration") {
        candidate::method_rename_stands_alone(revision, &selected.site().target, name)?;
    }
    let mut files = BTreeMap::<&str, (&str, Vec<(Range<usize>, String)>)>::new();
    for site in &sites {
        let shorthand = site.used.as_ref().is_some_and(|(_, shorthand)| *shorthand);
        // `{ name }` is a field and a local value; only the field is renamed.
        let new = match shorthand {
            true => format!("{name}: {}", text(site)),
            false => name.to_owned(),
        };
        let file = files.entry(site.source.path());
        let (_, edits) = file.or_insert_with(|| (site.source.source(), Vec::new()));
        edits.push((site.span.start..site.span.end, new));
    }
    let renamed = files
        .into_iter()
        .map(|(path, (source, edits))| renamed_source(path, source, edits))
        .collect::<Result<Vec<_>>>()?;
    let after = build(&renamed)?;
    unchanged(revision, &after, path, offset)?;
    Ok(renamed)
}

/// A Project has canonical text only. A name of another length can move a line
/// break, and then one edit replaces the changed part of the source.
fn renamed_source(
    path: &str,
    source: &str,
    edits: Vec<(Range<usize>, String)>,
) -> Result<RenamedSource> {
    let text = edited_text(source, &edits);
    let (_, canonical) = crate::parse_canonical(&text, path).map_err(|error| vec![error])?;
    let edits = if canonical == text {
        edits
    } else {
        vec![changed_part(source, &canonical)]
    };
    Ok(RenamedSource {
        path: path.to_owned(),
        text: canonical,
        edits,
    })
}

fn edited_text(source: &str, edits: &[(Range<usize>, String)]) -> String {
    let mut text = String::with_capacity(source.len());
    let mut end = 0;
    for (range, new) in edits {
        text.push_str(&source[end..range.start]);
        text.push_str(new);
        end = range.end;
    }
    text.push_str(&source[end..]);
    text
}

fn changed_part(before: &str, after: &str) -> (Range<usize>, String) {
    let same = |pairs: &mut dyn Iterator<Item = (char, char)>| {
        pairs
            .take_while(|(left, right)| left == right)
            .map(|(left, _)| left.len_utf8())
            .sum::<usize>()
    };
    let start = same(&mut before.chars().zip(after.chars()));
    let (left, right) = (&before[start..], &after[start..]);
    let end = same(&mut left.chars().rev().zip(right.chars().rev()));
    (
        start..before.len() - end,
        right[..right.len() - end].to_owned(),
    )
}

/// What a rename must keep of a site: only positions and names may change.
type Fact<'s> = (
    &'s str,
    &'s str,
    &'static str,
    Option<&'s (String, &'static str)>,
    Option<&'s str>,
);

fn fact<'s>(site: &'s Site<'_>) -> Fact<'s> {
    (
        site.source.path(),
        &site.target,
        site.kind,
        site.call.as_ref(),
        site.used.as_ref().map(|(owner, _)| owner.as_str()),
    )
}

fn differs() -> Vec<Diagnostic> {
    invalid("this rename would change which declaration a name stands for; choose another name")
}

/// Every call and every local value stands for what it did before.
fn same_uses(before: &ProjectRevision, after: &ProjectRevision) -> Result<()> {
    crate::patch::validate_project_rename_targets(
        before.semantic.image_modules(),
        after.semantic.image_modules(),
    )?;
    if locals::of_project(before) == locals::of_project(after) {
        return Ok(());
    }
    Err(differs())
}

fn unchanged(
    before: &ProjectRevision,
    after: &ProjectRevision,
    path: &str,
    offset: usize,
) -> Result<()> {
    let agree = |left: &[Site], right: &[Site]| left.iter().map(fact).eq(right.iter().map(fact));
    same_uses(before, after)?;
    if let Some(left) = functions(before) {
        if !functions(after).is_some_and(|right| agree(&left, &right)) {
            return Err(differs());
        }
    }
    // The occurrence proof does not cover every Project. A function is found
    // without it, and a type is found only with it.
    let selector = Selector::At {
        path: path.to_owned(),
        offset,
    };
    if let Ok(left) = nominal::sites(before, &selector) {
        let right = nominal::sites(after, &selector).map_err(|_| differs())?;
        if !agree(&left, &right) {
            return Err(differs());
        }
    }
    Ok(())
}
