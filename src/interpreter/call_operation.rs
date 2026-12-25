//! Which compiler-owned operation a call names.
//!
//! An ordinary call is most often to a function of the program, whose identity
//! is not below `core.`, so it is decided by one prefix. Below `core.` the
//! family is tried first that the identity spells. A miss there asks every
//! family in the order that gave each identity its operation before.
use crate::{
    box_ops, byte_ops, host_io_ops, iterator_ops, list_ops, map_ops, str_ops, string_ops, vec_ops,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum CallOperation {
    Map(map_ops::MapOp),
    String(string_ops::StringOp),
    Str(str_ops::StrOp),
    Byte(byte_ops::ByteOp),
    Iterator(iterator_ops::IteratorOp),
    List(list_ops::ListOp),
    Vec(vec_ops::VecOp),
    Box(box_ops::BoxOp),
    HostIo,
}

pub(super) fn of(callee: &str) -> Option<CallOperation> {
    let family = callee.strip_prefix("core.")?.split('.').next()?;
    let spelled = match family {
        "string" | "num" | "map" => string_ops::by_id(callee).map(CallOperation::String),
        "vec" => vec_ops::by_id(callee).map(CallOperation::Vec),
        "str" => str_ops::by_id(callee).map(CallOperation::Str),
        "bytes" => byte_ops::by_id(callee).map(CallOperation::Byte),
        "collection" => map_ops::by_id(callee).map(CallOperation::Map),
        _ => None,
    };
    spelled.or_else(|| any(callee))
}

fn any(callee: &str) -> Option<CallOperation> {
    map_ops::by_id(callee)
        .map(CallOperation::Map)
        .or_else(|| string_ops::by_id(callee).map(CallOperation::String))
        .or_else(|| str_ops::by_id(callee).map(CallOperation::Str))
        .or_else(|| byte_ops::by_id(callee).map(CallOperation::Byte))
        .or_else(|| iterator_ops::by_id(callee).map(CallOperation::Iterator))
        .or_else(|| list_ops::by_id(callee).map(CallOperation::List))
        .or_else(|| vec_ops::by_id(callee).map(CallOperation::Vec))
        .or_else(|| box_ops::by_id(callee).map(CallOperation::Box))
        .or_else(|| host_io_ops::by_id(callee).map(|_| CallOperation::HostIo))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_family_of_an_identity_gives_the_operation_that_every_family_gives() {
        use string_ops::StringOp;
        let strings = StringOp::ALL
            .into_iter()
            .chain(StringOp::TEXT_TOOLKIT)
            .chain(StringOp::COLLECTIONS)
            .chain(StringOp::CONVERSIONS)
            .chain(StringOp::BITWISE)
            .chain(StringOp::FLOAT_FUNCTIONS)
            .chain(StringOp::INTEGER_FUNCTIONS)
            .chain([StringOp::Take, StringOp::FromUtf8, StringOp::MapRemove])
            .map(|op| op.id());
        let mut seen = 0;
        for id in strings
            .chain(vec_ops::ALL.into_iter().map(|op| op.id()))
            .chain(map_ops::MapOp::ALL.into_iter().map(|op| op.id()))
            .chain(list_ops::ALL.into_iter().map(|op| op.id()))
            .chain(iterator_ops::ALL.into_iter().map(|op| op.id()))
            .chain(box_ops::ALL.into_iter().map(|op| op.id()))
            .chain([
                byte_ops::LEN_ID,
                byte_ops::STRING_AS_STR_ID,
                byte_ops::STR_AS_BYTES_ID,
                byte_ops::ARRAY_AS_SLICE_ID,
                str_ops::LEN_BYTES_ID,
                str_ops::CHAR_AT_ID,
                host_io_ops::STDOUT_WRITE_ID,
                vec_ops::string_slot::ID,
            ])
        {
            assert_eq!(of(id), any(id), "{id}");
            assert!(of(id).is_some(), "{id}");
            seen += 1;
        }
        assert!(seen >= 90);
        for id in ["app.main", "core", "core.", "core.vec.none", "corevec.len"] {
            assert_eq!(of(id), None, "{id}");
            assert_eq!(any(id), None, "{id}");
        }
    }
}
