//! Any bytes at all, read as a vault file.
#![no_main]
libfuzzer_sys::fuzz_target!(|bytes: &[u8]| veyl_core::fuzz_read(bytes));
