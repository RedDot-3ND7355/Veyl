# Vault file format, version 1

One profile is one file, `<profile id>.veyl`. Numbers are little-endian.

| Bytes | Content |
| --- | --- |
| 8 | `VEYLVLT\0` |
| 4 | Format version, `1` |
| 4 | Header length, at most 64 KiB |
| header length | Header, JSON |
| 24 | Body nonce |
| rest | Body, XChaCha20-Poly1305, ending in a 16-byte tag |

## Header

Readable while the vault is locked, because the lock screen needs it: profile
id, name, colour, creation time, save counter (`revision`), key id, and one or
two wrapped keys (`password`, optional `recovery`).

Everything before the nonce is the associated data of the body. Any change to
it makes the vault refuse to open.

## Keys

The body is encrypted with a random 256-bit vault key. That key is stored only
in wrapped form. Each wrapped key holds its own salt, nonce and Argon2id costs:

```
wrapping key = Argon2id(NFKC(input), salt, secret, associated data = context)
wrapped      = XChaCha20-Poly1305(wrapping key, vault key,
                                  associated data = profile id || key id)
```

| Slot | Input | Argon2 secret | Context | Stored in |
| --- | --- | --- | --- | --- |
| Password | Master password | none | `veyl v1 password` | Vault header |
| Recovery | 160-bit code | none | `veyl v1 recovery` | Vault header |
| PIN | 6 to 12 digits | 256-bit device secret | `veyl v1 pin` | `<profile id>.pin` |
| Hello | Signature of a random challenge, as hex | none | `veyl v1 hello` | `<profile id>.hello` |

Default costs are 256 MiB, 3 passes and 4 lanes. The Hello slot uses the minimum, as
its input cannot be guessed. Files asking for less than
19 MiB or 2 passes, or more than 1 GiB or 16 passes, are refused.

Changing the master password makes a new vault key and key id.

## Body

After decryption: a 4-byte length, that many bytes of JSON
(`{"entries": [...]}`), then zeros up to a multiple of 4096 bytes. An entry may hold
`previous`, up to five replaced passwords with the time of each change. Files
without it still open. Two more lists are left out while empty: `trash`, deleted
entries with the time of deletion, and `browsers`, the programs that may ask for
logins.

## Backups

`backups/<profile id>-<Unix seconds>.veyl` is an exact copy of a vault file. To restore
one by hand, copy it to `<profile id>.veyl` while Veyl is closed.

## Later versions

A future sync or sharing feature can add an ML-KEM + X25519 slot that wraps the
same vault key. The body needs no change: 256-bit symmetric encryption is
already considered safe against quantum computers.
