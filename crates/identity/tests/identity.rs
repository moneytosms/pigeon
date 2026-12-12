//! Public production path: no unreviewed fallback on any host.
use pigeon_identity::{Error, Scope, Vault};

#[test]
fn no_backend_means_no_keys() {
    assert!(matches!(Vault::system(), Err(Error::Unavailable)));
    assert_eq!(Scope::new([0; 16]), Err(Error::Invalid));
    let scope = Scope::generate().unwrap();
    assert_eq!(Scope::new(scope.id()), Ok(scope));
}
