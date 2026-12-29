//! Importing other apps' exports, and exporting. Every login here is made up.

use veyl_core::{
    transfer::{Action, Applied, Import, Source, Status, TWO_FACTOR_LABEL},
    Color, Entry, Error, KdfParams, Secret, Vault, VaultDir,
};

fn empty_vault() -> (tempfile::TempDir, Vault) {
    let tmp = tempfile::tempdir().unwrap();
    let dir = VaultDir::open_with_kdf(tmp.path(), KdfParams::MINIMUM).unwrap();
    let vault = dir.create("Import test", Color::new(1, 2, 3), &master()).unwrap();
    (tmp, vault)
}

fn master() -> Secret {
    Secret::new("sample master password")
}

fn read(csv: &str) -> Import {
    let (_tmp, vault) = empty_vault();
    Import::read(csv.as_bytes(), &vault).unwrap()
}

fn titles(import: &Import) -> Vec<&str> {
    import.logins.iter().map(|l| l.entry.title.as_str()).collect()
}

#[test]
fn chrome_and_edge() {
    let import = read(
        "name,url,username,password,note\n\
         accounts.fernmail.example,https://accounts.fernmail.example/signin/v2?x=1,sam@fernmail.example,pw-one,\n\
         ,https://www.harborline.example/login,sam.rivers,\"p,w \"\"two\"\"\",\"Line one\nLine two\"\n",
    );
    assert_eq!(import.source, Source::ChromeOrEdge);
    assert!(import.skipped.is_empty());
    let [fern, bank] = &import.logins[..] else { panic!() };
    assert_eq!(fern.entry.title, "accounts.fernmail.example");
    assert_eq!(fern.entry.url, "accounts.fernmail.example");
    assert_eq!(fern.entry.password.expose(), "pw-one");
    assert_eq!(fern.line, 2);
    // No name: the site's name instead; the page's path is dropped.
    assert_eq!(bank.entry.title, "Harborline");
    assert_eq!(bank.entry.url, "harborline.example");
    assert_eq!(bank.entry.password.expose(), "p,w \"two\"");
    assert_eq!(bank.entry.notes.expose(), "Line one\nLine two");
    assert_eq!(bank.line, 3);
}

#[test]
fn firefox() {
    let import = read(
        "\"url\",\"username\",\"password\",\"httpRealm\",\"formActionOrigin\",\"guid\",\"timeCreated\",\"timeLastUsed\",\"timePasswordChanged\"\r\n\
         \"https://shop.example\",\"sam\",\"pw\",,\"https://shop.example\",\"{0b5e}\",\"1700000000000\",\"1700000000000\",\"1700000000000\"\r\n\
         \"http://192.168.1.1\",\"admin\",\"router-pw\",\"Router\",,\"{1c6f}\",\"1\",\"1\",\"1\"\r\n",
    );
    assert_eq!(import.source, Source::Firefox);
    assert_eq!(titles(&import), ["Shop", "192.168.1.1"]);
    assert_eq!(import.logins[1].entry.url, "http://192.168.1.1");
}

#[test]
fn bitwarden() {
    let import = read(
        "folder,favorite,type,name,notes,fields,reprompt,login_uri,login_username,login_password,login_totp\n\
         Money,1,login,Harborline Bank,,\"Member no.: 0042-SAMPLE\nPIN hint: birthday\",0,https://harborline.example,sam.rivers,bank-pw,JBSWY3DPEHPK3PXP\n\
         ,,note,Wifi at home,Network: Sample-5G,,0,,,,\n\
         ,,card,Sample Visa,,,0,,,,\n",
    );
    assert_eq!(import.source, Source::Bitwarden);
    assert_eq!(titles(&import), ["Harborline Bank", "Wifi at home"]);
    let bank = &import.logins[0].entry;
    assert!(bank.favorite);
    assert_eq!(bank.tags, ["Money"]);
    let fields: Vec<(&str, &str)> =
        bank.custom_fields.iter().map(|f| (f.label.as_str(), f.value.expose())).collect();
    assert_eq!(fields, [("Member no.", "0042-SAMPLE"), ("PIN hint", "birthday")]);
    assert_eq!(bank.totp.expose(), "JBSWY3DPEHPK3PXP");
    assert!(bank.custom_fields.iter().all(|f| f.hidden));
    assert_eq!(import.logins[1].entry.notes.expose(), "Network: Sample-5G");
    assert_eq!(import.skipped.len(), 1);
    // The fields above span two lines.
    assert_eq!(import.skipped[0].line, 5);
}

#[test]
fn one_password() {
    let import = read(
        "Title,Url,Username,Password,OTPAuth,Favorite,Archived,Tags,Notes\n\
         Fernmail,https://fernmail.example,sam@fernmail.example,mail-pw,otpauth://totp/Fernmail:sam?secret=JBSWY3DPEHPK3PXP,true,false,\"mail,personal\",\n",
    );
    assert_eq!(import.source, Source::OnePassword);
    let mail = &import.logins[0].entry;
    assert!(mail.favorite);
    assert_eq!(mail.tags, ["mail", "personal"]);
    assert!(mail.totp.expose().starts_with("otpauth://totp/"));
    assert!(mail.custom_fields.is_empty());
}

#[test]
fn keepassxc() {
    let import = read(
        "\"Group\",\"Title\",\"Username\",\"Password\",\"URL\",\"Notes\",\"TOTP\",\"Icon\",\"Last Modified\",\"Created\"\n\
         \"Root/Email\",\"Fernmail\",\"sam\",\"mail-pw\",\"fernmail.example\",\"\",\"\",\"0\",\"2026-01-01T00:00:00Z\",\"2026-01-01T00:00:00Z\"\n\
         \"Root/Recycle Bin\",\"Old forum\",\"sam\",\"old-pw\",\"forum.example\",\"\",\"\",\"0\",\"2026-01-01T00:00:00Z\",\"2026-01-01T00:00:00Z\"\n\
         \"Root\",\"Router\",\"admin\",\"  spaces kept  \",\"\",\"\",\"\",\"0\",\"2026-01-01T00:00:00Z\",\"2026-01-01T00:00:00Z\"\n",
    );
    assert_eq!(import.source, Source::KeePassXc);
    assert_eq!(titles(&import), ["Fernmail", "Router"]);
    assert_eq!(import.logins[0].entry.tags, ["Email"]);
    assert!(import.logins[1].entry.tags.is_empty());
    assert_eq!(import.logins[1].entry.password.expose(), "  spaces kept  ");
    assert_eq!(import.skipped[0].reason, "in KeePassXC's recycle bin");
}

#[test]
fn any_csv_with_named_columns() {
    let import = read(
        "\u{feff}Website;E-mail;Password;Comments\n\
         shop.example;sam@shop.example;shop-pw;from a spreadsheet\n\
         ;;;\n\
         ;;;only a note\n",
    );
    assert_eq!(import.source, Source::Other);
    assert_eq!(titles(&import), ["Shop", "Imported login"]);
    assert_eq!(import.logins[0].entry.username, "sam@shop.example");
}

/// Keys Veyl can't turn into codes, such as Steam's, are kept as they were.
#[test]
fn unusable_2fa_keys_are_kept_in_a_field() {
    let import = read("name,url,username,password,totp\nGame,game.example,sam,pw,steam://SAMPLE\n");
    let game = &import.logins[0].entry;
    assert!(game.totp.is_empty());
    assert_eq!(game.custom_fields[0].label, TWO_FACTOR_LABEL);
    assert_eq!(game.custom_fields[0].value.expose(), "steam://SAMPLE");
}

#[test]
fn files_that_are_not_password_lists_are_refused() {
    let (_tmp, vault) = empty_vault();
    for (file, why) in [
        (&b""[..], "the file is empty"),
        (b"title,url,username\nA,a.example,sam\n", "its first row does not name a password column"),
        (b"password,strength\nx,weak\n", "its first row names no site, title or username column"),
        (b"name,password\n\"never closed,x\n", "a quoted field is never closed"),
        (b"name,password\n\xff\xfe,x\n", "the file is not text in UTF-8, as password exports are"),
    ] {
        match Import::read(file, &vault) {
            Err(Error::Import(reason)) => assert_eq!(reason, why),
            other => panic!("{why}: {other:?}"),
        }
    }
}

#[test]
fn duplicates_are_spotted_before_anything_is_saved() {
    let (tmp, mut vault) = empty_vault();
    let file = tmp.path().join(format!("{}.veyl", vault.info().id));
    let mut saved = Entry::new("Fernmail");
    saved.username = "Sam@Fernmail.example".into();
    saved.password = Secret::new("same-pw");
    saved.url = "fernmail.example".into();
    let fern = vault.add(saved).unwrap();
    let mut bank = Entry::new("Bank");
    bank.username = "sam.rivers".into();
    bank.password = Secret::new("old-bank-pw");
    bank.url = "harborline.example".into();
    let bank = vault.add(bank).unwrap();
    vault.save().unwrap();
    let before = std::fs::read(&file).unwrap();

    let csv = "name,url,username,password,note\n\
               Fernmail,https://www.fernmail.example/inbox,sam@fernmail.example,same-pw,\n\
               Bank,https://harborline.example/,sam.rivers,new-bank-pw,\n\
               Shop,https://shop.example/,sam,shop-pw,\n\
               Shop again,https://shop.example/account,SAM,shop-pw-2,\n";
    let import = Import::read(csv.as_bytes(), &vault).unwrap();
    let statuses: Vec<Status> = import.logins.iter().map(|l| l.status).collect();
    assert_eq!(
        statuses,
        [Status::AlreadySaved(fern), Status::NewPassword(bank), Status::New, Status::Repeated(4)]
    );
    // Reading changed nothing.
    assert!(!vault.is_dirty());
    assert_eq!(std::fs::read(&file).unwrap(), before);

    let done = import.apply(&mut vault, |l| l.suggested()).unwrap();
    assert_eq!(done, Applied { added: 1, updated: 1 });
    assert!(!vault.is_dirty(), "apply saves");
    assert_eq!(vault.entries().len(), 3);
    let bank = vault.get(bank).unwrap();
    assert_eq!(bank.password.expose(), "new-bank-pw");
    assert_eq!(bank.previous_passwords()[0].password.expose(), "old-bank-pw");
}

#[test]
fn skipping_everything_adds_nothing() {
    let (_tmp, mut vault) = empty_vault();
    let import = Import::read(b"name,url,username,password\nA,a.example,sam,pw\n", &vault).unwrap();
    assert_eq!(import.apply(&mut vault, |_| Action::Skip).unwrap(), Applied::default());
    assert!(vault.entries().is_empty());
}

#[test]
fn an_export_imports_back_unchanged() {
    let (_tmp, mut vault) = empty_vault();
    let mut e = Entry::new("Harborline, \"the bank\"");
    e.username = "sam.rivers".into();
    e.password = Secret::new(" tQ7#vLm2!xRz9&Kd4pWs \"é\\;, ");
    e.url = "harborline.example".into();
    e.notes = Secret::new("Call the branch\r\nbefore travelling.\n\nThird line");
    e.tags = vec!["money".into(), "family".into()];
    e.favorite = true;
    e.totp = Secret::new("JBSWY3DPEHPK3PXP");
    e.custom_fields = vec![veyl_core::CustomField {
        label: "Member no.".into(),
        value: Secret::new("0042-SAMPLE"),
        hidden: true,
    }];
    vault.add(e).unwrap();
    let mut plain = Entry::new("Router");
    plain.url = "http://192.168.1.1".into();
    plain.username = "admin".into();
    plain.password = Secret::new("router-pw");
    vault.add(plain).unwrap();

    let csv = vault.export_csv();
    assert!(csv.starts_with("name,url,username,password,note,tags,favorite,fields,totp\r\n"));

    let (_tmp2, other) = empty_vault();
    let import = Import::read(csv.as_bytes(), &other).unwrap();
    assert_eq!(import.source, Source::Veyl);
    assert!(import.skipped.is_empty());
    for (a, b) in vault.entries().iter().zip(&import.logins) {
        let b = &b.entry;
        assert_eq!(a.title, b.title);
        assert_eq!(a.url, b.url);
        assert_eq!(a.username, b.username);
        assert_eq!(a.password, b.password);
        assert_eq!(a.notes.expose().replace("\r\n", "\n"), b.notes.expose());
        assert_eq!(a.tags, b.tags);
        assert_eq!(a.favorite, b.favorite);
        assert_eq!(a.custom_fields, b.custom_fields);
        assert_eq!(a.totp, b.totp);
    }
    assert_eq!(import.logins.len(), 2);
}

#[test]
fn exporting_asks_for_the_master_password() {
    let (_tmp, vault) = empty_vault();
    assert!(vault.confirm_password(&master()).is_ok());
    assert!(matches!(
        vault.confirm_password(&Secret::new("not the master password")),
        Err(Error::WrongPassword)
    ));
}
