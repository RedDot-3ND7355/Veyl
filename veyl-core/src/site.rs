use url::{Host, Url};

/// Whether the login saved for `saved` may be filled on the page `page`.
///
/// The host must be the same, or below it: `bank.example` also covers
/// `login.bank.example`, but `login.bank.example` does not cover
/// `bank.example`. Shared domains such as `github.io` cover only themselves.
/// Plain `http` pages match only if the entry says `http://`, and an unusual
/// port only if the entry names it. When in doubt the answer is no: that is
/// what stops a look-alike page from getting a password.
pub fn site_matches(saved: &str, page: &str) -> bool {
    let Ok(page) = Url::parse(page) else { return false };
    let saved = saved.trim();
    let bare = !saved.contains("://");
    let Ok(saved) = Url::parse(&if bare { format!("https://{saved}") } else { saved.into() })
    else {
        return false;
    };
    let (Some(want), Some(got)) = (saved.host(), page.host()) else { return false };

    let secure = match (saved.scheme(), page.scheme()) {
        ("https" | "http", "https") | ("http", "http") => true,
        // Nothing leaves the computer, so there is nobody to listen in.
        ("https", "http") => bare && is_local(&got),
        _ => false,
    };
    let port = match saved.port() {
        Some(port) => page.port_or_known_default() == Some(port),
        None => page.port().is_none(),
    };
    secure && port && host_covers(&want, &got)
}

fn is_local(host: &Host<&str>) -> bool {
    match host {
        Host::Domain(name) => *name == "localhost",
        Host::Ipv4(ip) => ip.is_loopback(),
        Host::Ipv6(ip) => ip.is_loopback(),
    }
}

fn host_covers(want: &Host<&str>, got: &Host<&str>) -> bool {
    let (Host::Domain(want), Host::Domain(got)) = (want, got) else { return want == got };
    let want = want.trim_end_matches('.');
    let got = got.trim_end_matches('.');
    let want = want.strip_prefix("www.").unwrap_or(want);
    if want == got {
        return true;
    }
    got.strip_suffix(want).is_some_and(|rest| rest.ends_with('.'))
        && psl::domain_str(want).is_some()
}

/// What to save for a login used on `page`: the website, written so that
/// [`site_matches`] accepts that page again, and a name to show.
/// `None` if the page is not a website.
pub fn site_of(page: &str) -> Option<(String, String)> {
    let url = Url::parse(page).ok()?;
    let host = url.host()?.to_owned();
    let host = match &host {
        Host::Domain(name) => {
            let name = name.trim_end_matches('.');
            name.strip_prefix("www.").unwrap_or(name).to_owned()
        }
        ip => ip.to_string(),
    };
    let port = url.port().map(|p| format!(":{p}")).unwrap_or_default();
    let site = match url.scheme() {
        "https" => format!("{host}{port}"),
        "http" => format!("http://{host}{port}"),
        _ => return None,
    };
    // "login.bank.example" is best known as "Bank".
    let label = psl::domain_str(&host).and_then(|d| d.split('.').next());
    let mut name = label.filter(|_| url.domain().is_some()).unwrap_or(&host).to_owned();
    if let Some(first) = name.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    Some((site, name))
}

#[cfg(test)]
mod tests {
    use super::{site_matches, site_of};

    #[test]
    fn a_saved_site_matches_the_page_it_came_from() {
        for (page, site, name) in [
            ("https://www.bank.example/in?x=1", "bank.example", "Bank"),
            ("https://login.bank.co.uk/", "login.bank.co.uk", "Bank"),
            ("https://me.github.io/", "me.github.io", "Me"),
            ("https://bank.example:8443/", "bank.example:8443", "Bank"),
            ("http://router.example/", "http://router.example", "Router"),
            ("http://192.168.1.1/", "http://192.168.1.1", "192.168.1.1"),
            ("https://[::1]:3000/", "[::1]:3000", "[::1]"),
            ("http://localhost:3000/", "http://localhost:3000", "Localhost"),
        ] {
            assert_eq!(site_of(page), Some((site.into(), name.into())));
            assert!(site_matches(site, page), "{site}");
        }
        for page in ["", "file:///x", "about:blank", "data:text/html,x", "chrome://settings"] {
            assert_eq!(site_of(page), None);
        }
    }

    #[test]
    fn the_right_site_matches() {
        for (saved, page) in [
            ("bank.example", "https://bank.example/login?next=/"),
            ("bank.example", "https://www.bank.example/"),
            ("www.bank.example", "https://bank.example/"),
            ("https://bank.example/sign-in", "https://login.bank.example/"),
            (" BANK.example ", "https://bank.example./"),
            ("bücher.example", "https://xn--bcher-kva.example/"),
            ("someone.github.io", "https://someone.github.io/app"),
            ("http://router.example", "http://router.example/"),
            ("http://router.example", "https://router.example/"),
            ("192.168.1.1:8443", "https://192.168.1.1:8443/"),
            ("localhost:3000", "http://localhost:3000/"),
            ("bank.example.co.uk", "https://my.bank.example.co.uk/"),
        ] {
            assert!(site_matches(saved, page), "{saved} should match {page}");
        }
    }

    #[test]
    fn look_alikes_and_near_misses_do_not() {
        for (saved, page) in [
            ("bank.example", "https://bank.example.evil.test/"),
            ("bank.example", "https://evilbank.example/"),
            ("bank.example", "https://bank-example.test/"),
            ("bank.example", "https://bank.example@evil.test/"),
            ("bank.example", "https://evil.test/bank.example"),
            ("bank.example", "https://evil.test/?u=https://bank.example"),
            ("bank.example", "http://bank.example/"),
            ("bank.example", "https://bank.example:8443/"),
            ("bank.example", "https://xn--bnk-5cd.example/"),
            ("login.bank.example", "https://bank.example/"),
            ("login.bank.example", "https://shop.bank.example/"),
            ("github.io", "https://someone.github.io/"),
            ("co.uk", "https://bank.co.uk/"),
            ("com", "https://bank.com/"),
            ("192.168.1.1", "https://192.168.1.10/"),
            ("1.1", "https://192.168.1.1/"),
            ("localhost:3000", "http://localhost:8080/"),
            ("https://localhost", "http://localhost/"),
            ("bank.example", "file:///bank.example"),
            ("bank.example", "data:text/html,bank.example"),
            ("bank.example", "about:blank"),
            ("javascript://bank.example", "https://bank.example/"),
            ("", "https://bank.example/"),
            ("bank.example", ""),
            ("My bank", "https://bank.example/"),
        ] {
            assert!(!site_matches(saved, page), "{saved} must not match {page}");
        }
    }
}
