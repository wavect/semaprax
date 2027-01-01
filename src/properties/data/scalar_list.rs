//! Bounded typed Copy-vector samples, represented by exact scalar bits.
use super::*;
use crate::hir::ResolvedType;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::properties) enum Element {
    I32,
    U8,
    Usize,
    Char,
    F32,
    F64,
}

#[derive(Clone, Debug, PartialEq)]
pub(in crate::properties) struct ScalarList {
    kind: Element,
    pub(in crate::properties) words: Arc<[u64]>,
}

pub(in crate::properties) fn kind(ty: &Type) -> Option<Element> {
    match ty {
        Type::I32 => Some(Element::I32),
        Type::U8 => Some(Element::U8),
        Type::Usize => Some(Element::Usize),
        Type::Char => Some(Element::Char),
        Type::F32 => Some(Element::F32),
        Type::F64 => Some(Element::F64),
        _ => None,
    }
}
fn scalar(k: Element) -> InputKind {
    match k {
        Element::I32 => InputKind::Int32,
        Element::U8 => InputKind::Uint8,
        Element::Usize => InputKind::Usize,
        Element::Char => InputKind::Char,
        Element::F32 => InputKind::Float32,
        Element::F64 => InputKind::Float64,
    }
}
fn word(value: Value) -> u64 {
    match value {
        Value::Int32(v) => v as u32 as u64,
        Value::Uint8(v) => v as u64,
        Value::Usize(v) => v,
        Value::Char(v) => v as u64,
        Value::Float32(v) => v.to_bits() as u64,
        Value::Float64(v) => v.to_bits(),
        _ => unreachable!("only fixed scalar input kinds"),
    }
}
pub(in crate::properties) fn fixed_len(k: Element) -> usize {
    1 + scalar(k).lattice_len()
        + match k {
            Element::Char => 2,
            Element::F32 | Element::F64 => 3,
            _ => 0,
        }
        + 3
}
pub(in crate::properties) fn sample(k: Element, state: &mut u64, index: usize) -> Value {
    let ty = scalar(k);
    let mut values = Vec::new();
    if index == 0 {
        // Every element kind begins with the empty vector.
    } else if index <= ty.lattice_len() {
        values.push(word(input_value(ty, state, index - 1)));
    } else if k == Element::Char && index <= ty.lattice_len() + 2 {
        values.push(if index == ty.lattice_len() + 1 {
            0xd7ff
        } else {
            0xe000
        });
    } else if matches!(k, Element::F32 | Element::F64) && index <= ty.lattice_len() + 3 {
        let edge = index - ty.lattice_len();
        values.push(match (k, edge) {
            (Element::F32, 1) => (-0.0f32).to_bits() as u64,
            (Element::F32, 2) => 1,
            (Element::F32, _) => 0x80000001,
            (Element::F64, 1) => (-0.0f64).to_bits(),
            (Element::F64, 2) => 1,
            _ => 0x8000000000000001,
        });
    } else if index < fixed_len(k) {
        let first = word(input_value(ty, state, 0));
        let second = word(input_value(ty, state, 1));
        match fixed_len(k) - index {
            3 => values.extend([first, second]),
            2 => values.extend([second, first]),
            _ => values.extend([first; 16]),
        }
    } else {
        let length = splitmix64(state) % 17;
        for _ in 0..length {
            values.push(word(input_value(ty, state, ty.lattice_len())));
        }
    }
    Value::ScalarList(ScalarList {
        kind: k,
        words: values.into(),
    })
}
fn literal_float(text: String, suffix: &str) -> String {
    let mut text = text;
    if !text.contains('.') {
        if let Some(at) = text.find(['e', 'E']) {
            text.insert_str(at, ".0");
        } else {
            text.push_str(".0");
        }
    }
    format!("{text}{suffix}")
}
pub(in crate::properties) fn render(list: &ScalarList) -> String {
    let items = list
        .words
        .iter()
        .map(|&w| match list.kind {
            Element::I32 => format!("{}i32", w as u32 as i32),
            Element::U8 => format!("{}u8", w as u8),
            Element::Usize => format!("{w}usize"),
            Element::Char => crate::format::canonical_char(w as u32),
            Element::F32 => literal_float(format!("{:?}", f32::from_bits(w as u32)), "f32"),
            Element::F64 => literal_float(format!("{:?}", f64::from_bits(w)), ""),
        })
        .collect::<Vec<_>>();
    // Byte lists have a distinct array literal with priority over Vec.
    if list.kind == Element::U8 {
        format!("vec_of<u8>({})", items.join(", "))
    } else {
        format!("[{}]", items.join(", "))
    }
}
pub(in crate::properties) fn argument(list: &ScalarList) -> CaseArgument {
    let element = match list.kind {
        Element::I32 => ResolvedType::I32,
        Element::U8 => ResolvedType::U8,
        Element::Usize => ResolvedType::Usize,
        Element::Char => ResolvedType::Char,
        Element::F32 => ResolvedType::F32,
        Element::F64 => ResolvedType::F64,
    };
    let values = list
        .words
        .iter()
        .map(|&w| match list.kind {
            Element::I32 => ArgumentValue::Int32(w as u32 as i32),
            Element::U8 => ArgumentValue::Uint8(w as u8),
            Element::Usize => ArgumentValue::Usize(w),
            Element::Char => ArgumentValue::Char(w as u32),
            Element::F32 => ArgumentValue::Float32(f32::from_bits(w as u32)),
            Element::F64 => ArgumentValue::Float64(f64::from_bits(w)),
        })
        .collect();
    CaseArgument::ScalarList { element, values }
}
pub(in crate::properties) fn without(list: &ScalarList, start: usize, count: usize) -> ScalarList {
    ScalarList {
        kind: list.kind,
        words: list
            .words
            .iter()
            .enumerate()
            .filter(|(i, _)| *i < start || *i >= start + count)
            .map(|(_, v)| *v)
            .collect(),
    }
}
pub(in crate::properties) fn plainer(
    list: &ScalarList,
    index: usize,
    step: u32,
) -> Option<ScalarList> {
    if step != 0 || list.words[index] == 0 {
        return None;
    }
    let mut words = list.words.to_vec();
    words[index] = 0;
    Some(ScalarList {
        kind: list.kind,
        words: words.into(),
    })
}
