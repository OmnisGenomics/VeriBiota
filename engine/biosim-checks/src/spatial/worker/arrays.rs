//! Opt-in native buffers for the adaptive constructor.
use super::{construct, Model, Spatial, Worker};
use super::super::Values;
use std::{panic::catch_unwind, ptr, slice};

#[repr(C)]
pub struct Field {
    data: *const f64,
    len: usize,
}

const LIMIT: usize = 64 * 1024 * 1024;

unsafe fn load(value: &mut Values, fields: &mut &[Field], budget: &mut usize) -> Option<()> {
    if let Values::Field(v) = value {
        if !v.is_empty() {
            return None;
        }
        let (field, rest) = fields.split_first()?;
        *fields = rest;
        *budget = budget.checked_sub(field.len.checked_mul(8)?)?;
        if field.data.is_null() || !field.data.is_aligned() || field.len == 0 {
            return None;
        }
        let input = slice::from_raw_parts(field.data, field.len);
        if !input.iter().all(|x| x.is_finite()) {
            return None;
        }
        *v = input.to_vec();
    }
    Some(())
}

/// # Safety
/// Supply immutable readable buffers of the indicated lengths through return.
/// Field lengths count native doubles. Outputs must be distinct writable slots
/// disjoint from all inputs. Free the resulting handle once as for adaptive_new.
#[no_mangle]
pub unsafe extern "C" fn veribiota_adaptive_arrays_new(
    data: *const u8, len: usize, labels: *const u8, sites: usize,
    fields: *const Field, count: usize,
    inline: *mut *mut Spatial, worker: *mut *mut Worker,
) -> i32 {
    if inline.is_null() || worker.is_null() || inline.cast::<Worker>() == worker.cast::<Worker>() {
        return 0;
    }
    *inline = ptr::null_mut();
    *worker = ptr::null_mut();
    if data.is_null() || len == 0 || len > LIMIT || labels.is_null()
        || !(1..=1_000_000).contains(&sites) || count > 65536
        || (count != 0 && (fields.is_null() || !fields.is_aligned())) {
        return 0;
    }
    let created = catch_unwind(|| {
        let mut m: Model = serde_json::from_slice(slice::from_raw_parts(data, len)).ok()?;
        if !m.labels.is_empty() || !m.shape.iter().all(|x| (2..=129).contains(x))
            || m.shape.iter().product::<usize>() != sites {
            return None;
        }
        let mut budget = LIMIT.checked_sub(len + sites)?;
        m.labels = slice::from_raw_parts(labels, sites).to_vec();
        let mut remaining = if count == 0 { &[][..] } else { slice::from_raw_parts(fields, count) };
        for species in &mut m.species {
            load(&mut species.initial, &mut remaining, &mut budget)?;
        }
        for value in m.parameters.values_mut() {
            load(value, &mut remaining, &mut budget)?;
        }
        if !remaining.is_empty() {
            return None;
        }
        construct(m)
    }).ok().flatten();
    if let Some((tag, plan, thread)) = created {
        *inline = plan;
        *worker = thread;
        tag
    } else {
        0
    }
}
