# Counting matching lines with AVX2

This module adapts SpiteGrep's B25 fused hit and newline masks to the count-only part of a Transcend search. It counts lines containing a match. Repeated hits on one line contribute one count.

## Selection

`Plan::select` requires runtime AVX2 and POPCNT on x86-64. The rest of the binary uses the normal Rust target. A plan needs one or two nonzero ASCII bytes without CR or LF and a context radius of zero. In regex mode only plain ASCII letters, digits and underscores qualify. Case-insensitive patterns containing K or S stay with the matcher because the Kelvin sign and long s can match those letters. UTF byte order marks and files below 128 KiB also use the normal path.

## Handoff

The ordinary grep searcher supplies text, match line numbers and offsets. Once the quota has been met on a line ending in LF, the scanner seeks to that line's exclusive end on the same open file. The tail begins on a fresh line. Encountering NUL while scanning the tail discards the speculative count and replays the file through grep to preserve its binary detection behavior. The already recorded prefix is subtracted from that replay. The scanner checks the global safety limit between reads and admits only the remaining count when merging results.

## Packed line counts

One previous byte precedes each read of up to 64 KiB. A matching pair sets its bit at the second byte, so matches crossing a 32-byte vector or read boundary need no duplicate handling. Byte zero of the initial window holds LF. The previous byte of each later window comes from the previous read.

Each 32-bit block has one mask for LF and one for matching bytes. Addition of the hit mask and incoming carry to the inverted LF mask propagates each line's first hit to its terminating LF. The population of those marked LF bits is the number of complete matching lines. Carry bit 32 records an unfinished line. The scalar remainder uses the same previous byte and carry. EOF contributes one last match if that carry is set.

## Safety and checks

Only a selected plan may call the target-feature function. Unaligned loads use complete 32-byte arrays from the current and one-byte-shifted slices. Their common length is bounded by `zip`. Short tails stay in safe Rust. The tests compare scalar and SIMD counts at seven chunk sizes, including splits inside pairs. The integration tests compare the public response with a regex that always uses grep, including binary cutoffs.
