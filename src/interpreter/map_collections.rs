//! Closed typed collection semantics, with copied scalar/String entries.
use super::*;
use crate::map_ops::MapOp;
#[derive(Debug, PartialEq)]
pub(super) struct MapValue {
    pub(super) ty: ResolvedType,
    capacity: usize,
    entries: std::collections::VecDeque<(Value, Value)>,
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
// Only the first comparison is predicted. Even a stale hint after removal
// selects a valid index in the current slice, never a cached key or answer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Probe {
    First,
    Middle,
    Last,
}

impl Probe {
    pub(super) fn after_insert(index: usize, len: usize) -> Self {
        if index + 1 == len {
            Self::Last
        } else if index == 0 {
            Self::First
        } else {
            Self::Middle
        }
    }

    pub(super) fn search(
        mut self,
        mut high: usize,
        compare_at: impl Fn(usize) -> Result<std::cmp::Ordering, Flow>,
    ) -> Result<Result<usize, usize>, Flow> {
        let mut low = 0;
        while low < high {
            let at = match self {
                Self::First => low,
                Self::Last => high - 1,
                Self::Middle => low + (high - low) / 2,
            };
            self = Self::Middle;
            match compare_at(at)? {
                std::cmp::Ordering::Equal => return Ok(Ok(at)),
                std::cmp::Ordering::Less => low = at + 1,
                std::cmp::Ordering::Greater => high = at,
            }
        }
        Ok(Err(low))
    }
}

impl MapValue {
    fn find(&self, key: &Value) -> Result<Result<usize, usize>, Flow> {
        Probe::Middle.search(self.entries.len(), |i| compare(&self.entries[i].0, key))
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
                entries: std::collections::VecDeque::new(),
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
                .next_probe
                .search(map.entries.len(), |i| compare(&map.entries[i].0, &key))?;
            let mut value = if op == MapOp::SetInsert {
                Value::Bool(true)
            } else {
                values
                    .next()
                    .ok_or(Flow::Guard("missing collection value"))?
            };
            if let Ok(i) = position {
                if op == MapOp::Add {
                    let (Value::Int(old), Value::Int(increment)) = (&map.entries[i].1, &value)
                    else {
                        return Err(Flow::Guard("invalid collection addition"));
                    };
                    value = Value::Int(old.checked_add(*increment).ok_or_else(|| failure(4))?);
                }
                map.entries[i].1 = self.collection_atom_copy(&value)?;
            } else if let Err(i) = position {
                if map.entries.len() == map.capacity {
                    return Err(failure(1));
                }
                let key = self.collection_atom_copy(&key)?;
                let value = self.collection_atom_copy(&value)?;
                map.entries
                    .try_reserve(1)
                    .map_err(|_| super::string_operations::no_memory())?;
                map.entries.insert(i, (key, value));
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
                    .map(|i| &map.entries[i].1)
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
