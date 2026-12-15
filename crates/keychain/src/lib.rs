//! The operating system's secret store, for Pigeon's device key.
//!
//! macOS uses the login keychain (a generic-password item). Linux uses the
//! Secret Service over the session D-Bus (GNOME Keyring, KWallet and others).
//! Every item lives under [`SERVICE`] with a random per-device account, so a
//! Pigeon home never reads or overwrites another home's item.
//!
//! Writes are create-only: [`Store::insert`] never replaces an existing item.
//! A locked store is reported as [`Error::Denied`] and is never unlocked from
//! here. See `docs/identity.md` for how the rooms service uses this.
#![cfg_attr(not(target_os = "macos"), forbid(unsafe_code))]

use std::fmt;
use zeroize::Zeroizing;

/// Fixed application namespace for every Pigeon item.
pub const SERVICE: &str = "dev.moneytosms.pigeon.device";
const LABEL: &str = "Pigeon device key";
/// Largest secret this crate reads back. Pigeon stores 32-byte seeds.
pub const MAX_SECRET: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// No usable secret store on this machine or session.
    Unavailable(String),
    /// The store works but holds no item for this account.
    Missing,
    /// An item for this account already exists. Never overwritten.
    Exists,
    /// The store is locked, access was refused or a prompt was dismissed.
    Denied(String),
    /// Malformed account, oversized secret or more than one matching item.
    Invalid(&'static str),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Unavailable(why) => write!(f, "no OS secret store available ({why})"),
            Error::Missing => f.write_str("the device key is not in the OS secret store"),
            Error::Exists => f.write_str("a device key already exists for this account"),
            Error::Denied(why) => write!(f, "the OS secret store refused access ({why})"),
            Error::Invalid(why) => write!(f, "invalid secret store item ({why})"),
        }
    }
}

impl std::error::Error for Error {}

/// A secret store. Implementations must be create-only and must not prompt
/// to unlock a locked store.
pub trait Store: Send + Sync {
    /// Human name for messages, such as "macOS keychain".
    fn name(&self) -> &'static str;
    /// Add a new item. Fails with [`Error::Exists`] rather than replacing one.
    fn insert(&self, account: &str, secret: &[u8]) -> Result<(), Error>;
    /// Read one item. More than one match is [`Error::Invalid`].
    fn read(&self, account: &str) -> Result<Zeroizing<Vec<u8>>, Error>;
    /// Remove an item this process created and could not confirm.
    fn delete(&self, account: &str) -> Result<(), Error>;
}

/// Accounts are 32 lowercase hex characters (a random 16-byte scope).
pub fn valid_account(account: &str) -> bool {
    account.len() == 32
        && account
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn check(account: &str) -> Result<(), Error> {
    if valid_account(account) {
        Ok(())
    } else {
        Err(Error::Invalid("account"))
    }
}

fn bounded(secret: Vec<u8>) -> Result<Zeroizing<Vec<u8>>, Error> {
    let secret = Zeroizing::new(secret);
    if secret.is_empty() || secret.len() > MAX_SECRET {
        return Err(Error::Invalid("secret length"));
    }
    Ok(secret)
}

/// The platform store, or [`Error::Unavailable`] when this machine has none.
pub fn system() -> Result<Box<dyn Store>, Error> {
    #[cfg(target_os = "macos")]
    {
        Ok(Box::new(macos::Keychain))
    }
    #[cfg(target_os = "linux")]
    {
        linux::SecretService::probe().map(|s| Box::new(s) as Box<dyn Store>)
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    {
        Err(Error::Unavailable("unsupported platform".into()))
    }
}

#[cfg(target_os = "macos")]
mod macos {
    use super::*;
    use core_foundation::data::CFData;
    use security_framework::item::{ItemAddOptions, ItemAddValue, ItemClass};
    use security_framework::passwords::{
        PasswordOptions, delete_generic_password_options, generic_password,
    };

    pub struct Keychain;

    fn map(err: security_framework::base::Error) -> Error {
        let why = err
            .message()
            .unwrap_or_else(|| format!("OSStatus {}", err.code()));
        match err.code() {
            -25300 => Error::Missing, // errSecItemNotFound
            -25299 => Error::Exists,  // errSecDuplicateItem
            -25294 | -25307 | -25291 | -34018 => Error::Unavailable(why), // no keychain / entitlement
            _ => Error::Denied(why), // interaction not allowed, auth failed, user canceled, ...
        }
    }

    impl Store for Keychain {
        fn name(&self) -> &'static str {
            "macOS keychain"
        }
        fn insert(&self, account: &str, secret: &[u8]) -> Result<(), Error> {
            check(account)?;
            let mut options = ItemAddOptions::new(ItemAddValue::Data {
                class: ItemClass::generic_password(),
                data: CFData::from_buffer(secret),
            });
            options
                .set_service(SERVICE)
                .set_account_name(account)
                .set_label(LABEL);
            // SecItemAdd fails with errSecDuplicateItem instead of updating.
            options.add().map_err(map)
        }
        fn read(&self, account: &str) -> Result<Zeroizing<Vec<u8>>, Error> {
            check(account)?;
            bounded(
                generic_password(PasswordOptions::new_generic_password(SERVICE, account))
                    .map_err(map)?,
            )
        }
        fn delete(&self, account: &str) -> Result<(), Error> {
            check(account)?;
            delete_generic_password_options(PasswordOptions::new_generic_password(SERVICE, account))
                .map_err(map)
        }
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use secret_service::{EncryptionType, Error as SsError, blocking};
    use std::collections::HashMap;

    pub struct SecretService;

    fn map(err: SsError) -> Error {
        match err {
            SsError::Locked => Error::Denied("collection is locked".into()),
            SsError::Prompt | SsError::PromptDisconnected => {
                Error::Denied("prompt dismissed".into())
            }
            SsError::NoResult => Error::Unavailable("no default collection".into()),
            other => Error::Unavailable(other.to_string()),
        }
    }

    fn attributes(account: &str) -> HashMap<&str, &str> {
        HashMap::from([("application", SERVICE), ("pigeon-account", account)])
    }

    fn connect() -> Result<blocking::SecretService<'static>, Error> {
        blocking::SecretService::connect(EncryptionType::Dh).map_err(map)
    }

    impl SecretService {
        /// Available only with a session bus, a provider and a default
        /// collection. Never creates a collection, which would prompt.
        pub fn probe() -> Result<Self, Error> {
            let service = connect()?;
            service.get_default_collection().map_err(map)?;
            Ok(Self)
        }
    }

    impl Store for SecretService {
        fn name(&self) -> &'static str {
            "Secret Service keyring"
        }
        fn insert(&self, account: &str, secret: &[u8]) -> Result<(), Error> {
            check(account)?;
            let service = connect()?;
            let collection = service.get_default_collection().map_err(map)?;
            if collection.is_locked().map_err(map)? {
                return Err(Error::Denied("collection is locked".into()));
            }
            // CreateItem has no portable create-only mode. Pigeon makes the
            // account unique and serializes creation in SQLite first, so this
            // check only guards against reusing an account by mistake.
            let found = service.search_items(attributes(account)).map_err(map)?;
            if !found.unlocked.is_empty() || !found.locked.is_empty() {
                return Err(Error::Exists);
            }
            collection
                .create_item(
                    LABEL,
                    attributes(account),
                    secret,
                    false,
                    "application/octet-stream",
                )
                .map(|_| ())
                .map_err(map)
        }
        fn read(&self, account: &str) -> Result<Zeroizing<Vec<u8>>, Error> {
            check(account)?;
            let service = connect()?;
            let found = service.search_items(attributes(account)).map_err(map)?;
            match (found.unlocked.as_slice(), found.locked.len()) {
                ([item], 0) => bounded(item.get_secret().map_err(map)?),
                ([], 0) => Err(Error::Missing),
                ([], _) => Err(Error::Denied("item is locked".into())),
                _ => Err(Error::Invalid("more than one item")),
            }
        }
        fn delete(&self, account: &str) -> Result<(), Error> {
            check(account)?;
            let service = connect()?;
            let found = service.search_items(attributes(account)).map_err(map)?;
            for item in found.unlocked {
                item.delete().map_err(map)?;
            }
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accounts_are_fixed_width_lowercase_hex() {
        assert!(valid_account(&"0a".repeat(16)));
        for bad in [
            "",
            "ABCDEF0123456789abcdef0123456789",
            &"0".repeat(31),
            &"g".repeat(32),
            "../../etc/passwd",
        ] {
            assert!(!valid_account(bad), "{bad}");
        }
    }

    #[test]
    fn secrets_are_bounded() {
        assert!(bounded(vec![1; 32]).is_ok());
        assert_eq!(bounded(Vec::new()), Err(Error::Invalid("secret length")));
        assert_eq!(
            bounded(vec![1; MAX_SECRET + 1]),
            Err(Error::Invalid("secret length"))
        );
    }

    /// Exercises the real platform store. Run only against a disposable
    /// store: an isolated D-Bus session with a throwaway keyring on Linux,
    /// or a temporary default keychain on macOS (see the Checks workflow).
    #[test]
    #[ignore = "needs a disposable OS secret store"]
    fn system_store_is_create_only_and_round_trips() {
        let store = system().expect("secret store");
        let mut scope = [0u8; 16];
        std::fs::File::open("/dev/urandom")
            .and_then(|mut f| std::io::Read::read_exact(&mut f, &mut scope))
            .unwrap();
        let account: String = scope.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(store.read(&account), Err(Error::Missing));
        store.insert(&account, &[7; 32]).unwrap();
        assert_eq!(store.insert(&account, &[8; 32]), Err(Error::Exists));
        assert_eq!(&store.read(&account).unwrap()[..], &[7; 32]);
        store.delete(&account).unwrap();
        assert_eq!(store.read(&account), Err(Error::Missing));
        assert_eq!(store.read("not-an-account"), Err(Error::Invalid("account")));
    }
}
