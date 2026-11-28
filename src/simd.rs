//! Runtime-dispatched SIMD byte scanning kernels (AVX2, SSE2, NEON, scalar).

/// Find the first index >= `start` where `bytes[i] == needle`, or `bytes.len()`.
#[inline]
pub fn find_byte(bytes: &[u8], start: usize, needle: u8) -> usize {
    if start >= bytes.len() {
        return bytes.len();
    }
    #[cfg(target_arch = "x86_64")]
    {
        if is_x86_feature_detected!("avx2") {
            // SAFETY: AVX2 availability verified at runtime.
            return unsafe { find_byte_avx2(bytes, start, needle) };
        }
        // SAFETY: SSE2 is baseline on x86_64.
        return unsafe { find_byte_sse2(bytes, start, needle) };
    }
    #[cfg(target_arch = "aarch64")]
    {
        // SAFETY: NEON is baseline on aarch64.
        return unsafe { find_byte_neon(bytes, start, needle) };
    }
    #[allow(unreachable_code)]
    find_byte_scalar(bytes, start, needle)
}

/// Find the first index >= `start` where `bytes[i]` is `b1` or `b2`, or `bytes.len()`.
#[inline]
pub fn find_either(bytes: &[u8], start: usize, b1: u8, b2: u8) -> usize {
    if start >= bytes.len() {
        return bytes.len();
    }
    #[cfg(target_arch = "x86_64")]
    {
        if is_x86_feature_detected!("avx2") {
            // SAFETY: AVX2 availability verified at runtime.
            return unsafe { find_either_avx2(bytes, start, b1, b2) };
        }
        // SAFETY: SSE2 is baseline on x86_64.
        return unsafe { find_either_sse2(bytes, start, b1, b2) };
    }
    #[cfg(target_arch = "aarch64")]
    {
        // SAFETY: NEON is baseline on aarch64.
        return unsafe { find_either_neon(bytes, start, b1, b2) };
    }
    #[allow(unreachable_code)]
    find_either_scalar(bytes, start, b1, b2)
}

/// Scan forward from `start` over ASCII spaces and tabs (`' '` and `'\t'`).
#[inline]
pub fn skip_spaces_tabs(bytes: &[u8], start: usize) -> usize {
    if start >= bytes.len() {
        return bytes.len();
    }
    #[cfg(target_arch = "x86_64")]
    {
        if is_x86_feature_detected!("avx2") {
            // SAFETY: AVX2 availability verified at runtime.
            return unsafe { skip_spaces_tabs_avx2(bytes, start) };
        }
        // SAFETY: SSE2 is baseline on x86_64.
        return unsafe { skip_spaces_tabs_sse2(bytes, start) };
    }
    #[cfg(target_arch = "aarch64")]
    {
        // SAFETY: NEON is baseline on aarch64.
        return unsafe { skip_spaces_tabs_neon(bytes, start) };
    }
    #[allow(unreachable_code)]
    skip_spaces_tabs_scalar(bytes, start)
}

/// Pure scalar `find_byte` fallback.
#[inline]
pub fn find_byte_scalar(bytes: &[u8], start: usize, needle: u8) -> usize {
    let mut i = start;
    while i < bytes.len() {
        if bytes[i] == needle {
            return i;
        }
        i += 1;
    }
    bytes.len()
}

/// Pure scalar `find_either` fallback.
#[inline]
pub fn find_either_scalar(bytes: &[u8], start: usize, b1: u8, b2: u8) -> usize {
    let mut i = start;
    while i < bytes.len() {
        let c = bytes[i];
        if c == b1 || c == b2 {
            return i;
        }
        i += 1;
    }
    bytes.len()
}

/// Pure scalar `skip_spaces_tabs` fallback.
#[inline]
pub fn skip_spaces_tabs_scalar(bytes: &[u8], start: usize) -> usize {
    let mut i = start;
    while i < bytes.len() {
        let c = bytes[i];
        if c != b' ' && c != b'\t' {
            return i;
        }
        i += 1;
    }
    bytes.len()
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
unsafe fn find_byte_avx2(bytes: &[u8], start: usize, needle: u8) -> usize {
    use std::arch::x86_64::*;
    let len = bytes.len();
    let ptr = bytes.as_ptr();
    let mut i = start;
    let v_needle = _mm256_set1_epi8(needle as i8);
    while i + 32 <= len {
        let chunk = _mm256_loadu_si256(ptr.add(i) as *const __m256i);
        let cmp = _mm256_cmpeq_epi8(chunk, v_needle);
        let mask = _mm256_movemask_epi8(cmp) as u32;
        if mask != 0 {
            return i + mask.trailing_zeros() as usize;
        }
        i += 32;
    }
    find_byte_sse2(bytes, i, needle)
}

#[cfg(target_arch = "x86_64")]
unsafe fn find_byte_sse2(bytes: &[u8], start: usize, needle: u8) -> usize {
    use std::arch::x86_64::*;
    let len = bytes.len();
    let ptr = bytes.as_ptr();
    let mut i = start;
    let v_needle = _mm_set1_epi8(needle as i8);
    while i + 16 <= len {
        let chunk = _mm_loadu_si128(ptr.add(i) as *const __m128i);
        let cmp = _mm_cmpeq_epi8(chunk, v_needle);
        let mask = _mm_movemask_epi8(cmp) as u32;
        if mask != 0 {
            return i + mask.trailing_zeros() as usize;
        }
        i += 16;
    }
    find_byte_scalar(bytes, i, needle)
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
unsafe fn find_either_avx2(bytes: &[u8], start: usize, b1: u8, b2: u8) -> usize {
    use std::arch::x86_64::*;
    let len = bytes.len();
    let ptr = bytes.as_ptr();
    let mut i = start;
    let v1 = _mm256_set1_epi8(b1 as i8);
    let v2 = _mm256_set1_epi8(b2 as i8);
    while i + 32 <= len {
        let chunk = _mm256_loadu_si256(ptr.add(i) as *const __m256i);
        let c1 = _mm256_cmpeq_epi8(chunk, v1);
        let c2 = _mm256_cmpeq_epi8(chunk, v2);
        let mask = _mm256_movemask_epi8(_mm256_or_si256(c1, c2)) as u32;
        if mask != 0 {
            return i + mask.trailing_zeros() as usize;
        }
        i += 32;
    }
    find_either_sse2(bytes, i, b1, b2)
}

#[cfg(target_arch = "x86_64")]
unsafe fn find_either_sse2(bytes: &[u8], start: usize, b1: u8, b2: u8) -> usize {
    use std::arch::x86_64::*;
    let len = bytes.len();
    let ptr = bytes.as_ptr();
    let mut i = start;
    let v1 = _mm_set1_epi8(b1 as i8);
    let v2 = _mm_set1_epi8(b2 as i8);
    while i + 16 <= len {
        let chunk = _mm_loadu_si128(ptr.add(i) as *const __m128i);
        let c1 = _mm_cmpeq_epi8(chunk, v1);
        let c2 = _mm_cmpeq_epi8(chunk, v2);
        let mask = _mm_movemask_epi8(_mm_or_si128(c1, c2)) as u32;
        if mask != 0 {
            return i + mask.trailing_zeros() as usize;
        }
        i += 16;
    }
    find_either_scalar(bytes, i, b1, b2)
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
unsafe fn skip_spaces_tabs_avx2(bytes: &[u8], start: usize) -> usize {
    use std::arch::x86_64::*;
    let len = bytes.len();
    let ptr = bytes.as_ptr();
    let mut i = start;
    let v_sp = _mm256_set1_epi8(b' ' as i8);
    let v_tab = _mm256_set1_epi8(b'\t' as i8);
    while i + 32 <= len {
        let chunk = _mm256_loadu_si256(ptr.add(i) as *const __m256i);
        let is_ws = _mm256_or_si256(
            _mm256_cmpeq_epi8(chunk, v_sp),
            _mm256_cmpeq_epi8(chunk, v_tab),
        );
        let mask = _mm256_movemask_epi8(is_ws) as u32;
        if mask != u32::MAX {
            return i + (!mask).trailing_zeros() as usize;
        }
        i += 32;
    }
    skip_spaces_tabs_sse2(bytes, i)
}

#[cfg(target_arch = "x86_64")]
unsafe fn skip_spaces_tabs_sse2(bytes: &[u8], start: usize) -> usize {
    use std::arch::x86_64::*;
    let len = bytes.len();
    let ptr = bytes.as_ptr();
    let mut i = start;
    let v_sp = _mm_set1_epi8(b' ' as i8);
    let v_tab = _mm_set1_epi8(b'\t' as i8);
    while i + 16 <= len {
        let chunk = _mm_loadu_si128(ptr.add(i) as *const __m128i);
        let is_ws = _mm_or_si128(_mm_cmpeq_epi8(chunk, v_sp), _mm_cmpeq_epi8(chunk, v_tab));
        let mask = _mm_movemask_epi8(is_ws) as u32;
        if mask != 0xFFFF {
            return i + ((!mask) & 0xFFFF).trailing_zeros() as usize;
        }
        i += 16;
    }
    skip_spaces_tabs_scalar(bytes, i)
}

#[cfg(target_arch = "aarch64")]
unsafe fn find_byte_neon(bytes: &[u8], start: usize, needle: u8) -> usize {
    use std::arch::aarch64::*;
    let len = bytes.len();
    let ptr = bytes.as_ptr();
    let mut i = start;
    let v_needle = vdupq_n_u8(needle);
    while i + 16 <= len {
        let chunk = vld1q_u8(ptr.add(i));
        let cmp = vceqq_u8(chunk, v_needle);
        if vmaxvq_u8(cmp) != 0 {
            let mut buf = [0u8; 16];
            vst1q_u8(buf.as_mut_ptr(), cmp);
            for (j, &b) in buf.iter().enumerate() {
                if b != 0 {
                    return i + j;
                }
            }
        }
        i += 16;
    }
    find_byte_scalar(bytes, i, needle)
}

#[cfg(target_arch = "aarch64")]
unsafe fn find_either_neon(bytes: &[u8], start: usize, b1: u8, b2: u8) -> usize {
    use std::arch::aarch64::*;
    let len = bytes.len();
    let ptr = bytes.as_ptr();
    let mut i = start;
    let v1 = vdupq_n_u8(b1);
    let v2 = vdupq_n_u8(b2);
    while i + 16 <= len {
        let chunk = vld1q_u8(ptr.add(i));
        let cmp = vorrq_u8(vceqq_u8(chunk, v1), vceqq_u8(chunk, v2));
        if vmaxvq_u8(cmp) != 0 {
            let mut buf = [0u8; 16];
            vst1q_u8(buf.as_mut_ptr(), cmp);
            for (j, &b) in buf.iter().enumerate() {
                if b != 0 {
                    return i + j;
                }
            }
        }
        i += 16;
    }
    find_either_scalar(bytes, i, b1, b2)
}

#[cfg(target_arch = "aarch64")]
unsafe fn skip_spaces_tabs_neon(bytes: &[u8], start: usize) -> usize {
    use std::arch::aarch64::*;
    let len = bytes.len();
    let ptr = bytes.as_ptr();
    let mut i = start;
    let v_sp = vdupq_n_u8(b' ');
    let v_tab = vdupq_n_u8(b'\t');
    while i + 16 <= len {
        let chunk = vld1q_u8(ptr.add(i));
        let is_ws = vorrq_u8(vceqq_u8(chunk, v_sp), vceqq_u8(chunk, v_tab));
        if vminvq_u8(is_ws) == 0 {
            let mut buf = [0u8; 16];
            vst1q_u8(buf.as_mut_ptr(), is_ws);
            for (j, &b) in buf.iter().enumerate() {
                if b == 0 {
                    return i + j;
                }
            }
        }
        i += 16;
    }
    skip_spaces_tabs_scalar(bytes, i)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simd_find_byte_all_alignments_and_lengths() {
        let mut buf = vec![b'a'; 256];
        for align in 0..32 {
            for len in 0..=128 {
                let slice = &mut buf[align..align + len];
                slice.fill(b'x');
                assert_eq!(find_byte(slice, 0, b';'), len);
                assert_eq!(find_byte(slice, 0, b';'), find_byte_scalar(slice, 0, b';'));
                for pos in 0..len {
                    slice[pos] = b';';
                    assert_eq!(find_byte(slice, 0, b';'), pos);
                    assert_eq!(find_byte(slice, 0, b';'), find_byte_scalar(slice, 0, b';'));
                    slice[pos] = b'x';
                }
            }
        }
    }

    #[test]
    fn simd_find_either_all_alignments_and_lengths() {
        let mut buf = vec![b'a'; 256];
        for align in 0..32 {
            for len in 0..=128 {
                let slice = &mut buf[align..align + len];
                slice.fill(b'x');
                assert_eq!(find_either(slice, 0, b'\'', b'\\'), len);
                for pos in 0..len {
                    let ch = if pos % 2 == 0 { b'\'' } else { b'\\' };
                    slice[pos] = ch;
                    assert_eq!(find_either(slice, 0, b'\'', b'\\'), pos);
                    assert_eq!(
                        find_either(slice, 0, b'\'', b'\\'),
                        find_either_scalar(slice, 0, b'\'', b'\\')
                    );
                    slice[pos] = b'x';
                }
            }
        }
    }

    #[test]
    fn simd_skip_spaces_tabs_all_alignments_and_lengths() {
        let mut buf = vec![b' '; 256];
        for align in 0..32 {
            for len in 0..=128 {
                let slice = &mut buf[align..align + len];
                for (i, b) in slice.iter_mut().enumerate() {
                    *b = if i % 3 == 0 { b'\t' } else { b' ' };
                }
                assert_eq!(skip_spaces_tabs(slice, 0), len);
                assert_eq!(
                    skip_spaces_tabs(slice, 0),
                    skip_spaces_tabs_scalar(slice, 0)
                );
                for pos in 0..len {
                    let prev = slice[pos];
                    slice[pos] = b'S';
                    assert_eq!(skip_spaces_tabs(slice, 0), pos);
                    assert_eq!(
                        skip_spaces_tabs(slice, 0),
                        skip_spaces_tabs_scalar(slice, 0)
                    );
                    slice[pos] = prev;
                }
            }
        }
    }
}
