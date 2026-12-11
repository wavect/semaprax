//! Checked declarations shared by the two-array request codecs.
use super::{refusal, validate_record_fields, views};
use crate::ast::{FieldDeclaration, Program, Type, TypeDeclaration, TypeDeclarationKind};
use crate::diagnostic::Diagnostic;

#[derive(Clone, Copy)]
pub(super) enum RequestText {
    Identifiers,
    Utf8,
}

impl RequestText {
    fn message(self, identifiers: &'static str, utf8: &'static str) -> &'static str {
        match self {
            Self::Identifiers => identifiers,
            Self::Utf8 => utf8,
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct RequestShape<'a> {
    pub(super) strings: &'a FieldDeclaration,
    pub(super) rows: &'a FieldDeclaration,
    pub(super) record: &'a TypeDeclaration,
    pub(super) text: &'a FieldDeclaration,
}

impl<'a> RequestShape<'a> {
    pub(super) fn validate(
        program: &'a Program,
        root: &'a TypeDeclaration,
        text_policy: RequestText,
    ) -> Result<Self, Vec<Diagnostic>> {
        let TypeDeclarationKind::Record {
            fields: root_fields,
        } = &root.kind
        else {
            return Err(refusal("request view root must be a record"));
        };
        validate_record_fields(root, |_| true)?;
        if root_fields.len() != 2 {
            return Err(refusal(text_policy.message(
                "request views require exactly an identifier array and an identifier-record array",
                "UTF-8 request requires exactly a String array and a flat String-record array",
            )));
        }
        let mut strings = None;
        let mut rows = None;
        for field in root_fields {
            let Type::Named { name, arguments } = &field.ty else {
                return Err(refusal("request fields must be Vec arrays"));
            };
            if name != "Vec" || arguments.len() != 1 {
                return Err(refusal(
                    "request fields must be direct monomorphic Vec arrays",
                ));
            }
            match &arguments[0] {
                Type::String if strings.is_none() => strings = Some(field),
                Type::Named { name, arguments } if arguments.is_empty() && rows.is_none() => {
                    let record = program.types.iter().find(|record| record.name == *name).ok_or_else(|| {
                        refusal("request record array must reference an authored record in the same schema module")
                    })?;
                    let text = views::validated_text_field(record)?;
                    rows = Some((field, record, text));
                }
                _ => return Err(refusal(text_policy.message(
                    "request arrays must contain String identifiers and one flat identifier record",
                    "UTF-8 request arrays must contain plain Strings and one flat String record",
                ))),
            }
        }
        let strings = strings.ok_or_else(|| {
            refusal(text_policy.message(
                "request lacks its String identifier array",
                "UTF-8 request lacks its String array",
            ))
        })?;
        let (rows, record, text) = rows.ok_or_else(|| {
            refusal(text_policy.message(
                "request lacks its identifier-record array",
                "UTF-8 request lacks its flat String-record array",
            ))
        })?;
        if root_fields[0].stable_id != strings.stable_id {
            return Err(refusal(text_policy.message(
                "request view profile declares identifier array first, record array second",
                "UTF-8 request policy declares String array first, record array second",
            )));
        }
        Ok(Self {
            strings,
            rows,
            record,
            text,
        })
    }
}
