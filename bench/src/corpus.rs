//! The throughput corpus (`contracts/bench-report.md`): 64 MiB of terminal output mixing
//! ASCII, SGR (Select Graphic Rendition) colour runs, accented and wide (CJK) characters,
//! box drawing and emoji. Generated deterministically; its checksum is committed below so a
//! change to the generator cannot silently change what the baseline measured.

pub const SIZE: usize = 64 * 1024 * 1024;

/// FNV-1a 64 of the full corpus. Change only together with `bench/baseline.json`.
pub const CHECKSUM: u64 = 0x419316a0efb019b8;

/// Printed after the corpus by the child so the harness knows every byte went through.
pub const END_MARKER: &str = "@@TERM-BENCH-DONE@@";

pub fn fnv1a(data: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in data {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        // xorshift64
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

const WORDS: &[&str] = &[
    "build",
    "cargo",
    "error",
    "warning",
    "compiling",
    "terminal",
    "render",
    "frame",
    "latency",
    "src/main.rs",
    "0x7ffd",
    "Ok(())",
    "->",
    "{",
    "}",
    "fn",
    "let",
    "mut",
    "self",
    "return",
];
const UNICODE: &[&str] = &[
    "ação",
    "niño",
    "über",
    "中文",
    "日本語",
    "한국어",
    "┌──┐",
    "│",
    "└──┘",
    "█▓▒░",
    "λ",
    "→",
    "✓",
    "🚀",
];

/// Generate exactly `size` bytes (the last line may be cut short).
pub fn generate(size: usize) -> Vec<u8> {
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    let mut out = Vec::with_capacity(size + 256);
    while out.len() < size {
        let mut col = 0;
        while col < 76 {
            match rng.below(10) {
                0 => {
                    let c = rng.below(256);
                    out.extend_from_slice(format!("\x1b[38;5;{c}m").as_bytes());
                }
                1 => {
                    let (r, g, b) = (rng.below(256), rng.below(256), rng.below(256));
                    out.extend_from_slice(format!("\x1b[1;38;2;{r};{g};{b}m").as_bytes());
                }
                2 => out.extend_from_slice(b"\x1b[0m"),
                3 => {
                    let u = UNICODE[rng.below(UNICODE.len() as u64) as usize];
                    out.extend_from_slice(u.as_bytes());
                    col += u.chars().count() * 2;
                }
                _ => {
                    let w = WORDS[rng.below(WORDS.len() as u64) as usize];
                    out.extend_from_slice(w.as_bytes());
                    col += w.len();
                }
            }
            out.push(b' ');
            col += 1;
        }
        out.extend_from_slice(b"\x1b[0m\r\n");
    }
    out.truncate(size);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generator_is_deterministic_and_sized() {
        let a = generate(100_000);
        assert_eq!(a.len(), 100_000);
        assert_eq!(fnv1a(&a), fnv1a(&generate(100_000)));
    }

    #[test]
    fn corpus_mixes_what_the_contract_lists() {
        let a = generate(200_000);
        let s = String::from_utf8_lossy(&a);
        assert!(s.contains("\x1b[38;5;"), "256-colour SGR");
        assert!(s.contains(";38;2;"), "truecolour SGR");
        assert!(s.contains('中'), "wide characters");
        assert!(s.contains('┌'), "box drawing");
        assert!(s.contains("ação"), "accented text");
    }

    #[test]
    fn full_corpus_matches_the_committed_checksum() {
        assert_eq!(
            fnv1a(&generate(SIZE)),
            CHECKSUM,
            "corpus changed: update CHECKSUM and re-baseline bench/baseline.json together"
        );
    }
}
