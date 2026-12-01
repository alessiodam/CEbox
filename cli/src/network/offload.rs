use cebox_core::peripherals::control_reply;
use p256::{
    PublicKey, SecretKey,
    ecdsa::{
        Signature as P256Signature, VerifyingKey as P256Key, signature::hazmat::PrehashVerifier,
    },
    elliptic_curve::sec1::ToSec1Point,
};
use p384::ecdsa::{Signature as P384Signature, VerifyingKey as P384Key};
use rsa::{BoxedUint, Pkcs1v15Sign, PublicKey as RsaKey, pss::Pss};
use sha2::{Digest, Sha256, Sha384, Sha512};

pub const CAPABILITIES: u8 = 0x3F;

const HEADER_SIZE: usize = 18;
const OP_OFFSET: usize = 15;
const OP_X25519: u8 = 11;
const OP_RSA_VERIFY: u8 = 12;
const OP_RANDOM: u8 = 13;
const OP_P256: u8 = 14;
const OP_ECDSA_VERIFY: u8 = 15;
const OP_ECDSA_P384_VERIFY: u8 = 16;
const OP_SHA: u8 = 17;
const STATUS_OK: u8 = 0;
const STATUS_BAD_REQUEST: u8 = 1;
const STATUS_REJECTED: u8 = 5;
const KEY_SIZE: usize = 32;
const P256_POINT_SIZE: usize = 65;
const P384_SIZE: usize = 48;
const RSA_HEADER_SIZE: usize = 36;
const RSA_MAX_BYTES: usize = 512;
const RSA_PKCS1_SHA256: u8 = 1;
const RSA_PSS_SHA256: u8 = 2;
const SHA384: u8 = 1;
const SHA512: u8 = 2;
const SHA_MAX: usize = 1024;
const RANDOM_MAX: u8 = 64;

type Answer = (u8, Vec<u8>);

fn bad() -> Answer {
    (STATUS_BAD_REQUEST, Vec::new())
}

fn verdict(valid: bool) -> Answer {
    (if valid { STATUS_OK } else { STATUS_REJECTED }, Vec::new())
}

fn x25519(body: &[u8]) -> Answer {
    let (Ok(scalar), Ok(point)) = (body[..KEY_SIZE].try_into(), body[KEY_SIZE..].try_into()) else {
        return bad();
    };
    let shared = x25519_dalek::x25519(scalar, point);
    if shared.iter().all(|byte| *byte == 0) {
        return (STATUS_REJECTED, Vec::new());
    }
    (STATUS_OK, shared.to_vec())
}

fn p256(body: &[u8]) -> Answer {
    let Ok(secret) = SecretKey::from_slice(&body[..KEY_SIZE]) else {
        return bad();
    };
    if body.len() == KEY_SIZE {
        let point = secret.public_key().to_sec1_point(false);
        return (STATUS_OK, point.as_bytes().to_vec());
    }
    let Ok(peer) = PublicKey::from_sec1_bytes(&body[KEY_SIZE..]) else {
        return bad();
    };
    let shared = p256::ecdh::diffie_hellman(secret.to_nonzero_scalar(), peer.as_affine());
    (STATUS_OK, shared.raw_secret_bytes().to_vec())
}

fn ecdsa_p256(body: &[u8]) -> Answer {
    let (digest, rest) = body.split_at(KEY_SIZE);
    let (key, signature) = rest.split_at(P256_POINT_SIZE);
    let Ok(key) = P256Key::from_sec1_bytes(key) else {
        return bad();
    };
    let Ok(signature) = P256Signature::from_slice(signature) else {
        return verdict(false);
    };
    verdict(key.verify_prehash(digest, &signature).is_ok())
}

fn ecdsa_p384(body: &[u8]) -> Answer {
    let (digest, rest) = body.split_at(P384_SIZE);
    let (key, signature) = rest.split_at(2 * P384_SIZE + 1);
    let Ok(key) = P384Key::from_sec1_bytes(key) else {
        return bad();
    };
    let Ok(signature) = P384Signature::from_slice(signature) else {
        return verdict(false);
    };
    verdict(key.verify_prehash(digest, &signature).is_ok())
}

fn rsa_verify(body: &[u8]) -> Answer {
    let Some(header) = body.get(..RSA_HEADER_SIZE) else {
        return bad();
    };
    let modulus_length = usize::from(u16::from_le_bytes([header[33], header[34]]));
    let exponent_length = usize::from(header[35]);
    if modulus_length == 0
        || modulus_length > RSA_MAX_BYTES
        || exponent_length == 0
        || body.len() != RSA_HEADER_SIZE + 2 * modulus_length + exponent_length
    {
        return bad();
    }
    let digest = &header[1..1 + KEY_SIZE];
    let modulus = &body[RSA_HEADER_SIZE..RSA_HEADER_SIZE + modulus_length];
    let exponent = &body[RSA_HEADER_SIZE + modulus_length..][..exponent_length];
    let signature = &body[RSA_HEADER_SIZE + modulus_length + exponent_length..];
    let Ok(key) = RsaKey::new(
        BoxedUint::from_be_slice_vartime(modulus),
        BoxedUint::from_be_slice_vartime(exponent),
    ) else {
        return bad();
    };
    let checked = match header[0] {
        RSA_PKCS1_SHA256 => key.verify(Pkcs1v15Sign::new::<Sha256>(), digest, signature),
        RSA_PSS_SHA256 => key.verify(Pss::<Sha256>::new(), digest, signature),
        _ => return bad(),
    };
    verdict(checked.is_ok())
}

fn sha(body: &[u8]) -> Answer {
    let data = &body[1..];
    match body[0] {
        SHA384 => (STATUS_OK, Sha384::digest(data).to_vec()),
        SHA512 => (STATUS_OK, Sha512::digest(data).to_vec()),
        _ => bad(),
    }
}

fn random(count: u8) -> Answer {
    let mut bytes = vec![0; usize::from(count)];
    match getrandom::fill(&mut bytes) {
        Ok(()) => (STATUS_OK, bytes),
        Err(_) => bad(),
    }
}

fn answer(op: u8, body: &[u8]) -> Answer {
    match (op, body.len()) {
        (OP_X25519, 64) => x25519(body),
        (OP_RSA_VERIFY, _) => rsa_verify(body),
        (OP_RANDOM, 1..) if (1..=RANDOM_MAX).contains(&body[0]) => random(body[0]),
        (OP_P256, 32 | 97) => p256(body),
        (OP_ECDSA_VERIFY, 161) => ecdsa_p256(body),
        (OP_ECDSA_P384_VERIFY, 241) => ecdsa_p384(body),
        (OP_SHA, length) if (1..=1 + SHA_MAX).contains(&length) => sha(body),
        _ => bad(),
    }
}

pub fn reply(request: &[u8]) -> Option<Vec<u8>> {
    let op = *request.get(OP_OFFSET)?;
    let (status, body) = answer(op, request.get(HEADER_SIZE..)?);
    control_reply(request, status, &body)
}

#[cfg(test)]
mod tests {
    use p256::ecdsa::{SigningKey as P256Signer, signature::hazmat::PrehashSigner};
    use p384::ecdsa::SigningKey as P384Signer;

    use super::*;

    fn hex(text: &str) -> Vec<u8> {
        (0..text.len())
            .step_by(2)
            .map(|at| u8::from_str_radix(&text[at..at + 2], 16).unwrap())
            .collect()
    }

    #[test]
    fn x25519_matches_the_rfc_7748_vector() {
        let mut body = hex("a546e36bf0527c9d3b16154b82465edd62144c0ac1fc5a18506a2244ba449ac4");
        body.extend(hex(
            "e6db6867583030db3594c1a424b15f7c726624ec26b3353b10a903a6d0ab1c4c",
        ));
        let expected = hex("c3da55379de9c6908e94ea4df28d084f32eccf03491c71f754b4075577a28552");
        assert_eq!(answer(OP_X25519, &body), (STATUS_OK, expected));
        assert_eq!(answer(OP_X25519, &[0; 64]).0, STATUS_REJECTED);
    }

    #[test]
    fn sha384_and_sha512_hash_the_body() {
        let expected = hex(
            "cb00753f45a35e8bb5a03d699ac65007272c32ab0eded1631a8b605a43ff5bed8086072ba1e7cc2358baeca134c825a7",
        );
        assert_eq!(answer(OP_SHA, b"\x01abc"), (STATUS_OK, expected));
        assert_eq!(answer(OP_SHA, b"\x02").1.len(), 64);
        assert_eq!(answer(OP_SHA, b"\x03abc").0, STATUS_BAD_REQUEST);
    }

    #[test]
    fn p256_key_agreement_is_symmetric() {
        let alice = [0x11; KEY_SIZE];
        let bob = [0x22; KEY_SIZE];
        let (status, alice_public) = answer(OP_P256, &alice);
        assert_eq!((status, alice_public.len()), (STATUS_OK, P256_POINT_SIZE));
        let bob_public = answer(OP_P256, &bob).1;
        let one = answer(OP_P256, &[&alice[..], &bob_public].concat());
        let two = answer(OP_P256, &[&bob[..], &alice_public].concat());
        assert_eq!(one.0, STATUS_OK);
        assert_eq!(one, two);
        assert_eq!(answer(OP_P256, &[0; KEY_SIZE]).0, STATUS_BAD_REQUEST);
    }

    #[test]
    fn ecdsa_checks_accept_good_signatures_and_reject_bad_ones() {
        let digest = [0x5A; KEY_SIZE];
        let signer = P256Signer::from_slice(&[0x33; KEY_SIZE]).unwrap();
        let signature: P256Signature = signer.sign_prehash(&digest).unwrap();
        let key = signer.verifying_key().to_sec1_point(false);
        let body = [&digest[..], key.as_bytes(), &signature.to_bytes()].concat();
        assert_eq!(answer(OP_ECDSA_VERIFY, &body).0, STATUS_OK);
        let mut forged = body.clone();
        forged[0] ^= 1;
        assert_eq!(answer(OP_ECDSA_VERIFY, &forged).0, STATUS_REJECTED);

        let digest = [0xA5; P384_SIZE];
        let signer = P384Signer::from_slice(&[0x44; P384_SIZE]).unwrap();
        let signature: P384Signature = signer.sign_prehash(&digest).unwrap();
        let key = signer.verifying_key().to_sec1_point(false);
        let body = [&digest[..], key.as_bytes(), &signature.to_bytes()].concat();
        assert_eq!(answer(OP_ECDSA_P384_VERIFY, &body).0, STATUS_OK);
        let mut forged = body;
        forged[1] ^= 1;
        assert_eq!(answer(OP_ECDSA_P384_VERIFY, &forged).0, STATUS_REJECTED);
    }

    #[test]
    fn random_returns_the_requested_count() {
        assert_eq!(answer(OP_RANDOM, &[16]).1.len(), 16);
        assert_eq!(answer(OP_RANDOM, &[0]).0, STATUS_BAD_REQUEST);
        assert_eq!(answer(OP_RANDOM, &[RANDOM_MAX + 1]).0, STATUS_BAD_REQUEST);
    }

    #[test]
    fn hostile_requests_never_panic() {
        for op in 0..=255u8 {
            for length in [0, 1, 2, 31, 32, 33, 36, 64, 97, 161, 241, 300, 1100] {
                let _ = answer(op, &vec![0xFF; length]);
                let _ = answer(op, &vec![0x01; length]);
            }
        }
        let mut rsa = vec![RSA_PKCS1_SHA256];
        rsa.extend([0; 32]);
        rsa.extend([2, 0, 1]);
        rsa.extend([0xFF, 0xFF, 3, 0xAA, 0xBB]);
        assert_eq!(answer(OP_RSA_VERIFY, &rsa).0, STATUS_BAD_REQUEST);
    }
}
