use std::cmp::Ordering;

fn order(byte: Option<u8>) -> i32 {
    match byte {
        None => 0,
        Some(b'~') => -1,
        Some(byte) if byte.is_ascii_digit() => 0,
        Some(byte) if byte.is_ascii_alphabetic() => i32::from(byte),
        Some(byte) => i32::from(byte) + 256,
    }
}

fn split(text: &[u8], digits: bool) -> (&[u8], &[u8]) {
    let end = text
        .iter()
        .position(|byte| byte.is_ascii_digit() != digits)
        .unwrap_or(text.len());
    text.split_at(end)
}

fn words(a: &[u8], b: &[u8]) -> Ordering {
    (0..a.len().max(b.len()))
        .map(|at| order(a.get(at).copied()).cmp(&order(b.get(at).copied())))
        .find(|found| found.is_ne())
        .unwrap_or(Ordering::Equal)
}

fn plain(digits: &[u8]) -> &[u8] {
    let start = digits.iter().position(|&digit| digit != b'0');
    &digits[start.unwrap_or(digits.len())..]
}

fn part(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a.as_bytes(), b.as_bytes());
    while !a.is_empty() || !b.is_empty() {
        let ((one, rest), (other, left)) = (split(a, false), split(b, false));
        let found = words(one, other);
        if found.is_ne() {
            return found;
        }
        let ((one, rest), (other, left)) = (split(rest, true), split(left, true));
        let (one, other) = (plain(one), plain(other));
        let found = one.len().cmp(&other.len()).then_with(|| one.cmp(other));
        if found.is_ne() {
            return found;
        }
        (a, b) = (rest, left);
    }
    Ordering::Equal
}

fn parts(version: &str) -> (&str, &str, &str) {
    let (epoch, rest) = version.split_once(':').unwrap_or(("0", version));
    let (upstream, revision) = rest.rsplit_once('-').unwrap_or((rest, ""));
    (epoch, upstream, revision)
}

pub fn compare(a: &str, b: &str) -> Ordering {
    let (a, b) = (parts(a), parts(b));
    part(a.0, b.0)
        .then_with(|| part(a.1, b.1))
        .then_with(|| part(a.2, b.2))
}

pub fn newer(a: &str, b: &str) -> bool {
    compare(a, b).is_gt()
}
