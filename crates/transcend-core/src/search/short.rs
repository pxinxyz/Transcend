use std::arch::x86_64::*;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::atomic::Ordering;

use grep_regex::RegexMatcher;
use grep_searcher::Searcher;
use transcend_protocol::SearchOptions;

use super::{MAX_SAFETY_MATCH_LIMIT, ThreadMatchCollector};

#[derive(Clone, Copy)]
pub(super) struct Plan {
    first: Option<u8>,
    last: u8,
    fold: bool,
}

impl Plan {
    pub(super) fn select(pattern: &str, opts: &SearchOptions) -> Option<Self> {
        let bytes = pattern.as_bytes();
        let fold = !opts.case_sensitive.unwrap_or(false);
        if !matches!(bytes.len(), 1 | 2)
            || opts.context_lines.unwrap_or(0) != 0
            || !bytes.is_ascii()
            || bytes.iter().any(|&b| matches!(b, b'\r' | b'\n' | 0))
            || (!opts.literal.unwrap_or(false)
                && bytes
                    .iter()
                    .any(|&b| !b.is_ascii_alphanumeric() && b != b'_'))
            || (fold
                && bytes
                    .iter()
                    .any(|b| matches!(b.to_ascii_lowercase(), b'k' | b's')))
            || !is_x86_feature_detected!("avx2")
            || !is_x86_feature_detected!("popcnt")
        {
            return None;
        }
        Some(Self {
            first: (bytes.len() == 2).then_some(bytes[0]),
            last: *bytes.last()?,
            fold,
        })
    }

    pub(super) fn search(
        self,
        searcher: &mut Searcher,
        matcher: &RegexMatcher,
        path: &Path,
        sink: &mut ThreadMatchCollector<'_>,
        scratch: &mut Vec<u8>,
    ) -> io::Result<()> {
        let mut reader = File::open(path)?;
        let mut head = [0; 3];
        let n = reader.read(&mut head)?;
        reader.rewind()?;
        if n < 3
            || head == *b"\xef\xbb\xbf"
            || head.starts_with(b"\xff\xfe")
            || head.starts_with(b"\xfe\xff")
        {
            return searcher.search_reader(matcher, reader, sink);
        }
        sink.bulk_offset = Some(0);
        searcher.search_reader(matcher, &mut reader, &mut *sink)?;
        let Some(offset @ 1..) = sink.bulk_offset else {
            return Ok(());
        };
        reader.seek(SeekFrom::Start(offset))?;
        scratch.resize(65537, 0);
        scratch[0] = b'\n';
        let mut carry = false;
        let mut lines = 0;
        while sink.total_matches.load(Ordering::Relaxed) + lines < MAX_SAFETY_MATCH_LIMIT {
            let read = reader.read(&mut scratch[1..])?;
            if read == 0 {
                lines += usize::from(carry);
                break;
            }
            if memchr::memchr(0, &scratch[1..=read]).is_some() {
                reader.rewind()?;
                let mut count = 0;
                searcher.search_reader(
                    matcher,
                    reader,
                    grep_searcher::sinks::Bytes(|_, _| {
                        count += 1;
                        Ok(count < MAX_SAFETY_MATCH_LIMIT)
                    }),
                )?;
                lines = count.saturating_sub(sink.count);
                break;
            }
            lines += unsafe { self.count(&scratch[..=read], &mut carry) };
            scratch[0] = scratch[read];
        }
        let old = sink.total_matches.fetch_add(lines, Ordering::Relaxed);
        sink.count += lines.min(MAX_SAFETY_MATCH_LIMIT.saturating_sub(old));
        Ok(())
    }

    #[target_feature(enable = "avx2,popcnt")]
    unsafe fn count(self, bytes: &[u8], pending: &mut bool) -> usize {
        let mask = |b: u8| {
            if self.fold && b.is_ascii_alphabetic() {
                32
            } else {
                0
            }
        };
        let first = self.first.unwrap_or_default();
        let a_mask = _mm256_set1_epi8(mask(first));
        let b_mask = _mm256_set1_epi8(mask(self.last));
        let a = _mm256_or_si256(_mm256_set1_epi8(first as i8), a_mask);
        let b = _mm256_or_si256(_mm256_set1_epi8(self.last as i8), b_mask);
        let lf = _mm256_set1_epi8(b'\n' as i8);
        let mut total = 0;
        let mut carry = u64::from(*pending);
        let (blocks, tail) = bytes[1..].as_chunks::<32>();
        for (prev, curr) in bytes.as_chunks::<32>().0.iter().zip(blocks) {
            let y = unsafe { _mm256_loadu_si256(curr.as_ptr().cast()) };
            let nl = _mm256_movemask_epi8(_mm256_cmpeq_epi8(y, lf)) as u32;
            let end = _mm256_cmpeq_epi8(_mm256_or_si256(y, b_mask), b);
            let hits = if self.first.is_some() {
                let x = unsafe { _mm256_loadu_si256(prev.as_ptr().cast()) };
                let start = _mm256_cmpeq_epi8(_mm256_or_si256(x, a_mask), a);
                _mm256_and_si256(start, end)
            } else {
                end
            };
            let bits = _mm256_movemask_epi8(hits) as u32;
            let sum = u64::from(!nl) + u64::from(bits) + carry;
            total += (sum as u32 & nl).count_ones() as usize;
            carry = sum >> 32;
        }
        let equal = |x: u8, y: u8| x == y || (self.fold && x.eq_ignore_ascii_case(&y));
        let mut previous = bytes[bytes.len() - tail.len() - 1];
        for &byte in tail {
            if byte == b'\n' {
                total += carry as usize;
                carry = 0;
            } else if equal(byte, self.last) && self.first.is_none_or(|key| equal(previous, key)) {
                carry = 1;
            }
            previous = byte;
        }
        *pending = carry != 0;
        total
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matcher_keeps_context_regex_and_unicode_folds() {
        for pattern in ["", "k", "S", "fK", "sX", "é", "abc", ".*", "x?", "\n", "\0"] {
            assert!(Plan::select(pattern, &SearchOptions::default()).is_none());
        }
        let opts = SearchOptions {
            context_lines: Some(1),
            ..Default::default()
        };
        assert!(Plan::select("fn", &opts).is_none());
    }

    #[test]
    fn packed_line_counts_match_scalar_across_reads() {
        if !is_x86_feature_detected!("avx2") || !is_x86_feature_detected!("popcnt") {
            return;
        }
        let mut state = 987654321u32;
        let alphabet = b"fFnNXxx.\n\n\r__ \xff";
        let mut data = vec![b'\n'];
        for _ in 0..131117 {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            data.push(alphabet[(state >> 16) as usize % alphabet.len()]);
        }
        data.extend_from_slice(b"fNFN\n\nxxxx\n.FN");
        for key in ["fn", "F", ".", "xx", "_", "X."] {
            for exact in [true, false] {
                let opts = SearchOptions {
                    literal: Some(true),
                    case_sensitive: Some(exact),
                    ..Default::default()
                };
                let plan = Plan::select(key, &opts).unwrap();
                let expected = data[1..]
                    .split(|&b| b == b'\n')
                    .filter(|line| {
                        line.windows(key.len()).any(|w| {
                            w == key.as_bytes() || !exact && w.eq_ignore_ascii_case(key.as_bytes())
                        })
                    })
                    .count();
                for size in [31, 32, 33, 63, 64, 4097, 65536] {
                    let mut carry = false;
                    let mut total = 0;
                    for i in (0..data.len() - 1).step_by(size) {
                        total += unsafe {
                            plan.count(&data[i..=(i + size).min(data.len() - 1)], &mut carry)
                        };
                    }
                    assert_eq!(total + usize::from(carry), expected, "{key} {exact} {size}");
                }
            }
        }
    }
}
