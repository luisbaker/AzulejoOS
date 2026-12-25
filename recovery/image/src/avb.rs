// SPDX-License-Identifier: MIT
//! Verified boot (AVB): the hash footer at the end of a partition.
//!
//! Writes the same bytes as `avbtool add_hash_footer --algorithm
//! SHA256_RSA4096`. An unlocked bootloader takes any key, but wants a
//! well-formed footer. All numbers are big endian.

use rsa::pkcs1::DecodeRsaPrivateKey;
use rsa::pkcs8::{DecodePrivateKey, EncodePrivateKey, LineEnding};
use rsa::traits::PublicKeyParts;
use rsa::{BoxedUint, PrivateKey, PublicKey};
use sha2::{Digest, Sha256};

use crate::bytes::{be32, be64, index, pad, slice, text};
use crate::Result;

const BLOCK: usize = 4096;
const FOOTER: usize = 64;
const HEADER: usize = 256;
/// avbtool keeps this much of the partition for the metadata and footer.
const RESERVED: usize = 64 * 1024 + BLOCK;
const KEY_BITS: usize = 4096;
const KEY_BYTES: usize = KEY_BITS / 8;
const ALGORITHM_SHA256_RSA4096: u32 = 2;
/// The avbtool whose output this follows; the field takes part in the hash.
const RELEASE: &str = "avbtool 1.3.0";

pub struct Params {
    pub partition: String,
    pub partition_size: usize,
    /// Always the descriptor's own value. A higher one than the owner's
    /// original system has would lock that system out.
    pub rollback_index: u64,
    pub security_patch: String,
}

pub struct Key(PrivateKey);

impl Key {
    pub fn from_pem(pem: &str) -> Result<Self> {
        let key = PrivateKey::from_pkcs8_pem(pem)
            .or_else(|_| PrivateKey::from_pkcs1_pem(pem))
            .map_err(|e| format!("not an RSA private key in PEM form: {e}"))?;
        let bits = key.n().bit_width() as usize;
        if bits != KEY_BITS || *key.e() != BoxedUint::from(65537u32) {
            return Err(format!(
                "the key must be RSA-4096 with exponent 65537 (this one has {bits} bits)"
            ));
        }
        Ok(Self(key))
    }

    pub fn generate() -> Result<Self> {
        PrivateKey::new(&mut getrandom::SysRng, KEY_BITS)
            .map(Self)
            .map_err(|e| format!("cannot make a key: {e}"))
    }

    pub fn to_pem(&self) -> Result<String> {
        let pem = self
            .0
            .to_pkcs8_pem(LineEnding::LF)
            .map_err(|e| format!("cannot write the key: {e}"))?;
        Ok(pem.to_string())
    }

    /// AvbRSAPublicKeyHeader, the modulus n, and 2^8192 mod n.
    fn public_blob(&self) -> Vec<u8> {
        let n = modulus(&self.0);
        let low = u32::from_be_bytes([
            n[KEY_BYTES - 4],
            n[KEY_BYTES - 3],
            n[KEY_BYTES - 2],
            n[KEY_BYTES - 1],
        ]);
        // Newton's method for 1/n mod 2^32 (n is odd)
        let mut inverse = 1u32;
        for _ in 0..5 {
            inverse = inverse.wrapping_mul(2u32.wrapping_sub(low.wrapping_mul(inverse)));
        }
        let mut blob = (KEY_BITS as u32).to_be_bytes().to_vec();
        blob.extend_from_slice(&inverse.wrapping_neg().to_be_bytes());
        blob.extend_from_slice(&n);
        blob.extend_from_slice(&montgomery_square(&n));
        blob
    }
}

fn modulus(key: &PrivateKey) -> Vec<u8> {
    let bytes = key.n_bytes();
    let mut n = vec![0; KEY_BYTES.saturating_sub(bytes.len())];
    n.extend_from_slice(&bytes);
    n
}

/// 2^(2 * bits) mod n, big endian, for an n with its top bit set.
fn montgomery_square(n: &[u8]) -> Vec<u8> {
    let bits = n.len() * 8;
    // r -= n, dropping the borrow out of the top
    let subtract = |r: &mut [u8]| {
        let mut borrow = 0;
        for (x, y) in r.iter_mut().zip(n).rev() {
            let d = i16::from(*x) - i16::from(*y) - borrow;
            borrow = i16::from(d < 0);
            *x = d.rem_euclid(256) as u8;
        }
    };
    // 2^bits mod n is 2^bits - n, because n > 2^(bits - 1)
    let mut r = vec![0; n.len()];
    subtract(&mut r);
    for _ in 0..bits {
        let mut carry = 0;
        for x in r.iter_mut().rev() {
            let top = *x >> 7;
            *x = *x << 1 | carry;
            carry = top;
        }
        if carry == 1 || r.as_slice() >= n {
            subtract(&mut r);
        }
    }
    r
}

/// Bytes left in the partition, or an error that says how many are missing.
pub fn check_fits(image: usize, partition: usize) -> Result<usize> {
    if !partition.is_multiple_of(BLOCK) || partition < RESERVED {
        return Err(format!(
            "AVB_FOOTERS: a partition of {partition} bytes makes no sense"
        ));
    }
    let room = partition - RESERVED;
    room.checked_sub(image).ok_or_else(|| {
        format!(
            "the image does not fit: it is {} bytes too large ({image} bytes, and a partition of {partition} \
             has room for {room} beside the AVB footer). Make the recovery program smaller",
            image - room
        )
    })
}

fn property(key: &str, value: &str) -> Vec<u8> {
    let mut body = Vec::new();
    body.extend_from_slice(&(key.len() as u64).to_be_bytes());
    body.extend_from_slice(&(value.len() as u64).to_be_bytes());
    for part in [key, value] {
        body.extend_from_slice(part.as_bytes());
        body.push(0);
    }
    descriptor(0, body)
}

fn descriptor(tag: u64, mut body: Vec<u8>) -> Vec<u8> {
    pad(&mut body, 8);
    let mut out = tag.to_be_bytes().to_vec();
    out.extend_from_slice(&(body.len() as u64).to_be_bytes());
    out.extend(body);
    out
}

fn hash_descriptor(partition: &str, image: &[u8]) -> Vec<u8> {
    // The salt is the image's own hash, so the same input gives the same bytes
    let salt = Sha256::digest(image);
    let digest = Sha256::new()
        .chain_update(salt)
        .chain_update(image)
        .finalize();
    let mut body = (image.len() as u64).to_be_bytes().to_vec();
    let mut algorithm = b"sha256".to_vec();
    algorithm.resize(32, 0);
    body.extend(algorithm);
    for size in [partition.len(), salt.len(), digest.len(), 0] {
        body.extend_from_slice(&(size as u32).to_be_bytes());
    }
    body.extend_from_slice(&[0; 60]);
    body.extend_from_slice(partition.as_bytes());
    body.extend_from_slice(&salt);
    body.extend_from_slice(&digest);
    descriptor(2, body)
}

/// Returns the image filled up to its partition, with a signed hash footer.
pub fn add_hash_footer(image: &[u8], params: &Params, os_major: u32, key: &Key) -> Result<Vec<u8>> {
    check_fits(image.len(), params.partition_size)?;
    let name = &params.partition;
    let mut aux = hash_descriptor(name, image);
    aux.extend(property(
        &format!("com.android.build.{name}.os_version"),
        &os_major.to_string(),
    ));
    aux.extend(property(
        &format!("com.android.build.{name}.security_patch"),
        &params.security_patch,
    ));
    let descriptors = aux.len() as u64;
    let public = key.public_blob();
    aux.extend_from_slice(&public);
    pad(&mut aux, 64);
    let (hash, signature, public) = (32u64, KEY_BYTES as u64, public.len() as u64);
    let auth_size = (hash + signature).next_multiple_of(64);

    let mut header = b"AVB0".to_vec();
    header.extend_from_slice(&1u32.to_be_bytes()); // needs libavb 1.0
    header.extend_from_slice(&0u32.to_be_bytes());
    header.extend_from_slice(&auth_size.to_be_bytes());
    header.extend_from_slice(&(aux.len() as u64).to_be_bytes());
    header.extend_from_slice(&ALGORITHM_SHA256_RSA4096.to_be_bytes());
    for field in [
        0,
        hash, // hash: offset, size
        hash,
        signature, // signature
        descriptors,
        public, // public key
        descriptors + public,
        0, // key metadata
        0,
        descriptors, // descriptors
        params.rollback_index,
    ] {
        header.extend_from_slice(&field.to_be_bytes());
    }
    header.extend_from_slice(&[0; 8]); // flags, rollback index location
    header.extend_from_slice(RELEASE.as_bytes());
    header.resize(HEADER, 0);

    let signed = [header.as_slice(), &aux].concat();
    let mut auth = Sha256::digest(&signed).to_vec();
    let made = key
        .0
        .pkcs1v15_sign::<Sha256>(&signed)
        .map_err(|e| format!("cannot sign: {e}"))?;
    auth.extend_from_slice(&made);
    pad(&mut auth, 64);

    let mut out = image.to_vec();
    pad(&mut out, BLOCK);
    let offset = out.len() as u64;
    let vbmeta = [header, auth, aux].concat();
    out.extend_from_slice(&vbmeta);
    out.resize(params.partition_size - FOOTER, 0);
    out.extend_from_slice(b"AVBf");
    out.extend_from_slice(&1u32.to_be_bytes());
    out.extend_from_slice(&0u32.to_be_bytes());
    for field in [image.len() as u64, offset, vbmeta.len() as u64] {
        out.extend_from_slice(&field.to_be_bytes());
    }
    out.resize(params.partition_size, 0);
    Ok(out)
}

pub struct Footer {
    pub original_size: u64,
    pub vbmeta_offset: u64,
    pub vbmeta_size: u64,
}

impl Footer {
    /// None when the image has no footer.
    pub fn parse(image: &[u8]) -> Result<Option<Self>> {
        const WHAT: &str = "AVB footer";
        let Some(start) = image.len().checked_sub(FOOTER) else {
            return Ok(None);
        };
        let footer = &image[start..];
        if !footer.starts_with(b"AVBf") {
            return Ok(None);
        }
        Ok(Some(Self {
            original_size: be64(footer, 12, WHAT)?,
            vbmeta_offset: be64(footer, 20, WHAT)?,
            vbmeta_size: be64(footer, 28, WHAT)?,
        }))
    }
}

pub struct Descriptor {
    pub text: String,
    /// For a hash of this image: whether it matches.
    pub hash_ok: Option<bool>,
}

pub struct VbMeta {
    pub algorithm: u32,
    pub rollback_index: u64,
    pub flags: u32,
    pub release: String,
    pub signature_ok: bool,
    pub descriptors: Vec<Descriptor>,
}

impl VbMeta {
    pub fn parse(image: &[u8], footer: &Footer) -> Result<Self> {
        const WHAT: &str = "AVB metadata";
        let at = index(footer.vbmeta_offset, WHAT)?;
        let blob = slice(image, at, index(footer.vbmeta_size, WHAT)?, WHAT)?;
        let header = slice(blob, 0, HEADER, WHAT)?;
        if !header.starts_with(b"AVB0") {
            return Err("AVB metadata: no AVB0 at the start".into());
        }
        let field = |at| index(be64(header, at, WHAT)?, WHAT);
        let auth = slice(blob, HEADER, field(12)?, WHAT)?;
        let aux = slice(blob, HEADER + auth.len(), field(20)?, WHAT)?;
        let algorithm = be32(header, 28, WHAT)?;
        let hash = slice(auth, field(32)?, field(40)?, WHAT)?;
        let signature = slice(auth, field(48)?, field(56)?, WHAT)?;
        let public = slice(aux, field(64)?, field(72)?, WHAT)?;
        let signed = [header, aux].concat();
        let signature_ok = algorithm == ALGORITHM_SHA256_RSA4096
            && hash == Sha256::digest(&signed).as_slice()
            && verify(public, &signed, signature);

        let mut list = slice(aux, field(96)?, field(104)?, WHAT)?;
        let mut descriptors = Vec::new();
        while !list.is_empty() {
            let tag = be64(list, 0, WHAT)?;
            let body = slice(
                list,
                16,
                index(be64(list, 8, WHAT)?, WHAT)?,
                "AVB descriptor",
            )?;
            list = &list[16 + body.len()..];
            descriptors.push(read_descriptor(tag, body, image)?);
        }
        Ok(Self {
            algorithm,
            rollback_index: be64(header, 112, WHAT)?,
            flags: be32(header, 120, WHAT)?,
            release: text(&header[128..176]),
            signature_ok,
            descriptors,
        })
    }
}

fn verify(public: &[u8], signed: &[u8], signature: &[u8]) -> bool {
    if public.len() != 8 + 2 * KEY_BYTES || !public.starts_with(&(KEY_BITS as u32).to_be_bytes()) {
        return false;
    }
    let Ok(n) = BoxedUint::from_be_slice(&public[8..8 + KEY_BYTES], KEY_BITS as u32) else {
        return false;
    };
    PublicKey::new(n, BoxedUint::from(65537u32))
        .is_ok_and(|key| key.pkcs1v15_verify::<Sha256>(signed, signature).is_ok())
}

fn read_descriptor(tag: u64, body: &[u8], image: &[u8]) -> Result<Descriptor> {
    const WHAT: &str = "AVB descriptor";
    let mut hash_ok = None;
    let text = match tag {
        0 => {
            let key_size = index(be64(body, 0, WHAT)?, WHAT)?;
            let value_size = index(be64(body, 8, WHAT)?, WHAT)?;
            let key = slice(body, 16, key_size, WHAT)?;
            let value = slice(body, 16 + key_size + 1, value_size, WHAT)?;
            format!("property {} = {}", text(key), text(value))
        }
        2 => {
            let size = index(be64(body, 0, WHAT)?, WHAT)?;
            let algorithm = text(slice(body, 8, 32, WHAT)?);
            let sizes = [40, 44, 48].map(|at| be32(body, at, WHAT).map(|v| v as usize));
            let [name_size, salt_size, digest_size] = sizes;
            let name = slice(body, 116, name_size?, WHAT)?;
            let salt = slice(body, 116 + name.len(), salt_size?, WHAT)?;
            let digest = slice(body, 116 + name.len() + salt.len(), digest_size?, WHAT)?;
            let content = slice(image, 0, size, "image named by the AVB hash")?;
            if algorithm == "sha256" {
                let made = Sha256::new()
                    .chain_update(salt)
                    .chain_update(content)
                    .finalize();
                hash_ok = Some(made.as_slice() == digest);
            }
            format!("{algorithm} hash of {}, {size} bytes", text(name))
        }
        _ => format!("tag {tag}, {} bytes", body.len()),
    };
    Ok(Descriptor { text, hash_ok })
}
