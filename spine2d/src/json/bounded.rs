use std::fmt;
use std::marker::PhantomData;

use indexmap::IndexMap;
use serde::de::{
    self, Deserialize, DeserializeOwned, DeserializeSeed, Deserializer, MapAccess, SeqAccess,
    Visitor,
};

use crate::{Error, LoadBudget, LoadLimits};

/// Carries a mutable [`LoadBudget`] and first structured abort [`Error`] through `serde`
/// [`DeserializeSeed`] visitors so streaming JSON deserialization fails fast at `limit + 1`
/// while preserving structured [`Error::LimitExceeded`] / [`Error::JsonParse`] variants.
pub(crate) struct JsonBudget {
    budget: LoadBudget,
    error: Option<Error>,
}

impl JsonBudget {
    pub(crate) fn new(limits: LoadLimits) -> Self {
        Self {
            budget: LoadBudget::new(limits),
            error: None,
        }
    }

    pub(crate) fn limits(&self) -> &LoadLimits {
        self.budget.limits()
    }

    pub(crate) fn into_budget(self) -> LoadBudget {
        self.budget
    }

    pub(crate) fn take_error(&mut self) -> Option<Error> {
        self.error.take()
    }

    pub(crate) fn fail<E: de::Error>(&mut self, err: Error) -> E {
        if self.error.is_none() {
            self.error = Some(err);
        }
        E::custom("json load aborted")
    }

    pub(crate) fn check_count<E: de::Error>(
        &mut self,
        limit: &'static str,
        actual: usize,
        max: usize,
        context: &str,
    ) -> Result<(), E> {
        if let Err(err) = self.budget.check_count(limit, actual, max, context) {
            return Err(self.fail(err));
        }
        Ok(())
    }

    pub(crate) fn charge_bytes<E: de::Error>(
        &mut self,
        bytes: usize,
        context: &str,
    ) -> Result<(), E> {
        if let Err(err) = self.budget.charge_bytes(bytes, context) {
            return Err(self.fail(err));
        }
        Ok(())
    }

    pub(crate) fn charge_elements<T, E: de::Error>(
        &mut self,
        count: usize,
        context: &str,
    ) -> Result<(), E> {
        if let Err(err) = self.budget.charge_elements::<T>(count, context) {
            return Err(self.fail(err));
        }
        Ok(())
    }

    pub(crate) fn charge_str<E: de::Error>(&mut self, s: &str, context: &str) -> Result<(), E> {
        if !s.is_empty() {
            self.charge_bytes(s.len(), context)?;
        }
        Ok(())
    }

    pub(crate) fn charge_opt_str<E: de::Error>(
        &mut self,
        s: Option<&str>,
        context: &str,
    ) -> Result<(), E> {
        if let Some(s) = s {
            self.charge_str(s, context)?;
        }
        Ok(())
    }
}

/// Optional count ceiling enforced before deserializing each element of a sequence or map.
#[derive(Clone, Copy, Debug)]
pub(crate) struct CountLimit {
    pub(crate) limit: &'static str,
    pub(crate) max: usize,
}

/// Deserializes `Option<S::Value>` using seed `S`, mapping JSON `null` to `Ok(None)`.
pub(crate) struct OptSeed<S>(pub(crate) S);

impl<'de, S> DeserializeSeed<'de> for OptSeed<S>
where
    S: DeserializeSeed<'de>,
{
    type Value = Option<S::Value>;

    fn deserialize<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct OptVisitor<S>(S);

        impl<'de, S> Visitor<'de> for OptVisitor<S>
        where
            S: DeserializeSeed<'de>,
        {
            type Value = Option<S::Value>;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("an optional value")
            }

            fn visit_none<E: de::Error>(self) -> Result<Self::Value, E> {
                Ok(None)
            }

            fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
                Ok(None)
            }

            fn visit_some<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
            where
                D: Deserializer<'de>,
            {
                self.0.deserialize(deserializer).map(Some)
            }
        }

        deserializer.deserialize_option(OptVisitor(self.0))
    }
}

/// Deserializes a `String` and immediately charges its byte length to [`JsonBudget`].
pub(crate) struct BudgetedStringSeed<'a> {
    pub(crate) state: &'a mut JsonBudget,
    pub(crate) context: &'a str,
}

impl<'de> DeserializeSeed<'de> for BudgetedStringSeed<'_> {
    type Value = String;

    fn deserialize<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: Deserializer<'de>,
    {
        let s = String::deserialize(deserializer)?;
        self.state.charge_str(&s, self.context)?;
        Ok(s)
    }
}

/// Streams a JSON array of `String`s charging each string's bytes and an optional fixed element
/// cost `ChargeT` per entry.
pub(crate) struct BoundedStringVecSeed<'a, ChargeT = String> {
    pub(crate) state: &'a mut JsonBudget,
    pub(crate) context: &'a str,
    pub(crate) _marker: PhantomData<fn() -> ChargeT>,
}

impl<'a, ChargeT> BoundedStringVecSeed<'a, ChargeT> {
    pub(crate) fn new(state: &'a mut JsonBudget, context: &'a str) -> Self {
        Self {
            state,
            context,
            _marker: PhantomData,
        }
    }
}

impl<'de, ChargeT> DeserializeSeed<'de> for BoundedStringVecSeed<'_, ChargeT> {
    type Value = Vec<String>;

    fn deserialize<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct SeqVisitor<'a, ChargeT> {
            state: &'a mut JsonBudget,
            context: &'a str,
            _marker: PhantomData<fn() -> ChargeT>,
        }

        impl<'de, ChargeT> Visitor<'de> for SeqVisitor<'_, ChargeT> {
            type Value = Vec<String>;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a JSON array of strings")
            }

            fn visit_seq<A>(self, mut seq: A) -> Result<Self::Value, A::Error>
            where
                A: SeqAccess<'de>,
            {
                let mut out = Vec::new();
                while let Some(s) = seq.next_element_seed(GuardedItemSeed::<String> {
                    state: self.state,
                    context: self.context,
                    next_index: out.len() + 1,
                    count_limit: None,
                    charge_size: std::mem::size_of::<ChargeT>(),
                    _marker: PhantomData,
                })? {
                    self.state.charge_str(&s, self.context)?;
                    out.push(s);
                }
                Ok(out)
            }
        }

        deserializer.deserialize_seq(SeqVisitor::<ChargeT> {
            state: self.state,
            context: self.context,
            _marker: PhantomData,
        })
    }
}

/// Streams a JSON array of primitive numbers (`f32`, `u32`, etc.) while enforcing `max_decoded_bytes`
/// before deserializing each element.
pub(crate) struct BoundedCopyVecSeed<'a, T> {
    pub(crate) state: &'a mut JsonBudget,
    pub(crate) context: &'a str,
    pub(crate) _marker: PhantomData<fn() -> T>,
}

impl<'a, T> BoundedCopyVecSeed<'a, T> {
    pub(crate) fn new(state: &'a mut JsonBudget, context: &'a str) -> Self {
        Self {
            state,
            context,
            _marker: PhantomData,
        }
    }
}

impl<'de, T: Copy + DeserializeOwned> DeserializeSeed<'de> for BoundedCopyVecSeed<'_, T> {
    type Value = Vec<T>;

    fn deserialize<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct SeqVisitor<'a, T> {
            state: &'a mut JsonBudget,
            context: &'a str,
            _marker: PhantomData<fn() -> T>,
        }

        impl<'de, T: Copy + DeserializeOwned> Visitor<'de> for SeqVisitor<'_, T> {
            type Value = Vec<T>;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a JSON array of numbers")
            }

            fn visit_seq<A>(self, mut seq: A) -> Result<Self::Value, A::Error>
            where
                A: SeqAccess<'de>,
            {
                let mut out = Vec::new();
                while let Some(v) = seq.next_element_seed(GuardedItemSeed::<T> {
                    state: self.state,
                    context: self.context,
                    next_index: out.len() + 1,
                    count_limit: None,
                    charge_size: std::mem::size_of::<T>(),
                    _marker: PhantomData,
                })? {
                    out.push(v);
                }
                Ok(out)
            }
        }

        deserializer.deserialize_seq(SeqVisitor::<T> {
            state: self.state,
            context: self.context,
            _marker: PhantomData,
        })
    }
}

/// Streams a JSON array of mesh UV coordinates `[u0, v0, u1, v1, ...]` enforcing
/// `max_vertices_per_attachment` (at vertex `max + 1`, i.e., float index `2 * max + 1`) and
/// `max_decoded_bytes` during deserialization.
pub(crate) struct BoundedMeshUvsSeed<'a> {
    pub(crate) state: &'a mut JsonBudget,
    pub(crate) context: &'a str,
}

impl<'de> DeserializeSeed<'de> for BoundedMeshUvsSeed<'_> {
    type Value = Vec<f32>;

    fn deserialize<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct UvsVisitor<'a> {
            state: &'a mut JsonBudget,
            context: &'a str,
        }

        impl<'de> Visitor<'de> for UvsVisitor<'_> {
            type Value = Vec<f32>;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a JSON array of UV floats")
            }

            fn visit_seq<A>(self, mut seq: A) -> Result<Self::Value, A::Error>
            where
                A: SeqAccess<'de>,
            {
                let max_verts = self.state.limits().max_vertices_per_attachment;
                let mut out = Vec::new();
                while let Some(v) = seq.next_element_seed(MeshUvElemSeed {
                    state: self.state,
                    context: self.context,
                    next_len: out.len() + 1,
                    max_verts,
                })? {
                    out.push(v);
                }
                Ok(out)
            }
        }

        struct MeshUvElemSeed<'a> {
            state: &'a mut JsonBudget,
            context: &'a str,
            next_len: usize,
            max_verts: usize,
        }

        impl<'de> DeserializeSeed<'de> for MeshUvElemSeed<'_> {
            type Value = f32;

            fn deserialize<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
            where
                D: Deserializer<'de>,
            {
                // Preserve odd-length JsonParse when len == 2 * max_verts + 1; abort as soon as
                // vertex (max_verts + 1) completes (next_len / 2 > max_verts).
                let verts = self.next_len / 2;
                if verts > self.max_verts {
                    self.state.check_count(
                        "max_vertices_per_attachment",
                        verts,
                        self.max_verts,
                        self.context,
                    )?;
                }
                self.state
                    .charge_bytes(std::mem::size_of::<f32>(), self.context)?;
                f32::deserialize(deserializer)
            }
        }

        deserializer.deserialize_seq(UvsVisitor {
            state: self.state,
            context: self.context,
        })
    }
}

/// Element seed that enforces `count_limit` and charges `charge_size` BEFORE deserializing the
/// element itself, guaranteeing fail-fast behavior on the first token of item `max + 1`.
pub(crate) struct GuardedItemSeed<'a, T> {
    pub(crate) state: &'a mut JsonBudget,
    pub(crate) context: &'a str,
    pub(crate) next_index: usize,
    pub(crate) count_limit: Option<CountLimit>,
    pub(crate) charge_size: usize,
    pub(crate) _marker: PhantomData<fn() -> T>,
}

impl<'de, T: DeserializeOwned> DeserializeSeed<'de> for GuardedItemSeed<'_, T> {
    type Value = T;

    fn deserialize<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: Deserializer<'de>,
    {
        if let Some(limit) = self.count_limit {
            self.state
                .check_count(limit.limit, self.next_index, limit.max, self.context)?;
        }
        if self.charge_size > 0 {
            self.state.charge_bytes(self.charge_size, self.context)?;
        }
        T::deserialize(deserializer)
    }
}

/// Streams a JSON array of `DeserializeOwned` records, enforcing an optional count limit and
/// charging `size_of::<ChargeT>()` plus a custom string/payload fee for each item.
pub(crate) struct BoundedRecordVecSeed<'a, T, ChargeT = T> {
    pub(crate) state: &'a mut JsonBudget,
    pub(crate) context: &'a str,
    pub(crate) count_limit: Option<CountLimit>,
    pub(crate) extra_charge: fn(&T, &mut JsonBudget, &str) -> Result<(), Error>,
    pub(crate) _marker: PhantomData<fn() -> (T, ChargeT)>,
}

impl<'a, T, ChargeT> BoundedRecordVecSeed<'a, T, ChargeT> {
    pub(crate) fn new(
        state: &'a mut JsonBudget,
        context: &'a str,
        count_limit: Option<CountLimit>,
        extra_charge: fn(&T, &mut JsonBudget, &str) -> Result<(), Error>,
    ) -> Self {
        Self {
            state,
            context,
            count_limit,
            extra_charge,
            _marker: PhantomData,
        }
    }
}

impl<'de, T: DeserializeOwned, ChargeT> DeserializeSeed<'de>
    for BoundedRecordVecSeed<'_, T, ChargeT>
{
    type Value = Vec<T>;

    fn deserialize<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct SeqVisitor<'a, T, ChargeT> {
            state: &'a mut JsonBudget,
            context: &'a str,
            count_limit: Option<CountLimit>,
            extra_charge: fn(&T, &mut JsonBudget, &str) -> Result<(), Error>,
            _marker: PhantomData<fn() -> (T, ChargeT)>,
        }

        impl<'de, T: DeserializeOwned, ChargeT> Visitor<'de> for SeqVisitor<'_, T, ChargeT> {
            type Value = Vec<T>;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a JSON array")
            }

            fn visit_seq<A>(self, mut seq: A) -> Result<Self::Value, A::Error>
            where
                A: SeqAccess<'de>,
            {
                let mut out = Vec::new();
                while let Some(item) = seq.next_element_seed(GuardedItemSeed::<T> {
                    state: self.state,
                    context: self.context,
                    next_index: out.len() + 1,
                    count_limit: self.count_limit,
                    charge_size: std::mem::size_of::<ChargeT>(),
                    _marker: PhantomData,
                })? {
                    if let Err(err) = (self.extra_charge)(&item, self.state, self.context) {
                        return Err(self.state.fail(err));
                    }
                    out.push(item);
                }
                Ok(out)
            }
        }

        deserializer.deserialize_seq(SeqVisitor::<T, ChargeT> {
            state: self.state,
            context: self.context,
            count_limit: self.count_limit,
            extra_charge: self.extra_charge,
            _marker: PhantomData,
        })
    }
}

/// Streams a JSON object into an `IndexMap<String, T>` for `DeserializeOwned` values, checking an
/// optional count limit before reading each key/value and charging key bytes + `ChargeT` + extra.
pub(crate) struct BoundedRecordMapSeed<'a, T, ChargeT = T> {
    pub(crate) state: &'a mut JsonBudget,
    pub(crate) context: &'a str,
    pub(crate) count_limit: Option<CountLimit>,
    pub(crate) extra_charge: fn(&T, &mut JsonBudget, &str) -> Result<(), Error>,
    pub(crate) _marker: PhantomData<fn() -> (T, ChargeT)>,
}

impl<'a, T, ChargeT> BoundedRecordMapSeed<'a, T, ChargeT> {
    pub(crate) fn new(
        state: &'a mut JsonBudget,
        context: &'a str,
        count_limit: Option<CountLimit>,
        extra_charge: fn(&T, &mut JsonBudget, &str) -> Result<(), Error>,
    ) -> Self {
        Self {
            state,
            context,
            count_limit,
            extra_charge,
            _marker: PhantomData,
        }
    }
}

impl<'de, T: DeserializeOwned, ChargeT> DeserializeSeed<'de>
    for BoundedRecordMapSeed<'_, T, ChargeT>
{
    type Value = IndexMap<String, T>;

    fn deserialize<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct MapVisitor<'a, T, ChargeT> {
            state: &'a mut JsonBudget,
            context: &'a str,
            count_limit: Option<CountLimit>,
            extra_charge: fn(&T, &mut JsonBudget, &str) -> Result<(), Error>,
            _marker: PhantomData<fn() -> (T, ChargeT)>,
        }

        impl<'de, T: DeserializeOwned, ChargeT> Visitor<'de> for MapVisitor<'_, T, ChargeT> {
            type Value = IndexMap<String, T>;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a JSON object")
            }

            fn visit_map<A>(self, mut map: A) -> Result<Self::Value, A::Error>
            where
                A: MapAccess<'de>,
            {
                let mut out = IndexMap::new();
                let mut entries_seen = 0usize;
                while let Some(key) = map.next_key_seed(GuardedKeySeed {
                    state: self.state,
                    context: self.context,
                    next_index: entries_seen + 1,
                    count_limit: self.count_limit,
                })? {
                    entries_seen += 1;
                    self.state
                        .charge_bytes(std::mem::size_of::<ChargeT>(), self.context)?;
                    let val: T = map.next_value()?;
                    if let Err(err) = (self.extra_charge)(&val, self.state, self.context) {
                        return Err(self.state.fail(err));
                    }
                    out.insert(key, val);
                }
                Ok(out)
            }
        }

        deserializer.deserialize_map(MapVisitor::<T, ChargeT> {
            state: self.state,
            context: self.context,
            count_limit: self.count_limit,
            extra_charge: self.extra_charge,
            _marker: PhantomData,
        })
    }
}

/// Map key seed that checks `count_limit` BEFORE reading the key and charges the key's byte length
/// plus `size_of::<String>()` into [`JsonBudget`].
pub(crate) struct GuardedKeySeed<'a> {
    pub(crate) state: &'a mut JsonBudget,
    pub(crate) context: &'a str,
    pub(crate) next_index: usize,
    pub(crate) count_limit: Option<CountLimit>,
}

impl<'de> DeserializeSeed<'de> for GuardedKeySeed<'_> {
    type Value = String;

    fn deserialize<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: Deserializer<'de>,
    {
        if let Some(limit) = self.count_limit {
            self.state
                .check_count(limit.limit, self.next_index, limit.max, self.context)?;
        }
        let key = String::deserialize(deserializer)?;
        self.state.charge_bytes(
            std::mem::size_of::<String>().saturating_add(key.len()),
            self.context,
        )?;
        Ok(key)
    }
}

/// Helper used by `extra_charge` callbacks that need to charge bytes directly via `LoadBudget`.
pub(crate) fn charge_bytes_direct(
    state: &mut JsonBudget,
    bytes: usize,
    context: &str,
) -> Result<(), Error> {
    if bytes > 0 {
        state.budget.charge_bytes(bytes, context)?;
    }
    Ok(())
}

/// Helper used by `extra_charge` callbacks that need to charge string bytes directly via `LoadBudget`.
pub(crate) fn charge_str_direct(
    state: &mut JsonBudget,
    s: &str,
    context: &str,
) -> Result<(), Error> {
    charge_bytes_direct(state, s.len(), context)
}

pub(crate) fn charge_opt_str_direct(
    state: &mut JsonBudget,
    s: Option<&str>,
    context: &str,
) -> Result<(), Error> {
    if let Some(s) = s {
        charge_str_direct(state, s, context)?;
    }
    Ok(())
}

pub(crate) fn no_extra_charge<T>(_: &T, _: &mut JsonBudget, _: &str) -> Result<(), Error> {
    Ok(())
}
