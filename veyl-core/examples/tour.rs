//! A walk through the library in a throwaway folder, at full strength.
//! Run it with `cargo run --release --example tour`.

use std::time::Instant;

use veyl_core::{pin, Color, Entry, Result, Secret, VaultDir};

fn main() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let dir = VaultDir::open(tmp.path())?;
    // The real app uses pin::KeychainStore here.
    let store = pin::MemoryStore::default();
    let password = Secret::new("a long master password");

    let mut vault = dir.create("Personal", Color::new(0x4f, 0xd8, 0xff), &password)?;
    let mut entry = Entry::new("Fernmail");
    entry.username = "sam@fernmail.example".into();
    entry.password = Secret::new("Wc8$hTn5^bJq3*Yv6");
    vault.add(entry)?;
    vault.save()?;
    let id = vault.info().id;
    println!("Created {:?} with {} entry", vault.info().name, vault.entries().len());

    println!("Recovery code: {}", vault.create_recovery_code()?.display().expose());
    pin::enable(&dir, &vault, &Secret::new("493817"), &store)?;
    drop(vault);
    println!("Locked");

    let start = Instant::now();
    dir.unlock(id, &password)?;
    println!("Unlocked with the master password in {:.2?}", start.elapsed());

    println!("Wrong PIN: {}", pin::unlock(&dir, id, &Secret::new("000000"), &store).unwrap_err());
    let start = Instant::now();
    let vault = pin::unlock(&dir, id, &Secret::new("493817"), &store)?;
    println!("Unlocked with the PIN in {:.2?}", start.elapsed());
    for e in vault.search("fern") {
        println!("Found {} for {}", e.title, e.username);
    }
    Ok(())
}
