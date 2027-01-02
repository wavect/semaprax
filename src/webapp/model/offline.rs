//! Bind the optional offline queue before emitting browser code. No new
//! stored columns, anonymous routes or alternate server write path.
use super::{owning_entity, shape_error, translate::js_string, Bound, Entity, Translator, Ty};
use crate::ast::{ExprKind, Function, ParamMode, Program, Type};
use crate::diagnostic::Diagnostic;
use std::collections::{BTreeMap, BTreeSet};

const HELP: &str = "declare a complete offline queue for a signed-in app with separate choice, device and target records, named fields and pure @id callbacks";
const SETTINGS: [&str; 6] = ["queue", "choices", "devices", "group", "sequence", "label"];

// Ordered argument types and the result. The host calls the translated
// function with positional arguments, never user-supplied JavaScript names.
const RULES: &[(&str, &[Ty], Ty)] = {
    use Ty::{Bool as B, Int as I, Str as S};
    &[
        ("text", &[S], S),
        ("revision", &[I, I], B),
        ("advance", &[I], I),
        ("first", &[I], I),
        ("next", &[I], I),
        ("valid", &[I], B),
        ("can_capture", &[I], B),
        ("capture", &[I], I),
        ("acknowledge", &[I, I], I),
        ("requeue", &[I, I, I], I),
        ("identity", &[I, I, I, I, I, I, I, I], I),
        ("row", &[I, I, I, I, I], B),
        ("refresh", &[I, I, I], I),
        ("publish", &[I, I], I),
        ("hold", &[I], I),
        ("may_capture", &[I, I, I, I, I], B),
        ("snapshot_valid", &[I, I], B),
        ("access", &[I], I),
        ("reply", &[I], I),
        ("preflight", &[I], I),
        ("reconcile", &[I, B, B], I),
    ]
};

fn refuse(f: &Function, reason: impl AsRef<str>) -> Vec<Diagnostic> {
    vec![shape_error(
        format!("invalid offline queue at `{}`: {}", f.name, reason.as_ref()),
        f.name_span,
        HELP,
    )]
}

fn setting(f: &Function) -> Result<&str, Vec<Diagnostic>> {
    let mut body = &f.body;
    while let ExprKind::Block { statements, tail } = &body.kind {
        if !statements.is_empty() {
            break;
        }
        body = tail;
    }
    match &body.kind {
        ExprKind::String(value)
            if f.params.is_empty()
                && f.requires.is_empty()
                && f.ensures.is_empty()
                && matches!(f.return_type, Type::String)
                && !value.is_empty() =>
        {
            return Ok(value)
        }
        _ => {}
    }
    Err(refuse(
        f,
        "expected a single nonempty string literal without parameters or contracts",
    ))
}

fn field(entity: &Entity, name: &str, ty: Ty, reference: Option<&str>) -> bool {
    entity
        .fields
        .iter()
        .any(|f| f.name == name && f.ty == ty && f.reference.as_deref() == reference)
}

fn validate(
    root: &Function,
    entities: &[Entity],
    account: usize,
    settings: &BTreeMap<&str, &str>,
) -> Result<(), Vec<Diagnostic>> {
    let entity = |role: &str| {
        entities
            .iter()
            .find(|e| e.path == settings[role])
            .ok_or_else(|| refuse(root, format!("unknown {role} entity")))
    };
    let user = &entities[account];
    let queue = entity("queue")?;
    let choices = entity("choices")?;
    let devices = entity("devices")?;
    let all = [user, queue, choices, devices];
    if all
        .map(|e| &e.path)
        .into_iter()
        .collect::<BTreeSet<_>>()
        .len()
        != all.len()
        || all
            .iter()
            .any(|e| !field(e, settings["group"], Ty::Int, None))
    {
        return Err(refuse(
            root,
            "expected four distinct entities with the declared i64 group field",
        ));
    }
    let refers = |e: &Entity, target: &Entity| {
        field(
            e,
            &format!("{}_id", target.path),
            Ty::Int,
            Some(&target.path),
        )
    };
    if !refers(devices, user)
        || ![devices, choices, user]
            .iter()
            .all(|target| refers(queue, target))
        || !field(choices, settings["label"], Ty::Str, None)
        || !field(queue, settings["sequence"], Ty::Int, None)
        || settings["sequence"] == settings["group"]
        || !queue.summary.iter().any(|key| {
            key == &format!("unique({}_id,{})", devices.path, settings["sequence"])
                || key == &format!("unique({},{}_id)", settings["sequence"], devices.path)
        })
        || queue.form.is_empty()
        || [queue, devices, choices]
            .iter()
            .any(|e| e.can_read.is_none())
        || queue.can_write.is_none()
    {
        return Err(refuse(
            root,
            "check references, label, sequence, form, unique key and read/write policies",
        ));
    }
    for f in &queue.fields {
        if let Some(path) = &f.reference {
            if ![devices, choices, user].iter().any(|e| e.path == *path) {
                return Err(refuse(
                    root,
                    "an unrelated reference cannot be resolved offline",
                ));
            }
        } else if !matches!(f.ty, Ty::Int | Ty::Enum(_)) {
            return Err(refuse(
                root,
                "only integers and variants can be entered offline",
            ));
        }
    }
    Ok(())
}

pub(super) fn bind<'a>(
    program: &'a Program,
    entities: &[Entity],
    account: Option<usize>,
    translator: &mut Translator<'a>,
) -> Result<Option<String>, Vec<Diagnostic>> {
    let Some(root) = program.functions.iter().find(|f| f.name == "offline_queue") else {
        return Ok(None);
    };
    let account = account.ok_or_else(|| refuse(root, "requires an account"))?;
    if entities.iter().any(Entity::projected) {
        return Err(refuse(
            root,
            "private projected routes cannot share a queue projection",
        ));
    }
    let mut functions = BTreeMap::new();
    for f in &program.functions {
        let Some(name) = f.name.strip_prefix("offline_") else {
            continue;
        };
        if owning_entity(entities, &f.name).is_some()
            || !f.explicit_id
            || !f.effects.is_empty()
            || !f.type_parameters.is_empty()
            || f.follows.is_some()
            || f.yields.is_some()
        {
            return Err(refuse(
                f,
                "use a distinct pure monomorphic function with an explicit @id",
            ));
        }
        functions.insert(name, f);
    }
    let missing = |name: &str| refuse(root, format!("missing offline_{name}"));
    let mut settings = BTreeMap::new();
    let mut properties = Vec::new();
    for name in SETTINGS {
        let f = functions.remove(name).ok_or_else(|| missing(name))?;
        let value = setting(f)?;
        settings.insert(name, value);
        properties.push(format!("{name}: {}", js_string(value)));
    }
    validate(root, entities, account, &settings)?;
    properties.push(format!("account: {}", js_string(&entities[account].path)));
    let mut callbacks = Vec::new();
    for &(name, args, ref result) in RULES {
        let f = functions.remove(name).ok_or_else(|| missing(name))?;
        if f.params.len() != args.len()
            || translator.scalar(&f.return_type).as_ref() != Some(result)
            || f.params.iter().zip(args).any(|(param, ty)| {
                param.mode != ParamMode::Value || translator.scalar(&param.ty).as_ref() != Some(ty)
            })
        {
            return Err(refuse(f, format!("expected {args:?} returning {result:?}")));
        }
        let params: Vec<_> = f
            .params
            .iter()
            .zip(args)
            .enumerate()
            .map(|(i, (param, ty))| Bound {
                name: param.name.clone(),
                js: format!("a{i}"),
                ty: ty.clone(),
                field: false,
            })
            .collect();
        let signature = params
            .iter()
            .map(|b| b.js.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        let (body, _) = translator.body(f, &params)?;
        callbacks.push(format!("  {name}: ({signature}) => {body}"));
    }
    if let Some(f) = functions.values().next() {
        return Err(refuse(f, "unknown offline callback"));
    }
    Ok(Some(format!(
        "const queueConfig = {{ {} }};\nconst queueRules = {{\n{}\n}};\n",
        properties.join(", "),
        callbacks.join(",\n")
    )))
}
