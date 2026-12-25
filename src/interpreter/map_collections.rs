//! Closed typed collection semantics, with copied scalar/String entries.
use super::sorted_rows::{Probe, SortedRows};
use super::*;
use crate::map_ops::MapOp;
#[derive(Debug, PartialEq)]
pub(super) struct MapValue {
    pub(super) ty: ResolvedType,
    capacity: usize,
    entries: SortedRows<(Value, Value)>,
    next_probe: Probe,
}
fn compare(a: &Value, b: &Value) -> Result<std::cmp::Ordering, Flow> {
    Ok(match (a, b) {
        (Value::String(a), Value::String(b)) => a.as_bytes().cmp(b.as_bytes()),
        (Value::Int(a), Value::Int(b)) => a.cmp(b),
        (Value::Bool(a), Value::Bool(b)) => a.cmp(b),
        _ => return Err(Flow::Guard("invalid typed collection key")),
    })
}
impl MapValue {
    fn find(&self, key: &Value) -> Result<Result<usize, usize>, Flow> {
        self.entries
            .search(Probe::Middle, |entry| compare(&entry.0, key))
    }
}
fn failure(code: u32) -> Flow {
    Flow::Failure(
        NormalizedStatus::try_new(
            crate::map_ops::STATUS_DOMAIN,
            code,
            StatusClass::Adapter,
            Retryability::Known(false),
        )
        .expect("compiler-owned map v2 status is valid"),
    )
}
impl Evaluator<'_> {
    fn collection_atom_copy(&mut self, atom: &Value) -> Result<Value, Flow> {
        Ok(match atom {
            Value::String(s) => Value::String(self.materialize_utf8_copy(s)?),
            Value::Int(v) => Value::Int(*v),
            Value::Int32(v) => Value::Int32(*v),
            Value::Uint8(v) => Value::Uint8(*v),
            Value::Usize(v) => Value::Usize(*v),
            Value::Char(v) => Value::Char(*v),
            Value::Float32(v) => Value::Float32(*v),
            Value::Float64(v) => Value::Float64(*v),
            Value::Bool(v) => Value::Bool(*v),
            _ => return Err(Flow::Guard("invalid typed collection atom")),
        })
    }
    pub(super) fn evaluate_typed_map(
        &mut self,
        op: MapOp,
        types: &[ResolvedType],
        args: &[ResolvedExpr],
        environment: &mut Environment,
        depth: usize,
    ) -> Result<Value, Flow> {
        if let Some(legacy) = op.legacy(types) {
            return self.evaluate_string_op(legacy, args, environment, depth);
        }
        self.charge()?;
        let creates = matches!(op, MapOp::New | MapOp::SetNew);
        // An update takes the collection it reopens; every other use borrows it.
        let borrows = !creates && !op.reopens();
        let mut values = Vec::with_capacity(args.len());
        for arg in args {
            if borrows && crate::map_ops::is_typed_collection(&arg.ty) {
                if let ResolvedExprKind::Place(place) = &arg.kind {
                    values.push(
                        self.lookup_place(environment, place)?
                            .ok_or(Flow::Guard("borrowed collection unavailable"))?,
                    );
                    continue;
                }
            }
            values.push(self.evaluate(arg, environment, depth)?);
        }
        if creates {
            let (_, result) = op
                .operand_signature(types)
                .ok_or(Flow::Guard("invalid typed collection signature"))?;
            let [Value::Usize(capacity)] = values.as_slice() else {
                return Err(Flow::Guard("invalid collection capacity"));
            };
            if *capacity > crate::map_ops::MAX_CAPACITY {
                return Err(failure(3));
            }
            return Ok(Value::Collection(Arc::new(MapValue {
                ty: result,
                capacity: *capacity as usize,
                entries: SortedRows::new(),
                next_probe: Probe::Middle,
            })));
        }
        if op.reopens() {
            let mut values = values.into_iter();
            let Some(Value::Collection(mut owner)) = values.next() else {
                return Err(Flow::Guard("missing owned collection"));
            };
            let key = values.next().ok_or(Flow::Guard("missing collection key"))?;
            // The sole owner is updated in place, so an update has no carrier to
            // allocate.
            let map = Arc::get_mut(&mut owner).ok_or(Flow::Guard("aliased owned collection"))?;
            if matches!(op, MapOp::Remove | MapOp::SetRemove) {
                if let Ok(i) = map.find(&key)? {
                    map.entries.remove(i);
                }
                return Ok(Value::Collection(owner));
            }
            let position = map
                .entries
                .search(map.next_probe, |entry| compare(&entry.0, &key))?;
            let mut value = if op == MapOp::SetInsert {
                Value::Bool(true)
            } else {
                values
                    .next()
                    .ok_or(Flow::Guard("missing collection value"))?
            };
            if let Ok(i) = position {
                let Some((_, held)) = map.entries.get_mut(i) else {
                    return Err(Flow::Guard("missing collection entry"));
                };
                if op == MapOp::Add {
                    let (Value::Int(old), Value::Int(increment)) = (&*held, &value) else {
                        return Err(Flow::Guard("invalid collection addition"));
                    };
                    value = Value::Int(old.checked_add(*increment).ok_or_else(|| failure(4))?);
                }
                *held = self.collection_atom_copy(&value)?;
            } else if let Err(i) = position {
                if map.entries.len() == map.capacity {
                    return Err(failure(1));
                }
                let key = self.collection_atom_copy(&key)?;
                let value = self.collection_atom_copy(&value)?;
                map.entries
                    .insert(i, (key, value))
                    .ok_or_else(super::string_operations::no_memory)?;
                map.next_probe = Probe::after_insert(i, map.entries.len());
            }
            return Ok(Value::Collection(owner));
        }
        let Some(Value::Collection(map)) = values.first() else {
            return Err(Flow::Guard("missing borrowed collection"));
        };
        match op {
            MapOp::Len | MapOp::SetLen => Ok(Value::Usize(map.entries.len() as u64)),
            MapOp::Has | MapOp::SetHas => Ok(Value::Bool(map.find(&values[1])?.is_ok())),
            MapOp::GetOr => {
                let value = map
                    .find(&values[1])?
                    .ok()
                    .and_then(|i| map.entries.get(i))
                    .map(|entry| &entry.1)
                    .unwrap_or(&values[2]);
                self.collection_atom_copy(value)
            }
            MapOp::KeyAt | MapOp::ValueAt | MapOp::SetKeyAt => {
                let Value::Usize(index) = values[1] else {
                    return Err(Flow::Guard("invalid collection index"));
                };
                let entry = map.entries.get(index as usize).ok_or_else(|| failure(2))?;
                self.collection_atom_copy(if op == MapOp::ValueAt {
                    &entry.1
                } else {
                    &entry.0
                })
            }
            _ => Err(Flow::Guard("invalid collection read")),
        }
    }
}
