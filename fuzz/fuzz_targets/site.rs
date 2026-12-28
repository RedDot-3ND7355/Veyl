//! Any two texts, compared as an entry's website and a page's address.
#![no_main]
use url::{Host, Url};

libfuzzer_sys::fuzz_target!(|texts: (&str, &str)| {
    let (entry, page) = texts;
    veyl_core::site_of(page);
    if !veyl_core::site_matches(entry, page) {
        return;
    }
    // A login goes to an unencrypted page only if its entry says so, or if the
    // page is on this very computer.
    let page = Url::parse(page).expect("it matched");
    let local = match page.host() {
        Some(Host::Domain(name)) => name == "localhost",
        Some(Host::Ipv4(ip)) => ip.is_loopback(),
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        None => false,
    };
    let says_so = Url::parse(entry.trim()).is_ok_and(|e| e.scheme() == "http");
    assert!(page.scheme() == "https" || says_so || local);
});
