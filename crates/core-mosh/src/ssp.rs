//! Mosh State Synchronization Protocol (SSP) protobuf wire encoding and decoding.
//!
//! Zero-dependency wire-format encoder/decoder matching Mosh's `transportinstruction.proto`,
//! `userinput.proto`, and `hostinput.proto` schemas.

use crate::MoshError;

/// Mosh SSP protocol version (`2` in Mosh 1.x).
pub const MOSH_PROTOCOL_VERSION: u32 = 2;

/// Wire representation of Mosh `TransportBuffers.Instruction`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TransportInstruction {
    pub protocol_version: u32,
    pub old_num: u64,
    pub new_num: u64,
    pub ack_num: u64,
    pub throwaway_num: u64,
    pub diff: Vec<u8>,
    pub chaff: Vec<u8>,
}

/// Client-to-server user input instruction (`ClientBuffers.Instruction`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UserAction {
    Keystroke(Vec<u8>),
    Resize { width: i32, height: i32 },
}

/// Server-to-client host output instruction (`HostBuffers.Instruction`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HostAction {
    HostBytes(Vec<u8>),
    Resize { width: i32, height: i32 },
    EchoAck(u64),
}

impl TransportInstruction {
    /// Encode to standard protobuf wire format.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        if self.protocol_version != 0 {
            encode_varint_field(&mut out, 1, u64::from(self.protocol_version));
        }
        if self.old_num != 0 {
            encode_varint_field(&mut out, 2, self.old_num);
        }
        if self.new_num != 0 {
            encode_varint_field(&mut out, 3, self.new_num);
        }
        if self.ack_num != 0 {
            encode_varint_field(&mut out, 4, self.ack_num);
        }
        if self.throwaway_num != 0 {
            encode_varint_field(&mut out, 5, self.throwaway_num);
        }
        if !self.diff.is_empty() {
            encode_bytes_field(&mut out, 6, &self.diff);
        }
        if !self.chaff.is_empty() {
            encode_bytes_field(&mut out, 7, &self.chaff);
        }
        out
    }

    /// Decode from protobuf wire format.
    ///
    /// # Errors
    /// Returns [`MoshError::InvalidPacket`] on truncated or malformed protobuf fields.
    pub fn decode(mut data: &[u8]) -> Result<Self, MoshError> {
        let mut inst = Self::default();
        while !data.is_empty() {
            let tag = decode_varint(&mut data)?;
            let field_num = tag >> 3;
            let wire_type = tag & 0x07;
            match (field_num, wire_type) {
                (1, 0) => inst.protocol_version = decode_varint(&mut data)? as u32,
                (2, 0) => inst.old_num = decode_varint(&mut data)?,
                (3, 0) => inst.new_num = decode_varint(&mut data)?,
                (4, 0) => inst.ack_num = decode_varint(&mut data)?,
                (5, 0) => inst.throwaway_num = decode_varint(&mut data)?,
                (6, 2) => inst.diff = decode_bytes(&mut data)?.to_vec(),
                (7, 2) => inst.chaff = decode_bytes(&mut data)?.to_vec(),
                (_, wt) => skip_field(&mut data, wt)?,
            }
        }
        Ok(inst)
    }
}

/// Encode a `ClientBuffers.UserMessage` containing one or more [`UserAction`]s.
#[must_use]
pub fn encode_user_message(actions: &[UserAction]) -> Vec<u8> {
    let mut out = Vec::new();
    for action in actions {
        let mut sub = Vec::new();
        match action {
            UserAction::Keystroke(keys) => {
                // extension field 2 (Keystroke { bytes keys = 4 })
                let mut inner = Vec::new();
                encode_bytes_field(&mut inner, 4, keys);
                encode_bytes_field(&mut sub, 2, &inner);
            }
            UserAction::Resize { width, height } => {
                // extension field 3 (ResizeMessage { int32 width = 5; int32 height = 6 })
                let mut inner = Vec::new();
                encode_varint_field(&mut inner, 5, *width as u64);
                encode_varint_field(&mut inner, 6, *height as u64);
                encode_bytes_field(&mut sub, 3, &inner);
            }
        }
        encode_bytes_field(&mut out, 1, &sub);
    }
    out
}

/// Decode a `HostBuffers.HostMessage` diff into [`HostAction`]s.
///
/// # Errors
/// Returns [`MoshError::InvalidPacket`] on malformed protobuf bytes.
pub fn decode_host_message(mut data: &[u8]) -> Result<Vec<HostAction>, MoshError> {
    let mut actions = Vec::new();
    while !data.is_empty() {
        let tag = decode_varint(&mut data)?;
        let field_num = tag >> 3;
        let wire_type = tag & 0x07;
        if field_num == 1 && wire_type == 2 {
            let mut inst_bytes = decode_bytes(&mut data)?;
            while !inst_bytes.is_empty() {
                let itag = decode_varint(&mut inst_bytes)?;
                let ifield = itag >> 3;
                let iwt = itag & 0x07;
                match (ifield, iwt) {
                    (2, 2) => {
                        // HostBytes { bytes hoststring = 4 }
                        let mut hb = decode_bytes(&mut inst_bytes)?;
                        while !hb.is_empty() {
                            let htag = decode_varint(&mut hb)?;
                            if (htag >> 3) == 4 && (htag & 7) == 2 {
                                actions
                                    .push(HostAction::HostBytes(decode_bytes(&mut hb)?.to_vec()));
                            } else {
                                skip_field(&mut hb, htag & 7)?;
                            }
                        }
                    }
                    (3, 2) => {
                        // ResizeMessage { int32 width = 5; int32 height = 6 }
                        let mut rb = decode_bytes(&mut inst_bytes)?;
                        let mut width = 0i32;
                        let mut height = 0i32;
                        while !rb.is_empty() {
                            let rtag = decode_varint(&mut rb)?;
                            match (rtag >> 3, rtag & 7) {
                                (5, 0) => width = decode_varint(&mut rb)? as i32,
                                (6, 0) => height = decode_varint(&mut rb)? as i32,
                                (_, wt) => skip_field(&mut rb, wt)?,
                            }
                        }
                        actions.push(HostAction::Resize { width, height });
                    }
                    (7, 2) => {
                        // EchoAck { uint64 echo_ack_num = 8 }
                        let mut eb = decode_bytes(&mut inst_bytes)?;
                        while !eb.is_empty() {
                            let etag = decode_varint(&mut eb)?;
                            if (etag >> 3) == 8 && (etag & 7) == 0 {
                                actions.push(HostAction::EchoAck(decode_varint(&mut eb)?));
                            } else {
                                skip_field(&mut eb, etag & 7)?;
                            }
                        }
                    }
                    (_, wt) => skip_field(&mut inst_bytes, wt)?,
                }
            }
        } else {
            skip_field(&mut data, wire_type)?;
        }
    }
    Ok(actions)
}

fn encode_varint(out: &mut Vec<u8>, mut val: u64) {
    loop {
        let mut byte = (val & 0x7f) as u8;
        val >>= 7;
        if val != 0 {
            byte |= 0x80;
        }
        out.push(byte);
        if val == 0 {
            break;
        }
    }
}

fn encode_varint_field(out: &mut Vec<u8>, field_num: u64, val: u64) {
    encode_varint(out, field_num << 3);
    encode_varint(out, val);
}

fn encode_bytes_field(out: &mut Vec<u8>, field_num: u64, bytes: &[u8]) {
    encode_varint(out, (field_num << 3) | 2);
    encode_varint(out, bytes.len() as u64);
    out.extend_from_slice(bytes);
}

fn decode_varint(data: &mut &[u8]) -> Result<u64, MoshError> {
    let mut val = 0u64;
    let mut shift = 0u32;
    for _ in 0..10 {
        let (&b, rest) = data.split_first().ok_or(MoshError::InvalidPacket)?;
        *data = rest;
        val |= u64::from(b & 0x7f) << shift;
        if (b & 0x80) == 0 {
            return Ok(val);
        }
        shift += 7;
    }
    Err(MoshError::InvalidPacket)
}

fn decode_bytes<'a>(data: &mut &'a [u8]) -> Result<&'a [u8], MoshError> {
    let len = decode_varint(data)? as usize;
    if data.len() < len {
        return Err(MoshError::InvalidPacket);
    }
    let (head, tail) = data.split_at(len);
    *data = tail;
    Ok(head)
}

fn skip_field(data: &mut &[u8], wire_type: u64) -> Result<(), MoshError> {
    match wire_type {
        0 => {
            let _ = decode_varint(data)?;
        }
        1 => {
            if data.len() < 8 {
                return Err(MoshError::InvalidPacket);
            }
            *data = &data[8..];
        }
        2 => {
            let _ = decode_bytes(data)?;
        }
        5 => {
            if data.len() < 4 {
                return Err(MoshError::InvalidPacket);
            }
            *data = &data[4..];
        }
        _ => return Err(MoshError::InvalidPacket),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transport_instruction_round_trip() {
        let inst = TransportInstruction {
            protocol_version: MOSH_PROTOCOL_VERSION,
            old_num: 10,
            new_num: 11,
            ack_num: 4,
            throwaway_num: 9,
            diff: encode_user_message(&[
                UserAction::Keystroke(b"ls\r".to_vec()),
                UserAction::Resize {
                    width: 120,
                    height: 40,
                },
            ]),
            chaff: vec![0xaa, 0xbb],
        };
        let encoded = inst.encode();
        let decoded = TransportInstruction::decode(&encoded).unwrap();
        assert_eq!(decoded, inst);
    }

    #[test]
    fn decodes_host_message_actions() {
        let mut msg = Vec::new();
        // HostBytes("ok")
        let mut hb = Vec::new();
        encode_bytes_field(&mut hb, 4, b"ok");
        let mut inst1 = Vec::new();
        encode_bytes_field(&mut inst1, 2, &hb);
        encode_bytes_field(&mut msg, 1, &inst1);

        // EchoAck(42)
        let mut eb = Vec::new();
        encode_varint_field(&mut eb, 8, 42);
        let mut inst2 = Vec::new();
        encode_bytes_field(&mut inst2, 7, &eb);
        encode_bytes_field(&mut msg, 1, &inst2);

        let actions = decode_host_message(&msg).unwrap();
        assert_eq!(
            actions,
            vec![
                HostAction::HostBytes(b"ok".to_vec()),
                HostAction::EchoAck(42)
            ]
        );
    }
}
