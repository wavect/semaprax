//! Where the parts of one value came from.
use super::{BTreeMap, BTreeSet, DeclarationId, Module};
use semaprax::hir::ResolvedTypeDeclarationKind as Kind;

/// Fields from a value inwards. The empty path is the whole value.
pub(super) type Path = Vec<DeclarationId>;

/// The order of the fields decides which read a summary keeps.
#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
pub(super) struct Read {
    /// Index in the rule's source kinds.
    pub(super) kind: usize,
    pub(super) module: usize,
    pub(super) start: usize,
    pub(super) line: usize,
    pub(super) column: usize,
}

#[derive(Clone, Eq, Ord, PartialEq, PartialOrd)]
pub(super) enum Source {
    Read(Read),
    /// The part of a parameter that the path selects.
    Param(usize, Path),
}

/// Each source with the part of the value it is in.
pub(super) type Sources = BTreeSet<(Path, Source)>;

pub(super) fn whole(source: Source) -> Sources {
    [(Path::new(), source)].into()
}

/// The part of `value` at `path`.
pub(super) fn part(value: &Sources, path: &[DeclarationId]) -> Sources {
    let parts = value.iter().filter_map(|(at, source)| {
        if let Some(inner) = at.strip_prefix(path) {
            return Some((inner.to_vec(), source.clone()));
        }
        let mut source = source.clone();
        let rest = path.strip_prefix(at.as_slice())?;
        if let Source::Param(_, selected) = &mut source {
            selected.extend_from_slice(rest);
        }
        Some((Path::new(), source))
    });
    parts.collect()
}

/// `value` as the part of a new value at `path`.
pub(super) fn inside(path: &[DeclarationId], value: Sources) -> Sources {
    let parts = value.into_iter();
    parts
        .map(|(at, source)| ([path, &at].concat(), source))
        .collect()
}

/// A text or number made from any part of `value`.
pub(super) fn mixed(value: Sources) -> Sources {
    let parts = value.into_iter();
    parts.map(|(_, source)| (Path::new(), source)).collect()
}

/// The fields declared together with each field.
#[derive(Default)]
pub(super) struct Fields<'a>(BTreeMap<&'a str, Vec<&'a DeclarationId>>);

impl<'a> Fields<'a> {
    pub(super) fn new(modules: &[Module<'a>]) -> Self {
        let mut fields = BTreeMap::new();
        for declaration in modules.iter().flat_map(|module| &module.types) {
            if let Kind::Record { fields: own } | Kind::Class { fields: own, .. } =
                &declaration.kind
            {
                let ids: Vec<_> = own.iter().map(|field| &field.id).collect();
                for id in &ids {
                    fields.insert(id.as_str(), ids.clone());
                }
            }
        }
        Self(fields)
    }

    /// Put `new` into one field of `value`; the other fields keep their parts.
    pub(super) fn replace(&self, value: Sources, field: &DeclarationId, new: Sources) -> Sources {
        let mut result = inside(std::slice::from_ref(field), new);
        for (at, source) in value {
            match (at.first(), self.0.get(field.as_str())) {
                (Some(first), _) if first == field => {}
                (None, Some(fields)) => {
                    for other in fields.iter().filter(|other| **other != field) {
                        let path = vec![(*other).clone()];
                        let kept = part(&whole(source.clone()), &path);
                        result.extend(inside(&path, kept));
                    }
                }
                _ => {
                    result.insert((at, source));
                }
            }
        }
        result
    }
}
