//! Declarative seed→key transform for UDS security access.
//!
//! A key algorithm is described as a list of [`KeyOp`] applied in order to a
//! working buffer that starts as the seed. **No code is executed** — only this
//! fixed, auditable set of operations runs — which keeps untrusted plugins safe
//! while covering the common OEM seed/key schemes. If a scheme needs something
//! outside this set, it belongs in a dedicated signed plugin, not here.

use serde::{Deserialize, Serialize};

/// One operation in a declarative key transform.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum KeyOp {
    /// XOR each byte with a repeating key.
    Xor { value: Vec<u8> },
    /// Add a constant to each byte (wrapping).
    Add { value: u8 },
    /// Subtract a constant from each byte (wrapping).
    Sub { value: u8 },
    /// Bitwise NOT every byte.
    Not,
    /// Rotate the whole byte array left by `value` positions.
    RotlBytes { value: usize },
    /// Rotate the whole byte array right by `value` positions.
    RotrBytes { value: usize },
    /// Reverse the byte order.
    Reverse,
    /// Treat the first 4 bytes as a big-endian u32 and XOR with `value`.
    XorU32 { value: u32 },
    /// Treat the first 4 bytes as a big-endian u32 and add `value` (wrapping).
    AddU32 { value: u32 },
    /// Treat the first 4 bytes as a big-endian u32 and AND with `value`.
    AndU32 { value: u32 },
    /// Treat the first 4 bytes as a big-endian u32 and rotate left by `value` bits.
    RotlU32 { value: u32 },
    /// Treat the first 4 bytes as a big-endian u32 and multiply by `value` (wrapping).
    MulU32 { value: u32 },
    /// Keep only the first `value` bytes (key may be shorter than the seed).
    Take { value: usize },
}

fn with_u32(buf: &mut [u8], f: impl FnOnce(u32) -> u32) {
    if buf.len() >= 4 {
        let v = u32::from_be_bytes([buf[0], buf[1], buf[2], buf[3]]);
        let out = f(v).to_be_bytes();
        buf[..4].copy_from_slice(&out);
    }
}

/// Apply a sequence of operations to a seed and return the key.
pub fn apply(ops: &[KeyOp], seed: &[u8]) -> Vec<u8> {
    let mut buf = seed.to_vec();
    for op in ops {
        match op {
            KeyOp::Xor { value } if !value.is_empty() => {
                for (i, b) in buf.iter_mut().enumerate() {
                    *b ^= value[i % value.len()];
                }
            }
            KeyOp::Xor { .. } => {}
            KeyOp::Add { value } => buf.iter_mut().for_each(|b| *b = b.wrapping_add(*value)),
            KeyOp::Sub { value } => buf.iter_mut().for_each(|b| *b = b.wrapping_sub(*value)),
            KeyOp::Not => buf.iter_mut().for_each(|b| *b = !*b),
            KeyOp::RotlBytes { value } => {
                let n = buf.len();
                if n != 0 {
                    buf.rotate_left(value % n);
                }
            }
            KeyOp::RotrBytes { value } => {
                let n = buf.len();
                if n != 0 {
                    buf.rotate_right(value % n);
                }
            }
            KeyOp::Reverse => buf.reverse(),
            KeyOp::XorU32 { value } => with_u32(&mut buf, |v| v ^ value),
            KeyOp::AddU32 { value } => with_u32(&mut buf, |v| v.wrapping_add(*value)),
            KeyOp::AndU32 { value } => with_u32(&mut buf, |v| v & value),
            KeyOp::RotlU32 { value } => with_u32(&mut buf, |v| v.rotate_left(*value)),
            KeyOp::MulU32 { value } => with_u32(&mut buf, |v| v.wrapping_mul(*value)),
            KeyOp::Take { value } => buf.truncate(*value),
        }
    }
    buf
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xor_and_add() {
        let ops = vec![KeyOp::Xor { value: vec![0x55] }, KeyOp::Add { value: 1 }];
        assert_eq!(apply(&ops, &[0x00, 0xFF]), vec![0x55 + 1, (0xFF ^ 0x55u8).wrapping_add(1)]);
    }

    #[test]
    fn u32_rotate() {
        // 0x12345678 rotl 8 = 0x34567812
        let ops = vec![KeyOp::RotlU32 { value: 8 }];
        assert_eq!(apply(&ops, &[0x12, 0x34, 0x56, 0x78]), vec![0x34, 0x56, 0x78, 0x12]);
    }

    #[test]
    fn take_shortens() {
        let ops = vec![KeyOp::Take { value: 2 }];
        assert_eq!(apply(&ops, &[1, 2, 3, 4]), vec![1, 2]);
    }

    #[test]
    fn roundtrip_serde() {
        let ops = vec![
            KeyOp::XorU32 { value: 0xDEADBEEF },
            KeyOp::AddU32 { value: 0x1000 },
            KeyOp::Reverse,
        ];
        let json = serde_json::to_string(&ops).unwrap();
        let back: Vec<KeyOp> = serde_json::from_str(&json).unwrap();
        assert_eq!(ops, back);
    }
}
