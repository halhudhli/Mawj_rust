//! The prebuilt drawing library was compiled against a C++ runtime newer than the released Android
//! tools, and asks for one function they lack: `std::hash` over a run of bytes. Any well-mixed,
//! repeatable hash is a correct answer, because only that library's own tables use it.

/// # Safety
/// `data` must point to `len` readable bytes, as the C++ caller guarantees.
#[unsafe(export_name = "_ZNSt6__ndk113__hash_memoryEPKvm")]
pub unsafe extern "C" fn hash_memory(data: *const u8, len: usize) -> usize {
    let bytes = if len == 0 { &[] } else { unsafe { std::slice::from_raw_parts(data, len) } };
    const K: u64 = 0x9e37_79b9_7f4a_7c15;
    let mix = |h: u64, v: u64| {
        let m = ((h ^ v) as u128).wrapping_mul(K as u128);
        (m as u64) ^ (m >> 64) as u64
    };
    let mut parts = bytes.chunks_exact(8);
    let mut h = K ^ len as u64;
    for p in &mut parts {
        h = mix(h, u64::from_le_bytes(p.try_into().unwrap_or_default()));
    }
    let mut last = [0u8; 8];
    last[..parts.remainder().len()].copy_from_slice(parts.remainder());
    mix(mix(h, u64::from_le_bytes(last)), len as u64) as usize
}
