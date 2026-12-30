//! Test framing + metadata validation (`docs/todos/phase-3-transfer.md` §1).

use super::*;

fn all_variants() -> Vec<Msg> {
    vec![
        Msg::Hello {
            sid: [1; 16],
            nonce: [2; 16],
            device_name: "A".into(),
        },
        Msg::HelloAck {
            device_name: "B".into(),
        },
        Msg::PairConfirm,
        Msg::TransferRequest {
            file_id: 7,
            filename: "a.txt".into(),
            size: 42,
        },
        Msg::TransferAccept { file_id: 7 },
        Msg::TransferReject {
            file_id: 7,
            reason: RejectReason::Declined,
        },
        Msg::TransferCancel { file_id: 7 },
        Msg::FileMetadata {
            file_id: 7,
            filename: "a.txt".into(),
            size: 42,
        },
        Msg::FileComplete {
            file_id: 7,
            blake3: [3; 32],
        },
        Msg::ResumeRequest {
            file_id: 7,
            offset: 10,
        },
        Msg::ResumeAck {
            file_id: 7,
            offset: 10,
        },
        Msg::TransferDone { file_id: 7 },
        Msg::TransferQueued { file_id: 7 },
        Msg::ChatMessage {
            text: "Xin chào".into(),
        },
    ]
}

#[test]
fn every_variant_roundtrips() {
    for msg in all_variants() {
        let frame = encode(&msg).unwrap();
        let declared = u32::from_le_bytes(frame[..4].try_into().unwrap()) as usize;
        assert_eq!(declared, frame.len() - 4);
        assert_eq!(decode(&frame[4..]).unwrap(), msg);
    }
}

#[test]
fn oversized_payload_is_rejected() {
    let msg = Msg::HelloAck {
        device_name: "x".repeat(MAX_MESSAGE_SIZE),
    };
    assert!(matches!(encode(&msg), Err(ProtocolError::TooLarge { .. })));
    assert!(matches!(
        decode(&vec![0u8; MAX_MESSAGE_SIZE + 1]),
        Err(ProtocolError::TooLarge { .. })
    ));
}

#[test]
fn garbage_decode_fails_without_panic() {
    for garbage in [&[][..], &[0xff][..], &[0xff; 64][..]] {
        assert!(decode(garbage).is_err());
    }
}

#[test]
fn filename_validation_blocks_traversal_and_control_chars() {
    for bad in ["", ".", "..", "../x", "a/b", "a\\b", "a\0b", "a\nb"] {
        assert!(!is_safe_filename(bad), "{bad:?} phải bị chặn");
    }
    for good in ["a.txt", "ảnh chụp.png", ".hidden"] {
        assert!(is_safe_filename(good), "{good:?} phải được chấp nhận");
    }
}
