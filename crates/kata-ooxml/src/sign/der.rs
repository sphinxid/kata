//! Reads and writes the parts of ASN.1 that certificates and keys are made of.

/// One value: its tag and what is in it.
#[derive(Copy, Clone, Debug)]
pub(super) struct Item<'a> {
    pub tag: u8,
    pub content: &'a [u8],
    /// With its tag and length
    pub whole: &'a [u8],
}

pub(super) const INTEGER: u8 = 0x02;
pub(super) const OCTETS: u8 = 0x04;
pub(super) const OID: u8 = 0x06;
pub(super) const SEQUENCE: u8 = 0x30;
pub(super) const SET: u8 = 0x31;

/// Takes the first value from the bytes.
pub(super) fn next<'a>(bytes: &mut &'a [u8]) -> Option<Item<'a>> {
    let all = *bytes;
    let (&tag, rest) = all.split_first()?;
    // Tags of several bytes are not used in certificates.
    if tag & 0x1F == 0x1F {
        return None;
    }
    let (&first, rest) = rest.split_first()?;
    let (len, rest) = if first < 0x80 {
        (usize::from(first), rest)
    } else {
        let count = usize::from(first & 0x7F);
        if count == 0 || count > 4 || rest.len() < count {
            return None;
        }
        let len = rest[..count]
            .iter()
            .fold(0, |n, b| n << 8 | usize::from(*b));
        (len, &rest[count..])
    };
    let content = rest.get(..len)?;
    let used = all.len() - rest.len() + len;
    *bytes = &all[used..];
    Some(Item {
        tag,
        content,
        whole: &all[..used],
    })
}

pub(super) fn first(mut bytes: &[u8]) -> Option<Item<'_>> {
    next(&mut bytes)
}

impl<'a> Item<'a> {
    /// The values in it.
    pub fn items(self) -> Vec<Item<'a>> {
        let mut rest = self.content;
        std::iter::from_fn(|| next(&mut rest)).collect()
    }

    /// If it has this tag
    pub fn of(self, tag: u8) -> Option<Self> {
        (self.tag == tag).then_some(self)
    }

    /// An object identifier as `1.2.3`
    pub fn oid(self) -> Option<String> {
        self.of(OID)?;
        let mut numbers = Vec::new();
        let mut value = 0_u64;
        for byte in self.content {
            value = value.checked_mul(128)? | u64::from(byte & 0x7F);
            if byte & 0x80 == 0 {
                numbers.push(value);
                value = 0;
            }
        }
        let first = *numbers.first()?;
        let head = (first / 40).min(2);
        let mut out = format!("{head}.{}", first - head * 40);
        for n in &numbers[1..] {
            out.push('.');
            out.push_str(&n.to_string());
        }
        Some(out)
    }

    pub fn small(self) -> Option<u32> {
        self.of(INTEGER)?;
        let bytes = self.content;
        (bytes.len() <= 4).then(|| bytes.iter().fold(0, |n, b| n << 8 | u32::from(*b)))
    }

    /// The text of a name
    pub fn text(self) -> String {
        match self.tag {
            // Two bytes for a letter
            0x1E => {
                let units = self.content.as_chunks::<2>().0.iter();
                let units: Vec<u16> = units.map(|b| u16::from_be_bytes(*b)).collect();
                String::from_utf16_lossy(&units)
            }
            _ => String::from_utf8_lossy(self.content).into_owned(),
        }
    }

    /// The bytes of a bit string that has whole bytes
    pub fn bits(self) -> Option<&'a [u8]> {
        self.of(0x03)?;
        self.content.split_first().map(|(_, rest)| rest)
    }
}

/// Puts a tag and a length before the parts.
pub(super) fn wrap(tag: u8, parts: &[&[u8]]) -> Vec<u8> {
    let len: usize = parts.iter().map(|p| p.len()).sum();
    let mut out = vec![tag];
    if len < 0x80 {
        out.push(len as u8);
    } else {
        let bytes = len.to_be_bytes();
        let skip = bytes.iter().take_while(|b| **b == 0).count();
        out.push(0x80 | (bytes.len() - skip) as u8);
        out.extend(&bytes[skip..]);
    }
    for part in parts {
        out.extend(*part);
    }
    out
}

pub(super) fn oid(name: &str) -> Vec<u8> {
    let numbers: Vec<u64> = name.split('.').filter_map(|n| n.parse().ok()).collect();
    let mut out = Vec::new();
    let head = numbers[0] * 40 + numbers[1];
    for n in std::iter::once(&head).chain(&numbers[2..]) {
        let mut parts = vec![(n & 0x7F) as u8];
        let mut n = n >> 7;
        while n > 0 {
            parts.push(0x80 | (n & 0x7F) as u8);
            n >>= 7;
        }
        out.extend(parts.iter().rev());
    }
    wrap(OID, &[&out])
}

/// A positive number
pub(super) fn integer(bytes: &[u8]) -> Vec<u8> {
    let skip = bytes.iter().take_while(|b| **b == 0).count();
    let bytes = &bytes[skip.min(bytes.len().saturating_sub(1))..];
    let high = bytes.first().is_some_and(|b| b & 0x80 != 0);
    let zero: &[u8] = if high { &[0] } else { &[] };
    wrap(INTEGER, &[zero, bytes])
}

/// A large positive number in decimal digits
pub(super) fn decimal(bytes: &[u8]) -> String {
    let mut digits = vec![0_u32];
    for byte in bytes {
        let mut carry = u32::from(*byte);
        for digit in &mut digits {
            let value = *digit * 256 + carry;
            *digit = value % 10;
            carry = value / 10;
        }
        while carry > 0 {
            digits.push(carry % 10);
            carry /= 10;
        }
    }
    let digit = |d: &u32| char::from_digit(*d, 10).unwrap_or('0');
    digits.iter().rev().map(digit).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_come_back() {
        for name in [
            "1.2.840.113549.1.12.10.1.2",
            "2.5.4.3",
            "1.3.6.1.4.1.311.10.3.12",
        ] {
            let bytes = oid(name);
            assert_eq!(first(&bytes).unwrap().oid().unwrap(), name);
        }
        let long = vec![7_u8; 300];
        let wrapped = wrap(OCTETS, &[&long]);
        assert_eq!(first(&wrapped).unwrap().content, long);
        assert_eq!(integer(&[0, 0x80]), [2, 2, 0, 0x80]);
        assert_eq!(decimal(&[1, 0, 0]), "65536");
        assert_eq!(decimal(&[0]), "0");
        assert!(first(&wrapped[..20]).is_none(), "cut off");
        assert!(first(&[0x30, 0x84, 0xFF, 0xFF, 0xFF, 0xFF]).is_none());
    }
}
