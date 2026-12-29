use super::*;
use bytes::Bytes;
#[test]
fn recovery_requires_one_current_idr_even_after_timestamp_wrap() {
    let at = (u64::from(u32::MAX) + 41) * 48;
    let key = Message::Video(40, Bytes::from_static(&[0x17, 1, 0, 0, 0, 1]));
    let old = Message::Video(0, Bytes::from_static(&[0x17, 1, 0, 0, 0, 1]));
    let delta = Message::Video(40, Bytes::from_static(&[0x27, 1, 0, 0, 0, 1]));
    let config = Message::Video(40, Bytes::from_static(&[0x17, 0, 0, 0, 0, 1]));
    assert!(recovery_key(std::slice::from_ref(&key), at));
    for invalid in [
        vec![],
        vec![delta],
        vec![config],
        vec![old.clone()],
        vec![old, key],
    ] {
        assert!(!recovery_key(&invalid, at));
    }
}
