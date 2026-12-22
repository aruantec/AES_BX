use aruanbx::ps2::*;

#[test]
fn ps2_startup_layout() {
    assert_eq!(IMAGE.len(), SIZE);
    assert!(is_startup(IMAGE));
    assert!(!is_startup(&IMAGE[..0x1040]));
    assert_eq!(&IMAGE[0x1000..0x1005], b"RESET");
    assert_eq!(&IMAGE[0x1010..0x1016], b"ROMDIR");
    assert_eq!(&IMAGE[0x1030..0x1036], b"ROMVER");
    assert_eq!(&IMAGE[0x1060..0x1066], b"0100AD");
    let size = u32::from_le_bytes(IMAGE[0x104c..0x1050].try_into().unwrap()) as usize;
    assert!(size > 0 && size.is_multiple_of(16) && size <= SIZE - 0x1070);
}

#[test]
fn completion_requires_the_ee_signal() {
    let mut ram = vec![0; 0x7004];
    assert!(!complete(&[]));
    assert!(!complete(&ram));
    ram[0x7000..].copy_from_slice(&[0x32, 0x53, 0x45, 0x41]);
    assert!(complete(&ram));
}
