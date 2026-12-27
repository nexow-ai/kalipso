//! Unit tests for `src/panes/phone.rs`. Compiled as its `tests` module through the `#[path]`
//! there, so they reach private items.

use super::*;

#[test]
fn adb_s_and_the_emulator_s_lists_are_read() {
    let devices = "List of devices attached\nemulator-5554\tdevice\nR58M\tunauthorized\n\
                   ZY22\tdevice\n\n";
    assert_eq!(serials_in(devices), ["emulator-5554", "ZY22"]);
    let avds = "INFO    | Storing crashdata in: /tmp\nonelove\nPixel_7_API_34\n\n";
    assert_eq!(emulators_in(avds), ["onelove", "Pixel_7_API_34"]);
    let simulators = r#"{"devices": {"com.apple.CoreSimulator.SimRuntime.iOS-18-0": [
        {"udid": "A1", "name": "iPhone 16", "state": "Booted"},
        {"udid": "B2", "name": "iPad", "state": "Shutdown"}]}}"#;
    assert_eq!(
        simulators_in(simulators),
        [("A1".to_owned(), "iPhone 16".to_owned())]
    );
    assert!(simulators_in("not json").is_empty());
}

#[test]
fn a_screencap_is_read_with_either_header() {
    for header in [12, 16] {
        let mut raw = vec![0; header];
        raw[..4].copy_from_slice(&2u32.to_le_bytes());
        raw[4..8].copy_from_slice(&1u32.to_le_bytes());
        raw.extend([1, 2, 3, 255, 4, 5, 6, 255]);
        let picture = screencap(&raw).unwrap();
        assert_eq!(picture.dimensions(), (2, 1));
        assert_eq!(picture.get_pixel(1, 0).0, [4, 5, 6, 255]);
    }
    assert!(screencap(&[0; 8]).is_none());
    assert!(screencap(b"").is_none());
}

#[test]
fn typing_is_quoted_for_the_phone_s_shell() {
    assert_eq!(input_text("hi there").unwrap(), "input text 'hi%sthere'");
    assert_eq!(input_text("it's").unwrap(), r"input text 'it'\''s'");
    assert_eq!(input_text("$(reboot)").unwrap(), "input text '$(reboot)'");
    assert_eq!(input_text("é"), None);
    assert_eq!(input_text(""), None);
    assert_eq!(key_code(KeyCode::Esc), Some(4));
    assert_eq!(key_code(KeyCode::Enter), Some(66));
    assert_eq!(key_code(KeyCode::Null), None);
}
