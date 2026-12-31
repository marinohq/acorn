//! Mosh UDP datagram framing, AES-128-OCB3 encryption, fragmentation, and zlib compression.
//!
//! Wire format per Mosh specification:
//! - 8-byte sequence number (bit 63 = direction: `0` client->server, `1` server->client)
//! - 12-byte OCB3 nonce = `[0, 0, 0, 0] || seq_be_bytes`
//! - Plaintext: `timestamp (u16 BE) || timestamp_reply (u16 BE) || fragment_id (u64 BE) || frag_num_and_final (u16 BE) || fragment_payload`

use std::collections::BTreeMap;
use std::io::{Read, Write};

use flate2::Compression;
use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;

use crate::MoshError;
use crate::ocb3::{Aes128Ocb3, NONCE_LEN};

/// Direction bit in the 64-bit Mosh sequence number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    ClientToServer,
    ServerToClient,
}

/// Decrypted Mosh UDP packet containing one fragment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Packet {
    pub direction: Direction,
    pub seq: u64,
    pub timestamp: u16,
    pub timestamp_reply: u16,
    pub fragment_id: u64,
    pub fragment_num: u16,
    pub is_final: bool,
    pub payload: Vec<u8>,
}

/// Maximum accepted uncompressed SSP instruction size (1 MiB) to guard against zip bombs.
pub const MAX_DECOMPRESSED_BYTES: usize = 1024 * 1024;
/// Default safe UDP MTU payload budget for Mosh fragments.
pub const DEFAULT_FRAGMENT_MTU: usize = 1200;

fn build_nonce(direction: Direction, seq: u64) -> ([u8; 8], [u8; NONCE_LEN]) {
    let dir_bit = match direction {
        Direction::ClientToServer => 0u64,
        Direction::ServerToClient => 1u64 << 63,
    };
    let wire_seq = (seq & !(1u64 << 63)) | dir_bit;
    let seq_bytes = wire_seq.to_be_bytes();
    let mut nonce = [0u8; NONCE_LEN];
    nonce[4..12].copy_from_slice(&seq_bytes);
    (seq_bytes, nonce)
}

/// Seal a [`Packet`] into an encrypted Mosh UDP datagram (`seq(8) || ocb3_ct_and_tag`).
///
/// # Errors
/// [`MoshError::InvalidPacket`] if the payload is far larger than any datagram.
pub fn seal_packet(cipher: &Aes128Ocb3, pkt: &Packet) -> Result<Vec<u8>, MoshError> {
    let (seq_bytes, nonce) = build_nonce(pkt.direction, pkt.seq);
    let mut plain = Vec::with_capacity(14 + pkt.payload.len());
    plain.extend_from_slice(&pkt.timestamp.to_be_bytes());
    plain.extend_from_slice(&pkt.timestamp_reply.to_be_bytes());
    plain.extend_from_slice(&pkt.fragment_id.to_be_bytes());
    let frag_field = (pkt.fragment_num & 0x7fff) | if pkt.is_final { 0x8000 } else { 0 };
    plain.extend_from_slice(&frag_field.to_be_bytes());
    plain.extend_from_slice(&pkt.payload);

    let ct = cipher.encrypt(&nonce, b"", &plain)?;
    let mut datagram = Vec::with_capacity(8 + ct.len());
    datagram.extend_from_slice(&seq_bytes);
    datagram.extend_from_slice(&ct);
    Ok(datagram)
}

/// Open and authenticate an incoming Mosh UDP datagram.
///
/// # Errors
/// Returns [`MoshError::InvalidPacket`] or [`MoshError::AuthFailed`].
pub fn open_packet(cipher: &Aes128Ocb3, datagram: &[u8]) -> Result<Packet, MoshError> {
    if datagram.len() < 8 + 16 {
        return Err(MoshError::InvalidPacket);
    }
    let mut seq_bytes = [0u8; 8];
    seq_bytes.copy_from_slice(&datagram[..8]);
    let wire_seq = u64::from_be_bytes(seq_bytes);
    let direction = if (wire_seq >> 63) == 1 {
        Direction::ServerToClient
    } else {
        Direction::ClientToServer
    };
    let seq = wire_seq & !(1u64 << 63);

    let mut nonce = [0u8; NONCE_LEN];
    nonce[4..12].copy_from_slice(&seq_bytes);

    let plain = cipher.decrypt(&nonce, b"", &datagram[8..])?;
    if plain.len() < 14 {
        return Err(MoshError::InvalidPacket);
    }
    let timestamp = u16::from_be_bytes([plain[0], plain[1]]);
    let timestamp_reply = u16::from_be_bytes([plain[2], plain[3]]);
    let fragment_id = u64::from_be_bytes([
        plain[4], plain[5], plain[6], plain[7], plain[8], plain[9], plain[10], plain[11],
    ]);
    let frag_field = u16::from_be_bytes([plain[12], plain[13]]);
    let is_final = (frag_field & 0x8000) != 0;
    let fragment_num = frag_field & 0x7fff;

    Ok(Packet {
        direction,
        seq,
        timestamp,
        timestamp_reply,
        fragment_id,
        fragment_num,
        is_final,
        payload: plain[14..].to_vec(),
    })
}

/// Compress an SSP instruction payload with zlib.
///
/// # Errors
/// Returns [`MoshError::Compression`] on zlib failure.
pub fn compress_instruction(raw: &[u8]) -> Result<Vec<u8>, MoshError> {
    let mut enc = ZlibEncoder::new(Vec::new(), Compression::fast());
    enc.write_all(raw).map_err(|_| MoshError::Compression)?;
    enc.finish().map_err(|_| MoshError::Compression)
}

/// Decompress an SSP instruction payload with a strict [`MAX_DECOMPRESSED_BYTES`] cap.
///
/// # Errors
/// Returns [`MoshError::Compression`] if decompression fails or exceeds the size limit.
pub fn decompress_instruction(compressed: &[u8]) -> Result<Vec<u8>, MoshError> {
    let dec = ZlibDecoder::new(compressed);
    let mut limited = dec.take((MAX_DECOMPRESSED_BYTES + 1) as u64);
    let mut out = Vec::new();
    limited
        .read_to_end(&mut out)
        .map_err(|_| MoshError::Compression)?;
    if out.len() > MAX_DECOMPRESSED_BYTES {
        return Err(MoshError::Compression);
    }
    Ok(out)
}

/// Split a compressed SSP instruction into MTU-sized fragments.
#[must_use]
pub fn fragment_payload(data: &[u8], mtu: usize) -> Vec<(u16, bool, Vec<u8>)> {
    let chunk_size = mtu.max(64);
    if data.is_empty() {
        return vec![(0, true, Vec::new())];
    }
    let chunks: Vec<&[u8]> = data.chunks(chunk_size).collect();
    let last_idx = chunks.len().saturating_sub(1);
    chunks
        .into_iter()
        .enumerate()
        .map(|(i, c)| (i as u16, i == last_idx, c.to_vec()))
        .collect()
}

/// Reassembles incoming Mosh UDP fragments for a single instruction ID.
#[derive(Default)]
pub struct FragmentAssembler {
    current_id: Option<u64>,
    final_num: Option<u16>,
    parts: BTreeMap<u16, Vec<u8>>,
    /// Bytes in `parts`.
    size: usize,
}

impl FragmentAssembler {
    /// Push a received packet fragment. Returns the complete reassembled compressed buffer
    /// once all fragments `0..=final_num` have arrived.
    pub fn push(&mut self, pkt: &Packet) -> Option<Vec<u8>> {
        if self.current_id != Some(pkt.fragment_id) {
            self.current_id = Some(pkt.fragment_id);
            self.clear();
        }
        if pkt.is_final {
            self.final_num = Some(pkt.fragment_num);
        }
        let old = self
            .parts
            .insert(pkt.fragment_num, pkt.payload.clone())
            .map_or(0, |old| old.len());
        self.size = self.size + pkt.payload.len() - old;
        // No message is this large, compressed or not, so the rest isn't waited for.
        if self.size > MAX_DECOMPRESSED_BYTES {
            self.clear();
            return None;
        }

        let expected_last = self.final_num?;
        if self.parts.len() == usize::from(expected_last) + 1 {
            let mut full = Vec::new();
            for i in 0..=expected_last {
                full.extend_from_slice(self.parts.get(&i)?);
            }
            self.clear();
            return Some(full);
        }
        None
    }

    fn clear(&mut self) {
        self.parts.clear();
        self.size = 0;
        self.final_num = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packet_seal_open_and_reassembly() {
        let key = [0x42u8; 16];
        let cipher = Aes128Ocb3::new(&key);
        let raw = b"hello mosh state synchronization protocol!".repeat(40);
        let compressed = compress_instruction(&raw).unwrap();
        let frags = fragment_payload(&compressed, 128);
        assert!(!frags.is_empty());

        let mut asm = FragmentAssembler::default();
        let mut assembled = None;
        for (idx, (num, is_final, payload)) in frags.into_iter().enumerate() {
            let pkt = Packet {
                direction: Direction::ClientToServer,
                seq: idx as u64 + 1,
                timestamp: 1234,
                timestamp_reply: 1200,
                fragment_id: 7,
                fragment_num: num,
                is_final,
                payload,
            };
            let wire = seal_packet(&cipher, &pkt).unwrap();
            let opened = open_packet(&cipher, &wire).unwrap();
            assert_eq!(opened, pkt);
            if let Some(full) = asm.push(&opened) {
                assembled = Some(full);
            }
        }
        let decompressed = decompress_instruction(&assembled.unwrap()).unwrap();
        assert_eq!(decompressed, raw);
    }

    #[test]
    fn fragments_that_never_become_a_message_are_not_kept() {
        let mut asm = FragmentAssembler::default();
        for num in 0..1000 {
            asm.push(&Packet {
                direction: Direction::ServerToClient,
                seq: u64::from(num),
                timestamp: 0,
                timestamp_reply: 0,
                fragment_id: 7,
                fragment_num: num,
                is_final: false,
                payload: vec![0; 60_000],
            });
            let kept: usize = asm.parts.values().map(Vec::len).sum();
            assert!(kept <= MAX_DECOMPRESSED_BYTES, "{kept} bytes");
        }
    }

    /// These bytes come from the code we had before the `ocb3` crate.
    #[test]
    fn a_datagram_keeps_its_bytes() {
        let packet = Packet {
            direction: Direction::ClientToServer,
            seq: 77,
            timestamp: 1234,
            timestamp_reply: 1200,
            fragment_id: 7,
            fragment_num: 0,
            is_final: true,
            payload: b"hello mosh, longer than one block".to_vec(),
        };
        let wire = seal_packet(&Aes128Ocb3::new(&[0x42; 16]), &packet).unwrap();
        let hex: String = wire.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(
            hex,
            concat!(
                "000000000000004dfd913f9afc49c93d9e61259db922ddf3f837eed3a6d6203d",
                "aac27e9ec4fc99e570d7f245c85e7b484b634d766b960892b4d96571f94afb63",
                "91ad2b42e01534"
            )
        );
    }
}
