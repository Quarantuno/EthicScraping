/// Computes the majority vote for each bit of the supplied 64-bit hashes.
///
/// # Safety
/// For a nonzero length, hashes must point to that many aligned, readable u64s.
#[no_mangle]
pub unsafe extern "C" fn simhash64(hashes: *const u64, length: usize) -> u64 {
    if length == 0 {
        return 0;
    }
    let hashes = unsafe { std::slice::from_raw_parts(hashes, length) };
    let mut votes = [0usize; 64];
    for &hash in hashes {
        for (bit, count) in votes.iter_mut().enumerate() {
            *count += ((hash >> bit) & 1) as usize;
        }
    }

    let mut fingerprint = 0;
    for (bit, &count) in votes.iter().enumerate() {
        if count > length / 2 {
            fingerprint |= 1u64 << bit;
        }
    }
    fingerprint
}

/// Hash windows in Python's normalized, space-separated token stream.
///
/// # Safety
/// For a nonzero length, data must point to that many readable bytes.
#[cfg(feature = "batch")]
#[no_mangle]
pub unsafe extern "C" fn simhash64_tokens(data: *const u8, length: usize, window: usize) -> u64 {
    use sha1::{Digest, Sha1};

    if length == 0 || window == 0 {
        return 0;
    }
    let bytes = unsafe { std::slice::from_raw_parts(data, length) };
    let mut starts = vec![0];
    starts.extend(bytes.iter().enumerate().filter_map(|(i, b)| (*b == b' ').then_some(i + 1)));
    let width = window.min(starts.len());
    let count = starts.len() - width + 1;
    let mut votes = [0usize; 64];
    for start in 0..count {
        let end = starts.get(start + width).map_or(length, |next| next - 1);
        let digest = Sha1::digest(&bytes[starts[start]..end]);
        let hash = u64::from_be_bytes(digest[..8].try_into().unwrap());
        for (bit, ones) in votes.iter_mut().enumerate() {
            *ones += ((hash >> bit) & 1) as usize;
        }
    }
    votes.iter().enumerate().fold(0, |result, (bit, &ones)| {
        result | (((ones > count / 2) as u64) << bit)
    })
}
