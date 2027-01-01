//! Declared-type lookup for source verification: record, variant, class, and
//! resource declarations, the merged class-field prefix used by inheritance,
//! and the structural type predicates built on them.

use crate::ast::program_source::ProgramSource;
use crate::ast::{
    FieldDeclaration, Function, ImportDeclaration, InterfaceDeclaration, ResourceLifecycleKind,
    Type, TypeDeclaration, TypeDeclarationKind, VariantCaseDeclaration,
};
use std::collections::{HashMap, HashSet};

mod derived_equality;
mod native_containers;
mod nested_generic_function;

/// Class Inheritance v1: resolves a method against a receiver class's
/// ancestor chain, nearest definition first. Returns the declaring class name
/// and the method. Cycle-safe; `None` for unknown classes/methods.
pub(super) fn resolve_class_method<'a>(
    types: &'a TypeTable<'a>,
    class_name: &str,
    method: &str,
) -> Option<(&'a str, &'a Function)> {
    let mut visited = HashSet::new();
    let mut cursor = class_name.to_owned();
    loop {
        let declaration = types.declaration(cursor.as_str())?;
        let TypeDeclarationKind::Class { methods, .. } = &declaration.kind else {
            return None;
        };
        if let Some(found) = methods.iter().find(|candidate| candidate.name == method) {
            return Some((declaration.name.as_str(), found));
        }
        let Type::Named { name: parent, .. } = declaration.extends.as_ref()? else {
            return None;
        };
        if !visited.insert(parent.clone()) {
            return None;
        }
        cursor = parent.clone();
    }
}

/// Class Inheritance v1: the effective member fields of `ty` — declared
/// fields for records and parentless classes, the ancestor-merged prefix list
/// for extending classes.
pub(super) fn effective_record_fields<'t>(
    types: &'t TypeTable<'t>,
    ty: &Type,
) -> Option<&'t [FieldDeclaration]> {
    let Type::Named { name, .. } = ty else {
        return None;
    };
    match &types.declaration(name)?.kind {
        TypeDeclarationKind::Record { .. } => types.record_fields(ty),
        TypeDeclarationKind::Class { .. } => types
            .merged_class_fields
            .get(name.as_str())
            .map(Vec::as_slice),
        TypeDeclarationKind::Resource { .. } | TypeDeclarationKind::Variant { .. } => None,
    }
}

pub(super) struct TypeTable<'a> {
    pub(super) declarations: HashMap<&'a str, &'a TypeDeclaration>,
    native_owned_containers: [bool; 3],
    #[cfg(test)]
    declared_fields: Option<HashMap<&'a str, HashMap<&'a str, &'a FieldDeclaration>>>,
    /// Class Inheritance v1: declared parent name per extending class.
    pub(super) class_parents: HashMap<&'a str, &'a str>,
    /// Class Inheritance v1: the effective declared-field list of every
    /// extending class, root ancestor first, so construction, projection,
    /// and pattern checks treat inherited members like declared ones.
    pub(super) merged_class_fields: HashMap<&'a str, Vec<FieldDeclaration>>,
    /// Workspace Graph private layout copies in this exact program, presented
    /// by provider provenance in diagnostics; never consulted for resolution.
    pub(super) private: Option<super::private_names::PrivateNames<'a>>,
    /// Generic instances whose body the calls of this program still ask for.
    pub(super) instances: super::declared_type::generic_plain::Instances,
}

impl<'a> TypeTable<'a> {
    pub(super) fn is_admitted_iterator(&self, ty: &Type) -> bool {
        crate::iterator_ops::ast_is_iterator(ty)
            || matches!(ty, Type::Named { name, arguments }
            if matches!(name.as_str(), "Iter" | "IterStep")
            && matches!(arguments.as_slice(), [element]
                if super::declared_type::owned_leaf_collection::iterator_element(self, element)))
    }
    pub(super) fn new(program: &'a dyn ProgramSource) -> Self {
        let declarations: HashMap<&'a str, &'a TypeDeclaration> = program
            .types()
            .iter()
            .chain(crate::prelude::declarations_for_program(program))
            .map(|declaration| (declaration.name.as_str(), declaration))
            .collect();
        let mut merged_class_fields = HashMap::new();
        for (name, declaration) in &declarations {
            if !matches!(declaration.kind, TypeDeclarationKind::Class { .. }) {
                continue;
            }
            let mut chain = Vec::new();
            let mut visited = HashSet::new();
            let mut cursor = *name;
            let rooted = loop {
                let Some(ancestor) = declarations.get(cursor).copied() else {
                    break false;
                };
                if !matches!(ancestor.kind, TypeDeclarationKind::Class { .. })
                    || !visited.insert(cursor)
                {
                    break false;
                }
                chain.push(ancestor);
                let Some(Type::Named {
                    name: parent_name, ..
                }) = ancestor.extends.as_ref()
                else {
                    break true;
                };
                cursor = parent_name.as_str();
            };
            if !rooted {
                continue;
            }
            let mut fields = Vec::new();
            for ancestor in chain.into_iter().rev() {
                let TypeDeclarationKind::Class {
                    fields: declared, ..
                } = &ancestor.kind
                else {
                    unreachable!("class kind checked above")
                };
                fields.extend(declared.iter().cloned());
            }
            merged_class_fields.insert(*name, fields);
        }
        let mut class_parents = HashMap::new();
        for (name, declaration) in &declarations {
            if !matches!(declaration.kind, TypeDeclarationKind::Class { .. }) {
                continue;
            }
            if let Some(Type::Named {
                name: parent_name, ..
            }) = declaration.extends.as_ref()
            {
                class_parents.insert(*name, parent_name.as_str());
            }
        }
        Self {
            native_owned_containers: native_containers::flags(program),
            declarations,
            #[cfg(test)]
            declared_fields: None,
            merged_class_fields,
            class_parents,
            private: None,
            instances: Default::default(),
        }
    }

    pub(super) fn declaration(&self, name: &str) -> Option<&'a TypeDeclaration> {
        self.declarations.get(name).copied()
    }

    pub(super) fn record_fields(&self, ty: &Type) -> Option<&'a [FieldDeclaration]> {
        let Type::Named { name, .. } = ty else {
            return None;
        };
        match &self.declaration(name)?.kind {
            TypeDeclarationKind::Record { fields } | TypeDeclarationKind::Class { fields, .. } => {
                Some(fields)
            }
            TypeDeclarationKind::Resource { .. } | TypeDeclarationKind::Variant { .. } => None,
        }
    }

    pub(super) fn declared_field(
        &self,
        type_name: &str,
        field_name: &str,
    ) -> Option<&'a FieldDeclaration> {
        #[cfg(test)]
        if self.declared_fields.is_some() {
            return self.declared_field_owned_reference(type_name, field_name);
        }
        let fields = match &self.declaration(type_name)?.kind {
            TypeDeclarationKind::Record { fields } | TypeDeclarationKind::Class { fields, .. } => {
                fields
            }
            TypeDeclarationKind::Resource { .. } | TypeDeclarationKind::Variant { .. } => {
                return None
            }
        };
        // HashMap collect selected the LAST authored field on hostile duplicates.
        fields.iter().rev().find(|field| field.name == field_name)
    }

    pub(super) fn record_field_type(
        &self,
        instance: &Type,
        field: &FieldDeclaration,
    ) -> Option<Type> {
        let Type::Named { name, arguments } = instance else {
            return None;
        };
        let declaration = self.declaration(name)?;
        Self::substitute_variant_type(declaration, arguments, &field.ty)
    }

    pub(super) fn variant_cases(&self, ty: &Type) -> Option<&'a [VariantCaseDeclaration]> {
        let Type::Named { name, .. } = ty else {
            return None;
        };
        match &self.declaration(name)?.kind {
            TypeDeclarationKind::Variant { cases } => Some(cases),
            TypeDeclarationKind::Resource { .. }
            | TypeDeclarationKind::Record { .. }
            | TypeDeclarationKind::Class { .. } => None,
        }
    }

    /// A non-generic variant whose every case is payload-free: `==` and `!=`
    /// admit it without `: Eq`.
    pub(super) fn payload_free_variant(&self, ty: &Type) -> bool {
        let Type::Named { name, arguments } = ty else {
            return false;
        };
        let Some(declaration) = self.declaration(name) else {
            return false;
        };
        let TypeDeclarationKind::Variant { cases } = &declaration.kind else {
            return false;
        };
        arguments.is_empty()
            && declaration.type_parameters.is_empty()
            && !cases.is_empty()
            && cases.iter().all(|case| case.fields.is_empty())
    }

    pub(super) fn substitute_variant_type(
        declaration: &TypeDeclaration,
        arguments: &[Type],
        template: &Type,
    ) -> Option<Type> {
        enum Frame<'a> {
            Enter(&'a Type),
            Finish(&'a str, usize),
            FinishFunction(usize),
        }
        let mut frames = vec![Frame::Enter(template)];
        let mut resolved = Vec::new();
        while let Some(frame) = frames.pop() {
            match frame {
                Frame::Enter(template) => match template {
                    Type::Never => return None,
                    Type::I64 => resolved.push(Type::I64),
                    Type::I32 => resolved.push(Type::I32),
                    Type::U32 => resolved.push(Type::U32),
                    Type::Char => resolved.push(Type::Char),
                    Type::U8 => resolved.push(Type::U8),
                    Type::Usize => resolved.push(Type::Usize),
                    Type::ArrayU8(length) => resolved.push(Type::ArrayU8(*length)),
                    Type::F32 => resolved.push(Type::F32),
                    Type::F64 => resolved.push(Type::F64),
                    Type::Bool => resolved.push(Type::Bool),
                    Type::String => resolved.push(Type::String),
                    Type::OnceFunction => resolved.push(Type::OnceFunction),
                    Type::OnceFunctionI64 => resolved.push(Type::OnceFunctionI64),
                    Type::OnceFunctionI64Pair => resolved.push(Type::OnceFunctionI64Pair),
                    Type::MutFunctionI64 => resolved.push(Type::MutFunctionI64),
                    Type::Bytes => resolved.push(Type::Bytes),
                    Type::Str => resolved.push(Type::Str),
                    Type::SliceU8 => resolved.push(Type::SliceU8),
                    Type::StringMap => resolved.push(Type::StringMap),
                    Type::Function { parameters, result } => {
                        frames.push(Frame::FinishFunction(parameters.len()));
                        frames.push(Frame::Enter(result));
                        frames.extend(parameters.iter().rev().map(Frame::Enter));
                    }
                    Type::Named {
                        name,
                        arguments: nested,
                    } => {
                        if nested.is_empty() {
                            if let Some(index) = declaration
                                .type_parameters
                                .iter()
                                .position(|parameter| parameter.name == *name)
                            {
                                resolved.push(arguments.get(index)?.clone());
                                continue;
                            }
                        }
                        frames.push(Frame::Finish(name, nested.len()));
                        frames.extend(nested.iter().rev().map(Frame::Enter));
                    }
                },
                Frame::Finish(name, count) => {
                    let split = resolved.len().checked_sub(count)?;
                    let nested = resolved.drain(split..).collect();
                    resolved.push(Type::Named {
                        name: name.to_owned(),
                        arguments: nested,
                    });
                }
                Frame::FinishFunction(count) => {
                    let split = resolved.len().checked_sub(count + 1)?;
                    let mut parts = resolved.drain(split..).collect::<Vec<_>>();
                    resolved.push(Type::Function {
                        parameters: parts.drain(..count).collect(),
                        result: Box::new(parts.pop()?),
                    });
                }
            }
        }
        (resolved.len() == 1).then(|| resolved.pop().expect("type count checked above"))
    }

    /// Class Inheritance v1: `true` when `child_name` transitively extends
    /// `ancestor_name`. Cycle-safe.
    pub(super) fn class_extends(&self, child_name: &str, ancestor_name: &str) -> bool {
        let mut visited = HashSet::new();
        let mut cursor = child_name;
        while let Some(parent) = self.class_parents.get(cursor).copied() {
            if parent == ancestor_name {
                return true;
            }
            if !visited.insert(parent) {
                return false;
            }
            cursor = parent;
        }
        false
    }

    /// `true` when `ty` is or transitively contains an owned `string`.
    pub(super) fn contains_string(&self, ty: &Type) -> bool {
        let mut visiting = HashSet::new();
        self.contains_string_inner(ty, &mut visiting)
    }

    pub(super) fn contains_string_inner(&self, ty: &Type, visiting: &mut HashSet<String>) -> bool {
        match ty {
            Type::Never => false,
            Type::String => true,
            Type::I64
            | Type::I32
            | Type::U32
            | Type::Char
            | Type::U8
            | Type::Usize
            | Type::ArrayU8(_)
            | Type::F32
            | Type::F64
            | Type::Bool
            | Type::Bytes
            | Type::Str
            | Type::SliceU8
            | Type::StringMap
            | Type::OnceFunction
            | Type::OnceFunctionI64
            | Type::OnceFunctionI64Pair
            | Type::MutFunctionI64
            | Type::Function { .. } => false,
            Type::Named { name, arguments } => {
                if !visiting.insert(name.clone()) {
                    return false;
                }
                if arguments
                    .iter()
                    .any(|argument| self.contains_string_inner(argument, visiting))
                {
                    return true;
                }
                let Some(declaration) = self.declaration(name) else {
                    return false;
                };
                match &declaration.kind {
                    TypeDeclarationKind::Record { fields }
                    | TypeDeclarationKind::Class { fields, .. } => fields
                        .iter()
                        .any(|field| self.contains_string_inner(&field.ty, visiting)),
                    TypeDeclarationKind::Resource { .. } | TypeDeclarationKind::Variant { .. } => {
                        false
                    }
                }
            }
        }
    }

    /// Whether a type is or transitively contains an authored resource.
    ///
    /// This deliberately excludes compiler-owned `string` and `Bytes` values:
    /// they have drop-aware storage, but are not authored resource types and
    /// retain their existing parameter-mode rules.
    pub(super) fn contains_resource(&self, ty: &Type) -> bool {
        enum Frame {
            Enter(Type),
            Exit(String),
        }

        let mut visiting = HashSet::new();
        let mut frames = vec![Frame::Enter(ty.clone())];
        while let Some(frame) = frames.pop() {
            match frame {
                Frame::Exit(instance) => {
                    visiting.remove(&instance);
                }
                Frame::Enter(ty) => {
                    let Type::Named { name, arguments } = &ty else {
                        continue;
                    };
                    let Some(declaration) = self.declaration(name) else {
                        continue;
                    };
                    if matches!(declaration.kind, TypeDeclarationKind::Resource { .. }) {
                        return true;
                    }
                    let instance = ty.to_string();
                    if !visiting.insert(instance.clone()) {
                        return true;
                    }
                    frames.push(Frame::Exit(instance));
                    let fields: Box<dyn DoubleEndedIterator<Item = &FieldDeclaration>> =
                        match &declaration.kind {
                            TypeDeclarationKind::Record { fields }
                            | TypeDeclarationKind::Class { fields, .. } => Box::new(fields.iter()),
                            TypeDeclarationKind::Variant { cases } => Box::new(
                                cases
                                    .iter()
                                    .flat_map(|case| &case.fields)
                                    .filter(|field| !self.is_recursive_variant(&field.ty)),
                            ),
                            TypeDeclarationKind::Resource { .. } => unreachable!(),
                        };
                    for field in fields.rev() {
                        let Some(field_ty) =
                            Self::substitute_variant_type(declaration, arguments, &field.ty)
                        else {
                            return true;
                        };
                        frames.push(Frame::Enter(field_ty));
                    }
                }
            }
        }
        false
    }

    /// Whether a value carries unique destruction authority, either directly
    /// or through an aggregate field. This is deliberately broader than
    /// `contains_resource`: compiler-owned `Bytes` is not an opaque resource,
    /// but records and variants containing it are still non-Copy owners.
    pub(super) fn needs_drop(&self, ty: &Type) -> bool {
        if crate::map_ops::ast_collection(ty) {
            return true;
        }
        enum Frame {
            Enter(Type),
            Exit(String),
        }

        let mut visiting = HashSet::new();
        let mut frames = vec![Frame::Enter(ty.clone())];
        while let Some(frame) = frames.pop() {
            match frame {
                Frame::Exit(instance) => {
                    visiting.remove(&instance);
                }
                Frame::Enter(ty) if crate::map_ops::ast_collection(&ty) => return true,
                Frame::Enter(ty) => match ty {
                    Type::Never => return false,
                    Type::String
                    | Type::Bytes
                    | Type::StringMap
                    | Type::OnceFunction
                    | Type::OnceFunctionI64
                    | Type::OnceFunctionI64Pair => return true,
                    Type::MutFunctionI64 => {}
                    Type::Named { name, arguments } => {
                        if crate::stdin_stream_ops::ast_is_reader(&Type::Named {
                            name: name.clone(),
                            arguments: arguments.clone(),
                        }) {
                            return true;
                        }
                        if self.is_admitted_iterator(&Type::Named {
                            name: name.clone(),
                            arguments: arguments.clone(),
                        }) {
                            return true;
                        }
                        if name == "Vec"
                            && arguments.len() == 1
                            && (super::declared_type::declared_collection::text_element(self,&arguments[0])
                                || crate::vec_ops::ast_vec_element_is_admitted(&arguments[0])
                || crate::source_verify::declared_type::owned_leaf_collection::vec_element_admitted(self, &arguments[0])
                                || super::declared_type::owned_leaf_collection::runtime_element(
                                        self,
                                        &arguments[0],
                                    ))
                        {
                            return true;
                        }
                        if name == "Box"
                            && arguments.len() == 1
                            && self.declaration(&name).is_some_and(|declaration| {
                                declaration.stable_id == crate::prelude::BOX_ID
                            })
                        {
                            return true;
                        }
                        let Some(declaration) = self.declaration(&name) else {
                            continue;
                        };
                        if matches!(declaration.kind, TypeDeclarationKind::Resource { .. }) {
                            return true;
                        }
                        let instance = Type::Named {
                            name: name.clone(),
                            arguments: arguments.clone(),
                        }
                        .to_string();
                        if !visiting.insert(instance.clone()) {
                            return true;
                        }
                        frames.push(Frame::Exit(instance));
                        let fields: Box<dyn DoubleEndedIterator<Item = &FieldDeclaration>> =
                            match &declaration.kind {
                                TypeDeclarationKind::Record { fields }
                                | TypeDeclarationKind::Class { fields, .. } => {
                                    Box::new(fields.iter())
                                }
                                TypeDeclarationKind::Variant { cases } => Box::new(
                                    cases
                                        .iter()
                                        .flat_map(|case| &case.fields)
                                        .filter(|field| !self.is_recursive_variant(&field.ty)),
                                ),
                                TypeDeclarationKind::Resource { .. } => unreachable!(),
                            };
                        for field in fields.rev() {
                            let Some(field_ty) =
                                Self::substitute_variant_type(declaration, &arguments, &field.ty)
                            else {
                                return true;
                            };
                            frames.push(Frame::Enter(field_ty));
                        }
                    }
                    Type::Function { .. }
                    | Type::I64
                    | Type::I32
                    | Type::U32
                    | Type::Char
                    | Type::U8
                    | Type::Usize
                    | Type::ArrayU8(_)
                    | Type::F32
                    | Type::F64
                    | Type::Bool
                    | Type::Str
                    | Type::SliceU8 => {}
                },
            }
        }
        false
    }

    /// Detect compiler-owned byte authority below a type boundary. The first
    /// owned-byte aggregate profile admits `Bytes` only as a direct field;
    /// nested, generic-authored, and resource-bearing carriers remain closed.
    pub(super) fn contains_owned_bytes(&self, ty: &Type) -> bool {
        let mut pending = vec![ty.clone()];
        let mut visited = HashSet::new();
        while let Some(current) = pending.pop() {
            match current {
                Type::Never => return false,
                Type::Bytes
                | Type::OnceFunction
                | Type::OnceFunctionI64
                | Type::OnceFunctionI64Pair => return true,
                Type::MutFunctionI64 => {}
                Type::Named { name, arguments } => {
                    let identity = Type::Named {
                        name: name.clone(),
                        arguments: arguments.clone(),
                    }
                    .to_string();
                    if !visited.insert(identity) {
                        continue;
                    }
                    let Some(declaration) = self.declaration(&name) else {
                        continue;
                    };
                    let fields: Box<dyn Iterator<Item = &FieldDeclaration>> =
                        match &declaration.kind {
                            TypeDeclarationKind::Record { fields }
                            | TypeDeclarationKind::Class { fields, .. } => Box::new(fields.iter()),
                            TypeDeclarationKind::Variant { cases } => {
                                Box::new(cases.iter().flat_map(|case| &case.fields))
                            }
                            TypeDeclarationKind::Resource { .. } => continue,
                        };
                    for field in fields {
                        let Some(field_ty) =
                            Self::substitute_variant_type(declaration, &arguments, &field.ty)
                        else {
                            return true;
                        };
                        pending.push(field_ty);
                    }
                }
                Type::Function { .. }
                | Type::I64
                | Type::I32
                | Type::U32
                | Type::Char
                | Type::U8
                | Type::Usize
                | Type::ArrayU8(_)
                | Type::F32
                | Type::F64
                | Type::Bool
                | Type::String
                | Type::Str
                | Type::SliceU8
                | Type::StringMap => {}
            }
        }
        false
    }

    pub(super) fn is_nested_owned_byte_record(&self, ty: &Type) -> bool {
        classify_nested_owned_byte_record(self, ty) == NestedOwnedRecordAdmission::Admitted
    }

    pub(super) fn is_flat_owned_byte_record(&self, ty: &Type) -> bool {
        let Type::Named { name, arguments } = ty else {
            return false;
        };
        let Some(declaration) = self.declaration(name) else {
            return false;
        };
        let TypeDeclarationKind::Record { fields } = &declaration.kind else {
            return false;
        };
        if arguments.len() != declaration.type_parameters.len() {
            return false;
        }
        if !arguments.is_empty()
            && arguments.iter().any(|argument| {
                *argument != Type::Bytes && !owned_byte_record_copy_field_is_admitted(argument)
            })
        {
            return false;
        }
        let Some(fields) = fields
            .iter()
            .map(|field| Self::substitute_variant_type(declaration, arguments, &field.ty))
            .collect::<Option<Vec<_>>>()
        else {
            return false;
        };
        fields.contains(&Type::Bytes)
            && fields.iter().all(|field| {
                *field == Type::Bytes || owned_byte_record_copy_field_is_admitted(field)
            })
    }

    pub(super) fn is_flat_owned_byte_record_template(
        &self,
        ty: &Type,
        function_parameters: &HashSet<&str>,
    ) -> bool {
        let Type::Named { name, arguments } = ty else {
            return false;
        };
        let Some(declaration) = self.declaration(name) else {
            return false;
        };
        let TypeDeclarationKind::Record { fields } = &declaration.kind else {
            return false;
        };
        if arguments.len() != declaration.type_parameters.len()
            || arguments.iter().any(|argument| {
                *argument != Type::Bytes
                    && !owned_byte_record_copy_field_is_admitted(argument)
                    && !matches!(argument, Type::Named { name, arguments }
                        if arguments.is_empty() && function_parameters.contains(name.as_str()))
            })
        {
            return false;
        }
        fields
            .iter()
            .map(|field| Self::substitute_variant_type(declaration, arguments, &field.ty))
            .collect::<Option<Vec<_>>>()
            .is_some_and(|fields| {
                fields.contains(&Type::Bytes)
                    && fields.iter().all(|field| {
                        *field == Type::Bytes
                            || owned_byte_record_copy_field_is_admitted(field)
                            || matches!(field, Type::Named { name, arguments }
                                if arguments.is_empty()
                                    && function_parameters.contains(name.as_str()))
                    })
            })
    }

    pub(super) fn is_nested_owned_byte_record_template(
        &self,
        ty: &Type,
        function_parameters: &HashSet<&str>,
    ) -> bool {
        nested_generic_function::is_admitted(self, ty, function_parameters)
    }

    /// Exact non-Copy variant profile admitted by Owned Byte Variant Algebra
    /// v1 plus its bounded concrete authored-generic extension. An authored
    /// generic instance must substitute to direct Copy scalars and exactly one
    /// case containing one or more direct `Bytes` fields. The additive exact
    /// two-branch shape has two parameters, two direct `Bytes` arguments, and
    /// two cases that both contain owned bytes. Compiler-owned prelude
    /// identities retain their separate closed admission.
    pub(super) fn is_flat_owned_byte_variant(&self, ty: &Type) -> bool {
        if matches!(ty,Type::Named{name,..} if name=="IterStep") && self.is_admitted_iterator(ty) {
            return true;
        }
        let Type::Named { name, arguments } = ty else {
            return false;
        };
        if owned_byte_prelude_instance_is_admitted(name, arguments) {
            return true;
        }
        if matches!(name.as_str(), "Option" | "Result") {
            return false;
        }
        let Some(declaration) = self.declaration(name) else {
            return false;
        };
        let TypeDeclarationKind::Variant { cases } = &declaration.kind else {
            return false;
        };
        if arguments.is_empty() && declaration.type_parameters.is_empty() {
            return cases
                .iter()
                .flat_map(|case| &case.fields)
                .any(|field| field.ty == Type::Bytes)
                && cases.iter().flat_map(|case| &case.fields).all(|field| {
                    field.ty == Type::Bytes || owned_byte_record_copy_field_is_admitted(&field.ty)
                });
        }
        if !declaration.explicit_id
            || arguments.len() != declaration.type_parameters.len()
            || arguments.iter().any(|argument| {
                *argument != Type::Bytes && !owned_byte_record_copy_field_is_admitted(argument)
            })
        {
            return false;
        }
        let mut owned_cases = 0usize;
        for case in cases {
            let mut case_owns_bytes = false;
            for field in &case.fields {
                let Some(field) = Self::substitute_variant_type(declaration, arguments, &field.ty)
                else {
                    return false;
                };
                if field == Type::Bytes {
                    case_owns_bytes = true;
                } else if !owned_byte_record_copy_field_is_admitted(&field) {
                    return false;
                }
            }
            owned_cases += usize::from(case_owns_bytes);
        }
        owned_cases == 1
            || (owned_cases == 2
                && declaration.type_parameters.len() == 2
                && arguments.as_slice() == [Type::Bytes, Type::Bytes]
                && cases.len() == 2)
    }

    /// Field-level admission test for the owned-string variant profile: a
    /// direct `string`, a direct Copy scalar, or a drop-free Copy Aggregate
    /// Variant Payload v1 sibling record. This is the source-level ("Type")
    /// half of what issue #261 calls out as five independent classifiers of
    /// admitted variant payload profiles: this predicate is the one owning
    /// definition for sites 1 and 2 (both operating on `Type`, before
    /// resolution) --
    ///
    /// 1. `check_byte_data_declarations` in
    ///    `source_verify/declaration/declarations.rs` (`SPX-T268`), and
    /// 2. `is_flat_owned_string_variant` just below, in this file
    ///    (`SPX-O002`/`SPX-O104`).
    ///
    /// The resolved-level ("ResolvedType") twin used after HIR resolution is
    /// `hir::type_reachability::is_admitted_owned_string_variant_field`,
    /// consulted by sites 3 (`is_admitted_owned_string_variant`, `SPX-O117`)
    /// and 4 (`hir/validation.rs`, `SPX-H006`). Site 5
    /// (`interpreter.rs::value_has_type`, `SPX-F105`) checks a runtime
    /// `Value` rather than a field type, but consults the same resolved-level
    /// `is_admitted_copy_aggregate_variant_field` this predicate also calls.
    /// A source `Type` and its resolved `ResolvedType` are genuinely
    /// different representations, so this predicate cannot itself be the one
    /// definition all five sites share; keeping exactly one owning predicate
    /// per abstraction level is the strongest sharing the split admits.
    pub(super) fn is_admitted_owned_string_variant_field(&self, ty: &Type) -> bool {
        *ty == Type::String
            || owned_byte_record_copy_field_is_admitted(ty)
            || (self.is_admitted_copy_aggregate_variant_field(ty) && !self.is_recursive_variant(ty))
    }

    /// Recursive Variants v1: a variant that its own case fields reach again.
    /// A case field of this type refers to a node; it holds no value.
    pub(super) fn is_recursive_variant(&self, ty: &Type) -> bool {
        crate::recursive_variants::ast_is_recursive(|name| self.declaration(name), ty)
    }

    /// The source twin of `recursive_variants::refers`: a case field that refers
    /// to a node or to a text of the node store.
    pub(super) fn refers_to_node_store(&self, ty: &Type) -> bool {
        *ty == Type::Str || self.is_recursive_variant(ty)
    }

    /// A text field of the variant that `declaration` declares.
    pub(super) fn holds_node_text(&self, declaration: &TypeDeclaration, ty: &Type) -> bool {
        *ty == Type::Str
            && self.is_recursive_variant(&Type::Named {
                name: declaration.name.clone(),
                arguments: Vec::new(),
            })
    }

    /// Direct, monomorphic owned-string variant profile. `string` is a
    /// uniquely owned leaf, so it is deliberately separate from Bytes and
    /// cannot be selected by a generic instantiation.
    pub(super) fn is_direct_owned_variant(&self, ty: &Type) -> bool {
        self.is_flat_owned_string_variant(ty)
            || super::declared_type::collection_outcome::runtime_admitted(self, ty)
    }

    pub(super) fn is_flat_owned_string_variant(&self, ty: &Type) -> bool {
        if matches!(ty, Type::Named { name, arguments }
            if owned_string_prelude_instance_is_admitted(name, arguments))
        {
            return true;
        }
        if let Some(kind) = crate::ast::ImportResult::container_for_type(ty) {
            let index = match kind {
                crate::ast::ImportResult::OwnedOptionString => 0,
                crate::ast::ImportResult::OwnedResultStringI64 => 1,
                crate::ast::ImportResult::OwnedResultStringOptionI64 => 2,
                _ => unreachable!(),
            };
            return self.native_owned_containers[index];
        }
        let Type::Named { name, arguments } = ty else {
            return false;
        };
        if !arguments.is_empty() || matches!(name.as_str(), "Option" | "Result") {
            return false;
        }
        let Some(declaration) = self.declaration(name) else {
            return false;
        };
        let TypeDeclarationKind::Variant { cases } = &declaration.kind else {
            return false;
        };
        declaration.type_parameters.is_empty()
            && cases
                .iter()
                .flat_map(|case| &case.fields)
                .any(|field| field.ty == Type::String)
            && cases
                .iter()
                .flat_map(|case| &case.fields)
                .all(|field| self.is_admitted_owned_string_variant_field(&field.ty))
    }

    /// Copy Aggregate Variant Payload v1: a variant case field may name a
    /// direct, monomorphic (no type arguments) `record` declaration whose own
    /// fields are, recursively, admitted Copy scalars or further such
    /// records. The referenced record must need no drop at all (no `Bytes`,
    /// `string`, resource, or generic anywhere in its closure), so the
    /// variant carrying it remains a plain Copy tagged union with no
    /// cleanup-plan leaf; this is deliberately narrower than a general nested
    /// aggregate payload and never admits a `class` (Class Inheritance v1
    /// already closes `string`-bearing members, and upcast slicing has no
    /// meaning inside a Copy tagged union).
    pub(super) fn is_admitted_copy_aggregate_variant_field(&self, ty: &Type) -> bool {
        if owned_byte_record_copy_field_is_admitted(ty) {
            return true;
        }
        let Type::Named { name, arguments } = ty else {
            return false;
        };
        if !arguments.is_empty() {
            return false;
        }
        let Some(declaration) = self.declaration(name) else {
            return false;
        };
        (matches!(declaration.kind, TypeDeclarationKind::Record { .. })
            || self.is_recursive_variant(ty))
            && !self.needs_drop(ty)
    }

    pub(super) fn is_opaque_resource(&self, ty: &Type) -> bool {
        let Type::Named { name, .. } = ty else {
            return false;
        };
        self.declaration(name).is_some_and(|declaration| {
            matches!(declaration.kind, TypeDeclarationKind::Resource { .. })
        })
    }

    pub(super) fn lifecycle_effects(
        &self,
        ty: &Type,
        imports: &HashMap<&str, (&InterfaceDeclaration, &ImportDeclaration)>,
    ) -> HashSet<String> {
        let mut effects = HashSet::new();
        self.lifecycle_effects_inner(ty, imports, &mut HashSet::new(), &mut effects);
        effects
    }

    pub(super) fn lifecycle_effects_inner(
        &self,
        ty: &Type,
        imports: &HashMap<&str, (&InterfaceDeclaration, &ImportDeclaration)>,
        visiting: &mut HashSet<String>,
        effects: &mut HashSet<String>,
    ) {
        enum Frame {
            Enter(Type),
            Exit(String),
        }
        let mut frames = vec![Frame::Enter(ty.clone())];
        while let Some(frame) = frames.pop() {
            match frame {
                Frame::Exit(instance) => {
                    visiting.remove(&instance);
                }
                Frame::Enter(ty) => {
                    let Type::Named { name, arguments } = &ty else {
                        continue;
                    };
                    let Some(declaration) = self.declaration(name) else {
                        continue;
                    };
                    let instance = ty.to_string();
                    if !visiting.insert(instance.clone()) {
                        continue;
                    }
                    frames.push(Frame::Exit(instance));
                    match &declaration.kind {
                        TypeDeclarationKind::Resource { lifecycles } => {
                            if let Some(crate::ast::ResourceLifecycleDeclaration {
                                kind: ResourceLifecycleKind::Imported { import_key },
                                ..
                            }) = lifecycles.first()
                            {
                                if let Some((_, import)) = imports.get(import_key.as_str()) {
                                    effects.extend(import.effects.iter().cloned());
                                }
                            }
                        }
                        TypeDeclarationKind::Record { fields }
                        | TypeDeclarationKind::Class { fields, .. } => {
                            for field in fields.iter().rev() {
                                if let Some(field_ty) =
                                    Self::substitute_variant_type(declaration, arguments, &field.ty)
                                {
                                    frames.push(Frame::Enter(field_ty));
                                }
                            }
                        }
                        TypeDeclarationKind::Variant { cases } => {
                            for field in cases.iter().flat_map(|case| &case.fields).rev() {
                                if let Some(field_ty) =
                                    Self::substitute_variant_type(declaration, arguments, &field.ty)
                                {
                                    frames.push(Frame::Enter(field_ty));
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

pub(super) const MAX_NESTED_OWNED_RECORD_DEPTH: usize = 64;
pub(super) const MAX_NESTED_OWNED_BYTE_LEAVES: usize = 256;
pub(super) const MAX_NESTED_OWNED_RECORD_FIELDS: usize = 4_096;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum NestedOwnedRecordAdmission {
    Admitted,
    NoOwnedBytes,
    OutsideProfile,
    Recursive,
    LimitExceeded,
}

/// Classify one concrete source type without consulting resolved HIR or its
/// type-fact cache. Every record occurrence is charged independently: a type
/// used by two fields represents two storage subtrees, not one memoized node.
pub(super) fn classify_nested_owned_byte_record(
    types: &TypeTable<'_>,
    root: &Type,
) -> NestedOwnedRecordAdmission {
    enum Frame<'a> {
        Type(Type, usize),
        Fields(
            &'a TypeDeclaration,
            &'a [FieldDeclaration],
            Vec<Type>,
            usize,
            usize,
        ),
        LeaveRecord(String),
    }

    let mut frames = vec![Frame::Type(root.clone(), 1)];
    let mut active = HashSet::new();
    let mut owned_leaves = 0usize;
    let mut visited_fields = 0usize;
    let mut saw_generic_instance = false;

    while let Some(frame) = frames.pop() {
        match frame {
            Frame::Type(Type::Never, _) => return NestedOwnedRecordAdmission::OutsideProfile,
            Frame::Type(Type::Bytes, _) => {
                owned_leaves += 1;
                if owned_leaves > MAX_NESTED_OWNED_BYTE_LEAVES {
                    return NestedOwnedRecordAdmission::LimitExceeded;
                }
            }
            Frame::Type(ref ty, _)
                if owned_byte_record_copy_field_is_admitted(ty)
                    || super::variant_guards::copy_field(types, ty) => {}
            Frame::Type(Type::Named { name, arguments }, depth) => {
                if depth > MAX_NESTED_OWNED_RECORD_DEPTH {
                    return NestedOwnedRecordAdmission::LimitExceeded;
                }
                let Some(declaration) = types.declaration(&name) else {
                    return NestedOwnedRecordAdmission::OutsideProfile;
                };
                saw_generic_instance |= !arguments.is_empty();
                if arguments.len() != declaration.type_parameters.len()
                    || arguments.iter().any(|argument| {
                        *argument != Type::Bytes
                            && !owned_byte_record_copy_field_is_admitted(argument)
                            && !matches!(argument, Type::Named { .. })
                    })
                {
                    return NestedOwnedRecordAdmission::OutsideProfile;
                }
                let TypeDeclarationKind::Record { fields } = &declaration.kind else {
                    return NestedOwnedRecordAdmission::OutsideProfile;
                };
                let identity = Type::Named {
                    name: name.clone(),
                    arguments: arguments.clone(),
                }
                .to_string();
                if !active.insert(identity.clone()) {
                    return NestedOwnedRecordAdmission::Recursive;
                }
                frames.push(Frame::LeaveRecord(identity));
                frames.push(Frame::Fields(declaration, fields, arguments, 0, depth));
            }
            Frame::Type(
                Type::I64
                | Type::I32
                | Type::Char
                | Type::U8
                | Type::Usize
                | Type::F32
                | Type::F64
                | Type::Bool,
                _,
            ) => unreachable!("admitted scalar handled above"),
            Frame::Type(
                Type::U32
                | Type::ArrayU8(_)
                | Type::String
                | Type::Str
                | Type::SliceU8
                | Type::StringMap
                | Type::OnceFunction
                | Type::OnceFunctionI64
                | Type::OnceFunctionI64Pair
                | Type::MutFunctionI64
                | Type::Function { .. },
                _,
            ) => {
                return NestedOwnedRecordAdmission::OutsideProfile;
            }
            Frame::Fields(declaration, fields, arguments, index, depth) => {
                let Some(field) = fields.get(index) else {
                    continue;
                };
                visited_fields += 1;
                if visited_fields > MAX_NESTED_OWNED_RECORD_FIELDS {
                    return NestedOwnedRecordAdmission::LimitExceeded;
                }
                frames.push(Frame::Fields(
                    declaration,
                    fields,
                    arguments.clone(),
                    index + 1,
                    depth,
                ));
                let Some(field_ty) =
                    TypeTable::substitute_variant_type(declaration, &arguments, &field.ty)
                else {
                    return NestedOwnedRecordAdmission::OutsideProfile;
                };
                frames.push(Frame::Type(field_ty, depth + 1));
            }
            Frame::LeaveRecord(identity) => {
                active.remove(&identity);
            }
        }
    }

    if owned_leaves == 0 && saw_generic_instance {
        NestedOwnedRecordAdmission::OutsideProfile
    } else if owned_leaves == 0 {
        NestedOwnedRecordAdmission::NoOwnedBytes
    } else {
        NestedOwnedRecordAdmission::Admitted
    }
}

pub(super) fn owned_byte_record_copy_field_is_admitted(ty: &Type) -> bool {
    matches!(
        ty,
        Type::I64
            | Type::I32
            | Type::U8
            | Type::Usize
            | Type::F32
            | Type::F64
            | Type::Char
            | Type::Bool
    )
}

pub(super) fn owned_byte_prelude_instance_is_admitted(name: &str, arguments: &[Type]) -> bool {
    matches!(
        (name, arguments),
        ("Option", [Type::Bytes])
            | (
                "Result",
                [
                    Type::Bytes,
                    Type::I64
                        | Type::I32
                        | Type::Char
                        | Type::U8
                        | Type::Usize
                        | Type::F32
                        | Type::F64
                        | Type::Bool
                ]
            )
            | (
                "Result",
                [
                    Type::I64
                        | Type::I32
                        | Type::U8
                        | Type::Usize
                        | Type::Char
                        | Type::F32
                        | Type::F64
                        | Type::Bool,
                    Type::Bytes
                ]
            )
            | ("Result", [Type::Bytes, Type::Bytes])
    ) || owned_string_prelude_instance_is_admitted(name, arguments)
}

/// Owned Prelude Strings v1, before resolution. The HIR twin is
/// `hir::collection_outcome::prelude_string_instance`.
pub(crate) fn owned_string_prelude_instance_is_admitted(name: &str, arguments: &[Type]) -> bool {
    match arguments {
        [Type::String] => name == "Option",
        [Type::String, other] | [other, Type::String] => {
            name == "Result"
                && (*other == Type::String || owned_byte_record_copy_field_is_admitted(other))
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod old;
