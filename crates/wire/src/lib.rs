//! Protocolo wire v1 de Pórtico, compartido por host y Android.
//!
//! Cabecera fija de 14 bytes, little-endian. Sin dependencias externas para
//! poder testear en offline.

pub const MAGIC: u16 = 0x5054; // "PT"
pub const VERSION: u8 = 1;
pub const HEADER_LEN: usize = 14;
pub const MAX_FRAME_LEN: u32 = 4 * 1024 * 1024;

pub const FLAG_KEYFRAME: u8 = 1 << 0;

pub const CODEC_H264: u32 = 1 << 0;
pub const CODEC_HEVC: u32 = 1 << 1;
pub const CODEC_AV1: u32 = 1 << 2;

pub const INPUT_TOUCH: u32 = 1 << 0;
pub const INPUT_PEN: u32 = 1 << 1;
pub const INPUT_PRESSURE: u32 = 1 << 2;
pub const INPUT_TILT: u32 = 1 << 3;

/// Valores de `Input::source` en el wire v1.
pub const SOURCE_TOUCH: u8 = 0;
pub const SOURCE_PEN: u8 = 1;

pub const GOODBYE_UNKNOWN_TYPE: u8 = 3;
pub const L0_BITRATE: u32 = 7_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MessageType {
    Hello = 1,
    HelloAck = 2,
    Frame = 3,
    Input = 4,
    Feedback = 5,
    KeyframeReq = 6,
    Ping = 7,
    Pong = 8,
    Goodbye = 9,
}

impl MessageType {
    pub fn from_u8(value: u8) -> Option<Self> {
        match value {
            1 => Some(Self::Hello),
            2 => Some(Self::HelloAck),
            3 => Some(Self::Frame),
            4 => Some(Self::Input),
            5 => Some(Self::Feedback),
            6 => Some(Self::KeyframeReq),
            7 => Some(Self::Ping),
            8 => Some(Self::Pong),
            9 => Some(Self::Goodbye),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WireError {
    BadMagic,
    UnsupportedVersion(u8),
    UnknownType(u8),
    Truncated,
    TooLarge(u32),
    BadPayload,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hello {
    /// Versión tomada de la cabecera, no del payload.
    pub version: u8,
    pub panel_w: u16,
    pub panel_h: u16,
    pub refresh_hz: u16,
    pub density_dpi: u16,
    pub codecs: u32,
    pub input_caps: u32,
    pub max_decode_w: u16,
    pub max_decode_h: u16,
    pub reserved: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HelloAck {
    pub version: u8,
    pub width: u16,
    pub height: u16,
    pub fps: u8,
    pub codec: u8,
    pub bitrate_bps: u32,
    pub profile: u8,
    pub pos_x: i16,
    pub pos_y: i16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Input {
    pub source: u8,
    pub id: u16,
    pub x: u16,
    pub y: u16,
    pub pressure: u16,
    pub buttons: u8,
    pub ts_us: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Feedback {
    pub pts: u32,
    pub decode_ms: u16,
    pub queue_depth: u8,
    pub dropped: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Message<'a> {
    Hello(Hello),
    HelloAck(HelloAck),
    Frame {
        pts: u32,
        flags: u8,
        payload: &'a [u8],
    },
    Input(Input),
    Feedback(Feedback),
    KeyframeReq,
    Ping,
    Pong,
    Goodbye(u8),
}

fn header(ty: MessageType, flags: u8, version: u8, pts: u32, len: u32) -> [u8; HEADER_LEN] {
    let mut h = [0u8; HEADER_LEN];
    h[0..2].copy_from_slice(&MAGIC.to_le_bytes());
    h[2] = version;
    h[3] = ty as u8;
    h[4] = flags;
    h[6..10].copy_from_slice(&pts.to_le_bytes());
    h[10..14].copy_from_slice(&len.to_le_bytes());
    h
}

pub fn encode(message: &Message<'_>) -> Vec<u8> {
    match *message {
        Message::Hello(h) => {
            let mut payload = Vec::with_capacity(21);
            payload.extend_from_slice(&h.panel_w.to_le_bytes());
            payload.extend_from_slice(&h.panel_h.to_le_bytes());
            payload.extend_from_slice(&h.refresh_hz.to_le_bytes());
            payload.extend_from_slice(&h.density_dpi.to_le_bytes());
            payload.extend_from_slice(&h.codecs.to_le_bytes());
            payload.extend_from_slice(&h.input_caps.to_le_bytes());
            payload.extend_from_slice(&h.max_decode_w.to_le_bytes());
            payload.extend_from_slice(&h.max_decode_h.to_le_bytes());
            payload.push(h.reserved);
            let mut out = Vec::with_capacity(HEADER_LEN + payload.len());
            out.extend_from_slice(&header(
                MessageType::Hello,
                0,
                h.version,
                0,
                payload.len() as u32,
            ));
            out.extend_from_slice(&payload);
            out
        }
        Message::HelloAck(a) => {
            let mut payload = Vec::with_capacity(16);
            payload.push(a.version);
            payload.extend_from_slice(&a.width.to_le_bytes());
            payload.extend_from_slice(&a.height.to_le_bytes());
            payload.push(a.fps);
            payload.push(a.codec);
            payload.extend_from_slice(&a.bitrate_bps.to_le_bytes());
            payload.push(a.profile);
            payload.extend_from_slice(&a.pos_x.to_le_bytes());
            payload.extend_from_slice(&a.pos_y.to_le_bytes());
            let mut out = Vec::with_capacity(HEADER_LEN + payload.len());
            out.extend_from_slice(&header(
                MessageType::HelloAck,
                0,
                VERSION,
                0,
                payload.len() as u32,
            ));
            out.extend_from_slice(&payload);
            out
        }
        Message::Frame {
            pts,
            flags,
            payload,
        } => {
            let mut out = Vec::with_capacity(HEADER_LEN + payload.len());
            out.extend_from_slice(&header(
                MessageType::Frame,
                flags,
                VERSION,
                pts,
                payload.len() as u32,
            ));
            out.extend_from_slice(payload);
            out
        }
        Message::Input(i) => {
            let mut payload = Vec::with_capacity(14);
            payload.push(i.source);
            payload.extend_from_slice(&i.id.to_le_bytes());
            payload.extend_from_slice(&i.x.to_le_bytes());
            payload.extend_from_slice(&i.y.to_le_bytes());
            payload.extend_from_slice(&i.pressure.to_le_bytes());
            payload.push(i.buttons);
            payload.extend_from_slice(&i.ts_us.to_le_bytes());
            let mut out = Vec::with_capacity(HEADER_LEN + payload.len());
            out.extend_from_slice(&header(
                MessageType::Input,
                0,
                VERSION,
                0,
                payload.len() as u32,
            ));
            out.extend_from_slice(&payload);
            out
        }
        Message::Feedback(f) => {
            let mut payload = Vec::with_capacity(8);
            payload.extend_from_slice(&f.pts.to_le_bytes());
            payload.extend_from_slice(&f.decode_ms.to_le_bytes());
            payload.push(f.queue_depth);
            payload.push(f.dropped);
            let mut out = Vec::with_capacity(HEADER_LEN + payload.len());
            out.extend_from_slice(&header(
                MessageType::Feedback,
                0,
                VERSION,
                f.pts,
                payload.len() as u32,
            ));
            out.extend_from_slice(&payload);
            out
        }
        Message::KeyframeReq => header(MessageType::KeyframeReq, 0, VERSION, 0, 0).to_vec(),
        Message::Ping => header(MessageType::Ping, 0, VERSION, 0, 0).to_vec(),
        Message::Pong => header(MessageType::Pong, 0, VERSION, 0, 0).to_vec(),
        Message::Goodbye(reason) => {
            let mut out = Vec::with_capacity(HEADER_LEN + 1);
            out.extend_from_slice(&header(MessageType::Goodbye, 0, VERSION, 0, 1));
            out.push(reason);
            out
        }
    }
}

fn u16_at(p: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([p[at], p[at + 1]])
}

fn u32_at(p: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([p[at], p[at + 1], p[at + 2], p[at + 3]])
}

fn i16_at(p: &[u8], at: usize) -> i16 {
    i16::from_le_bytes([p[at], p[at + 1]])
}

pub fn decode(buf: &[u8]) -> Result<Message<'_>, WireError> {
    if buf.len() < HEADER_LEN {
        return Err(WireError::Truncated);
    }
    if u16_at(buf, 0) != MAGIC {
        return Err(WireError::BadMagic);
    }
    let version = buf[2];
    if version > VERSION {
        return Err(WireError::UnsupportedVersion(version));
    }
    let ty = MessageType::from_u8(buf[3]).ok_or(WireError::UnknownType(buf[3]))?;
    let flags = buf[4];
    let pts = u32_at(buf, 6);
    let len = u32_at(buf, 10);
    if len > MAX_FRAME_LEN {
        return Err(WireError::TooLarge(len));
    }
    let end = HEADER_LEN + len as usize;
    if buf.len() < end {
        return Err(WireError::Truncated);
    }
    let payload = &buf[HEADER_LEN..end];

    match ty {
        MessageType::Hello => {
            if payload.len() != 21 {
                return Err(WireError::BadPayload);
            }
            Ok(Message::Hello(Hello {
                version,
                panel_w: u16_at(payload, 0),
                panel_h: u16_at(payload, 2),
                refresh_hz: u16_at(payload, 4),
                density_dpi: u16_at(payload, 6),
                codecs: u32_at(payload, 8),
                input_caps: u32_at(payload, 12),
                max_decode_w: u16_at(payload, 16),
                max_decode_h: u16_at(payload, 18),
                reserved: payload[20],
            }))
        }
        MessageType::HelloAck => {
            if payload.len() != 16 {
                return Err(WireError::BadPayload);
            }
            Ok(Message::HelloAck(HelloAck {
                version: payload[0],
                width: u16_at(payload, 1),
                height: u16_at(payload, 3),
                fps: payload[5],
                codec: payload[6],
                bitrate_bps: u32_at(payload, 7),
                profile: payload[11],
                pos_x: i16_at(payload, 12),
                pos_y: i16_at(payload, 14),
            }))
        }
        MessageType::Frame => Ok(Message::Frame {
            pts,
            flags,
            payload,
        }),
        MessageType::Input => {
            if payload.len() != 14 {
                return Err(WireError::BadPayload);
            }
            Ok(Message::Input(Input {
                source: payload[0],
                id: u16_at(payload, 1),
                x: u16_at(payload, 3),
                y: u16_at(payload, 5),
                pressure: u16_at(payload, 7),
                buttons: payload[9],
                ts_us: u32_at(payload, 10),
            }))
        }
        MessageType::Feedback => {
            if payload.len() != 8 {
                return Err(WireError::BadPayload);
            }
            Ok(Message::Feedback(Feedback {
                pts: u32_at(payload, 0),
                decode_ms: u16_at(payload, 4),
                queue_depth: payload[6],
                dropped: payload[7],
            }))
        }
        MessageType::KeyframeReq | MessageType::Ping | MessageType::Pong => {
            if payload.is_empty() {
                Ok(match ty {
                    MessageType::KeyframeReq => Message::KeyframeReq,
                    MessageType::Ping => Message::Ping,
                    _ => Message::Pong,
                })
            } else {
                Err(WireError::BadPayload)
            }
        }
        MessageType::Goodbye => {
            if payload.len() != 1 {
                return Err(WireError::BadPayload);
            }
            Ok(Message::Goodbye(payload[0]))
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NegotiationError {
    NoCommonCodec,
}

/// L0 fijo: 800x1280 a 60 Hz, H.264 cuando esté disponible.
/// Los bits de capacidad que no conocemos se ignoran.
pub fn negotiate(
    host_version: u8,
    host_codecs: u32,
    hello: &Hello,
) -> Result<HelloAck, NegotiationError> {
    let version = host_version.min(hello.version).min(VERSION);
    let common = host_codecs & hello.codecs;
    let codec = if common & CODEC_H264 != 0 {
        CODEC_H264
    } else if common & CODEC_HEVC != 0 {
        CODEC_HEVC
    } else if common & CODEC_AV1 != 0 {
        CODEC_AV1
    } else {
        return Err(NegotiationError::NoCommonCodec);
    };

    Ok(HelloAck {
        version,
        width: hello.panel_w.min(hello.max_decode_w).min(800),
        height: hello.panel_h.min(hello.max_decode_h).min(1280),
        fps: hello.refresh_hz.min(60) as u8,
        codec: codec as u8,
        bitrate_bps: L0_BITRATE,
        profile: 0,
        pos_x: 0,
        pos_y: 0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const HELLO_BYTES: [u8; 35] = [
        0x54, 0x50, 0x01, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x15, 0x00, 0x00, 0x00,
        0x20, 0x03, 0x00, 0x05, 0x3C, 0x00, 0xB5, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x00,
        0x00, 0x00, 0x80, 0x07, 0x00, 0x05, 0x00,
    ];
    const ACK_BYTES: [u8; 30] = [
        0x54, 0x50, 0x01, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x10, 0x00, 0x00, 0x00,
        0x01, 0x20, 0x03, 0x00, 0x05, 0x3C, 0x01, 0xC0, 0xCF, 0x6A, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00,
    ];
    const FRAME_BYTES: [u8; 20] = [
        0x54, 0x50, 0x01, 0x03, 0x01, 0x00, 0x63, 0x00, 0x00, 0x00, 0x06, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x01, 0x09, 0x10,
    ];
    const INPUT_BYTES: [u8; 28] = [
        0x54, 0x50, 0x01, 0x04, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x0E, 0x00, 0x00, 0x00,
        0x00, 0x01, 0x00, 0x00, 0x80, 0x00, 0x40, 0xFF, 0xFF, 0x00, 0xE8, 0x03, 0x00, 0x00,
    ];
    const FEEDBACK_BYTES: [u8; 22] = [
        0x54, 0x50, 0x01, 0x05, 0x00, 0x00, 0x2A, 0x00, 0x00, 0x00, 0x08, 0x00, 0x00, 0x00,
        0x2A, 0x00, 0x00, 0x00, 0x0C, 0x00, 0x01, 0x00,
    ];
    const GOODBYE_BYTES: [u8; 15] = [
        0x54, 0x50, 0x01, 0x09, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00,
        0x03,
    ];

    fn baseline_hello() -> Hello {
        Hello {
            version: 1,
            panel_w: 800,
            panel_h: 1280,
            refresh_hz: 60,
            density_dpi: 181,
            codecs: CODEC_H264,
            input_caps: INPUT_TOUCH,
            max_decode_w: 1920,
            max_decode_h: 1280,
            reserved: 0,
        }
    }

    #[test]
    fn hello_golden() {
        let hello = baseline_hello();
        assert_eq!(encode(&Message::Hello(hello)), HELLO_BYTES.to_vec());
        match decode(&HELLO_BYTES).unwrap() {
            Message::Hello(got) => assert_eq!(got, hello),
            _ => panic!("se esperaba Hello"),
        }
    }

    #[test]
    fn ack_golden() {
        let ack = HelloAck {
            version: 1,
            width: 800,
            height: 1280,
            fps: 60,
            codec: CODEC_H264 as u8,
            bitrate_bps: L0_BITRATE,
            profile: 0,
            pos_x: 0,
            pos_y: 0,
        };
        assert_eq!(encode(&Message::HelloAck(ack)), ACK_BYTES.to_vec());
        match decode(&ACK_BYTES).unwrap() {
            Message::HelloAck(got) => assert_eq!(got, ack),
            _ => panic!("se esperaba HelloAck"),
        }
    }

    #[test]
    fn frame_golden() {
        let payload = [0x00, 0x00, 0x00, 0x01, 0x09, 0x10];
        let encoded = encode(&Message::Frame {
            pts: 99,
            flags: FLAG_KEYFRAME,
            payload: &payload,
        });
        assert_eq!(encoded, FRAME_BYTES.to_vec());
        match decode(&FRAME_BYTES).unwrap() {
            Message::Frame {
                pts,
                flags,
                payload: got,
            } => {
                assert_eq!(pts, 99);
                assert_eq!(flags, FLAG_KEYFRAME);
                assert_eq!(got, payload);
            }
            _ => panic!("se esperaba Frame"),
        }
    }

    #[test]
    fn input_golden() {
        let input = Input {
            source: 0,
            id: 1,
            x: 32768,
            y: 16384,
            pressure: 65535,
            buttons: 0,
            ts_us: 1000,
        };
        assert_eq!(encode(&Message::Input(input)), INPUT_BYTES.to_vec());
        match decode(&INPUT_BYTES).unwrap() {
            Message::Input(got) => assert_eq!(got, input),
            _ => panic!("se esperaba Input"),
        }
    }

    #[test]
    fn feedback_golden() {
        let feedback = Feedback {
            pts: 42,
            decode_ms: 12,
            queue_depth: 1,
            dropped: 0,
        };
        assert_eq!(encode(&Message::Feedback(feedback)), FEEDBACK_BYTES.to_vec());
        match decode(&FEEDBACK_BYTES).unwrap() {
            Message::Feedback(got) => assert_eq!(got, feedback),
            _ => panic!("se esperaba Feedback"),
        }
    }

    #[test]
    fn goodbye_golden() {
        assert_eq!(
            encode(&Message::Goodbye(GOODBYE_UNKNOWN_TYPE)),
            GOODBYE_BYTES.to_vec()
        );
    }

    #[test]
    fn negotiation_elige_l0_e_ignora_bits_desconocidos() {
        let mut hello = baseline_hello();
        hello.codecs |= 1 << 20;
        hello.input_caps |= 1 << 20;
        let ack = negotiate(
            1,
            CODEC_H264 | CODEC_HEVC | CODEC_AV1,
            &hello,
        )
        .unwrap();
        assert_eq!(ack.version, 1);
        assert_eq!(ack.width, 800);
        assert_eq!(ack.height, 1280);
        assert_eq!(ack.fps, 60);
        assert_eq!(ack.codec, CODEC_H264 as u8);
        assert_eq!(ack.bitrate_bps, L0_BITRATE);
        assert_eq!(ack.profile, 0);
        assert_eq!(encode(&Message::HelloAck(ack)), ACK_BYTES.to_vec());
    }

    #[test]
    fn negotiation_sin_codec_comun_falla() {
        let hello = Hello {
            codecs: CODEC_AV1,
            ..baseline_hello()
        };
        assert_eq!(
            negotiate(1, CODEC_H264, &hello),
            Err(NegotiationError::NoCommonCodec)
        );
    }

    #[test]
    fn tipo_desconocido_no_hace_panico_y_se_puede_responder_goodbye() {
        let bad = [0x54, 0x50, 0x01, 0x63, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        assert_eq!(decode(&bad), Err(WireError::UnknownType(99)));
        let out = encode(&Message::Goodbye(GOODBYE_UNKNOWN_TYPE));
        assert_eq!(out.last(), Some(&GOODBYE_UNKNOWN_TYPE));
    }

    #[test]
    fn version_futura_se_rechaza() {
        let bad = [0x54, 0x50, 0x02, 0x01, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        assert_eq!(decode(&bad), Err(WireError::UnsupportedVersion(2)));
    }

    #[test]
    fn payload_truncado_se_rechaza() {
        assert_eq!(decode(&HELLO_BYTES[..20]), Err(WireError::Truncated));
    }

    #[test]
    fn frame_demasiado_grande_se_rechaza() {
        let mut bad = [0u8; HEADER_LEN];
        bad[0] = 0x54;
        bad[1] = 0x50;
        bad[2] = VERSION;
        bad[3] = MessageType::Frame as u8;
        bad[10..14].copy_from_slice(&(MAX_FRAME_LEN + 1).to_le_bytes());
        assert_eq!(decode(&bad), Err(WireError::TooLarge(MAX_FRAME_LEN + 1)));
    }
}
