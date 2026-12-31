//! The functions of a PDF, which turn the parts of a gradient or amounts of ink into colors.
use lopdf::{Dictionary, Document as Pdf, Object};

use super::{MAX_STREAM, number};

#[derive(Clone, Debug)]
pub(super) enum Function {
    /// Several functions with one result each.
    Each(Vec<Function>),
    Known {
        domain: Vec<f64>,
        range: Vec<f64>,
        kind: Kind,
    },
}

#[derive(Clone, Debug)]
pub(super) enum Kind {
    Samples {
        size: Vec<usize>,
        encode: Vec<f64>,
        decode: Vec<f64>,
        values: Vec<f64>,
    },
    Power {
        from: Vec<f64>,
        to: Vec<f64>,
        power: f64,
    },
    Parts {
        functions: Vec<Function>,
        bounds: Vec<f64>,
        encode: Vec<f64>,
    },
    Program(Vec<Word>),
}

/// A word of a program in the calculator language.
#[derive(Clone, Debug)]
pub(super) enum Word {
    Number(f64),
    Name(String),
    Block(Vec<Word>),
}

fn between(x: f64, limits: &[f64], n: usize) -> f64 {
    match (limits.get(2 * n), limits.get(2 * n + 1)) {
        (Some(a), Some(b)) if a <= b => x.clamp(*a, *b),
        _ => x,
    }
}

fn scaled(x: f64, from: (f64, f64), to: (f64, f64)) -> f64 {
    if (from.1 - from.0).abs() < 1e-12 {
        return to.0;
    }
    to.0 + (x - from.0) / (from.1 - from.0) * (to.1 - to.0)
}

impl Function {
    pub fn read(pdf: &Pdf, object: &Object, depth: u8) -> Option<Self> {
        if depth > 6 {
            return None;
        }
        let (_, object) = pdf.dereference(object).ok()?;
        if let Ok(list) = object.as_array() {
            let all = list.iter().map(|f| Self::read(pdf, f, depth + 1));
            return Some(Self::Each(all.collect::<Option<_>>()?));
        }
        let stream = object.as_stream().ok();
        let dict: &Dictionary = match stream {
            Some(stream) => &stream.dict,
            None => object.as_dict().ok()?,
        };
        let list = |key: &[u8]| -> Option<Vec<f64>> {
            let list = dict.get_deref(key, pdf).ok()?.as_array().ok()?;
            let value = |o| number(pdf.dereference(o).ok()?.1);
            Some(list.iter().filter_map(value).collect())
        };
        let one = |key: &[u8]| dict.get_deref(key, pdf).ok().and_then(number);
        let domain = list(b"Domain").unwrap_or_else(|| vec![0.0, 1.0]);
        let range = list(b"Range").unwrap_or_default();
        let kind = match one(b"FunctionType")? as i64 {
            0 => {
                let size = list(b"Size")?;
                let size: Vec<usize> = size.iter().map(|v| v.max(1.0) as usize).collect();
                let outputs = range.len() / 2;
                let points = size
                    .iter()
                    .try_fold(1_usize, |all, n| all.checked_mul(*n))?;
                let count = points.checked_mul(outputs).filter(|n| *n <= 4_000_000)?;
                let bits = one(b"BitsPerSample")? as usize;
                if !(1..=32).contains(&bits) || size.len() > 4 || size.is_empty() {
                    return None;
                }
                let data = stream?.get_plain_content_with_limit(MAX_STREAM).ok()?;
                let most = ((1_u64 << bits) - 1) as f64;
                let sample = |n: usize| {
                    let first = n * bits;
                    let bit = |i: usize| {
                        let byte = data.get(i / 8).copied().unwrap_or(0);
                        u64::from(byte >> (7 - i % 8) & 1)
                    };
                    (first..first + bits).fold(0, |v, i| v << 1 | bit(i)) as f64 / most
                };
                let whole = || size.iter().flat_map(|n| [0.0, (*n - 1) as f64]).collect();
                Kind::Samples {
                    encode: list(b"Encode").unwrap_or_else(whole),
                    decode: list(b"Decode").unwrap_or_else(|| range.clone()),
                    values: (0..count).map(sample).collect(),
                    size,
                }
            }
            2 => Kind::Power {
                from: list(b"C0").unwrap_or_else(|| vec![0.0]),
                to: list(b"C1").unwrap_or_else(|| vec![1.0]),
                power: one(b"N")?,
            },
            3 => {
                let functions = dict.get_deref(b"Functions", pdf).ok()?.as_array().ok()?;
                let functions = functions.iter().map(|f| Self::read(pdf, f, depth + 1));
                Kind::Parts {
                    functions: functions.collect::<Option<_>>()?,
                    bounds: list(b"Bounds")?,
                    encode: list(b"Encode")?,
                }
            }
            4 => {
                let text = stream?.get_plain_content_with_limit(1 << 20).ok()?;
                let text = String::from_utf8_lossy(&text);
                let text = text.replace('{', " { ").replace('}', " } ");
                let mut words = text.split_whitespace().skip(1);
                Kind::Program(block(&mut words, 0)?)
            }
            _ => return None,
        };
        Some(Self::Known {
            domain,
            range,
            kind,
        })
    }

    pub fn call(&self, input: &[f64]) -> Vec<f64> {
        let (domain, range, kind) = match self {
            Self::Each(all) => return all.iter().flat_map(|f| f.call(input)).collect(),
            Self::Known {
                domain,
                range,
                kind,
            } => (domain, range, kind),
        };
        let input = input.iter().enumerate();
        let input: Vec<f64> = input.map(|(n, x)| between(*x, domain, n)).collect();
        let x = input.first().copied().unwrap_or(0.0);
        let mut out = match kind {
            Kind::Power { from, to, power } => {
                let share = if x == 0.0 && *power == 0.0 {
                    1.0
                } else {
                    x.powf(*power)
                };
                let both = from.iter().zip(to);
                both.map(|(a, b)| a + share * (b - a)).collect()
            }
            Kind::Parts {
                functions,
                bounds,
                encode,
            } => {
                let n = bounds.iter().take_while(|b| x >= **b).count();
                let n = n.min(functions.len().saturating_sub(1));
                let start = domain.first().copied().unwrap_or(0.0);
                let end = domain.get(1).copied().unwrap_or(1.0);
                let from = if n == 0 { start } else { bounds[n - 1] };
                let to = bounds.get(n).copied().unwrap_or(end);
                let part = (
                    encode.get(2 * n).copied().unwrap_or(0.0),
                    encode.get(2 * n + 1).copied().unwrap_or(1.0),
                );
                match functions.get(n) {
                    Some(f) => f.call(&[scaled(x, (from, to), part)]),
                    None => Vec::new(),
                }
            }
            Kind::Samples {
                size,
                encode,
                decode,
                values,
            } => {
                let outputs = range.len() / 2;
                // The point between the samples, along each input
                let places: Vec<f64> = (0..size.len())
                    .map(|n| {
                        let x = input.get(n).copied().unwrap_or(0.0);
                        let from = (
                            domain.get(2 * n).copied().unwrap_or(0.0),
                            domain.get(2 * n + 1).copied().unwrap_or(1.0),
                        );
                        let to = (
                            encode.get(2 * n).copied().unwrap_or(0.0),
                            encode.get(2 * n + 1).copied().unwrap_or(0.0),
                        );
                        scaled(x, from, to).clamp(0.0, (size[n] - 1) as f64)
                    })
                    .collect();
                let mut sums = vec![0.0; outputs];
                for corner in 0..1_usize << size.len() {
                    let (mut at, mut step, mut weight) = (0, 1, 1.0);
                    for (n, place) in places.iter().enumerate() {
                        let low = place.floor();
                        let upper = corner >> n & 1 == 1;
                        weight *= if upper {
                            place - low
                        } else {
                            1.0 - (place - low)
                        };
                        let index = (low as usize + usize::from(upper)).min(size[n] - 1);
                        at += index * step;
                        step *= size[n];
                    }
                    if weight > 0.0 {
                        for (j, sum) in sums.iter_mut().enumerate() {
                            *sum += weight * values.get(at * outputs + j).copied().unwrap_or(0.0);
                        }
                    }
                }
                let decoded = |(n, v): (usize, &f64)| {
                    let to = (
                        decode.get(2 * n).copied().unwrap_or(0.0),
                        decode.get(2 * n + 1).copied().unwrap_or(1.0),
                    );
                    to.0 + v * (to.1 - to.0)
                };
                sums.iter().enumerate().map(decoded).collect()
            }
            Kind::Program(words) => {
                let mut stack = input;
                let mut left = 100_000;
                run(words, &mut stack, &mut left);
                stack
            }
        };
        for (n, value) in out.iter_mut().enumerate() {
            *value = between(*value, range, n);
        }
        out
    }
}

fn block<'a>(words: &mut impl Iterator<Item = &'a str>, depth: u8) -> Option<Vec<Word>> {
    if depth > 30 {
        return None;
    }
    let mut out = Vec::new();
    while let Some(word) = words.next() {
        out.push(match word {
            "}" => return Some(out),
            "{" => Word::Block(block(words, depth + 1)?),
            word => match word.parse() {
                Ok(n) => Word::Number(n),
                Err(_) => Word::Name(word.to_owned()),
            },
        });
    }
    Some(out)
}

/// `None` ends the program, because something is missing.
fn run(words: &[Word], stack: &mut Vec<f64>, left: &mut usize) -> Option<()> {
    for (at, word) in words.iter().enumerate() {
        *left = left.checked_sub(1)?;
        let name = match word {
            Word::Number(n) => {
                stack.push(*n);
                continue;
            }
            Word::Block(_) => continue,
            Word::Name(name) => name.as_str(),
        };
        let choice = |back: usize| match words.get(at.checked_sub(back)?)? {
            Word::Block(words) => Some(words),
            _ => None,
        };
        let truth = |is: bool| if is { 1.0 } else { 0.0 };
        match name {
            "if" => {
                if stack.pop()? != 0.0 {
                    run(choice(1)?, stack, left)?;
                }
            }
            "ifelse" => {
                let which = if stack.pop()? == 0.0 { 1 } else { 2 };
                run(choice(which)?, stack, left)?;
            }
            "exch" => {
                let last = stack.len();
                stack.swap(last.checked_sub(1)?, last.checked_sub(2)?);
            }
            "true" => stack.push(1.0),
            "false" => stack.push(0.0),
            "pop" => {
                stack.pop()?;
            }
            "dup" => stack.push(*stack.last()?),
            "copy" => {
                let n = stack.pop()?.max(0.0) as usize;
                let from = stack.len().checked_sub(n)?;
                stack.extend_from_within(from..);
            }
            "index" => {
                let n = stack.pop()?.max(0.0) as usize;
                stack.push(*stack.get(stack.len().checked_sub(n + 1)?)?);
            }
            "roll" => {
                let by = stack.pop()? as i64;
                let n = stack.pop()?.max(0.0) as usize;
                let from = stack.len().checked_sub(n)?;
                if n > 0 {
                    stack[from..].rotate_right(by.rem_euclid(n as i64) as usize);
                }
            }
            "abs" | "neg" | "ceiling" | "floor" | "round" | "truncate" | "cvi" | "cvr" | "sqrt"
            | "sin" | "cos" | "ln" | "log" | "not" => {
                let a = stack.pop()?;
                stack.push(match name {
                    "abs" => a.abs(),
                    "neg" => -a,
                    "ceiling" => a.ceil(),
                    "floor" => a.floor(),
                    "round" => (a + 0.5).floor(),
                    "truncate" | "cvi" => a.trunc(),
                    "sqrt" => a.max(0.0).sqrt(),
                    "sin" => a.to_radians().sin(),
                    "cos" => a.to_radians().cos(),
                    "ln" => a.max(1e-300).ln(),
                    "log" => a.max(1e-300).log10(),
                    "not" => truth(a == 0.0),
                    _ => a,
                });
            }
            _ => {
                let (b, a) = (stack.pop()?, stack.pop()?);
                let near = (a - b).abs() < 1e-9;
                stack.push(match name {
                    "add" => a + b,
                    "sub" => a - b,
                    "mul" => a * b,
                    "div" if b != 0.0 => a / b,
                    "idiv" if b != 0.0 => (a / b).trunc(),
                    "mod" if b != 0.0 => a % b,
                    "exp" => a.powf(b),
                    "atan" => a.atan2(b).to_degrees().rem_euclid(360.0),
                    "eq" => truth(near),
                    "ne" => truth(!near),
                    "gt" => truth(a > b),
                    "ge" => truth(a >= b),
                    "lt" => truth(a < b),
                    "le" => truth(a <= b),
                    "and" => (a as i64 & b as i64) as f64,
                    "or" => (a as i64 | b as i64) as f64,
                    "xor" => (a as i64 ^ b as i64) as f64,
                    "bitshift" if (-32.0..=32.0).contains(&b) => {
                        let shift = b.abs() as u32;
                        if b >= 0.0 {
                            ((a as i64) << shift) as f64
                        } else {
                            (a as i64 >> shift) as f64
                        }
                    }
                    _ => return None,
                });
            }
        }
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use lopdf::{Stream, dictionary};

    use super::*;

    fn close(a: &[f64], b: &[f64]) {
        assert_eq!(a.len(), b.len());
        for (x, y) in a.iter().zip(b) {
            assert!((x - y).abs() < 1e-3, "{a:?} {b:?}");
        }
    }

    fn list(all: &[f32]) -> Object {
        Object::Array(all.iter().map(|v| Object::Real((*v).into())).collect())
    }

    #[test]
    fn all_kinds_give_their_values() {
        let pdf = Pdf::new();
        let line = dictionary! {
            "FunctionType" => 2, "N" => 1, "Domain" => list(&[0.0, 1.0]),
            "C0" => list(&[0.0, 1.0]), "C1" => list(&[1.0, 0.0]),
        };
        let line = Object::Dictionary(line);
        let f = Function::read(&pdf, &line, 0).unwrap();
        close(&f.call(&[0.25]), &[0.25, 0.75]);
        close(&f.call(&[7.0]), &[1.0, 0.0]);

        let parts = dictionary! {
            "FunctionType" => 3, "Domain" => list(&[0.0, 1.0]), "Bounds" => list(&[0.5]),
            "Encode" => list(&[0.0, 1.0, 1.0, 0.0]),
            "Functions" => vec![line.clone(), line],
        };
        let f = Function::read(&pdf, &Object::Dictionary(parts), 0).unwrap();
        close(&f.call(&[0.25]), &[0.5, 0.5]);
        close(&f.call(&[1.0]), &[0.0, 1.0]);

        let samples = dictionary! {
            "FunctionType" => 0, "Domain" => list(&[0.0, 1.0]), "Range" => list(&[0.0, 1.0]),
            "Size" => vec![Object::Integer(3)], "BitsPerSample" => 8,
        };
        let samples = Object::Stream(Stream::new(samples, vec![0, 255, 0]));
        let f = Function::read(&pdf, &samples, 0).unwrap();
        close(&f.call(&[0.25]), &[0.5]);
        close(&f.call(&[0.5]), &[1.0]);

        let program = dictionary! {
            "FunctionType" => 4, "Domain" => list(&[0.0, 1.0]),
            "Range" => list(&[0.0, 1.0, 0.0, 1.0]),
        };
        let words = b"{dup 0.5 gt {1 exch sub} {2 mul} ifelse 0.25 exch 2 1 roll}";
        let program = Object::Stream(Stream::new(program, words.to_vec()));
        let f = Function::read(&pdf, &program, 0).unwrap();
        close(&f.call(&[0.25]), &[0.5, 0.25]);
        close(&f.call(&[0.75]), &[0.25, 0.25]);
    }

    #[test]
    fn programs_that_never_end_or_lack_values_are_harmless() {
        let pdf = Pdf::new();
        for text in ["{add}", "{1 2 roll roll}", "{{{{", "", "{9 copy index if}"] {
            let about = dictionary! { "FunctionType" => 4 };
            let program = Object::Stream(Stream::new(about, text.as_bytes().to_vec()));
            if let Some(f) = Function::read(&pdf, &program, 0) {
                f.call(&[0.5]);
            }
        }
    }
}
