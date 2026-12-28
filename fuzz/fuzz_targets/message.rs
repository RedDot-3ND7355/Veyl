//! Any bytes at all, read as a message from a browser.
#![no_main]
use veyl_host::protocol::{read, Request};
libfuzzer_sys::fuzz_target!(|bytes: &[u8]| {
    let mut from = bytes;
    while let Ok(Some(_)) = read::<Request>(&mut from) {}
});
